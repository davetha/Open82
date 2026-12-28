# Wave 69A simulation audit

The [seven regressions](../crates/i82-sim/src/mission/wave69.rs) run at 80 Hz. Four use the supplied archive in `.game-data/i82` and return early if it is absent. Both toolchains ran all seven with the archive present.

## t11 endings

Both runs start the original threads, skip the opening and supply slug contacts to SSS1–SSS6. Thread 36 selects SSS7 after objective 1 completes. No VM state is injected.

- **Distant ending.** The test disables SSS7’s engine and stages USER 340 m east of GroundZero at 15 m/s. USER crosses 350 m while SSS7 is aboard. The survivor exits alive at a measured USER distance of 371.1 m. Phase 5 teleports USER to TEndPath. Thread 38 waits at PC 5105 and calls `successAll` at 5115, completing both objectives.
- **Failure.** A lethal contact after SSS7 lands with the driver aboard raises global 26 to seven. Thread 36 calls `failAllObj` at 4948. The test checks `is_failed()`, the mission’s nonempty failure quip, cleared objectives and beacon, and no further result for 80 ticks. Only objective 1 remains completed.

## Cinematic control

The [session](../crates/i82-sim/src/lib.rs) consumed the previous frame’s route before checking skip input. It now checks the same input used by the VM before driving. The [VM](../crates/i82-sim/src/mission.rs) counts nested camera pushes and clears the current route on each push or pop. An outer shot can renew its path after an inner pop. A skip or dismount suppresses renewal until a fresh outer push. Mission completion also clears the route.

A synthetic script renews USER `exactPath` across two push/pop pairs. A one-frame handbrake input reaches the car immediately. Both forced and scripted exits restore on-foot control, and reboarding leaves manual control intact. These checks cover simulation input and headless camera state. Rendering and recorded dialogue timing remain untested.

## Walker clearance

The 0.75 m lateral grid missed narrow openings, and sliding along the obstruction rotated the next search away from the gap. The [planner](../crates/i82-sim/src/pedestrian.rs) now waits at a blocked approach and retries with columns inset by 0.25 and 0.50 m on separate search grants. The 48 m reach, 16,770-node limit and intermediate probes remain bounded. The extra passes can each cost a 0.5 s retry interval.

A closing gate could activate less than one stride ahead and push the walker out on the far side. On a gate revision the walker now resolves overlap before moving. A 1.20 m gap at offsets +22.50, +22.25 and −22.00 m took two to four searches. The test stages the last part of gate closure during a 1.5 m edge, checks near-side clearance every solid tick and reaches the goal after reopening. Arbitrarily angled passages and routes outside the search window remain unverified.

## Bridge11 and heavy vehicles

- **t09.** Creep3 reached the middle of Bridge11 under convoy AI at about 21 m/s. A no-splash rocket broke the deck and released all four tires immediately. A second run retained contact for six ticks of delay, then released on `apply_remote_prop_broken`. Both runs showed zero HP, inactive meshes, matching impact velocity and one break event. Immediate and mid-fall duplicates had no effect. Vertical velocity followed gravity within 0.01 m/s per tick for 36 host and 30 peer ticks. This exercises the replay API through early free fall. It excludes transport, position reconciliation and landing.
- **Split crest.** The retail bus and cab-over entered a synthetic 4° bank at 5 m/s on 2° and 6° grades, swapping friction 0.08 and 1.9 between sides. With brake damage 0.625, reaching 0.1 m/s took 1.01–2.85 m more forward travel than with healthy brakes. Powered reverse outpaced coasting after 0.25 s. The same rear tire unloaded and reloaded in both directions while the opposite rear stayed loaded. Reverse reload speeds ranged from 5.10 to 6.16 m/s. Neither vehicle nor bridge physics required changes.

## Verification

| Check | Result |
| --- | --- |
| `cargo test -p i82-sim --lib wave69_` | 7 passed on Rust 1.100.1 and Docker 1.97.1 |
| `cargo test -p i82-sim --lib -- --test-threads=4` | 127 passed on both |
| `cargo clippy -p i82-sim --all-targets -- -D warnings` | Passed on host |
| `rustfmt --edition 2024 --check` on six edited Rust files | Passed |
| `git diff --check -- crates/i82-sim` | Passed for tracked changes |

## Wave 70 priorities

1. Exercise t11 at exactly 350 m and test the survivor escape timer without a lethal hit.
2. Interrupt nested camera transitions with delayed acknowledgements and reboard a different chassis during the same shot.
3. Approach a rotated narrow gate on a slope with multiple walkers sharing the search budget.
4. Break adjacent t09 spans out of order while two convoy vehicles straddle a seam. Follow both through terrain contact.
5. Repeat the heavy reverse traversal with one blown rear tire and brake reapplication during the second unload.
