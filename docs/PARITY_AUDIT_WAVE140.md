# Wave 140A — retail vehicle construction and mission controllers

Baseline `a1f53282`. The largest gameplay change is the armor pool. The chassis initializes it and the variant **adds** armor. Variant weight **replaces** chassis weight. In this executable `setMaxAttackers` and `setHeliHeight` share the empty dispatch case. No script-controlled attacker quota was added.

## Evidence conventions

Static disassembly of the supplied unpacked x86 image. Hex addresses beginning with `10` give both the VA and file offset. Drop those two digits for the exact raw offset, including in tables and ranges. For example `1005c930` is file `05c930`, `1022d2a4` is file `22d2a4`. Image base `10000000`, section VA/raw pairs `.text 10001000/001000`, `.rdata 1022b000/22b000`, `.data 10240000/240000`. Object fields and member-relative offsets use hexadecimal `+`. VM PCs, counts and argument indices are decimal, zero-based. The archive appendix gives absolute payload starts and SHA-256 for every referenced member. Add a member-relative offset to its listed start for the archive byte address.

| Input under .game-data | SHA-256 |
|---|---|
| re/i82sim.unpacked.dll | c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5 |
| i82/i82.zfs | 9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1 |
| i82/mrm.zfs | 804bb3006af00f976939c933c591429fb3fb95b411e0c05ac372383b1d12f114 |

## Vehicle construction

The token registry starts at `1026c898`, registered at `1005515d`. VDF dispatch at `1005b940–1005b99f` and CDF dispatch at `1005dc8f–1005dccc` subtract five and look up a byte, then a handler pointer. The respective byte/pointer table bases are `1005d404/1005d3c4` and `1005efe0/1005ef78`. The VDF Chassis token at `1026c8ec` calls the CDF loader at `1005c8cb–1005c8f0 → 1005d480`. This matters for later assignments.

### Mass and fitted items

* Weight token 6 at `1026c8d4` points to `1026cc88`. CDF `1005e526–1005e561` reads float pounds to car `+544`, multiplies by the float at `1022d2a4` (bits `3ee8ba1f`, approximately 0.4545449912548065), and stores kg. VDF `1005c8fa–1005c930` performs the same conversion and overwrites `+544`. The existing Rust literal `0.454_545_f32` matches.
* `100591a0–100591d7` multiplies by 1 and floors at 100 kg (`1022d244/1022d29c`). `10059204–10059222 → 10100260` passes this value to the body, stored at `1010044b` in body `+34`, inverse at `10100491` in `+38`.
* The weapon branches `1005b9a6–1005c8a4`, shield branches `1005cc6f–1005d26f`, specials `1005d274–1005d331` and close `1005d33b–1005d3bc` show no additional equipment-mass pass or per-item adjustment of the tuning tables below. No mass increment is justified here. A garage or external writer might already include fitted weight in VDF Weight. Its policy is unverified.
* `10100497–10100597` uses the actual body half-extents. For axis X, let S be the sum of squared Y and Z half-extents, cyclically for Y and Z. The dynamic diagonal at `+44/+48/+4c` is mass × S × 1/3. Collision entries `+68/+6c/+70` use factors 2, 2/3, 2 (`1023087c/10230880/10230884`). The sim computes dynamic values with mass / 3 and scales them by 6, 2, 6. Intermediate x87 rounding and exact SBX bounds for every rig are unverified. No literal Inertia or mass selector was found in the constructor token table. For example `cheliufo.cdf +eb` supplies Weight 5200 despite the separate `mass = 1.0` at `+151`. See `ufogen01.vdf +b0` for its chassis reference.

### Tuning

Constructor `10056906–10056aa6` initializes brakes 1, tire friction 2, skid 1, springs 1, CG offset 0, power 260, drag 0 and differential 3.538. The VDF selectors Engine, Transmission, Suspension and Brakes at `1005cb13/1005cb4e/1005cb89/1005cbc4` write indices `+550/+554/+548/+54c` respectively. The CDF records below are contiguous from `1026ca60` through `1026cab4`.

| CDF field | Loader | Destination | Selection |
|---|---|---|---|
| engine_power | 1005e566–1005e5cf | +598 | Engine, retain defaults for first tier below 100 |
| coef_drag | 1005e5d4–1005e65b | +5a8 | Engine, each parsed float × 0.1 at 1022d2a8 |
| brakes_force | 1005e662 | +55c | Brakes |
| tire_friction | 1005e6a1 | +568 | Suspension |
| tire_skid_friction | 1005e6e0 | +574 | Suspension |
| rear_differential | 1005e71f | +5b8 | Transmission |
| springs | 1005e76b | +580 | Suspension |
| cg_offset | 1005e7aa | +58c | Suspension |

`1005905e–100590a8` clamps resulting CG height to zero or above. `1005644a–100564e8` supplies quarter weight, spring factor and brake torque (constants `1022d27c/1022d280/1022d284` and gravity `1026c860`). With radius r, load L = 0.25 × kg × 19.6. Wheel setup `100caf88–100cb030` uses droop = 0.34 × springs × r, upward travel = 0.2 × r, stiffness k = L / droop, damping = 1.5 × sqrt((L / 19.6) × k), brake force = brakes_force × 1000 / r (`1022ffec/1022fff0`). Drag at `10064490–10064533` opposes velocity with force proportional to coefficient × speed × velocity. The sim now defaults missing brakes to 1 and CG offset to 0, and preserves the selected brake value without a 2–40 clamp.

### Armor correction

Armor token `15` hex at `1026c994` has different effects in the two switches.

1. CDF `1005eff0 → 1005efa0 → 1005e854–1005e87c → 1006db00–1006db22` initializes both current and maximum armor at damage object `+1c8/+1d4` through car `+4d0`. Internal uses `1005e886–1005e8ae → 1006dbd0–1006dbf1`.
2. VDF `1005d414 → 1005d3e4 → 1005cbff–1005cc2d → 1006db30–1006db61` loads the existing maximum, **adds** the argument at `1006db40`, stores it at `1006db46`, then copies it to current armor at `1006db58`.
3. `1005d112–1005d26a` compares against Flame, Acid, Heat Missile, Radar Missile, CHIP, Electro and Energy shielding (`1026ce1c/1026ce0c/1026cdf4/1026cddc/1026cdcc/1026cdb8/1026cda4`). Unmatched Armor bypasses the assignment at `1005d22b–1005d232`. `garmor.wdf +65/+211` lists 1500 points and 750 weight. Applying either again for each tile lacks support in this loader.

For `cfwagonn.cdf +211/+24e` and `valon998.vdf +69/+c5`, armor is 22000 + 27000 = 49000, weight is 22230 lb replacing 4630. Armor tiles at VDF `+331/+366/+39b/+469/+4a2/+4d7/+50c` do not add another 10500 points. This supersedes the earlier tile interpretation. `cheliufo.cdf +12e` and `ufogen01.vdf +e9` yield 50000 + 60000.

### Fleet coverage and limits

`wave140_fleet` walks all 182 archive VDFs, 113 with Weight and 120 with Armor. It resolves 33 distinct chassis from `carlist.def` and six additional CDFs (`aaebnkr1`, `aaepbkr1`, `chelicop1`, `cheliufo`, `crobot`, `cxmindr2`). Each uses its first geometry's SBX. Assertions cover mass bits, armor, brakes, CG, springs, drag and both diagonals computed from the resulting box. This checks the Rust loader against the decoded formulas. No retail live-memory trace was available. The special BUNK loader at `1004dd29–1004dd57` and armor path at `1004e799–1004e79f` are separate. A spec generated from a bunker file does not establish wheeled dynamics for BUNK. Custom partial tiers, malformed inputs, minimum HP clamps, missing-geometry defaults, rig fallback overrides, robot top/front cuts and aircraft motion remain outside the verified fleet formulas.

## Script dispatch

`10006a0d` references the 12-byte name records at `10240748`. `1000a255–1000a27b` bounds the selector at hex 88 and jumps through `1000dffa + 4 × ID`. The last column counts static opcode 13 references across the 21 SLC instruction streams, using the script-local command name. These counts say nothing about reachability. The appendix gives each stream's byte origin. Each pair of signed 32-bit opcode and operand occupies eight bytes.

| Builtin | ID | Record | String | Jump slot | Handler | Sites |
|---|---:|---|---|---|---|---:|
| isNearestRegen | 9 | 1024079c | 102413b0 | 1000e01e | 1000c24e | 9 |
| isShot | 7 | 102407a8 | 102413a8 | 1000e016 | 1000c93d | 150 |
| isRammed | 12 | 102407d8 | 10241378 | 1000e02a | 1000ca97 | 25 |
| isWithinSqNav | 20 | 10240838 | 1024131c | 1000e04a | 1000cf15 | 26 |
| isAttacked | 22 | 10240850 | 10241300 | 1000e052 | 1000d049 | 341 |
| isAirborne | 25 | 1024085c | 102412f4 | 1000e05e | 1000d567 | 28 |
| isCBEmpty | 31 | 10240880 | 102412d4 | 1000e076 | 1000b9fd | 384 |
| isAtFollow | 24 | 1024088c | 102412c8 | 1000e05a | 1000d395 | 0 |
| isVehicleDrivable | 26 | 102408a4 | 102412a4 | 1000e062 | 1000dbc3 | 587 |
| isVehicleUsable | 27 | 102408b0 | 10241294 | 1000e066 | 1000dc10 | 82 |
| isFlipped | 28 | 102408bc | 10241288 | 1000e06a | 1000dc5d | 108 |
| attack | 42 | 10240940 | 10241208 | 1000e0a2 | 1000a282 | 225 |
| follow | 46 | 10240988 | 102411dc | 1000e0b2 | 1000d230 | 25 |
| setHeliHeight | 98 | 10240be0 | 10240fb0 | 1000e182 | 1000dfcc | 0 |
| setMaxAttackers | 114 | 10240ca0 | 10240efc | 1000e1c2 | 1000dfcc | 0 |
| setArtillery | 118 | 10240cd0 | 10240ec4 | 1000e1d2 | 1000d6a2 | 34 |
| setArtilleryRate | 119 | 10240cdc | 10240eb0 | 1000e1d6 | 1000d723 | 8 |
| setArtillerySkill | 125 | 10240d24 | 10240e54 | 1000e1ee | 1000d825 | 8 |
| setArtillerySpeed | 126 | 10240d30 | 10240e40 | 1000e1f2 | 1000d7a4 | 8 |
| setArtilleryOffset | 127 | 10240d3c | 10240e2c | 1000e1f6 | 1000d8a6 | 8 |
| setAnimation | 135 | 10240d9c | 10240dd0 | 1000e216 | 1000df0f | 0 |

