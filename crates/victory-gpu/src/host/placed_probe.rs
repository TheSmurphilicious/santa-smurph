//! Diagnostics: what the fills a copy at its place puts on the CPU would read
//! on the card (`VICTORY_PLACED_PROBE=1`; off: nothing).
//!
//! A submission refused for a copy at its place in a list
//! (`card_steps::BEHIND_PLACED`) does all its fills on the CPU after a wait
//! for the flights that declare what they read; a constant view's fill of
//! the copy's destination then reads what `Placed::prepare` put there out of
//! the copy's source in title memory.
//! Done on the card in front of the submission's lists, the fill would read a
//! host copy instead: the source's (`VICTORY_PLACED_FORWARD`, which crashed
//! the title twice) or the destination's. Which is the same as what the CPU
//! read, and when not, why:
//!
//! For up to [`MOST_FILLS`] constant views' fills over a copy's destination
//! in each of the first [`PER_SECOND`] such submissions a second, a list of
//! ours in front of the submission's lists, in the same call, copies the
//! source's and the destination's host copies at the fill's bytes (up to
//! [`MOST_BYTES`]) into a read-back buffer: as they are when card steps
//! would run there (behind the flights, and behind this submission's
//! refreshes, which are done on the CPU before it is sent). After the
//! submission's fills are done its CPU bytes are read out of the fill's
//! upload memory; once the submission has landed ([`FINISHED`]) the three
//! are compared. With each mismatch: whether the title wrote the source's
//! or the destination's bytes since a host copy last took them (the write
//! watch, asked at the refusal), whether another copy of the submission (a
//! title copy, or another copy at its place) writes them, and whether the
//! fill stood ahead of its copy in the list or behind it.
//!
//! And of the wait that follows the refusal: which flight it waits for (the
//! youngest in the air that declares something the submission reads on the
//! CPU, as the relay waits until none does): one that declares a copy's
//! destination (the copy's own flight, a frame before), one that declares a
//! write of a megabyte or more there (the skinning passes over the 174 MB
//! heap), or another.
//!
//! What it changes with the switch on: a list of copies into a read-back
//! buffer ahead of those submissions, reads only (the host copies go back to
//! the common state, as `card_steps::record` leaves them).
//!
//! `VICTORY_PLACED_PROBE=2` ([`others`]): also up to [`MOST_OTHERS`] of the
//! submission's other constant views' fills that flights stop (over no
//! copy's destination), spread over all of them: their own source's host
//! copy is read back the same way and compared with what the CPU read after
//! the wait. These are the fills `VICTORY_PLACED_LANDED` gives to the card
//! once the copy's own flights have landed; equal, the card reads what the
//! CPU did.

use std::sync::Arc;

use super::*;
use crate::shadow::Shadow;

/// The switch (diagnostics builds only).
pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = crate::switch::on("VICTORY_PLACED_PROBE");
        if on {
            tracing::info!(
                "placed probe on (VICTORY_PLACED_PROBE): fills that a copy at its place puts on the CPU are read back from the \
                 card's host copies ahead of their submission"
            );
        }
        on
    })
}

/// [`on`] with `VICTORY_PLACED_PROBE=2`: the other fills are probed too.
fn others() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| on() && std::env::var("VICTORY_PLACED_PROBE").is_ok_and(|v| v == "2"))
}

/// The most fills probed in one submission.
const MOST_FILLS: usize = 64;
/// [`others`]: the most other fills probed in one submission.
const MOST_OTHERS: usize = 64;
/// Where in the read-back buffer the other fills' places begin (one each).
const OTHERS_AT: usize = MOST_FILLS * 2 * SLOT;
/// The most submissions probed in a second.
const PER_SECOND: u32 = 4;
/// The most bytes of a fill compared.
const MOST_BYTES: usize = 0xbd0;
/// A fill's place in the read-back buffer, for each of its two host copies.
const SLOT: usize = 0xc00;
/// The read-back buffer's bytes.
const BUFFER: u64 = (OTHERS_AT + MOST_OTHERS * SLOT) as u64;
/// How often the line is written.
const EVERY: std::time::Duration = std::time::Duration::from_secs(5);

