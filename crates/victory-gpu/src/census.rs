//! Diagnostics (`VICTORY_MEM_CENSUS=1`; off by default, and off every hook
//! is one look at a flag): the title memory copied whole because it is not
//! watched, sent up and fetched back, by the allocation it lies in. Every
//! ~5 s with the frame-rate line: the totals per frame, then the
//! allocations that move most, each with where its memory came from (a heap
//! the title made through the device, a committed resource from our
//! allocator or the title's; any other is "not ours", grouped by
//! `VirtualQuery`'s allocation base), the title's heap kind and flags, its
//! Map calls and placed resources since made, its memory type and
//! protection, and how many host copies (spans) of it moved. One host copy
//! whose whole copies come as pieces is `VICTORY_REFRESH_PIECES` cutting it;
//! several are views aliasing it. Bytes only: no times (the census's own
//! locks would be in them).

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Whether the census runs (`VICTORY_MEM_CENSUS=1`).
pub(crate) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_MEM_CENSUS").is_some_and(|v| v == "1"))
}

/// Memory of ours handed to the title: bytes, where from, the title's heap
/// kind and flags, and its Map calls and placed resources since made.
struct Made {
    len: usize,
    origin: &'static str,
    kind: u32,
    flags: u32,
    maps: u64,
    placed: u64,
}

/// By address.
static MADE: Mutex<BTreeMap<usize, Made>> = Mutex::new(BTreeMap::new());

pub(crate) fn made(at: usize, len: usize, origin: &'static str, kind: u32, flags: u32) {
    let entry = Made { len, origin, kind, flags, maps: 0, placed: 0 };
    MADE.lock().unwrap_or_else(|e| e.into_inner()).insert(at, entry);
}

/// Memory of ours at `at` went back (an address not noted is left alone).
pub(crate) fn gone(at: usize) {
    MADE.lock().unwrap_or_else(|e| e.into_inner()).remove(&at);
}

/// The title mapped a resource at `at` (`ID3D12Resource::Map`).
pub(crate) fn mapped(at: usize) {
    bump(at, |m| m.maps += 1);
}

/// The title placed a resource at `at` (in a heap of ours).
pub(crate) fn placed(at: usize) {
    bump(at, |m| m.placed += 1);
}

fn bump(at: usize, f: impl FnOnce(&mut Made)) {
    let mut all = MADE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((&base, m)) = all.range_mut(..=at).next_back() && at < base + m.len {
        f(m);
    }
}

/// The memory of ours `at` lies in: its address and what is noted of it.
fn owner(all: &BTreeMap<usize, Made>, at: usize) -> Option<(usize, &Made)> {
    all.range(..=at).next_back().filter(|&(&base, m)| at < base + m.len).map(|(&base, m)| (base, m))
}

/// Of a host copy: bytes copied whole in one go and as pieces, whole copies
/// (either), bytes sent up and bytes fetched.
pub(crate) const WHOLE: usize = 0;
pub(crate) const WHOLE_PIECE: usize = 1;
const COPIES: usize = 2;
pub(crate) const UP: usize = 3;
pub(crate) const FETCHED: usize = 4;

/// By host copy (title address, bytes), since the last census line.
static MOVED: Mutex<Option<HashMap<(u64, u64), [u64; 5]>>> = Mutex::new(None);

/// `bytes` of the host copy of `span` (title address, bytes) went `way`.
pub(crate) fn moved(way: usize, span: (u64, u64), bytes: u64) {
    if bytes == 0 {
        return;
    }
    let mut all = MOVED.lock().unwrap_or_else(|e| e.into_inner());
    let m = all.get_or_insert_with(HashMap::new).entry(span).or_default();
    m[way] += bytes;
    if way <= WHOLE_PIECE {
        m[COPIES] += 1;
    }
}

/// `VirtualQuery` of `at`: allocation base, memory type, protection (zeros
/// if it fails).
fn query(at: usize) -> (usize, u32, u32) {
    use windows_sys::Win32::System::Memory::{MEMORY_BASIC_INFORMATION, VirtualQuery};
    // SAFETY: plain data filled in by the query.
    let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: a valid out pointer of the right size.
    unsafe { VirtualQuery(at as *const _, &mut info, size_of_val(&info)) };
    (info.AllocationBase as usize, info.Type, info.Protect)
}

