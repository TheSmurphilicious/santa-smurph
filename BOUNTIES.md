# Bounties

Open problems in this build that a fix would be welcome for. Each one says what you
see, how to reproduce it, and what counts as fixed. A pull request that closes one
gets its author listed under **Hunters** below.

How to send a fix: read [CONTRIBUTING.md](CONTRIBUTING.md) first (one switch per
change, off by default, a log from your own run). Pull requests that do not name a
bounty are still read, but the board is where the testing time goes first.

| # | Bounty | What you see | How to reproduce | Counts as fixed when |
|---|---|---|---|---|
| 1 | **One-frame black skin** | A character's skin goes black with the tattoo decals still on it, and the shirt a flat grey, for exactly one frame, 0-6 times per ten minutes outdoors; geometry and lighting unchanged. The frame looks like the character draw sampling the skin bake's atlas instead of the composited skin | Walk around outdoors with the launcher defaults; `VICTORY_FLASH_TRIGGER=1` in a diagnostics build saves a thumbnail strip (A, B, A') of every such frame, and `VICTORY_FLASH_SLOTS=1` prints the texture slots that went to a stand-in and the bake draws around it. Ruled out already (rate walks, 2026-11-28): `VICTORY_E5_TARGETS`, the copy-back switches (`WC_NO_BACK`, `DEFAULT_NO_BACK`), `KEEP_SHOWN` stand-ins, the texture read-back, the decoration bake | Two 330-second walks with the trigger on and no skin frame caught; the frame time unchanged |
| 2 | **Confetti skin; grey or cyan rectangles on water near the shore** | Skin covered in coloured noise for a whole scene; flat grey or cyan rectangles flickering on water at the islands' waterline | The skin: run with `VICTORY_DEFAULT_NO_BACK=0`, also seen without it in some cutscenes. The water: any late-game save looking over the sea at an island, 60 s in. The OPEN-WATER rectangles are FIXED (2026-11-28, `VICTORY_WAVE_SKIPS_OFF=f5d10cde`: `water_shading:CS_TransmissionVolumetrics_GenerateTiles` lost transmission tiles in the wave64 form without skips; found with `victory replay --diverge`). What is left: 16x16-pixel tiles (1280x720 internal) where island rock sits under the water surface; suspects are the per-tile lighting classes (`tiled_lighting`) and the screen probes, both on 16-px grids. Cleared: the water mesh and patch culling, rays, the water tile-list lowering, `CS_Classification_Water`, `CS_MaterialTilesInitial`, refresh pieces, indirect batching | The skin right with copy-back on, no grey blocks at the shore, no frame-time cost |
| 3 | **Textures shown stale or late** | A texture changes after its upload and the old one shows for a while; pop-in after scene loads | Scene cuts in cutscenes, fast travel | The flash trigger clean over a cutscene, no new hitches |
| 4 | **Faces that do not move** | Lips and faces still in cutscenes where they should animate | The intro cutscene | Faces animate; a before/after video |
| 5 | **Flat bright-green vehicles** | Some cars and boats a flat green | Drive through town | The two wave64 compute shaders (`vfx_triangleClip` `CS_DefragHeap_ComputeRelocations` 02384a60, `CS_CollectTriangles_Meshlets` 6b82bc7d) without a wave32 form translate and their draws run |
| 6 | **Banding indoors** | Bands in dark gradients indoors | Any interior at night | Bands gone at no measurable frame-time cost |
| 7 | **Tear flicker and hitch spells** | Stretches of uneven frame pacing, a visible tear | The first minutes on a fresh cache; long drives | A before/after pair of runs shows fewer hitches over 40-140 s, and the picture clean |
| 8 | **The 1-2 s stall at world start and save load** | The game freezes briefly at every world start | Load any save | The stall gone, measured on the log's hitch lines (`VICTORY_LOOKUP_UNLOCKED=1`, launcher since 2026-11-28, halved it: the rest is the first heap pass's ~4,300 buffer copies and the decoration bakes) |
| 9 | **A rare crash when the window is closed** | The process faults on close | Close the window repeatedly after play | Ten closes without a crash log |

Bounties are retired when their fix is merged and confirmed in play; the row moves to
the Hunters list with the fix's switch name.

## Hunters

Fixes that were sent in, tested, merged and confirmed. Name, bounty, what they fixed.

- (none yet)
