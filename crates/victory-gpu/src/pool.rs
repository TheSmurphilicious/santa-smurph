//! Host memory for the textures the title fills, and for their staging
//! buffers, cut from blocks made once.
//!
//! Each such texture had an allocation of its own and its staging buffer
//! another. On an RX 7900 XTX an allocation takes about 310 microseconds
//! whatever its size, on one thread (`texture::allocation_costs`), and a
//! texture cut from a block 6: the pass that makes the textures shaders
//! pick by index (`draw.rs` `heap_textures`) got through 350-500 of the
//! 24,000 queued when the world loads in each of its 250 ms turns, some
//! forty seconds of a world without its textures.
//! `VICTORY_TEXTURE_POOL=0` makes every one an allocation of its own again.
//!
//! A piece given back is used again only two seconds later (nothing the card
//! was told before that is still running: Windows resets a card that takes
//! that long over one submission), and by then no list names it (the owners' rule, as for allocations of their own): a
//! texture's piece comes back when the last reference to the host texture
//! goes (an object of ours the texture holds says so), a staging buffer's
//! when the last list that recorded its copy is reset.

use std::collections::{BTreeMap, VecDeque};
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{GUID, HRESULT, IUnknown, Interface};

/// Bytes of a block; pieces of more than half of one are not pooled (with
/// blocks made ahead, [`ahead`]: of more than one).
const BLOCK: u64 = 64 << 20;
/// Blocks with nothing in them that are kept.
const SPARE: usize = 2;
/// The same while the card has room ([`room`]): 4 GiB of them.
const SPARE_KEPT: usize = 64;
/// The same of blocks of staging buffers, which are the PC's memory: run
/// crash-1 held 5.2 GB of them.
const STAGING_KEPT: usize = 8;
/// How many are kept now.
static SPARES: AtomicUsize = AtomicUsize::new(SPARE);
/// How many empty staging blocks are kept now with `VICTORY_STAGING_CAP_OWN=1`
/// ([`room`]); `usize::MAX` = not set (the staging pool follows [`SPARES`]).
static STAGING_SPARES: AtomicUsize = AtomicUsize::new(usize::MAX);
/// Staging blocks made since the start, and pieces cut from blocks that
/// were there ([`staging`]).
static STAGING_MADE: AtomicU64 = AtomicU64::new(0);
static STAGING_REUSED: AtomicU64 = AtomicU64::new(0);

/// Sets how many empty blocks stay, by the card's memory (budget and use):
/// [`SPARE_KEPT`] below 85 % ([`crate::host::keep_freed`]), else [`SPARE`].
/// Asked once a second.
pub(crate) fn room(memory: Option<[u64; 4]>) {
    let pressure = crate::residency::pressured();
    let limit = spares(memory, crate::host::keep_freed() && !pressure);
    SPARES.store(limit, Ordering::Relaxed);
    let tick = now();
    // A full pool can become idle while another subsystem needs the VRAM.
    // A busy allocator observes the new limit on its next allocation or tick.
    if let Ok(mut pool) = TEXTURES.try_lock() {
        pool.reclaim(tick, limit, true);
    }
    // (Empty unless `VICTORY_COPY_POOL=1`.)
    for copies in [&COPIES_CPU, &COPIES_CARD] {
        if let Ok(mut pool) = copies.try_lock() {
            pool.reclaim(tick, limit, true);
        }
    }
    if let Ok(mut pool) = STAGING.try_lock() {
        if let Some(most) = staging_most() {
            // Held: never let go below the cap (pressure or not), never
            // grown past it ([`Pool::grow`]).
            pool.most = most;
            pool.cap = most;
            STAGING_SPARES.store(most, Ordering::Relaxed);
            pool.reclaim(tick, most, true);
            return;
        }
        pool.most = staging_kept();
        let own = staging_cap_own();
        let staging_limit = staging_spares(own, pool.most, pressure, crate::residency::critical_commit(), limit);
        if own {
            STAGING_SPARES.store(staging_limit, Ordering::Relaxed);
        }
        pool.reclaim(tick, staging_limit, true);
    }
}

/// `VICTORY_STAGING_MOST=<n>` (unset: as before): the staging pool holds at
/// most `n` blocks of 64 MB and keeps every one it made, empty or not,
/// whatever the PC's memory says (`VICTORY_STAGING_KEPT`/`_CAP_OWN` and the
/// pressure rule are not asked). Why: a staging block let go is destroyed at
/// once (pair 204350/204647, `VICTORY_STAGING_REFS`) yet its commit stays,
/// so letting go under pressure only made the pool make blocks again: 249
/// made in 63 s with KEPT=3, 231 regions of 64 MB write-combined for ~49
/// alive, and the PC out of commit at 77 s. Past the cap a staging is not
/// pooled: a speculative (picked by index) upload waits
/// ([`staging_full`]), any other gets a buffer of its own, as when the pool
/// is off.
fn staging_most() -> Option<usize> {
    static MOST: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
    *MOST.get_or_init(|| std::env::var("VICTORY_STAGING_MOST").ok().and_then(|v| v.trim().parse().ok()).filter(|&n| n > 0))
}

/// With `VICTORY_STAGING_MOST`: whether the staging pool is at its cap (a
/// speculative upload the pool refused waits instead of making a buffer of
/// its own). Unset: never.
pub(crate) fn staging_full() -> bool {
    staging_most().is_some_and(|most| lock(&STAGING).blocks() >= most)
}

/// How many empty staging blocks stay. By default (`own` false) the card's
/// rule `card` ([`spares`]) applies to them too, so in a texture burst the
/// pool swings between ~65 blocks and 2 and makes its 64 MB upload buffers
/// again. With `own` (`VICTORY_STAGING_CAP_OWN=1`) the card is not asked:
/// `kept` ([`staging_kept`]), less to 1 under the PC's memory pressure and 0
/// when its commit is critical ([`crate::residency::pressured`],
/// [`crate::residency::critical_commit`]: the same signals as before, they
/// are what the PC's memory side of this pool answers to; making a block
/// stays behind [`crate::residency::allow_staging_growth`] at [`staging`]).
fn staging_spares(own: bool, kept: usize, pressure: bool, critical: bool, card: usize) -> usize {
    if critical {
        0
    } else if pressure {
        1
    } else if own {
        kept
    } else {
        card
    }
}

/// `VICTORY_STAGING_CAP_OWN=1`: the staging pool's spare limit follows only
/// `VICTORY_STAGING_KEPT` (default [`STAGING_KEPT`]) and the PC's memory,
/// not the card's 85 % rule that also sets the texture pool's. Unset = the
/// old coupling.
fn staging_cap_own() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("VICTORY_STAGING_CAP_OWN").is_ok_and(|v| v.trim() == "1"))
}

fn spares(memory: Option<[u64; 4]>, keep: bool) -> usize {
    match memory {
        Some([budget, used, ..]) if keep && u128::from(used) * 100 < u128::from(budget) * 85 => {
            spare_kept_for(budget, spare_kept(), crate::resource::reserves_by_budget())
        }
        _ => SPARE,
    }
}

/// The empty blocks kept on a card of `budget` bytes: `kept` as before, or
/// with `VICTORY_RESERVES_BY_BUDGET=1` (`by_budget`) no more than a
/// twentieth of the budget in blocks (16 GB: 11, 8 GB: 6), and never under
/// [`SPARE`]. The spares cost the card and the process's commit alike.
fn spare_kept_for(budget: u64, kept: usize, by_budget: bool) -> usize {
    if !by_budget {
        return kept;
    }
    let share = usize::try_from(budget / 20 / BLOCK).unwrap_or(usize::MAX);
    kept.min(share).max(SPARE)
}

/// Empty texture blocks kept while the card has room: `VICTORY_POOL_SPARE`
/// (unset: [`SPARE_KEPT`], as before). Fewer = less of the card's memory
/// held idle, a 64 MB heap made again (off the lane) when one is needed.
fn spare_kept() -> usize {
    static KEPT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *KEPT.get_or_init(|| {
        std::env::var("VICTORY_POOL_SPARE").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(SPARE_KEPT)
    })
}

/// The most empty staging blocks kept: `VICTORY_STAGING_KEPT` (unset:
/// [`STAGING_KEPT`], as before). Fewer = less upload memory held idle, a
/// 64 MB upload buffer made again on the texture pass when one is needed.
fn staging_kept() -> usize {
    static KEPT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *KEPT.get_or_init(|| {
        std::env::var("VICTORY_STAGING_KEPT").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(STAGING_KEPT)
    })
}

