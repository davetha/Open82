# Wave 124A · Simulation and Trip audit

Base commit `b2d769f648bf3c345e247ec5311c82f651368c84`. The DLL evidence below comes from static x86 disassembly. The execution results come from the Rust sim. There was no retail process trace.

| Input | SHA-256 |
|---|---|
| `.game-data/re/i82sim.unpacked.dll` | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| `.game-data/i82/i82.zfs` | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |

DLL addresses are VAs. Subtract `0x10000000` for the unpacked file offset. Thus the yaw routine starts at file offset `0x64190`, the MP validator at `0xb6310` and the redirect setter at `0x1aeba0`. Archive offsets below are absolute byte offsets.

## Chassis

### All-skid yaw

- 0x100628e6–0x100628f9 saves body angular velocity via 0x101021f0. Pass two calls 0x10101170 at 0x10062ea4. The linear velocity at +0xc through +0x14 supplies the refreshed speed at +0x3c (0x101011df–0x10101236). The yaw call follows at 0x10062ed5. The sim now takes the post-force speed before the corner-impact correction.
- 0x10064190–0x1006426a requires the local car (0x102edd1c), speed strictly above 8.1 and four wheel skid bytes +0x19a, rear pair then front. At 0x1006426f–0x100642ca the target is π times +0x330. The sim's right turn points toward local −X, so this is −π times the already shaped steering value with no reverse flip. Blend from current body Y with weight 1 for speed ≥ 13.4, otherwise (speed − 8.1) / 5.299999237060547. The four binary32 constants are at 0x1022d328–0x1022d334.
- 0x100642cd–0x10064336 uses the saved Y for the interpolation origin. Snap to the blended goal outside 0 ≤ dt ≤ 0.95 or for absolute delta < 0.005 (binary64 at 0x1022d340). Otherwise add dt times the stored binary32 delta. Commit only a strictly smaller absolute error at 0x10064336–0x10064362. The sim uses wider intermediates at the blend and error comparisons, rounding at the observed stores. This does not emulate the entire x87.

The 35-step Wave 81 ramp endpoint changed from 11.760683 to 11.760111 m/s. The original 0.0001 tolerance remains. Measured peak step, plane error and speed drop were 0.10480881, 0.0000038146973 and 0.882061. This endpoint is a sim regression value.

### Wheel force and contact

| DLL path | Comparison and implementation |
|---|---|
| 0x100645b0–0x100646fa and 0x10064700–0x100648d4 | Both passes form the moment arm from wheel +0x200 less chassis +0x1d4. 0x10064674 and 0x10064853 zero Y when controller +0x2dc exists and its +0x138 byte is set. The sim now follows scripted control, including USER. |
| 0x100cc610–0x100cc791 | Handbrake sets +0x198, +0x199 and +0x19a. For dt > 0.0001 (0x10230038), add damping × (compression − previous) / dt to stiffness × compression. Otherwise add zero. Store previous compression before the load check. Unload at nonpositive force. If compression + signed droop (+0x17c) > upper travel (+0x178), double the load (0x10230048). |
| 0x100cc671, 0x100cc8b2–0x100cc9ab, 0x100cc9c0–0x100cca63 | The angular contribution to wheel velocity uses the full offset before torque projection. The first force pass uses local Y and rear drive. Scripted USER now keeps contact height for slip while projecting the torque arm. |
| 0x100ccb00–0x100ccc58, 0x100ccc70 | Longitudinal grip uses the incoming skid latch, material and max(0, 1 + 7.46268654 × (normal Y − 1)), slope constant 0x40eece54. Brake latch requires speed squared > 1. |
| 0x1006470f–0x10064798, 0x100ccd18–0x100ccde3 | Lateral gains 12 for USER and 1 otherwise. The engine hold branch contributes 0.1 × mass. Handbrake substitutes 1 for service input. Above 1e−5, clamp −input × brake maximum × 0.3 × wheel Z velocity to ±maximum. |
| 0x100cce0e–0x100cced8, 0x100ccf1a–0x100ccffd, 0x100cc005–0x100cc01c | Lateral gain uses grip. Re-read the latch for the limit and friction circle. Rolling coefficient below 1e−5 defaults to 1. The wheel gain is 20 (0x100564c0, 0x100cafea), with another ×20 wet (0x10230054). Wet contact clears skid before counting. |

Limits retained in the explicit solver include the extra 0.35 m compression allowance, ±12 m/s compression rate, 18 times static wheel load, pitch guard, lateral damping cap, idle stabilization and two-rear-wheel parking hold. The DLL brake law alone supplies no static force at zero speed. Projecting only torque on scripted NPCs shifted the T09 bridge and T11 survivor recordings and prevented the recorded T11 CHIP intercept. Their projected slip arm stays in place. Vacant nonplayer cars retain both projections, since removing them produced a −0.002097845 m gap in `wave78_chain_under_leaf`. No convoy, intercept or clearance assertion was loosened.

