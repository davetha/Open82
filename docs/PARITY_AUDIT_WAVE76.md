# Wave 76A simulation audit

Two roof-contact fixes and five regression tests passed on both Linux builds. The four Wave 75 replay hashes also matched in WebAssembly under Node. These checks measure Open82 behavior with the supplied game data and staged geometry. They do not establish equivalence to the original executable.

## Ordinary driving under a beam and a closing gate

The [driving test](../crates/i82-sim/src/mission/wave76.rs#L92) starts an occupied car at 12 m/s with 30% throttle. A strip 0.48 m wide and 6 m long slopes by +0.035 m/m across the lane and −0.012 m/m along it. It fits between all four roof corner paths. Before the fix, the front roof edge penetrated the stationary strip by 0.747 mm at tick 25.

The [world query](../crates/i82-sim/src/world.rs#L1337) projects mesh faces and box undersides vertically onto the pitched roof, clips them to the footprint and interpolates the required drop. The [vehicle response](../crates/i82-sim/src/vehicle.rs#L1236) supplements the existing corner sweeps for upright cars with up-vector Y above 0.5. It lowers the chassis and cancels rising velocity without applying lateral impulse. A change in gate solidity [rechecks active wheeled cars](../crates/i82-sim/src/lib.rs#L2948) after gate motion, before pair resolution.

The first implementation misclassified a deck during a hard t09 landing and proposed a 1.675 m drop. The additional roof correction now excludes contacts reaching the lower half of the hull. That restored the Wave 75 vehicle hashes.

| Fixture | First solid tick | Ticks within 2 mm | Minimum roof clearance |
| --- | ---: | ---: | ---: |
| Stationary strip | 0 | 46 | 0.194 mm |
| Closing leaf | 50 | 11 | 0.499 mm |

The moving fixture updates the mesh height from gate progress each tick. The simulation controls the 40% solidity threshold. Production gates retain their existing collider animation model. An independent measurement clips two longitudinal sections of the roof to the strip ends. Both 135-tick passes stayed grounded, exceeded 11.9 m/s forward and advanced more than 0.14 m each tick. Lateral displacement stayed below 0.1 mm per tick. These checks address contact at the 80 Hz simulation poses.

## Deferring an impossible flip

The [tight-gap test](../crates/i82-sim/src/mission/wave76.rs#L14) places a ceiling 1.26 m above a flat deck at tick 330. The upright box is 1.31 m tall. The inverted origin was already 1.355 m above the deck, so the previous query missed the ceiling and flipped through it at tick 360.

[Automatic recovery](../crates/i82-sim/src/vehicle.rs#L1257) now distinguishes floor from ceiling using the pre-flip body center. It checks the proposed lower face against the highest overlapping floor and terrain samples before changing the pose, spring history or timer. A blocked car retries each tick. Manual flips are unchanged.

* All 120 attempts from tick 360 through 479 were deferred. The highest inverted corners stayed below the ceiling. Position, orientation and spring compression matched a control stepped without automatic recovery. The inverted roof springs already compress against the deck at rest. The comparison measures additional compression caused by righting.
* At tick 480 the ceiling rose to 1.48 m, still below the car's nominal 1.56 m roof elevation. The car righted immediately. Through tick 700, the upright box cleared the deck by at least 0.166197 m and the ceiling by at least 0.4996 mm. All four wheels finished on the deck.

## Reversing inside occupied doorways

[Sixteen walkers](../crates/i82-sim/src/mission/wave76.rs#L306) approached from opposite sides of two rotated gates on a 0.12 rad incline, eight per passage. Just before closure their centers were 0.322–0.442 m beyond the leaf planes, inside the 0.55 m collision radius. Both destinations and gate solidity changed at tick 33. Both leaves reopened at tick 183.

Every walker stayed on the correct side for all 150 closed ticks, with a 0.05 mm tolerance on radius clearance. Each crossed back through an open doorway exactly once. All 16 were within 1.6 m of their new destinations by tick 490. The group used 64 searches and 129,423 expansions, with at most one search and 4,230 of 16,770 expansions per tick. The [individual test](../crates/i82-sim/src/pedestrian.rs#L799) starts 2 cm from the plane on each side with a stale waypoint and inward momentum. Both reversals succeeded without a search grant. No walker runtime changes were needed. Walkers still share space with one another.

## Simultaneous direct and splash damage

The [t17 test](../crates/i82-sim/src/mission/wave76.rs#L191) uses the running mission VM. Groove fires a 60 m/s Fire-Rite, exits, and Bronco1 boards the same launcher and fires at 64.8 m/s two ticks later. One rocket targets the player's Bronco and the other targets USERcar 4 m away. The test varies the first rocket's target and independently reverses projectile processing order. Both impacts occur on tick 27. The Bronco has 2,700 armor and 300 internal points, so either first hit is survivable.

| Groove fires | First impact on Bronco | Second impact on Bronco | Damage sum | Both VM queries | Fatal hit and team score |
| --- | ---: | ---: | ---: | --- | --- |
| Direct | 2600 | 1571.0566 | 4171.0566 | Groove | Bronco1, team 2 +1 |
| Direct | 1571.0566 | 2600 | 4171.0566 | Bronco1 | Groove, team 1 −1 |
| Splash | 1572.0283 | 2600 | 4172.0283 | Groove | Bronco1, team 2 +1 |
| Splash | 2600 | 1572.0283 | 4172.0283 | Bronco1 | Groove, team 1 −1 |

For both USER and the Bronco handle, `whoAttacked` and `whoShot` select the first matching event. The fatal event uses the second projectile's original driver and team. The launcher remains on team 2. It receives one point and one kill for Bronco1's enemy kill, or loses one point with zero kills for Groove's friendly fire. Both flights and their source records disappear on impact. The next 20 ticks have no stale hit identities. The existing weapon and scoring code passed all four cases.

## Cross-build verification

| Check | Host Rust 1.100.1 | Docker Rust 1.97.1 slim Bookworm |
| --- | --- | --- |
| `cargo test -p i82-sim --lib wave76_` | 5 passed | 5 passed |
| `cargo test -p i82-sim -- --test-threads=4` | 165 passed | 165 passed |
| `cargo clippy -p i82-sim --all-targets -- -D warnings` | Passed | Passed |
| `rustfmt --edition 2024 --check` | Passed | Passed |

All three runs used the same x86-64 host. The WebAssembly run repeated the [Wave 74 procedure](PARITY_AUDIT_WAVE74.md) with Rust 1.100.1, wasm-ld and Node 26.13.0. A temporary harness collected 199 inputs totaling 7,783,183 bytes with length prefixes, loaded them into the memory VFS and ran each replay in a fresh instance. The only live host callback emitted text. The harness and inputs were removed afterward. WebAssembly coverage here is the four replays.

| Stream | Rows | Bytes | SHA-256 on host, Docker and WebAssembly |
| --- | ---: | ---: | --- |
| TRACE | 109,960 | 39,559,132 | `38b9e8a9838a97eab4ff09eecb1bb4657f6eee4b488667ef259005390fd1d68d` |
| PAIR | 109,960 | 17,663,858 | `c6372118867392d6ca846aaef109782ec44628f811e4ca2112c32278a6762f2d` |
| MISSION | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR and MISSION in emission order | 109,981 | 17,665,641 | `6a02900d5c8bd1eda3bfdfb9af80f36e04f2a80fefa843a47b49faacd8a7d237` |

All four hashes match [Wave 75](PARITY_AUDIT_WAVE75.md). To reproduce the combined native digest with the local game archive, run the command below. Replace the grouped pattern with `TRACE`, `PAIR` or `MISSION` for one stream.

```sh
I82_TRACE_DRIVE=1 I82_TRACE_POST=1 cargo test -p i82-sim --lib -- \
  wave72_t09 wave72_t11 wave73_t09 wave74_t09 --nocapture --test-threads=1 |
  LC_ALL=C grep -oE '(PAIR|MISSION) .*' | sha256sum
```

## Wave 77 priorities

1. Run all three streams in a browser and on non-x86 hardware.
2. Check pair corrections that move a car sideways under a descending beam, and tight-gap recovery across uneven terrain or stepped floors.
3. Compare the steep-bank and flat secondary landing loads with an independent reference before adjusting spring limits.
4. Stagger the two gate closures around a second reversal. Test a third simultaneous shooter and an invulnerable victim with mixed splash and direct hits.
