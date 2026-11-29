//! Work for a list that a thread of ours does while the title records on:
//! the pass over the heap's buffer views (`crate::draw`), which took 12 to 17
//! ms of one recording thread at the frame's first list that needs it, with
//! the submission of that list, and of those behind it, waiting.
//! `VICTORY_HEAP_PASS_ASIDE=0`: done where it is needed, as before.
//!
//! What it finds are refreshes of host copies, which are steps of the list
//! for its submission, and what it makes are descriptors, which the card
//! reads when the list runs: both are there when the list is closed
//! (`HostList::close` waits), and the refreshes stand at the place in the
//! list's steps where the pass was begun.

use super::*;

/// A host copy, and the title memory of it (from, to).
pub(crate) type Refresh = (std::sync::Arc<crate::shadow::Shadow>, u64, u64);

/// What is being found, until it is.
pub(crate) struct Coming(Mutex<Option<Vec<Refresh>>>, std::sync::Condvar);

/// Since the last frame line: microseconds lists waited at their close.
pub(crate) static WAITED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl Coming {
    /// What was found.
    pub(crate) fn wait(&self) -> Vec<Refresh> {
        let began = std::time::Instant::now();
        let _waiting = crate::timeline::span("a list's close waits for the heap's views");
        let mut found = self.0.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(found) = found.take() {
                WAITED.fetch_add(began.elapsed().as_micros() as u64, Ordering::Relaxed);
                return found;
            }
            found = self.1.wait(found).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn found(&self, what: Vec<Refresh>) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(what);
        self.1.notify_all();
    }
}

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_HEAP_PASS_ASIDE").is_none_or(|v| v != "0"))
}

type Job = Box<dyn FnOnce() + Send>;

/// `work` begins on the thread for it, one after another; here and now if
/// there is no such thread.
pub(crate) fn begin(work: impl FnOnce() -> Vec<Refresh> + Send + 'static) -> std::sync::Arc<Coming> {
    static THREAD: OnceLock<Option<Mutex<std::sync::mpsc::Sender<Job>>>> = OnceLock::new();
    let coming = std::sync::Arc::new(Coming(Mutex::new(None), std::sync::Condvar::new()));
    let told = coming.clone();
    let job: Job = Box::new(move || {
        // (However it ends, the list that waits goes on.)
        let _aside = crate::timeline::span("beside: the heap's views");
        let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_default();
        told.found(found);
    });
    let thread = THREAD.get_or_init(|| {
        let (send, jobs) = std::sync::mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("victory-aside".into())
            .spawn(move || {
                crate::cores::keep_on_fast_cores("victory-aside");
                jobs.into_iter().for_each(|job| job())
            })
            .ok()
            .map(|_| Mutex::new(send))
    });
    match thread {
        Some(send) => {
            if let Err(job) = send.lock().unwrap_or_else(|e| e.into_inner()).send(job) {
                (job.0)();
            }
        }
        None => job(),
    }
    coming
}

/// `VICTORY_HEAP_PASS_THREAD=1` (with `VICTORY_THIN=1`; off: as before):
/// the texture pass (`crate::draw`: the heap pass's texture side, and its
/// early run) is recorded by a thread of ours on a list of its own, not on
/// the thread that translates the list that asked for it, which goes on
/// translating. At its close that list waits for the pass if it is still
/// running ([`HostList::ahead_coming`]); in the line the pass's list runs
/// just ahead of it (`crate::queue` `jobs_of`): its uploads stand before the
/// same draws as before, and before the list's earlier ones too.
pub(crate) fn listed_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        if !std::env::var_os("VICTORY_HEAP_PASS_THREAD").is_some_and(|v| v == "1") {
            return false;
        }
        if !crate::list::thin::on() {
            tracing::warn!("VICTORY_HEAP_PASS_THREAD=1 needs VICTORY_THIN=1: the texture pass runs where it is asked for");
            return false;
        }
        tracing::info!("the texture pass is recorded by a thread of ours, its list ahead of the one that asked (VICTORY_HEAP_PASS_THREAD=1)");
        true
    })
}

