# Wave 138A · Police sirens, weather and interactive structures

Base `2a6a10496f02778d8f3ecad6af03cf9d061f52cb`. This is a static audit of the supplied unpacked x86 DLL and retail data. The tests exercise the port. No retail process was instrumented.

The siren shares the starter clock, and its output changes immediately even on a timed transition. A pedestrian spends the interaction delay on a miss. Retriggering an animated gate starts playback at the opposite endpoint. The weather reads traced below affect particles and sound. I found no direct global grip, sight or gate-crush rule to port. The original 362 main and 13 supplemental rows are unchanged.

## Evidence conventions

| Supplied input under .game-data | SHA-256 |
|---|---|
| re/i82sim.unpacked.dll | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| i82/i82.zfs | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |
| i82/mrm.zfs | `804bb3006af00f976939c933c591429fb3fb95b411e0c05ac372383b1d12f114` |

All addresses, field offsets and token IDs below are hexadecimal unless specified. **Each eight-digit PE address gives both VA and file offset**. Remove the leading `10` for the exact six-digit file offset, including both ends of ranges. For example `1007c630–1007c6f2` maps to `07c630–07c6f2`. Section VA/file pairs are .text 10001000/001000, .rdata 1022b000/22b000 and .data 10240000/240000. A leading + denotes an object or table displacement. ZFS positions are absolute archive byte offsets. The appendix identifies the actual payloads, including the paired terrain inputs.

## Siren, ignition and passenger changes

Engine is CAR+3b4. Engine+68 is ignition, +6a the remembered request, +6b the active output, +6c a separate sound inhibit, +f0 the shared countdown and +f4 the sound handle. CAR+a0d is held input, +a0e the manual switch and +838 the light-bar capability. Keep these bits separate.

* **Initialization.** 1007c43c–1007c45e clears handle and siren bytes, 1007c52b clears ignition. 10057176–10057183 initializes the input latches. 10057a06–10057a38 and 10057d9a–10057dcc set +838/+a0e on lamp nodes (1026ccdc, 1026ccd4). The police CDF has the siren token at archive 72d27d and the SBX contains CLGTB at 724cfd and CLGTR at 724d5c. Examples are T12 cop1 at 162571e and T23 Roadblock1 at 1b314e3, using t12fuzzrun and t12fuzz respectively.
* **Installation.** 1005ea38–1005ea6e calls 1007c580–1007c5cc for siren.wav (1026d744), requests (off, immediate), then (on, immediate) on local identity equality with 102edd1c. See also 100d5e38–100d5e67 and 100d7414–100d743a for VHCL requests. The port assumes an occupied local police spawn has finished initialization. It uses CDF capability as a proxy for both valid lamp nodes and successful sound load. Exact retail load order and missing audio behavior are unverified.
* **Input.** Ignition is sampled at 1005fd5d–1005fd6b before horn bank +38, virtual slot +14, at 10060632–100606a9. Only the rising edge flips +a0e and requests its value immediately. Release clears +a0d at 100606ef. Without +838 the ordinary horn follows 100606ae–100606e7. The DLL can flip the internal bit even on an unequipped car. The sim limits driver siren state to equipped cars and leaves the ordinary horn to the host. Network packing at 10067351–10067380 and receipt at 10066628–100666d7 concern the manual switch. Script setSiren at 1000d4c1–1000d4db requests a timed transition independently.
* **Request.** 1007c630–1007c668 always stores +6a. With ignition off it clears +6b and leaves +f0 alone. With ignition on it calls 1007c670–1007c6f8, which returns early without +f4. The following table applies after that guard. All successful paths write +6b at 1007c6f2.

| Mode | Transition | New +f0 in seconds | Evidence |
|---|---|---:|---|
| Timed | Off → on | 0.5 | 1007c6ae |
| Timed | On → off | 1.0 | 1007c6d3 |
| Timed | Already equal | unchanged | 1007c685–1007c6dd |
| Immediate | Any, including equal | 0 | 1007c6e2 |

**Order matters.** 1007d7e7–1007d7fd rejects a starter toggle while +f0 is nonzero. Failure writes 3 seconds at 1007d85f. Success sets ignition at 1007d89e and 1 second at 1007d8b1. Shutdown follows 1007d8c0. With no driver the engine retries shutdown at 1007cbcd–1007cc02. 1007cc5a–1007cc79 switches active output off while retaining the request. 1007cc7e–1007ccae restores requested output on a running engine, replacing a successful 1-second crank with 0.5 seconds. A manual edge can clear the successful crank. A failed start leaves ignition off, so the horn cannot clear the failure timer. 1007ccba–1007cd08 decrements after reconciliation and skips the expiry update too. At the port's 80 Hz, repeated f32 subtraction consumes 41, 81 and 240 updates for 0.5, 1 and 3 seconds.

**Transfers.** 10060799–100607d0 invokes shutdown for a running car. PEDO state 20 tests USER at 10099f06–10099f17 and saves prior-occupant equality at 10099f20–10099f43 before 1009a006 (+174) installs the driver. Attachment at 100be741–100be764 also tests the driver through PEDO table 1022e9c8 +11c → 10091690 (+33c). A nonzero result triggers its own timed on request at 100be764. USER requests timed on at 1009a06b before 1009a070–1009a086 forwards the saved equality to 1007c5e0–1007c625. This wrapper rejects +37c or an already running engine, then calls 1007d7e0 for an eligible start. Boarding while the off timer remains can leave the car stopped. There is no queued start in the traced path. The sim models the ordinary USER handoff. Alternate driver classes, exact same-frame removal and all network ordering remain unverified.

**Presentation.** 1007cc0b–1007cc56 counts down +6c independently. 1007d233–1007d264 tests +6b and +6c for the loop (callers 1006137d, 100616ae). Lamps check wreck state, +838 and CAR+41f (= 3b4 + 6b) at 1006a8de–1006a928. Phase advances by 7.85 × dt and wraps at 6.28 at 1006a9ef–1006aa6c (1022d414, 1022d418). The sim exposes active state, suppressing wrecks. The separate sound inhibit, lamp phase and sound device remain host work.

## Weather dispatch and all direct global references

