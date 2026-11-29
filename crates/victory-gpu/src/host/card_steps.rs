//! Steps of a submission that read title memory flights in the air may
//! still write, done on the card in the flights' order instead of on the
//! CPU after a wait for them (`VICTORY_CARD_STEPS`, see [`stage`]).

use std::sync::Arc;

use super::*;
use crate::shadow::Shadow;

/// The stage (`VICTORY_CARD_STEPS`; off by default): `1` constant buffers
/// of descriptor tables (`Step::Fill` with a slot of its own), `2` the
/// title's buffer copies (`Step::Copy`) too, with the steps of the same
/// submission that depend on them. Only with the relay's second stage
/// (`relay_exact`).
///
/// Why: eleven dispatches a frame (the skinning passes, in two early
/// submissions) write through a view of the title's whole 174 MB heap, at
/// places they read out of job records in buffers: no bound of what they
/// write is known before they ran (frame capture replay2: 17af15c4015cb4b6,
/// 55679a0547649d0b, 89d08e561897d4e5, fdd56d97a806bcca and three more,
/// all through one view at offset 5920 of the title's bindless table). The
/// title's ring of constants lies in the same heap. One constant buffer of
/// 480 bytes and one copy of 20 KiB a frame, at a new place of the ring
/// each time, waited for these passes to land: 25-30 ms of a 105 ms frame,
/// the submitting thread standing (run record-1; with `VICTORY_FILL_TITLE=1`
/// in run relaycopy-1 the copy alone took over the wait).
///
/// What is done: a list of ours goes to the card in front of the
/// submission's lists, in the same call. It copies the bytes read from the
/// host copy that the flights write into a buffer of ours, and from there
/// to the destination's host copy (a copy), or the fill's descriptor slot
/// is pointed at that buffer (a fill; the slot is the fill's alone, the
/// root signatures say such descriptors are volatile, and the list that
/// names it has not gone to the card).
///
/// Why that is the value the CPU would have read after the wait. After the
/// wait title memory holds, for every byte read, what the title wrote, or
/// what the last of the flights that wrote it wrote (the landings put it
/// there, in order). The host copy on the card holds the same when our list
/// runs: every flight that may write one of these bytes writes this same
/// host copy ([`holder`]: a write through another host copy, a read-back
/// or a value written behind a flight there, and the old wait is taken),
/// they are all ahead of our list on the queue, and the title's own bytes
/// are brought up to date by a refresh step of our list, which is prepared
/// like any other list's (also under flights' declared writes:
/// `stale_under_flights`, which settles if it cannot). Nothing of this
/// submission writes these bytes earlier than our list: the steps are done
/// in front of all its lists in either case, and among themselves in the
/// order they stand in wherever one depends on another: [`plan`] takes
/// every copy and fill of the submission that writes what a taken one
/// reads or writes, or reads what a taken one writes. Every draw that
/// reads a buffer view of the heap relies on the same refresh and the same
/// order; what is new is only that a constant buffer and a copy do too.
/// Where a page is not mapped the host copy may hold other bytes than the
/// CPU's copy would have left: refused.
///
/// For a copy's destination our list declares a shader write, exactly the
/// bytes copied, after a refresh of them: from there on it is what any
/// shader's write is. The relay compares, and puts what changed into title
/// memory before the title is told anything of this flight (its
/// bottom-of-pipe writes and fences come after, in order); CPU steps of
/// later submissions that read it find it declared and wait, or are done
/// here. Refused: a step of the submission that cannot be taken (a texture,
/// vertices expanded, a fill of memory of another kind) reads the
/// destination behind the copy, or a refresh brings another host copy of it
/// up to date ([`plan`], [`elsewhere`]). While such a copy is in the air a
/// submission that refreshes another host copy of its destination, or
/// reads it in a step that is not checked otherwise, waits for it
/// ([`copied_read`]); with the copy done on the CPU it was there at once.
///
/// What stage 2 does not see: code of ours that reads title memory away
/// from a submission's steps (the pass over textures picked by index, while
/// a list is recorded). With the CPU's copy such a read of the destination
/// found the bytes at once; now it finds them when the flight has landed.
/// The landing tells the guards (`crate::watch::landing`), so a texture
/// made from older bytes is made again. This is why stage 2 is its own.
pub(super) fn stage() -> u32 {
    static STAGE: OnceLock<u32> = OnceLock::new();
    *STAGE.get_or_init(|| match std::env::var("VICTORY_CARD_STEPS").ok().as_deref() {
        Some("1") => 1,
        Some("2") => 2,
        _ => 0,
    })
}