/// What the wait after a refusal waited for ([`Stats::waits`]' places).
const FOR_COPY: usize = 0;
const FOR_WIDE: usize = 1;
const FOR_OTHER: usize = 2;
const FOR_NONE: usize = 3;

/// A list of ours and its read-back buffer.
struct Kept {
    list: HostList,
    buffer: ID3D12Resource,
}

/// Those whose submission has landed, the list closed.
static POOL: Mutex<Vec<Kept>> = Mutex::new(Vec::new());

/// One fill probed.
struct Fill {
    /// Its upload memory (the CPU's bytes), and the title address it reads.
    upload: usize,
    title: usize,
    /// The bytes compared.
    n: usize,
    /// The source's host copy was read back too.
    src: bool,
    /// The write watch, at the refusal: the title wrote the source's bytes,
    /// the destination's, since a host copy last took them.
    wrote_src: bool,
    wrote_dst: bool,
    /// Another copy of the submission writes them.
    other: bool,
    /// Behind its copy in the list (else ahead of it).
    behind: bool,
    /// What the CPU read (`None`: not readable).
    cpu: Option<Vec<u8>>,
}

/// [`others`]: one other fill probed: its upload memory, the title address
/// it reads, the bytes compared, whether its source's host copy was read
/// back, and what the CPU read (`None`: not readable).
struct Other {
    upload: usize,
    title: usize,
    n: usize,
    src: bool,
    cpu: Option<Vec<u8>>,
}

/// A submission probed.
pub(super) struct Probe {
    kept: Option<Kept>,
    fills: Vec<Fill>,
    /// [`others`]: the other fills, and those not sampled.
    others: Vec<Other>,
    others_over: u64,
    /// The host copies read back, alive until the submission has landed.
    shadows: Vec<Arc<Shadow>>,
    /// What the wait waited for (`FOR_`), and how many flights the youngest
    /// that declares a copy's destination stood behind the youngest.
    kind: usize,
    depth: Option<usize>,
    waited_us: u64,
    /// Fills not probed: over a copy's destination in part, past
    /// [`MOST_FILLS`].
    partial: u64,
    over: u64,
    /// Its number ([`FINISHED`]), once its fills are done.
    number: u64,
}

// SAFETY: D3D12 objects are free-threaded; the list is touched by one thread
// at a time (the submitting one until it is sent, then whoever lands it).
unsafe impl Send for Kept {}
// SAFETY: as `Kept`; host copies are shared between threads anyway.
unsafe impl Send for Probe {}

/// Probed submissions whose fills are done, until they have landed.
static PENDING: Mutex<Vec<Probe>> = Mutex::new(Vec::new());

/// The second of the last probe and how many it had.
static RATE: Mutex<(u64, u32)> = Mutex::new((0, 0));

/// Since the last line.
#[derive(Default)]
struct Stats {
    submissions: u64,
    fills: u64,
    partial: u64,
    over: u64,
    no_src: u64,
    unread: u64,
    eq_src: u64,
    eq_dst: u64,
    neither: u64,
    /// Of those that differ from the source's host copy.
    differ: u64,
    wrote_src: u64,
    wrote_dst: u64,
    other: u64,
    ahead: u64,
    behind: u64,
    /// Title address, bytes, first differing byte, and the three values there
    /// (cpu, card source, card destination).
    last: Option<(usize, usize, usize, u8, u8, u8)>,
    /// By what the wait waited for: waits, microseconds, those of 20 ms or more.
    waits: [(u64, u64, u64); 4],
    /// The youngest flight declaring a copy's destination: flights behind the
    /// youngest, summed, and how many.
    depth: (u64, u64),
    /// [`others`]: compared, equal to their source's host copy, not, without
    /// a host copy, the CPU's bytes unreadable, not sampled; the last that
    /// differs (title address, bytes, first differing byte, cpu, card).
    o_fills: u64,
    o_eq: u64,
    o_differ: u64,
    o_no_src: u64,
    o_unread: u64,
    o_over: u64,
    o_last: Option<(usize, usize, usize, u8, u8)>,
    since: Option<std::time::Instant>,
}

