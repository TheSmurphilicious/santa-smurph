//! Diagnostics: one-frame flashes caught while the title runs.
//! `VICTORY_FLASH_TRIGGER=1` (default off = nothing): every presented frame
//! is read back as a few rows of pixels (108 rows, one copy each, in the
//! list that presents it), made a 192x108 thumbnail when that list has run (one
//! frame later when presents are sent ahead) and compared with the frames
//! before it, as a video's frames are compared: a
//! frame B that differs from both neighbours A and A' while they match each
//! other (A-B-A, or A-B-B-A for a flash of two presents) is a flash, over
//! the whole picture (luminance, mean absolute difference over 0-255: both
//! d(A,B) and d(B,A') over `VICTORY_FLASH_TRIGGER_D`, default 12, and
//! d(A,A') under a third of the smaller) or in a tile of a 4x4 grid (both
//! over twice that, 24, and d(A,A') under a third of it, 8). "A third" is
//! `VICTORY_FLASH_TRIGGER_AA` (default 3: d(A,A') times it must stay under
//! the flash's difference); 1.5 also takes a flash whose neighbours move a
//! little (the cell cutscene's glass frame: d(A,A') ~11 against d(A,B) ~30).
//!
//! At a flash, at most one a second:
//! - one WARN line, `flash trigger (VICTORY_FLASH_TRIGGER): a one-frame
//!   flash at frame F, t=S s: ...`. F is the presented frame (the title's
//!   presents, as `frame presented` lines count them), followed by the
//!   frame the hitch lines name (`crate::frame::current()`: frames begun);
//!   S is seconds since the process began, as the hitch lines count them.
//!   It has the mean luminance (0-255) of A, B and A' and, of a
//!   whole-picture flash, how much brighter or darker B is than A and A';
//! - the thumbnails, side by side and twice their size, as
//!   `flash-f<F>-t<S>.png` in `VICTORY_FLASH_TRIGGER_FOLDER`, else in
//!   `<VICTORY_RECORD>/flash-trigger` (at most 200 of them);
//! - of a whole-picture flash, or one of `VICTORY_FLASH_TRIGGER_TILES`
//!   (default 3) tiles or more (one or two tiles alone are mostly the HUD:
//!   logged and saved, nothing more), if the frame recorder is on
//!   (`VICTORY_RECORD=<folder>`) and waiting,
//!   it is asked for a capture as the `go` file asks for one: it arms at its
//!   next present and captures the first frame after two or more presents
//!   whose lists were all recorded, so the state that made the flash, which
//!   usually lasts some frames, is in it. Its capture folder gets
//!   `flash-trigger.txt` (the frames and times) and `flash-trigger.png`. At
//!   most `VICTORY_FLASH_TRIGGER_MOST` (default 5) captures are asked for; a
//!   request after a capture is done begins another one in the next
//!   `capture-<n>`, up to the recorder's `VICTORY_RECORD_MOST` (default 5)
//!   a process; one asked while it is capturing is not made;
//! - of such a flash too, with `VICTORY_PIX_CAPTURE=1` (`crate::pix`: PIX's
//!   GPU capturer loaded at the start), PIX is asked to capture the next
//!   frame into `<VICTORY_PIX_CAPTURE_DIR, else D:\victory-data\pix>\
//!   flash-<S>-f<F>.wpix`: at most `VICTORY_PIX_CAPTURE_MOST` (default 3) a
//!   run and never two within 10 s (each is about 2.4 GB, and the game stands
//!   still for seconds while it is written).
//!
//! Every 5 s, with the frame-rate line, a line counts the flashes since the
//! one before.
//!
//! Use: run the launcher with `VICTORY_FLASH_TRIGGER=1
//! VICTORY_RECORD=<folder>` (diag exe); play; flashes are logged and
//! recorded by themselves; flash.py on a recording of the same session gives
//! the second opinion.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

