# What was learned on the RTX 5060 Ti (2026-11-25 to 2026-11-27)

One PC: Windows 11, Intel i5-13600K (6 fast cores, 8 slow ones, 20 threads), 64 GB,
NVIDIA RTX 5060 Ti 16 GB, Resizable BAR on, the Series S profile (the launcher's),
the tested build of the title. The base is codec-d/cool_fox f4b48ad with its launcher's
switch set. What a switch does is in the comment where it is read; the commit that
adds it has the numbers below in more detail.

## How things were measured

- **Paired A/B in one run.** `VICTORY_AB=10,VICTORY_<SWITCH>` (diagnostics builds)
  flips a switch every 10 s, so both arms see the same scene, the same cache and the
  same machine state. Pairs are adjacent phases at like draw counts. Across boots the
  same standing spot drifted 53-58 ms in a day, and draws within one standing run
  ranged 6.5k-13k: nothing under ~2 ms is believed without pairs.
- **The bar:** a change is kept on by default only if it is repeatable and clearly
  past ~2 ms on the frame. Correct changes under the bar stay in the tree, off.
- **Correctness:** a 600-s scripted walk with screenshots, judged by guard/panic
  lines, the rate of "a texture picked by index changed after its upload" warnings
  (220-242 per 600 s at the default, the baseline) and the shots;
  `VICTORY_REFRESH_CHECK=1 VICTORY_UPCOPY_CHECK=1` on short boots only (with both on
  the frame falls to ~3 fps, so a long walk with them shows only their cost).
- **The machine must be quiet.** A `cargo build` running beside a boot pinned the
  frame at 71.4 ms and doubled the guards' lock waits: runs made while anything else
  used the CPU were thrown away.
- **Driver settings:** NVIDIA's Low Latency Mode **On** serializes the title's frame
  with ours (one frame queued ahead): the frame becomes the title's 33.3 ms plus our
  preparation, locked at 71.4 ms (14.0 fps). Measure with it off. Resizable BAR and
  "prefer maximum performance" changed nothing on the copies.

## Where a frame goes

The title caps itself at 30 fps (33.3 ms) and waits for our submitting thread at
Present. The card idles behind us (GPU wait 0-6 ms with the kept switches; the card
executes ~27 ms of work a frame). **The frame is our submitting thread's serial
work**, 45-50 ms of it in play.

- Play, release build, `VICTORY_DYNAMIC_WAIT=1 VICTORY_CARD_TOUCHED=1`: median 61 ms
  (~16.5 fps); calm stretches 51-55 ms at 7-8k draws, heavy ones 64-69 ms at 12-13k
  draws; about 2 ms more per 1,000 draws.
- The submitting thread per frame (standing, diagnostics): the refreshes' flush
  14-17 ms (title memory copied to the card, ~7,500 heap-view spans filtered on the
  wide workers while the thread waits); copies in the card's memory 8-9; the lists'
  steps (plan / land / record) ~6; reconciling flights' writes (stale_under_flights,
  merge_under_writes) ~5; asking the write watch 4.5 and the title's bytes under
  shader writes 2.5; waiting for the descriptor-heap records 0-7; sending ~1.5.
  No single item is above 17 ms.
- The write watch is asked about ~9.4 GB a frame for ~70 MB that changed.
- Copies to the card: ~100-130 MB a frame. Copies back from shader writes: ~30 MB in
  13-18 ms, off the critical path.

## Kept (switches in this branch, off by default)

| Switch | What it removed | Measured |
|---|---|---|
| `VICTORY_DYNAMIC_WAIT` | a list thread out of dynamic view slots settled every flight under the submission lock | heavy views 84-93 -> 64-69 ms (release), calm 53-60 -> 51-55, GPU wait p90 28 -> 6 ms |
| `VICTORY_CARD_TOUCHED` | card_dirty walked all ~3,400 card copies 20-40 times a frame | card copies 10.6 -> 8.8 ms, frame -1.1 ms paired |
| `VICTORY_REFRESH_PIECES=4` | the 174 MB descriptor heap's refresh as one straggler item | straggler bound -2.5..-2.9 ms, flush wall -0.8..-1.4, frame -1.5..-2 ms (diagnostics), about -1.5 ms in a release A/B |
| `VICTORY_WC_NO_BACK` (`_MIN_KB=1024`) | shader writes into big copies of write-combined title memory, which the title's CPU does not read, compared, fetched and merged back (readmet3xt-lab/foxhound's) | frame -4 ms, copies back from shader writes 30 -> 22 MB a frame; a 600-s walk soak and the intro cutscenes clean. Without the floor (`_MIN_KB=0`) the picture goes dark: a small result the title reads back comes back stale |

Correct and soaked, under the bar: `VICTORY_LINE_EARLY` + `VICTORY_SPLIT_LOCK` +
`VICTORY_SENDER` (a sender thread sends while the next submission is prepared:
-1.15 ms) and `VICTORY_SENDER_CARD` (the card copies on the sender: -1.6 ms). The
next preparation still waits for the take of the previous one's bytes; a finer
barrier (per copy) is the only idea left there, worth at most ~3.5 ms.

## Faults found

- **A list thread read a freed pipeline** (crashes after 9-13 minutes): THIN wrote
  pipelines down as raw pointers and the title may release one before it submits the
  list. Fixed (the recording holds a reference); `VICTORY_THIN_HOLD=0` is the old way.
- **The frame replay hung the card** on frames recorded in the world: global enhanced
  barriers were not recorded, and recreated heaps kept `CREATE_NOT_RESIDENT`. Fixed.