/// Whether a copy at its place in a list ([`place`]) is only in the way of
/// what is done on the card in front of the lists if that stands behind it in
/// them (`VICTORY_PLACED_ORDER=1`; off: wherever it stands), and a
/// submission where it does is cut behind the copy's list ([`cut_for`]). Off:
/// the case did not come up once in runs submit-1 to submit-3, so it has only
/// its tests behind it.
///
/// The fills of constant buffers read the title's ring (7,500 a frame in the
/// opening), and one copy of a few hundred bytes a frame writes into it at its
/// place in a list. The whole submission was refused for it, and stood 40 to
/// 60 ms until the flights had landed (run n19).
fn placed_order() -> bool {
    #[cfg(feature = "diagnostics")]
    if let Some(on) = crate::ab::pick("VICTORY_PLACED_ORDER") {
        return on;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_PLACED_ORDER"))
}

/// Whether a fill that waits for flights and reads only bytes that a copy at its
/// place ahead of it in its list wrote last reads the copy's source instead
/// ([`forward`]), and is done on the card as any fill is, the copy no longer in
/// its way (`VICTORY_PLACED_FORWARD=1`; off: it reads the copy's destination,
/// the submission is refused for [`BEHIND_PLACED`] and waits).
///
/// Why: in the opening cutscene (log coolfox-20261127-144807, diagnostics)
/// 104 of the 154 report lines on waits for flights were of submissions
/// refused for a copy at its place, 27 ms a wait and up to 40, the submitting
/// thread standing; the step named first was a fill of the 240 bytes of a
/// constant buffer at 0x992738280 (flights declare 0x992738280+0xbd0 written,
/// no wide shader write there), or of the title's ring.
///
/// Why that is what the CPU read after the wait: there the copy's step put its
/// source's bytes into title memory at its destination (`Placed::prepare`, the
/// flights landed), and the fill, behind it in the list's steps, read them
/// there; nothing in between writes the fill's bytes or the source's it reads
/// now. On the card it reads the source's host copy behind the flights, as
/// every fill done there does ([`stage`]). What a shader of the submission
/// writes into the source ahead of the copy neither way sees.
fn placed_forward() -> bool {
    #[cfg(feature = "diagnostics")]
    if let Some(on) = crate::ab::pick("VICTORY_PLACED_FORWARD") {
        return on;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_PLACED_FORWARD"))
}

/// Whether a submission [`plan`] refuses for [`BEHIND_PLACED`] waits only
/// until no flight in the air declares the source or destination of the
/// copies at their place that refused it, and is then planned once more
/// (`VICTORY_PLACED_LANDED=1`; off: it is refused and all its fills are done
/// on the CPU after the wait for every flight that declares what they read,
/// as before). Refused again, it is as before ([`Host::landed_retry`]).
///
/// Why: in a walk into town that wait was ~45 ms once every ~12 frames, 5-7
/// ms a frame, and stood for the youngest flight that declares any of the
/// ~9k fills' bytes (mostly the skinning passes over the 174 MB heap), not
/// for the copy's own. Both earlier ways past it (`VICTORY_PLACED_FORWARD`,
/// `VICTORY_PLACED_DIRECT`) crashed the title; what they shared is that the
/// copy's `Placed::prepare` ran while flights declared its bytes, so title
/// memory at the destination was not written at submission and the
/// reference not set.
///
/// Why the values are those of the old way: after the wait no flight
/// declares the copies' bytes, and none joins the line before the
/// submission is prepared (this thread holds the preparation lock; one
/// handed to the sender is in the line already, `Flight::reserved`), so
/// `Placed::prepare` runs with `free`, as after the old wait: title memory
/// at the destination takes the source's bytes at submission, the reference
/// takes them too ([`landed_prepared`] counts a case where it would not,
/// which must not come). The fills of the destination are no longer asked
/// for and stay on the CPU, behind the copy's step, as before. The other
/// asked fills go to the card as in any submission taken, under the proof
/// of [`stage`] (`VICTORY_PLACED_PROBE=2` compares their bytes).
fn placed_landed() -> bool {
    #[cfg(feature = "diagnostics")]
    if let Some(on) = crate::ab::pick("VICTORY_PLACED_LANDED") {
        return on;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_PLACED_LANDED"))
}

/// Whether the list of a submission that will be handed to the sender is
/// recorded, closed and its constant slots made there ([`Taken::finish`],
/// from `Host::send_handed`, after the copies to the card's memory and
/// before the wait for the heaps' records), not here (`VICTORY_PIPELINE=1`;
/// off: here, as before). Picked once per submission at the top of
/// `Host::submit_or_hand`, for one that may go to the sender only.
///
/// Why: in a walk into town (8,000 draws, profile 223930) the list and its
/// slots were 3-4 ms of the ~35 ms the preparing thread works a frame
/// (take_steps 15.8 % of victory-submit: the slots 5.5 %, the recording
/// 2.4 %), while the sender stood idle ~42 ms a frame. They belong to this
/// submission alone: the slots are the fills' own, in lists not sent yet,
/// and the recording reads no bytes. What reads or writes bytes stays here:
/// every refresh, the list's own refresh steps among them, runs before the
/// submission is handed over, so no refresh of the next one can come
/// before this one's list reads what it read (the stale-constant hazard of
/// `VICTORY_CARD_FILLS_LATER`); the next one's preparation waits for this
/// one's copies to the card's memory to be taken before it writes a CPU
/// side (`wait_carded`), and this one is in the line before it starts.
pub(super) fn pipeline() -> bool {
    #[cfg(feature = "diagnostics")]
    if let Some(on) = crate::ab::pick("VICTORY_PIPELINE") {
        return on;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_PIPELINE"))
}

/// Whether a constant view's fill done on the card writes its bytes straight
/// into the scratch place of the title's list that the view's slot already
/// shows (`VICTORY_SCRATCH_CARD=1`; off: into the buffer between, and the slot
/// is made again to show that, as before). The lists' scratch chunks are then
/// made in memory the card may copy into ([`FillTo::Scratch`],
/// `Host::card_scratch_buffer`); without [`stage`] it is off.
///
/// Why: in a walk into town (8,400 draws, profile 223930) the slots fan-out
/// made a constant view and its raw twin again for each of the 8.5-9.6k fills
/// a frame (`constant_slot`), 5.5 % of the preparing thread = ~2.9 ms, ~0.34
/// ms per 1,000 draws, for slots the translator had pointed at the scratch
/// place already.
///
/// Why the view reads the same bytes: the card's copy reads the same host
/// copy at the same level, among the level's reads, as the copy into the
/// buffer between did, and writes the place the slot shows before any of the
/// submission's lists runs (our list is in front of them, its writes are
/// barriered back to the common state); refused, the CPU fill writes that
/// place as before. Only where the bytes go changes, not which moment of
/// title memory they are.
pub(super) fn scratch_card() -> bool {
    if stage() == 0 {
        return false;
    }
    #[cfg(feature = "diagnostics")]
    if let Some(on) = crate::ab::pick("VICTORY_SCRATCH_CARD") {
        return on;
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_SCRATCH_CARD"))
}

/// [`scratch_card`] is on, and a constant view's fill was given a scratch
/// place the card cannot write (a chunk the list took before it was on, or
/// one of such memory could not be made): its slot is made at submission, as
/// before.
pub(super) fn scratch_fell_back() {
    DONE[14].fetch_add(1, Ordering::Relaxed);
}

/// Why [`plan`] refuses for [`place`].
const BEHIND_PLACED: &str = "a copy at its place in a list writes what it reads, or reads or writes what it writes";

thread_local! {
    /// [`Host::card_steps`] refused this thread's submission for
    /// [`BEHIND_PLACED`]: the wait for flights that follows is counted
    /// ([`waited`]).
    static PLACED_REFUSED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// [`placed_landed`]: the copies at their place (destination, source,
    /// bytes) whose flights this thread's submission waited for before it
    /// was planned again and taken; empty otherwise.
    static LANDED: std::cell::RefCell<Vec<(usize, usize, usize)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// [`placed_landed`]: why the last submission planned again after the
/// copy-only wait was refused again (diagnostics).
#[cfg(feature = "diagnostics")]
static LANDED_WHY: Mutex<&'static str> = Mutex::new("");

/// [`placed_landed`]: what the copy-only wait is blamed on (diagnostics).
#[cfg(feature = "diagnostics")]
const LANDED_WAIT: &str = "a copy at its place: only its own source and destination waited for (VICTORY_PLACED_LANDED)";

/// `Placed::prepare` of the copy at its place (destination, source, bytes)
/// of this thread's submission runs with `free`. A copy whose flights a
/// submission planned again ([`placed_landed`]) waited for, prepared without
/// the title write, is counted: it must not be (the old wait's values).
pub(super) fn landed_prepared(dst: usize, src: usize, len: usize, free: bool) {
    if free {
        return;
    }
    let missed = LANDED.with(|l| l.borrow().contains(&(dst, src, len)));
    if missed {
        DONE[22].fetch_add(1, Ordering::Relaxed);
    }
    debug_assert!(
        !missed,
        "a copy at its place to {dst:#x}+{len:#x} prepared without the title write after the wait for its flights (VICTORY_PLACED_LANDED)"
    );
}

/// This thread's submission is prepared: [`landed_prepared`] has nothing
/// more to look at.
pub(super) fn landed_done() {
    LANDED.with(|l| l.borrow_mut().clear());
}

/// Diagnostics: whether [`Host::card_steps`] refused this thread's submission
/// for [`BEHIND_PLACED`] (until [`waited`]): `super::placed_probe` probes it.
#[cfg(feature = "diagnostics")]
pub(super) fn placed_refused() -> bool {
    PLACED_REFUSED.with(std::cell::Cell::get)
}

/// The submission's wait for flights after [`Host::card_steps`] took `spent`:
/// counted if that refused it for a copy at its place.
pub(super) fn waited(spent: std::time::Duration) {
    if PLACED_REFUSED.with(|r| r.replace(false)) {
        let us = spent.as_micros() as u64;
        DONE[5].fetch_add(us, Ordering::Relaxed);
        DONE[11].fetch_max(us, Ordering::Relaxed);
    }
}

/// The bytes of our buffer between reading and writing: what one submission
/// may do this way (each place read once, however many fills take it).
const BETWEEN: u64 = 4 << 20;

/// The most steps of a submission done this way.
const MOST: usize = 12288;

/// How a fill's bytes get where its list reads them, if the card brings
/// them.
#[derive(Clone)]
pub(super) enum FillTo {
    /// A descriptor slot that shows the fill's memory, and nothing else does
    /// (title heap, slot): it is made to show our buffer instead.
    Slot(usize, u32),
    /// A buffer the card can write, filled from its beginning.
    Buffer(ID3D12Resource),
    /// [`scratch_card`]: the scratch place of the list (a buffer the card can
    /// write, the offset in it) that the descriptor slot (title heap, slot)
    /// shows, made so when the view was; nothing else shows it.
    Scratch(ID3D12Resource, u64, usize, u32),
}

/// Title memory something in the air writes: the host copy it goes through
/// (`None`: none, the bytes reach title memory when the flight lands), from,
/// to, and whether it is the destination of a copy done here.
#[derive(Clone)]
pub(super) struct Writer {
    shadow: Option<Arc<Shadow>>,
    from: usize,
    to: usize,
    copy: bool,
}

/// What `items` of the line write.
pub(super) fn writers(items: &[Late]) -> Vec<Writer> {
    let mut out = Vec::new();
    for item in items {
        match item {
            Late::Run(flight) => {
                for (shadow, ranges) in &flight.back {
                    out.extend(ranges.iter().map(|&(from, to)| Writer {
                        shadow: Some(shadow.clone()),
                        from,
                        to,
                        copy: false,
                    }));
                }
                for &i in &flight.order {
                    for &(_, at, [row, rows, pitch]) in &flight.lists[i].host().deferred().backs {
                        out.push(Writer {
                            shadow: None,
                            from: at,
                            to: at + rows.saturating_sub(1) * pitch + row,
                            copy: false,
                        });
                    }
                }
                out.extend(flight.own.iter().flat_map(Taken::copied));
                // (One handed to the sender and not sent yet: what its lists'
                // read-backs and our list write, noted when it joined the line.)
                out.extend(flight.reserved.iter().cloned());
            }
            Late::Write(at, _, bytes) => out.push(Writer {
                shadow: None,
                from: *at,
                to: *at + *bytes,
                copy: false,
            }),
            Late::Signal(..) => {}
        }
    }
    out
}

/// The destinations of copies done here that have not landed.
pub(super) fn copies(line: &Line) -> Vec<Writer> {
    if stage() < 2 {
        return Vec::new();
    }
    let flying = line.line.iter().filter_map(|l| match l {
        Late::Run(flight) => flight.own.as_ref(),
        _ => None,
    });
    // (Of one handed to the sender and not sent yet: noted when it joined.)
    let reserved = line.line.iter().flat_map(|l| match l {
        Late::Run(flight) => flight.reserved.as_slice(),
        _ => &[],
    });
    let landing = line.landing.iter().filter(|w| w.copy).map(|w| Writer {
        shadow: w.shadow.clone(),
        ..*w
    });
    flying.flat_map(Taken::copied).chain(reserved.filter(|w| w.copy).cloned()).chain(landing).collect()
}

/// [`writers`] of a submission handed to the sender (`crate::host`'s
/// `VICTORY_SENDER`), for the line while it is not sent: its lists, `runs`
/// (the read-backs they make), and `own` (the copies our list does), which
/// the line's flight holds only once it is sent. With the sender the next
/// submission's preparation reads the line meanwhile.
pub(super) fn reserved(runs: &[&HostList], own: Option<&Taken>) -> Vec<Writer> {
    let mut out = Vec::new();
    for list in runs {
        for &(_, at, [row, rows, pitch]) in &list.deferred().backs {
            out.push(Writer {
                shadow: None,
                from: at,
                to: at + rows.saturating_sub(1) * pitch + row,
                copy: false,
            });
        }
    }
    out.extend(own.into_iter().flat_map(Taken::copied));
    out
}

/// Whether `runs` refresh another host copy of a destination in `copies`,
/// or read it in a step that flights are not waited for otherwise
/// (`Step::Host`): that reads title memory, where the copy is not yet.
pub(super) fn copied_read(copies: &[Writer], runs: &[&HostList]) -> bool {
    if copies.is_empty() {
        return false;
    }
    runs.iter().any(|list| {
        list.deferred().copies.iter().any(|step| match step {
            Step::Refresh(shadow, at, len) => copies
                .iter()
                .any(|w| w.from < *at + *len && *at < w.to && w.shadow.as_ref().is_none_or(|s| !Arc::ptr_eq(s, shadow))),
            Step::Host(_, (from, to)) => copies.iter().any(|w| w.from < *to && *from < w.to),
            Step::Plane((at, len), _) => copies.iter().any(|w| w.from < at.saturating_add(*len) && *at < w.to),
            _ => false,
        })
    })
}

/// What a step of a submission does to title memory, as the plan sees it.
/// `asked`: flights in the air stop it from being done on the CPU now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Does {
    Copy { dst: usize, src: usize, len: usize, asked: bool },
    /// `to`: its memory can be given the bytes on the card.
    Fill { src: usize, len: usize, asked: bool, to: bool },
    /// Another read on the CPU (a texture, vertices expanded).
    Read { from: usize, to: usize, asked: bool },
    /// A refresh of a host copy (named by its address).
    Refresh { shadow: usize, from: usize, to: usize },
    /// A copy that its list does on the card ([`place`]).
    Placed { dst: usize, src: usize, len: usize },
    /// Anything, anywhere.
    Run,
}

fn meet(a: (usize, usize), b: (usize, usize)) -> bool {
    a.0 < b.1 && b.0 < a.1
}

/// The bytes `d` reads and writes as a copy or a fill (empty ranges for
/// what it does not).
fn reads_writes(d: &Does) -> Option<((usize, usize), (usize, usize))> {
    match *d {
        Does::Copy { dst, src, len, .. } => Some(((src, src + len), (dst, dst + len))),
        Does::Fill { src, len, .. } => Some(((src, src + len), (0, 0))),
        _ => None,
    }
}

fn touched(ranges: &[(usize, usize)], r: (usize, usize)) -> bool {
    touches(ranges, r.0, r.1)
}

/// The steps of `does` (by place) to be done on the card, in order, each
/// with its level; or why not. All that are asked for, and every copy and
/// fill that is in the way of one that is done there: it writes what that
/// one reads or writes, or reads what it writes, whichever comes first. So
/// what is left on the CPU writes none of their bytes, and reads of them
/// only what a taken copy has not been told to write yet: bytes a step
/// ahead of it reads, in title memory as it is.
///
/// `behind`: for [`BEHIND_PLACED`], the copy at its place and the first step
/// behind it that is in its way.
///
/// Steps of a level are done together, every read before every write; a
/// step that writes what an earlier one reads or writes, or reads what it
/// writes, is of a higher level. Our list does them level by level.
fn plan(does: &[Does], stage: u32, by_order: bool, behind: &mut Option<(usize, usize)>) -> Result<Vec<(usize, u32)>, &'static str> {
    plan_all(does, stage, by_order, behind, None)
}

/// [`plan`]; with `clashing` ([`placed_landed`]), refused for
/// [`BEHIND_PLACED`]: every copy at its place that refuses it so (by place in
/// `does`), not only the first (`behind` names the first, as without).
fn plan_all(
    does: &[Does],
    stage: u32,
    by_order: bool,
    behind: &mut Option<(usize, usize)>,
    mut clashing: Option<&mut Vec<usize>>,
) -> Result<Vec<(usize, u32)>, &'static str> {
    let takes = |d: &Does| match *d {
        Does::Copy { .. } if stage < 2 => Err("a buffer copy (VICTORY_CARD_STEPS=2 does it on the card)"),
        Does::Fill { to: false, .. } => Err("a fill of memory the card cannot be given the bytes of"),
        _ => Ok(()),
    };
    let mut taken = vec![false; does.len()];
    let (mut read, mut written) = (Vec::new(), Vec::new());
    let mut more = Vec::new();
    for (i, d) in does.iter().enumerate() {
        match *d {
            Does::Run => return Err("a step of ours runs"),
            Does::Read { asked: true, .. } => return Err("a texture reads it"),
            Does::Copy { asked: true, .. } | Does::Fill { asked: true, .. } => more.push(i),
            _ => {}
        }
    }
    while !more.is_empty() {
        // (Joined once for the round: one by one the 2,800 fills of a frame
        // sorted the ranges each time, 16 ms of the submitting thread.)
        let (mut reads, mut writes) = (Vec::new(), Vec::new());
        for i in std::mem::take(&mut more) {
            takes(&does[i])?;
            taken[i] = true;
            if let Some((r, w)) = reads_writes(&does[i]) {
                if w.0 < w.1 && meet(r, w) {
                    return Err("a copy onto itself");
                }
                reads.push(r);
                writes.push(w);
            }
        }
        join_ranges(&mut read, reads);
        if writes.iter().any(|w| w.0 < w.1) {
            join_ranges(&mut written, writes);
        }
        if taken.iter().filter(|t| **t).count() > MOST {
            return Err("too many steps depend on it");
        }
        for (i, d) in does.iter().enumerate() {
            // A fill that cannot be taken is looked at below.
            if taken[i] || matches!(d, Does::Fill { to: false, .. }) {
                continue;
            }
            if let Some((r, w)) = reads_writes(d)
                && (touched(&written, r) || touched(&written, w) || touched(&read, w))
            {
                more.push(i);
            }
        }
    }
    // A copy at its place in a list comes after what is done in front of all
    // of them: as it should after the steps ahead of it, but not after those
    // behind it that read or write its bytes.
    let mut refused = false;
    for (p, d) in does.iter().enumerate() {
        if let Does::Placed { dst, src, len } = *d
            && (touched(&read, (dst, dst + len)) || touched(&written, (dst, dst + len)) || touched(&written, (src, src + len)))
        {
            let (to, from) = ((dst, dst + len), (src, src + len));
            let in_the_way = |i: usize| {
                reads_writes(&does[i]).is_some_and(|(r, w)| meet(r, to) || w.0 < w.1 && (meet(w, to) || meet(w, from)))
            };
            let found = (p + 1..does.len()).find(|&i| taken[i] && in_the_way(i));
            if !refused {
                *behind = found.map(|i| (p, i));
            }
            if !by_order || found.is_some() {
                refused = true;
                match clashing.as_deref_mut() {
                    Some(all) => all.push(p),
                    None => return Err(BEHIND_PLACED),
                }
            }
        }
    }
    if refused {
        return Err(BEHIND_PLACED);
    }
    let order: Vec<usize> = (0..does.len()).filter(|&i| taken[i]).collect();
    // What stays on the CPU and reads what an earlier taken copy writes
    // would read it too early.
    let mut behind: Vec<(usize, usize)> = Vec::new();
    for (i, d) in does.iter().enumerate() {
        if taken[i] {
            if let Some((_, w)) = reads_writes(d)
                && w.0 < w.1
            {
                join_ranges(&mut behind, [w]);
            }
            continue;
        }
        match *d {
            Does::Read { from, to, .. } if touched(&behind, (from, to)) => {
                return Err("a texture or expanded vertices read what it writes");
            }
            Does::Fill { src, len, .. } if touched(&behind, (src, src + len)) => {
                return Err("a fill of memory the card cannot be given the bytes of reads what it writes");
            }
            _ => {}
        }
    }
    let mut out: Vec<(usize, u32)> = Vec::with_capacity(order.len());
    // The copies among them, which alone put others behind them or have to
    // stand behind others.
    let mut copies: Vec<usize> = Vec::new();
    for &i in &order {
        let Some((r, w)) = reads_writes(&does[i]) else {
            continue;
        };
        let writes = w.0 < w.1;
        let mut level = 0;
        // Behind what writes what this reads or writes, and, if this
        // writes, behind what reads it.
        let ahead: Box<dyn Iterator<Item = usize>> =
            if writes { Box::new(0..out.len()) } else { Box::new(copies.iter().copied()) };
        for k in ahead {
            let (j, at): (usize, u32) = out[k];
            let Some((jr, jw)) = reads_writes(&does[j]) else {
                continue;
            };
            if at >= level && (meet(jw, r) || meet(jw, w) || meet(jr, w)) {
                level = at + 1;
            }
        }
        if writes {
            copies.push(out.len());
        }
        out.push((i, level));
    }
    Ok(out)
}

/// [`placed_forward`]: the fills of `does` that wait for flights and read only
/// bytes that a copy at its place wrote last, ahead of them in their list, read
/// the copy's source there instead; not if the copy reads what it writes, a
/// step between the two writes what the fill would read now, or a title's copy
/// of the submission does anywhere. How many.
/// `steps`: which step each is (its list by address, its place in it).
fn forward(does: &mut [Does], steps: &[(usize, usize)]) -> u64 {
    // (Most submissions have none.)
    if !does.iter().any(|d| matches!(d, Does::Placed { .. })) {
        return 0;
    }
    let writes = |d: &Does| match *d {
        Does::Copy { dst, len, .. } | Does::Placed { dst, len, .. } => Some((dst, dst + len)),
        _ => None,
    };
    // What the title's copies write anywhere in the submission: a fill that
    // read there would take one along onto the card, also one ahead of the
    // copy at its place, whose source in title memory would then not have the
    // bytes when the CPU takes it.
    let mut copied = Vec::new();
    join_ranges(
        &mut copied,
        does.iter().filter_map(|d| match *d {
            Does::Copy { dst, len, .. } => Some((dst, dst + len)),
            _ => None,
        }),
    );
    let mut forwarded = 0;
    // What writes title memory in the list so far, from its first copy at its
    // place on (places in `does`).
    let mut writers: Vec<usize> = Vec::new();
    for i in 0..does.len() {
        // Another list, or the same one named again.
        if i > 0 && (steps[i].0 != steps[i - 1].0 || steps[i].1 <= steps[i - 1].1) {
            writers.clear();
        }
        match does[i] {
            Does::Placed { .. } => writers.push(i),
            Does::Copy { .. } if !writers.is_empty() => writers.push(i),
            // (Anything, anywhere: [`plan`] refuses it anyway.)
            Does::Run => writers.clear(),
            Does::Fill { src, len, asked: true, to: true } if !writers.is_empty() => {
                let fill = (src, src + len);
                let Some(last) = writers.iter().rposition(|&j| writes(&does[j]).is_some_and(|w| meet(w, fill))) else {
                    continue;
                };
                let Does::Placed { dst, src: from, len: n } = does[writers[last]] else {
                    continue;
                };
                if src < dst || src + len > dst + n || meet((from, from + n), (dst, dst + n)) {
                    continue;
                }
                let at = from + (src - dst);
                if touches(&copied, at, at + len)
                    || writers[last + 1..].iter().any(|&j| writes(&does[j]).is_some_and(|w| meet(w, (at, at + len))))
                {
                    continue;
                }
                does[i] = Does::Fill { src: at, len, asked: true, to: true };
                forwarded += 1;
            }
            _ => {}
        }
    }
    forwarded
}

/// [`placed_forward`], once fills read copies' sources: what the refusal for a
/// copy at its place ([`BEHIND_PLACED`]) kept from going wrong and nothing else
/// checks on the card's way. A copy at its place that takes on the CPU a source
/// flights write (`Placed::waits`), and a step left to the CPU (not in
/// `chosen`) that reads the destination of a copy at its place whose bytes
/// flights write: title memory takes the copy there only once they have
/// landed. Why not, if so.
fn unforwardable(does: &[Does], chosen: &[(usize, u32)], written: &[(usize, usize)], runs: &[&HostList]) -> Option<&'static str> {
    let waits = runs.iter().any(|list| {
        list.deferred()
            .copies
            .iter()
            .any(|step| matches!(step, Step::Placed(p) if matches!(p.waits(written), super::place::Waits::Yes)))
    });
    if waits {
        return Some("a copy at its place takes a source on the CPU that flights write");
    }
    let mut late = Vec::new();
    join_ranges(
        &mut late,
        does.iter().filter_map(|d| match *d {
            Does::Placed { dst, src, len } if touches(written, dst, dst + len) || touches(written, src, src + len) => {
                Some((dst, dst + len))
            }
            _ => None,
        }),
    );
    let read = does.iter().enumerate().any(|(i, d)| {
        chosen.binary_search_by_key(&i, |c| c.0).is_err()
            && match *d {
                Does::Copy { src, len, .. } | Does::Fill { src, len, .. } | Does::Placed { src, len, .. } => {
                    touches(&late, src, src + len)
                }
                Does::Read { from, to, .. } => touches(&late, from, to),
                _ => false,
            }
    });
    read.then_some("a step left to the CPU reads what a copy at its place writes")
}

/// [`placed_landed`]: how many flights of `line` stand behind (are younger
/// than) the youngest that declares a write into `ranges` (in order,
/// joined); `None` if none does.
fn standing(line: &Line, ranges: &[(usize, usize)]) -> Option<usize> {
    let mut back = 0;
    for item in line.line.iter().rev() {
        let Late::Run(flight) = item else {
            continue;
        };
        let declares = writers(std::slice::from_ref(item)).iter().any(|w| touches(ranges, w.from, w.to))
            || flight.texture_back_ranges.iter().any(|&(from, to)| touches(ranges, from, to));
        if declares {
            return Some(back);
        }
        back += 1;
    }
    None
}

/// Whether a refresh of `does` brings a host copy other than `shadow` up to
/// date in `[from, to)`.
fn elsewhere(does: &[Does], shadow: usize, from: usize, to: usize) -> bool {
    does.iter().any(|d| match *d {
        Does::Refresh { shadow: s, from: a, to: b } => s != shadow && meet((a, b), (from, to)),
        _ => false,
    })
}

/// The host copy that holds `[from, to)` on the card once what `writers`
/// write is there: the one they all write it through, or without any the
/// one shaders would be given.
fn holder(writers: &[Writer], from: usize, to: usize) -> Result<Arc<Shadow>, &'static str> {
    let mut found: Option<&Arc<Shadow>> = None;
    for w in writers.iter().filter(|w| meet((w.from, w.to), (from, to))) {
        match (&w.shadow, found) {
            (None, _) => return Err("a read-back or a value behind a flight is written there"),
            (Some(s), Some(f)) if !Arc::ptr_eq(s, f) => return Err("flights write it through two host copies"),
            (Some(s), _) => found = Some(s),
        }
    }
    let shadow = match found {
        Some(s) => s.clone(),
        None => crate::shadow::find(from as u64, (to - from) as u64).ok_or("no host copy of it")?,
    };
    let (start, len) = shadow.span();
    if shadow.in_place() || (from as u64) < start || to as u64 > start + len {
        return Err("no host copy holds all of it");
    }
    Ok(shadow)
}

/// What the steps of `runs` do, and which step each is (its list by address,
/// its place in it). `written`: what flights may write.
fn does_of(written: &[(usize, usize)], runs: &[&HostList]) -> (Vec<Does>, Vec<(usize, usize)>) {
    let mut does = Vec::new();
    // Which step each is. One list's lock at a time: a submission may
    // name a list twice.
    let mut steps = Vec::new();
    for list in runs {
        for (i, step) in list.deferred().copies.iter().enumerate() {
            does.push(match step {
                &Step::Copy(dst, src, len) => Does::Copy {
                    dst,
                    src,
                    len,
                    asked: copy_blocked(written, dst, src, len).is_some(),
                },
                Step::Fill(_, src, len, to) => Does::Fill {
                    src: *src,
                    len: *len,
                    asked: read_blocked(written, *src, *len),
                    to: to.is_some(),
                },
                Step::Texture(staging) => {
                    let (at, len) = staging.memory();
                    Does::Read {
                        from: at,
                        to: at + len,
                        asked: touches(written, at, at + len),
                    }
                }
                &Step::Plane((at, len), _) => Does::Read {
                    from: at,
                    to: at.saturating_add(len),
                    asked: touches(written, at, at.saturating_add(len)),
                },
                &Step::Host(_, (from, to)) if from < to => Does::Read { from, to, asked: false },
                Step::Refresh(shadow, at, len) => Does::Refresh {
                    shadow: Arc::as_ptr(shadow) as usize,
                    from: *at,
                    to: *at + *len,
                },
                Step::Run(_) => Does::Run,
                Step::Placed(p) => Does::Placed { dst: p.dst, src: p.src, len: p.len },
                Step::GpuWrite(..) | Step::Host(..) => continue,
            });
            steps.push((std::ptr::from_ref::<HostList>(list) as usize, i));
        }
    }
    (does, steps)
}

/// With flights in the air: before which of `runs` the submission is cut so
/// that what reads or writes the bytes of a copy at its place in an earlier
/// list ([`BEHIND_PLACED`]) is done on the card in front of a submission of
/// its own, behind that copy.
pub(super) fn cut_for(runs: &[&HostList]) -> Option<usize> {
    if stage() == 0 || !relay_exact() || !placed_order() || runs.len() < 2 {
        return None;
    }
    // (Most submissions have none.)
    let first = runs.iter().position(|l| l.deferred().copies.iter().any(|s| matches!(s, Step::Placed(_))))?;
    if first + 1 == runs.len() {
        return None;
    }
    let written = line().written.clone();
    blocked_by(&written, runs, false)?;
    let (mut does, steps) = does_of(&written, runs);
    if placed_forward() {
        forward(&mut does, &steps);
    }
    let mut behind = None;
    if plan(&does, stage(), true, &mut behind) != Err(BEHIND_PLACED) {
        return None;
    }
    let (placed, reader) = behind?;
    let place = |i: usize| runs.iter().position(|l| std::ptr::from_ref::<HostList>(l) as usize == steps[i].0);
    let cut = place(placed)? + 1;
    (place(reader)? >= cut).then_some(cut)
}

/// Whether every page of `[from, to)` can be read (through the kernel:
/// asking Windows walks the page tables, milliseconds in the title's heap).
/// `known`: pages that could be, of the same submission: its fills' places
/// lie eight to a page, and each was read whole to find out.
fn mapped(from: usize, to: usize, known: &mut HashMap<usize, ()>) -> bool {
    const PAGE: usize = 4096;
    (from / PAGE..to.div_ceil(PAGE)).all(|page| {
        known.contains_key(&page) || {
            let there = read_into((page * PAGE).max(from) as *const u8, &mut [0]);
            if there {
                known.insert(page, ());
            }
            there
        }
    })
}

/// A table by addresses and numbers of ours.
type HashMap<K, V> = std::collections::HashMap<K, V, std::hash::BuildHasherDefault<AddressHash>>;

/// Where the bytes of the fill that is `step` (its list by address, its place
/// in it) go.
fn fill_to(runs: &[&HostList], step: (usize, usize)) -> Option<FillTo> {
    let list = runs.iter().find(|l| std::ptr::from_ref::<HostList>(l) as usize == step.0)?;
    match list.deferred().copies.get(step.1)? {
        Step::Fill(_, _, _, to) => to.clone(),
        _ => None,
    }
}

/// A step done on the card.
struct Op {
    from: (Arc<Shadow>, usize),
    len: usize,
    /// Its place in the buffer between.
    at: u64,
    level: u32,
    to: To,
}

enum To {
    /// A host copy, and the title address.
    Copy(Arc<Shadow>, usize),
    /// A descriptor slot (title heap, slot).
    Slot(usize, u32),
    /// A buffer's beginning.
    Buffer(ID3D12Resource),
    /// [`FillTo::Scratch`]: written straight from the host copy, the slot
    /// left as it is.
    Scratch(ID3D12Resource, u64, usize, u32),
}

/// Records a level of what [`stage`] describes into `list` (open): `reads`
/// are copied into `between` (source, offset in it, offset in `between`,
/// bytes), and `direct` from one buffer straight into another (destination,
/// offset in it, source, offset in it, bytes: [`scratch_card`]), then
/// `writes` out of `between` (destination, offset in it, offset in
/// `between`, bytes). `between` is left readable as constants (and must be
/// so, unless this is the `first` level), the others in the common state,
/// as the submission's lists expect them.
fn record(
    first: bool,
    list: &ID3D12GraphicsCommandList,
    between: &ID3D12Resource,
    reads: &[(&ID3D12Resource, u64, u64, u64)],
    direct: &[(&ID3D12Resource, u64, &ID3D12Resource, u64, u64)],
    writes: &[(&ID3D12Resource, u64, u64, u64)],
) {
    let common = D3D12_RESOURCE_STATE_COMMON;
    let (source, dest) = (D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COPY_DEST);
    let mut sources: Vec<&ID3D12Resource> = Vec::new();
    let mut dests: Vec<&ID3D12Resource> = Vec::new();
    for (all, list) in [(reads, &mut sources), (writes, &mut dests)] {
        for &(buffer, ..) in all {
            if !list.iter().any(|b| b.as_raw() == buffer.as_raw()) {
                list.push(buffer);
            }
        }
    }
    for &(to, _, from, ..) in direct {
        if !sources.iter().any(|b| b.as_raw() == from.as_raw()) {
            sources.push(from);
        }
        if !dests.iter().any(|b| b.as_raw() == to.as_raw()) {
            dests.push(to);
        }
    }
    let both = |b: &ID3D12Resource| dests.iter().any(|d| d.as_raw() == b.as_raw());
    let constants = source | D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER;
    // (A first level of direct copies alone did not use `between`: it is
    // still in the common state.)
    let was = if first && reads.is_empty() && !direct.is_empty() { common } else { dest };
    let mut barriers = vec![transition(between, was, constants)];
    barriers.extend(sources.iter().map(|b| transition(b, source, if both(b) { dest } else { common })));
    let done: Vec<D3D12_RESOURCE_BARRIER> = dests.iter().map(|b| transition(b, dest, common)).collect();
    // SAFETY: an open list; live buffers, and the callers' ranges lie in
    // them. The buffers start in the common state (the list is the first of
    // its call) and are promoted by their first use.
    unsafe {
        if first {
            // What earlier lists' shaders wrote, first.
            list.ResourceBarrier(&[D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
                Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
                Anonymous: D3D12_RESOURCE_BARRIER_0 {
                    UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER {
                        pResource: std::mem::ManuallyDrop::new(None),
                    }),
                },
            }]);
        } else {
            list.ResourceBarrier(&[transition(between, constants, dest)]);
        }
        for &(buffer, offset, at, len) in reads {
            list.CopyBufferRegion(between, at, buffer, offset, len);
        }
        for &(to, at, from, offset, len) in direct {
            list.CopyBufferRegion(to, at, from, offset, len);
        }
        list.ResourceBarrier(&barriers);
        for &(buffer, offset, at, len) in writes {
            list.CopyBufferRegion(buffer, offset, between, at, len);
        }
        if !done.is_empty() {
            list.ResourceBarrier(&done);
        }
    }
}