static STATS: Mutex<Option<Stats>> = Mutex::new(None);

fn stats<R>(f: impl FnOnce(&mut Stats) -> R) -> R {
    let mut stats = STATS.lock().unwrap_or_else(|e| e.into_inner());
    f(stats.get_or_insert_with(Default::default))
}

/// A copy at its place, as one list holds it: its step, destination, source,
/// bytes, and the destination's host copy.
type Copied = (usize, usize, usize, usize, Arc<Shadow>);

/// With [`on`], for a submission `card_steps` refused for a copy at its place
/// (the old wait comes next): the fills to probe and the list that reads them
/// back, closed, to go first among the submission's lists; `None` if not
/// probed (the switch off, or enough this second).
pub(super) fn choose(host: &Host, runs: &[&HostList]) -> Option<Probe> {
    if !on() {
        return None;
    }
    land();
    {
        let mut rate = RATE.lock().unwrap_or_else(|e| e.into_inner());
        let second = now_ms() / 1000;
        if rate.0 != second {
            *rate = (second, 0);
        }
        if rate.1 >= PER_SECOND {
            return None;
        }
        rate.1 += 1;
    }
    // ([`others`]: what flights declare, as the refusal saw it; and the other
    // constant views' fills that it stops, over no copy of their list.)
    let written = if others() { line().written.clone() } else { Vec::new() };
    let mut candidates: Vec<(usize, usize, usize)> = Vec::new();
    // What the CPU steps read, what title copies write, the copies at their
    // place (list, step, destination, end); and the fills over a copy's
    // destination, with that copy.
    let (mut reads, mut copied, mut dsts) = (Vec::new(), Vec::new(), Vec::new());
    let mut placed_all: Vec<(usize, usize, usize, usize)> = Vec::new();
    let mut chosen: Vec<(Fill, usize, usize, Copied)> = Vec::new();
    let (mut partial, mut over) = (0u64, 0u64);
    for (l, list) in runs.iter().enumerate() {
        let deferred = list.deferred();
        let placed: Vec<Copied> = deferred
            .copies
            .iter()
            .enumerate()
            .filter_map(|(i, step)| match step {
                Step::Placed(p) => Some((i, p.dst, p.src, p.len, p.shadow.clone())),
                _ => None,
            })
            .collect();
        for (i, step) in deferred.copies.iter().enumerate() {
            match step {
                &Step::Copy(dst, src, len) => {
                    copied.push((dst, dst + len));
                    reads.push((src, src + len));
                    reads.push((dst, dst + len));
                }
                &Step::Fill(_, src, len, _) => reads.push((src, src + len)),
                Step::Texture(staging) => {
                    let (at, len) = staging.memory();
                    reads.push((at, at + len));
                }
                &Step::Plane((at, len), _) => reads.push((at, at.saturating_add(len))),
                Step::Placed(p) => {
                    dsts.push((p.dst, p.dst + p.len));
                    placed_all.push((l, i, p.dst, p.dst + p.len));
                }
                _ => {}
            }
            // Constant views' fills alone.
            let Step::Fill(upload, title, len, Some(to)) = step else {
                continue;
            };
            if !matches!(to, super::card_steps::FillTo::Slot(..) | super::card_steps::FillTo::Scratch(..)) || *len == 0 {
                continue;
            }
            let (upload, title, len) = (*upload, *title, *len);
            if !written.is_empty()
                && touches(&written, title, title + len)
                && !placed.iter().any(|c| c.1 < title + len && title < c.1 + c.3)
            {
                candidates.push((upload, title, len));
            }
            let inside = |c: &&Copied| c.1 <= title && title + len <= c.1 + c.3;
            // The last copy ahead of it that wrote all its bytes, else the
            // first behind it.
            let (copy, behind) = match placed.iter().rev().find(|c| c.0 < i && inside(c)) {
                Some(c) => (c, true),
                None => match placed.iter().find(|c| c.0 > i && inside(c)) {
                    Some(c) => (c, false),
                    None => {
                        if placed.iter().any(|c| c.1 < title + len && title < c.1 + c.3) {
                            partial += 1;
                        }
                        continue;
                    }
                },
            };
            if chosen.len() >= MOST_FILLS {
                over += 1;
                continue;
            }
            let n = len.min(MOST_BYTES);
            let at = copy.2 + (title - copy.1);
            let fill = Fill {
                upload,
                title,
                n,
                src: false,
                wrote_src: false,
                wrote_dst: false,
                other: false,
                behind,
                cpu: None,
            };
            chosen.push((fill, l, at, copy.clone()));
        }
    }
    join_ranges(&mut reads, []);
    join_ranges(&mut copied, []);
    join_ranges(&mut dsts, []);
    // ([`others`]: over no copy's destination in any list; spread over all.)
    candidates.retain(|&(_, title, len)| !touches(&dsts, title, title + len));
    let sampled: Vec<(usize, usize, usize)> =
        candidates.iter().step_by(candidates.len().div_ceil(MOST_OTHERS).max(1)).take(MOST_OTHERS).copied().collect();
    let others_over = (candidates.len() - sampled.len()) as u64;
    // Another copy of the submission that writes the fill's bytes or its
    // copy's source there; and the write watch (no list's lock held).
    for (fill, l, at, copy) in &mut chosen {
        let (t, a, n) = (fill.title, *at, fill.n);
        fill.wrote_src = crate::watch::written_since_taken(a, n);
        fill.wrote_dst = crate::watch::written_since_taken(t, n);
        let meets = |(from, to): (usize, usize)| (from < t + n && t < to) || (from < a + n && a < to);
        fill.other = touches(&copied, t, t + n)
            || touches(&copied, a, a + n)
            || placed_all.iter().any(|&(pl, pi, from, to)| (pl, pi) != (*l, copy.0) && meets((from, to)));
    }
    let (kind, depth) = waited_for(&reads, &dsts);
    let mut probe = Probe {
        kept: None,
        fills: Vec::with_capacity(chosen.len()),
        others: Vec::with_capacity(sampled.len()),
        others_over,
        shadows: Vec::new(),
        kind,
        depth,
        waited_us: 0,
        partial,
        over,
        number: 0,
    };
    if chosen.is_empty() && sampled.is_empty() {
        return Some(probe);
    }
    let pooled = POOL.lock().unwrap_or_else(|e| e.into_inner()).pop();
    let kept = match pooled {
        Some(kept) => {
            kept.list.reset();
            kept
        }
        None => {
            let (Some(buffer), Ok(list)) = (host.read_back_buffer(BUFFER), host.new_list()) else {
                return Some(probe);
            };
            name(&buffer, || "placed probe: host copies read back (VICTORY_PLACED_PROBE)".into());
            Kept { list, buffer }
        }
    };
    let list = &kept.list.list;
    let mut sources: Vec<&ID3D12Resource> = Vec::new();
    // SAFETY: an open list of ours, our read-back buffer, live host copies
    // (held until the submission has landed), ranges inside them (checked).
    unsafe {
        // What earlier lists' shaders wrote, first (as `card_steps::record`).
        list.ResourceBarrier(&[D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
            Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER {
                    pResource: std::mem::ManuallyDrop::new(None),
                }),
            },
        }]);
    }
    for (mut fill, _, at, copy) in chosen {
        let k = probe.fills.len();
        let base = (k * 2 * SLOT) as u64;
        let holds = |s: &Arc<Shadow>, address: usize| {
            s.offset_in(address as u64).is_some()
                && s.left(address as u64) >= fill.n as u64
                && s.offset(address as u64) + fill.n as u64 <= s.width()
        };
        let to = copy.4;
        if to.in_place() || !holds(&to, fill.title) {
            continue;
        }
        let from = crate::shadow::peek(at as u64, fill.n as u64).filter(|s| !s.in_place() && holds(s, at));
        // SAFETY: as above.
        unsafe {
            if let Some(from) = &from {
                list.CopyBufferRegion(&kept.buffer, base, &from.buffer, from.offset(at as u64), fill.n as u64);
            }
            list.CopyBufferRegion(&kept.buffer, base + SLOT as u64, &to.buffer, to.offset(fill.title as u64), fill.n as u64);
        }
        fill.src = from.is_some();
        for shadow in from.into_iter().chain([to]) {
            if !probe.shadows.iter().any(|s| Arc::ptr_eq(s, &shadow)) {
                probe.shadows.push(shadow);
            }
        }
        probe.fills.push(fill);
    }
    // ([`others`]: each fill's own source, one place each.)
    for (upload, title, len) in sampled {
        let base = (OTHERS_AT + probe.others.len() * SLOT) as u64;
        let n = len.min(MOST_BYTES);
        let from = crate::shadow::peek(title as u64, n as u64).filter(|s| {
            !s.in_place()
                && s.offset_in(title as u64).is_some()
                && s.left(title as u64) >= n as u64
                && s.offset(title as u64) + n as u64 <= s.width()
        });
        if let Some(from) = &from {
            // SAFETY: as above.
            unsafe { list.CopyBufferRegion(&kept.buffer, base, &from.buffer, from.offset(title as u64), n as u64) };
        }
        let src = from.is_some();
        if let Some(shadow) = from
            && !probe.shadows.iter().any(|s| Arc::ptr_eq(s, &shadow))
        {
            probe.shadows.push(shadow);
        }
        probe.others.push(Other {
            upload,
            title,
            n,
            src,
            cpu: None,
        });
    }
    for shadow in &probe.shadows {
        if !sources.iter().any(|b| b.as_raw() == shadow.buffer.as_raw()) {
            sources.push(&shadow.buffer);
        }
    }
    // Back to the common state, as the submission's lists expect them.
    let done: Vec<D3D12_RESOURCE_BARRIER> =
        sources.iter().map(|b| transition(b, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COMMON)).collect();
    if !done.is_empty() {
        // SAFETY: an open list; the buffers were promoted to copy sources above.
        unsafe { list.ResourceBarrier(&done) };
    }
    kept.list.close();
    probe.kept = Some(kept);
    Some(probe)
}

