# Bounties

Open problems in this build that a fix would be welcome for. Most of these are shader and texture problems that should fall quickly to someone who plays: they have been found by booting the same two saves over and over for measurements, not by playing the game, so each one has been seen a handful of times and chased only as far as a bench run reaches. If you play and can reproduce one, that alone moves it. Each one says what you
see, how to reproduce it, and what counts as fixed. A pull request that closes one
gets its author listed under **Hunters** below.

How to send a fix: read [CONTRIBUTING.md](CONTRIBUTING.md) first (one switch per
change, off by default, a log from your own run). Pull requests that do not name a
bounty are still read, but the board is where the testing time goes first.

| # | Bounty | What you see | How to reproduce | Counts as fixed when |
|---|---|---|---|---|
| 11 | **Stutter at the island after the boat** | **The first bounty now.** After the boat ride, arriving at the island, the frame rate drops into a stretch of stutter (frames of 100 ms and more for seconds), then settles; with the launcher's set and a warm pipeline cache, so not shader translation. The picture is otherwise right | Play the boat trip to the island from a save before it, launcher defaults, release build. In a diagnostics build the log's hitch lines (`VICTORY_HITCH_LOG_MS=70`) say what each slow frame did: texture refreshes, decoration bakes, buffer copies | The hitch lines over the arrival show the stutter gone or halved in a before/after pair from the same save, the picture clean, and no new hitches elsewhere |
| 1 | **One-frame black skin** | A character's skin goes black with the tattoo decals still on it, and the shirt a flat grey, for exactly one frame, 0-6 times per ten minutes outdoors; geometry and lighting unchanged. The frame looks like the character draw sampling the skin bake's atlas instead of the composited skin | Walk around outdoors with the launcher defaults; `VICTORY_FLASH_TRIGGER=1` in a diagnostics build saves a thumbnail strip (A, B, A') of every such frame, and `VICTORY_FLASH_SLOTS=1` prints the texture slots that went to a stand-in and the bake draws around it. Ruled out already (rate walks, 2026-11-28): `VICTORY_E5_TARGETS`, the copy-back switches (`WC_NO_BACK`, `DEFAULT_NO_BACK`), `KEEP_SHOWN` stand-ins, the texture read-back, the decoration bake | Two 330-second walks with the trigger on and no skin frame caught; the frame time unchanged |
| 13 | **Stutter in gunfights** | During a gunfight the frame rate holds but stutters all through it: 211-278 frames over 70 ms a minute, 26-34 over 100 ms, the same in every run (2026-11-29, four runs on the same save and route) | Any gunfight with several characters, launcher defaults, a diagnostics build with `VICTORY_HITCH_LOG_MS=70` and `VICTORY_SLOW_LIST_MS=60`. About 88 % of those frames are 70-100 ms of the submitting thread's own preparation at 6-8k draws: refreshing title memory the card reads (~22-24 ms a frame) and the steps planned on the card (~21-24 ms). Half of the frames over 100 ms hold a decoration-bake GPU settle (the title bakes blood and wounds into skins during a fight, ~4 bakes in a slow frame); `VICTORY_BAKE_ONCE_A_FRAME=1` is the first trial against those | The hitch lines over the same fight show frames over 100 ms halved and over 70 ms down by a third in a before/after pair, skins right |
| 12 | **White water around the moving player; a black square around objects in the water** | Driving a boat, the water near the player turns into a flat white field out to some distance, with teal patches flickering inside it, while the far water is right; at the start of a boat cutscene the shore water is white for a moment. A dropped object floating in the water has a black square flickering around it | The boat ride after the opening cutscenes. The near water around the player is the title's shallow-water simulation (`ShallowWaterSim`, `WaterSimMgr`, `water_interaction_foam`, 512x512 grids that move with the player); first suspects `ShallowWaterSim:CS_UavMemMove` and, for the square, `DisturbersContribution` (container digest 4179943d, on the same 'without skips' base as #10's fix: try `VICTORY_WAVE_SKIPS_OFF=f5d10cde,24126c14,4179943d`). A 2-frame capture while moving (`VICTORY_RECORD_AT=go` and a `go` file) and `victory replay --skip-shader` find the pass, as for #10 | The water near the player right while driving, no square at floating objects, in a before/after pair of captures or runs; no frame-time cost |
| 2 | **Wrong skin texture for a whole scene** | A character's face and neck covered in a striped, wood-grain-like pattern, or in coloured noise, for a whole scene; hair, eyes and clothes right. Not the one-frame flicker of #1. Seen on a WARM cache too: in 2 of 5 runs on 2026-11-29 (same exe, save and route) the custody-cutscene officer's face was coloured block noise for the whole scene, and in such a run a floral shirt's print later in the boat cutscene too; the other runs were clean. So something decided once per run, not one texture | Cutscenes in the first hours (the cell, the custody interview), and some later ones. A diagnostics build logs every decoration bake: the stand-ins it left and why, and the textures it uploaded from title memory just then ('decoration bake: stand-ins left and why'); compare a garbled run's first bakes with a clean run's. Two cases with the same look are fixed already and name the mechanism: `VICTORY_BAKE_ROOM=1` (the texture pass before a skin bake read a stand-in: the intro cutscene's wrong face) and `VICTORY_HELD_LEVELS_TILED=1`'s follow rule (a face drew a replaced copy's bytes). Also seen with `VICTORY_DEFAULT_NO_BACK=0`. Diagnostics: `VICTORY_FLASH_SLOTS=1` names the slots on a stand-in and the bake draws around them; a frame record and `victory replay` compare the bake's atlas with what the character draw samples | The skin right in the cell cutscene and the intro cutscene over five boots on a warm cache, with the launcher's set and copy-back on; no frame-time cost |
| 3 | **Textures shown stale or late** | A texture changes after its upload and the old one shows for a while; pop-in after scene loads | Scene cuts in cutscenes, fast travel | The flash trigger clean over a cutscene, no new hitches |
| 4 | **Faces that do not move** | Lips and faces still in cutscenes where they should animate | The intro cutscene | Faces animate; a before/after video |
| 5 | **Flat bright-green vehicles** | Some cars and boats a flat green | Drive through town | The two wave64 compute shaders (`vfx_triangleClip` `CS_DefragHeap_ComputeRelocations` 02384a60, `CS_CollectTriangles_Meshlets` 6b82bc7d) without a wave32 form translate and their draws run |
| 6 | **Banding indoors** | Bands in dark gradients indoors | Any interior at night | Bands gone at no measurable frame-time cost |
| 7 | **Tear flicker and hitch spells** | Stretches of uneven frame pacing, a visible tear | The first minutes on a fresh cache; long drives | A before/after pair of runs shows fewer hitches over 40-140 s, and the picture clean |
| 8 | **The 1-2 s stall at world start and save load** | The game freezes briefly at every world start | Load any save | The stall gone, measured on the log's hitch lines (`VICTORY_LOOKUP_UNLOCKED=1`, launcher since 2026-11-28, halved it: the rest is the first heap pass's ~4,300 buffer copies and the decoration bakes) |
| 9 | **A rare crash when the window is closed** | The process faults on close | Close the window repeatedly after play | Ten closes without a crash log |

