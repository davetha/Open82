# Wave 146A — World labels, garage totals, AI aggression and living-car smoke

Baseline `9f50a047926f549ecc83e47ad2c929cc197f7a63` (Wave 145). Evidence comes from static x86 disassembly, the shipped assets and the reference screenshot. The retail binaries were not executed. The simulation adds read-only label and smoke queries. Garage and aggression findings describe the shell interface.

## Evidence and offsets

Both images have base `10000000`. Addresses, field offsets and file offsets are hexadecimal. Counts, text IDs and game values are decimal. Subtract the base for the exact file offset in the unpacked sim or the byte offset in the expanded shell. Compressed shell instructions have no linear file mapping.

| Input | SHA-256 |
|---|---|
| `.game-data/re/i82sim.unpacked.dll` | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| `.game-data/i82/I82ShellDll.dll` | `ca540b9d2bc19fe4721b1c63cb78549af3fd8fe1f9df7d90b552f47db25dc0cd` |
| Expanded shell, zero-filled 0x125000 bytes | `be86ecb234674a7b4867696a9612485ab3be3415ba2ff7adb650873f39964979` |
| `.game-data/i82/i82.zfs` | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |
| `.game-data/i82/variant/vaL_X999.vdf` | `86f19f32ec314cb774fa7b3068f6d9852305386adfa64f41898bb92f21a22f57` |
| `shots/real_1999/07_gog_1.jpg` | `98cb2696b897c568feaa0ba84290f168c2b315b6d3d9172313530f474cfcb765` |

Shell unpacker `10001828–10001955` is at file `+c28–+d55`. Reproduce the Wave 142 expansion by copying file range `[e00,15206)` to RVA d1000. Stream +15820 produces cf200 bytes at RVA 1000 and +be794 produces 11800 at RVA e6000. Read a little-endian u32 output length, a byte N and 2N nine-bit children LSB first. Start each symbol at node 255+N and follow successive bits until the child is below 256. Align the next stream to four bytes.

| Probe | VA | Sim file or expanded shell offset |
|---|---|---|
| Sim acquisition, VHCL, PEDO, CTFB | 100b6310, 100c08d0, 10096330, 10075f30 | 0b6310, 0c08d0, 096330, 075f30 |
| Shell armor, price, cash, format | 10029340, 100293a0, 10013220, 100e89b0 | 029340, 0293a0, 013220, 0e89b0 |
| Shell aggression control, emission | 1008f2f5, 10021b7f | 08f2f5, 021b7f |
| Sim object parser, VM globals, setAgg | 100daa56, 1000844f, 1000baaa | 0daa56, 00844f, 00baaa |
| Sim smoke setup, threshold, callback | 10057219, 10061980, 10198300 | 057219, 061980, 198300 |

ZFS3 has capacity at +0c and its first directory block pointer at +18. Each block starts with the next pointer followed by 36-byte entries with absolute data offset +10 and byte length +18. Hashes cover the exact stored bytes.

| i82.zfs member | File offset | Bytes | SHA-256 |
|---|---:|---:|---|
| cifiarel.cdf | 00666410 | 1558 | `bf403167ec2fe388e4a82084cb4750db0926ef2c454c73f9d76be3bd123352d4` |
| colightn.cdf | 006923f8 | 1660 | `6231ba09f570fd03b791e8ad97588cc86a485791a910cda8e871a58fdd576d0c` |
| editplyr.ldl | 00847c78 | 7633 | `88ac44d77a41d90f15da66ba5b12c8db44b00eb6c3050d0877232403534bacd2` |
| garmor.wdf | 0085a160 | 717 | `8b8a483b0f855f524c2e8d092f901c9a5d6c7966b47998b520fec6904828c5be` |
| i82.ldl | 008dd120 | 87063 | `7bc8d5222d9879ea7ced199e87194754e58fd6873df5264d5cbf3b9a7a5fc851` |
| litstock.vdf | 008f85c0 | 269 | `8032f3d6a839273cbe3d85d737fb812e62026de8aef7b2f1f2ff00636bf647c1` |
| mbrawl.slc | 00fd0e78 | 40948 | `2ca9416ed6b5e5d85c837913120580ef121010ac47a96658704c9f21dbb119d5` |
| mpotat.slc | 00fea508 | 43076 | `d07e537a12f25ab417becb228d487633e3797158d0e841d59ed26c96cfc1a195` |
| simtext.txt | 01132cd0 | 7975 | `7394bdac4c19c2e862740c1510571d8c3b9e5d59cfaccdf18e0985d4743dfdc3` |
| strings.ldl | 0122fdc0 | 56013 | `c57df871abdbef8deb4b9d03463ec9ada5497ee9d4f7cf393e6b14b1079c7b00` |
| t01lightning.vdf | 012ec610 | 547 | `b65b8fd4c62d7ef2b158736c53a5052b5de1f88589c95df77d08acff9bbe7077` |
| val_x999.vdf | 01cfbb90 | 1171 | `3972ca5fb809a1b4abc296094c6c845adc71253de491a80f4793e4a0d6dcb3a1` |