/// Milliseconds until a piece given back is used again. (It was three
/// frames, a tenth of a second while the title shows a loading screen at 30
/// a second, with up to 18 submissions in the air.)
const REST: u64 = 2500;

fn now() -> u64 {
    crate::host::now_ms()
}

pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_TEXTURE_POOL").is_none_or(|v| v != "0"))
}

/// How many blocks of textures are made ahead, so that one has been there
/// for a while when its first piece is taken (`VICTORY_RIPE_BLOCKS`, 12;
/// 0: none, and new blocks are used at once, as before).
///
/// A page fault of lists already on the card, in a texture made the same
/// tenth of a second as the first piece of a block made for it, lost the
/// device in runs n08 and n11 (2026-11-25): the title gives a slot that
/// those lists read by index a new texture. Why the card does not have the
/// new block's addresses yet is not known (n11 waited for `MakeResident`;
/// `indirect::tests::new_blocks_under_readers` never loses it). A block that
/// every submission begun before its making has left behind ([`Ripe`]) has
/// no such lists: pieces are cut from those first.
fn ahead() -> usize {
    static AHEAD: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *AHEAD.get_or_init(|| std::env::var("VICTORY_RIPE_BLOCKS").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(12))
}

/// Submissions begun and finished ([`crate::host::submissions`]), and how
/// many blocks to make ahead (0: every block is ripe at once).
#[derive(Clone, Copy)]
struct Ripe {
    started: u64,
    finished: u64,
    ahead: usize,
}

impl Ripe {
    const ALL: Ripe = Ripe { started: 0, finished: 0, ahead: 0 };

    fn now() -> Ripe {
        let (started, finished) = crate::host::submissions();
        // Not more than are kept ([`room`]): they would go and be made again.
        Ripe { started, finished, ahead: ahead().min(SPARES.load(Ordering::Relaxed)) }
    }

    fn is<B>(self, block: &Block<B>) -> bool {
        self.ahead == 0 || block.made <= self.finished
    }
}

/// Pieces cut from blocks that were not ripe, for want of a ripe one.
static UNRIPE: AtomicU64 = AtomicU64::new(0);

/// The free ranges of a block: start and length, never two that touch.
struct Ranges(BTreeMap<u64, u64>);

impl Ranges {
    fn new(size: u64) -> Ranges {
        Ranges(BTreeMap::from([(0, size)]))
    }

    /// The lowest place for `len` bytes at a multiple of `align`.
    fn take(&mut self, len: u64, align: u64) -> Option<u64> {
        let (start, size, at) = self.0.iter().find_map(|(&start, &size)| {
            let at = start.next_multiple_of(align);
            (at + len <= start + size).then_some((start, size, at))
        })?;
        self.0.remove(&start);
        if at > start {
            self.0.insert(start, at - start);
        }
        if at + len < start + size {
            self.0.insert(at + len, start + size - at - len);
        }
        Some(at)
    }

    fn give(&mut self, mut start: u64, mut len: u64) {
        if let Some((&before, &size)) = self.0.range(..start).next_back()
            && before + size == start
        {
            self.0.remove(&before);
            (start, len) = (before, len + size);
        }
        if let Some(size) = self.0.remove(&(start + len)) {
            len += size;
        }
        self.0.insert(start, len);
    }

    fn whole(&self, size: u64) -> bool {
        self.0.get(&0) == Some(&size)
    }

    /// The free bytes, all ranges together.
    fn bytes(&self) -> u64 {
        self.0.values().sum()
    }
}

/// A part of a block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Piece {
    block: usize,
    start: u64,
    len: u64,
}

struct Block<B> {
    memory: B,
    free: Ranges,
    /// The end of the highest piece ever taken: above it the memory is as
    /// it was made (zeros).
    used_to: u64,
    /// The newest submission begun when it was made ([`Ripe`]).
    made: u64,
    /// When that was (ms).
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    since: u64,
    /// When it was marked to be emptied ([`Pool::drain`], ms): no piece is
    /// cut from it then, and it goes once it is whole. `None`: as any.
    draining: Option<u64>,
}

/// When [`Pool::drain`] marks blocks to be emptied: holes (free bytes in
/// blocks that are not whole) of at least `floor` and `percent` % of all the
/// blocks' bytes; the sparsest first, until the bytes still used in the
/// blocks marked would pass `most_used`; a mark older than `expire_ms` goes.
#[derive(Clone, Copy)]
struct Drain {
    floor: u64,
    percent: u64,
    most_used: u64,
    expire_ms: u64,
}

impl Drain {
    /// For the blocks of textures ([`compact_on`]).
    const TEXTURES: Drain = Drain { floor: 512 << 20, percent: 10, most_used: 256 << 20, expire_ms: 30_000 };
}

struct Pool<B> {
    /// `None`: a block let go, its place to be used again.
    blocks: Vec<Option<Block<B>>>,
    /// Pieces given back, and when each may be used again.
    resting: VecDeque<(u64, Piece)>,
    /// The empty blocks it was last told to keep, and the most it keeps.
    spare: usize,
    most: usize,
    /// The most blocks alive ([`staging_most`]); `usize::MAX`: no cap.
    cap: usize,
    retry_growth_at: u64,
    /// Its own limit of empty blocks kept when it is set (not `usize::MAX`);
    /// `None` or unset: [`SPARES`].
    own: Option<&'static AtomicUsize>,
    /// Since the start ([`Pool::drain`]): blocks marked to be emptied, of
    /// them let go once whole, and marks that went after `expire_ms`.
    marked: u64,
    drained: u64,
    expired: u64,
}