| MSA Weather_ suffix | Token record / string | Kind push / constructor call | Shipped keyword positions in i82.zfs |
|---|---|---|---|
| Raining | 1026f9f4 / 1026fd08 | 1 at 100d20da / 100d20e2 | none |
| Thunderstorm | 1026fa00 / 1026fcf0 | 2 at 100d2212 / 100d221a | M07 d57865, M15 f6b406, T14 162cc38 |
| Snowing | 1026fa0c / 1026fce0 | 3 at 100d234a / 100d2352 | M13 e8c877, T12 160763d |
| Windy | 1026fa18 / 1026fcd0 | 4 at 100d2482 / 100d248a | none |
| Bugs | 1026fa24 / 1026fcc0 | 5 at 100d25ba / 100d25c2 | none |

Tokens 37–3b feed 100c9500. 100c9532–100c956b initializes +f8 kind, +fc storm clock (13 seconds), +f4 first update and zeroes +100/+108. 100c97cf–100c9916 initializes particle type 0 for snow and 1 for rain/storm. 100c991b–100c9a7d handles lightning and thunder timing. 100c9a83–100c9c86 spends two screen-coordinate draws per type-40 emission for non-snow weather, with period 0.7/speed for rain and 1/speed otherwise. 100c9c8b–100c9d78 adds dt × (draw % 1000 − 500) × 0.002 × 0.5 to heading and writes 1.5 × (sin, 0, cos). Windy and Bugs share this update. The sim preserves the existing first-update and RNG order. Exact retail RNG interleaving with unrelated actors is unverified.

**Rain effects.** All direct little-endian operands for 102ee144 occur at file 0c9577, 0c958e, 0cba60, 0cba90, 0cbaae, 0d060a, 0d6984. 100c9575–100c958e selects rain/storm only. 100d0608 resets it. See envrain2.wav and bthunder.wav at 1026f754/1026f744, setup at 100c959d–100c95e1 and 100c966f–100c96c7, and the ambient sound branch at 100d6982–100d6a18. Wheel dispatch at 100cb9de–100cba55 uses +170 → +3c (100cbe48, 100cbe24). Cases 4, 2, 3 at 100cba5e, 100cba8e, 100cbaac select spray 21, 1f, 1e in place of the dry effects. Follow the particle calls at 100cbbb5, 100cbbf2 and 100cbcb1.

**Physical surfaces and AI.** Water checks at 100cb45b and 100cb4c4–100cb4ef require tile bit 800 and tire height below 102ee4c8. The traced traction and rolling paths (100ccb90–100cccad, 100ccf50–100cd006) and AI target/sight paths (10024ab0–10024b2d, 100265d0–10026681, 10026845–100268d7) have no direct weather multiplier. Keep terrain materials, immersion, visibility and AI selection independent of rain or snow. No change to vehicle grip, weapons or AI was warranted. Indirect paths through scripts, authored materials or aliased pointers cannot be excluded by direct reference scans.

**Wind.** The complete direct operand inventory below uses PE file offsets of the embedded addresses. The first consumer tests particle +34 mask 20 and offsets position at 1019510c–101951ae. The second is the type-1 path at 10196b26–10196bdd. The vector does not accelerate the owner.

| Component VA | Clear | Write | Particle position | Type 1 |
|---|---|---|---|---|
| X 103a6c38 | 18d215 | 0c9d68 | 19513a | 196bdd |
| Y 103a6c3c | 18d21d | 0c9d71 | 19512b | 196bcb |
| Z 103a6c40 | 18d226 | 0c9d79 | 19511c | 196bb9 |

The particle initialization dispatch at 1018eb60–1018eb82 uses table 10193fce. Distinguish the particle's own motion from a projectile or damage query.

| Effect | Evidence | Sim decision |
|---|---|---|
| Flare | Type 1c, flags 041a3227 at 10192001 | Keep wind × dt on the decoy position only |
| Chaff | Separate deployment 101a2288–101a22c1 | No vector term on chaff decoy |
| Paint | 101bb9ee–101bb9f6, type 1b, 0002e387 at 10191a46 | No drift |
| Smoke | 101c1dec–101c1df4, type 6, 0002c3a1 at 1018f7f7 | Drift visual particles only |
| Acid | Owner 101a5f3a–101a60f8, emission 101a628e–101a6296, type 5, 0002c3af at 1018f558 | Drift visual particles only |
| Flame | Jet 10185455–101859da | No wind on the damage tip |
| Mortar | 101b7707–101b775f | Preserve ballistic arc |
| Rockets | Fire-Rite 101c3c0b–101c3cce, seekers 101ad080–101ad176 and 101ad576–101ae728 | Preserve launch and steering |

The last three rows describe the traced gameplay updates. Secondary sparks and trails need their own particle masks. The archive has no gdsmoke.wdf or gacthro.wdf. Synthetic slots exercise the corresponding paths.

## Interactive objects and structure flags

### Retail inventory

The 34 MSA files contain 12,038 ordinary Object_Header blocks, 335 separate Light_Object_Header blocks and 33 User_Header blocks. Token pointers 1026fa6c–1026fa90 identify Sticky_Sound, User_Header, Object_Header and Light_Object_Header (41–44). Driver_Cash and Cash are 48/49 at 1026faf0/1026fafc. All ordinary placements carry Transform, File, Driver, Driver_ID, Name and Team. The only additional fields found were 517 Cash, 315 Driver_Cash and a single bare Sticky_Sound for littled.wav at (0, 0, 35). Examples in archive order are A01 005ca8, A02 05953f, T01 12dc10b and T05 1385621. Cash belongs to mission state and the sticky sound to audio. None of the 140 interactive placements has extra fields.

Of 494 STF entries, 13 declare Gate_Object and one Switch_Object. Of the 108 gate placements, 100 have animated geometry. Eight a_mldpt3 buildings in M03, M14 and T05 have no moving leaf. They now have private script state and keep their solid geometry. M03 and M14 name one jumpshop (a5eb20, e92dca). The A01 garage is at 0129ea and Gate1 at 01322a. Both driveable gate types, aaedrjp1 and a_mldpd1, keep static support when the leaf opens. All placed gates declare BSP_Collision. No placed gate or switch declares Destructible. The unplaced a_strge2 uses the same model as a_strge1, explicitly sets Destructible and has 25,000 HP. The 32 switches use aastsw00. T16 duplicates InSwitch3 at 1682ef7/1683639 and InSwitch4 at 1682ffb/1683533. Retail lookup order for duplicate names is unverified.

