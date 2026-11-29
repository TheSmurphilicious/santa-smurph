//! Diagnostics: the constant views' fills that a fill cache could skip
//! (`VICTORY_FILL_CENSUS=1`; off: nothing is counted).
//!
//! A table's constant view becomes a fill of the list's scratch memory from
//! title memory (`crate::draw`'s `State::tables`, [`HostList::defer_constants`]),
//! some 20,000 a frame in town. Here, at each submission, before its fills are
//! done: those whose source (title address, bytes) a fill of a table of the
//! same kind (graphics, compute) also read in the frame before, and of them
//! those whose bytes the title did not write since that fill and that no
//! flight in the air declares a shader write of: the fills a cache keyed by
//! (address, bytes) could have left out (`VICTORY_FILL_REUSE`).
//!
//! "Not written since" is the write watch's answer: no asking after the one
//! that stood at the earlier fill found a 4 KiB part of the range written
//! (`crate::watch::unwritten_since`). The journal answers that alone when the
//! range lies in the submission's asking or is known by its bits; for the
//! others every [`SAMPLE`]th is asked of the kernel and counted
//! [`SAMPLE`]-fold. A write made after the asking that stood at a fill and
//! before the fill read the bytes counts as written since: the census errs
//! toward fewer reusable fills, never more.
//!
//! What it changes with the switch on: a note per constant view's fill in its
//! list, a map of the frame's fills, and those kernel askings (their answers
//! noted in the journal, as any asking's are).

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use super::{AddressHash, HostList, touches};

/// Whether the census is on (`VICTORY_FILL_CENSUS=1`).
pub(super) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_FILL_CENSUS"))
}

/// The sizes seen most in town (log 223930), as the table census has them.
const SIZES: [usize; 4] = [0x1e0, 0x120, 0x160, 0x50];

/// Of the repeats the journal cannot answer for, one in this many is asked
/// of the kernel, and counted this many times.
const SAMPLE: u64 = 4;

/// Since the last line: fills; repeats; reusable; reusable bytes; repeats
/// under a declared shader write; written since; repeats the journal could
/// not answer for; of them asked of the kernel; of those not write-watched.
/// Then for each of [`SIZES`] and the other sizes: fills, repeats, reusable.
/// (Reusable and written since with the kernel's answers counted
/// [`SAMPLE`]-fold.)
static COUNTS: [AtomicU64; 9 + 3 * (SIZES.len() + 1)] = [const { AtomicU64::new(0) }; 9 + 3 * (SIZES.len() + 1)];

/// The repeats the journal could not answer for, so far (which to ask).
static UNKNOWN: AtomicU64 = AtomicU64::new(0);

/// (Source, bytes with the table's kind in the top bit) → the asking that
/// stood when a fill of it was last made.
type Fills = HashMap<(usize, usize), u64, std::hash::BuildHasherDefault<AddressHash>>;

/// The fills of this frame and of the one before.
struct Frames {
    frame: u64,
    now: Fills,
    before: Fills,
}

static FRAMES: Mutex<Option<Frames>> = Mutex::new(None);

/// The constant views' fills of the submission of `runs`, before they are
/// done; `air`: what flights in the air may write (in order, joined).
pub(super) fn submission(runs: &[&HostList], air: &[(usize, usize)]) {
    if !on() {
        return;
    }
    // The asking that stands: what one after it finds was written after these
    // fills read their bytes (or just before: counted as after).
    let taken = crate::watch::asked_now();
    let frame = crate::frame::current();
    let mut c = [0u64; 9 + 3 * (SIZES.len() + 1)];
    let mut held = FRAMES.lock().unwrap_or_else(|e| e.into_inner());
    let frames = held.get_or_insert_with(|| Frames { frame, now: Fills::default(), before: Fills::default() });
    if frames.frame != frame {
        frames.frame = frame;
        // (Swapped, not taken: the maps keep their room.)
        std::mem::swap(&mut frames.before, &mut frames.now);
        frames.now.clear();
    }
    for list in runs {
        // (A copy: the kernel may be asked below, with no list's lock held.)
        let fills = list.deferred().fill_census.clone();
        for (src, len, compute) in fills {
            let class = 3 * SIZES.iter().position(|&s| s == len).unwrap_or(SIZES.len());
            c[0] += 1;
            c[9 + class] += 1;
            let key = (src, len | (usize::from(compute) << (usize::BITS - 1)));
            frames.now.insert(key, taken);
            let Some(&before) = frames.before.get(&key) else {
                continue;
            };
            c[1] += 1;
            c[10 + class] += 1;
            if touches(air, src, src + len) {
                c[4] += 1;
                continue;
            }
            let answer = match crate::watch::unwritten_since(src, src + len, before, false) {
                Some(unwritten) => Some((unwritten, 1)),
                None => {
                    c[6] += 1;
                    if !UNKNOWN.fetch_add(1, Ordering::Relaxed).is_multiple_of(SAMPLE) {
                        None
                    } else {
                        c[7] += 1;
                        let asked = crate::watch::unwritten_since(src, src + len, before, true);
                        c[8] += u64::from(asked.is_none());
                        asked.map(|unwritten| (unwritten, SAMPLE))
                    }
                }
            };
            match answer {
                Some((true, n)) => {
                    c[2] += n;
                    c[3] += n * len as u64;
                    c[11 + class] += n;
                }
                Some((false, n)) => c[5] += n,
                None => {}
            }
        }
    }
    drop(held);
    for (count, n) in COUNTS.iter().zip(c) {
        if n != 0 {
            count.fetch_add(n, Ordering::Relaxed);
        }
    }
}

/// The census's line, with the other per-frame lines.
pub(super) fn line(frames: f64) {
    if !on() || frames <= 0.0 {
        return;
    }
    let c: Vec<f64> = COUNTS.iter().map(|n| n.swap(0, Ordering::Relaxed) as f64 / frames).collect();
    let pct = |a: f64, b: f64| if b > 0.0 { 100.0 * a / b } else { 0.0 };
    let sizes: Vec<String> = (0..=SIZES.len())
        .map(|i| {
            let name = SIZES.get(i).map_or_else(|| "other".to_string(), |s| format!("{s:#x}"));
            format!("{name} {:.0}/{:.0} of {:.0}", c[11 + 3 * i], c[10 + 3 * i], c[9 + 3 * i])
        })
        .collect();
    tracing::info!(
        "fill census (VICTORY_FILL_CENSUS): per frame {:.0} constant-view fills, {:.0} repeat last frame's (same address, size, list kind: graphics or compute table) ({:.1} %), of them {:.0} unwritten since and not under a shader write (= reusable, {:.1} % of the fills) [by size, reusable/repeats of fills: {}], reusable bytes {:.1} KB; of the repeats {:.0} under a declared shader write, {:.0} written since, {:.0} not answered by the journal alone (every {SAMPLE}th of those asked of the kernel and counted {SAMPLE}-fold: {:.0} asked, {:.0} of them not write-watched)",
        c[0],
        c[1],
        pct(c[1], c[0]),
        c[2],
        pct(c[2], c[0]),
        sizes.join(", "),
        c[3] / 1024.0,
        c[4],
        c[5],
        c[6],
        c[7],
        c[8],
    );
}
