# Wave 88A simulation audit

Changing roll and axis restarted lateral travel in all 960 trials. A precision fix removed a false collision on recheck. The sprint fix cleared all 5,068,800 measured strides. The DLL's rear oil override leaves right-front audio selection intact. Delayed vehicle loads can now check connection identity. All four [Wave 87 recordings](PARITY_AUDIT_WAVE87.md) reproduced byte for byte.

## Rolled pivot at 2,048 m

The [fixture](../crates/i82-sim/src/mission/wave82.rs#L71) alternates traversal for 32 compressions. Car 5 cycles through +0.08, −0.04, −0.08 and +0.06 rad. The major axis switches between −X and −Z every two compressions. Each frame preserves nominal slack by adjusting the end car and bunker for the change in projected width. The side branch rotates with the row. Each moving car retains its signed lateral offset. Both starting axes and orders, four minor components, three offsets and 20 slack values give 30,720 solves.

On compression 8 with 0.25 mm slack, minor offset 2,048.75 m and an X-dominant normal, the minimum signed gap was **+0.0524 µm**, yet the pair recheck reported IDs 6 and 7 in contact. [Horizontal overlap](../crates/i82-sim/src/vehicle.rs#L2720) now uses the same f64 cancellation check for near-touching equal-support pairs as for supported projections. The four impulse and eight projection limits are unchanged.

| Compression | Peak displacement from first solve (mm) | Longest cumulative path (mm) |
| --- | ---: | ---: |
| Through 12 | 13.833 | 15.742 |
| Through 32 | 21.193 | 37.995 |
| Through 128, extended run | 34.689 | 159.579 |

All 276,480 adjacent gaps cleared, with a minimum of 0.01086 µm. All 2,027,520 pair rechecks, independent witnesses, fixed anchors, deck, roof and exact repeat solves passed. In 120 trials displacement exceeded the fixed-roll fixture's 12 mm bound. The changing-frame test checks 22 mm displacement and 39 mm path at 32 compressions. These are regression bounds for that sequence. The fixed-roll limits remain intact. In a temporary 128-compression run, 141 trials exceeded their own 32-compression peak. The global maximum first occurred at compression 84. Travel continued through 128. Relaxing the projection rounding threshold from 0.75 to 0.875 spacing broke the Wave 85 reversed-anchor test, so the rounding policy stays unchanged.

## Continuous sprint clearance

The [sweep](../crates/i82-sim/src/mission/wave78.rs#L398) adds 0 through 15/16 of an approach stride to the 0.75 m start. Each gap covers 38,400 trials with three placements, both leaves, ends, faces and closure orders, slopes ±0.20 and 25 joint X/Z perturbations of both tips. The previous 625 independent endpoint combinations still run at the original start. Each trial uses 22 strides at 6.84 m/s and 80 Hz.

The f64 check projects each ideal and stored tip onto the entire segment between stored poses. Both ends project beyond the leaf. In jamb coordinates both stay outside the near face, so the minimum comes from the stride endpoints against the face or its two corners against the stride.

| Gap (m) | Crossings before | Finished >0.70 m beyond before | Crossings and finishes after |
| --- | ---: | ---: | ---: |
| 1.099, 1.100 | 0 | 0 | 0 |
| 1.101 | 38,388 | 38,382 | 38,400 |
| 1.102, 1.103, 1.104 | 38,400 each | 38,400 each | 38,400 each |

Before the fix, every endpoint passed contact recheck, yet minimum distances to the ideal tip, stored tip and jamb were 548.434, 548.542 and 548.592 mm. [Narrow passage movement](../crates/i82-sim/src/pedestrian.rs#L658) now accounts for spacing changes within reach, projects intermediate corrections onto the stored endpoint and rechecks the resulting chord before accepting it. Minimum distances rose to **550.024, 550.131 and 550.150 mm**. No recrossings or residual contacts occurred. A temporary 64-phase run also passed all 20,275,200 strides, with minima of 550.020, 550.107 and 550.129 mm.

## Oil slick and airborne WHRF

Static inspection used the local DLL with SHA-256 `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5`. No retail audio was recorded.

* At `0x100b3fdb..0x100b3ff7`, the material ID `0x4c4f` (OL) sets global `0x102e0e68`. The supplied terr_sq.def gives OL friction 0.3, rolling resistance 0 and Concrete audio.
* At `0x100616ce..0x10061720`, only [WHLB and WHRB](PARITY_AUDIT_WAVE53.md) (+0x80c and +0x810) receive 4.5 seconds at wheel +0x24c. The wheel decrements the timer at `0x100cbd56..0x100cbd7e`. After the terrain query, a positive timer substitutes OL at +0x170 before the compression check (`0x100cc4c6..0x100cc54c`).
* Skid (`0x100652db..0x10065337`) and RoadNoise (`0x100653ea..0x10065450`) both follow vehicle +0x808 → WHRF +0x170 → audio +0x40. Both compare against +0x784. Skid skips a null material. RoadNoise skips the all-air bit. Neither reads a rear override.

The [world query](../crates/i82-sim/src/world.rs#L1142) and vehicle selector agree. No audio change was needed. The [crest regression](../crates/i82-sim/src/vehicle.rs#L3017) forks dry and oiled cars at the m10 seam with the handbrake engaged, both SL/AS orders and WHRF intact or blown. At tick 1, WHRF was 51.447 mm above the surface. Both loaded rears skidded with friction 0.3, while audio switched 10 → 1 or 1 → 10 exactly as on the dry fork. Full lift and missing terrain retained the previous selection. Advancing the timer to its last tick restored dry friction on tick 2.

## Delayed VDF deliveries

[SimSession](../crates/i82-sim/src/lib.rs#L1371) assigns a session-local generation on remote insertion. Ordinary poses and respawns preserve it. Removal and promotion to a host bot retire it. Capture `remote_peer_generation(id)` when queueing work and pass it to `try_apply_remote_vdf_by_name_for_generation` or `set_remote_custom_vdf_for_generation`. A mismatch returns false before VFS access. Existing methods retain their signatures and remain authoritative for unversioned calls.

The [peer 301 regression](../crates/i82-sim/src/lib.rs#L6051) rejects both stale payload types while absent, on the replacement's first pose and after current stock and custom loads. The Bus kept 37 rounds and the custom launcher kept seven rockets. Client queue integration and identity across replacement sessions are outside this simulation change.

## Verification

All four focused tests, 211 crate tests, Clippy and rustfmt passed. The [Wave 75 recordings](PARITY_AUDIT_WAVE75.md) ran in order on x86-64 host Rust 1.100.1, Docker `rust:1.97-slim-bookworm` 1.97.1, Node 26.13.0 wasm32 and headless Chromium 159.0.8154.6 wasm32. All 12 host-to-runtime `cmp` checks passed. Docker and wasm omitted optional HTTP. The temporary wasm harness embedded 199 local VFS names (7,779,287 bytes), enabled both trace hooks, imported only `env.emit` and created a fresh instance per recording.

| Stream | Rows | Bytes | SHA-256 on all four runtimes |
| --- | ---: | ---: | --- |
| TRACE | 109,960 | 39,559,132 | `38b9e8a9838a97eab4ff09eecb1bb4657f6eee4b488667ef259005390fd1d68d` |
| PAIR | 109,960 | 17,663,858 | `c6372118867392d6ca846aaef109782ec44628f811e4ca2112c32278a6762f2d` |
| MISSION | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR + MISSION | 109,981 | 17,665,641 | `6a02900d5c8bd1eda3bfdfb9af80f36e04f2a80fefa843a47b49faacd8a7d237` |

```sh
objdump -d -Mintel .game-data/re/i82sim.unpacked.dll
cargo test -p i82-sim --lib wave88_ -- --nocapture --test-threads=1
cargo test -p i82-sim -- --test-threads=4
cargo clippy -p i82-sim --all-targets -- -D warnings
rustfmt --edition 2024 --check crates/i82-sim/src/{lib,vehicle,pedestrian,mission/wave{78,82}}.rs
I82_TRACE_DRIVE=1 I82_TRACE_POST=1 cargo test -p i82-sim --lib -- \
  wave72_t09 wave72_t11 wave73_t09 wave74_t09 --nocapture --test-threads=1 |
  LC_ALL=C grep -oE '(PAIR|MISSION) .*' | sha256sum
```

## Wave 89 priorities

1. Separate rounding during frame changes from solver drift over irregular roll and axis sequences beyond 128 compressions.
2. Sweep asymmetric tip perturbations and faster rolls through narrow passages. Measure the cost of the chord rechecks.
3. Capture retail crest audio and test a mapped OL tile under WHRF separately from a rear slick.
4. Carry generation and session identity through client retries. Repeat all four streams on physical ARM64.
