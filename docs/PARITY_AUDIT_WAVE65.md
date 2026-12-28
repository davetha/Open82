# Wave 65 simulation audit

## Scope

The three [Wave 65 regressions](../crates/i82-sim/src/mission/wave65.rs) use an in-memory mission, synthetic collision geometry and the 80 Hz simulation. They extend the [Wave 64 audit](PARITY_AUDIT_WAVE64.md). The wider simulation suite also exercised the locally installed game data. The new scenarios establish simulation behavior. Retail timing, network delivery, rendering and continuous chapter progression remain unverified.

## Prop destruction

[SimWorld::break_prop](../crates/i82-sim/src/world.rs) owns the transition for vehicle impacts, direct shots, splash, script destruction and remote replay. It keeps the original placement index, zeros HP, stores the first velocity and emits one `PropBroken`. The world associates meshes by placement ID, so the helper disables every matching mesh, including a separate gate leaf. Destructible boxes now have the same ownership and leave all collision queries when removed. Previously those boxes remained solid. Mission actor lookups prefer the live breakable over a matching gate animation.

The regression drives each source through the session. It replays the break, sends an unknown ID, runs the script's `destroy` and `isDead` calls, then advances the gate. The matching deck and box lose support and collision, the unrelated mesh stays active and the first velocity survives. Script actions are applied after VM dispatch, so the script checks death on its next tick.

[Projectiles](../crates/i82-sim/src/weapons.rs) now deliver prop damage at impact. The old proximity check could damage a prop repeatedly during flight and missed splash beyond the probe. A segment sweep covers windows and breakaways without solid colliders. The direct probe is 0.35 m and retains the 40 damage minimum. Splash uses quadratic falloff from the nearest point of the prop's oriented bounds. Those bounds approximate irregular meshes.

## Pedestrians and vehicle entry

[Pedestrian steering](../crates/i82-sim/src/pedestrian.rs) now searches a local 41 by 41 grid at 0.5 m spacing after an obstruction. It retains waypoints, checks the next one against current collisions and falls back to wall following beyond the search area. The walker clears the L-shaped corner, avoids a 0.9 m gap and uses a 1.3 m opening. Both runs finish within 1.6 m of the goal with clearance checked every tick. An off-grid opening or a longer concave route can still require a wider search.

The [player interaction and HUD](../crates/i82-sim/src/lib.rs) share vehicle selection. Both player and [mission entry](../crates/i82-sim/src/mission.rs) check speed at most 5 m/s, distance at most 1.8 m horizontally from either door, vertical separation below 2.6 m, facing dot product above 0.3 and a clear approach with headroom. Within 0.35 m of the door, facing uses the car center. The script retains its additional strict 4.5 m center-distance gate. Repeated blocked attempts leave occupancy and the scripted pedestrian intact. Clearing the obstruction allows entry.

## Physics and weapons

- A 2 m drop reaches the suspension travel limit and settles with less than 0.02 m residual wheel travel and speed below 0.05 m/s. The bump-stop solver needed no change.
- On a 15.8° deck, holding the service brake together with the handbrake disabled static hold. The car moved 1.73 m downhill along Z over four seconds. [Parking hold](../crates/i82-sim/src/vehicle.rs) now survives the combined input with functioning brakes and both rear tires planted. Both handbrake cases finish within 0.2 m of the start and below 0.01 m/s. The brake-only reverse changeover is unchanged.
- A 200-damage shot gives the directly hit car 200, a car at half radius 150 and a car on the boundary zero. The pedestrian direct hit costs 50 HP once. Ordinary pedestrian splash retains its 110 HP scale and costs 82.5 HP at half radius. Visual replays and already-accounted direct blasts no longer apply extra local damage. The actual blast radius replaces the previous 3 m minimum.
- Turret slew now respects rates below 0.1 rad/s, including zero. A 0.1 s step at 2 and 0.05 rad/s moves yaw and pitch by 0.2 and 0.005 radians respectively. The test also checks shortest-path yaw wrapping and both pitch limits of −15° and +45°.

## Verification

| Check | Result |
| --- | --- |
| `cargo test -p i82-sim --lib wave65_` | 3 passed, 91 filtered out |
| `cargo test -p i82-sim --lib -- --test-threads=4` | 94 passed, 0 failed |
| `cargo clippy -p i82-sim --all-targets -- -D warnings` | Passed |
| Rustfmt with edition 2024 and child traversal disabled | Passed on edited Rust files |
| `git diff --check -- crates/i82-sim` | Passed for tracked changes |

## Wave 66 priorities

1. Run the parked starts in t04, t17 and t25 and the t11 replacement walk continuously, including blocked doors, banked vehicles and elevated decks.
2. Measure route cost with many walkers, moving gates and concave walls beyond 10 m. Test narrow gaps at different grid offsets.
3. Compare splash on irregular structures with triangle contacts and test overlapping breakables, successive blasts and late-join replay.
4. Exercise hill hold with partially failed brakes, one unloaded rear wheel and grades near the cutoff. Check reverse engagement after releasing the handbrake.
5. Carry forward Wave 64 camera completion and objective binding work. Test interrupted transitions, skips and early reveals without proximity queries.
