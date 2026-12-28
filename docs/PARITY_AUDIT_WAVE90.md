# Wave 90A simulation audit

All 737,280 compressed rows cleared after a projection fix. All 162 million roll strides maintained 550 mm clearance. The four runtimes agreed byte for byte after a rear skid correction changed 147 vehicle rows.

## Wide-ratio solver

[wave90_wide_ratio_pivot](../crates/i82-sim/src/mission/wave82.rs#L83) uses seeds 90, 0x12345678 and 0xdeadbeef. Each trial alternates traversal over 256 compressions, selecting among eight roll and yaw frames around the 2,048 m pivot. Four ratios, both major axes, both starting orders, three placements and 20 nominal slacks give 2,880 trials. The two boundary offsets scale with the minor component to keep the grid change inside the row. The outer offset at 2:1 and 4:1 lacked a grid witness at 0.25 mm, so those cases use 0.50–5.25 mm instead of 0.25–5.00 mm.

At 50:1, seed 90, the eighth compression left cars 9 and 10 overlapping by **89.519 µm**. The nearest major coordinate can require 25 spacings of lateral compensation, beyond the former fine-grid budget of 15 plus one minor spacing. [Supported projection](../crates/i82-sim/src/vehicle.rs#L2633) allows half the axis ratio, capped at 32 major spacings when extending that budget. Near integer ratios it also keeps the nearer candidate when the improvement is below 0.001 minor spacing. With seed 90 this cut worst solver path at 4:1 from 1,004.85 to 114.87 mm and at 20:1 from 2,602.62 to 297.91 mm.

| Ratio | Frame peak / path (mm) | Solver peak / path (mm) | Combined peak / path (mm) | Min gap (µm) |
| ---: | ---: | ---: | ---: | ---: |
| 2:1 | 6.280 / 27.853 | 36.035 / 74.245 | 37.122 / 79.596 | 2.75313 |
| 4:1 | 11.223 / 30.201 | 36.946 / 117.952 | 38.251 / 119.729 | 4.71003 |
| 20:1 | 10.096 / 21.764 | 115.482 / 302.234 | 114.713 / 300.661 | 0.11816 |
| 50:1 | 16.623 / 23.652 | 68.275 / 692.645 | 70.198 / 685.175 | 0.04232 |

Each entry is an independent maximum across cars and seeds after the initial shove. Stored input minus prior output isolates frame rounding. Output minus stored input isolates solver motion. Signed totals reconstructed displacement within 1e−12 m. All 6,635,520 gaps and 48,660,480 pair rechecks cleared. Witness, anchor, deck, roof and exact repeat checks passed with the original four impulse and eight projection passes. Path still accumulates under forced recompression.

## Roll clearance and cost

[wave90_independent_dodge_roll](../crates/i82-sim/src/mission/wave78.rs#L421) crosses all 625 ordered endpoint pairs with **each** of 25 roll phases, three placements, both leaves, ends, faces and closure orders, and slopes ±0.20. Each of nine million rolls traversed 18 ticks at 80 Hz. No crossing occurred in three million runs at 1.099 and 1.100 m. All six million at 1.101–1.104 m crossed once inside the opening and finished over 0.70 m beyond it. Continuous f64 minima were **550.060 mm** to the ideal tip, **550.111 mm** to the stored tip and **550.141 mm** to the jamb. No endpoint retained contact.

[advance_narrow](../crates/i82-sim/src/pedestrian.rs#L658) first probes at the full validation radius. An all-miss chord with an exactly reconstructed endpoint can reuse every sample, subject to the travel limit. A hit restores the narrower correction probe and the full signed-error recheck. Nothing is cached across chords or geometry updates.

The five-worker sweep took 149.41 s before and 80.22 s after. All 450 sorted summaries matched. A separate temporary counter and timer around narrow movement on the 6,480,000-stride Wave 89 subset measured 395,003,140 → 221,020,828 collision calls (−44.0%) and 26.75 → 14.61 s in narrow movement. Of 34,313,202 candidate chords, 28,975,598 reused every sample. Both timed runs included instrumentation and concurrent host activity.

## Skid and RoadNoise

Static disassembly of the supplied DLL (SHA-256 `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5`) found two calls to 0x10065280 at 0x10061388 and 0x1006160c. The routine checks the current player. Both loops follow WHRF +0x808 → wheel +0x170 → material +0x40 and compare against shared +0x784.

* **Skid** checks virtual +0x150 (0x1022d600 → 0x10058790, flags & 2) and a non-null material. At 0x10067d62–0x10067e70 at least two wheel latches and 3D speed ≥1 m/s are required. Pass two stores speed at rigid body +0x3c (0x10101236).
* **RoadNoise** requires engine off, speed strictly above 3 m/s and the all-air bit clear (0x100653a8–0x100653fb). Vehicle +0x41c is engine +0x68, toggled through 0x1005fd65 and 0x1007d89e/0x1007d8c0. There is no slip veto. Open82 defensively silences both loops on a missing tile.
* [Wheel slip](../crates/i82-sim/src/vehicle.rs#L1605) follows 0x100cbeb0–0x100cc000. Air clears, a fresh latch survives, absolute lateral speed >5 m/s starts a latch. Existing latches persist for opposed spin or absolute spin exceeding absolute forward speed by >5 m/s. Front reference is zero. Rear reference uses signed RPM above 1,050 (0x10067cf6 → 0x1007d490). The old extra 5 m/s requirement on unpowered opposed spin is gone. The port treats unpowered residuals under 1 RPM as idle because its smoothed RPM otherwise keeps Wave 68 rollback latched. This tolerance is a port choice.

[Threshold and OL tests](../crates/i82-sim/src/vehicle.rs#L3079) cover adjacent f32 boundary values and 24 m10 forks across engine, handbrake, dry, expiring and active rear slick states. The eligible loops changed from Ice (10) to OL Concrete mapped to Paved-Road (1). Active oil changed rear friction from 1 to 0.3 independently. [Player loop state](../crates/i82-sim/src/lib.rs#L2205) returns silence on foot. These are continuous cues, with no per-tick one-shot events. Client mixer integration and live retail audio capture remain outside this simulation change.

## Remote generations

[wave90_interleaved_migration_and_arena_generations](../crates/i82-sim/src/lib.rs#L6075) loads m02 → m10 → m02. A remote human wrecks before each of four host changes per arena and respawns after it. Two shadows promote in place and reinsert after demotion. The human retained its token through respawn. All 21 allocations were distinct, 48 current stock/custom deliveries succeeded and 816 retired or wrong-ID deliveries failed without changing the installed chassis or token. No generation code changed.

## Determinism and verification

The host suite passed all 221 tests in 148.84 s. Clippy and rustfmt passed. All 12 host comparisons passed on x86-64 Rust 1.100.1, Docker `rust:1.97-slim-bookworm` 1.97.1, Node 26.13.0 wasm32 and headless Chromium 159.0.8154.107 wasm32. Docker and wasm omitted optional HTTP. The temporary [replay harness](PARITY_AUDIT_WAVE74.md#full-in-memory-replay) embedded 199 VFS entries (7,783,183 bytes with lengths), imported only `env.emit` and instantiated the 8,843,076-byte module separately per recording. Chromium used `--enable-features=WebAssemblyUnlimitedSyncCompilation`.

| Stream | Rows | Bytes | SHA-256 on all four runtimes |
| --- | ---: | ---: | --- |
| TRACE | 109,960 | 39,559,132 | `e958804d122354ed138359964658061e4715cd26a6b4543d7bb72bf9f1421dfc` |
| PAIR | 109,960 | 17,663,858 | `28cc7e88e8577b981c82c730e8acdb7cb30da234488f7b396a1c29ff9375e906` |
| MISSION | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR + MISSION | 109,981 | 17,665,641 | `b968f418fb2ee3d41d954ffbb8cd6d68b4dbc4fe410511f8fb7aeb88ffedd5a2` |

The original code reproduced Wave 89. Changing only opposed-spin retention reproduced the new streams exactly. Creep4 had rear spin +0.509 m/s against −3.389 and −0.866 m/s. Only 147 rows each in TRACE and PAIR differed, starting at row 15,942 in the first t09 sweep. Mission events and subsequent replays were unchanged.

```sh
objdump -d -Mintel .game-data/re/i82sim.unpacked.dll
cargo test -p i82-sim -- --test-threads=4
cargo clippy -p i82-sim --all-targets -- -D warnings
rustfmt --edition 2024 --check crates/i82-sim/src/{lib,vehicle,pedestrian,mission/wave78,mission/wave82}.rs
I82_TRACE_DRIVE=1 I82_TRACE_POST=1 cargo test -p i82-sim --lib -- \
  wave72_t09 wave72_t11 wave73_t09 wave74_t09 --nocapture --test-threads=1 |
  LC_ALL=C grep -oE '(PAIR|MISSION) .*' | sha256sum
```

## Wave 91 priorities

1. Probe noninteger ratios around 20:1 and 50:1 over 512 compressions, especially the 20:1 peak and 50:1 accumulated path.
2. Profile the remaining corrected chords with moving gates and mid-roll reversals.
3. Connect the player loop selector to both mixers and capture engine-off coast and simultaneous skid across OL. Measure retail idle convergence.
4. Repeat delayed deliveries through client retries and run all four streams on physical ARM64.
