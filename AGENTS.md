# knob-os

Read [`README.md`](README.md) first, then [`docs/plan.md`](docs/plan.md) for why things are the way they are.

- After a change, run `cargo test --release`, `./sim.sh check` and `./sim.sh perf`. After changing `assets/`, a manifest or `crates/house/pages`, run `cargo run -p bake` first and commit what it writes.
- `crates/knob` is outside the workspace. `./build-knob.sh` builds it, and `./build-knob.sh measure` what times frames on a knob.
- An app that only pretends has `pretends = true` in its manifest. Delete that once it's real.
- The screen takes RGB565 only. RGB666 puts the knob in a boot loop it can't get out of.
- On a knob, this controls the real speakers. Ask before playing anything, changing the volume or changing groups.
- Coffee logs to the offices' real dataset. Ask before sending anything there, and keep colleagues' names and pictures out of the repo.
- It also controls real lamps. Reading how they are is fine; ask before switching one.
- On a knob, only write the two app slots, the boot choice, our bootloader and our own settings in the last 64 KB of the flash. The knob itself keeps a photo in the 128 KB before that. The radio's settings stay as they are. Ask before replacing the radio itself, in the first slot.
- Knobs in use offer the latest release on GitHub, and its tag is the version. Only make one when asked to. The key that signs them is never in the repo.
- `cable.rs` lets a computer take screenshots and act as a finger over USB. After a pretend touch, nothing reaches the speakers or the lamps until a restart.
- `docs/callback` is live as soon as it's on `main`, and people sign in through it. `bake` writes it from `crates/house/pages`.
