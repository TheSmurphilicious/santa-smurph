//! Submissions prepared and sent by a thread of ours, in order, instead of by
//! the thread of the title that submits them (`VICTORY_ASYNC_SUBMIT=1`).
//!
//! The idea and the argument are fxceless/victory-fork's, commit f85101b6
//! (GPL-3.0-or-later, as this): a profile had the title's render thread inside
//! `queue::execute` for 202 of 292 ms of a frame while its recording threads
//! and the card stood idle, and the title does nothing with the result of that
//! work: it only has to be done before the lists run, in order. (Here, at
//! 77-79 ms a frame: 58 ms of it in the submit calls, the card idle for 37 ms
//! behind them.) What differs from that commit: one line for all queues, kept
//! in the order of the title's calls; the present stands in it too; nobody but
//! our thread runs what is in it.
//!
//! With the switch a submission's lists are taken from the title's lists (as
//! they are for every flight, `crate::list::detach`) and put in the [`Lane`],
//! with what they wait for, the queues' fence waits and signals, and the
//! presents. [`Lane::serve`], on a thread of ours, takes from it whatever is
//! free to run, the oldest first; within a queue the order is the title's,
//! always. What tells the title that work is done (fence values,
//! bottom-of-pipe writes) is told by the flights as before, when the card has
//! run them: later than the title's call by more than before, never earlier.
//!
//! What the title may do between its submit call and the moment our thread
//! prepares the lists, and why that is all right:
//!
//! - Reset or release the lists and allocators: their host sides, upload
//!   memory and draw state were taken out of them.
//! - Write upload memory, descriptors, constants for later lists: those of
//!   lists submitted are the card's to read until a fence behind them is
//!   reached, on the console as here; no fence behind them is reached before
//!   the lists have run ([`signal`] goes into the line behind them).
//! - Signal, wait, present on the queue: in the line behind them.
//! - Write a fence or a value in memory by the CPU: at once; our thread looks
//!   at what it stands at again ([`wake`], and every millisecond).
//! - Map pages (`CopyPageMappingsBatchX`): at once, as before, where the lists
//!   on the card may be reading them too; the bytes of uploads were read when
//!   the lists were recorded.
//! - Ask for something that has to see earlier submissions done (a read-back,
//!   a fence waited for without an event): [`drain`] first.
//! - Release a texture or a view's memory: what is retired waits for what is
//!   in the line too ([`queued`]).
//!
//! The line is bounded: a present returns when the one before it was shown
//! ([`frames_most`]), and a submission when at most [`runs_most`] are in the
//! line.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use super::This;

/// One thing in the line: what it stands at, if it does, and what it does.
pub(super) trait Work: Send {
    /// What has to be met before it goes.
    type Ask;
    fn ask(&self) -> Option<Self::Ask>;
    fn met(ask: &Self::Ask) -> bool;
    /// Whether it is a present: everything before it goes first, met or not.
    fn shows(&self) -> bool;
    /// Whether it is a submission.
    fn runs(&self) -> bool;
    /// Whether it stands for other work, which takes its place in the line
    /// once it is free to go ([`Work::unfold`]).
    fn folded(&self) -> bool {
        false
    }
    fn unfold(self) -> Vec<Self>
    where
        Self: Sized,
    {
        vec![self]
    }
    /// Waits until a folded one is free to go.
    fn settle(_: &Self::Ask) {}
    /// Takes `next`, what its queue was given behind it, along to be done with
    /// it; or gives it back. Whether it is a submission that was taken.
    fn take_along(&mut self, next: Self) -> Result<bool, Self>
    where
        Self: Sized,
    {
        Err(next)
    }
    /// Does it. `forced`: its wait was not met.
    fn go(self, forced: bool);
}

struct Entry<W> {
    number: u64,
    queue: usize,
    what: W,
}

struct State<W> {
    /// In the order of the title's calls, whatever queue they were made on.
    items: VecDeque<Entry<W>>,
    /// The number the next entry gets.
    next: u64,
    /// The queue whose entry is being done now (it is no longer in `items`;
    /// what that queue is given stays behind it all the same).
    running: Option<usize>,
    /// Times a look at the line was asked for, and the last of them that a
    /// whole look has followed.
    asked: u64,
    served: u64,
    /// Presents and submissions in the line or being done.
    presents: usize,
    runs: usize,
}

/// See the module's text.
pub(super) struct Lane<W: Work> {
    state: Mutex<State<W>>,
    /// Something to look at.
    work: Condvar,
    /// Something was done, or a look at the line ended.
    moved: Condvar,
    /// D5: what the last look found nothing free to run for ([`IDLE`]).
    why: AtomicUsize,
}

