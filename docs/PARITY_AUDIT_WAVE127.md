# Wave 127A · Attack interrupts, wreck lifetime and live Trip objectives

Base `ff2793fc362fbb0e0d6ea865683ef87b1a68a063`. Retail evidence comes from static x86 disassembly and the archive. All ticks and test results measure the Rust simulation. No retail process was run.

| Input | SHA-256 |
|---|---|
| `.game-data/re/i82sim.unpacked.dll` | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| `.game-data/i82/i82.zfs` | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |

For **every** DLL address below, the file offset is VA − 0x10000000. For example 0x10024c89 maps to 0x24c89, 0x10186f1b to 0x186f1b and 0x1024cb20 to 0x24cb20. Object fields use hexadecimal byte offsets. ZFS offsets are absolute. Ticks, PCs and tactic IDs are decimal and zero based.

## Attack interrupt dispatch

The root event scan at 0x1002520f–0x10025259 reads +0xe0 and steps through +0xe4 in 0x1b0-byte records. On termination the exit call precedes the depth check. At 0x10024c89–0x10024cb9 a positive +0xc8 pops one frame. The branch at 0x10024d3a–0x10024d3e rechecks the exposed parent in the same pass. Only the exposed root reaches the weighted choice at 0x10024cf5. Drive at 0x10024d87 precedes the interrupt scan. The first true predicate wins at 0x10025280–0x100252e5 (+0x8c count, +0x90 function, +0x94 ID, stride 8). The push at 0x10024db4–0x10024e3a checks depth against 49, enters and drives the child immediately.

| Record | VA / file offset | Interrupts in order |
|---|---|---|
| Ram | 0x10247158 / 0x247158 | 31, 18, 16 |
| Forced Ram | 0x10248320 / 0x248320 | 31, 18, 16 |
| Brave | 0x102494e8 / 0x2494e8 | 31, 18, 16 |
| Gunner | 0x1024a6b0 / 0x24a6b0 | 31, 16, 18 |
| MinMax | 0x1024b878 / 0x24b878 | 31, 18, 16 |
| Flee | 0x1024ff98 / 0x24ff98 | 31, 16 |
| Avoid | 0x102534f0 / 0x2534f0 | 31 |
| Search | 0x10255880 / 0x255880 | 19, then a false predicate at 0x10023020 |
| Follow | 0x10258dd8 / 0x258dd8 | False predicate at 0x10023020 |
| Mesh parent | 0x1024ca40 / 0x24ca40 | 11, 12 |
| Mesh attack and evade | 0x1024dc08 / 0x24dc08 and 0x1024edd0 / 0x24edd0 | 30, then the false predicate |

The port stores the reachable combinations in the tactic, with a search/follow or avoid state, mesh child state and optional reverse deadline. Reissuing the same forced Ram retains its handler. A route's generic reverse timer is cleared on attack. The nested test holds the root RNG through exact reverse expiry. One float step later both children pop and the expired Gunner draws Brave, RNG 3403800452. This covers the listed records only.

### Stall and avoidance

