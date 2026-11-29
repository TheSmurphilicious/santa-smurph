# Credits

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
  ([docs/README-cool_fox.md](README-cool_fox.md)).
- Ported pieces name their source commit and author where they are used. This line's changes were made
  with [Claude Code](https://claude.com/claude-code).