- **Still open:** a crash at window close (a list thread reads a freed draw plan
  during teardown; never in play). The card fills on a 16 GB card: the texture pool
  never shrinks, the 2048/3072 MB reserves collapse after ~18 minutes outdoors, and
  textures that do not fit are drawn as a neutral texture (black faces, black
  patches). About 90 textures a second change after their upload with nothing to
  tell of it, and are shown stale until noticed (the flicker that remains). A
  warning class "refreshes read title memory that flights in the air may write"
  is pre-existing (aliasing copies of the same title memory), not caused by any
  switch here.

## The picture, so far

- **Violet shimmer on vegetation and some surfaces:** the screen probes keep stale
  memory because `CS_ScreenProbes_ActivateRays` is left out without the ray-tracing
  structure builder. `VICTORY_ACTIVATE_RAYS=1` (launcher since 2026-11-28) makes the
  program again: the picture is clean, and the cost is within noise on this build
  (pair 2026-11-28). A frame capture places the violet at the deferred lighting draw.
- **A black blotch around the sun, banding indoors:** render precision (HDR targets),
  not memory; no switch here touches it.
- **20 wave64 compute programs** the 32-lane host refused (among them the night
  water volumetrics) translate and validate with `VICTORY_WAVE_WIDE=last`; checked
  offline only.

## Measured and not worth it (do not redo without a new reason)

| What | Result |
|---|---|
| `FLUSH_INLINE` (small refresh fan-outs on the submitting thread) | -0.2 ms |
| `DYNAMIC_SCAN` (dynamic slots searched 8 at a time) | +0.15 ms |
| `JOIN_MORE` (16 parts / 96 lists instead of 8 / 48) | calm -1 ms, heavy +8..10 ms |
| `ROOM_POOL_FREE` (texture room by free pool space) | harmful: the card to 98% of its budget |
| `POOL_FILL` (best-fit texture-pool blocks) | nothing to show: the pool stays at its load-time size |
| `VICTORY_TEXTURE_ROOM_PERCENT=80` | no change; the card is full either way |
| `VICTORY_LEVELS_ON_DEMAND=0` | blurry everywhere, frame not better |
| `GUARD_CLEAN_BITS` (lock-free "all clean" answer) | null: the locked all-clean answer happens 0 times a frame |
| `VICTORY_GUARD_REST=200000` (upstream's) | harmful: +47 ms, copies x6 (a resting page is told written at every asking) |
| `VICTORY_WIDE_SPIN` 200 / 1500 us | -0.5 / +1.0 ms: the workers' wake-up is not why the flush runs at ~2.2x |
| `VICTORY_FAST_CORES=0/1`, `VICTORY_THIN_THREADS=6`, `VICTORY_UNDER_THREADS=3` | within noise (`FAST_CORES=1` worse) |
| refresh spans sorted largest first | +2.0 ms paired |
| the outer workers helping a copy's nested parts (`WIDE_HELP`) | straggler bound worse (7.5 vs 6.8 ms) |
| one-pass compare+copy in merge_page_under_writes (tried) | engaged, under-writes 9.15 vs 8.6 ms: the cost is the lock/walk, not the compare |
| the write journal in 64 parts (a 64-part write journal) | engaged, flush unchanged: the journal's holders are short |
| the guards' lock as a lever | a convoy of tiny writers behind a few long shared holders: <= 1 ms on the straggler |
| dirty runs noted once per merge, dirty lists kept with their room (`DIRTY_ONCE`) | null; the after-loop's 1.4-2.3 ms is the 70-100k run pushes themselves |
| widening the dirty runs across gaps | wrong data, not tried: the gap bytes lie in ranges in-flight shaders write, which the CPU side does not hold; and runs of 256 B or less already go as one dispatch per copy, so merging would add commands |
| fewer card commands (card_before) | worth at most ~2 ms of CPU: card_before is ~6.3 ms, of which the take (the bytes) 2.7 |
| constant buffers read in place  | cannot engage here (a 1M-descriptor view heap on NVIDIA, and no renderer port 1) |
| `VICTORY_FRAME_INTERVAL_MS=16.667` (the 30-fps cap lifted) | works mechanically, no gain at today's frame rate: the title's threads do more work and compete with ours, the GPU wait rises in heavy views |
| `ASK_EARLY` (upstream's), `WINDOW_KB`, resolution and shader options | no gain: the card is not the wall |

## The 71.4 ms pin

In heavy views (12.2-12.5k draws) and under CPU contention, frame lines lock at
exactly 71.4 ms (14.0 fps) for many periods. In those periods our submitting thread
worked 67.6-69.2 of each 69.8-71.5 ms while the card sat idle behind it 19-28 ms: it
is our thread's steady state against the title's limiter, not the card and not the
Present queue. It is the heavy view's cost; it also means paired A/Bs must be read
in unpinned periods (a pinned frame cannot show a gain below the pin's step).

## Series S or X here

S. X renders a fixed 2560x1440 and takes 13.5 GB of title memory against 7.6 on a
16 GB card whose reserve already collapses after ~18 minutes outdoors; the wall is
our submitting thread in both modes.

## What is next

- The hot 32 MiB of the descriptor heap is copied ~3 times a frame: a once-a-frame
  stamp per hot block (never "always changed", which repeats `GUARD_REST`'s failure)
  would remove the copies and the 500-800 guard faults a frame on the title's
  threads.
- Heavy views: 29-35k dynamic view tables a frame, deduplicated per list only;
  sharing them across lists needs counted slots.
- merge_under_writes' after-loop (1.4-2.3 ms) and the take's bandwidth.
- Not in this tree: readmet3xt-lab/foxhound's texture-queue marks and batching.
