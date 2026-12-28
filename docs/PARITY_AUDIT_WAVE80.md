# Wave 80A simulation audit

Golf Party now starts with **four score rows instead of thirteen**. All nine parked carts remain driveable. The two-ended contact and map-edge walker tests each exposed a rounding defect. Both are fixed within the existing iteration limits. All four replay digests match [Wave 79](PARITY_AUDIT_WAVE79.md).

## Golf Party scores

The [m02 regression](../crates/i82-sim/src/lib.rs#L4476) parses the supplied `m02.msa` and `ais00.cfg` and compares the exact name order in both `ModeRuntime.scores` and `HudSnapshot.scores`. The three starting bots plus You give four rows. Seven bots through Golfer3 plus You give eight. **Zero** empty ’79 Greens-Queen rows appeared in either case.

The [initial filter](../crates/i82-sim/src/modes.rs#L251) and [occupancy updates](../crates/i82-sim/src/modes.rs#L311) distinguish a [chassis spawned empty](../crates/i82-sim/src/vehicle.rs#L832) from a participant walking outside their car. [USER retains a slot](../crates/i82-sim/src/lib.rs#L496) even on missions starting on foot. A cart entered as row nine and left when vacated without results. A delayed kill restored its row with one point and one kill. [Authoritative sync](../crates/i82-sim/src/lib.rs#L1547) populated and cleared the same row. A remote on foot survived a mode reset.

Both HUD paths ([driving](../crates/i82-sim/src/lib.rs#L3834), [walking](../crates/i82-sim/src/lib.rs#L3877)) and the [ModeSync sender](../crates/i82-client/src/lib.rs#L8836) consume the shared rows. Verification covered simulation state and incoming sync. The F5 screen was not rerun.

## Two fixed ends and an oblique branch

The [fixture](../crates/i82-sim/src/mission/wave80.rs#L8) reuses the [eight-car chain](../crates/i82-sim/src/mission/wave79.rs#L13), including the 0.08 rad roll, 2,400/1,400/900 kg sequence and taper of 6 mm/m. Car eight starts 200 mm into the second bunker. Two additional cars at 0.42 rad approach car four at 4 m/s. Both branch contacts were present before solving.

The [projected widths](../crates/i82-sim/src/mission/wave79.rs#L52) total **17.057907 m** between bunker faces. For this side-by-side arrangement, the nine signed gaps sum to the actual span minus those widths within 0.01 mm. A negative budget is geometrically infeasible while the cars remain abreast. Values below give forward / reverse traversal.

| Extra space | Worst overlap before (mm) | Residual pairs after | Worst overlap after (mm) |
| ---: | ---: | ---: | ---: |
| +20 mm | 0 / 0 | 0 / 0 | 0 / 0 |
| +2 mm | 1.072884 / 1.987457 | 0 / 0 | 0 / 0 |
| −20 mm | 14.958382 / 23.975372 | 2 / 1 | 12.578011 / 20.221710 |

The fixed 0.5 mm allowance could consume 4.5 mm across nine gaps. [Position-only corrections with unequal support depth](../crates/i82-sim/src/vehicle.rs#L2637) now reserve two float spacings, 0.030518 mm here. Equal-depth and impulse passes keep 0.5 mm. Applying the smaller allowance to free pairs also left a 0.021935 mm overlap in the Wave 78 moving-leaf test, which is why the distinction matters.

The [cap](../crates/i82-sim/src/lib.rs#L286) remains four impulse and eight projection passes. In both feasible cases all 66 pairs cleared, the smallest projected gap was 0.024796 mm, both bunkers stayed fixed and all eight cars cleared the floor and roof. A second solve changed no position, velocity or angular velocity. The impossible case left contact only along the main row.

## Delayed closure near 4,064 m

The [endpoint sweep](../crates/i82-sim/src/mission/wave78.rs#L148) moves both rotated leaves in X and oppositely in Z through one spacing per coordinate, 244.140625 µm. It rounds each endpoint after translation. All 16 original walkers recrossed by tick 341. [Closing started](../crates/i82-sim/src/mission/wave78.rs#L252) at 352/353 and the leaves became solid at 402/403. Third closures occurred at 535/707.

A rounded triangle witness previously missed a contact at **0.549955987 m** against a 0.55 m radius. [Wall resolution](../crates/i82-sim/src/pedestrian.rs#L610) now reserves one spacing in the detection radius and one in the push on coarse grids. The four-iteration limit is unchanged. The [independent distance check](../crates/i82-sim/src/mission/wave78.rs#L337) measures the shifted ideal segment and the stored bottom edge, the latter in double precision.

| X offset (spacings) | Minimum ideal / stored (m) | Searches | Expansions | Arrival tick |
| ---: | ---: | ---: | ---: | ---: |
| −0.50 | 0.55001500 / 0.550036433 | 130 | 264,992 | 1,291 |
| −0.25 | 0.55012417 / 0.550156201 | 129 | 268,988 | 1,309 |
| 0 | 0.55010340 / 0.550156201 | 129 | 268,988 | 1,309 |
| +0.25 | 0.55019450 / 0.550119148 | 130 | 268,188 | 1,309 |
| +0.50 | 0.55004000 / 0.550062090 | 128 | 263,089 | 1,291 |

Each run produced **56 open-leaf crossings** (16 × 3 plus eight late arrivals), zero closed-leaf clips and zero near-contact recheck collisions. All 24 stayed grounded and arrived within 1.6 m. Peak coordinate was 4,063.0928 m. The busiest tick used one search and 4,311 expansions.

## Two attackers on t17

The [live VM test](../crates/i82-sim/src/mission/wave80.rs#L103) stages two slugs in both orders. ALEXUFO (vehicle 9, team 2) hits USER for 100 HP on foot. Groove (vehicle 2, team 1) hits USERcar 16 m away for 300 damage. Previously the pedestrian shot returned −1 in both queries. The [projectile step](../crates/i82-sim/src/weapons.rs#L1478) now [preserves the firing identity](../crates/i82-sim/src/mission.rs#L498) separately from [chassis hits](../crates/i82-sim/src/lib.rs#L3902).

| USERcar at impact | Deaths on ID 1 | Groove / ALEXUFO kills | Team 1 / 2 points | USER / Bronco1 getVehicle |
| --- | ---: | ---: | ---: | ---: |
| Parked, 100 armor + 100 internal | 1 | 1 / 0 | 1 / 0 | 26 / −1 |
| Driven by Bronco1, 1,000 armor + 100 internal | 1 | 0 / 1 | 0 / 1 | −1 / 26 |

The [shared death rule](../crates/i82-sim/src/lib.rs#L3339) keeps the wreck credit when both die. A pedestrian-only death uses [USER's team](../crates/i82-sim/src/modes.rs#L400), even though Bronco1 and ALEXUFO are both on team 2. [Respawn](../crates/i82-sim/src/lib.rs#L1658) restores 100 HP. With a surviving scripted driver, USER respawns on foot and Bronco1 keeps the car with 700 armor. This is an implementation choice pending retail evidence.

In all four trials [whoAttacked and whoShot](../crates/i82-sim/src/mission.rs#L2169) returned ALEXUFO (1) for USER, Groove (3) for USERcar and −1 for the borrowed Bronco. Bronco1 returned Groove only when aboard. Twenty subsequent ticks showed no stale attackers or score changes.

## SBX ramp over ice and pavement

The [wheel trace](../crates/i82-sim/src/vehicle.rs#L2799) isolates the ten floor triangles of m10's `a_eramp1.stf`, removes road overlays and forces the underlying MRM texture IDs. The supplied terrain has no SL quadrants. At XZ (1770, 2176) the deck was 29.639956 m high with normal (0.5140906, 0.85699344, 0.035677407). Wheel heights in index order were **30.495676, 30.547096, 28.927681, 28.979088 m** in both trials.

| Underlying material | Friction | Rolling resistance | Audio index | Lateral speed after 8 ticks (m/s) |
| --- | ---: | ---: | ---: | ---: |
| SL ice | 1.0 | 0.00 | 10 | 12.992193 |
| AS asphalt | 2.1 | 0.01 | 1 | 10.875286 |

Both started at 15 m/s along the initial chassis X axis. All four wheels stayed on the ramp for 0.1 s with zero surface damage. [Terrain lookup](../crates/i82-sim/src/world.rs#L1044) supplies the material. [Mesh support](../crates/i82-sim/src/world.rs#L1231) changes height and normal and clears damage. The [wheel probe](../crates/i82-sim/src/vehicle.rs#L1924) passes the underlying coefficient to [tire grip](../crates/i82-sim/src/vehicle.rs#L1993). Material behavior is unchanged.

## Verification

Fedora Rust 1.100.1 and Docker `rust:1.97-slim-bookworm` (1.97.1) each passed `cargo test -p i82-sim -- --test-threads=4` with **181 passed, zero failed, zero ignored**, `cargo clippy -p i82-sim --all-targets -- -D warnings` and `rustfmt --edition 2024 --check` on all nine touched Rust files.

The [Wave 74 procedure](PARITY_AUDIT_WAVE74.md) captured 199 VFS reads by distinct filename, 7,783,183 bytes framed. Node 26.13.0 and headless Chromium 159.0.8154.6 ran fresh wasm32 instances with only `env.emit` imported. Both native builds produced byte-identical rows. All four runtimes ran on one x86-64 machine. The digests measure Open82 determinism without an instrumented retail run.

| Stream | Rows | Bytes | SHA-256 on all four runtimes |
| --- | ---: | ---: | --- |
| [TRACE](../crates/i82-sim/src/mission/wave72.rs#L12) | 109,960 | 39,559,132 | `38b9e8a9838a97eab4ff09eecb1bb4657f6eee4b488667ef259005390fd1d68d` |
| [PAIR](../crates/i82-sim/src/mission/wave75.rs#L8) | 109,960 | 17,663,858 | `c6372118867392d6ca846aaef109782ec44628f811e4ca2112c32278a6762f2d` |
| [MISSION](../crates/i82-sim/src/mission/wave75.rs#L31) | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR + MISSION in emission order | 109,981 | 17,665,641 | `6a02900d5c8bd1eda3bfdfb9af80f36e04f2a80fefa843a47b49faacd8a7d237` |

Reproduce the native combined digest with the supplied data.

```sh
I82_TRACE_DRIVE=1 I82_TRACE_POST=1 cargo test -p i82-sim --lib -- \
  wave72_t09 wave72_t11 wave73_t09 wave74_t09 --nocapture --test-threads=1 |
  LC_ALL=C grep -oE '(PAIR|MISSION) .*' | sha256sum
```

## Wave 81 priorities

1. Capture host and guest F5 rows through cart entry, exit, a delayed kill and a host change on m02.
2. Repeat the two-anchor test near 4,064 m with 0.25–5 mm slack. Compute representable center positions before classifying failures.
3. Sweep the two gate endpoints independently and move the last return to the tick before closure.
4. Capture retail t17 attribution when the borrowed car and its driver die together. Compare respawn location and team credit with the held-car case.
5. Trace an SBX seam across two underlying materials and repeat all four digests on ARM64.
