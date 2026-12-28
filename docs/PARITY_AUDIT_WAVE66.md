# Wave 66 simulation audit

The [nine regressions](../crates/i82-sim/src/mission/wave66.rs) ran with local game data in `.game-data/i82`. Session tests use the 80 Hz fixed step. The retail cases return early when the data directory is absent. These results describe the Rust simulation. Retail frame timing and end-to-end chapter completion remain unverified.

## Entry and replacement drivers

- **t04, t17 and t25** started on foot with a reachable parked chassis. The intro scripts can move the user, so the tests signal the skip before boarding and steer back to the car using player inputs. Each session checks the HUD prompt, entry, exit, turning back and re-entry. The scripted teleports remain intact.
- **t11** previously left SSS1 at PC 6650. Approaching from the front stopped the walker 1.5 m from the chassis center, outside the 1.8 m door range. [Mission steering](../crates/i82-sim/src/mission.rs) now aims a pedestrian's `pathToTarget` at the nearest clear door of a usable car. The test runs all threads from startup. After 20 ticks it checks a boxed-in dismount, removes the obstructions, unseats SSS1, destroys the old car, places BlownUpCar 13 m away and sets phase global 19 to 1. Over the next 240 continuous ticks SSS1 walks over 8 m, boards and resumes attacking. The phase setup is staged.
- [Door checks](../crates/i82-sim/src/pedestrian.rs) mirror the offset in chassis coordinates and follow the changing height along the approach. The old center-height cap could discard the uphill deck and select terrain far below. A drop of 2.6 m or more now rejects that exit. On a synthetic banked deck 12 m above the start, both the fallback car and t25 use the uphill door, stay seated when both doors are blocked and allow re-entry after reopening. Scripted drivers keep their seats and identities when no exit is clear.

## Walking around obstacles

The [local search](../crates/i82-sim/src/pedestrian.rs) extends 16 m in each direction at 0.25 m lateral and 0.5 m forward spacing. Two fixed arrays of 8,385 16-bit indices replace the growing queue and full-width parent indices. Waypoint storage is reused. The VM permits one search per tick across walkers and each walker waits 0.5 s between searches. Gate collision changes trigger a shortcut check on retained routes. Live, visible mission pedestrians now participate in [gate activation](../crates/i82-sim/src/lib.rs).

A walker crossed 1.2 m openings centered 3.25 m and 12.75 m off axis, clearing the pocket and arriving within 1.6 m. Eight simultaneous walkers stayed behind a closing mesh leaf and reached their goals after reopening. Over 600 ticks each performed at most four searches and no tick ran more than one. These are operation counts. The grid still probes a single elevation and does not guarantee routes outside the search area.

## Blast distance and replay

[Prop damage](../crates/i82-sim/src/world.rs) uses aggregate bounds for rejection, then measures the closest active floor or wall triangle and individual oriented boxes. Inactive leaves contribute no contact. Collider-free breakaways retain their bounds. The direct-hit radius shares the [projectile probe](../crates/i82-sim/src/weapons.rs) of 0.35 m.

An empty corner of an L-shaped structure took zero damage. Two overlapping placements each took 75 damage per 100-damage blast at 2 m with a 4 m radius, even where both walls were equally close. They broke on separate blasts. Duplicate, reverse-order replay into a fresh session preserved each first velocity, removed both meshes and emitted two break events. The existing replay helper needed no change. A separate supporting-plane check measured 75 ± 0.05 damage at 2 m from the real t09 Bridge11 and PTower meshes. Network transport and partial-HP synchronization were outside this test.

## Brakes and camera completion

[Parking hold](../crates/i82-sim/src/vehicle.rs) now requires sufficient remaining rear brake torque against downhill load. Both rear tires must carry load. The handbrake keeps the service pedal in braking mode within the changeover band. On a 15.8° slope the standard car held at all four nonzero brake tiers and entered reverse on the first release tick. Failed brakes, a weak brake package at 25% torque and a diagonal edge unloading one rear wheel allowed rollback. Neither 29.9° nor 30.1° triggered static hold. The existing tire grade factor is unchanged.

[Camera completion](../crates/i82-sim/src/mission.rs) remains immediate by default. An opt-in host can poll the pending transition and acknowledge its generation. An interrupted transition's stale callback cannot finish its successor. A scripted cut or `popCam` clears the wait. The regression exercises completion and keypress skip through all three predicates. There is no client callback integration or inferred cutscene duration in this wave.

Objective one binds directly to Skye in t04, ALEXUFO then ALEXCHOP in t17, and ronny in t25. The t17 script checks the first death at PC 4856 and the second at 4941 before success at 4951. Tests check the handoff and a moving early reveal with no proximity instruction. These are explicit mission mappings. OBX text supplies no target handle.

## Verification

| Check | Result |
| --- | --- |
| `cargo test -p i82-sim --lib wave66_` | 9 passed, 94 filtered |
| `cargo test -p i82-sim --lib -- --test-threads=4` | 103 passed, 0 failed |
| `cargo clippy -p i82-sim --all-targets -- -D warnings` | Passed |
| `rustfmt --edition 2024 --check` on all seven edited Rust files | Passed |
| `git diff --check -- crates/i82-sim` | Passed for tracked changes |

## Wave 67 priorities

1. Reach t11's replacement phase through gameplay and script events without setting global 19 or moving the replacement chassis.
2. Profile search time on dense retail maps and test multi-level routes, moving goals and queues of more than 40 blocked walkers.
3. Verify same-tick salvos through a collapsing span and late-join destruction snapshots over the network.
4. Measure brake release and rollback on heavy retail chassis with asymmetric traction and changing rear wheel loads.
5. Integrate camera acknowledgements with the host, then trace interrupted transitions and target changes through the full t17 sequence.