### Vehicle predicates

* `isVehicleDrivable` calls `10011100–100111b6` at `1000dbf5`. It requires VHCL (`10010e90`), clear destroyed bit `+19c & 20000000`, and zero `+37c`. With damage object `+4d0` present it requires 100 × (current armor + internal) / (maximum armor + internal) ≥ 15, with offsets `+1c8/+1cc/+1d4/+1d8` and constants `1022b664/1022b670`. HaVIK count identification follows `101af400 → 100bf64c–100bf658` and `1005f550 → 100bf730`. Component engine damage alone cannot fail this test.
* `isVehicleUsable` at `1000dc42 → 10011080–100110fa` adds speed ≤ 2 (`1022b668`). CAR vtable `1022d4b0`, slot `1022d56c` at `+bc`, calls `100821c0`. The body speed at `10102175–101021a9` uses full velocity including vertical motion. The simulation keeps access, occupancy, forward drive and overturned checks in the boarding path, separate from the two script tests.
* `isFlipped` at `1000dc8f → 100111c0–10011240` requires basis element `+2c` ≤ 0 and velocity dotted with itself ≤ 1 (virtual `+b0`, constants `1022b674/1022b678`). Existing comparisons agree.
* `isAirborne` calls virtual `+120` at `1000d5a6`, CAR slot `1022d5d0 → 1004c630`, flag `+19c & 4`. `10062f91–10063094` samples wheel contact from the four pointers `+804/+808/+80c/+810`, wheel field `+180` (`100cc54c–100cc562/100cc716`). The sim now distinguishes chassis-only support from a grounded wheel. The transient flag is recomputed by physics and excluded from serialization. No new snapshot field is required, but an immediate read after restoring a chassis-only contact is unverified.
* Dismounted USER and parked car resolve separately. The sim also looks up turret shooters for vehicle queries (BUNK type path `1004c6d9–1004c6f5`). BUNK wheel state, non-CAR virtual overrides, invalid handles and exact x87 rounding beside the HP threshold remain unverified.

### Attack events

`1007927d–10079294 → 10026950` records the global tick (runtime address `1037e5ac`) in the controller's `+24` record. Ramming writes `+4/+8` at `100269c5–100269f2`. Shots write `+0/+8` at `10026a50–10026a7c`. Source handles are separate at `+10/+14/+18`.

* `1000c97a → 10026c60–10026cac` consumes shot only.
* `1000cad4 → 10026c00–10026c4f` consumes ram only.
* `1000d086 → 10026b30–10026b98` consumes all three on a successful aggregate read.

Each accepts tick t or t−1 and clears consumed timestamps to −10. The sim rotates two frames once per VM pass and consumes matching flags across both. Tests cover repeated reads, simultaneous types, two actors, consecutive events and expiration. Actor IDs approximate controller identity when a driver changes cars. The existing `who*` source lookup still uses the current event list. A previous-frame source after a delayed read is unverified.

### Navigation, audio and commands

* `isWithinSqNav` at `1000cfa2–1000d03e` uses the first point (path stride `5c`, pointer `+54`). Both absolute X and Z deltas must be strictly less than the radius. Elevation is ignored.
* `isNearestRegen` at `1000c24e–1000c288` only checks that VM `+1c` and its `+4c` are nonzero. The separate search `100095c0–100096df` checks eight bytes from `+44` and keeps the strictly closest squared 3D distance below 1e10. The sim infers availability from the first eight named regen paths. Independent dynamic enabling of the flags is unverified. Script examples include `mbrawl.slc +9694/+984c` and `mpotat.slc +967c`.
* `isCBEmpty` at `1000b9fd → 101f19e0–101f1a14` returns true with audio disabled, otherwise queries channel 2 via virtual `+134` (`101f33dc`, slot `101f3571 → 101f3516`, zero `+2c`). The sim uses the deterministic CB duration and immediate stop/kill. Real mixer completion remains a host concern.
* `setArtillery` checks BUNK and stores the value at `+548` (`1000d6d0–1000d718`). Tests for nonzero at `1004f346/1004fd5d` justify the Boolean representation. The setter now works even after destruction. Death still blocks firing. Rate `1000d790/1000d799` → `+534`, speed `1000d811/1000d81a` → `+52c`, and skill `1000d892/1000d89b` → `+530` multiply signed arguments by 0.2 (`1022b574`). Offset `1000d911–1000d983` writes XYZ at `+538` scaled by 0.01 (`1022b558`).
* `setAnimation` at `1000df83–1000df90` forwards the two parameters and 1 to `1010e180–1010e207`, which calls virtual `+8` on `+13c` and recurses through `+104/+100`. The sim retains the raw pair per actor for presentation. Frame interpolation and renderer child traversal are unverified.

## Attack scheduling and convoy follow

**No cap is set.** Both jump slots `1000e182` (heli height) and `1000e1c2` (max attackers) point directly to `1000dfcc–1000dff7`. This is the shared eight-byte PC advance and argument reset. Neither slot writes the condition, updates an aircraft nor installs a limit. No opcode 13 call to either name, `setAnimation` or `isAtFollow` occurs in the surveyed scripts. Synthetic fixtures exercise both incoming condition values and two attack orders against the same actor.

`attack` at `1000a282–1000a413` selects the actor's controller at `+2dc`, sets `+138` and dispatches through `+158`. The PED path selects 2 or 5. For cars, selector 2 requests 6, otherwise navigation membership selects 3 or 1. `100249e0–10024b36` handles a controller's request. The hex 31 comparison at `10024d43–10024e47` concerns the controller stack at `+c8`. `10025019–1002502b` indexes the tactic registry `102a7898`. These paths show no per-target admission count. Other AI selection policies outside these handlers remain unverified. Existing independent attack orders are retained.

### Follow command and arrival

1. `1000d230–1000d390` writes the independent target from argument 2 to the follow record at controller `+28`, field `+c`. Arguments 4 and 5 are signed local X/Z in metres at `+0/+4`. At `1000d2ff` follower `+170 == -1` selects direct command hex 1a, otherwise mesh command hex 23. Triangle maintenance is at `10060fcf–10060ff2/10061eb8–10061edb` with reuse/search at `100177f0/10017730`. The sim samples its AIM triangle when the command is issued.
2. Registration at `10019443–1001944d/10019593–1001959d` uses records `10260a50/102686c8`. Fields `+50/+54/+58` are ID, flags, handler. Direct has 1a, 2, `10021630`. Mesh has 23, 0, `100239a0`. Direct uses the separate gun target at `10024e50–10024e88 → 10026690`. Mesh skips the generic flag-2 branch at `10024e8a–10024eab`.
3. Mesh `100239c3–10023b79` probes the rotated offset at leader Y + 2 (`10023900–1002393e → 100ea910`, mode 2). A clear probe calls direct follow at `10023baa`. Obstruction takes the mesh search at `10023bc5`. The sim uses a solid ray and existing navigation for detours. Exact visibility masks and detour transitions are unverified.
4. `10021647–100219d6` rotates the local pair by the full leader basis, translates it and writes `+8` for **3D distance < 2.5 m** (`1022c3bc`). `1000d3c1 → 10010e30–10010e65` reads and clears this flag. The sim stores the AI observation per vehicle before physics. A later read consumes it even if the vehicle has since moved. A blocked mesh probe leaves the prior result alone.

### Approach speed

Let d be 3D slot distance, v leader speed (virtual `+bc` at `10021766`). Direct follow writes steering at `100219e7 → 10026f90`, tests the resulting magnitude against 0.4, then requests speed through `10026f10`. The constants are at `1022c354`, `1022c380/1022c388/1022c390` and `1022c3b8–1022c3e8`.

| Case | Speed request | PE range |
|---|---|---|
| v < 1, steering magnitude < 0.4 | stop for d < 4, else 0.3 × (d − 1) | 10021a02–10021ab0 |
| v ≥ 1, steering magnitude < 0.4 | 1000 for d > 150, v + 0.7 × (d − 2) for d > 50, else v + 0.4 × max(0, d − 1) | 10021ad5–10021be3 |
| Sharp turn, d < 100, v > 5, forward dot > 0.7, slot behind | aim 4d forward from slot along leader axis, request 0.75v | 10021be8–10021e47 |
| Other sharp turn with d < 100 and v > 5 | v − 5 for positive closest-approach time, else cruise | 10021e4e–10021eb5, 1001fe80 |
| Remaining cases | cruise via virtual +154 | 10021ab2–10021ad0, 10021eb7–10021ed5 |

Implementation limit. The existing route driver uses waypoint steering, obstacle checks and a throttle ceiling. Applying raw speed requests all the way into the moving slot left the two T14 escorts within tolerance for only 31 ticks of the required >800. The simulation therefore retains its moving-slot correction inside 0.65 seconds of horizontal leader travel at speeds ≥ 1. It aims ahead and adjusts pace by 0.8 times signed longitudinal gap. These are simulation parameters. The arrival test always uses the actual rotated slot. The speed fixture checks raw requests separately, including the 50 and 150 m boundaries, stopped leader and falling back into line. Exact low-level pedal, steering, halt and mesh behavior remain unverified.

