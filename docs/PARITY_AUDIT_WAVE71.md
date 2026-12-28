# Wave 71A simulation audit

The [six regressions](../crates/i82-sim/src/mission/wave71.rs) run at 80 Hz. Four require the supplied archive in `.game-data/i82` and return early without it. Both builds exercised all four. The camera and gate scenes are synthetic. These are simulation measurements. The original executable was not run.

## Scripted teams and feed

The first `set_team_count(0)` reproduced the extra “Mode switched to Kill Fest” message. The [arena loader](../crates/i82-sim/src/lib.rs) had already zeroed all four a02 teams and all 18 t11 teams before that call. It now uses the scripted MSA placements, including the separate chassis for an on-foot start. The a02 teams are 1, 2, 2, 2. On t11 USER and Groovecar are team 1 and SSS7 is team 2.

The session normalizes team counts before comparing them and skips unchanged values. Changing a scripted count updates persisted options without rebuilding the mode. Explicit mode changes preserve mission teams. Counts 0, 1, 2, 5, 4, 0 preserved every vehicle team, feed entry and the running clock. A regular m03 match still rebalanced on changes and retained its clock when 5 normalized to the existing 4.

## Autonomous t11 escape

No waypoint was missed. Before the team fix, the host was still pursuing target 22 at the old 10,000-tick cutoff and set global 33 at tick 11,783. Restoring mission teams changed the approach to the first few targets. No driving AI, arrival radius or timer changes were needed.

After six projectile kills, the test sends idle input only. SSS7 remained active and occupied, advanced through all 28 SSSEscapePath targets in order within the 18 m horizontal radius and left the kill count at six. Thread 36 waited 6 then 51 deciseconds, executed `failAllObj` at PC 4981 and reported failure with only objective 1 complete.

| Ticks from survivor selection | Host Rust 1.100.1 | Docker Rust 1.97.1 |
| --- | ---: | ---: |
| Target 2 selected, zero-based | 423 | 423 |
| Final target selected | 9,270 | 9,268 |
| Global 33 set | 9,489 | 9,486 |
| Failure event | 9,946 | 9,938 |

## Camera and ownership

Both doors of both cars were blocked when the script requested the guard's exit by chassis handle. The pending retry stayed bound to the guard. After removing the barriers, the guard exited and USER executed `exitVehicle` and `enterVehicle` in one VM tick. USER owned the truck, USERcar stayed empty, the self-target cleared and exactly one live guard remained on foot. The same generation remained pending for 16 ticks. Stale and duplicate acknowledgements failed. A valid acknowledgement finished the wait and popped the camera on the next tick.

## Bidirectional gate

Initially four of six walkers stalled for 900 ticks. A closing leaf erased the next detour point and the new search grid turned away from the 1.20 m opening. The [walker](../crates/i82-sim/src/pedestrian.rs) now brakes while retaining the route for up to 1.1 seconds, roughly one gate stroke. Collision sweeps continue and a persistent obstruction permits replanning.

At 0.54 rad yaw and 0.12 rad incline, the leaf cleared at tick 73, closed at 84 and 172 and reopened at 163 and 253. All six overlapped its sweep at the second closure. Each stayed at least 0.54 m on the approach side while solid. All crossed at tick 264 and arrived by 436. Each walker got a search in the first six ticks. The 24 searches peaked at one search and 4,472 expansions per tick against a 16,770 limit. Maximum elevation error was 0.00000155 m. The test excludes walker-to-walker collisions.

## Convoy and braking

- **t09.** Creep3 and Creep4 were staged abreast at Creep3's live speed of 21.78815 m/s on the host and 21.78807 m/s in Docker. Both remained astride the Bridge11/Bridge12 seam for five physics steps (62.5 ms) between breaks. Only the surviving axle carried load. Pitch after the delay was +0.013304 and +0.011542 rad with Bridge11 first, −0.013310 and −0.011548 rad in reverse order. All wheels released immediately after the second break. Both cars followed gravity for the first 75 steps and contacted the rising bank after 87–88 steps. Peak chassis-origin penetration was 1.136368 m on the host and 1.136367 m in Docker, close to the 1.15 m recovery limit. By step 580 each chassis had tire or roof support and vertical speed below 0.05 m/s.
- **Reverse braking.** Eight flat-track runs covered busstock and trkstock, either rear flat and 0.625 brake damage, with and without a brief handbrake lock just above 4 m/s in reverse. With the forward pedal held from 8 m/s in reverse, the bus and truck shifted once into first at ticks 141 and 115 and crossed zero at 177 and 144. Induced rear skids fully released at 488 and 426. The service-only runs stayed in grip. Signed speed increased monotonically over 560 steps with a maximum change of 0.13409 m/s per step.

## Verification

| Check | Host | Isolated Docker builder |
| --- | --- | --- |
| `cargo test -p i82-sim --lib wave71_` | 6 passed | 6 passed |
| `cargo test -p i82-sim --lib -- --test-threads=4` | 139 passed | 139 passed |
| `cargo clippy -p i82-sim --all-targets -- -D warnings` | Passed | — |
| `rustfmt --edition 2024 --check` on five edited Rust files | Passed | — |

Repeated runs reproduced the logged measurements within each build. Gate and braking results matched across builds. Cross-build simulation timing differed by up to eight ticks (100 ms) on t11. With Bridge11 first, Creep4's maximum penetration was 0.508416 m on the host and 0.499219 m in Docker. The checks establish the same mission outcomes and physics bounds, with measurable trajectory differences.

## Wave 72 priorities

1. Trace the first divergence in t11 steering and t09 contact state across builds using identical input recordings.
2. Exercise gate closures beyond the 1.1 s retry interval with an alternate passage, then reopen the original route.
3. Sweep convoy speed and break delay near the 1.15 m recovery threshold and record wheel, roof and chassis contact separately.
4. Check allegiance after USER changes chassis in a real on-foot mission and after a blocked guard retry is interrupted.
