//! A line of the user's own on the picture (`VICTORY_OVERLAY_TEXT=<text>`,
//! the machine's parts in shared screenshots and videos; unset, nothing is
//! made and a frame does nothing more): white capitals on a black box near
//! the upper left corner of what is shown, in the panel's letters (kept here:
//! the panel, `VICTORY_PANEL`, is in diagnostics builds only). A dot is
//! three pixels each way on a 1080-line picture. Painted once for a
//! picture's size and format into a buffer in the card's memory; a frame
//! only copies the box onto the swap chain's buffer, under the panel and
//! behind the title's picture: saved frames and the frame recorder see the
//! title's own.
//!
//! `VICTORY_OVERLAY_STATS=1` (release builds too; off by default, and then
//! all of the above is as it was): the line goes live, for videos: the
//! user's text (unset: the machine's, made once from the processor's name
//! in the registry, the card's description and memory, and the PC's
//! memory), then the frames a second and a frame's time over the last half
//! second, this process's private bytes and the PC's memory in use, the
//! card's own memory in use of the system's budget for us, the PC's
//! processors busy (`GetSystemTimes`), and our own estimate of the card
//! busy by the card's clock of the frame-rate line ("GPU ~N%": not the
//! driver's count). Made again twice a second; a frame draws it with one
//! small draw. A character without a letter is a space. Without
//! `VICTORY_OVERLAY_BOX=1` there is no black box: white letters with a dark
//! rim of a dot over the picture, blended (premultiplied alpha) onto the
//! swap chain's buffer from a buffer of dots in the card's memory; with it
//! the box as above, drawn the same way. The dot is smaller where the line
//! would not fit the picture's width otherwise.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{PCSTR, s};

use super::{Host, HostList, transition};

/// A character's dots, and with the space beside and below it.
pub(super) const GLYPH: (u32, u32) = (5, 7);
pub(super) const CELL: (u32, u32) = (6, 9);
/// The black around the line, and the box's distance from the picture's
/// upper left corner, in dots.
const RIM: u32 = 2;
const AT: u32 = 3;
/// Characters kept at most: a longer line would not fit a picture.
const LONGEST: usize = 160;

/// Seven rows of five dots, the leftmost the highest bit.
#[rustfmt::skip]
pub(super) const fn glyph(c: u8) -> [u8; 7] {
    match c {
        b'0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        b'1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        b'3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        b'4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        b'5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        b'6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        b'7' => [0b11111, 0b00001, 0b00010, 0b00010, 0b00100, 0b00100, 0b00100],
        b'8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        b'9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        b'A' => [0b00100, 0b01010, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001],
        b'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        b'C' => [0b01111, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b01111],
        b'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        b'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        b'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        b'G' => [0b01111, 0b10000, 0b10000, 0b10011, 0b10001, 0b10001, 0b01111],
        b'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        b'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        b'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100],
        b'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        b'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        b'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        b'N' => [0b10001, 0b11001, 0b11001, 0b10101, 0b10011, 0b10011, 0b10001],
        b'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        b'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        b'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        b'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        b'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        b'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        b'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        b'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        b'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        b'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        b'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        b'.' => [0, 0, 0, 0, 0, 0b01100, 0b01100],
        b'/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        b'-' => [0, 0, 0, 0b11111, 0, 0, 0],
        b'|' => [0b00100; 7],
        b':' => [0, 0b01100, 0b01100, 0, 0b01100, 0b01100, 0],
        b',' => [0, 0, 0, 0, 0b01100, 0b00100, 0b01000],
        b'+' => [0, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0],
        b'(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        b')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        b'%' => [0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011],
        b'~' => [0, 0, 0b01000, 0b10101, 0b00010, 0, 0],
        b' ' => [0; 7],
        _ => [0b11111, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11111],
    }
}

/// The bytes of a black and a white pixel of a swap chain's format.
pub(super) fn colours(format: DXGI_FORMAT) -> Option<[&'static [u8]; 2]> {
    Some(match format {
        DXGI_FORMAT_R8G8B8A8_UNORM | DXGI_FORMAT_B8G8R8A8_UNORM => [&[0, 0, 0, 0xFF], &[0xFF; 4]],
        DXGI_FORMAT_R10G10B10A2_UNORM => [&[0, 0, 0, 0xC0], &[0xFF; 4]],
        // Halves of 0 and 1.
        DXGI_FORMAT_R16G16B16A16_FLOAT => [
            &[0, 0, 0, 0, 0, 0, 0, 0x3C],
            &[0, 0x3C, 0, 0x3C, 0, 0x3C, 0, 0x3C],
        ],
        _ => return None,
    })
}