* **Stall, 0x100205f0 / 0x205f0.** CAR vtable 0x1022d4b0 +0xbc selects 0x100821c0, reading rigid-body speed at +0x3c. 0x10020607 compares to double 0.8 at 0x1022c370. The nearest float 0.8 is slightly greater and fails. Its predecessor passes. The absolute pedal from controller +0x120 → +0xc → virtual +8 must reach the float 0.2 stored as a double at 0x1022c378. The mode-2 ray at 0x10020758 starts one metre above +0x40 and runs five metres along +0x34. A tipped car can recast horizontally at 0x100207b8 and return true even on a second miss, using negative forward at 0x100207e7–0x10020884.
* **Reverse.** Handler 31 at 0x10262de0 and 30 at 0x10261c18 write negative direction at 0x1002005a and 0x10020452. Deadlines at +0x160 use 1.2 and 1.1 seconds respectively (0x1002024a–0x10020256, 0x10020551–0x1002055a, constants 0x1022c360/368). Both request speed 10 at 0x100203e0 and 0x10020580. Exit restores positive direction at 0x1002041f and 0x100205c0. The expiry check at 0x10022400–0x10022468 is strict. The port uses a signed pedal and a latched turn opposite the steering input. It approximates the normal-angle comparison at 0x10020170–0x100201e8 and the off-mesh call at 0x100204d4.
* **Avoid, 0x100208b0 / 0x208b0.** Controller +0x50 defaults on at 0x10026155 and gates entry at 0x100208d1. Origins use 1.4 forward and ±1.1 lateral (0x10020966–0x10020b0c). Reach is 5 + 0.35 × 3D speed, with a flattened forward vector normalized using 0x3f7ffffe (0x10020b19–0x10020bdb, 0x1022c384–0x1022c38c). Both casts use mode 3 at 0x10020cff and 0x10020d23. Each actual hit writes whether the hit object differs from the target (0x10020d31–0x10020d78). A second target hit can clear the first obstacle. 0x10020890 negates the predicate for exit.
* 0x100212d0–0x10021363 saves the entry yaw and selects a side using +0xbc and +0x68. 0x100213ee–0x10021554 requires a 0.3 m advantage to swap sides, offsets that yaw by min(1.1, 0.2 × (1 + reach − distance)), and requests 6 m/s. The one-sided fixture writes −0.5 then +0.5. The port uses solid colliders and active vehicle hulls. Including supporting terrain in these chassis-height rays initially broke t11 boarding. A separate road-grazing test covers that failure. Detailed mode-3 masks, axis bank timing and dynamic contact normals remain approximate. The controller uses the default enable state.

### Navigation and mesh children

* Vehicle +0x170 is a navigation triangle. 0x10060fcf–0x10060ff2 and 0x10061eb8–0x10061edb use 0x100177f0 to try the old triangle and 0x10017730–0x100177e2 for cell lookup, including XZ containment at 0x10017a20. The missing value is −1. The port now checks the previous triangle, the AIM nearest triangle and its immediate neighbors. This replaces the wheel-on-prop proxy. The candidate order can miss a containing triangle or pick a different layer at an overlap.
* **Search entry, 0x10021ee0 / 0x21ee0 and 0x10021ff0 / 0x21ff0.** Off mesh, a VHCL target qualifies above 30 m absolute height difference or beyond 180 m in XZ. On mesh the threshold is 90 m in XZ. Exit at 0x10022230–0x100222e9 uses inclusive horizontal limits and ignores height (0x1022c3ec, 0x1022c3f0, 0x1022c3f8, 0x1022c400). The separate 200 m non-VHCL branch is outside the vehicle-target path.
* Both 18 and 19 first test range termination. Search then tests `termSrch` at 0x1001c070–0x1001c11c for an invalid first node on mesh, a set +0x9a or differing +0x8c/+0x90 requests. 0x1001c040 permits follow once +0x88 is zero. Its `termFllw` at 0x1001c3b0–0x1001c406 tests +0x99, +0x98 or +0xac ≤ +0xa8. Search failure writes quarter cruise and neutral steering (0x1001c004–0x1001c02a). 0x100221aa sets +0x84 to 25. The off-mesh follow comparison at 0x1001c33c–0x1001c39c tests signed turn above 0.45. The mesh comparisons at 0x1001cd69–0x1001cded use absolute turn.
* **Mesh parent correction.** Although 0x1024cb24 holds 0x1001c070, the preceding count at 0x1024cb20 is zero. The entry deadline write at 0x1001ce9d still consumes its duration draw. The port no longer redraws this parent on timeout. 0x1001cf20–0x1001cffd selects child 11 or 12 using +0x88 and +0x168. 0x1001d067–0x1001d0ea checks the target triangle and can bypass an attack search on clear sight. Attack calls 0x100050c0 at 0x1001d169, evade calls 0x10005960 at 0x1001d32d. Success clears +0x99/+0x9a at 0x1001d429–0x1001d43f. The waiting parent requests 0.15 cruise and neutral steering at 0x1001d448–0x1001d473.
* **Child exits.** Attack tests follow termination before 0x1001d480, which sets +0x168 to 1 below 324 squared metres in 3D or ends the child on +0x9a equal to 1. Evade checks 0x1001d540 before follow termination. It first clears a set +0x9a and writes state 2 at +0x16c. Otherwise above 4900 squared metres it clears +0x168, or it exits on state 2 (0x1001d55a–0x1001d628). The path walk at 0x1001a960–0x1001ac16 sets +0x99/+0x98 within 10 m horizontally of the final route point, and +0x98 within 30 m of a request waypoint, setting +0x9a on cursor wrap.
* **Steering.** Attack casts via 0x10010700 at 0x1001d9da. The two 0.8 m lifted endpoints now include intervening vehicles. A miss or first hit on the target permits direct attack. First obstruction holds the previous controls. Continued obstruction calls the evade driver at 0x1001daa5. 0x1001d630 / 0x1d630 chooses mode 2 and 22 below 8100 squared metres, mode 1 and 11 otherwise (0x1001d7a4–0x1001d7f6). After steering at 0x1001d809, absolute written turn above 0.6 near or 0.4 far requests virtual +0x154 cruise. Otherwise it requests 50 (0x1001d906–0x1001d9ab, 0x1022b994, 0x1022b9a0, 0x1022b9d0).
* **Limits.** The sim uses its cached AIM path, route length, failed lookup and changed destination as proxies for the retail request pointers, cursor and completion flags. It retains the half-second refresh, 18 m stale-goal test, simplified waypoint steering and a reflected 70 m escape goal. The full search scheduler, evade graph scoring, exact child re-entry on cursor wrap, and brake decisions around 0x1001d8da remain open. The tests cover thresholds, failed target lookup, suspended parent and drive outputs. They do not prove identical routes.

