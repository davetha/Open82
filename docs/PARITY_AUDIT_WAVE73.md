# Wave 73A simulation audit

All five [Wave 73 regressions](../crates/i82-sim/src/mission/wave73.rs) and all 150 simulation library tests passed on both Linux builds. The builds agreed byte for byte on **76,916 vehicle steps and 1,032 near-vertical poses**. Tests ran at 80 Hz. Both builds used the same local archive and CPU. These are measurements of Open82. The original executable and a live network match were outside this run.

## Race and Training Tape 1

[Session setup](../crates/i82-sim/src/lib.rs) now excludes Race from mission loading, even with bots enabled. Before the change the first check failed because a01 loaded its script. On both a01 and a02 the new test checks that the race runtime exists, the mission runtime is absent, and the player owns the occupied first car. Neither course emitted a mission objective or voice event over 160 idle ticks.

There was a second issue in a01 Kill Fest. The loader recognized parked cars only by the placeholder filename `user.vdf`. Tape 1 places USER as `taurus.stf` and USERcar as `pergen01.vdf`. The simulation created an extra occupied car at USER. It now recognizes the named VDF, honors a player vehicle override, and starts USER on foot **8.831636 m** from the single USERcar at the two authored positions. Trip missions retain their existing door placement for the placeholder VDF.

The first two tape prompts both point at USERcar. The earlier Wave 55 test forced an exit, then set occupation and control fields directly. It now walks toward the car after the approach prompt, allows 16 seconds for the opening and approach, and boards through the interaction command. The original VO and objective progression checks and the Wave 56 map beacon check pass.

## YXZ extraction and steering

The sweep uses yaw 0.37 rad, rolls 0, 0.83, −1.75 and π, and 129 pitches around each of ±π/2 in steps of one `f32::EPSILON`. Of 1,032 samples, 255 took the existing zero-roll branch at horizontal magnitude ≤ 16 ε. Eight further cases check both quaternion signs for horizontal vehicles rolled ±π/2 or ±π.

| Metric on the pole sweep | Before | After |
| --- | ---: | ---: |
| Maximum quaternion reconstruction error | 0.040533807 | 0.0000018859243 |
| Maximum change in steering between adjacent pitches | 2.0 | 0.011393811 |

The error is the smaller Euclidean distance to the source quaternion or its negative. At the pole yaw and roll are coupled, so separate Euler components can wrap while the represented rotation stays continuous. Just outside the lock threshold, cancellation in single-precision matrix entries corrupted the two angles. [Vehicle extraction](../crates/i82-sim/src/vehicle.rs) evaluates the affected quaternion products and `atan2` in double precision below √ε. The common scale cancels. [AI steering](../crates/i82-sim/src/ai.rs) fades the turning command to zero within √ε rad of vertical, where the horizontal heading reverses. Ordinary driving retains the previous calculation.

### Cross-build replay

Fedora Rust 1.100.1 with glibc 2.44 and Docker `rust:1.97-slim-bookworm` Rust 1.97.1 with glibc 2.36 ran on the same x86-64 host. Each trace contained 31,837 rows each for Creep3 and Creep4, 13,242 for SSS7 and 1,032 pose rows. The first 43,872 vehicle rows still match the [Wave 72](PARITY_AUDIT_WAVE72.md) digest. The t11 escape and failure steps remain 12,785 and 13,242. The complete extracted stream has SHA-256 `d0ba0e815df21df997667a8700536dd5e19cea58a05a173e666f2006a0386bc3`.

```sh
I82_TRACE_DRIVE=1 cargo test -p i82-sim --lib -- wave72_t09 wave72_t11 wave72_heading wave73_singular wave73_t09 --test-threads=1 --nocapture | grep -oE '(TRACE|POSE) .*' | sha256sum
```

A temporary test-only export built for `wasm32-unknown-unknown` with Fedora Rust and wasm-ld ran in Node 26.13.0. It received the native quaternion bits and returned the three angles from `reset_at` and the steering command from `ai::drive` in the same empty scene. The three Wave 72 heading pairs matched exactly. Initially all Euler outputs matched and four steering outputs differed by up to 9.313225746154785 × 10⁻¹⁰. Evaluating the heading sine and cosine in double precision inside the vertical band eliminated all four differences. The final comparison matched all 4,128 output words. The temporary exports were removed. This checks the target's math on fixed inputs. Full mission physics, native non-glibc libm and browser execution remain unverified.

## Staggered t09 deck collapse

After the 6,856-step approach, the test stages Creep3 and Creep4 at 21.788151 m/s along +Z with a 3.5 m longitudinal stagger, lateral offsets of −3 and +3 m and yaws of +0.42 and −0.42 rad. Lead is the nominal Creep3 offset past the seam at the first break. Bridge11 breaks first. Only wheel index 2 on Creep3 retains compression, while Creep4 still has all four tires on Bridge12. Creep3 rolls clear before the second break. In the last case Creep4 retains only wheel 3 when Bridge12 breaks. Both cars immediately unload and no stale deck flags return over 1,600 further steps per car.