/// The box of a line of that many characters in dots: the last one's space
/// beside it left out.
const fn size(characters: u32) -> (u32, u32) {
    (characters * CELL.0 - (CELL.0 - GLYPH.0) + 2 * RIM, GLYPH.1 + 2 * RIM)
}

/// Pixels to a dot for a picture that high.
fn scale(height: u32) -> u32 {
    (height / 360).max(1)
}

/// Whether a dot of the box of `text` is white.
fn lit(text: &[u8], x: u32, y: u32) -> bool {
    let (Some(x), Some(y)) = (x.checked_sub(RIM), y.checked_sub(RIM)) else {
        return false;
    };
    if x % CELL.0 >= GLYPH.0 || y >= GLYPH.1 {
        return false;
    }
    let Some(&c) = text.get((x / CELL.0) as usize) else {
        return false;
    };
    (glyph(c.to_ascii_uppercase())[y as usize] >> (GLYPH.0 - 1 - x % CELL.0)) & 1 != 0
}

/// The box as rows of `pitch` bytes, a dot being `scale` pixels each way.
fn painted(text: &[u8], scale: u32, colours: [&[u8]; 2], pitch: usize) -> Vec<u8> {
    let (width, height) = size(text.len() as u32);
    let bytes = colours[0].len();
    let mut out = vec![0; pitch * (height * scale) as usize];
    for y in 0..height {
        let top = pitch * (y * scale) as usize;
        for x in 0..width {
            let colour = colours[usize::from(lit(text, x, y))];
            for i in 0..scale {
                let at = top + (x * scale + i) as usize * bytes;
                out[at..at + bytes].copy_from_slice(colour);
            }
        }
        for i in 1..scale as usize {
            out.copy_within(top..top + pitch, top + i * pitch);
        }
    }
    out
}

/// The box painted for a picture of that format and scale: in an upload
/// buffer, and from there (on its first frame) in the card's memory.
struct Painted {
    format: DXGI_FORMAT,
    scale: u32,
    pitch: u32,
    upload: ID3D12Resource,
    card: ID3D12Resource,
    /// It is not in the card's buffer yet.
    fresh: bool,
}

impl Painted {
    fn new(host: &Host, text: &[u8], format: DXGI_FORMAT, scale: u32) -> Option<Painted> {
        let colours = colours(format)?;
        let width = size(text.len() as u32).0 * scale;
        let pitch = (width * colours[0].len() as u32).next_multiple_of(256);
        let picture = painted(text, scale, colours, pitch as usize);
        let bytes = picture.len() as u64;
        let (upload, mapped) = host.upload_buffer(bytes)?;
        // SAFETY: a mapped upload buffer of the picture's size, not read by the card yet.
        unsafe { std::ptr::copy_nonoverlapping(picture.as_ptr(), mapped, picture.len()) };
        let heap = D3D12_HEAP_PROPERTIES {
            Type: D3D12_HEAP_TYPE_DEFAULT,
            ..Default::default()
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: bytes,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let mut card: Option<ID3D12Resource> = None;
        // SAFETY: plain creation of a buffer.
        unsafe {
            host.device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut card)
                .ok()?;
        }
        Some(Painted { format, scale, pitch, upload, card: card?, fresh: true })
    }
}

/// The line of a presenter.
pub(super) struct Overlay {
    /// The line; with `VICTORY_OVERLAY_STATS` the hardware text before the
    /// numbers, in the line's letters ([`shown`]).
    text: Vec<u8>,
    painted: Option<Painted>,
    failed: bool,
    /// `VICTORY_OVERLAY_STATS=1`: the live line, drawn instead of `painted`.
    live: Option<Live>,
}

