//! Command allocators shared by host lists (`VICTORY_SHARED_ALLOCATORS=1`).
//!
//! Without it every host list owns a DIRECT allocator, and its prelude a
//! second one: 3,500 to 4,000 alive at the yard, each keeping the high-water
//! mark of all that was ever recorded into it, in the driver's 64 MB pools
//! (11-13 GB committed). With it the host lists `crate::list` makes own none:
//! they record on the slots of one pool.
//!
//! - A slot is one allocator. A [`Lease`] is the right to record on it: one
//!   open list holds it from its `Reset` onto the slot to its `Close`, then
//!   gives it back, and the next list may append on the same slot (D3D12
//!   allows several lists on one allocator, recorded one after another; two
//!   open at once on it is what is illegal).
//! - A [`Hold`] stands for one recording made on a slot and not let go yet,
//!   an open list's too. A recording is let go where the host list without
//!   the switch reset or released its own allocator: at the list's next clear
//!   or reset, or its drop. Every flight that ran it has finished by then.
//! - A slot takes lists within one frame and up to [`slot_lists`] of them;
//!   then it is retired: no lease any more, and its allocator is reset once
//!   every hold on it is let go *and* the newest submission that ran one of
//!   its lists has finished. A Reset that second guard refuses is counted:
//!   it means a recording was let go before its flight ended, and must not
//!   happen.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::*};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use windows::Win32::Graphics::Direct3D12::{D3D12_COMMAND_LIST_TYPE_DIRECT, ID3D12CommandAllocator};

/// Whether `VICTORY_SHARED_ALLOCATORS=1` asks for shared allocators (read
/// once). `crate::list` uses them only in thin mode (`VICTORY_THIN=1`, the
/// first cut); every list made elsewhere keeps its own allocator.
pub(crate) fn wanted() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_SHARED_ALLOCATORS"))
}

/// Recordings a slot takes before it is retired:
/// `VICTORY_ALLOCATOR_SLOT_LISTS=<n>` (unset: 256). It bounds both what one
/// allocator grows to and what one recording kept long holds back.
fn slot_lists() -> u32 {
    std::env::var("VICTORY_ALLOCATOR_SLOT_LISTS")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(256u32)
        .max(1)
}

/// Reset slots kept for the next lease; more are released (a slot that grew
/// big at the world start is let go instead of kept at its high-water):
/// `VICTORY_ALLOCATOR_SPARE=<n>` (unset: 16).
fn spare() -> usize {
    std::env::var("VICTORY_ALLOCATOR_SPARE").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(16)
}

/// What a pool's slots are made of, and where it learns the time.
pub(crate) trait Backing: Send + Sync + 'static {
    type Allocator: Send + Sync + 'static;
    /// A new allocator, for slot `number`.
    fn make(&self, number: u32) -> windows::core::Result<Self::Allocator>;
    /// Resets `allocator`: nothing recorded on it runs or records any more.
    fn reset(&self, allocator: &Self::Allocator) -> windows::core::Result<()>;
    /// The frame now: a slot takes lists within one frame.
    fn frame(&self) -> u64;
    /// The newest submission number of which it and every one before it
    /// have run on the card.
    fn finished(&self) -> u64;
}

/// One allocator and what is known of the recordings on it.
///
/// Its allocator is touched by the one holder of its lease (an open list
/// records on it), or by the one thread that took it out of the draining
/// slots to reset it; never by two at once.
pub(crate) struct Slot<A> {
    allocator: A,
    /// For names and the log.
    number: u32,
    /// Holds outstanding, an open list's included.
    recordings: AtomicU32,
    /// Recordings opened on it since its last Reset.
    lists: AtomicU32,
    /// The newest submission that ran one of them (0: none).
    last_submission: AtomicU64,
    /// The frame of its first lease since its last Reset.
    frame: AtomicU64,
    /// The frame it was retired in.
    retired_at: AtomicU64,
    /// No lease any more; reset once drained. Changed under the pool's
    /// lock only.
    retired: AtomicBool,
}

