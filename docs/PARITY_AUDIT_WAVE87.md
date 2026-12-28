# Wave 87A simulation audit

All 30,720 alternating row solves cleared. The sprint fix eliminated 3,150 invalid crossings at 1.101 m. Wheel audio now retains the previous selection during a jump or a missing terrain lookup. Remote stock changes retire the outgoing loadout immediately. All four [Wave 86 streams](PARITY_AUDIT_WAVE86.md) reproduced exactly.

## Alternating traversal at 2,048 m

The [rolled pivot test](../crates/i82-sim/src/mission/wave82.rs#L60) runs 32 compressions per trial, alternating the vehicle vector before each solve and restoring the canonical order for measurements. The 960 trials cover both starting orders, two negative major axes, four minor components around −0.1, three minor offsets and 20 slack settings. Car 5 has 0.08 rad roll. After the first shove, each new compression restores axial positions and velocities while retaining each moving car's lateral offset.

| Axis and first traversal | Solves | Minimum signed gap (µm) | Peak drift (mm) | Peak car 5 drift (mm) | Longest cumulative lateral path (mm) |
| --- | ---: | ---: | ---: | ---: | ---: |
| −X forward | 7,680 | 1.461 | 8.588 | 1.227 | 8.588 |
| −X reverse | 7,680 | 0.417 | 8.588 | 8.588 | 8.588 |
| −Z forward | 7,680 | 0.330 | 2.454 | 2.454 | 2.454 |
| −Z reverse | 7,680 | 0.240 | 11.041 | 11.041 | 11.041 |

Drift measures displacement from the first solved pose. Path sums absolute changes between successive solved poses per car. Both stay below 12 mm. The maximum path rose from 9.814 mm on compression 8 to 11.041 mm on compression 9. In 60 trials the longest path grew after compression 8. No trial's maximum grew after compression 12. All 276,480 adjacent gaps and 2,027,520 pair rechecks cleared, with zero residual overlap. The f64 witness, anchor, deck, roof and exact repeat-solve checks passed. No projection change was warranted. The [four impulse and eight projection limits](../crates/i82-sim/src/lib.rs#L286) remain intact.

## Oblique sprint at the gate

The [sprint test](../crates/i82-sim/src/mission/wave78.rs#L379) uses the default 6.84 m/s sprint at 80 Hz for 22 strides from 0.75 m out. Three placements move the 2,048 m grid boundary onto the approach or into the opening. Each gap covers 625 endpoint phases, both leaves, ends, faces and closure orders, and slopes ±0.20. Each open gap includes 7,500 crossings of the spacing boundary in each direction between 0.122 and 0.244 mm.

| Gap (m) | Trials | Invalid interpolated crossings before | Crossings after | Finished >0.70 m beyond |
| --- | ---: | ---: | ---: | ---: |
| 1.099, 1.100 | 60,000 each | 0 | 0 | 0 |
| 1.101 | 60,000 | 3,150 | 60,000 | 60,000 |
| 1.102, 1.103, 1.104 | 60,000 each | 0 | 60,000 each | 60,000 each |

Nearly opposed normals could push a walker farther than the 85.5 mm sprint stride. One stride advanced 98.455 mm along the approach and interpolated only 549.682 mm from the tip at the gate plane. [Horizontal movement](../crates/i82-sim/src/pedestrian.rs#L693) keeps the previous substep if a correction exceeds the stride plus one coordinate spacing. All open crossings now clear the stored tip and jamb, with no recrossings or wedged walkers. Across 7,920,000 strides there were zero failed contact rechecks. Minimum endpoint distances to the ideal tip, stored tip and jamb were 0.550069, 0.550167 and 0.550170 m.

## WHRF without support

Static disassembly of the supplied DLL (SHA-256 `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5`) separates three cases.

* **One airborne wheel.** At `0x100cc4c6..0x100cc54c` the wheel passes +0x170 to the terrain query before checking compression. Nonpositive spring force also marks +0x180 airborne at `0x100cc6f3..0x100cc716`. Skid and RoadNoise read vehicle +0x808 → WHRF +0x170 → audio +0x40 at `0x100652db..0x10065309` and `0x100653fe..0x10065410`. Neither selector tests tire damage or substitutes another wheel.
* **All airborne.** The four +0x180 flags set vehicle +0x19c bit 2 at `0x10062f8b..0x10063094`. RoadNoise skips the update at `0x100653ea..0x100653f5`. Airborne wheels clear their skid latches at `0x100cbebe..0x100cbecb`.
* **Missing surface.** A missing terrain manager or an out-of-range cluster writes null at `0x100de52c` or `0x100e7dff`. Skid skips a null surface at `0x100652ea`. RoadNoise has no corresponding null check after its gates. Retaining the last selection in this case is a defensive choice. No retail capture established what happens on a live null dereference.

The [world query](../crates/i82-sim/src/world.rs#L1142) distinguishes a missing material from the physics fallback. The [vehicle](../crates/i82-sim/src/vehicle.rs#L2063) updates only when some wheel supports it and WHRF supplied a material. Previously a jump could switch 10 → 1 while airborne.

The [m10 aligned SBX test](../crates/i82-sim/src/vehicle.rs#L3000) crosses Z 2,176 m at 36 m/s with the handbrake on, both SL/AS orders and WHRF intact or blown. At tick 1 only WHRF had crossed, 51.45 mm above the ramp at full droop. Wheels 0, 2 and 3 supported the car, both rears skidded, and audio switched 10 → 1 or 1 → 10. WHRF loaded again on tick 2. Forks lifting the chassis 1 m or ending terrain at the seam retained the previous selection.

## Reconnect and late deliveries

The [in-memory peer 301 test](../crates/i82-sim/src/lib.rs#L6012) removes a custom peer, tries both payload types while absent, rejoins as a Bus, then rejoins twice with custom text arriving before or after a Lightning pose. Both VDF methods return false while the peer is absent so the client can retry. A blank pose previously relabeled the loaded Bus as Lightning. [Pose handling](../crates/i82-sim/src/lib.rs#L2028) now preserves Bus geometry and 37 rounds across blank and synthetic poses. A real stock change drops the old chassis and slots before the new VDF loads.

A fallback pose preserved 23 armor and seven rockets. Respawn restored full armor and internal health, repaired all four wheels and refilled the launcher to 12 rockets. Signatures are unchanged. Explicit VDF calls remain authoritative. An unversioned payload arriving after ID reuse cannot be distinguished from an intentional new selection in the simulation alone.

## Verification

The four focused tests, 207 crate tests, Clippy and rustfmt passed. The [Wave 75 recordings](PARITY_AUDIT_WAVE75.md) ran in order on host Rust 1.100.1, Docker `rust:1.97-slim-bookworm` 1.97.1, Node 26.13.0 wasm32 and headless Chromium 159.0.8154.6 wasm32 on x86-64. Twelve host-to-runtime `cmp` checks passed. Docker and wasm omitted optional HTTP. The temporary wasm harness embedded 199 local VFS names (7,779,287 bytes), enabled the trace hooks and imported only `env.emit`. Each recording used a fresh instance.

| Stream | Rows | Bytes | SHA-256 on all four runtimes |
| --- | ---: | ---: | --- |
| TRACE | 109,960 | 39,559,132 | `38b9e8a9838a97eab4ff09eecb1bb4657f6eee4b488667ef259005390fd1d68d` |
| PAIR | 109,960 | 17,663,858 | `c6372118867392d6ca846aaef109782ec44628f811e4ca2112c32278a6762f2d` |
| MISSION | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR + MISSION | 109,981 | 17,665,641 | `6a02900d5c8bd1eda3bfdfb9af80f36e04f2a80fefa843a47b49faacd8a7d237` |

```sh
objdump -d -Mintel .game-data/re/i82sim.unpacked.dll
cargo test -p i82-sim --lib wave87_ -- --nocapture --test-threads=1
cargo test -p i82-sim -- --test-threads=4
cargo clippy -p i82-sim --all-targets -- -D warnings
rustfmt --edition 2024 --check crates/i82-sim/src/{lib,world,pedestrian,vehicle,mission/wave{78,82}}.rs
I82_TRACE_DRIVE=1 I82_TRACE_POST=1 cargo test -p i82-sim --lib -- \
  wave72_t09 wave72_t11 wave73_t09 wave74_t09 --nocapture --test-threads=1 |
  LC_ALL=C grep -oE '(PAIR|MISSION) .*' | sha256sum
```

## Wave 88 priorities

1. Vary roll and the compression axis within a trial to test whether lateral travel resumes.
2. Sweep sprint start phase and check minimum clearance along the entire stride between stored poses.
3. Capture retail road and skid audio at a crest and verify the separate oil surface override.
4. Carry connection identity through delayed VDF callbacks and test stale same-ID deliveries. Repeat the four recordings on physical ARM64.
