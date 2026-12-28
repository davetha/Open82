# Wave 64 simulation audit

## Scope

Five regression tests exercise the Rust simulation on flat terrain with original in-memory scripts and placements. They require no external game files. The results cover simulation behavior only. No DLL disassembly or retail scripts were used for this audit.

Continuous retail progression remains unverified for each of `t03`, `t05`, `t06`, `t08`, `t11`, `t21`, `t23` and `t25`. The parked starts in `t04`, `t17` and `t25` and the replacement walk in `t11` also remain unverified. There is no claim of universal chapter coverage or a comparison of DLL modes `0x14` and `0x16`.

## Objective progression

The scenario in [wave64.rs](../crates/i82-sim/src/mission/wave64.rs) starts at instruction zero and runs through `SimSession::step`. Neither branch edits the instruction pointer, stack or mission flags.

| Stage | Observed result |
| --- | --- |
| Camera completion | Before the change the first reveal never ran. The simulation has no pending camera animation, so `isCamDone` and `waitForCamera` now return true like `camIsArrived`. This does not model cutscene duration. |
| First objective | The van moves 12 m while the thread waits for a gate. Its beacon updates without another proximity query. |
| Switch | An interaction opens the gate, completes objective one and clears the actor marker. The next tick binds the fixed path point. |
| Success | The pedestrian runs to the point using turn and movement inputs. The mission succeeds and both text and marker clear. |
| Failure | Destroying the van before arrival triggers failure and clears text and marker. |
| Concurrent objectives | A second script binds an actor behind a foreground objective. Completing the foreground objective restores the actor marker. Destroying the actor clears it. |

[MissionRuntime](../crates/i82-sim/src/mission.rs) now stores an actor handle or fixed position for each bound objective and resolves the foreground target once per tick. A thread can update its own background objective. Explicit structure targets retain precedence. A reveal alone supplies no destination. Numeric markers in free text are not interpreted.

## Movement and vehicle findings

- [Session initialization](../crates/i82-sim/src/lib.rs) previously used a pedestrian placement 10 m from the parked car in the test map, so the first interaction missed. The new start checks the door approach and headroom, faces the car and tries the opposite side when blocked. A rotated vehicle with one obstructed door is enterable on the first input. If all candidates are blocked, the session keeps the original pedestrian placement. This can put the car outside interaction range.
- [Pedestrian movement](../crates/i82-sim/src/pedestrian.rs) previously stopped at `(150, 0, 157.25)` with zero lateral displacement. Steering along the wall tangent now takes the walker around a 6 m wall. Over 480 ticks it moves more than 3.5 m sideways and finishes within 1.6 m of the goal. The test checks clearance every tick. This local strategy can still get trapped in concave obstacles.
- [Wheeled vehicle physics](../crates/i82-sim/src/vehicle.rs) and mission vehicle selection now share the rounded damage tiers. At 60 m/s the test observes gears 4, 2, 1, 1 and 0 at transmission damage 0.374, 0.375, 0.625, 0.874 and 0.875 respectively. Engine damage 0.875 produces zero RPM and neutral. Both failures disqualify a replacement car. Reverse behavior is unchanged.
- Spawn and reset initialize rollover state from vehicle orientation. The replacement search excludes locked and overturned cars. The test confirms an inverted empty car becomes usable after righting.
- The existing [evade steering](../crates/i82-sim/src/ai.rs) biases the goal away from a nearby pursuer, bounds displacement by 40% of remaining distance and leaves the arrival point and distant-threat goal unchanged. No additional steering mode was introduced.

## Verification

| Command | Result |
| --- | --- |
| `cargo test -p i82-sim --lib wave64_` | 5 passed, 0 failed, 86 filtered out |
| `cargo test -p i82-sim --lib pedestrian::tests` | 4 passed, 0 failed |
| `cargo clippy -p i82-sim --all-targets -- -D warnings` | Passed |
| `rustfmt --edition 2024 --config skip_children=true --check` on edited Rust files | Passed |
| `git diff --check -- crates/i82-sim` | Passed for tracked changes |

## Wave 65 priorities

1. Add a camera completion signal and test interrupted transitions, skips and headless execution.
2. Provide explicit objective-to-target metadata for missions that reveal objectives before any proximity check.
3. Add route recovery for pedestrians facing concave walls, blocked passages and moving obstacles.
4. Exercise vehicle entry on banks, elevated decks and crowded starts with several candidate cars.
5. Test evasion in closed-loop driving scenarios with crossing threats and narrow routes, measuring clearance and arrival.