## Wreck lifetime

CAR slot +0x88 at 0x1022d538 points to 0x10067f80 / 0x67f80. The check and write at 0x10067fac–0x10067fee use +0x19c mask 0x20000000. The separate validity slot +4 at 0x1022d4b4 points to 0x100013e0 and reads +8. These two tests give different answers on a wreck that still exists.

The death path handles the pedestrian at 0x10068271–0x100682b1 and the held objective at 0x100682ec. 0x10068365 calls 0x1005f610, which checks +0x37c and the wreck mask at 0x1005f628–0x1005f650. Next come virtual +0x1c0 at 0x1006837c, the engine reset at 0x1006838e and a 7.5 m blast at 0x10068489. Inventory cleanup at 0x10069624–0x10069630 passes +0x370 to 0x101cc370–0x101cc3be, which walks the slots and calls 0x101c91a0. I found no blanket deletion of attached darts or active status entries here.

| Effect | Evidence | Sim behavior |
|---|---|---|
| NO2 | Engine +0x3b4, 0x1007d9a0–0x1007d9dc resets encoded +0x40 to 0 and +0x3c to 1. 0x1007d900–0x1007d953 uses those boost fields. | Zero boost on damage, script or peer wreck. Ignore an asserted peer boost bit until a live pose. |
| Fire-X | 0x10186ede–0x10186f38 checks +0x164 owner validity and the wreck mask. Failure clears FIRX +8 and skips the countdown and call to 0x10079a30 at 0x10186f77–0x10186fb2. | Retire all pending discharges when marking the wreck. A pending discharge cannot extinguish an existing burn after death. The sim folds the next object update into teardown. |
| Burn | 0x10078e30–0x10078e86 checks the status participants via +4. Invalid or expired entries use 0x10079890. The damage path through 0x100790d7 and 0x10079110 checks the wreck mask at 0x1007918d–0x100791a5. | Preserve the prior burn clock and owner while suppressing further damage. Removed the unconditional 12-second burn formerly created on death. No fresh type-4 registration was identified in the wreck path. |
| Oil and paint | Oil writes 4.5 s at 0x100616ce–0x10061719. Paint uses the +0x388 writer at 0x100bf96d and the local splat update at 0x100bdfda–0x100be0ad. | Leave existing local clocks to age. No explicit wipe identified. This does not establish retail windshield visibility after death. |
| HaVIK | 0x101af400 calls +0x194. 0x100bf64c–0x100bf658 increments +0x37c. 0x101af53f–0x101af57c dispatches +0x198 through +0x1d4. 0x1005f550 calls the guarded decrement at 0x100bf730, then tests last release and script control at 0x1005f564–0x1005f5a3. | Keep each overlapping dart's remaining time. The public stall timer represents the latest. The final expiry alone can request a restart. Wrecks remain shut down under the existing ignition gate. |
| MaGMA | 0x101b5d09 calls +0x19c to increment +0x380 at 0x100bf76c–0x100bf778. 0x101b5d8b creates the 300 m AFXM. The field follows the host at 0x101b58f6–0x101b5a7a. Release uses +0x1a0 at 0x101b5ee5 and 0x100bf83a–0x100bf852, with field cleanup at 0x101b5ffb and 0x101b60af–0x101b60b7. | Retain each attached field, including on a valid wreck. An expired beacon releases its own lock. |
| Incoming IR and radar | 0x101ad347–0x101ad37e checks the +0x1b4 object's +4 validity. Guidance invokes +0xac at 0x101ad55a–0x101ad571. IR passes 1 to +0x98 at 0x101b05b4–0x101b05d1 and jumps from 0x100bf5d7 to 0x100bf614. Radar passes 0 to +0x9c at 0x101c3ac4–0x101c3ada and jumps from 0x100bf537 to 0x100bf574. | Both in-flight calls skip the ignition/wreck branch. Keep the current target while present. The shield and MaGMA rules still apply. Ordinary acquisition remains restricted to active cars. |

