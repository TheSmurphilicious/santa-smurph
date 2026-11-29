//! Diagnostics: `VICTORY_CB_COMPARE=<n>`, stage 0 of the constant buffers
//! read in place (design plan 3p, the user's go 2026-11-28 11:45).
//!
//! Today a draw's constant buffer in a descriptor table is snapshotted: the
//! card copies the title's bytes from the host copy of title memory into a
//! buffer of its own in front of the submission ([`crate::host::card_steps`])
//! and the slot shows that. Read in place, the slot would show the host
//! copy itself at the 256-byte boundary below the address, the shader
//! adding the rest. This mode changes nothing the card draws: it counts,
//! for every such constant view, whether an in-place view could be made (a
//! host copy holds it, room for the alignment, under 64 KiB, no shaders
//! writing there), and for `n` of them a frame it keeps the title's bytes as
//! they are when the draw is recorded and records, at the draw's own place
//! in the list, a copy of the host copy's bytes into a read-back buffer,
//! comparing the two when the list has run. Equal bytes on every sample =
//! an in-place view would have read, in the card's own order, what the
//! title had written when the draw was recorded, which is what the snapshot
//! copies. (A first form compared with the scratch the snapshot is given;
//! with the card doing the fills into a buffer of its own, that scratch is
//! never written: boot 111340.) Unset or 0: nothing.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;

use crate::host::HostList;

/// Bytes a sample may hold; larger views are counted, not compared.
const SAMPLE: u64 = 4096;

/// `n`, read once.
fn wanted() -> u32 {
    static N: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *N.get_or_init(|| {
        std::env::var("VICTORY_CB_COMPARE")
            .ok()
            .and_then(|v| v.trim().parse::<u32>().ok())
            .unwrap_or(0)
    })
}

/// Counters: constant views seen; with a host copy; in-place-able; no room
/// for the alignment before or after; over 64 KiB with the alignment;
/// shaders writing that memory in the air; samples recorded; samples
/// compared; samples that differed; dwords that differed; then the kinds
/// of difference: the host copy at the draw equal to the title's bytes at
/// the submission (what the snapshot copied: in place = snapshot, the title
/// had only written between the recording and the submission); equal to
/// the title's bytes at the landing but not at the submission (the title
/// wrote while the draw was in the air: in place would read that, the
/// snapshot not: THE HAZARD); equal to neither (the host copy stale: the
/// snapshot reads the same stale bytes); and of all differing samples
/// those whose differing dwords are only the view's last two.
static COUNTS: [AtomicU64; 14] = [const { AtomicU64::new(0) }; 14];
const SEEN: usize = 0;
const COPIED: usize = 1;
const ABLE: usize = 2;
const NO_ROOM: usize = 3;
const TOO_BIG: usize = 4;
const WRITTEN: usize = 5;
const RECORDED: usize = 6;
const COMPARED: usize = 7;
const DIFFERED: usize = 8;
const DWORDS: usize = 9;
const AS_SUBMITTED: usize = 10;
const WRITTEN_IN_AIR: usize = 11;
const STALE: usize = 12;
const TAIL_ONLY: usize = 13;

/// The frame the samples were counted in, and how many.
static SAMPLED: Mutex<(u64, u32)> = Mutex::new((u64::MAX, 0));

/// A sample this list recorded: the read-back buffer, the title address,
/// the bytes, and the title's bytes when the draw was recorded.
pub(crate) struct Sample {
    buffer: ID3D12Resource,
    address: u64,
    size: u32,
    title: Vec<u8>,
    /// The title's bytes when the list was submitted ([`at_submission`]).
    submitted: Option<Vec<u8>>,
}

/// The title's bytes of `[address, address + size)` now, if that memory is
/// there.
fn title_now(address: u64, size: u32) -> Option<Vec<u8>> {
    let at = address as *const u8;
    if crate::texture::mapped_bytes(at, size as usize) != u64::from(size) {
        return None;
    }
    // SAFETY: committed title memory, checked just above.
    Some(unsafe { std::slice::from_raw_parts(at, size as usize) }.to_vec())
}