/// Slots by state, behind the pool's lock (a leaf lock: nothing is called
/// out to while it is held but the counters and the backing's clocks). A
/// leased slot is in none of the lists.
struct State<A> {
    /// Reset, nothing on them.
    free: Vec<Arc<Slot<A>>>,
    /// Not retired, no open list on them: the next lease appends there.
    appendable: Vec<Arc<Slot<A>>>,
    /// Retired: reset when drained and their last submission has finished.
    draining: Vec<Arc<Slot<A>>>,
    /// The frame `appendable` belongs to.
    frame: u64,
    /// Slots numbered so far.
    numbers: u32,
}

/// The pool's counters, since the start (the diagnostics line).
#[derive(Default)]
pub(crate) struct Stats {
    /// Slots made, and released past the spare ones.
    pub(crate) made: AtomicU64,
    pub(crate) released: AtomicU64,
    /// Leases out now, holds outstanding now.
    pub(crate) leased: AtomicU64,
    pub(crate) holds: AtomicU64,
    /// Resets done; Resets refused because a submission that ran one of the
    /// slot's lists had not finished (must stay 0).
    pub(crate) resets: AtomicU64,
    pub(crate) refused: AtomicU64,
    /// Lists per slot at its Reset: the sum, the most, and how many slots
    /// had up to 16, 64, 256 and more.
    pub(crate) lists_sum: AtomicU64,
    pub(crate) lists_most: AtomicU64,
    pub(crate) lists_by: [AtomicU64; 4],
    /// Leases taken from an appendable slot, from a free one, from a new one.
    pub(crate) takes: [AtomicU64; 3],
    /// Leases given back to be appended to, and given back retired (cap or
    /// frame); slots retired by a frame change while appendable.
    pub(crate) given_back: [AtomicU64; 2],
    pub(crate) rotated: AtomicU64,
    /// Nanoseconds in the allocators' Reset and in their making.
    pub(crate) reset_ns: AtomicU64,
    pub(crate) make_ns: AtomicU64,
}

/// A pool of slots.
pub(crate) struct Pool<B: Backing> {
    backing: B,
    /// Recordings a slot takes before it is retired.
    lists_most: u32,
    /// Free slots kept.
    spare_most: usize,
    state: Mutex<State<B::Allocator>>,
    pub(crate) stats: Stats,
    /// The warning that many slots are alive was given.
    warned: AtomicBool,
}

/// The right to record on a slot: at most one per slot, held by the open
/// list that records on it, from its `Reset` onto the slot to its `Close`.
/// Given back when dropped.
pub(crate) struct Lease<B: Backing> {
    slot: Option<Arc<Slot<B::Allocator>>>,
    pool: &'static Pool<B>,
}

/// One recording made on a slot and not let go yet; dropping it lets go.
pub(crate) struct Hold<B: Backing> {
    slot: Arc<Slot<B::Allocator>>,
    pool: &'static Pool<B>,
}

/// Slots alive past which a warning is given once (pins or a leak).
const MANY: u64 = 1024;
/// Draining slots retired this many frames ago or more are pinned.
#[cfg_attr(not(feature = "diagnostics"), allow(dead_code))] // read by diagnostics builds' log lines
const PINNED_FRAMES: u64 = 8;

/// The slots a call claimed, to be reset once the lock is let go.
type Claimed<A> = Vec<Arc<Slot<A>>>;