## Wave 146B host hooks

### M1 — Floating labels

Call `SimSession::world_label_for_vehicle(vehicle_id)`, `world_label_for_pedestrian(driver_id)` or `world_label_for_base(team)` for an actor being drawn. The local pedestrian uses the original player slot ID. Remote pedestrians use peer IDs. A returned `WorldLabel` borrows the resolved text and reports team, palette index, near-depth override and the current `cheater_flag`. Apply camera suppression, projection and clipping in the host.

#### Eligibility

The gate is Melee at `[102edd18]+198`, including offline Instant Action. It starts clear at `100f0582`. The command switch at `100729f7–10072a32` folds the second byte to uppercase and subtracts 0x4c. N selects `10072bda+2` then `10072bc6+8`. The separate +1ac branch is visible at `100f0d7e–100f0df7` and `100f4010–100f402a`. The port uses absence of a mission runtime so Trip's fallback mode cannot turn on labels. Mode comes from settings +1b0 → +4 at `10041b95–10041bca`, with dispatch at `10043e30/10043eaa`.

| Mode | Other occupied cars | Other people on foot | Trout bases |
|---|---|---|---|
| Scored (0) | Powered and in range | No | No |
| Kill Fest (1) | Powered and in range | No | No |
| Team Kill Fest (1) | Same for both teams | No | No |
| Hot Potato (2) | Powered and in range | In range | No |
| Capture the Trout (3) | Powered and in range | No | In range at home |
| Race (5) | Powered and in range | No | No |
| Trip / training | No | No | No |

The table describes ordinary remote actors. VHCL and PEDO also require Melee, a clear wreck bit (`+19c & 0x20000000`) and a nonempty resolved name at `100c0994–100c0a48` and `10096478–1009651e`. The local controlled car, local USER pedestrian and active immunity override bypass acquisition. The draw paths pass the USER manager to `100b6310` at `100c0a3c`, `10096512` and `10075fb5`.

* CAR vtable `1022d4b0` slot +40 calls `10055e10`. Regeneration stage 3 at `1005610b` and local camera handling at `100562f2–1005633b` can skip the VHCL draw call at `1005634b`. VHCL virtual +160 at `100beab0` gets the driver name via `10091620` (+798) or returns null. Virtual +f0 at `1004c600` resolves an occupied car to its driver.
* `100d860c–100d865c` establishes current body `102edd1c` and USER `102edd0c` from driver +338. USER virtual +114 at `10091640` returns manager +398. Manager +0c is the owner, +10 is radius 300 (`100b5ba4/100b5c17`). `100b5fd0/10092b00` resolve attached positions. `100b6140–100b6196` compares **dx² + dz² < 90,000**. Equality fails and vertical separation is unrestricted.
* The default path at `100b642d → 100b61a0–100b6212` requires a live non-owner PEDO with live vehicle +3bc. `100b62a3–100b62f6` checks the engine block at vehicle +3b4, requiring +64 nonzero, byte +61 zero and +68 nonzero before testing range. The port shares engine health, ignition, stall and horizontal range checks with targeting. The inventory shortcut at `100b6212–100b62a1` requires the **manager owner's team to differ from USER's** and a matching item in +370. USER owns the draw manager, so this cannot give allies special visibility.
* `100b6349–100b63bd` gives a non-owner live unmounted PEDO a distance-only check in mode 2. `100b63d0–100b6424` does the same for live CTFB in mode 3. Other actor types fall through to ordinary acquisition. `10075f46–10075fc1` uses text 63 + team. Blue, Red, Gold and Grey Base are entries 64–67 at archive +1133997, +11339cf, +11339dd and +11339ec. Use the base home position even while a trout is away.

#### The Loser override

`100c0913–100c0991` and `1009636c–100963d1/1009645e–10096478` select simtext 63 (`Loser`, archive +1133964) **before** testing the name pointer. The predicate is