/// The list in front of a submission's, and its buffer ([`BETWEEN`] bytes).
struct Own {
    list: HostList,
    between: ID3D12Resource,
}

// SAFETY: D3D12 objects are free-threaded, and the list is touched by one
// thread at a time (the submitting one until it is sent, then the one that
// lands it, then nobody until it is taken out of `POOL`).
unsafe impl Send for Own {}

/// Those that have landed: closed, their steps dropped.
static POOL: Mutex<Vec<Own>> = Mutex::new(Vec::new());

/// Since the last frame-rate line: fills and copies done on the card, their
/// bytes, and submissions that waited instead, refused by a check. Then of
/// those refused for [`BEHIND_PLACED`]: how many, the microseconds of the waits
/// that followed, and by where the step in the copy's way stood (ahead of it,
/// behind it in a later list, in its list); the fills [`forward`] made read a
/// copy's source, the submissions done on the card with such fills; the
/// longest of those waits. Then [`scratch_card`]: the fills written straight
/// into their scratch place, the slots made, and the fills given a place the
/// card cannot write with it on ([`scratch_fell_back`]). Then
/// [`placed_landed`]: submissions planned again after the copy-only wait,
/// those taken then, the microseconds of those waits and the longest, how
/// many flights behind the youngest the one waited for stood (summed, and
/// how many summed), those refused again, and copies prepared without the
/// title write after the wait ([`landed_prepared`], must stay 0).
static DONE: [std::sync::atomic::AtomicU64; 23] = [const { std::sync::atomic::AtomicU64::new(0) }; 23];

