# Wave 129A · Obstacle probes, evade routes, damage order and Trip endings

Base `9c4e8f0c94ec428a55370bc1868567e5f0344d6c`. I disassembled the unpacked x86 image and decoded the shipped archive entries. All ticks below are zero-based **Rust simulation observations** at 80 Hz. No retail process was run. DLL file offsets equal VA − 0x10000000 in this image. Archive offsets are absolute.

| Retail input | SHA-256 |
|---|---|
| `.game-data/re/i82sim.unpacked.dll` | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| `.game-data/i82/i82.zfs` | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |
| `.game-data/i82/mrm.zfs` | `804bb3006af00f976939c933c591429fb3fb95b411e0c05ac372383b1d12f114` |

## Mode 3

* **Structures.** STF token records 0x1026f39c/0x1026f3c0/0x1026f3cc/0x1026f3fc identify Driveable (6), Breakaway (8), AI_Ignore (10) and Window (12). Dispatch at 0x100b1923 writes +0x248 at 0x100b19b1, +0x24b at 0x100b19ea and +0x250 at 0x100b19fd respectively for the first three. The mode-3 list scan at 0x100eb10b–0x100eb1c7 (file 0xeb10b–0xeb1c7) skips either **Driveable or Breakaway** and excludes CTFB at 0x100eb198. AI_Ignore is a separate field. The port filters by placement for obstacle probes only. Weapon and mode-2 solids retain their previous behavior.
* **Archive check.** Across 494 STF entries in i82.zfs, 39 declare Driveable (including a_49bnkr.stf at 0x1e8918), 124 declare Breakaway (a_49fnc1.stf at 0x1f3f50) and none declare AI_Ignore. All four Window entries also declare Breakaway, including a_mlgwl1.stf at 0x403d80. A window alone therefore cannot be isolated from these examples.
* **Terrain producer.** 0x100e4e8c–0x100e4eb0 takes the low nibble of the final MRM tile word into +0xc0. 0x100e9e9e calls 0x100e5140. Each 32 m tile has four 16 m quadrants. Split bits use index x + 2z, while the flag bytes at +0x24 through +0x27 use 2x + z (0x100e04b0–0x100e05a2). Local sample pairs are (4,4) and (12,12) for a clear bit, (12,4) and (4,12) for a set bit (0x100e5258 and 0x100e5183, constants 0x102302c0–0x102302d8). Normal Y ≤ 0.74 sets 0x40 for the first and 0x20 for the second.
* **Terrain consumer.** 0x100ecb12–0x100ed253 (file 0xecb12–0xed253) casts against the (0,16)–(16,0) diagonal for either bit. 0x100ecbc8 adds both edges to (0,0) for 0x40 and 0x100ecc5f adds both to (16,16) for 0x20. The segment test at 0x100ec780 is projected in XZ, with strictly nearer replacement at 0x100eca1c. In `wave129_probe_edges` the two masks give fractions 0.125 and 0.875. A synthetic steep tile blocks a high ray at 11/14 and the flat tile clears it.

The port reconstructs steep bits on demand from sampled MRM normals. Other flag writers, exact grid traversal, near-parallel tolerances, x87 rounding and the full retail set of collision shapes remain unverified.

## Evade search and cursor

0x1001d30b–0x1001d32d supplies bot and threat triangle IDs (+0x170) to 0x10005960 (file 0x5960). It seeds neighbors via 0x10002940 or, on a triangle with flag 1, 0x10002a30 which requires flag 1 on successors. The step at 0x10002e20–0x10002f33 weights squared XZ distance by 15 without flag 1, otherwise 0.6/0.8/0.9/1 for 0x20/0x10/8/default in priority order. At 0x10003060–0x1000317f the heuristic uses (16777216 − squared XZ distance to threat) × triangle[+4] / 25. The local flag coefficient computed there goes unused. 0x10005af2–0x10005b1c sums cost and heuristic. 0x10003180–0x100031c9 breaks ties by ID.

