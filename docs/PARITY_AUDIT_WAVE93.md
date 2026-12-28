# Wave 93A simulation audit

Two corrections address residual bunker contact and corner cutting at a receding gate. **2,211,840 compressions** and **15,000,000 rolls** exercise the changes. Four replay streams match [Wave 92](PARITY_AUDIT_WAVE92.md) byte for byte on all four runtimes.

## Unequal yaw and changing pitch

[The row test](../crates/i82-sim/src/mission/wave82.rs#L106) runs 2,880 trials of 768 alternating compressions across the 2,048 m spacing boundary. Each trial carries forward all eight transverse offsets. Three seeds (90, 0x12345678, 0xdeadbeef), two major axes, three placements, both initial orders and 20 slacks (0.25–5 mm) cover each ratio. The rolled cars swap opposite yaw magnitudes of 0.008 and 0.016 rad. Their pitches of ±0.006 and ±0.004 rad give signed relative offsets of ±0.002 and ±0.010 rad. The eight input poses retain the three-frame bank offset and 75% roll scaling from Wave 92.

The old heading bisector projected beyond the clearance available at the far bunker. At 19.3:1 and 0.25 mm slack, cars 9 and 10 overlapped by **67.045 µm** on compression 2 with seed 0x12345678 and **85.994 µm** on compression 4 with seed 90. Choosing the shallowest horizontal face instead produced over 1 m of accumulated sideways displacement. [The contact loop](../crates/i82-sim/src/lib.rs#L295) now remembers upright neighbors' headings for one solve. For two rolled cars abreast, [position correction](../crates/i82-sim/src/vehicle.rs#L2848) uses that heading if it lies between the two almost parallel axes. Otherwise it keeps the bisector. Impulses retain the SAT normal. The caps remain four impulse passes and eight projection passes.

Travel measurements exclude the initial shove. Peak is the maximum absolute accumulated transverse displacement. Path sums absolute increments. Maxima for input rounding, solver motion and their sum are independent.

| Ratio | Rounding peak / path (mm) | Solver peak / path (mm) | Combined peak / path (mm) | Minimum gap (µm) |
| ---: | ---: | ---: | ---: | ---: |
| 19.3 | 16.373 / 71.697 | 219.329 / 2,787.695 | 224.050 / 2,744.081 | 0.026462 |
| 20.7 | 33.062 / 90.348 | 154.933 / 2,590.669 | 135.012 / 2,500.321 | 0.000993 |
| 49.3 | 18.612 / 72.531 | 296.991 / 2,473.643 | 297.002 / 2,466.551 | 0.108921 |
| 50.7 | 41.420 / 90.087 | 214.745 / 2,293.861 | 231.188 / 2,292.870 | 0.091749 |

All **145,981,440** post-solve pair probes and **19,906,560** adjacency checks cleared. Each compression uses independent f64 separating-axis gaps for the three tilted adjacencies and signed row gaps elsewhere. Grid witnesses, fixed anchors, floor and roof corners, displacement reconstruction within 1e−12 m and exact repeat solves passed. The smallest gap was about 0.99 nm at 20.7:1. The peak combined drift was 297.002 mm at 49.3:1. The bounds cover the sampled sequences through 768 compressions.

## Moving gate clearance

[The roll test](../crates/i82-sim/src/mission/wave78.rs#L449) crosses all 25 approach phases with 625 independent endpoint pairs, three placements, two leaves, both ends, activation orders, directions and slopes (±0.20). The tested leaf moves perpendicular to its face by 0.5 mm per stride, reversing after stride 7, 8, 9, 10 or 11. Both ends simultaneously extend by 0.5 mm per stride on strides 1–8 (1.104 → 1.100 m) or retract on strides 4–11 (1.100 → 1.104 m). Jambs stay fixed. Every successful roll crosses while the width is changing.

At phase 6, endpoint code 7, turn 7 and stride 8, the original path approached within **549.873183 mm** of the moving tip. A chord clear against the new mesh can cut through a receding corner earlier in the stride. [Narrow movement](../crates/i82-sim/src/pedestrian.rs#L669) now tracks the nearest active gate vertex across consecutive narrow strides. For a matching receding vertex it checks the relative segment in f64, reserving half a diagonal grid spacing for tip rounding. It rejects an unsafe chord before accepting either a clear sample sequence or a corrected endpoint. This check covers local, linear tip motion. It does not model arbitrary mesh deformation.

| Reverse after stride | Crossed on 8 | Crossed on 9 | Crossed on 10 |
| ---: | ---: | ---: | ---: |
| 7 | 839,225 | 657,075 | 3,700 |
| 8 | 831,750 | 664,825 | 3,425 |
| 9 | 833,925 | 662,250 | 3,825 |
| 10 | 827,525 | 670,525 | 1,950 |
| 11 | 837,575 | 658,475 | 3,950 |

All **7,500,000 closing rolls** stayed blocked. All **7,500,000 opening rolls** crossed once through the interpolated gap and finished more than 0.70 m beyond the gate. Across 450,000,000 strides the continuous f64 minima were **550.003245 mm** to the ideal moving tip, **550.086792 mm** to the stored moving tip and **550.131565 mm** to the fixed jamb. No stored pose retained a collision. All 5,198,427,275 repeated sample queries agreed with the chord reuse decision.

## Tire loops and ownership

Static audit of the supplied unpacked DLL, SHA-256 `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5`.

* The routine at 0x10065280 filters for the current car at 0x10065293. Both loops read the right-front material via +0x808 → +0x170 → +0x40. Skid compares and writes +0x784 at 0x10065315/23 before RoadNoise compares and writes it at 0x1006541c/2a. When Skid consumes the change, RoadNoise can jump to 0x10065498 and reuse +0x788. Skid checks for a null wheel material. RoadNoise dereferences it directly. The port selects both eligible cues from the same current tile and silences missing tiles.
* Wheel +0x1d0 clears at 0x100cb45b and sets at 0x100cb4ef. The wet check at 0x100cc0dd can call 0x100cc010, clearing the skid latch at +0x19a. The four reads at 0x10067dab, 0x10067dd2, 0x10067dfa and 0x10067e22 aggregate those latches. Teardown checks RoadNoise +0x788 and Skid +0x78c for nonzero handles and releases them at 0x1005ac62/89. This does not establish the audible lifetime of a retail loop on exit or wreck. No live retail audio was captured.
* [The seven-step test](../crates/i82-sim/src/vehicle.rs#L3351) changes Paved-Road to Ice with both cues active, then leaves water onto Ice under lateral slip and onto Packed-Dirt without slip. It checks all four latches, ground and water state, material names and both cues on every step. [The carjack test](../crates/i82-sim/src/vehicle.rs#L3394) exits a handbraking car at 4.5 m/s, checks silence on foot, then boards an occupied car on Ice. Ignition suppresses RoadNoise immediately while the second car retains its own skid cue. Lethal damage silences both loops. Injected stale cues stay silent through manual and timer respawn, with all latches reset. No audio logic or public `TireAudio` change was needed.

## Replay and verification

The four-thread host suite passed **233 tests in 444.48 s**, with zero ignored. Clippy passed with warnings denied. Rustfmt passed on all five edited Rust files. The final suite reproduced all 750 gate summaries and crossing histograms from the focused sweep.

Host x86-64 Rust 1.100.1, Docker `rust:1.97-slim-bookworm` (1.97.1), Node 26.13.0 wasm32 and headless Chromium 159.0.8154.6 wasm32 passed all 12 byte comparisons against the host. These recordings cover t09 and t11 on one physical machine. They do not exercise every new synthetic pose.

| Stream | Rows | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| TRACE | 109,998 | 39,572,812 | `ea343c34e04fab3513cfed54ef9db26b014a1b4ee03ff9707b75394ababb63b4` |
| PAIR | 109,998 | 17,669,976 | `2c534a72c3b121c7f5c3fa243b0c3752d8d900fcb7c273c8654d802109d5cf8c` |
| MISSION | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR + MISSION | 110,019 | 17,671,759 | `f197bbb31ca8fd9a9447b269ec0b4e53ce8f4a88c61073fccb1493edc88dc058` |

```sh
export CARGO_TARGET_DIR=/tmp/i82-codex-target
mkdir -p "$CARGO_TARGET_DIR"
objdump -d -Mintel .game-data/re/i82sim.unpacked.dll > "$CARGO_TARGET_DIR/sim.asm"
cargo test -p i82-sim -- --test-threads=4
cargo test -p i82-sim wave93_ -- --nocapture --test-threads=1
cargo clippy -p i82-sim --all-targets -- -D warnings
rustfmt --edition 2024 --check crates/i82-sim/src/{lib,pedestrian,vehicle,mission/wave78,mission/wave82}.rs
I82_TRACE_DRIVE=1 I82_TRACE_POST=1 cargo test -p i82-sim --lib -- \
  wave72_t09 wave72_t11 wave73_t09 wave74_t09 --nocapture --test-threads=1 > "$CARGO_TARGET_DIR/replay.log"
for stream in TRACE PAIR MISSION 'PAIR|MISSION'; do
  LC_ALL=C grep -oE "($stream) .*" "$CARGO_TARGET_DIR/replay.log" | sha256sum
done
```

For Docker, run the same replay command inside the image with the game directory mounted read-only. Docker and wasm used disposable three-crate workspaces containing the same simulation, formats and VFS sources, with optional VFS HTTP disabled. The [Wave 74 procedure](PARITY_AUDIT_WAVE74.md#full-in-memory-replay) recorded 199 distinct successful reads. Sorting normalized names and writing two little-endian u32 lengths, name and payload for each produced 7,783,183 bytes, SHA-256 `b6aa07e48f57b7a9b19b1afa69535bf2421ffe6d97f04bd46486f6d521d19631`.

In the temporary wasm copy, enable both traces, populate `MemoryOverlayProvider` from that bundle and export the four filtered tests in command order as C functions. Build the cdylib with `CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_LINKER=wasm-ld cargo rustc --release --lib -p i82-sim --target wasm32-unknown-unknown -- --cfg test`. The 8,849,679-byte module imported only `env.emit`, receiving a UTF-8 pointer and length per row. Instantiate afresh for each replay and append LF per emitted row. Chromium used `--headless --enable-features=WebAssemblyUnlimitedSyncCompilation --dump-dom` with a local driver. The temporary harnesses, wasm exports and bundled assets were removed.

## Wave 94 priorities

1. Try three rolled neighbors and competing upright headings, including ratios on either side of the 32:1 projection cutoff.
2. Move opposing tips independently, switch the nearest vertex during a stride and reverse inside a tick with piecewise-linear clearance checks.
3. Capture live loop handles through a simultaneous swap, carjack and wreck. Repeat all four streams on physical ARM64.
