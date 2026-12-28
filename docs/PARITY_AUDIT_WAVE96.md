# Wave 96A simulation audit

The banked row cleared **4,608,000 compressions** with the original pass limits. Explicit gate motion fixed the [Wave 95](PARITY_AUDIT_WAVE95.md) handoff and passed **180,000 rolls**. Single-player damage now follows the victim's team and the retail caller flag. The four t09/t11 hashes stayed unchanged.

## Banked cars beside skew bunkers

The [stress matrix](../crates/i82-sim/src/mission/wave82.rs#L125) keeps the four interior banks and the +0.003 and −0.005 rad fixed headings. Cars 2 and 9 touch the bunker ends. Their rolls use offsets 1 and 7 in the eight-frame sequence, scaled by 0.625 to fit the low roof at the grid witness. Each ratio covers three seeds, two major axes, three placements, 20 slacks and two starting orders. Every run carries all eight transverse offsets through 1,280 alternating compressions. The four-bank control repeats the original 27.7:1 cases.

**Before** the fix, all 12 banked-end seed/ratio workers hit the roof check. Among their first failures, car 7 penetrated by up to **0.232577 mm**. The first 128 compressions reached **1,020.073 mm** combined drift at 30.1:1 and **997.977 mm** at 27.7:1. Both maxima used seed 0xdeadbeef. **After** the fix, the corresponding 128-step maxima across the complete matrix were **232.921 mm** and **243.578 mm**. Minimum roof clearance through 1,280 compressions was **333.786 µm** with banked ends and **499.010 µm** in the control.

Roll changes the side normal while preserving the longitudinal axis. The old rule propagated the bunker's skew through a rolled neighbor. Even a pure roll composed with yaw can leave a small nonzero forward Y. [First contact](../crates/i82-sim/src/vehicle.rs#L2863) and [heading propagation](../crates/i82-sim/src/lib.rs#L338) now use the moving car's direction within the existing pitch tolerance of 1e−5. Changing propagation alone still let car 5 breach by 0.063419 mm. SAT impulses, grid search and the four impulse plus eight projection passes remain unchanged.

Peak is maximum absolute accumulated displacement after the initial shove. Path sums absolute increments. Each column reports independent extrema, in mm except for the gap.

| Ends and ratio | Input peak / path | Solver peak / path | Combined peak / path | Minimum SAT gap (µm) |
| --- | ---: | ---: | ---: | ---: |
| Upright 27.7 | 67.639 / 98.013 | 1,044.748 / 11,940.388 | 1,062.135 / 11,940.082 | 0.032545 |
| Banked 25.3 | 61.691 / 83.588 | 884.639 / 12,322.123 | 884.907 / 12,320.282 | 0.065449 |
| Banked 27.7 | 57.481 / 84.299 | 1,204.471 / 12,253.201 | 1,216.280 / 12,253.384 | 0.056215 |
| Banked 29.4 | 41.168 / 85.807 | 903.986 / 12,289.306 | 906.538 / 12,291.116 | 0.025833 |
| Banked 30.1 | 67.996 / 99.502 | 891.651 / 12,233.920 | 885.366 / 12,232.014 | 0.011281 |

All 304,128,000 post-solve pair probes and 41,472,000 independent f64 adjacency checks cleared. Fixed poses and velocities, floor corners, reconstruction and repeat solves passed. **Drift still accumulates.** At 27.7:1 the combined peak rose from 570.853 to 1,062.135 mm in the control and from 726.017 to 1,216.280 mm with banked ends between 640 and 1,280. The result establishes clearance for this interval only.

## Moving guard, replacement and rotation

[SimWorld::set_wall_sweep](../crates/i82-sim/src/world.rs#L2025) takes the destination mesh, current vertex slots paired with previous world points, and a bound on departure from the chord. Call it after updating solidity. The next gate step clears the samples. [Narrow pedestrian sweeps](../crates/i82-sim/src/pedestrian.rs#L727) use these correspondences in place of inferred history for that collider, subdivide them with the stride and include the angular allowance in the clearance test. Use `MeshCollider::set_active` for transitions so an off/on cycle invalidates old history even between samples. Direct writes to the public flag cannot record such a cycle.

The [two tests](../crates/i82-sim/src/mission/wave78.rs#L1517) use all six ordered unequal turn pairs, three placements, 625 phase codes, both approach directions, two slopes and both gaps. On tick 6 a separate solid guard takes over one leaf. On 7 the original collider returns with three triangles instead of two. Tick 8 cycles solidity between samples and reverses triangle order. The control retains both original meshes, two triangles and ordinary sampled history.

* Replaying the exact Wave 95 tick-6 pose (2046.6986083984375, 11.980584144592285, 2048.873046875), gap 1.104 m, code 32, turns (8.50, 7.25), positive approach and slope +0.20 gave **549.994882 → 550.082951 mm** ideal clearance on leg 6–7. A separate probe starting from the full approach at code 6, turns (8.50, 9.75), gave **549.966590 → 550.487744 mm** on leg 7–8. The before probes disabled explicit sweeps in a disposable copy.
* Both leaves pivot about translating outer hinges in the rotating run. Each 2 m tip turns 0.0003 rad per tick with independent reversals. The f64 test subtracts the interpolation error bound `radius × angle² / 8` (at most 0.0225 µm) from the minimum relative-chord distance. The signed-area crossing check uses the stored linear legs.

| Motion | Ideal minimum (mm) | Stored minimum (mm) | Blocked / single crossing | Rechecked misses | Exact position and velocity controls |
| --- | ---: | ---: | ---: | ---: | ---: |
| Translating | 550.090588 | 550.172875 | 45,000 / 45,000 | 25,438,267 | 1,800,000 |
| Pivoting | 550.073291 | 550.172856 | 45,000 / 45,000 | 25,142,448 | 1,800,000 |

Zero invalid crossings, stored overlaps or stale misses. Each 1.098 m opening blocked the roll and each 1.104 m opening admitted exactly one crossing. These tests exercise supplied motion samples. The ordinary retail gate update still switches solidity at its sampled threshold.

## Retail difficulty scaling

Static evidence comes from the supplied `i82sim.unpacked.dll` (SHA-256 `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5`) and `DLevel.cfg` (`455c250da8f86c0570be26192fcca4738438293bcb9c65b46110d350ecdd5a59`). Addresses are virtual addresses.

The keyword records at `0x1026daa4..0x1026dadf` assign 0x40–42 to the three sections and 0x43/44 to User_Define/AI_Define. The loader at `0x10074c57..0x10074dda` writes the pairs below. The getter at `0x100744a0..0x1007455c` switches on settings +0x138. An out-of-range integer selects +0x144 unconditionally. The simulation uses the three valid AiSkill values.

| Level | Different nonzero victim team, User_Define | Same nonzero victim team, AI_Define |
| --- | ---: | ---: |
| Easy 0 | +0x13c ×3 | +0x140 ×0.33 |
| Medium 1 | +0x144 ×1.75 | +0x148 ×0.5 |
| Hard 2 | +0x14c ×1 | +0x150 ×1 |

**The discriminator is the victim's team relative to USER.** The Team keyword at `0x1026fb74` has token 0x53. The dispatch at `0x100da00d..0x100da031` maps index 0x12 to case 9, `0x100daa70`, which reads %d into ebp−0x4c. `0x100daccb` stores it at object +0x194. Boarding copies driver +0x194 into the vehicle at `0x100be6fb..0x100be733`. Dismount saves the old value at +0x198 and zeros +0x194 at `0x100be8f1..0x100be909`. `0x100d8612..0x100d865c` sets 0x102edd0c to the controlled actor, following vehicle +0x338 to the driver when aboard.

The six stack arguments of `0x10079110..0x10079610` (ret 0x18) are as follows.

| EBP offset | Role and evidence |
| --- | --- |
| +0x08 | Victim. ACTR test at 0x10079146, VHCL armor/internal at 0x10079311 onward, STRU and PEDO branches at 0x100794ed and 0x10079567. |
| +0x0c | Optional attacker. Used for hit history, hostile-hit accounting and fatal attribution at 0x100795d6..0x100795ee. |
| +0x10 | f32 damage. The scaled local copy feeds armor at 0x10079358 and overflow at 0x10079376. |
| +0x14 | Direct shot versus other attack. 0x100269b5 selects timestamps and source slots +0/+0x14 or +4/+0x10, both updating +8/+0x18. 0x100792d6 also gates the hostile-hit counter. |
| +0x18 | Pointer to three impact-vector floats. Copied into a destroyed structure at +0x260, +0x264 and +0x268. |
| +0x1c | Low byte enables difficulty scaling. Separate from the shot bit. |

After the victim exclusions at `0x1007918a..0x100791c5`, scaling requires ACTR, nonzero victim team, nonzero damage, a clear multiplayer byte at settings +0x198 and a nonzero final flag. `0x10079240..0x10079272` passes 1 for unequal teams and 0 for equal teams. The x87 multiply and f32 store follow at 0x10079277 and 0x1007927a. Attacker team enters a separate comparison at 0x10079299. A null attacker can still produce scaled landing damage.

| Direct calls to 0x10079110 | Source | +0x14 | +0x1c |
| --- | --- | ---: | ---: |
| 0x10063288 | Ground impact and inverted landing | 0 | 1 |
| 0x100790d7 | Timed burn/status | 0 | 1 |
| 0x10079e77 | Radial blast after falloff | 0 | 1 |
| 0x10185ba1, 0x10185c84 | Flame jet contact | 1 | 1 |
| 0x1019ea6c, 0x1019f017, 0x1019f639, 0x1019fe14, 0x101a0678, 0x101a6d66 | Projectile hits, including cannon and handgun | 1 | 1 |
| 0x101a13ea | Contact cutters, rate × dt | 0 | 1 |
| 0x101b04b2, 0x101b788e, 0x101c39c2, 0x101c4132 | Owner-attributed projectile impacts, including mortar | 1 | 1 |
| 0x101b39e8 | Continuous beam | 1 | 1 |
| 0x101d142d, 0x101d1509, 0x101d1b43 | Collision response, including the null-source branch | 0 | 0 |

All 20 direct calls supply literal flags. A drop over 30 m takes the separate virtual destruction call at 0x10063129. The suspension roll uses the original landing amount after return. No separate per-wheel surface-DPS caller was found, so that port-specific damage stays raw.

[DamageLevels](../crates/i82-sim/src/difficulty.rs) loads the VFS override once, falling back per field to the retail values. [Session integration](../crates/i82-sim/src/lib.rs#L3044) refreshes the factors after boarding and on every step, including multiplayer transitions. Weapon, blast, fire, cutter and nonfatal landing damage use them. Collision energy, blast impulse, raw hit events, network packets and forced destruction retain their original units. The existing on-foot damage approximations apply the factor after their per-source calculation. The underlying on-foot formulas remain unverified.

Medium changed five existing fixtures. The t14 cannon test now checks 3,125 points remaining after a 12,500 hit against 25,000 at ×1.75. The shared [t17 attribution setup](../crates/i82-sim/src/mission/wave75.rs#L436) selects Hard for all eight callers to preserve the lethal thresholds in the four affected scenarios. The new tests cover all three settings, team zero, a VFS override, raw damage and an SP → MP → SP burn sequence.

## Verification and replay

The full four-thread suite passed **244 tests, 0 failed, 0 ignored** in 350.81 s. Clippy with warnings denied and rustfmt on all ten edited Rust files passed. The local and remote copies of those files had matching SHA-256 manifests.

The final suite, Clippy, Rust builds and replays ran inside Docker on the 48-core server. The native x86-64 reference used `i82-builder:latest`. A second run used `rust:1.97-slim-bookworm` with VFS HTTP disabled. Both used rustc 1.97.1. Node 22.14.0 and headless Google Chrome 159.0.8154.107 ran the same wasm32 module in `design-harvester:chrome`. The Docker-only instruction superseded the bare-host run. These are four execution environments on one physical machine with two native builds using the same compiler.

All **12 byte comparisons** to the reference passed, including PAIR and MISSION interleaving. The wasm outputs were identical across 57,244,571 bytes. These streams record motion and mission events. Their stability does not establish unchanged HP in every mission.

| Stream | Rows | Bytes | SHA-256, unchanged from Wave 95 |
| --- | ---: | ---: | --- |
| TRACE | 109,998 | 39,572,812 | `ea343c34e04fab3513cfed54ef9db26b014a1b4ee03ff9707b75394ababb63b4` |
| PAIR | 109,998 | 17,669,976 | `2c534a72c3b121c7f5c3fa243b0c3752d8d900fcb7c273c8654d802109d5cf8c` |
| MISSION | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR + MISSION | 110,019 | 17,671,759 | `f197bbb31ca8fd9a9447b269ec0b4e53ce8f4a88c61073fccb1493edc88dc058` |

### Reproduction

From the checkout, set `SERVER` to the SSH destination. Use a dedicated copy and keep the installed game files read-only.

```bash
objdump -d -Mintel --no-show-raw-insn .game-data/re/i82sim.unpacked.dll |
  grep -B20 'call   0x10079110'
objdump -d -Mintel --start-address=0x10079110 --stop-address=0x10079613 .game-data/re/i82sim.unpacked.dll
rustfmt --edition 2024 --check crates/i82-sim/src/{lib,difficulty,mission,vehicle,weapons,world,pedestrian,mission/wave75,mission/wave78,mission/wave82}.rs
ssh "$SERVER" 'mkdir -p /tmp/i82-codex-work /tmp/i82-codex-target'
rsync -a Cargo.toml Cargo.lock crates "$SERVER:/tmp/i82-codex-work/"
ssh "$SERVER" 'docker run -i --rm -w /work \
  -v /tmp/i82-codex-work:/work -v /tmp/i82-codex-target:/tmp/i82-codex-target \
  -v /tmp/i82-build/.game-data:/work/.game-data:ro \
  -v /tmp/i82-cargo-cache:/usr/local/cargo/registry -v /tmp/i82-sccache:/root/.cache/sccache \
  -e CARGO_TARGET_DIR=/tmp/i82-codex-target -e RUSTC_WRAPPER=sccache \
  i82-builder:latest bash -e' <<'BUILD'
cargo test -p i82-sim -- --test-threads=4
cargo clippy -p i82-sim --all-targets -- -D warnings
cargo test -p i82-sim wave96_ -- --nocapture --test-threads=4
export I82_TRACE_DRIVE=1 I82_TRACE_POST=1
cargo test -p i82-sim --lib -- wave72_t09 wave72_t11 wave73_t09 wave74_t09 \
  --nocapture --test-threads=1 > "$CARGO_TARGET_DIR/native.log"
for stream in TRACE PAIR MISSION 'PAIR|MISSION'; do
  LC_ALL=C grep -oE "($stream) .*" "$CARGO_TARGET_DIR/native.log" | sha256sum
done
BUILD
```

For the slim run, copy the builder's sccache executable into the dedicated target and mount it at `/usr/local/bin/sccache:ro`. Use a disposable sim/formats/VFS workspace with the lockfile and the same trace command. Follow the [Wave 95 replay procedure](PARITY_AUDIT_WAVE95.md#reproduction) to record successful reads in the test loader and export just the four recordings in the disposable cdylib. Including `dlevel.cfg` gave 200 files and 7,783,370 bytes (SHA-256 `a7f51b508c544553fdc47fd966901a06695a515cf4c97986b7aeb0f5c8fd32d2`).

Inside the builder use `cargo rustc --release --lib -p i82-sim --target wasm32-unknown-unknown -- --cfg test` with the toolchain's default linker. The installed LLVM 14 wasm-ld failed on `__heap_end`. The temporary module was 8,851,421 bytes (SHA-256 `e190b67805d16ec7756e2fb398b636713c31a5340fd2c3914764d90e52735309`). The test-only export build emits unused-item warnings. Run the Node and headless Chrome drivers offline, decode the HTML body and compare complete rows including LF in emission order. Temporary workspaces, exports and recorded assets were removed.

## Wave 97 priorities

1. Extend the 27.7:1 banked ends through 2,560 compressions. Separate accumulated rounding from steering and test pitched end cars.
2. Exercise faster pivot arcs and multiple substeps per stride. Add a replay of the original tick-6 pose to the permanent gate tests.
3. Record damage, team and HP streams through boarding and dismount. Verify on-foot integer conversion and check whether the port's per-wheel surface damage has a retail equivalent. Repeat on physical ARM64 when available.