/// What [`Host::card_steps`] took off a submission: the list that does it,
/// for the submission to run first, and the steps the CPU leaves out (their
/// list by address, their place in it).
pub(super) struct Taken {
    own: Own,
    steps: std::collections::HashSet<(usize, usize), std::hash::BuildHasherDefault<AddressHash>>,
    copied: Vec<(Arc<Shadow>, usize, usize)>,
    /// [`pipeline`]: what is left to record into the list, and the slots
    /// to make, done on the sender ([`Taken::finish`]); `None` once done (at
    /// once with the switch off).
    later: Mutex<Option<Later>>,
}

/// [`pipeline`]: the steps planned for the list, the places read in the
/// buffer between (taken off as each is recorded), the last level, and the
/// bytes of the buffer used.
struct Later {
    ops: Vec<Op>,
    places: HashMap<(usize, usize, usize, u32), u64>,
    levels: u32,
    end: u64,
}

// SAFETY: D3D12 objects (free-threaded) and host copies (shared between
// threads anyway); one thread at a time has it, under `Taken::later`'s lock.
unsafe impl Send for Later {}

impl Taken {
    pub(super) fn list(&self) -> &HostList {
        &self.own.list
    }

    /// Whether step `i` of `list` is done by this.
    pub(super) fn takes(&self, list: &HostList, i: usize) -> bool {
        self.steps.contains(&(std::ptr::from_ref(list) as usize, i))
    }

    fn copied(&self) -> impl Iterator<Item = Writer> {
        self.copied.iter().map(|(shadow, from, to)| Writer {
            shadow: Some(shadow.clone()),
            from: *from,
            to: *to,
            copy: true,
        })
    }

    /// [`pipeline`]: the list recorded and closed and its slots made, if
    /// left for now; before the submission goes on the queue, by whoever
    /// sends it (`on_sender`: the sender). The slots made, `None` if there
    /// was nothing left to do.
    pub(super) fn finish(&self, on_sender: bool) -> Option<u64> {
        let later = self.later.lock().unwrap_or_else(|e| e.into_inner()).take()?;
        let mut spent = crate::timeline::span(if on_sender { "sender: the card-steps list" } else { "steps on the card: the list" });
        Some(finish_own(&self.own, later, on_sender, &mut spent))
    }

    /// Whether the list is closed and its slots made: it may go on the
    /// queue (open, the device is lost; a slot not made, the draw reads
    /// what the translator left there).
    pub(super) fn finished(&self) -> bool {
        self.later.lock().unwrap_or_else(|e| e.into_inner()).is_none()
    }