/// The list is being submitted: what the title holds now is what the
/// snapshot copies ([`crate::host::card_steps`] does the fills from the
/// host copy brought up to date now).
pub(crate) fn at_submission(samples: &mut [Sample]) {
    for s in samples.iter_mut().filter(|s| s.submitted.is_none()) {
        s.submitted = title_now(s.address, s.size);
    }
}

/// A table's constant view of `size` bytes at title `address`, snapshotted
/// for the draw being recorded ([`crate::draw`]): counted, and one of the
/// frame's `n` samples if the host copy allows a copy.
pub(crate) fn sample(list: &HostList, address: u64, size: u32) {
    let n = wanted();
    if n == 0 {
        return;
    }
    COUNTS[SEEN].fetch_add(1, Relaxed);
    // The host copy the fill reads (`card_steps::holder`: `find`, which
    // names the copy by the ask, where `peek` takes the innermost window
    // over the address: boot 112516 read zeros from windows the fills never
    // refreshed), brought up to date at the submission as an in-place view
    // would have it.
    let Some(shadow) = crate::shadow::find(address, u64::from(size)) else {
        return;
    };
    COUNTS[COPIED].fetch_add(1, Relaxed);
    // Where an in-place view would start: the 256-byte boundary at or
    // below the address, in the host buffer's own addresses.
    let bias = shadow.gpu(address) % 256;
    let Some(offset) = shadow.offset_in(address) else {
        return;
    };
    let whole = (u64::from(size) + bias).next_multiple_of(256);
    if whole > 65536 {
        COUNTS[TOO_BIG].fetch_add(1, Relaxed);
        return;
    }
    if offset < bias || shadow.offset(address) - bias + whole > shadow.width() {
        COUNTS[NO_ROOM].fetch_add(1, Relaxed);
        return;
    }
    if shadow.writes_pending_in(address as usize, address as usize + size as usize) {
        COUNTS[WRITTEN].fetch_add(1, Relaxed);
        return;
    }
    COUNTS[ABLE].fetch_add(1, Relaxed);
    if u64::from(size) > SAMPLE {
        return;
    }
    shadow.refresh(list, address, u64::from(size));
    {
        let frame = crate::frame::current();
        let mut s = SAMPLED.lock().unwrap_or_else(|e| e.into_inner());
        if s.0 != frame {
            *s = (frame, 0);
        }
        if s.1 >= n {
            return;
        }
        s.1 += 1;
    }
    let Some(host) = crate::host::host() else {
        return;
    };
    let Some(buffer) = host.read_back_buffer(SAMPLE) else {
        return;
    };
    // SAFETY: title memory the view reads, mapped in this process (the
    // snapshot reads it the same way).
    let title = unsafe { std::slice::from_raw_parts(address as *const u8, size as usize) }.to_vec();
    // SAFETY: an open list. The host copy is a buffer in the common state
    // (promoted to a copy source here, a read state beside the shader reads;
    // shaders writing it in the air were ruled out above); the read-back
    // buffer is ours, made in the copy-destination state.
    unsafe {
        list.list
            .CopyBufferRegion(&buffer, 0, &shadow.buffer, shadow.offset(address), u64::from(size));
    }
    COUNTS[RECORDED].fetch_add(1, Relaxed);
    list.cb_sample(Sample { buffer, address, size, title, submitted: None });
}

