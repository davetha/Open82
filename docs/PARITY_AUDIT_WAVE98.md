# Wave 98A simulation audit

Both 27.7:1 rows cleared **5,120 compressions per sequence** with the existing four impulse and eight projection passes. The smallest roof margin was **495.195 µm**. Grid error continues to accumulate. A rotating wall that came within **537.146 mm** of the walker now clears **550.592 mm** in the same interior test. The damage audit removed speculative terrain wear and corrected fire, mine and laser hits.

## Compression trajectories

The [matrix](../crates/i82-sim/src/mission/wave82.rs#L534) retains the [Wave 97 geometry](PARITY_AUDIT_WAVE97.md#banked-and-pitched-ends). Each tilt covers three seeds, two major axes, three initial placements, 20 slacks from 0.25 to 5 mm and both starting orders. All 1,440 sequences carried eight transverse offsets through the full run. Across **7,372,800 compressions**, all 486,604,800 unordered pair probes and 66,355,200 independent adjacent f64 separating-axis checks cleared. Floor and roof corners, immovable ends and repeat solves passed.

Each cell gives the maximum cumulative absolute displacement from the settled position and the maximum path length in mm, taken independently across all cars and runs. Path sums absolute increments. The initial physical shove is excluded.

| Ends | Input peak / path | Steering | Grid error | Solver total | Combined | Min gap (µm) | Min roof (µm) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Banked | 227.543 / 333.030 | 1,130.841 / 48,816.248 | 883.532 / 8,782.011 | 1,509.889 / 48,847.138 | 1,520.279 / 48,849.442 | 0.054741 | 495.195 |
| Pitched | 187.488 / 405.089 | 1,121.619 / 48,514.343 | 1,219.706 / 8,833.761 | 1,178.829 / 48,140.543 | 1,166.585 / 48,138.507 | 0.056264 | 499.010 |

The [trajectory output](../crates/i82-sim/src/mission/wave82.rs#L812) identifies each car by its **initial** frame, slack and order. I selected the car with the largest running combined peak at 5,120 for each tilt and traced that same car back. Both were car 8 at 0.25 mm slack. Banked used seed 90, origin (2057.5938, 12, 2024), forward first. Pitched used seed 305419896, origin (2057.5938, 12, 2048.2705), reverse first.

Steering sums requested f64 pair translations projected onto the current transverse axis. Grid error is the difference between stored solver motion and that request. Input measures rounding when carrying the old offset into the next frame. Their signed sum reconstructs the net displacement within 1e−12 m. Peak and roof are running extrema for this car. All motion columns are in mm.

| Ends | Cycle | Steering | Grid | Input | Net | Peak | Min roof (µm) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Banked | 128 | −26.672 | −1.848 | −0.316 | −28.837 | 103.735 | 499.248 |
| | 640 | 456.990 | 44.657 | 0.139 | 501.787 | 536.870 | 499.248 |
| | 1,280 | 763.391 | 95.318 | 0.342 | 859.052 | 894.720 | 499.248 |
| | 2,560 | 772.254 | 215.921 | 5.575 | 993.749 | 1,136.322 | 499.248 |
| | 5,120 | 957.224 | 471.702 | 11.908 | 1,440.833 | 1,520.279 | 495.195 |
| Pitched | 128 | −25.768 | −21.027 | 1.192 | −45.603 | 76.208 | 499.248 |
| | 640 | −319.300 | −59.431 | 0.424 | −378.308 | 386.103 | 499.248 |
| | 1,280 | −58.183 | −101.351 | 3.605 | −155.929 | 445.975 | 499.248 |
| | 2,560 | −418.813 | −188.236 | 13.611 | −593.438 | 593.438 | 499.248 |
| | 5,120 | −283.236 | −269.984 | 13.514 | −539.707 | 1,166.585 | 499.248 |

The banked outlier keeps drifting in one direction after cycle 640. Pitched steering reverses repeatedly. Across all 720 car-8 runs per tilt, mean signed steering at 640 / 1,280 / 2,560 / 5,120 was +25 / +240 / +180 / +64 mm banked and +22 / +234 / +175 / +72 mm pitched. Final steering was positive for seed 90 and negative for both other seeds across every placement. Mean signed **grid error** grew from +38 to +361 mm banked and −18 to −167 mm pitched. These runs establish clearance through 5,120 only. They leave open a longer-term grid bias.

I tested allowing the common heading even when both longitudinal axes skew to the same side. Applying it throughout lowered combined peaks to 974.129 / 1,047.313 mm, but broke the older 600 and 1,250 mm controls at 666.841 and 1,328.624 mm. Restricting it to supported projections reached 994.771 / 847.531 mm and still broke those controls. The first four passes alone reached 1,176.205 / 1,099.352 mm and failed another ratio's input guard. The first pass alone worsened the banked peak to 1,602.965 mm. I kept the solver unchanged. The previous checkpoint limits still apply. At 5,120 the tests require input peak/path below 230/410 mm, solver and combined below 1,550/49,000 mm and roof clearance above 490 µm.

## Consecutive rotating walls

The [new regression](../crates/i82-sim/src/mission/wave78.rs#L2062) follows one walker through two six-tick rolls split at mid-stride reversals. The two 2 m leaves visit angles 0, ±0.04, 0, ∓0.04 and 0 rad. Each three-tick sample changes active colliders and triangle order. Both approach directions and angle signs give 12 runs, 48 legs and 96 actual substeps across the three cases.

Corner sweeps alone left **537.146043 / 537.147462 mm** ideal/stored clearance at the interior. Correcting each leaf in sequence still let the second push violate the first at a blocked 1.08 m opening, giving **544.660071 / 544.775390 mm**. [Wall correspondence](../crates/i82-sim/src/world.rs#L2030) now connects supplied horizontal endpoints sharing a triangle. [Pedestrian separation](../crates/i82-sim/src/pedestrian.rs#L969) checks active binding, prop and activation revision. It projects each relative endpoint onto an interpolated support normal in f64. Bounding the middle and final Bernstein coefficients of this quadratic constrains the entire edge from the stored start. The radius includes the full 400 µm chord allowance and a storage margin. Clipping each violated plane's tangent against previous constraints finds a common endpoint. Infeasible constraints or a push beyond one radius fall back to static resolution.

The independent oracle checks the full segment on both the ideal arc and the stored linear sweep. It subtracts (walker chord length + 0.041 m) / 4,096 from the minimum over 2,048 intervals per substep to cover motion between samples. The interior case keeps the nearest point in the middle 80% of the right leaf, checks its side and requires over 1 m of progress. A quadratic signed-area check guards against crossing and returning through the moving throat.

| Case | Ideal lower bound (mm) | Stored lower bound (mm) | Crossings | Miss rechecks |
| --- | ---: | ---: | ---: | ---: |
| Interior, 1.13 m | 550.592368 | 550.564924 | 0 | 0 |
| Open, 1.13 m | 560.265984 | 560.349068 | 4 | 2,520 |
| Blocked, 1.08 m | 550.333133 | 550.712127 | 0 | 884 |

**Zero invalid crossings and zero stale misses** in 3,404 rechecks. These fixtures explicitly supply motion. Ordinary mission gates retain sampled solidity. The fallback for a genuinely crushed opening has no general clearance guarantee.

## Retail damage paths

Addresses below refer to i82sim.unpacked.dll, SHA-256 `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5`. Rates below precede difficulty scaling unless specified. Per-step examples use the port's 80 Hz fixed step. The DLL establishes the time multiplier and dispatch path without establishing a fixed retail update frequency.

### Terrain and MSA

The disassembly contains 775 operands ending in `+0x38]`, including 73 calls. I followed the material pointer through the two ground-query entry points and checked the [20 direct calls to 0x10079110](PARITY_AUDIT_WAVE96.md). The 24 calls to 0x100de4c0 and 40 to 0x100e7d60 include the forwarding call at 0x100de4ed. The optional fifth argument at EBP+0x18 reaches virtual slot +0x24 at 0x100e7dc2. Three distinct paths request a material.

| Consumer | Material flow | Observed fields |
| --- | --- | --- |
| Wheel | 0x100cc4c6–0x100cc4e5 → wheel +0x170 | +0x28 friction at 0x100ccc95, +0x2c resistance at 0x100ccf2f, +0x3c audio at 0x100cba22 |
| PEDO | 0x10096d1c → EBP−0x14, checked at 0x10097258 | +0x28 friction at 0x10097261 |
| Chassis | 0x10060879 → 0x100608e9 in 0x100607f0. Caller 0x1006378b passes null. Caller 0x10062c74 saves EBP−0xc4 → EBP−0x70 at 0x10062cff | +0x40 at 0x1006357c |

* **terr_sq.def** uses a 0x44-byte record. The +0x38 float is initialized at 0x100b45f0 and parsed at 0x100b4131. Lookup routines 0x100b44c0 and 0x100b43f0 return pointers stored in an **outer** +0x38 field at 0x100a5568, 0x100a859c, 0x100e9c22 and 0x1013df48. The loads at 0x100a8358 and 0x100a8435 forward a material pointer.
* **MSA** uses a separate 0x3c-byte record array at table +0x20. Token 0xa8 at 0x1026e0bc leads to integer +0x38 storage at 0x100ae640 and 0x100aee58. I found a copy at 0x100ad7e7–0x100ad7ea and serialization at 0x100af1a8 in 0x100af189–0x100af1b9 via 0x100afe9a. The older indexed +0x58 access at 0x100add18 and 0x100adf30–0x100adf43 prints a Friction label at 0x1026f2e0.

No traced wheel, chassis, pedestrian or damage-dispatch path applied this field to HP. Static inspection cannot exclude an indirect alias. The port keeps terrain metadata and removes the speculative MSA ×4 conversion and loaded-wheel damage of 0.25 × Damage × dt above 2 m/s. A [loaded wheel at 12 m/s](../crates/i82-sim/src/vehicle.rs#L3282) on a material with Damage 15 now leaves armor unchanged.

### Fire patch

The shared trail probe at 0x101a7370 tests strict 3D squared distance below 2.25 at 0x101a889c–0x101a88bd. Contact branches by actor type.

* **VHCL** checks Flame Shield at +0x378 mask 1 in 0x10061880. The call at 0x100618e7 reaches 0x10079620. At 0x10079691–0x100796cb it creates a type-4 status for 7 s at 900/s or refreshes only duration +8. The [refresh](../crates/i82-sim/src/weapons.rs#L1826) now preserves the initial multiplier even when an overlapping patch has another owner. The previous maximum could raise a self-burn from 2.25 to 11.25 per step.
* The positive timer check at 0x10078e91 gates rate +0x14 × multiplier × dt at 0x10078f66–0x10079096, damage at 0x100790d7 and subtraction at 0x100790dc. Self with ACTR+0x2dc → +0x138 set gives 0.2 at 0x10078fdc, two distinct flagged actors give 0.4 at 0x1007908f, otherwise 1. These yield 2.25, 4.5 and 11.25 per update. AI self now takes the full rate. In the port, 560 f32 subtractions leave about 0.000035 s, so an uninterrupted status gets one more update. The port approximates the retail flag with `is_player`.
* **PEDO** checks HP at 0x100955b8 and dispatches the death slot +0x88 at 0x100955db–0x100955fa. Vtable 0x1022e9c8 leads through 0x1009a7f0 to 0x1009a850, with a guarded −1 store at 0x1009a8c6–0x1009a8d8. A live [patch contact](../crates/i82-sim/src/lib.rs#L3429) now kills directly. The old 35/80 = 0.4375 rounded to zero every tick. Cosmetic patches remain harmless and local invincibility and respawn handling remain in effect.

### Proximity mine

The dropper selection at 0x101c04c3 and 0x101c053f routes gdmine.wdf through 0x101c05e3 and 0x101c1d90 to 0x101b66a0, which loads mdmine.six at 0x101b6721. The deployed mine has damage +0x170 at 0x101b6ab2, lifetime +0x16c of 10 s at 0x101b6abe and a 3 m sensor at 0x101b6ae9 → 0x101b7430 → +0x168 at 0x101b745f.

The callback at 0x101b7590–0x101b75f9 rejects the laying actor at +0x164 and accepts VHCL only. A pedestrian cannot trigger it. The alternate fuse at 0x101b70eb–0x101b7116 fires when remaining time becomes **strictly negative**. The guard at 0x101b71a0 allows one blast via 0x101b71dc → 0x10083a40. The zero special flag at 0x10083a83 selects ordinary splash. The owner remains eligible for splash. Position +0x40 at 0x10079c02 and the calculation at 0x10079dc1–0x10079dd3 give 7,500 × (1 − d²/r²) inside r = 0.0025 × 7,500 = 18.75 m. Two flagged actors get ×0.4 at 0x10079e39 before 0x10079e77. PEDO identifies as ACTR at 0x10091586.

[Mine resolution](../crates/i82-sim/src/weapons.rs#L1691) now uses the same quadratic curve for both actor types. This removes the old linear curve, its 30% minimum and the fixed pedestrian hits of 75 and 65. Tests cover a 7,500 center hit, a single 5,625 half-radius pedestrian hit, the zero-time boundary and owner exclusion. The sensor still uses the vehicle collision radius as a hull proxy. Exact sensor geometry and the existing bounce sound cue remain open.

### Cutting Laser

glaser.wdf supplies 4,800/s via +0xfc at 0x101a5141–0x101a5170 and +0x1c4 at 0x101b3656. Update 0x101b36d0 traces a ray at 0x101b38ce, checks hit +0x174, VHCL Reflect-o mask 0x40 at +0x378 and exclusion +0x16c. At 0x101b39bb–0x101b39e8 it dispatches rate × dt to the actor. PEDO rounds each scaled hit at 0x10079567.

[Damage now follows the current clipped ray](../crates/i82-sim/src/weapons.rs#L1593), once per firing step. At 80 Hz this gives 60 per hit for either actor at unit scale. The old vehicle path batched 480 per 100 ms. The old pedestrian paths included a short projectile sweep and 45 per tick from the lingering 0.14 s visual. [Eight active samples and twelve idle samples](../crates/i82-sim/src/mission/wave78.rs#L2220) now give 480 then zero additional damage. Remote direct hits carry the per-step amount. The fixed-step implementation represents five seconds with 400 samples instead of 50 and retains the 2.5 s full recharge. This changes ammo units and WeaponFired event frequency. Client, audio and network consumers were outside this audit.

## Verification and replay

All Rust commands ran inside Docker on dave@192.168.1.252. The eight edited Rust files matched the local checkout by SHA-256. The full suite passed **254 tests, 0 failed, 0 ignored** in 316.92 s. Rustfmt passed and Clippy completed with warnings denied. The focused compression run passed both tests in 333.32 s.

Both native x86_64 images (i82-builder:latest and rust:1.97-slim-bookworm) used rustc 1.97.1. Node 22.14.0 and headless Chrome 159.0.8154.107 ran the same wasm32 module offline in design-harvester:chrome. All **15 byte comparisons** against the native builder passed. The raw Node and Chrome outputs also matched across 57,244,738 bytes. These five established streams match Wave 97. The new adversarial cases run in the native suite.

| Stream | Rows | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| TRACE | 109,998 | 39,572,812 | `ea343c34e04fab3513cfed54ef9db26b014a1b4ee03ff9707b75394ababb63b4` |
| PAIR | 109,998 | 17,669,976 | `2c534a72c3b121c7f5c3fa243b0c3752d8d900fcb7c273c8654d802109d5cf8c` |
| MISSION | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR\|MISSION | 110,019 | 17,671,759 | `f197bbb31ca8fd9a9447b269ec0b4e53ce8f4a88c61073fccb1493edc88dc058` |
| driver | 1 | 167 | `9449eb0aae4e007c719c4a967bf58ecf26f1fecb60921e533b3cedf94b1b5d74` |

## Reproduction

Run disassembly locally and send a fresh source snapshot to the dedicated server directory. Keep the read-only data mount outside that directory.

```bash
dll=.game-data/re/i82sim.unpacked.dll
sha256sum "$dll"
objdump -d -Mintel --no-show-raw-insn "$dll" | grep -F '+0x38]'
objdump -d -Mintel --no-show-raw-insn "$dll" | grep -B20 -E 'call   0x100(de4c0|e7d60|79110)'
for span in 10078e91-100790f0 10079620-10079700 100955b8-10095610 \
            101b6ab2-101b6b00 101b70eb-101b71f0 101b7590-101b7600 \
            10079dc1-10079e80 101b36d0-101b39f0; do
  objdump -d -Mintel --no-show-raw-insn --start-address=0x${span%-*} \
    --stop-address=0x${span#*-} "$dll"
done
server=dave@192.168.1.252
rsync -a Cargo.toml Cargo.lock crates "$server:/tmp/i82-codex-work/w98a/"
ssh "$server" 'docker run -i --rm -w /work/w98a \
  -v /tmp/i82-codex-work:/work -v /tmp/i82-codex-target:/tmp/i82-codex-target \
  -v /tmp/i82-build/.game-data:/work/.game-data:ro \
  -v /tmp/i82-cargo-cache:/usr/local/cargo/registry -v /tmp/i82-sccache:/root/.cache/sccache \
  -e CARGO_TARGET_DIR=/tmp/i82-codex-target -e RUSTC_WRAPPER=sccache \
  i82-builder:latest bash -e' <<'BUILD'
ln -s ../.game-data .game-data
rustup component add rustfmt
rustfmt --edition 2024 --check crates/i82-sim/src/{lib,mission,vehicle,weapons,pedestrian,world,mission/wave{78,82}}.rs
cargo clippy -p i82-sim --all-targets -- -D warnings
cargo test -p i82-sim -- --test-threads=16
cargo test -p i82-sim --lib -- wave98_ --nocapture --test-threads=1
cargo test -p i82-sim --lib -- wave96_skew wave97_pitched --nocapture --test-threads=16 > trajectories.log
for tilt in BankedEnds PitchedEnds; do
  awk -v t="$tilt" '$1=="trajectory" && $7==t && $15==5120' trajectories.log | sort -k20,20nr | head -1
done
export I82_TRACE_DRIVE=1 I82_TRACE_POST=1
cargo test -p i82-sim --lib -- wave72_t09 wave72_t11 wave73_t09 wave74_t09 wave97_driver \
  --nocapture --test-threads=1 > builder.log
for stream in TRACE PAIR MISSION 'PAIR|MISSION' driver; do
  LC_ALL=C grep -oE "($stream) .*" builder.log | sha256sum
done
BUILD
```

For the other runtimes use the same Docker mounts and [disposable replay procedure](PARITY_AUDIT_WAVE97.md#reproduction) under w98a. Copy only sim, formats, VFS and the workspace manifest and lockfile into the secondary workspace. Disable default features on sim's VFS dependency and add the builder's sccache to PATH for slim. Run the same five native filters with the original loader in both images.

For capture only, wrap successful VFS reads in load_test_session_mode, lowercase names and normalize slashes. Sort by path and write little-endian u32 name length and payload length, then name and payload. The bundle contained 200 files, 7,783,370 bytes, SHA-256 `a7f51b508c544553fdc47fd966901a06695a515cf4c97986b7aeb0f5c8fd32d2`.

In a disposable cdylib copy populate MemoryOverlayProvider from this bundle, enable both trace flags and expose the five matching test functions in filter order. Send formatted rows to env.emit(pointer, length). Inside the builder run `cargo rustc --release --lib -p i82-sim --target wasm32-unknown-unknown -- --cfg test`. This export-only build emits unused-item warnings. The module measured 8,869,064 bytes, SHA-256 `2c0bfd64365565e5ff97f979f22840da813f5233065968c461d8b854037cd064`.

Use the Chrome image with `--network=none`. Instantiate afresh per test, decode UTF-8 and append LF per row. Use asynchronous WebAssembly compilation for the inline base64 module in Chrome. Write the result to the document body and unescape it after the DOM dump.

```bash
google-chrome --headless --disable-gpu --disable-dev-shm-usage --no-sandbox \
  --no-first-run --disable-background-networking --user-data-dir=/tmp/isolated \
  --virtual-time-budget=120000 --dump-dom file:///work/w98a/run.html > chrome.html
cmp node.log chrome.log
for stream in TRACE PAIR MISSION 'PAIR|MISSION' driver; do
  for target in slim node chrome; do
    cmp <(LC_ALL=C grep -oE "($stream) .*" builder.log) \
        <(LC_ALL=C grep -oE "($stream) .*" "$target.log")
  done
done
```

Preserve emission order for the interleaved stream. After comparison I removed the dedicated w98a directory, including the temporary workspaces, drivers and asset bundle. I verified that the shared target’s generated WASM files and fingerprint belonged to this run before removing them.

## Wave 99 priorities

1. Carry the two worst trajectories to 10,240 and add mirrored frame sequences. Separate the grid contribution by axis and sign, retaining the older ratio controls.
2. Exercise a fully moving opening with a third static obstacle and deliberately infeasible constraints. Measure clearance at handoff when the old and new meshes split an edge differently.
3. Verify the mine sensor hull and ACTR flag mapping with retail traces. Check the new laser ammo units and event rate across multiplayer, audio and HUD consumers. Add damage cases to the cross-runtime streams and repeat on physical ARM64 when available.