/// With the frame-rate line, `frames` presented since the last one: every
/// ~5 s, what moved per frame since the last census line.
pub(crate) fn line(frames: f64) {
    if !on() {
        return;
    }
    static SINCE: Mutex<Option<(Instant, f64)>> = Mutex::new(None);
    let now = Instant::now();
    let (secs, frames) = {
        let mut since = SINCE.lock().unwrap_or_else(|e| e.into_inner());
        let Some((start, counted)) = *since else {
            // The first window starts here: what moved before it was not
            // counted in frames.
            *since = Some((now, 0.0));
            *MOVED.lock().unwrap_or_else(|e| e.into_inner()) = None;
            return;
        };
        let (counted, secs) = (counted + frames, now.duration_since(start));
        if secs < Duration::from_secs(5) {
            *since = Some((start, counted));
            return;
        }
        *since = Some((now, 0.0));
        (secs.as_secs_f64(), counted.max(1.0))
    };
    let moved = MOVED.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_default();
    #[derive(Default)]
    struct Group {
        what: String,
        sum: [u64; 5],
        copies: usize,
        largest: (u64, u64),
    }
    // Keyed (ours, address): ours by the registry, any other by its
    // allocation base.
    let mut groups: HashMap<(bool, usize), Group> = HashMap::new();
    {
        let made = MADE.lock().unwrap_or_else(|e| e.into_inner());
        for (&(start, len), m) in &moved {
            let (key, what) = match owner(&made, start as usize) {
                Some((base, a)) => (
                    (true, base),
                    format!(
                        "+{:#x} {}, heap kind {} flags {:#x}, {} Map calls and {} placed resources since made",
                        a.len, a.origin, a.kind, a.flags, a.maps, a.placed
                    ),
                ),
                None => ((false, query(start as usize).0), " not ours (grouped by its allocation base)".into()),
            };
            let g = groups.entry(key).or_insert_with(|| Group { what, ..Default::default() });
            for (s, v) in g.sum.iter_mut().zip(m) {
                *s += v;
            }
            g.copies += 1;
            if len > g.largest.1 {
                g.largest = (start, len);
            }
        }
    }
    let mb = |b: u64| b as f64 / 1e6 / frames;
    let total = |i: usize| moved.values().map(|m| m[i]).sum::<u64>();
    tracing::info!(
        "memory census per frame over {secs:.0} s, {frames:.0} frames (VICTORY_MEM_CENSUS=1): {:.1} MB copied whole (memory \
         not watched; {:.1} MB of it as pieces), {:.1} MB sent up, {:.1} MB fetched; {} host copies in {} allocations, the most:",
        mb(total(WHOLE) + total(WHOLE_PIECE)),
        mb(total(WHOLE_PIECE)),
        mb(total(UP)),
        mb(total(FETCHED)),
        moved.len(),
        groups.len()
    );
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_by_key(|(_, g)| std::cmp::Reverse(g.sum[WHOLE] + g.sum[WHOLE_PIECE] + g.sum[UP] + g.sum[FETCHED]));
    for ((_, base), g) in groups.into_iter().take(8) {
        let (_, kind, protect) = query(base);
        tracing::info!(
            "  {base:#x}{} (memory {kind:#x}, protection {protect:#x}): {:.2} MB copied whole in {:.1} copies/frame ({:.2} MB \
             as pieces), {:.2} MB up, {:.2} MB fetched; {} host copies of it, the largest {:#x}+{:#x}",
            g.what,
            mb(g.sum[WHOLE] + g.sum[WHOLE_PIECE]),
            g.sum[COPIES] as f64 / frames,
            mb(g.sum[WHOLE_PIECE]),
            mb(g.sum[UP]),
            mb(g.sum[FETCHED]),
            g.copies,
            g.largest.0,
            g.largest.1
        );
    }
}