impl<W: Work> Lane<W> {
    pub(super) const fn new() -> Self {
        Lane {
            state: Mutex::new(State {
                items: VecDeque::new(),
                next: 0,
                running: None,
                asked: 0,
                served: 0,
                presents: 0,
                runs: 0,
            }),
            work: Condvar::new(),
            moved: Condvar::new(),
            why: AtomicUsize::new(EMPTY),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State<W>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn put(state: &mut State<W>, queue: usize, what: W) {
        state.presents += usize::from(what.shows());
        state.runs += usize::from(what.runs());
        let number = state.next;
        state.next += 1;
        state.items.push_back(Entry { number, queue, what });
    }

    /// Adds to the end of the line, and has it looked at.
    pub(super) fn push(&self, queue: usize, what: impl IntoIterator<Item = W>) {
        let mut state = self.lock();
        for what in what {
            Self::put(&mut state, queue, what);
        }
        state.asked += 1;
        drop(state);
        self.work.notify_one();
    }

    /// Adds `what` if `queue` has anything in the line or being done (or
    /// `always`); else does `now`, with nothing of the queue's able to come
    /// in between.
    pub(super) fn push_behind(&self, queue: usize, always: bool, what: W, now: impl FnOnce()) {
        let mut state = self.lock();
        if always || state.running == Some(queue) || state.items.iter().any(|e| e.queue == queue) {
            Self::put(&mut state, queue, what);
        } else {
            now();
        }
        state.asked += 1;
        drop(state);
        self.work.notify_one();
    }

    /// Has the line looked at: something an entry stands at may have moved.
    pub(super) fn wake(&self) {
        let mut state = self.lock();
        if state.items.is_empty() {
            return;
        }
        state.asked += 1;
        drop(state);
        self.work.notify_one();
    }

    /// Waits until everything in the line that is free to run has been done
    /// (what comes in after this call may not be).
    pub(super) fn drain(&self) {
        let folded: Vec<W::Ask> =
            self.lock().items.iter().filter(|e| e.what.folded()).filter_map(|e| e.what.ask()).collect();
        folded.iter().for_each(W::settle);
        let mut state = self.lock();
        if state.items.is_empty() && state.running.is_none() {
            return;
        }
        state.asked += 1;
        let ticket = state.asked;
        self.work.notify_one();
        while state.served < ticket {
            state = self.moved.wait(state).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// Waits until at most `most` presents are in the line.
    pub(super) fn wait_presents(&self, most: usize) {
        let mut state = self.lock();
        while state.presents > most {
            state = self.moved.wait(state).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// Waits until at most `most` submissions are in the line, or what is
    /// left of it stands at something.
    pub(super) fn wait_runs(&self, most: usize) {
        let mut state = self.lock();
        while state.runs > most && state.served < state.asked {
            state = self.moved.wait(state).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// Looks at the line for as long as the process runs.
    fn serve(&self) -> ! {
        loop {
            let (asked, limit) = {
                let mut state = self.lock();
                // D5: what the time until the next look is spent at.
                let why = if state.items.is_empty() { EMPTY } else { self.why.load(Relaxed) };
                let idle = Instant::now();
                while state.asked == state.served {
                    if state.items.is_empty() {
                        state = self.work.wait(state).unwrap_or_else(|e| e.into_inner());
                    } else {
                        // It stands at something the CPU may write without
                        // a call of ours.
                        let (back, out) =
                            self.work.wait_timeout(state, Duration::from_millis(1)).unwrap_or_else(|e| e.into_inner());
                        state = back;
                        if out.timed_out() {
                            break;
                        }
                    }
                }
                IDLE[why].fetch_add(idle.elapsed().as_micros() as u64, Relaxed);
                (state.asked, state.next)
            };
            self.look(limit);
            let mut state = self.lock();
            state.served = state.served.max(asked);
            drop(state);
            self.moved.notify_all();
        }
    }

    /// Does what is free to run of the entries before number `limit`.
    pub(super) fn look(&self, limit: u64) {
        while self.step(limit) {}
    }

    /// The parts of `entry`, which stands for them, in place `at`.
    fn unfold(state: &mut State<W>, at: usize, entry: Entry<W>) {
        let began = Instant::now();
        let (number, queue, runs) = (entry.number, entry.queue, usize::from(entry.what.runs()));
        let parts = entry.what.unfold();
        state.runs -= runs;
        state.runs += parts.iter().filter(|p| p.runs()).count();
        for (i, what) in parts.into_iter().enumerate() {
            state.items.insert(at + i, Entry { number, queue, what });
        }
        IDLE[UNFOLDING].fetch_add(began.elapsed().as_micros() as u64, Relaxed);
    }

    /// Does one entry: the oldest that is the first of its queue and free to
    /// run. Whether there was one. Only one thread calls this.
    fn step(&self, limit: u64) -> bool {
        // Each queue's first entry, oldest first.
        let mut heads: Vec<(u64, usize, Option<W::Ask>, bool)> = Vec::new();
        // Whether one of them stands for others not known yet.
        let mut folded = false;
        {
            let state = self.lock();
            for e in state.items.iter().take_while(|e| e.number < limit) {
                if !heads.iter().any(|h| h.1 == e.queue) {
                    heads.push((e.number, e.queue, e.what.ask(), e.what.shows()));
                    folded |= e.what.folded();
                }
            }
        }
        let Some(&(first, ..)) = heads.first() else {
            self.why.store(EMPTY, Relaxed);
            return false;
        };
        let ready = heads.iter().find(|(number, _, ask, shows)| match ask {
            Some(ask) => W::met(ask),
            // A present comes behind everything given before it.
            None => !shows || *number == first || !super::forces(),
        });
        let (number, forced) = match ready {
            Some(head) => (head.0, false),
            None => {
                // Nothing is free to run. With a present in the line the
                // oldest goes on regardless: a wait is not kept across
                // frames (`super::present`). (Not while there is work whose
                // parts are not known: it may be what is waited for.)
                if folded {
                    self.why.store(LISTS, Relaxed);
                    return false;
                }
                let state = self.lock();
                if !super::forces() || !state.items.iter().any(|e| e.number < limit && e.what.shows()) {
                    self.why.store(WAITS, Relaxed);
                    return false;
                }
                (first, true)
            }
        };
        let mut entry = {
            let mut state = self.lock();
            let Some(at) = state.items.iter().position(|e| e.number == number) else {
                return false;
            };
            let Some(entry) = state.items.remove(at) else {
                return false;
            };
            state.running = Some(entry.queue);
            entry
        };
        let (shows, mut runs) = (entry.what.shows(), usize::from(entry.what.runs()));
        if entry.what.folded() {
            // Its parts take its place: behind everything before it, before
            // everything after it (they share its number; the first of them
            // is found first).
            let mut state = self.lock();
            state.running = None;
            let at = state.items.iter().position(|e| e.number > entry.number).unwrap_or(state.items.len());
            Self::unfold(&mut state, at, entry);
            drop(state);
            self.moved.notify_all();
            return true;
        }
        // What follows it in its queue, if that can go with it. (Nobody else
        // takes anything out, and what comes in goes to the end.) With
        // [`past_look`] also what came in after the look began.
        let past = past_look();
        while runs > 0 && !forced {
            let next = {
                let mut state = self.lock();
                let at = state.items.iter().position(|e| e.queue == entry.queue && (past || e.number < limit));
                at.and_then(|at| Some((at, state.items.remove(at)?)))
            };
            let Some((at, next)) = next else {
                // (Diagnostics: whether more of its queue came in after the
                // look began.)
                #[cfg(feature = "diagnostics")]
                {
                    broke(NOTHING);
                    if self.lock().items.iter().any(|e| e.queue == entry.queue) {
                        broke(LATER);
                    }
                }
                break;
            };
            // (Back where it was: parts of one submission share a number.)
            if next.what.folded() {
                let free = next.what.ask().is_none_or(|ask| W::met(&ask));
                let mut state = self.lock();
                if free {
                    Self::unfold(&mut state, at, next);
                    continue;
                }
                state.items.insert(at, next);
                broke(TRANSLATING);
                break;
            }
            let Entry { number, queue, what } = next;
            match entry.what.take_along(what) {
                Ok(run) => runs += usize::from(run),
                Err(what) => {
                    self.lock().items.insert(at, Entry { number, queue, what });
                    break;
                }
            }
        }
        entry.what.go(forced);
        {
            let mut state = self.lock();
            state.running = None;
            state.presents -= usize::from(shows);
            state.runs -= runs;
        }
        self.moved.notify_all();
        true
    }
}

/// D5, microseconds since the last frame-rate line
/// that the thread of ours stood at an empty line, at lists still being
/// translated (a submission whose parts are not known yet), at fence or
/// memory-value waits, and that it took unfolding translated submissions
/// (with the line locked). What it worked ([`Work::go`]) is apart.
static IDLE: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
const EMPTY: usize = 0;
const LISTS: usize = 1;
const WAITS: usize = 2;
const UNFOLDING: usize = 3;

type Recordings = std::sync::Arc<[std::sync::Arc<crate::list::thin::Recording>]>;

/// What the title's queues put in the line.
enum Job {
    /// The queue waits for the fence (its address) to reach the value.
    Wait(usize, u64),
    /// A part of a submission waits for a memory value.
    Value(crate::list::ValueWait),
    /// A submission, or a part of one: the lists' host sides and the order
    /// they run in.
    Run(usize, Vec<crate::list::Detached>, Vec<usize>),
    /// A submission whose lists are being translated ([`crate::list::thin`]):
    /// the parts of it are known when they are.
    Lists(usize, Recordings),
    /// Parts taken along with a submission ([`crate::host::joins`]): where they
    /// begin in the order, and the signals given behind them.
    Joined(usize, Vec<crate::list::Detached>, Vec<usize>, Vec<usize>, Vec<(usize, u64)>),
    /// A signal of the queue's.
    Signal(usize, u64),
    /// A frame is shown: the base texture (and optional overlay plane) and the states their lists leave them in.
    Present(
        Option<(std::sync::Arc<crate::resource::HostTexture>, u32)>,
        Option<(std::sync::Arc<crate::resource::HostTexture>, u32)>,
        super::Shown,
    ),
}

// SAFETY: D3D12 objects are free-threaded; a job is touched by whoever put it
// in the line and then, once it is taken out, by our thread alone (the flights
// it becomes are handed to other threads the same way).
unsafe impl Send for Job {}

enum Ask {
    Wait(usize, u64),
    Value(crate::list::ValueWait),
    Lists(Recordings),
}

impl Work for Job {
    type Ask = Ask;

    fn ask(&self) -> Option<Ask> {
        match self {
            &Job::Wait(fence, value) => Some(Ask::Wait(fence, value)),
            Job::Value(wait) => Some(Ask::Value(*wait)),
            Job::Lists(_, lists) => Some(Ask::Lists(lists.clone())),
            _ => None,
        }
    }

    fn folded(&self) -> bool {
        matches!(self, Job::Lists(..))
    }

    fn unfold(self) -> Vec<Self> {
        let Job::Lists(queue, recordings) = self else {
            return vec![self];
        };
        let lists: Vec<This> = recordings.iter().map(|r| r.back()).collect();
        let jobs = jobs_of(queue as This, &lists);
        // It stood for one submission not begun.
        let runs = jobs.iter().filter(|j| j.runs()).count() as u64;
        QUEUED.fetch_add(runs, Relaxed);
        QUEUED.fetch_sub(1, Relaxed);
        STATS[RUNS].fetch_add(runs, Relaxed);
        jobs
    }

    fn settle(ask: &Ask) {
        if let Ask::Lists(recordings) = ask {
            recordings.iter().for_each(|r| r.wait());
        }
    }

    fn met(ask: &Ask) -> bool {
        match ask {
            &Ask::Wait(fence, value) => crate::fence::completed(fence as This) >= value,
            Ask::Value(wait) => super::value_met(wait),
            Ask::Lists(recordings) => recordings.iter().all(|r| r.done()),
        }
    }

    fn shows(&self) -> bool {
        matches!(self, Job::Present(..))
    }

    fn runs(&self) -> bool {
        matches!(self, Job::Run(..) | Job::Joined(..) | Job::Lists(..))
    }

    fn take_along(&mut self, next: Job) -> Result<bool, Job> {
        let (most, most_lists) = crate::host::joins();
        if most < 2 {
            broke(PARTS);
            return Err(next);
        }
        // Nothing but waits and signals that a submission may follow.
        let (count, lists, signals) = match self {
            Job::Run(_, lists, order) => (1, (&*lists, &*order), &[][..]),
            Job::Joined(_, lists, order, parts, signals) => (1 + parts.len(), (&*lists, &*order), &signals[..]),
            _ => return Err(next),
        };
        let hosts = || lists.1.iter().map(|&i| lists.0[i].host());
        match &next {
            Job::Value(wait) => {
                let known = if wait.met() { Some(true) } else { crate::host::late_met_known(wait) };
                if known != Some(true) && !hosts().any(|list| crate::host::will_meet(list, wait)) {
                    broke(VALUE);
                    if known.is_none() {
                        broke(VALUE_UNSURE);
                    }
                    return Err(next);
                }
            }
            &Job::Wait(fence, value) => {
                if crate::fence::completed(fence as This) < value && !signals.iter().any(|&(f, v)| f == fence && v >= value) {
                    broke(FENCE);
                    return Err(next);
                }
            }
            Job::Signal(..) => {}
            Job::Run(_, more, order) => {
                let runs: Vec<&crate::host::HostList> = order.iter().map(|&i| more[i].host()).collect();
                let over = lists.1.len() + runs.len() > most_lists;
                if count >= most {
                    broke(PARTS);
                    // (Diagnostics: what a higher cap would have done.)
                    #[cfg(feature = "diagnostics")]
                    if over {
                        broke(PARTS_LISTS);
                    } else if join_log() && crate::host::join_break(hosts(), &runs).is_none() {
                        broke(PARTS_FREE);
                    }
                    return Err(next);
                }
                if over {
                    broke(LISTS_CAP);
                    return Err(next);
                }
                if let Some(why) = crate::host::join_break(hosts(), &runs) {
                    broke(STEP + why);
                    return Err(next);
                }
            }
            Job::Present(..) => {
                broke(PRESENT);
                return Err(next);
            }
            Job::Joined(..) | Job::Lists(..) => return Err(next),
        }
        let taken = std::mem::replace(self, Job::Wait(0, 0));
        let (queue, mut lists, mut order, mut parts, mut signals) = match taken {
            Job::Run(queue, lists, order) => (queue, lists, order, Vec::new(), Vec::new()),
            Job::Joined(queue, lists, order, parts, signals) => (queue, lists, order, parts, signals),
            other => {
                *self = other;
                return Err(next);
            }
        };
        let run = matches!(next, Job::Run(..));
        match next {
            Job::Run(_, more, then) => {
                parts.push(order.len());
                order.extend(then.into_iter().map(|i| i + lists.len()));
                lists.extend(more);
                STATS[JOINED].fetch_add(1, Relaxed);
            }
            Job::Signal(fence, value) => signals.push((fence, value)),
            _ => {}
        }
        *self = Job::Joined(queue, lists, order, parts, signals);
        Ok(run)
    }

    fn go(self, forced: bool) {
        let began = Instant::now();
        let _doing = crate::timeline::span(match self {
            Job::Run(..) => "the line: a submission",
            Job::Joined(..) => "the line: submissions joined",
            Job::Present(..) => "the line: a present",
            Job::Signal(..) => "the line: a signal",
            _ => "the line: a wait that is met",
        });
        if forced {
            STATS[FORCED].fetch_add(1, Relaxed);
            #[cfg(feature = "diagnostics")]
            crate::copystat::add(crate::copystat::C::Forced, 1);
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| tracing::warn!("a queue still stood at a wait at a present: it was not met"));
        }
        match self {
            // (A folded one is unfolded, never done.)
            Job::Wait(..) | Job::Value(..) | Job::Lists(..) => {}
            Job::Run(queue, lists, order) => {
                let _ = queue;
                #[cfg(feature = "diagnostics")]
                crate::capture::op(queue, || format!("RUN submission of {} lists (its thread's)", order.len()));
                #[cfg(feature = "diagnostics")]
                if latency::on() {
                    latency::ran();
                }
                sent(order.len());
                match crate::host::host() {
                    Some(host) => host.execute_late(lists, order),
                    None => drop(lists),
                }
                QUEUED.fetch_sub(1, Relaxed);
            }
            Job::Joined(queue, lists, order, parts, signals) => {
                let _ = queue;
                #[cfg(feature = "diagnostics")]
                crate::capture::op(queue, || {
                    format!("RUN {} parts of submissions in one, {} lists (its thread's)", 1 + parts.len(), order.len())
                });
                #[cfg(feature = "diagnostics")]
                if latency::on() {
                    latency::ran();
                }
                sent(order.len());
                match crate::host::host() {
                    Some(host) => host.execute_parts(lists, order, &parts),
                    None => drop(lists),
                }
                // (A part that had no list is one all the same.)
                QUEUED.fetch_sub(1 + parts.len() as u64, Relaxed);
                for (fence, value) in signals {
                    if !crate::host::late_signal(fence, value) {
                        crate::fence::set(fence as This, value);
                    }
                }
            }
            Job::Signal(fence, value) => {
                if !crate::host::late_signal(fence, value) {
                    crate::fence::set(fence as This, value);
                }
            }
            Job::Present(texture, overlay, shown) => {
                // D4 (`VICTORY_LATENCY_PROBE`): at the head of the line.
                #[cfg(feature = "diagnostics")]
                let probe = latency::on().then(latency::at_head);
                if let Some((texture, state)) = texture {
                    // (Where its lists were not translated when the title
                    // presented: the state they left it in.)
                    let state = if state == u32::MAX { texture.state.load(Relaxed) } else { state };
                    let over = overlay.as_ref().map(|(ov, ov_state)| {
                        let st = if *ov_state == u32::MAX { ov.state.load(Relaxed) } else { *ov_state };
                        (&ov.texture, st)
                    });
                    super::show_planes(&texture.texture, state, over, shown);
                }
                #[cfg(feature = "diagnostics")]
                if let Some(called) = probe {
                    latency::shown(called);
                }
                QUEUED.fetch_sub(1, Relaxed);
            }
        }
        STATS[BUSY].fetch_add(began.elapsed().as_micros() as u64, Relaxed);
    }
}

static LANE: Lane<Job> = Lane::new();

/// Submissions and presents in the line that have not been given to the host
/// yet.
static QUEUED: AtomicU64 = AtomicU64::new(0);

/// Since the last frame-rate line: submissions put in the line, presents, the
/// times they found things in it (the sum of their numbers) and the most; what
/// threads of the title waited, in microseconds, for room in the line, at a
/// present, and for a drain, and the drains; what our thread worked; waits
/// not met at a present.
static STATS: [AtomicU64; 11] = [const { AtomicU64::new(0) }; 11];
const RUNS: usize = 0;
const PRESENTS: usize = 1;
const DEPTH: usize = 2;
const DEEPEST: usize = 3;
const ROOM: usize = 4;
const AT_PRESENT: usize = 5;
const DRAINING: usize = 6;
const DRAINS: usize = 7;
const BUSY: usize = 8;
const FORCED: usize = 9;
/// Parts prepared together with the one before them.
const JOINED: usize = 10;

/// Diagnostics, since the last frame-rate line: where joins of parts of
/// submissions ended ([`Work::take_along`]), and what was given to the host.
/// A join ended at: nothing more of its queue in the line before the look's
/// end (and of those, more came in after the look began); the next part's
/// lists still being translated; a memory-value wait not known to be met
/// (and of those, not known at all: flights in the air may write it so); a
/// fence wait not reached; a present; a buffer copy or work that may write
/// title memory in the next part; the next part reading on the CPU what the
/// ones before declare their shaders write, write when done, read back; the
/// JOIN_PARTS cap (and of those, over the lists cap too; joinable otherwise,
/// with `VICTORY_JOIN_LOG=1`); the JOIN_LISTS cap. Then the submissions
/// with lists given to the host, their lists, the most in one.
#[cfg(feature = "diagnostics")]
static JOINS: [AtomicU64; 18] = [const { AtomicU64::new(0) }; 18];
#[cfg(feature = "diagnostics")]
const NOTHING: usize = 0;
#[cfg(feature = "diagnostics")]
const LATER: usize = 1;
const TRANSLATING: usize = 2;
const VALUE: usize = 3;
const VALUE_UNSURE: usize = 4;
const FENCE: usize = 5;
const PRESENT: usize = 6;
/// And the three after it, as [`crate::host::join_break`] says.
const STEP: usize = 7;
const PARTS: usize = 11;
#[cfg(feature = "diagnostics")]
const PARTS_LISTS: usize = 12;
#[cfg(feature = "diagnostics")]
const PARTS_FREE: usize = 13;
const LISTS_CAP: usize = 14;
#[cfg(feature = "diagnostics")]
const SENT: usize = 15;
#[cfg(feature = "diagnostics")]
const SENT_LISTS: usize = 16;
#[cfg(feature = "diagnostics")]
const MOST_LISTS: usize = 17;

/// Diagnostics: a join ended, for reason `why` ([`JOINS`]).
fn broke(_why: usize) {
    #[cfg(feature = "diagnostics")]
    JOINS[_why].fetch_add(1, Relaxed);
}

/// Diagnostics: a submission of `lists` lists is given to the host.
fn sent(_lists: usize) {
    #[cfg(feature = "diagnostics")]
    if _lists > 0 {
        JOINS[SENT].fetch_add(1, Relaxed);
        JOINS[SENT_LISTS].fetch_add(_lists as u64, Relaxed);
        JOINS[MOST_LISTS].fetch_max(_lists as u64, Relaxed);
    }
}

/// Diagnostics (`VICTORY_JOIN_LOG=1`): at the JOIN_PARTS cap, whether the
/// part would have been joinable otherwise (one look at its steps more).
#[cfg(feature = "diagnostics")]
fn join_log() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_JOIN_LOG"))
}

/// Whether a submission takes along what its queue was given after the look
/// at the line began, as it does what was there when it began
/// (`VICTORY_JOIN_PAST_LOOK=1`; off: only that, as before). A look does the
/// entries that were in the line when it began, and a join stopped at the
/// last of them: what its queue was given meanwhile began a join of its own
/// at the next look.
///
/// The queue's next entry is the same whenever the look began: the first of
/// its queue in the line (it goes in at the end, in the order of the
/// title's calls); it is taken along only as one there before would be
/// (the caps, the waits it meets, [`crate::host::join_break`]). A present
/// still goes behind everything given before it, its own queue's entries
/// behind it; a drain still sees everything before its call done (more
/// may be). A look still ends: each step does at least one of the entries
/// it began with, and a join stops at the caps.
fn past_look() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_JOIN_PAST_LOOK"))
}

/// How many submissions may be in the line when a submit call returns
/// (`VICTORY_SUBMIT_DEPTH`; 64: about two frames of the title's).
fn runs_most() -> usize {
    static MOST: OnceLock<usize> = OnceLock::new();
    *MOST.get_or_init(|| number("VICTORY_SUBMIT_DEPTH").unwrap_or(64).max(1))
}

/// How many presents may be in the line when a present call returns
/// (`VICTORY_SUBMIT_FRAMES`; 1: the frame before is sent, this one may not be;
/// 0: both are).
fn frames_most() -> usize {
    static MOST: OnceLock<usize> = OnceLock::new();
    *MOST.get_or_init(|| number("VICTORY_SUBMIT_FRAMES").unwrap_or(1))
}

fn number(name: &str) -> Option<usize> {
    std::env::var(name).ok()?.trim().parse().ok()
}

thread_local! {
    /// This is the thread that does what is in the line.
    static OURS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether submissions are prepared by a thread of ours
/// (`VICTORY_ASYNC_SUBMIT=1`; needs flights with the present sent ahead, as
/// the relay has them, and lists cut at their waits).
pub(super) fn on() -> bool {
    // Diagnostics: on and off while the title runs (`crate::ab`).
    #[cfg(feature = "diagnostics")]
    if let Some(on) = crate::ab::pick("VICTORY_ASYNC_SUBMIT") {
        return on && started();
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        (std::env::var_os("VICTORY_ASYNC_SUBMIT").is_some_and(|v| v == "1") || crate::list::thin::wanted()) && started()
    })
}

/// The line is about to be left for the way without it: everything in it is
/// done first. (At a present, by the title's thread that submits.)
#[cfg(feature = "diagnostics")]
pub(super) fn leave() {
    LANE.wait_presents(0);
    LANE.drain();
}

/// Starts the thread, once: whether there is one.
fn started() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        if !crate::host::late_free_present() || !super::cuts() {
            tracing::warn!("VICTORY_ASYNC_SUBMIT=1 needs the relay and lists cut at their waits: submissions are prepared by the thread that makes them");
            return false;
        }
        let worker = || {
            use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL};
            // SAFETY: this thread's own priority.
            unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
            // VICTORY_LANE_CORE: a core of its own, both of its logical
            // processors left out for everything else; otherwise the fast
            // cores, as before.
            if !crate::cores::keep_lane_on_its_core("victory-submit") {
                crate::cores::keep_on_fast_cores("victory-submit");
            }
            OURS.set(true);
            let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| LANE.serve()));
            if ended.is_err() {
                // Nothing would ever be sent again, and the title's thread
                // would stand at its next present for good.
                crate::host::fail(format_args!("the thread that prepares and sends submissions panicked"));
            }
        };
        match std::thread::Builder::new().name("victory-submit".into()).spawn(worker) {
            Ok(_) => {
                tracing::info!(
                    frames = frames_most(),
                    runs = runs_most(),
                    "submissions are prepared and sent by a thread of ours, not by the thread that submits (VICTORY_ASYNC_SUBMIT=1)"
                );
                true
            }
            Err(e) => {
                tracing::warn!(error = %e, "no thread to prepare submissions: the threads that make them do");
                false
            }
        }
    })
}

