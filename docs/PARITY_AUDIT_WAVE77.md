# Wave 77A simulation audit

Fixed two same-tick failures. Pair separation could move an upright roof through a beam. An invincible vehicle could lose armor, emit a death event and award a kill before the mission runtime restored part of its health. Both Linux builds passed 169 tests. All four replay hashes matched under native Rust, Docker, Node and headless Chromium.

The tests use the supplied game archive, Open82's mission VM and staged inputs. No original-executable trace was available for the staged impacts or landings. Retail equivalence for those cases remains unconfirmed.

## Pair separation under a descending beam

The [collision fixture](../crates/i82-sim/src/mission/wave77.rs#L30) lowers a one-metre-wide beam by 60 mm between two 80 Hz poses. Its near edge starts 70 mm outside the roof path. A neighboring car moving at 5 m/s pushes the test car sideways by 0.21960449 m. A control without the neighbor supplies the integrated pose before separation. Clipping the leading roof edge against the beam ends gives the following independent measurements.

| Beam length | Roof coverage | Penetration without recheck | Final clearance |
| ---: | --- | ---: | ---: |
| 0.36 m | Middle strip, no corners | 40.00306 mm | 0.499487 mm |
| 8 m | Both leading corners | 40.03286 mm | 0.499249 mm |

The short beam reproduced the penetration before the fix. The [pair solver](../crates/i82-sim/src/vehicle.rs#L2640) translates both cars after the [gate update](../crates/i82-sim/src/lib.rs#L2974). After the last retry, [collision resolution](../crates/i82-sim/src/lib.rs#L322) now [checks roof clearance](../crates/i82-sim/src/vehicle.rs#L1239) once per active wheeled participant at its final pose. Both cases stayed grounded with no residual pair overlap. The beam motion is staged. Production gate animation is unchanged.

## Automatic recovery across a step

The [mirrored step tests](../crates/i82-sim/src/mission/wave77.rs#L87) raise one side by 100 mm beginning 300 mm from the initial centerline. At tick 330 the ceiling drops to 1.365 m above the lower deck. The upright box is 1.31 m tall. Checking only the center would leave 55 mm to spare while the raised side would intersect the floor by 45 mm.

On both sides, [automatic recovery](../crates/i82-sim/src/vehicle.rs#L1260) deferred all 120 attempts at ticks 360–479. The inverted pose and roof spring history matched a control with recovery disabled. At tick 480 the ceiling rose to 1.60 m and both cars righted immediately. The test checks the lower face at the step edge and all four corners through tick 700.

| Raised side | Minimum floor clearance | Minimum roof clearance |
| --- | ---: | ---: |
| −X | 96.6860 mm | 0.4425 mm |
| +X | 96.6852 mm | 0.4432 mm |

Both finished grounded with four compressed wheels, two per level. The existing [floor and ceiling query](../crates/i82-sim/src/world.rs#L1337) passed without changes.

## Two reversals in staggered doorways

[Sixteen walkers](../crates/i82-sim/src/mission/wave77.rs#L339) approached in opposite directions on a 0.12 rad incline. Each reversed twice, moving faster than 6 m/s with its center 0.01–0.54 m beyond the doorway plane. The second order used the walker's actual doorway, allowing rerouting. The [40% solidity threshold](../crates/i82-sim/src/world.rs#L2024) produced these zero-based transitions.

| Leaf | Closed | Reopened | Closed again | Reopened again |
| --- | ---: | ---: | ---: | ---: |
| A | 33 | 183 | 202 | 353 |
| B | 34 | 184 | 203 | 354 |

All 48 crossings used open leaves. The minimum horizontal center-to-closed-segment distance was 0.6251612 m for a 0.55 m radius, including checks against the leaf ends. All 16 stayed grounded and finished within 1.6 m of their destinations by tick 665. The group used 125 searches and 256,464 expansions. The peak was one search and 4,230 of 16,770 expansions per tick. No pedestrian changes were needed.

## Three shooters and invincibility on t17

The [t17 test](../crates/i82-sim/src/mission/wave77.rs#L175) runs the supplied mission script with [injected VM commands](../crates/i82-sim/src/mission/wave73.rs#L372). Groove fires directly at USER's borrowed Bronco. Bronco1 takes the launcher two ticks later and fires at USERcar 4 m away. ALEXUFO fires directly from the side. The fixture aligns the third projectile's initial position and velocity so all three arrive at tick 27. USERcar receives extra armor to isolate the victim from secondary death blasts.

| Shooter | Firing team | Hit on Bronco | Event damage | If fatal |
| --- | ---: | --- | ---: | --- |
| Groove | 1 | Direct | 2600 | Shared launcher −1, zero kills |
| Bronco1 | 2 | Splash | 1571.0566 | Shared launcher +1, one kill |
| ALEXUFO | 2 | Direct | 2600 | Separate launcher +1, one kill |

* All six processing orders ran with protection off and on. With 1,400 armor and 4,000 internal HP, any two hits were survivable. Without protection the third hit caused exactly one death and determined the shooter and team score.
* Before the fix, the protected Groove → Bronco1 → ALEXUFO order ended with 0 armor and 3,750 internal HP. ALEXUFO received a kill and team 2 gained a point. The old post-damage repair also raised a protected 300 internal HP to 3,750 before impact.
* [Mission identity synchronization](../crates/i82-sim/src/mission.rs#L1024) now applies the [VM flag](../crates/i82-sim/src/mission.rs#L1581) to the current driver or chassis [after the VM step](../crates/i82-sim/src/lib.rs#L3869) and [on player boarding and release](../crates/i82-sim/src/mission.rs#L583). The [damage guard](../crates/i82-sim/src/vehicle.rs#L1116) preserves health before component damage or death. [Weapon impacts](../crates/i82-sim/src/weapons.rs#L2046) still report nominal hit magnitude. Protection addressed to USER or the Bronco preserved both HP pools for 20 further ticks, emitted no deaths and left scores unchanged. Disabling it allowed a one-point hit.
* For both handles, [whoAttacked and whoShot](../crates/i82-sim/src/mission.rs#L2130) selected the first impact in every order. All three [flight records](../crates/i82-sim/src/mission.rs#L492) retained the original actor and team through tick 26 and disappeared with the projectiles at 27. The [next 20 ticks](../crates/i82-sim/src/mission/wave75.rs#L661) had no stale identities.

## t09 landing loads

The [Bridge12-first replay](../crates/i82-sim/src/mission/wave73.rs#L145) follows Creep4 with 1.1 m lead and five ticks between breaks. Times count from the second break. The two windows follow the same car on successive descents. Terrain classification uses the normal under the origin. Forces are sums of clamped [wheel](../crates/i82-sim/src/vehicle.rs#L1967) and [roof](../crates/i82-sim/src/vehicle.rs#L2106) spring magnitudes, excluding friction, gravity and positional correction.

| Surface | Normal Y | Loaded ticks | Peak wheel N (tick) | Peak roof N (tick) | Maximum proposed depth m (tick) | Wheel / roof N at that depth |
| --- | ---: | --- | ---: | ---: | ---: | ---: |
| Bank | 0.5098024 | 94–113 | 653492.9 (98) | 377112.56 (97) | 1.4230556 (98) | 653492.9 / 317564.78 |
| Flat, secondary | 1 | 241–258 | 958016.9 (244) | 0 | 1.174049 (248) | 486486.72 / 0 |

The flat peak wheel load was 46.6% higher. It preceded maximum depth by four ticks. The 1.15 m depth limit engaged six times on the bank and once on the flat. A [separate f64 calculation](../crates/i82-sim/src/mission/wave77.rs#L485) reconstructed both spring totals from successive compression and penetration samples. Maximum absolute differences were 0.02996 N on the bank and 0.03475 N or less on the flat. This checks arithmetic using the same suspension model. No evidence justified changing the spring or depth limits.

## Cross-build verification

| Check | Host Rust 1.100.1 | Local Docker Rust 1.97.1 slim Bookworm |
| --- | --- | --- |
| `cargo test -p i82-sim --lib wave77_` | 4 passed | 4 passed |
| `cargo test -p i82-sim -- --test-threads=4` | 169 passed | 169 passed |
| `cargo clippy -p i82-sim --all-targets -- -D warnings` | Passed | Passed |
| `rustfmt --edition 2024 --check` on five edited Rust files | Passed | Passed |

The [Wave 74 procedure](PARITY_AUDIT_WAVE74.md) captured 199 successful VFS reads, 7,783,183 bytes including length prefixes. Host Rust compiled the temporary replay harness for `wasm32-unknown-unknown` with wasm-ld. Node 26.13.0 and headless Chrome for Testing 159.0.8154.6 each ran all four replays in fresh instances of the same module, with only the text output import `env.emit`. All runs used one x86-64 machine. Browser coverage is limited to the replay module.

| Stream | Rows | Bytes | SHA-256 on all four runtimes |
| --- | ---: | ---: | --- |
| [TRACE](../crates/i82-sim/src/mission/wave72.rs#L12) | 109,960 | 39,559,132 | `38b9e8a9838a97eab4ff09eecb1bb4657f6eee4b488667ef259005390fd1d68d` |
| [PAIR](../crates/i82-sim/src/mission/wave75.rs#L8) | 109,960 | 17,663,858 | `c6372118867392d6ca846aaef109782ec44628f811e4ca2112c32278a6762f2d` |
| [MISSION](../crates/i82-sim/src/mission/wave75.rs#L31) | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR + MISSION in emission order | 109,981 | 17,665,641 | `6a02900d5c8bd1eda3bfdfb9af80f36e04f2a80fefa843a47b49faacd8a7d237` |

All four match [Wave 76](PARITY_AUDIT_WAVE76.md). Reproduce the combined native digest with the installed archive. Substitute a single stream name for the grouped pattern to isolate it.

```sh
I82_TRACE_DRIVE=1 I82_TRACE_POST=1 cargo test -p i82-sim --lib -- \
  wave72_t09 wave72_t11 wave73_t09 wave74_t09 --nocapture --test-threads=1 |
  LC_ALL=C grep -oE '(PAIR|MISSION) .*' | sha256sum
```

## Wave 78 priorities

1. Compare the four hashes on ARM64. Capture the original executable's hit identities during invincibility and the two Creep4 landing windows if instrumentation permits.
2. Push a three-car chain under an oblique moving leaf above a step. Measure residual pair overlaps and floor clearance after the final roof drop.
3. Increase the gate offsets until one group must divert during the second reversal. Test a third closure with walkers queued at both leaf ends.
4. Transfer protection between driver and chassis while rockets are in flight. Check scoring and secondary blasts when a nearby unprotected car dies first.
