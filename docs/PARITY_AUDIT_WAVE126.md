# Wave 126A · Skid steering, overlapping specials and Trip thread order

Base `a2c8a091d31cb66d00eab371ec567f8c86575ac3`. The retail evidence below is static x86 disassembly and archive data. Timings and replay results measure the Rust simulation. No retail executable was run.

| Input | SHA-256 |
|---|---|
| `.game-data/re/i82sim.unpacked.dll` | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| `.game-data/i82/i82.zfs` | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |

For every DLL VA below the exact file offset is VA − 0x10000000. For example, 0x1001fb51 is at 0x1fb51, 0x101c5072 at 0x1c5072 and 0x1024723c at 0x24723c. ZFS offsets are absolute. All script PCs and ticks are decimal, starting at zero.

## Attack decisions

### Skid and direction

* The reader at 0x10058790–0x100587a0 returns vehicle +0x19c & 2. The CAR vtable at 0x1022d4b0 points to it at 0x1022d600 (+0x150). After the VHCL check at 0x1001fb30–0x1001fb47, the target's virtual call at 0x1001fb51 selects reciprocal sector 4 at 0x1001fb5b when set. The other branch calls the sector function at 0x1001fb72. The shooter's sector is unaffected.
* The local writer compares rigid-body +0x3c with 1.0 (0x1022d244) at 0x10067d62–0x10067d7f. Below 1 it clears the bit. Otherwise 0x10067da2–0x10067e40 counts wheel +0x19a at +0x804, +0x808, +0x80c and +0x810. At least two set the bit at 0x10067e4f, fewer clear it at 0x10067e65. The wheel slip path sets and releases the flags at 0x100cbeb0–0x100cbff9. The sim already computes this aggregate in `VehicleState::skidding`. The maneuver lookup now uses it. The Gunner test changes action 1 to 6 at 30 m, own sector 0, reciprocal sector 1.
* Separate paths clear both low flags with 0xf9 at 0x100639aa or reconstruct mask 2 from a nonzero packet nibble (0x1006672a–0x10066786). 0x10062180–0x1006236b instead clears or sets 0x40000. SuCCLeR clears that same mask at 0x101c548e–0x101c54a9. No new packet format or rest flag was introduced.
* Vtable +0xf8 at 0x1022d5a8 points to 0x10058770, which loads the float at +0x52c. 0x1001e0f5–0x1001e0fe multiplies the turn sign by that value. The controller passed at 0x1005fe7f–0x1005fe85 starts at +0x524. Mode 1 calls 0x100ff7b0 at 0x100ff70c. Beyond ±4 m/s when enabled (zero band otherwise) forward speed sets its +8 sign. Within the band the pedal must be below −0.4 or above +0.4 (0x100ff7bf–0x100ff864, constants 0x10230818/1c). Neutral input preserves the sign. Prediction now uses a separate direction latch. The neutral gearbox test measures predicted X bits 42c80ccc in reverse and 42c7f334 forward.
* AI attack entries write +1 at 0x1002277e, 0x100229e0, 0x10022acd, 0x10022b8d and 0x10022ebc. Reverse handling writes −1 at 0x1002005a and 0x10020452 and restores +1 at 0x1002041f and 0x100205c0. The sim uses its existing recovery timer for this sign. Script writes at 0x1000d81a, packet writes at 0x1006632e/40, other controller modes and exact recovery timing remain outside this change. Pedal physics and gear selection retain their existing rules.

### Which transitions exist

0x1002520f–0x10025259 reads the count at +0xe0, indexes +0xe4 with stride 0x1b0 and calls the predicate. Each of the five records below has **one** event with predicate 0x10022ed0 and ASCII `timeUp`. The remaining event storage is zero. Forced Ram at 0x10248320 has count zero. There are no damage, collision, ammo or range event rows here. The separate +0x8c list dispatches via +0x90 at 0x100252ad–0x100252c3. It includes 0x100205f0 and 0x100208b0 on all five, and 0x10021ee0 except on Flee. These interrupt predicates and the stack pop at 0x10024c89–0x10024cb9 are distinct from the weighted draw at 0x10024cf5.

