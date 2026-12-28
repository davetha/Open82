# Wave 89A simulation audit

All 153,600 irregular row solves and 6,480,000 dodge-roll strides passed after two rounding fixes. Remote VDF generations now survive arena changes without aliasing. A mapped oil tile under WHRF selected Concrete independently of the rear slick. The four [Wave 88 streams](PARITY_AUDIT_WAVE88.md) reproduced byte for byte.

## Separating frame rounding and solver motion

The [2,048 m fixture](../crates/i82-sim/src/mission/wave82.rs#L77) alternates traversal for 160 compressions. A fixed sequence seeded with 89 selects eight combinations of roll and X/Z orientation. Both starting axes and orders, four negative minor components, three offsets and 20 nominal slacks give 960 trials. After the first physical shove, each car carries its signed lateral offset into the next frame. The test measures the stored input in f64 before solving. Input minus previous output gives the rounding contribution from reapplying compression in the new frame. Output minus input gives solver travel. Their signed sums reconstruct displacement within 1e−12 m.

| Through compression | Frame peak / path (mm) | Solver peak / path (mm) | Combined peak / path (mm) |
| ---: | ---: | ---: | ---: |
| 128 | 7.211 / 16.418 | 22.693 / 85.802 | 25.007 / 79.887 |
| 160 | 9.076 / 20.554 | 23.768 / 103.898 | 25.007 / 95.981 |

Each column reports independent maxima of absolute accumulated displacement and summed absolute steps per car. Solver peaks grew after 128 in 442 trials. Combined peaks grew in 261. All 960 continued accumulating path.

A diagnostic run before the fix found 82 residual contacts at 0.25 mm nominal slack, with worst gap **−227.071 µm**, and 120 sub-nanometre negative face gaps without a detected contact. [Supported projection](../crates/i82-sim/src/vehicle.rs#L2604) rounds the f32 depth one step outward before subtraction. When both coordinates have 0.244 mm spacing it searches up to four dominant neighbours each way and accepts an excess within 0.4 minor spacings. Finer grids retain one neighbour each way and 0.75 spacing. The four impulse and eight projection caps are unchanged. All 1,382,400 signed gaps cleared, minimum **+0.05242 µm**. All 10,137,600 pair rechecks, witnesses, fixed anchors, deck, roof, exact repeat solves and earlier drift bounds passed.

## Continuous dodge-roll clearance and cost

The [roll sweep](../crates/i82-sim/src/mission/wave78.rs#L416) drives actual left and right rolls at 8.6 m/s for 18 ticks at 80 Hz. For each of 25 approach phases, the second tip cycles relative to the first, covering all 625 ordered X/Z perturbation pairs across phases. Three placements, both leaves, ends, faces and closure orders and slopes ±0.20 give 60,000 trials per gap.

Before the fix 24 strides fell short of 550 mm at the ideal tip, all at 1.102 m, minimum **549.962 mm**. The stored sample could round away from the tip. [Chord rechecks](../crates/i82-sim/src/pedestrian.rs#L708) now probe 1.6 spacings beyond the radius and account for the sample's signed normal error before removing 0.75 spacing of search allowance. Simply raising the old threshold to one spacing blocked valid passages at 1.101 m.

The f64 minimum over complete strides was **550.060 mm** to the ideal tip, **550.111 mm** to the stored tip and **550.141 mm** to the jamb. Neither 1.099 nor 1.100 m admitted a crossing. All 240,000 runs at 1.101–1.104 m crossed once inside the opening and finished over 0.70 m beyond it. No endpoint retained contact.

Temporary host test instrumentation timed the final sample loop separately from correction and the travel limit. Each sweep made 32,917,542 chord checks with 171,547,746 collision queries and rejected 1,403,378 candidate chords. Across three runs the loop took 9.01–11.71 s, median **10.44 s** of 28.92 s overall, or **1.61 µs per stride** averaged across the fixture. This includes timer overhead and concurrent host activity. The denominator includes test geometry and assertions.

## Mapped OL and rear-only slick

Static inspection used the local DLL with SHA-256 `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` and the VFS copy of `terr_sq.def`. No retail audio was recorded.

* `0x100b4401..0x100b44b4` packs the two texture ID bytes and looks up material +0x24. At `0x100b3fdb..0x100b3ff7` OL (0x4c4f) also populates global 0x102e0e68. OL defines friction 0.3, rolling resistance 0 and Concrete audio. Wheel code reads +0x28 and +0x2c at `0x100ccc95` and `0x100ccf2f`.
* `0x100616ce..0x10061722` sets +0x24c to 4.5 s on +0x80c and +0x810 only. After decrement at `0x100cbd56..0x100cbd83`, a positive timer replaces that wheel's terrain result at +0x170 before compression (`0x100cc4c6..0x100cc54c`).
* Skid and RoadNoise at `0x100652db..0x10065450` both follow vehicle +0x808 → WHRF +0x170 → material +0x40 and compare against +0x784.

The [aligned m10 regression](../crates/i82-sim/src/vehicle.rs#L3043) forces SL/OL texture IDs beneath the ramp and forks identical poses with handbrake engaged. WHRF alone crossed Z 2,176 m on tick 1. Audio changed from Ice (10) to Concrete mapped to Paved-Road (1) on every fork. No selector change was needed.

| WHRF Z (m) | Dry or expiring slick, friction by probe | Active rear slick, friction by probe |
| ---: | --- | --- |
| 2175.6230 | 1, 1, 1, 1 | 1, 1, 0.3, 0.3 |
| 2176.0093 | 1, 0.3, 1, 1 | 1, 0.3, 0.3, 0.3 |

## Delayed vehicle loads

Previously every arena's first remote insertion received generation 1. A stale delivery for the same ID could therefore pass both guards. [Remote insertions](../crates/i82-sim/src/lib.rs#L2143) now allocate opaque u64 tokens from a relaxed atomic counter shared within the process or wasm instance. Only equality matters. The three public signatures are unchanged. The [host migration test](../crates/i82-sim/src/lib.rs#L6053) preserves the token through wreck and respawn, rejects stock and custom deliveries after promotion, rejects the old token after demotion and reinsertion, then rejects both former tokens in a new arena while accepting its current load.

## Verification

All four focused tests passed on host and Docker. The host suite passed 215 tests, Clippy and rustfmt. All 12 host-to-runtime `cmp` checks passed on x86-64 Rust 1.100.1, Docker `rust:1.97-slim-bookworm` 1.97.1, Node 26.13.0 wasm32 and headless Chromium 159.0.8154.6 wasm32. Docker and wasm omitted optional HTTP. The temporary [replay harness](PARITY_AUDIT_WAVE74.md#full-in-memory-replay) embedded 199 VFS names (7,779,287 bytes), enabled both trace hooks, imported only `env.emit` and used a fresh instance per recording. Chromium allowed synchronous compilation of the 8.86 MB module with `--enable-features=WebAssemblyUnlimitedSyncCompilation`.

| Stream | Rows | Bytes | SHA-256 on all four runtimes |
| --- | ---: | ---: | --- |
| TRACE | 109,960 | 39,559,132 | `38b9e8a9838a97eab4ff09eecb1bb4657f6eee4b488667ef259005390fd1d68d` |
| PAIR | 109,960 | 17,663,858 | `c6372118867392d6ca846aaef109782ec44628f811e4ca2112c32278a6762f2d` |
| MISSION | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR + MISSION | 109,981 | 17,665,641 | `6a02900d5c8bd1eda3bfdfb9af80f36e04f2a80fefa843a47b49faacd8a7d237` |

```sh
objdump -d -Mintel .game-data/re/i82sim.unpacked.dll
cargo test -p i82-sim --lib wave89_ -- --nocapture --test-threads=1
cargo test -p i82-sim -- --test-threads=4
cargo clippy -p i82-sim --all-targets -- -D warnings
rustfmt --edition 2024 --check crates/i82-sim/src/{lib,vehicle,pedestrian,mission/wave{78,82}}.rs
I82_TRACE_DRIVE=1 I82_TRACE_POST=1 cargo test -p i82-sim --lib -- \
  wave72_t09 wave72_t11 wave73_t09 wave74_t09 --nocapture --test-threads=1 |
  LC_ALL=C grep -oE '(PAIR|MISSION) .*' | sha256sum
```

## Wave 90 priorities

1. Vary the sequence seed and minor-axis ratios beyond the current 10:1 neighbourhood. Track solver travel separately over 256 compressions.
2. Cross every independent endpoint pair with every roll phase. Profile reusing unchanged chord samples under the same continuous clearance checks.
3. Capture retail Skid and RoadNoise across a mapped OL transition with and without slick.
4. Exercise delayed client retries during simultaneous host migration and arena changes. Repeat all four streams on physical ARM64.
