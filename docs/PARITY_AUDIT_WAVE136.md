# Wave 136A · Melee replacement, contact damage and steering

Base `a3416c6569b8ab3287101002e477d3ccd39a6848`. Static x86 disassembly and direct ZFS3 directory and payload reads. No retail runtime trace. In this DLL .text, .rdata and .data map at their file offsets plus 0x10000000, so e.g. VA 0x100d8091 is file 0xd8091. ZFS offsets below are absolute.

| Input | SHA-256 |
|---|---|
| i82sim.unpacked.dll | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| i82.zfs | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |
| mrm.zfs | `804bb3006af00f976939c933c591429fb3fb95b411e0c05ac372383b1d12f114` |

## Melee replacement

* **Request.** 0x100d864a–0x100d865c assigns the driver (+0x338) to 0x102edd0c. 0x100d808b–0x100d813e tests Melee +0x198, driver +0x19c bit 0x20000000, then Weapon Fire (0x100f7be3–0x100f7c03, 0x102746a8 → 0x102ee930) or settings +0x39. Either sets 0x80000000 immediately. No minimum delay or independent unconditional timer in this branch. The 30 s comparison at 0x100306dc uses 0x1022c858, requires another flag and null +0x2f4, and leads to object removal at 0x10030701. The port's 4.5 s solo timeout and 1.2 s Fire delay are removed.
* **Driver on foot.** 0x1009a850–0x1009a8d8 marks PEDO wrecked and writes health. Pad entry separately requests regeneration at 0x1009c2ec. The local manager accepts record bit 0x10 or actor bit 0x80000000 at 0x1003035f–0x100303ca. PEDO calls 0x10034c30 directly at 0x100303f3. Its non-VHCL branch calls 0x10035820 at 0x10034d00 or 0x10034d78, checks the loaded VHCL at 0x10035920–0x10035942 and registers a new record at 0x10035b88. This establishes a distinct loading step. The exact delay from that record to placement remains unverified. Open82 waits for Fire or auto on a dead walker, scores once, then uses the parked slot and the vehicle reservation schedule. No new pad cue or blast.
* **Vehicle reservation.** 0x10030432–0x100304b6 backdates by 1 s. 0x100308c0–0x10030a01 sends 0x3549 three times at strict intervals >0.5 s (doubles 0x1022c850/60), rechecks before send three, and commits on the next interval. Conflict resets via 0x100393c0. At 80 Hz with a free marker, sends occur on request tick 0 and ticks 41 and 82. Replacement is tick 123 (1.5375 s after request). Holding Fire cannot shorten this sequence.
* **Location.** 0x10048079–0x10048085 selects CRT rand modulo count (0x1020ec40–0x1020ec6c). 0x10031314 advances before testing, wrapping via 0x100481d0. Mode 3 matches the requested team, zero wildcard. Other modes require a neutral marker (0x10031330–0x10031397). 0x10031491–0x10031525 rejects 3D distance squared <16, with a pending-record exception. No team-weighted enemy distance ranking found. 0x10034f0b–0x10034f19 passes zero speed to +0x14c (file 0x22d5fc → 0x10060ae0). Start at support +1, project heading when normal Y >1e−5, probe tires and subtract minimum tire-base clearance at 0x10060b3d–0x10060f25.
* **Body.** 0x10034e3e loads the replacement. 0x1005e87c/0x1005e8ae → 0x1006db00/0x1006dbd0 populate current/max armor and internal HP. Four component registrations at 0x1005cb31–0x1005cbf5 initialize to 5−1 (0x1006d740). Driver +0x100 at 0x10034fea → 0x1009abec–0x1009ac22 clears wreck and copies max HP. 0x100676b2 sets immunity +0x1a4 on the outgoing pad actor. 0x100791ae rejects value 1, and 0x1007e37b initializes zero. No timed replacement shield established. The occupied car starts powered in Open82. The DLL initializes ignition off at 0x1007c52b and has a driver start request at 0x100be3a3 → 0x1007c5e0 → 0x1007d7e0. Exact starter timing on reboarding remains open.
* **Inventory.** 0x101caa69/70 initializes linked, selection zero. +0x218 trigger starts clear at 0x101c6c39. 0x1005d37f–0x1005d3a1 fills pooled charges, 0x1005d44a–0x1005d469 (file 0x5d44a) cycles from physical bank 4 and zeros both empty clocks. 0x101c4f47 initializes +0x4c to −1. 0x101c4ff3–0x101c5009 tests elapsed ≥2.5 s (double 0x10234b20). A new stock bank is ready at session time 1.5 s or immediately thereafter. Open82 now resets both selection copies, turret offsets, ammo, cooldown, recharge, attached emitters, shield flashes, paint, fire, oil, Karpoons, boost and bot state. Lock resets to the constructor values at 0x100b5bb8/0x100b5c0a, age to 3 at 0x100918b6. These are fresh-object defaults applied in place. Per-attachment cleanup order and persistence of an existing driver target across replacement are unverified.