impl Overlay {
    /// The line asked for, if one was (read once, with the presenter).
    pub(super) fn new(host: &Host) -> Option<Overlay> {
        let text = std::env::var_os("VICTORY_OVERLAY_TEXT").filter(|t| !t.is_empty());
        if crate::switch::on("VICTORY_OVERLAY_STATS") {
            // `VICTORY_OVERLAY_HW=0`: no hardware text at all, the numbers
            // alone (the user's ask, 2026-11-29); unset, as before: the text
            // given, or the machine's own description.
            let hardware = std::env::var_os("VICTORY_OVERLAY_HW").is_none_or(|v| v != "0");
            let made = text.is_none() && hardware;
            let text = match &text {
                _ if !hardware => Vec::new(),
                Some(text) => shown(&text.to_string_lossy(), LONGEST - NUMBERS),
                None => shown(&machine(host), LONGEST - NUMBERS),
            };
            let boxed = crate::switch::on("VICTORY_OVERLAY_BOX");
            tracing::info!(
                text = %String::from_utf8_lossy(&text),
                made_from_the_machine = made,
                boxed,
                "VICTORY_OVERLAY_STATS: the overlay line shows live numbers after this text, made again twice a second"
            );
            return Some(Overlay {
                live: Some(Live::new(&text, boxed)),
                text,
                painted: None,
                failed: false,
            });
        }
        let text = text?;
        let text = text.to_string_lossy();
        Some(Overlay {
            text: text.chars().take(LONGEST).map(|c| u8::try_from(c).unwrap_or(b'#')).collect(),
            painted: None,
            failed: false,
            live: None,
        })
    }

    /// A frame was presented; `line`: the frame-rate line (and the card's
    /// clock with it) goes back to 0 right behind this call. Nothing without
    /// `VICTORY_OVERLAY_STATS`.
    pub(super) fn frame(&mut self, host: &Host, line: bool) {
        if let Some(live) = &mut self.live {
            live.frame(host, &self.text, line);
        }
    }

    /// Records the copy of the box onto `back`, a buffer of the swap chain of
    /// that size and format in the state to be copied into.
    pub(super) fn draw(
        &mut self,
        host: &Host,
        list: &HostList,
        back: &ID3D12Resource,
        (width, height): (u32, u32),
        format: DXGI_FORMAT,
    ) {
        if let Some(live) = &mut self.live {
            live.draw(host, list, back, (width, height), format);
            return;
        }
        let scale = scale(height);
        let at = AT * scale;
        if self.failed || at >= width || at >= height {
            return;
        }
        // Not the title's: the frame recorder leaves it out.
        #[cfg(feature = "diagnostics")]
        let _ours = crate::replay::record::unrecorded();
        if self.painted.as_ref().is_none_or(|p| (p.format, p.scale) != (format, scale)) {
            // (What the card may still read stays: a picture's size changes once or twice in a run.)
            std::mem::forget(self.painted.take());
            self.painted = Painted::new(host, &self.text, format, scale);
            self.failed = self.painted.is_none();
            if self.failed {
                tracing::warn!(format = format.0, "VICTORY_OVERLAY_TEXT: no buffers for the line; not drawn");
            }
        }
        let (w, h) = size(self.text.len() as u32);
        let Some(painted) = &mut self.painted else { return };
        // Cut at the picture's edges.
        let (right, bottom) = ((w * scale).min(width - at), (h * scale).min(height - at));
        let list = &list.list;
        // SAFETY: an open list and live resources; the box lies within both.
        unsafe {
            if std::mem::take(&mut painted.fresh) {
                list.CopyResource(&painted.card, &painted.upload);
                list.ResourceBarrier(&[transition(
                    &painted.card,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                )]);
            }
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&painted.card),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                            Format: format,
                            Width: right,
                            Height: bottom,
                            Depth: 1,
                            RowPitch: painted.pitch,
                        },
                    },
                },
            };
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(back),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            let part = D3D12_BOX {
                left: 0,
                top: 0,
                front: 0,
                right,
                bottom,
                back: 1,
            };
            list.CopyTextureRegion(&to, at, at, 0, &from, Some(&part));
        }
    }
}

// `VICTORY_OVERLAY_STATS=1`: the live line.

/// How often the numbers change.
const EVERY: Duration = Duration::from_millis(500);
/// Characters kept for the numbers after the hardware text.
const NUMBERS: usize = 80;
/// The buffer of dots: room for the longest line.
const DOTS: (u32, u32) = size(LONGEST as u32);
/// The dots are put into one of these in turn: the card reads the others,
/// at most half a second old (as the panel's).
const UPLOADS: usize = 4;

/// Whether `c` has a picture of its own.
fn has_glyph(c: u8) -> bool {
    c == b' ' || glyph(c) != glyph(0)
}