```text
actor[+1a4] == 1 && (actor[+19c] & 0x80000000) == 0 && byte[world(102ee630) + 40] == 0
```

This permits a nameless immune car to receive a label. It bypasses range and power while retaining the common draw gates. `100823a0` toggles immunity for CUDDLE and HUGS, with the team loop at `100f4ce4–100f4d9c`. Turning immunity off restores the ordinary name. Unrelated cheats do not set this field. Regeneration sets the high bit at `10080f1b` and protection at `100676b2`. The result byte starts clear at `100cedb0` and is set at `100d86ed` before protection at `100d87e1`.

The query derives this flag from current immunity, regeneration and match result. There is no permanent cheat history or added replay state. Remote on-foot poses lack health and immunity, so the port excludes Collapse (animation 11) and can apply the on-foot override only locally. Missing text tables use English fallbacks.

#### Projection and depth

* `100c0a4e–100c0b21`, `10096524–100965ef` and `10075fc7–1007607e` transform the actor's local +4c anchor via `10105420/1016c9a0`, then project via `1016c9d0`. CAR and PEDO require `near <= viewZ < far`. CTFB requires `near < viewZ < far`.
* `100c0b26–100c0b7c`, `100965f4–1009662b` and `1007607f–100760d5` use `r = abs(trunc((view[+2c4] / viewZ) * actor[+58]))`. Clamp to [23, 150] for cars and bases only. With scale 1, subtract `width * 0.5 * projected[+8]` from screen X and `height + 0.5332999825 * r` from Y. See `10143160/101433a0` and constants `1022fa8c/1022fa90`, `1022e948/1022e94c`, `1022d754/1022d758`.
* CAR `100c0bc8–100c0c49` and PEDO `10096677–100966ca` pass `max(near, viewZ - 2)` using `1022fa94/1022e924`. The current body and a car whose non-null driver equals manager +8 use near. Selection is assigned at `100b5cf0–100b5d29` through virtual +f0. It requires neither lock completion nor team equality. CTFB passes viewZ unchanged at `1007613b`. There is no team-specific depth-test change in these calls to `10143930`.
* Normal ACTR color at `10080da0–10080ed2` uses table `1026d798` with words `ff00bf00 ff2f2fff ffef0000 ffefd700 ffafafaf`. Team count >1 indexes by team. In individual play local uses 1, remote team zero uses 0 and other remote drivers use 2. The port treats CTT as team play. The query leaves the two random draws for the special VHCL +380 branch at `10080de9–10080e0c` out of the deterministic palette.

### U4 — Garage armor and Cash Box

**Display the raw armor total divided by 100, truncated toward zero, followed by a space and `pts.`** A saved VDF Armor value already includes installed armor. For an editable build, start with chassis armor and add Armor_Points once per mounted part. Keep the unscaled value for saving and damage.

Shell `1002a21c` loads chassis +f8. `10029340–10029399` walks parts with mask 7 through `10029270`, resolves each via `1000e860` and adds +78. Initial stats `100135eb–1001360e` and edited stats `10014553–10014591` implement signed division by 100 with multiply-high 0x51eb851f, shift 5 and sign correction. The literal `%d pts.` is at `100e89b0`. Saving at `1001e11e–1001e13b` writes the raw total. Weight at `10029470–100294c6` sums chassis +24 and mounted part weights. `10013650/1001454a` use `%d lbs.` at `100e89a8`.

| Build | Chassis | Armor mounts | Raw total | Display |
|---|---:|---:|---:|---|
| '69 Dover Lightning V/X stock, also t01lightning.vdf | 12,500 | 0 | 12,500 | 125 pts. |
| Archived val_x999.vdf | 12,500 | 2 | 15,500 | 155 pts. |
| Loose variant/vaL_X999.vdf | 12,500 | 4 | 18,500 | 185 pts. |
| '82 Fiarello 803GHBs, reference value | 11,500 | 4 | 17,500 | 175 pts. |

The reference image shows the Fiarello, 8,750 lbs. and 175 pts. Its chassis at archive +666623 supplies 11,500 armor and the car starts at 2,750 lbs. The Dover value is at +69263d and repeated at +12ec6d4. `litstock.vdf` inherits the chassis. The armor mount in `garmor.wdf` (+85a1c5) supplies 1,500 armor, 750 lbs. and $195 per instance. Four such mounts account for the Fiarello's displayed armor and 3,000 lbs. of attached weight. The image alone does not establish the rest of its loadout.

#### Cash Box arithmetic

Shell `100293a0–10029463` calculates the price. Each conversion calls `100b7ed0`. In traversal order the arithmetic is