### Trip script locations

| SLC | PC and member-relative call offset | Local X,Z or source |
|---|---|---|
| t09 | stream +600c | zero follow calls |
| t11 | 5623 +107e4 | 4, −12 |
| t14 | 6352 +13634 | thread initializers 51/52 at +57c8/+5870, globals 139/140 at +6fa0/+6fa4 supply ±5, Z = −7 |
| t16 | 5726 +12c64, 5753 +12d3c | 0, −6 |
| t16 | 6061 +136dc | stack references −9, −8, runtime values unverified |
| t16 | 6804 +14e14, 6869 +1501c | −2, −10 and 6, −10 |
| t16 | 6907 +1514c | 20, −8 |
| t16 | 6941 +1525c, 6978 +15384, 7016 +154b4 | 5, −8 |
| t24 | stream +526c | zero follow calls |

The T09 and T24 stream scans rule out a literal follow call in those files. They do not imply the absence of scripted route or convoy motion. T14 has a live escort regression. The remaining offsets are static evidence.

## Campaign exceptions

**T08, inherited main row 25.** The unmodified mission references `t08flyer.vdf` at `t08.msa +22701/+281ae` and `t08brute.vdf` at `+27e41/+27f6c`. Flyer receives 11500 + 7500 = 19000 armor (`cfcoupen.cdf +20f`, `t08flyer.vdf +bd`). Brute receives 12500 + 12500 = 25000 (`colightn.cdf +245`, `t08brute.vdf +c6`). The additive write at `1006db40` changes the fight. An intermediate run before the armor fix reproduced all 390 legacy rows. The final comparison against Wave 139 has this single delta.

```diff
-Trip t08 [(40, [1]), (21011, [])] [(1287, 4, Some(6)), (1287, 6, Some(6))] [] Some(21011) [(21251, false)]
+Trip t08 [(40, [1]), (21011, [])] [(2223, 5, Some(6)), (2404, 6, Some(4))] [] Some(21011) [(21251, false)]
```

The Wave 129 assertion pins both new kill ticks, victims and sources. Mission phases, global 145, timeout, final verdict and recorded commands remain unchanged.

**T11, three synthetic setups.** The survivor checks `isVehicleDrivable` at `t11.slc` PC 6000 (`+113ac`), starts a timer at PC 6004 (`+113cc`), checks time at PC 6028 (`+1148c`), and exits at PC 6032 (`+114ac`). Waves 68, 69 and 70 previously forced that branch with engine damage alone. Each now retains engine damage and sets combined HP to 10% to meet the decoded condition. Existing outcome assertions remain in place. The new predicate test independently checks a disabled engine at exactly 15%, one HP below, attached HaVIK, destruction, and the speed boundaries. No campaign recording was edited.

## Verification

All Rust commands ran inside the remote 48-core `i82-builder:latest` container on `dave@192.168.1.252` with rustc 1.97.1 and Node 18.20.4. The game archives were mounted read-only. The local simulation sources and the tested tree matched by checksum.

* `cargo fmt -p i82-sim --check` passed.
* `cargo clippy -p i82-sim --all-targets -- -D warnings` passed.
* `cargo test -p i82-sim` passed all 473 tests in 263.64 s with no failures, ignored tests or filters. There were no doctests.
* Native debug and release ran ordered test filters with `--nocapture --test-threads=1`. The isolated WASM harness used the Wave 139 test exports plus the six new fixtures, `cargo rustc -p i82-sim --target wasm32-unknown-unknown` with and without `--release` and `-- --cfg test`, and a fresh Node instance per fixture. Test-only import glue supplies the same archive bytes and captures output. The WASM test-export build emits unused-code warnings. No export shim or generated artifact was added to the repository.
* Main order uses Wave 139 with `wave140_attack_reads`, `wave140_commands`, `wave140_fleet`, `wave140_follow`, `wave140_nav_and_radio`, `wave140_vehicle_predicates` inserted after `wave139_wreck`. Supplemental order is unchanged. LF-delimited fixture-name SHA-256 values are `edcfc12fa8adb47a95062703cf3d5d3361a94ce6abc6177c17db17e1c27fda0b` and `96d5259f112acd81abe2e8def5c630b6d367a2e41dae541b3f09e10be7186080`. Retain ordered lines beginning with `MISSION `, `Trip `, `DAMAGE ` or `t06 ` after removing native harness prefixes. All four outputs matched byte for byte with `cmp` on both sets.

| Set | Fixtures | Rows | SHA-256 |
|---|---:|---:|---|
| Wave 139 main baseline | 136 | 390 | e9cd18fe25602664e504e05a1a0c55c6e6fed1735f642da35bfdc8340ab06a24 |
| Inherited main after T08 | 136 | 390 | f72b88387a99904dd32d251fd3546eaa9b042f2d645651e900091f633a427e1e |
| Wave 140 only | 6 | 6 | a6e3a6e447ae0bbec6a458c1ff33e43b1f011329f822f5423951637002b136b5 |
| Combined main | 142 | 396 | 84fc758fc482fd042b1ee546edb8f6545f128f8ec5881d387912554c726ab706 |
| Supplemental, unchanged | 6 | 13 | f810477a86d5af73225782f512d3a3f5c15e4cfb4fed8e75ce3b41b7a5cb35f1 |

## Wave 140B host hooks

* **Garage and HUD** — use the resulting spec for displayed armor, combined health and mass. Audit any writer of VDF Weight or Armor for double counting. Keep boarding prompts separate from mission predicates.
* **Client and web renderer** — consume actor animation pairs and verify child propagation. For follow diagnostics, show the rotated slot separately from the steering aim point.
* **Audio** — compare channel 2 completion, disable and stop with the deterministic CB timer. Keep device timing out of lockstep decisions.
* **Mission tooling** — identify the two empty selectors as compatibility commands. Avoid introducing helicopter-height or simultaneous-attacker behavior through a host setting attributed to this DLL.

## Archive evidence

The following manifests use lowercase directory keys, hexadecimal absolute starts, decimal byte sizes and SHA-256 of each raw member. All 294 manifest entries and 21 dispatch records were checked against the binaries. The directory chain starts at the little-endian word at archive offset `18` hex. Each block has a next pointer and the count at header offset `0c` gives the number of 36-byte slots. Member offset and size are at slot `+10/+18`. For scripts, the final column is instruction-stream start and instruction count. For chassis and variants it is the member-relative start of the first geometry filename or chassis filename and the resolved asset. Geometry references substitute SBX for SIX. The MRM entries identify matching terrain inputs only. No executable behavior was inferred from the terrain bytes.

### i82.zfs mission and garage inputs (8)

```text
Member            Start     Bytes    SHA-256
carlist.def       00579a78      558 a94cfa785b49646ed081f07e80f20c9401c0ec27febd66d44bb0b29d1465e29f
garmor.wdf        0085a160      717 8b8a483b0f855f524c2e8d092f901c9a5d6c7966b47998b520fec6904828c5be
t08.msa           0155ae20   167119 c22a841bf6259bcb959fe14119517e1fbc01a8056c06f28d600e26f4b588bd38
t09.msa           0159b2d8   101603 9e2580267144cf9afa6d2cee4665efcc3ef29f04bbdbb021a7c764c4274acc99
t11.msa           015ca428    84351 66e6b02ddc1b8416161bcd1d142a69938c2ac0256570558bd0ce4d0b77b60046
t14.msa           0162c878    48157 acbdc3bd8e78f9a265e032f33ea6e5256702fd299a5a03cdb965fef3b60884c0
t16.msa           016661a0   129303 3b94e9360f3ad5d90f53e945710d3e8e497654f6bf1e36ead4d277c3f5075ad3
t24.msa           01b53598    98041 8bb20eb32ea38b6caebb6c7ee4969e3ca8afa23b986d6281be1105bffaa875b8
```

### mrm.zfs terrain inputs (6)

```text
Member            Start     Bytes    SHA-256
t08.mrm           0448a7e8  2986916 354f585c60f3756951e387a90e235f4cca4479cdff933c0c9c1c5b6fd1dd10ad
t09.mrm           04763b90  3001899 2cc2cbfae34bcea246034e9e3968b24432deb65e58910003b3e6b787b0b07bfc
t11.mrm           04a409c0  2993230 302f9d6eb1d707506a37e5bbb46aa16606b29d18f89e01dcda2e7b6cc6bd91b9
t14.mrm           04ff83c8  3038856 0db284631c21755f7e1f0331f1d26de89f8283d20a028b5292fec4e40c8afb2c
t16.mrm           052de258  3005797 a9aa332f94baeca4df24d2fb561993729ac2bf6f2e433721661a061ea8f1a8bf
t24.mrm           05e52e38  2994193 ae5bcfc2704a5e71e73bcd1de477c6c51e19ca4bfa6d4eabd84ec0b64c5457d7
```

### i82.zfs scripts (21)

