# Wave 74A simulation audit

Fedora, Docker Linux and WebAssembly produced **109,960 identical vehicle rows** across four complete Open82 replays at 80 Hz. Both Linux builds passed all 155 library tests, including five new regressions. The comparison covers the simulation on one x86-64 host. It does not establish original-executable parity, browser performance or network synchronization.

## Full in-memory replay

Fedora 45 used Rust 1.100.1 and glibc 2.44. Docker used `rust:1.97-slim-bookworm`, Rust 1.97.1 and glibc 2.36. A temporary copy of the test modules compiled with Fedora rustc for `wasm32-unknown-unknown` and wasm-ld ran in Node 26.13.0. A native VFS wrapper collected the 199 distinct successful reads during setup. The length-prefixed bundle occupied 7,783,183 bytes. Each fresh WebAssembly instance loaded the files into `MemoryOverlayProvider`, parsed the MSA and terrain, and constructed the session. The only live host callback used by the replay was text output. All four runs generated steering, orientations, contact histories, damage and VM progression locally. The temporary exports, bundled assets and build harness were removed.

The [Wave 72 trace](../crates/i82-sim/src/mission/wave72.rs) samples after each vehicle step and before pair resolution. The 30 words per row cover requested and filtered steering, position, velocity, quaternion, angular velocity, YXZ angles, four wheel compressions and eight corner penetrations. Wheel and roof counts below are rows with at least one positive value in the corresponding array or upper four corners. The counts can overlap.

| Replay in stream order | Rows | Wheel | Roof | SHA-256 on all three builds |
| --- | ---: | ---: | ---: | --- |
| t09 Wave 72 sweep, both orders | 30,638 | 21,845 | 2,402 | `ca338ea2b834d896365e753bd1b6957abdb081b9ced22acb286da39ad0a24d42` |
| t11 autonomous SSS7 | 13,234 | 13,040 | 0 | `b2eec844ddaf6ad13ede41a796c1ac69581814e1f36c50b2156e00b9c5daa500` |
| t09 staggered, Bridge11 first | 33,044 | 29,514 | 2,235 | `5c091d22cae82988b1add3a84429ed9f5c2a3a18056de7327e48725a3f7a9909` |
| t09 staggered, Bridge12 first | 33,044 | 29,604 | 1,816 | `7b07a7d61881e5ede22432b7a6ed12154fd4b46568e42fb9c8bf53ea9a676362` |

The combined SHA-256 is `38b9e8a9838a97eab4ff09eecb1bb4657f6eee4b488667ef259005390fd1d68d`. Direct comparison found **zero different bytes and zero differing words out of 3,298,800** against either Linux stream. Maximum absolute differences in angles, position, velocity, steering, wheel compression and corner penetration were all zero. The three t09 runs alone hash to `083f89c15d937d1f5ed6b8a0215b7a57b71f167966d66d2b0b7ae46224f9587b`.

To reproduce the native stream with the local archive installed, extract only TRACE text, including the first row after each test name.

```sh
I82_TRACE_DRIVE=1 cargo test -p i82-sim --lib -- wave72_t09 wave72_t11 wave73_t09 wave74_t09 --nocapture --test-threads=1 | grep -oE 'TRACE .*' | sha256sum
```

### Divergence and changed timings

Before the fix, the t09 approach differed on 8,092 of 13,712 rows before the speed assertion stopped WebAssembly. Creep4's second step produced quaternion x `b9a67ed7` versus Linux `b9a67ed6`. At step 6,856 Creep3 had Z speed `41ae4f20` versus `41ae4e22`, a difference of +0.000484466552734375 m/s. In t11 the first mismatch was tick 478. By tick 3,924, 3,374 rows differed. Steering was `bda38af0` versus `bda38a22`, a difference of −0.0000015348196029663086.

