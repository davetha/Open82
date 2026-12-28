# Wave 68A simulation audit

The [seven regressions](../crates/i82-sim/src/mission/wave68.rs) run at 80 Hz. The two t11 cases use the local archive in `.game-data/i82` and return early without it. Both ran here. Observed timings are diagnostic. The assertions use mission state, geometry and tolerances.

## t11 interrogation

The original threads ran from startup with the opening skipped. The test supplies lethal slug contacts to vulnerable SSS1–SSS6 within 300 m. Global 26 reached six, objective 1 completed and thread 36 selected SSS7 (handle 8). The test then sets full engine damage on the live chassis and blocks both doors during the exit timer. It leaves VM state, actor positions and steering to the simulation.

- The [VM](../crates/i82-sim/src/mission.rs) used to discard a blocked `exitVehicle` at PC 6032. The next instruction sequence repeats `sit` indefinitely. The VM now retries before the threads run while the same driver occupies the same live chassis. SSS7 stayed aboard for eight blocked ticks, exited alive after clearance and triggered phase 4.
- PC 5438 issued `exactPath` for USER, but the [session](../crates/i82-sim/src/lib.rs) kept using manual input. PC 5036 waited indefinitely for arrival. During a scripted camera, a renewed USER path now feeds the existing driving and speed controllers. A camera pop or lack of renewal drops the override. The test observed the voice event, arrival, both objectives complete and `successAll` at PC 5042. Both toolchains reached success on zero-based tick 4011.

This covers the nearby interrogation branch. Combat contacts, component failure and the obstructions are controlled inputs. Camera rendering, voice duration and the distant ending remain unverified.

## Parked van and concave barriers

The nearest parked vehicle to X 2160, Z 1944 is the Courcheval Van at X 2158.22, Z 1933.90. The walker stalled near Z 1944.41 against `aascrstt.stf`. A single forward probe could cross the thin surface and reject its outward normal. [Walking](../crates/i82-sim/src/pedestrian.rs) now checks the near side first.

When the 16 m search reaches a grid edge and gains less than 2 m toward an unresolved goal, the next granted search spans 48 m per axis from the walker. Coarse edges retain intermediate height and clearance probes. The VM still grants one search per tick, with at most 16,770 nodes and up to three probes per edge. Four starts reached door interaction range after lateral excursions over 25 m. In a 44 m wide U, the walker backed out over 22 m and finished within 1.6 m of the goal. The wider grid can still miss narrow passages or routes beyond its bounds.

## Deck support

[World probes](../crates/i82-sim/src/world.rs) already stopped seeing broken meshes. The [wheel state](../crates/i82-sim/src/vehicle.rs) retained contact until the next integration. The session now rechecks prop-supported tires after a local break and on the first remote break. Unsupported wheels lose compression and skid history immediately. A surviving front slab keeps the chassis grounded.

A rocket broke a 12 m synthetic span beneath four loaded tires. Each of the next 70 steps lost height with vertical velocity change within 0.01 m/s of gravity alone, then the car settled on terrain. The completed integration is never replayed. On a ram-enabled span, a rocket reduced HP from 150 to 90 and a 6 m/s ram broke it. Applying the break twice to a fresh session reproduced zero HP, impact velocity, one event and no support. This tests the replay API. Partial HP replication and network delivery are outside the test.

## Split traction

The [brake release](../crates/i82-sim/src/vehicle.rs) test exposed a feedback loop. RPM just above idle produced a tiny forward spin reference during rollback, keeping both rear skid flags set. Opposite spin now sustains a latch only under drive or above 5 m/s of reference speed. The existing excess-spin and lateral slip checks remain.

A 4° bank with staggered wheel tracks unloaded and reloaded one rear tire at a 5 m/s approach. With friction 0.08 and 1.9 swapped between sides, peak absolute yaw was 0.055 rad and peak yaw rate was 0.204 rad/s. Over the last 0.75 s of braking the car held on a 2° grade and rolled back 0.237–0.249 m on a 6° grade. Both rear latches cleared on release. The shallow grade also held again after reapplication. These are synthetic measurements with the fallback muscle car.

## Verification

| Check | Result |
| --- | --- |
| `cargo test -p i82-sim --lib wave68_` | 7 passed on Rust 1.100.1 and Docker 1.97.1 |
| `cargo test -p i82-sim --lib -- --test-threads=4` | 120 passed on Rust 1.100.1 and Docker 1.97.1 |
| `cargo clippy -p i82-sim --all-targets -- -D warnings` | Passed |
| `rustfmt --edition 2024 --check` on seven edited Rust files | Passed |
| `git diff --check -- crates/i82-sim` | Passed for tracked changes |

## Wave 69 priorities

1. Run t11 beyond the 350 m navigation gate through the phase 5 ending and separately kill the survivor to verify failure.
2. Test cinematic USER path cancellation on nested camera pushes, skips and on-foot transitions.
3. Route walkers through a narrow opening beyond 16 m and close a moving gate midway through a coarse edge.
4. Break t09 Bridge11 under moving traffic and compare wheel contact through delayed and duplicate network updates.
5. Repeat the split crest on the bus and cab-over with worn brakes, powered reverse and a second unload during rollback.