/// The list has run ([`HostList::reset`]): its samples are compared and
/// counted; the first differences are logged.
pub(crate) fn land(samples: Vec<Sample>) {
    if samples.is_empty() {
        return;
    }
    static LOGGED: AtomicU64 = AtomicU64::new(0);
    for s in samples {
        let mut data = std::ptr::null_mut();
        // SAFETY: a read-back buffer of ours, written by the list that has
        // run; the copy lies within it.
        let place = unsafe {
            if s.buffer.Map(0, None, Some(&mut data)).is_err() || data.is_null() {
                continue;
            }
            std::slice::from_raw_parts(data.cast::<u8>().cast_const(), s.size as usize).to_vec()
        };
        // SAFETY: mapped above.
        unsafe { s.buffer.Unmap(0, None) };
        let title = s.title;
        COUNTS[COMPARED].fetch_add(1, Relaxed);
        if place == title {
            continue;
        }
        COUNTS[DIFFERED].fetch_add(1, Relaxed);
        let dwords: Vec<usize> = (0..s.size as usize / 4)
            .filter(|&i| place[i * 4..i * 4 + 4] != title[i * 4..i * 4 + 4])
            .collect();
        COUNTS[DWORDS].fetch_add(dwords.len() as u64, Relaxed);
        let n = s.size as usize / 4;
        let tail_only = dwords.iter().all(|&i| i + 2 >= n);
        if tail_only {
            COUNTS[TAIL_ONLY].fetch_add(1, Relaxed);
        }
        let now = title_now(s.address, s.size);
        let kind = if s.submitted.as_ref() == Some(&place) {
            COUNTS[AS_SUBMITTED].fetch_add(1, Relaxed);
            "as submitted"
        } else if now.as_ref() == Some(&place) {
            COUNTS[WRITTEN_IN_AIR].fetch_add(1, Relaxed);
            "WRITTEN IN THE AIR"
        } else {
            COUNTS[STALE].fetch_add(1, Relaxed);
            "stale or torn"
        };
        // The tail-only kind is one known shape (a pointer in the last eight
        // bytes); the others are the ones to see.
        if (!tail_only || kind != "stale or torn") && LOGGED.fetch_add(1, Relaxed) < 24 {
            let show = |b: &[u8], i: usize| u32::from_le_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]]);
            let first: Vec<String> = dwords
                .iter()
                .take(6)
                .map(|&i| format!("[{i}] in place {:#010x} title at the recording {:#010x}", show(&place, i), show(&title, i)))
                .collect();
            tracing::info!(
                address = format_args!("{:#x}", s.address),
                bytes = s.size,
                differing_dwords = dwords.len(),
                of = s.size / 4,
                kind,
                submitted_known = s.submitted.is_some(),
                "constant view compare (VICTORY_CB_COMPARE): the host copy's bytes at the draw differ from the title's at the recording: {}",
                first.join(", ")
            );
        }
    }
    log();
}

/// Every five seconds: the counts since the start.
fn log() {
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let now = std::time::Instant::now();
    if last.is_some_and(|t| now.duration_since(t).as_secs_f64() < 5.0) {
        return;
    }
    *last = Some(now);
    let c: Vec<u64> = COUNTS.iter().map(|c| c.load(Relaxed)).collect();
    let pct = |a: u64, b: u64| if b == 0 { 0.0 } else { a as f64 * 100.0 / b as f64 };
    tracing::info!(
        "constant views in place (VICTORY_CB_COMPARE={}), since the start: {} table constant views, {} ({:.1} %) in a host copy, \
         {} ({:.1} %) could be read in place; not: {} no room for the alignment, {} over 64 KiB, {} shaders writing there; \
         samples: {} recorded, {} compared, {} differed ({} dwords): {} as submitted (= the snapshot), {} WRITTEN IN THE AIR          (the hazard), {} stale or torn; {} of the differing only in the last two dwords",
        wanted(),
        c[SEEN],
        c[COPIED],
        pct(c[COPIED], c[SEEN]),
        c[ABLE],
        pct(c[ABLE], c[SEEN]),
        c[NO_ROOM],
        c[TOO_BIG],
        c[WRITTEN],
        c[RECORDED],
        c[COMPARED],
        c[DIFFERED],
        c[DWORDS],
        c[AS_SUBMITTED],
        c[WRITTEN_IN_AIR],
        c[STALE],
        c[TAIL_ONLY]
    );
}