Of 382 distinct STF names referenced by ordinary placements, aagyrpt2 is the only one with Trigger_Radius (3.0, example M01 92347d). The PEDO regen test at 1009f3f7–1009f4cd uses H_REGEN (1026f190). There is no new placement-level trigger flag here. The singular Explosion in a_swpwr2 and a_swpwr3 differs from the parser token Explodes. Acceptance as an alias is unverified.

### State, animation and collision

* **Class and commands.** GATE and SWCH initialize +298 to zero at 10086bf8 and 100b4908. Type tests at 10086c89–10086ca3 and 100b4999–100b49b3 also recognize STRU. Script triggerGate at 1000d1dc → 10011570–100115d3 passes the inverse state to GATE (100115ab → 10087770–100877b1) or calls SWCH (100115ce → 100b5480–100b54ce), which XORs its own bit. isOpen at 1000d215 → 100115e0–10011632 reads that bit immediately. Serialization paths are 100877c0–10087876 and 100b54d0–100b5565.
* **Retrigger.** Both handlers play clip 0 with flags 0 forward or 8 reverse. 1010e180–1010e20a calls virtual +8 at 1010e1af. Both 10231198 +8 and 10231158 +8 resolve to 1012da70. 1010e18a skips a missing animator and 1012da85–1012daca checks clip validity. For a valid clip 1012dafe–1012db28 reloads playback position +14 from clip +4 or +8 according to flag 8 in +1c on each dispatch. The port resets normalized progress to 0 opening or 1 closing before advancing. Triggering clears the legacy hold timer. No automatic close, obstruction reopen, proximity hold or switch-specific countdown was found.
* **Update and contacts.** Comparing all 69 pointers at offsets 0 through +110 of GATE 1022e2a0 and SWCH 1022f578 against STRU 1022f448 gives differences at 0, +14, +38, +3c, +64, +68, +88 and +90 only. Updates at 10087670–100876a8 and 100b5380–100b53b8 call 100485c0 if +144 is set and 1007f530–1007f59c for the +13c animator (slot +c) and child. The +3c methods at 100876b0 and 100b53c0 return immediately. I found no dedicated crush damage, actor test or reversal in these handlers. Shared contacts can still block or damage actors.
* **Damage.** Both classes call structure initialization/loading at 10086be9/100b48f9 and 10086d73/100b4a83. The +1a4 guard is tested at 100791b1. The damage path 100794ed–10079565 rounds using 10274c88 and calls +8c (1002e820–1002e87b) to subtract health. Special +88 handlers 100876c0–10087766 and 100b53d0–100b5476 check +19c mask 20000000, look up the animation frame (1026eb58, 1013a8a0, +204), attach and play if present and mark death. They do not toggle +298. The port disables the broken prop's colliders permanently across gate transitions. Exact death visuals and exceptions for special attackers are unverified.

**Correction to Wave 109.** The STRU records start at 1026f378 with stride 12 bytes (pointer, token, zero). Destructible is token 4 at 1026f3d8 pointing to 1026f45c. 100b0512 initializes +1a4 to one and 100b193f–100b194b clears it for Destructible. Token 5 Hit_Points calls 100b30e0 at 100b1955–100b197a. 100b197f–100b19fd implements the remaining flags below. In particular +250 belongs to AI_Ignore.

| Token | Name | Field |
|---|---|---|
| 6 | Driveable | +248 |
| 7 | BSP_Collision | +249 |
| 8 | Breakaway | +24b |
| 9 | No_Lightmaps | clear +253 |
| a | AI_Ignore | +250 |
| b | Explodes | +251 |
| c | Window | +252 |

**Contact approximation.** The sim still switches the moving leaf's collision at normalized progress ≤ 0.40 and uses ordinary car collision and pedestrian blocking/sweep handling. Static geometry stays active. The threshold, exact per-frame transformed BSP, clipping, pinning and resulting impact damage have no verified retail equivalence. No arbitrary crush impulse or automatic reopen was added.

### Script evidence

The common A01 bytecode checks isOpen for one argument at 037e58, triggers a second at 037e70, checks the first again at 037e98 and invokes triggerGate again at 037eb8 on a negated test. T23 checks one argument at 1943d78 and toggles another at 1943d90. Its reverse path at 1943e40–1943e90 checks the opposite state and a counter against 6 before a second explicit toggle. This is evidence for script-controlled transitions. It does not imply an intrinsic six-second gate timer. T12 setSiren at 1606abc uses true. T23 passes true at 1945e80 and false at 1945ef0. The appendix counts actual call instructions separately from command declarations.

### Interaction retry

The input gate at 10094ef4–10094f3a leads to 100951fa → 1009a4a0 with argument 0. A PEDO +2d8 timer above 0.001 blocks interaction (1022e904). 1009a4e6 stores 0.2 seconds (3e4ccccd) **before** the VHCL test at 1009a56b–1009a5a2 and SWCH test at 1009a66c–1009a79e. A miss consumes the same interval. The switch requires squared 3D distance < 4 and forward-axis dot product < −0.5 (1022e928, 1022e974). It selects PEDO state 1b if already on or 1a otherwise, then calls the toggle. Script triggerGate bypasses this actor timer.

Attachment at 100be7a2–100be7af puts 0.5 seconds on the car and zero on the pedestrian. Exit saves the driver at 100be7ff–100be805 and reverses the timers at 100be969–100be976. 10060720–1006078a tests the vehicle delay (1022d2c0) and speed strictly below 10. The common update at 10049ec0–10049f21 subtracts dt and clamps to zero after input (100955b3, 100be0d7). Consequently repeated local commands retry after 16 or 40 fixed steps. The port tracks the current local actor. Forced host placement bypasses the ordinary exit lock. VM enterVehicle (100117af, argument 1) and independent NPC clocks remain separate in the port. The sim checks switches before cars, whereas the DLL walks a shared list. Priority for overlapping eligible objects is unverified.

## Wave 138B host hooks

