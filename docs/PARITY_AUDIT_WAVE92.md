# Wave 92A simulation audit

The angled row cleared **1,474,560 compressions** within four impulse and eight projection passes. **1,800,000 reversing-gate rolls** produced no invalid crossings, retained contacts or stale chord misses. All four replay streams matched byte for byte across four runtimes. The t09 contact trajectories changed from [Wave 91](PARITY_AUDIT_WAVE91.md).

## Rolled and pitched neighbors

[The row fixture](../crates/i82-sim/src/mission/wave82.rs#L97) crosses relative yaw ±0.024 rad with relative pitch ±0.012 rad on each major axis. The two banks are three frames apart, scaled to 75% so a pitched hull fits between the deck and the tapered roof. The end bunker accounts for the longitudinal half-axis projected into the row. Three placements about 2,048 m, two major axes, both initial orders, 20 slacks (0.25–5 mm), three seeds (90, 0x12345678, 0xdeadbeef) and four ratios give 2,880 trials of 512 alternating compressions.

* The original solver left **30.501 µm** of penetration between cars 5 and 6 on compression 4 at 19.3:1, seed 90. An intermediate correction limited to supported projections still let a car drift outside the roof. [Position correction](../crates/i82-sim/src/vehicle.rs#L2794) now uses the upright neighbor's heading or the two rolled headings' bisector for near-parallel side contacts. Impulses retain the separating-axis normal. Near-contact and supported projections use double precision.
* At 20.7:1 a rounded normal caused a 21 nm recontact that propagated into a **3.054 µm** residual on cars 8 and 9. The supported displacement constraint takes the dot product directly. Above 32:1 the grid search takes the nearest admissible major coordinate. [Roof resolution](../crates/i82-sim/src/lib.rs#L341) now starts with two sweeps remaining even when the chain is still moving. A single remaining sweep could recontact cars 11 and 12.
* All 97,320,960 pair probes and 13,271,040 row gaps cleared. For the three adjacencies involving a tilted car an independent f64 test takes the best separating gap over the six face normals and nine edge products. Other pairs use the signed horizontal row gap. Grid witnesses, stationary anchors, deck and roof corners, displacement reconstruction within 1e−12 m and exact repeat solves passed.

| Ratio | Frame peak / path (mm) | Solver peak / path (mm) | Combined peak / path (mm) | Minimum gap (µm) |
| ---: | ---: | ---: | ---: | ---: |
| 19.3 | 18.703 / 47.767 | 108.634 / 1,531.171 | 111.257 / 1,526.467 | 0.026278 |
| 20.7 | 19.419 / 60.193 | 114.755 / 1,678.047 | 122.480 / 1,617.855 | 0.000993 |
| 49.3 | 11.397 / 48.323 | 315.075 / 1,608.595 | 319.364 / 1,601.124 | 0.124142 |
| 50.7 | 12.509 / 60.018 | 308.043 / 1,449.070 | 303.564 / 1,446.634 | 0.064607 |

Peaks measure maximum absolute accumulated transverse displacement after the first shove. Paths sum absolute increments. Independent maxima separate the stored input's rounding from solver motion. The finite sweep bounds observed drift through 512 compressions only.

## Reversing tips

[The moving fixture](../crates/i82-sim/src/mission/wave78.rs#L439) crosses phases 0, 6, 12, 18 and 24 of 25 with all 625 endpoint pairs, three placements, both leaves, activation orders, ends, directions, approach slopes ±0.20 and six nominal widths. Translation perpendicular to the leaf preserves the nominal width. Both ends move 0.5 mm per tick and reverse after stride 14 during the roll. The test checks stored motion, activation, unchanged revision on mesh edits and crossing relative to the interpolated tip.

* **1.099–1.100 m** blocked all 600,000 rolls. **1.101–1.104 m** passed all 1,200,000 exactly once and finished over 0.70 m beyond the gate. Strides 8–11 accounted for 625,425, 566,875, 6,975 and 725 crossings respectively.
* The original blocked pose reached **549.631 mm** from an ideal tip. A rejected stride could leave a pedestrian stationary while the gate advanced. [Narrow passage handling](../crates/i82-sim/src/pedestrian.rs#L752) resolves that pose against the current geometry and reserves 1.05 grid spacings on a corrected chord, reduced to 0.85 between opposing faces. Always using the larger allowance stalled some static 1.101 m approaches.
* Over **54 million strides**, continuous f64 minimum clearance was **550.053495 mm** to the ideal moving tip, **550.005276 mm** to the stored moving tip and **550.145121 mm** to the fixed jamb. All **702,760,650** repeated sample queries agreed with the chord-local reuse decision.

## Shared material and tire loops

Static disassembly used the supplied DLL, SHA-256 `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5`.

* 0x10065293 selects the current car. Skid reads WHRF +0x808 → wheel +0x170 → material +0x40, skips a null wheel material and compares/stores the pointer at vehicle +0x784 (0x10065315/23). RoadNoise compares/stores the same slot at 0x1006541c/2a. The constructor clears it at 0x10056e8f. When both qualify on a change, Skid writes first. RoadNoise can skip rebuilding +0x788 and reuse its previous handle at 0x10065498. The road branch also lacks Skid's null check. The port keeps both eligible cues on the current surface and silences both on a missing tile. Retail playback of a stale handle remains unconfirmed.
* 0x1005fd65 plus 0x1007d89e/8c0 identify ignition at +0x3b4 + 0x68 = +0x41c. RoadNoise requires ignition off, speed above 3 m/s and ground contact. Wheel +0x1d0 clears at 0x100cb45b and sets at 0x100cb4ef. The wet branch at 0x100cc0dd reaches 0x100cc01c and clears +0x19a before counting latches at 0x10067dab. Teardown releases nonzero RoadNoise +0x788 and Skid +0x78c via 0x101f0a40 at 0x1005ac62/89. Immediate wreck silence is a port lifetime choice. No live retail audio was captured.
* [Player regressions](../crates/i82-sim/src/vehicle.rs#L3230) retain the same car through 30 material selections with both loops, each alone and neither. OL maps to Paved-Road, SL to Ice, DR to Packed-Dirt. WT/Water is a synthetic audio type because the supplied terr_sq.def has no Water record. The test invalidates only the WHRF tile, restores Dirt, hides and reveals the car, applies lethal damage and injects stale wreck cues. Six separate dry, banked, fully wet and dry-again steps check all four latches and both cues with ignition off. The public TireAudio API is unchanged.

## Replays and verification

The four-thread host suite passed **229 tests** in 358.66 s. Clippy with warnings denied and rustfmt passed. After a test-only iterator cleanup for Clippy, the sprint, asymmetric roll, closing gate and reversing gate tests passed again with identical Wave 92 clearance and crossing measurements. All replay harnesses, game-data bundles and wasm exports stayed outside the checkout and were removed.

Host x86-64 Rust 1.100.1, Docker `rust:1.97-slim-bookworm` 1.97.1, Node 26.13.0 wasm32 and headless Chromium 159.0.8154.6 wasm32 passed all 12 comparisons against the host. Docker and wasm omitted optional HTTP. The [in-memory replay procedure](PARITY_AUDIT_WAVE74.md#full-in-memory-replay) collected 199 successful VFS reads into 7,783,183 bytes. Each entry used two little-endian u32 lengths followed by the normalized name and payload. Bundle SHA-256 was `b6aa07e48f57b7a9b19b1afa69535bf2421ffe6d97f04bd46486f6d521d19631`. An out-of-tree release build exported the four tests in the order below, enabled both traces and loaded the bundle into MemoryOverlayProvider. The 8,843,998-byte wasm module imported only `env.emit`. Each recording used a fresh instance. Chromium ran with `--enable-features=WebAssemblyUnlimitedSyncCompilation`.

| Stream | Rows | Bytes | SHA-256 on all four runtimes |
| --- | ---: | ---: | --- |
| TRACE | 109,998 | 39,572,812 | `ea343c34e04fab3513cfed54ef9db26b014a1b4ee03ff9707b75394ababb63b4` |
| PAIR | 109,998 | 17,669,976 | `2c534a72c3b121c7f5c3fa243b0c3752d8d900fcb7c273c8654d802109d5cf8c` |
| MISSION | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR + MISSION | 110,019 | 17,671,759 | `f197bbb31ca8fd9a9447b269ec0b4e53ce8f4a88c61073fccb1493edc88dc058` |

Restoring the previous collision solver in a temporary Docker build reproduced all four Wave 91 hashes. In the t09 sweep, staggered and reverse staggered recordings the first changed PAIR rows were 22,405 (Creep3), 14,829 and 16,451 respectively. TRACE first changed two rows later in each. All t11 rows, mission events and row counts stayed identical.

```sh
export CARGO_TARGET_DIR=/tmp/i82-codex-target
mkdir -p "$CARGO_TARGET_DIR"
objdump -d -Mintel .game-data/re/i82sim.unpacked.dll > "$CARGO_TARGET_DIR/sim.asm"
cargo test -p i82-sim -- --test-threads=4
cargo test -p i82-sim wave92_ -- --nocapture --test-threads=1
cargo clippy -p i82-sim --all-targets -- -D warnings
rustfmt --edition 2024 --check crates/i82-sim/src/{lib,pedestrian,vehicle,mission/wave78,mission/wave82}.rs
I82_TRACE_DRIVE=1 I82_TRACE_POST=1 cargo test -p i82-sim --lib -- \
  wave72_t09 wave72_t11 wave73_t09 wave74_t09 --nocapture --test-threads=1 > "$CARGO_TARGET_DIR/replay.log"
for stream in TRACE PAIR MISSION 'PAIR|MISSION'; do
  LC_ALL=C grep -oE "($stream) .*" "$CARGO_TARGET_DIR/replay.log" | sha256sum
done
```

## Wave 93 priorities

1. Test unequal yaw magnitudes and changing pitch offsets beyond 512 compressions, particularly the 20.7:1 minimum gap and 49.3:1 peak drift.
2. Cross all 25 approach phases with reversing tips, vary reversal timing across the crossing itself and test simultaneous width changes.
3. Capture retail loop handles on simultaneous material changes, wet-to-dry exits and wreck lifetime transitions. Repeat replay comparisons on physical ARM64.
