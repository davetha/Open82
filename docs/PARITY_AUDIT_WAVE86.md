# Wave 86A simulation audit

All 7,680 row solves cleared. The gate fix stopped 35,850 closed crossings while preserving all 80,000 open passages. The DLL selects right-front surface audio. Remote peers now shed custom geometry and weapons when switching to stock. All four [Wave 85 streams](PARITY_AUDIT_WAVE85.md) reproduced exactly.

## Rolled fifth car at 2,048 m

The [row sweep](../crates/i82-sim/src/mission/wave82.rs#L48) pivots on car 5 with 0.08 rad roll. Two negative major axes, four minor components near −0.1, three minor offsets, 20 slack settings (0.25–5 mm) and two traversal orders give 960 trials. Each trial starts with the original branched collision. Seven more compressions restore the initial axial positions and velocities of the eight moving cars while carrying their accumulated lateral offsets forward. Drift is relative to the first solved pose, excluding the initial shove from the side branch.

[Supported projection](../crates/i82-sim/src/vehicle.rs#L2591) now accepts the first outward rounding within 0.75 minor-coordinate spacings, starting with the nearest dominant coordinate. Previously, minimizing excess separation unconditionally could spend a full dominant spacing sideways on successive compressions. Peak drift fell from **17.175 to 11.041 mm** over seven repeats. The regression bounds it at 12 mm. The four impulse and eight projection passes are unchanged.

| Axis and order | Solves | Minimum signed gap (µm) | Peak row drift (mm) | Peak rolled-car drift (mm) |
| --- | ---: | ---: | ---: | ---: |
| −X forward | 1,920 | 1.461 | 8.588 | 1.227 |
| −X reverse | 1,920 | 0.417 | 8.588 | 8.588 |
| −Z forward | 1,920 | 0.330 | 2.454 | 2.454 |
| −Z reverse | 1,920 | 0.237 | 11.041 | 11.041 |

The independent f64 feasibility witness had at least 0.010 µm spare. All 69,120 signed gaps and 506,880 pair rechecks cleared. Anchors, tapered roof, deck and exact repeat-solve position and velocity checks passed.

## Oblique passage at the diameter

The [inclined gate sweep](../crates/i82-sim/src/mission/wave78.rs#L370) covers 625 endpoint phase combinations per approached leaf, both leaves, ends, faces and closure orders, and approach slopes of ±0.20 at 4 m/s. Each walker takes 36 strides from 0.75 m before the gate. Open runs must cross once inside the usable gap by interpolation and finish more than 0.70 m beyond the plane. The highest coordinate was 4,063.905 m.

| Nominal gap (m) | Crossings before | Crossings after | Fully through after |
| --- | ---: | ---: | ---: |
| 1.095 | 0 | 0 | 0 |
| 1.099 | 15,850 | 0 | 0 |
| 1.100 | 20,000 | 0 | 0 |
| 1.105, 1.110, 1.120, 1.150 | 20,000 each | 20,000 each | 20,000 each |

A 50 mm stride could skip the blocked chord and end clear. [Horizontal movement](../crates/i82-sim/src/pedestrian.rs#L658) probes for opposing walls, subdivides near the pinch point and reserves clearance for the curved tip in wider openings. Subdividing every wall slide changed four previous crowd traces. Restricting the change to opposing contacts preserved them. Across 5,040,000 strides there were zero failed contact rechecks. Minimum f64 endpoint distances to the ideal tip, stored tip and jamb were 0.550195, 0.550341 and 0.550341 m respectively.

## Both rear springs unloaded under service braking

Static inspection of the supplied `i82sim.unpacked.dll` corrects the earlier last-loaded-wheel assumption. [WHRF](PARITY_AUDIT_WAVE53.md) is stored at vehicle +0x808. Skid at `0x100652db..0x10065309` and RoadNoise at `0x100653fe..0x10065410` read that wheel's surface +0x170 and audio +0x40. The [simulation](../crates/i82-sim/src/vehicle.rs#L1926) now selects probe 1 independently of spring load. Waves 81–85 retain their physics checks and expect audio at the right-front crossing. This is a static DLL comparison, without a retail audio capture.

The [m10 SBX trace](../crates/i82-sim/src/vehicle.rs#L2992) begins 1.7 m before the aligned Z 2,176 m seam with 0.16 m initial compression offset, 0.09 rad yaw, 1 m/s lateral speed and 80% brake. The SL/AS split is synthetic. Spring history evolves continuously. Ticks start at zero.

| Transition and speed | Crossings 0 / 1 / 2 / 3 | Both unloaded | Rear heights at crossing (m) | Recontact tick and rear loads (kN) |
| --- | --- | --- | --- | --- |
| SL → AS, 36 m/s | 2 / 1 / 8 / 8 | 1–8 | 27.038113 / 26.986990 | 9, 14.574 / 12.586 |
| AS → SL, 40 m/s | 2 / 1 / 7 / 7 | 1–7 | 27.071634 / 27.020510 | 8, 19.713 / 17.430 |

Only wheel 1 had crossed at tick 1, when audio switched 10 → 1 or 1 → 10. All 116 probes remained compressed. Peak plane error was 1.907 µm and maximum height step 0.274088 m. Both rear brakes delivered exactly zero force while unloaded. All four wheels braked for six consecutive ticks from recontact. Forward deceleration stayed positive through those ticks, angular speed stayed below 1.5 rad/s and final absolute lateral speed was below 0.03 m/s.

## Remote stock replacement

The [in-memory test](../crates/i82-sim/src/lib.rs#L5972) caught a synthetic `remote_91.vdf` pose overwriting peer 301's tag. A stock pose could also rename a custom build while retaining its chassis and launcher. [Pose handling](../crates/i82-sim/src/lib.rs#L2016) preserves the custom tag and seven rocket rounds through blank, Lightning fallback and synthetic poses. A Bus selection clears the custom geometry, weapon and special slots and contact bonus while the named VDF loads. [Spec replacement](../crates/i82-sim/src/lib.rs#L1422) carries full respawn health to the new maximum.

The loaded 9,000 lb Bus kept its 500-round machine gun across respawn. Explicit `try_apply_remote_vdf_by_name` selected the unarmed Lightning even though an ordinary Lightning pose is ambiguous. Removing the custom peer and rejoining as 301 and 302 with a stale synthetic pose left no custom tag or slots. Public signatures are unchanged.

## Verification

All four focused tests and all 203 crate tests passed with local game data. Clippy and rustfmt passed on the requested targets and five edited Rust files.

Host Rust 1.100.1, Docker `rust:1.97-slim-bookworm` (1.97.1), Node 26.13.0 wasm32 and headless Chromium 159.0.8154.107 wasm32 ran the [Wave 75 recordings](PARITY_AUDIT_WAVE75.md) in order. All twelve host-to-runtime `cmp` checks passed. Docker and wasm omitted optional HTTP. The temporary wasm harness loaded 199 local VFS names (7,779,287 payload bytes) and used one fresh instance per recording with only `env.emit` imported. All runtimes used x86-64 hardware.

| Stream | Rows | Bytes | SHA-256 on all four runtimes |
| --- | ---: | ---: | --- |
| TRACE | 109,960 | 39,559,132 | `38b9e8a9838a97eab4ff09eecb1bb4657f6eee4b488667ef259005390fd1d68d` |
| PAIR | 109,960 | 17,663,858 | `c6372118867392d6ca846aaef109782ec44628f811e4ca2112c32278a6762f2d` |
| MISSION | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR + MISSION | 109,981 | 17,665,641 | `6a02900d5c8bd1eda3bfdfb9af80f36e04f2a80fefa843a47b49faacd8a7d237` |

```sh
cargo test -p i82-sim --lib wave86_ -- --nocapture --test-threads=1
cargo test -p i82-sim -- --test-threads=4
cargo clippy -p i82-sim --all-targets -- -D warnings
rustfmt --edition 2024 --check crates/i82-sim/src/{lib,pedestrian,vehicle,mission/wave{78,82}}.rs
I82_TRACE_DRIVE=1 I82_TRACE_POST=1 cargo test -p i82-sim --lib -- \
  wave72_t09 wave72_t11 wave73_t09 wave74_t09 --nocapture --test-threads=1
```

## Wave 87 priorities

1. Measure drift beyond eight compressions and alternate traversal order within a trial.
2. Probe 1.101–1.104 m gaps at sprint speed and vary the grid spacing across the approach.
3. Compare right-front audio with a missing or airborne WHRF probe and a retail capture.
4. Exercise out-of-order stock and custom deliveries after reconnect. Repeat the four streams on physical ARM64 when available.
