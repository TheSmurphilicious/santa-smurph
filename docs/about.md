# About this line

## What this is

A line of the [VIctory](https://github.com/Marvisak/VIctory) compatibility layer,
which runs an Xbox Series title natively on Windows from files **you** supply, here
for an **NVIDIA RTX 5060 Ti running the title as Xbox Series S**. It is
[codec-d/cool_fox](https://github.com/codec-d/cool_fox) at f4b48ad (that repository
is no longer online; its README is kept as [docs/README-cool_fox.md](README-cool_fox.md))
plus work on the layer's CPU side (the thread that prepares and submits the title's
work to the card, which is what limits the frame on this PC), on memory traffic and
on the picture, with fixes ported from other forks (see [Credits](credits.md)).

**Every change here is behind a switch that is off in the code.** With none of the
switches set (the program started on its own), it behaves as codec-d's code plus a
crash fix (on by default, `VICTORY_THIN_HOLD=0` turns it off) and fixes to the
frame-replay tool. The tested switches are turned on by the launcher, not by changing
the code's defaults: that is the project's rule. A few changes are restructurings with
the same behaviour; their commits say so.

> **This repository contains no game files, code or assets.** You need your own
> legally obtained copy of the title. This project is not affiliated with or endorsed
> by the title's developer or publisher, nor by NVIDIA. See
> [docs/asset-policy.md](asset-policy.md).

## Assets

Nothing from the title is in this repository or its history, and nothing may be
added: no game files, dumps, shader dumps, captures, logs, caches, saves or
screenshots of the title. There are no images and no binary files in the tree. Data lives outside the
checkout (`victory.toml`, `VICTORY_CACHE_DIR`). `cargo xtask policy` (also the
pre-commit hook in `.githooks/`, `cargo xtask install-hooks`) checks it; the rules are
in [docs/asset-policy.md](asset-policy.md).
