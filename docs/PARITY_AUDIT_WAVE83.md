# Wave 83A simulation audit

The supported contact solver left overlaps in **23 of 480 feasible trials**. All 480 now clear within the same four impulse and eight projection passes. Gate and ramp checks needed no runtime changes. The four [Wave 82 streams](PARITY_AUDIT_WAVE82.md) are unchanged.

## Z-dominant chain

The [rotated fixture](../crates/i82-sim/src/mission/wave82.rs#L22) keeps eight cars between fixed bunkers, a rolled fifth car, two branch cars and the tapered roof. The measured normalized X components were 0.098999888, 0.099999936, 0.100000113 and 0.101000073. Each base used 20 slack values from 0.25 to 5 mm and both traversal orders. X and Z spacing is 0.1220703125 mm below 2048 m and twice that above.

Before each solve the test projects the inset hull faces in f64, tries 17 neighbouring representable X values per link and rounds the required Z upward. The smallest of the nine gaps across these independent placements was 1.018 µm. The cars fit vertically at a 150 mm drop. This establishes feasibility of the row without moving either bunker.

All failures were below 0.1. The table gives forward / reverse extremes for those 240 runs.

| Base X, Z (m) | Runs with contacts before / 80 | Largest overlap before (mm) | Smallest gap after (µm) |
| --- | ---: | ---: | ---: |
| 2024, 2049 | 6 | 0.225 / 0.493 | 2.358 / 1.239 |
| 2049, 2024 | 6 | 0.322 / 0.493 | 1.746 / 1.239 |
| 2049, 2049 | 11 | 0.444 / 1.003 | 1.123 / 1.239 |

[Supported projection](../crates/i82-sim/src/vehicle.rs#L2588) previously rounded the dominant coordinate outward whenever the minor component was below 0.1. Repeating that choice consumed the available slack. It now uses the finer correction when its distance from the rounded target fits within five dominant spacings plus one minor spacing. Zero components and larger corrections use the dominant axis. Above 0.1 the smallest final gap was 0.321 µm. All 66 pairs per run cleared, anchors stayed fixed, floor and roof checks passed and a second solve preserved positions and both velocities exactly.

## One-tick gate stagger

The [crowd test](../crates/i82-sim/src/mission/wave78.rs#L213) uses all 625 independent four-end combinations along X / −Z with phases −½, −¼, 0, +¼ and +½ spacing. Both closure orders at ticks 341 and 342 retain the jambs, reversals and 24 walkers. Across 1,250 runs there were **68,750 open crossings, zero closed crossings and zero failures in 900,969 rechecks**. Minimum clearance was 0.550107017 m against the ideal segments and 0.550212642 m against the stored meshes. All walkers arrived within 1.6 m by tick 1292.

The jambs cover the ends, so the [grazing test](../crates/i82-sim/src/mission/wave78.rs#L225) exposes the leaves on the inclined deck. It varies X and Z separately at all four ends, giving 390,625 combinations. Both motor orders close one tick apart. Walkers on both faces start within the tip radius and step at 1 m/s nearly tangent to the contact circle on the activation tick. Each stride projects beyond the endpoint in both ideal and stored geometry, excluding intersection with the finite leaf. All **6,250,000** initial contacts cleared on recheck. Minimum distances were **0.550490301 m** ideal and **0.550629561 m** stored. Maximum coordinate was 4063.648 m.

## Diagonal service braking

The [trace](../crates/i82-sim/src/vehicle.rs#L2878) rotates the car ±0.36 rad from uphill on the rigidly aligned m10 SBX ramp. As in Wave 82, the synthetic SL / AS boundary coincides with the slope break at Z 2176 m. Initial forward and lateral speeds were 22 and 3 m/s with 80% brake. Ticks start at zero. The height and deceleration columns sample wheel 3's crossing, when the main run changes audio. Brake deceleration compares a one-step coast, and signed lateral deceleration uses the pre-step lateral axis.

| Yaw, transition | Wheel ticks 0 / 1 / 2 / 3 | Height before → after (m) | Forward / brake / lateral (m/s²) | Audio |
| --- | --- | --- | --- | --- |
| +0.36 AS → SL | 7 / 5 / 20 / 18 | 27.086496 → 27.202494 | 13.113 / 3.263 / −2.335 | 1 → 10 |
| +0.36 SL → AS | 7 / 5 / 19 / 17 | 27.028309 → 27.128210 | 11.265 / 1.846 / 1.151 | 10 → 1 |
| −0.36 AS → SL | 5 / 7 / 17 / 19 | 27.022724 → 27.112795 | 10.431 / 0 / 1.267 | 1 → 10 |
| −0.36 SL → AS | 5 / 7 / 17 / 19 | 27.086813 → 27.207779 | 9.669 / 0 / 0.029 | 10 → 1 |

All 400 probes touched the ramp. Maximum plane error was 3.815 µm and peak height step was 0.138145 m. Every wheel braked immediately before crossing. The steep face exceeded the longitudinal cutoff. Wheel 3 naturally unloaded on ticks 7–9 and 9–10 respectively in the positive-yaw runs. In eight additional single-step copies with the rear probes on different materials, a rebound unloaded only wheel 3. Its brake force vanished and audio followed wheel 2 in every copy.

## Verification

Host verification passed `cargo test -p i82-sim -- --test-threads=4` (192 passed), `cargo clippy -p i82-sim --all-targets -- -D warnings` and `rustfmt --edition 2024 --check` on all three edited Rust files. Run the four new tests with local data using `cargo test -p i82-sim --lib wave83_ -- --nocapture --test-threads=1`.

Host Rust 1.100.1, local Docker `rust:1.97-slim-bookworm` (1.97.1), Node 26.13.0 wasm32 and headless Chromium 159.0.8154.6 wasm32 matched byte for byte, including row order. The temporary [Wave 74 harness](PARITY_AUDIT_WAVE74.md) captured 199 names in 7,783,183 bytes. Each wasm runtime ran four fresh instances importing only `env.emit`. Docker and wasm omitted the optional HTTP provider. All runs used one x86-64 machine. Physical ARM64 hardware was unavailable.

| Stream | Rows | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| TRACE | 109,960 | 39,559,132 | `38b9e8a9838a97eab4ff09eecb1bb4657f6eee4b488667ef259005390fd1d68d` |
| PAIR | 109,960 | 17,663,858 | `c6372118867392d6ca846aaef109782ec44628f811e4ca2112c32278a6762f2d` |
| MISSION | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR + MISSION | 109,981 | 17,665,641 | `6a02900d5c8bd1eda3bfdfb9af80f36e04f2a80fefa843a47b49faacd8a7d237` |

## Wave 84 priorities

1. Probe the correction limit with negative minor normals and rows crossing the spacing change mid-chain.
2. Move the jambs back toward the exposed tips and test simultaneous box and leaf contact.
3. Trace a downhill diagonal braking pass with a rear wheel unloaded through recontact.
4. Repeat the four byte comparisons on physical ARM64 hardware when available.
