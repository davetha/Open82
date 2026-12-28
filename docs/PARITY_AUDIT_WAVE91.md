# Wave 91A simulation audit

The two-roll fixture cleared **737,280 compressions** within the existing four impulse and eight projection passes. All **360,000 moving-gate rolls** respected the 550 mm radius. Four replay streams agreed across four runtimes. The drivetrain and submerged-wheel corrections changed the vehicle recordings and left the mission stream unchanged.

## Two rolled neighbors

[wave91_rolled_neighbors](../crates/i82-sim/src/mission/wave82.rs#L88) rolls row indices 4 and 5 simultaneously, offsetting their eight-angle sequences by three frames. The end anchor moves by the sum of both projected width changes. The 2,048 m pivot, three placements, two major axes, two starting orders, 20 feasible slacks and seeds 90, 0x12345678 and 0xdeadbeef give 2,880 trials of 256 alternating compressions.

At 2:1, seed 90, the original solver missed **38.716 µm** of overlap even when checked on the tilted side faces. Correcting center precision alone left cars 5 and 6 in contact by **165.702 µm** after the eighth compression in the reverse-first trial. A later roof drop can invalidate separation along a tilted face. [Vehicle contact](../crates/i82-sim/src/vehicle.rs#L2790) now subtracts origins before rounding for two rolled cars with parallel forward axes. It evaluates supported and near-zero overlaps in f64. For supported side contacts it projects to the horizontal silhouette so subsequent height changes preserve separation.

| Axis ratio | Frame peak / path (mm) | Solver peak / path (mm) | Combined peak / path (mm) | Min horizontal gap (µm) |
| ---: | ---: | ---: | ---: | ---: |
| 2:1 | 11.311 / 27.839 | 27.302 / 89.753 | 30.626 / 90.300 | 2.73228 |
| 4:1 | 8.824 / 30.201 | 34.489 / 99.478 | 36.238 / 101.728 | 1.62912 |
| 20:1 | 11.036 / 19.093 | 51.390 / 299.065 | 53.778 / 298.467 | 0.11796 |
| 50:1 | 12.236 / 23.652 | 87.901 / 703.209 | 87.087 / 701.349 | 0.03965 |

Independent maxima exclude the initial shove. Frame change measures stored input minus prior output. Solver motion measures output minus stored input. Signed sums reconstructed net displacement within 1e−12 m. All 6,635,520 horizontal gaps and 48,660,480 pair probes cleared. Anchor, grid witness, deck, roof and exact repeat checks passed.

## Moving gate tips

[wave91_moving_dodge_roll](../crates/i82-sim/src/mission/wave78.rs#L432) starts at 8.6 m/s with the leaves inactive. The gate system activates them on ticks 3 and 4 in either order. The fixture extends each end of the approached mesh by 2 mm per tick for six ticks, including movement with unchanged gate revision. It rotates all 625 endpoint pairs across 25 approach phases, three placements, both leaves, ends and directions, slopes ±0.20 and six widths. Each run covers all 29 rolling ticks and the release tick at 80 Hz.

* **1.099–1.100 m** had zero crossings in 120,000 rolls. **1.101–1.104 m** had 240,000 of 240,000 cross once between the stored faces and finish over 0.70 m beyond the gate.
* Across 10.8 million strides, continuous f64 closest approach was **550.053 mm** to the moving ideal tip, **550.111 mm** to the moving stored tip and **550.142 mm** to the fixed jamb. The tip check projects the stride relative to the moving endpoint. No endpoint retained contact.
* [Test-only rechecks](../crates/i82-sim/src/pedestrian.rs#L723) repeated 144,027,773 reused sample queries against the current mesh with zero stale misses. The instrumented sweep took 22.40 s. Reuse stays local to one immutable chord. No production cache change was needed.
* A separate temporary build disabled the counters and toggled the fast path at runtime. All 450 summaries matched after removing the counter column. The sweep took 26.97 s with reuse and 35.50 s without. Concurrent host activity varied between runs.

## Ignition, rollback and tire audio

Static disassembly of the supplied DLL (SHA-256 `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5`) identified the ignition byte as **vehicle +0x41c**. The toggle at 0x1005fd65 adds 0x3b4 and 0x1007d89e/0x1007d8c0 set and clear engine +0x68. No +0x2198 operand appeared in this image's disassembly.

* [RPM interpolation](../crates/i82-sim/src/vehicle.rs#L1608) follows 0x1007cf49–0x1007cfb8. The double at 0x1022dd70 is 0.005. Below that absolute error the target is stored directly. Otherwise the weight is 4 × dt, with direct assignment outside [0, 0.95]. Ignition off targets zero immediately but RPM decays. Free rev uses the aggregate skid or all-air flags (0x1007cbbc). Two low-speed latches alone no longer select it.
* The rear reference at 0x1007d490 is zero with ignition off, in neutral or at/below 1,050 RPM. Reverse negates the above-idle reference. The prior 1 RPM tolerance is gone. [Tests](../crates/i82-sim/src/lib.rs#L6062) bracket the snap with 40 and 41 f32 spacings above idle. From 1,050.5 RPM the rear latches cleared on tick 92 at −2 m/s in forward gear and tick 1 at −8 m/s in reverse. The [banked rollback](../crates/i82-sim/src/mission/wave68.rs#L377) retains opposed spin through 28 release ticks with ignition on and clears immediately with ignition off.
* [Submerged wheels](../crates/i82-sim/src/vehicle.rs#L2364) set +0x1d0 at 0x100cb4ef. Even a fresh handbrake latch reaches 0x100cc005 → 0x100cc090 → 0x100cc010, which clears +0x19a before the aggregate counts it at 0x10067dab. A dry flat still counts. Tests cover either wet side, all wet, dry, blown, reverse, engine toggle, restart and lethal damage.
* 0x10065280 checks the current vehicle. Skid needs two surviving latches and 3D speed ≥1 m/s. RoadNoise independently needs ignition off, ground contact and speed >3 m/s. The destructor releases both handles at 0x1005ac46–0x1005ac89. [Player selection](../crates/i82-sim/src/lib.rs#L2205) silences wrecked or hidden vehicles and on-foot control. Immediate wreck silence is a port lifetime decision. The selector itself has no explicit wreck test. No live retail audio was captured. The public cue fields and selector signature are unchanged.

## Reconnect generations

[wave91_peer_and_bot_reconnect_generations](../crates/i82-sim/src/lib.rs#L6200) runs peers 100, 102 and 103 beside slots 1000–1003 through m02 → m10 → m02. Across 33 checkpoints, one peer disconnects and rejoins while another wrecks and respawns between roster changes. Guest and host counts shrink and grow independently. **78 unique generations**, 330 accepted stock/custom deliveries and 18,654 rejected stale or wrong-ID deliveries produced zero chassis, VDF, contact bonus, weapon, ammo or special-slot bleed. No generation code changed.

## Determinism and verification

The host suite passed all 225 tests in 210.47 s with four test threads. Clippy with warnings denied and rustfmt passed on all edited Rust files. Verification used a temporary Cargo target directory to avoid a shared build lock.

All 12 byte comparisons against x86-64 Rust 1.100.1 passed on Docker `rust:1.97-slim-bookworm` 1.97.1, Node 26.13.0 wasm32 and headless Chromium 159.0.8154.107 wasm32. Docker and wasm omitted optional HTTP. The temporary [in-memory replay](PARITY_AUDIT_WAVE74.md#full-in-memory-replay) embedded 199 entries (7,783,183 bytes with lengths). The 8,842,302-byte module imported only `env.emit`. Each recording used a fresh instance. Chromium used `--enable-features=WebAssemblyUnlimitedSyncCompilation`.

| Stream | Rows | Bytes | SHA-256 on all four runtimes |
| --- | ---: | ---: | --- |
| TRACE | 109,998 | 39,572,812 | `7e165d08b8650459caeba4dd65758cf46c5c5128f767563480fea2088f853057` |
| PAIR | 109,998 | 17,669,976 | `b0357ffc24aa8afb75c23c6fa4003d1e3d97568ad9f0a1b21e3ba8b6d9b06e07` |
| MISSION | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR + MISSION | 110,019 | 17,671,759 | `af1ca48d50a0a7013930f9787d6834bcf635b3407014956a833d0a1be19a9310` |

The original vehicle code reproduced all four Wave 90 hashes. Restoring only the previous collision solver reproduced all four Wave 91 hashes. TRACE first differs on row 11,430 of each t09 recording. The first sweep changed from 30,638 rows to 30,634 after the ignition and RPM changes, then 30,676 with wet-latch clearing. The t11 trace and mission events stayed identical.

```sh
objdump -d -Mintel .game-data/re/i82sim.unpacked.dll
cargo test -p i82-sim -- --test-threads=4
cargo test -p i82-sim wave91_ -- --nocapture --test-threads=1
cargo clippy -p i82-sim --all-targets -- -D warnings
rustfmt --edition 2024 --check crates/i82-sim/src/{lib,vehicle,pedestrian,mission/wave68,mission/wave78,mission/wave82}.rs
I82_TRACE_DRIVE=1 I82_TRACE_POST=1 cargo test -p i82-sim --lib -- \
  wave72_t09 wave72_t11 wave73_t09 wave74_t09 --nocapture --test-threads=1 > replay.log
for stream in TRACE PAIR MISSION 'PAIR|MISSION'; do
  LC_ALL=C grep -oE "($stream) .*" replay.log | sha256sum
done
```

## Wave 92 priorities

1. Vary relative yaw and pitch between rolled neighbors and sweep noninteger ratios near 50:1 over 512 compressions.
2. Move tips through the crossing tick and reverse mid-roll with independently varied approach phases.
3. Capture wet/dry transitions, idle convergence and wreck teardown in retail, including the shared +0x784 material state.
4. Repeat delayed deliveries through actual client retries and compare the four streams on physical ARM64.