```text
Member            Start     Bytes    SHA-256                                                           Reference
a01.slc           00030f30    48352 9012cfda1eb190d8b3d3d30896868015d098c22756155f3bebb3fbf70421ac5d +3558 (4337 instructions)
a02.slc           0003ce48    44016 33a4223a1de86808388810e649994d9cc1758d34a3efbd4de8c20b31de05e184 +3248 (3893 instructions)
mbrawl.slc        00fd0e78    40948 2ca9416ed6b5e5d85c837913120580ef121010ac47a96658704c9f21dbb119d5 +2914 (3804 instructions)
mpotat.slc        00fea508    43076 d07e537a12f25ab417becb228d487633e3797158d0e841d59ed26c96cfc1a195 +2914 (4070 instructions)
t01.slc           0123ea80    68616 d59a7a99c41e8d5c12392a58a0eb4b31ef01219d49cdf470c4a3f7393e939d4d +5300 (5921 instructions)
t03.slc           012ed038    88476 e061de0efdcd10aa7db7a4628502cc33634802f8b907d076987041bc68a62b7f +7834 (7213 instructions)
t04.slc           01327710    65308 34e3ab9acfd7cea7bea5946c16d9749d4c66e9c7184e51c2d5dc9ede13e6ec01 +4b4c (5754 instructions)
t05.slc           01385680    79828 956a7267910e206be01ad9bc4da83c5068ae48c2bafb1e8112f0c1f026686ac4 +5ba4 (7046 instructions)
t06.slc           01455668    82656 690d452328443ff1f32f9354286f3e9913be131884c80f1f113da2cfb97de210 +6ea8 (6791 instructions)
t07.slc           014c8460    70856 4d9bca99605b662f9a16436ca7a18ec2ed14897f14cbf37f3bdf996ab5fc5b2e +4e10 (6359 instructions)
t08.slc           01583af0    94712 b7634c4ca6ab27dfdaa669401ef08ed79adc7f5e8b3ad98ba79e8b568980a1f1 +8678 (7536 instructions)
t09.slc           015b3fc0    80636 f632beb10d0f3d49c61a2ea0255d00e1dd89c20bfdf2027f8cd6618d6ba4ecda +600c (7006 instructions)
t11.slc           015deda8    78684 d547a651be2e6b52d747bcb3711192b4d8557d2383423b68998127f7c5c641ec +582c (7014 instructions)
t12.slc           015f29a0    84172 aa9f8b7040456e63c960623137e8d2dd766895bfa66d32a5dc00c0c4708698a7 +74ac (6788 instructions)
t14.slc           01638498    83268 8f7a62cb2a33162f6029aa116b496f3b52cc0ea5d8a9cd01df018397b7196b58 +6fb4 (6834 instructions)
t16.slc           0164e690    97036 675d624e11cfb6bfbef5ab9520005b568247f8c4cf7410f946d81c643d50bf7a +7974 (8243 instructions)
t17.slc           018e1f70    66460 db334eb8fb5f934c9c39a7a6051fc0cbe1726037ea0ac6374174aacb29df2ce7 +55dc (5560 instructions)
t21.slc           019152d0    84132 47994352f5333c5c116674d3b6c3046ec8725595bb66c578da0f1dd9f487004e +7944 (6636 instructions)
t23.slc           0192a7e8   112432 9f65c2a699cd970c8435e3ca966d2601330edea838b2d4dc3c0da864c763f380 +aa28 (8609 instructions)
t24.slc           01b43688    65292 2410a750db4f9b4f69ab1eca041fe07fa9c110159519e5df47cff0a2e9823620 +526c (5524 instructions)
t25.slc           01c6c848    50464 f82818320bce6924b930fd63ef83db09e5a4a2d0255af7740e2668d6a3cc60ee +2dc8 (4843 instructions)
```

### i82.zfs chassis (39)

```text
Member            Start     Bytes    SHA-256                                                           Reference
aaebnkr1.cdf      000dd718      373 3f33392a76d46b6edff5fea9414d09a52ca9de06348178df0e7c98747826cf53 +55 aaebnkr1.sbx
aaepbkr1.cdf      000ece90      357 191e51fec01add9bcaab0baa3aa509b53a354e5692b8dac457e6edc48607b8e6 +55 a_pbnkr1.sbx
calisbon.cdf      00579188     1540 392ae2b255e266d4046c5612d9f293c12a10d235c3719c6e6837638a9656dee9 +51 calisbon.sbx
cccameon.cdf      005843a8     1545 781259e2b1acfb12a475b1e023ba1ea32b9d7e38818e3c2f02274ac158ed53f3 +51 cccameon.sbx
ccelpasn.cdf      005c49e8     1458 56a35037e6990dae360f00b48100fd91d9b4b92ffb4993943a6d236afa9d6eae +51 ccelpasn.sbx
ccmantan.cdf      005dcb10     1567 758f6fac1745d27badceb6058a941a09284cbfe23994c4f06efdb7c8e31f62af +51 ccmantan.sbx
ccroyaln.cdf      005e7238     1518 c541ca96a0c9bb247d7ccc503545470b572290194ec6bb6663023f6a00b8cbe3 +51 ccroyaln.sbx
ccvann.cdf        005ef9d8     1514 f1bb11610edd624d5cf5e046669e842e79fd9f5db87fa953d636b4f9146a8910 +51 ccvann.sbx
cdelndau.cdf      005f9b10     1505 791f824a9a50b1a8883fa206dbe4e89610ddc93f071bcedc346f6381645117b1 +51 cdelndau.sbx
cecharp.cdf       005fa0f8     1557 942219246437f8241f149a678815567b9313ccd9e8cf257dddae616b9976b5d7 +51 cecharp1.sbx
celansel.cdf      00605b98     1542 a1a9a3fa6223abc6e5eb05e06a99246008cfa6e062ef7a979d613202ed15724f +51 celansel.sbx
cestein.cdf       0060db90     1558 fd053d3b55020b7593eca91e2711c3462e5f25f4ed6231107c1892c9cde36501 +51 cestein1.sbx
cfcoupen.cdf      00622818     1572 0d4197d9e66305164bb442f24f26e38c598aecd37e1515c6123238f37790c33f +51 cfcoupen.sbx
cfdclydn.cdf      0062c640     1560 63f831620d1a626ac1f6e8da9326830ed0e5bc5cd7838a28ec587c363668e06c +51 cfdclydn.sbx
cfhtownc.cdf      00639478     1547 1e3936aa42d507518446a5e3a8874d68d35b7fb66c46f59a78adc5ab8fedc62f +51 cfhtownc.sbx
cfpalmnn.cdf      00643378     1605 4e2011ddacfbc05947e59a02b06d2c03af14b4c6929e44705efd39fe03e9249d +51 cfpalmnn.sbx
cfwagonn.cdf      0064ea28     1574 e45fd2d65af01481e8faeb24987810121d5f6822fe019bbcac21bb860dc9c51c +51 cfwagonn.sbx
cfyponyn.cdf      00658ec8     1492 9c5c352b8348ba527dc4182dea37d052e8f9454c706e3c1873e7f95c61dab3ca +51 cfyponyn.sbx
chelicop1.cdf     0065a308      469 b8c6c63602e666fa565454291543223aa5af0857bafab99c625d56f4f62f58a2 +55 aavhrcg2.sbx
cheliufo.cdf      0065a4e0      457 4178e0df0f3ecb8be062af96154ef43e666fc92088d05e698319e315209cc1b5 +55 aavhrcg1.sbx
cifiarel.cdf      00666410     1558 bf403167ec2fe388e4a82084cb4750db0926ef2c454c73f9d76be3bd123352d4 +51 cifiarel.sbx
clperrig.cdf      00670e78     1568 1bf9935e5a099b53aa4bc1b43b3a914e036cfc56f90eee7e38857d402c5b963e +51 clperrig.sbx
cmcargon.cdf      0067b230     1448 36d15d89ef0dc83a6dd751f9239065082fb63a2ac9f4c7601fd0fd38ed17d806 +51 cmcargon.sbx
cmxmarxn.cdf      006877c0     1653 066c44c5007c5b015c28e50cfd96a86d1f167ddd382de2fec7f0f58f7f9c6e94 +51 cmxmarxn.sbx
colightn.cdf      006923f8     1660 6231ba09f570fd03b791e8ad97588cc86a485791a910cda8e871a58fdd576d0c +51 colightn.sbx
costagn.cdf       007172a0     1569 e508764924ce9b3b3855dc83c47358cbf23a135cb22aa9e04cc29dea3ba6e18f +51 costagn.sbx
cpcustom.cdf      00720f58     1579 07fbbaf1e471f3918f2245d8cab5758204ab85689c9144d1d103844a1c216417 +51 cpcustom.sbx
cpolice.cdf       0072ccf8     1542 705b87d56f1dae72ebb244d9542866431338584b4c7cad154e91809f10ca6c6f +51 cpolice.sbx
cpreliab.cdf      00736d30     1603 5a32f3a4cb7b85e013a5bb1d18976eeb78b83fa5aa3ea444ca421ba190f57a5f +51 cpreliab.sbx
crobot.cdf        0074da78     1396 dce703755b8d4a8d64654d3880f1a5193daeb3447b7adacb0a67bc4433f0ac5a +51 crobot.sbx
cshiva.cdf        00759040     1548 5e25aa146fc7e49c84f7a335c380bb9e9374803246d29fd25f98abdbf722a405 +51 cshiva.sbx
csx420xn.cdf      00766d30     1565 cd6f813e794235aca4a9bcbc6523a558158c83fe95912df04a3e1d13e83c7ae0 +51 csx420xn.sbx
ctpanamn.cdf      00770808     1574 f8cc4f00fd83bdf9a5e3ddb9376a6c7e1da8d07317b6855eb06736efc0b05e39 +51 ctpanamn.sbx
cvw813sn.cdf      0078e5c8     1520 6b881440562c86ae2c12a63e5f9164cc0820733f1a35d2c15bc913be53919964 +51 cvw813sn.sbx
cxbusn.cdf        00795438     1496 cc60291fe83550684206b54b310d56c84558b0a5ff47de0f7d4a00166e5522b8 +51 cxbusn.sbx
cxgolfct.cdf      0079a798     1567 ec713a3799027a3caa11fdcd3e0f3f5f892efad17e06abfbf034bddaba38221f +51 cxgolfct.sbx
cxmilkn.cdf       007a6650     1438 8bbd05f09944479d965ff0c0af2ab7f2c3143fd7ebde40b486356cc20667604f +51 cxmilkn.sbx
cxmindr2.cdf      007a6bf0     1703 f743c97ea209f6fce86b397e24d869a493ec6fcc8cbb873bd73a38908e1d0b95 +51 cxmindrl.sbx
cxmindrl.cdf      007c3ed0     1728 3efe63d9b1a0b2a4bf1f8e20d975ee25122287f07abe37652b4a4c407f234faf +51 cxmindrl.sbx
```