/// The thumbnail, in pixels.
const WIDE: usize = 192;
const HIGH: usize = 108;
/// Pixels averaged along a row for one of the thumbnail's.
const SAMPLES: usize = 8;
/// The tile grid.
const ACROSS: usize = 4;
const DOWN: usize = 4;
const TILES: usize = ACROSS * DOWN;
/// Read-backs on their way, at the most: frames past them are not read.
const WAITING_MOST: usize = 8;
/// Thumbnail sets saved, at the most.
const SAVED_MOST: u32 = 200;
/// How much larger the saved thumbnails are.
const ZOOM: usize = 2;

/// Whether `VICTORY_FLASH_TRIGGER=1`.
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("VICTORY_FLASH_TRIGGER").is_some_and(|v| v == "1");
        if on {
            tracing::info!(
                whole = threshold(),
                tile = 2.0 * threshold(),
                most = most(),
                tiles = tiles_asked(),
                "flash trigger (VICTORY_FLASH_TRIGGER): every presented frame is compared with its neighbours (a {WIDE}x{HIGH} \
                 thumbnail); one-frame flashes are logged and, with VICTORY_RECORD, recorded (whole-picture ones and those of \
                 `tiles` tiles or more)"
            );
        }
        on
    })
}

/// `VICTORY_FLASH_TRIGGER_D`: the whole picture's threshold (0-255).
fn threshold() -> f32 {
    static D: OnceLock<f32> = OnceLock::new();
    *D.get_or_init(|| {
        std::env::var("VICTORY_FLASH_TRIGGER_D")
            .ok()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|d| d.is_finite() && *d > 0.0)
            .unwrap_or(12.0)
    })
}

/// `VICTORY_FLASH_TRIGGER_AA`: how close the frame after a flash must come
/// back to the one before: d(A,A') times this stays under the flash's own
/// difference (default 3, as before; at least 1).
fn back_within() -> f32 {
    static K: OnceLock<f32> = OnceLock::new();
    *K.get_or_init(|| {
        std::env::var("VICTORY_FLASH_TRIGGER_AA")
            .ok()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .filter(|k| k.is_finite() && *k >= 1.0)
            .unwrap_or(3.0)
    })
}

/// `VICTORY_FLASH_TRIGGER_MOST`: captures asked for, at the most.
fn most() -> u32 {
    static MOST: OnceLock<u32> = OnceLock::new();
    *MOST.get_or_init(|| {
        std::env::var("VICTORY_FLASH_TRIGGER_MOST")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(5)
    })
}

/// `VICTORY_FLASH_TRIGGER_TILES`: tiles a flash that is not of the whole
/// picture has, at the least, for a capture to be asked for.
fn tiles_asked() -> usize {
    static TILES_ASKED: OnceLock<usize> = OnceLock::new();
    *TILES_ASKED.get_or_init(|| {
        std::env::var("VICTORY_FLASH_TRIGGER_TILES")
            .ok()
            .and_then(|v| v.trim().parse::<usize>().ok())
            .unwrap_or(3)
            .max(1)
    })
}

/// The mean of a thumbnail's luminance (0-255).
fn mean(luma: &[u8]) -> f32 {
    luma.iter().map(|&v| u32::from(v)).sum::<u32>() as f32 / luma.len().max(1) as f32
}

/// Where thumbnails go, if anywhere.
fn folder() -> Option<&'static PathBuf> {
    static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOLDER
        .get_or_init(|| {
            let folder = match std::env::var_os("VICTORY_FLASH_TRIGGER_FOLDER").filter(|v| !v.is_empty()) {
                Some(f) => PathBuf::from(f),
                None => PathBuf::from(std::env::var_os("VICTORY_RECORD").filter(|v| !v.is_empty())?).join("flash-trigger"),
            };
            std::fs::create_dir_all(&folder).ok()?;
            Some(folder)
        })
        .as_ref()
}

/// Seconds since the process began (the hitch lines' clock).
fn since_boot() -> f64 {
    static BOOT: OnceLock<std::time::Instant> = OnceLock::new();
    BOOT.get_or_init(crate::frame::hitch::boot).elapsed().as_secs_f64()
}

/// How a presented texture's pixels are laid out.
#[derive(Clone, Copy)]
enum Kind {
    Rgba8,
    Bgra8,
    Rgb10a2,
}

