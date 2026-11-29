//! Diagnostics: the items of the flushes' fan-outs that a per-frame
//! "unchanged" bitmap could leave out, and the kernel askings that found
//! nothing written (`VICTORY_SPAN_CENSUS=1`; off: nothing is counted).
//!
//! A frame in town flushes ~8-9k items in ~30 fan-outs (spans, one a host
//! copy, and the pieces of the copies of 8 MiB or more), ~8,600 of which
//! copy nothing, each looking at the write watch's journal again; and asks
//! the kernel ~258 times, mostly to hear that nothing was written. Here, for
//! each span or piece item of a fan-out (textures apart), after it ran:
//! - it copied bytes; or
//! - it copied nothing, and the same copy had a range holding this one
//!   refreshed earlier in the frame, and since that refresh no asking found
//!   any of the item's 64 KiB pages written (a note in the journal) and no
//!   block of them lost its bit for being opened by a fault, put into beside
//!   its guard or remapped (`watch`'s `PUBLISHED` cleared): known unchanged
//!   before the item, what a bitmap per copy set at the frame's first look
//!   and cleared by any of those would have dropped before the fan-out; or
//! - it copied nothing, and such a note or loss came since that earlier
//!   refresh: not knowable so; or
//! - it copied nothing at its copy's first refresh of the range in the
//!   frame (a bitmap per frame still looks at those once).
//!
//! The "since" is a clock of this census: every note and loss stamps its
//! page with the next tick ([`touched`]), every item notes the tick after it
//! ran for its copy's range ([`item`]). Pages share stamps by their number
//! modulo [`STAMPS`]: a collision counts as touched (the census errs toward
//! fewer knowable items). A note made by another thread while an item runs,
//! before its tick, is missed (the window is the item, ~2 us).
//!
//! Only the fan-outs' items count (the flush line's), not the flushes of
//! under 4 copies done one by one on the submitting thread, nor the copies
//! refreshed before shader writes (`flush_one`): their refreshes are not
//! looks here either.
//!
//! What it costs with the switch on: per item a tick, a lock of one of
//! [`SHARDS`] maps, and a load per page; per journal note and per bit lost a
//! tick and a store; per kernel asking two counts.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::watch::PAGE;

/// Whether the census is on (`VICTORY_SPAN_CENSUS=1`).
pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_SPAN_CENSUS"))
}

/// The census's clock: a tick per note, per bit lost, per item.
static CLOCK: AtomicU64 = AtomicU64::new(0);

/// Pages' stamps, by page number modulo this (16 GiB of title addresses).
const STAMPS: usize = 1 << 18;

/// The tick at which a page was last found written or lost its bit.
static STAMP: [AtomicU64; STAMPS] = [const { AtomicU64::new(0) }; STAMPS];

fn tick() -> u64 {
    CLOCK.fetch_add(1, Ordering::SeqCst) + 1
}

/// Page `page` (64 KiB; a block of the guards is one) was found written by
/// an asking (noted in the journal), or lost its bit of being known
/// unwritten: stamped with the next tick.
pub(crate) fn touched(page: usize) {
    if !on() {
        return;
    }
    let now = tick();
    STAMP[page % STAMPS].fetch_max(now, Ordering::SeqCst);
}

/// Whether a page of `[from, to)` was stamped after tick `at`.
fn touched_since(from: usize, to: usize, at: u64) -> bool {
    (from / PAGE..to.div_ceil(PAGE)).any(|page| STAMP[page % STAMPS].load(Ordering::SeqCst) > at)
}

// Since the last line, in [`Shard::counts`].
const ITEMS: usize = 0;
/// Distinct copies, counted once a frame each.
const COPIES: usize = 1;
const COPIED: usize = 2;
/// Of [`COPIED`]: at the copy's first refresh of the range in the frame.
const COPIED_FIRST: usize = 3;
const KNOWN: usize = 4;
const TOUCHED: usize = 5;
const FIRST: usize = 6;
const PIECES: usize = 7;
const PIECES_KNOWN: usize = 8;
const PIECES_COPIED: usize = 9;
const COUNTS: usize = 10;

/// Of the copies whose address falls here: what each refreshed in the
/// frame `frame` (its ranges and the tick after each), and the counts.
#[derive(Default)]
struct Shard {
    frame: u64,
    /// Copy's address → the frame of its ranges, and the ranges with the
    /// tick after each.
    looks: HashMap<usize, (u64, Vec<(usize, usize, u64)>)>,
    counts: [u64; COUNTS],
}

const SHARDS: usize = 16;

static SHARD: [Mutex<Option<Shard>>; SHARDS] = [const { Mutex::new(None) }; SHARDS];

/// Copies not seen in a frame are forgotten once a shard holds this many
/// (~7,500 copies a frame in town, ~470 a shard).
const MOST: usize = 1 << 12;

fn shard(copy: usize) -> usize {
    ((copy >> 4).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 60) % SHARDS
}