1. Forward held keyboard, controller and web horn input through `PlayerCommand.vehicle.horn`, including release. Remove the independent client siren toggle at i82-client/src/lib.rs lines 3791–3798. Keep ordinary horn playback for non-police cars. Send the ordinary interact command on each intended attempt. The simulation owns the retry clock.
2. Use `VehicleState::siren_active()` for the positional loop and lamps. Replace client latch/request combinations near lines 5109–5120, 5226, 5369 and 8488. Update the peer regression near 13909. Stop the loop on loss of active state and vehicle replacement. Use `siren_switch()` for the manual switch and `siren_on` for the request. For the local HUD, `SimSession::player_siren()` returns `SirenState { requested, active, switch }` with all flags off on foot and in civilian cars. This keeps the existing HudSnapshot layout intact. Feed the web loop at web/app.js line 461 through the active-state volume in the client audio snapshot at line 5167. A positive `ignition_delay` alone cannot identify a crank or silence the siren.
3. Update snapshot send/receive near lines 1077, 11297, 11650 and 11672. The current single flag mixes local state and request. Preserve switch, request, active output and shared countdown separately when reconciling peers. Version the format if extending it.
4. Use `SimWorld::rain_effects()` for spray and rain ambience and `SimSession::particle_wind()` for wind-sensitive visual particles. Flare positions already include drift. Keep lightning, camera particles, smoke and acid visuals out of gameplay RNG.
5. Animate only the moving nodes in `world.gates` from `open_progress`. Honor endpoint resets on reversal and preserve static malls and ramps. Use `is_open` for logical state and consume `SimEvent::GateSound` once per emitted event. Exact switch clip presentation and obstruction contacts still need retail capture.

## Verification

All Rust, WASM and Node work ran in the remote 48-core Docker builder on dave@192.168.1.252, image `i82-builder:latest`, Rust 1.97.1 and Node 18.20.4. The sorted SHA-256 file manifest for crates/i82-sim matched locally and in the container at `69ad0cd6797f50abcc5965b2094563d3f7dd694c3549ca7a74fd20623ba8ce2f`. The mounted archive hashes matched the inputs above.

* `cargo fmt -p i82-sim --check` passed.
* `cargo clippy -p i82-sim --all-targets -- -D warnings` passed.
* `cargo test -p i82-sim` passed **462 tests, 0 failed, 0 ignored** in 268.93 seconds.
* Native debug and release used locked serial test runs with captured output. The temporary target-directory WASM harness extended Wave 137's VFS imports, row emitter and test exports. Both profiles used `cargo rustc -p i82-sim --locked --lib --target wasm32-unknown-unknown -- --cfg test` with `--release` before the separator for release. Node used a fresh instance per fixture and reassembled batches in native order. The harness checked assertions and emitted lines beginning MISSION, DAMAGE, Trip or t06. It does not compare complete memory images or retail process output.

Native release, WASM debug and WASM release each matched native debug by `cmp` for both sets. Filtering only the new w138 rows out of the main stream restored Wave 137's byte sequence exactly. The supplemental set also matched Wave 137 by `cmp`.

| Set | Rows | Bytes | SHA-256 in all four runtimes |
|---|---:|---:|---|
| 131 main fixtures | 378 | 24329 | `4dceb87cefeac112f78399bdb4da7d5291f7b9ef25c42719cc9debe48a8155c1` |
| Five Wave 138 fixtures alone | 16 | 911 | `4a65ac49a062df6c603d5a7a9e2b2ad1da7495c24ef42386041388393fcc8004` |
| 126 original fixtures | 362 | 23418 | `8d0e737fea110994151d6f5f501352f0b9667e17bd42f2eafef11d81b4ea9262` |
| Six supplemental fixtures | 13 | 389 | `f810477a86d5af73225782f512d3a3f5c15e4cfb4fed8e75ce3b41b7a5cb35f1` |

The five new replays are `wave138_siren_edges`, `wave138_siren_reboard`, `wave138_switch_retry`, `wave138_gate_retrigger` and `wave138_weather_flight`. The native corpus test `wave138_retail_gate_inventory_and_destruction` loads all placements, adds the unplaced garage, applies 24,999 damage followed by 1 and checks that toggling cannot revive its collider. The existing Wave 107 flare wind and Wave 46 ramp tests still pass.

Older interaction tests now wait through the relevant interval or assert rejection during it. In staged T17 takeover, tire-contact and driver-damage fixtures, only the local interaction clock advances between synthetic transfers. This preserves the original VM, contact and damage sampling times and assertions. No campaign recording was rewritten.

## Payload appendix

ZFS3 fields are little-endian. Read block capacity at decimal byte 12, first directory pointer at 24, then each block's next pointer followed by 36-byte entries. The first 16 bytes name the entry. Offsets +10 and +18 hold payload start and length. Hash exactly that slice without padding or text conversion. In the tables, starts are absolute hexadecimal offsets and sizes are decimal bytes. MSA, SLC, STF, SBX, CDF, VDF and WDF come from i82.zfs. MRM comes from mrm.zfs. Terrain hashes identify simulation inputs and do not establish weather behavior.

### Complete level inventory