fn kind(format: DXGI_FORMAT) -> Option<Kind> {
    match format.0 {
        27..=29 => Some(Kind::Rgba8),
        87 | 88 | 90..=93 => Some(Kind::Bgra8),
        23 | 24 => Some(Kind::Rgb10a2),
        _ => None,
    }
}

/// A frame's rows on their way back.
pub(crate) struct Taken {
    buffer: ID3D12Resource,
    /// The buffer's bytes.
    size: u64,
    /// The texture's width in pixels.
    width: usize,
    /// Bytes from one row to the next in the buffer.
    stride: usize,
    kind: Kind,
}

struct Pending {
    taken: Taken,
    /// The submission that copies it (0: it has run).
    flown: u64,
    frame: u64,
    token: u64,
    at: f64,
}

/// A frame made small.
struct Thumb {
    frame: u64,
    token: u64,
    at: f64,
    rgb: Vec<[u8; 3]>,
    luma: Vec<u8>,
}

#[derive(Default)]
struct State {
    pending: VecDeque<Pending>,
    /// Read-back buffers not in use, with their sizes.
    free: Vec<(ID3D12Resource, u64)>,
    /// The last frames, oldest first, consecutive.
    last: VecDeque<Thumb>,
    /// The B frame of the last flash found (one flash is not found twice).
    flashed: Option<u64>,
    /// When the last flash was logged.
    logged_at: Option<f64>,
    /// Since the 5-s line before: flashes, of them logged, frames compared,
    /// frames not read.
    flashes: u64,
    logged: u64,
    compared: u64,
    skipped: u64,
    /// Since the start.
    total: u64,
    asked: u32,
    saved: u32,
    told_format: bool,
    /// PIX captures asked for, and when the last one was.
    pix_asked: u32,
    pix_at: Option<f64>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn state() -> MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// A read-back buffer of `size` bytes.
fn buffer(device: &ID3D12Device, size: u64) -> Option<ID3D12Resource> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: size,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    };
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
    let mut buffer: Option<ID3D12Resource> = None;
    // SAFETY: plain creation.
    unsafe {
        device
            .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut buffer)
            .ok()?;
    }
    buffer
}

/// Records copies of [`HIGH`] rows of `texture` (in the copy-source state)
/// into a read-back buffer, to be handed to [`sent`] with the submission
/// that runs `list`.
pub(crate) fn take(device: &ID3D12Device, list: &ID3D12GraphicsCommandList, texture: &ID3D12Resource) -> Option<Taken> {
    if !on() {
        return None;
    }
    // Not the title's: the frame recorder leaves it out.
    let _ours = crate::replay::record::unrecorded();
    let mut guard = state();
    let s = guard.get_or_insert_with(State::default);
    if s.pending.len() >= WAITING_MOST {
        s.skipped += 1;
        return None;
    }
    // SAFETY: a live resource.
    let d = unsafe { texture.GetDesc() };
    let Some(kind) = kind(d.Format) else {
        s.skipped += 1;
        if !std::mem::replace(&mut s.told_format, true) {
            tracing::warn!(format = d.Format.0, "flash trigger (VICTORY_FLASH_TRIGGER): presented frames of this format are not read");
        }
        return None;
    };
    let (width, height) = (d.Width as usize, d.Height as usize);
    if width < WIDE || height < HIGH {
        s.skipped += 1;
        return None;
    }
    let pitch = (width * 4).next_multiple_of(256);
    let stride = pitch.next_multiple_of(512);
    let size = (stride * HIGH) as u64;
    // A free buffer large enough (smaller ones go: the size changed).
    let mut found = None;
    while let Some((b, n)) = s.free.pop() {
        if n >= size {
            found = Some((b, n));
            break;
        }
    }
    let (buffer, size) = match found {
        Some(f) => f,
        None => (buffer(device, size)?, size),
    };
    for i in 0..HIGH {
        let y = ((2 * i + 1) * height / (2 * HIGH)) as u32;
        let to = D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: a borrowed pointer the location never releases.
            pResource: unsafe { std::mem::transmute_copy(&buffer) },
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: (stride * i) as u64,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                        Format: d.Format,
                        Width: d.Width as u32,
                        Height: 1,
                        Depth: 1,
                        RowPitch: pitch as u32,
                    },
                },
            },
        };
        let from = D3D12_TEXTURE_COPY_LOCATION {
            // SAFETY: as above.
            pResource: unsafe { std::mem::transmute_copy(texture) },
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
        };
        let row = D3D12_BOX { left: 0, top: y, front: 0, right: d.Width as u32, bottom: y + 1, back: 1 };
        // SAFETY: an open list, live resources, a box inside the texture.
        unsafe { list.CopyTextureRegion(&to, 0, 0, 0, &from, Some(&row)) };
    }
    Some(Taken { buffer, size, width, stride, kind })
}

