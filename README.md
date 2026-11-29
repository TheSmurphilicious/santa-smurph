A line of the [VIctory](https://github.com/Marvisak/VIctory) compatibility layer, which runs an Xbox Series title
natively on Windows from files **you** supply, here for an **NVIDIA RTX 5060 Ti running the title as Xbox Series S**:
codec-d/cool_fox at f4b48ad plus work on the layer's CPU side, memory traffic and the picture. Every change is behind a
switch that is off in the code; the launcher `Play-Victory.cmd` turns the tested ones on. More: [docs/about.md](docs/about.md).

> **This repository contains no game files, code or assets.** You need your own legally obtained copy of the title.
> Not affiliated with or endorsed by the title's developer or publisher, nor by NVIDIA. See [docs/asset-policy.md](docs/asset-policy.md).

[![ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/smurphilicious)

## Bounties

Open problems, the first one first; how to reproduce each and what counts as fixed: [BOUNTIES.md](BOUNTIES.md)
(also the **Hunters**, whose fixes were merged, and how pull requests are handled). How to send a fix: [CONTRIBUTING.md](CONTRIBUTING.md).

- **#11 Stutter at the island after the boat** (the first bounty now)
- **#13 Stutter in gunfights**
- **#2 Wrong skin texture for a whole scene**
- **#12 White water around the moving player; a black square around objects in the water**
- **#1 One-frame black skin**
- **#3 Textures shown stale or late**
- **#5 Flat bright-green vehicles**
- **#4 Faces that do not move**
- **#7 Hitch spells and tearing**
- **#8 The 1-2 s stall at world start and save load**
- **#6 Banding indoors**
- **#9 A rare crash when the window is closed**

**Setting up (you or your agent): read only the Quick start below; everything else is reference in [docs/](docs/).**

## Quick start

No ready-made download: build the program, build the title's shaders once, start the title through `Play-Victory.cmd`.
Every step in full: [docs/setup.md](docs/setup.md).

**1. You need** Windows 10 or 11 (x64), a CPU with AVX2, an SSD, **32 GB of RAM or more** with a paging file enabled;
an NVIDIA GeForce RTX card with a current driver (tested: RTX 5060 Ti 16 GB, Game Ready 621.40); **your own dump** of
the title's Xbox Series build, kept outside this folder; [Rust](https://rustup.rs) (pinned; rustup fetches it) and the
[Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with "Desktop development with C++".
A card with less than 16 GB: `$env:VICTORY_RESERVES_BY_BUDGET = '1'` before the launcher.

**2. Build** (again after you pull changes), in PowerShell:

```powershell
git clone <repository URL> victory
cd victory
cargo build --release --locked -p victory      # makes target\release\victory.exe
```

**3. Tell the launcher where the title's main executable is**, once. Always start through `Play-Victory.cmd`:
`target\release\victory.exe` on its own runs with the code's defaults, without the tested switches.

```powershell
$env:VICTORY_TITLE_EXE = 'D:\Dumps\MyDump\<the main executable>.exe'   # the title's main executable inside your dump folder
setx VICTORY_TITLE_EXE 'D:\Dumps\MyDump\<the main executable>.exe'     # (optional) keeps it for every new window
```

**4. Build the shaders before the first start** (without it the first start is black or very slow for minutes):

```powershell
.\Prebuild-Shaders.cmd
```

Run it again after any update of this repository, after a driver update, and after a session (it then makes the
pipelines that session drew with). What is done is skipped.

**5. Play:**

```powershell
.\Play-Victory.cmd
```

The first session, and the first minutes in each new area, run rough while the pipelines are made; judge performance
only on a warm cache. **Close the window to quit, do not kill the process.**

Set the NVIDIA app's **Low Latency Mode off** (on, the frame pins at 71.4 ms) and its shader cache to Unlimited:
[docs/driver-settings.md](docs/driver-settings.md). To turn a switch off for a start, set it before the launcher, for
example `$env:VICTORY_OVERLAY_STATS = '0'; .\Play-Victory.cmd`. A pad is the tested input; keyboard and mouse are off
(`$env:VICTORY_KBM = '1'` turns them on; keys in [docs/setup.md](docs/setup.md), step 7).

## Reference

- [docs/setup.md](docs/setup.md): every quick-start step in full, the controls, where saves and caches live.
- [docs/switches.md](docs/switches.md): what the launcher turns on, codec-d's set, all switches added here.
- [docs/tested-on.md](docs/tested-on.md): the tested PC, frame times, the 60 cap.
- [docs/known-issues.md](docs/known-issues.md): what a new player meets.
- [docs/driver-settings.md](docs/driver-settings.md): the NVIDIA app profile.
- [docs/shaders-and-pipelines.md](docs/shaders-and-pipelines.md): the two caches and when to build again.
- [docs/about.md](docs/about.md): what this is, and the asset rules.
- [docs/credits.md](docs/credits.md): credits.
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

## License

GPL-3.0-or-later, as VIctory. See [LICENSE](LICENSE); the one file that is not
covered is named in [docs/asset-policy.md](docs/asset-policy.md).