| Level | Ordinary objects | Gates | Switches | MSA start / bytes | MSA SHA-256 | MRM start / bytes | MRM SHA-256 |
|---|---:|---:|---:|---|---|---|---|
| a01 | 682 | 2 | 0 | 001010 / 196377 | `0b24a1e1356e203dd3365774cb51d868c5fd78113dd1c761cfda93c5dc84c30d` | 000e30 / 3006395 | `b36dc9e87c26043c824c9ec4fff04eb882d2b63295cbe1c606985b72e3af0e78` |
| a02 | 537 | 2 | 0 | 047bf8 / 159025 | `7e415d0cd8fe9c9fa5e8cf59194037903acc74d2dc9e74b30c921926c362b1eb` | 2dedf0 / 3006323 | `81fc7989cac294c5974a94971cd79fbc4f52a289b42c475ba01005999a1f7452` |
| m01 | 336 | 3 | 0 | 90f550 / 90588 | `106cdc0984f40bce62b79fd4fdf90cd2e0f6b83fa87f757c13a723af3ee5fadb` | 5bcd68 / 3004758 | `197bace3f07e35d760bcf1441ff530e4432ba986380d06761186c0ef342f565e` |
| m02 | 414 | 0 | 0 | a42058 / 113930 | `b56212527238f5a9dae88735a05f83368e53ce525f65eecb6f8d125535fadc9a` | 89a6c0 / 2993377 | `9f4a87f764b2f0ebf1da4d308b537b1e5913924ace1b4d5d73315b94dd60b0ba` |
| m03 | 746 | 15 | 0 | a5e000 / 195205 | `0dcef06628385d227b10e3922ed0a3c0b35361bde4b93cb86e91ab6b44406dcc` | b753a8 / 2989540 | `a612862e43bb173f095730975f2ed01a1ff0365c6f6681ea1468121bb5d13464` |
| m04 | 441 | 2 | 2 | b41200 / 149625 | `1c790de1f059c16595459a15583d94ca0819b1812071bf3ed81fa9d432e766f7` | e4f190 / 2998800 | `d1fe646d58ba08498ad9014154ff3b3d2f2c54468822ddac3a63ad63099be3c1` |
| m05 | 211 | 0 | 0 | c65d10 / 68165 | `213ff8ea4b44e6fb0909b1686018be91d604fad2bc3b9d06e62ce54c6c66898d` | 112b3a8 / 2986532 | `e6f8a6e14a35da98ee72f80ebc65dcb75c305396cbbb7685b4580e25eadce128` |
| m06 | 176 | 0 | 0 | ced778 / 51946 | `27c969a9f796c8d2a22368b424c45acb24fe20b33d593d0cf299541f06317d4b` | 14045d0 / 2991319 | `6e56a0e98c3794a06ccd4d2d783d01e5cc96a8bd3b8a343f52a4f85640c34a4d` |
| m07 | 113 | 0 | 0 | d57498 / 31766 | `dca2ebbe334db9c840ff1d38a40f1e4fc0f889e9b9d579a4dadcc2a9b2f5b41d` | 16deaa8 / 2987300 | `fcb5c5008ad2fbe8e71fdad675fb0242d05b64e730adf17572d2e1609e94ea12` |
| m08 | 254 | 0 | 1 | d5f130 / 69726 | `379005c9ab602057248454cd63347c9c43abfcb35c62aa05d9a1cc6e7df9796d` | 1c79570 / 2993624 | `894f33bce9739755fbc088e7a10c64e8dcf26087887b401ed59427f760f2c1f8` |
| m09 | 61 | 2 | 0 | d70290 / 51353 | `a0ebd405c8494381745ca03c50dfea745450879b7f4c33f206c560ec4dbc0978` | 1f54350 / 2992748 | `6c9ca3da375f0d9201cfb3bed127773671d1cca0804fa8b8a16c5bdb73db9677` |
| m10 | 41 | 0 | 0 | d905f0 / 14396 | `68c6cb1b57ee2b092e21688e5ca79efdb74a561fd6af0473fd61f182758f96a7` | 222edc0 / 2988606 | `5a5dd1de4f28f5449ae89d4de5dded3fbfc331e18d700e52095c8b114fe25d0a` |
| m11 | 97 | 0 | 0 | d94cc8 / 33341 | `580ed11f8b9a5483b0aebf8462c303d604dc2e68f51675c1e5276b6d4776092d` | 2508800 / 2985892 | `4273ffc292f1b948d1ef5482b90a7b063863ec4ce05b67f90c0054785e415c32` |
| m12 | 208 | 6 | 0 | d9cf88 / 57236 | `b5183a2408fe02501a85f089052dd57e6417fa297cceb3d42588ad5a84ea8227` | 27e17a8 / 3011724 | `99ebcd53d5e3ada0ca9168d7f3fed0c5bbf312408097c8f7ee0825d8aeb09204` |
| m13 | 64 | 0 | 0 | e8c4b0 / 23927 | `b237a7950bb2b5e49263c0ccb0a34619b1b11df877ce01ddae6a07566f8b7ed5` | 2ac0c38 / 2990541 | `c7a34215f11251ef552e4350223e200fd5edf342de728560618faa17ae26931e` |
| m14 | 715 | 15 | 0 | e922a8 / 187227 | `f8ce90e51ba9429d33dcfa3a17e4096586dd017aac52218a77d02c2e77dfdc64` | 2d9ae08 / 2989540 | `ff4142993e81f5c27b6e1636dee5c69be481390fa242f1e6976fc1b3fb0c1cb5` |
| m15 | 114 | 0 | 0 | f6b038 / 32021 | `38bc88d1357f5b69bef82097bf5f02077fb0b750c91f8bc9f08e66265a4971da` | 3074bf0 / 2987300 | `b2bb7a6adeb1a1bc0b98e54d5db6a490d7e9a2ace1e5df34bbca8b72af1839fe` |
| t01 | 420 | 0 | 0 | 12ca670 / 135414 | `5344410d8f08c75039d747bdeca23e756722ea5ce3c3dee2e172d46e8e4ad374` | 334e118 / 2993989 | `4dfef63165ff1ac221a0e943a54a3d9bd52c963be767c65ab2aeee171d776544` |
| t03 | 435 | 0 | 0 | 13029d8 / 145147 | `48924777cd639d3daec5044023fd399bffadd09594b08acb3267f772adf82b21` | 3629060 / 3028386 | `8a8a459cc1cd6bf08a2ba17289a3b3199efcf091d37c86d555459a05469c775d` |
| t04 | 423 | 0 | 0 | 13377a8 / 133092 | `dc8cdd0eb7b87a0196f2888333ad26253f55bd97f1794df038f1c9a691f711c7` | 390c608 / 3028347 | `6fa3436d5905788a4ffcbe12cd4ede3227331f56373dc0d0ae9f0e26389bfa40` |
| t05 | 651 | 21 | 2 | 1359320 / 181086 | `70725970e2a029635b3b2d290a37d25ba57537d68eccf55997e432b598332efb` | 3befb88 / 2990151 | `79fbb6560e5e8f750ea578994abe0f65e021b1ff090d6f5e2dae752d67cf41bc` |
| t06 | 875 | 4 | 0 | 1469950 / 283428 | `9de1f07f858edab8e62cc5de6ca2dd7c8f2c99924ee3c5bd4102696c7b8f964c` | 3ec9bd0 / 3038571 | `42fabfcd37abf682043ea61467bae55fbc4ebc227d424f6ff65620ebc0dff7c2` |
| t07 | 350 | 3 | 3 | 14afbe0 / 100142 | `83146b91d0e74059863e7644df0a74b0a5fe81b3054364753255d7bd262e1772` | 41af940 / 2993825 | `8fd22e9ad1e26f649f9d51d09388285267aaf7fa84c4a9dc8ec9e7d32a1de5d2` |
| t08 | 613 | 2 | 1 | 155ae20 / 167119 | `c22a841bf6259bcb959fe14119517e1fbc01a8056c06f28d600e26f4b588bd38` | 448a7e8 / 2986916 | `354f585c60f3756951e387a90e235f4cca4479cdff933c0c9c1c5b6fd1dd10ad` |
| t09 | 220 | 0 | 0 | 159b2d8 / 101603 | `9e2580267144cf9afa6d2cee4665efcc3ef29f04bbdbb021a7c764c4274acc99` | 4763b90 / 3001899 | `2cc2cbfae34bcea246034e9e3968b24432deb65e58910003b3e6b787b0b07bfc` |
| t11 | 198 | 0 | 0 | 15ca428 / 84351 | `66e6b02ddc1b8416161bcd1d142a69938c2ac0256570558bd0ce4d0b77b60046` | 4a409c0 / 2993230 | `302f9d6eb1d707506a37e5bbb46aa16606b29d18f89e01dcda2e7b6cc6bd91b9` |
| t12 | 442 | 0 | 0 | 1607270 / 143669 | `52b5333222f3840d907027508d144e74cb323db74acfba02d9b9549eff1d5111` | 4d1b610 / 3001783 | `674c616d4e543f94395d37a471fad10887e1006361c234dccddfac42857b4d0b` |
| t14 | 115 | 1 | 1 | 162c878 / 48157 | `acbdc3bd8e78f9a265e032f33ea6e5256702fd299a5a03cdb965fef3b60884c0` | 4ff83c8 / 3038856 | `0db284631c21755f7e1f0331f1d26de89f8283d20a028b5292fec4e40c8afb2c` |
| t16 | 374 | 8 | 6 | 16661a0 / 129303 | `3b94e9360f3ad5d90f53e945710d3e8e497654f6bf1e36ead4d277c3f5075ad3` | 52de258 / 3005797 | `a9aa332f94baeca4df24d2fb561993729ac2bf6f2e433721661a061ea8f1a8bf` |
| t17 | 261 | 5 | 4 | 17a1648 / 83562 | `e320b0d5721243396a4b8ea9824d19bf33dca146cf25d6d083def1b2060a6e29` | 55bbfc0 / 2994223 | `61e779ec2b2bdc2177391a5074aff13e0568cf703796db7eab55cabeba6980d1` |
| t21 | 301 | 0 | 0 | 18f28b0 / 141850 | `b25252bf03675cc054b5369af6f629231cac265cd591177ace9dbb146d9b2073` | 5896ff0 / 3011507 | `73dcf9cc31c6a6622f07c8ea3a55a4457740d247b0074ca442979911bbe2c0a4` |
| t23 | 578 | 17 | 12 | 1b12050 / 202165 | `fcda66f99975129e0d8d5631a7b057b9bfcd4c01075235ea58332b1707011d52` | 5b763a8 / 3000968 | `296ce2e554278d884786abf913ccd8227cd9d2011f7edb3b6d023c35ee4b4626` |
| t24 | 348 | 0 | 0 | 1b53598 / 98041 | `8bb20eb32ea38b6caebb6c7ee4969e3ca8afa23b986d6281be1105bffaa875b8` | 5e52e38 / 2994193 | `ae5bcfc2704a5e71e73bcd1de477c6c51e19ca4bfa6d4eabd84ec0b64c5457d7` |
| t25 | 224 | 0 | 0 | 1c5a870 / 73680 | `a34bea51de7acc5f175f449efbd213014edcb9242bc1267927a7dd7b0ddedc73` | 612de50 / 2993553 | `5403b74d704965f6547ad748e1a1300601cc0e6bec081818a8b89224112910d0` |