```text
price = trunc(chassis[+28])
for each resolved mounted part in mask 7:
    price = trunc(price + part[+28])
for i in 0..3 inclusive:
    list = lookup([100e75d8 + 4*i])          // keys 25, 2e, 37, 3e in hex
    if list exists:
        tier = list[+49c] - build[+84 + 4*i]
        price = trunc(price + component(i, tier)[+18])
cost_of_changes = price - entry_price
new_balance = previous_balance - cost_of_changes
```

The component lookup is `100320a0`. At `10010974–1001098e` the entry price goes into +4c and cash from +144 into +48. `10013220–10013336` recomputes the signed change and balance each edit. Removing a $195 mount from the entry build credits $195. With +64 zero and the cached `zz_creditline.cfg` probe (`1001bdc0`, string `100ea760`) false, a negative candidate fails. Zero is allowed. The settlement getter `1001ef10–1001ef47` floors the result at zero.

The ordinary cash panel (+12c equal to −1) writes control 7d for changes, 7c for the new balance and 79 for the previous balance (`1001336b–10013422`, bindings `1001385a–10013a06`). `10013160–1001320f` adds comma grouping to `$%d` at `100e899c`, preserving the sign after the dollar sign. The image has $1,135, $0 and $1,135. `strings.ldl` contains Previous Balance, Cost of Changes and New Balance at archive +12316f4, +123172c and +1231763. The pictured last caption reads Cash Box because `i82.ldl` +8ddf6f binds `youhave` to `strings.single.cash.title`.

### M4 — Five AI aggression levels

Expose the five labels in order and keep the per-driver field zero-based. The shell uses a five-LED slider with min 1, max 5, step 1 and start 1 (`editplyr.ldl` +848e1c). Caption bindings span +848f7f to +84925b and localized names +1238acf to +1238b8a. Shell `1008f2f5` looks up `playeraggslider` (`100edfa0`), then `1008f352–1008f4c6` binds its captions. Existing records load +140 at `1008f990–1008f9a2`. Setter `1000a820` adds minimum +470 to the row for position +474. A new record starts at row 0 (`1008f9ef`). Getter `1000a810` subtracts the minimum on save at `1008fab4–1008fb07`.

| Caption | Slider | CFG +140 and netobjs.lst | Direct sim registration | All records | Enabled |
|---|---:|---:|---:|---:|---:|
| Very Easy | 1 | 0 | 1 | 28 | 10 |
| Easy | 2 | 1 | 2 | 51 | 15 |
| Medium | 3 | 2 | 3 | 30 | 12 |
| Hard | 4 | 3 | 4 | 1 | 1 |
| Very Hard | 5 | 4 | 5 | 0 | 0 |

`10085420/10085360` read one byte of body length, NUL-terminated ID, NUL-terminated name and one team byte. `1006d0f0–1006d175/1006ddd9–1006de14` read five little-endian u32 values into owned fields +134 class, +138 VDF index, +13c stock index, +140 aggression and +144 enabled. The aggression field starts eight bytes before the end of each record. Its first absolute file offset is +16 except +1f in ais04. The following counts include disabled records, while the sequences show enabled launch order.

| Loose file | Bytes | Enabled / total | Emitted aggression | SHA-256 |
|---|---:|---:|---|---|
| ais.cfg | 575 | 4 / 16 | 2,1,0,0 | `520a45194c6b3c68f03d160a4826d43b5ac2d57ef3a2b7e321c19ead1d8017b3` |
| ais00.cfg | 234 | 6 / 7 | 1,0,0,2,2,3 | `8f9f62c9d96e7f01a533a6988dc2b9072f3bb43d25c9b4248e1845e25281039b` |
| ais01.cfg | 575 | 4 / 16 | 2,1,2,1 | `1e5edee47041a28a12dd7529d842deb5b9dcd97e073e2dd90ee25a1821412c31` |
| ais02.cfg | 575 | 4 / 16 | 0,1,1,2 | `956ed9997784932af70ce3658fe08890421d34f84fdb47bc33755f1b727a3a4e` |
| ais03.cfg | 575 | 4 / 16 | 2,0,1,0 | `b7759882e71173b0f3c15ad70c85dd8625676727345f1a87d3abe44b8e60912e` |
| ais04.cfg | 248 | 6 / 7 | 0,2,2,1,0,2 | `8190d7751576bb140b7d8490e14987883e518cf2dc175868ccb6e76b975672c8` |
| ais05.cfg | 575 | 5 / 16 | 1,1,1,1,1 | `b73cc18a87dc623ea73d1a17488b51eeb9207dbbc2db1c8276b349565f2ff5b1` |
| ais06.cfg | 575 | 5 / 16 | 2,1,2,0,1 | `0a7b5188c140acb57e8e21b7ac404c364adf024fc0ecf1b945ea1fe0bf73193e` |

