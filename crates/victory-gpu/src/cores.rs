//! Which processors our own threads run on, where a processor has two kinds
//! of cores. `cpu_sets` and `keep_on_fast_cores` are fxceless/victory-fork's
//! (`framelog.rs`, commit 0b0074e0, GPL-3.0-or-later, as this).

/// One processor set of group 0: its id, its efficiency class (higher is
/// faster), its physical core (the same for a core's logical processors)
/// and its logical processor.
#[derive(Clone, Copy)]
struct Set {
    id: u32,
    class: u8,
    core: u8,
    logical: u8,
}

/// The system's processor sets of group 0.
fn cpu_set_records() -> Vec<Set> {
    use windows_sys::Win32::System::SystemInformation::{GetSystemCpuSetInformation, SYSTEM_CPU_SET_INFORMATION};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut bytes = 0u32;
    // SAFETY: a size query, then the call into a buffer of that size.
    unsafe { GetSystemCpuSetInformation(std::ptr::null_mut(), 0, &mut bytes, GetCurrentProcess(), 0) };
    let mut buffer = vec![0u64; (bytes as usize).div_ceil(8).max(1)];
    // SAFETY: as above; the buffer holds `bytes` bytes, aligned for the records.
    let ok = unsafe { GetSystemCpuSetInformation(buffer.as_mut_ptr().cast(), bytes, &mut bytes, GetCurrentProcess(), 0) };
    let mut sets = Vec::new();
    let mut at = 0usize;
    while ok != 0 && at + size_of::<SYSTEM_CPU_SET_INFORMATION>() <= bytes as usize {
        // SAFETY: a record inside the buffer; each says its own size.
        let info = unsafe { &*(buffer.as_ptr().cast::<u8>().add(at).cast::<SYSTEM_CPU_SET_INFORMATION>()) };
        if info.Size == 0 {
            break;
        }
        // SAFETY: the record's type is CpuSet (the only one there is).
        let set = unsafe { &info.Anonymous.CpuSet };
        if set.Group == 0 {
            sets.push(Set {
                id: set.Id,
                class: set.EfficiencyClass,
                core: set.CoreIndex,
                logical: set.LogicalProcessorIndex,
            });
        }
        at += info.Size as usize;
    }
    sets
}

/// The system's processor sets of group 0: each one's id and its efficiency
/// class (higher is faster).
fn cpu_sets() -> Vec<(u32, u8)> {
    cpu_set_records().iter().map(|s| (s.id, s.class)).collect()
}

/// The sets of the fastest class, if there are slower ones too.
fn fast_of(sets: &[(u32, u8)]) -> Vec<u32> {
    let best = sets.iter().map(|c| c.1).max().unwrap_or(0);
    let fast: Vec<u32> = sets.iter().filter(|c| c.1 == best).map(|c| c.0).collect();
    if fast.len() == sets.len() { Vec::new() } else { fast }
}

/// The sets of the `n`th physical core of the fastest class (0 first, in
/// the order of the cores' indexes), and the sets of all the others.
fn split_lane(sets: &[Set], n: usize) -> Option<(Vec<u32>, Vec<u32>)> {
    let best = sets.iter().map(|s| s.class).max()?;
    let mut cores: Vec<u8> = sets.iter().filter(|s| s.class == best).map(|s| s.core).collect();
    cores.sort_unstable();
    cores.dedup();
    let core = *cores.get(n)?;
    let lane: Vec<u32> = sets.iter().filter(|s| s.core == core).map(|s| s.id).collect();
    let rest: Vec<u32> = sets.iter().filter(|s| s.core != core).map(|s| s.id).collect();
    (!rest.is_empty()).then_some((lane, rest))
}

/// `VICTORY_LANE_CORE=<n>` (unset: no core is kept, as before): the `n`th
/// physical core of the fastest class is the lane's alone (the thread that
/// prepares and sends submissions, [`keep_lane_on_its_core`]). Both of its
/// logical processors (the lane's and its SMT sibling) are left out of the
/// process's default sets, which the title's threads, the driver's and
/// ours that ask for nothing run on, and out of the fast cores ours ask
/// for. Read and set once, by whichever comes first. The lane's sets.
fn lane_core() -> Option<&'static [u32]> {
    static LANE: std::sync::OnceLock<Option<Vec<u32>>> = std::sync::OnceLock::new();
    LANE.get_or_init(|| {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessDefaultCpuSets};
        let n: usize = std::env::var("VICTORY_LANE_CORE").ok()?.trim().parse().ok()?;
        let sets = cpu_set_records();
        let Some((lane, rest)) = split_lane(&sets, n) else {
            tracing::warn!(n, "VICTORY_LANE_CORE: no such core of the fastest class; no core is kept for the lane");
            return None;
        };
        // SAFETY: our own process and a list of the system's own set ids.
        if unsafe { SetProcessDefaultCpuSets(GetCurrentProcess(), rest.as_ptr(), rest.len() as u32) } == 0 {
            tracing::warn!(
                error = %std::io::Error::last_os_error(),
                "VICTORY_LANE_CORE: the process's default sets could not be set; no core is kept for the lane"
            );
            return None;
        }
        let logical: Vec<u8> = sets.iter().filter(|s| lane.contains(&s.id)).map(|s| s.logical).collect();
        tracing::info!(n, ?logical, others = rest.len(), "a core is kept for the lane alone (VICTORY_LANE_CORE)");
        Some(lane)
    })
    .as_deref()
}