    /// The submission has run and landed: the list and its buffer are free.
    pub(super) fn landed(self) {
        debug_assert!(self.finished(), "a card-steps list landed that was never closed (VICTORY_PIPELINE=1)");
        // The host copies its steps held go; its commands stay until the
        // next use resets it.
        drop(std::mem::take(&mut *self.own.list.deferred()));
        POOL.lock().unwrap_or_else(|e| e.into_inner()).push(self.own);
    }
}

impl Host {
    /// With flights in the air: if what keeps `runs` from being prepared
    /// now is reads of title memory that can all be done on the card
    /// ([`stage`]), the list that does them. `None` if nothing is in the
    /// way or the old wait is due. Under the submission lock.
    ///
    /// `later` ([`pipeline`]): the list is recorded and closed, and its
    /// slots made, by the sender ([`Taken::finish`]).
    pub(super) fn card_steps(&self, runs: &[&HostList], later: bool) -> Option<Taken> {
        landed_done();
        if stage() == 0 || !relay_exact() {
            return None;
        }
        let (written, copies) = {
            let line = line();
            if line.written.is_empty() {
                return None;
            }
            (line.written.clone(), copies(&line))
        };
        blocked_by(&written, runs, false)?;
        let landed = placed_landed();
        // ([`placed_landed`]: the copies at their place that refuse it.)
        let mut clashing = Vec::new();
        let taken = if copied_read(&copies, runs) {
            Err("a copy done on the card is read through another host copy")
        } else {
            self.take_steps(&written, runs, later, landed.then_some(&mut clashing), true)
        };
        match taken {
            Ok(taken) => taken,
            Err(why) => {
                DONE[3].fetch_add(1, Ordering::Relaxed);
                if why == BEHIND_PLACED {
                    DONE[4].fetch_add(1, Ordering::Relaxed);
                    // [`placed_landed`]: the wait for the copies' own flights
                    // and the plan once more; refused again, as before.
                    if landed
                        && !clashing.is_empty()
                        && let Some(taken) = self.landed_retry(runs, later, &clashing)
                    {
                        return taken;
                    }
                    PLACED_REFUSED.with(|r| r.set(true));
                }
                #[cfg(feature = "diagnostics")]
                refused(why);
                let _ = why;
                None
            }
        }
    }

    /// `clashing` ([`placed_landed`]): refused for [`BEHIND_PLACED`], the
    /// copies at their place that refuse it (destination, source, bytes) are
    /// put there. `first`: not the plan once more after the copy-only wait
    /// (where the step in the copy's way stood is counted for the first).
    fn take_steps(
        &self,
        written: &[(usize, usize)],
        runs: &[&HostList],
        later: bool,
        clashing: Option<&mut Vec<(usize, usize, usize)>>,
        first: bool,
    ) -> Result<Option<Taken>, &'static str> {
        let mut spent = crate::timeline::span("steps on the card: chosen");
        let (mut does, steps) = does_of(written, runs);
        let forwarded = if placed_forward() { forward(&mut does, &steps) } else { 0 };
        let mut behind = None;
        let mut placed: Vec<usize> = Vec::new();
        let planned = plan_all(&does, stage(), placed_order(), &mut behind, clashing.is_some().then_some(&mut placed));
        if planned == Err(BEHIND_PLACED)
            && let Some(clashing) = clashing
        {
            clashing.extend(placed.iter().filter_map(|&p| match does[p] {
                Does::Placed { dst, src, len } => Some((dst, src, len)),
                _ => None,
            }));
        }
        if planned == Err(BEHIND_PLACED) && first {
            // Where the step in the copy's way stands: ahead of it (passed
            // with `VICTORY_PLACED_ORDER`), behind it in a later list (cut
            // there), or in its list (neither).
            let at = match behind {
                None => 6,
                Some((placed, other)) if steps[placed].0 != steps[other].0 => 7,
                Some(_) => 8,
            };
            DONE[at].fetch_add(1, Ordering::Relaxed);
            #[cfg(feature = "diagnostics")]
            if let Some((placed, other)) = behind {
                in_the_way(&does[placed], &does[other]);
            }
        }
        let chosen = planned?;
        if forwarded > 0
            && let Some(why) = unforwardable(&does, &chosen, written, runs)
        {
            return Err(why);
        }
        if chosen.is_empty() {
            return Ok(None);
        }
        spent.next("steps on the card: what holds their bytes");
        let mut writers = {
            let line = line();
            let mut all = writers(&line.line);
            all.extend(line.landing.iter().map(|w| Writer {
                shadow: w.shadow.clone(),
                ..*w
            }));
            all
        };
        let mut ops: Vec<Op> = Vec::with_capacity(chosen.len());
        // The places read (host copy, address, bytes, level): where in the
        // buffer between their bytes are.
        let mut places: HashMap<(usize, usize, usize, u32), u64> = HashMap::default();
        // Some 2,800 fills a frame, of a few hundred places: what holds each
        // is looked for once, as long as no copy is added to the writers.
        let mut held: HashMap<(usize, usize), Arc<Shadow>> = HashMap::default();
        let mut room = HashMap::default();
        let mut end = 0u64;
        for &(i, level) in &chosen {
            let Some(((src, _), (dst, _))) = reads_writes(&does[i]) else {
                continue;
            };
            let (Does::Copy { len, .. } | Does::Fill { len, .. }) = does[i] else {
                continue;
            };
            if len == 0 {
                return Err("nothing to read");
            }
            let from = match held.get(&(src, len)) {
                Some(from) => from.clone(),
                None => {
                    let from = holder(&writers, src, src + len)?;
                    held.insert((src, len), from.clone());
                    from
                }
            };
            // Where a fill's bytes go; [`scratch_card`]: one written straight
            // into its scratch place takes no room in the buffer between.
            let fill = match does[i] {
                Does::Fill { .. } => fill_to(runs, steps[i]),
                _ => None,
            };
            let place = (Arc::as_ptr(&from) as usize, src, len, level);
            let at = match places.get(&place) {
                _ if matches!(fill, Some(FillTo::Scratch(..))) => {
                    if !mapped(src, src + len, &mut room) {
                        return Err("not all of what it reads is mapped");
                    }
                    0
                }
                Some(&at) => at,
                None => {
                    if end + len as u64 > BETWEEN {
                        return Err("too much at once");
                    }
                    if !mapped(src, src + len, &mut room) {
                        return Err("not all of what it reads is mapped");
                    }
                    let at = end;
                    end = (end + len as u64).next_multiple_of(256);
                    places.insert(place, at);
                    at
                }
            };
            let to = match does[i] {
                Does::Copy { .. } => {
                    let to = holder(&writers, dst, dst + len)?;
                    if elsewhere(&does, Arc::as_ptr(&to) as usize, dst, dst + len) {
                        return Err("another host copy of what it writes is read");
                    }
                    if !mapped(dst, dst + len, &mut room) {
                        return Err("not all of what it writes is mapped");
                    }
                    // What the steps behind it read of it is in that host
                    // copy, or nowhere.
                    writers.push(Writer {
                        shadow: Some(to.clone()),
                        from: dst,
                        to: dst + len,
                        copy: true,
                    });
                    held.clear();
                    To::Copy(to, dst)
                }
                _ => match fill {
                    Some(FillTo::Slot(heap, index)) => To::Slot(heap, index),
                    Some(FillTo::Buffer(buffer)) => To::Buffer(buffer),
                    Some(FillTo::Scratch(buffer, offset, heap, index)) => {
                        debug_assert_eq!(offset % 256, 0, "a constant view's scratch place off 256 bytes");
                        To::Scratch(buffer, offset, heap, index)
                    }
                    None => continue,
                },
            };
            ops.push(Op {
                from: (from, src),
                len,
                at,
                level,
                to,
            });
        }
        spent.next("steps on the card: the list");
        let Some(own) = self.own_list() else {
            return Err("no host list or buffer for it");
        };
        // First every refresh, then the writes: the bytes compared with are
        // the title's. (One step for each host copy, over all that is read of
        // it: a flush brings a copy up to date from the first range asked for
        // to the last, whatever the steps.)
        let mut spans: ByCopy<(Arc<Shadow>, usize, usize)> = ByCopy::default();
        for op in &ops {
            let to = match &op.to {
                To::Copy(to, dst) => Some((to, *dst)),
                _ => None,
            };
            for (shadow, at) in std::iter::once((&op.from.0, op.from.1)).chain(to) {
                let span = spans.entry(Arc::as_ptr(shadow) as usize).or_insert_with(|| (shadow.clone(), at, at + op.len));
                (span.1, span.2) = (span.1.min(at), span.2.max(at + op.len));
            }
        }
        for (shadow, from, to) in spans.into_values() {
            shadow.refresh(&own.list, from as u64, (to - from) as u64);
        }
        let mut copied = Vec::new();
        for op in &ops {
            if let To::Copy(to, dst) = &op.to {
                to.gpu_writes(&own.list, *dst as u64, op.len as u64);
                copied.push((to.clone(), *dst, *dst + op.len));
            }
        }
        let copies = ops.iter().filter(|op| matches!(op.to, To::Copy(..))).count();
        DONE[0].fetch_add((ops.len() - copies) as u64, Ordering::Relaxed);
        DONE[1].fetch_add(copies as u64, Ordering::Relaxed);
        DONE[2].fetch_add(ops.iter().map(|op| op.len as u64).sum(), Ordering::Relaxed);
        DONE[9].fetch_add(forwarded, Ordering::Relaxed);
        DONE[10].fetch_add(u64::from(forwarded > 0), Ordering::Relaxed);
        let levels = ops.iter().map(|op| op.level).max().unwrap_or(0);
        let rest = Later { ops, places, levels, end };
        // ([`pipeline`]: the refreshes are all above, on this thread; what
        // is left reads no bytes.)
        let rest = if later {
            Some(rest)
        } else {
            finish_own(&own, rest, false, &mut spent);
            None
        };
        spent.end();
        Ok(Some(Taken {
            own,
            steps: chosen.iter().map(|&(i, _)| steps[i]).collect(),
            copied,
            later: Mutex::new(rest),
        }))
    }

    /// [`placed_landed`]: `runs` were refused for [`BEHIND_PLACED`] by the
    /// copies at their place `clashing` (destination, source, bytes). Waits
    /// until no flight in the air declares their sources or destinations,
    /// then plans once more: what [`Host::card_steps`] gives (`None` in it:
    /// nothing is in the way any more); `None` if refused again, for the old
    /// wait. Under the submission lock, as that.
    fn landed_retry(&self, runs: &[&HostList], later: bool, clashing: &[(usize, usize, usize)]) -> Option<Option<Taken>> {
        DONE[15].fetch_add(1, Ordering::Relaxed);
        let mut ranges = Vec::new();
        join_ranges(&mut ranges, clashing.iter().flat_map(|&(dst, src, len)| [(dst, dst + len), (src, src + len)]));
        let back = standing(&line(), &ranges);
        if let Some(back) = back {
            DONE[19].fetch_add(back as u64, Ordering::Relaxed);
            DONE[20].fetch_add(1, Ordering::Relaxed);
        }
        #[cfg(feature = "diagnostics")]
        refused(LANDED_WAIT);
        let waiting = std::time::Instant::now();
        // (As the old wait, host.rs: what flights declare, and the copies done
        // on the card that have not landed; here of the copies' bytes alone.)
        relay_wait(WHY_READ, |line| {
            !ranges.iter().any(|&(from, to)| touches(&line.written, from, to))
                && !copies(line).iter().any(|w| touches(&ranges, w.from, w.to))
        });
        let us = waiting.elapsed().as_micros() as u64;
        DONE[17].fetch_add(us, Ordering::Relaxed);
        DONE[18].fetch_max(us, Ordering::Relaxed);
        let (written, copied) = {
            let line = line();
            (line.written.clone(), copies(&line))
        };
        let taken = if written.is_empty() || blocked_by(&written, runs, false).is_none() {
            Ok(None)
        } else if copied_read(&copied, runs) {
            Err("a copy done on the card is read through another host copy")
        } else {
            self.take_steps(&written, runs, later, None, false)
        };
        match taken {
            Ok(taken) => {
                DONE[16].fetch_add(1, Ordering::Relaxed);
                LANDED.with(|l| *l.borrow_mut() = clashing.to_vec());
                Some(taken)
            }
            Err(why) => {
                DONE[21].fetch_add(1, Ordering::Relaxed);
                #[cfg(feature = "diagnostics")]
                {
                    *LANDED_WHY.lock().unwrap_or_else(|e| e.into_inner()) = why;
                }
                let _ = why;
                None
            }
        }
    }

    /// A list of ours open for recording, and its buffer.
    fn own_list(&self) -> Option<Own> {
        let pooled = POOL.lock().unwrap_or_else(|e| e.into_inner()).pop();
        if let Some(own) = pooled {
            own.list.reset();
            return Some(own);
        }
        let between = self.uav_buffer(BETWEEN)?;
        name(&between, || "copies of title memory on the card".into());
        let list = self.new_list().ok()?;
        Some(Own { list, between })
    }
}

