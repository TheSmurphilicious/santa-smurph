//! `VICTORY_MADE_BY=1` (diagnostics only; unset: nothing is attached or
//! counted, as before): the buffers in the PC's memory that we make
//! (`Host::upload_buffer`, `card_scratch_buffer`, `shared_buffer_as`), by
//! the line of ours that asked for them: how many made and how many bytes,
//! and how many are alive now. Each buffer carries an object of ours in its
//! private data that the runtime releases when the buffer is destroyed (as
//! `pool::staging_refs`).
//!
//! Why: in every late-save boot ~150-180 regions of 64 MB write-combined
//! memory (~10-11 GB) are not staging blocks (boot 205906: 187 regions, 32
//! staging blocks; 23,510 upload buffers made, 17.4 GB). The line that made
//! them, and whether they are alive (ours) or gone (the driver keeps the
//! chunks they were cut from), is the question.

use std::collections::HashMap;
use std::ffi::c_void;
use std::panic::Location;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
use windows::core::{GUID, HRESULT, IUnknown, Interface};

pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("VICTORY_MADE_BY").is_ok_and(|v| v.trim() == "1"))
}

/// What was asked for and where: the maker, then the asking line.
type Key = (&'static str, &'static str, u32);

#[derive(Default, Clone, Copy)]
struct Tally {
    made: u64,
    made_bytes: u64,
    alive: u64,
    alive_bytes: u64,
}

#[derive(Default)]
struct Book {
    tally: HashMap<Key, Tally>,
    /// Live buffers by their CPU address (mapped): bytes and maker.
    at: std::collections::BTreeMap<usize, (u64, Key)>,
}

static TALLY: Mutex<Option<Book>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Book) -> R) -> R {
    let mut t = TALLY.lock().unwrap_or_else(|e| e.into_inner());
    f(t.get_or_insert_with(Book::default))
}

const KEY: GUID = GUID::from_u128(0x8c4e2a19_7d3b_4f60_a1e5_2b9c6d0f3a74);

#[repr(C)]
struct Watch {
    methods: &'static [*const (); 3],
    references: AtomicU32,
    key: Key,
    bytes: u64,
    /// Its CPU address once mapped (0: not yet).
    ptr: AtomicUsize,
}

struct Methods([*const (); 3]);
// SAFETY: function addresses only.
unsafe impl Sync for Methods {}

static WATCH: Methods = Methods([query as *const (), add_ref as *const (), release as *const ()]);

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
    unsafe { (*this.cast::<Watch>()).references.fetch_add(1, Ordering::Relaxed) + 1 }
}

unsafe extern "system" fn release(this: *mut c_void) -> u32 {
    // SAFETY: as above; the last reference frees the box it was made as.
    unsafe {
        let left = (*this.cast::<Watch>()).references.fetch_sub(1, Ordering::AcqRel) - 1;
        if left == 0 {
            let gone = Box::from_raw(this.cast::<Watch>());
            with(|t| {
                let e = t.tally.entry(gone.key).or_default();
                e.alive = e.alive.saturating_sub(1);
                e.alive_bytes = e.alive_bytes.saturating_sub(gone.bytes);
                let ptr = gone.ptr.load(Ordering::Relaxed);
                if ptr != 0 {
                    t.at.remove(&ptr);
                }
            });
        }
        left
    }
}

/// `buffer` of `bytes` was made by `maker` for the line `at`.
/// `data`: its CPU address, null if not mapped yet ([`mapped`] then).
pub(crate) fn made(
    maker: &'static str,
    at: &'static Location<'static>,
    buffer: &ID3D12Resource,
    bytes: u64,
    data: *mut c_void,
) {
    if !on() {
        return;
    }
    let key = (maker, at.file(), at.line());
    let ptr = data as usize;
    with(|t| {
        if ptr != 0 {
            t.at.insert(ptr, (bytes, key));
        }
        let e = t.tally.entry(key).or_default();
        e.made += 1;
        e.made_bytes += bytes;
        e.alive += 1;
        e.alive_bytes += bytes;
    });
    let watch = Box::into_raw(Box::new(Watch {
        methods: &WATCH.0,
        references: AtomicU32::new(1),
        key,
        bytes,
        ptr: AtomicUsize::new(ptr),
    }));
    // SAFETY: a COM object of ours with one reference, which this takes and
    // drops at the end; the buffer takes its own.
    unsafe {
        let object = IUnknown::from_raw(watch.cast());
        if buffer.SetPrivateDataInterface(&KEY, &object).is_err() {
            // Not watched: counted as alive for good; said in the line.
            tracing::info!("MADE-BY: private data refused at {}:{}", at.file(), at.line());
        }
    }
}