## AI profiles

0x1000baaa–0x1000bb25 stores the second `setAgg` argument minus one through +0x2dc → +0x1c → word 0. Initialization at 0x100256ea writes 4. Gun skill at +0xc starts at 1 (0x100256fd) and is read separately at 0x1002689b–0x100268b3. The sim now consumes explicit profile indices 0–4 on direct wheeled attack orders. They select tactics without scaling damage or gun accuracy.

0x1000a282–0x1000a413 sets the controller flag. The argument-3 value 2 path at 0x1000a343–0x1000a381 requests a ram. The normal path at 0x1000a38b–0x1000a40e checks +0x170 against −1 for mesh command 3 or terrain command 1. 0x1002501c–0x10025035 registers the table through 0x102a7898. 0x100250c0–0x1002519b totals five rows. 0x100253e0–0x10025513 selects records at +0xe4 with stride 0x1b0, IDs at +0x1c, weights at +0x5c + 0x40 × profile and totals at +0x19c. Draw the full CRT value (0x1020ec40) modulo the sum. Equality advances to the next entry (0x100252f0–0x10025328). Remove a rejected mesh choice and draw again (0x100254da, predicate 0x1001ff80).

| Profile | terrain_attack at 0x10242b1c, IDs 9 / 4 / 7 / 8 / 13 | mesh_attack at 0x10246074, IDs 10 / 4 / 7 / 8 / 13 |
|---:|---|---|
| 0 | 9 / 4 / 9 / 1 / 1 | 59 / 0 / 0 / 1 / 0 |
| 1 | 8 / 2 / 5 / 2 / 1 | 49 / 0 / 0 / 1 / 0 |
| 2 | 7 / 1 / 3 / 3 / 1 | 39 / 0 / 0 / 1 / 0 |
| 3 | 6 / 0 / 2 / 4 / 2 | 29 / 0 / 0 / 1 / 0 |
| 4 | 5 / 0 / 1 / 5 / 2 | 19 / 0 / 0 / 1 / 0 |

The time-up test is strict (0x10022ed0–0x10022f5f). Ram, Brave, Gunner, MinMax and Flee transition rows at 0x1024723c, 0x102495cc, 0x1024a794, 0x1024b95c and 0x1025007c use IDs 4 / 7 / 8 / 13 / 9 / 10. The sim holds a choice for its target and profile. Durations in seconds are Ram 7 (0x10022a89), Brave 8 + draw % 16 (0x1002296d–0x100229a5), Gunner 12 + draw % 12 (0x10022e4d–0x10022e81), MinMax 16 (0x10022b49), mesh 14 + draw % 4 (0x1001ce65–0x1001ce9d) and Flee 0.5 (0x10022610–0x100226c2). Flee keeps tracking only for profile > draw % 4, otherwise clearing the target via 0x100265d0. The existing tactical steering path zeros below dt 0.01, scales angle by 1.8 / (π/4), clamps to ±1 and moves halfway to the command (0x1006a2cf–0x1006a354, 0x10026f90–0x1002701d).

The sim approximates mesh membership with previous wheel support and escape with a reflected waypoint. Other choices share the tactical planner. Per-tactic driving, forced ram, the complete event graph, global CRT call order and default unprofiled attacks remain open. There are no `ais*.cfg` entries among the 1,547 ZFS records inspected. The loose `ais.cfg` and `ais01–03/05–06.cfg` have 16 records each, `ais00.cfg` and `ais04.cfg` seven each. The first five-word tails begin at 0x0a except in `ais04.cfg` at 0x13. The third word reaches 6. No verified mapping to the five aggression rows was found, so roster selection retains its existing behavior.

## Missiles and countermeasures

The 150 m radius is the immediate 0x43160000 at 0x1019224a and 0x101a215f, stored at +0x168 by 0x101ac3bf and 0x101a27cf. Flare scans IRMS at 0x101ac4f1 and chaff scans RDMS at 0x101a2901. Let M be missile position, D the matching field, T the existing target, F missile forward and d² = |D − M|².

| Current +0x1b4 | Callback behavior | Flare / chaff VAs |
|---|---|---|
| Same field | Burst only for d² < 64, then exit the callback either way | 0x101ac644–0x101ac66d / 0x101a2a54–0x101a2a7d |
| Another live target | Burst for d² < 64 before checking direction. Otherwise form (D − T) / √d² | 0x101ac67c–0x101ac7ea / 0x101a2a8c–0x101a2bfa |
| Null | Skip proximity and square root. Form (D − M) / d². Coincidence cannot pass the ordered comparison | 0x101ac676 → 0x101ac7ed / 0x101a2a86 → 0x101a2bfd |
| Direction test reached | Redirect if F dotted with the resulting vector ≥ −0.3 | 0x101ac8e9–0x101ac902 / 0x101a2cf9–0x101a2d12 |