/// The list's recording by level ([`record`]), its close, and the fills'
/// slots pointed at the buffer between: the end of [`Host::card_steps`]'s
/// work, there (switch off) or on the sender ([`pipeline`], `on_sender`).
/// There the slots are made on that thread alone (no wide workers, whose
/// turn the preparing thread's work takes). The slots made.
fn finish_own(own: &Own, later: Later, on_sender: bool, spent: &mut crate::timeline::Span) -> u64 {
    let Later { ops, mut places, levels, end } = later;
    #[cfg(feature = "diagnostics")]
    own.list.note_op(|| format!("{} copies of title memory done on the card, {end} bytes (VICTORY_CARD_STEPS)", ops.len()));
    let _ = end;
    for level in 0..=levels {
        let mut reads = Vec::new();
        let mut direct = Vec::new();
        let mut writes = Vec::new();
        for op in ops.iter().filter(|op| op.level == level) {
            let len = op.len as u64;
            // ([`scratch_card`]: from the host copy into the place the slot
            // shows, among the level's reads; no place in the buffer between.)
            if let To::Scratch(buffer, offset, ..) = &op.to {
                direct.push((buffer, *offset, &op.from.0.buffer, op.from.0.offset(op.from.1 as u64), len));
                continue;
            }
            let read = (&op.from.0.buffer, op.from.0.offset(op.from.1 as u64), op.at, len);
            // (Each place once.)
            if places.remove(&(Arc::as_ptr(&op.from.0) as usize, op.from.1, op.len, level)).is_some() {
                reads.push(read);
            }
            match &op.to {
                To::Copy(to, dst) => writes.push((&to.buffer, to.offset(*dst as u64), op.at, len)),
                To::Buffer(buffer) => writes.push((buffer, 0, op.at, len)),
                To::Slot(..) | To::Scratch(..) => {}
            }
        }
        record(level == 0, &own.list.list, &own.between, &reads, &direct, &writes);
    }
    own.list.close();
    // SAFETY: a live buffer.
    let gpu = unsafe { own.between.GetGPUVirtualAddress() };
    spent.next(if on_sender { "sender: the card-steps slots" } else { "steps on the card: the slots" });
    // (11,000 slots a frame in a street, two descriptors each: on
    // several threads, a slot always on the same one, in the steps'
    // order.)
    let slots = ops.iter().filter(|op| matches!(op.to, To::Slot(..))).count() as u64;
    let direct = ops.iter().filter(|op| matches!(op.to, To::Scratch(..))).count() as u64;
    DONE[12].fetch_add(direct, Ordering::Relaxed);
    DONE[13].fetch_add(slots, Ordering::Relaxed);
    // ([`scratch_card`]: the slot still keeps the scratch buffer it was made
    // to show when the view was; one made again since would read other bytes.)
    #[cfg(debug_assertions)]
    for op in &ops {
        if let To::Scratch(buffer, offset, heap, index) = &op.to {
            debug_assert!(
                crate::descriptor::slot_keeps(*heap, *index, buffer) != Some(false),
                "slot {index} no longer shows the scratch buffer its fill is written into (offset {offset:#x}, VICTORY_SCRATCH_CARD)"
            );
        }
    }
    // (With fills written straight into their scratch: by the slots left.)
    let many = if direct > 0 { slots as usize } else { ops.len() };
    let parts = if on_sender || many < 256 { 1 } else { 8 };
    // (The buffer alone goes to the workers: the list's deferred state is
    // not for sharing between threads.)
    let between = &own.between;
    if direct == 0 || slots > 0 {
        crate::land::each_under(parts, &|part| {
            // (`VICTORY_RETIRE_BATCH`: what the slots showed before, retired
            // under one lock.)
            let _batch = crate::host::retire_batch();
            for op in &ops {
                if let To::Slot(heap, index) = &op.to
                    && *index as usize / 4 % parts == part
                {
                    // (A heap that is gone: nothing can read the slot.)
                    crate::descriptor::constant_slot(*heap, *index, between, gpu + op.at, op.len as u32);
                }
            }
        });
    }
    #[cfg(feature = "diagnostics")]
    noted(&ops);
    slots
}

/// Diagnostics: the copies and fills done on the card since the last
/// frame-rate line, by bytes, host copy read and host copy written (start
/// and length; zeros for a fill): how many, and the last title addresses.
#[cfg(feature = "diagnostics")]
type Noted = std::collections::HashMap<(usize, (u64, u64), (u64, u64)), (u64, usize, usize)>;
#[cfg(feature = "diagnostics")]
static NOTED: Mutex<Option<Noted>> = Mutex::new(None);

#[cfg(feature = "diagnostics")]
fn noted(ops: &[Op]) {
    let mut noted = NOTED.lock().unwrap_or_else(|e| e.into_inner());
    let noted = noted.get_or_insert_with(Default::default);
    for op in ops {
        let (to, dst) = match &op.to {
            To::Copy(to, dst) => (to.span(), *dst),
            To::Slot(..) | To::Buffer(_) | To::Scratch(..) => ((0, 0), 0),
        };
        let e = noted.entry((op.len, op.from.0.span(), to)).or_default();
        *e = (e.0 + 1, op.from.1, dst);
    }
}

