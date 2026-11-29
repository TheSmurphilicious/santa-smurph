//! Textures shaders write that the title's own code then reads on the CPU.
//! On the console the CPU and the GPU share memory, so what a compute pass
//! stores into a texture is in title memory for the CPU to read. Here it stays
//! in the texture's host copy. The title's ocean is one: its wave passes write
//! a 256x256 height map (R32_FLOAT) and a displacement map (R32G32_FLOAT), and
//! its CPU code samples both, which is what boats float on; it read memory
//! nothing had written (run rw1, `VICTORY_READ_WATCH=1`: about 30 places in
//! the title read those two kinds), and boats sank.
//!
//! For textures of the kinds in `VICTORY_TEXTURE_BACK` (comma-separated
//! `<width>x<height>f<format>`; unset or `1`: the four water formats found by
//! the upstream trace; `0`: none), a list in which shaders write one copies it
//! into a read-back buffer of ours when it closes, and once the list has run
//! the texels are tiled into the texture's title memory in the console's
//! layout, as the console's GPU would have left them.
//!
//! shortcut: by kind, not by texture: textures of those kinds the title never
//! reads are copied back too (about a megabyte per such list). The copy shows
//! what the list's last write left; a title read in between sees the frame
//! before, as it would before the console's GPU has run.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use windows::Win32::Graphics::Direct3D12::*;

use crate::object::This;

/// The kinds copied back: (width, height, format).
fn kinds() -> &'static [(u64, u32, u32)] {
    static KINDS: OnceLock<Vec<(u64, u32, u32)>> = OnceLock::new();
    KINDS.get_or_init(|| {
        const DEFAULT: &str = "256x256f41,256x256f16,64x64f16,128x128f36";
        let list = match std::env::var("VICTORY_TEXTURE_BACK").as_deref() {
            Ok("1") | Err(_) => DEFAULT.to_owned(),
            Ok(spec) => spec.to_owned(),
        };
        let kinds: Vec<(u64, u32, u32)> = list
            .split(',')
            .filter_map(|k| {
                let (size, format) = k.trim().split_once('f')?;
                let (w, h) = size.split_once('x')?;
                Some((w.parse().ok()?, h.parse().ok()?, format.parse().ok()?))
            })
            .collect();
        if !kinds.is_empty() {
            tracing::info!(?kinds, "textures of these kinds that shaders write are copied back into title memory (VICTORY_TEXTURE_BACK)");
        }
        kinds
    })
}

/// Whether title texture `resource` is of a kind copied back.
pub(crate) fn wanted(resource: This) -> bool {
    let kinds = kinds();
    !kinds.is_empty()
        && crate::resource::texture_kind(resource).is_some_and(|k| kinds.contains(&k))
}

/// An outstanding write to a specific allocation. Mapping and resource
/// changes invalidate only the writes that could touch the replaced memory.
struct Ticket {
    owner: usize,
    at: usize,
    end: usize,
    valid: AtomicBool,
}

static TICKETS: Mutex<Vec<Weak<Ticket>>> = Mutex::new(Vec::new());
static TRACKING: AtomicBool = AtomicBool::new(false);

fn track(owner: usize, at: usize, end: usize) -> Arc<Ticket> {
    let ticket = Arc::new(Ticket { owner, at, end, valid: AtomicBool::new(true) });
    let mut tickets = TICKETS.lock().unwrap_or_else(|e| e.into_inner());
    tickets.retain(|weak| weak.strong_count() != 0);
    tickets.push(Arc::downgrade(&ticket));
    TRACKING.store(true, Ordering::Relaxed);
    ticket
}

fn invalidate(matches: impl Fn(&Ticket) -> bool) {
    if !TRACKING.load(Ordering::Relaxed) {
        return;
    }
    TICKETS.lock().unwrap_or_else(|e| e.into_inner()).retain(|weak| {
        let Some(ticket) = weak.upgrade() else { return false };
        if matches(&ticket) {
            ticket.valid.store(false, Ordering::Release);
        }
        true
    });
}

pub(crate) fn released(owner: usize) {
    invalidate(|ticket| ticket.owner == owner);
}

pub(crate) fn replaced(at: usize) {
    invalidate(|ticket| ticket.at == at);
}

pub(crate) fn remapped(at: usize, len: usize) {
    let end = at.saturating_add(len);
    invalidate(|ticket| at < ticket.end && ticket.at < end);
}