| Current tactic | Event VA | File offset | MinMax weights for profiles 0–4 | Observed next choice in fixture |
|---|---|---|---|---|
| Ram | 0x1024723c | 0x24723c | 3, 2, 2, 3, 3 | Flee |
| Brave | 0x102495cc | 0x2495cc | 2, 3, 4, 3, 3 | Gunner |
| Gunner | 0x1024a794 | 0x24a794 | 4, 4, 4, 4, 5 | Brave |
| MinMax | 0x1024b95c | 0x24b95c | 1, 1, 1, 1, 2 | Flee |
| Flee | 0x1025007c | 0x25007c | 2, 3, 4, 3, 3 | MinMax |

Event +0x18 holds 6, +0x1c holds IDs 4, 7, 8, 13, 9, 10. Profile weights begin at +0x5c with stride 0x40. The five rows for the first four destinations are (1,2,3,1), (2,2,2,2), (1,1,2,3), (0,1,1,4), (0,0,1,5). Mesh weights are 25,20,15,10,10. These match the prior implementation. The fixture checks unchanged RNG at exact expiry and a draw at the next representable float. It does not model the full interrupt stack.

### Mesh line of sight

Registration at 0x100190d3, 0x10019103 and 0x10019133 selects parent 0x1024ca40 and children 0x1024dc08/0x1024edd0. The parent row at 0x1024cb24 points to 0x1001c070 (`termSrch`). Child predicates include 0x1001c3b0, 0x1001d480 and 0x1001d540 at 0x1024dcec, 0x1024de9c and 0x1024eeb4. The attack drive pointer at 0x1024dc60 is 0x1001d9c0. The evade pointer at 0x1024ee28 is 0x1001d630.

0x1001daf2 initializes +0x16c to zero. At 0x1001d9da the attack child calls 0x10010700. That routine raises both endpoints by 0.8 m (0x1022b654), supplies the shooter and casts in mode 2 at 0x10010771–0x10010785. A miss or first hit on the target succeeds at 0x10010791–0x100107a5. Clear sight requests speed 1000 and the direct bearing, then sets state 1 (0x1001da44–0x1001da70). Obstruction sets state 2 without a new control write on the first pass. Continued obstruction calls 0x1001d630 at 0x1001daa5. Its steering and speed calls include 0x1001d809 and 0x1001d9ab.

The sim now bypasses a stale waypoint with clear sight, holds steering and the previous signed pedal on first obstruction, then uses existing path following. The four-stage wall fixture produced steering bits 3e4ccccd, 3ecccccd, be999999, 3e4ccccd. Static solids approximate the retail object query. Intervening moving vehicles, exact search flags, first-entry control history, the handbrake and the full mesh controller remain approximations. Mesh eligibility still uses previous wheel contacts for +0x170 (0x1001ff86). Escape retains the reflected waypoint approximation. The timer on the simulated parent is a simplification of the search and child handlers.

## Specials and overlapping effects

0x101cb9e9–0x101cb9f5 selects the inventory pointer at +0x58 + 4 × index with age zero. 0x101c4ff3–0x101c5009 rejects elapsed time below 2.5 s (double at 0x10234b20). The timestamp belongs to the selected object. 0x101c5072 stamps **before** decrementing +0x14 and checking underflow at 0x101c5094. The negative path calls 0x101cb710, restores zero and returns false. An empty attempt now locks only that slot. Refilling before expiry cannot bypass it. Other slots can fire immediately. The sim uses countdowns and omits the retail empty-inventory notification.

