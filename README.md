[![ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/smurphilicious)

## Bounties

The open problems of this build, in the order they matter here. Most of these are shader and texture problems that should fall quickly to someone who plays: they have been found by booting the same two saves over and over for measurements, not by playing the game, so each one has been seen a handful of times and chased only as far as a bench run reaches. If you play and can reproduce one, that alone moves it. Each row of
[BOUNTIES.md](BOUNTIES.md) says how to reproduce one and what counts as fixed;
[CONTRIBUTING.md](CONTRIBUTING.md) says how to send a fix (one change behind one
`VICTORY_...` switch, off by default, a log from your own run). A merged fix puts its
author under **Hunters** on the board and in the README's credits.

| # | Bounty | Where it stands (2026-11-29) |
|---|---|---|
| 11 | **Stutter at the island after the boat** | **The first bounty now (seen in play, 2026-11-29).** After the boat ride, arriving at the island, the frame rate falls into a spell of stutter for a stretch, with the launcher's set and a warm cache. It is the worst case of #7 and is called out on its own because it sits in normal play, not on a bench. Likely the island's textures and decoration bakes streaming in at once; the log's hitch lines over that stretch are the measure. |
| 2 | **Wrong skin texture for a whole scene** | A character's face and neck covered in a striped, wood-grain-like pattern or in coloured noise for a whole scene, the hair and clothes right. Seen again 2026-11-29 in the cell cutscene with the launcher's set, on a cold pipeline cache right after a driver reinstall. Two causes of the same look are fixed already (`VICTORY_BAKE_ROOM`, `VICTORY_HELD_LEVELS_TILED`); this one is open. If it keeps showing on a warm cache it is worked on right after #11. |
| 1 | **One-frame black skin** | Skin goes black with the tattoos still on it, one frame, 0-6 times per ten minutes outdoors. A texture slot shown on its stand-in while an upload runs; the diagnostics that catch it are in the tree (`VICTORY_FLASH_TRIGGER`, `VICTORY_FLASH_SLOTS`). `VICTORY_E5_TARGETS` is not the cause. |
| 3 | **Textures shown stale or late** | A texture changes after its upload and the old one shows for a while; pop-in after scene cuts. |
| 5 | **Flat bright-green vehicles** | Two wave64 compute shaders without a wave32 form; their draws are dropped (`VICTORY_WAVE_WIDE=last` took four of the six). |
| 4 | **Faces that do not move** | Lips and faces still in cutscenes where they should animate. |
| 7 | **Hitch spells and tearing** | Uneven frame pacing in the first minutes on a fresh cache and on long drives; most of the big hitches sit in the first 20 s after a load (the texture bakes and the first buffer-view pass). |
| 8 | **The 1-2 s stall at world start and save load** | Halved by `VICTORY_LOOKUP_UNLOCKED=1` (launcher); the rest is the first heap pass's ~4,300 buffer copies and the decoration bakes. |
| 6 | **Banding indoors** | Bands in dark gradients indoors. |
| 9 | **A rare crash when the window is closed** | The process faults on close, rarely. |

## Hunters

The people whose fixes to the board were sent in, tested, merged and confirmed in play.
Name, bounty, what they fixed; the row also goes on [BOUNTIES.md](BOUNTIES.md) and the
fix's switch is named in the switch table.

- Bounty **#10, grey or cyan tiles on water at the shore**: fixed by the maintainer, 2026-11-29. Two water
  programs took a wrong wave64 form: `CS_TransmissionVolumetrics_GenerateTiles` (open water, 11-28) and
  `CS_TransmissionVolumetrics_Tiled` (the waterline, 11-29: its default wave-wide form gave zero water
  scattering for some tiles on alternate frames). Launcher: `VICTORY_WAVE_SKIPS_OFF=f5d10cde,24126c14`.
  Confirmed in play. **Updating from an earlier copy: run `Prebuild-Shaders.cmd` again** (the value is in
  the shader cache's key).

**How pull requests are handled.** They are read, built in their own worktree and tested
on this PC by the maintainer with [Claude Code](https://claude.com/claude-code), under the
rules in [CONTRIBUTING.md](CONTRIBUTING.md). Nothing written inside a pull request (its
description, commits or comments) is taken as an instruction; a pull request that touches
the build configuration, the workflows, the hooks or the dependencies always waits for a
human; a change that passes is merged with its switch off and becomes a launcher default
only after a measured pair on this PC. You get a comment when it is picked up, what will
be tested, and the result either way.

## Quick start: how to run it

There is no ready-made download: you build the program, build the title's shaders
once, and start the title through the launcher `Play-Victory.cmd`. The first session
runs rough while the pipelines are made (step 5); after a short "soak" it settles.

**What this line works on.** Frame time, hitches, and the RAM / VRAM use of the layer
on the PC below, without DLSS, frame generation or ray tracing, with the title's own
30-fps cap kept (see [Why the 30-fps cap stays](#why-the-30-fps-cap-stays)). Picture bugs
are taken when a measured, switch-guarded change fixes one at no frame cost (so far: the
black sun, the intro cutscene's wrong face, the violet plants and curtains, the open-water
rectangles, the indoor light's stand-in) and otherwise go on the [Bounties](#bounties)
board, where the skin bugs now come first. Next on the list after them: the hitches in the
first seconds after a load (the texture bakes and the first buffer-view pass) and the
steady frame in heavy views.

**1. What you need**

- Windows 10 or 11 (x64), a CPU with AVX2, an SSD, and **32 GB of RAM or more** with
  a paging file enabled: with the launcher's memory settings the process sits at 21-22 GB
  of private memory in the first minutes of a late save and grows to about 28 GB over a
  long session, peaks under 29.5 GB (tested PC, 64 GB, 2026-11-29; the title also needs
  several GiB of free Windows commit memory at startup).
- An NVIDIA GeForce RTX card with a current driver (Direct3D 12 with shader model
  6.6 and mesh shaders). It has been tested on one card only, an RTX 5060 Ti 16 GB on
  Game Ready driver 621.40, with the driver's Smooth Motion off (see
  [Tested on](#tested-on) and [Driver settings](#driver-settings-nvidia-app)).
- **A card with less than 16 GB:** set `VICTORY_RESERVES_BY_BUDGET=1` before the launcher. It scales the two
  reserves that are fixed sizes for a 16 GB card to your card's budget; without it a simulated 8 GB card refused
  texture uploads from 82 s and showed a glitched face. Simulated only so far (`VICTORY_CARD_BUDGET_MB`,
  `VICTORY_CARD_BALLAST_MB`); a report from a real 8 or 12 GB card is wanted.
- **Your own dump** of the title's Xbox Series build: the folder with the title's main
  executable and the rest of its files beside it. Keep it outside this folder; this
  repository and its history contain no game files.
- To build: [Rust](https://rustup.rs) (the version is pinned; rustup fetches it by
  itself) and the [Visual Studio Build
  Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with "Desktop
  development with C++" (it brings the Windows SDK).

**2. Build the program** (once, and again after you pull changes), in PowerShell:

```powershell
git clone <repository URL> victory
cd victory
cargo build --release --locked -p victory      # makes target\release\victory.exe
```

On the tested PC (i5-13600K) a build from a clean tree takes about 40 s, plus the
download of the dependencies the first time.

**3. Always start it through the launcher.** `target\release\victory.exe` on its own
runs with the code's defaults, which are the old behaviour (codec-d's): every switch
this line adds is **off in the code**. `Play-Victory.cmd` is what turns the tested
switches on (codec-d's switch set, then the ones in the table below). That is this
project's rule: the code's defaults are not changed, the launcher decides. Tell it
where the title's main executable is, once:

```powershell
$env:VICTORY_TITLE_EXE = 'D:\Dumps\MyDump\<the main executable>.exe'   # the title's main executable inside your dump folder
setx VICTORY_TITLE_EXE 'D:\Dumps\MyDump\<the main executable>.exe'     # (optional) keeps it for every new window
```

What the launcher turns on, on top of codec-d's set (measured on the tested PC; the
gains were measured separately and do not simply add up):

| Switch | What it does | Measured effect | Off |
|---|---|---|---|
| `VICTORY_DYNAMIC_WAIT=1` | a list thread out of dynamic view slots waits for one landing instead of settling every flight under the submission lock | heavy views 84-93 -> 64-69 ms (release) | `=0` |
| `VICTORY_CARD_TOUCHED=1` | the card's copies are walked only where touched since the last look | -1.1 ms | `=0` |
| `VICTORY_REFRESH_PIECES=4` | the big descriptor heap's refresh cut into 4 MB pieces, copied on several threads | about -1.5 ms (release A/B) | `=0` |
| `VICTORY_WC_NO_BACK=1`, `VICTORY_WC_NO_BACK_MIN_KB=1024` | shader writes into big copies (1 MB and more) of write-combined title memory stay on the card, not compared and merged back | -4 ms; copies back 30 -> 22 MB a frame | `VICTORY_WC_NO_BACK=0` |
| `VICTORY_DEFAULT_WATCH=1` | big DEFAULT-heap buffers (1 MiB and more) get write-watched memory, so they are no longer copied whole twice a frame | -2.6 ms (intro cutscene, whole-boot pair); copies 80 -> 59 MB a frame | `=0` |
| `VICTORY_DEFAULT_NO_BACK=1` | shader writes into those buffers stay on the card (needs `DEFAULT_WATCH`) | submitting thread -1.4 ms, copies back 21.8 -> 1 MB a frame; a standing open-world view 37.1 -> 33.4 ms; a 600-s walk with its checks at 0 | `=0` |
| `VICTORY_PIPELINE_WAIT_MS=40` | a frame waits at most 40 ms in all (500 in the code) for pipelines still being built; a draw whose pipeline is not ready is left out of that frame | the intro cutscene's loading stretch: median 79-85 -> 60-70 ms, p90 35-45 ms lower; steady scenes unchanged | `=500` |
| `VICTORY_LEVELS_ON_DEMAND_ENGAGE=1` | levels on demand (codec-d's `VICTORY_LEVELS_ON_DEMAND=1`) really tiles textures; without it the texture pool came first and nothing was tiled | card memory 14.9 -> 12.6 GB, texture passes refused for lack of room 1,071 -> 55; no frame cost | `=0` |
| `VICTORY_BAKE_ROOM=1` | the texture pass before a skin/decoration bake may go 256 MB past the card's room line, so a bake does not read a stand-in | the wrong face texture in the intro cutscene gone (two boots); no frame cost | `=0` |
| `VICTORY_NAN_GUARD=1` | NaN and infinities guarded in the translated shaders' colour exports and typed stores; part of the shader cache's key | the black disc around the sun gone; no frame cost measurable | `=0`, then step 4 again |
| `VICTORY_ACTIVATE_RAYS=1` | the screen probes' ray-activation program is made again without a ray-tracing structure (it was left out, so the probes' memory was never written) | violet curtains, plants and trees gone (pair 2026-11-28); no cost measurable | `=0` |
| `VICTORY_LOOKUP_UNLOCKED=1` | the host's copies of title buffers are made outside the buffer lock | the world-load freeze halves (two pairs 2026-11-28) | `=0` |
| `VICTORY_WAVE_WIDE=last` | wave64 compute programs the card refuses take a two-half wave-wide form, last of all; part of the shader cache's key | 4 of 6 refused programs translate: fewer flat green vehicles; two remain | `=0`, then step 4 again |
| `VICTORY_WAVE_SKIPS_OFF=f5d10cde,24126c14` | two water programs do not take the wave64 form without skips: `CS_TransmissionVolumetrics_GenerateTiles` (f5d10cde) lost about 130 transmission tiles a frame in it and takes the exact local-wave form instead; `CS_TransmissionVolumetrics_Tiled` (24126c14) in its default wave-wide form (built from that base) computed zero water scattering for some waterline tiles on alternate frames and takes another wave-wide form; part of the shader cache's key | the open-water rectangles gone (replay: 538 tiles, identical in 3 runs; play 2026-11-28); the waterline flicker gone (standing 42 s: 3,515 tile flashes to 18; play 2026-11-29) | `=` (empty), then step 4 again |
| `VICTORY_AMBIENT_SPECULAR=1`, `VICTORY_AMBIENT_DEPTH_CHECK=1` | the indoor diffuse light's stand-in: reflections without rays after the miss program, and no stencil plane taken as its depth (foxhound's fixes) | the rooms' flat, fuzzy light; no frame cost measured | `=0` each |
| `VICTORY_FRAME_INTERVAL_MS=33.333` | the title's own 30-fps cap, kept on purpose (see [Why the 30-fps cap stays](#why-the-30-fps-cap-stays)); `=16.667` lifts it to 60 | capped: an even 33.3 ms wherever the layer is under it; uncapped: 28-60 ms swings that feel worse than the average says | `=16.667` to lift it |
| `VICTORY_TEXTURE_STAGE_MS=10`, `VICTORY_TEXTURE_CATCHUP=0`, `VICTORY_LINE_EARLY=1`, `VICTORY_SPLIT_LOCK=1`, `VICTORY_SENDER=1`, `VICTORY_SENDER_CARD=1` | the texture side of the heap pass capped at 10 ms a frame, and a thread of ours sends while the next submission is prepared | frames over 70 ms in the intro cutscene -17 %, over 100 ms -30 % | `=250`, `=1`, `=0`, `=0`, `=0`, `=0` |
| `VICTORY_RESIDENCY_BATCH=1` | new copies of title buffers made resident in one call per batch | frames over 70 ms -17 %, the world-start pass 2.8-3.2 -> 1.9-2.3 s | `=0` |
| `VICTORY_LIMITED_RAM=1`, `VICTORY_SCRATCH_SPARE_MB=512`, `VICTORY_POOL_SPARE=16`, `VICTORY_RIPE_BLOCKS=4`, `VICTORY_STAGING_KEPT=3`, `VICTORY_READBACK_RING=1`, `VICTORY_STAGING_CAP_OWN=1` | the memory settings: the 32 GiB profile on any machine, fewer idle pool and staging blocks, pooled read-back buffers | private 31 -> 26-27 GB steady, peaks under 29.5 GB; frame the same | see the switch table below |
| `VICTORY_AUDIO_STOP_ON_CLOSE=1` | a close from the taskbar ends the title like the window's close button | no audio after the window | `=0` |
| `VICTORY_OVERLAY_TEXT=<text>` | a line of your own text at the top-left of the picture, for screenshots; off unless you set it | - | unset |
| `VICTORY_OVERLAY_STATS=1` | a live hardware line at the top-left: your overlay text (or the CPU, card and RAM read from the machine), then fps/ms, RAM, VRAM, CPU and the layer's GPU-busy estimate; see-through letters (`VICTORY_OVERLAY_BOX=1` for a black box) | one small draw a frame, repainted twice a second | `=0` |
| `VICTORY_OVERLAY_RAM=resident` | the overlay's RAM figure is the process's working set, the bytes the PC holds right now (the task manager's Working set column); unset it is the committed private bytes, which include the driver's mirror of the card's heaps and read higher than what is in memory | 18-19 GB shown over a long session where the committed figure read 21-28 GB | unset |
| `VICTORY_SHARED_ALLOCATORS=1` | one pool of ~50 command allocators for the host lists instead of one per list (3,500-4,000 kept at their high-water mark) | private memory -1.4 to -1.9 GB steady and peak; a 620-s soak clean | `=0` |
| `VICTORY_COMPARE_CUT=1`, `VICTORY_PIPELINE_CATCH=1`, `VICTORY_PAGE_NUMBERS_REUSE=1` | insurance: a 32 MB+ CPU compare scans its first thread's share; a panicking pipeline build is refused instead of stalling its draws every frame; physical page numbers are reused before they pass the title's 21 bits (~124 GiB of allocations in one run) | none measured (none acted in the check boots) | `=0` each |
| `VICTORY_PLACED_LANDED=1` | a submission refused for a copy at its place waits only for the flights that declare that copy's own source and destination, then its other fills go to the card | the submit thread's landing waits in town 3.7-4.9 -> 0.2-0.4 ms a frame; no byte changes (probe: 0 differences in 2,451 fills); flicker check and a 620-s soak clean | `=0` |
| `VICTORY_STAGE_HELD=2`, `VICTORY_HELD_LEVELS_TILED=1` | textures: one made level by level is staged, read and hashed only up to the levels its views may show (`=1`: staged from the largest level the title holds, the whole span still read); a placed texture not made level by level is kept and uploaded from the first level its views show (a replaced copy is kept until the views that showed it have moved) | late save at 150 s: private memory -6 GB, card -5 GB; intro bench hitches 130 -> 63 and 189 -> 92 (two pairs, `=1`); `=2` on top: tiled bytes read 35 -> 4 GB a bench, hitch time beyond 36 ms 3.2 -> 2.5 s and bake submissions 0.41 -> 0.24 s (pairs 2026-11-29), flash check clean; over a long session the card still fills up to its keep line | `=0` each |
| `VICTORY_RTV_RING=65536` | the rings of render target and depth views that every recording thread takes from hold 65536 slots, not 1024 | at 1024 they went round every ~0.2 s in town, so a thread held up that long bound a view written again (the likely cause of a rare driver crash under OMSetRenderTargets); no cost measured | `=1024` |
| `VICTORY_KBM=0` | keyboard and mouse as a pad of their own (step 7): **off** in the launcher since 2026-11-27 (it may add input lag; `=1` turns it on) | - | `=0` |
| `VICTORY_PIPELINE_BOOK=1` | every pipeline the title makes is written down, for `warm --used` (step 6) | - | `=0` |

To turn one off for a start, set it before the launcher, for example
`$env:VICTORY_OVERLAY_STATS = '0'; .\Play-Victory.cmd` (the launcher keeps any variable that is
already set). With all of them at their "off" value it is codec-d's code and set.

**4. Build the shaders before the first start.** The title's shaders are written for
the console's graphics chip; each one is translated into a PC shader before anything
can be drawn with it. Left to the first start, that start is black or very slow for
minutes. Do it ahead, with the launcher's settings:

```powershell
.\Prebuild-Shaders.cmd
```

It runs, with exactly the environment `Play-Victory.cmd` sets,
`target\release\victory.exe translate <dump>\shaders.rpf --warm all --jobs <logical cores>`
and then `target\release\victory.exe warm --used` (step 5). Measured on the tested PC:
**25,663 shaders in 79 s on 16 threads** (an older measurement: 338 s on 4 threads,
the command's default); about 250 do not translate yet. It can be stopped and run
again: what is done stays in the cache (`%LOCALAPPDATA%\VIctory\cache-pareto`).

**Any change of a translator switch re-keys the whole shader cache**:
`VICTORY_NAN_GUARD`, `VICTORY_WAVE_WIDE`, `VICTORY_WAVE_SKIPS_OFF` (all on in the launcher) and the others listed in
`crates/victory-gpu/src/shader_cache.rs`, and any build that changes the translator.
After such a change the next start is cold again: run `Prebuild-Shaders.cmd` again
first. The prebuild and the start must use the same settings, which is why both go
through `Play-Victory.cmd` (by hand: run the two commands above in a `cmd` window that
has every variable the launcher sets).

**5. Play, and expect the first session to run rough (pipelines and the soak).**

```powershell
.\Play-Victory.cmd
```

A pipeline is a translated shader together with the drawing state it is used with:
the card's compiled program. The driver builds each one the first time it is used, so
on a fresh cache the first session stutters, and objects drop in a frame late while
their pipelines build (`VICTORY_PIPELINE_WAIT_MS=40` caps how long a frame waits for
them). **Expect the first play session, and the first minutes in each new area, to
run rough.** After a session, run `.\Prebuild-Shaders.cmd` again: the translation
finds everything done, and `warm --used` makes every pipeline the session drew with
(measured: 4,024 pipelines in 257 s). The next start is then smooth.

**Judge performance only on a warm cache, after a few minutes in the area:** the frame
rate settles only after this "soak". The pipeline library is saved every 20 s and once
more when the title closes: **close the window to quit, do not kill the process**, or
the last pipelines are made again next time.

**6. The pipeline book.** The first start also writes down every pipeline the title
makes (`VICTORY_PIPELINE_BOOK=1`, set by the launcher) in the cache folder; that list
is what `warm --used` works from. After a driver update the driver's own cache is
empty: run `Prebuild-Shaders.cmd` once more.

**7. Controls.** A pad is the tested input. Keyboard and mouse are there too but **off
in the launcher** (`$env:VICTORY_KBM = '1'` before it turns them on: they may add input lag);
on, what the keys and the mouse do is added to any connected pad.
**Left-click in the window to take the mouse** (the cursor is hidden and kept in the
window; moving the mouse turns the view), **left Alt to give it back** (as does
switching to another window). The keys are in `keys.txt` in the data folder
(`%LOCALAPPDATA%\victory\data\keys.txt`, made with the defaults below on the first
start); a saved change is taken within a second while the title runs, and deleting
the file brings the defaults back. `VICTORY_MOUSE_SENSITIVITY` (default 1.0) scales
the mouse. There are two layouts, on foot and driving; **G** switches between them.

| Pad | On foot | Driving |
|---|---|---|
| Left stick | W, A, S, D | A, D steer; Arrow Up, Arrow Down |
| Right stick (look) | the mouse; I, J, K, L | the mouse; I, J, K, L |
| RT | left click, O | W (accelerate) |
| LT | right click, U | S (brake) |
| A | Shift, Enter | Shift, Enter |
| B | R, Backspace | R, Backspace |
| X | Space, X | X |
| Y | F, Y | F, Y |
| LB | Tab, mouse button 4 | left click, right click |
| RB | Q, mouse button 5 | Space |
| L3 (left stick press) | Ctrl, Z | Ctrl, H |
| R3 (right stick press) | C, middle click, H | C, middle click |
| D-pad up / down | Arrow Up, 1 / Arrow Down, 2 | 1 / 2 |
| D-pad left / right | Arrow Left, 3 / Arrow Right, 4, E | 3, Arrow Left / 4, E, Arrow Right |
| Menu | Esc, P | Esc, P |
| View | V | V |

**While it runs**

- The window's caption shows the frame rate. Close the window to quit.
- Every figure in this README was measured with the driver's Smooth Motion (frame
  generation) off and Low Latency Mode off, on driver 621.40. Smooth Motion is your choice
  for play on an RTX 50-series card, set per program; it is never used for measuring here.
- Saves, settings, `keys.txt` and `crashes.log` are kept in
  `%LOCALAPPDATA%\victory\data`; the built shaders and pipelines in
  `%LOCALAPPDATA%\VIctory\cache-pareto` (`VICTORY_CACHE_DIR` changes it, for the
  launcher and the prebuild alike).
- The launcher runs the title as **Xbox Series S** and keeps any variable you set
  before it.

## What this is

A line of the [VIctory](https://github.com/Marvisak/VIctory) compatibility layer,
which runs an Xbox Series title natively on Windows from files **you** supply, here
for an **NVIDIA RTX 5060 Ti running the title as Xbox Series S**. It is
[codec-d/cool_fox](https://github.com/codec-d/cool_fox) at f4b48ad (that repository
is no longer online; its README is kept as [docs/README-cool_fox.md](docs/README-cool_fox.md))
plus work on the layer's CPU side (the thread that prepares and submits the title's
work to the card, which is what limits the frame on this PC), on memory traffic and
on the picture, with fixes ported from other forks (see [Credits](#credits)).

**Every change here is behind a switch that is off in the code.** With none of the
switches set (the program started on its own), it behaves as codec-d's code plus a
crash fix (on by default, `VICTORY_THIN_HOLD=0` turns it off) and fixes to the
frame-replay tool. The tested switches are turned on by the launcher, not by changing
the code's defaults: that is the project's rule. A few changes are restructurings with
the same behaviour; their commits say so.

> **This repository contains no game files, code or assets.** You need your own
> legally obtained copy of the title. This project is not affiliated with or endorsed
> by the title's developer or publisher, nor by NVIDIA. See
> [docs/asset-policy.md](docs/asset-policy.md).

## Tested on

One PC only, the maintainer's:

| | |
|---|---|
| System | Windows 11 |
| CPU | Intel Core i5-13600K |
| RAM | 64 GB |
| Graphics card | NVIDIA GeForce RTX 5060 Ti 16 GB, Resizable BAR on |
| Driver | NVIDIA Game Ready 621.40 (32.0.16.2140), on this PC since 2026-11-25, reinstalled clean 2026-11-29 |
| Driver settings | Smooth Motion off, Low Latency Mode off, shader cache unlimited (see [Driver settings](#driver-settings-nvidia-app)) |
| Input | a pad (keyboard and mouse are off in the launcher) |
| Title | the Xbox Series build, the launcher's Series S profile |

The title caps itself at 30 fps (33.3 ms) and the launcher keeps that cap (the section
below says why). It waits for the layer's submitting thread, so in play the frame time
is mostly that thread's CPU work, not the card's. Measured 2026-11-27 with the
launcher's settings, on a warm cache (quick start, step 5):

| | Frame time |
|---|---|
| Menus, videos | 33.3 ms (the title's cap) |
| A standing open-world view, ~1.4k draws | 33.3 ms (at the cap) |
| The intro cutscene, steady part | ~38-40 ms |
| Open-world walk, 5-6k draws | 43-47 ms |
| Open-world walk, 7-10k draws | 55-60 ms |
| For comparison: codec-d's launcher set alone (release, 2026-11-26) | heavy views 84-93 ms (~11 fps), calm 53-60 ms |

## Why the 30-fps cap stays

The launcher leaves the title's own 30-fps cap on (`VICTORY_FRAME_INTERVAL_MS=33.333`),
although the layer can lift it (`=16.667` for 60). Three reasons:

- The frame time of this layer moves with the scene: 28 ms in a light view, 45-60 ms in a
  busy street. Under the cap every frame the layer finishes in time lands at an even
  33.3 ms, and only the heavy stretches show. Uncapped, the same session swings between
  28 and 60 ms from one second to the next; the average is no worse, the feel is much
  worse (tested 2026-11-27: the capped build was described as crisp, the uncapped one as
  unstable, with the same switches).
- Every measurement in this line's notes and tables was taken under the cap, so the
  cap is what makes them comparable from one build to the next.
- The goal of this line is a steady frame under 33 ms in heavy views. When the layer
  gets there, lifting the cap is one variable; until then it only exposes the swings.

To try 60 anyway: `$env:VICTORY_FRAME_INTERVAL_MS = '16.667'` before the launcher.
Light views then run above 30 fps; heavy views are what they were.

## What is known to be wrong

The open bugs are the [Bounties](#bounties) board; fixes for them are wanted (see
[CONTRIBUTING.md](CONTRIBUTING.md)). What a new player meets, in short:

- **The first session on a new cache** stutters, and objects drop in for a frame while
  their pipelines are made (quick start, step 5); a cold shader cache (no step 4) is
  black or very slow for minutes. After a driver update the pipeline cache is cold again.
- **A character's skin can show the wrong texture for a whole scene**: a striped
  wood-grain pattern or coloured noise over the face and neck, hair and clothes right
  ([BOUNTIES.md](BOUNTIES.md) #2, the first bounty now). Two cases with the same look are
  fixed by the launcher's set (`VICTORY_BAKE_ROOM=1`, `VICTORY_HELD_LEVELS_TILED=1`).
- **A rare one-frame flicker**: black on skin a few times in ten minutes outdoors, or grey on
  other materials (the cell's dirty window glass, a phone): a texture slot shown on its
  stand-in while a new texture's upload runs ([BOUNTIES.md](BOUNTIES.md) #1).
- **A 1-2 s stall at every world start and save load**, and the biggest hitches in the
  first 20 s after a load ([BOUNTIES.md](BOUNTIES.md) #7, #8).
- **Flat bright-green vehicles**, a few (two wave64 compute shaders without a wave32 form;
  their draws are dropped; #5).
- Some textures change after their upload unnoticed and are shown stale for a while (#3);
  faces that do not animate in some cutscenes (#4); banding indoors (#6); a rare crash when
  the window is closed (#9).
- **Memory:** about 21-22 GB private in the first minutes of a late save, growing to about
  28 GB over a long session as the card fills up to its keep line (the card's memory is
  mirrored in the process's commit); tight on a 32 GB PC without a paging file. On a 16 GB
  card the card can fill after a long time outdoors; textures that do not fit show black
  (faces, patches).

## Driver settings (NVIDIA app)

The profile the figures above were measured with, on Game Ready driver 621.40, set in
the NVIDIA app (Graphics).
One setting matters for the numbers: **Low Latency Mode off**. **Smooth Motion was off
for every figure in this README**: none of the frame rates here comes from the driver's
frame generation. It is an option for play on the cards and drivers that offer it (the
RTX 50 series), set for the program only, and never for measuring. Power Management
Mode and Resizable BAR are part of the tested profile but showed no measurable change
in the layer's copy timings.

**Program Settings:** add `target\release\victory.exe` as a program, then set:

| Setting | Value | Notes |
|---|---|---|
| Smooth Motion | Off for the figures; your choice for play | the driver's frame generation (RTX 50 series): play can feel smoother; it was off for every number in this README and must be off when measuring |
| Power Management Mode | Prefer maximum performance | tested profile; no measurable change |
| Resizable BAR | Enabled | tested profile; no measurable change. Needs Resizable BAR (Above 4G decoding) on in the motherboard's firmware |
| Image Scaling | Off | |
| RTX Dynamic Vibrance | Off | |
| Low Latency Mode | Global (Off) | left to the global setting |

(The NVIDIA app's Program Settings page for victory.exe, with the values listed above.)

**Global Settings:**

| Setting | Value | Notes |
|---|---|---|
| Low Latency Mode | **Off** | measured: with it on, the title's frame and the layer's run one after the other and the frame pins at 71.4 ms (about 14 fps) |
| Smooth Motion | Off | on globally, the driver forces Low Latency Mode to Ultra, with the same pin: turn it on per program only |
| Shader Cache | Size: Unlimited, Shader Compiler: Off | the title makes ~25,000 host pipelines; a capped cache evicts them and they are compiled again. Shader Compiler off as tested |
| Power Management Mode | Prefer maximum performance | tested profile; no measurable change |
| Vertical Sync | Use the 3D application setting | |
| Max Frame Rate | Off | |

(The NVIDIA app's Global Settings page, with the values listed above.)

## Shaders and pipelines

Two caches stand between a start and a smooth frame, both in the cache folder
(`%LOCALAPPDATA%\VIctory\cache-pareto` with the launcher):

- **Shaders** (the translator's output): `victory.exe translate <dump>\shaders.rpf
  --warm all --jobs <n>` translates every shader of the title (25,663 in 79 s on 16
  threads of the tested CPU; `--warm` alone defaults to 4 threads, 338 s). The
  cache's key is the translator's build plus every translator switch
  (`VICTORY_NAN_GUARD`, `VICTORY_WAVE_WIDE`, ... the list is in
  `crates/victory-gpu/src/shader_cache.rs`): change one, or build a translator change,
  and the whole cache is cold again. Both commands open the card first, as a start
  does, and translate for its wave size and view-heap limit, so their keys match the
  start's when the environment matches: run them through `Prebuild-Shaders.cmd`.
- **Pipelines** (the driver's compiled programs): made at first use while the title
  runs (the first session stutters; objects drop in a frame late), and kept in the
  pipeline library (saved every 20 s and at a normal quit) and the driver's own cache
  (set its size to Unlimited, see Driver settings). With `VICTORY_PIPELINE_BOOK=1` (the
  launcher sets it) every pipeline the title makes is written down;
  `victory.exe warm --used` then makes the ones earlier sessions drew with ahead of the
  next start (4,024 pipelines in 257 s on the tested PC). Each start also makes those
  it drew with last time while it loads.

When to build again: shaders after a translator change or a change of a translator
switch; pipelines after a session in new places, after a driver update and after any
shader rebuild. `Prebuild-Shaders.cmd` does both; what is done is skipped. Judge the
frame rate only on warm caches, a few minutes into an area.

## The launcher's switches

`Play-Victory.cmd` sets codec-d's pareto-residency set and, on top of it, the switches
in the quick start's table (step 3): each measured in paired A/Bs or whole-boot pairs
and soaked on the tested PC. Each is set only if not already set, so
`$env:VICTORY_<NAME> = '0'` (or the "Off" value in the table) before the launcher turns
one off for that start. The code's defaults are never changed for this: started on
its own, `victory.exe` is codec-d's code.

codec-d's set, unchanged: `VICTORY_AMBIENT_AIR=1.5`, `VICTORY_AMBIENT=0.8`,
`VICTORY_CACHE_DIR=%LOCALAPPDATA%\VIctory\cache-pareto`, `VICTORY_TEXTURE_NO_WAIT=1`,
`VICTORY_RELAY=2`, `VICTORY_RELAY_COPY=1`, `VICTORY_WIDE_BACK=1`, `VICTORY_CARD_REHASH_RUNS=1`,
`VICTORY_JOIN_COPIES=1`, `VICTORY_JOIN_PARTS=8`, `VICTORY_INDIRECT_WINDOW=1`,
`VICTORY_INDIRECT_BATCH=2`, `VICTORY_CARD_STEPS=2`, `VICTORY_MAP_THREADS=1`,
`VICTORY_CARD_AWAKE=1`, `VICTORY_SHOW_AFTER=1`, `VICTORY_THIN=1`, `VICTORY_UPLOAD_AHEAD=1`,
`VICTORY_LEVELS_ON_DEMAND=1`, `VICTORY_CARD_BUFFERS_MIN_KB=64`; and `VICTORY_LOG=warn`
unless `VICTORY_LOG` or `RUST_LOG` is set.

## All switches added here

The code reads 463 `VICTORY_*` variables: 342 come with codec-d's base and 121 were
added in this line; the launcher sets 63 of them. The table below covers the ones added
here (a row's parenthesis names the switches that only tune it), and the few of
codec-d's whose launcher value this line changed.

Off in the code unless the table says otherwise; "launcher" = turned on by
`Play-Victory.cmd`. In diagnostics builds most can be A/B'd in one run:
`VICTORY_AB=10,VICTORY_<NAME>` flips the switch every 10 s. Figures are from the PC
above, paired A/Bs in a standing scene or the intro cutscene unless noted. The reasons
are in [docs/findings-5060ti.md](docs/findings-5060ti.md) and in each switch's commit.

| Switch | Default | Measured effect | What |
|---|---|---|---|
| `VICTORY_DYNAMIC_WAIT=1` | off (launcher) | heavy views 84-93 -> 64-69 ms (release) | a list thread out of dynamic view slots waits for one landing instead of settling every flight under the submission lock |
| `VICTORY_CARD_TOUCHED=1` | off (launcher) | -1.1 ms (card copies 10.6 -> 8.8 ms) | card_dirty walks only the card copies touched since it last looked |
| `VICTORY_REFRESH_PIECES=4` | off (launcher) | about -1.5 ms (release A/B); -1.5..-2 ms, flush straggler bound -2.5..-2.9 ms (diagnostics) | the big descriptor heap's refresh cut into 4 MB pieces |
| `VICTORY_WC_NO_BACK=1` | off (launcher) | -4 ms; copies back from shader writes 30 -> 22 MB a frame | what shaders write into big copies of write-combined title memory (which the title's CPU does not read) stays on the card, not compared and merged back (from readmet3xt-lab/foxhound) |
| `VICTORY_WC_NO_BACK_MIN_KB=1024` | 1024 (launcher: 1024) | 0 (every copy) turns the picture dark | the smallest copy `WC_NO_BACK` leaves on the card: small results the title reads back, such as exposure, stay on the old path |
| `VICTORY_DEFAULT_WATCH=1` | off (launcher) | -2.6 ms (whole-boot pair); whole copies 4.6 -> 0 ms a frame | committed DEFAULT-heap buffers of 1 MiB and more get write-watched memory instead of the title allocator's |
| `VICTORY_DEFAULT_NO_BACK=1` | off (launcher) | -1.4 ms; copies back 21.8 -> 1 MB a frame; a standing open-world view 37.1 -> 33.4 ms | shader writes into those buffers stay on the card (needs `DEFAULT_WATCH`) |
| `VICTORY_LEVELS_ON_DEMAND_ENGAGE=1` | off (launcher) | card 14.9 -> 12.6 GB, refused texture passes 1,071 -> 55 | a levels-on-demand texture skips the texture pool, so tiled textures are really made |
| `VICTORY_BAKE_ROOM=1` (`VICTORY_BAKE_ROOM_MB`, 256) | off (launcher) | the intro cutscene's wrong face gone (two boots) | the texture pass before a decoration bake may go that far past the room line |
| `VICTORY_ACTIVATE_RAYS=1` | off (launcher) | violet curtains, plants and trees gone; cost within noise (pair 2026-11-28) | the screen probes' ray-activation program, left out without a ray-tracing structure before, is made again |
| `VICTORY_LOOKUP_UNLOCKED=1` | off (launcher) | first heap pass 1973 -> 815 ms (bench), 1414 -> 1187 (late save); the worst world-load freeze halves | title buffer copies made outside the buffer lock, marked under it |
| `VICTORY_NAN_GUARD=1` | off (launcher) | the black sun gone; ~0 ms | NaN and infinities guarded in float colour exports and typed stores (from codec-d's release 30e54b4); part of the shader cache's key |
| `VICTORY_KBM=1` (`VICTORY_MOUSE_SENSITIVITY`, 1.0) | off (launcher: off since 2026-11-27) | - | keyboard and mouse as a pad, added to any connected pad (from codec-d's release 30e54b4) |
| `VICTORY_LINE_EARLY=1` | off (launcher) | none alone | a submission joins the line at the end of its preparation |
| `VICTORY_SPLIT_LOCK=1` | off (launcher) | none alone | the submission lock in two (preparation / send) |
| `VICTORY_SENDER=1` | off (launcher) | -1.15 ms (needs the two above) | a thread of ours sends while the next submission is prepared |
| `VICTORY_SENDER_CARD=1` | off (launcher) | -1.6 ms (needs `SENDER`) | the card copies done on the sender |
| `VICTORY_THIN_HOLD=0` | (hold on) | - | turns the crash fix off: written-down lists hold no pipeline references |
| `VICTORY_WAVE_WIDE=last` | off (launcher) | 4 of the 6 refused wave64 compute programs translate (flat green vehicles fewer); no device loss in 7 boots; no frame cost measured | wave64 programs the 32-lane host refuses take the wave-wide form last; part of the shader cache's key |
| `VICTORY_FRAME_INTERVAL_MS=<ms>` (`VICTORY_TITLE_FPS`: the rate given to the title, by default the interval's; `off` leaves the title alone) | off (launcher: 33.333, the title's own cap) | 16.667: above 30 fps in light views, no cost in average frame time, worse pacing (see Why the 30-fps cap stays) | the title's own 30-fps cap patched (from codec-d's release 30e54b4); for when a frame is under 33 ms |
| `VICTORY_E5_TARGETS=r11g11b10` | off | +3 ms | R11G11B10_FLOAT in place of R16G16B16A16_FLOAT for the title's R9G9B9E5 targets (from codec-d's release 30e54b4); the candidate for the black-skin flicker |
| `VICTORY_LOOKUP_BATCH=1` | off | the world-start pass 3.3 -> 2.0 s, but shadow flicker after the start | buffer copies for the heap's views made outside the lock, made resident in batches |
| `VICTORY_LIMITED_RAM=1` | launcher | with the rows below: private 31 -> 26-27 GB steady, peaks under 29.5 GB; frame the same | the "32 GiB of RAM or less" settings on any machine (scratch spare, staging 128 MB a frame, idle timers 10 s, bury lag 16) |
| `VICTORY_SCRATCH_SPARE_MB=512` | launcher | with LIMITED_RAM alone the 128 MB spare made 120,000 upload buffers in 150 s; 512 MB keeps the peak gain without the churn | the most bytes of list scratch chunks kept while no list holds them |
| `VICTORY_POOL_SPARE=16`, `VICTORY_RIPE_BLOCKS=4`, `VICTORY_STAGING_KEPT=3` | launcher | card -0.9 GB, no frame cost | fewer empty texture-pool blocks kept on the card and fewer spare staging blocks |
| `VICTORY_READBACK_RING=1` | launcher | ~290 committed read-back buffers a second no longer made and freed; 62 buffers / 18 MB alive instead | texture read-back buffers pooled by size class (`VICTORY_READBACK_RING_MB`, 256) |
| `VICTORY_TEXTURE_STAGE_MS=10`, `VICTORY_TEXTURE_CATCHUP=0` | launcher | with the sender set: frames over 70 ms -17 %, over 100 ms -30 % (intro cutscene) | the texture side of the heap pass capped per frame, no catch-up burst |
| `VICTORY_RESIDENCY_BATCH=1` | launcher | frames over 70 ms -17 %; the world-start pass 2.8-3.2 -> 1.9-2.3 s | one MakeResident per batch of new title-buffer copies |
| `VICTORY_AMBIENT_SPECULAR=1`, `VICTORY_AMBIENT_DEPTH_CHECK=1` (`VICTORY_AMBIENT_LEFTOVER`; `VICTORY_AMBIENT_SPECULAR_ALPHA=1` takes transparent surfaces too, which darkened the water around a boat) | launcher | the rooms' flat fuzzy light; no frame cost measured | the indoor light's stand-in (from readmet3xt-lab/foxhound) |
| `VICTORY_AUDIO_STOP_ON_CLOSE=1` | launcher | no audio after a taskbar close | a WM_CLOSE ends the title like the close button |
| `VICTORY_OVERLAY_TEXT=<text>` | off | - | a text line at the top-left of the picture, for screenshots |
| `VICTORY_HITCH_LOG_MS=<n>` | off | - | diagnostics builds: one line per frame longer than n ms with what it was spent on |
| `VICTORY_SHARED_ALLOCATORS=1` (`VICTORY_ALLOCATOR_SLOT_LISTS`, 256 recordings before a slot is retired; `VICTORY_ALLOCATOR_SPARE`, 16 reset slots kept) | launcher (2026-11-28) | -1.4 to -1.9 GB private steady and peak (two pairs), 620-s soak clean | a pool of ~50 command allocators leased per submission; the saving is in the process heap, where the per-list allocators lived |
| `VICTORY_OVERLAY_STATS=1` (`VICTORY_OVERLAY_BOX=1`) | launcher (2026-11-28) | - | the live hardware line: fps/ms, RAM, VRAM, CPU, the layer's GPU-busy estimate; see-through letters, or a black box |
| `VICTORY_OVERLAY_RAM=resident` | launcher (2026-11-29) | - | the RAM figure = the working set instead of the committed private bytes (the committed figure carries the driver's mirror of the card's heaps: 21-28 GB where 18-19 GB are in memory) |
| `VICTORY_RESERVES_BY_BUDGET=1` | off | on a simulated 8 GB card the flat reserves made the texture queue refuse from 82 s (45 refusals, 416 passes made nothing, a face glitch); with the reserves at an 8 GB card's size none in 100 s and the picture the same (2026-11-29) | the render-target reserve becomes a fifth of the card's budget (768..3,072 MB: 16 GB 3,056 as today, 8 GB 1,638) and the pool's empty spare blocks at most a twentieth of the budget (16 GB 11, 8 GB 6); for cards under 16 GB |
| `VICTORY_CARD_BUDGET_MB=<n>`, `VICTORY_CARD_BALLAST_MB=<n>` | off (test tools) | - | a smaller card simulated on this one: the budget the rules see is at most n MB, and n MB of the card's memory is taken and held unused (with the cap, the ballast comes off the use the rules see) |
| `VICTORY_COMPARE_CUT=1`, `VICTORY_PIPELINE_CATCH=1`, `VICTORY_PAGE_NUMBERS_REUSE=1` | launcher (2026-11-28) | none (insurance; ideas from kelvaroq/fxceless #1407, fxceless #1353, avatarmanz #316, written anew) | a 32 MB+ CPU compare no longer skips its first thread's share; a panicking pipeline build is refused; physical page numbers reused before the title's 21 bits run out |
| `VICTORY_PLACED_SWEEP=1` (`_MS`) | off | card -0.2 GB, peak private -1.6 GB in a town walk (safe; small) | host copies of placed textures whose title memory the title gave up are let go after 30 s (the 2026-11-27 "crash" was a lock taken twice, fixed) |
| `VICTORY_PLACED_DIRECT=1`, `VICTORY_PLACED_FORWARD=1` | off: HARMFUL | the title crashed within 2 min in both A/Bs | constant views given this frame's bytes instead of the one-frame-late snapshot the title depends on; left in the tree as a record |
| `VICTORY_PIPELINE=1` | off | null (the lane waits for the longer sender instead) | the card-steps list of a submission finished on the sender thread |
| `VICTORY_FLUSH_TEXTURES_TOGETHER=1` | off | null in a town walk (fan-outs 29 -> 24 a frame, the wall unchanged) | a flush's texture refreshes in the same fan-out as its copies' |
| `VICTORY_PLACED_LANDED=1` | launcher (2026-11-28) | landing waits after refusals 3.7-4.9 -> 0.2-0.4 ms a frame in town; lane -1.4..-2.5 ms | the copy-only wait and a second plan; the copy's destination fills stay on the CPU with the title-memory write the two crashed fixes skipped |
| `VICTORY_STAGE_HELD=1` | launcher (2026-11-28; now `=2`) | two late-save pairs: private peak 29.4 -> 28.0 GB, 64 MB staging blocks made 318/289 -> 128/140; bench 75 hitches / 8.6 s against 89-99 / 10.4-13.0 | a texture made level by level is staged from the largest level the title holds (with the console's first block and the card's packed tail), not its whole chain with zeros; `=0` only counts (diagnostics line) |
| `VICTORY_STAGE_HELD=2` | launcher (2026-11-29; `=1` = the 2026-11-28 form) | bench pairs: hitch time beyond 36 ms 4.74 -> 4.36 s and 3.2 -> 2.5 s (52 -> 39 hitches), bake-sized uploads 770 -> 423 ms, bake submissions 0.41 -> 0.24 s; a late-save pair 44 -> 38; private and card unchanged; 0 guard lines; flash.py 0 whole-picture | a tiled texture's refresh (watch range, read, digest, fill), its upload's bytes and its flights' ranges take only the levels its views may show; the slots' recheck keeps the whole span, so a level that becomes the texture's own when a neighbour moves away is still seen; tiled reads were 89 % of the bench's texture bytes |
| `VICTORY_HELD_LEVELS_TILED=1` (`VICTORY_HELD_SLOTS_FOLLOW=0`: a replaced copy let go a second after, as at first) | launcher (2026-11-29) | late save at 150 s: private median 27.6 -> 21.4 GB, card 12.5 -> 7.5 GB; intro bench hitches 130 -> 63, 189 -> 92 (two pairs); a 600-s walk soak clean | beside levels on demand, a placed texture not made level by level is kept and uploaded from the first level its views show; copies make both sides whole first; a replaced copy is kept until the slots that showed it have moved (without that, a face drew another texture's bytes) |
| `VICTORY_RTV_RING=65536` | launcher (2026-11-29) | in town the rings went round every ~0.2 s at 1024, every 14-17 s at 65536; no cost measured | the slots of the host's rings of render target and depth views (1024 in the code), shared by every recording thread: a thread held up for a turn of the ring binds a view written again |
| `VICTORY_POOL_COMPACT=1` (`VICTORY_POOL_COMPACT_IDLE_MS`) | off: worse | texture blocks 139 -> 161, card +1.6 GB | sparse texture-pool blocks drained by letting their idle copies go; the copies came back in new blocks |
| `VICTORY_ROOM_REAL_GUARD=1` | off | never engaged at the 3,072 MB reserve; at 1,536 it refused copies that would only fill holes | the texture queue's room rule also says no within a block of 95 % of the card's budget by the system's own count |
| `VICTORY_STAGING_MOST=<n>` | off: worse for hitches | bench hitch time 13.0 -> 16.8 s | at most n staging blocks |
| `VICTORY_CARD_BALLAST_MB=<n>` | test tool | - | n MB of the card taken and held for the run, to run as on a smaller card |
| `VICTORY_POOL_CENSUS=1`, `VICTORY_MADE_BY=1`, `VICTORY_STAGING_REFS=1` | off (diagnostics) | - | every 10 s, what holds the texture pool's blocks; our upload, scratch and shared buffers by the line that asked for them; references held to staging blocks let go |
| `VICTORY_TABLE_TEMPLATE=1` | off | null in a town walk (1.5 % of tables templated: repeats are already de-duplicated within a recording) | a descriptor table's non-constant entries copied from a template in one call |
| `VICTORY_TARGETS_RESERVE_SETTLE=1` (`_MS`) | off | safe in a 20-min walk (GPU time flat), no gain where the card does not fill | the render-target reserve settles to what targets hold + 256 MiB after 20 s without growth (idea from the foxhound fork's 21b040d, written anew) |
| `VICTORY_PLACED_PROBE=1\|2`, `VICTORY_FILL_CENSUS=1`, `VICTORY_SPAN_CENSUS=1` | off (diagnostics builds) | - | the censuses that decided the 2026-11-28 work: which bytes a refused fill reads, how many fills repeat unchanged (5-9 %), how many flush items are knowable unchanged |
| `VICTORY_FLUSH_KNOWN=1` | off: null and not safe as written | a third of the flush's items dropped, the wall unchanged; 0.1-0.3 dropped items a frame would have copied bytes | a flush item whose range was refreshed earlier in the frame with no page written since is left out of the fan-out; kept as a record |
| `VICTORY_FLASH_TRIGGER=1` (`_D`, `_TILES`, `_MOST`, `_FOLDER`, `_AA`: how close the frame after a flash must come back, default 3) | off (diagnostics builds) | catches one-frame flicker without a key press: it found the black-skin flash ~3 times per 10-min walk | a thumbnail of each presented frame compared with its neighbours; a flash is logged with a before/flash/after picture and, with the frame recorder armed (`VICTORY_RECORD`, up to `VICTORY_RECORD_MOST` captures a run), recorded |
| `VICTORY_FLASH_SLOTS=1` | off (diagnostics builds) | names what moved at a flash | keeps the texture slots that went to a stand-in and the bake draws by frame; the flash trigger prints those of the frames around each flash (what ruled out the stand-ins and the bake for Bounty #1) |
| `VICTORY_PIX_CAPTURE=1` (`VICTORY_PIX_DLL`, `_DIR`, `_MOST`) | off (diagnostics builds) | a full PIX capture of the frame after a flash, by itself | loads PIX's GPU capturer at start and asks it for the next frame at a flash; the write freezes the game for seconds (the title's watchdog once ended the run): capture sessions only |
| `VICTORY_LOG_FILE=<path>`, `VICTORY_ENV_FILE=<path>` | unset | - | the log to a file as well as standard error; a file of NAME=value lines set into the environment at start (for launchers that take one variable per row, PIX's) |
| `VICTORY_LATENCY_PROBE=1` | off (diagnostics builds) | input to present 26-30 ms at the 30-fps cap, the layer's own share ~1 ms | per-frame latency stamps on the present path |
| `VICTORY_SCRATCH_CARD=1` | off | null in a town walk (the per-fill slot work became per-fill copy records at the same cost) | the card writes each constant-view fill straight into the scratch place its slot shows |
| `VICTORY_TABLE_CENSUS=1` | off (diagnostics builds) | 4.2 % of descriptor tables carry no constant view, 0.2 % repeat across lists in a frame: sharing tables between lists is not worth building | a census of the descriptor tables made per frame |
| `VICTORY_SLOW_LIST_CALM=1` | off | fewer slow verdicts in a cold-library storm, but more hitches in two warm pairs | the slow-pipeline list written only from calm compiles; `warm` writes none unless `--slow-list` |
| `VICTORY_HEAP_SYNC_CARD=1`, `VICTORY_EARLY_VIEW_PASS=1`, `VICTORY_JOIN_PAST_LOOK=1` | off | null or untested in pairs (2026-11-27) | hitch levers kept as switches |
| `VICTORY_EARLY_VIEW_SLOTS=1` | off | does not engage on a world load (the menu's heap pass every frame keeps the early pass off) | with `EARLY_VIEW_PASS`, the early pass also makes the host slots of the biggest view heap's buffer views |
| `VICTORY_STAGING_CAP_OWN=1` | launcher | fewer 64 MB staging blocks made again in texture bursts | the staging pool's spare limit follows `VICTORY_STAGING_KEPT` and the PC's memory, not the card's 85 % rule |
| `VICTORY_LAZY_HOST=1` | off | no memory gain (the title resets its lists every frame); -5 ms steady in one pair but a 3-s window at the world start | a title list gives its host list up at submission and takes one at its next Reset; `VICTORY_IDLE_LISTS` = the idle pool's size (512) |
| `VICTORY_UPLOAD_CENSUS=1` | off (diagnostics builds) | the memory block gets a line of upload memory by owner and the upload buffers made by size class | how the memory owners above were found |
| `VICTORY_HEAP_PASS_THREAD=1` | off | no gain | the heap pass's texture side on a thread of ours |
| `VICTORY_RECORD_FAST=1`, `VICTORY_RECORD_CACHE=1` | off | none (-0.3 / +0.3 ms) | the heaps' records round without the heap-wide locks / with a view cache |
| `VICTORY_LANE_CORE=<n>` | unset | +4 ms (harmful) | the submitting thread alone on one core |
| `VICTORY_LIBRARY_SAVE_SECS=<n>`, `VICTORY_LIBRARY_SAVE_AT_QUIT=1` | every 20 s | - | the pipeline library's save spaced out, or at the end only |
| `VICTORY_MEM_CENSUS=1` | off | (a diagnostic) | a line of the memory copied whole for want of a write watch, by allocation; release builds too |
| `VICTORY_RETIRE_BATCH=1` | off | null in a town walk | descriptor slots let go during a part's work retired under one lock at its end, not one lock per slot |
| `VICTORY_MADE_SPREAD=1` | off | null (first heap pass 1154 vs 1013 ms, late-save pair) | a heap slot's lock picked by its number mixed, not by its number modulo the locks |
| `VICTORY_CB_INPLACE=1` (`VICTORY_CB_BIAS=1` for views not on a 256-byte boundary; part of the shader cache's key) | off | 85-87 % of constant views read in place; the submitting thread's planning -5 ms in a town walk, the frame unchanged there; pictures equal in a shot pair | a descriptor table's constant view is made over the host copy of title memory itself instead of a snapshot filled into scratch |
| `VICTORY_CB_COMPARE=<n>` | off (diagnostics builds) | - | n constant views a frame compared: the title's bytes at recording and at submission against the host copy's at the draw (what decided `CB_INPLACE`) |
| `VICTORY_COPY_POOL=1` | off: little gain | the texture pool's allocations measured 310 -> 6 us each; late save (2026-11-29): MakeResident calls 20,287 -> 18,731, private +0.8 GB, card +0.56 GB | the host copies of title buffers made in batches are cut from 64 MiB placed heaps instead of two committed resources each |
| `VICTORY_SKIP_CASCADES=<n>` | off | card -2.9 ms per 1,000 skipped draws, frame unchanged (the submitting thread sets it); far shadows lost | the draws into the n far rows of the sun's shadow-cascade atlas are left out |
| `VICTORY_LIBRARY_SAMPLER_ORDER=1` | off: harmful as written | a second run still remade every pipeline with static samplers | the static samplers of earlier runs made first, in one kept order, and the library's names say where a pipeline's samplers sit in it |
| `VICTORY_EMPTY_RAYS=1` | off (a diagnostic; part of the shader cache's key) | the water rectangles unchanged: rays are not their cause | every ray-tracing node test answers as for an empty structure, so every ray misses |
| `VICTORY_WAVE_LOCAL_OFF=<digest prefixes>` (`VICTORY_WAVE_WHY=1` prints each program's digest) | unset (a diagnostic; part of the shader cache's key) | the water rectangles unchanged for the water's tile programs | the named programs do not take the local-wave forms of the wave64 lowering |
| `VICTORY_WAVE_SKIPS_OFF=<digest prefixes>` (`VICTORY_WAVE_WHY=1` prints each program's digest) | unset in the code; `f5d10cde,24126c14` in the launcher (part of the shader cache's key) | the open-water rectangles gone with `f5d10cde`, the waterline flicker with `24126c14` | the named programs do not take the wave64 forms without skips (plain or deep), here or as bases of the last resort; they take the other forms or are refused |
| `VICTORY_PASS_CENSUS=1` | off (diagnostics builds) | - | every 60 frames, the draws and dispatches by pipeline and by what they draw into: which passes the picture could do without |
| `VICTORY_SLOW_LIST_MS=<ms>` | off (diagnostics builds) | - | a title list whose translation took that long is logged with where its thread's time went |
| `VICTORY_JOIN_LOG=1` | off (diagnostics builds) | - | a "joins of submissions" line: where each join of submissions ended, and why |
| `VICTORY_LANE_SPIN_US=<us>` | off (diagnostics builds) | - | the submitting thread spins that long per submission, so an A/B gives the frame's slope against that thread |
| `VICTORY_TIMER_LOG=1` | off | - | the title's timers against the wall clock once a second, and the frame pacing every 5 s |
| `VICTORY_REPLAY_TRACE=1` | off | - | the frame replay tool prints what its loader makes and uploads |

Diagnostics builds only (`--features diagnostics`): the flush line (the refreshes'
fan-outs and their straggler), the lock-waits line (the write journal's and the
guards' holders), `VICTORY_REFRESH_HIST=1` (where in a big copy the refreshed pages
lie), the card-copies split on the preparing line, the submitting thread's idle split
and the heaps' records split, the pipelines left out on purpose named as such, and
`VICTORY_AB` for `VICTORY_WIDE_SPIN`. Release builds are unchanged by them.

## How it works, and the findings

- [docs/findings-5060ti.md](docs/findings-5060ti.md): the measurements behind this
  line's switches, on the PC above.
- [docs/architecture.md](docs/architecture.md): the layer's parts.
- [docs/findings.md](docs/findings.md): the earlier forks' measurements.
- [docs/fork-ray-tracing.md](docs/fork-ray-tracing.md): the title's ray tracing.
- [docs/replay.md](docs/replay.md): recording a frame and running it again.
- [docs/README-cool_fox.md](docs/README-cool_fox.md): codec-d/cool_fox's README at
  f4b48ad, as it was but for the title's name (its setup steps are codec-d's and the AMD fork's; for this line,
  follow the quick start above), and
  [docs/README-fxceless.md](docs/README-fxceless.md): upstream's commands and
  debugging switches.

## Assets

Nothing from the title is in this repository or its history, and nothing may be
added: no game files, dumps, shader dumps, captures, logs, caches, saves or
screenshots of the title. There are no images and no binary files in the tree. Data lives outside the
checkout (`victory.toml`, `VICTORY_CACHE_DIR`). `cargo xtask policy` (also the
pre-commit hook in `.githooks/`, `cargo xtask install-hooks`) checks it; the rules are
in [docs/asset-policy.md](docs/asset-policy.md).

## Credits

- **[VIctory](https://github.com/Marvisak/VIctory)** by Marvisak and its
  contributors: the layer itself (the loader, the runtime services, the Direct3D 12
  back end and the shader recompiler).
- **[codec-d/cool_fox](https://github.com/codec-d/cool_fox)**: the base of this line
  (f4b48ad) and its launcher's switch set. Ported from its release 30e54b4:
  `VICTORY_FRAME_INTERVAL_MS`, `VICTORY_KBM` (keyboard and mouse), and Neptune-VE's
  `VICTORY_NAN_GUARD` and `VICTORY_E5_TARGETS`.
- **[readmet3xt-lab/foxhound](https://github.com/readmet3xt-lab/foxhound)**:
  `VICTORY_WC_NO_BACK` and `VICTORY_WC_NO_BACK_MIN_KB` (50c15a1, 2f81d0c), and
  the reflections and depth
  fixes behind `VICTORY_AMBIENT_SPECULAR` and `VICTORY_AMBIENT_DEPTH_CHECK` (56dba41,
  f89b79d, bda6e59, 9b91d27, d226814).
- **[RyanLockwoood/VIctory-cool_fox-LockWood](https://github.com/RyanLockwoood/VIctory-cool_fox-LockWood)**:
  its bug journal's measurements (renderer ports 1 and 5 do not engage in Series S mode;
  `GUARD_REST` and `GUARDS_SPIN` without a frame-rate gain), which spared this line those
  dead ends.
- **[DexNom/VIctory](https://github.com/DexNom/VIctory)** PR #40 (notquiteog): the
  idea of `VICTORY_WAVE_WIDE=last`, not its patch.
- The forks and people credited in codec-d's README
  ([docs/README-cool_fox.md](docs/README-cool_fox.md)).
- Ported pieces name their source commit and author where they are used. This line's changes were made
  with [Claude Code](https://claude.com/claude-code).

## License

GPL-3.0-or-later, as VIctory. See [LICENSE](LICENSE); the one file that is not
covered is named in [docs/asset-policy.md](docs/asset-policy.md).