impl<B: Clone + 'static> Pool<B> {
    const fn new(most: usize) -> Pool<B> {
        Pool {
            blocks: Vec::new(),
            resting: VecDeque::new(),
            spare: 0,
            most,
            cap: usize::MAX,
            retry_growth_at: 0,
            own: None,
            marked: 0,
            drained: 0,
            expired: 0,
        }
    }

    /// The same with a limit of its own that [`rested`](Pool::rested) uses
    /// while it is set.
    const fn with_own(most: usize, own: &'static AtomicUsize) -> Pool<B> {
        Pool {
            blocks: Vec::new(),
            resting: VecDeque::new(),
            spare: 0,
            most,
            cap: usize::MAX,
            retry_growth_at: 0,
            own: Some(own),
            marked: 0,
            drained: 0,
            expired: 0,
        }
    }

    /// A piece of `len` bytes and the memory it lies in, and whether that
    /// part was ever used before; `make` makes a block when none has room.
    fn take(&mut self, len: u64, align: u64, now: u64, make: impl FnMut() -> Option<B>) -> Option<(Piece, B, bool)> {
        self.take_ripe(len, align, now, Ripe::ALL, make)
    }

    /// The same from a block that is ripe, if one has room; `make` makes one
    /// ahead too, when few are empty.
    fn take_ripe(
        &mut self,
        len: u64,
        align: u64,
        now: u64,
        ripe: Ripe,
        mut make: impl FnMut() -> Option<B>,
    ) -> Option<(Piece, B, bool)> {
        // With blocks made ahead, what would be an allocation of its own (and
        // new when the card first reads it) lies in one of those too.
        if len == 0 || len > if ripe.ahead > 0 { BLOCK } else { BLOCK / 2 } {
            return None;
        }
        self.rested(now);
        let mut found = None;
        // (Never from a block being emptied, [`Pool::drain`].)
        for (i, block) in self.blocks.iter_mut().enumerate() {
            if let Some(block) = block
                && block.draining.is_none()
                && ripe.is(block)
                && let Some(start) = block.free.take(len, align)
            {
                found = Some((i, start));
                break;
            }
        }
        if found.is_none() && ripe.ahead > 0 {
            // The one that has been there the longest.
            let mut unripe: Vec<(u64, usize)> = self
                .blocks
                .iter()
                .enumerate()
                .filter_map(|(i, b)| b.as_ref().filter(|b| b.draining.is_none()).map(|b| (b.made, i)))
                .collect();
            unripe.sort_unstable();
            found = unripe.into_iter().find_map(|(_, i)| Some((i, self.blocks[i].as_mut()?.free.take(len, align)?)));
        }
        // A failed 64 MiB block must not trigger another driver call for each
        // small texture. Existing free ranges remain usable during backoff.
        let (i, start) = match found {
            Some(found) => found,
            None => {
                let memory = self.grow(now, &mut make)?;
                let i = self.add(memory, ripe.started);
                (i, self.blocks[i].as_mut()?.free.take(len, align)?)
            }
        };
        if ripe.ahead > 0 {
            if !ripe.is(self.blocks[i].as_ref()?) {
                let n = UNRIPE.fetch_add(1, Ordering::Relaxed) + 1;
                if n.is_power_of_two() {
                    tracing::info!("textures cut from blocks made while lists ran that still run: {n}");
                }
            }
            let empty = self.blocks.iter().flatten().filter(|b| b.draining.is_none() && b.free.whole(BLOCK)).count();
            if empty < ripe.ahead
                && let Some(memory) = self.grow(now, &mut make)
            {
                self.add(memory, ripe.started);
            }
        }
        let block = self.blocks[i].as_mut()?;
        let again = start < block.used_to;
        block.used_to = block.used_to.max(start + len);
        Some((Piece { block: i, start, len }, block.memory.clone(), again))
    }

    fn grow(&mut self, now: u64, make: &mut impl FnMut() -> Option<B>) -> Option<B> {
        // (At the cap: refused without the back-off, a piece given back is
        // used at once.)
        if now < self.retry_growth_at || self.blocks() >= self.cap {
            return None;
        }
        let block = make();
        if block.is_none() {
            self.retry_growth_at = now.saturating_add(500);
        }
        block
    }

    fn add(&mut self, memory: B, made: u64) -> usize {
        let i = match self.blocks.iter().position(Option::is_none) {
            Some(i) => i,
            None => {
                self.blocks.push(None);
                self.blocks.len() - 1
            }
        };
        self.blocks[i] =
            Some(Block { memory, free: Ranges::new(BLOCK), used_to: 0, made, since: crate::host::now_ms(), draining: None });
        i
    }

    fn give(&mut self, piece: Piece, now: u64) {
        self.resting.push_back((now + REST, piece));
    }

    /// Makes the pieces that rested long enough free, and lets go of empty
    /// blocks past [`SPARE`].
    fn rested(&mut self, now: u64) {
        let own = self.own.map_or(usize::MAX, |own| own.load(Ordering::Relaxed));
        self.reclaim(now, if own == usize::MAX { SPARES.load(Ordering::Relaxed) } else { own }, false);
    }

    fn reclaim(&mut self, now: u64, limit: usize, sweep: bool) {
        let mut any = false;
        while let Some(&(ready, piece)) = self.resting.front()
            && ready <= now
        {
            self.resting.pop_front();
            if let Some(block) = self.blocks[piece.block].as_mut() {
                block.free.give(piece.start, piece.len);
                any |= block.free.whole(BLOCK);
            }
        }
        // (Without a piece given back too, once there is less room.)
        let most = limit.min(self.most);
        let previous = std::mem::replace(&mut self.spare, most);
        if sweep || any || most < previous {
            let mut spare = 0;
            for block in &mut self.blocks {
                // A block being emptied goes once whole, and is no spare.
                if block.as_ref().is_some_and(|b| b.draining.is_some() && b.free.whole(BLOCK))
                    && let Some(gone) = block.take()
                {
                    self.drained += 1;
                    let_go(&gone.memory);
                    continue;
                }
                if block.as_ref().is_some_and(|b| b.free.whole(BLOCK)) {
                    spare += 1;
                    if spare > most
                        && let Some(gone) = block.take()
                    {
                        let_go(&gone.memory);
                    }
                }
            }
        }
    }

    fn blocks(&self) -> usize {
        self.blocks.iter().flatten().count()
    }

    /// Marks blocks to be emptied when the pool holds too many holes (free
    /// bytes in blocks that are not whole), the sparsest first (fewest bytes
    /// used), so that what is let go of them leaves whole blocks that go
    /// ([`Pool::reclaim`]). Marks older than `limits.expire_ms` go first: a
    /// block that does not empty (its pieces are held) is used again. Not
    /// more is marked than `limits.most_used` bytes still used in all the
    /// blocks being emptied, but one if none is. The holes, in bytes.
    fn drain(&mut self, now: u64, limits: Drain) -> u64 {
        for block in self.blocks.iter_mut().flatten() {
            if block.draining.is_some_and(|at| now.saturating_sub(at) > limits.expire_ms) {
                block.draining = None;
                self.expired += 1;
            }
        }
        let holes: u64 = self.blocks.iter().flatten().filter(|b| !b.free.whole(BLOCK)).map(|b| b.free.bytes()).sum();
        let all = self.blocks() as u64 * BLOCK;
        if holes < limits.floor.max(all / 100 * limits.percent) {
            return holes;
        }
        let used = |b: &Block<B>| BLOCK - b.free.bytes();
        let mut draining = self.blocks.iter().flatten().filter(|b| b.draining.is_some()).count();
        let mut held: u64 = self.blocks.iter().flatten().filter(|b| b.draining.is_some()).map(used).sum();
        let mut sparse: Vec<(u64, usize)> = self
            .blocks
            .iter()
            .enumerate()
            .filter_map(|(i, b)| b.as_ref().filter(|b| b.draining.is_none() && !b.free.whole(BLOCK)).map(|b| (used(b), i)))
            .collect();
        sparse.sort_unstable();
        for (bytes, i) in sparse {
            if draining > 0 && held + bytes > limits.most_used {
                break;
            }
            if let Some(block) = self.blocks[i].as_mut() {
                block.draining = Some(now);
                self.marked += 1;
                draining += 1;
                held += bytes;
            }
        }
        holes
    }
}

/// A mapped upload buffer's memory.
#[derive(Clone)]
struct Upload(ID3D12Resource, *mut u8);
// SAFETY: the mapping is written by the owners of its pieces, each its own.
unsafe impl Send for Upload {}

static TEXTURES: Mutex<Pool<ID3D12Heap>> = Mutex::new(Pool::new(SPARE_KEPT));
static STAGING: Mutex<Pool<Upload>> = Mutex::new(Pool::with_own(STAGING_KEPT, &STAGING_SPARES));
/// Blocks of buffers for the host copies of title buffers
/// ([`copy_buffer`]): the CPU's side of each, and the card's.
static COPIES_CPU: Mutex<Pool<ID3D12Heap>> = Mutex::new(Pool::new(SPARE));
static COPIES_CARD: Mutex<Pool<ID3D12Heap>> = Mutex::new(Pool::new(SPARE));

fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Bytes of the pieces textures hold now.
static HELD: AtomicU64 = AtomicU64::new(0);

/// Bytes of the texture blocks no texture holds: the card's memory in use
/// by us that new textures take first.
pub(crate) fn texture_room() -> u64 {
    (lock(&TEXTURES).blocks() as u64 * BLOCK).saturating_sub(HELD.load(Ordering::Relaxed))
}

/// For the memory line: blocks of textures and of staging buffers, in MiB.
#[cfg(feature = "diagnostics")]
pub(crate) fn memory() -> [u64; 2] {
    [lock(&TEXTURES).blocks() as u64 * (BLOCK >> 20), lock(&STAGING).blocks() as u64 * (BLOCK >> 20)]
}

/// For the memory line: blocks of the CPU's sides and of the card's sides of
/// host copies of title buffers ([`copy_buffer`]), in MiB.
#[cfg(feature = "diagnostics")]
pub(crate) fn copies_memory() -> [u64; 2] {
    [lock(&COPIES_CPU).blocks() as u64 * (BLOCK >> 20), lock(&COPIES_CARD).blocks() as u64 * (BLOCK >> 20)]
}

/// For the memory census (`VICTORY_UPLOAD_CENSUS`), of the blocks of
/// textures then of the blocks of staging buffers: blocks alive, of them
/// empty (spare), of those made `idle_ms` or longer ago (a block knows when
/// it was made, not when a piece of it was last used), and pieces resting;
/// then the bytes of the staging blocks in physical memory (sampled).
#[cfg(feature = "diagnostics")]
pub(crate) fn census(idle_ms: u64) -> [u64; 9] {
    let now = now();
    let mut out = [0u64; 9];
    {
        let pool = lock(&TEXTURES);
        for block in pool.blocks.iter().flatten() {
            out[0] += 1;
            if block.free.whole(BLOCK) {
                out[1] += 1;
                if now.saturating_sub(block.since) >= idle_ms {
                    out[2] += 1;
                }
            }
        }
        out[3] = pool.resting.len() as u64;
    }
    {
        let pool = lock(&STAGING);
        for block in pool.blocks.iter().flatten() {
            out[4] += 1;
            if block.free.whole(BLOCK) {
                out[5] += 1;
                if now.saturating_sub(block.since) >= idle_ms {
                    out[6] += 1;
                }
            }
            out[8] += crate::copystat::resident_sampled(block.memory.1 as usize, BLOCK);
        }
        out[7] = pool.resting.len() as u64;
    }
    out
}