[Both integration passes](../crates/i82-sim/src/vehicle.rs) now group the angular-rate products and squared quaternion components in the same order on scalar and SIMD targets and divide each component by the length. The isolated Creep4 regression also checks the resulting Euler bits. After this change the first t09 mismatch moved to Creep4 step 6,357, where the steering request differed by two ULPs. [AI heading and formation](../crates/i82-sim/src/ai.rs) and the steering half-angle for the front wheels now evaluate sine and cosine in double precision before rounding to f32.

The native t11 baseline changed too. With the same six hit times and handbrake through tick 3,296, filtered steering at tick 3,924 is now `bda389af`. Escape moved from 12,785 to **12,777** and failure from 13,242 to **13,234**. Both are eight ticks (100 ms) earlier, preserving the 457-tick interval. The recorded input sequence is unchanged. Wave 73's combined digest also included the pole sweep and omitted the reverse stagger, so it covers a different stream.

## Automatic recovery under a low ceiling

The [banked deck test](../crates/i82-sim/src/mission/wave74.rs) places an inverted chassis and a parked neighbor 2.65 m apart across a deck with 1.95 m normal clearance. Before correction on the −0.08 rad bank, the roof passed 1.0668802 m through the upper deck at recovery and the car later settled on top. Automatic righting occurs after the step's normal sweep. It now checks the proposed four roof corners against overhead geometry and lowers the origin vertically as needed, leaving 0.5 mm for rounding. This avoids a lateral push from the ceiling normal. The manual lift remains unchanged.

| Bank (rad) | Recovery tick | Minimum ceiling clearance (m) | Minimum lateral origin separation (m) |
| ---: | ---: | ---: | ---: |
| −0.08 | 360 | 0.0029963255 | 2.115683 |
| +0.08 | 360 | 0.0004969835 | 2.6501257 |

Across 600 ticks per bank, all eight bounding-box corners of both cars remained below the ceiling. Repeating the pair test on copies after each step found zero residual overlaps of the inset collision hulls. Both cars finished upright on four deck wheels. The lateral metric uses the simulation's collision hulls. It does not establish clearance between rendered body panels.

## Staggered t09 with Bridge12 first

The [shared stagger fixture](../crates/i82-sim/src/mission/wave73.rs) preserves the Wave 73 approach, 3.5 m stagger and opposing 0.42 rad yaws. Breaking Bridge12 removed all Creep4 support and left tires 0, 1 and 3 compressed on Creep3. After 5, 10 or 15 ticks, Creep4 had rolled onto Bridge11 with one, two or three tires respectively. Creep3 had all four. Both unloaded immediately at the second break, with no stale support over the next 1,600 ticks.

Pairs give Creep3 then Creep4. Contact means a grounded wheel or positive corner penetration. Upright marks the end of 40 consecutive grounded steps with body up.y above 0.5. Both times count from the second break.

| Lead (m) | Delay | Contact | Upright | Peak origin depth (m) | Maximum rise per step (m) |
| ---: | ---: | --- | --- | --- | --- |
| 1.1 | 5 | 84 / 94 | 296 / 412 | 0.355178 / 1.150000 | 0.116504 / 0.285419 |
| 1.1 | 10 | 87 / 92 | 350 / 279 | 1.150000 / 1.085618 | 0.115391 / 0.095947 |
| 1.1 | 15 | 88 / 99 | 380 / 232 | 1.150000 / 0.046370 | 0.168092 / 0.086666 |
| 1.4 | 5 | 85 / 93 | 348 / 274 | 0.068131 / 1.150000 | 0.120358 / 0.295040 |
| 1.4 | 10 | 87 / 90 | 275 / 326 | 1.150000 / 0.003009 | 0.078133 / 0.080995 |
| 1.4 | 15 | 88 / 97 | 329 / 457 | 1.150000 / 0.310457 | 0.222918 / 0.086577 |