Shell `100218de` references `netobjs.lst` at `100eb090`. `10021a5c` skips disabled entries. `10021a6a–10021b9d` emits Object_Header, File, Name, Driver, Driver_ID, Team and `Aggression: %d` (format `100eafd8`). `10021b7f/10021b89/10021b8f` pass +140 unchanged.

#### Launch and script boundary

1. Sim `100d9981–100d9990` initializes the output to 1 when the field is absent. Token 0x50 (`Aggression`, `1026fbfc`) selects switch byte 8 at `100dae96` and jump entry `100dae7b`. `100daa56–100daa6b` parses a signed integer.
2. With settings +1ac set at `100d75da`, `100d7609` reads the value. `100d761e–100d762c` adds one. `10006bd0–10006c44` resolves virtual +f0 and stores the actor at manager +4+8i and the incremented value at +8+8i in the first free slot of eight. The other branch at `100d7723` reads the same output but submits a separate object through virtual +30 at `100d776d`. Its constructor `100da94d → 1003f730` zeros +60 at `1003f9ad`. The later registration at `10032c4d–10032c82` reads +60. A copy of the parsed output into this field was not established.
3. Both `mbrawl.slc` and `mpotat.slc` have eight startup threads at PC 3165 with two argument indices [i, 8+i]. Each record has 40 argument slots. The instruction stream starts at member +2914 with stride 8. File globals 0–7 contain 0–7 and globals 8–15 contain sixes. After loading threads and globals (`100089e2/100089ea`), the manager branch at `1000844f–100084a8` sets globals 0–7 to i and **8–15 to literal 1**.
4. `1000814b–100081bb` reads the arguments. `10009580 → 10009520 → 100082b0–1000838b` converts indices into global pointers and sets the initial frame to slot 3. Opcode 5 at `1000e4bc–1000e515` pushes frame-relative pointers −3 and −2. The actor slot controls activation at `1000802a` and binding at `1000925c–10009268`. Late registration `1000a120–1000a18a` binds an actor and resumes a thread via `10008240`.
5. The mounted path calls `setSkill` at PC 3179 (+8c6c) or 3175 (+8c4c) respectively. Its dispatch entry `1000e186` reaches the no-op exit `1000dfcc`. Then `setAgg` at 3182 (+8c84) or 3178 (+8c64) dereferences the two arguments. `1000baaa–1000bb25` writes the second value minus one through actor +2dc → +1c → word 0. The tactical selector at `100253e0–10025436` indexes +19c by four times that profile.

**Limit of the evidence.** The direct registration stores 1–5. The traced VM initialization would yield tactical row 0 until another write changes the second argument. No transfer from the saved manager value to global 8+i was identified in these paths. Open82 retains Wave 142's direct zero-based tactical mapping as a port decision. Keep global difficulty, gun skill and VDF stock index separate from this setting.

### R8 — Living damaged-car smoke

Call `VehicleState::damage_smoke_gray(particle_detail)` for a visible living car. `Some(0)` means a black puff is permitted. `None` means skip emission. The query returns the tint without advancing a timer or consuming simulation randomness. The host owns the per-car emitter, separate from Wave 145 explosion fire.

```text
p = 100 * (armor + internal) / (max_armor + max_internal)
active = particle_detail > 0.01 && 0 < p && p < 50
gray = trunc((p / 50) * 255)
origin = 0.5 * (world_translation(HLGTL) + world_translation(HLGTR))
```