| Case | DLL branch and evidence | ZFS WDF offsets |
|---|---|---|
| SuCCLeR | 0x101c50e7 tests CAR. 0x101c545c checks +0x16c. 0x101c54e8–0x101c564f selects 14 up and signed 0.25 forward. | 0x8d6b58, 0x8d6f30 |
| Chaff | 0x101c57e5 allocates, 0x101c582a constructs and 0x101c5869 updates the object. | 0x8c7d10, 0x8c8060 |
| Flare | 0x101c59bf–0x101c5af2 uses effect 0x1c. | 0x8cfab8, 0x8cfdf0 |
| Fire-X | 0x101c5afc–0x101c5b6e allocates a new object, calls 0x10186c60 and updates it. | 0x8cc388, 0x8cc640 |
| NO2 | 0x101c5cb0–0x101c5cf6 adds 5 minus age through 0x1007d900. | 0x8d64a8, 0x8d6800 |

**Fire-X instances now expire independently.** Each +0x16c starts at 0.5 (0x10186cd0). 0x10186f77–0x10186fb2 subtracts the step and acts strictly below zero. 0x10079a5d–0x10079a82 removes the matching owner's type-4 burn. An additional slot used 0.125 s later no longer postpones the first discharge. The test reignites the car after the first discharge and verifies the second removes that burn too. Equal deadlines coalesce for burn removal. The public timer still shows the latest discharge. Reset clears the additional timers.

* The ignition delay branch at 0x1007ccba–0x1007cd08 skips the NO2 decrement at 0x1007cd28–0x1007cd70. Engine-off alone does not take that branch. In the overlap fixture a stalled car jumped, deployed both decoys and retained 4.25 seconds of boost after six 0.125 s updates. No global cancellation or shared special timer was found in the five-way dispatch at 0x101c50cd–0x101c50e0 and 0x101c5d43.
* The HaVIK hit checks +0x378 & 0x20 at 0x101af303–0x101af314. The unshielded branch calls +0x194 at 0x101af400. 0x100bf698–0x100bf6b0 tests ignition and calls 0x1007d7e0. Last release checks the remaining count and controller at 0x1005f550–0x1005f5a3. MaGMA calls +0x19c at 0x101b5d09 and creates a 300 m field at 0x101b5d8b without that surge test. This virtual slot differs from the flag word of the same offset. Attachment expiry is strict at 0x101b0bf6–0x101b0c29. Paint sets the local 512-unit splat at 0x1018cc72 and passes eight seconds to +0x1ac at 0x1018cc7c–0x1018cc89. Paint and HaVIK WDFs start at 0x87dbc0 and 0x883660.
* Flame contact and patch ignition check mask 1 at 0x10185ae2–0x10185aee and 0x10061897–0x100618a9. Fire-X does not confer that immunity. The 42 WDF entries inspected include the ten special files above. No Acid-X, Radar-X or Smoke special branch was identified. Acid-X and Radar-X in the overlap test are synthetic extensions. Smoke remains a separate synthetic dropper. No retail cooldown or immunity rule is assigned to these extensions.
* The sim rejects new activations on inactive vehicles before debiting a slot. The wreck fixture verifies this behavior. The five-way dispatch alone does not establish the entire wreck teardown sequence. Pending attachment destruction, remote packet ages and visual effect lifetimes on wrecks remain open. The multi-slot fixture deliberately exceeds the five entries enumerated at 0x101cbac6 and tests interaction in the sim, without claiming a shipped loadout.

## Mission result ordering

1. 0x1000e90b–0x1000e92c checks the pending deadline before any thread runs. A due result calls 0x100f0130. Only global 0x102702a8 equal to 5 admits the verdict, which is copied at 0x100f0144–0x100f014c along with the message at 0x100f0160. 0x100f017e sets +0x2e0 when the object exists.
2. The due path writes 1 to 0x102a7700 at 0x1000e934, immediately followed by the common zero store at 0x1000e93e. Both paths reach 0x1000e948. A null +0x188 ends the pass. Otherwise 0x1000e959–0x1000e994 reads the list head, checks thread +0x10c0 and invokes 0x1000e290. Finished threads are unlinked at 0x1000e9a1–0x1000e9ea. Surviving threads advance via +0x10bc at 0x1000ea49–0x1000ea58.
3. The builtin call at 0x1000e7d0 jumps back at 0x1000e7d5 to 0x1000e2db. The ordinary instruction budget is 1000 (0x1000e2ea). Neither an announcement nor the lock itself ends the walk. The Rust VM now runs the rest of the current thread and the following threads. It still retains finished slots for stable indices.
4. `successAll` writes at 0x1000be41/4d and `failAllObj` at 0x1000c06d–0x1000c081. The last pending write wins, including zero-delay competition within one pass. The next due pass emits exactly one result before script actions. Further announcements can produce feed messages and objective changes, while the committed verdict and deadline stay fixed. The replay runs both orderings, including an opposing announcement on the lock pass and a global write on the next pass. The outer dispatcher at 0x100d916a–0x100d91ab can call the VM again. The length of time a retail host keeps stepping after lock is unverified.

