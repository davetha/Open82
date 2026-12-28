# Wave 70A simulation audit

The [six regressions](../crates/i82-sim/src/mission/wave70.rs) run at 80 Hz. Four use the supplied archive in `.game-data/i82` and return early if absent. The camera and walker tests use synthetic scenes. Both test environments had the archive.

## t11 boundary and escape

- **GroundZero.** After SSS7 exits alive, USER is staged 10 m above the anchor plane to isolate the horizontal check. Thread 36 selects phase 4 and TEndPath1 at 350 m and one representable world X coordinate inside it. One step outside (about 0.24 mm) selects phase 5 and TEndPath. The current inclusive comparison passed. The original executable was not run for comparison.
- **Escape.** After the six earlier kills, the test places the intact, occupied SSS7 at each current SSSEscapePath target. The script advances the route and sets global 33. Thread 36 leaves the two strict timer waits after 6 and 51 deciseconds respectively, then calls `failAllObj` at PC 4981 with the kill count still six. Only objective 1 remains complete. No timer or VM changes were needed. In an unstaged probe SSS7 had not reached the escape trigger after 10,000 ticks, so autonomous completion remains open.

## Cameras and vehicle ownership

A nested push left the previous transition eligible for acknowledgement until the next camera command. The [VM](../crates/i82-sim/src/mission.rs) now clears both the command and pending generation on push. The regression delays the inner command by one tick, dismounts USER, takes a second chassis with a different wheelbase and door, then delays acknowledgement of the resumed transition for 16 ticks. Stale and duplicate completions fail. Only the current generation releases the wait.

Manual entry retained the displaced driver's navigation and lock state. Both entry paths now use [the same seating routine](../crates/i82-sim/src/vehicle.rs) to clear AI routes, recovery timers and missile locks. The [session](../crates/i82-sim/src/lib.rs) resets weapon selection and drops a target that has become the player's own car. USER follows the new chassis, USERcar stays with the original, and the displaced guard appears once on foot. Repeated exactPath calls leave manual braking and release intact. Rendering and host transport were outside this test.

## Rotated gate

In the initial four-walker run, three failed to cross in 900 ticks on both compilers. Walkers waiting for a search could slide sideways, and small rounding errors could choose a direction on a head-on approach. The [planner](../crates/i82-sim/src/pedestrian.rs) now holds while awaiting a grant, suppresses negligible tangential input and retries the fine grid after a gate change when no route remains. It retains a deterministic side choice after the last wide search.

Five walkers approached a 1.20 m opening on a 0.12 rad incline with 0.54 rad yaw. One faced the leaf and four needed detours. The gate cleared at tick 113 and all arrived by tick 380 in 19 searches. Each tick stayed within one search and 16,770 expansions. Near-side clearance was at least 0.54 m while solid and elevation stayed within 2 mm of the slope. The test does not model collisions between walkers.

## Convoy and heavy vehicles

- **t09.** Creep3 and Creep4 were staged abreast at 4 m/s across the Bridge11/Bridge12 seam. Both replay orders and duplicate notifications released only the affected axle first, then all tires immediately. Both cars descended every unsupported tick with vertical velocity within 0.01 m/s of the gravity update. Each contacted the submerged terrain about 27 m below at over 30 m/s and settled within 1 cm with four tires loaded. Breaks were delivered between the same two physics steps. The test allows transient penetration up to the existing 1.15 m recovery threshold.
- **Reverse braking.** Sixteen runs covered busstock and trkstock, either rear flat, both friction layouts, 2° and 6° grades, a 4° bank and 0.625 brake damage. Above 4 m/s in reverse the forward pedal applies service braking. Reapplying it during the second unload reduced reverse speed by 0.081–0.121 m/s at reload versus coasting. A matched inflated tire changed drag only on the supported side. The track is synthetic. Neither physics scenario required solver changes.

## Verification

| Check | Result |
| --- | --- |
| `cargo test -p i82-sim --lib wave70_` | 6 passed on Rust 1.100.1 and Docker 1.97.1 |
| `cargo test -p i82-sim --lib -- --test-threads=4` | 133 passed on both |
| `cargo clippy -p i82-sim --all-targets -- -D warnings` | Passed on host |
| `rustfmt --edition 2024 --check` on six edited Rust files | Passed |
| `git diff --check -- crates/i82-sim` | Passed for tracked changes |

## Wave 71 priorities

1. Trace SSS7's first missed escape waypoint under autonomous driving and reach the t11 timer without pose staging.
2. Exercise scripted exit and entry in one VM tick with a pending camera acknowledgement and a previously blocked door.
3. Close the inclined gate during a crossing, reopen it twice and measure fairness with walkers approaching from both directions.
4. Delay the second t09 span break for several physics steps and check pitch, axle release and terrain penetration at convoy speed.
5. Hold reverse service braking through the 4 m/s changeover with a rear flat and verify gear direction and skid release.