/// For the block census (`VICTORY_POOL_CENSUS=1`, `resource.rs`
/// `pool_census`): each block of textures by index, `None` where one was
/// let go: the bytes its pieces take (all but its free ranges), of them the
/// pieces resting (given back, free once they have rested), and its largest
/// free range. `None` while the pool is busy (asked again a second later).
#[cfg(feature = "diagnostics")]
pub(crate) const CENSUS_BLOCK: u64 = BLOCK;

/// How full a block is for the block census, by the bytes its pieces take:
/// 0 empty, 1 under a quarter, 2 a quarter to three quarters, 3 more.
#[cfg(any(feature = "diagnostics", test))]
pub(crate) fn fill_class(taken: u64) -> usize {
    if taken == 0 {
        0
    } else if taken * 4 < BLOCK {
        1
    } else if taken * 4 <= BLOCK * 3 {
        2
    } else {
        3
    }
}

#[cfg(feature = "diagnostics")]
pub(crate) fn block_census() -> Option<Vec<Option<[u64; 3]>>> {
    let pool = TEXTURES.try_lock().ok()?;
    let mut out: Vec<Option<[u64; 3]>> = pool
        .blocks
        .iter()
        .map(|b| b.as_ref().map(|b| [BLOCK - b.free.bytes(), 0, b.free.0.values().copied().max().unwrap_or(0)]))
        .collect();
    for &(_, piece) in &pool.resting {
        if let Some(Some(block)) = out.get_mut(piece.block) {
            block[1] += piece.len;
        }
    }
    Some(out)
}

/// A block the pool lets go of ([`Pool::reclaim`]): with
/// `VICTORY_STAGING_REFS=1` (diagnostics) a staging block's references are
/// told ([`staging_refs`]); else nothing, the block simply drops.
fn let_go<B: 'static>(_memory: &B) {
    #[cfg(feature = "diagnostics")]
    if let Some(upload) = (_memory as &dyn std::any::Any).downcast_ref::<Upload>() {
        staging_refs::let_go(&upload.0);
    }
}

/// `VICTORY_STAGING_REFS=1` (diagnostics only; unset: nothing is attached or
/// logged, as before): does a staging block the pool lets go of really go?
/// Each block made carries an object of ours in its private data, which the
/// runtime releases when the buffer is destroyed (its last reference gone).
/// Logged: at each let-go the buffer's other references (lists that recorded
/// a copy from it, stagings), and at each destruction the counts made / let
/// go / destroyed. Destroyed far below let-go = a reference of ours holds
/// them; destroyed = let-go while the write-combined commit stays = the
/// driver holds it.
#[cfg(feature = "diagnostics")]
mod staging_refs {
    use super::*;

    static MADE: AtomicU64 = AtomicU64::new(0);
    static LET_GO: AtomicU64 = AtomicU64::new(0);
    static HELD_AT_LET_GO: AtomicU64 = AtomicU64::new(0);
    static DESTROYED: AtomicU64 = AtomicU64::new(0);

    const KEY: GUID = GUID::from_u128(0x3b1d4c7e_9f20_4a8e_b6c1_5e2a7d90f4c3);

    fn on() -> bool {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ON.get_or_init(|| std::env::var("VICTORY_STAGING_REFS").is_ok_and(|v| v.trim() == "1"))
    }

    #[repr(C)]
    struct Gone {
        methods: &'static [*const (); 3],
        references: AtomicU32,
    }

    static GONE: Methods = Methods([query as *const (), add_ref as *const (), release as *const ()]);

    unsafe extern "system" fn query(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
        // SAFETY: COM's arguments.
        unsafe {
            if out.is_null() {
                return HRESULT(0x8000_4003_u32 as i32);
            }
            if iid.as_ref().is_some_and(|iid| *iid == IUnknown::IID) {
                add_ref(this);
                *out = this;
                return HRESULT(0);
            }
            *out = std::ptr::null_mut();
        }
        HRESULT(0x8000_4002_u32 as i32)
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        // SAFETY: one of ours, alive while a reference to it is.
        unsafe { (*this.cast::<Gone>()).references.fetch_add(1, Ordering::Relaxed) + 1 }
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        // SAFETY: as above; the last reference frees the box it was made as.
        unsafe {
            let left = (*this.cast::<Gone>()).references.fetch_sub(1, Ordering::AcqRel) - 1;
            if left == 0 {
                drop(Box::from_raw(this.cast::<Gone>()));
                let destroyed = DESTROYED.fetch_add(1, Ordering::Relaxed) + 1;
                tracing::info!(
                    "STAGING-REFS destroyed (last reference gone): {destroyed}; made {}, let go by the pool {}",
                    MADE.load(Ordering::Relaxed),
                    LET_GO.load(Ordering::Relaxed)
                );
            }
            left
        }
    }

    /// A block just made: it says when it is destroyed.
    pub(super) fn watch(buffer: &ID3D12Resource) {
        if !on() {
            return;
        }
        MADE.fetch_add(1, Ordering::Relaxed);
        let made = Box::into_raw(Box::new(Gone { methods: &GONE.0, references: AtomicU32::new(1) }));
        // SAFETY: a COM object of ours with one reference, which this takes
        // and drops at the end; the buffer takes its own.
        unsafe {
            let object = IUnknown::from_raw(made.cast());
            if buffer.SetPrivateDataInterface(&KEY, &object).is_err() {
                tracing::info!("STAGING-REFS: private data refused, this block is not watched");
            }
        }
    }

    /// The pool lets go of `buffer`: its references other than the pool's.
    pub(super) fn let_go(buffer: &ID3D12Resource) {
        if !on() {
            return;
        }
        let raw = buffer.as_raw();
        // SAFETY: a live COM object; one AddRef then one Release leaves its
        // count as it was and returns it.
        let count = unsafe {
            let methods = &**raw.cast::<*const windows::core::IUnknown_Vtbl>();
            (methods.AddRef)(raw);
            (methods.Release)(raw)
        };
        let others = u64::from(count.saturating_sub(1));
        let n = LET_GO.fetch_add(1, Ordering::Relaxed) + 1;
        let held = HELD_AT_LET_GO.fetch_add(u64::from(others > 0), Ordering::Relaxed) + u64::from(others > 0);
        tracing::info!(
            "STAGING-REFS let go: {others} other references; let go {n} (of them still referenced then {held}), made {}, destroyed {}",
            MADE.load(Ordering::Relaxed),
            DESTROYED.load(Ordering::Relaxed)
        );
    }
}

/// Part of a block of mapped upload memory, back in the pool when dropped.
pub(crate) struct StagingPiece(Piece);

impl Drop for StagingPiece {
    fn drop(&mut self) {
        lock(&STAGING).give(self.0, now());
    }
}

/// `bytes` of upload memory, all zeros: the buffer it lies in, where in
/// that buffer, and its mapping. `None`: not pooled.
pub(crate) fn staging(host: &crate::host::Host, bytes: u64) -> Option<(StagingPiece, ID3D12Resource, u64, *mut u8)> {
    if !on() {
        return None;
    }
    // Copies from a buffer begin at multiples of 512.
    let bytes = bytes.next_multiple_of(512);
    let mut made = false;
    let mut pool = lock(&STAGING);
    if let Some(most) = staging_most() {
        // (Before the first [`room`] tick too.)
        pool.most = most;
        pool.cap = most;
        STAGING_SPARES.store(most, Ordering::Relaxed);
    }
    let taken = pool.take(bytes, 512, now(), || {
        // Only gate speculative bindless prefetch on staging-pool growth
        // headroom; table-bound textures and decoration bakes are sampled
        // immediately and would otherwise read uninitialized/reused VRAM.
        let speculative = crate::texture::PICKING.get().is_some() && !crate::texture::BAKING.get();
        if speculative && !crate::residency::allow_staging_growth(false) {
            return None;
        }
        let (buffer, data) = host.upload_buffer(BLOCK)?;
        crate::host::name(&buffer, || "staging of textures (a block)".into());
        #[cfg(feature = "diagnostics")]
        staging_refs::watch(&buffer);
        made = true;
        Some(Upload(buffer, data))
    });
    drop(pool);
    let (piece, memory, again) = taken?;
    let (made_n, reused_n) = if made {
        (STAGING_MADE.fetch_add(1, Ordering::Relaxed) + 1, STAGING_REUSED.load(Ordering::Relaxed))
    } else {
        (STAGING_MADE.load(Ordering::Relaxed), STAGING_REUSED.fetch_add(1, Ordering::Relaxed) + 1)
    };
    if (made && made_n.is_power_of_two()) || (!made && reused_n.is_power_of_two()) {
        tracing::info!(
            "staging blocks (64 MB upload buffers) made since the start: {made_n}; pieces cut from blocks already there: {reused_n}"
        );
    }
    let owned = StagingPiece(piece);
    // SAFETY: the piece lies in the block's mapping.
    let data = unsafe { memory.1.add(piece.start as usize) };
    if again {
        // What is not detiled into it (an unmapped texture) uploads zeros,
        // as from a buffer of its own.
        // SAFETY: the piece is ours alone.
        unsafe { std::ptr::write_bytes(data, 0, bytes as usize) };
    }
    Some((owned, memory.0, piece.start, data))
}

