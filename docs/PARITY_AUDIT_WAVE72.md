# Wave 72A simulation audit

The two Linux builds now agree on all **43,872 traced vehicle steps**. The t11 failure delta fell from eight ticks to zero. The t09 Bridge11-first Creep4 penetration delta fell from 0.009197 m to zero. The [six regressions](../crates/i82-sim/src/mission/wave72.rs) use 80 Hz simulation steps. Three use the supplied archive in `.game-data/i82` and skip when absent. Both builds loaded it. These measurements cover the port. The original executable was not run.

## First divergence

The host was Fedora Rust 1.100.1 with glibc 2.44. The isolated `rust:1.97-slim-bookworm` image used Rust 1.97.1 with glibc 2.36. Both ran on the same x86-64 machine. I also ran the original Docker-built test binary directly on the host. Its Wave 71 trace matched the host build through both missions, including the steering inputs and outcomes. Only the test runner's elapsed time differed.

**The cause was single-precision libm `atan2f` rounding.** The first steering samples below have identical input bits and different last bits in the returned angle. The same function also feeds vehicle yaw back into steering via the YXZ Euler conversion. Evaluating just these angles as `f64` and rounding once to `f32` eliminated all observed differences. The [vehicle conversion](../crates/i82-sim/src/vehicle.rs) keeps the existing single-precision matrix and singularity threshold. The [AI controller](../crates/i82-sim/src/ai.rs) keeps its gain and limits. No changes to sine, cosine, square root, FMA, iteration order or reductions were needed. The replay establishes agreement on these builds and inputs only.

| Pre-fix steering sample | Absolute step | Side bits | Forward bits | Host angle bits | Docker angle bits |
| --- | ---: | --- | --- | --- | --- |
| SSS7 after teleport | 3,924 | bd35a6ac | 3f7fbf86 | bd35b5ed | bd35b5ee |
| Creep4 | 5,609 | bd24f93d | 3f7fcad2 | bd2504ab | bd2504aa |
| Creep3 | 5,611 | bc8d16cf | 3f7ff647 | bc8d1898 | bc8d1899 |

Steps start at one. The temporary diagnostic also logged the two controller inputs and native `atan2f` result. The retained rounding test replays those exact samples.

- **t11.** The recording holds the handbrake through step 3,296 and injects lethal slug contacts on steps 798, 1,687, 1,802, 2,407, 2,529 and 3,133 for SSS3, SSS1, SSS2, SSS4, SSS5 and SSS6. SSS7's first differing field was yaw at step 479 (`3bb2d0e0` vs `3bb2d0e1`). Different yaw at 2,497 first changed steering and velocity at 2,498. The script then repositioned the survivor. Relative to selection at 3,296, yaw first differed at +38, steering at +628 (`bda38a22` vs `bda38a23`), velocity at +634, wheel compression at +660 and position at +772. Both builds now select the final waypoint at +9,270, set global 33 at +9,489 and report failure at +9,946. The absolute escape and failure steps are 12,785 and 13,242.
- **t09.** The only startup input is a weapon cycle on step one. Creep4's pitch differed at step 2 (`ba267ed0` vs `ba267ed1`), its steering at 5,609 and its wheel compression at 6,229. Creep3's steering differed at 5,611, its filtered axis at 5,913 and wheel compression at 6,339. At Bridge11 on step 6,856 its forward velocity was 21.788151 vs 21.788067 m/s. Wave 71 staged both cars at that locally measured speed. With Bridge11 broken first and a five-step delay, Creep4's first differing roof depth and wheel compression came 90 and 93 steps after the second break. Peak origin depth was 0.508416 vs 0.499219 m. Both now measure 21.788151 m/s and 0.508416 m.

To compare the final traces, run the following in each build with the same archive. The rows contain raw steering, filtered axis, position, velocity, quaternion, angular velocity, Euler angles, wheel compression and corner penetration before vehicle-pair resolution. The sweep clones the approach once at the seam, then records each case in loop order. The streams matched byte for byte, with 13,242 SSS7 rows and 15,315 rows per Creep. The SHA-256 of the extracted rows was `dc1e477fb530d5f08a9ffa08abdc38992fada020a776b0f2842c0ca2b6d6588c`.

