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
| 2 | **Wrong skin texture for a whole scene** | A character's face and neck covered in a striped, wood-grain-like pattern, or in coloured noise, for a whole scene; hair, eyes and clothes right. Not the one-frame flicker of #1. Seen again 2026-11-29 in the cell cutscene with the launcher's set, on a cold pipeline cache right after a driver reinstall; whether it shows on a warm cache is being checked | Cutscenes in the first hours (the cell), and some later ones. Two cases with the same look are fixed already and name the mechanism: `VICTORY_BAKE_ROOM=1` (the texture pass before a skin bake read a stand-in: the intro cutscene's wrong face) and `VICTORY_HELD_LEVELS_TILED=1`'s follow rule (a face drew a replaced copy's bytes). Also seen with `VICTORY_DEFAULT_NO_BACK=0`. Diagnostics: `VICTORY_FLASH_SLOTS=1` names the slots on a stand-in and the bake draws around them; a frame record and `victory replay` compare the bake's atlas with what the character draw samples | The skin right in the cell cutscene and the intro cutscene over five boots on a warm cache, with the launcher's set and copy-back on; no frame-time cost |
| 3 | **Textures shown stale or late** | A texture changes after its upload and the old one shows for a while; pop-in after scene loads | Scene cuts in cutscenes, fast travel | The flash trigger clean over a cutscene, no new hitches |
| 4 | **Faces that do not move** | Lips and faces still in cutscenes where they should animate | The intro cutscene | Faces animate; a before/after video |
| 5 | **Flat bright-green vehicles** | Some cars and boats a flat green | Drive through town | The two wave64 compute shaders (`vfx_triangleClip` `CS_DefragHeap_ComputeRelocations` 02384a60, `CS_CollectTriangles_Meshlets` 6b82bc7d) without a wave32 form translate and their draws run |
| 6 | **Banding indoors** | Bands in dark gradients indoors | Any interior at night | Bands gone at no measurable frame-time cost |
| 7 | **Tear flicker and hitch spells** | Stretches of uneven frame pacing, a visible tear | The first minutes on a fresh cache; long drives | A before/after pair of runs shows fewer hitches over 40-140 s, and the picture clean |
| 8 | **The 1-2 s stall at world start and save load** | The game freezes briefly at every world start | Load any save | The stall gone, measured on the log's hitch lines (`VICTORY_LOOKUP_UNLOCKED=1`, launcher since 2026-11-28, halved it: the rest is the first heap pass's ~4,300 buffer copies and the decoration bakes) |
| 9 | **A rare crash when the window is closed** | The process faults on close | Close the window repeatedly after play | Ten closes without a crash log |
| 10 | **Grey or cyan tiles on water near the shore** | Flat grey or cyan 16x16-pixel tiles (of the 1280x720 internal picture) flickering on water at the islands' waterline, where rock sits under the water surface | Any late-game save looking over the sea at an island, 60 s in. The OPEN-WATER rectangles are FIXED (2026-11-28, `VICTORY_WAVE_SKIPS_OFF=f5d10cde`: `water_shading:CS_TransmissionVolumetrics_GenerateTiles` lost transmission tiles in the wave64 form without skips; found with `victory replay --diverge`). Suspects for the rest: the per-tile lighting classes (`tiled_lighting`) and the screen probes, both on 16-px grids. Cleared: the water mesh and patch culling, rays, the water tile-list lowering, `CS_Classification_Water`, `CS_MaterialTilesInitial`, refresh pieces, indirect batching | No grey or cyan tiles at the shore over a 60-s look from the same save, and no frame-time cost |

Bounties are retired when their fix is merged and confirmed in play; the row moves to
the Hunters list with the fix's switch name.

## Hunters

Fixes that were sent in, tested, merged and confirmed. Name, bounty, what they fixed.

- (none yet)
