# Wave 82A simulation audit

The contact fix cleared **120 of 120 feasible runs** within the existing four impulse and eight projection passes. The gate and braking trials required no runtime changes. All four replay streams match [Wave 81](PARITY_AUDIT_WAVE81.md).

## Oblique row at the 2048 m spacing change

The [fixture](../crates/i82-sim/src/mission/wave82.rs#L15) rotates the whole row, deck, roof and velocities by −0.125 rad. It retains both fixed bunkers, eight mixed-mass cars, 0.08 rad roll on car five, a two-car branch at 0.42 rad relative yaw and 6 mm/m roof taper. Each base uses equal X and Z, Y 12 m, and 20 nominal slack values from 0.25 to 5 mm in 0.25 mm steps.

Before solving, the [independent placement](../crates/i82-sim/src/mission/wave82.rs#L56) projects the inset faces and rotated offsets in f64. At each link it tries 17 nearby representable Z values, rounds the required X upward and takes the smallest legal projection. All nine row gaps were positive with the right bunker fixed. The smallest was 6.779 µm. All eight cars fit vertically at a 150 mm drop. This constructs a feasible row without assuming globally optimal packing.

X spacing doubles from 0.1220703125 to 0.244140625 mm at 2048 m. Paired values give forward / reverse traversal.

| Base (m) | Row location | Runs with contacts before, of 40 | Worst overlap before (mm) | Smallest gap after (µm) |
| ---: | --- | ---: | ---: | ---: |
| 2024 | Below | 14 | 0.797 / 1.537 | 2.210 / 0.940 |
| 2038 | Straddling | 20 | 1.660 / 2.400 | 2.210 / 0.940 |
| 2049 | Above | 30 | 2.371 / 3.869 | 1.575 / 0.305 |

[Horizontal separating axes](../crates/i82-sim/src/vehicle.rs#L2667) now use origin differences plus local offset differences. Tilted axes retain their previous calculation. [Supported projection](../crates/i82-sim/src/vehicle.rs#L2588) accounts for the first rounded coordinate before rounding the second outward. This removes the two-spacing allowance that accumulated along oblique rows. Near a cardinal axis it adjusts the larger component to bound error amplification. The [pass cap](../crates/i82-sim/src/lib.rs#L286) is unchanged. All 66 pairs cleared in every run, both anchors stayed fixed, floor and roof checks passed, and a second solve preserved positions and linear and angular velocities exactly.

## Independent endpoint rounding and staggered closures

The [sweep](../crates/i82-sim/src/mission/wave78.rs#L177) selects ±½ spacing independently for X and Z at four ends. All 256 combinations ran with three closure schedules. The 16 original walkers reverse twice and eight join later.

| Central / alternate solid ticks | Last successful return | Open crossings per run |
| --- | --- | ---: |
| 341 / 342 | 341 through alternate | 56 |
| 342 / 341 | 305, 313 or 321 | 54 |
| 343 / 342 | 341 through alternate | 56 |

Closing the alternate passage on tick 341 kept walker 4 on the goal side through the next reversal. Across 768 runs there were **42,496 open crossings, zero closed crossings and zero failures in 510,588 contact rechecks** within 0.551 m. The [finite-segment checks](../crates/i82-sim/src/mission/wave78.rs#L408) used both ideal and stored endpoints in f64. Minimum closed distances were **0.550177561 m** and **0.550210779 m** respectively. Maximum coordinate was 4063.9182 m. All 24 walkers stayed grounded and reached within 1.6 m by tick 1292. Peak work was one search and 4,279 expansions per tick.

## Braking uphill across the material seam

The [reverse trace](../crates/i82-sim/src/vehicle.rs#L2867) rigidly realigns the ten supplied m10 ramp triangles so the entire slope break lies on Z 2176 m. Roads are removed and SL and AS are assigned synthetically in both orders. Each 25-step run starts 2.7 m downhill with 22 m/s forward speed, 3 m/s lateral speed and 80% service brake. Every wheel exerted braking force immediately before its crossing. Tick numbers start at zero.

| Uphill transition | Axle, tick | Wheel 0 or 2 height before → at crossing (m) | Forward deceleration (m/s²) | Brake contribution (m/s²) | Lateral speed (m/s) | Audio index |
| --- | --- | --- | ---: | ---: | ---: | ---: |
| AS → SL | Front, 5 | 27.025148 → 27.137459 | 13.269 | 4.946 | 0.476 | 1 |
| AS → SL | Rear, 18 | 27.088500 → 27.212477 | 10.990 | 0 | −0.065 | 10 |
| SL → AS | Front, 5 | 27.028942 → 27.145239 | 10.850 | 2.478 | 1.368 | 10 |
| SL → AS | Rear, 17 | 27.041908 → 27.155369 | 10.013 | 0 | −0.053 | 1 |

The brake contribution compares a one-step coast from the identical state along the pre-step forward axis. The steep normal has Y 0.856993, beyond the [30° longitudinal cutoff](../crates/i82-sim/src/vehicle.rs#L1547). Both materials gave zero braking force there. All 200 probes retained support. Maximum plane error was 1.907 µm and maximum height step was 0.144018 m. Audio followed the last positive spring load. A separate tick-5 rebound check unloaded both rear wheels while their probes still touched the old material. Audio immediately followed the fronts in both trials.

## Verification

Host Rust 1.100.1 passed `cargo test -p i82-sim -- --test-threads=4` (188 passed), `cargo clippy -p i82-sim --all-targets -- -D warnings` and `rustfmt --edition 2024 --check` on all five edited Rust files. Run the three regressions with `cargo test -p i82-sim --lib wave82_ -- --nocapture --test-threads=1` and the local data installed.

Host Rust, Docker `rust:1.97-slim-bookworm` (1.97.1), Node 26.13.0 and headless Chromium 159.0.8154.6 matched byte for byte, including emission order. The [Wave 74 procedure](PARITY_AUDIT_WAVE74.md) captured 199 names in 7,783,183 framed bytes. Each wasm32 runtime used four fresh instances with only `env.emit` imported. All ran on the same x86-64 host. ARM64 hardware and a retail Win32 execution capture were unavailable.

| Stream | Rows | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| TRACE | 109,960 | 39,559,132 | `38b9e8a9838a97eab4ff09eecb1bb4657f6eee4b488667ef259005390fd1d68d` |
| PAIR | 109,960 | 17,663,858 | `c6372118867392d6ca846aaef109782ec44628f811e4ca2112c32278a6762f2d` |
| MISSION | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR + MISSION | 109,981 | 17,665,641 | `6a02900d5c8bd1eda3bfdfb9af80f36e04f2a80fefa843a47b49faacd8a7d237` |

## Wave 83 priorities

1. Sweep both sides of the 0.1 normal-component threshold with Z dominant and mixed X/Z spacings.
2. Add independent quarter-spacing phases and test grazing contact at the closing tips.
3. Cross the aligned ramp diagonally with individual wheels unloading at the seam.
4. Repeat all four streams on physical ARM64 hardware when available.