```sh
I82_TRACE_DRIVE=1 cargo test -p i82-sim --lib wave72_t -- --nocapture --test-threads=1 | grep -o 'TRACE .*'
```

## Bridge recovery

Creep3 and Creep4 were staged abreast over the Bridge11/12 seam at the measured speed and ±0.25 m/s. Both AI drivers remained active. The second break followed the first by 50, 62.5 or 75 ms. Each car lost one axle immediately, then all prop support on the second break.

With Bridge12 first, the old 1.15 m safeguard moved a loaded chassis to 0.25 m below the surface in one step. The largest observed upward jump was **1.10226 m** at 21.538151 m/s and six steps. Loaded wheel or corner contacts now correct only the excess past 1.15 m. The largest rise through settling was **0.28638 m**. All 18 Bridge12-first landings reached the limit for three to five samples each. No Bridge11-first landing did. An unsupported deep crossing retains the existing emergency recovery.

A first attempt left all four springs saturated on the separate 4 m/s flat landing from Wave 70. Creep3 rebounded to 5.167 m above the bed by step 205. When all four wheels bottom on touchdown and the origin crosses the 0.25 m recovery depth from above, the vehicle now stops descending there and the suspension unloads. The original Wave 70 checks passed with all four tires loaded and less than 1 cm of height error from steps 205 through 220.

The table gives Creep3 then Creep4 in each cell. Contact triples are the first positive wheel compression, roof penetration and chassis-origin depth, in that order, measured from the second break. The origin can pass below terrain much later than a roof corner. Settling requires 40 consecutive steps with wheel load or roof contact and absolute vertical speed below 0.05 m/s. All 36 landings met this criterion by step 932. Measurement ends for each car at its first qualifying window, before later driving or automatic self-righting.

| First span | m/s | Delay steps | Creep3 contacts | Creep4 contacts | Peak origin depth (m) | Settled step |
| --- | ---: | ---: | --- | --- | --- | --- |
| 11 | 21.538151 | 4 | 87 / 86 / 299 | 89 / 86 / 432 | 0.072964 / 0.000405 | 356 / 464 |
| 11 | 21.538151 | 5 | 87 / 85 / 290 | 89 / 86 / 297 | 0.027805 / 0.057424 | 346 / 370 |
| 11 | 21.538151 | 6 | 87 / 84 / 382 | 89 / 85 / 406 | 0.017743 / 0.072530 | 445 / 932 |
| 11 | 21.788151 | 4 | 87 / 85 / 331 | 88 / 86 / 463 | 0.002178 / 0.019660 | 370 / 525 |
| 11 | 21.788151 | 5 | 87 / 84 / 406 | 88 / 85 / 269 | 0.001468 / 0.508416 | 444 / 461 |
| 11 | 21.788151 | 6 | 86 / 84 / 394 | 88 / 85 / 441 | 0.019900 / 0.000643 | 458 / 476 |
| 11 | 22.038151 | 4 | 86 / 84 / 95 | 87 / 85 / 367 | 0.853707 / 0.001272 | 364 / 404 |
| 11 | 22.038151 | 5 | 86 / 84 / 289 | 87 / 85 / 305 | 0.250218 / 0.001302 | 400 / 343 |
| 11 | 22.038151 | 6 | 86 / 83 / 305 | 87 / 84 / 356 | 0.022385 / 0.330152 | 369 / 541 |
| 12 | 21.538151 | 4 | 88 / 91 / 91 | 90 / 91 / 92 | 1.150000 / 1.150000 | 407 / 356 |
| 12 | 21.538151 | 5 | 88 / 91 / 90 | 90 / 91 / 92 | 1.150000 / 1.150000 | 383 / 350 |
| 12 | 21.538151 | 6 | 88 / 92 / 90 | 90 / 92 / 91 | 1.150000 / 1.150000 | 478 / 412 |
| 12 | 21.788151 | 4 | 88 / 90 / 90 | 88 / 89 / 91 | 1.150000 / 1.150000 | 369 / 453 |
| 12 | 21.788151 | 5 | 88 / 90 / 89 | 88 / 90 / 90 | 1.150000 / 1.150000 | 380 / 433 |
| 12 | 21.788151 | 6 | 88 / 91 / 89 | 88 / 90 / 90 | 1.150000 / 1.150000 | 412 / 362 |
| 12 | 22.038151 | 4 | 87 / 89 / 89 | 88 / 89 / 90 | 1.150000 / 1.150000 | 386 / 343 |
| 12 | 22.038151 | 5 | 87 / 90 / 89 | 87 / 89 / 89 | 1.150000 / 1.150000 | 405 / 421 |
| 12 | 22.038151 | 6 | 87 / 91 / 89 | 88 / 90 / 89 | 1.150000 / 1.150000 | 405 / 362 |