/// Submissions in the line that the host has not begun
/// (`crate::host::retire` waits for them too).
pub(super) fn queued() -> u64 {
    QUEUED.load(Relaxed)
}

/// Something a queue may stand at moved.
pub(super) fn wake() {
    LANE.wake();
}

/// This thread does work the line waits for.
pub(super) fn no_drain_here() {
    OURS.set(true);
}

/// Before something that has to see the submissions made so far sent: they
/// are, as far as they are free to run. Not on our own thread, which is
/// inside one of them.
pub(super) fn drain() {
    if OURS.get() {
        return;
    }
    let began = Instant::now();
    LANE.drain();
    STATS[DRAINING].fetch_add(began.elapsed().as_micros() as u64, Relaxed);
    STATS[DRAINS].fetch_add(1, Relaxed);
}

/// A submission of `lists` to queue `this`.
pub(super) fn submit(this: This, lists: &[This]) {
    let queue = this as usize;
    if crate::list::thin::on() {
        let recordings = crate::list::thin::submitted(lists);
        if recordings.is_empty() {
            return;
        }
        let before = QUEUED.fetch_add(1, Relaxed);
        STATS[DEPTH].fetch_add(before, Relaxed);
        STATS[DEEPEST].fetch_max(before + 1, Relaxed);
        LANE.push(queue, [Job::Lists(queue, recordings)]);
        room(before + 1);
        return;
    }
    let jobs = jobs_of(this, lists);
    let runs = jobs.iter().filter(|j| j.runs()).count() as u64;
    let before = QUEUED.fetch_add(runs, Relaxed);
    STATS[RUNS].fetch_add(runs, Relaxed);
    STATS[DEPTH].fetch_add(before, Relaxed);
    STATS[DEEPEST].fetch_max(before + runs, Relaxed);
    LANE.push(queue, jobs);
    room(before + runs);
}

