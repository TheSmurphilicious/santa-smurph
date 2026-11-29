@echo off
setlocal EnableExtensions DisableDelayedExpansion
rem Play-Victory.cmd [pareto-residency]   starts the title with the tested settings below.
rem Play-Victory.cmd prebuild             the same settings: translates every shader into the cache, then
rem                                       makes the pipelines earlier sessions drew with (Prebuild-Shaders.cmd).
rem A variable set before this script keeps its value (every line below is "if not defined"), so
rem   set VICTORY_<NAME>=0   before it turns that switch off for the start (see README.md).
set "mode=play"
if /i "%~1"=="prebuild" set "mode=prebuild"
if not "%~1"=="" if /i not "%~1"=="pareto-residency" if /i not "%~1"=="prebuild" (
  echo Usage: Play-Victory.cmd [pareto-residency] or Play-Victory.cmd prebuild 1>&2
  exit /b 2
)
rem The title's main executable inside your own dump folder (README.md, quick start).
if not defined VICTORY_TITLE_EXE (
  echo Set VICTORY_TITLE_EXE to the title's main executable inside your own dump folder, 1>&2
  echo for example: set "VICTORY_TITLE_EXE=D:\Dumps\MyDump\the-main-executable.exe" 1>&2
  echo See README.md, quick start. 1>&2
  exit /b 2
)
if not exist "%VICTORY_TITLE_EXE%" (
  echo VICTORY_TITLE_EXE names no file: "%VICTORY_TITLE_EXE%" 1>&2
  exit /b 2
)
for %%I in ("%VICTORY_TITLE_EXE%") do (
  set "title_exe=%%~fI"
  set "dump=%%~dpI"
)
set "runner=%~dp0target\release\victory.exe"
if not exist "%runner%" (
  echo No target\release\victory.exe: build it first with cargo build --release --locked -p victory 1>&2
  exit /b 2
)

rem --- codec-d's pareto-residency set, unchanged.
if not defined VICTORY_AMBIENT_AIR set "VICTORY_AMBIENT_AIR=1.5"
if not defined VICTORY_CACHE_DIR set "VICTORY_CACHE_DIR=%LOCALAPPDATA%\VIctory\cache-pareto"
if not defined VICTORY_TEXTURE_NO_WAIT set "VICTORY_TEXTURE_NO_WAIT=1"
if not defined VICTORY_RELAY set "VICTORY_RELAY=2"
if not defined VICTORY_WIDE_BACK set "VICTORY_WIDE_BACK=1"
if not defined VICTORY_CARD_REHASH_RUNS set "VICTORY_CARD_REHASH_RUNS=1"
if not defined VICTORY_JOIN_COPIES set "VICTORY_JOIN_COPIES=1"
if not defined VICTORY_INDIRECT_WINDOW set "VICTORY_INDIRECT_WINDOW=1"
if not defined VICTORY_RELAY_COPY set "VICTORY_RELAY_COPY=1"
if not defined VICTORY_CARD_STEPS set "VICTORY_CARD_STEPS=2"
if not defined VICTORY_INDIRECT_BATCH set "VICTORY_INDIRECT_BATCH=2"
if not defined VICTORY_MAP_THREADS set "VICTORY_MAP_THREADS=1"
if not defined VICTORY_CARD_AWAKE set "VICTORY_CARD_AWAKE=1"
if not defined VICTORY_SHOW_AFTER set "VICTORY_SHOW_AFTER=1"
if not defined VICTORY_AMBIENT set "VICTORY_AMBIENT=0.8"
if not defined VICTORY_THIN set "VICTORY_THIN=1"
if not defined VICTORY_JOIN_PARTS set "VICTORY_JOIN_PARTS=8"
if not defined VICTORY_UPLOAD_AHEAD set "VICTORY_UPLOAD_AHEAD=1"
if not defined VICTORY_LEVELS_ON_DEMAND set "VICTORY_LEVELS_ON_DEMAND=1"
if not defined VICTORY_CARD_BUFFERS_MIN_KB set "VICTORY_CARD_BUFFERS_MIN_KB=64"