/// `VICTORY_FAST_CORES`: 0: no thread asks; 1: the threads a frame waits for
/// one by one; 2 (the default): the threads they share their work with too;
/// 3: those that work beside the rest as well (lists translated, descriptors
/// made): more threads by then than the fast cores run at a time, while the
/// slow ones stood idle.
fn stage() -> u32 {
    static STAGE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *STAGE.get_or_init(|| std::env::var("VICTORY_FAST_CORES").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(2))
}

/// Asks the system to run the calling thread, which a frame waits for, on
/// the fast cores only, where the processor has two kinds. That fork's submit
/// thread was found on a slow one in 1,529 looks of 24,021. (A selection of
/// processors is a preference the scheduler keeps unless nothing of it is
/// free.) The title's threads are not asked for.
pub(crate) fn keep_on_fast_cores(what: &str) {
    ask(what, 1);
}

/// The lane asks for its own core, where `VICTORY_LANE_CORE` keeps one
/// ([`lane_core`]): whether it did (if not, it asks for the fast cores, as
/// before).
pub(crate) fn keep_lane_on_its_core(what: &str) -> bool {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadSelectedCpuSets};
    let Some(lane) = lane_core() else { return false };
    // SAFETY: our own thread and a list of the system's own set ids.
    if unsafe { SetThreadSelectedCpuSets(GetCurrentThread(), lane.as_ptr(), lane.len() as u32) } == 0 {
        let error = std::io::Error::last_os_error();
        tracing::warn!(what, %error, "the lane could not be kept on its own core");
        return false;
    }
    tracing::info!(what, sets = lane.len(), "the lane is kept on its own core (VICTORY_LANE_CORE)");
    true
}

/// [`keep_on_fast_cores`] for one of the threads a submission's preparing or
/// a landing shares its work with.
pub(crate) fn keep_helper_on_fast_cores(what: &str) {
    ask(what, 2);
}

/// [`keep_on_fast_cores`] for one of many threads whose work is ahead of what
/// a frame waits for.
pub(crate) fn keep_many_on_fast_cores(what: &str) {
    ask(what, 3);
}

fn ask(what: &str, from: u32) {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadSelectedCpuSets};
    if stage() < from {
        return;
    }
    static FAST: std::sync::OnceLock<(Vec<u32>, usize)> = std::sync::OnceLock::new();
    let (fast, of) = FAST.get_or_init(|| {
        let sets = cpu_sets();
        let mut fast = fast_of(&sets);
        // VICTORY_LANE_CORE: the lane's core is left to the lane.
        if let Some(lane) = lane_core() {
            fast.retain(|id| !lane.contains(id));
        }
        (fast, sets.len())
    });
    // All alike (or nothing known): nothing to ask for.
    if fast.is_empty() {
        return;
    }
    // SAFETY: our own thread and a list of the system's own set ids.
    let ok = unsafe { SetThreadSelectedCpuSets(GetCurrentThread(), fast.as_ptr(), fast.len() as u32) };
    if ok == 0 {
        tracing::warn!(what, error = %std::io::Error::last_os_error(), "the thread could not be kept on the fast cores");
    } else {
        tracing::info!(what, fast = fast.len(), of, "the thread is kept on the fast cores (VICTORY_FAST_CORES=0: not)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fast_cores_are_those_of_the_best_class_if_there_is_a_worse_one() {
        assert_eq!(fast_of(&[(256, 1), (257, 1), (258, 0)]), [256, 257]);
        assert!(fast_of(&[(256, 0), (257, 0)]).is_empty());
        assert!(fast_of(&[]).is_empty());
        assert!(!cpu_sets().is_empty());
        std::thread::spawn(|| keep_on_fast_cores("test")).join().unwrap();
    }

    #[test]
    fn the_lane_takes_both_logical_processors_of_the_nth_fast_core() {
        let set = |id, class, core, logical| Set { id, class, core, logical };
        // Two fast cores of two logical processors each, then two slow ones.
        let sets = [
            set(256, 1, 0, 0),
            set(257, 1, 0, 1),
            set(258, 1, 2, 2),
            set(259, 1, 2, 3),
            set(260, 0, 4, 4),
            set(261, 0, 5, 5),
        ];
        assert_eq!(split_lane(&sets, 1), Some((vec![258, 259], vec![256, 257, 260, 261])));
        assert_eq!(split_lane(&sets, 0), Some((vec![256, 257], vec![258, 259, 260, 261])));
        assert_eq!(split_lane(&sets, 2), None);
        // One core only: nothing would be left for the rest.
        assert_eq!(split_lane(&sets[..2], 0), None);
    }
}