/// The list with `taken` went to the card as submission `flown` (0: it has
/// run); `frame`: the presented frame it shows. Frames whose copies have run
/// are compared now.
pub(crate) fn sent(taken: Taken, flown: u64, frame: u64) {
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    s.pending.push_back(Pending { taken, flown, frame, token: crate::frame::current(), at: since_boot() });
    let finished = crate::host::submissions().1;
    while s.pending.front().is_some_and(|p| p.flown <= finished) {
        let Some(p) = s.pending.pop_front() else { break };
        let rgb = read(&p.taken);
        s.free.push((p.taken.buffer, p.taken.size));
        let Some(rgb) = rgb else {
            s.last.clear();
            continue;
        };
        let luma = rgb.iter().map(|c| ((54 * u32::from(c[0]) + 183 * u32::from(c[1]) + 19 * u32::from(c[2])) >> 8) as u8).collect();
        s.add(Thumb { frame: p.frame, token: p.token, at: p.at, rgb, luma }, frame);
    }
}

/// The thumbnail of a frame whose copies have run.
fn read(t: &Taken) -> Option<Vec<[u8; 3]>> {
    let mut data = std::ptr::null_mut();
    // SAFETY: the copies have run; the mapping spans the buffer.
    unsafe {
        t.buffer.Map(0, None, Some(&mut data)).ok()?;
        let bytes = std::slice::from_raw_parts(data.cast::<u8>(), t.size as usize);
        let out = thumb(bytes, t.width, t.stride, t.kind);
        t.buffer.Unmap(0, None);
        Some(out)
    }
}

/// [`HIGH`] rows of `width` pixels, `stride` bytes apart, made [`WIDE`]
/// wide.
fn thumb(bytes: &[u8], width: usize, stride: usize, kind: Kind) -> Vec<[u8; 3]> {
    let mut out = Vec::with_capacity(WIDE * HIGH);
    for y in 0..HIGH {
        let row = &bytes[y * stride..][..width * 4];
        for x in 0..WIDE {
            let mut sum = [0u32; 3];
            for k in 0..SAMPLES {
                let px = ((x * SAMPLES + k) * 2 + 1) * width / (WIDE * SAMPLES * 2);
                let c = pixel(&row[px * 4..px * 4 + 4], kind);
                for (s, v) in sum.iter_mut().zip(c) {
                    *s += v;
                }
            }
            out.push(sum.map(|s| (s / SAMPLES as u32) as u8));
        }
    }
    out
}

fn pixel(p: &[u8], kind: Kind) -> [u32; 3] {
    match kind {
        Kind::Rgba8 => [p[0], p[1], p[2]].map(u32::from),
        Kind::Bgra8 => [p[2], p[1], p[0]].map(u32::from),
        Kind::Rgb10a2 => {
            let v = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
            [(v >> 2) & 0xff, (v >> 12) & 0xff, (v >> 22) & 0xff]
        }
    }
}