/// Waits for room in the line, with `queued` submissions in it.
fn room(queued: u64) {
    if queued > runs_most() as u64 {
        let began = Instant::now();
        let _waiting = crate::timeline::span("a submission waits for room in the line");
        LANE.wait_runs(runs_most());
        STATS[ROOM].fetch_add(began.elapsed().as_micros() as u64, Relaxed);
    }
}

/// What a submission of `lists` is in the line.
fn jobs_of(this: This, lists: &[This]) -> Vec<Job> {
    let queue = this as usize;
    // In one piece up to the first list that waits for a memory value, as
    // `super::submit_cut` runs them; the rest part by part.
    let first = lists.iter().position(|&l| crate::list::cut_list(l)).unwrap_or(lists.len());
    #[cfg(feature = "diagnostics")]
    crate::capture::op(queue, || {
        let named: Vec<String> = lists
            .iter()
            .map(|&l| match crate::list::host_list(l) {
                Some(h) => format!("{:#x}", std::ptr::from_ref(h) as usize),
                None => format!("title {l:?}"),
            })
            .collect();
        format!(
            "SUBMIT queue kind {} lists {named:?} to the line (the first {first} in one piece)",
            super::queue(this).kind
        )
    });
    let mut jobs: Vec<Job> = Vec::new();
    if first > 0 {
        let (taken, order) = crate::list::detach(&lists[..first]);
        jobs.push(Job::Run(queue, taken, order));
    }
    if first < lists.len() {
        for (waits, taken, order) in crate::list::detach_parts(&lists[first..]) {
            jobs.extend(waits.into_iter().map(Job::Value));
            jobs.push(Job::Run(queue, taken, order));
        }
    }
    // `VICTORY_HEAP_PASS_THREAD`: a list a thread of ours recorded for one of
    // these runs just ahead of it (`crate::host::aside::listed_on`).
    if crate::host::aside::listed_on() {
        for job in &mut jobs {
            if let Job::Run(_, taken, order) = job {
                let mut ahead_first = Vec::with_capacity(order.len());
                for &i in order.iter() {
                    let ahead = taken[i].host().take_ahead();
                    for list in ahead {
                        ahead_first.push(taken.len());
                        taken.push(list);
                    }
                    ahead_first.push(i);
                }
                *order = ahead_first;
            }
        }
    }
    jobs
}