pub(crate) struct Target {
    pub(crate) copy: Arc<crate::resource::HostTexture>,
    layout: victory_formats::texture::Layout,
    ticket: Arc<Ticket>,
}

impl Target {
    pub(crate) fn new(resource: This) -> Option<Self> {
        // Keep the host copy independently of the title's resource lifetime.
        let copy = crate::resource::host_copy(resource)?;
        let _mapping = crate::watch::title_memory_reading();
        let (layout, at, size) = crate::resource::title_texture(resource)?;
        let end = at.checked_add(size).filter(|&end| at != 0 && end > at)?;
        let ticket = track(resource as usize, at, end);
        Some(Self { copy, layout, ticket })
    }

    pub(crate) fn owner(&self) -> usize { self.ticket.owner }
}

/// Whether read-back buffers are pooled and reused (`VICTORY_READBACK_RING=1`;
/// off by default: one committed buffer per copy, as before).
fn ring_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_READBACK_RING").is_some_and(|v| v == "1"))
}

/// The most bytes of pooled read-back buffers kept alive when they come back
/// (`VICTORY_READBACK_RING_MB`, unset = 256).
fn ring_cap() -> u64 {
    static CAP: OnceLock<u64> = OnceLock::new();
    *CAP.get_or_init(|| {
        let mb = std::env::var("VICTORY_READBACK_RING_MB").ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(256);
        mb.saturating_mul(1 << 20)
    })
}

/// The size a pooled buffer is made at for a request: a power of two, at
/// least 64 KB.
fn size_class(size: u64) -> u64 {
    size.max(1).max(64 << 10).next_power_of_two()
}

/// Bookkeeping of the pooled buffers: the idle ones by size class and what is
/// alive (idle or out with a copy).
struct Pool<T> {
    idle: std::collections::BTreeMap<u64, Vec<T>>,
    hits: u64,
    misses: u64,
    alive: u64,
    alive_bytes: u64,
}

impl<T> Pool<T> {
    const fn new() -> Self {
        Self { idle: std::collections::BTreeMap::new(), hits: 0, misses: 0, alive: 0, alive_bytes: 0 }
    }

    /// An idle buffer of `class`, if there is one.
    fn take(&mut self, class: u64) -> Option<T> {
        let found = self.idle.get_mut(&class).and_then(Vec::pop);
        if found.is_some() {
            self.hits += 1;
        }
        found
    }

    /// A buffer of `class` was made because none was idle.
    fn made(&mut self, class: u64) {
        self.misses += 1;
        self.alive += 1;
        self.alive_bytes += class;
    }

    /// A buffer of `class` is no longer to be used (released): it leaves the count.
    fn forget(&mut self, class: u64) {
        self.alive = self.alive.saturating_sub(1);
        self.alive_bytes = self.alive_bytes.saturating_sub(class);
    }

    /// A buffer of `class` whose landing is done comes back; over `cap` bytes
    /// alive it is handed back to be released instead.
    fn give(&mut self, class: u64, buffer: T, cap: u64) -> Option<T> {
        if self.alive_bytes > cap {
            self.forget(class);
            return Some(buffer);
        }
        self.idle.entry(class).or_default().push(buffer);
        None
    }

    /// (hits, misses, alive, bytes alive) when the requests so far are a power of two.
    fn report(&self) -> Option<(u64, u64, u64, u64)> {
        let total = self.hits + self.misses;
        total.is_power_of_two().then_some((self.hits, self.misses, self.alive, self.alive_bytes))
    }
}

static RING: Mutex<Pool<ID3D12Resource>> = Mutex::new(Pool::new());

fn ring() -> std::sync::MutexGuard<'static, Pool<ID3D12Resource>> {
    RING.lock().unwrap_or_else(|e| e.into_inner())
}

fn ring_report(pool: &Pool<ID3D12Resource>) {
    if let Some((hits, misses, alive, bytes)) = pool.report() {
        tracing::info!(hits, misses, alive, bytes, "texture read-back ring");
    }
}

