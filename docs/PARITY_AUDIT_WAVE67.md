# Wave 67A simulation audit

The [10 regressions](../crates/i82-sim/src/mission/wave67.rs) ran at 80 Hz with local retail data in `.game-data/i82`. Retail cases return early without those files. Tick numbers below start at zero. Both mission traces run the original threads from startup. The tests inject lethal slug contacts to control combat outcomes, leaving damage, destruction and event processing to the simulation.

## t11 replacement

A first-frame skip advanced phase 1 before the convoy initialized at PC 5657. The [VM](../crates/i82-sim/src/mission.rs) now holds that input for one tick in t11. A separate one-frame input test checks the convoy starts even after key release. [Session event handling](../crates/i82-sim/src/lib.rs) now processes scripted driver ejections before the VM checks occupancy and death.

SSS1 drove the authored route and the script set global 19 at PC 5719. The test equips the player with the retail CHIP launcher on Back1, steers, fires inside 48 m and exits while the shot is in flight. After the ejection a lethal hit destroyed the original chassis. At PC 6650 the selected handle was the vacated player car. SSS1 walked 30.7 m, boarded and resumed attacking USER at tick 3081. No VM state or vehicle placement was staged. BlownUpCar remained at its distant placement. Killing an occupied car alone takes the script's death branch. The interrogation ending remains untested.

## Walking and search cost

[Detours](../crates/i82-sim/src/pedestrian.rs) propagate support height along each edge and retain up to two elevations per cell. [Local collision queries](../crates/i82-sim/src/world.rs) filter geometry once per search, check headroom and reject unsupported ramp edges. Walkers slow before turns and retain useful waypoints as a target moves. One walker climbed 3 m and returned directly above its start in one search. Another reached a laterally moving goal around a 14 m wall in at most two searches.

The VM resumes after the last walker granted a search. All 48 boxed walkers received exactly two turns in 96 ticks. Each tick admitted one search at most, bounded by 16,770 nodes and four adjacent probes per expansion. The grid extends 16 m along each local axis. Geometry density still affects probe cost.

Median of 11 fresh blocked steps at each retail spawn with an added wall, in the local optimized test profile. The comparison used the same planner with the candidate radius temporarily expanded to cover the map. The tests assert operation counts, independent of elapsed time.

| Map | Nodes expanded | All candidates | Local candidates |
| --- | ---: | ---: | ---: |
| m05 | 3,465 | 1.093 ms | 0.307 ms |
| m03 | 4,255 | 7.359 ms | 0.425 ms |
| t14 | 4,234 | 1.273 ms | 0.450 ms |

## Same-tick collapse

The [weapon step](../crates/i82-sim/src/weapons.rs) previously traced every round before applying prop damage. Live sessions now process projectiles in insertion order and apply each authoritative impact immediately. A cosmetic round, timed blast and rocket broke two overlapping decks exactly once each. Subsequent ascending and descending rockets passed through, a laser reached the ground and the support probe returned terrain. On t09 the second rocket crossed Bridge11 in the same tick as its destruction. The shared-world standalone weapon helper remains read-only. Earlier vehicle integration is not replayed after a collapse. Network transport is outside this audit.

## Heavy brakes

[Parking hold](../crates/i82-sim/src/vehicle.rs) checks each rear tire's available grip under current suspension load and grade, capped by damaged brake torque. The idle stabilizer now allows a player to coast after release while preserving idle starts. On a synthetic 6° incline the bus, cab-over and drill rig held within 5 cm for two seconds on dry contact. All rolled back on the first release tick, entered reverse with the service pedal in a separate run, and lost hold on a forward pitch change. With friction 0.08 on either side and 1.9 on the other, each rolled back over 1 m in two seconds.

The local archive lacks `semstock.vdf`. That request loaded the 1,591 kg fallback. The test uses `trkstock.vdf` (8,639 kg Moth Cab-over), `busstock.vdf` and `t07rank.vdf`, and requires each to exceed 8,000 kg. The equal left/right load demand is a static approximation.

## t17 camera and objective

Repeated identical transition calls at the same thread and PC now preserve the generation and its acknowledgement. A cut, skip or distinct shot interrupts it. The host API is unchanged. The full intro produced five generations across the mission and a skip at tick 60 produced four. Both traces leave the first shot pending, reject stale and duplicate callbacks, and acknowledge every successor.

The beacon previously showed ALEXCHOP's old position for one tick after ALEXUFO died. The session now refreshes it after script teleports and destruction. The tests compare every active frame to the live target, including the handoff, then check the beacon clears at objective completion. PCs 4856 and 4941 test the aircraft deaths. PC 4966 also waits for all six Broncos before the finale. Both traces reached `successAll` at PC 4587, at ticks 4615 and 3271 respectively. These tests exercise the callback API directly. Retail camera timing and rendering remain unverified.

## Verification

| Check | Result |
| --- | --- |
| `cargo test -p i82-sim --lib wave67_` | 10 passed, 103 filtered |
| `cargo test -p i82-sim --lib -- --test-threads=4` | 113 passed, 0 failed |
| `cargo clippy -p i82-sim --all-targets -- -D warnings` | Passed |
| `rustfmt --edition 2024 --check` on eight edited Rust files | Passed |
| `git diff --check -- crates/i82-sim` | Passed for tracked changes |

## Wave 68 priorities

1. Continue t11 through the six-kill phase and interrogation, including a nonlethal disable and a blocked exit.
2. Trace the parked truck approach near t11 X 2160, Z 1944 and test recovery when a local route stalls beyond the grid.
3. Check collapse during wheel contact and compare host and late-join support after mixed projectile and ram damage.
4. Measure yaw and brake recovery on a banked split-traction crest with one rear wheel regaining load.
5. Replay t17 from the client through the finale with delayed host acknowledgements and check the rendered target on the teleport frame.
