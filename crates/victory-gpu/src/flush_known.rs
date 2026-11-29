//! Flush items known to copy nothing, left out of their fan-out
//! (`VICTORY_FLUSH_KNOWN=1`; off: every item of every flush looked at, as
//! before).
//!
//! A frame in town flushes 8.4-9.1k items in ~24 fan-outs; 42-50 % of them
//! copied nothing and were knowable so before the fan-out was built: the
//! same host copy refreshed a range holding theirs earlier in the frame, and
//! since then no asking found any of their pages written and no fault, put
//! beside a guard or remap opened one (`VICTORY_SPAN_CENSUS`, boot 034554). Each still cost
//! 1.65 us of a thread (three locks and the journal's), and a place in a
//! fan-out. With the switch such an item is not built at all.
//!
//! The bookkeeping is the census's, made for release builds:
//! - an epoch per fan-out ([`look`]), counted before it is built;
//! - per 64 KiB page (by its number modulo [`STAMPS`]) the epoch at which it
//!   was last noted in the write watch's journal or lost its bit of being
//!   known unwritten (`watch`'s `PUBLISHED` cleared: a fault opened it, the
//!   title's bytes were put beside its guard, it was remapped): [`touched`];
//!   and, beyond the census, every page of our own writes into title memory,
//!   the kernel's, the runtime's through its views, and of mappings changed
//!   ([`touched_range`]);
//! - per host copy, the ranges its items looked at in this frame and the
//!   epoch of their fan-out ([`Looks`], in the copy).
//!
//! An item is left out when, all of:
//! - its copy looked at a range holding it in this frame, in the fan-out of
//!   epoch `e`;
//! - no page of it was stamped at `e` or later (pages sharing a stamp count
//!   as touched);
//! - the copy is watched (by the kernel or the guards) and not held off;
//! - the range is known now as a look with `nothing_new` would know it
//!   without asking: by its bits, or inside the journal's ranges asked ahead
//!   for the submission;
//! - no range shaders are writing in the copy overlaps it.
//!
//! Else it is kept ("in doubt" when only the first held). Textures are never
//! left out. A left out piece of a span cut in pieces breaks the span's note
//! (`Whole`): its ends are looked at again, as if a piece had not known.
//!
//! Why that is safe: the epoch is counted before the earlier fan-out's items
//! looked. A note in the journal stamps its page under the journal's lock,
//! before the entry is in: a stamp from before the epoch is of an entry
//! the item read. A bit lost stamps before the bit is cleared: one lost after
//! the earlier look but stamped before its epoch leaves the bit clear, and
//! the range not known by its bits now; set again, the asking that did it
//! noted first what it found (a stamp after). Kernel memory not known by its
//! bits is left out only inside the asking ahead that stands now, where the
//! item's own look would answer from the journal too.
//!
//! What it costs: with the switch set, a load and an atomic max per journal
//! note, per bit lost and per page of the ranges above (a range of more than
//! [`MANY`] pages stamps all of them at once); per item a lock of its copy's
//! looks; per item
//! looked at before the fan-out, that lock, a load per page, the bits and the
//! copy's lock of shader ranges. Without it: a flag read once.
//!
//! `VICTORY_FLUSH_KNOWN=2` (diagnostics builds): every 16th item left out is
//! still refreshed, before the fan-out, and counted if it copied anything:
//! "would have copied" must stay 0 (a left out item that would copy is a
//! write missed, stale bytes on the card). A copy's ends, pages it holds in
//! part, may be copied again by such a refresh with nothing written: a count
//! there is looked at with the log's first such range.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::watch::PAGE;

/// The switch's value: 0 off, 1 on, 2 on with the sampling check.
fn asked() -> u8 {
    static MODE: OnceLock<u8> = OnceLock::new();
    *MODE.get_or_init(|| match std::env::var("VICTORY_FLUSH_KNOWN") {
        Err(_) => 0,
        Ok(v) if v.trim() == "0" => 0,
        Ok(v) if v.trim() == "2" => 2,
        Ok(_) => 1,
    })
}

/// Whether stamps and looks are kept: the switch is set, or named in
/// `VICTORY_AB` (it may come on in any phase, in the middle of a frame), and
/// refreshes go the light way (`crate::watch::light`).
pub(crate) fn armed() -> bool {
    static ARMED: OnceLock<bool> = OnceLock::new();
    *ARMED.get_or_init(|| {
        #[cfg(feature = "diagnostics")]
        if crate::ab::bit("VICTORY_FLUSH_KNOWN").is_some() {
            return crate::watch::light();
        }
        asked() != 0 && crate::watch::light()
    })
}

/// Whether items known to copy nothing are left out now.
pub(crate) fn on() -> bool {
    if !armed() {
        return false;
    }
    #[cfg(feature = "diagnostics")]
    if let Some(on) = crate::ab::pick("VICTORY_FLUSH_KNOWN") {
        return on;
    }
    asked() != 0
}

/// The fan-outs' clock: an epoch per fan-out built while armed.
static EPOCH: AtomicU64 = AtomicU64::new(1);

/// Pages' stamps, by page number modulo this (16 GiB of title addresses).
const STAMPS: usize = 1 << 18;