* `10057201–10057246` constructs the emitter via `10185ea0` with mode 0, interval 0.2 seconds (0x3e4ccccd), jitter 0, owner CAR and callback `10198300`. CAR +884 holds it. Construction at `10185f05–10185f4f` initializes interval +178 and budget +17c to the same value. The car starts the emitter disabled (+174 zero) and ready to capture its first position (+175 one).
* `1006190d–10061930` checks settings +188 against `1022d2e0`, with default 1 at `100f05fa`. `10061936–100619e6` reads CAR +4d0, summing current +1c8 and +1cc and maximum +1d4 and +1d8. Constants `1022d29c/1022d2e4/1022d258` are 100, 50 and 0. Low detail or p ≥ 50 skips the update without resetting state. At p ≤ 0, `10061a00–10061a0d` disables and reprimes. For 0 < p < 50, `10061a19–10061a66` sets both bytes to one only when previously disabled.
* `1005762b/1005784c` resolve HLGTL (`1026ccec`) to CAR +840. `100578e1/10057973` resolve HLGTR (`1026cce4`) to +844. `10061a6d–10061d66` transforms the two lights via `1010e6e0`. `10061d68–10061e58` averages all three translation components and stores the result at emitter +40. There is no extra vertical or forward displacement. The tick is virtual +38 at `10061e79`.
* The first enabled update at `10186010–1018607a` captures the anchor (+168) and returns without a puff. Later updates at `10186141–1018616f` skip dt ≤ 0.001 and cap dt at 1 second. `10186182–10186239` adds dt to budget and sets `step = (origin - anchor) * (interval / budget)`. While budget ≥ interval, `10186328–10186550` advances the anchor by step, calls the callback there and subtracts interval. The generic jitter draw still occurs at `1018634b` but its multiplier is zero.
* `10198300–101983ae` calls `1018e4a0` for type 5, recomputes p and uses constants `102328f4/102328b0/102328cc` (100, 50, 255). `1020edd0–1020edf6` sets x87 truncation toward zero. The low byte replaces RGB at +d4, +d5 and +d6. The port uses f64 intermediates on the raw f32 pools and leaves alpha to type 5. No HUD rounding enters this calculation.
* Type 5 at `1018f552` retains `pfx_smk2.tga`, lifetime `5 + r * 0.002` seconds for a draw r in 0–999, size 2 → 6, velocity (0, 2, 0), initial acceleration (0, −0.1, 0), and a 20% rise / 80% fade. See the Wave 145 particle table for drift, spin and texture evidence.

| Combined health, max 20,000 | 0 | 1 | 2,000 | 5,000 | 7,500 | 9,999 | 10,000 | 20,000 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| RGB byte per channel | Off | 0 | 51 | 127 | 191 | 254 | Off | Off |

## Verification

All Rust commands ran on the remote disk-backed mirror `/var/tmp/i82-builder/work/w146a` in `i82-builder:latest`, with read-only game data, registry, target and sccache volumes, Rust 1.97.1 and Node v18.20.4. The local and tested `crates/i82-sim` trees had identical SHA-256 manifests. Hashing the sorted per-file sha256sum lines from the workspace root gave `040edc3b97cdcf25d0c5118fb5b9962ffd627e8eb18c51dc4745ba7e6b206e85` on both.

* `cargo fmt -p i82-sim --check` passed.
* `cargo clippy -p i82-sim --all-targets -- -D warnings` passed.
* `cargo test -p i82-sim` passed 500, failed 0, ignored 0 and filtered 0.

The disposable Wave 145 replay adapter gained `wave146_depth`, `wave146_immunity`, `wave146_labels` and `wave146_smoke` after `wave145_messages`. Native debug and release ran the ordered filters with `--test-threads=1 --nocapture`. WebAssembly debug and release used `cargo rustc -p i82-sim --target wasm32-unknown-unknown` with `--cfg test` and a fresh instance per fixture. The ordered main list SHA-256 was `50fbb5cb04ba57f1a0663c9993dc233e90ff0688b809187a100affdafbf54060` and supplemental was `96d5259f112acd81abe2e8def5c630b6d367a2e41dae541b3f09e10be7186080`. Both lists were checked against execution order.

All four main outputs matched byte for byte. Removing only lines containing ` w146 ` reproduced the frozen Wave 145 main output in each runtime. Each supplemental output also matched Wave 145 byte for byte.

| Capture | Fixtures | Rows | Bytes | SHA-256 in all four profiles |
|---|---:|---:|---:|---|
| Wave 146 main | 169 | 423 | 29,165 | `14a57e2390df3ef2588353c74fc8d5513c0ee387092baa047c15070c9afdd6b8` |
| Inherited main | 165 | 419 | 28,883 | `4ae8ebce32ff73cedfa6e6d9ba85e2a3d9897031dcf52d3b853bd8e827f50901` |
| New rows | 4 | 4 | 282 | `01e8da967640ef829ed499b1862ddb7e4cb8d3b61c7ba1d89bcad5cb497e10b7` |
| Inherited supplemental | 6 | 13 | 389 | `f810477a86d5af73225782f512d3a3f5c15e4cfb4fed8e75ce3b41b7a5cb35f1` |