/// `text` in the line's letters: small letters as capitals, a character
/// without a picture as a space, runs of spaces as one, trimmed, at most
/// `most` characters.
fn shown(text: &str, most: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    for c in text.trim().chars() {
        let c = u8::try_from(c.to_ascii_uppercase()).ok().filter(|&c| has_glyph(c)).unwrap_or(b' ');
        if c == b' ' && out.last().is_none_or(|&last| last == b' ') {
            continue;
        }
        out.push(c);
    }
    out.truncate(most);
    while out.last() == Some(&b' ') {
        out.pop();
    }
    out
}

/// The hardware text made from the machine: the processor's name, the
/// card's description and memory, the PC's memory.
fn machine(host: &Host) -> String {
    let gb = |bytes: u64| (bytes as f64 / (1u64 << 30) as f64).round();
    let mut parts = Vec::new();
    if let Some(name) = processor_name() {
        parts.push(name);
    }
    // SAFETY: a plain query that fills a structure.
    if let Some(d) = host.adapter.as_ref().and_then(|a| unsafe { a.GetDesc1() }.ok()) {
        let end = d.Description.iter().position(|&c| c == 0).unwrap_or(d.Description.len());
        let name = String::from_utf16_lossy(&d.Description[..end]);
        parts.push(format!("{} {:.0}GB", name.trim(), gb(d.DedicatedVideoMemory as u64)));
    }
    let (_, total) = system_memory();
    if total > 0 {
        parts.push(format!("{:.0}GB RAM", gb(total)));
    }
    parts.join(" | ")
}

/// The processor's name as Windows keeps it (`ProcessorNameString`).
fn processor_name() -> Option<String> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let key = wide(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0");
    let name = wide("ProcessorNameString");
    let mut value = [0u16; 256];
    let mut bytes = size_of_val(&value) as u32;
    // SAFETY: NUL-terminated UTF-16 names that outlive the call, and room
    // for `bytes` bytes.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            value.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let end = value.iter().position(|&c| c == 0).unwrap_or(value.len());
    Some(String::from_utf16_lossy(&value[..end]))
}

/// This process's memory for the RAM figure: its private bytes (committed,
/// as before), or with `VICTORY_OVERLAY_RAM=resident` its working set, the
/// bytes in the PC's memory right now (what the task manager's "Working
/// set" column shows). The two differ by what the driver commits to mirror
/// the card's heaps and by other committed memory that is not resident:
/// 21-28 GB private against 18-19 GB resident over a long session on the
/// tested PC (boots 020400 / 234523, 2026-11-29).
fn process_private() -> u64 {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    static RESIDENT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let resident = *RESIDENT.get_or_init(|| std::env::var_os("VICTORY_OVERLAY_RAM").is_some_and(|v| v == "resident"));
    let mut c = PROCESS_MEMORY_COUNTERS {
        cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    // SAFETY: our own process and a sized structure.
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
    if resident { c.WorkingSetSize as u64 } else { c.PagefileUsage as u64 }
}

/// The PC's memory: percent in use, and all of it in bytes.
fn system_memory() -> (u32, u64) {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: plain data the call fills in.
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: a sized structure.
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
        return (0, 0);
    }
    (m.dwMemoryLoad, m.ullTotalPhys)
}

/// The PC's processors' time so far, in 100 ns: idle, and all (kernel,
/// which holds the idle, and user).
fn system_times() -> Option<(u64, u64)> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetSystemTimes;
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut idle, mut kernel, mut user) = (zero, zero, zero);
    // SAFETY: room for the three answers.
    if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 {
        return None;
    }
    let ticks = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    Some((ticks(idle), ticks(kernel) + ticks(user)))
}

/// The numbers after the hardware text.
fn numbers(host: &Host, fps: f64, ms: f64, cpu: Option<f64>, gpu: f64) -> String {
    let gb = |bytes: u64| bytes as f64 / (1u64 << 30) as f64;
    let mut out = format!("{fps:.0} FPS {ms:.1} MS");
    let (load, _) = system_memory();
    out.push_str(&format!(" | RAM {:.1} GB {load}%", gb(process_private())));
    if let Some([own, _]) = host.video_memory_groups() {
        let [budget, used, ..] = own;
        let part = if budget > 0 { 100.0 * used as f64 / budget as f64 } else { 0.0 };
        out.push_str(&format!(" | VRAM {:.1}/{:.1} GB {part:.0}%", gb(used), gb(budget)));
    }
    if let Some(cpu) = cpu {
        out.push_str(&format!(" | CPU {cpu:.0}%"));
    }
    out.push_str(&format!(" | GPU ~{gpu:.0}%"));
    out
}