/// The mean absolute difference of two thumbnails' luminance, over the
/// whole picture and per tile (row-major, from the top left).
fn differ(a: &[u8], b: &[u8]) -> (f32, [f32; TILES]) {
    let mut tiles = [0u32; TILES];
    for (i, (p, q)) in a.iter().zip(b).enumerate() {
        let (x, y) = (i % WIDE, i / WIDE);
        tiles[y * DOWN / HIGH * ACROSS + x * ACROSS / WIDE] += u32::from(p.abs_diff(*q));
    }
    let per = (WIDE * HIGH / TILES) as f32;
    let tiles = tiles.map(|t| t as f32 / per);
    (tiles.iter().sum::<f32>() / TILES as f32, tiles)
}

/// What made a flash.
struct Flash {
    whole: bool,
    ab: f32,
    ba: f32,
    aa: f32,
    /// Tiles (x, y) that flashed, with the smaller of their two differences.
    tiles: Vec<(usize, usize, f32)>,
}

/// Whether `b` (and what follows it up to `a2`) is a flash between `a` and
/// `a2`, by flash.py's rule.
fn judge(a: &[u8], b: &[u8], a2: &[u8], d: f32) -> Option<Flash> {
    let ((ab, tab), (ba, tba), (aa, taa)) = (differ(a, b), differ(b, a2), differ(a, a2));
    let k = back_within();
    let whole = ab > d && ba > d && aa * k < ab.min(ba);
    let tile = 2.0 * d;
    let tiles: Vec<(usize, usize, f32)> = (0..TILES)
        .filter(|&t| tab[t] > tile && tba[t] > tile && taa[t] * k < tile)
        .map(|t| (t % ACROSS, t / ACROSS, tab[t].min(tba[t])))
        .collect();
    (whole || !tiles.is_empty()).then_some(Flash { whole, ab, ba, aa, tiles })
}

impl State {
    /// A frame's thumbnail; `now`: the frame being presented.
    fn add(&mut self, t: Thumb, now: u64) {
        if self.last.back().is_some_and(|p| p.frame + 1 != t.frame) {
            self.last.clear();
        }
        self.last.push_back(t);
        if self.last.len() > 4 {
            self.last.pop_front();
        }
        self.compared += 1;
        let d = threshold();
        let n = self.last.len();
        // A-B-A, then A-B-B-A.
        let mut found = None;
        if n >= 3 {
            let (a, b, a2) = (&self.last[n - 3], &self.last[n - 2], &self.last[n - 1]);
            if self.flashed != Some(b.frame) {
                found = judge(&a.luma, &b.luma, &a2.luma, d).map(|f| (f, vec![n - 3, n - 2, n - 1]));
            }
        }
        if found.is_none() && n >= 4 {
            let (a, b, a2) = (&self.last[n - 4], &self.last[n - 3], &self.last[n - 1]);
            if self.flashed != Some(b.frame) {
                found = judge(&a.luma, &b.luma, &a2.luma, d).map(|f| (f, vec![n - 4, n - 3, n - 2, n - 1]));
            }
        }
        if let Some((flash, shown)) = found {
            self.report(&flash, &shown, now);
        }
    }