/// What the wait for a submission that reads `reads` on the CPU waits for:
/// the youngest flight in the air that declares a write there (`FOR_`), and
/// how many flights the youngest that declares one of `dsts` (copies'
/// destinations) stands behind the youngest.
fn waited_for(reads: &[(usize, usize)], dsts: &[(usize, usize)]) -> (usize, Option<usize>) {
    let line = line();
    let flights = line.line.iter().rev().filter_map(|l| match l {
        Late::Run(flight) => Some(flight),
        _ => None,
    });
    let mut kind = None;
    let mut depth = None;
    for (behind, flight) in flights.enumerate() {
        let ranges = flight.back.iter().flat_map(|(_, r)| r.iter().copied()).chain(flight.texture_back_ranges.iter().copied());
        let (mut read, mut wide, mut dst) = (false, false, false);
        for (from, to) in ranges {
            if touches(reads, from, to) {
                read = true;
                wide |= to.saturating_sub(from) >= 1 << 20;
            }
            dst |= touches(dsts, from, to);
        }
        if dst && depth.is_none() {
            depth = Some(behind);
        }
        if read && kind.is_none() {
            kind = Some(if dst {
                FOR_COPY
            } else if wide {
                FOR_WIDE
            } else {
                FOR_OTHER
            });
        }
        if kind.is_some() && depth.is_some() {
            break;
        }
    }
    (kind.unwrap_or(FOR_NONE), depth)
}

