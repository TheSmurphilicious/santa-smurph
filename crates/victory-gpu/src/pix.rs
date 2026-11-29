//! Diagnostics: PIX's own GPU captures, asked for by the program
//! (`VICTORY_PIX_CAPTURE=1`; default off = nothing: the capturer is not
//! loaded and nothing changes).
//!
//! With the switch on, PIX's GPU capturer (`WinPixGpuCapturer.dll`) is
//! loaded before the host device is made (`crate::host`): the one named by
//! `VICTORY_PIX_DLL`, else the newest under
//! `C:\Program Files\Microsoft PIX\<version>\`. The log says which, or that
//! none was found. [`capture_next_frames`] then asks it, through its export
//! `CaptureNextFrame` (the export behind `pix3_win.h`'s `PIXGpuCaptureNextFrames` wrapper; the DLL also exports BeginProgrammaticGpuCapture, EndProgrammaticGpuCapture, ExecuteCommand, SetHUDOptions), to capture the next
//! frames into a `.wpix` file; the flash trigger (`crate::flash`) does so at
//! a large flash (`VICTORY_PIX_CAPTURE_DIR`, `VICTORY_PIX_CAPTURE_MOST`).
//!
//! A run with the capturer loaded is slower (its pipelines are made again
//! under it, and it follows every call): for capture sessions only, never
//! for measurements. A capture is some GB and the game stands still for
//! seconds while it is written.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

/// `PIXGpuCaptureNextFrames(PCWSTR fileName, UINT32 numFrames) -> HRESULT`.
type NextFrames = unsafe extern "system" fn(*const u16, u32) -> i32;

/// Whether `VICTORY_PIX_CAPTURE=1`.
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_PIX_CAPTURE").is_some_and(|v| v == "1"))
}

/// The capturer's export, once it is loaded.
static NEXT: OnceLock<Option<usize>> = OnceLock::new();

/// Loads the capturer if the switch is on (once). Called before the D3D12
/// device is made.
pub(crate) fn load() {
    if !on() {
        return;
    }
    let _ = NEXT.get_or_init(|| {
        let Some(dll) = capturer() else {
            tracing::warn!(
                "PIX capture (VICTORY_PIX_CAPTURE): no WinPixGpuCapturer.dll (VICTORY_PIX_DLL unset, none under \
                 C:\\Program Files\\Microsoft PIX): no PIX captures"
            );
            return None;
        };
        let wide: Vec<u16> = dll.as_os_str().to_string_lossy().encode_utf16().chain([0]).collect();
        // SAFETY: a NUL-terminated path.
        let module = unsafe { LoadLibraryW(wide.as_ptr()) };
        if module.is_null() {
            tracing::warn!(
                dll = %dll.display(),
                error = %std::io::Error::last_os_error(),
                "PIX capture (VICTORY_PIX_CAPTURE): the capturer could not be loaded: no PIX captures"
            );
            return None;
        }
        // SAFETY: a loaded module and a NUL-terminated name.
        let next = unsafe { GetProcAddress(module, c"CaptureNextFrame".as_ptr().cast()) }.map(|f| f as usize);
        match next {
            Some(_) => tracing::info!(
                dll = %dll.display(),
                "PIX capture (VICTORY_PIX_CAPTURE): the PIX GPU capturer is loaded (this run is slower: for capture \
                 sessions only)"
            ),
            None => tracing::warn!(
                dll = %dll.display(),
                "PIX capture (VICTORY_PIX_CAPTURE): the capturer is loaded, but has no CaptureNextFrame export: no PIX \
                 captures"
            ),
        }
        next
    });
}

/// The capturer to load: `VICTORY_PIX_DLL`, else the newest version's
/// under `C:\Program Files\Microsoft PIX`.
fn capturer() -> Option<PathBuf> {
    if let Some(dll) = std::env::var_os("VICTORY_PIX_DLL").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(dll));
    }
    let base = Path::new(r"C:\Program Files\Microsoft PIX");
    let mut best: Option<(Vec<u64>, PathBuf)> = None;
    for entry in std::fs::read_dir(base).ok()?.flatten() {
        let dll = entry.path().join("WinPixGpuCapturer.dll");
        if !dll.is_file() {
            continue;
        }
        let version = version(&entry.file_name().to_string_lossy());
        if best.as_ref().is_none_or(|b| version > b.0) {
            best = Some((version, dll));
        }
    }
    best.map(|b| b.1)
}

/// The numbers in a folder's name, in order (`2509.25` is `[2509, 25]`).
fn version(name: &str) -> Vec<u64> {
    name.split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse().ok())
        .collect()
}

/// Whether the capturer is loaded and has its export.
pub(crate) fn ready() -> bool {
    NEXT.get().copied().flatten().is_some()
}

/// Asks PIX to capture the next `frames` frames into `path` (a `.wpix`
/// file; its folder is made): whether it took the request.
pub(crate) fn capture_next_frames(path: &Path, frames: u32) -> bool {
    let Some(next) = NEXT.get().copied().flatten() else {
        return false;
    };
    if let Some(folder) = path.parent() {
        let _ = std::fs::create_dir_all(folder);
    }
    let wide: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().chain([0]).collect();
    // SAFETY: the export's address, of the type `pix3_win.h` gives it.
    let next: NextFrames = unsafe { std::mem::transmute::<usize, NextFrames>(next) };
    // SAFETY: a NUL-terminated path that outlives the call.
    let hr = unsafe { next(wide.as_ptr(), frames) };
    if hr < 0 {
        tracing::warn!(
            path = %path.display(),
            hr = %format!("{:#010x}", hr as u32),
            "PIX capture (VICTORY_PIX_CAPTURE): CaptureNextFrame failed"
        );
        return false;
    }
    tracing::info!(
        "PIX capture asked for the next frame: {} ({frames} frame(s); about 2.4 GB, the game stands still for seconds \
         while PIX writes it)",
        path.display()
    );
    true
}

/// Where flash captures go: `VICTORY_PIX_CAPTURE_DIR`, else
/// `D:\victory-data\pix`.
pub(crate) fn folder() -> PathBuf {
    std::env::var_os("VICTORY_PIX_CAPTURE_DIR")
        .filter(|v| !v.is_empty())
        .map_or_else(|| PathBuf::from(r"D:\victory-data\pix"), PathBuf::from)
}

/// `VICTORY_PIX_CAPTURE_MOST`: PIX captures a run asks for, at the most (3).
pub(crate) fn most() -> u32 {
    static MOST: OnceLock<u32> = OnceLock::new();
    *MOST.get_or_init(|| {
        std::env::var("VICTORY_PIX_CAPTURE_MOST")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_by_their_numbers() {
        assert!(version("2509.25") > version("2408.9"));
        assert!(version("2408.10") > version("2408.9"));
        assert_eq!(version("2405.15.002-OneBranch_release"), vec![2405, 15, 2]);
    }
}