0x101aeba0–0x101aec4d compares identity, releases the old reference, stores +0x1b4 and retains the replacement. 0x101ad347–0x101ad37e clears an invalid object after virtual +4. 0x101ad54c–0x101ad571 clears tracking on a failed virtual +0xac. The tables at 0x10233cf8 and 0x10234990 lead to 0x101b0550 and 0x101c3a60. Non-VHCL targets pass that check. Vehicle checks use +0x98 / +0x9c.

The sim assigns stable per-session decoy IDs. A projectile follows a reference beyond the scan radius and releases it when the decoy disappears. It forgets the displaced vehicle. Each eligible callback sees the target left by its predecessor. Two simultaneous missiles can follow one field. The sim uses deployment order and inclusive XYZ distance ≤ 150 m for new callbacks. The radius is verified, while exact spatial dispatch at tangency, callback order and scheduling against MaGMA remain approximations.

## Multiplayer tracking

- 0x100b6140–0x100b6190 uses strict XZ distance squared < 300². The extended validator at 0x100b6310 checks the network flag at +0x198. Mode 2 at 0x100b6349–0x100b63bd rejects null, self and flag 0x20000000, then range-checks PEDO with no seat at +0x3bc. Mode 3 at 0x100b63d0–0x100b6424 rejects null and flagged targets before range-checking CTFB. Other cases fall through to 0x100b61a0. Mode identification follows 0x10042048/0x1004204d and 0x10043e83/0x10043e95.
- 0x100b6212–0x100b62a3 compares shooter team +0x194 with USER at 0x102edd0c. After identity, presence and wreck checks, a different team can bypass target power and range when the parallel mount entry at +0x38 is nonzero. The index is 1 when selected word +0x70 equals 26 and 0 otherwise (0x100b6278–0x100b6299, mount setup at 0x101cbdd8). Bot acquisition and the firing recheck now share this path. Shooter power, ammo and seeker cone checks remain separate.
- `SimSession::tracking_target_position` accepts `TrackingTarget::Driver` and `TrackingTarget::TroutBase`. It resolves active occupied cars, live local foot state or a remote pedestrian pose, and the fixed base position even when the trout moves. The sim uses a local peer binding for network play, remote pose presence for validity, a nonempty mount string for a populated entry and index 0 for bots without a selected-word record. 0x100b6466 and 0x100b709d use the extended validator. Target cycling and maintenance at 0x100b6cca and 0x100b688d call the basic one. The new query does not add automatic pedestrian or base selection, HUD rendering or a new projectile target type.

## Trip execution

The SLC entries below match the bytes in `i82.zfs`. An instruction's file offset is the listed instruction base plus 8 × zero-based PC. The two terminal PCs are the tested `successAll` and `failAllObj` calls.

| Trip | SLC | Instruction base | OBX | Vehicle records | Music PC / track | FOV request | Success / failure PCs |
|---|---|---|---|---:|---|---|---|
| t04 | 0x1327710 | 0x132c25c | 0x1337630 | 10 | 4189 / 6 | 60° | 4693 / 2731 |
| t07 | 0x14c8460 | 0x14cd270 | 0x14c8310 | 12 | 4244 / 7 | 60° | 5340 / 2809 |
| t12 | 0x15f29a0 | 0x15f9e4c | 0x15f2808 | 24 | 4232 / 3 | none | 5436 / 2809 |
| t16 | 0x164e690 | 0x1656004 | 0x164e4a8 | 22 | 4230 / 8 | 45° | 5410 / 2809 |
| t24 | 0x1b43688 | 0x1b488f4 | 0x1b6b498 | 8 | 4137 / 7 paused | none | 4625 / 2719 |

`wave124_trip_chapters` loads retail terrain, scripts, placements and objectives with bots enabled. It runs 120 fixed steps at throttle 0.3 per chapter. Objective 1 was active except in t24. The t04 beacon followed pedestrian 1 with five actors hidden. In t07, C1, C2 and C3 had profile 2 and objective 4 retained the headlights hint. In t24 a controlled run of thread 4399 with global 35 set to 2 installed the hospital beacon at path 3. Moving USER there cleared it through PC 4419.

For each chapter a clone enters each original terminal block at its CB-empty test, with an empty CB queue. The test checks the result, exact failure text, cleared objectives and beacon, PC after dispatch and absence of a duplicate result next tick. This exercises ten terminal paths in isolation. It does not establish end-to-end playability or retail result delay.