### i82.zfs geometry (38)

```text
Member            Start     Bytes    SHA-256
a_pbnkr1.sbx      00457be8    41653 5f89b3da91feb2810c9a466d215ed96528bb59ac78d7f2300d16fee8f1afa158
aaebnkr1.sbx      000d57b8    32605 3794a3ba4be6fe050fa4930997059cab33a33c99d664ca6c6ac01ae75d912194
aavhrcg1.sbx      001a6690    29030 5286225517cf1a4b61230be0553a65c4ed0d184de0d38085e0727ef915de4bdc
aavhrcg2.sbx      001ad7f8    56065 14074ba9ff34a4a32084d9e26c2f24c70a7fd0f81bc270d2a736c8a7abb7cb72
calisbon.sbx      0056df18    45676 46d5e0779281585958b5a169e01f7893b1958976f061f5b4b62f3fb6279221b2
cccameon.sbx      00579ca8    42745 dba2105e1fe62dca5d72334e3e9e4e82d2fe24a03220a4d2335320c6c695d244
ccelpasn.sbx      005c4fa0    54440 433ff9cb8175384a1d2420978b2a266efdb610e95368f0597d34ffd8d8094b63
ccmantan.sbx      005d2450    42681 a2f51d8917e3236928b18c09b9a339d11cafc782c1e95f30e8bd80e3b20ef238
ccroyaln.sbx      005dd130    41221 9901a7ee9e3cec27a6192bd4920a891b9fb4b01fb836fd91ef681e2ab845726c
ccvann.sbx        005e7828    33196 6422b797fc4856799b48ee7ba3b20eb38fdd686499d30cb747048dccc18ba695
cdelndau.sbx      005effc8    39749 2c982a90c8edb69bfa182ca102ff7e0ef5ff4792b8bc866bec76581213184725
cecharp1.sbx      005fa710    46208 d2002ec7c9205ac4ae82c644fdf65d2cf7de0a2ecbab992aec2c522c68552737
celansel.sbx      006061a0    31214 ac1981bbd8539c0995b874befa81c629c497788db7d136067926f0bd8b540cd6
cestein1.sbx      0060e1a8    43039 17758c6dfac196de0a120e4399b69b967e37c234eec78656cd4162d67aebe17e
cfcoupen.sbx      006189c8    40524 306e6b920bab12eb183ea1ee3fe16745b89f1e10726355585e8dbf62a30052e2
cfdclydn.sbx      00622e40    38910 3168d3d6f5492789b772c3f3f54039ffe1375c06644a1cba76ee3632641baf83
cfhtownc.sbx      0062cc60    51216 cd0a8ba11d6f582db78145c7dc5aa6870ce8c2ec75abd5003fd970275bb96381
cfpalmnn.sbx      00639a88    39146 c7cf9092e0848e7401299debdc9a7803c98294df755761651ff359913b52bc77
cfwagonn.sbx      00646170    34999 569e34950fa24f8b6d4eab662769221e2713f53949c095d772f2456a0e2f8311
cfyponyn.sbx      0064f050    40565 df68b89ae8ae3cb7d4d864ae482e97e61dcb196161d934e8e6b1359eb69fd694
cifiarel.sbx      0065b348    45251 169862d055b13dc4f791e31549abc436e948cbe76ca8e8c031d11e2990c26cb6
clperrig.sbx      00666a28    42061 819a1e9214216a544a26909179c1d88c7850dea3de86ff8c9767d963da1b97e6
cmcargon.sbx      006717c8    39526 19da68ee806da0e818e59345c04d56370944a684103a86dff3a775392f642405
cmxmarxn.sbx      0067b7e0    49119 5df8614bd72639b977be7f665d6e52f621c857da3ea0cb7c7990035181d725ba
colightn.sbx      00687e38    42426 78ddd7fad19f171fe7dc872950a7b35f63496d99c0026f54f884112c00fd663d
costagn.sbx       0070cc40    42585 f416894444f947deda97fa8260cd397870403c735e111fcb2eb55a3dd1cb8af5
cpcustom.sbx      007178c8    38536 b0729260e73bce877870557a71cd823a4ce6a9db31de0193bff6b66dbb59484f
cpolice.sbx       00721588    46952 16abfc4909d7153286fd93ab8a585c8666a15fadd5ed762e4cd73cc253e99c83
cpreliab.sbx      0072d300    39465 ae4fa0a0a662cc80c429a6bd222dc35d0d47397492964fbfb0369588f0ea1c75
crobot.sbx        0073bf60    72471 a64b62bd869fe69a213943eb6e4f0cab04898c68cab98838ccab60d25e4ca8a4
cshiva.sbx        0074dff0    45131 869fe9cf6b8d941f29e62ddc9ca3e39e857f856679329cbf4176b2dacb8386df
csx420xn.sbx      00759650    55000 3020e51c946c84c5ebf9f9ab3beceef75c5acabee472e6f005eed49abc0837a8
ctpanamn.sbx      00767350    38069 f8116dde3ca1c5c4bb678f9af0d0a1046c348cc6894601aa1357c9d2717b69a4
cvw813sn.sbx      00783e88    42810 e1ad45f0dc3f748fdde8fdab444e46ed2c3e02244c8c7ce4f702dd23c05ad24b
cxbusn.sbx        0078ebc0    26742 b502d7f13afa534b2f8a9d092bdd64d9bef07ff68a79e3979f578a95a0914085
cxgolfct.sbx      00795a18    19833 0001e7b46978887dd8769be78bbb6ec51e5555d1bfcbbd238eb3a36b484de6ca
cxmilkn.sbx       0079adb8    47248 4f1b6ea1a1a6a8b8deeced9f8cc5374e10cabc016096927fac3cc304fb7ffb10
cxmindrl.sbx      007a7298   117809 cf91c581a840223b7530916c6c7dd9618b9d9d844976f66764140f47ea9a6a48
```

### i82.zfs variants (182)