**Port limits.** Local spawn RNG, active vehicle and reserved-marker occupancy, ground/prop geometry, automatic bot requests, fixed-step timing, reused IDs and loadouts approximate the retail manager. Story reboarding and markerless pedestrian fallback stay immediate. Explicit R remains an Open82 placement override with +0.08 m clearance. Peer poses retain incoming motion. Score and objective handling stay in the existing mode runtime.

## Contact combat

* **Structo.** 0x1005c6cb–0x1005c6f9 sets +0xa00. Pass zero at 0x101cff0f–0x101cfff5 (file 0x1cff0f) uses s = min(60, J × (m₁+m₂)/(m₁m₂)). Damage is zero through 20, otherwise 5s(s−20). 0x101d0203–0x101d021e stores each mass share first. At 0x101d030a/0x101d037c and 0x101d0510 the normalized contact direction (numerator 0x3f7ffffe) must dot forward **>0.832**. Each passing bumper independently scales self ×0.2 and other ×3, giving ×0.6 each for two. No flat WDF bonus. 0x101d0115–0x101d01f9 suppresses pedestrian damage below car speed 1, otherwise the walker receives the full share. The collision cue gate is >5 at 0x101d069b. The special cue uses the bumper flag at 0x101d03a1/0x101d0535 and sound reference 0x101d07b9.
* **Scenery.** With a second actor, 0x101d129b falls through to 0x101d140f/0x101d142d for the modified self share and 0x101d1b14–0x101d1b43 dispatches the opposite share. A missing body takes 0x101d1437 → 0x101d14f0/0x101d1509 with the original damage. The port uses a prop ID as the second-actor proxy, retaining 100000 kg for static impulse calculations. The test's plain/armored self losses are 1596.1035/319.2207, with identical recoil. Anonymous walls retain full loss.
* **Cutters.** Separate mounts at 0x1005c700–0x1005c801. 0x101a0f05–0x101a0f8c skips wrecks. From −0.2 forward, try +1.2 forward and +0.7 up, then +1.2 forward and ±0.75 lateral on a miss (0x101a0fa2–0x101a133c). A non-null hit plays the cue at 0x101a13a1. The integer field loaded at 0x101c7c40–0x101c7c78 is multiplied by dt at 0x101a13c6–0x101a13ea (file 0x1a13c6), with difficulty flag 1. No speed, cone or debounce test found. Each blade deals 130 raw at 80 Hz, including stationary contacts. The two-body API now accepts ray-only hits and scenery gets the cue. Session traces choose the first vehicle, local pedestrian or scenery per blade. Missing dummies use a single synthetic cutter. Ray geometry, simultaneous contacts, remote pedestrians and effect placement remain approximate.
* **Gates.** Neither path explicitly invokes the gate animation routine (0x10087770–0x100877b1). Actor damage dispatch includes +0x8c at 0x1007951e. Open82 only debits structures with a breakable entry. The archive has both ordinary and destructible gate definitions. The latter alone does not establish retail placement or behavior of every gate.