/// A signal of queue `this`: behind what it has in the line; if that is
/// nothing, behind the flights in the air, or now.
pub(super) fn signal(this: This, fence: This, value: u64) {
    let fence = fence as usize;
    LANE.push_behind(this as usize, false, Job::Signal(fence, value), || {
        if !crate::host::late_signal(fence, value) {
            crate::fence::set(fence as This, value);
        }
    });
}

/// Queue `this` waits for `fence`: nothing if it has nothing in the line and
/// the fence is there already.
pub(super) fn wait(this: This, fence: This, value: u64) {
    let always = crate::fence::completed(fence) < value;
    LANE.push_behind(this as usize, always, Job::Wait(fence as usize, value), || {});
}

/// A present on queue `this` of `texture`, in the state the lists recorded so
/// far leave it in.
pub(super) fn present(
    this: This,
    texture: Option<(std::sync::Arc<crate::resource::HostTexture>, u32)>,
    overlay: Option<(std::sync::Arc<crate::resource::HostTexture>, u32)>,
    shown: super::Shown,
) {
    // D4 (`VICTORY_LATENCY_PROBE`): the call, before its present is in the
    // line.
    #[cfg(feature = "diagnostics")]
    let probe = latency::on();
    #[cfg(feature = "diagnostics")]
    if probe {
        let in_line = LANE.lock().presents;
        latency::called(in_line);
    }
    QUEUED.fetch_add(1, Relaxed);
    STATS[PRESENTS].fetch_add(1, Relaxed);
    LANE.push(this as usize, [Job::Present(texture, overlay, shown)]);
    let began = Instant::now();
    let _waiting = crate::timeline::span("a present waits for the one before it to be sent");
    LANE.wait_presents(frames_most());
    let waited = began.elapsed().as_micros() as u64;
    STATS[AT_PRESENT].fetch_add(waited, Relaxed);
    #[cfg(feature = "diagnostics")]
    if probe {
        latency::held(waited);
    }
    // D5: the title's next frame begins.
    crate::list::thin::presented();
}

