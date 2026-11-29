//! `VICTORY_CB_INPLACE=1`: a draw's constant buffer in a descriptor table is
//! read in place, from the host copy of title memory, instead of being
//! snapshotted into scratch by a fill in front of the submission (stage 1
//! of design plan 3p; stage 0, [`crate::cb_compare`], showed the two hold
//! the same bytes in the card's order for 99.98 % of views). Unset or 0,
//! the default: the snapshot, as before.
//!
//! Stage 1 takes only the views whose title address is a multiple of 256,
//! which a constant buffer view can start at as it is: no shader change,
//! the shader reads register 0 at the address as before. The others, the
//! views of memory shaders write in the air, and the views no host copy
//! holds whole keep the snapshot. The view is made of the window the fill
//! would have read ([`crate::shadow::find`], never the innermost window)
//! and that window is brought up to date when the list is submitted
//! ([`crate::shadow::Shadow::refresh`]), as the fill's planning does.
//! Under `VICTORY_AB` the switch changes by phase.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use crate::host::HostList;

/// Whether the switch is set.
fn set() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_CB_INPLACE").is_some_and(|v| v == "1"))
}

/// Whether views go in place now.
pub(crate) fn on() -> bool {
    #[cfg(feature = "diagnostics")]
    if crate::ab::pick("VICTORY_CB_INPLACE") == Some(false) {
        return false;
    }
    set()
}

/// `VICTORY_CB_BIAS=1` (stage 2): the shaders add the slot's stride word to
/// their constant rows (`victory-shader`, part of the shader cache's key),
/// so a view may start at the 256-byte boundary below the title's address
/// with the rows between in the word: unaligned views go in place too.
/// Alone it changes the shaders only (`VICTORY_CB_INPLACE=1` still turns
/// the in-place views on): a boot with just this set shows whether the
/// biased shaders read a snapshot right.
fn biased() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_CB_BIAS").is_some_and(|v| v == "1"))
}

/// Counters: views in place; snapshots kept: unaligned, no host copy, no
/// room or over 64 KiB, shaders writing there.
static COUNTS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
const IN_PLACE: usize = 0;
const UNALIGNED: usize = 1;
const NO_COPY: usize = 2;
const NO_ROOM: usize = 3;
const WRITTEN: usize = 4;

/// For a table constant view of `size` bytes at title `address`: the host
/// copy, the GPU address in it the view is made of (a 256-byte boundary)
/// and the bytes the title's address lies past it (0 unless `VICTORY_CB_BIAS`;
/// the slot's stride word takes them as rows), when it is read in place;
/// `None`: the snapshot, as before. Registers the copy's refresh on `list`.
pub(crate) fn view(list: &HostList, address: u64, size: u32) -> Option<(std::sync::Arc<crate::shadow::Shadow>, u64, u32)> {
    if !on() {
        return None;
    }
    let count = |which: usize| {
        COUNTS[which].fetch_add(1, Relaxed);
        log();
        None
    };
    if size == 0 || (!address.is_multiple_of(256) && !biased()) {
        return count(UNALIGNED);
    }
    let Some(shadow) = crate::shadow::find(address, u64::from(size)) else {
        return count(NO_COPY);
    };
    let Some(offset) = shadow.offset_in(address) else {
        return count(NO_COPY);
    };
    let gpu = shadow.gpu(address);
    let bias = gpu % 256;
    // The slot's word counts rows of 16 bytes.
    if bias % 16 != 0 {
        return count(UNALIGNED);
    }
    let whole = (u64::from(size) + bias).next_multiple_of(256);
    // The card reads a constant view in whole pieces of 256 bytes: all of
    // them inside the copy, and the view at most 64 KiB.
    if whole > 65536 || offset < bias || offset - bias + whole > shadow.width() || shadow.in_place() {
        return count(NO_ROOM);
    }
    if shadow.writes_pending_in(address as usize, address as usize + size as usize) {
        return count(WRITTEN);
    }
    shadow.refresh(list, address, u64::from(size));
    COUNTS[IN_PLACE].fetch_add(1, Relaxed);
    log();
    Some((shadow, gpu - bias, bias as u32))
}

/// Every five seconds: the counts since the start.
fn log() {
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    static CALLS: AtomicU64 = AtomicU64::new(0);
    // (The clock once in a while, not per view.)
    if !CALLS.fetch_add(1, Relaxed).is_multiple_of(4096) {
        return;
    }
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let now = std::time::Instant::now();
    if last.is_some_and(|t| now.duration_since(t).as_secs_f64() < 5.0) {
        return;
    }
    *last = Some(now);
    let c: Vec<u64> = COUNTS.iter().map(|c| c.load(Relaxed)).collect();
    let all: u64 = c.iter().sum();
    let pct = |a: u64| if all == 0 { 0.0 } else { a as f64 * 100.0 / all as f64 };
    tracing::info!(
        "constant views read in place (VICTORY_CB_INPLACE=1), since the start: {} ({:.1} %) in place; snapshots kept: {} unaligned, \
         {} no host copy, {} no room or over 64 KiB, {} shaders writing there",
        c[IN_PLACE],
        pct(c[IN_PLACE]),
        c[UNALIGNED],
        c[NO_COPY],
        c[NO_ROOM],
        c[WRITTEN]
    );
}