/// An object the host texture (or buffer, [`copy_buffer`]) holds and
/// releases when it goes: its piece is free then, in `pool`.
#[repr(C)]
struct Reclaim {
    methods: &'static [*const (); 3],
    references: AtomicU32,
    piece: Piece,
    pool: &'static Mutex<Pool<ID3D12Heap>>,
}

/// What [`Reclaim`] is stored under in a resource's private data.
const KEY: GUID = GUID::from_u128(0x6f0e2f0c_5a59_4b1e_9a3f_7f4d2c9be713);

struct Methods([*const (); 3]);
// SAFETY: function addresses only.
unsafe impl Sync for Methods {}

static RECLAIM: Methods = Methods([query as *const (), add_ref as *const (), release as *const ()]);

unsafe extern "system" fn query(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
    const E_NOINTERFACE: HRESULT = HRESULT(0x8000_4002_u32 as i32);
    // SAFETY: COM's arguments.
    unsafe {
        if out.is_null() {
            return HRESULT(0x8000_4003_u32 as i32);
        }
        if iid.as_ref().is_some_and(|iid| *iid == IUnknown::IID) {
            add_ref(this);
            *out = this;
            return HRESULT(0);
        }
        *out = std::ptr::null_mut();
    }
    E_NOINTERFACE
}

unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
    // SAFETY: one of ours, alive while a reference to it is.
    unsafe { (*this.cast::<Reclaim>()).references.fetch_add(1, Ordering::Relaxed) + 1 }
}

unsafe extern "system" fn release(this: *mut c_void) -> u32 {
    // SAFETY: as above; the last reference frees the box it was made as.
    unsafe {
        let left = (*this.cast::<Reclaim>()).references.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            let gone = Box::from_raw(this.cast::<Reclaim>());
            if std::ptr::eq(gone.pool, &TEXTURES) {
                HELD.fetch_sub(gone.piece.len, Ordering::Relaxed);
            }
            lock(gone.pool).give(gone.piece, now());
        }
        left
    }
}

/// Textures made in the last second ([`fresh`]), and when.
static RECENT: Mutex<VecDeque<(usize, u64)>> = Mutex::new(VecDeque::new());

/// Whether `texture` was made in a block in the last second.
pub(crate) fn fresh(texture: &ID3D12Resource) -> bool {
    let raw = texture.as_raw() as usize;
    let since = now().saturating_sub(1000);
    RECENT.lock().unwrap_or_else(|e| e.into_inner()).iter().rev().take_while(|r| r.1 >= since).any(|r| r.0 == raw)
}

fn made_now(texture: &ID3D12Resource) {
    let now = now();
    let mut recent = RECENT.lock().unwrap_or_else(|e| e.into_inner());
    while recent.front().is_some_and(|r| r.1 + 1000 < now) {
        recent.pop_front();
    }
    recent.push_back((texture.as_raw() as usize, now));
}

/// Makes `texture` give `piece` back to `pool` when the last reference to it
/// goes. Whether it was told to (if not, the piece stays taken).
fn give_back_with(texture: &ID3D12Resource, piece: Piece, pool: &'static Mutex<Pool<ID3D12Heap>>) -> bool {
    let made = Box::into_raw(Box::new(Reclaim { methods: &RECLAIM.0, references: AtomicU32::new(1), piece, pool }));
    // SAFETY: a COM object of ours with one reference, which this takes and
    // drops at the end; the texture takes its own.
    unsafe {
        let object = IUnknown::from_raw(made.cast());
        if texture.SetPrivateDataInterface(&KEY, &object).is_err() {
            // Never given back: the piece stays taken, nothing is reused
            // under a texture that may be alive.
            std::mem::forget(object);
            return false;
        }
    }
    true
}

/// Whether `resource` lies in a block of ours (a texture, [`texture`], or a
/// copy's buffer, [`copy_buffer`]): it carries the object that gives its
/// piece back. Such a resource is placed and is not made resident alone: its
/// block is.
pub(crate) fn pooled(resource: &ID3D12Resource) -> bool {
    let mut size = 0u32;
    // SAFETY: a plain query; no data is asked for, only its size.
    unsafe { resource.GetPrivateData(&KEY, &mut size, None) }.is_ok() && size != 0
}

/// `VICTORY_POOL_COMPACT=1` (unset: as before, no block is ever marked):
/// the blocks of textures with the most holes are emptied and let go. A
/// block goes only when it is whole ([`Pool::reclaim`]), and the sweep
/// (`resource.rs` `let_go_idle`) picks textures by age, not by block, so
/// freed bytes stayed as holes: 141 blocks (9.0 GB) with 1.4-1.8 GB free
/// inside blocks partly used after 100 s on the late save (boot 212029). The
/// driver mirrors the card's heaps into the process's commit, so each hole
/// costs a byte of the PC's commit too. Every 5 s, with holes of at least
/// 512 MB and 10 % of the blocks ([`Drain::TEXTURES`]), the sparsest are
/// marked ([`Pool::drain`]): no new texture lies there, the sweep lets go
/// of the idle host copies in them ([`compact_tick`], [`block_of`]), and a
/// marked block goes as soon as it is whole, not kept as a spare. A mark
/// goes after 30 s.
pub(crate) fn compact_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("VICTORY_POOL_COMPACT").is_ok_and(|v| v.trim() == "1"))
}

/// With [`compact_on`]: host copies of textures let go because their block
/// was being emptied, and their bytes (`resource.rs` `let_go_idle`).
static COMPACT_LET_GO: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Counts host copies let go by compaction ([`compact_on`]).
pub(crate) fn compact_let_go(textures: u64, bytes: u64) {
    COMPACT_LET_GO[0].fetch_add(textures, Ordering::Relaxed);
    COMPACT_LET_GO[1].fetch_add(bytes, Ordering::Relaxed);
}

/// With [`compact_on`]: which blocks of textures are being emptied now (by
/// index, [`block_of`]); at most every 5 s it plans again ([`Pool::drain`])
/// and logs a "POOL-COMPACT" line when a count changed. When the pool is
/// busy, what was found last.
pub(crate) fn compact_tick() -> Vec<bool> {
    const EVERY_MS: u64 = 5000;
    static LAST: AtomicU64 = AtomicU64::new(0);
    static FOUND: Mutex<Vec<bool>> = Mutex::new(Vec::new());
    static LOGGED: Mutex<[u64; 5]> = Mutex::new([0; 5]);
    let Ok(mut pool) = TEXTURES.try_lock() else {
        return lock(&FOUND).clone();
    };
    let now = now();
    let mut line = None;
    if now.saturating_sub(LAST.load(Ordering::Relaxed)) >= EVERY_MS {
        LAST.store(now, Ordering::Relaxed);
        let holes = pool.drain(now, Drain::TEXTURES);
        let counts = [
            pool.marked,
            pool.drained,
            pool.expired,
            COMPACT_LET_GO[0].load(Ordering::Relaxed),
            COMPACT_LET_GO[1].load(Ordering::Relaxed),
        ];
        let mut logged = lock(&LOGGED);
        if *logged != counts {
            *logged = counts;
            let draining = pool.blocks.iter().flatten().filter(|b| b.draining.is_some()).count();
            line = Some((holes, pool.blocks(), draining, counts));
        }
    }
    let found: Vec<bool> = pool.blocks.iter().map(|b| b.as_ref().is_some_and(|b| b.draining.is_some())).collect();
    drop(pool);
    if let Some((holes, blocks, draining, [marked, drained, expired, went, bytes])) = line {
        tracing::info!(
            "POOL-COMPACT holes {} MB in {blocks} blocks of textures, {draining} being emptied now; since the start: {marked} \
             marked, {drained} let go once whole, {expired} given up after 30 s, {went} host copies let go from them ({} MB)",
            holes >> 20,
            bytes >> 20
        );
    }
    lock(&FOUND).clone_from(&found);
    found
}

