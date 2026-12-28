# Wave 95A simulation audit

Two regressions reproduced on the [Wave 94](PARITY_AUDIT_WAVE94.md) solver. A skew bunker steered a banked row into the tapered roof. A replacement gate panel inherited a receding corner from its predecessor and shortened a roll. After correction, **1,843,200 compressions** and **90,000 rolls** passed.

## Four banked cars between skew bunkers

The [row test](../crates/i82-sim/src/mission/wave82.rs#L118) keeps the two fixed headings at +0.003 and −0.005 rad in row coordinates. Only each bunker's inward face changes the space budget. Cars 4–7 use bank offsets 6, 3, 0 and 5 in the eight-pose sequence. The fourth banked car added on the left has 0.010 rad yaw with car 6's sign and pitch opposite car 5. Car 6 starts on the 2,048 m grid boundary.

In a disposable copy using the previous solver, raising only the new travel limits let the roof checks run. At 29.4:1 with seed 0xdeadbeef, combined drift reached **993.487 mm by compression 128**. Car 7 breached the roof by up to **0.170350 mm** among the first failures. With the fix, peak combined drift through 128 was **227.197 mm** across all four ratios.

[Contact resolution](../crates/i82-sim/src/lib.rs#L336) now propagates the upright car's heading when a near-parallel side contact connects it to a bunker. A tilted neighbor still inherits the fixed heading. The separating-axis impulse, rounding ramp and four impulse plus eight projection pass limits are unchanged.

Each ratio has 720 runs of 640 compressions, alternating traversal order. The matrix covers both starting orders, both dominant axes, three placements, 20 slacks from 0.25 to 5 mm, and seeds 90, 0x12345678 and 0xdeadbeef. Eight transverse offsets carry forward. Peak measures maximum absolute accumulated displacement after the initial shove. Path sums absolute increments. Columns give independent extrema.

| Ratio | Input rounding peak / path (mm) | Solver peak / path (mm) | Combined peak / path (mm) | Minimum gap (µm) |
| ---: | ---: | ---: | ---: | ---: |
| 25.3 | 18.332 / 62.846 | 530.180 / 6,011.746 | 525.844 / 6,010.922 | 0.065777 |
| 27.7 | 34.563 / 48.968 | 572.149 / 5,965.060 | 570.853 / 5,965.835 | 0.032545 |
| 29.4 | 29.620 / 41.366 | 511.570 / 6,013.032 | 516.417 / 6,013.666 | 0.063546 |
| 30.1 | 28.875 / 69.923 | 519.045 / 6,017.874 | 516.567 / 6,017.872 | 0.061605 |

All **121,651,200** post-solve pair probes and **16,588,800** independent f64 adjacency checks cleared. Grid witnesses, floor and roof corners, fixed poses and velocities, displacement reconstruction within 1e−12 m and exact repeat solves passed. The peak stays below 600 mm for these runs. The measurements do not bound drift beyond 640 compressions.

## Independently reversing gate leaves

The [gate test](../crates/i82-sim/src/mission/wave78.rs#L1503) uses all six ordered unequal pairs of turns from ticks 7.25, 8.50 and 9.75. Each turn splits its tick into linear legs. The endpoint code selects which leaf deactivates on tick 4, reactivates on 5, grows from 2 to 2.25 m by replacement on 6 and reverses triangle order on 8. The same prop ID and collider index survive both changes.

At (2046.8, 12, 2049), gap 1.098 m, code 125, turns (7.25, 9.75), negative approach and slope −0.20, the old slot check ended tick 6 **21.094 mm** horizontally from the fresh-history control. Simply clearing history on every remesh also lost protection for continuously moving corners. In a separate reorder-only probe, ideal clearance fell to **549.940266 mm**.

[Narrow strides](../crates/i82-sim/src/pedestrian.rs#L681) retain the gate, collider, prop, wall triangle count, bounding dimensions and normalized corner position. A changed binding, inactive mesh, changed count or extent change greater than twice the stride invalidates the match. A moving corner must still map within two coordinate spacings. If its slot changed, the solver searches the current mesh once before checking chords. This uses sampled geometry. A remove-and-reinsert between samples with identical identifiers and geometry is indistinguishable from continuous motion.

* Three placements × 625 independent endpoint codes × six turn pairs × two directions × two slopes × two gaps produced **1,800,000 linear legs**. Both leaves were active for 121,340 left-to-right and 124,536 right-to-left nearest-tip switches, including 96,982 in turning ticks and 46,281 on the reordered leg.
* All **45,000** rolls at 1.098 m stayed blocked. All **45,000** at 1.104 m crossed exactly once. The quadratic signed-area check found zero invalid crossings. No stored pose overlapped.
* Minimum continuous f64 horizontal clearance was **550.082951 mm** to ideal tips and **550.165944 mm** to stored tips across **7,200,000** relative-chord checks. The geometric checks include the inactive tip's nominal path. All **23,501,782** repeated collision queries agreed with the reused misses.
* All **360,000** controls matched position and velocity exactly. Ticks 4–6 discard the changing leaf's history in the control. Tick 8 keeps the original triangle order in the control.

### Deactivation with live history

In the main sweep, tick 4 precedes narrow movement. All 90,000 rolls had cached corners before ticks 6 and 8. Two additional disposable runs put a temporary solid panel at the same position as the deactivated gate for one step so the passage stayed narrow.

* Moving deactivation to tick 5 cleared the selected leaf's history in all 37,290 rolls that had cached it. None retained its vertices. Reactivation on tick 6 repopulated all 90,000 histories. Continuous ideal and stored minima were 550.090588 and 550.172875 mm.
* Adding the guard on tick 6 cleared all 90,000 populated histories. On tick 7 the gate becomes solid at its sampled pose, consistent with [gate activation](../crates/i82-sim/src/world.rs#L2038). With this discrete handoff, all 450,000 control steps matched and the minima were 550.082951 and 550.165944 mm. Treating the separate guard and reactivated leaf as one continuously moving object instead gave **549.994882 mm** ideal clearance at code 32, turns (8.50, 7.25), positive approach and slope +0.20. That alternative requires a motion sample linking two colliders. The solver has no such correspondence.

## Verification

The four-thread host suite passed **238 tests in 520.19 s** with zero failures and zero ignored. The two focused tests passed in 63.53 s. Clippy with warnings denied and rustfmt on all four changed Rust files passed.

Host x86-64 Rust 1.100.1, Docker `rust:1.97-slim-bookworm` (1.97.1), Node 26.13.0 wasm32 and headless Chromium 159.0.8154.6 wasm32 matched on all **12 byte comparisons** against the host. All four hashes also matched Wave 94. These are t09 and t11 recordings on one physical machine. The synthetic sweeps ran natively.

| Stream | Rows | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| TRACE | 109,998 | 39,572,812 | `ea343c34e04fab3513cfed54ef9db26b014a1b4ee03ff9707b75394ababb63b4` |
| PAIR | 109,998 | 17,669,976 | `2c534a72c3b121c7f5c3fa243b0c3752d8d900fcb7c273c8654d802109d5cf8c` |
| MISSION | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR + MISSION | 110,019 | 17,671,759 | `f197bbb31ca8fd9a9447b269ec0b4e53ce8f4a88c61073fccb1493edc88dc058` |

### Reproduction

```bash
export CARGO_TARGET_DIR=/tmp/i82-codex-target
mkdir -p "$CARGO_TARGET_DIR"
cargo test -p i82-sim -- --test-threads=4
cargo test -p i82-sim wave95_ -- --nocapture --test-threads=1
cargo clippy -p i82-sim --all-targets -- -D warnings
rustfmt --edition 2024 --check crates/i82-sim/src/{lib,pedestrian,mission/wave78,mission/wave82}.rs
export I82_TRACE_DRIVE=1 I82_TRACE_POST=1
filters=(wave72_t09 wave72_t11 wave73_t09 wave74_t09 --nocapture --test-threads=1)
cargo test -p i82-sim --lib -- "${filters[@]}" > "$CARGO_TARGET_DIR/host.log"
for stream in TRACE PAIR MISSION 'PAIR|MISSION'; do
  LC_ALL=C grep -oE "($stream) .*" "$CARGO_TARGET_DIR/host.log" | sha256sum
done
```

Use a disposable workspace containing only sim, formats, VFS and the lockfile, with default VFS HTTP features disabled. For Docker, set `WORK` to the copy and run from the original repository. The measured run used the cached Cargo registry and offline mode.

```bash
docker run --rm -v "$WORK:/work" -v "$PWD/.game-data/i82:/work/.game-data/i82:ro" \
  -w /work -e CARGO_TARGET_DIR -e I82_TRACE_DRIVE -e I82_TRACE_POST \
  rust:1.97-slim-bookworm cargo test -p i82-sim --lib -- "${filters[@]}" > "$CARGO_TARGET_DIR/docker.log"
```

For the [in-memory replay](PARITY_AUDIT_WAVE74.md#full-in-memory-replay), record successful native VFS reads in `load_test_session_mode`. Deduplicate and sort by normalized name. Write little-endian u32 name and payload lengths, UTF-8 name and payload for each entry. The 199 files yielded 7,783,183 bytes, SHA-256 `b6aa07e48f57b7a9b19b1afa69535bf2421ffe6d97f04bd46486f6d521d19631`.

In the temporary cdylib, load that bundle into `MemoryOverlayProvider`, force both flags on and export the four tests as unmangled C functions. Send only the three recorded formats to `emit(ptr,len)` declared with `#[link(wasm_import_module = "env")]`. The driver instantiates afresh in filter order, decodes each row from linear memory and appends LF. Embed the module as base64 in the local HTML wrapper and assign the decoded output to the body as text.

```bash
CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_LINKER=wasm-ld cargo rustc --release --lib \
  -p i82-sim --target wasm32-unknown-unknown -- --cfg test
cp "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/i82_sim.wasm" replay.wasm
node driver.js > node.log
chrome --headless --enable-features=WebAssemblyUnlimitedSyncCompilation \
  --dump-dom "file://$PWD/driver.html" > chromium.html
```

The temporary exports, harnesses and asset bundles were removed after comparison. The module was 8,857,649 bytes, SHA-256 `9799b94cfc8bdd69a889a06f9cf53a2658b85bc979acaac04b98a5202f92cbac`. The decoded Chromium body and Node output were identical across 57,244,571 bytes. Extract each stream as above and compare bytes in emission order, preserving PAIR and MISSION interleaving.

## Wave 96 priorities

1. Put a banked car directly beside each skew bunker and extend the worst 27.7:1 sequences past 640 compressions.
2. Supply explicit start poses for moving handoffs between different colliders. Test rotating leaves, changed triangle counts and activation cycles between samples.
3. Repeat the recordings on physical ARM64 and capture live mixer handles through wet carjack and wreck transitions.
