# Wave 97A simulation audit

The 27.7:1 rows cleared **3,686,400 compressions** without a roof breach or residual contact. A fast moving tip that passed within **545.854 mm** now stays at least **550.696 mm** away in the same test. The on-foot damage path now rounds each scaled hit to integer HP, and dismount leaves the chassis neutral.

## Banked and pitched ends

The [compression matrix](../crates/i82-sim/src/mission/wave82.rs#L125) uses three seeds, both major axes, three placements, 20 slacks and both starting orders. Each of the 720 sequences per configuration runs 2,560 compressions with all eight transverse offsets carried forward. Cars 2 and 9 sit next to the +0.003 and −0.005 rad bunkers. The pitched variant adds ±0.006 and ±0.004 rad respectively and retains 75% of the end banks so the initial grid witness fits.

All three seeds breached the roof in both original runs. Among their first failures the worst were **46.611 µm** on banked car 5 and **128.627 µm** on pitched car 7. On the first pitched sequence for each seed, the largest combined peak after 128 compressions fell from **995.446 to 210.269 mm**. Across the complete banked matrix at 1,280 compressions the [Wave 96](PARITY_AUDIT_WAVE96.md) peak fell from **1,216.280 to 945.957 mm**.

* [First contact](../crates/i82-sim/src/vehicle.rs#L2864) uses the moving car's horizontal forward direction. [Propagation](../crates/i82-sim/src/lib.rs#L338) normalizes that projection when pitch exceeds 1e−5. The pitch fix alone still let car 5 breach by 25.034 µm in the pitched run.
* [Supported projection](../crates/i82-sim/src/vehicle.rs#L2708) now takes the nearest feasible major coordinate when the normal is perpendicular to the shared heading within 1e−5 and the ratio is at least 22. Chasing a fraction of a minor spacing could otherwise steer the car sideways by another major spacing times the axis ratio. Applying this to every steep normal broke the older three-bank limit at 401.605 mm. Skew projections retain their earlier precision budget. The four impulse and eight projection passes are unchanged.

Each cell gives **peak / path in mm**, with maxima taken independently across cars and sequences. Peak tracks absolute cumulative motion after the initial shove. Path sums absolute per-compression increments. [Test instrumentation](../crates/i82-sim/src/vehicle.rs#L2929) sums requested pair translations in f64 before position storage. [The test](../crates/i82-sim/src/mission/wave82.rs#L742) projects them onto the transverse axis to measure steering. Solver grid error includes the supported coordinate search and rounding. Input error measures only the f64 offset reapplied to f32 positions. Steering plus grid error reconstructs signed solver displacement, and adding input rounding reconstructs total signed displacement within 1e−12 m.

| Ends | Input rounding | Steering | Solver grid error | Solver total | Combined |
| --- | ---: | ---: | ---: | ---: | ---: |
| Banked | 113.731 / 169.397 | 962.785 / 24,407.628 | 478.552 / 4,394.292 | 1,180.513 / 24,422.244 | 1,179.568 / 24,423.756 |
| Pitched | 91.201 / 202.451 | 950.719 / 24,256.617 | 802.636 / 4,424.916 | 844.125 / 24,108.109 | 844.208 / 24,109.123 |

Minimum roof clearance was **499.010 µm** in both matrices. Minimum independent f64 separating gaps were **0.055723 µm** banked and **0.057089 µm** pitched. All 243,302,400 pair probes and 33,177,600 adjacency checks cleared. Floor corners, fixed bodies and second solves also passed. Drift continues to grow, so the clearance evidence ends at 2,560 compressions.

## Moving gate

The [permanent tick-6 replay](../crates/i82-sim/src/mission/wave78.rs#L1842) starts at (2046.6986083984375, 11.980584144592285, 2048.873046875) with gap 1.104 m, code 32, turns (8.50, 7.25), positive approach and slope +0.20. A separate guard hands back to a three-triangle leaf. The 6–7 leg gave **550.082951 mm** ideal and **550.174399 mm** stored horizontal clearance, zero crossings and ten successful miss rechecks. The [earlier unswept result](PARITY_AUDIT_WAVE95.md) was 549.994882 mm.

[Explicit corner sweeps](../crates/i82-sim/src/pedestrian.rs#L794) previously inherited a filter for inferred receding corners. A three-tick roll at −0.04 rad through 1.14 m cut inside the right tip. The ideal lower bound rose from **545.853753 to 550.695518 mm**, the stored minimum from **546.323979 to 551.136597 mm**. The new path stops short during this stride. Supplied correspondences now cover both directions regardless of tip speed and interpolate in f64. Each substep retains the [full chord allowance](../crates/i82-sim/src/world.rs#L2021).

Two 2 m leaves turn ±0.04 rad per sample, giving a 400 µm departure bound, up from 0.0225 µm. The one-tick case uses the full angle in 12.5 ms. Three- and six-tick strides use two and three internal substeps. For each actual substep the oracle evaluates the ideal arc endpoints and subtracts the local bound from the minimum relative chord distance. It separately checks the stored linear motion and the quadratic signed area across the opening.

| Stride | Rolls | Ideal minimum (mm) | Stored minimum (mm) | Single crossings | Miss rechecks |
| --- | ---: | ---: | ---: | ---: | ---: |
| One tick | 2 | 554.086639 | 554.556012 | 2 | 90 |
| Three or six ticks | 12 | 550.695518 | 550.794141 | 4 | 1,876 |

Zero invalid crossings or stale misses. All 1.08 m cases stayed on the approach side. The wider openings admit different amounts of progress during one oblique stride. These tests supply explicit corner motion. Ordinary retail gates still switch solidity at the sampled threshold.

## DLL damage evidence

Static disassembly used the supplied i82sim.unpacked.dll, SHA-256 `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5`. All addresses are virtual.

**PEDO rounds to nearest, ties to even** under the usual x87 nearest rounding mode. At 0x100791fd–0x1007927a a nonzero team and amount, single-player mode and a nonzero low byte at EBP+0x1c enable the victim-relative factor. FMUL precedes a DWORD store to EBP+0x10. The PEDO test at 0x10079567 then loads that f32, adds the double 6,755,399,441,055,744 at 0x10274c88, stores a double and pushes the low dword. There is no ftol call. The vtable at 0x1022e9c8 identifies PEDO via +0x14 → 0x10091570. Slot +0x8c → 0x1002e820 subtracts an integer from decoded HP at +0xf8 and stores −1 on death. The caller tests HP ≤ 0, records an eligible attacker and calls +0x88. The port keeps its zero/death and respawn representation.

[Conversion tests](../crates/i82-sim/src/difficulty.rs#L60) include 50 × 0.33f, which becomes exactly 16.5f before rounding to 16. The projectile call at 0x1019f611–0x1019f639 pushes +0x1a8 directly with both flags set. [Direct hits](../crates/i82-sim/src/lib.rs#L3328) now use projectile damage without the quarter multiplier or 20–100 clamp. Remote HP conversion uses the raw packet with unit scale. Other sources retain their port-specific input estimates and round per hit. In particular a 35 HP/s fire patch at 80 Hz gives 0.4375 HP and rounds to zero at unit scale. Retail source rates and application cadence for these approximations remain open.

Boarding copies driver +0x194 to the chassis at 0x100be6fb–0x100be733. Dismount saves the outgoing team at +0x198 and clears +0x194 at 0x100be8f1–0x100be909. [Mission seating](../crates/i82-sim/src/mission.rs#L588) now clears the live team instead of restoring an earlier owner's team. The port tracks the displaced driver's identity separately and does not expose a second chassis team field. [Dismount](../crates/i82-sim/src/pedestrian.rs#L177) preserves USER HP across manual and scripted exits.

The [seven-step stream](../crates/i82-sim/src/mission/wave78.rs#L1993) uses Medium, USER team 1, an 8-point chassis probe each step and 9-point shots on foot. Two simultaneous SP hits each round 4.5 to 4.

| Step | Chassis team | Armor loss | USER HP |
| --- | ---: | ---: | ---: |
| SP on foot, two shots | 2 | 14 | 92 |
| SP board | 1 | 4 | 92 |
| MP aboard | 1 | 8 | 92 |
| MP dismount, one shot | 0 | 8 | 83 |
| SP on foot, one shot | 0 | 8 | 79 |
| SP reboard | 1 | 4 | 79 |
| SP dismount, one shot | 0 | 8 | 75 |

### Surface damage

The retail loader **does parse Damage**. In terr_sq.def (SHA-256 `852251ee8673a2cbfa5dd60f1a21b6294a3e4b6683d5e38e1a48f7c4e5e733d7`), 19 of 48 records are positive, including Flat_Rock 12 and Snow_Mountaintop 15. None names lava, acid or toxic water. The keyword at 0x1026f56c is token 10. Dispatch at 0x100b3ead uses table 0x100b43bd slot 6 → 0x100b40fe, parsing %f to +0x38 at 0x100b4131. The separate MSA token 0xa8 at 0x1026e0bc routes through 0x100ae674 → 0x100ae619 and stores an integer at +0x38.

The wheel passes +0x170 to the terrain query at 0x100cc4c6–0x100cc4e5. Its material reads include friction +0x28 at 0x100ccc95, resistance +0x2c at 0x100ccf2f and audio +0x3c at 0x100cba22. No +0x38 consumption was found in this wheel path. The 20 direct damage calls still match the [Wave 96 caller table](PARITY_AUDIT_WAVE96.md). The acid call at 0x1019ea6c is a projectile. The timed status call at 0x100790d7 uses a status record rate times a multiplier and dt. Neither establishes a terrain path. No separate surface handler or flag value was verified. The [port's wheel rule](../crates/i82-sim/src/vehicle.rs#L2054) remains raw at one quarter of the rate times dt per loaded wheel above 2 m/s. Static inspection cannot exclude an indirect handler.

## Verification and replay

The full 16-thread suite passed **249 tests, 0 failed, 0 ignored** in 271.03 s. Clippy passed with warnings denied and rustfmt passed on all 13 changed Rust files. Their local and remote SHA-256 manifests matched. The focused compression run including the Wave 94 and 96 controls passed in 161.16 s.

All **15 byte comparisons** against the builder passed. The original four hashes match Wave 96. Node and Chrome agreed on the entire 57,244,738-byte output, including the new driver row. The native builds used rustc 1.97.1 in i82-builder:latest and rust:1.97-slim-bookworm. Node 22.14.0 and headless Google Chrome 159.0.8154.107 ran the same wasm32 module in design-harvester:chrome. All four ran in Docker on the same x86-64 server. The large synthetic matrices ran natively.

| Stream | Rows | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| TRACE | 109,998 | 39,572,812 | `ea343c34e04fab3513cfed54ef9db26b014a1b4ee03ff9707b75394ababb63b4` |
| PAIR | 109,998 | 17,669,976 | `2c534a72c3b121c7f5c3fa243b0c3752d8d900fcb7c273c8654d802109d5cf8c` |
| MISSION | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR + MISSION | 110,019 | 17,671,759 | `f197bbb31ca8fd9a9447b269ec0b4e53ce8f4a88c61073fccb1493edc88dc058` |
| driver | 1 | 167 | `9449eb0aae4e007c719c4a967bf58ecf26f1fecb60921e533b3cedf94b1b5d74` |

### Reproduction

Run the disassembly and copy from the checkout. Use a fresh subdirectory of the dedicated remote work mount to avoid interfering with concurrent work.

```bash
dll=.game-data/re/i82sim.unpacked.dll
objdump -d -Mintel --no-show-raw-insn --start-address=0x10079110 --stop-address=0x10079613 "$dll"
objdump -d -Mintel --no-show-raw-insn --start-address=0x1002e820 --stop-address=0x1002e881 "$dll"
objdump -d -Mintel --no-show-raw-insn "$dll" | grep -B20 'call   0x10079110'
objdump -s --start-address=0x10274c88 --stop-address=0x10274c90 "$dll"
SERVER=dave@192.168.1.252
rsync -a Cargo.toml Cargo.lock crates "$SERVER:/tmp/i82-codex-work/w97a/"
ssh "$SERVER" 'docker run -i --rm -w /work/w97a \
  -v /tmp/i82-codex-work:/work -v /tmp/i82-codex-target:/tmp/i82-codex-target \
  -v /tmp/i82-build/.game-data:/work/.game-data:ro \
  -v /tmp/i82-cargo-cache:/usr/local/cargo/registry -v /tmp/i82-sccache:/root/.cache/sccache \
  -e CARGO_TARGET_DIR=/tmp/i82-codex-target -e RUSTC_WRAPPER=sccache \
  i82-builder:latest bash -e' <<'BUILD'
ln -s ../.game-data .game-data
rustup component add rustfmt
rustfmt --edition 2024 --check crates/i82-sim/src/{lib,difficulty,vehicle,world,pedestrian,mission,mission/wave{65,72,73,74,75,78,82}}.rs
cargo clippy -p i82-sim --all-targets -- -D warnings
cargo test -p i82-sim -- --test-threads=16
cargo test -p i82-sim --lib -- wave96_skew wave97_ --nocapture --test-threads=16 > measurements.log
export I82_TRACE_DRIVE=1 I82_TRACE_POST=1
cargo test -p i82-sim --lib -- wave72_t09 wave72_t11 wave73_t09 wave74_t09 wave97_driver \
  --nocapture --test-threads=1 > builder.log
for stream in TRACE PAIR MISSION 'PAIR|MISSION' driver; do
  LC_ALL=C grep -oE "($stream) .*" builder.log | sha256sum
done
BUILD
```

Use the same mounts for the [disposable replay workflow](PARITY_AUDIT_WAVE96.md#reproduction). Keep sim, formats, VFS and the lockfile in the secondary workspace, disable default features on sim's VFS dependency and put the builder's sccache on PATH in slim. Record successful VFS reads for the four mission tests in a disposable loader. The [sorted little-endian bundle](PARITY_AUDIT_WAVE95.md#reproduction) reproduced 200 files and 7,783,370 bytes, SHA-256 `a7f51b508c544553fdc47fd966901a06695a515cf4c97986b7aeb0f5c8fd32d2`.

For the measured native comparisons use the uninstrumented loader in each image. In the temporary cdylib use the memory loader, enable both trace flags and export the five tests in filter order. Build inside the builder with `cargo rustc --release --lib -p i82-sim --target wasm32-unknown-unknown -- --cfg test`. The export-only build emits unused-item warnings. Its 8,862,590-byte module had SHA-256 `cb6d01941364371f95e91b8e50b4ea58756cd08a014a3023bf1f023bd2102c2f`. Instantiate afresh per test, collect the four row prefixes through env.emit, append LF and compare in emission order, including the interleaved pair and mission stream. Run Node and Chrome offline in the Chrome image. The temporary workspaces, exports, drivers and asset bundle were removed after comparison.

## Wave 98 priorities

1. Continue the two 27.7:1 rows through 5,120 compressions. Track signed steering and grid error for the same worst car as its roof clearance falls.
2. Extend fast arcs across consecutive handoffs and reversals. Test the full rotating segment when its nearest point moves away from the tip.
3. Trace surface +0x38 beyond the wheel update and verify fire patch, mine and beam rates and cadence. Repeat the five streams on physical ARM64 when available.