/// For the hitch line (`crate::frame::hitch`), as they are now, in
/// microseconds: what our thread worked, stood at an empty line, at lists
/// still being translated, at fence or memory-value waits, and took
/// unfolding; what threads of the title waited at presents, for room in the
/// line and in drains.
#[cfg(feature = "diagnostics")]
pub(super) fn hitch_counts() -> [u64; 8] {
    [
        &STATS[BUSY],
        &IDLE[EMPTY],
        &IDLE[LISTS],
        &IDLE[WAITS],
        &IDLE[UNFOLDING],
        &STATS[AT_PRESENT],
        &STATS[ROOM],
        &STATS[DRAINING],
    ]
    .map(|n| n.load(Relaxed))
}

/// For the frame-rate line.
pub(super) fn line(frames: f64) {
    let s: Vec<f64> = STATS.iter().map(|s| s.swap(0, Relaxed) as f64).collect();
    let ms = |i: usize| s[i] / 1000.0 / frames;
    tracing::info!(
        "submissions prepared by a thread of ours, per frame (VICTORY_ASYNC_SUBMIT): {:.1} in {:.1} presents, {:.1} in the line \
         when one was added (at most {:.0}); that thread worked {:.1} ms; threads of the title waited {:.1} ms for room in the \
         line, {:.1} ms at presents, {:.1} ms in {:.1} drains; waits not met at a present {:.2}; {:.1} of the \
         submissions were prepared together with the one before them (VICTORY_JOIN_PARTS)",
        s[RUNS] / frames,
        s[PRESENTS] / frames,
        s[DEPTH] / s[RUNS].max(1.0),
        s[DEEPEST],
        ms(BUSY),
        ms(ROOM),
        ms(AT_PRESENT),
        ms(DRAINING),
        s[DRAINS] / frames,
        s[FORCED] / frames,
        s[JOINED] / frames
    );
    // Where joins ended, and what went to the host ([`JOINS`]).
    #[cfg(feature = "diagnostics")]
    {
        let j: Vec<f64> = JOINS.iter().map(|n| n.swap(0, Relaxed) as f64).collect();
        let f = |i: usize| j[i] / frames;
        let (parts, lists) = crate::host::joins();
        let past = if past_look() { "on" } else { "off" };
        tracing::info!(
            "joins of submissions per frame (VICTORY_JOIN_PARTS {parts}, VICTORY_JOIN_LISTS {lists}, VICTORY_JOIN_PAST_LOOK \
             {past}): {:.1} submissions given to \
             the host, {:.1} lists each (most {:.0}); a join ended at: nothing more of its queue in the line {:.2} ({:.2} of them \
             with more of it given after the look began), its next part's lists still being translated {:.2}, a memory-value wait \
             not known to be met {:.2} ({:.2} not known at all), a fence wait not reached {:.2}, a present {:.2}, a buffer copy \
             or work that may write title memory in the next part {:.2}, the next part reading what the ones before declare \
             their shaders write {:.2}, write when done {:.2}, read back {:.2}, the JOIN_PARTS cap {:.2} ({:.2} of them over the \
             lists cap too, {:.2} joinable otherwise: VICTORY_JOIN_LOG=1), the JOIN_LISTS cap {:.2}",
            f(SENT),
            j[SENT_LISTS] / j[SENT].max(1.0),
            j[MOST_LISTS],
            f(NOTHING),
            f(LATER),
            f(TRANSLATING),
            f(VALUE),
            f(VALUE_UNSURE),
            f(FENCE),
            f(PRESENT),
            f(STEP),
            f(STEP + 1),
            f(STEP + 2),
            f(STEP + 3),
            f(PARTS),
            f(PARTS_LISTS),
            f(PARTS_FREE),
            f(LISTS_CAP)
        );
    }
    // D5: what that thread stood at between its work, and what translating
    // the lists took (`crate::list::thin::d5_take`).
    let idle: Vec<f64> = IDLE.iter().map(|n| n.swap(0, Relaxed) as f64 / 1000.0 / frames).collect();
    let [longest, most, pass, passes, begun, rest, early] = crate::list::thin::d5_take(frames);
    tracing::info!(
        "the line's thread per frame (D5): it stood {:.1} ms at an empty line, {:.1} ms at lists still being translated, {:.1} \
         ms at fence or memory-value waits, and took {:.1} ms unfolding translated submissions; the longest translation of a list \
         {:.1} ms (most {:.1}); the texture side of the heap pass on the translating threads {:.1} ms in {:.2} runs, begun {:.1} \
         ms after the title's present returned, its list translated {:.1} ms after it; the early run {:.1} ms",
        idle[EMPTY],
        idle[LISTS],
        idle[WAITS],
        idle[UNFOLDING],
        longest,
        most,
        pass,
        passes,
        begun,
        rest,
        early
    );
    // D4: what one frame of the line costs in latency ([`latency`]).
    #[cfg(feature = "diagnostics")]
    if latency::on() {
        latency::line();
    }
}

/// D4, diagnostics builds,
/// `VICTORY_LATENCY_PROBE=1`: what this host adds between the title's input
/// and the frame on the screen, per present, on the frame-rate line. Off:
/// nothing is stamped (one look at a `OnceLock` where a stamp would be).
///
/// Stamps: the title's input reads (GameInput `GetCurrentReading`, victory-hle),
/// the title's present call (`present`), its present at the head of the
/// line (`Work::go` of a `Job::Present`), our swap chain's `Present` call
/// (`crate::host`'s `present_planes`), the title's present call returning,
/// and the first submission our thread sent since the last present.
#[cfg(feature = "diagnostics")]
pub(super) mod latency {
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    use std::sync::{Mutex, MutexGuard, OnceLock};
    use std::time::Instant;

    pub(in crate::queue) fn on() -> bool {
        static ON: OnceLock<bool> = OnceLock::new();
        *ON.get_or_init(|| crate::switch::on("VICTORY_LATENCY_PROBE"))
    }

    /// Microseconds since the probe's first stamp; never 0 (0: no stamp).
    fn now() -> u64 {
        static BASE: OnceLock<Instant> = OnceLock::new();
        let base = *BASE.get_or_init(Instant::now);
        Instant::now().saturating_duration_since(base).as_micros() as u64 + 1
    }

    /// The title's first and last input reads since its last present.
    static INPUT_FIRST: AtomicU64 = AtomicU64::new(0);
    static INPUT_LAST: AtomicU64 = AtomicU64::new(0);
    /// Our swap chain's `Present` call for the present being done.
    static PRESENTING: AtomicU64 = AtomicU64::new(0);
    /// The first submission our thread sent since the last present.
    static FIRST_RUN: AtomicU64 = AtomicU64::new(0);