/// A buffer made unmapped ([`made`] with a null address) is mapped at `data`.
pub(crate) fn mapped(buffer: &ID3D12Resource, data: *mut c_void) {
    if !on() || data.is_null() {
        return;
    }
    let mut object: *mut c_void = std::ptr::null_mut();
    let mut size = size_of::<*mut c_void>() as u32;
    // SAFETY: the private data under KEY is an interface: its pointer is
    // written (with a reference added, given back below).
    if unsafe { buffer.GetPrivateData(&KEY, &mut size, Some((&raw mut object).cast())) }.is_err() || object.is_null() {
        return;
    }
    // SAFETY: one of ours ([`made`]); the reference GetPrivateData added is
    // dropped with `owned`.
    let owned = unsafe { IUnknown::from_raw(object) };
    let watch = unsafe { &*object.cast::<Watch>() };
    if watch.ptr.swap(data as usize, Ordering::Relaxed) == 0 {
        with(|t| t.at.insert(data as usize, (watch.bytes, watch.key)));
    }
    drop(owned);
}

/// For the memory map: the makers of the live buffers whose CPU addresses
/// lie in `[base, base + len)`, with how many buffers and bytes.
pub(crate) fn inside(base: usize, len: usize) -> Vec<(Key, u64, u64)> {
    if !on() {
        return Vec::new();
    }
    with(|t| {
        let mut by: HashMap<Key, (u64, u64)> = HashMap::new();
        for (_, &(bytes, key)) in t.at.range(base..base.saturating_add(len)) {
            let e = by.entry(key).or_default();
            e.0 += 1;
            e.1 += bytes;
        }
        by.into_iter().map(|(k, (n, b))| (k, n, b)).collect()
    })
}

/// The name of a maker's line, short.
pub(crate) fn name(key: Key) -> String {
    format!("{} {}:{}", key.0, key.1.rsplit(['/', '\\']).next().unwrap_or(key.1), key.2)
}

/// The lines that made the most, by bytes alive then by bytes made.
pub(crate) fn log() {
    if !on() {
        return;
    }
    let rows: Vec<(Key, Tally)> = with(|t| t.tally.iter().map(|(k, v)| (*k, *v)).collect());
    let mb = |b: u64| b as f64 / (1 << 20) as f64;
    let show = |rows: &[(Key, Tally)]| -> String {
        rows.iter()
            .map(|((maker, file, line), t)| {
                format!(
                    "{maker} {}:{line} alive {} {:.0} MB, made {} {:.0} MB",
                    file.rsplit(['/', '\\']).next().unwrap_or(file),
                    t.alive,
                    mb(t.alive_bytes),
                    t.made,
                    mb(t.made_bytes)
                )
            })
            .collect::<Vec<_>>()
            .join("; ")
    };
    let mut alive = rows.clone();
    alive.sort_by_key(|r| std::cmp::Reverse(r.1.alive_bytes));
    let mut made = rows.clone();
    made.sort_by_key(|r| std::cmp::Reverse(r.1.made_bytes));
    let total = rows.iter().fold([0u64; 4], |a, (_, t)| [a[0] + t.alive, a[1] + t.alive_bytes, a[2] + t.made, a[3] + t.made_bytes]);
    tracing::info!(
        "MADE-BY (VICTORY_MADE_BY): alive {} {:.0} MB, made {} {:.0} MB; most alive: {}",
        total[0],
        mb(total[1]),
        total[2],
        mb(total[3]),
        show(&alive[..alive.len().min(8)])
    );
    tracing::info!("MADE-BY most made: {}", show(&made[..made.len().min(8)]));
}