/// The hardware text and the numbers as one line of at most [`LONGEST`].
fn joined(text: &[u8], numbers: &str) -> Vec<u8> {
    let mut line = text.to_vec();
    if !line.is_empty() {
        line.extend_from_slice(b" | ");
    }
    line.extend_from_slice(&shown(numbers, LONGEST));
    line.truncate(LONGEST);
    line
}

/// Pixels to a dot for a picture of that size and a line of `room`
/// characters: as the static line's, smaller where it would not fit.
fn fit(width: u32, height: u32, room: usize) -> u32 {
    let wide = size(room as u32).0 + 2 * AT;
    scale(height).min(width / wide).max(1)
}

/// The dots of the box of `text` in the buffer's rows ([`DOTS`]), as
/// premultiplied RGBA: white letters; around them black (`boxed`), or
/// else a dark rim of a dot and nothing.
fn dots(text: &[u8], boxed: bool) -> Vec<u8> {
    const WHITE: [u8; 4] = [0xFF; 4];
    const BLACK: [u8; 4] = [0, 0, 0, 0xFF];
    const RIMMED: [u8; 4] = [0, 0, 0, 0xC0];
    let text = &text[..text.len().min(LONGEST)];
    let (width, height) = size(text.len() as u32);
    let mut out = vec![0; (DOTS.0 * DOTS.1 * 4) as usize];
    for y in 0..height {
        for x in 0..width {
            let colour = if lit(text, x, y) {
                WHITE
            } else if boxed {
                BLACK
            } else if (0..9).any(|i| lit(text, (x + i % 3).wrapping_sub(1), (y + i / 3).wrapping_sub(1))) {
                RIMMED
            } else {
                continue;
            };
            let at = ((y * DOTS.0 + x) * 4) as usize;
            out[at..at + 4].copy_from_slice(&colour);
        }
    }
    out
}

/// What the live line is drawn with: one triangle over the box, reading the
/// dots of a buffer in the card's memory, blended over the picture.
const SOURCE: &str = r#"
#define RS "RootConstants(num32BitConstants=4, b0), DescriptorTable(SRV(t0), visibility=SHADER_VISIBILITY_PIXEL)"
cbuffer place : register(b0) { uint2 origin; uint scale; uint width; };
Buffer<float4> dots : register(t0);
[RootSignature(RS)]
float4 vs(uint id : SV_VertexID) : SV_Position {
    float2 uv = float2((id << 1) & 2, id & 2);
    return float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
}
[RootSignature(RS)]
float4 ps(float4 at : SV_Position) : SV_Target {
    uint2 dot_ = (uint2(at.xy) - origin) / scale;
    return dots.Load(dot_.y * width + dot_.x);
}
"#;

fn compile(entry: PCSTR, target: PCSTR) -> windows::core::Result<ID3DBlob> {
    let mut code: Option<ID3DBlob> = None;
    // SAFETY: the source and names live through the call; the out pointer is
    // ours.
    unsafe {
        D3DCompile(
            SOURCE.as_ptr().cast(),
            SOURCE.len(),
            s!("overlay"),
            None,
            None,
            entry,
            target,
            0,
            0,
            &mut code,
            None,
        )?;
    }
    code.ok_or_else(windows::core::Error::empty)
}

/// The draw and the dots for a swap chain's format.
struct Letters {
    format: DXGI_FORMAT,
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
    /// The one view, of `card`.
    views: ID3D12DescriptorHeap,
    uploads: Vec<(ID3D12Resource, *mut u8)>,
    card: ID3D12Resource,
    /// The upload written last.
    turn: usize,
    /// It is not in the card's buffer yet.
    fresh: bool,
}

// SAFETY: free-threaded objects, and memory only written under the presenter's lock.
unsafe impl Send for Letters {}

