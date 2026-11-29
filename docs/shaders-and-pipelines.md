# Shaders and pipelines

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
