# Switches

## What the launcher turns on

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
| `VICTORY_FRAME_INTERVAL_MS=16.667` | a 60-fps cap (see [The cap is 60](tested-on.md#the-cap-is-60)); `=33.333` is the title's own 30 | capped: an even 33.3 ms wherever the layer is under it; uncapped: 28-60 ms swings that feel worse than the average says | `=16.667` to lift it |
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
are in [docs/findings-5060ti.md](findings-5060ti.md) and in each switch's commit.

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
| `VICTORY_MOUSE_EXACT=1` | off | being tried in play (2026-11-29) | with `VICTORY_KBM=1`: each frame turns the view by exactly the mouse motion made since the frame before, over the time it was made in, instead of the mean over a window that follows the frame time (which after a long frame counted the same motion again for several frames, and during one dropped most of it); motion past full stick deflection is carried into the next frames |
| `VICTORY_BAKE_ONCE_A_FRAME=1` | off | being tried in gunfights (2026-11-29) | of the title's decoration bakes in one frame, only the first settles the GPU and runs the texture pass; later ones flush only their own waiting stand-ins (bounty #13). A later bake of a frame may sample a stand-in for a texture that landed after the frame's first bake |
| `VICTORY_LINE_EARLY=1` | off (launcher) | none alone | a submission joins the line at the end of its preparation |
| `VICTORY_SPLIT_LOCK=1` | off (launcher) | none alone | the submission lock in two (preparation / send) |
| `VICTORY_SENDER=1` | off (launcher) | -1.15 ms (needs the two above) | a thread of ours sends while the next submission is prepared |
| `VICTORY_SENDER_CARD=1` | off (launcher) | -1.6 ms (needs `SENDER`) | the card copies done on the sender |
| `VICTORY_THIN_HOLD=0` | (hold on) | - | turns the crash fix off: written-down lists hold no pipeline references |
| `VICTORY_WAVE_WIDE=last` | off (launcher) | 4 of the 6 refused wave64 compute programs translate (flat green vehicles fewer); no device loss in 7 boots; no frame cost measured | wave64 programs the 32-lane host refuses take the wave-wide form last; part of the shader cache's key |
| `VICTORY_FRAME_INTERVAL_MS=<ms>` (`VICTORY_TITLE_FPS`: the rate given to the title, by default the interval's; `off` leaves the title alone) | off (launcher: 16.667, a 60 cap; the title's own is 30) | 16.667: above 30 fps in light views, no cost in average frame time, worse pacing (see Why the 30-fps cap stays) | the title's own 30-fps cap patched (from codec-d's release 30e54b4); for when a frame is under 33 ms |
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
`VICTORY_AB` for `VICTORY_WIDE_SPIN`, and a line for every decoration bake (the stand-ins
it left and why, the textures it uploaded from title memory just then, what its texture
pass did; bounty #2). Release builds are unchanged by them.