/// The block of textures `texture` lies in, by index ([`compact_tick`]);
/// `None`: not in one (its own allocation, or a copy's buffer).
pub(crate) fn block_of(texture: &ID3D12Resource) -> Option<usize> {
    let mut size = std::mem::size_of::<*mut c_void>() as u32;
    let mut raw: *mut c_void = std::ptr::null_mut();
    // SAFETY: what [`give_back_with`] stored is an interface pointer, handed
    // out with a reference added, which `IUnknown` releases when dropped.
    unsafe {
        texture.GetPrivateData(&KEY, &mut size, Some((&raw mut raw).cast())).ok()?;
        if raw.is_null() {
            return None;
        }
        let held = IUnknown::from_raw(raw);
        // SAFETY: one of ours ([`Reclaim`]), alive while `held` is.
        let reclaim = &*held.as_raw().cast::<Reclaim>();
        std::ptr::eq(reclaim.pool, &TEXTURES).then_some(reclaim.piece.block)
    }
}

/// A texture of `desc` (no target, depth or unordered access) in a block;
/// `None`: not pooled, or the host refused.
///
/// # Safety
/// `desc` is a valid description.
pub(crate) unsafe fn texture(
    device: &ID3D12Device,
    desc: *const D3D12_RESOURCE_DESC,
    state: D3D12_RESOURCE_STATES,
) -> Option<ID3D12Resource> {
    if !on() {
        return None;
    }
    // Small textures lie at multiples of 4 KiB where the host allows it
    // (the top mip is 64 KiB at most): 64 KiB each otherwise.
    // SAFETY: the caller's description.
    let mut d = unsafe { *desc };
    d.Alignment = u64::from(D3D12_SMALL_RESOURCE_PLACEMENT_ALIGNMENT);
    // SAFETY: plain queries.
    let mut info = unsafe { device.GetResourceAllocationInfo(0, &[d]) };
    if info.SizeInBytes == u64::MAX || info.Alignment != d.Alignment {
        d.Alignment = 0;
        info = unsafe { device.GetResourceAllocationInfo(0, &[d]) };
    }
    if info.SizeInBytes == u64::MAX {
        return None;
    }
    #[cfg_attr(not(feature = "diagnostics"), allow(unused_variables))]
    let (piece, heap, again) = lock(&TEXTURES).take_ripe(info.SizeInBytes, info.Alignment.max(1), now(), Ripe::now(), || {
        let desc = D3D12_HEAP_DESC {
            SizeInBytes: BLOCK,
            Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
            Alignment: 0,
            Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_NON_RT_DS_TEXTURES | crate::host::not_resident(),
        };
        let mut heap: Option<ID3D12Heap> = None;
        // SAFETY: plain creation.
        if let Err(e) = unsafe { device.CreateHeap(&desc, &mut heap) } {
            crate::residency::allocation_error(&e);
            tracing::warn!(error = %e, "no block of texture memory");
        }
        if let Some(h) = &heap
            && let Err(e) = crate::host::resident(device, h).and_then(|()| crate::host::mapped(device))
        {
            tracing::warn!(error = %e, "a block of texture memory is not resident");
            return None;
        }
        heap
    })?;
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: the piece is no one else's; the heap lives while a piece of
    // it is taken.
    let result = unsafe { device.CreatePlacedResource(&heap, piece.start, &d, state, None, &mut made) };
    match (result, made) {
        (Ok(()), Some(made)) => {
            HELD.fetch_add(piece.len, Ordering::Relaxed);
            give_back_with(&made, piece, &TEXTURES);
            made_now(&made);
            #[cfg(feature = "diagnostics")]
            {
                crate::book::made(&made, || "a texture in a block".into());
                crate::book::block(&heap, &made, piece.start, BLOCK);
                crate::book::note(made.as_raw() as usize, || {
                    let block = lock(&TEXTURES).blocks.get(piece.block).and_then(Option::as_ref).map(|b| (b.made, b.since));
                    let (submission, since) = block.unwrap_or_default();
                    format!(
                        "; piece {:#x}+{:#x} of block {} {:#x} made {:.1} s before it at submission {submission}, used before: {again}, made at submissions {:?}",
                        piece.start,
                        piece.len,
                        piece.block,
                        heap.as_raw() as usize,
                        now().saturating_sub(since) as f64 / 1e3,
                        crate::host::submissions()
                    )
                });
            }
            Some(made)
        }
        _ => {
            lock(&TEXTURES).give(piece, now());
            None
        }
    }
}

/// Whether the host copies of title buffers lie in blocks ([`copy_buffer`];
/// `VICTORY_COPY_POOL=1`, off unless set = a committed resource for each
/// side, as before).
///
/// The first heap pass of a world makes some 4,300 copies, each two
/// committed buffers (the CPU's side and the card's), and an allocation
/// takes a quarter of a millisecond that the driver does one at a time: a
/// second and more of one frame. Only the batched path takes from blocks
/// (`crate::shadow::residency_batch`, `VICTORY_RESIDENCY_BATCH=1`, which
/// `sides_together` and `made_at_once` there follow); a copy made alone
/// without it is as before.
pub(crate) fn copy_pool() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_COPY_POOL"))
}

/// Buffers cut from the blocks of copies since the start, and blocks made,
/// of the CPU's sides then the card's.
static COPIES_CUT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static COPIES_MADE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// A block of memory for buffers, made resident and waited for as a block of
/// textures is: in the PC's memory that the CPU maps (`card` false, the
/// properties of `Host::shared_buffer_as`) or in the card's.
fn copy_block(device: &ID3D12Device, card: bool) -> Option<ID3D12Heap> {
    let properties = if card {
        D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() }
    } else {
        D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_CUSTOM,
            CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_WRITE_BACK,
            MemoryPoolPreference: D3D12_MEMORY_POOL_L0,
            ..Default::default()
        }
    };
    let desc = D3D12_HEAP_DESC {
        SizeInBytes: BLOCK,
        Properties: properties,
        Alignment: 0,
        Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS | crate::host::not_resident(),
    };
    let mut heap: Option<ID3D12Heap> = None;
    // SAFETY: plain creation.
    if let Err(e) = unsafe { device.CreateHeap(&desc, &mut heap) } {
        crate::residency::allocation_error(&e);
        tracing::warn!(error = %e, card, "no block of memory for copies of title buffers");
    }
    if let Some(h) = &heap
        && let Err(e) = crate::host::resident(device, h).and_then(|()| crate::host::mapped(device))
    {
        tracing::warn!(error = %e, card, "a block of memory for copies of title buffers is not resident");
        return None;
    }
    if heap.is_some() {
        COPIES_MADE[usize::from(card)].fetch_add(1, Ordering::Relaxed);
    }
    heap
}