/// A read-back buffer for `total` bytes: from the ring when it is on (at its
/// size class), else a new one. The class is `Some` for a pooled buffer.
fn read_back_for(host: &crate::host::Host, total: u64) -> Option<(ID3D12Resource, Option<u64>)> {
    if !ring_on() {
        return Some((host.read_back_buffer(total)?, None));
    }
    let class = size_class(total);
    {
        let mut pool = ring();
        if let Some(buffer) = pool.take(class) {
            ring_report(&pool);
            return Some((buffer, Some(class)));
        }
    }
    let buffer = host.read_back_buffer(class)?;
    let mut pool = ring();
    pool.made(class);
    ring_report(&pool);
    Some((buffer, Some(class)))
}

/// The readback resources and the allocation the pixels belong to.
pub(crate) struct Back {
    buffer: ID3D12Resource,
    /// The size class of a buffer from the ring. It goes back to the ring when
    /// this is dropped (a list is reset only after its last submission has
    /// finished), but only if it was landed: the list had run and the landing
    /// had read or skipped it. A copy never landed is released.
    pooled: Option<u64>,
    landed: AtomicBool,
    footprints: Vec<D3D12_PLACED_SUBRESOURCE_FOOTPRINT>,
    rows: Vec<u32>,
    mips: u32,
    layout: victory_formats::texture::Layout,
    ticket: Arc<Ticket>,
}

impl Drop for Back {
    fn drop(&mut self) {
        let Some(class) = self.pooled else { return };
        let mut pool = ring();
        if self.landed.load(Ordering::Acquire) {
            if let Some(over) = pool.give(class, self.buffer.clone(), ring_cap()) {
                drop(pool);
                drop(over);
            }
        } else {
            // Never landed: the card may not be done with it. Release it.
            pool.forget(class);
        }
    }
}

impl Back {
    pub(crate) fn range(&self) -> (usize, usize) {
        (self.ticket.at, self.ticket.end)
    }
}

/// Records a host copy from a texture already in COPY_SOURCE.
pub(crate) fn record(list: &ID3D12GraphicsCommandList, target: Target) -> Option<Back> {
    if !target.ticket.valid.load(Ordering::Acquire) {
        return None;
    }
    let host = crate::host::host()?;
    let texture = &target.copy.texture;
    // SAFETY: a live texture kept through the command list's state tracking.
    let desc = unsafe { texture.GetDesc() };
    let mips = u32::from(desc.MipLevels.max(1));
    let subresources = mips * u32::from(desc.DepthOrArraySize.max(1));
    let n = subresources as usize;
    let mut footprints = vec![D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(); n];
    let mut rows = vec![0u32; n];
    let mut total = 0u64;
    // SAFETY: out arrays of `n` entries.
    unsafe {
        host.device.GetCopyableFootprints(
            &desc,
            0,
            subresources,
            0,
            Some(footprints.as_mut_ptr()),
            Some(rows.as_mut_ptr()),
            None,
            Some(&mut total),
        )
    };
    // The last footprint's advertised extent can omit row-end padding.
    // The tiler reads a pitched slice, so the mapped buffer must include it.
    for (footprint, &rows) in footprints.iter().zip(&rows) {
        let format = footprint.Footprint;
        let pitched = u64::from(format.RowPitch)
            .checked_mul(u64::from(rows))?
            .checked_mul(u64::from(format.Depth))?;
        total = total.max(footprint.Offset.checked_add(pitched)?);
    }
    let (buffer, pooled) = read_back_for(host, total)?;
    for (i, footprint) in footprints.iter().enumerate() {
        let to = D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: a borrowed pointer the location never releases.
            pResource: unsafe { std::mem::transmute_copy(&buffer) },
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: *footprint },
        };
        let from = D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: as above.
            pResource: unsafe { std::mem::transmute_copy(texture) },
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: i as u32 },
        };
        // SAFETY: an open list; the texture is in the copy-source state.
        unsafe { list.CopyTextureRegion(&to, 0, 0, 0, &from, None) };
    }
    Some(Back { buffer, pooled, landed: AtomicBool::new(false), footprints, rows, mips, layout: target.layout, ticket: target.ticket })
}