impl Letters {
    fn new(host: &Host, format: DXGI_FORMAT) -> Option<Letters> {
        let bytes = u64::from(DOTS.0 * DOTS.1 * 4);
        let uploads = (0..UPLOADS).map(|_| host.upload_buffer(bytes)).collect::<Option<Vec<_>>>()?;
        let (vs, ps) = match (compile(s!("vs"), s!("vs_5_1")), compile(s!("ps"), s!("ps_5_1"))) {
            (Ok(vs), Ok(ps)) => (vs, ps),
            (Err(e), _) | (_, Err(e)) => {
                tracing::warn!(error = %e, "VICTORY_OVERLAY_STATS: the line's shaders were not made");
                return None;
            }
        };
        let device = &host.device;
        // SAFETY: the blobs' own bytes, alive through the calls; plain
        // creation of objects; a view of a live buffer in a heap of ours.
        unsafe {
            let blob = |b: &ID3DBlob| std::slice::from_raw_parts(b.GetBufferPointer().cast::<u8>(), b.GetBufferSize());
            let root: ID3D12RootSignature = device.CreateRootSignature(0, blob(&vs)).ok()?;
            let code = |b: &ID3DBlob| D3D12_SHADER_BYTECODE {
                pShaderBytecode: b.GetBufferPointer(),
                BytecodeLength: b.GetBufferSize(),
            };
            let mut desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                VS: code(&vs),
                PS: code(&ps),
                SampleMask: u32::MAX,
                RasterizerState: D3D12_RASTERIZER_DESC {
                    FillMode: D3D12_FILL_MODE_SOLID,
                    CullMode: D3D12_CULL_MODE_NONE,
                    ..Default::default()
                },
                PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                NumRenderTargets: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                ..Default::default()
            };
            desc.RTVFormats[0] = format;
            // Premultiplied: the dots' colour, and the picture where they let it through.
            let blend = &mut desc.BlendState.RenderTarget[0];
            blend.BlendEnable = true.into();
            blend.SrcBlend = D3D12_BLEND_ONE;
            blend.DestBlend = D3D12_BLEND_INV_SRC_ALPHA;
            blend.BlendOp = D3D12_BLEND_OP_ADD;
            blend.SrcBlendAlpha = D3D12_BLEND_ONE;
            blend.DestBlendAlpha = D3D12_BLEND_INV_SRC_ALPHA;
            blend.BlendOpAlpha = D3D12_BLEND_OP_ADD;
            blend.LogicOp = D3D12_LOGIC_OP_NOOP;
            blend.RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8;
            let pso: ID3D12PipelineState = device.CreateGraphicsPipelineState(&desc).ok()?;
            let heap = D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_DEFAULT,
                ..Default::default()
            };
            let buffer = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: bytes,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                ..Default::default()
            };
            let mut card: Option<ID3D12Resource> = None;
            device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &buffer, D3D12_RESOURCE_STATE_COMMON, None, &mut card)
                .ok()?;
            let card = card?;
            let views: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                    NumDescriptors: 1,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })
                .ok()?;
            let view = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Buffer: D3D12_BUFFER_SRV {
                        FirstElement: 0,
                        NumElements: DOTS.0 * DOTS.1,
                        StructureByteStride: 0,
                        Flags: D3D12_BUFFER_SRV_FLAG_NONE,
                    },
                },
            };
            device.CreateShaderResourceView(Some(&card), Some(&view), views.GetCPUDescriptorHandleForHeapStart());
            Some(Letters { format, root, pso, views, uploads, card, turn: 0, fresh: false })
        }
    }

    fn write(&mut self, line: &[u8], boxed: bool) {
        let dots = dots(line, boxed);
        self.turn = (self.turn + 1) % UPLOADS;
        // SAFETY: a mapped upload buffer of the dots' size, which the card read a second or more ago.
        unsafe { std::ptr::copy_nonoverlapping(dots.as_ptr(), self.uploads[self.turn].1, dots.len()) };
        self.fresh = true;
    }

    /// Records the draw onto `back` (in the state to be copied into, and
    /// left so) over the pixels `[left, top, right, bottom]`.
    fn record(
        &mut self,
        host: &Host,
        list: &ID3D12GraphicsCommandList,
        back: &ID3D12Resource,
        [left, top, right, bottom]: [u32; 4],
        scale: u32,
    ) {
        // SAFETY: an open list and live resources; the box lies within the
        // picture and its dots within the buffer. The buffer is in the
        // common state at a list's start (a buffer's state decays at the end
        // of every run of lists) and goes to a shader's reads by itself.
        unsafe {
            let mut pre = Vec::with_capacity(2);
            if std::mem::take(&mut self.fresh) {
                list.CopyResource(&self.card, &self.uploads[self.turn].0);
                pre.push(transition(
                    &self.card,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                    D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                ));
            }
            pre.push(transition(back, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_RENDER_TARGET));
            list.ResourceBarrier(&pre);
            let rtv = host.rtv(Some(back), None);
            list.OMSetRenderTargets(1, Some(&rtv), false, None);
            list.SetDescriptorHeaps(&[Some(self.views.clone())]);
            list.SetGraphicsRootSignature(&self.root);
            list.SetPipelineState(&self.pso);
            let place = [left, top, scale, DOTS.0];
            list.SetGraphicsRoot32BitConstants(0, 4, place.as_ptr().cast(), 0);
            list.SetGraphicsRootDescriptorTable(1, self.views.GetGPUDescriptorHandleForHeapStart());
            list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            list.RSSetViewports(&[D3D12_VIEWPORT {
                TopLeftX: left as f32,
                TopLeftY: top as f32,
                Width: (right - left) as f32,
                Height: (bottom - top) as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]);
            list.RSSetScissorRects(&[RECT {
                left: left as i32,
                top: top as i32,
                right: right as i32,
                bottom: bottom as i32,
            }]);
            list.DrawInstanced(3, 1, 0, 0);
            list.ResourceBarrier(&[transition(back, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_DEST)]);
        }
    }
}

