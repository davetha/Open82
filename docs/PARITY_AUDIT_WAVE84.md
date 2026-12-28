# Wave 84A simulation audit

Two contact fixes cleared all 960 vehicle trials and 6,250,000 pedestrian rechecks. Downhill suspension and surface selection passed without a runtime change. The four [Wave 83 replay streams](PARITY_AUDIT_WAVE83.md) are unchanged.

## Negative minor normals across 2,048 m

The [two-anchor test](../crates/i82-sim/src/mission/wave82.rs#L34) aligns the eight-car row primarily along X or Z, retaining the rolled fifth car, two branches and tapered roof. The dominant coordinate starts at 2,040 m and passes 2,048 m between cars 3 and 5, doubling f32 spacing from 0.122070 to 0.244141 mm. Minor coordinates start at 2,024, 2,048.75 or 2,049.5 m. The latter two cross back onto the finer grid inside the row. Each orientation uses four minor components near −0.099, −0.0999998, −0.1000002 and −0.101, 20 slack settings from 0.25 to 5 mm and both traversal orders.

Before solving, the test independently projects inset faces in f64, searches 17 adjacent minor coordinates per car and rounds the required dominant coordinate upward. Every placement fit between the fixed anchors and under the roof. The smallest witness gap was 0.785 µm.

| Dominant axis and order | Overlaps before / 240 | Minimum gap before (µm) | Minimum after (µm) |
| --- | ---: | ---: | ---: |
| X forward | 80 | −0.101 | 1.012 |
| X reverse | 80 | −0.209 | 0.449 |
| Z forward | 0 | 1.540 | 1.540 |
| Z reverse | 0 | 0.187 | 0.187 |

All 160 overlaps escaped the f32 pair recheck. The [supported projection](../crates/i82-sim/src/vehicle.rs#L2674) now subtracts horizontal centre separation from the projected radii in f64 before rounding the depth. The sideways correction limit and four impulse plus eight projection passes are unchanged. All nine row gaps and 66 pair checks per run cleared. The anchors stayed fixed, floor and roof checks passed and a second solve left positions and both velocities unchanged.

## Closing tips beside jambs

The [inclined deck fixture](../crates/i82-sim/src/mission/wave78.rs#L230) leaves 0.96 m between each tip and its jamb. A walker starts inside both contact radii at activation and steps toward the gate at 1 m/s. Both closure orders run one tick apart. Each X and Z endpoint coordinate independently takes five quarter-spacing phases from −½ to +½, giving 390,625 combinations. The test checks both faces of all four ends and reaches 4,063.723 m.

Opposing normals pushed the walker back into the leaf after the fourth correction. In a control with the old limit, **2,312,500 rechecks failed** and 2,718,750 strides ended within 0.55 m of the ideal tip. [Pedestrian wall resolution](../crates/i82-sim/src/pedestrian.rs#L610) now allows eight corrections per call and stops at the first clear probe. All walkers stayed on their approach side and both ends of each stride projected beyond the finite tip. There were **zero closed crossings and zero failed rechecks**.

| Minimum clearance (m) | Before | After |
| --- | ---: | ---: |
| Ideal leaf | 0.549791504 | 0.550243729 |
| Stored leaf | 0.549934331 | 0.550361907 |
| Stored jamb | 0.550385786 | 0.550344656 |

## Downhill diagonal braking

The [continuous traces](../crates/i82-sim/src/vehicle.rs#L2964) use the rigidly aligned m10 SBX slope break at Z 2,176 m and a synthetic material split. Yaw is +0.54 rad from downhill, lateral speed 3 m/s and service brake 80%. The SL run starts 2.7 m uphill at 32 m/s and the AS run starts 1.8 m uphill at 28 m/s. Neither run overrides spring history. Ticks start at zero.

| Transition | Wheel crossings 0 / 1 / 2 / 3 | Wheel 3 unloaded | Load returns / audio changes | Wheel 3 height before / across / on return (m) |
| --- | --- | --- | --- | --- |
| SL → AS | 7 / 5 / 15 / 12 | 8–12 | 13, 10 → 1 | 27.276924 / 27.099567 / 26.972021 |
| AS → SL | 5 / 2 / 13 / 10 | 3–10 | 11, 1 → 10 | 27.258280 / 27.099041 / 26.983616 |

All 144 probes remained compressed on the ramp. Maximum plane error was 1.907 µm and maximum height step was 0.182188 m. Wheel 3 produced zero brake force while unloaded, even on the shallower face. The simulation audio index followed wheel 2 until wheel 3 loaded at 24.914 and 23.958 kN respectively. The other three wheels remained loaded throughout. All four stayed loaded for six ticks from recontact. During those steps pre-step lateral speed stayed below 0.05 m/s in magnitude and angular speed below 1.5 rad/s.

| Transition and tick | Forward deceleration | Brake vs one-step coast | Signed lateral deceleration |
| --- | ---: | ---: | ---: |
| SL → AS, 12 | 7.258 | 14.402 | 4.378 |
| SL → AS, 13 | 15.012 | 21.835 | 0.541 |
| AS → SL, 10 | −3.825 | 2.876 | 3.781 |
| AS → SL, 11 | 2.561 | 8.603 | 0.097 |

All rates are in m/s² on pre-step axes. At tick 10 the AS-start car still accelerated downhill despite braking.

## Verification

All 195 tests passed with `cargo test -p i82-sim -- --test-threads=4`. Both `cargo clippy -p i82-sim --all-targets -- -D warnings` and `rustfmt --edition 2024 --check` on the four edited Rust files passed. To print all three new traces with local game data, run `cargo test -p i82-sim --lib wave84_ -- --nocapture --test-threads=1`.

Host Rust 1.100.1, local Docker `rust:1.97-slim-bookworm` (1.97.1), Node 26.13.0 wasm32 and headless Chromium 159.0.8154.6 wasm32 matched byte for byte in stream order. The temporary [Wave 74 harness](PARITY_AUDIT_WAVE74.md) captured 199 names in 7,783,183 bytes. Each wasm runtime used four fresh instances importing only `env.emit`. Docker and wasm omitted the optional HTTP provider. All runs were local on x86-64. Physical ARM64 hardware was unavailable.

| Stream | Rows | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| TRACE | 109,960 | 39,559,132 | `38b9e8a9838a97eab4ff09eecb1bb4657f6eee4b488667ef259005390fd1d68d` |
| PAIR | 109,960 | 17,663,858 | `c6372118867392d6ca846aaef109782ec44628f811e4ca2112c32278a6762f2d` |
| MISSION | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR + MISSION | 109,981 | 17,665,641 | `6a02900d5c8bd1eda3bfdfb9af80f36e04f2a80fefa843a47b49faacd8a7d237` |

## Wave 85 priorities

1. Reverse the dominant normal and place a moving centre exactly at 2,048 m to test asymmetric rounding.
2. Sweep jamb gaps toward the 1.10 m walker diameter and follow repeated strides after closure.
3. Mirror the downhill yaw and unload the opposite rear wheel across the break.
4. Repeat the four byte comparisons on physical ARM64 when available.