impl<B: Backing> Pool<B> {
    pub(crate) fn new(backing: B, lists_most: u32, spare_most: usize) -> Self {
        Pool {
            backing,
            lists_most: lists_most.max(1),
            spare_most,
            state: Mutex::new(State {
                free: Vec::new(),
                appendable: Vec::new(),
                draining: Vec::new(),
                frame: 0,
                numbers: 0,
            }),
            stats: Stats::default(),
            warned: AtomicBool::new(false),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State<B::Allocator>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A lease: on the slot the last list gave back in this frame if there
    /// is one, else on a free slot, else on a new one.
    pub(crate) fn take(&'static self) -> windows::core::Result<Lease<B>> {
        let frame = self.backing.frame();
        let mut state = self.lock();
        if state.frame != frame {
            let claimed = self.rotate(&mut state, frame);
            if !claimed.is_empty() {
                drop(state);
                self.reset_all(claimed);
                state = self.lock();
            }
        }
        let taken = if let Some(slot) = state.appendable.pop() {
            self.stats.takes[0].fetch_add(1, Relaxed);
            Ok(slot)
        } else if let Some(slot) = state.free.pop() {
            self.stats.takes[1].fetch_add(1, Relaxed);
            slot.frame.store(frame, Relaxed);
            Ok(slot)
        } else {
            state.numbers += 1;
            Err(state.numbers)
        };
        drop(state);
        let slot = match taken {
            Ok(slot) => slot,
            Err(number) => self.make(number, frame)?,
        };
        self.stats.leased.fetch_add(1, Relaxed);
        Ok(Lease { slot: Some(slot), pool: self })
    }

    /// A new slot, numbered `number` (no lock held).
    fn make(&self, number: u32, frame: u64) -> windows::core::Result<Arc<Slot<B::Allocator>>> {
        let began = std::time::Instant::now();
        let allocator = self.backing.make(number)?;
        self.stats.make_ns.fetch_add(began.elapsed().as_nanos() as u64, Relaxed);
        self.stats.takes[2].fetch_add(1, Relaxed);
        let made = self.stats.made.fetch_add(1, Relaxed) + 1;
        if made.saturating_sub(self.stats.released.load(Relaxed)) > MANY && !self.warned.swap(true, Relaxed) {
            tracing::warn!(
                "more than {MANY} shared command allocators alive (VICTORY_SHARED_ALLOCATORS=1): recordings kept long pin them, or holds are never let go"
            );
        }
        Ok(Arc::new(Slot {
            allocator,
            number,
            recordings: AtomicU32::new(0),
            lists: AtomicU32::new(0),
            last_submission: AtomicU64::new(0),
            frame: AtomicU64::new(frame),
            retired_at: AtomicU64::new(0),
            retired: AtomicBool::new(false),
        }))
    }

    /// Under the lock, the frame having moved on to `frame`: every
    /// appendable slot is retired. Those already drained come back to be
    /// reset.
    fn rotate(&self, state: &mut State<B::Allocator>, frame: u64) -> Claimed<B::Allocator> {
        state.frame = frame;
        let finished = self.backing.finished();
        let mut claimed = Vec::new();
        for slot in std::mem::take(&mut state.appendable) {
            self.stats.rotated.fetch_add(1, Relaxed);
            claimed.extend(self.retire(state, slot, frame, finished));
        }
        claimed
    }

    /// Under the lock: `slot`, leased by nobody and in none of the lists,
    /// joins the draining ones; it comes back to be reset at once if it is
    /// drained already.
    fn retire(
        &self,
        state: &mut State<B::Allocator>,
        slot: Arc<Slot<B::Allocator>>,
        frame: u64,
        finished: u64,
    ) -> Option<Arc<Slot<B::Allocator>>> {
        slot.retired.store(true, Relaxed);
        slot.retired_at.store(frame, Relaxed);
        state.draining.push(slot.clone());
        self.claim(state, &slot, finished, true)
    }

    /// Under the lock: takes `slot` out of the draining ones to be reset, if
    /// it is retired, nothing holds it, and the newest submission that ran
    /// one of its lists has finished. Taking it out is the claim: one thread
    /// resets it. `count`: a refusal is counted (the last let-go or a
    /// retire; a sweep only tries again).
    ///
    /// The last let-go (a hold's drop) counts down first and locks after;
    /// a retire marks the slot under the lock and counts after. Both look
    /// under the lock, so whichever comes second sees the other, and a
    /// retired slot gains no hold (holds come through a lease).
    fn claim(
        &self,
        state: &mut State<B::Allocator>,
        slot: &Arc<Slot<B::Allocator>>,
        finished: u64,
        count: bool,
    ) -> Option<Arc<Slot<B::Allocator>>> {
        if !slot.retired.load(Relaxed) || slot.recordings.load(Acquire) != 0 {
            return None;
        }
        let at = state.draining.iter().position(|s| Arc::ptr_eq(s, slot))?;
        let last = slot.last_submission.load(Acquire);
        // Read again after the holds: a hold let go since `finished` was
        // read was let go after its flight finished, and is no refusal.
        let finished = finished.max(self.backing.finished());
        if finished < last {
            if count {
                let n = self.stats.refused.fetch_add(1, Relaxed);
                if n < 4 {
                    tracing::warn!(
                        slot = slot.number,
                        last_submission = last,
                        finished,
                        recordings = 0,
                        "a drained command allocator was not reset: a submission that ran one of its lists has not finished (VICTORY_SHARED_ALLOCATORS=1: a recording was let go before its flight ended)"
                    );
                }
            }
            return None;
        }
        Some(state.draining.swap_remove(at))
    }

    fn reset_all(&self, claimed: Claimed<B::Allocator>) {
        for slot in claimed {
            self.reset_claimed(slot);
        }
    }

    /// Resets a slot this thread claimed (no lock held), and keeps it for a
    /// lease or releases it.
    fn reset_claimed(&self, slot: Arc<Slot<B::Allocator>>) {
        let lists = u64::from(slot.lists.swap(0, Relaxed));
        self.stats.lists_sum.fetch_add(lists, Relaxed);
        self.stats.lists_most.fetch_max(lists, Relaxed);
        let bucket = match lists {
            0..=16 => 0,
            17..=64 => 1,
            65..=256 => 2,
            _ => 3,
        };
        self.stats.lists_by[bucket].fetch_add(1, Relaxed);
        let began = std::time::Instant::now();
        if let Err(e) = self.backing.reset(&slot.allocator) {
            super::fail(format_args!(
                "a shared command allocator did not reset ({e}): a list still records on it (VICTORY_SHARED_ALLOCATORS=1)"
            ));
        }
        self.stats.reset_ns.fetch_add(began.elapsed().as_nanos() as u64, Relaxed);
        self.stats.resets.fetch_add(1, Relaxed);
        slot.last_submission.store(0, Relaxed);
        let mut state = self.lock();
        slot.retired.store(false, Relaxed);
        if state.free.len() < self.spare_most {
            state.free.push(slot);
        } else {
            drop(state);
            self.stats.released.fetch_add(1, Relaxed);
            drop(slot);
        }
    }

    /// A lease is given back: its slot takes the next list, or is retired
    /// if the frame moved on or it took its share of lists.
    fn give_back(&self, slot: Arc<Slot<B::Allocator>>) {
        self.stats.leased.fetch_sub(1, Relaxed);
        let frame = self.backing.frame();
        let finished = self.backing.finished();
        let claimed = {
            let mut state = self.lock();
            let mut claimed = if state.frame != frame { self.rotate(&mut state, frame) } else { Vec::new() };
            if slot.frame.load(Relaxed) != frame || slot.lists.load(Relaxed) >= self.lists_most {
                self.stats.given_back[1].fetch_add(1, Relaxed);
                claimed.extend(self.retire(&mut state, slot, frame, finished));
            } else {
                self.stats.given_back[0].fetch_add(1, Relaxed);
                state.appendable.push(slot);
            }
            claimed
        };
        self.reset_all(claimed);
    }

    /// Resets the drained slots whose last submission has finished by now
    /// (a Reset refused earlier), and retires the appendable ones if the
    /// frame moved on. Called where flights land.
    pub(crate) fn sweep(&self) {
        let frame = self.backing.frame();
        let finished = self.backing.finished();
        let claimed = {
            let mut state = self.lock();
            let mut claimed = if state.frame != frame { self.rotate(&mut state, frame) } else { Vec::new() };
            let mut i = 0;
            while i < state.draining.len() {
                let slot = &state.draining[i];
                if slot.recordings.load(Acquire) == 0 && finished >= slot.last_submission.load(Acquire) {
                    claimed.push(state.draining.swap_remove(i));
                } else {
                    i += 1;
                }
            }
            claimed
        };
        self.reset_all(claimed);
    }

    /// Slots by state now: free, appendable, draining; and of the draining
    /// ones those retired [`PINNED_FRAMES`] frames ago or more, the oldest's
    /// age in frames and the holds on it.
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))] // the log line of diagnostics builds and the tests
    pub(crate) fn census(&self) -> ([usize; 3], usize, u64, u32) {
        let frame = self.backing.frame();
        let state = self.lock();
        let mut pinned = 0;
        let (mut oldest, mut held) = (0, 0);
        for slot in &state.draining {
            let age = frame.saturating_sub(slot.retired_at.load(Relaxed));
            if age >= PINNED_FRAMES {
                pinned += 1;
            }
            if age > oldest {
                (oldest, held) = (age, slot.recordings.load(Relaxed));
            }
        }
        ([state.free.len(), state.appendable.len(), state.draining.len()], pinned, oldest, held)
    }

    pub(crate) fn lists_most(&self) -> u32 {
        self.lists_most
    }

    pub(crate) fn spare_most(&self) -> usize {
        self.spare_most
    }
}