/// The live line of a presenter.
struct Live {
    /// `VICTORY_OVERLAY_BOX=1`: on a black box.
    boxed: bool,
    /// The characters the dot's size is chosen for: the hardware text and
    /// room for the numbers, so that it stays as the numbers change.
    room: usize,
    since: Instant,
    frames: u32,
    /// The card's idle microseconds since the last numbers, up to the
    /// clock's count `idle_seen` (it goes back to 0 with the frame-rate
    /// line).
    idle: u64,
    idle_seen: u64,
    /// [`system_times`] at the last numbers.
    times: Option<(u64, u64)>,
    line: Vec<u8>,
    changed: bool,
    letters: Option<Letters>,
    failed: bool,
}

impl Live {
    fn new(text: &[u8], boxed: bool) -> Live {
        Live {
            boxed,
            room: (text.len() + 3 + NUMBERS).min(LONGEST),
            since: Instant::now(),
            frames: 0,
            idle: 0,
            idle_seen: super::card_idle_us(),
            times: system_times(),
            line: text.to_vec(),
            changed: true,
            letters: None,
            failed: false,
        }
    }

    fn frame(&mut self, host: &Host, text: &[u8], line: bool) {
        self.frames += 1;
        let now = Instant::now();
        let elapsed = now - self.since;
        if elapsed >= EVERY {
            let seen = super::card_idle_us();
            // (Below what was seen: it went back to 0 unnoticed.)
            let idle = self.idle + if seen >= self.idle_seen { seen - self.idle_seen } else { seen };
            (self.idle, self.idle_seen) = (0, seen);
            let secs = elapsed.as_secs_f64();
            let frames = f64::from(self.frames);
            let gpu = (100.0 * (1.0 - idle as f64 / (secs * 1e6))).clamp(0.0, 100.0);
            let times = system_times();
            let cpu = match (self.times, times) {
                (Some((idle0, all0)), Some((idle1, all1))) if all1 > all0 => {
                    Some((100.0 * (1.0 - idle1.saturating_sub(idle0) as f64 / (all1 - all0) as f64)).clamp(0.0, 100.0))
                }
                _ => None,
            };
            self.times = times;
            self.line = joined(text, &numbers(host, frames / secs, secs * 1e3 / frames, cpu, gpu));
            self.changed = true;
            (self.since, self.frames) = (now, 0);
        }
        if line {
            // The card's clock goes back to 0 right behind this call.
            let seen = super::card_idle_us();
            self.idle += seen.saturating_sub(self.idle_seen);
            self.idle_seen = 0;
        }
    }