    /// Samples since the last frame-rate line, in microseconds.
    struct Probe {
        /// The title's present calls whose presents are not at the head of
        /// the line yet, in the line's order.
        called: VecDeque<u64>,
        /// (a) the title's present call to its present at the head of the line.
        in_line: Vec<u32>,
        /// The title's present call to our `Present` call.
        to_ours: Vec<u32>,
        /// (b) the title's present call held (`LANE.wait_presents`).
        held: Vec<u32>,
        /// (c) the frame's first and last input reads to its present call.
        input_first: Vec<u32>,
        input_last: Vec<u32>,
        /// (d) presents in the line at the title's present calls: their sum,
        /// the calls, the most.
        depth: u64,
        calls: u64,
        deepest: u64,
        /// (e) the first submission our thread sent to our `Present` call.
        pipeline: Vec<u32>,
    }

    static PROBE: Mutex<Probe> = Mutex::new(Probe {
        called: VecDeque::new(),
        in_line: Vec::new(),
        to_ours: Vec::new(),
        held: Vec::new(),
        input_first: Vec::new(),
        input_last: Vec::new(),
        depth: 0,
        calls: 0,
        deepest: 0,
        pipeline: Vec::new(),
    });

    fn probe() -> MutexGuard<'static, Probe> {
        PROBE.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Adds `to - from` (`from` 0: no stamp, nothing).
    fn sample(samples: &mut Vec<u32>, from: u64, to: u64) {
        // (Bounded: the line takes them every ~5 s.)
        if from != 0 && samples.len() < 1 << 14 {
            samples.push(to.saturating_sub(from).min(u64::from(u32::MAX)) as u32);
        }
    }

    /// The title reads its input (victory-hle).
    pub(in crate::queue) fn input_read() {
        if !on() {
            return;
        }
        let at = now();
        let _ = INPUT_FIRST.compare_exchange(0, at, Relaxed, Relaxed);
        INPUT_LAST.store(at, Relaxed);
    }

    /// The title presents, with `in_line` presents in the line before it.
    /// Before its present is put in the line.
    pub(in crate::queue) fn called(in_line: usize) {
        let at = now();
        let (first, last) = (INPUT_FIRST.swap(0, Relaxed), INPUT_LAST.swap(0, Relaxed));
        let mut p = probe();
        sample(&mut p.input_first, first, at);
        sample(&mut p.input_last, last, at);
        p.depth += in_line as u64;
        p.calls += 1;
        p.deepest = p.deepest.max(in_line as u64);
        // (One title thread presents; were the two ever out of step, the
        // stamps start over.)
        if p.called.len() >= 64 {
            p.called.clear();
        }
        p.called.push_back(at);
    }

    /// The title's present call is let go after `waited` microseconds.
    pub(in crate::queue) fn held(waited: u64) {
        let mut p = probe();
        if p.held.len() < 1 << 14 {
            p.held.push(waited.min(u64::from(u32::MAX)) as u32);
        }
    }

    /// Our thread sends a submission.
    pub(in crate::queue) fn ran() {
        let _ = FIRST_RUN.compare_exchange(0, now(), Relaxed, Relaxed);
    }

    /// A present is at the head of the line: the title's call's stamp (0:
    /// none).
    pub(in crate::queue) fn at_head() -> u64 {
        let at = now();
        PRESENTING.store(0, Relaxed);
        let mut p = probe();
        let called = p.called.pop_front().unwrap_or(0);
        sample(&mut p.in_line, called, at);
        called
    }

    /// Our swap chain's `Present` is called (`crate::host`).
    pub(in crate::queue) fn presenting() {
        if on() {
            PRESENTING.store(now(), Relaxed);
        }
    }

    /// The present the title called at `called` is done.
    pub(in crate::queue) fn shown(called: u64) {
        // (No `Present` of ours, no texture or none that could be shown: now.)
        let ours = match PRESENTING.swap(0, Relaxed) {
            0 => now(),
            at => at,
        };
        let first = FIRST_RUN.swap(0, Relaxed);
        let mut p = probe();
        sample(&mut p.to_ours, called, ours);
        sample(&mut p.pipeline, first, ours);
    }

    /// p50/p90 of `samples`, in ms.
    fn pair(samples: &mut [u32]) -> String {
        if samples.is_empty() {
            return "-".into();
        }
        samples.sort_unstable();
        let last = samples.len() - 1;
        let at = |q: f64| f64::from(samples[(last as f64 * q).round() as usize]) / 1000.0;
        format!("{:.1}/{:.1} ms", at(0.5), at(0.9))
    }