## Steering and chassis

0x100fd44c–0x100fd697 copies device types 3/5 directly. Digital input outside ±0.75 ramps at 2/s with a signed 0.3 floor and 1 cap. At and inside the thresholds it returns at 4/s without crossing zero. Inactive output clears at 0x1005f969. 0x1005fadc–0x1005fbdb and 0x100f87b0–0x100f880f give signed square with ×0.2 for lost assist. Front lock is π/4 × shaped steer × max(0.1, 1−0.0217 × |forward speed|), rear zero (0x10067ed0–0x10067f69). No CDF steering cap appeared in that path.

0x100564b0–0x1005655a and 0x100caf88–0x100cafff set B = 1000 × brake tier × stored reciprocal radius. +0x514 at 0x10060019 feeds only the rear pair (0x1006297c–0x10062a8f). 0x100cc630–0x100cc65f sets both skid bytes immediately, skips drive at 0x100cca25 and forces pedal 1 at 0x100ccd20. For pedal >1e−5, clamp −pedal × B × 0.3 × wheel Z speed to ±B before grip and friction circle. The rear lock now rounds once at the request store (0x100ccd7f). Brake clipping requires speed² >1 to latch (0x100ccb00–0x100ccb7e). Without a fresh latch, lateral magnitude >5 sets skid. Zero shaft speed clears it, opposed spin or excess absolute spin speed >5 retains it. Unloaded and wet wheels clear (0x100cbeb0–0x100cc01c, 0x100cc090–0x100cc0ea).

0x100645b0–0x100648d4 flattens the torque arm's Y only for controller +0x138. The player yaw correction at 0x10062ed5 → 0x10064190–0x10064367 needs four skids and 3D speed >8.1. Blend to π × shaped steer (opposite sign in port axes) by 13.4 and retain only error-reducing correction. Both angular passes cap spin at 5 (0x10100e04/0x101012a4). The extra downforce and handbrake yaw helper at 0x10064370 has no direct rel32 call/jump or absolute pointer in the DLL. No separate active camber, caster, anti-roll or jump uprighting term established. Bot steering, grade hold, suspension and x87 rounding remain approximations. Widening all steering and service brake intermediates changed five T08/T09/T11 checks. Retaining binary32 there preserved the existing recordings and assertions.

## Direct archive evidence

Read little-endian ZFS3 directory blocks using the first block pointer at header +24, capacity at +12 and link at block +0. Each 36-byte entry contains a 16-byte name, payload offset at +16 and size at +24. All rows except the last are from i82.zfs. Hashes cover the exact payload bytes. Field offsets denote line starts or tokens.

| Entry | Offset | Bytes | Observation | SHA-256 |
|---|---|---:|---|---|
| cfwagonn.cdf | 0x64ea28 | 1574 | Armor 22000 at 0x64ec38, internal 7500 at 0x64ec48, brake tiers 6/9/14 at 0x64edea | `e45fd2d65af01481e8faeb24987810121d5f6822fe019bbcac21bb860dc9c51c` |
| egg3.vdf | 0x84a1c8 | 1038 | Bumper slot at 0x84a2fe names Carbide_Cutters at 0x84a30a | `125cd502625a797aef6600f83aca9494830da64ca309ea862037da0be9ff87a9` |
| gbumper.wdf | 0x85c618 | 848 | Damages 2000 at 0x85c678, unused by the ram calculation | `a798906d51e7d06c77e604cc38923ae4bc6eded679fa7b2133a7640f4cfc5306` |
| gcarbide.wdf | 0x861818 | 971 | Damages 10400 at 0x861879, fire rate zero | `31da6a5213f39f1eb074086b6033f4bb465aee8046a3db36e0739522c2aa1122` |
| gspno2_2.wdf | 0x8d6800 | 848 | Five charges at 0x8d681e | `a213fc8ae26018c8f7acb909545c44d52a60154eb367575d0561b4bde5da2fbd` |
| m03.msa | 0xa5e000 | 195205 | 26 a_spawn.stf placements. Teams 0/1/2 have 10/8/8 markers, e.g. 0xa83bac, 0xa87ed6, 0xa886d6 | `0dcef06628385d227b10e3922ed0a3c0b35361bde4b93cb86e91ab6b44406dcc` |
| a_strge1.stf | 0x4d5430 | 245 | Gate_Data at 0x4d5505, BSP with no HP | `87c37152316f5044fe54e6df8c04f5abd5d8a1c902e58f0488326138d82849a1` |
| a_strge2.stf | 0x4d5528 | 286 | Same a_strge1.six geometry, Destructible at 0x4d561f, 25000 HP at 0x4d562e. No literal a_strge2.stf reference found in MSA payloads | `79bbf73dc7f0654e69e874d0f62e070bed819f7666f964e2618bca03b2ac9b4b` |
| m03.mrm (mrm.zfs) | 0xb753a8 | 2989540 | Corresponding terrain resource | `a612862e43bb173f095730975f2ed01a1ff0365c6f6681ea1468121bb5d13464` |