impl Probe {
    /// The list to go first among the submission's.
    pub(super) fn list(&self) -> Option<ID3D12CommandList> {
        self.kept.as_ref().and_then(|k| k.list.list.cast().ok())
    }

    /// The wait for flights after the refusal took `spent`.
    pub(super) fn waited(&mut self, spent: std::time::Duration) {
        self.waited_us = spent.as_micros() as u64;
    }

    /// The submission's fills are done (it is `number`): what the CPU read is
    /// taken, and the rest waits for its landing.
    pub(super) fn filled(mut self, number: u64) {
        for fill in &mut self.fills {
            let mut cpu = vec![0u8; fill.n];
            fill.cpu = read_into(fill.upload as *const u8, &mut cpu).then_some(cpu);
        }
        for other in &mut self.others {
            let mut cpu = vec![0u8; other.n];
            other.cpu = read_into(other.upload as *const u8, &mut cpu).then_some(cpu);
        }
        self.number = number;
        stats(|s| {
            s.submissions += 1;
            s.partial += self.partial;
            s.over += self.over;
            s.o_over += self.others_over;
            let w = &mut s.waits[self.kind];
            *w = (w.0 + 1, w.1 + self.waited_us, w.2 + u64::from(self.waited_us >= 20_000));
            if let Some(depth) = self.depth {
                s.depth = (s.depth.0 + depth as u64, s.depth.1 + 1);
            }
        });
        if self.kept.is_none() {
            return;
        }
        PENDING.lock().unwrap_or_else(|e| e.into_inner()).push(self);
    }

