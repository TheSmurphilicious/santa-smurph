# Setup in full

The long form of the [README](../README.md)'s quick start. The launcher's switch table (step 3) is in [switches.md](switches.md#what-the-launcher-turns-on).

There is no ready-made download: you build the program, build the title's shaders
once, and start the title through the launcher `Play-Victory.cmd`. The first session
runs rough while the pipelines are made (step 5); after a short "soak" it settles.

**What this line works on.** Frame time, hitches, and the RAM / VRAM use of the layer
on the PC below, without DLSS, frame generation or ray tracing, with the title's own
frame cap set to 60 (see [The cap is 60](tested-on.md#the-cap-is-60)). Picture bugs
are taken when a measured, switch-guarded change fixes one at no frame cost (so far: the
black sun, the intro cutscene's wrong face, the violet plants and curtains, the open-water
rectangles, the indoor light's stand-in) and otherwise go on the [Bounties](../BOUNTIES.md)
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
  [Tested on](tested-on.md#tested-on) and [Driver settings](driver-settings.md#driver-settings-nvidia-app)).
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
- Every figure in these pages was measured with the driver's Smooth Motion (frame
  generation) off and Low Latency Mode off, on driver 621.40. Smooth Motion is your choice
  for play on an RTX 50-series card, set per program; it is never used for measuring here.
- Saves, settings, `keys.txt` and `crashes.log` are kept in
  `%LOCALAPPDATA%\victory\data`; the built shaders and pipelines in
  `%LOCALAPPDATA%\VIctory\cache-pareto` (`VICTORY_CACHE_DIR` changes it, for the
  launcher and the prebuild alike).
- The launcher runs the title as **Xbox Series S** and keeps any variable you set
  before it.