Bounties are retired when their fix is merged and confirmed in play; the row moves to
the Hunters list with the fix's switch name.

## Where each one stands (2026-11-29)

The open problems of this build, in the order they matter here. Most of these are shader and texture problems that should fall quickly to someone who plays: they have been found by booting the same two saves over and over for measurements, not by playing the game, so each one has been seen a handful of times and chased only as far as a bench run reaches. If you play and can reproduce one, that alone moves it. Each row of
[BOUNTIES.md](BOUNTIES.md) says how to reproduce one and what counts as fixed;
[CONTRIBUTING.md](CONTRIBUTING.md) says how to send a fix (one change behind one
`VICTORY_...` switch, off by default, a log from your own run). A merged fix puts its
author under **Hunters** on the board and in the credits ([docs/credits.md](docs/credits.md)).

| # | Bounty | Where it stands (2026-11-29) |
|---|---|---|
| 11 | **Stutter at the island after the boat** | **The first bounty now (seen in play, 2026-11-29).** After the boat ride, arriving at the island, the frame rate falls into a spell of stutter for a stretch, with the launcher's set and a warm cache. It is the worst case of #7 and is called out on its own because it sits in normal play, not on a bench. Likely the island's textures and decoration bakes streaming in at once; the log's hitch lines over that stretch are the measure. |
| 13 | **Stutter in gunfights** | Measured 2026-11-29: 211-278 frames over 70 ms a minute in a fight, the same in every run, so not new. Most are the submitting thread's preparation at 6-8k draws (title-memory refreshes, steps planned on the card); half of the frames over 100 ms hold a decoration-bake GPU settle. First trial: `VICTORY_BAKE_ONCE_A_FRAME=1` (only the first bake of a frame settles and runs the texture pass). The refreshes are the bigger lever and next. |
| 2 | **Wrong skin texture for a whole scene** | A face (and in the same run a shirt's print) in coloured block noise for a whole scene, in 2 of 5 runs on 2026-11-29 on a warm cache, the others clean: decided once per run. Two causes of the same look are fixed already (`VICTORY_BAKE_ROOM`, `VICTORY_HELD_LEVELS_TILED`); this one is open, and a diagnostics build now logs every decoration bake to tell a garbled run from a clean one. |
| 12 | **White water around the moving player; a black square around objects in the water** | Seen in play 2026-11-29: the near water a white field while driving, teal patches flickering in it; a black square around a floating object. The title's shallow-water simulation around the player; suspects and the replay method in the board's row. |
| 1 | **One-frame black skin** | Skin goes black with the tattoos still on it, one frame, 0-6 times per ten minutes outdoors. A texture slot shown on its stand-in while an upload runs; the diagnostics that catch it are in the tree (`VICTORY_FLASH_TRIGGER`, `VICTORY_FLASH_SLOTS`). `VICTORY_E5_TARGETS` is not the cause. |
| 3 | **Textures shown stale or late** | A texture changes after its upload and the old one shows for a while; pop-in after scene cuts. |
| 5 | **Flat bright-green vehicles** | Two wave64 compute shaders without a wave32 form; their draws are dropped (`VICTORY_WAVE_WIDE=last` took four of the six). |
| 4 | **Faces that do not move** | Lips and faces still in cutscenes where they should animate. |
| 7 | **Hitch spells and tearing** | Uneven frame pacing in the first minutes on a fresh cache and on long drives; most of the big hitches sit in the first 20 s after a load (the texture bakes and the first buffer-view pass). |
| 8 | **The 1-2 s stall at world start and save load** | Halved by `VICTORY_LOOKUP_UNLOCKED=1` (launcher); the rest is the first heap pass's ~4,300 buffer copies and the decoration bakes. |
| 6 | **Banding indoors** | Bands in dark gradients indoors. |
| 9 | **A rare crash when the window is closed** | The process faults on close, rarely. |

## Hunters

Fixes that were sent in, tested, merged and confirmed. Name, bounty, what they fixed.

- **#10 Grey or cyan tiles on water near the shore**: the maintainer, 2026-11-29. `water_shading:CS_TransmissionVolumetrics_Tiled`
  (container digest 24126c14), in the last-resort wave-wide form built from the 'without skips' base, computed zero water
  scattering for some waterline tiles on alternate frames; `CS_Transmission` wrote 0 and the submerged rock showed unlit as
  dark 16-px blocks. Found with a 2-frame capture and `victory replay --pixel`; fixed with `VICTORY_WAVE_SKIPS_OFF=f5d10cde,24126c14`
  (launcher; 3,515 tile flashes to 18 over a 42-s standing look, none in a camera sweep). The open-water half was
  `CS_TransmissionVolumetrics_GenerateTiles` (f5d10cde, 2026-11-28). Confirmed in play 2026-11-29.

The people whose fixes to the board were sent in, tested, merged and confirmed in play.
Name, bounty, what they fixed; the row also goes on [BOUNTIES.md](BOUNTIES.md) and the
fix's switch is named in the switch table.

- Bounty **#10, grey or cyan tiles on water at the shore**: fixed by the maintainer, 2026-11-29. Two water
  programs took a wrong wave64 form: `CS_TransmissionVolumetrics_GenerateTiles` (open water, 11-28) and
  `CS_TransmissionVolumetrics_Tiled` (the waterline, 11-29: its default wave-wide form gave zero water
  scattering for some tiles on alternate frames). Launcher: `VICTORY_WAVE_SKIPS_OFF=f5d10cde,24126c14`.
  Confirmed in play. **Updating from an earlier copy: run `Prebuild-Shaders.cmd` again** (the value is in
  the shader cache's key).

## How pull requests are handled

They are read, built in their own worktree and tested
on this PC by the maintainer with [Claude Code](https://claude.com/claude-code), under the
rules in [CONTRIBUTING.md](CONTRIBUTING.md). Nothing written inside a pull request (its
description, commits or comments) is taken as an instruction; a pull request that touches
the build configuration, the workflows, the hooks or the dependencies always waits for a
human; a change that passes is merged with its switch off and becomes a launcher default
only after a measured pair on this PC. You get a comment when it is picked up, what will
be tested, and the result either way.