    /// A flash: `shown` are the frames of it in [`State::last`], A first.
    fn report(&mut self, flash: &Flash, shown: &[usize], now: u64) {
        let b = &self.last[shown[1]];
        let (frame, token, at) = (b.frame, b.token, b.at);
        self.flashed = Some(frame);
        self.flashes += 1;
        self.total += 1;
        let t = since_boot();
        if self.logged_at.is_some_and(|l| t - l < 1.0) {
            return;
        }
        self.logged_at = Some(t);
        self.logged += 1;
        let long = if shown.len() == 3 { "one-frame" } else { "two-frame" };
        let tiles: Vec<String> = flash.tiles.iter().map(|(x, y, d)| format!("({x},{y}) {d:.0}")).collect();
        let picture = self.picture(shown);
        let (la, lb, la2) = (
            mean(&self.last[shown[0]].luma),
            mean(&self.last[shown[1]].luma),
            mean(&self.last[shown[shown.len() - 1]].luma),
        );
        let change = lb - (la + la2) / 2.0;
        let luminance = format!(
            "mean luminance A {la:.1} B {lb:.1} A' {la2:.1}{}",
            if !flash.whole {
                String::new()
            } else if change >= 0.0 {
                format!(" (B brighter by {change:.1})")
            } else {
                format!(" (B darker by {:.1})", -change)
            }
        );
        // Of the whole picture, or of enough tiles to be more than the HUD.
        let large = flash.whole || flash.tiles.len() >= tiles_asked();
        // Asked for a capture?
        let recorded = if !large {
            format!(
                "not recorded: {} tile(s) alone (a capture is asked for at a whole-picture flash or one of {} tiles or more, \
                 VICTORY_FLASH_TRIGGER_TILES)",
                flash.tiles.len(),
                tiles_asked()
            )
        } else if !crate::replay::record::on() {
            "the frame recorder is off (VICTORY_RECORD unset)".to_owned()
        } else if self.asked >= most() {
            format!("not recorded: {} captures asked already (VICTORY_FLASH_TRIGGER_MOST)", self.asked)
        } else if let Some(capture) = crate::replay::record::go() {
            self.asked += 1;
            let note = format!(
                "flash trigger (VICTORY_FLASH_TRIGGER): a {long} flash at presented frame {frame} (the hitch lines' frame {token}), \
                 t={at:.2} s since the process began (the hitch lines' clock)\n\
                 found at presented frame {now}, t={t:.2} s; the frame recorder was asked for a capture then: it arms at its next \
                 present and captures the first frame after two or more presents whose lists were all recorded (its log line \
                 'frame recorder: the next frame is captured' has the recorder's own present count)\n\
                 whole picture (luminance 0-255, mean absolute difference): d(A,B)={:.1} d(B,A')={:.1} d(A,A')={:.1}{}\n\
                 {luminance}\n\
                 tiles of a 4x4 grid (x,y from the top left, the smaller difference): [{}]\n\
                 flash-trigger.png: {} ({WIDE}x{HIGH} thumbnails shown {ZOOM}x)\n",
                flash.ab,
                flash.ba,
                flash.aa,
                if flash.whole { " (whole-picture flash)" } else { "" },
                tiles.join(", "),
                if shown.len() == 3 { "A | B | A'" } else { "A | B | B | A'" },
            );
            let png = picture.clone();
            let folder = capture.clone();
            std::thread::spawn(move || {
                let _ = std::fs::write(folder.join("flash-trigger.txt"), note);
                let _ = std::fs::write(folder.join("flash-trigger.png"), crate::capture::png(png.0, png.1, &png.2));
            });
            format!("the frame recorder captures the next whole frame into {}", capture.display())
        } else {
            "not recorded: the frame recorder was not waiting (capturing now, or VICTORY_RECORD_MOST captures made)".to_owned()
        };
        // PIX's own capture of the next frame (`VICTORY_PIX_CAPTURE=1`).
        let pix = if !large || !crate::pix::on() {
            String::new()
        } else if !crate::pix::ready() {
            "; PIX: not asked, the capturer is not loaded (the log's start says why)".to_owned()
        } else if self.pix_asked >= crate::pix::most() {
            format!("; PIX: not asked, {} captures asked already (VICTORY_PIX_CAPTURE_MOST)", self.pix_asked)
        } else if self.pix_at.is_some_and(|p| t - p < 10.0) {
            "; PIX: not asked, one was asked less than 10 s ago".to_owned()
        } else {
            let path = crate::pix::folder().join(format!("flash-{at:.2}-f{frame}.wpix"));
            if crate::pix::capture_next_frames(&path, 1) {
                self.pix_asked += 1;
                self.pix_at = Some(t);
                format!(
                    "; PIX: the next frame is captured into {} (about 2.4 GB; the game stands still for seconds)",
                    path.display()
                )
            } else {
                format!("; PIX: the capture into {} was not taken (the line before says why)", path.display())
            }
        };
        if self.saved < SAVED_MOST
            && let Some(folder) = folder()
        {
            self.saved += 1;
            let file = folder.join(format!("flash-f{frame}-t{at:.2}.png"));
            std::thread::spawn(move || {
                let _ = std::fs::write(file, crate::capture::png(picture.0, picture.1, &picture.2));
            });
        }
        tracing::warn!(
            "flash trigger (VICTORY_FLASH_TRIGGER): a {long} flash at frame {frame}, t={at:.2} s: whole-picture d(A,B)={:.1} \
             d(B,A')={:.1} d(A,A')={:.1}{}, {luminance}, tiles [{}] (4x4, x,y from the top left; over {:.0} with A and A' \
             within {:.0}); presented frame {frame} = the hitch lines' frame {token}; found at presented frame {now}; \
             {recorded}{pix}",
            flash.ab,
            flash.ba,
            flash.aa,
            if flash.whole { " (whole picture)" } else { "" },
            tiles.join(", "),
            2.0 * threshold(),
            2.0 * threshold() / back_within(),
        );
        #[cfg(feature = "diagnostics")]
        crate::descriptor::host::flash_slots_dump(token, frame);
    }