/// The epoch at which a page was last noted in the journal or lost its bit.
static STAMP: [AtomicU64; STAMPS] = [const { AtomicU64::new(0) }; STAMPS];

/// Page `page` (64 KiB; a block of the guards is one) was noted in the
/// journal, or lost its bit of being known unwritten: stamped with the
/// epoch now.
#[inline]
pub(crate) fn touched(page: usize) {
    if armed() {
        STAMP[page % STAMPS].fetch_max(EPOCH.load(Ordering::SeqCst), Ordering::SeqCst);
    }
}

/// A range of more pages than this is stamped whole, in [`ALL`].
const MANY: usize = 4096;

/// The epoch at which a range of more than [`MANY`] pages was last stamped:
/// every page counts as stamped then.
static ALL: AtomicU64 = AtomicU64::new(0);

/// Title memory `[at, at + len)` is about to be written, or was, in a way
/// the journal and the bits may not tell page by page (our own writes, the
/// kernel's, the runtime's through its views, a mapping changed): all its
/// pages stamped.
pub(crate) fn touched_range(at: usize, len: usize) {
    if len == 0 || !armed() {
        return;
    }
    let (first, last) = (at / PAGE, at.saturating_add(len).div_ceil(PAGE));
    if last - first > MANY {
        ALL.fetch_max(EPOCH.load(Ordering::SeqCst), Ordering::SeqCst);
        return;
    }
    (first..last).for_each(touched);
}

/// Whether a page of `[from, to)` was stamped at `epoch` or later.
pub(crate) fn touched_since(from: usize, to: usize, epoch: u64) -> bool {
    ALL.load(Ordering::SeqCst) >= epoch || (from / PAGE..to.div_ceil(PAGE)).any(|page| STAMP[page % STAMPS].load(Ordering::SeqCst) >= epoch)
}

/// A fan-out's look: its epoch and frame.
#[derive(Clone, Copy)]
pub(crate) struct Look {
    epoch: u64,
    frame: u64,
}

/// Before a fan-out of refreshes is built (and before anything of it is
/// left out): its look, which its items note in their copies (`None`: not
/// armed).
pub(crate) fn look() -> Option<Look> {
    armed().then(|| Look {
        epoch: EPOCH.fetch_add(1, Ordering::SeqCst) + 1,
        frame: crate::frame::current(),
    })
}

/// An item's look at `[from, to)` of a copy, noted in the copy when this is
/// dropped, after the item ([`looking`]).
pub(crate) struct Looked<'a>(&'a crate::shadow::Shadow, usize, usize, Look);

impl Drop for Looked<'_> {
    fn drop(&mut self) {
        self.0.known_looked(self.1, self.2, self.3);
    }
}

/// An item of the fan-out of `look` (`None`: not armed) looks at
/// `[from, to)` of `shadow`: noted when what this returns is dropped, once
/// the item is done (not while it is under way, where another thread's
/// look before a fan-out could take it for done).
pub(crate) fn looking(shadow: &crate::shadow::Shadow, from: usize, to: usize, look: Option<Look>) -> Option<Looked<'_>> {
    look.map(|look| Looked(shadow, from, to, look))
}

/// A copy's looks in a frame: the ranges its items looked at and the epoch
/// of each one's fan-out.
#[derive(Default)]
pub(crate) struct Looks {
    frame: u64,
    ranges: Vec<(usize, usize, u64)>,
}

impl Looks {
    /// Kept per copy (the heap's pieces are 44).
    const MOST: usize = 64;

    /// An item looked at `[from, to)` in the fan-out of `look`.
    pub(crate) fn note(&mut self, from: usize, to: usize, look: Look) {
        if self.frame != look.frame {
            self.frame = look.frame;
            self.ranges.clear();
        }
        self.ranges.retain(|r| r.0 < from || to < r.1);
        if self.ranges.len() >= Self::MOST {
            self.ranges.remove(0);
        }
        self.ranges.push((from, to, look.epoch));
    }

    /// The latest epoch at which a range holding `[from, to)` was looked at
    /// in frame `frame`.
    pub(crate) fn holding(&self, from: usize, to: usize, frame: u64) -> Option<u64> {
        if self.frame != frame {
            return None;
        }
        self.ranges.iter().filter(|r| r.0 <= from && to <= r.1).map(|r| r.2).max()
    }
}

/// What a look before the fan-out says of an item.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Verdict {
    /// Not looked at before in the frame (or nothing to look at): kept.
    First,
    /// Looked at before, but kept: the copy is not watched or is held off.
    NotWatched,
    /// Looked at before, but kept: a page of it was stamped since.
    Touched,
    /// Looked at before, but kept: not known by its bits, nor inside the
    /// asking ahead that stands.
    Unknown,
    /// Looked at before, but kept: shaders are writing a range of it.
    Shaders,
    /// Known to copy nothing: left out.
    Known,
}

/// The look before one fan-out at its items.
pub(crate) struct Pass {
    look: Look,
    /// The journal's ranges asked ahead (page numbers), read when first
    /// needed.
    ahead: Option<Vec<(usize, usize)>>,
    /// By [`Verdict`], in its order.
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    counts: [u64; 6],
}