0x10005b4c/0x10005b69 removes the best candidate **before** 0x10005b71 tests for an empty tree. The last candidate is skipped. 0x10005b7b limits evaluation to 200. 0x10005c1e–0x10005c84 accepts squared centroid distance with Y multiplied by 2.5 strictly above 3600 with flag 2 or 14400 otherwise (0x1022b4d0–0x1022b4dc). 0x10005e28 calls 0x10004f70 to construct the path. On `m01.aim` (ZFS 0x925730, first triangle 0x93b4b6) triangle 0 has one neighbor. `wave129_evade_portals` rejects that evade search, permits the direct route to 1, and finds 16 portals from 1 to 172 with the threat at 1.

0x1001a960–0x1001ac16 (file 0x1a960–0x1ac16) reads XZ pairs A,B at +0x9cf0 with 16-byte stride. Steering uses B + (A − B) × mode coefficient (0.9, 0.7, 0.5, 0.3 at 0x1026bc20). At 0x1001aa90–0x1001ab50 cursor +0xa8 advances repeatedly while `(Bz−Az)x + (Ax−Bx)z + Bx·Az − Ax·Bz ≤ 0`. The port orients shared AIM edges from the preceding centroid, uses modes 1/2 and retains the evade endpoint while following.

The Rust adapter still uses the parsed AIM cost and flags, a heap, the existing attack cost model, a 0.5 s cache and one request endpoint. Retail node allocation failure, path construction, multiple requests, controller timing and floating-point behavior can differ. The 10 m finish and 30 m request wrap coincide at the single endpoint in this adapter.

## Frame order and credit

The unpaused frame at 0x100d8800 (file 0xd8800) visits the shared +0x5c list in insertion order (append at 0x1003a840–0x1003a8be). Virtual +0x38 at 0x100d8c54 precedes physics at 0x100d8e46 → 0x101d5140, then +0x3c at 0x100d8ea7. The VM runs at 0x100d91a4 → 0x1000e8b0. Oil and fire at 0x100d9614/0x100d962d precede 0x100d963f → 0x10078e00 on 0x102be1b0.

* **Mines.** CAR +0x38 at 0x10061030 passes mask 0x4c to 0x10180290 at 0x100616bc. Mine sensors append to 0x1038ff38 at 0x101b6b61–0x101b6c27 and use mask 0x40 at 0x101b744f. The head-first scan at 0x1018033b–0x10180406 uses the inclusive 3D radius check at 0x101801e0. Sensor +0x90 at 0x101b7590–0x101b75f9 checks validity, excludes the laying actor at mine +0x164 and accepts VHCL. It calls 0x101b71a0 immediately, with guarded blast at 0x101b71dc → 0x10083a40. Independently, mine +0x38 at 0x101b70eb–0x101b7116 subtracts dt from +0x16c and fires strictly below zero. The sim scans sensors stably per car before free shots, then merges surviving expired fuses and rounds by local creation ID. With lethal burn and acid pending, contact mine 601 beats slug 600. Outside sensor range, fuse 599 wins and fuse 601 loses (`wave129_mine_order`).
* **Pedestrian.** PEDO vtable 0x1022e9c8 (file 0x22e9c8) has +0x38 = 0x10094fd0 and +0x3c = 0x100959a0. 0x100955b8–0x100955fa checks fire via 0x101a7370 and dispatches death through +0x88 before strip retirement. See collision at 0x10095a0f, ram share at 0x101d010c–0x101d0221 and blast impulse at 0x1007a039. The sim merges direct hits and blasts by event index, applies contacts before VM and handles subsequent status blasts separately. First lethal credit persists. An expiring patch owned by 77 beats a shot from 88 in `wave129_ped_contact`.
* **Status list.** 0x100797e0 takes a free node from +0x1c20 and 0x10079815–0x10079829 prepends it at +0x1c1c. 0x100799d0 matches target +0xc and mask +0x18. 0x10079620 assigns type 2 acid and type 4 fire rates of 500 and 900 per second for 7 s. Refresh at 0x10079688 or 0x100796cb writes only +8, preserving source +0x10 and list position. 0x10078e44/0x10078e67 validate actors before damage. 0x10078e8b tests remaining time against zero (0x1022dac4). Nonpositive entries are removed, positive entries deal a full scaled step at 0x100790d7 before decrement at 0x100790df–0x100790e8. Traversal follows [node] at 0x100790f4.
* **Port.** A session sequence orders active burn and acid newest first across vehicles. Immediate wreck blasts can preempt an older status. A zero remainder retains ownership until the next cleanup pass, including a refresh in that interval. `wave129_status_order` verifies both insertion orders, refresh, half-tick expiry and a blast killing vehicle 1 after vehicle 2 dies, both credited to 88.