    /// The frames `shown` side by side, [`ZOOM`] times their size, as RGB:
    /// width, height, pixels.
    fn picture(&self, shown: &[usize]) -> (u32, u32, Vec<u8>) {
        const GAP: usize = 4;
        let (w, h) = (WIDE * ZOOM, HIGH * ZOOM);
        let total = shown.len() * w + (shown.len() - 1) * GAP;
        let mut out = vec![40u8; total * h * 3];
        for (n, &i) in shown.iter().enumerate() {
            let rgb = &self.last[i].rgb;
            let left = n * (w + GAP);
            for y in 0..h {
                for x in 0..w {
                    let c = rgb[(y / ZOOM) * WIDE + x / ZOOM];
                    let at = (y * total + left + x) * 3;
                    out[at..at + 3].copy_from_slice(&c);
                }
            }
        }
        (total as u32, h as u32, out)
    }
}

/// The 5-s line (`crate::host`'s frame-rate lines).
pub(crate) fn line() {
    if !on() {
        return;
    }
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    let [flashes, logged, compared, skipped] = [
        std::mem::take(&mut s.flashes),
        std::mem::take(&mut s.logged),
        std::mem::take(&mut s.compared),
        std::mem::take(&mut s.skipped),
    ];
    tracing::info!(
        "flash trigger (VICTORY_FLASH_TRIGGER), since the line before: {flashes} flashes ({logged} logged, the others within a \
         second of one), {compared} frames compared, {skipped} not read (read-backs waiting, or a format not read); since the \
         start: {} flashes, {} captures asked (at most {}), {} pictures saved",
        s.total,
        s.asked,
        most(),
        s.saved
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(v: u8) -> Vec<u8> {
        vec![v; WIDE * HIGH]
    }

    #[test]
    fn a_frame_otherwise_between_two_alike_is_a_flash() {
        let (a, b) = (plain(100), plain(160));
        let f = judge(&a, &b, &a, 12.0).expect("a whole-picture flash");
        assert!(f.whole && f.tiles.len() == TILES);
        // A lasting change is none.
        assert!(judge(&a, &b, &b, 12.0).is_none());
        assert!(judge(&a, &a, &a, 12.0).is_none());
        // One tile alone.
        let mut c = a.clone();
        for y in 0..HIGH / DOWN {
            for x in 0..WIDE / ACROSS {
                c[y * WIDE + x] = 0;
            }
        }
        let f = judge(&a, &c, &a, 12.0).expect("a tile flash");
        assert!(!f.whole);
        assert_eq!(f.tiles.len(), 1);
        assert_eq!((f.tiles[0].0, f.tiles[0].1), (0, 0));
    }

    #[test]
    fn rows_are_made_small() {
        let width = 1280;
        let stride = (width * 4usize).next_multiple_of(256).next_multiple_of(512);
        let bytes: Vec<u8> = (0..stride * HIGH).map(|i| [1u8, 2, 3, 255][i % 4]).collect();
        let out = thumb(&bytes, width, stride, Kind::Bgra8);
        assert_eq!((out.len(), out[0]), (WIDE * HIGH, [3, 2, 1]));
    }
}
