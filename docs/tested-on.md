# Tested on, and the cap

## Tested on

One PC only, the maintainer's:

| | |
|---|---|
| System | Windows 11 |
| CPU | Intel Core i5-13600K |
| RAM | 64 GB |
| Graphics card | NVIDIA GeForce RTX 5060 Ti 16 GB, Resizable BAR on |
| Driver | NVIDIA Game Ready 621.40 (32.0.16.2140), on this PC since 2026-11-25, reinstalled clean 2026-11-29 |
| Driver settings | Smooth Motion off, Low Latency Mode off, shader cache unlimited (see [Driver settings](driver-settings.md#driver-settings-nvidia-app)) |
| Input | a pad (keyboard and mouse are off in the launcher) |
| Title | the Xbox Series build, the launcher's Series S profile |

The title caps itself at 30 fps (33.3 ms) and the launcher keeps that cap (the section
below says why). It waits for the layer's submitting thread, so in play the frame time
is mostly that thread's CPU work, not the card's. Measured 2026-11-27 with the
launcher's settings, on a warm cache (quick start, step 5):

| | Frame time |
|---|---|
| Menus, videos | 33.3 ms (the title's cap) |
| A standing open-world view, ~1.4k draws | 33.3 ms (at the cap) |
| The intro cutscene, steady part | ~38-40 ms |
| Open-world walk, 5-6k draws | 43-47 ms |
| Open-world walk, 7-10k draws | 55-60 ms |
| For comparison: codec-d's launcher set alone (release, 2026-11-26) | heavy views 84-93 ms (~11 fps), calm 53-60 ms |

## The cap is 60

The launcher sets the title's frame cap to 60 (`VICTORY_FRAME_INTERVAL_MS=16.667`; the
title's own is 30). The layer patches the title's reading of its rate at three sites; no
picture fault or guard line came of it in testing (2026-11-29). What you get today:

- Light views run above 30 fps (the menu holds 60; a sparse street 33-38 fps).
- Busy streets are what they were: 45-60 ms a frame, 17-22 fps, with the frame moving as
  the scene does. That swing is the thing being worked on now (the town hitching: see the
  bounty board); the cap no longer hides it.
- The notes and tables below that say "capped" were measured under the 30 cap; standing
  frame times compare the same, the fps figures do not.

To go back to the title's own 30: `$env:VICTORY_FRAME_INTERVAL_MS = '33.333'` before the
launcher (an even 33.3 ms wherever the layer is under it; 2026-11-27's testers found that
steadier when the heavy views were worse than they are now).