/// Once the list has run, tile its texels back into the same title allocation.
pub(crate) fn land(back: &Back) {
    static COPIED: AtomicU64 = AtomicU64::new(0);
    static STALE: AtomicU64 = AtomicU64::new(0);
    // The list has run: its buffer may go back to the ring once the list is reset.
    back.landed.store(true, Ordering::Release);
    let _mapping = crate::watch::title_memory_reading();
    let _ticket_guard = TICKETS.lock().unwrap_or_else(|e| e.into_inner());
    if !back.ticket.valid.load(Ordering::Acquire) {
        let skipped = STALE.fetch_add(1, Ordering::Relaxed) + 1;
        if skipped.is_power_of_two() {
            tracing::info!(skipped, "skipping texture readbacks whose title allocation changed");
        }
        return;
    }
    let (at, end) = back.range();
    let size = end - at;
    let mut tiled = vec![0u8; size];
    // Keep title bytes the subresources do not cover.
    if !crate::host::read_into(at as *const u8, &mut tiled) {
        return;
    }
    let mut data = std::ptr::null_mut();
    // SAFETY: our read-back buffer, written by the list that has run.
    unsafe {
        if back.buffer.Map(0, None, Some(&mut data)).is_err() || data.is_null() {
            return;
        }
    }
    for (i, (footprint, &rows)) in back.footprints.iter().zip(&back.rows).enumerate() {
        let (mip, slice) = (i as u32 % back.mips, i as u32 / back.mips);
        let f = footprint.Footprint;
        let pitch = f.RowPitch as usize;
        let len = pitch * rows as usize * f.Depth as usize;
        // SAFETY: the subresource's part of the mapped buffer.
        let linear = unsafe { std::slice::from_raw_parts(data.cast::<u8>().add(footprint.Offset as usize), len) };
        if let Err(e) = back.layout.tile(&mut tiled, mip, slice, linear, pitch, pitch * rows as usize) {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| tracing::warn!(?e, mip, slice, "a texture copied back could not be tiled"));
            // SAFETY: mapped above.
            unsafe { back.buffer.Unmap(0, None) };
            return;
        }
    }
    // SAFETY: mapped above.
    unsafe { back.buffer.Unmap(0, None) };
    crate::host::copy_mapped(at as *mut u8, tiled.as_ptr(), size, true);
    let copied = COPIED.fetch_add(1, Ordering::Relaxed) + 1;
    if copied == 1 || copied.is_multiple_of(128) {
        tracing::info!(copied, bytes = size, "texture readback landed");
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_classes_and_pool_bookkeeping() {
        assert_eq!(size_class(0), 64 << 10);
        assert_eq!(size_class(250 << 10), 256 << 10);
        assert_eq!(size_class(256 << 10), 256 << 10);
        assert_eq!(size_class((256 << 10) + 1), 512 << 10);

        let mut pool: Pool<u32> = Pool::new();
        let class = size_class(250 << 10);
        assert_eq!(pool.take(class), None);
        pool.made(class);
        assert_eq!((pool.hits, pool.misses, pool.alive, pool.alive_bytes), (0, 1, 1, class));
        assert_eq!(pool.give(class, 7, 1 << 30), None);
        // Another class does not match; the same one does, once.
        assert_eq!(pool.take(class * 2), None);
        assert_eq!(pool.take(class), Some(7));
        assert_eq!(pool.take(class), None);
        assert_eq!(pool.hits, 1);
        // Over the cap a buffer comes back to be released and leaves the count.
        pool.made(class);
        assert_eq!(pool.give(class, 9, class - 1), Some(9));
        assert_eq!((pool.alive, pool.alive_bytes), (1, class));
        assert_eq!(pool.take(class), None);
        // A buffer released unlanded leaves the count too.
        pool.forget(class);
        assert_eq!((pool.alive, pool.alive_bytes), (0, 0));
        assert_eq!(pool.report().is_some(), (pool.hits + pool.misses).is_power_of_two());
    }

    #[test]
    fn only_readbacks_for_changed_allocations_are_invalidated() {
        let first = track(91, 0x1000, 0x2000);
        let next = track(92, 0x2000, 0x3000);
        let far = track(93, 0x4000, 0x5000);

        remapped(0x0f00, 0x200);
        assert!(!first.valid.load(Ordering::Acquire));
        assert!(next.valid.load(Ordering::Acquire));
        replaced(0x2000);
        assert!(!next.valid.load(Ordering::Acquire));
        assert!(far.valid.load(Ordering::Acquire));

        released(93);
        assert!(!far.valid.load(Ordering::Acquire));
        assert!(track(94, 0x2000, 0x3000).valid.load(Ordering::Acquire));
    }
}