The attached projectile's own validity check is at 0x101b0bcf. Once attached, elapsed +0x1a4 must exceed +0x1cc before virtual +0xa4 at 0x101b0c29. In the 0.125 s wreck fixture two darts of each type attached one step apart give counts 2, 1, 0 on post-death steps 63, 64, 65. On step 5 the burn, oil, paint-control and splat clocks read 2.25, 3.75, 7.25 and 9.2578125. Each seeker retains its plain wreck target, acquires a wreck's beacon at 300 m, reports proximity at 7 m and releases after field expiry.

The sim represents removal with absence, mission hiding or regeneration. The Wave 109 two-tick invalidation fixture now hides the target. Wave 127 separately exercises destruction. Network shadows age both dart types and clear them on peer replacement. The peer test also checks engine restoration and a fresh 5 s boost. Exact host deletion order, peer packet ages, visual effects, restart policy on destroyed actors and the retail update order between projectiles and cars remain unverified.

## Live Trip progression

`wave127_trip_progression` loads the eight retail missions with bots and steps the ordinary session at fixed dt. All threads, globals, objectives, timers, camera commands and verdicts run normally. No PC changes or direct calls to objective handlers. The test stages approaches eight metres outside each radius at 18 m/s, adjusts poses for close combat and interaction, and sets selected targets to zero armor and one internal HP before firing through normal inputs. These are staged progression checks. Only three run through a committed win.

Each SLC instruction is at the listed instruction base + 8 × decimal PC. Each pair in the kills column is (tick, vehicle ID) credited to player 1. For the five partial runs the last column gives the final observed tick with no result.