Pairs give Creep3 then Creep4. Ticks count from the second break. Contact is the first grounded wheel or positive corner penetration. Upright marks the end of the first 40 consecutive grounded steps with body up.y above 0.5.

| Lead (m) | Delay (ticks) | Creep4 tires left | Contact | Upright | Peak origin depth (m) | Largest one-step rise (m) |
| ---: | ---: | ---: | --- | --- | --- | --- |
| 1.1 | 5 | 3 | 80 / 94 | 310 / 426 | 0.043732 / 1.150000 | 0.113518 / 0.137358 |
| 1.1 | 10 | 2 | 75 / 92 | 330 / 673 | 0.169100 / 0.138210 | 0.113411 / 0.087461 |
| 1.1 | 15 | 2 | 70 / 92 | 329 / 292 | 0.169100 / 0.016986 | 0.113035 / 0.086195 |
| 1.4 | 5 | 3 | 79 / 93 | 343 / 291 | 1.150000 / 0.007617 | 0.107671 / 0.093318 |
| 1.4 | 10 | 2 | 74 / 90 | 317 / 283 | 1.150000 / 0.017272 | 0.092667 / 0.102216 |
| 1.4 | 15 | 1 | 69 / 89 | 312 / 273 | 1.150000 / 0.162800 | 0.092667 / 0.097826 |

Creep4 reached the port's 4.5-second automatic recovery threshold at tick 611 in the 1.1 m, ten-tick case. The manual flip added 1.2 m and set vertical speed to 4 m/s, producing a **1.1818204 m upward jump**. Automatic recovery now resets orientation, angular velocity and corner contact history while preserving integrated height and velocity. The same step moved **0.0181797 m downward**. Manual pushes retain the lift. The other 11 landings needed no automatic intervention. All 12 finished grounded and upright with zero recovery timer.

## Eight walkers sharing two passages

The synthetic scene uses the Wave 72 slope and gate geometry with a second animated leaf. Four walkers approach each direction. The cursor starts at walker 3 to test wraparound. The central opening closed at tick 15. All eight planned through the alternate opening before it closed at 173. Both remained closed through tick 299. Only the central opening reopened at 300.

All four grant rounds followed order 3, 4, 5, 6, 7, 0, 1, 2 on ticks 0–7, 112–119, 285–292 and 414–421. Each walker received four searches. The busiest tick used one search and 3,912 of 16,770 available expansions. All eight crossed within 0.06 m of center at ticks 423–430, stayed on the far side and reached the 1.6 m arrival tolerance by tick 546. The existing scheduler passed without changes. Walkers compete for search time and do not physically collide with each other.

## Displaced driver and attribution

The [t17 setup](../crates/i82-sim/src/mission/wave72.rs) boards USERcar manually, exits and takes Bronco1's vehicle. A test thread then orders Groove to exit, stages that third car 2.5 m from the displaced Bronco1 driver, and issues `enterVehicle`. The [mission runtime](../crates/i82-sim/src/mission.rs) previously let Bronco1 inherit Groove's team 1. It now saves the dismounted driver's team and restores each borrowed chassis independently. Vehicle and score teams for USERcar, the Bronco and Groove's car were 0, 1, 2 in both rounds. Exits restored the latter two to 2 and 1. Both USER and Bronco1 reboarded by script in round two.

Each round injects a collision with ALEXUFO and applies a direct slug hit in each direction through the weapon damage routine. Previously the three attacker queries all took the first attack. For USER and the Bronco, `whoAttacked` and `whoRammed` now return ALEXUFO and `whoShot` returns Bronco1. For Bronco1 and the borrowed vehicle, the incoming shot identifies the current player chassis. Neither the original USERcar nor the displaced Groove receives an attack. The live objective stays on ALEXUFO. A cloned runtime checks five individual actor and chassis beacon targets without disturbing the running threads.

## Verification and Wave 74 priorities

| Check | Fedora | Docker |
| --- | --- | --- |
| `cargo test -p i82-sim --lib wave73_` | 5 passed | 5 passed |
| `cargo test -p i82-sim --lib -- --test-threads=4` | 150 passed | 150 passed |
| `cargo clippy -p i82-sim --all-targets -- -D warnings` | Passed | — |
| `rustfmt --edition 2024 --check` on all six edited Rust files | Passed | — |

1. Replay the full bridge and t11 inputs under WebAssembly with an in-memory archive, including target-generated angles and contacts.
2. Exercise automatic recovery on banked decks with low clearance and another chassis alongside. Reverse the staggered break order.
3. Repeat the gate closure with moving destinations and walkers joining during the closed interval.
4. Check delayed projectile impact across a driver change and objective handoff while a borrowed chassis is destroyed.
5. Verify Race restart and return to Tape 1 through the client and multiplayer host flows.