    /// Its submission has landed: the read-backs are compared.
    fn land(self) {
        let Probe { kept, fills, others, shadows, .. } = self;
        let Some(kept) = kept else {
            return;
        };
        let mut data = std::ptr::null_mut();
        // SAFETY: our read-back buffer, written by a list that has run.
        let mapped = unsafe { kept.buffer.Map(0, None, Some(&mut data)) }.is_ok() && !data.is_null();
        if mapped {
            // SAFETY: the mapped buffer, `BUFFER` bytes.
            let back = unsafe { std::slice::from_raw_parts(data.cast::<u8>().cast_const(), BUFFER as usize) };
            stats(|s| {
                for (k, fill) in fills.iter().enumerate() {
                    let Some(cpu) = &fill.cpu else {
                        s.unread += 1;
                        continue;
                    };
                    s.fills += 1;
                    let src = &back[k * 2 * SLOT..][..fill.n];
                    let dst = &back[k * 2 * SLOT + SLOT..][..fill.n];
                    if !fill.src {
                        s.no_src += 1;
                        continue;
                    }
                    let (is_src, is_dst) = (cpu.as_slice() == src, cpu.as_slice() == dst);
                    s.eq_src += u64::from(is_src);
                    s.eq_dst += u64::from(is_dst);
                    s.neither += u64::from(!is_src && !is_dst);
                    if is_src {
                        continue;
                    }
                    s.differ += 1;
                    s.wrote_src += u64::from(fill.wrote_src);
                    s.wrote_dst += u64::from(fill.wrote_dst);
                    s.other += u64::from(fill.other);
                    s.behind += u64::from(fill.behind);
                    s.ahead += u64::from(!fill.behind);
                    let at = (0..fill.n).find(|&i| cpu[i] != src[i]).unwrap_or(0);
                    s.last = Some((fill.title, fill.n, at, cpu[at], src[at], dst[at]));
                }
                // ([`others`]: against their own source's host copy.)
                for (k, other) in others.iter().enumerate() {
                    let Some(cpu) = &other.cpu else {
                        s.o_unread += 1;
                        continue;
                    };
                    if !other.src {
                        s.o_no_src += 1;
                        continue;
                    }
                    s.o_fills += 1;
                    let card = &back[OTHERS_AT + k * SLOT..][..other.n];
                    if cpu.as_slice() == card {
                        s.o_eq += 1;
                        continue;
                    }
                    s.o_differ += 1;
                    let at = (0..other.n).find(|&i| cpu[i] != card[i]).unwrap_or(0);
                    s.o_last = Some((other.title, other.n, at, cpu[at], card[at]));
                }
            });
            // SAFETY: mapped above.
            unsafe { kept.buffer.Unmap(0, None) };
        }
        drop(shadows);
        POOL.lock().unwrap_or_else(|e| e.into_inner()).push(kept);
    }
}