| Trip | SLC / instruction base | Active objectives at tick | Kills | Announcement / committed win or last observation |
|---|---|---|---|---|
| t03 | 0x12ed038 / 0x12f486c | 41 {1,2} → 184 {2,3} → 816 {} | — | 816 / 977 |
| t04 | 0x1327710 / 0x132c25c | 40 {1} → 488 {1,2} | (676,2), (793,3) | Through 899 |
| t06 | 0x1455668 / 0x145c510 | 41 {1} → 800 {3} → 1416 {4} | (952,4), (1082,5) | Through 1599 |
| t07 | 0x14c8460 / 0x14cd270 | 40 {1} → 608 {} → 648 {2} | (202,6), (322,7), (442,8) | Through 799 |
| t12 | 0x15f29a0 / 0x15f9e4c | 40 {1} → 367 {1,2} → 1160 {} | — | 1160 / 1400 |
| t16 | 0x164e690 / 0x1656004 | 0 {1} → 314 {2} | — | Through 599 |
| t23 | 0x192a7e8 / 0x1935210 | 0 {1} → 210 {4} | — | Through 399 |
| t24 | 0x1b43688 / 0x1b488f4 | 744 {1} → 1153 {2} → 1810 {} | (852,7) | 1810 / 2050 |

A separate diagnostic copy logged the PCs as the interpreter visited them and the result of the t24 nearest-enemy query. The eight printed progression rows matched the uninstrumented runs.

* **t03.** Approach trailer object 2 at tick 150. PC 5657 (0x12ff934) tests 50 m. PCs 5667 and 5719 complete 1 and reveal 3. Thread 86 later executes 5687 to write phase 8. Thread 89 reaches 5921 (0x1300174) after the camera and CB sequence.
* **t04.** Reveal 1 at 4481, wait on 4492 and reveal 2 at 4497 (0x1334ee4). Fire on foot from 15 m at A1 and A2 on ticks 660 and 780. The repeated thread checks death at 5012 (0x1335efc) and increments global 28 at 5015. The equality test at 4515 and write at 4521 (0x1334fa4) leave globals 25 and 28 at 3 and 2 while both objectives remain visible.
* **t06.** PC 4516 (0x1465230) tests 405 m to DickieLeader. The trace reaches 4522, 5106 reveals 3 and 5182 (0x1466700) hides 1. Fire at DickieLeader and Dickie2 on ticks 950 and 1080. Threads 20 and 21 both reach 6233 (0x14687d8), raising global 26 to 2. The test at 5114 admits the delayed writes at 5152, 5156 and 5160. Global 23 reaches 6 and objective 4 replaces 3.
* **t07.** Stage 25 m from C1 on tick 190, then fire at C1, C2 and C3 on ticks 200, 320 and 440. Their activation and attack sequence spans 5970–5994. PCs 4682, 4685 and 4688 test the three deaths. After 4698, thread 41 reaches 4704 (0x14d6570). Thread 42 executes the in-vehicle branch at 4762 (0x14d6740) and 5217 (0x14d7578). Global 47 reaches 4.
* **t12.** Stage path 17 at tick 420 and path 21 at 810. The 74 m gate at 4991 (0x1603a44) leads to phase 3 at 5026. The keypress branch at 5061 precedes phase 4 at 5068. The 72 m test at 5357 (0x16045b4) and in-vehicle test at 5361 permit phase 5, then 5436 (0x160482c) announces victory.
* **t16.** Approach DedSSSCar at tick 150. The 50 m test at 5655 (0x16610bc) leads to 5670. PCs 4756, 4761 and 4764 check phase 3, trigger a gate and finish 1. The keypress check at 4785 precedes the write of global 52 to 4 and reveal at 4799 (0x165f5fc).
* **t23.** Stop and exit on tick 150. Face Switch1 from one metre away and use the exit/enter command on tick 210. Global 33 refers to object 32. PC 4560 (0x193e090) tests its open state. PCs 4571 and 4575 (0x193e0e8 and 0x193e108) complete 1 and reveal 4 in that tick.
* **t24.** Fire at blockG1 and blockG2 on ticks 850 and 940. Only blockG1 dies. Approach path 3 at 1120. PCs 4419 and 4423 test 5 m and vehicle occupancy. At 4427 the trace returned object 25, blockG2, at squared distance 5893.627. This exceeds 75². The negated test at 4435 (0x1b5138c) allows 4446. PC 4513 advances phase and 4582 reveals 2. Approach endPath 5 on tick 1650. The 60 m gate at 4591 (0x1b5186c) and 4595 allow phase 5 at 4600 and victory at 4625 (0x1b5197c).