impl<B: Backing> Lease<B> {
    fn slot(&self) -> &Arc<Slot<B::Allocator>> {
        match &self.slot {
            Some(slot) => slot,
            // (Only `back` empties it, and nothing uses a lease after.)
            None => unreachable!("a lease given back"),
        }
    }

    /// The allocator to record on.
    pub(crate) fn allocator(&self) -> &B::Allocator {
        &self.slot().allocator
    }

    /// A hold for a recording opened on the slot (once per `Reset` of a
    /// list onto it).
    pub(crate) fn hold(&self) -> Hold<B> {
        let slot = self.slot();
        slot.recordings.fetch_add(1, AcqRel);
        slot.lists.fetch_add(1, Relaxed);
        self.pool.stats.holds.fetch_add(1, Relaxed);
        Hold { slot: slot.clone(), pool: self.pool }
    }

    /// After the list's `Close`: the next list may record on the slot.
    pub(crate) fn give_back(mut self) {
        self.back();
    }

    fn back(&mut self) {
        if let Some(slot) = self.slot.take() {
            self.pool.give_back(slot);
        }
    }
}

impl<B: Backing> Drop for Lease<B> {
    /// An open list dropped (its list object went first): the slot is given
    /// back as at a close.
    fn drop(&mut self) {
        self.back();
    }
}