impl Pass {
    pub(crate) fn new(look: Look) -> Pass {
        Pass { look, ahead: None, counts: [0; 6] }
    }

    /// The frame of the fan-out.
    pub(crate) fn frame(&self) -> u64 {
        self.look.frame
    }

    /// Whether pages `[first, last)` are inside a range the journal holds
    /// as asked ahead for the submission.
    pub(crate) fn asked_ahead(&mut self, first: usize, last: usize) -> bool {
        self.ahead
            .get_or_insert_with(crate::watch::ahead_ranges)
            .iter()
            .any(|&(a, b)| a <= first && last <= b)
    }

    /// Whether the item `[from, to)` of `shadow` is left out of the fan-out.
    pub(crate) fn leave_out(&mut self, shadow: &crate::shadow::Shadow, from: usize, to: usize) -> bool {
        let verdict = shadow.known_verdict(from, to, self);
        self.counts[verdict as usize] += 1;
        verdict == Verdict::Known
    }

    /// Diagnostics, `VICTORY_FLUSH_KNOWN=2`: whether the item just left out
    /// is refreshed all the same (every 16th).
    #[cfg(feature = "diagnostics")]
    pub(crate) fn sample(&self) -> bool {
        asked() == 2 && SAMPLE.fetch_add(1, Ordering::Relaxed) % 16 == 15
    }

    /// Diagnostics: a left out item refreshed all the same ([`Pass::sample`])
    /// copied `copied` bytes of `[from, to)`.
    #[cfg(feature = "diagnostics")]
    pub(crate) fn sampled(&self, from: usize, to: usize, copied: usize) {
        COUNTS[SAMPLED].fetch_add(1, Ordering::Relaxed);
        if copied > 0 {
            COUNTS[SAMPLED_COPIED].fetch_add(1, Ordering::Relaxed);
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| {
                tracing::warn!(
                    from = format_args!("{from:#x}"),
                    to = format_args!("{to:#x}"),
                    copied,
                    "VICTORY_FLUSH_KNOWN=2: an item left out as known unchanged copied bytes when refreshed all the same"
                );
            });
        }
    }
}

impl Drop for Pass {
    fn drop(&mut self) {
        #[cfg(feature = "diagnostics")]
        for (n, sum) in self.counts.iter().zip(COUNTS.iter()) {
            if *n > 0 {
                sum.fetch_add(*n, Ordering::Relaxed);
            }
        }
    }
}

/// Since the last line: items by [`Verdict`], then those left out refreshed
/// all the same, and of them those that copied.
#[cfg(feature = "diagnostics")]
static COUNTS: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
#[cfg(feature = "diagnostics")]
const SAMPLED: usize = 6;
#[cfg(feature = "diagnostics")]
const SAMPLED_COPIED: usize = 7;
#[cfg(feature = "diagnostics")]
static SAMPLE: AtomicU64 = AtomicU64::new(0);

/// Diagnostics: the counts since the last call, per frame over `frames`:
/// left out, kept in doubt, of those not watched, touched since, not known,
/// under shader writes; refreshed all the same, and of them copied.
#[cfg(feature = "diagnostics")]
pub(crate) fn counts(frames: f64) -> [f64; 8] {
    let c: Vec<u64> = COUNTS.iter().map(|n| n.swap(0, Ordering::Relaxed)).collect();
    let f = |n: u64| if frames > 0.0 { n as f64 / frames } else { 0.0 };
    let known = Verdict::Known as usize;
    let doubt = [Verdict::NotWatched, Verdict::Touched, Verdict::Unknown, Verdict::Shaders].map(|v| c[v as usize]);
    [
        f(c[known]),
        f(doubt.iter().sum()),
        f(doubt[0]),
        f(doubt[1]),
        f(doubt[2]),
        f(doubt[3]),
        f(c[SAMPLED]),
        f(c[SAMPLED_COPIED]),
    ]
}

#[cfg(test)]
mod tests {
    use super::{Look, Looks};

    #[test]
    fn a_look_holds_what_lies_inside_it_in_its_frame_only() {
        let mut looks = Looks::default();
        looks.note(100, 200, Look { epoch: 5, frame: 1 });
        assert_eq!(looks.holding(120, 180, 1), Some(5));
        assert_eq!(looks.holding(100, 200, 1), Some(5));
        assert_eq!(looks.holding(90, 180, 1), None);
        assert_eq!(looks.holding(120, 180, 2), None);
        // A later look inside it: the later epoch for what it holds.
        looks.note(120, 150, Look { epoch: 9, frame: 1 });
        assert_eq!(looks.holding(130, 140, 1), Some(9));
        assert_eq!(looks.holding(160, 180, 1), Some(5));
        // One holding it replaces it.
        looks.note(0, 300, Look { epoch: 12, frame: 1 });
        assert_eq!(looks.holding(130, 140, 1), Some(12));
        // Another frame forgets.
        looks.note(0, 10, Look { epoch: 13, frame: 2 });
        assert_eq!(looks.holding(130, 140, 2), None);
    }
}