### Gate and switch header offsets

Each offset points at the O in Object_Header. The column separates the two classes.

| Level | GATE | SWCH |
|---|---|---|
| a01 | 0129ea, 01322a | — |
| a02 | 058f1a, 05978d | — |
| m01 | 91cbd4, 92130a, 92140d | — |
| m03 | a5eb20, a5ec23, a65f0d, a8b04e, a8b151, a8b254, a8b357, a8b45a, a8b55c, a8b65e, a8b75f, a8b85f, a8b95f, a8ba5f, a8bb61 | — |
| m04 | b492d8, b53a80 | b5afa2, b5b0a5 |
| m08 | — | d6b4c2 |
| m09 | d73273, d73375 | — |
| m12 | da65f6, da66fb, da8c88, da8d8d, da8e92, da92a0 | — |
| m14 | e92dca, e92ecd, e9a1b7, ebf1ee, ebf2f1, ebf3f4, ebf4f7, ebf5fa, ebf6fc, ebf7fe, ebf8ff, ebf9ff, ebfaff, ebfbff, ebfd01 | — |
| t05 | 135c723, 135fc6f, 135fd6e, 13642ed, 13699a6, 136a1d1, 136cf39, 137f458, 137f557, 137f657, 137f757, 137f858, 138187b, 138197d, 1381a7f, 1381b81, 1381c83, 1381d85, 1381e87, 1381f89, 138500d | 136ce39, 136fcdc |
| t06 | 1479244, 14821f6, 148f2b8, 149f25f | — |
| t07 | 14c0fd7, 14c270d, 14c280d | 14c10d8, 14c2507, 14c260a |
| t08 | 15771b3, 1579ead | 15772b2 |
| t14 | 1630972 | 1630a71 |
| t16 | 167b1c9, 167f8ff, 167fa02, 168322d, 168332f, 1683431, 168373f, 1683841 | 1682cef, 1682df3, 1682ef7, 1682ffb, 1683533, 1683639 |
| t17 | 17a9a24, 17a9b28, 17a9c2a, 17a9d2c, 17a9e2e | 17a9f30, 17aa034, 17aa138, 17aa23c |
| t23 | 1b1d874, 1b27e19, 1b2ff75, 1b30075, 1b30178, 1b320b2, 1b3af33, 1b3b037, 1b3b139, 1b3b239, 1b3b339, 1b3b438, 1b3b53c, 1b3b640, 1b3b740, 1b3b841, 1b3b940 | 1b30380, 1b30482, 1b30584, 1b321b3, 1b322b9, 1b324be, 1b325c0, 1b33e16, 1b33f19, 1b3401c, 1b3a412, 1b3a513 |

### Class definitions, geometry, police and weapon examples