Retail interleaves arbitrary objects by creation. The port groups chassis, strips, attachments and pedestrian contacts, then uses local round and mine IDs. It does not reproduce every possible spawn order, contact solver, invalid-actor reference release or other status type. Imported effects without registration history and standalone vehicle ticks can have different ordering. Acid weapon dispatch still uses the existing Lost Features path.

## Seven shipped endings

Each instruction is 8 bytes at PC0 + 8 × PC. These are the decoded `successAll` calls and the observed announcement → single committed `MissionResult`. Braces mark simultaneous objectives, ∅ a cleared set.

| SLC | ZFS entry / PC0 | Instructions | PC / ZFS call | Objective sets | Win ticks |
|---|---|---:|---|---|---|
| a01 | 0x30f30 / 0x34488 | 4337 | 3421 / 0x3af70 | 2 → {1,2} → ∅ → 3 → 4 → 5 → 6 → ∅ | 4709 → 4949 |
| a02 | 0x3ce48 / 0x40090 | 3893 | 3386 / 0x46a60 | 1 → 2 → 3 → 4 → 5 → ∅ | 5271 → 5512 |
| t01 | 0x123ea80 / 0x1243d80 | 5921 | 4721 / 0x124d108 | 1 → 5 → ∅ | 664 → 745 |
| t05 | 0x1385680 / 0x138b224 | 7046 | 5388 / 0x1395a84 | 1 → 2 → ∅ → 3 → ∅ → 4 → 5 → 6 → 7 → 8 → ∅ | 2911 → 2991 |
| t08 | 0x1583af0 / 0x158c168 | 7536 | 5542 / 0x1596e98 | 1 → ∅ | 1751 → 1991 |
| t21 | 0x19152d0 / 0x191cc14 | 6636 | 4917 / 0x19265bc | 1 → {1,2} → ∅ | 1519 → 1759 |
| t25 | 0x1c6c848 / 0x1c6f610 | 4843 | 4546 / 0x1c78420 | 1 → ∅ | 227 → 628 |

`wave126_trip_progression` already asserted the t01, t08, t21 and t25 wins. I reran it and kept its short t05 checkpoint. Six new tests cover a01, a02, the full t05 and three losses. All start with the original threads and use `SimSession::step(FIXED_DT, …)`. The tests stage poses, velocities and inputs, reduce selected targets to one hit and use the simulation's camera/CB timing. The scripts own PCs, globals, timers, objectives and outcomes. This demonstrates reachability with staged encounters. It does not measure unassisted play, AI difficulty or retail wall time.