## Prolonged gate closure

Two opposing walkers approached an initially clear 1.20 m gap on a 0.12 rad slope at 0.54 rad yaw. A second 2.40 m passage remained open 6 m to the right. The [walker](../crates/i82-sim/src/pedestrian.rs) now keeps a blocked waypoint until a search is granted after the hold. A blocked waypoint itself triggers replanning even if the shorter probe toward the final goal misses the obstruction. A separate denied-grant check preserves the route through that extra tick.

With the gate clock starting at zero, the leaf closed at tick 15. Each walker braked for 88 ticks (1.1 s). They replanned at 112 and 113. In the second run the original gap reopened at 153, mid-detour. In both runs the walkers continued to the alternate passage without backtracking, crossed at 214 and 215, and arrived by 371. Each run took four searches, at most one per tick and 3,911 expansions in the busiest tick against a 16,770 limit. This synthetic scene excludes walker-to-walker collision.

## Allegiance and interrupted exits

- **t17.** The archive assigns team 1 to USER, 0 to USERcar and 2 to Bronco1. Previously the player inherited each chassis's team. The [mission runtime](../crates/i82-sim/src/mission.rs) now applies USER's placement team on manual or scripted boarding and restores the prior chassis team on exit. Score rows follow those transfers. The test skips the intro, boards USERcar, exits and stages the live Bronco beside the pedestrian for a normal takeover. The displaced driver remains on foot. USER motion tracks the Bronco while USERcar stays bound to the original vehicle. Self-lock clears, friendly cycling selects Groove, and the objective beacon switches from ALEXUFO to ALEXCHOP after the staged UFO destruction. A synthetic hit on the Bronco records USER and the current chassis, leaving the parked car out of the attack record.
- **Target selection.** The VM's `nearestEnemy` previously admitted allies. A probe with Groove at zero distance now returns a team 2 vehicle. Team zero retains free-for-all behavior. The changed target selection affected Groove's t11 approach. The [Wave 67 test driver](../crates/i82-sim/src/mission/wave67.rs) now estimates CHIP flight time from closing speed, including inherited shooter motion. The original range, aim and ejection assertions remain. SSS1 walked 32.0 m and boarded at tick 2,992.
- **Guard.** After four blocked retries, separate runs destroyed the car, replaced the driver, hid the guard or completed an exit and reboarded the same car before the next retry. The old actor/car ID pair alone could survive that last transfer. Successful dismount and hide now retire the request, and retries validate the active vehicle's current occupant. All four runs stayed clear of pending exits and duplicate walkers for eight further ticks. The existing t11 one-shot exit followed by `sit` still retries.

## Verification

| Check | Host Rust 1.100.1 | Docker Rust 1.97.1 |
| --- | --- | --- |
| `cargo test -p i82-sim --lib wave72_` | 6 passed | 6 passed |
| `cargo test -p i82-sim --lib -- --test-threads=4` | 145 passed | 145 passed |
| Wave 71 t09 and t11 measurements repeated | Matched | Matched |
| `cargo clippy -p i82-sim --all-targets -- -D warnings` | Passed | — |
| `rustfmt --edition 2024 --check` on edited Rust files | Passed | — |

## Wave 73 priorities

1. Replay the recorded steering samples and bridge contacts on a non-glibc or WebAssembly target. Check singular YXZ poses separately.
2. Extend the bridge sweep to staggered arrivals, one wheel on a surviving deck and the later automatic self-righting window.
3. Block the alternate passage after replanning and reopen only the original gate with several walkers competing for the next grant.
4. Follow a displaced driver into a third chassis and verify allegiance, incoming fire and objective handles through a scripted reboard.