STF counts are ordinary placements across all 34 levels. Model references use the basename of the authored SIX file.

| Member | STF placements | Start / bytes | SHA-256 |
|---|---:|---|---|
| cpolice.cdf | — | 72ccf8 / 1542 | `705b87d56f1dae72ebb244d9542866431338584b4c7cad154e91809f10ca6c6f` |
| a_mitdr1.sbx | — | 3bedf0 / 6359 | `011a168e3a3eb0df4441d3287aa7e644193bb46629acac1222106baf28cdb8ce` |
| a_mldpd1.sbx | — | 3dc5a0 / 2465 | `19219df6bd283fb5d09dff78daae6f99186633e475e46b7fbef0ac689ab375ce` |
| a_mldpt3.sbx | — | 3eb618 / 41014 | `eebaf3f2024a4f67cfe52ac684f7e6c18f0e97fa3d78db0236949cae6ea49262` |
| a_mlotg1.sbx | — | 42f478 / 20713 | `f5dbed4ec58fdab1c75558a5613c411857b035d0635c7c5b25486be89f1c9b7c` |
| a_mlscd1.sbx | — | 440760 / 2450 | `8d6641c410e897cce829ca9cc5667545c22f9c470e9443681dbef350064795bd` |
| a_strge1.sbx | — | 4d2d30 / 9981 | `79a6898968c54fdccc8f80835ecfd3bef57fe3dc683e5a98f9c8285c37a180c5` |
| a_swrbg1.sbx | — | 4f6160 / 10734 | `293fcadaf3f5d5df1f920a9781a55f3501e528191df584c8b75fad062dda4c5a` |
| a_swtng1.sbx | — | 51c350 / 12454 | `e1fbebf564feb74f0b5feb6b5290aeade55bf661e5fb35380774caa3a0aaa9eb` |
| a_swtng2.sbx | — | 51f4f8 / 11290 | `a319701c571b580efcb94f6e0670c352d6f22e14715751b74bcb8b7465c4950d` |
| aa49tndr.sbx | — | 06f008 / 12465 | `b8329961da9d155fa4ec812a61601b28e7f621a8371ab03634e3bf7134c67b46` |
| aaedrjp1.sbx | — | 0e8238 / 19273 | `4a57671b7da29dfc252d0577cb50b5326e8b081be470834adeff56f8fe09836d` |
| aastsw00.sbx | — | 185aa0 / 9374 | `d909ab36a36a6f90280fe7b3f92f2ecd5ea3b790f8ca2c97bc348e444d2dbbf5` |
| cpolice.sbx | — | 721588 / 46952 | `16abfc4909d7153286fd93ab8a585c8666a15fadd5ed762e4cd73cc253e99c83` |
| a_mitdr1.stf | 7 | 3c06c8 / 254 | `81e513834c434f289e595aaef3a5bf5eb6024703644366741208029d5a194a83` |
| a_mldpd1.stf | 36 | 3dcf48 / 263 | `188a09eaf49dd7ac0174a0e906543eab6a7ca4780ff8fda5dfa4bf0934309c40` |
| a_mldpt3.stf | 8 | 3f5650 / 251 | `3ac87fe00b6e947403f35d7d71b7955490cbf223ee1bf5c1bd2efa3154ebc8ae` |
| a_mlotg1.stf | 5 | 434568 / 254 | `19f5d4717efc0d257139a431da34bf2f99af3285e5f554251f7f023addaa92f8` |
| a_mlotg2.stf | 1 | 434668 / 254 | `19f5d4717efc0d257139a431da34bf2f99af3285e5f554251f7f023addaa92f8` |
| a_mlscd1.stf | 1 | 4410f8 / 251 | `c95c0baa065584827a5a82e273ab8d75e2f33935e3624aa2e4eaec66d0ceae4f` |
| a_strge1.stf | 4 | 4d5430 / 245 | `87c37152316f5044fe54e6df8c04f5abd5d8a1c902e58f0488326138d82849a1` |
| a_strge2.stf | 0 | 4d5528 / 286 | `79bbf73dc7f0654e69e874d0f62e070bed819f7666f964e2618bca03b2ac9b4b` |
| a_swpwr2.stf | 3 | 4f0e90 / 288 | `af4b2c7bdde92cc0db6bcffe27767bbbc29492f605450f57e8afccb59aaf7aab` |
| a_swpwr3.stf | 12 | 4f0fb8 / 287 | `e063d027ffa3c17711934dd54e478c4f61f1913716b3059be49ad0e4f3ba000c` |
| a_swrbg1.stf | 4 | 4f8b50 / 224 | `70665c377519f9db58af79122ef99945f8829832c96e3c2b626c49f86d5c65ba` |
| a_swtng1.stf | 6 | 51f3f8 / 254 | `1d59f76dead5282ded29cf1fa0ca5e4baba86a280c681d7ed96c04800ef39512` |
| a_swtng2.stf | 11 | 522118 / 254 | `22332879a954157bc8608dd17c919b9ee9924da3b3ef4bfce381bc1e4e609860` |
| aa49tndr.stf | 16 | 0720c0 / 251 | `f1cc14d124fdbc6b31fb9254276b1d2cbf1aa3a2699cb8015eea7424d4332f99` |
| aaedrjp1.stf | 9 | 0ecd88 / 263 | `1fd8b482143cc95f0a2d050def2faf45e26dab2a08711fa5f375e559761dd223` |
| aagyrpt2.stf | 26 | 14d1e8 / 304 | `50eae462ec0590ab8cfb94efb8fff836f8dcd87b41e98a55a580967ee4f77468` |
| aastsw00.stf | 32 | 187f40 / 234 | `d7314aab2508d32e0eafa8255da49d67a8d814edd1d69afbaac766a8c5d87f6a` |
| t12fuzz.vdf | — | 162a428 / 1585 | `0a1125e2565d5fe671e3cde83c9c73bea4ffb5cb1239a0bf0349b21e8db96ff6` |
| t12fuzzrun.vdf | — | 162aa60 / 562 | `31ffad23cc26ba837af41086d072d541917ea5099fa7e946c6dac7dbb1b340fb` |
| gdpspray.wdf | — | 87dbc0 / 868 | `b0461334edecde9f16b7e09d842cd424f1c96bc0f5dbf5aec44816f639a691ad` |
| gflthro.wdf | — | 882e40 / 981 | `a569c931732be358f7a02dac427e913b7afc29939c760072fe7a45b66997485a` |
| gmortar.wdf | — | 8a9560 / 923 | `d3f39b0610fc140240fd86f0db3e0a03704e986784fb8a7a242088016565409a` |
| grlfirit.wdf | — | 8acb28 / 951 | `a7efb0ebacf73395a4fea7f7f2c89e14f62cb66860208daf1066a240357d9cef` |
| grlirmis.wdf | — | 8b04a8 / 1097 | `43fab377364d131b1170aa968812ac32b11a341aac029b83f6c980d390cf3d1e` |
| grradmis.wdf | — | 8b3ab8 / 1250 | `17b5982d767082262797836dc3e459406d6db4d8a97595f30fbc0ea66baec9fb` |
| gspchaf1.wdf | — | 8c7d10 / 840 | `bd554fc490b5f23f4c08de1aa3bc1816d71ac49c32abd46b967eb0258aa99e91` |
| gspchaf2.wdf | — | 8c8060 / 840 | `58c65d42e7d80a7f38cc2fd392274529e9e66a33650538503719ab0aa5839ce8` |
| gspflar1.wdf | — | 8cfab8 / 817 | `6d077a7c29c38a85f5f95b13441d027feedbe74c371939c4e373ed82f617832e` |
| gspflar2.wdf | — | 8cfdf0 / 817 | `795df5e43413cedfe4a855a39238cc111517bdaf5eb7676b51dffa42df50cb1e` |