```text
Member            Start     Bytes    SHA-256                                                           Reference
16groov2.vdf      00000e30      476 439b911c3301077d6c354025d2b65ae5449ffb7c27610a10dd85f0f7ce923be1 +56 cfhtownc.cdf
a02car.vdf        0006e9b0      924 e827714b759f8b1d1812c4e35d59661382ce39dd8c873502c85ffd64c1ab480e +55 colightn.cdf
a49guard.vdf      0006ed50      695 a02cfd52a89d8e65e9b6ce83657d0916b1223c1dfa3fe8a8b7aeadf5d36aae90 +57 cfdclydn.cdf
bnkgen01.vdf      0056d898      431 6755742cf9f91dce43063512bdede86edbd443f5a1aebf845cff60d348a64dd0 +c7 aaebnkr1.cdf
bnkgen04.vdf      0056da48      427 2d1a8038a8dc909e20b8f45fcd6cd71ca20ae43b86a49e66f72877fc75b55109 +c7 aaebnkr1.cdf
busgen01.vdf      0056dbf8      527 4a07881085a83eb437ca257d3066f62d2b7f41459d08f83a923a2254493dc813 +a8 cxbusn.cdf
busstock.vdf      0056de08      267 73ab14da59567e3cbe59816b606419b149bc6a39ff9755e6d72afd157224ea68 +a2 cxbusn.cdf
camgen01.vdf      00579790      466 a447e01f1a536d49cfd42ccadb2ea7b2e1be8b5a1fb070cc202b0755413ea0e3 +a8 cccameon.cdf
camstock.vdf      00579968      269 49a53cfc308875d90664b68afb7fa53b374785531e04e8bd0ef720b72c390d4f +a2 cccameon.cdf
chpstock.vdf      0065b240      256 8953d65f681b3399eb0f2cbc4bfb301d4d6e67726a432ba5a1cf6aa2955a2a7d +a2 cecharp.cdf
clygen01.vdf      006714a0      529 3f90310e70f887e7a3e9728fc79930138f6448126806025ccd947abeac8a6581 +a8 cfdclydn.cdf
clystock.vdf      006716b8      269 59c60aa194fa80dd8c623f9decf3b5c8a5d1cc0d0198eff4575725093108005a +a2 cfdclydn.cdf
copgen01.vdf      0070c998      401 311e6ad4a0d014a940ae70b6d0e92cb64bfcd1eccf7cef28ec0f67837c66f29e +a8 cfcoupen.cdf
copstock.vdf      0070cb30      269 f5fbbd65d9be355eed282774c3c6332ae397b01a95a99dac1df40a5b8eba726c +a2 cfcoupen.cdf
creep1.vdf        0073b9d0     1151 25bf2a3e53943c2b07614cf5b21e26f7d3c78c90afb8329c084cc378d29bc948 +55 ccroyaln.cdf
crgstock.vdf      0073be50      269 8eef0619b676b752a466f854b43465f566a43422e6410b85e50c6aa8cd0af439 +a2 cmcargon.cdf
cusgen01.vdf      00770e30      529 f7462ea262615ca262d99ead30269313c757d77908a2b9f8beccd242936d872d +a8 cpcustom.cdf
cusstock.vdf      00771048      269 96965561f8776e6335c6c08654342db95672c561f1debd761e0083353aefae1b +a2 cpcustom.cdf
dellrs01.vdf      007c4598      421 07cf57f997cc369a94b9ac303368a381ef2a06b7da26386428a341e9e9a58e31 +55 ccvann.cdf
delstock.vdf      007c4740      269 be361d9171f848909d01d7df87e446f3054f42ae9bf7c3f4a0847b391895196b +a2 cdelndau.cdf
drlgen01.vdf      00842258      531 a15ef0919e3593d8eec933fe1ad4489a8c8e113982bf00c6ade0b92779bc63b0 +a8 cxmindrl.cdf
drlstock.vdf      00842470      269 b443ad55f464072fa45003490ff74cdf8fce72c0ce94de756d4f054e3e0a5ff6 +a2 cxmindrl.cdf
dsngen01.vdf      00842580      401 38676eca03424425755d6bf63b7eab4d600a6c4a507339d650aa6e13afe86a56 +a8 csx420xn.cdf
dsnstock.vdf      00842718      269 7054b0cec82748a5e9079a15b8ec4c333713cc5eac96984c4075ef5ad0fc856e +a2 csx420xn.cdf
egg1.vdf          00849a50     1025 47199a79c3fa326d0ce1bf0f23800832e22c4e58cf5661f0e2513e4b3e4bb9d6 +52 cpcustom.cdf
egg2.vdf          00849e58      873 417a3bb453379d72d5a0ad42f2cecf98904638af6a51d63a04a29a0ce6ae2522 +54 cfwagonn.cdf
egg3.vdf          0084a1c8     1038 125cd502625a797aef6600f83aca9494830da64ca309ea862037da0be9ff87a9 +54 costagn.cdf
egg4.vdf          0084a5d8      743 5f55b0a1b47897fdb3d431c8d3158cc9f25f0eac4ea462be46448cbdf3b7b78c +54 ccmantan.cdf
egg5.vdf          0084a8c0      840 580dbe59f8a177a0a3f6133fdea174897ef3c18fcccd5ac53c9f0b54191ca6e6 +52 cfcoupen.cdf
fiagen01.vdf      0084ccb0      401 632f5a0b4fa8f94a73a0861ff6959356090baa5203a2cc300ba8050924fc7875 +a8 cifiarel.cdf
fiastock.vdf      0084ce48      269 c12639a088326672aca44ab602170cc29214d2a962691dcdc60f709c1f685bc4 +a2 cifiarel.cdf
golgen01.vdf      008a9900      401 f04847da21ed409648b27e2cf9dcdbf3e0049e2cbc2afe09e3d9f23fea0cb2ca +a8 cxgolfct.cdf
golstock.vdf      008a9a98      269 f2b1d58ef40ad0db8e2da6b431ad04d36106de124785e7f6dfad0099baa2d25a +a2 cxgolfct.cdf
helgen01.vdf      008dcc10      481 4953029d84a694b4cc3343ee4bd53bfea6f2649732641996f7989e7fcfbedf4e +c1 chelicop1.cdf
hotgen01.vdf      008dcdf8      529 8b1c0049bb0c184a8afdcf69dfeeb4b625de307bda05ab627f4ea2acfce263a0 +a8 cfhtownc.cdf
hotstock.vdf      008dd010      269 b9084e6a5a797c77560e2d1f0fe6d1e5ab202241930ae038871f39dfb8a9155d +a2 cfhtownc.cdf
lisgen01.vdf      008f8080      529 329320b77744003ef58b68b4172eaed9db8406b55a75d7314b05076469720891 +a8 calisbon.cdf
lisstock.vdf      008f8298      269 042a4f81e87b25a3e333e8f6ea61872cec62cec83c1e6628033ef6173771bf73 +a2 calisbon.cdf
litgen01.vdf      008f83a8      529 509b46123306a59273df149c13086ba004456ec9fe0c75b42acfd12992a951e6 +a8 colightn.cdf
litstock.vdf      008f85c0      269 8032f3d6a839273cbe3d85d737fb812e62026de8aef7b2f1f2ff00636bf647c1 +a2 colightn.cdf
lnsstock.vdf      008f86d0      257 9da23a5e8b3c1ca8f9addded9f6b10871b5e6b244f210deb2910afc9f2d725cf +a2 celansel.cdf
m02golf.vdf       00a5dde8      533 d0bac89eabef2225f26684ba416513bc6710cf0c75ac28984506f890d678fdd4 +54 cxgolfct.cdf
m7runner.vdf      00fcfff0      540 d5858bb89ad2fc71da1c57a85844d28c92c924be2f740ae89dd4a381a8b8c6d5 +5a cdelndau.cdf
mangen01.vdf      00fd0210      466 48a617e659bc2964c52d34e0d47e267cde95f7b8020bd0431cf1eb0ec85fde38 +a8 ccmantan.cdf
manstock.vdf      00fd03e8      269 463d09009f73d0ef441e043e74f7e624df62a7411ed6e8512facd1d1b7678b52 +a2 ccmantan.cdf
mcreep1.vdf       00fdb098      823 6bb2fe983e7b8e6d4e5ebd188bd6550e3f260a2999e64dca69adbf606d7f5703 +56 cfhtownc.cdf
mcreep2.vdf       00fdb3d0      745 51a1824ace8a0796be849e459222a240ce74b7b074b5b613da8c8da59638762b +55 ccvann.cdf
mlkstock.vdf      00fe0b00      268 193114efc1a123d4ada8783c3ddce4baa36bc1c428ad8f29069c48d8ad8378fb +a2 cxmilkn.cdf
palgen01.vdf      01003048      466 2d8eee85f94fffef01424e0b5cf576f56e26dc1ef6e97af054e846d2b2e5bbf5 +a8 cfpalmnn.cdf
palstock.vdf      01003220      269 86c43032c802685cddbf5edd773d1a85b417e17bf642c027fd757b3bfd14f3d4 +a2 cfpalmnn.cdf
pangen01.vdf      01003330      466 32c4a9f8c4c6bf37ccd8cf0dd4f6adb7b9a3111fe1f467604c01178d97736346 +a8 ctpanamn.cdf
panstock.vdf      01003508      269 b01221485c4e3dc20c63576ec1f534eb6d8126b5bdbae0068e35abe210ab6332 +a2 ctpanamn.cdf
pasgen01.vdf      01003618      466 12e0b64bef8463bd2140b05d37a8f2753f1f839296975eb620fa51d5877b37b4 +a8 ccelpasn.cdf
passtock.vdf      010037f0      269 549ac72bec087a7cfaf39a2359300767bb6fc30cb6b7ffab0a622d552ad9192d +a2 ccelpasn.cdf
pergen01.vdf      0100e148      466 a8293fd3133eaba962a4d0510f48b39b7edb0bd32ec92b5992b58c191d04407a +a8 clperrig.cdf
perstock.vdf      0100e320      269 13e5cbaa1f86332c479390403b46cdcce71ede55cb1750be8050466ef85d1ab9 +a2 clperrig.cdf
pnygen01.vdf      0100e430      401 889d227d69a4e197078512e6bdd3f1fc35720421986404d270dbdab99ac2484b +a8 cfyponyn.cdf
pnystock.vdf      0100e5c8      269 6edf740370d1cd9acb411a7b28f1f4ac434f79cc0022f4012ecaaa4da9b5be03 +a2 cfyponyn.cdf
polgen01.vdf      0100e6d8      528 a4174a5e7f79946cc6b83887ab9bf4b96d686782f051583d8d70509c073e1056 +a8 cpolice.cdf
polstock.vdf      0100e8f0      268 0aa8c30b2bf0f79ec18cf6c04f290005cd4d8105dd0dbcbe832bbb9fcfbfa70d +a2 cpolice.cdf
rbtgen01.vdf      01017900     1148 4cf03b631e7aaf53f926695ff66006eeb71f12f20c40f9d26ef327b309276a04 +a8 crobot.cdf
relstock.vdf      01020af0      269 c17a62c1369f1f0748b8c29d4d5fe133cd5d62d2a86b30ea53fa5f61537b884c +a2 cpreliab.cdf
rngerwgn.vdf      01022c98      666 599ea37022c459725810cc15556b3e9a077e922c122ecfc9961fbdb5cca2d2da +54 cfwagonn.cdf
roygen01.vdf      01022f38      529 6f06018b1f93f01d306f9b2709513f6d090bd21e97fedac06a5dc322a810a1d7 +a8 ccroyaln.cdf
roystock.vdf      01023150      269 daf83b4e573ca28e2c9559f9bce119d04c832dc44dedd5e1d27eb8a917a9a0c4 +a2 ccroyaln.cdf
shvgen01.vdf      01131c18      399 667ec0d7057b56ff470d940ccc502b40811247e76f0326496c928174171e9e89 +a8 cshiva.cdf
shvstock.vdf      01131da8      267 919284e02ae4b7e1287d5b5463b1fec0fc2cf054969440d838b31c6b53884f66 +a2 cshiva.cdf
sssguy1.vdf       0122e250      336 ae64a082cd2815c56d5e8c676e0e8ca6933865c1760585307f5e4393ce2481e2 +a8 ctpanamn.cdf
stgstock.vdf      0122e3a8      268 3b90cff2237964f0d1a11d2ff8b14edb0e000a878d92dfa06c6ccb07f416a383 +a2 costagn.cdf
stnstock.vdf      0122e4b8      256 27a5094d56b47dc0a06fd0050dbc2129becdc64fbd4cc6ea775bd71d0ffe8717 +a2 cestein.cdf
t01cam.vdf        012eb890      476 0124c3390b081a3d9e4962b6c21a1bcaf524a807f4722bd2470a1347add25c23 +55 cccameon.cdf
t01coupe.vdf      012eba70      475 75acfe26ba2e0f6b633d9cbbff19cb2ba83c87e0b9c53b4582e9b90220457155 +56 cfcoupen.cdf
t01custom.vdf     012ebc50      544 c0a54d151fdefb5115db86552e7d8b5d7722ff6a952ba97d889d0f21da9f8c4c +57 cpcustom.cdf
t01daisan.vdf     012ebe78      478 ecee5d8893729daca98c1389b005d4f840ea1dcc65f762eab3c54a7dff6dfd26 +57 csx420xn.cdf
t01delandau.vdf   012ec058      417 e78f848eb7c0aae9b2b5c815b08f30480bbd931162334afde7a40f91e872b9ae +59 cdelndau.cdf
t01fireguy.vdf    012ec200     1039 ef92f8cf2e4a0c31d7a833afc1c0b5173328b2010586fd30e7d0b4d8e53c7cf2 +57 cpcustom.cdf
t01lightning.vdf  012ec610      547 b65b8fd4c62d7ef2b158736c53a5052b5de1f88589c95df77d08acff9bbe7077 +5a colightn.cdf
t01manta.vdf      012ec838      469 2ba96c2bf2c5297b8ed06803cd34232027934ecc2e0dd42bd5aa7f0303945be0 +56 ccmantan.cdf
t01palamino.vdf   012eca10      422 670c58d76f610e7fb9eae810c2a346366af7701d2cd0aac608021eb961f0ae34 +54 cfpalmnn.cdf
t01pan.vdf        012ecbb8      476 d5a95e180cc344169657b2b14bf0bbc7da43fdcafc6e34107f8b1637f1ce26a0 +55 ctpanamn.cdf
t01royal.vdf      012ecd98      543 41236428191ccfa778eec097c11a854f7fa97c6b25f56b5557f5a9ba026352ab +56 ccroyaln.cdf
t03a1.vdf         013262f0      640 4b241b3da7c306bc5244f1b1ad7d34c4425cd059d0b78f2616b3cc79af0b868e +61 cccameon.cdf
t03a2.vdf         01326578      504 d719f1a9e0ce242ce4fe60ea91bba1ccb5353588e5c59f86d17c243dacf1d429 +59 ctpanamn.cdf
t03a3.vdf         01326778      505 6945630300d42c2b47d1a851b1871d77c8013da79ba961202da08b8370ce08e7 +59 cfyponyn.cdf
t03b1.vdf         01326978      539 1cc476f62a98a61a16e629a629acf10fb7ca5ccf51d803704d16d800190c8f87 +57 cfcoupen.cdf
t03b2.vdf         01326b98      475 0732aff87e1d19d21223157d3077594e11513ef6e31095e8b3724e46e1cb74b2 +54 cvw813sn.cdf
t03b3.vdf         01326d78      556 cfb9202bed5de969395b34b26e7727711ca834f9a0f26d487ec533144009a815 +53 cshiva.cdf
t03b4.vdf         01326fa8      579 0bae9cd543946613f160da4657d636e20c662b36be6180a7952eb03daf37a8e7 +56 cpcustom.cdf
t03card1.vdf      013271f0      670 ab12499db26a8402975dc72c53a7af0dcc45feb2bd8f3e53e0340b17408dc76c +54 ccmantan.cdf
t03card2.vdf      01327490      633 b54c347f908faeabcd1ca02a7f5c168fae4785204e34887a1375f0db5012aabf +5f cpreliab.cdf
t04a1.vdf         01358010      568 d247b2049e4ede09b9e7a0df6d0ec41212604877d83badf0c19f7550fbd941d1 +58 ccroyaln.cdf
t04a2.vdf         01358250      632 4bce73047b81640edd6b2b8f356d1f15ebbf69fcb94500505230d33b785ebdbb +5b cpreliab.cdf
t04a3.vdf         013584d0      499 12b9a30ee0fe5516a2098b652b60dbcfc3a52d0f103b0368a928f9fc3bac3cb7 +53 csx420xn.cdf
t04a4.vdf         013586c8      565 66d0db2643bcea80856a2a2db27a256bb8971979622e1c4b8841b0ff5c33973a +54 cfpalmnn.cdf
t04b1.vdf         01358900      578 fdaf73747201e9e4b54403e70134e9c594a27cf0d4180023593871a82ec7887d +52 cfpalmnn.cdf
t04b2.vdf         01358b48      707 c175c3af99c3736d5348beb6335dc37dd9b681f337161ded272be202f8d3be32 +57 colightn.cdf
t04b3.vdf         01358e10      501 2b521b1cf66686b659c0dcdab7630fe9d65430d673c22446dd224c53f9005bfe +56 cvw813sn.cdf
t05240.vdf        01453848      539 44a63d2523bad495be306f24bfe137c4a5c9d2e3be1450becb107e83bae4bcc4 +54 cdelndau.cdf
t05bus.vdf        01453a68      296 d90198db9f2292454bba07d307abee24fc325be201867df0957e5c7f927c7b14 +51 cxbusn.cdf
t05dead1.vdf      01453b98      534 f85284009434014d99d3e721fc49e4b028dcfc0a23c637ab66f83d0b09164ca3 +53 cfyponyn.cdf
t05dead2.vdf      01453db0      561 2981b014c050ef01c1679696f9c1f7fca42750dad6530c896c0ad9b9ac92a7f9 +53 csx420xn.cdf
t05lis.vdf        01453fe8      569 ac1a13b798d05e484b93e324bc7191ccdfddf922ba3a56a46dded626c827a9ee +55 ccroyaln.cdf
t05lis01.vdf      01454228      682 dcc29832c2edfa725b0550694e46c64313059feb3069c861971dba467a35431d +54 calisbon.cdf
t05pinto.vdf      014544d8      538 40168aa074960d20680b0f27f8c2f9bb38153cabb92967402757f4655d74edb6 +52 cfyponyn.cdf
t05porch.vdf      014546f8      593 00f0e0bb94cd817420ac105fa994887f4661b5ece355193ced05726e68cfb638 +54 cshiva.cdf
t05truck.vdf      01454950     1317 013663ec4a1fca1be7b53bd3ba1bb00393fb020ee44cfe985a7b22944b78ebe2 +54 costagn.cdf
t05van01.vdf      01454e78      599 dee3a1e4841fe711f048d4fa60bb592b842f40e4c36fb14f9c9353d9bc251077 +54 ccvann.cdf
t05vmw.vdf        014550d0      597 930807cee62fe426958d6b4a1240d7b77409d185b556b5686622ebb76ba6509e +54 cvw813sn.cdf
t06dick1.vdf      014aed28      906 0bce1ca56ec4af58b823a7c1e145bbc2ba0d105ce4db25be0a1cbcde7992d329 +57 cpcustom.cdf
t06dick2.vdf      014af0b8      623 4df419307655f2f004484b2e291ff2834deda66da710c0982c8561c4f79364ea +57 cfpalmnn.cdf
t06dick3.vdf      014af328      708 863432bfb31833a292bc0c412799cdf50948c1d524315e810c5c1e589f4888b5 +56 ctpanamn.cdf
t06dick4.vdf      014af5f0      758 dbab9da7599a0a4b0b4b5c3a2c114e8ea5b3d3d5eb72afed9907983841c5b3c9 +56 cifiarel.cdf
t06dick5.vdf      014af8e8      754 6d8f4a4f12a0846b68ea97868355ce092b7772f19fa27b995a5b8517affddc09 +56 ccmantan.cdf
t07a1.vdf         01557af8      469 83116b4b92813dc521a8a07e3f1b7cba3e73329566e90c739b4fe129b5a36861 +57 csx420xn.cdf
t07a2.vdf         01557cd0      557 9b4082dabb90ee5af7b26eebc43fb0e5413af143d05df5da37ac1b00cc8a5f48 +57 cfpalmnn.cdf
t07b1.vdf         01557f00      467 00d2f428df5367bce72bbef00798ff14c886ee0e01c11dcaf9633b4141a01fe9 +59 cshiva.cdf
t07b2.vdf         015580d8      706 7990860ec8778860e9df9ffdab676f0e04ec8b9cf946e09adbf554c259aa883b +58 ccroyaln.cdf
t07c1.vdf         015583a0      736 0ea6116d0f25229047580b3547fb65150dbf945d9525ba8e85696180bc0955fc +57 cpcustom.cdf
t07c2.vdf         01558688      870 a25e0542db05639f6a16670147e60c5187fd607c4a84a5737e16e04841862442 +55 calisbon.cdf
t07c3.vdf         015589f0      544 46a1b8d222d0c470ca98be1b9f805f2e62724dc9090b875c40f24fe12cc7ac04 +54 cdelndau.cdf
t07opp1.vdf       01558c18      801 c29910e3bed6e83c5cb3c3d335b87ea70179b239aa086e36075dd859fa80d563 +55 cpreliab.cdf
t07opp2.vdf       01558f40      907 d2ccee72d2f9aa95910216f73f22efb412d3271ba5494ebc3124668380478425 +57 calisbon.cdf
t07rank.vdf       015592d0     1511 6eb6c252dcf861f8a2a541e72e303806b670a790eda73ad3af36d94ade5b0539 +59 cxmindr2.cdf
t07rank2.vdf      015598b8     1511 6eb6c252dcf861f8a2a541e72e303806b670a790eda73ad3af36d94ade5b0539 +59 cxmindr2.cdf
t08brute.vdf      0159ad70      760 5893e2afefe147c335bf02f84cc294c884f197eac0a70f5852f3181d63f29b38 +5c colightn.cdf
t08flyer.vdf      0159b070      612 43e1a0981d1e697634cd7ecb23a282e7b0214a78a4b0ae910a2139eca0e86747 +53 cfcoupen.cdf
t09crp01.vdf      015c7e88     1249 a1e3c6bc1d6b9389e636513267f6c0672ab214973f75609c1aa7d931104b5ccc +56 cccameon.cdf
t09crp02.vdf      015c8370     1244 3008821f32a07cb8402fc0dc8808de5f80915cb0ceef5c4cd9729f9d86f82b27 +51 ctpanamn.cdf
t09crp03.vdf      015c8850     1223 f51613beb1a4671c7651fe4d2f6286709e7176d2d77be46f612ce191bef431f2 +53 clperrig.cdf
t09crp04.vdf      015c8d18     1249 a9cb53263597ddf0bf144bb2a94384129276485e8d4e768cafb2490d29a1f817 +56 cccameon.cdf
t09crp05.vdf      015c9200     1244 b79888d247ebfbfeae42c6a8ba5e7f4a675c3779776ab840e06d84e20ec0a9a8 +51 ctpanamn.cdf
t09dude1.vdf      015c96e0      700 5b7c26550d98e4b1d9af846b600195fb141d3034b030d0fea45abd414afcb06f +55 cpreliab.cdf
t09dude2.vdf      015c99a0      659 07d63360b766ea5b0a1e0794956c6361e4eda583fb442e5740b51d6788bc8b82 +55 clperrig.cdf
t09lis.vdf        015c9c38      665 0c20ae3eb7099619f0d0aa1e6b425099c73b1d4799f93de927aed339cff893b8 +54 calisbon.cdf
t09mg1.vdf        015c9ed8      642 c7f240242b48a86d3338b22da17371dead3c5c948c6c46b0e64d36fe00403195 +54 cpcustom.cdf
t09mg2.vdf        015ca160      705 ffbea6bc4f654f739ce5473c5202108df3a9fbb0be9ff8d8d90f8fe5ce6f6fc5 +54 cfpalmnn.cdf
t11sss.vdf        015f2320      548 2927b3cd64cc09a685f2be36d6ec418fbc09a8ed4a6501f9992359c15a718912 +54 ccroyaln.cdf
t11truck.vdf      015f2548      697 fb37c99dd38105a92339d8c57d307f753e034d2b7ac87a76eb26deaf2fa13831 +56 costagn.cdf
t12fuzz.vdf       0162a428     1585 0a1125e2565d5fe671e3cde83c9c73bea4ffb5cb1239a0bf0349b21e8db96ff6 +58 cpolice.cdf
t12fuzzrun.vdf    0162aa60      562 31ffad23cc26ba837af41086d072d541917ea5099fa7e946c6dac7dbb1b340fb +5a cpolice.cdf
t12heavy.vdf      0162af68     2269 1873458b0e74206a944b4946cb7011d70d9d23d0f56f3b7acfeeebc1f66edfde +57 cpolice.cdf
t12jumper.vdf     0162baa8      685 6efc8c015e7cd80f446730def730ab83ad5a572d4d90e71c3eb10048f5b3b5a2 +57 cccameon.cdf
t12jumper2.vdf    0162b848      607 d011f6d6a5b5ebf4952a7607297be661a5e43a73659335dcb617310f21b11ba6 +58 csx420xn.cdf
t12light.vdf      0162bd58     2021 8ff1fdb0febc76d1f171919bb59031dd67b055c6aca8fda5d74307f046ba9867 +57 cpolice.cdf
t12truck.vdf      0162c540      818 ef5cfafba686cbf5cf9f7075074ec75a620545f5a9b8ac9349fc830b94cf6ac4 +56 ccvann.cdf
t14bnk01.vdf      0164cb78      396 2f1f1d730b61602eef8dd17eb09b9f1a2516beafc0eb0af76fd90182c4613c73 +ca aaebnkr1.cdf
t14bnk02.vdf      0164cd08      430 828e74e649239fc4c01074c0603afdbaf41d74e91df7f74fb76f5680ef411433 +ca aaebnkr1.cdf
t14grd2.vdf       0164ceb8      703 801e01be7dee58b7957fe61b9d9dfeada706121611fc6f4cfb39f2e85807232c +5c cfdclydn.cdf
t14guard.vdf      0164d178      583 a32868c7610b8c80b1bc0a40b6f40ca97f5984e9140da1e6f590ebfd25f112c3 +63 cfdclydn.cdf
t14leadr.vdf      0164d3c0     1104 1461d068567cdeb51ff06254300220057b79c5cc4328061c8af0d5f698f18d49 +58 cfdclydn.cdf
t14opp1.vdf       0164d818     1021 bfa07fd510212f3744f22d4e479579d83f5791fe9c616cbdd1712108b83a6115 +59 clperrig.cdf
t14opp2.vdf       0164dc18      934 2c1352834892af89837e25ff1b8769d2197d697c6b504532a55482403cccb78e +54 cfwagonn.cdf
t14opp3.vdf       0164dfc0     1253 156945890095109068b8260fdadbbe43fcfc7bd3fb7be502ab86c77aa0307fcd +5b cmcargon.cdf
t17truck.vdf      018f2390     1304 b7943946efe20ba319b6beb64ab81c2bd6a0bd5de8b30d01b8839688a925380d +58 cfdclydn.cdf
t21cam.vdf        01929d88      686 66bfdd0cd2571322b5ab2f81296e629891bbd63e7edb265f325374bc405c9cfe +57 cccameon.cdf
t21cly.vdf        0192a038      608 4d4a94858700295ab6103ed8a31fbcd5c25826a97f171e91026468a25189b32d +54 cfdclydn.cdf
t21wagon.vdf      0192a2a0      529 034ca2abc2f91989f47f35f76e690857bf0fc7d8334f8db43bd4905781754ad1 +a8 cfwagonn.cdf
t24bnkr.vdf       01be42f8      383 cc57fb21a781b9d8f94523ecdcf6142413cacb096e3a0ca7c294d9daae537c8c +ab aaepbkr1.cdf
t24bnkr2.vdf      01be4478      417 6105fd2b722ddc29bbd15bee69fba6e7f8ad406f05a63b8889a2519cc6caa3b3 +ab aaepbkr1.cdf
t24bnkr3.vdf      01be4620      419 a10a3e6397f6b06d9e6073a12f25a6a26eb08e6f59f145ce91aab32bf2abee5d +ab aaepbkr1.cdf
t24bnkr4.vdf      01be47c8      415 34b0460745fd30a636cb6781ce9bea1ea26347810e96a07ec6f81416f018ba22 +ab aaepbkr1.cdf
t24bnkr5.vdf      01be4968      415 d3a346e096340b1232dda1fe914abc6266ecaad07c399720a2c517a0738906e8 +ab aaepbkr1.cdf
t24fuzz.vdf       01be4b08     1349 4946fe0686bb935b6bba101fe69f314c63e232a71021cb6726ce07e8aca3fe70 +56 cpolice.cdf
t24fuzz2.vdf      01be5050     1249 986af79e06de96707aa97cbfed4c06f165e3c616a20480a0df2373ba48737e98 +54 cpolice.cdf
t24wagon.vdf      01be5538      604 0a180021d0b25f46b27fd3bea0360691572f4c74b99a5495575fd2edfab784e3 +54 cfwagonn.cdf
t25opp1.vdf       01c78ee8      970 edf94cec3f3686f9de979e5ef6a804238db2dbdc77ddac8de1cb0dc64cae178d +55 clperrig.cdf
t25opp2.vdf       01c792b8      402 22c3d574947ddd3d9dbc2738c482825481919b384425b9ab5ff919848c315c57 +55 cpreliab.cdf
t25opp3.vdf       01c79450     1030 e31e5ec093df90dfa07da45bcfe0b1fe160c1b4d5d0283cdedca4e347043bec0 +56 cxbusn.cdf
t25opp4.vdf       01c79858      418 c37599e8e6158ca48b8dcd635ec10f2ad15fe551f48044527e9c1a5d574d173d +55 cdelndau.cdf
trkgen01.vdf      01cfab10      786 2151a9e691f33e6bdef431363510195f8db2ed78e09a3de2dcd14695cf431ce0 +54 cmxmarxn.cdf
trkstock.vdf      01cfae28      269 4bc951d3447eb98319cceaa442428bd81a11339b1ee805463dcbbad3f2f54c47 +a2 cmxmarxn.cdf
ufogen01.vdf      01cfaf38      472 281a97dc6f78c0e8b354e0a672768f94d1b24755c31a15a58a3c918aee161c57 +ba cheliufo.cdf
usercar.vdf       01cfb118      538 3cb4484b88148610c196ea9da0b2e457cfa37c1eeeb2ab7e3d25ac7773031324 +52 cifiarel.cdf
val_x999.vdf      01cfbb90     1171 3972ca5fb809a1b4abc296094c6c845adc71253de491a80f4793e4a0d6dcb3a1 +54 colightn.cdf
valle999.vdf      01cfb338      742 b456a9684eb94ade76e2b2b6a2da007419edf85a92538cf6319f3960528d5c1e +56 cfdclydn.cdf
valon998.vdf      01cfb620     1391 08465aff606c42332c6e7f986031f0143c616b2a130dcb7cee48fe3fcf56a293 +5a cfwagonn.cdf
vangen01.vdf      01cfc028      527 048b82906c58f88de27752ad4c64a818f7cb01dcbf555b04c424f7662cd20c6b +a8 ccvann.cdf
vanstock.vdf      01cfc238      267 ded936c87eb54e485aa7b3424395ca0c3af6dec73d162c700b85d09a5d80fc63 +a2 ccvann.cdf
vmwgen01.vdf      01cfc348      401 c414254371004ae4ab3bacdb7dd5d5819867619326dec63092932d463e9caf0f +a8 cvw813sn.cdf
vmwstock.vdf      01cfc4e0      269 780d99d8fcee843245f25c1d3012369f89aae57cc00ffc5bd77d171f5b622395 +a2 cvw813sn.cdf
wgngen01.vdf      01d14188      604 989065e7d2c841a7d56b330ac38f134bfb2b62b550b0221bb122ef7061210909 +54 cfwagonn.cdf
wgnstock.vdf      01d143e8      301 d21260db25f191d32115845c07470d3d7760efc0136b90263ad55823528990d5 +54 cfwagonn.cdf
```