* **Training.** Board at 1300 in a01, visit paths 3, 4, 2, 6 and 7, then pass checkpoints 8–11 within 30 m and the banner within 10 m three times. PCs 3834/3886/3938 increment global 10. In a02 visit paths 4 and 2 at 4400 and 4800. Actual shots kill Racers 1–3 at 4902, 5022 and 5142. PC 3714 succeeds twice and PC 3881 once. The following increments at PCs 3717 and 3884 feed global 12, ending at three.
* **t01 and t05.** Approach zircon paths 19 and 20, exit at 360 and walk from 400 in t01. The proximity checks succeed at PCs 5191, 5406 and 5498. PC 4717 waits for CB. In t05 clear the two wave cars at 225/302, exit at 400 and operate switch1 at 470 (PCs 6009/6018). Reach path 7 at 650. Shoot gen1–3 on foot at 800/950/1100. After the 30-decisecond waits, PC 6407 (0x1397a5c) increments global 85 to three. Reach path 15 at 1500 (PC 6436), operate switch2 at 1600 (PC 6420), reboard at 1800 and approach gate1. PCs 5355/5359 require 100 m proximity and occupancy. PC 5364 writes phase 8. PC 5383 waits strictly past 120 deciseconds.
* **t08.** Approach endPath within 50 m (PC 4649, 0x15952b0) and observe camera FOVs 60/30/15/60/30. Staying in the mine instead exercises the timed loop at PC 5062 (0x1595f98), global 145 = 4 at PC 5080 and failure at PC 6073 (0x1597f30). **21011 → 21251**, no vehicle death.
* **t21.** Approach Charlie (path 0, PC 5150, 40 m) for victory. Both runs execute setLARS/fireLARS at PCs 5456/5686 (0x1927694/0x1927dc4). Holding the vulnerable car on LarsShot1 (path 9) results in impact and death credited to LARS ID 5 together at 601. PC 6322 tests death. The selected quip uses CB 103 at PC 6416 and failure at PC 6421 (0x19294bc). **601 → 1082**, “Sizzle...”.
* **t25.** Fire the handgun at Ronny at 220. Death at 227 satisfies PC 4538 and PC 4551 selects phase 3. A separate 14 m fall starting at 200 kills USER at 334 without an attacker. The thread at 2731 tests death at 2734 and waits for CB before PC 2809 (0x1c74dd8). **462 → 703**, “Elvis has left the building...”.

A separate diagnostic build logged executed builtins and true predicates in the seven scripts. Its 11 Trip rows matched the uninstrumented debug run, including the short t05 checkpoint. No additional VM opcode or LARS fix was required for these chains. Two prior scenarios needed updated staging. In t11 the CHIP still connects, but immediate exit exposes USER to lethal incoming fire before the VM. Exit now waits until 3750 and preserves ejection, walking and replacement. In t24 the second shot can now connect. Retaining blockG2's ordinary health and placing it 90 m from path 3 at 1120 keeps the nearest-enemy branch at PC 4427, with one kill and a win at 1812 → 2052.

## Wave 129B host hooks

Keep stepping through camera and CB waits and empty objective sets. Consume one committed `MissionResult` with its quip. Preserve simultaneous objectives, interaction edges, foot controls, boarding and attacker IDs. Distinguish LARS firing from impact and let simulation events own the damage. No new host API is required.

## Verification

All Rust formatting, compilation, tests and WASM execution used 48-CPU `i82-builder:latest` Docker containers on `dave@192.168.1.252`, workspace `/tmp/i82-build-w129a`, registry and target volumes `i82-cargo-cache` and `i82-target-cache`. The read-only mount from `/tmp/i82-build-w17/.game-data/i82` matched both archive hashes. A shared-cache run reused an old test executable. The results below use a fresh target directory under `target/129/clean`. The sim sources matched the checkout by checksum. Local `git diff --check` passed.

* `cargo fmt -p i82-sim --check` and `cargo clippy -p i82-sim --all-targets -- -D warnings` passed.
* `cargo test -p i82-sim` passed **422 tests in 336.53 s** with zero failures, ignored, measured or filtered tests and zero doctests. This includes the revised t11 and t24 runs.
* The Wave 128 selection of 69 tests plus `wave126_trip_progression` and all 11 `wave129_*` tests gave **81 passes** each on native debug and release. The locked offline tests used `--nocapture --test-threads=1` and took 12.20 and 15.62 s respectively.
* A disposable cdylib exported the same 81 tests with `cargo rustc --target wasm32-unknown-unknown --lib -- --cfg test` in debug and release. Node 18.20.4 instantiated each test separately in native test order. A memory VFS supplied the mounted i82.zfs, mrm.zfs, DLevel and AIS files. The loader and print adapter are harness-only.
* All three `cmp` comparisons to native debug passed. Each LF-terminated output contained **276 ordered rows, 17,982 bytes** (173 MISSION, 83 DAMAGE, 19 Trip rows and one t06 loss). SHA-256 `1a3648585e40fd166eb452ea470f6b49b7595a41134a30f66e72e7fc29a62904`. Equality covers emitted rows and fixture assertions only. The Trip row count includes duplicate chapters, a checkpoint and losses.
