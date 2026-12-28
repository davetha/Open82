# Wave 75A simulation audit

Automatic righting now checks the full roof footprint under partial ceilings. Both Linux builds produced identical post-pair poses and mission events, and preserved the Wave 74 replay digest. All six deep Bridge12-first landings still reached the depth limit with eight physics substeps. The gate and shot tests needed no runtime changes.

## Recovery beneath a narrow beam

The first −0.08 rad bank probe put the chassis **1.0330822 m through the ceiling** at tick 360. A 0.76 m strip crossed the middle of the car, leaving all four vertical corner rays clear. [Automatic recovery](../crates/i82-sim/src/vehicle.rs) now uses [polygon clipping](../crates/i82-sim/src/world.rs) to intersect overhead mesh triangles and box undersides with the yawed rectangle. The lowest overlapping height above the origin determines the vertical correction, including 0.5 mm of rounding allowance. Manual flips and ordinary driving sweeps are unchanged.

The [regression](../crates/i82-sim/src/mission/wave75.rs) uses a 1.95 m normal gap and stages two cars at tick 345, 2.38 m to either side of the inverted car, moving in opposite directions. Both are still moving alongside it when the timer fires. The clearance check measures all box vertices inside the strip and all box edge intersections with its ends. Each tick also retries every vehicle pair on copies using the inset collision hulls.

| Bank (rad) | Recovery tick | Left / right speed along Z (m/s) | Left / right lateral separation (m) | Minimum clearance (m) |
| ---: | ---: | ---: | ---: | ---: |
| −0.08 | 360 | −2.611145 / 2.6135936 | 2.541575 / 2.2184095 | 0.00049877167 |
| +0.08 | 360 | −2.6111302 / 2.6135917 | 2.2184153 / 2.5415807 | 0.00049877167 |

There were zero penetrations and zero residual pair overlaps over 600 ticks per bank. All three cars finished upright on four deck wheels. A separate yawed case checks a small off-center box inside the roof and a clear pass beside it. These checks cover the simulation hulls and the instantaneous automatic recovery pose.

## Bridge12-first landing depth

The [reverse stagger](../crates/i82-sim/src/mission/wave73.rs) records the integrated origin depth immediately before the terrain recovery branch. The solver limits each loaded origin to 1.15 m vertically. The bank normal has Y component 0.5098024, a grade of about 59.35 degrees. A 1.15 m vertical depth there corresponds to 0.58627 m along the local normal.

Each row identifies the one car that hit the limit in that run. Times count from the second bridge break. The test clones that car after tick 80 and holds each subsequent recorded AI input across 1, 2, 4 or 8 physics steps through tick 110. This isolates vehicle integration from changes in AI and mission timing. Each substep retains the depth limiter. The numbers are the largest proposed depths before correction, not a free-running trajectory with the limiter removed.

| Lead (m) | Delay | Car | First loaded wheel / roof spring | Peak tick at 80 Hz | Bank limit ticks | 80 Hz (m) | 160 Hz (m) | 320 Hz (m) | 640 Hz (m) |
| ---: | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1.1 | 5 | Creep4 | 94 / 97 | 98 | 6 | 1.4230556 | 1.3493423 | 1.233674 | 1.2134933 |
| 1.1 | 10 | Creep3 | 87 / 87 | 96 | 2 | 1.2105284 | 1.171114 | 1.1804428 | 1.1578588 |
| 1.1 | 15 | Creep3 | 88 / 92 | 92 | 3 | 1.259675 | 1.2371492 | 1.2141905 | 1.19911 |
| 1.4 | 5 | Creep4 | 93 / 96 | 97 | 6 | 1.5642433 | 1.2994804 | 1.2271423 | 1.1892071 |
| 1.4 | 10 | Creep3 | 87 / 87 | 96 | 2 | 1.3133564 | 1.1814728 | 1.1778498 | 1.1744947 |
| 1.4 | 15 | Creep3 | 88 / 245 | 92 | 4 | 1.587369 | 1.2301416 | 1.2344246 | 1.169405 |

The [test-only force samples](../crates/i82-sim/src/vehicle.rs) sum the clamped spring magnitudes separately for wheels and roof corners. They exclude gravity, friction and positional correction. The first force pair is simultaneous at the tick of maximum proposed depth. The last three columns are independent maxima across the full 1,600 ticks at 80 Hz.

| Lead / delay | Wheel / roof at peak depth (N) | Max wheel (N) | Max roof (N) | Max roof penetration (m) |
| --- | ---: | ---: | ---: | ---: |
| 1.1 / 5 | 653492.9 / 317564.78 | 958016.9 | 769744.7 | 0.6351925 |
| 1.1 / 10 | 238637.5 / 0 | 530521.75 | 539890.4 | 1.5137732 |
| 1.1 / 15 | 564019.7 / 215716.72 | 564019.7 | 539890.4 | 1.355654 |
| 1.4 / 5 | 653492.9 / 384872.34 | 752107.56 | 769744.7 | 0.9138995 |
| 1.4 / 10 | 238637.5 / 0 | 456889.13 | 269945.2 | 1.4505758 |
| 1.4 / 15 | 564019.7 / 0 | 564019.7 | 809835.56 | 1.5841162 |