rem --- This line's tested switches. Every one is off in the code; this launcher turns it on.
rem Submission waits: a list thread out of view slots waits for one landing, and the card's copies
rem are walked only where touched. Off: VICTORY_DYNAMIC_WAIT=0, VICTORY_CARD_TOUCHED=0
if not defined VICTORY_DYNAMIC_WAIT set "VICTORY_DYNAMIC_WAIT=1"
if not defined VICTORY_CARD_TOUCHED set "VICTORY_CARD_TOUCHED=1"
rem The big descriptor heap refreshed in 4 MB pieces; shader writes into big write-combined copies
rem (1 MB and more) stay on the card. Off: VICTORY_REFRESH_PIECES=0, VICTORY_WC_NO_BACK=0
if not defined VICTORY_REFRESH_PIECES set "VICTORY_REFRESH_PIECES=4"
if not defined VICTORY_WC_NO_BACK set "VICTORY_WC_NO_BACK=1"
if not defined VICTORY_WC_NO_BACK_MIN_KB set "VICTORY_WC_NO_BACK_MIN_KB=1024"
rem Big DEFAULT-heap buffers get write-watched memory, and shader writes into them stay on the card
rem (NO_BACK needs WATCH). Off: VICTORY_DEFAULT_WATCH=0, VICTORY_DEFAULT_NO_BACK=0
if not defined VICTORY_DEFAULT_WATCH set "VICTORY_DEFAULT_WATCH=1"
if not defined VICTORY_DEFAULT_NO_BACK set "VICTORY_DEFAULT_NO_BACK=1"
rem A frame waits at most 40 ms in all for pipelines still being built (a draw whose pipeline is not
rem ready is left out of that frame) instead of up to 500 ms. Off: VICTORY_PIPELINE_WAIT_MS=500
if not defined VICTORY_PIPELINE_WAIT_MS set "VICTORY_PIPELINE_WAIT_MS=40"
rem Textures: levels on demand really tiles textures (less card memory), and the texture pass before
rem a skin/decoration bake may go past the card's room line. Off: VICTORY_LEVELS_ON_DEMAND_ENGAGE=0, VICTORY_BAKE_ROOM=0
if not defined VICTORY_LEVELS_ON_DEMAND_ENGAGE set "VICTORY_LEVELS_ON_DEMAND_ENGAGE=1"
if not defined VICTORY_BAKE_ROOM set "VICTORY_BAKE_ROOM=1"
rem Memory (RAM): the 32 GiB settings on any PC, a 512 MB spare of list scratch, fewer empty texture-pool
rem blocks on the card and fewer spare staging blocks, texture read-back buffers pooled, the staging pool's
rem cap its own. Steady 26-27 GB private, peaks under 29.5 GB on the tested PC (was ~31 GB).
rem Off: VICTORY_LIMITED_RAM=0 VICTORY_SCRATCH_SPARE_MB=1024 VICTORY_POOL_SPARE=64 VICTORY_RIPE_BLOCKS=12
rem VICTORY_STAGING_KEPT=8 VICTORY_READBACK_RING=0 VICTORY_STAGING_CAP_OWN=0
if not defined VICTORY_LIMITED_RAM set "VICTORY_LIMITED_RAM=1"
rem 2026-11-27 (hitching): the texture side of the heap pass capped at 10 ms a frame, the sender set (card copies and the
rem heaps records wait off the preparing thread), one residency call per batch of buffer copies, the title ended at a
rem taskbar close (no audio after the window), an optional text line top-left (VICTORY_OVERLAY_TEXT, off by default).
rem Off: VICTORY_TEXTURE_STAGE_MS=250 VICTORY_TEXTURE_CATCHUP=1 VICTORY_LINE_EARLY=0 VICTORY_SPLIT_LOCK=0 VICTORY_SENDER=0
rem VICTORY_SENDER_CARD=0 VICTORY_RESIDENCY_BATCH=0 VICTORY_AUDIO_STOP_ON_CLOSE=0.
if not defined VICTORY_TEXTURE_STAGE_MS set "VICTORY_TEXTURE_STAGE_MS=10"
if not defined VICTORY_TEXTURE_CATCHUP set "VICTORY_TEXTURE_CATCHUP=0"
if not defined VICTORY_LINE_EARLY set "VICTORY_LINE_EARLY=1"
if not defined VICTORY_SPLIT_LOCK set "VICTORY_SPLIT_LOCK=1"
if not defined VICTORY_SENDER set "VICTORY_SENDER=1"
if not defined VICTORY_SENDER_CARD set "VICTORY_SENDER_CARD=1"
if not defined VICTORY_RESIDENCY_BATCH set "VICTORY_RESIDENCY_BATCH=1"
if not defined VICTORY_AUDIO_STOP_ON_CLOSE set "VICTORY_AUDIO_STOP_ON_CLOSE=1"
rem No overlay text by default: set VICTORY_OVERLAY_TEXT=<your line> before the launcher for one at the top-left.
if not defined VICTORY_SCRATCH_SPARE_MB set "VICTORY_SCRATCH_SPARE_MB=512"
if not defined VICTORY_POOL_SPARE set "VICTORY_POOL_SPARE=16"
if not defined VICTORY_RIPE_BLOCKS set "VICTORY_RIPE_BLOCKS=4"
if not defined VICTORY_STAGING_KEPT set "VICTORY_STAGING_KEPT=3"
if not defined VICTORY_READBACK_RING set "VICTORY_READBACK_RING=1"
if not defined VICTORY_STAGING_CAP_OWN set "VICTORY_STAGING_CAP_OWN=1"
rem No black sun: NaN and infinities guarded in the translated shaders. Part of the shader cache's key: after
rem changing it, run Prebuild-Shaders.cmd again. Off: VICTORY_NAN_GUARD=0
if not defined VICTORY_NAN_GUARD set "VICTORY_NAN_GUARD=1"
rem Wave64 compute programs the card refuses take the wave-wide form last (4 of 6 refused programs translate: fewer flat
rem green vehicles). Part of the shader cache's key too. Off: VICTORY_WAVE_WIDE=0 (then Prebuild-Shaders.cmd again)
if not defined VICTORY_WAVE_WIDE set "VICTORY_WAVE_WIDE=last"
rem 2026-11-28: the open-water flicker (grey/cyan rectangles) fixed: one water program (container digest f5d10cde) no longer
rem takes the wave64 form without skips, which lost about 130 transmission tiles a frame. Part of the shader cache's key.
rem 2026-11-29: the near-shore flicker (dark 16-px tiles at the islands' waterlines) fixed too: the water's volumetric
rem transmission program (container digest 24126c14) takes another wave-wide form; its default one gave zero water
rem scattering for some waterline tiles on alternate frames. Part of the shader cache's key: Prebuild-Shaders.cmd again.
rem Off: set VICTORY_WAVE_SKIPS_OFF= (empty), then Prebuild-Shaders.cmd again
if not defined VICTORY_WAVE_SKIPS_OFF set "VICTORY_WAVE_SKIPS_OFF=f5d10cde,24126c14"
rem 2026-11-28: a shared pool of command allocators for the host lists (about 50 instead of one per list, 3,500-4,000 kept at their
rem high-water mark): private memory -1.4 to -1.9 GB in two pairs, a 620-s soak clean. Off: VICTORY_SHARED_ALLOCATORS=0
if not defined VICTORY_SHARED_ALLOCATORS set "VICTORY_SHARED_ALLOCATORS=1"
rem Three fixes as insurance (none acted in the check boots): a CPU compare of 32 MB or more no longer skips its first thread's
rem share; a pipeline build that panics is refused instead of stalling its draws every frame; physical page numbers are reused
rem before they pass the title's 21 bits. Off: VICTORY_COMPARE_CUT=0 VICTORY_PIPELINE_CATCH=0 VICTORY_PAGE_NUMBERS_REUSE=0
if not defined VICTORY_COMPARE_CUT set "VICTORY_COMPARE_CUT=1"
if not defined VICTORY_PIPELINE_CATCH set "VICTORY_PIPELINE_CATCH=1"
if not defined VICTORY_PAGE_NUMBERS_REUSE set "VICTORY_PAGE_NUMBERS_REUSE=1"
rem A live hardware line at the top-left (for videos): your VICTORY_OVERLAY_TEXT if set, else the CPU, card and RAM read from the
rem machine, then fps/ms, RAM, VRAM, CPU and the layer's own GPU-busy estimate, see-through letters. Off: VICTORY_OVERLAY_STATS=0
rem (VICTORY_OVERLAY_BOX=1 puts a black box behind the letters).
if not defined VICTORY_OVERLAY_STATS set "VICTORY_OVERLAY_STATS=1"

rem 2026-11-29: the overlay RAM figure is the working set (what the PC holds now), not the committed bytes, which carry the
rem driver mirror of the card heaps and read 21-28 GB where 18-19 GB are in memory. As before: VICTORY_OVERLAY_RAM=commit
if not defined VICTORY_OVERLAY_RAM set "VICTORY_OVERLAY_RAM=resident"
rem 2026-11-28: a submission the card-steps plan refuses for a copy at its place waits only for the flights that declare that
rem copy's own source and destination, then is planned again with its other fills on the card: the submit thread's landing waits
rem in a walk into town 3.7-4.9 -> 0.2-0.4 ms a frame, bytes unchanged, flicker check and a 620-s soak clean. Off: VICTORY_PLACED_LANDED=0
if not defined VICTORY_PLACED_LANDED set "VICTORY_PLACED_LANDED=1"
rem The screen probes' ray-activation program is made without a ray-tracing structure (left out before, the
rem probes' memory was never written: violet curtains, plants and trees). Not in the shader cache's key. Off: VICTORY_ACTIVATE_RAYS=0
if not defined VICTORY_ACTIVATE_RAYS set "VICTORY_ACTIVATE_RAYS=1"
rem The host's copies of title buffers are made outside the buffer lock: the world-load freeze halves. Off: VICTORY_LOOKUP_UNLOCKED=0
if not defined VICTORY_LOOKUP_UNLOCKED set "VICTORY_LOOKUP_UNLOCKED=1"
rem 2026-11-28: textures, less memory and fewer hitches. A texture made level by level is staged from the largest level the
rem title holds instead of its whole chain with zeros; a placed texture not made level by level is kept and uploaded from the
rem first level its views show (a replaced copy is kept until the views that showed it have moved). Late save at 150 s: private
rem memory -6 GB, card -5 GB; intro bench: hitches about halved (130 -> 63, 189 -> 92); a 600-s walk soak clean. Over a long
rem session the card still fills up to its keep line. Off: VICTORY_STAGE_HELD=0 VICTORY_HELD_LEVELS_TILED=0
rem 2026-11-29: STAGE_HELD=2 (a28e566): a tiled texture is read, hashed and uploaded only up to the levels its views may
rem show. Two bench pairs (hitch time beyond 36 ms 4.74 -> 4.36 s and 3.2 -> 2.5 s, bake submissions 0.41 -> 0.24 s), a late-save
rem pair (44 -> 38 hitches), flash check clean. =1 is the 2026-11-28 form: VICTORY_STAGE_HELD=1
if not defined VICTORY_STAGE_HELD set "VICTORY_STAGE_HELD=2"
if not defined VICTORY_HELD_LEVELS_TILED set "VICTORY_HELD_LEVELS_TILED=1"
rem 2026-11-29: the rings of render target and depth views that every recording thread takes from hold 65536 slots instead of
rem 1024: at 1024 they went round every ~0.2 s in town, so a thread held up that long bound a view another thread had written
rem again (the likely cause of a rare driver crash under OMSetRenderTargets). Off: VICTORY_RTV_RING=1024
if not defined VICTORY_RTV_RING set "VICTORY_RTV_RING=65536"
rem The indoor diffuse light's stand-in (foxhound's reflections stand-in and depth fix, 2026-11-27): the rooms' flat,
rem fuzzy light. Off: VICTORY_AMBIENT_SPECULAR=0 VICTORY_AMBIENT_DEPTH_CHECK=0
if not defined VICTORY_AMBIENT_SPECULAR set "VICTORY_AMBIENT_SPECULAR=1"
if not defined VICTORY_AMBIENT_DEPTH_CHECK set "VICTORY_AMBIENT_DEPTH_CHECK=1"
rem The title's own 30-fps cap, kept on purpose (README: Why the 30-fps cap stays): an even 33.3 ms where the layer
rem is under it; uncapped the frame swings 28-60 ms and feels worse. To lift it: VICTORY_FRAME_INTERVAL_MS=16.667
if not defined VICTORY_FRAME_INTERVAL_MS set "VICTORY_FRAME_INTERVAL_MS=33.333"
rem Keyboard and mouse drive a pad of their own, added to any connected pad; keys in keys.txt in the
rem data folder (%LOCALAPPDATA%\victory\data). Off: VICTORY_KBM=0
if not defined VICTORY_KBM set "VICTORY_KBM=0"
rem Writes down every pipeline the title makes, for "prebuild" to make ahead. Off: VICTORY_PIPELINE_BOOK=0
if not defined VICTORY_PIPELINE_BOOK set "VICTORY_PIPELINE_BOOK=1"

if not defined VICTORY_LOG if not defined RUST_LOG set "VICTORY_LOG=warn"
if "%mode%"=="prebuild" goto prebuild
"%runner%" run "%title_exe%" --console series-s --execute
exit /b %errorlevel%

:prebuild
rem PREBUILD_JOBS: threads for the translation (default: every logical core).
if not defined PREBUILD_JOBS set "PREBUILD_JOBS=%NUMBER_OF_PROCESSORS%"
echo Translating every shader of "%dump%shaders.rpf" into "%VICTORY_CACHE_DIR%" on %PREBUILD_JOBS% threads...
"%runner%" translate "%dump%shaders.rpf" --warm all --jobs %PREBUILD_JOBS%
set "translated=%errorlevel%"
echo Making the pipelines earlier sessions drew with, into the driver's cache...
"%runner%" warm --used
if not "%translated%"=="0" exit /b %translated%
exit /b %errorlevel%