    /// For the frame-rate line.
    pub(in crate::queue) fn line() {
        let mut p = probe();
        let mut in_line = std::mem::take(&mut p.in_line);
        let mut to_ours = std::mem::take(&mut p.to_ours);
        let mut held = std::mem::take(&mut p.held);
        let mut input_first = std::mem::take(&mut p.input_first);
        let mut input_last = std::mem::take(&mut p.input_last);
        let mut pipeline = std::mem::take(&mut p.pipeline);
        let (depth, calls, deepest) = (p.depth, p.calls, p.deepest);
        p.depth = 0;
        p.calls = 0;
        p.deepest = 0;
        drop(p);
        let input = if input_first.is_empty() {
            "- (no input read seen: GameInput GetCurrentReading)".to_string()
        } else {
            format!(
                "{} (from the first read after the title's last present; from the last read {})",
                pair(&mut input_first),
                pair(&mut input_last)
            )
        };
        tracing::info!(
            "latency probe (VICTORY_LATENCY_PROBE): {calls} presents; present in the line p50/p90 {}, title present to our \
             Present p50/p90 {}, title held at present p50/p90 {}, input to present p50/p90 {input}, presents in the line at a \
             present mean {:.2} (most {deepest}) (SUBMIT_FRAMES={}), first submission to present p50/p90 {}",
            pair(&mut in_line),
            pair(&mut to_ours),
            pair(&mut held),
            depth as f64 / calls.max(1) as f64,
            super::frames_most(),
            pair(&mut pipeline)
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    type Log = Arc<Mutex<Vec<String>>>;

    /// A job of a test: what it stands at, and what it does.
    enum T {
        /// Stands until the fence has the value.
        Wait(usize, u64),
        Run(&'static str, Log),
        /// Runs once the gate is open: a submission that takes long.
        Slow(&'static str, Log, Arc<(Mutex<bool>, Condvar)>),
        Signal(usize, u64, Log),
        Present(&'static str, Log),
        /// Takes others of its kind, waits that are met, and signals along.
        Group(Vec<&'static str>, Log, Vec<(usize, u64)>),
    }

    impl Work for T {
        type Ask = (usize, u64);
        fn ask(&self) -> Option<(usize, u64)> {
            match self {
                &T::Wait(fence, value) => Some((fence, value)),
                _ => None,
            }
        }
        fn met(ask: &(usize, u64)) -> bool {
            crate::fence::completed(ask.0 as This) >= ask.1
        }
        fn shows(&self) -> bool {
            matches!(self, T::Present(..))
        }
        fn runs(&self) -> bool {
            matches!(self, T::Run(..) | T::Slow(..) | T::Group(..))
        }
        fn take_along(&mut self, next: T) -> Result<bool, T> {
            let T::Group(names, _, signals) = self else {
                return Err(next);
            };
            match next {
                T::Group(more, ..) if names.len() < 3 => {
                    names.extend(more);
                    Ok(true)
                }
                T::Wait(f, v) if crate::fence::completed(f as This) >= v || signals.contains(&(f, v)) => Ok(false),
                T::Signal(f, v, _) => {
                    signals.push((f, v));
                    Ok(false)
                }
                other => Err(other),
            }
        }
        fn go(self, forced: bool) {
            match self {
                T::Wait(..) => {
                    if forced {
                        FORCED_HERE.with(|f| f.set(f.get() + 1));
                    }
                }
                T::Run(name, log) | T::Present(name, log) => log.lock().unwrap().push(name.into()),
                T::Slow(name, log, gate) => {
                    let mut open = gate.0.lock().unwrap();
                    while !*open {
                        open = gate.1.wait(open).unwrap();
                    }
                    log.lock().unwrap().push(name.into());
                }
                T::Signal(fence, value, log) => {
                    log.lock().unwrap().push(format!("signal {value}"));
                    crate::fence::set(fence as This, value);
                }
                T::Group(names, log, signals) => {
                    log.lock().unwrap().push(names.join("+"));
                    for (fence, value) in signals {
                        crate::fence::set(fence as This, value);
                    }
                }
            }
        }
    }

    thread_local! {
        static FORCED_HERE: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }

    fn fence() -> usize {
        let mut f = std::ptr::null();
        assert_eq!(crate::fence::create(std::ptr::null(), 0, 0, &crate::fence::FENCE_IIDS[0], &mut f), super::super::S_OK);
        f as usize
    }

    fn value(f: usize) -> u64 {
        crate::fence::completed(f as This)
    }

    fn look(lane: &Lane<T>) {
        let limit = lane.lock().next;
        lane.look(limit);
    }

    /// A queue's order is kept, a wait for another queue's signal holds only
    /// what is behind it on its own queue, and the oldest goes first.
    #[test]
    fn queues_keep_their_order_and_wait_for_each_others_fences() {
        let lane = Lane::new();
        let log: Log = Default::default();
        let f = fence();
        let run = |name| T::Run(name, log.clone());
        // The compute queue waits for what the graphics queue signals later.
        lane.push(2, [T::Wait(f, 1), run("compute")]);
        lane.push(1, [run("draw 1")]);
        lane.push_behind(1, false, T::Signal(f, 1, log.clone()), || panic!("the queue is not empty"));
        lane.push(1, [run("draw 2")]);
        look(&lane);
        assert_eq!(*log.lock().unwrap(), ["draw 1", "signal 1", "compute", "draw 2"]);
        assert_eq!(value(f), 1);
        // Nothing in the line: a signal is at once.
        let mut done = false;
        lane.push_behind(1, false, T::Signal(f, 2, log.clone()), || done = true);
        assert!(done);
    }

    /// A submission takes what follows it in its queue along, up to what it
    /// cannot take, which stays at its place; the counts come out even.
    #[test]
    fn submissions_take_those_behind_them_along() {
        let lane = Lane::new();
        let log: Log = Default::default();
        let f = fence();
        let part = |name| T::Group(vec![name], log.clone(), Vec::new());
        lane.push(1, [part("a"), T::Wait(f, 0), part("b")]);
        lane.push(2, [part("other queue"), T::Wait(f, 1), part("behind a's signal")]);
        lane.push(1, [T::Signal(f, 1, log.clone()), T::Wait(f, 1), part("c"), part("d")]);
        lane.push(1, [T::Wait(f, 9), part("held"), T::Present("present", log.clone()), part("next frame")]);
        // What came after the look was asked for is not touched.
        let limit = lane.lock().next;
        lane.push(1, [part("later")]);
        lane.look(limit);
        assert_eq!(
            *log.lock().unwrap(),
            ["a+b+c", "other queue+behind a's signal", "d", "held", "present", "next frame"],
            "{:?}",
            lane.lock().items.len()
        );
        look(&lane);
        assert_eq!(log.lock().unwrap().last().unwrap(), "later");
        let state = lane.lock();
        assert_eq!((state.presents, state.runs, state.items.len()), (0, 0, 0));
    }

    /// A wait that nothing meets holds its queue until a present, which
    /// comes behind everything given before it and before what comes after.
    #[test]
    fn a_present_goes_behind_everything_before_it_met_or_not() {
        let lane = Lane::new();
        let log: Log = Default::default();
        let f = fence();
        let run = |name| T::Run(name, log.clone());
        lane.push(2, [T::Wait(f, 9), run("held")]);
        lane.push(1, [run("draw")]);
        look(&lane);
        assert_eq!(*log.lock().unwrap(), ["draw"], "the wait holds its queue and no other");
        lane.push(1, [T::Present("present", log.clone())]);
        lane.push(1, [run("next frame")]);
        lane.push(2, [T::Wait(f, 10), run("held again")]);
        look(&lane);
        assert_eq!(*log.lock().unwrap(), ["draw", "held", "present", "next frame"]);
        assert_eq!(FORCED_HERE.get(), 1);
        // The second wait is met by a signal of the CPU.
        crate::fence::set(f as This, 10);
        look(&lane);
        assert_eq!(log.lock().unwrap().last().unwrap(), "held again");
        assert_eq!(FORCED_HERE.get(), 1);
        let state = lane.lock();
        assert_eq!((state.presents, state.runs, state.items.len()), (0, 0, 0));
    }

    /// With the thread: a fence behind a submission is not reached before the
    /// submission has been done, presents hold the title back a frame later,
    /// and a drain comes back when everything was done.
    #[test]
    fn the_title_goes_on_and_is_told_in_order() {
        let lane: &'static Lane<T> = Box::leak(Box::new(Lane::new()));
        std::thread::spawn(|| lane.serve());
        let log: Log = Default::default();
        let f = fence();
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        lane.push(1, [T::Slow("slow", log.clone(), gate.clone())]);
        lane.push_behind(1, false, T::Signal(f, 1, log.clone()), || panic!("behind the submission"));
        lane.push(1, [T::Present("present 1", log.clone())]);
        // One present may be in the line: this returns with it there.
        lane.wait_presents(1);
        assert_eq!(value(f), 0);
        assert!(log.lock().unwrap().is_empty());
        // A fence behind a submission being done (no longer in the line).
        while lane.lock().running.is_none() {
            std::thread::yield_now();
        }
        lane.push(1, [T::Run("second", log.clone())]);
        lane.push(1, [T::Present("present 2", log.clone())]);
        let opener = {
            let gate = gate.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(20));
                *gate.0.lock().unwrap() = true;
                gate.1.notify_all();
            })
        };
        lane.wait_presents(1);
        assert!(value(f) == 1, "the first frame was done");
        lane.drain();
        assert_eq!(*log.lock().unwrap(), ["slow", "signal 1", "present 1", "second", "present 2"]);
        opener.join().unwrap();
        // A wait the CPU meets without telling anybody; a drain does not
        // stand at it.
        lane.push(1, [T::Wait(f, 5), T::Run("after the wait", log.clone())]);
        lane.drain();
        assert_eq!(log.lock().unwrap().len(), 5);
        lane.wait_runs(0);
        crate::fence::set(f as This, 5);
        while log.lock().unwrap().len() < 6 {
            std::thread::yield_now();
        }
    }
}