impl<B: Backing> Hold<B> {
    /// Submission `submission` runs the recording: the slot is not reset
    /// before it has finished. Called before the lists go to the queue.
    pub(crate) fn sent(&self, submission: u64) {
        self.slot.last_submission.fetch_max(submission, AcqRel);
    }
}

impl<B: Backing> Drop for Hold<B> {
    fn drop(&mut self) {
        self.pool.stats.holds.fetch_sub(1, Relaxed);
        if self.slot.recordings.fetch_sub(1, AcqRel) != 1 {
            return;
        }
        let finished = self.pool.backing.finished();
        let claimed = {
            let mut state = self.pool.lock();
            self.pool.claim(&mut state, &self.slot, finished, true)
        };
        if let Some(slot) = claimed {
            self.pool.reset_claimed(slot);
        }
    }
}

/// The host device's allocators, the title's frames, the host's finished
/// submissions.
///
/// `finished` is the host's FINISHED ([`super::submissions`]). It is stored
/// only after the card ran that submission: a landing of flights
/// (`relay_land`, `settle`) or a waited submission (`submit`), each after a
/// fence wait. Submission numbers are given under the preparation lock and
/// the lists go to the one host queue in that order (the send lock is taken
/// before the preparation lock is let go, and a handed submission keeps it
/// until the sender sent it), so a finished number means every lower one
/// ran too. The three stores are serialized (a waited submission first
/// lands the line, under the preparation lock), but even a value read lower
/// than the truth only refuses a Reset for now (counted, tried again by
/// [`sweep`]); it never allows one too early.
pub(crate) struct Device;

/// Diagnostics: the bytes private memory grew by while slots were made
/// (other threads' allocations land in it too).
#[cfg(feature = "diagnostics")]
pub(crate) static MADE_BYTES: AtomicU64 = AtomicU64::new(0);

impl Backing for Device {
    type Allocator = ID3D12CommandAllocator;

    fn make(&self, number: u32) -> windows::core::Result<ID3D12CommandAllocator> {
        let host = super::host().ok_or_else(windows::core::Error::empty)?;
        #[cfg(feature = "diagnostics")]
        let before = super::private_bytes();
        // SAFETY: plain object creation.
        let allocator: ID3D12CommandAllocator =
            unsafe { host.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)? };
        #[cfg(feature = "diagnostics")]
        MADE_BYTES.fetch_add(super::private_bytes().wrapping_sub(before), Relaxed);
        if super::dred_on() || super::dred_light() {
            super::name(&allocator, || format!("victory shared allocator {number}"));
        }
        Ok(allocator)
    }

    fn reset(&self, allocator: &ID3D12CommandAllocator) -> windows::core::Result<()> {
        // SAFETY: the slot was claimed: no list records on it, and every
        // submission that ran one of its lists has finished.
        unsafe { allocator.Reset() }
    }

    fn frame(&self) -> u64 {
        crate::queue::frames()
    }

    fn finished(&self) -> u64 {
        super::submissions().1
    }
}

