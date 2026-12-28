# Wave 79A simulation audit

At 80 Hz, the new fixtures exposed three defects. The solver left up to **294.6062 mm** of overlap against a bunker, walkers retained **113** collision responses near the map edge, and one t17 explosion sequence charged **two deaths** to one victim. All three regressions pass after correction. The four replay digests are unchanged from [Wave 78](PARITY_AUDIT_WAVE78.md).

## Mixed masses under a narrowing roof

The [fixture](../crates/i82-sim/src/mission/wave79.rs#L12) calls the session contact solver directly with a fixed turret bunker and four to eight wheeled cars. Car masses repeat 2,400, 1,400 and 900 kg. Each starts 200 mm inside its nominal spacing and travels toward the bunker at its one-based index in m/s. The middle car rolls 0.08 rad. The ceiling starts 20 mm above the level roof at the bunker origin and falls 6 mm per meter. The deck is flat.

The [12-pass solver](../crates/i82-sim/src/lib.rs#L286) still uses four mass-weighted impulse passes. During the remaining eight, it tracks contact distance in links from each bunker. When two depths differ, [only the farther body moves](../crates/i82-sim/src/vehicle.rs#L2649). Ties and free pairs retain inverse-mass weighting. Nothing carries into the next step.

Each pair of numbers gives bunker-first / bunker-last traversal. Before correction all cases reached the cap with one fewer residual contact than the car count. Pass counts after correction include the final clearance checks and were measured with a temporary counter.

| Cars | Worst overlap before (mm) | Passes after | Minimum floor gap after (mm) |
| ---: | ---: | ---: | ---: |
| 4 | 64.21375 / 96.63105 | 7 / 10 | 49.833655 |
| 5 | 128.04127 / 162.79316 | 7 / 11 | 49.833655 |
| 6 | 169.02637 / 199.77283 | 7 / 12 | 37.110686 |
| 7 | 252.41566 / 272.83192 | 7 / 12 | 37.110686 |
| 8 | 278.56922 / 294.60620 | 7 / 12 | 24.387717 |

All ten cases ended with **zero residual contacts**, at least 0.4911423 mm between inset hulls on X and 0.49972534 mm minimum roof clearance. [Independent projections and a second solve](../crates/i82-sim/src/mission/wave79.rs#L62) checked both ends of each rolled cross section, repeated the separating-axis test and found no further position, velocity or angular velocity changes. The bunker stayed fixed. This covers a straight chain with space at one end.

## Staggered gates near 4,064 m

The [same two gates](../crates/i82-sim/src/mission/wave73.rs#L566) moved from XZ (180, 180) to (4053, 4053). The [queue](../crates/i82-sim/src/mission/wave78.rs#L143) reached 4063.0928 m. Float spacing there is 244.140625 µm. The table gives the stored bottom edge of each second wall triangle. Offsets are Euclidean distances from ideal endpoints at yaw 0.54 rad.

| Leaf | Start XZ (m) | End XZ (m) | Start / end offset (µm) |
| --- | --- | --- | ---: |
| A | 4052.142334, 4053.514160 | 4053.857666, 4052.485840 | 49.03 / 49.03 |
| B | 4057.116943, 4050.532227 | 4059.175537, 4049.298340 | 98.45 / 123.91 |

The [distance check](../crates/i82-sim/src/mission/wave78.rs#L293) compares the analytic segment with a double-precision projection onto the stored endpoints. Before correction the minima were 0.5496304 m and 0.549715188 m respectively. Of 200 samples below the 0.55 m radius by either measure, 113 still returned a collision. Rounding the triangle contact point and the pushed center can leave a correction too small to move the walker.

[Wall resolution](../crates/i82-sim/src/pedestrian.rs#L610) now adds two float spacings along the contact normal when spacing reaches 0.1 mm. The four-iteration bound remains. Boundary minima rose to **0.5501034 m analytic and 0.550156201 m stored**. No closed leaf clipped a walker. All near-contact rechecks were clear.

The close/open pairs stayed at ticks 33/183, 202/328 and 335/843 for A and 35/184, 203/353 and 507/658 for B. At the second reversal 12 walkers were still on their first crossing's destination side. Four made three crossings each and the other 20 made one each, including eight late arrivals. All 32 crossings used open leaves. All 24 stayed grounded and arrived within 1.6 m by tick 1,091. There were 88 searches and 174,905 expansions, peaking at one search and 4,189 expansions per tick. The 180 m control retained 56 crossings, 159 searches, 370,416 expansions and the same arrival tick.

## Simultaneous USER and USERcar death on t17

The [live takeover regression](../crates/i82-sim/src/mission/wave79.rs#L112) stages Groove (handle 3, team 1) firing at parked USERcar (26, team 0). Bronco1 takes over launcher ID 2 for team 2. USER (0) exits the borrowed Bronco (30) and stands 1.5 m from USERcar. At tick 31 the rocket deals 2,600 direct damage against 100 armor and 100 internal HP. A 300 HP control measures 197.45377 pedestrian damage across the rocket and wreck blasts.

Previously the wreck and pedestrian each emitted destruction for ID 1. The second event had no attacker, deducted a point and raised deaths to two. Respawn left USER on team 0 and both attacker queries misattributed the parked hit to the new occupant.

* The [death path](../crates/i82-sim/src/lib.rs#L3300) keeps the existing wreck event for the shared ID. [Scoring precedes boarding](../crates/i82-sim/src/lib.rs#L3347). ID 1 finishes with one death and zero points. Launcher ID 2 earns one kill and one point. Team scores are 1 for team 1 and 0 for team 2.
* [Respawn](../crates/i82-sim/src/lib.rs#L1683) restores 100 HP, team 1 and a single occupied player car. USER's `getVehicle` changes from −1 to 26. The borrowed Bronco returns −1.
* The [pre-boarding identity](../crates/i82-sim/src/mission.rs#L583) applies only to earlier events on that chassis. [Both VM queries](../crates/i82-sim/src/mission.rs#L2145) return 3 for USERcar and −1 for USER and the borrowed Bronco. The [next 20 ticks](../crates/i82-sim/src/mission/wave75.rs#L661) show no stale attacker, flight or score changes.

## Arena rosters and prop surfaces

The supplied `igames.cfg` identifies Golf Party as entry 0 (`m02.msa`, Country Club) and Bad Area as entry 4 (`m12.msa`, Area 49 Surface). The [roster lookup](../crates/i82-sim/src/lib.rs#L1004) uses `ais00.cfg` (234 bytes) and `ais04.cfg` (248 bytes) respectively. Missing, empty or invalid overrides fall back to `ais.cfg` (575 bytes). The [test](../crates/i82-sim/src/lib.rs#L4417) checks the original three starting slots, all seven solo and host slots, and missing-file fallback. `Golfer1`, `Golfer2` and `Golfer3` occupy slots 5–7. `Ping Envy` occupies slot 7. Existing loadouts, teams and bot count limits are unchanged.

The VFS resolved `ldm_sq.def` inside `i82.zfs` (5,132 bytes, SHA-256 `e2e2a7bcebc784088e928362fc4762d247ba2a683bd4e3e3839bca87a1f10ff9`). All 24 distinct IDs specify friction 2.0, zero rolling resistance, roughness, damage and visual quality, and Dirt audio. Particle counts are 13 None, 6 Tire_Smoke, 2 Dust_Light, 2 Dirt_Dark and 1 Grass.

[Support eligibility](../crates/i82-sim/src/world.rs#L803) uses STF flags, class and name. [Terrain materials](../crates/i82-sim/src/world.rs#L1046) come from `terr_sq.def`. Both [box caps](../crates/i82-sim/src/world.rs#L1141) and [mesh decks](../crates/i82-sim/src/world.rs#L1231) replace height and normal and clear damage, while retaining underlying friction, resistance and audio. The zero damage agrees with the table. The remaining values can differ. This audit leaves material behavior unchanged pending evidence linking prop faces to those IDs.

## Verification

Fedora Rust 1.100.1 and Docker `rust:1.97-slim-bookworm` (Rust 1.97.1) each passed `cargo test -p i82-sim -- --test-threads=4` with 176 passed and zero ignored, `cargo clippy -p i82-sim --all-targets -- -D warnings`, and `rustfmt --edition 2024 --check` on all seven edited Rust files.

The [Wave 74 procedure](PARITY_AUDIT_WAVE74.md) captured 199 successful VFS files (7,783,183 bytes framed) for the four replays. Including the four new tests brought the bundle to 328 files (20,101,888 bytes). Node 26.13.0 and headless Chromium 159.0.8154.6 each ran all eight exports in fresh wasm32 instances importing only `env.emit`. The four new tests passed separately from the replay digests. The native streams matched byte for byte. All four runtimes used one x86-64 machine. These measurements compare Open82 builds without an instrumented retail run.

| Replay output | Rows | Bytes | SHA-256 on all four runtimes |
| --- | ---: | ---: | --- |
| [TRACE](../crates/i82-sim/src/mission/wave72.rs#L12) | 109,960 | 39,559,132 | `38b9e8a9838a97eab4ff09eecb1bb4657f6eee4b488667ef259005390fd1d68d` |
| [PAIR](../crates/i82-sim/src/mission/wave75.rs#L8) | 109,960 | 17,663,858 | `c6372118867392d6ca846aaef109782ec44628f811e4ca2112c32278a6762f2d` |
| [MISSION](../crates/i82-sim/src/mission/wave75.rs#L31) | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR + MISSION in emission order | 109,981 | 17,665,641 | `6a02900d5c8bd1eda3bfdfb9af80f36e04f2a80fefa843a47b49faacd8a7d237` |

Reproduce the combined digest with the supplied data. Substitute one stream name for the grouped pattern to isolate it.

```sh
I82_TRACE_DRIVE=1 I82_TRACE_POST=1 cargo test -p i82-sim --lib -- \
  wave72_t09 wave72_t11 wave73_t09 wave74_t09 --nocapture --test-threads=1 |
  LC_ALL=C grep -oE '(PAIR|MISSION) .*' | sha256sum
```

## Wave 80 priorities

1. Put an oblique branch and a second fixed end on the eight-car chain. Separate physically impossible gaps from failures to converge within 12 passes.
2. Delay the second boundary closure until all 16 walkers have recrossed. Sweep rotated leaf endpoints through one float spacing and measure the 56-crossing case.
3. Hit USER and USERcar with different attackers in one tick and test respawn while another scripted driver holds USERcar. Compare scoring and VM queries with an instrumented retail run if available.
4. Trace an SBX ramp over ice and pavement to identify the wheel material source. Repeat all four digests on ARM64.