### Compiled script cross-check

The SLC loader is at 10007660–100083bb, VM loop at 1000e290–1000e873 and built-in dispatch at 1000a27b. Count opcode 13 (decimal) with its command index in each eight-byte instruction. Each code start below is the first instruction after the count. Counts include shared routines even when unreachable in a particular mission.

| Member | Start / bytes | SHA-256 | Code start | triggerGate | isOpen | setSiren |
|---|---|---|---|---:|---:|---:|
| a01.slc | 030f30 / 48352 | `9012cfda1eb190d8b3d3d30896868015d098c22756155f3bebb3fbf70421ac5d` | 034488 | 3 | 2 | 0 |
| a02.slc | 03ce48 / 44016 | `33a4223a1de86808388810e649994d9cc1758d34a3efbd4de8c20b31de05e184` | 040090 | 3 | 2 | 0 |
| mbrawl.slc | fd0e78 / 40948 | `2ca9416ed6b5e5d85c837913120580ef121010ac47a96658704c9f21dbb119d5` | fd378c | 2 | 2 | 0 |
| mpotat.slc | fea508 / 43076 | `d07e537a12f25ab417becb228d487633e3797158d0e841d59ed26c96cfc1a195` | fece1c | 2 | 2 | 0 |
| t01.slc | 123ea80 / 68616 | `d59a7a99c41e8d5c12392a58a0eb4b31ef01219d49cdf470c4a3f7393e939d4d` | 1243d80 | 2 | 2 | 0 |
| t03.slc | 12ed038 / 88476 | `e061de0efdcd10aa7db7a4628502cc33634802f8b907d076987041bc68a62b7f` | 12f486c | 2 | 2 | 0 |
| t04.slc | 1327710 / 65308 | `34e3ab9acfd7cea7bea5946c16d9749d4c66e9c7184e51c2d5dc9ede13e6ec01` | 132c25c | 2 | 2 | 0 |
| t05.slc | 1385680 / 79828 | `956a7267910e206be01ad9bc4da83c5068ae48c2bafb1e8112f0c1f026686ac4` | 138b224 | 24 | 8 | 0 |
| t06.slc | 1455668 / 82656 | `690d452328443ff1f32f9354286f3e9913be131884c80f1f113da2cfb97de210` | 145c510 | 7 | 2 | 0 |
| t07.slc | 14c8460 / 70856 | `4d9bca99605b662f9a16436ca7a18ec2ed14897f14cbf37f3bdf996ab5fc5b2e` | 14cd270 | 8 | 6 | 0 |
| t08.slc | 1583af0 / 94712 | `b7634c4ca6ab27dfdaa669401ef08ed79adc7f5e8b3ad98ba79e8b568980a1f1` | 158c168 | 4 | 4 | 0 |
| t09.slc | 15b3fc0 / 80636 | `f632beb10d0f3d49c61a2ea0255d00e1dd89c20bfdf2027f8cd6618d6ba4ecda` | 15b9fcc | 2 | 2 | 0 |
| t11.slc | 15deda8 / 78684 | `d547a651be2e6b52d747bcb3711192b4d8557d2383423b68998127f7c5c641ec` | 15e45d4 | 2 | 2 | 0 |
| t12.slc | 15f29a0 / 84172 | `aa9f8b7040456e63c960623137e8d2dd766895bfa66d32a5dc00c0c4708698a7` | 15f9e4c | 2 | 2 | 1 |
| t14.slc | 1638498 / 83268 | `8f7a62cb2a33162f6029aa116b496f3b52cc0ea5d8a9cd01df018397b7196b58` | 163f44c | 4 | 4 | 0 |
| t16.slc | 164e690 / 97036 | `675d624e11cfb6bfbef5ab9520005b568247f8c4cf7410f946d81c643d50bf7a` | 1656004 | 12 | 2 | 0 |
| t17.slc | 18e1f70 / 66460 | `db334eb8fb5f934c9c39a7a6051fc0cbe1726037ea0ac6374174aacb29df2ce7` | 18e754c | 5 | 6 | 0 |
| t21.slc | 19152d0 / 84132 | `47994352f5333c5c116674d3b6c3046ec8725595bb66c578da0f1dd9f487004e` | 191cc14 | 2 | 2 | 0 |
| t23.slc | 192a7e8 / 112432 | `9f65c2a699cd970c8435e3ca966d2601330edea838b2d4dc3c0da864c763f380` | 1935210 | 14 | 52 | 2 |
| t24.slc | 1b43688 / 65292 | `2410a750db4f9b4f69ab1eca041fe07fa9c110159519e5df47cff0a2e9823620` | 1b488f4 | 2 | 2 | 0 |
| t25.slc | 1c6c848 / 50464 | `f82818320bce6924b930fd63ef83db09e5a4a2d0255af7740e2668d6a3cc60ee` | 1c6f610 | 2 | 2 | 0 |
