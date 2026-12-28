# Wave 78A simulation audit

Two defects reproduced at 80 Hz. The four collision passes left one pair in a three-car chain overlapping by about 4.32 mm. An invincible USER could die on foot and immediately respawn a car destroyed by the same rocket. Both are fixed. All 172 tests passed on both native builds. The three new tests also passed in Node and Chromium.

## Three cars under a closing leaf

The [chain fixture](../crates/i82-sim/src/mission/wave78.rs#L13) starts two neighboring pairs 0.35 m inside their contact widths, with lateral speeds of 0, 5 and 10 m/s. The mesh moves down 2.1375 mm between samples as the [gate crosses 40%](../crates/i82-sim/src/world.rs#L2024). Its leading edge varies with Z and its height varies with X and Z. A single-car control clears the edge. Separation pushes the lead car over a 100 mm step and beneath the leaf.

The [session solver](../crates/i82-sim/src/lib.rs#L286) now permits up to eight [position-only passes](../crates/i82-sim/src/vehicle.rs#L2647) after the four impulse passes. These skip damage, kicks and torque. The solver checks roofs at convergence or the pass limit. If a drop could change a separating axis, it rechecks pairs within the remaining budget.

All distances below are millimeters. Gaps are lead–middle then middle–rear, measured by [projecting the inset hulls onto X](../crates/i82-sim/src/mission/wave78.rs#L107). Negative values indicate overlap. Both offending pairs also registered a fresh collision before the fix. Neither order produced another contact afterward.

| Processing order | Four-pass gaps | Final gaps | Lead push | Roof drop | Roof clearance | Deck clearance | Step clearance |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Lead first | −4.323721 / 0.466347 | 0.208139 / 0.466347 | 410.23254 | 64.71634 | 0.500441 | 185.25271 | 85.25271 |
| Rear first | 0.498056 / −4.324913 | 0.513315 / 0.176430 | 410.33936 | 64.72015 | 0.499964 | 185.24890 | 85.24890 |

The lead has pitch only, so the underside is level across each end and the minimum roof gap lies at an endpoint of the right edge. The fixture checks these independently of [roof clipping](../crates/i82-sim/src/world.rs#L1337). The two orders retain a 0.107 mm difference in lateral displacement.

## Diversion and third closure

[Sixteen walkers](../crates/i82-sim/src/mission/wave78.rs#L138) reversed twice on the 0.12 rad incline. The first closure offset increased from one tick to two. The second reopening offset was 25 ticks and the third closure offset was 172. The table uses zero-based ticks and actual mesh solidity.

| Passage | First close / open | Second close / open | Third close / open |
| --- | ---: | ---: | ---: |
| A | 33 / 183 | 202 / 328 | 335 / 843 |
| B | 35 / 184 | 203 / 353 | 507 / 658 |

All six walkers reversing at A the second time crossed through B while A was solid. Walker indices 8, 12, 13, 4, 5 and 9 crossed at ticks 457, 458, 459, 461, 479 and 483 respectively. Four more walkers joined eight ticks before each third closure, one on each approach to each end. The test checks their positions at closure. Walkers share search time and do not collide with each other.

* All 56 crossings used open leaves. All 24 walkers stayed grounded and arrived within 1.6 m by tick 1,091.
* The [closed-segment check](../crates/i82-sim/src/mission/wave78.rs#L277) measured a minimum of 0.54999804 m for a 0.55 m radius. The 1.96 µm difference is below one float spacing at 180 m (15.26 µm). All 149 samples below the nominal radius returned no mesh collision. The test requires both conditions. No routing or collision margin changed.
* Total work was 159 searches and 370,416 expansions. The peak was one search and 4,230 of 16,770 expansions in a tick.

## In-flight protection and secondary blasts on t17

The [live t17 takeover](../crates/i82-sim/src/mission/wave72.rs#L340) runs the supplied script. The [test](../crates/i82-sim/src/mission/wave78.rs#L326) stages the cars and uses [injected VM calls](../crates/i82-sim/src/mission/wave73.rs#L372). Groove fires at the borrowed Bronco. Bronco1 takes the launcher and fires at USERcar two ticks later. The second rocket runs 8% faster and is processed first. Both hit on tick 27.

Protection starts on tick 3, USER exits on 6, the other handle gains protection on 9 and the first loses it on 12. Two runs reboard on 15. A protected driver previously died beside the car, triggering an immediate USERcar respawn. The [on-foot damage path](../crates/i82-sim/src/lib.rs#L3263) and [remote damage path](../crates/i82-sim/src/lib.rs#L1794) now consult USER's VM flag before deducting HP. Knockback remains active.

| Tick 27 source | Target | Nominal damage | Result |
| --- | --- | ---: | --- |
| Bronco1, team 2, direct | USERcar | 2600 | First death, neutral target |
| Bronco1, rocket splash | Borrowed Bronco | 1571.0566 | Survives |
| USERcar blast, credited to Bronco1 | Borrowed Bronco | 1752.8893 | Survives |
| USERcar blast, credited to Bronco1 | Bronco3 | 451.68713 | Friendly death, outside rocket splash |
| Groove, team 1, direct | Borrowed Bronco | 2600 | Fatal only with protection on USER and USER outside |

The [7.5 m, 2500 damage blast](../crates/i82-sim/src/weapons.rs#L1810) uses quadratic falloff. USERcar and Bronco3 each had 100 armor and 100 internal HP. The protected Bronco retained 4,000 armor and 100 internal HP whether protected directly or through a seated USER. The unprotected Bronco lost both pools. A [6,000-armor control](../crates/i82-sim/src/mission/wave78.rs#L371) finished at 76.0542 armor and 100 internal HP. Protected USER stayed at 100 HP on foot. With chassis-only protection the pedestrian was staged 5 m away to avoid an immediate respawn and finished at 61.399452 HP. A separate remote hit deducted zero or ten HP respectively.

[Scoring](../crates/i82-sim/src/modes.rs#L325) gave the launcher one kill and zero net points for USERcar and Bronco3. Groove's fatal hit raised the shared launcher to two kills and one point, credited to team 1 even though the launcher now belonged to team 2. Team 2 finished at zero. Each destroyed car had exactly one death.

Both [attacker queries](../crates/i82-sim/src/mission.rs#L2130) returned the first attacker, Bronco1 (4), for USERcar, Bronco3, the borrowed chassis and seated USER. On-foot USER returned −1. Both [flight records](../crates/i82-sim/src/mission.rs#L492) kept their original actors and teams through tick 26 and disappeared with the rockets on 27. The [next 20 ticks](../crates/i82-sim/src/mission/wave75.rs#L661) had no stale hit sources.

## Verification

Host Rust 1.100.1 and Docker `rust:1.97-slim-bookworm` (Rust 1.97.1) each passed `cargo test -p i82-sim -- --test-threads=4` (172 passed, zero ignored), `cargo clippy -p i82-sim --all-targets -- -D warnings` and `rustfmt --edition 2024 --check` on lib.rs, vehicle.rs, mission.rs and mission/wave78.rs.

The [Wave 74 procedure](PARITY_AUDIT_WAVE74.md) captured 199 files (7,783,183 bytes with lengths) for the four replays. Including t17 brought the temporary bundle to 274 files (12,699,649 bytes). Host Rust and wasm-ld built the test exports for wasm32-unknown-unknown. Node 26.13.0 and headless Chromium 159.0.8154.6 ran each replay in a fresh instance with only `env.emit` imported. Both also ran the three Wave 78 regressions separately. All runs used one x86-64 machine. This compares Open82 simulation builds. Original-executable behavior and full browser gameplay remain unverified.

| Stream | Rows | Bytes | SHA-256 on all four runtimes |
| --- | ---: | ---: | --- |
| [TRACE](../crates/i82-sim/src/mission/wave72.rs#L12) | 109,960 | 39,559,132 | `38b9e8a9838a97eab4ff09eecb1bb4657f6eee4b488667ef259005390fd1d68d` |
| [PAIR](../crates/i82-sim/src/mission/wave75.rs#L8) | 109,960 | 17,663,858 | `c6372118867392d6ca846aaef109782ec44628f811e4ca2112c32278a6762f2d` |
| [MISSION](../crates/i82-sim/src/mission/wave75.rs#L31) | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR + MISSION in emission order | 109,981 | 17,665,641 | `6a02900d5c8bd1eda3bfdfb9af80f36e04f2a80fefa843a47b49faacd8a7d237` |

Native streams matched byte for byte. All digests match [Wave 77](PARITY_AUDIT_WAVE77.md). Reproduce the combined native digest with the supplied archive installed. Substitute any single stream name for the grouped pattern.

```sh
I82_TRACE_DRIVE=1 I82_TRACE_POST=1 cargo test -p i82-sim --lib -- \
  wave72_t09 wave72_t11 wave73_t09 wave74_t09 --nocapture --test-threads=1 |
  LC_ALL=C grep -oE '(PAIR|MISSION) .*' | sha256sum
```

## Wave 79 priorities

1. Test mixed-mass chains of four to eight cars with a tilted middle car, an immovable end and a narrowing gap. Measure residual overlap at the 12-pass cap.
2. Repeat the gate queue near the 4,064 m map boundary. Compare stored triangle endpoints and analytic clearances at the larger float spacing.
3. Kill an unprotected pedestrian and USERcar simultaneously. Trace the shared victim ID through respawn, death counts and attacker queries.
4. Repeat the four replays on ARM64 and compare t17 hit identities against an instrumented original run if available.