/// One side of a host copy of a title buffer, `size` bytes (to 64 KiB) of the
/// CPU's side (`card` false) or the card's, cut from a block; made as
/// `Host::shared_buffer_as` and `uav_buffer_as` make theirs (unordered
/// access, the common state), but its block is resident already, so it is
/// not made resident again ([`pooled`]). `None`: not pooled ([`copy_pool`]),
/// too big for a block, or the host refused; the caller makes one of its own
/// then.
///
/// The memory of a piece used before holds the bytes of the copy that lay
/// there: the caller zeroes what it maps of the CPU's side.
pub(crate) fn copy_buffer(device: &ID3D12Device, size: u64, card: bool) -> Option<ID3D12Resource> {
    if !copy_pool() {
        return None;
    }
    const ALIGN: u64 = D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT as u64;
    let len = size.max(1).next_multiple_of(ALIGN);
    let pool = if card { &COPIES_CARD } else { &COPIES_CPU };
    // From ripe blocks first, as textures are (`ahead` says why); not more
    // made ahead than the pool keeps empty (`SPARE`), or the pass that
    // [`room`] runs would let go of them.
    let ripe = Ripe::now();
    let ripe = Ripe { ahead: ripe.ahead.min(SPARE), ..ripe };
    let (piece, heap, _) = lock(pool).take_ripe(len, ALIGN, now(), ripe, || copy_block(device, card))?;
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: len,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let mut made: Option<ID3D12Resource> = None;
    // SAFETY: the piece is no one else's; the heap lives while a piece of
    // it is taken.
    let result = unsafe { device.CreatePlacedResource(&heap, piece.start, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made) };
    let Some(made) = made.filter(|_| result.is_ok()) else {
        lock(pool).give(piece, now());
        return None;
    };
    if !give_back_with(&made, piece, pool) {
        // Never given back, and not made resident alone: not used.
        return None;
    }
    #[cfg(feature = "diagnostics")]
    {
        crate::book::made(&made, || "a copy buffer in a block".into());
        crate::book::block(&heap, &made, piece.start, BLOCK);
    }
    let n = COPIES_CUT[usize::from(card)].fetch_add(1, Ordering::Relaxed) + 1;
    if n.is_power_of_two() {
        let [cpu, on_card] = COPIES_CUT.each_ref().map(|c| c.load(Ordering::Relaxed));
        let blocks: u64 = COPIES_MADE.iter().map(|c| c.load(Ordering::Relaxed)).sum();
        tracing::info!(
            "copy buffers cut from blocks since the start: {} (CPU side {cpu}, card side {on_card}); blocks {blocks}",
            cpu + on_card
        );
    }
    Some(made)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_classes_split_at_a_quarter_and_three_quarters() {
        assert_eq!(fill_class(0), 0);
        assert_eq!(fill_class(1), 1);
        assert_eq!(fill_class(BLOCK / 4 - 1), 1);
        assert_eq!(fill_class(BLOCK / 4), 2);
        assert_eq!(fill_class(BLOCK / 4 * 3), 2);
        assert_eq!(fill_class(BLOCK / 4 * 3 + 1), 3);
        assert_eq!(fill_class(BLOCK), 3);
    }

    #[test]
    fn ranges_are_cut_aligned_and_join_again() {
        let mut r = Ranges::new(1024);
        assert_eq!(r.take(100, 64), Some(0));
        assert_eq!(r.take(100, 64), Some(128));
        assert_eq!(r.take(28, 4), Some(100));
        assert_eq!(r.take(2000, 4), None);
        r.give(128, 100);
        r.give(0, 100);
        assert!(!r.whole(1024));
        r.give(100, 28);
        assert!(r.whole(1024));
    }

    #[test]
    fn spare_blocks_follow_the_budget() {
        assert_eq!(spare_kept_for(15_282 << 20, 16, false), 16);
        assert_eq!(spare_kept_for(15_282 << 20, 16, true), 11);
        assert_eq!(spare_kept_for(8_192 << 20, 16, true), 6);
        assert_eq!(spare_kept_for(8_192 << 20, 4, true), 4);
        assert_eq!(spare_kept_for(128 << 20, 16, true), SPARE);
    }

    #[test]
    fn empty_blocks_stay_while_the_card_has_room() {
        assert_eq!(spares(Some([100, 84, 0, 0]), true), SPARE_KEPT);
        assert_eq!(spares(Some([100, 85, 0, 0]), true), SPARE);
        assert_eq!(spares(Some([100, 10, 0, 0]), false), SPARE);
        assert_eq!(spares(None, true), SPARE);
    }

    #[test]
    fn staging_limit_decoupled() {
        // Old coupling: the card's rule, whatever the staging cap.
        assert_eq!(staging_spares(false, STAGING_KEPT, false, false, SPARE_KEPT), SPARE_KEPT);
        assert_eq!(staging_spares(false, STAGING_KEPT, false, false, SPARE), SPARE);
        // Own: the card (full or not) changes nothing.
        assert_eq!(staging_spares(true, STAGING_KEPT, false, false, SPARE_KEPT), STAGING_KEPT);
        assert_eq!(staging_spares(true, STAGING_KEPT, false, false, SPARE), STAGING_KEPT);
        // The PC's memory still lowers it, in both.
        for own in [false, true] {
            assert_eq!(staging_spares(own, STAGING_KEPT, true, false, SPARE_KEPT), 1);
            assert_eq!(staging_spares(own, STAGING_KEPT, true, true, SPARE_KEPT), 0);
            assert_eq!(staging_spares(own, STAGING_KEPT, false, true, SPARE_KEPT), 0);
        }
    }

    #[test]
    fn a_capped_pool_holds_its_blocks_and_grows_no_further() {
        let mut pool: Pool<u32> = Pool::new(2);
        pool.cap = 2;
        pool.most = 2;
        let made = std::cell::Cell::new(0);
        let make = || {
            made.set(made.get() + 1);
            Some(made.get())
        };
        let pieces: Vec<Piece> = (0..4).map(|_| pool.take(BLOCK / 2, 512, 0, make).unwrap().0).collect();
        assert_eq!(pool.blocks(), 2);
        // At the cap: refused without a block asked for, and no back-off.
        assert!(pool.take(BLOCK / 2, 512, 0, make).is_none());
        assert_eq!(made.get(), 2);
        assert_eq!(pool.retry_growth_at, 0);
        for p in pieces {
            pool.give(p, 0);
        }
        pool.reclaim(REST, 2, true);
        assert_eq!(pool.blocks(), 2);
        // A piece back is used again without a block made.
        assert!(pool.take(BLOCK / 2, 512, REST, || None).is_some());
    }

    #[test]
    fn a_failed_block_is_not_retried_for_each_small_upload() {
        let mut pool: Pool<u32> = Pool::new(2);
        let calls = std::cell::Cell::new(0);
        let refuse = || { calls.set(calls.get() + 1); None };
        for size in [704008, 179720, 179720, 24080, 48648, 524288, 89616, 351760] {
            assert!(pool.take(size, 512, 12, refuse).is_none());
        }
        assert_eq!(calls.get(), 1);
        assert!(pool.take(24080, 512, 1012, || Some(1)).is_some());
    }

    #[test]
    fn budget_tick_reclaims_idle_blocks_without_reusing_live_or_resting_pieces() {
        let mut pool = Pool::new(STAGING_KEPT);
        let (held, _, _) = pool.take(BLOCK / 2, 1, 0, || Some(1)).unwrap();
        let (resting, _, _) = pool.take(BLOCK / 2, 1, 0, || Some(2)).unwrap();
        pool.give(resting, 0);
        for i in 0..12 {
            pool.add(i, 0);
        }
        pool.reclaim(0, SPARE_KEPT, true);
        assert_eq!(pool.blocks(), STAGING_KEPT + 1);
        pool.reclaim(REST - 1, SPARE, true);
        assert_eq!(pool.blocks(), SPARE + 1);
        assert_eq!(pool.resting.len(), 1);
        pool.reclaim(REST, 0, true);
        assert_eq!(pool.blocks(), 1);
        assert!(pool.resting.is_empty());
        pool.give(held, REST);
        pool.reclaim(2 * REST, 0, true);
        assert_eq!(pool.blocks(), 0);
    }

    #[test]
    fn pieces_never_overlap_and_rest_before_they_are_used_again() {
        let mut pool: Pool<u32> = Pool::new(SPARE);
        let made = std::cell::Cell::new(0);
        let make = || {
            made.set(made.get() + 1);
            Some(made.get())
        };
        let mut taken: Vec<Piece> = Vec::new();
        for i in 0..500u64 {
            let (p, _, again) = pool.take(65536 * (1 + i % 7), 65536, 0, make).unwrap();
            assert!(!again);
            assert!(taken.iter().all(|q| q.block != p.block || p.start + p.len <= q.start || q.start + q.len <= p.start));
            taken.push(p);
        }
        let blocks = pool.blocks();
        assert!(blocks >= 2);
        // Given back at 10: not used again before 10 + REST.
        let first = taken[0];
        pool.give(first, 10);
        let (p, _, _) = pool.take(first.len, 65536, 10 + REST - 1, make).unwrap();
        assert_ne!((p.block, p.start), (first.block, first.start));
        let (q, _, again) = pool.take(first.len, 65536, 10 + REST, make).unwrap();
        assert_eq!((q.block, q.start, again), (first.block, first.start, true));
        // Everything back: the empty blocks past the spare ones go.
        for p in taken.drain(1..).chain([p, q]) {
            pool.give(p, 20);
        }
        pool.rested(20 + REST);
        assert_eq!(pool.blocks(), blocks.min(SPARE));
        // Too big for a block, and a block that cannot be made.
        assert!(pool.take(BLOCK, 65536, 30, make).is_none());
        let mut none: Pool<u32> = Pool::new(SPARE);
        assert!(none.take(65536, 65536, 0, || None).is_none());
    }

    #[test]
    fn pieces_come_from_blocks_older_than_the_lists_that_run() {
        let mut pool: Pool<u64> = Pool::new(SPARE_KEPT);
        let made = std::cell::Cell::new(0);
        let make = || {
            made.set(made.get() + 1);
            Some(made.get())
        };
        let at = |started, finished| Ripe { started, finished, ahead: 2 };
        let take = |pool: &mut Pool<u64>, ripe| pool.take_ripe(BLOCK / 2, 65536, 0, ripe, make).unwrap().1;
        // Nothing runs: at once, and two are made ahead, one a time.
        assert_eq!(take(&mut pool, at(0, 0)), 1);
        assert_eq!(made.get(), 2);
        assert_eq!(take(&mut pool, at(0, 0)), 1);
        assert_eq!(made.get(), 3);
        // 4 is made while submission 5 runs.
        assert_eq!(take(&mut pool, at(5, 4)), 2);
        assert_eq!(made.get(), 4);
        assert_eq!(take(&mut pool, at(5, 4)), 2);
        assert_eq!(take(&mut pool, at(6, 4)), 3);
        assert_eq!(take(&mut pool, at(6, 4)), 3);
        // None is ripe: the oldest; it is ripe once 5 has finished.
        assert_eq!(take(&mut pool, at(7, 4)), 4);
        assert_eq!(take(&mut pool, at(7, 5)), 4);
        // A whole block's worth too.
        assert_eq!(pool.take_ripe(BLOCK, 65536, 0, at(8, 7), make).unwrap().1, 5);
        // Off: the first with room, whatever its age, none ahead.
        let n = made.get();
        assert_eq!(pool.take(BLOCK / 2, 65536, 0, make).unwrap().1, 6);
        assert_eq!(made.get(), n);
        assert!(pool.take(BLOCK, 65536, 0, make).is_none());
    }

    /// Marks from any holes on, up to `most_used` bytes used in the marked.
    fn drain_at(most_used: u64) -> Drain {
        Drain { floor: 0, percent: 0, most_used, ..Drain::TEXTURES }
    }

    #[test]
    fn a_draining_block_takes_no_piece() {
        let mut pool: Pool<u32> = Pool::new(SPARE_KEPT);
        let made = std::cell::Cell::new(0);
        let make = || {
            made.set(made.get() + 1);
            Some(made.get())
        };
        let (first, _, _) = pool.take(BLOCK / 4, 512, 0, make).unwrap();
        pool.blocks[first.block].as_mut().unwrap().draining = Some(0);
        let (second, memory, _) = pool.take(BLOCK / 4, 512, 0, make).unwrap();
        assert_ne!(second.block, first.block);
        assert_eq!(memory, 2);
        // Nor when ripe blocks are asked for and none is ripe: the oldest
        // that is not being emptied (blocks 0 and 1 were made at 0, 2 at 5,
        // while 5 runs).
        let ripe = Ripe { started: 5, finished: 0, ahead: 1 };
        pool.add(3, 5);
        let (third, memory, _) = pool.take_ripe(BLOCK / 4, 512, 0, ripe, make).unwrap();
        assert_eq!((third.block, memory), (1, 2), "ripe: block 1 (made at 0) while not marked");
        pool.blocks[1].as_mut().unwrap().draining = Some(0);
        let (fourth, memory, _) = pool.take_ripe(BLOCK / 4, 512, 0, ripe, make).unwrap();
        assert_eq!((fourth.block, memory), (2, 3), "unripe: the oldest not marked");
        // Unmarked: the first with room again.
        pool.blocks[first.block].as_mut().unwrap().draining = None;
        assert_eq!(pool.take(BLOCK / 4, 512, 0, make).unwrap().0.block, first.block);
    }

    #[test]
    fn a_whole_draining_block_goes_whatever_the_spares() {
        let mut pool: Pool<u32> = Pool::new(SPARE_KEPT);
        let (piece, _, _) = pool.take(BLOCK / 4, 512, 0, || Some(1)).unwrap();
        pool.add(2, 0);
        assert_eq!(pool.drain(0, drain_at(BLOCK)), BLOCK - BLOCK / 4);
        assert_eq!(pool.blocks[piece.block].as_ref().unwrap().draining, Some(0));
        pool.give(piece, 0);
        pool.reclaim(REST, SPARE_KEPT, false);
        // The whole one that was not marked stays a spare.
        assert_eq!(pool.blocks(), 1);
        assert!(pool.blocks[piece.block].is_none());
        assert_eq!((pool.marked, pool.drained), (1, 1));
    }

    #[test]
    fn the_sparsest_blocks_are_marked() {
        let mut pool: Pool<u32> = Pool::new(SPARE_KEPT);
        for (i, used) in [40u64, 8, 16, 0].into_iter().enumerate() {
            pool.add(i as u32, 0);
            if used > 0 {
                pool.blocks[i].as_mut().unwrap().free.take(used << 20, 1).unwrap();
            }
        }
        let marked = |pool: &Pool<u32>| -> Vec<usize> {
            (0..4).filter(|&i| pool.blocks[i].as_ref().unwrap().draining.is_some()).collect()
        };
        // Too few holes: none.
        let holes = (64 - 40 + 64 - 8 + 64 - 16) << 20;
        assert_eq!(pool.drain(0, Drain { floor: holes + 1, ..drain_at(BLOCK) }), holes);
        assert!(marked(&pool).is_empty());
        // 8 + 16 MB used would pass 20: the sparsest alone.
        pool.drain(0, drain_at(20 << 20));
        assert_eq!(marked(&pool), [1]);
        // Then the next, while what the marked hold stays under 24 MB.
        pool.drain(0, drain_at(24 << 20));
        assert_eq!(marked(&pool), [1, 2]);
        // One at least, even past the limit, when none is marked.
        let mut one: Pool<u32> = Pool::new(SPARE_KEPT);
        one.add(0, 0);
        one.blocks[0].as_mut().unwrap().free.take(40 << 20, 1).unwrap();
        one.drain(0, drain_at(1));
        assert!(one.blocks[0].as_ref().unwrap().draining.is_some());
        // A whole block is never marked.
        assert!(pool.blocks[3].as_ref().unwrap().draining.is_none());
    }

    #[test]
    fn marks_go_after_30_s() {
        let mut pool: Pool<u32> = Pool::new(SPARE_KEPT);
        pool.take(BLOCK / 4, 512, 0, || Some(1)).unwrap();
        pool.drain(1000, drain_at(BLOCK));
        let draining = |pool: &Pool<u32>| pool.blocks[0].as_ref().unwrap().draining.is_some();
        assert!(draining(&pool));
        let none = Drain { floor: u64::MAX, ..Drain::TEXTURES };
        pool.drain(31_000, none);
        assert!(draining(&pool));
        pool.drain(31_001, none);
        assert!(!draining(&pool));
        assert_eq!(pool.expired, 1);
        // Used again.
        assert_eq!(pool.take(BLOCK / 4, 512, 0, || None).unwrap().0.block, 0);
    }

    /// A pooled texture's piece comes back when its last reference goes, not
    /// before; its staging piece begins as zeros.
    #[test]
    fn a_texture_gives_its_piece_back_when_it_goes() {
        let Some(host) = crate::host::host() else { return };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: 256,
            Height: 256,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        // SAFETY: a valid description.
        let Some(t) = (unsafe { texture(&host.device, &desc, D3D12_RESOURCE_STATE_COMMON) }) else { return };
        assert_eq!(crate::host::references(&t), 1, "what the texture holds is no reference to it");
        let resting = || lock(&TEXTURES).resting.len();
        let before = resting();
        let other = t.clone();
        drop(t);
        assert_eq!(resting(), before);
        drop(other);
        assert_eq!(resting(), before + 1);
        // SAFETY: the piece's mapping, 4096 bytes of it ours.
        unsafe {
            let (piece, _, at, data) = staging(host, 4096).unwrap();
            assert!(at.is_multiple_of(512));
            std::ptr::write_bytes(data, 0xAB, 4096);
            drop(piece);
            lock(&STAGING).rested(u64::MAX);
            let (_piece, _, _, data) = staging(host, 4096).unwrap();
            assert!((0..4096).all(|i| *data.add(i) == 0));
            // SAFETY: plain query.
            assert!(host.device.GetDeviceRemovedReason().is_ok());
        }
    }
}