### Live Trip runs

`wave126_trip_progression` starts each retail arena with bots and keeps all threads, globals, camera commands and simulation time running. There are no PC jumps, script patches or forced objective calls. Approaches stage the car eight metres outside a trigger at 18 m/s. Combat stages the shooter and reduces each target to zero armor and one internal HP, then uses normal player commands, projectiles and damage. Coverage is limited to these staged progression runs. Each instruction's ZFS file offset is the listed base + 8 × PC.

| Trip | SLC / instruction base | Active objectives by tick | Announcement / first committed win |
|---|---|---|---|
| t01 | 0x123ea80 / 0x1243d80 | 41 → {1}, 154 → {5}, 664 → {} | 664 / 745 |
| t05 | 0x1385680 / 0x138b224 | 0 → {1}, 155 → {2}, 302 → {}, 303 → {3} | None through tick 399 |
| t08 | 0x1583af0 / 0x158c168 | 40 → {1}, 1751 → {} | 1751 / 1991 |
| t21 | 0x19152d0 / 0x191cc14 | 0 → {1}, 408 → {1,2}, 1519 → {} | 1519 / 1759 |
| t25 | 0x1c6c848 / 0x1c6f610 | 40 → {1}, 227 → {} | 227 / 628 |

* **t01.** Drive through path 19's 25 m gate at PC 5191 (0x124dfb8). PCs 5203/5207 complete 1 and reveal 5. Approach path 20's 40 m test at 5406 (0x124e670), dismount at tick 360 and stage the walker 13 m out at tick 400. Walking through the 10 m test at 5498 (0x124e950) lets 5507 write phase 3. The separate thread checks it at 4679 and announces at 4721 (0x124d108).
* **t05.** Drive through jumpnav's 15 m test at 5841 (0x13968ac). PCs 5847/5852 set globals 87/79. The thread at 4619 completes 1 at 4641 and reveals 2 at 4645. Fire the rocket at tick 220 and machine gun at 300 from 10 m behind wavetwo1 and wavetwo2. Vehicles 4 and 5 die at 225 and 302. The two instances of thread 5808 share global 82. Its value 2 permits success at 5971 (0x1396cbc). The next walk reaches 4664 and reveals 3 at 4672 (0x1394424). This one-pass gap is significant for the host.
* **t08.** EndPath is path 4. The 50 m check at 4649 (0x15952b0) leads to the phase write at 4662. PC 5142 reads global 145. While it equals 3 the test observes global 146 advancing through 1–5 with FOV 60°, 30°, 15°, 60°, 30° (PCs 5163, 5188, 5223, 5412 and 5497). Scripted destruction spans 5248–5372. The camera sequence reaches 5542 (0x1596e98), then yields back to 5552.
* **t21.** The timer at 5136 precedes the second reveal at 5141 (0x1926cbc). Cross Charlie's 40 m gate in the car at 5150 (0x1926d04). The script writes global 74 at 5159 and the other thread checks it at 4873, waits at 4895, sets it to 2 at 4901 and announces at 4917 (0x19265bc).
* **t25.** The live Ronny beacon follows reveal 4677 (0x1c78838). Fire the on-foot handgun at tick 220 from 15 m. Vehicle 2 dies at 227. PC 4538 tests Ronny, 4542 completes 1 and 4546 announces victory (0x1c78420). The test now observes global 18 equal to 3 from PC 4551 (0x1c78448) **in that same pass**.
* **Existing recordings.** The t11 SLC starts at 0x15deda8, instructions at 0x15e45d4. Five prior tests expected a stop immediately after the builtin. Their inputs and outcome checks are unchanged. PCs 4948/4981 now reach returns 4950/4983 (0x15ee084/0x15ee18c). PCs 5042/5115 reach the camera loops yielding at 5062/5135 (0x15ee404/0x15ee64c) back to 5054/5127. The Wave 124 and 125 terminal tests likewise check the return or the exact camera loop.