`wave124_t16_square_patrol_and_t03_notify` starts the Bronco4 thread at PC 6173 and checks profile 2 at PC 6187. The 24 `isWithinSqNav` calls are at 6291, 6395, 6443, 6502, 6554 and 6601 plus 0, 8, 16 or 24 for paths 49–52. Each ran with Y offset 300. XZ (49, −49) passed, (50, 0) and (0, −50) failed, giving 72 checks of the strict square at 0x1000cf15–0x1000d044.

### Text and host handoff

The token table at 0x102753e8–0x10275410 distinguishes Objective_Data (3) and Notify_Data (6). 0x1014cb61–0x1014cb84 and 0x1014d050–0x1014d09c use objective count +8, descriptions +0x10 and paired failure strings +0x24. Notifications use separate +0x18, +0x1c and +0x30 fields at 0x1014d0b0–0x1014d0f0. The VM now keeps empty rows and both strings. `failAllObj(delay, row)` selects the second string of that one-based row (0x1000bfd7–0x1000c133). This corrects t11 PC 4948, row 2 in OBX 0x15f2108, as well as the five chapter failures. Success dispatch is at 0x1000bdbc–0x1000bec5.

`setNotify` checks the notification table (0x1000a9d0–0x1000aa5c). None of the 23 OBX entries contains Notify_Data. The additional t03 check at PC 4599 clears an old notification even though objective 1 exists (SLC 0x12ed038, instructions 0x12f486c, OBX 0x13260d8). A synthetic fixture covers a populated notification table.

Wave 124B can read `MissionRuntime::presentation` for `camera_fov_degrees`, `music_track`, `music_paused` and one-based `notification`. Resolve notification text through `MissionRuntime::notification_text()`. Objective and beacon remain available from `SimSession::active_mission_objective()` and `active_mission_beacon()`. `SimEvent::MissionResult` carries the corrected failure string. Rendering, playback, device validity and delayed result presentation are host concerns.

## Verification

All Rust checks and runtime comparisons ran in disposable `i82-builder:latest` containers on `dave@192.168.1.252`. The mounts used `/tmp/w124a-work`, `/tmp/w124a-target`, `i82-cargo-cache` and read-only `/tmp/i82-build-w17/.game-data/i82`. The mounted archive hash matched the local input. A checksum-based rsync dry run reported no differences between the tested and local sim trees.

| Check | Result |
|---|---|
| `cargo fmt --check -p i82-sim` | Passed |
| `cargo clippy -p i82-sim --all-targets -- -D warnings` | Passed in 4.52 s |
| `cargo test --locked -p i82-sim` | 385 passed, 0 failed, 0 ignored, 0 measured, 0 filtered out in 301.59 s. No doctests. |

The serial focused run passed 11 tests in 0.68 s. It included all seven `wave124_*` tests, the five-car benchmark, `wave81_ramp_seam`, `wave45_regen_pad_and_jump_ramp_physics` and `wave51_regen_handbrake_holds_and_contact_requires_reentry`. All five benchmark cars finished without rolling.

| VDF | Peak mph | 0–60 s | Stop m | Peak roll ° |
|---|---:|---:|---:|---:|
| litstock | 83.9 | 1.52 | 26.0 | 8.3 |
| fiastock | 89.8 | 4.02 | 26.8 | 5.8 |
| copstock | 92.3 | 3.72 | 27.8 | 5.5 |
| busstock | 96.8 | 3.60 | 85.6 | 8.3 |
| golstock | 20.5 | n/a | 1.6 | 0.0 |

### Ordered replay

The Wave 123 fixture set gained `wave124_countermeasure_references`, `wave124_objective_rows`, `wave124_skid_and_wheel_torque`, `wave124_tactic_rows` and `wave124_tracking_actors`. The two archive-dependent Trip tests ran natively. The replay harness sorted the 45 fixture names from `mission/wave78.rs`, ran native tests serially and exported the same functions from a disposable copy as a release wasm32-unknown-unknown test library. Node 18.20.4 and headless Chromium 156.0.8078.159 used a fresh WASM instance for each fixture. Only ordered MISSION and DAMAGE lines, each terminated by LF, entered the comparison.

Native debug passed 45 in 0.03 s and release passed 45 in 0.05 s. All four streams matched byte for byte with `cmp`. Each had 119 MISSION and 64 DAMAGE lines, 183 rows and 11,526 bytes. SHA-256 was `0d3e34997043902cd975c240dc54842a4f58172a74c09e1a345dd1d587bc50e4`. This establishes agreement for those fixtures only.