/// Since the last frame-rate line, the submissions refused for
/// [`BEHIND_PLACED`] by the copy at its place (destination, bytes) and the
/// step behind it in its way (what it is, its bytes): how many, and the last
/// copy's source and step's address. Which constant buffers wait so, and
/// whether `VICTORY_PLACED_DIRECT` can take them.
#[cfg(feature = "diagnostics")]
type InTheWay = std::collections::HashMap<(usize, usize, &'static str, usize), (u64, usize, usize)>;
#[cfg(feature = "diagnostics")]
static IN_THE_WAY: Mutex<Option<InTheWay>> = Mutex::new(None);

#[cfg(feature = "diagnostics")]
fn in_the_way(placed: &Does, other: &Does) {
    let Does::Placed { dst, src, len } = *placed else {
        return;
    };
    let (what, at, bytes) = match *other {
        Does::Copy { src: at, len: bytes, .. } => ("copy", at, bytes),
        Does::Fill { src: at, len: bytes, .. } => ("fill", at, bytes),
        Does::Read { from, to, .. } => ("read", from, to.saturating_sub(from)),
        _ => ("step", 0, 0),
    };
    let mut noted = IN_THE_WAY.lock().unwrap_or_else(|e| e.into_inner());
    let e = noted.get_or_insert_with(Default::default).entry((dst, len, what, bytes)).or_default();
    *e = (e.0 + 1, src, at);
}

/// For the frame-rate line.
pub(super) fn log(frames: f64) {
    if stage() == 0 {
        return;
    }
    let raw: Vec<u64> = DONE.iter().map(|d| d.swap(0, Ordering::Relaxed)).collect();
    let d: Vec<f64> = raw.iter().map(|&n| n as f64 / frames).collect();
    let on = |on: bool| if on { "on" } else { "off" };
    // ([`placed_landed`].)
    let back = if raw[20] == 0 { "no".to_string() } else { format!("{:.1}", raw[19] as f64 / raw[20] as f64) };
    #[cfg(feature = "diagnostics")]
    let fell = if raw[21] > 0 {
        format!(" (last: {})", *LANDED_WHY.lock().unwrap_or_else(|e| e.into_inner()))
    } else {
        String::new()
    };
    #[cfg(not(feature = "diagnostics"))]
    let fell = String::new();
    tracing::info!(
        "steps done on the card instead of waiting for flights, per frame (VICTORY_CARD_STEPS={}): {:.2} fills, {:.2} buffer \
         copies, {:.1} KB; {:.2} submissions refused and waited, {:.2} of them for a copy at its place in a list ({:.1} ms \
         waiting for flights after them, the longest {:.1} ms; the step in its way ahead of it {:.2} (VICTORY_PLACED_ORDER \
         {}), behind it in a later list {:.2}, in its list {:.2}); fills that read a copy's source instead of what it wrote \
         (VICTORY_PLACED_FORWARD {}) {:.2}, submissions done on the card with them {:.2}; fills written straight to the \
         slots' scratch (VICTORY_SCRATCH_CARD {}) {:.2}, slots made {:.2}, fills given a scratch place the card cannot \
         write {:.2}; refused for a copy at its place and retried after a copy-only wait {:.2} (taken {:.2}), copy-only \
         wait {:.1} ms a frame (longest {:.1} ms), the waited flight stood {back} flights back (mean), fell back {:.2}{fell}, \
         prepare without the title write {} (VICTORY_PLACED_LANDED {})",
        stage(),
        d[0],
        d[1],
        d[2] / 1024.0,
        d[3],
        d[4],
        d[5] / 1e3,
        raw[11] as f64 / 1e3,
        d[6],
        on(placed_order()),
        d[7],
        d[8],
        on(placed_forward()),
        d[9],
        d[10],
        on(scratch_card()),
        d[12],
        d[13],
        d[14],
        d[15],
        d[16],
        d[17] / 1e3,
        raw[18] as f64 / 1e3,
        d[21],
        raw[22],
        on(placed_landed()),
    );
    #[cfg(feature = "diagnostics")]
    {
        let noted = NOTED.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
        let mut noted: Vec<_> = noted.into_iter().collect();
        noted.sort_unstable_by_key(|(_, e)| std::cmp::Reverse(e.0));
        for ((len, from, to), (n, src, dst)) in noted.into_iter().take(5) {
            let n = n as f64 / frames;
            if to.1 == 0 {
                tracing::info!("done on the card, per frame: {n:.2} fills of {len:#x} bytes from the host copy of {:#x}+{:#x} (last {src:#x})", from.0, from.1);
            } else {
                tracing::info!(
                    "done on the card, per frame: {n:.2} copies of {len:#x} bytes from the host copy of {:#x}+{:#x} (last {src:#x}) \
                     to that of {:#x}+{:#x} (last {dst:#x})",
                    from.0,
                    from.1,
                    to.0,
                    to.1
                );
            }
        }
        let noted = IN_THE_WAY.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
        let mut noted: Vec<_> = noted.into_iter().collect();
        noted.sort_unstable_by_key(|(_, e)| std::cmp::Reverse(e.0));
        for ((dst, len, what, bytes), (n, src, at)) in noted.into_iter().take(3) {
            tracing::info!(
                "refused for a copy at its place, per frame: {:.2}, the copy to {dst:#x}+{len:#x} (last from {src:#x}), \
                 in its way the {what} of {bytes:#x} bytes (last at {at:#x})",
                n as f64 / frames
            );
        }
        super::placed_probe::log();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copy(dst: usize, src: usize, len: usize, asked: bool) -> Does {
        Does::Copy { dst, src, len, asked }
    }

    fn fill(src: usize, len: usize, asked: bool) -> Does {
        Does::Fill { src, len, asked, to: true }
    }

    fn stuck(src: usize, len: usize) -> Does {
        Does::Fill { src, len, asked: false, to: false }
    }

    /// What is done on the card, as (place, level), in stage 2.
    fn planned(does: &[Does]) -> Vec<(usize, u32)> {
        plan(does, 2, true, &mut None).unwrap()
    }

    /// Only what is asked for is taken, all of it, and a step that stands
    /// in none of their ways stays where it is.
    #[test]
    fn steps_apart_from_one_another_are_taken() {
        let does = [
            copy(1000, 5000, 100, false),
            fill(2000, 64, true),
            Does::Refresh { shadow: 1, from: 0, to: 9000 },
            copy(3000, 6000, 100, true),
            fill(1000, 64, false),
            Does::Read { from: 3100, to: 4000, asked: false },
            stuck(3100, 5),
        ];
        assert_eq!(planned(&does), [(1, 0), (3, 0)]);
        // Two fills of the same bytes.
        assert_eq!(plan(&[fill(0, 64, true), fill(32, 64, true)], 1, true, &mut None), Ok(vec![(0, 0), (1, 0)]));
        assert_eq!(plan(&[fill(0, 64, false)], 1, true, &mut None), Ok(vec![]));
        // Ends that touch are apart.
        let does = [
            copy(1000, 5000, 100, true),
            copy(900, 9000, 100, false),
            copy(1100, 9000, 5, false),
            copy(4900, 9000, 100, false),
        ];
        assert_eq!(planned(&does), [(0, 0)]);
    }

    /// What depends on a taken step, or it on it, is taken too, on the level
    /// the order of the steps asks for.
    #[test]
    fn steps_that_depend_on_one_another_are_taken_in_order() {
        let taken = copy(1000, 5000, 100, true);
        // Reads what it writes, behind and ahead of it.
        assert_eq!(planned(&[taken, fill(1099, 64, false)]), [(0, 0), (1, 1)]);
        assert_eq!(planned(&[fill(1099, 64, false), taken]), [(0, 0), (1, 1)]);
        assert_eq!(planned(&[taken, copy(7000, 1050, 10, false)]), [(0, 0), (1, 1)]);
        // Writes what it reads, and what it writes.
        assert_eq!(planned(&[copy(5099, 9000, 1, false), taken]), [(0, 0), (1, 1)]);
        assert_eq!(planned(&[taken, copy(5099, 9000, 1, false)]), [(0, 0), (1, 1)]);
        assert_eq!(planned(&[taken, copy(999, 9000, 2, false)]), [(0, 0), (1, 1)]);
        // The same list twice.
        assert_eq!(planned(&[taken, taken]), [(0, 0), (1, 1)]);
        // A chain, with steps apart from it in between, and two fills of one
        // copy on one level.
        let does = [
            copy(8000, 7000, 50, false),
            taken,
            copy(2000, 1010, 20, false),
            fill(90_000, 10, false),
            fill(2000, 20, false),
            fill(2010, 20, true),
            copy(1000, 2005, 5, false),
            fill(1000, 100, false),
        ];
        assert_eq!(planned(&does), [(1, 0), (2, 1), (4, 2), (5, 2), (6, 2), (7, 3)]);
        // A fill is in nobody's way.
        assert_eq!(planned(&[taken, fill(5000, 100, false)]), [(0, 0)]);
        // A copy ahead that a taken one only shares its source with.
        assert_eq!(planned(&[copy(7000, 5000, 10, false), taken]), [(1, 0)]);
    }

    /// A copy at its place in a list is in the way of what reads or writes its
    /// bytes behind it, not of what did ahead of it.
    #[test]
    fn copies_at_their_place_stand_in_the_way_of_what_is_behind_them() {
        let placed = Does::Placed { dst: 2000, src: 3000, len: 64 };
        let behind = |does: &[Does]| {
            let mut found = None;
            let refused = plan(does, 2, true, &mut found);
            assert!(refused.is_ok() || found.is_some() && refused == Err(BEHIND_PLACED));
            assert_eq!(plan(does, 2, false, &mut None).is_err(), does.len() > 1 && !matches!(does, [_, Does::Fill { src: 5000, .. }]));
            found
        };
        assert_eq!(behind(&[fill(2032, 64, true), placed]), None);
        assert_eq!(behind(&[placed, fill(2032, 64, true)]), Some((0, 1)));
        assert_eq!(behind(&[placed, fill(5000, 64, true)]), None);
        assert_eq!(behind(&[fill(2000, 8, true), placed, fill(2000, 8, true)]), Some((1, 2)));
        // One that writes what it copies from, and one that writes over it.
        assert_eq!(behind(&[copy(3000, 5000, 8, true), placed]), None);
        assert_eq!(behind(&[placed, copy(3000, 5000, 8, true)]), Some((0, 1)));
        assert_eq!(behind(&[copy(2060, 5000, 8, true), placed]), None);
        assert_eq!(behind(&[placed, copy(2060, 5000, 8, true)]), Some((0, 1)));
    }

    /// A fill behind a copy at its place in its list, of bytes the copy wrote
    /// last, reads the copy's source, and is then taken without it; one that
    /// reads more, does not wait, stands in another list, has a copy between
    /// that writes its bytes, or one anywhere that writes the source's, reads
    /// what it read.
    #[test]
    fn fills_behind_a_copy_at_its_place_read_its_source() {
        let placed = Does::Placed { dst: 2000, src: 3000, len: 64 };
        let one = |i: usize| (1usize, i);
        let mut does = [placed, fill(2016, 16, true)];
        assert_eq!(forward(&mut does, &[one(0), one(1)]), 1);
        assert_eq!(does[1], fill(3016, 16, true));
        assert_eq!(planned(&does), [(1, 0)]);
        for (mut does, steps) in [
            (vec![placed, fill(2016, 64, true)], vec![one(0), one(1)]),
            (vec![placed, fill(2016, 16, false)], vec![one(0), one(1)]),
            (vec![placed, fill(2016, 16, true)], vec![one(0), (2, 0)]),
            (vec![placed, copy(2020, 9000, 4, false), fill(2016, 16, true)], vec![one(0), one(1), one(2)]),
            (vec![placed, copy(3020, 9000, 4, false), fill(2016, 16, true)], vec![one(0), one(1), one(2)]),
            (vec![copy(3020, 9000, 4, false), placed, fill(2016, 16, true)], vec![one(0), one(1), one(2)]),
            (vec![Does::Placed { dst: 2000, src: 2032, len: 64 }, fill(2016, 16, true)], vec![one(0), one(1)]),
        ] {
            let before = does.clone();
            assert_eq!(forward(&mut does, &steps), 0, "{before:?}");
            assert_eq!(does, before);
        }
    }

    /// Whatever the steps, done level by level (in a level every read
    /// before every write) they read and leave what they read and leave one
    /// after the other, the CPU's steps ahead of all of them.
    #[test]
    fn levels_do_what_the_order_does() {
        let mut seed = 12345u32;
        let mut random = move |n: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) % n
        };
        let (mut done, mut refused) = (0, 0);
        for _ in 0..4000 {
            let does: Vec<Does> = (0..2 + random(9))
                .map(|_| {
                    let (at, other, len) = (random(60) as usize, random(60) as usize, 1 + random(8) as usize);
                    let asked = random(4) == 0;
                    match random(8) {
                        0..4 => copy(at, other, len, asked),
                        4..6 => fill(at, len, asked),
                        6 => stuck(at, len),
                        _ => Does::Read { from: at, to: at + len, asked: false },
                    }
                })
                .collect();
            let Ok(chosen) = plan(&does, 2, true, &mut None) else {
                refused += 1;
                continue;
            };
            done += 1;
            let start: Vec<u32> = (0..80).collect();
            // One after the other: what each reads, and what is left.
            let mut memory = start.clone();
            let mut wanted = Vec::new();
            for d in &does {
                let (from, to) = match *d {
                    Does::Read { from, to, .. } => (from, to),
                    _ => reads_writes(d).unwrap().0,
                };
                wanted.push(memory[from..to].to_vec());
                if let Does::Copy { dst, src, len, .. } = *d {
                    memory.copy_within(src..src + len, dst);
                }
            }
            // The CPU's, then the card's.
            let mut cpu = start.clone();
            let taken = |i: usize| chosen.iter().any(|c| c.0 == i);
            for (i, d) in does.iter().enumerate().filter(|&(i, _)| !taken(i)) {
                let (from, to) = match *d {
                    Does::Read { from, to, .. } => (from, to),
                    _ => reads_writes(d).unwrap().0,
                };
                assert_eq!(cpu[from..to], wanted[i][..], "step {i} of {does:?}");
                if let Does::Copy { dst, src, len, .. } = *d {
                    cpu.copy_within(src..src + len, dst);
                }
            }
            let mut card = cpu.clone();
            for level in 0..=chosen.iter().map(|c| c.1).max().unwrap_or(0) {
                let of: Vec<usize> = chosen.iter().filter(|c| c.1 == level).map(|c| c.0).collect();
                let before = card.clone();
                for i in of {
                    let ((from, to), (dst, _)) = reads_writes(&does[i]).unwrap();
                    assert_eq!(before[from..to], wanted[i][..], "step {i} of {does:?}: {chosen:?}");
                    if matches!(does[i], Does::Copy { .. }) {
                        card[dst..dst + to - from].copy_from_slice(&before[from..to]);
                    }
                }
            }
            assert_eq!(card, memory, "{does:?}: {chosen:?}");
        }
        assert!(done > 500 && refused > 100, "{done} {refused}");
    }

    /// What cannot be done on the card refuses the lot, where it stands in
    /// the way.
    #[test]
    fn steps_in_the_way_are_refused() {
        let taken = copy(1000, 5000, 100, true);
        assert!(plan(&[taken, Does::Run], 2, true, &mut None).is_err());
        // A texture that itself waits for flights; a fill that cannot be
        // taken but waits.
        assert!(plan(&[taken, Does::Read { from: 1, to: 2, asked: true }], 2, true, &mut None).is_err());
        assert!(plan(&[Does::Fill { src: 1, len: 1, asked: true, to: false }], 2, true, &mut None).is_err());
        // Reads on the CPU of what it writes: behind it, not ahead of it.
        for read in [Does::Read { from: 900, to: 1001, asked: false }, stuck(1050, 3)] {
            assert!(plan(&[taken, read], 2, true, &mut None).is_err(), "{read:?} behind");
            assert_eq!(planned(&[read, taken]), [(1, 0)], "{read:?} ahead");
        }
        // Also of what is taken along.
        assert!(plan(&[taken, copy(3000, 1000, 10, false), stuck(3005, 1)], 2, true, &mut None).is_err());
        // Into itself, and copies without stage 2.
        assert!(plan(&[copy(1000, 1050, 100, true)], 2, true, &mut None).is_err());
        assert!(plan(&[taken], 1, true, &mut None).is_err());
        assert!(plan(&[fill(1000, 4, true), copy(1000, 5000, 100, false)], 1, true, &mut None).is_err());
    }

    #[test]
    fn a_refresh_of_another_host_copy_is_seen() {
        let does = [Does::Refresh { shadow: 7, from: 100, to: 200 }];
        assert!(!elsewhere(&does, 7, 100, 200));
        assert!(elsewhere(&does, 8, 199, 300));
        assert!(!elsewhere(&does, 8, 200, 300));
    }

    /// A value written behind a flight, or a read-back, is in no host copy
    /// before it lands.
    #[test]
    fn what_no_host_copy_holds_is_refused() {
        let writers = [Writer { shadow: None, from: 100, to: 108, copy: false }];
        assert!(holder(&writers, 104, 120).is_err());
    }

    /// Reads are all before writes, between two buffers and within one, and
    /// the buffers are usable in the lists that follow in the same call.
    #[test]
    fn the_card_copies_what_is_recorded() {
        let Some(host) = host() else {
            return; // no host GPU
        };
        let (a, a_data) = host.shared_buffer(1 << 16).unwrap();
        let (b, b_data) = host.shared_buffer(1 << 16).unwrap();
        // SAFETY: mappings of 64 KiB.
        let (a_bytes, b_bytes) =
            unsafe { (std::slice::from_raw_parts_mut(a_data, 1 << 16), std::slice::from_raw_parts_mut(b_data, 1 << 16)) };
        for (i, (x, y)) in a_bytes.iter_mut().zip(b_bytes.iter_mut()).enumerate() {
            (*x, *y) = (i as u8 ^ (i >> 8) as u8, 0xee);
        }
        let was = a_bytes.to_vec();
        let own = host.own_list().unwrap();
        // Within `a` (there and back), from `a` to `b`, and a read alone.
        record(
            true,
            &own.list.list,
            &own.between,
            &[(&a, 33, 0, 100), (&a, 2000, 256, 100), (&a, 5001, 512, 7), (&a, 9, 1024, 4)],
            &[],
            &[(&a, 2000, 0, 100), (&a, 33, 256, 100), (&b, 77, 512, 7)],
        );
        // A level behind it, of what it wrote.
        record(false, &own.list.list, &own.between, &[(&b, 77, 2048, 7)], &[], &[(&b, 1077, 2048, 7)]);
        own.list.close();
        // A list behind it that uses the buffers in other ways.
        let next = host.new_list().unwrap();
        let (out, out_data) = host.shared_buffer(1 << 16).unwrap();
        // SAFETY: an open list; live buffers.
        unsafe {
            next.list.CopyBufferRegion(&out, 0, &own.between, 1024, 4);
            next.list.CopyBufferRegion(&b, 4096, &a, 33, 100);
        }
        next.close();
        host.execute(&[&own.list, &next]);
        // With the debug layer (`VICTORY_D3D12_DEBUG=1`, diagnostics).
        assert_eq!(host.log_messages(), None);
        assert_eq!(a_bytes[2000..2100], was[33..133]);
        assert_eq!(a_bytes[33..133], was[2000..2100]);
        assert_eq!(b_bytes[77..84], was[5001..5008]);
        assert_eq!(b_bytes[1077..1084], was[5001..5008]);
        assert_eq!(b_bytes[4096..4196], was[2000..2100]);
        // SAFETY: a mapping of 64 KiB.
        assert_eq!(unsafe { std::slice::from_raw_parts(out_data, 4) }, &was[9..13]);
        assert!(b_bytes[..77].iter().all(|&x| x == 0xee));
        a_bytes[2000..2100].copy_from_slice(&was[2000..2100]);
        a_bytes[33..133].copy_from_slice(&was[33..133]);
        assert_eq!(a_bytes, &was[..]);
        // As the landing does: its next use records anew.
        POOL.lock().unwrap().push(own);
        let own = host.own_list().unwrap();
        own.list.close();
    }

    /// The whole way, in a process of its own with the relay on:
    /// `VICTORY_RELAY=2 VICTORY_CARD_STEPS=2 cargo test -p victory-gpu --lib
    /// card_steps -- --ignored --test-threads=1`. A flight's list writes
    /// part of what the next submission's copy reads, the title wrote the
    /// rest; the copy is done on the card behind the flight, and a second
    /// one reads what the first wrote. Title memory ends as on the CPU.
    #[test]
    #[ignore = "wants VICTORY_RELAY=2 VICTORY_CARD_STEPS=2 and a process of its own"]
    fn a_copy_behind_a_flight_reads_what_the_flight_wrote() {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, PAGE_READWRITE, VirtualAlloc};
        const LEN: usize = 4 << 20;
        // Without it (`TEST_UNWATCHED=1`) the title's bytes cannot be put in
        // under a flight's writes: the flights that declared them are waited
        // for.
        let write_watch = if std::env::var_os("TEST_UNWATCHED").is_some() { 0 } else { 0x20_0000 };
        let Some(host) = host() else {
            return;
        };
        assert!(relay_exact() && stage() == 2, "set VICTORY_RELAY=2 VICTORY_CARD_STEPS=2");
        // Two title buffers: in the first a copy within it, from it into the
        // second, and back.
        let (title, start) = {
            // SAFETY: memory of our own, never freed.
            let base = unsafe { VirtualAlloc(std::ptr::null(), LEN, MEM_RESERVE | MEM_COMMIT | write_watch, PAGE_READWRITE) }.cast::<u8>();
            assert!(!base.is_null());
            // SAFETY: `LEN` bytes just committed.
            (unsafe { std::slice::from_raw_parts_mut(base, LEN) }, base as usize)
        };
        const HALF: usize = LEN / 2;
        crate::shadow::register(0x1111, start as u64, HALF as u64);
        crate::shadow::register(0x2222, (start + HALF) as u64, HALF as u64);
        let first = crate::shadow::find(start as u64, 64).unwrap();
        let (slow_from, slow_to) = (host.uav_buffer(64 << 20).unwrap(), host.uav_buffer(64 << 20).unwrap());
        let before = DONE[1].load(Ordering::Relaxed);
        let mut lists = Vec::new();
        for round in 0..8usize {
            // The title writes; then a "shader" of a flight writes 300 bytes
            // of what the copy reads, behind some work.
            let seed = |i: usize| (i * 7 + round * 13 + i / 251) as u8;
            for (i, b) in title[4000..6000].iter_mut().enumerate() {
                *b = seed(i);
            }
            let (upload, data) = host.upload_buffer(4096).unwrap();
            for i in 0..300 {
                // SAFETY: inside the mapping.
                unsafe { data.add(i).write(0x80 | (round * 31 + i) as u8) };
            }
            let a = host.new_list().unwrap();
            first.refresh(&a, start as u64, HALF as u64);
            first.gpu_writes(&a, start as u64, HALF as u64);
            // SAFETY: an open list; live buffers.
            unsafe {
                for _ in 0..24 {
                    a.list.CopyBufferRegion(&slow_to, 0, &slow_from, 0, 64 << 20);
                }
                a.list.CopyBufferRegion(&first.buffer, 4500, &upload, 0, 300);
                a.list
                    .ResourceBarrier(&[transition(&first.buffer, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COMMON)]);
            }
            a.close();
            host.execute_own(&a);
            // With the flight in the air, beside what it writes.
            for (i, b) in title[5300..5400].iter_mut().enumerate() {
                *b = seed(1300 + i) ^ 0x5c;
            }
            // Thousands of runs of bytes of its own.
            for b in title[1_700_000..1_708_000].iter_mut().step_by(2) {
                *b = 1 + round as u8;
            }
            // Into the second buffer, and within the first.
            let b = host.new_list().unwrap();
            b.defer_copy((start + HALF + 100) as *mut u8, (start + 4001) as *const u8, 1500);
            b.defer_copy((start + 900_001) as *mut u8, (start + 4400) as *const u8, 777);
            b.defer_copy((start + HALF + 10_000) as *mut u8, (start + 1_700_000) as *const u8, 8000);
            // What depends on them: a copy of the first copy, upload memory
            // filled from that, and the first one's bytes copied over.
            b.defer_copy((start + 1_500_000) as *mut u8, (start + HALF + 600) as *const u8, 700);
            let (staging, staged) = b.upload(host, 4096).unwrap();
            b.defer_fill_buffer(&staging, staged, (start + 1_500_100) as *const u8, 500);
            b.defer_copy((start + HALF + 300) as *mut u8, (start + 8000) as *const u8, 64);
            b.close();
            host.execute_own(&b);
            // What the first wrote, read by the next submission.
            let c = host.new_list().unwrap();
            c.defer_copy((start + 1_200_000) as *mut u8, (start + HALF + 100) as *const u8, 1500);
            c.close();
            let number = host.execute_own(&c);
            settle_now(WHY_SYNC);
            assert!(FINISHED.load(Ordering::Acquire) >= number);
            let wanted: Vec<u8> = (0..2000)
                .map(|i| match i {
                    500..800 => 0x80 | (round * 31 + i - 500) as u8,
                    1300..1400 => seed(i) ^ 0x5c,
                    _ => seed(i),
                })
                .collect();
            assert!(title[4000..6000] == wanted[..], "what the flight wrote, round {round}");
            // (The copy over the first one's bytes came last.)
            let mut over = wanted[1..1501].to_vec();
            over[200..264].fill(0);
            assert!(title[HALF + 100..HALF + 1600] == over[..], "the copy to the other buffer, round {round}");
            assert!(title[1_500_000..1_500_700] == wanted[501..1201], "the copy behind a copy, round {round}");
            // SAFETY: the mapping, which the flight wrote and has landed.
            let staged = unsafe { std::slice::from_raw_parts(staged, 500) };
            assert!(staged == &wanted[601..1101], "the fill behind it, round {round}");
            assert!(title[900_001..900_778] == wanted[400..1177], "the copy within the buffer, round {round}");
            assert!(title[1_200_000..1_201_500] == over[..], "the copy of the copy, round {round}");
            assert!(title[HALF..HALF + 100].iter().all(|&x| x == 0));
            assert!(title[HALF + 1600..HALF + 10_000].iter().all(|&x| x == 0));
            assert!(title[HALF + 18_000..].iter().all(|&x| x == 0));
            let runs = &title[HALF + 10_000..HALF + 18_000];
            assert!(runs.chunks(2).all(|b| b == [1 + round as u8, 0]), "the runs, round {round}");
            a.keep(&upload);
            lists.extend([a, b, c]);
        }
        assert_eq!(host.log_messages(), None);
        let done = DONE[1].load(Ordering::Relaxed) - before;
        eprintln!("{done} of 48 copies were done on the card, {} submissions waited", DONE[3].load(Ordering::Relaxed));
        eprintln!("settles for title memory under shader writes: {}", LATE_STATS[WHY_STALE].load(Ordering::Relaxed));
        assert!(done >= 20, "only {done} copies were done on the card");
    }
}