### Wave 127B host hooks

Consume the ordered `SimEvent::MissionResult` once for the verdict. Keep stepping through empty objective sets, including t07 ticks 608–647. Refresh the visible objective and beacon after the entire pass, including t23's same-tick replacement. Preserve on-foot interaction, ordinary keypress input during scripted transitions, camera completion acknowledgements and the pending victory delay. These runs used synchronous headless camera completion. The t24 gate depends on range, so a host-side kill count would block a valid result. No VM defect was reproduced by these runs. The mission source change adds test coverage only.

## Verification

All Rust formatting, compilation, lint and tests ran over SSH on `dave@192.168.1.252` in disposable `i82-builder:latest` containers, image ID `sha256:0e1eb2b5f3e44d663f47fd5b3963e86f6cc422192045ed72292f92fbeac0dcf1`. The workspace was `/tmp/w127a-work`, target directory `/tmp/w127a-target`, registry volume `i82-cargo-cache`, and game mount `/tmp/i82-build-w17/.game-data/i82` read-only. The mounted ZFS SHA-256 matched the local archive. A checksum rsync dry run reported no changes under `crates/i82-sim`. Local `git diff --check` passed.

| Check | Observed result |
|---|---|
| `cargo fmt --check -p i82-sim` | Passed |
| `cargo clippy -p i82-sim --all-targets -- -D warnings` | Passed, 6.35 s on the fresh check and 0.20 s cached |
| `cargo test --locked -p i82-sim` | 405 passed, 0 failed, 0 ignored, 0 measured, 0 filtered out in 316.78 s. Zero doctests |
| Debug filters `wave127 wave126 wave125_tactic t09 t11 t14 t17` | 45 passed, 360 filtered in 4.31 s. The unchanged t11 boarding run reached tick 6746 after 83.7 m, compared with Wave 126's tick 6834 after 107.3 m |
| `wave127_trip_progression` alone | 1 passed, 404 filtered on each build. Debug 1.99 s and release 3.00 s. All eight phase, kill, announcement and result rows passed `cmp` |

The diagnostic interpreter copy used after the full suite started shared Cargo's debug output path. A later filtered rerun reused its trace binary. For the separate comparison above I moved that binary aside, rebuilt from the unmodified test sources and checked that the debug log contained no trace entries.

### Ordered replay

The disposable `/tmp/w127a-work/verify.sh` extends Wave 126's sorted selection from `mission/wave78.rs` with `127_\w+`. The seven new cases are `wave127_avoidance`, `wave127_interrupts`, `wave127_mesh`, `wave127_peer_wreck`, `wave127_range`, `wave127_wreck_seekers` and `wave127_wreck_status`. Archive-backed Trip tests run separately on native builds.

Native `cargo test --offline --locked -p i82-sim` with sorted filters, `--nocapture --test-threads=1` and optionally `--release` passed 62 tests, 343 filtered, in 0.08 s debug and 0.05 s release. The temporary release cdylib exports the same cases from a copy under `target/replay` built for wasm32-unknown-unknown. Node 18.20.4 and headless Chromium 156.0.8078.159 each used fresh WASM instances per fixture.

All three comparisons to native debug passed `cmp`. Each LF-terminated stream contains **159 MISSION and 74 DAMAGE rows, 233 rows total, 14,653 bytes**, SHA-256 `ccaa78cc2c8eba87255c00f1e4be26729bb3c78aff7936f7b444e37e5cbbd237`. Removing the 18 new rows leaves exactly one difference from Wave 126. At mesh stage 2 the turn stays `be999999` and the signed pedal changes from `bf7ff972` to `3f7ff972`. At 60 m the absolute written turn is below 0.6 and the 50 m/s request accelerates from 20 m/s. Equality applies to these emitted rows only.