/// The probed submissions that have landed are compared.
fn land() {
    let finished = FINISHED.load(Ordering::Acquire);
    let due: Vec<Probe> = {
        let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
        if pending.iter().all(|p| p.number > finished) {
            return;
        }
        let (due, rest): (Vec<Probe>, Vec<Probe>) = std::mem::take(&mut *pending).into_iter().partition(|p| p.number <= finished);
        *pending = rest;
        due
    };
    for probe in due {
        probe.land();
    }
}

/// For the frame-rate line (`card_steps::log`): every [`EVERY`], the line.
pub(super) fn log() {
    if !on() {
        return;
    }
    land();
    let s = {
        let mut stats = STATS.lock().unwrap_or_else(|e| e.into_inner());
        let s = stats.get_or_insert_with(Default::default);
        let since = *s.since.get_or_insert_with(std::time::Instant::now);
        if since.elapsed() < EVERY {
            return;
        }
        std::mem::replace(s, Stats { since: Some(std::time::Instant::now()), ..Default::default() })
    };
    let last = match s.last {
        Some((title, n, at, cpu, src, dst)) => format!(
            "last mismatch at {title:#x} size {n:#x} (first differing byte at +{at:#x}: cpu {cpu:02x} card-src {src:02x} card-dst {dst:02x})"
        ),
        None => "no mismatch".into(),
    };
    let wait = |k: usize| {
        let (n, us, long) = s.waits[k];
        format!("{n} ({:.1} ms, {long} of 20 ms or more)", us as f64 / 1e3)
    };
    let depth = if s.depth.1 == 0 { "none".into() } else { format!("{:.1}", s.depth.0 as f64 / s.depth.1 as f64) };
    // ([`others`].)
    let others = if others() {
        let last = match s.o_last {
            Some((title, n, at, cpu, card)) => format!(
                "last mismatch at {title:#x} size {n:#x} (first differing byte at +{at:#x}: cpu {cpu:02x} card-src {card:02x})"
            ),
            None => "no mismatch".into(),
        };
        format!(
            "; other fills the wait was for, over no copy's destination (VICTORY_PLACED_PROBE=2): probed {}, CPU==CARD-SRC {}, \
             differ {} (not probed: {} past {MOST_OTHERS} a submission, {} the CPU's bytes unreadable, {} without a source host \
             copy); {last}",
            s.o_fills, s.o_eq, s.o_differ, s.o_over, s.o_unread, s.o_no_src
        )
    } else {
        String::new()
    };
    tracing::info!(
        "placed probe (VICTORY_PLACED_PROBE): {} refused submissions, fills probed {} (not probed: {} partly over a copy's \
         destination, {} past {MOST_FILLS} a submission, {} the CPU's bytes unreadable; {} without a source host copy, compared \
         with nothing); CPU==CARD-SRC {}, CPU==CARD-DST {}, neither {}; of the {} that differ from CARD-SRC: title wrote src on \
         the CPU since its host copy took it {}, wrote dst {}, another copy of the submission writes them {}, fill ahead of its \
         copy in the list {} / behind {}; {last}; the flight the wait waited for (the youngest in the air declaring what the \
         submission reads on the CPU): one declaring a copy's destination {}, a write of 1 MiB or more {}, another {}, none \
         {}; the youngest declaring a copy's destination stood {depth} flights behind the youngest{others}",
        s.submissions,
        s.fills - s.no_src,
        s.partial,
        s.over,
        s.unread,
        s.no_src,
        s.eq_src,
        s.eq_dst,
        s.neither,
        s.differ,
        s.wrote_src,
        s.wrote_dst,
        s.other,
        s.ahead,
        s.behind,
        wait(FOR_COPY),
        wait(FOR_WIDE),
        wait(FOR_OTHER),
        wait(FOR_NONE),
    );
}
