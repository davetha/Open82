# Wave 85A simulation audit

The vehicle solver cleared 960 feasible trials and pedestrians cleared 7,680,000 strides after two contact fixes. Remote pose updates now retain custom builds. The mirrored ramp needed no physics change. All four [Wave 84 streams](PARITY_AUDIT_WAVE84.md) reproduced exactly.

## Moving centre at 2,048 m

The [reversed row](../crates/i82-sim/src/mission/wave82.rs#L39) pivots around moving car 4. Its dominant coordinate starts at exactly 2,048 m, with 0.122070 mm to the next smaller float and 0.244141 mm to the next larger one. The fixture retains both fixed bunkers, eight mixed-mass cars, the rolled fifth car, two branches and a tapered roof. Each axis uses four negative minor components near −0.1, three minor offsets, 20 slack settings from 0.25 to 5 mm and two traversal orders.

Before solving, an independent f64 face projection searches 129 adjacent minor coordinates per moving car and rounds the dominant coordinate downward. The smallest feasible row gap was 0.010 µm. The old solver left three overlaps, all at 0.25 mm nominal slack.

| Axis and order | Trials | Minimum gap before (µm) | Minimum gap after (µm) |
| --- | ---: | ---: | ---: |
| −X forward | 240 | −223.744 | 0.481 |
| −X reverse | 240 | −16.704 | 0.417 |
| −Z forward | 240 | −220.010 | 0.068 |
| −Z reverse | 240 | 0.240 | 0.068 |

[Supported projection](../crates/i82-sim/src/vehicle.rs#L2588) tests the rounded dominant coordinate and both representable neighbours, choosing the least excess separation. The sideways allowance grew from five to 15 dominant spacings plus one minor spacing to cover a 1.5-spacing offset at a 10:1 axis ratio. The four impulse and eight projection passes are unchanged. All nine gaps and 66 pair rechecks per trial cleared. Anchors, floor and roof checks passed. A second solve preserved positions and both velocities exactly.

## Repeated strides beside closing tips

The [inclined deck sweep](../crates/i82-sim/src/mission/wave78.rs#L254) uses gaps of 1.000, 1.050, 1.080, 1.090, 1.095 and 1.099 m near the 4,064 m boundary. Both closure orders run one tick apart. Walkers start inside both contact radii and keep walking at a requested 1 m/s for eight ticks including activation. Each approached leaf uses all 625 combinations of five quarter-spacing phases on its four endpoint coordinates. The other leaf uses 16 extreme phase combinations covering its stored float positions. Both ends and faces of each leaf are tested.

Alternating pushes caused **560,000 closed crossings and 6,423,600 failed rechecks**. [Wall resolution](../crates/i82-sim/src/pedestrian.rs#L610) now slides along the previous contact plane when the normals oppose. A chord-based limit and the half-radius sweep bound constrain motion near parallel faces. The eight-correction cap remains. There were **zero closed crossings and zero failed rechecks** after the fix. Minimum f64 distances were 0.550231 m to the ideal tip, 0.550346 m to the stored tip and 0.550349 m to the jamb. Both ends of each stride projected beyond the finite tip.

## Mirrored downhill braking

The [m10 trace](../crates/i82-sim/src/vehicle.rs#L2988) mirrors both yaw and local lateral speed to −0.54 rad and −3 m/s, retaining 80% service brake, the aligned SBX seam at Z 2,176 m and the synthetic material split. Ticks start at zero.

| Transition | Wheel crossings 0 / 1 / 2 / 3 | Wheel 2 unloaded | Recontact | Audio switch | Wheel 2 height before / across / on return (m) |
| --- | --- | --- | --- | --- | --- |
| SL → AS | 5 / 7 / 12 / 15 | 8–12 | 13, 24.914 kN | 15, 10 → 1 | 27.276924 / 27.099567 / 26.972021 |
| AS → SL | 2 / 5 / 10 / 13 | 3–10 | 11, 23.959 kN | 13, 1 → 10 | 27.258280 / 27.099040 / 26.983616 |

All 144 probes stayed compressed. Maximum plane error was 1.907 µm and maximum height step was 0.182188 m. Wheel 2 applied zero brake force while unloaded. Wheel 3 stayed loaded, so the simulation audio index followed it across the seam two ticks after wheel 2 regained load. All wheels stayed loaded for six ticks from recontact, with absolute pre-step lateral speed below 0.05 m/s and angular speed below 1.5 rad/s.

| Transition and tick | Forward deceleration | Brake vs one-step coast | Lateral deceleration along initial slip |
| --- | ---: | ---: | ---: |
| SL → AS, 12 | 7.257 | 14.401 | 4.378 |
| SL → AS, 13 | 15.011 | 21.834 | 0.541 |
| AS → SL, 10 | −3.826 | 2.875 | 3.781 |
| AS → SL, 11 | 2.561 | 8.604 | 0.097 |

Rates are in m/s² on pre-step axes. Gravity still outweighed braking on the AS-start run at tick 10.

## Remote custom builds

The [in-memory regression](../crates/i82-sim/src/lib.rs#L5886) reproduced the first pose replacing `remote_301.vdf` with `litstock.vdf`. [Pose updates](../crates/i82-sim/src/lib.rs#L2024) preserve an existing `remote_*` tag for that fallback and synthetic `custom_*` names. Positions advanced through both `litstock.vdf` and `custom_preconfig a.vdf` updates while the custom chassis, rocket launcher and seven remaining rounds survived. A subsequent `busstock.vdf` selection changed the tag normally.

## Verification

`cargo test -p i82-sim -- --test-threads=4` passed all 199 tests. `cargo clippy -p i82-sim --all-targets -- -D warnings` and `rustfmt --edition 2024 --check` passed on the crate and five edited Rust files respectively. Run `cargo test -p i82-sim --lib wave85_ -- --nocapture --test-threads=1` with local game data for the four focused tests.

Host Rust 1.100.1, Docker `rust:1.97-slim-bookworm` (1.97.1), Node 26.13.0 wasm32 and headless Chromium 159.0.8154.6 wasm32 matched byte for byte via `cmp` in [Wave 75 stream order](PARITY_AUDIT_WAVE75.md). The temporary harness bundled 199 names in 7,783,183 bytes. Each wasm runtime used four fresh instances importing only `env.emit`. Docker and wasm omitted the optional HTTP provider. All ran on x86-64. Physical ARM64 hardware was unavailable.

| Stream | Rows | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| TRACE | 109,960 | 39,559,132 | `38b9e8a9838a97eab4ff09eecb1bb4657f6eee4b488667ef259005390fd1d68d` |
| PAIR | 109,960 | 17,663,858 | `c6372118867392d6ca846aaef109782ec44628f811e4ca2112c32278a6762f2d` |
| MISSION | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR + MISSION | 109,981 | 17,665,641 | `6a02900d5c8bd1eda3bfdfb9af80f36e04f2a80fefa843a47b49faacd8a7d237` |

## Wave 86 priorities

1. Move the 2,048 m pivot to the rolled car and measure lateral drift across repeated compressions.
2. Bracket the 1.10 m diameter with oblique approaches and verify passage through genuinely open gaps.
3. Cross the seam under braking with both rear springs unloaded and check the front-wheel audio fallback.
4. Exercise custom-to-stock changes across peer respawn and reconnect, and repeat the four stream comparisons on physical ARM64 when available.