All 12 finished grounded and upright without automatic intervention. Six reached the existing 1.15 m terrain depth limit. The original Bridge11-first case still recovered Creep4 at tick 611 with a 0.0181797 m downward step.

## Moving destinations and arrivals during closure

Eight walkers approached from opposite sides. The central passage closed at tick 15 and the alternate at 173. Destinations moved laterally by 0.008 m per tick in opposite directions for 400 ticks, reaching 3.2 m displacement at tick 572. Four new pedestrians joined at tick 285 while both leaves blocked passage. Only the center reopened at 300.

The first two grant rounds ran 3–7 then 0–2 on ticks 0–7 and 112–119. The next round ran 3–11 then 0–2 on ticks 285–296. The new walkers received grants at 290–293 and again at 300–303. There were 46 searches, at most one per tick, with 118,235 expansions total and a peak of **4,166 of 16,770**. Crossings in ID order occurred at ticks 403, 452, 404, 451, 395, 453, 397, 446, 489, 344, 491 and 346. All used the reopened center, stayed across and converged within 1.6 m by tick 671. No scheduler change was needed. Walkers compete for search time and have no mutual physical collision.

## Delayed rockets and objective handoff

In the live t17 takeover session the test stages cars 25 m apart, moves the original USERcar clear of splash, fires a Fire-Rite through the weapon slot at 60 m/s and aims the projectile at the target center. Groove exits the launcher, Bronco1 boards it, and USER exits and reboards the borrowed Bronco. The first impact arrives at tick 27. Previously both attacker queries returned Bronco1 (4). They now return Groove (3) for USER and the Bronco. USERcar receives neither hit. In a lethal copy, the launcher's score falls by one with no kill awarded, since Groove was on USER's team at launch even though Bronco1 now drives for team 2.

[Mission tracking](../crates/i82-sim/src/mission.rs) remembers actor and team for shots that survive their first step. [Projectile resolution](../crates/i82-sim/src/weapons.rs) maps that identity to the hit and destruction events from that shot and drops the flight record on impact or expiry. [Scoring](../crates/i82-sim/src/modes.rs) uses the launch team for friendly fire. The network and score rows keep their chassis IDs. Player shots retain the firing chassis handle under the existing VM convention.

For the return shot the test gives the borrowed launcher one armor and one internal point. An added VM thread reveals objective 99, sets its beacon through `isWithin`, and completes it on `isDead`. The second rocket destroys the car on its own tick 27. Both `whoAttacked` and `whoShot` identify the player's Bronco for Bronco1 and the wreck. Groove is clear. The vehicle and score teams for USERcar, the Bronco and the borrowed launcher remain 0, 1 and 2. The same step retires objective 99, its owner and beacon, emits completion and restores the previous objective and live ALEXUFO beacon. The next 20 ticks showed no stale hit or beacon.

`getVehicle` now returns −1 for the destroyed car. Changing `isInVehicle` as well broke the t11 survivor-death test. That predicate retains occupancy so the script can distinguish dying aboard from dismounting. The extra objective and staged shots are test inputs, not an observed retail sequence.

## Verification and Wave 75 priorities

| Check | Fedora | Docker |
| --- | --- | --- |
| `cargo test -p i82-sim --lib wave74_` | 5 passed | 5 passed |
| `cargo test -p i82-sim --lib -- --test-threads=4` | 155 passed | 155 passed |
| `cargo clippy -p i82-sim --all-targets -- -D warnings` | Passed | — |
| `rustfmt --edition 2024 --check` on all nine edited Rust files | Passed | — |

1. Run the same trace in a browser and on a non-x86 host, including post-pair poses and mission events.
2. Exercise righting beneath partial ceilings with moving neighbors on both sides, and inspect the six reverse landings that reached the depth limit.
3. Reverse destinations while both gates reopen and close again with more walkers than retry ticks.
4. Land shots from successive drivers of one car on the same tick and test delayed splash through ejection, destruction and respawn.
