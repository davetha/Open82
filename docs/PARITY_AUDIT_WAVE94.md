# Wave 94A simulation audit

The [three-car sweep](../crates/i82-sim/src/mission/wave82.rs#L112) exposed accumulated sideways travel near the 32:1 projection cutoff. The [opposing gate test](../crates/i82-sim/src/mission/wave78.rs#L1498) reproduced a 10.150 µm clearance shortfall. After both fixes, 1,474,560 compressions and 45,000 rolls passed. All four recorded streams matched [Wave 93](PARITY_AUDIT_WAVE93.md) on all four runtimes.

## Three adjacent rolled cars

Cars 5–7 bank at offsets of 3, 0 and 5 frames in the eight-pose sequence. Car 6 and car 5 exchange yaw magnitudes of 0.008 and 0.016 rad with opposing signs. Car 7 has 0.012 rad yaw opposite car 6 and opposite pitch. Upright cars 4 and 8 compete with signed yaw offsets of +0.003 and −0.005 rad relative to the row, reflected together each time car 6 changes yaw sign. Both headings lie inside both rolled pairs’ yaw intervals.

[Contact resolution](../crates/i82-sim/src/lib.rs#L316) now passes an upright bunker’s heading along near-parallel side contacts within the solve. A valid fixed heading takes precedence over a mobile neighbor’s heading. [Position correction](../crates/i82-sim/src/vehicle.rs#L2858) checks that heading against both longitudinal axes, including coincident endpoints. Impulses still use the separating-axis normal. The caps remain four impulse passes and eight projection passes.

A baseline run in a disposable copy kept the previous solver and raised only the new travel bounds for measurement. Peak combined drift reached **2,312.878 mm** at 32.1:1. With heading propagation alone, peak combined drift at 31.9:1 reached **935.273 mm**, versus 365.209 mm at 32.1:1. [Grid projection](../crates/i82-sim/src/vehicle.rs#L2696) now increases the accepted rounding residual gradually up to one minor spacing at 30:1. At that ratio the nearest major coordinate can already consume the fine grid’s 15-step lateral allowance. This removes the abrupt search change at 32:1.

Each ratio covers 720 trials of 512 alternating compressions with both starting orders, both dominant axes, three placements around 2,048 m, 20 slacks from 0.25 to 5 mm and seeds 90, 0x12345678 and 0xdeadbeef. Each compression carries forward eight transverse offsets. Peak is maximum absolute accumulated displacement after the initial shove. Path sums absolute increments. Each column reports independent extrema.

| Ratio | Input rounding peak / path (mm) | Solver peak / path (mm) | Combined peak / path (mm) | Minimum gap (µm) |
| ---: | ---: | ---: | ---: | ---: |
| 30.7 | 22.128 / 40.210 | 335.565 / 4,587.124 | 334.254 / 4,586.096 | 0.064776 |
| 31.9 | 13.677 / 43.382 | 385.439 / 4,602.127 | 389.145 / 4,601.926 | 0.045462 |
| 32.1 | 14.034 / 60.215 | 363.548 / 4,666.567 | 365.209 / 4,667.306 | 0.064073 |
| 33.3 | 30.090 / 50.555 | 387.938 / 4,591.553 | 384.506 / 4,591.724 | 0.059576 |

All 97,320,960 post-solve pair probes and 13,271,040 adjacency checks cleared. Six skew adjacencies per compression use independent f64 separating axes and three use signed row gaps. Grid witnesses, fixed anchors, floor and tapered roof corners, 1e−12 m displacement reconstruction and exact repeat solves passed. The drift bounds apply to these sequences through 512 compressions.

## Opposing tips and reversals

The two active leaves translate independently in the inclined deck’s horizontal basis. Relative to their positions at reversal, the left and right tip offsets per tick of distance from the turn are (+0.45, −0.60) and (−0.25, +0.40) mm across and along the passage. Motion starts at tick 3 and ends at 13. The fixture supplies the extremum by splitting the turning tick at 7.25, 8.50 or 9.75. Endpoint snapshots alone cannot reveal an unsampled reversal.

At (2049.33, 12, 2047.2), gap 1.104 m, endpoint code 252, negative approach, slope −0.20 and turn 9.75, the old nearest-only check allowed **549.989850 mm** to the stored left tip on stride 8. [Narrow movement](../crates/i82-sim/src/pedestrian.rs#L669) now retains nearby active vertices by collider and triangle slot across consecutive narrow strides. It checks each local receding vertex against each candidate chord, even when the other leaf becomes nearer. This assumes stable mesh topology between samples.

* Three placements × 625 independent tip offset pairs × three turns × two directions × two slopes × two gaps gave **855,000 linear legs**. Approach phase cycles through 25 values with the endpoint code. There were 59,780 left-to-right and 63,005 right-to-left changes of nearest stored tip on moving legs, including 24,687 in the turning tick.
* All **22,500** rolls at 1.098 m stayed blocked. All **22,500** at 1.104 m crossed exactly once. Signed area relative to the moving segment is quadratic. Bounding its middle Bézier coefficient excluded hidden out-and-back crossings on legs with equal endpoint signs.
* Continuous f64 projection of both relative chords against ideal and stored tips gave minima of **550.085820 mm** and **550.172793 mm** across 3,420,000 checks. There were zero invalid crossings, zero overlapping stored poses and zero stale chord misses in **13,174,912** repeated sample queries.

## Tire cue ownership

[The three-vehicle regression](../crates/i82-sim/src/vehicle.rs#L3498) exits into swimming depth twice, staging the pedestrian at each next door. Each occupied target rolls engine-off at 4.5 m/s under handbrake with both cues active. On-foot playback is silent. Boarding Ice and then Packed-Dirt retains only the new vehicle’s skid cue as ignition suppresses RoadNoise. At 12 m/s lateral slip, both cues follow the Packed-Dirt → Ice swap. Lethal damage silences the player.

Manual and timer respawn on a 5% grade with 0.25 m of water clear all four latches and both cues. The manual reset starts 80 mm above the ground. Its first wet, airborne step stays silent. The timed reset has already integrated one step. Both play only Water RoadNoise once grounded and rolling engine-off. No change to the public `TireAudio` API or cue logic was needed. This checks simulation state without measuring mixer handles or live retail audio.

## Verification

The four-thread host suite passed **236 tests in 504.97 s**, with zero failures and zero ignored. The three focused regressions passed in 45.14 s. Clippy passed with warnings denied and rustfmt passed on all five edited Rust files.

Host x86-64 Rust 1.100.1, Docker `rust:1.97-slim-bookworm` (1.97.1), Node 26.13.0 wasm32 and headless Chromium 159.0.8154.6 wasm32 passed all **12 byte comparisons** against the host. These are t09 and t11 recordings on one physical machine. The synthetic stress tests ran natively.

| Stream | Rows | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| TRACE | 109,998 | 39,572,812 | `ea343c34e04fab3513cfed54ef9db26b014a1b4ee03ff9707b75394ababb63b4` |
| PAIR | 109,998 | 17,669,976 | `2c534a72c3b121c7f5c3fa243b0c3752d8d900fcb7c273c8654d802109d5cf8c` |
| MISSION | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR + MISSION | 110,019 | 17,671,759 | `f197bbb31ca8fd9a9447b269ec0b4e53ce8f4a88c61073fccb1493edc88dc058` |

```sh
export CARGO_TARGET_DIR=/tmp/i82-codex-target
mkdir -p "$CARGO_TARGET_DIR"
cargo test -p i82-sim -- --test-threads=4
cargo test -p i82-sim wave94_ -- --nocapture --test-threads=1
cargo clippy -p i82-sim --all-targets -- -D warnings
rustfmt --edition 2024 --check crates/i82-sim/src/{lib,pedestrian,vehicle,mission/wave78,mission/wave82}.rs
I82_TRACE_DRIVE=1 I82_TRACE_POST=1 cargo test -p i82-sim --lib -- \
  wave72_t09 wave72_t11 wave73_t09 wave74_t09 --nocapture --test-threads=1 > "$CARGO_TARGET_DIR/replay.log"
for stream in TRACE PAIR MISSION 'PAIR|MISSION'; do
  LC_ALL=C grep -oE "($stream) .*" "$CARGO_TARGET_DIR/replay.log" | sha256sum
done
```

Docker and wasm used disposable copies of the simulation, formats and VFS crates with optional VFS HTTP disabled. Run the same replay in the Docker image with the game directory mounted read-only. For wasm, follow [Wave 74](PARITY_AUDIT_WAVE74.md#full-in-memory-replay). A native recording of successful VFS reads yielded 199 unique entries. Sort by normalized name and concatenate each pair of little-endian u32 lengths followed by name and payload. The bundle was 7,783,183 bytes, SHA-256 `b6aa07e48f57b7a9b19b1afa69535bf2421ffe6d97f04bd46486f6d521d19631`.

In the temporary cdylib, populate `MemoryOverlayProvider` from the bundle, force both trace flags on, route the three trace formats through `env.emit(ptr,len)` and export the four filtered tests as unmangled C functions. Build with `CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_LINKER=wasm-ld cargo rustc --release --lib -p i82-sim --target wasm32-unknown-unknown -- --cfg test`. The module was 8,855,653 bytes, SHA-256 `b7149318d2d85dd6869a5100762024c810566675b1ee655172a2693a18c3d982`. Instantiate afresh in filter order, decode UTF-8 at each call and append one LF. Run the same driver via `node driver.js` and a local HTML wrapper with `chrome --headless --enable-features=WebAssemblyUnlimitedSyncCompilation --dump-dom`. Compare decoded rows in emission order, preserving the interleaving of PAIR and MISSION. All temporary harnesses, exports and bundled assets were removed.

## Wave 95 priorities

1. Sweep mismatched bunker headings and longer rows around the rounding transition from 25:1 to 30:1. Track transverse motion beyond 512 compressions.
2. Stagger the two reversal times independently and test mesh replacement, deactivation and reactivation while the nearest vertex changes.
3. Capture actual tire-loop handles through the wet carjack and wreck sequence. Repeat the four streams on physical ARM64.