## Wave 136B host hooks

* **Client and web.** Expose `SimSession.mp_auto_respawn` in solo and network Melee (default false). Forward held Weapon Fire during wrecks and on-foot deaths via `cmd.vehicle.fire` or `cmd.pedestrian.fire_handgun` as appropriate. Reserve `respawn_player_vehicle()` for the explicit immediate override. Keep `steer_is_analog` true when the selected stick centers. The client currently applies the flag only above a 0.05 magnitude.
* **HUD.** Prompt for Fire on a manual wreck or dead `OnFoot` actor (health ≤0). Switch to waiting when a reservation begins. The legacy `respawn_timer` no longer counts down. Suppress driving controls, warnings and engine loops while inactive or pending.
* **Audio.** Consume the new serde-defaulted `SimEvent::VehicleCollision.structo_bumper` flag instead of guessing from impact speed >24. Keep cutter precedence. Scenery cuts already emit `GateSound` with `wcarbcut.wav` at the hit point, so avoid a second playback.

## Verification

All Rust and WASM work ran in the remote 48-CPU Docker builder with Rust 1.97.1 and Node 18.20.4. The simulation source manifest matched the local tree. `cargo fmt -p i82-sim --check` and `cargo clippy -p i82-sim --all-targets -- -D warnings` passed. `cargo test -p i82-sim` passed **451 tests, 0 failed, 0 ignored**. Clippy and tests used the locked, offline dependency set. Campaign recordings and expected outcomes are unchanged.

Compared native debug, native release, WASM debug and WASM release with bytewise `cmp`. The temporary WASM adapter in the remote target cache used Wave 135's test exports and loaders, `cargo rustc --lib --target wasm32-unknown-unknown -- --cfg test` and fresh Node instances. The checks cover emitted rows and fixture assertions. They do not compare every byte of simulation state.

| Fixture set | Rows | Bytes | SHA-256 in all four runtimes |
|---|---:|---:|---|
| 121 fixtures, including Wave 136 | 345 | 22427 | `516d6cd425a15a6ebb62a0c0a730e3ee9a0d74a14e78ec12c92512609542a047` |
| Six supplemental fixtures | 13 | 389 | `f810477a86d5af73225782f512d3a3f5c15e4cfb4fed8e75ce3b41b7a5cb35f1` |

The main set includes seven new rows from `wave136_melee_replacement`, `wave136_manual_inventory`, `wave136_contact_routes` and `wave136_steer_and_lock`. Removing those rows reproduces Wave 135's 338-row SHA-256 `4dfb9665a5c11ec90d153b3293f1daa62a129b7b892f390dbc190a4447dd27f1`. The supplemental run covers the 80-step load-and-drive test for all 19 Trip and training arenas, T09/T14, the T17 finale, shields, acid and strip priority.