### Wave 126B host hooks

Use the ordered `SimEvent::MissionResult` for handoff. A `FeedMessage`, a temporarily empty objective set, or the provisional getters alone can give a different answer. Do not add a second countdown. A result may be followed by camera, feed or other script effects in the same event list. Keep the verdict immutable when consuming later events. Hosts using camera callbacks should acknowledge the current transition generation or skip it. Headless progression uses synchronous camera completion. The sim still uses fixed-step float time, so an integer delay can take one extra tick. No client, UI, rendering, audio, server or web changes are included.

## Verification

All Rust commands, Node and headless Chromium ran over SSH on `dave@192.168.1.252` in disposable `i82-builder:latest` containers (image ID `sha256:0e1eb2b5f3e44d663f47fd5b3963e86f6cc422192045ed72292f92fbeac0dcf1`). Mounts were `/tmp/w126a-work`, `/tmp/w126a-target`, `i82-cargo-cache` and read-only `/tmp/i82-build-w17/.game-data/i82`. The mounted ZFS SHA-256 matched the local archive. A checksum rsync dry run reported no differences under `crates/i82-sim`. Local `git diff --check` passed.

| Check | Result |
|---|---|
| `cargo fmt --check -p i82-sim` | Passed |
| `cargo clippy -p i82-sim --all-targets -- -D warnings` | Passed in 6.35 s |
| `cargo test --locked -p i82-sim` | 397 passed, 0 failed, 0 ignored, 0 measured, 0 filtered out in 325.61 s. Zero doctests |
| Debug filters `wave126 wave125_trip wave124_trip` | 9 passed, 388 filtered, 1.53 s |
| Debug filters `t09 t11 t14 t17 wave126_` | 37 passed, 360 filtered, 6.22 s. t11 boarded at tick 6834 after 107.3 m |
| Release filter `wave126_trip_progression` | 1 passed, 396 filtered, 1.21 s. All five printed phase, kill, announcement and lock rows matched debug |

### Ordered replay

The Wave 125 harness added the `126_\w+` alternative to its sorted test selection in `mission/wave78.rs`. The additions are `wave126_direction`, `wave126_empty_special`, `wave126_mesh_visibility`, `wave126_result_walk`, `wave126_special_overlap` and `wave126_tactic_events`. The archive-backed chapter test ran separately on native debug and release.

Native runs used `cargo test --offline --locked -p i82-sim` with the sorted filters, `--nocapture --test-threads=1` and optionally `--release`. Both passed 55 tests with 342 filtered out in 0.01 s each. The disposable harness under `/tmp/w126a-target/verify.sh` exports those same tests from a release wasm32-unknown-unknown cdylib copy. Node 18.20.4 and Chromium 156.0.8078.159 instantiate fresh WASM per test. The initial Chromium export returned no rows because the old direct Base64 conversion could not represent the failure message's em dash. The rerun encodes the unchanged text with `TextEncoder` before Base64 transport.

All three comparisons to debug passed `cmp`. Each LF-terminated stream contains 146 MISSION and 69 DAMAGE lines, **215 rows, 14,016 bytes**, SHA-256 `5fb0b5c7df1a537145298cc2820cb8cefe04e18218780e91afbcb05ebbc250ea`. Removing the 19 new rows also passed `cmp` against Wave 125's 196 rows (SHA-256 `d2c1de8e6b50d7df9f4999c52658ba89e8ec1b997f0c0266b266ca52fbb1bb4c`). This establishes agreement for the emitted fixture rows only.
