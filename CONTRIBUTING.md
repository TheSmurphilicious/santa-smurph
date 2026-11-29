# Contributing

This repository contains no game files and never will. Pull requests that add, change
or reference game data, saves, shader dumps or anything from the title itself are closed.

## What a pull request needs

1. **A bounty or a bug.** Name the row of [BOUNTIES.md](BOUNTIES.md) it goes for, or
   describe the bug it fixes with a log. Pull requests that target the board are
   tested first.
2. **One change behind one switch.** Every behaviour change is a `VICTORY_...`
   environment switch, off by default, so that a run without it is the run before
   your change. Say the switch's name in the title. Bug fixes with no sensible "off"
   (a crash, a wrong constant) may change behaviour outright; say so.
3. **Your own evidence.** Attach a log from a run with the change on (the launcher
   writes them under `D:\victory-data\logs`, or wherever your config points) and, for a
   picture fix, a before/after screenshot or short clip. For a speed claim, two logs
   with the switch off and on over the same route.
4. **Borrowed code names its source.** If part of it comes from another fork, name
   the repository and commit in the commit message. Credit follows it into [docs/credits.md](docs/credits.md).
5. **It builds.** `cargo build --release -p victory` and `cargo xtask policy` pass
   (the policy check keeps the title's identity and any user paths out of the tree).
6. **Nothing personal in the diff.** No user names, machine paths or e-mail addresses.

## How it is tested here

Every pull request is built in its own worktree and run on the late-game save with
the camera moving, with the maintainer's flicker check and frame-time tools (they are
not in this repository). A change that passes is merged with its switch off; it becomes
a launcher default only after a measured pair shows it helps and a longer run shows
it is clean. You get a comment when it is picked up, what will be tested, and the
result either way.

## Style

Rust 2024, `rustfmt.toml` as is, comments that say why. Switch documentation goes on
the function that reads the switch, as the existing ones do, and the switch table in [docs/switches.md](docs/switches.md)
gets a row.