**The timestep affects the overshoot, but all six reach the cap even at 640 Hz.** All 23 bank corrections had positive wheel force and earlier loaded wheel contact. The 10-tick delays loaded the front wheel and a front roof corner together. In the deepest case the first roof spring force came 153 ticks after peak depth. None of these six cars reached the 2 m corner reflection branch. Creep4 at 1.1 / 5 also hit the cap on a later flat landing at tick 248, with a proposed depth of 1.174049 m and 486486.72 N of wheel force after first loading at tick 241 on that descent. The evidence supports compression under the current spring model. No skipped contact or stale support was found, so the integration and depth policy remain unchanged. These tests do not measure retail forces.

## Two gates and 96 walkers

The 96 simultaneous requests exceed the nominal 40-tick retry and 88-tick blocked waypoint hold at 80 Hz. Both leaves started closed, opened at tick 153, closed at 222 and reopened at 413. Destinations reversed at 153 and again at 220. All 96 walkers were more than 2 m back on their starting side by 219 and moving toward the passages again by 293.

Grants started with walker 71 and wrapped through 0, continuing in order for 153 ticks. The next uninterrupted sequence started at 32 on tick 294 and ran through tick 475. There were 358 searches and 932,907 expansions, with at most one search and 4,318 of 16,770 expansions per tick. Crossings ranged from 425 to 628, with 46 through the center and 50 through the alternate. No walker crossed a closed gate or recrossed. All were within 1.6 m of their final targets at tick 786. Walkers share the search budget and do not physically collide with each other.

## Two drivers, one launcher

The [t17 regressions](../crates/i82-sim/src/mission/wave75.rs) use the running VM, staged targets and Fire-Rite shots. Two-team Kill Fest scoring is enabled for the checks.

* Groove fired at the player's Bronco, exited and gave up the car to Bronco1. Two ticks after launch, Bronco1 fired at USERcar, 12 m to the side, at 1.24 times the first rocket's 60 m/s. Both impacts arrived on tick 27 and dealt 2600 each. Both attacker queries returned Groove for USER and the Bronco, and Bronco1 for USERcar. The first kill cost team 1 a point. The second earned team 2 a point. The shared chassis finished with score 0 and one kill.
* In a second run Bronco1 fired at USERcar with the Bronco 4 m alongside. A CHIP ejected Bronco1 on tick 1. A slug destroyed the launcher on tick 2. A shortened wreck delay and a single spawn point exercised automatic respawn on tick 3, 15 m away. The launcher reverted to team 1. On tick 27 USERcar took 2600 directly, the Bronco took 1572.0283 from splash and its death blast dealt 1752.8893 more to USERcar. Both queries returned Bronco1 for all three handles. Team 2 received the point and the launcher recorded one kill.
* The staged objective 99 tracked the Bronco from USERcar until the splash kill, completed exactly once, released its owner and beacon and restored the previous objective and ALEXUFO beacon. Both tests verified flight removal on impact and 20 further ticks without stale attack identities.

## Cross-build replay and verification

The [trace hooks](../crates/i82-sim/src/lib.rs) sample position, quaternion, linear velocity and angular velocity immediately after vehicle pair resolution. Each PAIR row includes simulation time bits, vehicle ID and driver. MISSION records time, event index and the full objective, voice-over or result event at step end. Both builds ran the four Wave 74 recordings in the same order with the local game archive. There were 48,363 rows each for Creep3 and Creep4 and 13,234 for SSS7. Comparing the 13 shared float fields before and after the intervening recovery and collision work found 1,685 changed rows. The mission stream contained 14 voice cues, six objective events and one result.

| Stream | Rows | Bytes | SHA-256 on both builds |
| --- | ---: | ---: | --- |
| TRACE before pairs | 109,960 | 39,559,132 | `38b9e8a9838a97eab4ff09eecb1bb4657f6eee4b488667ef259005390fd1d68d` |
| PAIR | 109,960 | 17,663,858 | `c6372118867392d6ca846aaef109782ec44628f811e4ca2112c32278a6762f2d` |
| MISSION | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR and MISSION in emission order | 109,981 | 17,665,641 | `6a02900d5c8bd1eda3bfdfb9af80f36e04f2a80fefa843a47b49faacd8a7d237` |

Direct `cmp` checks found zero differing bytes in all four streams. To generate the combined stream on either build, run the following from the workspace root. Substitute `TRACE`, `PAIR` or `MISSION` for the grouped pattern to reproduce each individual digest.

```sh
I82_TRACE_DRIVE=1 I82_TRACE_POST=1 cargo test -p i82-sim --lib -- \
  wave72_t09 wave72_t11 wave73_t09 wave74_t09 --nocapture --test-threads=1 |
  LC_ALL=C grep -oE '(PAIR|MISSION) .*' | sha256sum
```

| Check | Host Rust 1.100.1 | Docker Rust 1.97.1 slim Bookworm |
| --- | --- | --- |
| `cargo test -p i82-sim --lib wave75_` | 6 passed | 6 passed |
| `cargo test -p i82-sim --lib -- --test-threads=4` | 160 passed | 160 passed |
| `cargo clippy -p i82-sim --all-targets -- -D warnings` | Passed | — |
| `rustfmt --edition 2024 --check` on all seven edited Rust files | Passed | — |

## Wave 76 priorities

1. Repeat PAIR and MISSION in a browser and on non-x86 hardware. The two Linux builds here share an x86-64 host.
2. Sweep moving and oblique overhangs during ordinary driving and check righting where the gap cannot fit the upright chassis.
3. Compare the flat secondary landing and steep-bank loads with an independent reference before changing the spring limits.
4. Reverse destinations with pedestrians already in the doorways. Test simultaneous splash and direct fire on the same victim from successive drivers with reversed projectile order.