/// An item of a fan-out of refreshes ran: `shadow`'s `[from, to)` (a span,
/// or a `piece` of one), `copied` bytes copied.
pub(crate) fn item(shadow: &crate::shadow::Shadow, from: usize, to: usize, copied: usize, piece: bool) {
    if !on() || from >= to {
        return;
    }
    let copy = std::ptr::from_ref(shadow) as usize;
    let end = tick();
    let frame = crate::frame::current();
    let mut held = SHARD[shard(copy)].lock().unwrap_or_else(|e| e.into_inner());
    let s = held.get_or_insert_with(Shard::default);
    if s.frame != frame {
        s.frame = frame;
        if s.looks.len() > MOST {
            s.looks.clear();
        }
    }
    let look = s.looks.entry(copy).or_insert_with(|| (frame, Vec::new()));
    let fresh = look.0 != frame || look.1.is_empty();
    if look.0 != frame {
        look.0 = frame;
        look.1.clear();
    }
    let before = look.1.iter().filter(|l| l.0 <= from && to <= l.1).map(|l| l.2).max();
    look.1.retain(|l| l.0 < from || to < l.1);
    look.1.push((from, to, end));
    let kind = match (copied > 0, before) {
        (true, _) => COPIED,
        (false, None) => FIRST,
        (false, Some(at)) if touched_since(from, to, at) => TOUCHED,
        (false, Some(_)) => KNOWN,
    };
    let c = &mut s.counts;
    c[ITEMS] += 1;
    c[kind] += 1;
    if fresh {
        c[COPIES] += 1;
    }
    if kind == COPIED && before.is_none() {
        c[COPIED_FIRST] += 1;
    }
    if piece {
        c[PIECES] += 1;
        match kind {
            KNOWN => c[PIECES_KNOWN] += 1,
            COPIED => c[PIECES_COPIED] += 1,
            _ => {}
        }
    }
}

/// Since the last line: fan-outs with span or piece items; kernel askings,
/// and those that found nothing written.
static FLUSHES: AtomicU64 = AtomicU64::new(0);
static ASKINGS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// A fan-out of refreshes of `spans` copies began.
pub(crate) fn flush(spans: usize) {
    if on() && spans > 0 {
        FLUSHES.fetch_add(1, Ordering::Relaxed);
    }
}

/// The kernel was asked about title memory; `nothing`: it found no page of
/// the range written.
pub(crate) fn asked(nothing: bool) {
    if !on() {
        return;
    }
    ASKINGS[0].fetch_add(1, Ordering::Relaxed);
    if nothing {
        ASKINGS[1].fetch_add(1, Ordering::Relaxed);
    }
}

/// The census's line, with the flush line.
pub(crate) fn line(frames: f64) {
    if !on() || frames <= 0.0 {
        return;
    }
    let mut c = [0u64; COUNTS];
    for shard in &SHARD {
        if let Some(s) = shard.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            for (sum, n) in c.iter_mut().zip(s.counts.iter_mut()) {
                *sum += std::mem::take(n);
            }
        }
    }
    let f = |i: usize| c[i] as f64 / frames;
    let flushes = FLUSHES.swap(0, Ordering::Relaxed) as f64 / frames;
    let asked: Vec<f64> = ASKINGS.iter().map(|n| n.swap(0, Ordering::Relaxed) as f64 / frames).collect();
    let pct = |a: f64, b: f64| if b > 0.0 { 100.0 * a / b } else { 0.0 };
    tracing::info!(
        "span census (VICTORY_SPAN_CENSUS): per frame {:.0} items in {:.1} flushes over {:.0} host copies: {:.0} copied bytes ({:.0} of them \
         at their copy's first refresh of the range this frame), {:.0} copied nothing and were knowable unchanged at the frame's first \
         flush (their copy's range refreshed earlier this frame, no asking found and no fault/put/remap opened any of their pages since) \
         ({:.1} %), {:.0} copied nothing but not knowable (a fault or asking touched them since) ({:.1} %), {:.0} copied nothing at their \
         copy's first refresh of the range this frame (looked at once a frame in any design) ({:.1} %); pieces (spans of 8 MiB+: the \
         174 MB heap, the 21 MB buffer): {:.0} items, {:.0} knowable, {:.0} copied; kernel askings {:.0}, of them {:.0} answered nothing \
         written over their whole range ({:.1} %)",
        f(ITEMS),
        flushes,
        f(COPIES),
        f(COPIED),
        f(COPIED_FIRST),
        f(KNOWN),
        pct(f(KNOWN), f(ITEMS)),
        f(TOUCHED),
        pct(f(TOUCHED), f(ITEMS)),
        f(FIRST),
        pct(f(FIRST), f(ITEMS)),
        f(PIECES),
        f(PIECES_KNOWN),
        f(PIECES_COPIED),
        asked[0],
        asked[1],
        pct(asked[1], asked[0]),
    );
}