    fn draw(
        &mut self,
        host: &Host,
        list: &HostList,
        back: &ID3D12Resource,
        (width, height): (u32, u32),
        format: DXGI_FORMAT,
    ) {
        let scale = fit(width, height, self.room);
        let at = AT * scale;
        if self.failed || self.line.is_empty() || at >= width || at >= height {
            return;
        }
        // Not the title's: the frame recorder leaves it out.
        #[cfg(feature = "diagnostics")]
        let _ours = crate::replay::record::unrecorded();
        if self.letters.as_ref().is_none_or(|l| l.format != format) {
            // (What the card may still read stays: a picture's format changes once or twice in a run.)
            std::mem::forget(self.letters.take());
            self.letters = Letters::new(host, format);
            self.failed = self.letters.is_none();
            if self.failed {
                tracing::warn!(format = format.0, "VICTORY_OVERLAY_STATS: no draw or buffers for the line; not drawn");
                return;
            }
            self.changed = true;
        }
        let Some(letters) = &mut self.letters else { return };
        if std::mem::take(&mut self.changed) {
            letters.write(&self.line, self.boxed);
        }
        let (w, h) = size(self.line.len() as u32);
        // Cut at the picture's edges.
        let (right, bottom) = ((at + w * scale).min(width), (at + h * scale).min(height));
        letters.record(host, &list.list, back, [at, at, right, bottom], scale);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every character the lines use has its own picture, and no two look
    /// alike.
    #[test]
    fn characters_differ() {
        let used: Vec<u8> = (b'0'..=b'9').chain(b'A'..=b'Z').chain(*b"./-|:,+()%~ ").collect();
        for (i, a) in used.iter().enumerate() {
            assert_ne!(glyph(*a), glyph(b'#'), "{} has a picture", *a as char);
            assert!(glyph(*a).iter().all(|row| row >> GLYPH.0 == 0));
            for b in &used[i + 1..] {
                assert_ne!(glyph(*a), glyph(*b), "{} {}", *a as char, *b as char);
            }
        }
    }

    #[test]
    fn a_line_is_painted() {
        for scale in [1, 3] {
            let (width, height) = size(3);
            let pitch = (width * scale * 4).next_multiple_of(256) as usize;
            let colours = colours(DXGI_FORMAT_R8G8B8A8_UNORM).unwrap();
            let picture = painted(b"I i", scale, colours, pitch);
            assert_eq!(picture.len(), pitch * (height * scale) as usize);
            let at = |x: u32, y: u32| &picture[y as usize * pitch + x as usize * 4..][..4];
            // The rim is black, the first letter's top row lit in its middle.
            assert_eq!(at(0, 0), colours[0]);
            assert_eq!(at(RIM * scale, RIM * scale), colours[0]);
            assert_eq!(at((RIM + 2) * scale, RIM * scale), colours[1]);
            assert_eq!(at((RIM + 2) * scale + scale - 1, RIM * scale + scale - 1), colours[1]);
            // A small letter is shown as a capital, two cells on; the rim below is black.
            assert_eq!(at((RIM + 2 * CELL.0 + 2) * scale, RIM * scale), colours[1]);
            assert_eq!(at((RIM + 2) * scale, (height - 1) * scale), colours[0]);
        }
    }

    #[test]
    fn a_text_is_put_in_the_letters() {
        assert_eq!(shown("  13th Gen Intel(R)  Core(TM) i5-13600K ", 160), b"13TH GEN INTEL(R) CORE(TM) I5-13600K");
        assert_eq!(shown("a\u{e9}b_c ~ 5%", 160), b"A B C ~ 5%");
        assert_eq!(shown("ABC DEF", 4), b"ABC");
        let line = joined(b"CPU", "29 FPS 34.1 MS | GPU ~86%");
        assert_eq!(line, b"CPU | 29 FPS 34.1 MS | GPU ~86%");
        assert!(joined(&[b'A'; LONGEST], "1 FPS").len() <= LONGEST);
    }

    #[test]
    fn the_live_line_is_rimmed_or_boxed() {
        let px = |dots: &[u8], x: u32, y: u32| dots[((y * DOTS.0 + x) * 4) as usize..][..4].to_vec();
        let rimmed = dots(b"I", false);
        assert_eq!(rimmed.len(), (DOTS.0 * DOTS.1 * 4) as usize);
        // The I's top row is lit from its second to its fourth dot.
        assert_eq!(px(&rimmed, RIM + 2, RIM), [0xFF; 4]);
        // Beside it a dark rim; two dots away nothing.
        assert_eq!(px(&rimmed, RIM, RIM), [0, 0, 0, 0xC0]);
        assert_eq!(px(&rimmed, 0, 0), [0; 4]);
        let boxed = dots(b"I", true);
        assert_eq!(px(&boxed, 0, 0), [0, 0, 0, 0xFF]);
        assert_eq!(px(&boxed, RIM + 2, RIM), [0xFF; 4]);
        // Past the box, nothing either way.
        assert_eq!(px(&boxed, size(1).0, 0), [0; 4]);
    }

    #[test]
    fn a_long_line_takes_smaller_dots() {
        assert_eq!(fit(1920, 1080, 10), 3);
        assert_eq!(fit(1920, 1080, 120), 2);
        assert_eq!(fit(1920, 1080, LONGEST), 1);
        assert_eq!(fit(100, 100, LONGEST), 1);
    }
}