/// Shared host lists alive (`crate::host::HostList`), and those of them
/// with a recording (the rest are spares: closed, empty, holding nothing).
pub(crate) static HOST_LISTS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// A lease on the host's pool.
pub(crate) type SharedLease = Lease<Device>;
/// A hold on the host's pool.
pub(crate) type SharedHold = Hold<Device>;

static POOL: OnceLock<Pool<Device>> = OnceLock::new();

/// The host's pool, made at the first lease.
fn pool() -> &'static Pool<Device> {
    POOL.get_or_init(|| {
        let pool = Pool::new(Device, slot_lists(), spare());
        tracing::info!(
            "command allocators are shared (VICTORY_SHARED_ALLOCATORS=1): {} lists per allocator, {} spare",
            pool.lists_most(),
            pool.spare_most()
        );
        pool
    })
}

/// The host's pool, if a lease was ever taken.
pub(crate) fn used() -> Option<&'static Pool<Device>> {
    POOL.get()
}

/// A lease on the host's pool.
pub(crate) fn take() -> windows::core::Result<SharedLease> {
    pool().take()
}

/// [`Pool::sweep`] of the host's pool, if there is one.
pub(crate) fn sweep() {
    if let Some(pool) = used() {
        pool.sweep();
    }
}

/// The memory block's line on the host's pool (`crate::copystat`), once a
/// shared host list was first opened: the allocators alive and by state,
/// their Resets and the refused ones (must stay 0), how many lists each
/// took, the pinned ones, where leases came from; then the host lists that
/// share them and those with an allocator of their own.
#[cfg(feature = "diagnostics")]
pub(crate) fn log_line() {
    let Some(pool) = used() else {
        return;
    };
    let s = &pool.stats;
    let load = |a: &AtomicU64| a.load(Relaxed);
    let ([free, appendable, draining], pinned, oldest, held) = pool.census();
    let (made, released, resets) = (load(&s.made), load(&s.released), load(&s.resets));
    let shared = [0, 1].map(|i| load(&HOST_LISTS[i]));
    // Every host list alive ([`super::ALIVE`]`[0]`) less the shared ones.
    let own = load(&super::ALIVE[0]).saturating_sub(shared[0]);
    tracing::info!(
        "memory, allocators (VICTORY_SHARED_ALLOCATORS): {} alive ({} made, {} released past the {} \
         spare): {} free, {} appendable, {} leased (lists open on them), {} draining; {} recordings \
         held; Resets {} ({:.1} ms), refused {} (must be 0: a recording let go before its flight \
         ended); lists per allocator at its Reset: mean {:.1}, most {}, up to 16 / 64 / 256 / more: \
         {} / {} / {} / {}; pinned (draining {} frames or more): {}, the oldest {} frames with {} \
         recordings held; leases on an appendable / free / new allocator: {} / {} / {} (made in \
         {:.1} ms, private memory grew {:.0} MB meanwhile); given back to append to / retired: {} / \
         {}, retired at a frame change: {}; shared host lists alive {} ({} with a recording, the \
         rest spare), {} idle; host lists with an allocator of their own: {}",
        made.saturating_sub(released),
        made,
        released,
        pool.spare_most(),
        free,
        appendable,
        load(&s.leased),
        draining,
        load(&s.holds),
        resets,
        load(&s.reset_ns) as f64 / 1e6,
        load(&s.refused),
        load(&s.lists_sum) as f64 / resets.max(1) as f64,
        load(&s.lists_most),
        load(&s.lists_by[0]),
        load(&s.lists_by[1]),
        load(&s.lists_by[2]),
        load(&s.lists_by[3]),
        PINNED_FRAMES,
        pinned,
        oldest,
        held,
        load(&s.takes[0]),
        load(&s.takes[1]),
        load(&s.takes[2]),
        load(&s.make_ns) as f64 / 1e6,
        MADE_BYTES.load(Relaxed) as i64 as f64 / (1 << 20) as f64,
        load(&s.given_back[0]),
        load(&s.given_back[1]),
        load(&s.rotated),
        shared[0],
        shared[1],
        crate::list::idle_lists(),
        own,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An allocator that counts its Resets.
    struct Counter {
        resets: AtomicU32,
    }

    /// A pool's surroundings, moved by hand.
    #[derive(Default)]
    struct Fake {
        frame: AtomicU64,
        finished: AtomicU64,
    }

    impl Backing for Fake {
        type Allocator = Counter;
        fn make(&self, _: u32) -> windows::core::Result<Counter> {
            Ok(Counter { resets: AtomicU32::new(0) })
        }
        fn reset(&self, allocator: &Counter) -> windows::core::Result<()> {
            allocator.resets.fetch_add(1, Relaxed);
            Ok(())
        }
        fn frame(&self) -> u64 {
            self.frame.load(Relaxed)
        }
        fn finished(&self) -> u64 {
            self.finished.load(Relaxed)
        }
    }

    fn pool(lists: u32, spare: usize) -> &'static Pool<Fake> {
        Box::leak(Box::new(Pool::new(Fake::default(), lists, spare)))
    }

    fn resets(slot: &Arc<Slot<Counter>>) -> u32 {
        slot.allocator.resets.load(Relaxed)
    }

    #[test]
    fn two_lists_record_in_turn_on_one_slot() {
        let pool = pool(256, 16);
        let first = pool.take().unwrap();
        let a = first.hold();
        let slot = first.slot().clone();
        first.give_back();
        let second = pool.take().unwrap();
        assert!(Arc::ptr_eq(second.slot(), &slot), "the second list appends on the slot the first gave back");
        let b = second.hold();
        assert_eq!(slot.lists.load(Relaxed), 2);
        assert_eq!(slot.recordings.load(Relaxed), 2);
        second.give_back();
        assert_eq!(pool.stats.made.load(Relaxed), 1);
        drop((a, b));
        // Not retired: nothing is reset, the slot takes more lists.
        assert_eq!(resets(&slot), 0);
        assert_eq!(pool.census().0, [0, 1, 0]);
    }

    #[test]
    fn two_open_lists_never_share_a_slot() {
        let pool = pool(256, 16);
        let a = pool.take().unwrap();
        let b = pool.take().unwrap();
        assert!(!Arc::ptr_eq(a.slot(), b.slot()));
        assert_eq!(pool.stats.leased.load(Relaxed), 2);
        drop((a, b));
        assert_eq!(pool.stats.leased.load(Relaxed), 0);
        assert_eq!(pool.census().0, [0, 2, 0]);
    }

    #[test]
    fn a_retired_slot_resets_at_its_last_hold() {
        let pool = pool(2, 16);
        let lease = pool.take().unwrap();
        let a = lease.hold();
        lease.give_back();
        let lease = pool.take().unwrap();
        let b = lease.hold();
        let slot = lease.slot().clone();
        // Its second list: retired at the give-back, still held.
        lease.give_back();
        assert_eq!(pool.census().0, [0, 0, 1]);
        assert_eq!(pool.stats.given_back[1].load(Relaxed), 1);
        drop(a);
        assert_eq!(resets(&slot), 0);
        drop(b);
        assert_eq!(resets(&slot), 1);
        assert_eq!(pool.census().0, [1, 0, 0]);
        assert_eq!(pool.stats.lists_most.load(Relaxed), 2);
        assert_eq!(pool.stats.lists_by[0].load(Relaxed), 1);
        // The next lease takes it, reset, from the free ones.
        let lease = pool.take().unwrap();
        assert!(Arc::ptr_eq(lease.slot(), &slot));
        assert_eq!(slot.lists.load(Relaxed), 0);
        assert_eq!(pool.stats.takes[1].load(Relaxed), 1);
    }

    #[test]
    fn a_reset_is_refused_while_its_submission_runs_and_done_by_a_sweep() {
        let pool = pool(256, 16);
        let lease = pool.take().unwrap();
        let hold = lease.hold();
        hold.sent(5);
        let slot = lease.slot().clone();
        lease.give_back();
        pool.backing.frame.store(1, Relaxed);
        pool.backing.finished.store(3, Relaxed);
        pool.sweep();
        assert_eq!(pool.census().0, [0, 0, 1], "retired by the frame change");
        // Let go too early: refused and counted.
        drop(hold);
        assert_eq!(pool.stats.refused.load(Relaxed), 1);
        assert_eq!(resets(&slot), 0);
        pool.sweep();
        assert_eq!(resets(&slot), 0);
        assert_eq!(pool.stats.refused.load(Relaxed), 1, "a sweep only tries again");
        pool.backing.finished.store(5, Relaxed);
        pool.sweep();
        assert_eq!(resets(&slot), 1);
        assert_eq!(pool.census().0, [1, 0, 0]);
    }

    #[test]
    fn slots_rotate_when_the_frame_changes() {
        let pool = pool(256, 16);
        let lease = pool.take().unwrap();
        let hold = lease.hold();
        let old = lease.slot().clone();
        lease.give_back();
        pool.backing.frame.store(1, Relaxed);
        let lease = pool.take().unwrap();
        assert!(!Arc::ptr_eq(lease.slot(), &old), "a new frame records on another slot");
        assert_eq!(pool.stats.rotated.load(Relaxed), 1);
        drop(hold);
        assert_eq!(resets(&old), 1);
        // A lease of the old frame given back in the new one retires.
        pool.backing.frame.store(2, Relaxed);
        let _held = lease.hold();
        lease.give_back();
        assert_eq!(pool.stats.given_back[1].load(Relaxed), 1);
        assert_eq!(pool.census().0, [1, 0, 1]);
    }

    #[test]
    fn free_slots_past_the_spare_ones_are_released() {
        let pool = pool(1, 1);
        let a = pool.take().unwrap();
        let b = pool.take().unwrap();
        let (held_a, held_b) = (a.hold(), b.hold());
        a.give_back();
        b.give_back();
        assert_eq!(pool.census().0, [0, 0, 2]);
        drop((held_a, held_b));
        assert_eq!(pool.stats.resets.load(Relaxed), 2);
        assert_eq!(pool.stats.released.load(Relaxed), 1);
        assert_eq!(pool.census().0, [1, 0, 0]);
    }

    #[test]
    fn a_slot_drained_before_its_retire_resets_at_the_retire() {
        let pool = pool(256, 16);
        let lease = pool.take().unwrap();
        let hold = lease.hold();
        hold.sent(2);
        lease.give_back();
        pool.backing.finished.store(2, Relaxed);
        drop(hold);
        assert_eq!(pool.stats.resets.load(Relaxed), 0, "appendable: not reset");
        pool.backing.frame.store(1, Relaxed);
        pool.sweep();
        assert_eq!(pool.stats.resets.load(Relaxed), 1);
        assert_eq!(pool.stats.refused.load(Relaxed), 0);
        assert_eq!(pool.census().0, [1, 0, 0]);
    }

    #[test]
    fn many_threads_never_lease_one_slot_twice() {
        let pool = pool(8, 4);
        let threads: Vec<_> = (0..8)
            .map(|t| {
                std::thread::spawn(move || {
                    let mut holds = Vec::new();
                    for i in 0..500u64 {
                        let lease = pool.take().unwrap();
                        // The one holder: nobody else may be on the slot.
                        assert_eq!(lease.slot().recordings.fetch_add(1000, AcqRel) / 1000, 0);
                        holds.push(lease.hold());
                        lease.slot().recordings.fetch_sub(1000, AcqRel);
                        lease.give_back();
                        if i % 7 == 0 {
                            holds.clear();
                        }
                        if t == 0 && i % 50 == 0 {
                            pool.backing.frame.fetch_add(1, Relaxed);
                        }
                    }
                })
            })
            .collect();
        threads.into_iter().for_each(|t| t.join().unwrap());
        pool.backing.frame.fetch_add(1, Relaxed);
        pool.sweep();
        assert_eq!(pool.stats.holds.load(Relaxed), 0);
        assert_eq!(pool.stats.leased.load(Relaxed), 0);
        assert_eq!(pool.stats.refused.load(Relaxed), 0);
        let ([free, appendable, draining], ..) = pool.census();
        assert_eq!((appendable, draining), (0, 0));
        assert!(free <= 4);
    }
}