/// A list a thread of ours records for another, until it is made.
pub(crate) struct Listed(Mutex<Option<Made>>, std::sync::Condvar);

/// The list made (none: no host list could be had, or it recorded nothing).
struct Made(Option<crate::list::Detached>);

// SAFETY: D3D12 objects are free-threaded; the list is recorded by our thread
// alone and closed before anybody else takes it, as a job in the line is.
unsafe impl Send for Made {}

impl Listed {
    /// Waits until it is made.
    pub(crate) fn wait(&self) {
        let mut made = self.0.lock().unwrap_or_else(|e| e.into_inner());
        while made.is_none() {
            made = self.1.wait(made).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// The list, once made; it is given once.
    pub(crate) fn take(&self) -> Option<crate::list::Detached> {
        self.wait();
        self.0.lock().unwrap_or_else(|e| e.into_inner()).as_mut()?.0.take()
    }
}

/// Since the last frame-rate line: runs the thread recorded, microseconds
/// of their work, and microseconds lists waited for them at their close.
pub(crate) static LISTED: [std::sync::atomic::AtomicU64; 3] = [const { std::sync::atomic::AtomicU64::new(0) }; 3];

/// `work` records on the thread for it, one run after another; here and now
/// if there is no such thread.
pub(crate) fn begin_listed(
    work: impl FnOnce() -> Option<crate::list::Detached> + Send + 'static,
) -> std::sync::Arc<Listed> {
    static THREAD: OnceLock<Option<Mutex<std::sync::mpsc::Sender<Job>>>> = OnceLock::new();
    let listed = std::sync::Arc::new(Listed(Mutex::new(None), std::sync::Condvar::new()));
    let told = listed.clone();
    let job: Job = Box::new(move || {
        let began = std::time::Instant::now();
        let _aside = crate::timeline::span("beside: the texture pass");
        // (However it ends, the list that waits goes on.)
        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_default();
        LISTED[0].fetch_add(1, Ordering::Relaxed);
        LISTED[1].fetch_add(began.elapsed().as_micros() as u64, Ordering::Relaxed);
        *told.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(Made(made));
        told.1.notify_all();
    });
    let thread = THREAD.get_or_init(|| {
        let (send, jobs) = std::sync::mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("victory-texpass".into())
            .spawn(move || {
                crate::cores::keep_on_fast_cores("victory-texpass");
                // The line waits for its work (a list's close waits for it).
                crate::queue::no_drain_here();
                jobs.into_iter().for_each(|job| job())
            })
            .ok()
            .map(|_| Mutex::new(send))
    });
    match thread {
        Some(send) => {
            if let Err(job) = send.lock().unwrap_or_else(|e| e.into_inner()).send(job) {
                (job.0)();
            }
        }
        None => job(),
    }
    listed
}

/// For the frame-rate line.
pub(crate) fn listed_line(frames: f64) {
    if !listed_on() {
        return;
    }
    let [runs, work, waited] = [0, 1, 2].map(|i| LISTED[i].swap(0, Ordering::Relaxed) as f64 / frames);
    tracing::info!(
        "the texture pass on a thread of ours per frame (VICTORY_HEAP_PASS_THREAD): {runs:.2} runs, {:.1} ms of its work, {:.1} ms \
         waited for at the lists' close",
        work / 1e3,
        waited / 1e3
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_found_is_waited_for_and_a_panic_lets_the_list_go_on() {
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let coming = begin(move || {
            let _ = wait.recv();
            Vec::new()
        });
        assert!(coming.0.lock().unwrap().is_none());
        go.send(()).unwrap();
        assert!(coming.wait().is_empty());
        assert!(begin(|| panic!("a panic of the work")).wait().is_empty());
        assert!(begin(Vec::new).wait().is_empty());
    }
}
