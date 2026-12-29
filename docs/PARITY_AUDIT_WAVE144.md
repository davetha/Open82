# Wave 144A — Moving exits, impact sounds and Instant Action

Baseline `7620910391decf71334715d5fc6e831416def35b`. I disassembled the supplied x86 image with Intel-syntax objdump, followed virtual and switch tables in the binary, and read the ZFS members and loose files. Addresses below are hexadecimal VAs in the unpacked sim. Subtract `10000000` for file offsets. Archive and field offsets are hexadecimal. No retail process was run. The comparison at the end checks Open82 against itself across builds.

**Results.** Ordinary exit works below 10 m/s. The cut dive is clip 18. The sim can now play it on request, with no change to the stock exit or damage rules. Slug impacts now distinguish a projectile ricochet from a surface sound. Clown Town uses the third preset. The original loader handles driven map objects separately from the selected bots. I found no basis for adding a guardrail, barrel roll or drowning cue, or an exact retail score display timeout.

The supplied gap audit has one audio entry, A1 on attenuation. It contains no A2/A3. The lost features summary lists the dive as item 3, with clip details in section 6. I investigated the named behaviors in the brief.

| Input | SHA-256 |
|---|---|
| `.game-data/re/i82sim.unpacked.dll` | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| `i82.zfs` | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |
| `wav.zfs` | `796b20bd3fca21b99888401e253da9edfd71d8044eebf50d3ed69fc65d0bd75c` |
| `igames.cfg` | `504318d9fb15b73fd4bb4589bf0ec35a2e7276dbe2f4138beb0b3a5ce6366d4a` |
| `ais02.cfg` | `956ed9997784932af70ce3658fe08890421d34f84fdb47bc33755f1b727a3a4e` |

## Exit and cut animation

* `10035820` is a replacement loader. Call sites `10034d00/10034d78/10034e3e/10035434` lead to the load at `10035920`, the VHCL check at `1003592b–10035938` and registration at `10035b88`. The X input has a different path.
* At `10060720–10060757` delay above 0.001 (`1022d2c0`) suppresses the request. `10060767–1006078a` calls CAR vtable `1022d4b0` slot +bc, compares against **10.0** (`1022d2c4`) and calls +178 with zero only for smaller speeds. `100821c0–100821ef` reads +1e4 → +3c or returns 0. The opposite, on-foot interaction at `1009dda9–1009ddbe` rejects **above 5.0** (`1022e9b8`). The port uses squared 3D velocity.
* Slot +178 is `10069b80`. Door probes `100bef70/100bf200` select state 14 then 15. At `10069bc2–10069bdf` two failures reject an ordinary request. Forced removal can still use the first side. `10069be6` releases the driver through `100be7e0`. The half-second lock changes bodies at `100be969–100be976`.
* `10069c18` calls `100990e0`. State minus one at `100991b8` indexes `1009a2d9`. States 14/15 go to `10099916/10099b91`. Slots +180/+17c supply the door matrices at `1009994a/10099bc5`. The animation table pointer +420 (e.g. `10093de1`) resolves +14/+18 to clips 4/5 at `100999a8–100999b8` and `10099c23–10099c33`. Both paths zero +364/+368/+36c at `100999f5–10099a15` and `10099c70–10099c90`. No speed-scaled launch or exit damage appeared. A subsequent car contact or fall can still hurt the walker.
* The **CAR** handle +75c is initialized from `pintocar.wav` at `10056d48–10056d5e` and played at the vehicle position at `10069c1d–10069c44`. The **PEDO** handle +754 uses `poutocar.wav` at `10091b97–10091bad` and plays at `1009a012–1009a042`. The host currently chooses the names by the resulting control mode. Avoid a second one-shot from the sim.

Neither 17 nor 18 appears in the 32 dwords at `1026eec8`. In Taurus, Handle clip 17 at archive +1c7af84 has one translation key. Clip 18 at +1c7afc6 has 70 and moves X from −0.934487 to +2.876222. Both have duration 1.5333329439163208 s. The other five clip 18 headers at +70a9c8 (Contra), +84028a (Dickie), +112fc44 (Sheriff), +11afb8d (Skye) and +122c27c (SSS) agree on duration, count and endpoints.

**Port choice.** `SimSession::bail_out_dive` defaults off. A successful voluntary exit with 5 < speed < 10 m/s may play `PedAnimState::BailOutDive` for 123 fixed steps including the exit step. The lower threshold borrows the boarding limit. This is an optional visual, with no additional impulse, HP loss, control lock or displacement of the collision body. Falling and landing can supersede it. Forced exits, including staging, bypass it. The enum value 128 is local to the port. Stock keeps the previous locomotion presentation.

## Impact and water sounds

### Two independent ways to hear ricochet.wav

`wav.zfs` +111b2c8 contains the 47,032-byte sound. The direct literal is `1027996c`. The impact callbacks test virtual +a0 before positioning their +1b8 sound at hit +18 and playing via `101f22d0/101f00d0`. Let d be normalized projectile velocity (+170) dotted with the hit normal (+24).

| Projectile | Creation and sound registration | Contact and sound decision |
|---|---|---|
| Handgun | `1007b56e/1009b259 → 1019f230`, table `10232f50`, sound `1019f38b–1019f3b8` | `1019f570`, +a0 at `1019f5c4`, play `1019f5fa` |
| Light MG, fixed and turret | `101bec58/101bedef/101c0da0 → 101a0290`, table `102330f0`, sound `101a0456–101a0469` | `101a0600`, +a0 at `101a06ff`, play `101a0735` |
| Heavy MG, fixed and turret | `101bef86/101bf11d/101c0ef1 → 1019f9b0`, table `10233038`, sound `1019fb76–1019fb89` | `1019fd50`, +a0 at `1019fda4`, play `1019fdda` |

1. Handgun and light MG push 0.17 (`3e2e147b` at `1019f5b3/101a06ee`). `101bdb50–101bdb70` rejects a CRT draw divisible by four. `101bdb75–101bdc3a` requires −0.17 ≤ d ≤ 0. Reflect the unit direction by subtracting 2d times the normal. `101bdc3f–101bdce8` rejects reflected Y outside [−0.98, 0.98], with double bounds at `10234738/10234740`. Success returns 1 at `101bde60`.
2. Heavy MG pushes 0.95 (`3f733333` at `1019fd93`). Override `1019fec0–1019ff93` accepts −0.95 ≤ d ≤ 0 without that random or vertical rejection. The success path emits effect 20 at `101a010d–101a011a`. The original shot retires at `1019feb3`.
3. Entity hits can independently call `101be350–101be395` (e.g. `1019fe81/101a06bf`). With an audio object at +1f4 this looks up `Weapon_Collision` (`10279d0c`) via `101f8130` and submits volume 100 to `101f0290`. The supplied `entaudio.def` at +84ac10 maps Metal and Vehicle to `wmgr1.wav` and the other 11 entries to `ricochet.wav`. There is no unconditional terrain sound in this helper.

The sim preserves the heavy subtype in flight, uses the swept normal, the existing vehicle box face or sampled terrain support, and emits `SimEvent::BulletRicochet` at the impact point. Mapped prop sounds still work at normal incidence. A matching material cue is emitted only once. A different material or vehicle impact can coexist with the projectile cue. Bare ground no longer always rings. This is audio only. The existing round retirement, damage, pedestrian interception and network behavior remain in place. Light shots use a CRT draw seeded by the low 32 bits of the shot ID to avoid perturbing AI or physics. The sequence can differ from the retail global RNG. No attempt was made to continue the reflected round or simulate the heavy fragment effect.

### Bounce, roll and immersion

* `wgrdbnc.wav` (+150a158, 6,598 bytes) has one literal reference at `101acac3`. Constructor `101ac910` uses `missile1.six` at `101ac932`, installs table `10233998` and stores the handle at +1b4 with distances 5/50 (`101acad6–101acaf0`). Slot +9c is `101acbc0`. A non-null hit +4 calls +a4 (`101ace70 → 10083a40`). Otherwise speed < 1.0 (`10233978`) stops the round. `101acca1–101acde0` reflects direction, normalizes with `0x3f7ffffe` and halves speed. Sound requires strict −0.98 < reflected unit Y < 0.98 (`10233990/94`, float) at `101acde3–101ace2a`. A scan of .text for direct relative calls/jumps to the constructor and of the image for its absolute pointer found none. This establishes the behavior of the class only. No wall scrape or stock mine assignment was found. The existing cut Pop-Up mine's `MineBounce` cue is a mod behavior.
* `carroll.wav` (+52e000, 72,236 bytes) has no case-insensitive ASCII or UTF-16LE basename in the sim and no basename in the inspected i82 archive members. PEDO loads `ppushcar.wav` instead at `10091bd9–10091be4`, using +758 at `1009dd0c–1009dd29`. The client's inverted, speed > 2.5 m/s scrape rule and optional push substitution are host choices. There is no verified rollover threshold to duplicate in the sim.
* PEDO ground calls at `10093341/100957a2/10095a0f/10096d1c/100989a8` use `100de4c0 → 100e7d60`. The water plane at `102ee4c8` is tested by the tire path at `100cb4d8`. No direct plane read occurs in the inspected PEDO range. The direct PEDO death calls at `1009930e/1009a842/1009dac9` lead to `1009a850` and the +19c death bit. The four sound registrations at `10091b55/10091b97/10091bd9/10091c1b` cover handgun, vehicle interaction, pushing and regeneration. I found no breath timer, depth-based damage or drowning cue. Ordinary falling, impacts, surface footsteps and bed support remain active.

## Clown Town and the two bot lists

`igames.cfg` has Clown Town at +22f with `m06.msa` at +308, zero-based preset 2. Bad Area at +439 has `m12.msa` at +521, preset 4. There is no m11 preset. The [Wave 142 shell trace](PARITY_AUDIT_WAVE142.md) shows the index formatting at shell `1009d51f–1009d54f` and the enabled filter at `10021a31–10021a64`. The enabled tails in `ais02.cfg` are +32/+5a/+c4/+10a, records 2/3/6/8. In order they select vaoer996, vas0x999, val_x999 and vasny999 with configured rows 0/1/1/2.

The sim has separate readers for map and network objects.

1. `100cd307` registers `1026f790`. User_Header and Object_Header are 42/43 at `1026fa78/1026fa84`. The ordinary map loop at `100d60dd–100d60f3` supplies an output pointer as argument three to `100d98b0`. With that pointer, Melee +198 and the .vdf suffix (`10270150`), `100da8ac–100da980` builds a 0x68-byte record through `1003f730`. The ordinary direct load at `100da98b` is skipped. `100dab99–100dac45` copies the name, transform and team and returns a null direct actor. `100d6110–100d615c` accepts this when the record exists.
2. Driver token 4e reaches `100da99e`. `100dac30 → 100db000–100db05d` copies the driver to +4c and sets +65 for a nonempty string unequal to `none` (`1026c344`). In the map loop `100d6326–100d6381`, **a driven record skips the +30 insertion**. A parked record can be submitted and the flag at local −58c is cleared. No AIS slot is allocated here.
3. `100d8430 → 100d6e00` opens `netobjs.lst` (`1027011c`). `100d6ea9–100d6ef2` allocates 0x50 bytes and clears eight actor slots. At `100d7340–100d7350` token 43 takes the object path. With +1ac set, `100d75d1–100d762c` requests a direct actor, records it, and `100d7634/100d766c` assign team 2 to actor and attached driver where present before +10 submission at `100d76b0`. With +1ac clear, `100d7711–100d776d` supplies a record output and submits +30 **only for a driven record**. See also `10032ec0–10032eec` for the driven list, `100323a1–100323be` for the parked guard and `1003282f–1003284c` for the driven guard.

In `m06.msa` (archive +ced778), `roygen01.vdf` occurs at member offsets +4f2e/+5032/+5136/+523a/+533e/+a10b/+a20f with `sss.stf`. Both `t21wagon.vdf` (+c66d) and `clygen01.vdf` (+c781) are parked. The other inspected maps m11 (+d94cc8) and m12 (+d9cf88) have no such driven group. This supports Wave 142's stock m06 exclusion. The new test exercises actual creation, verifies four occupied opponents and records their spawn indices 0–3. The exact retail spawn point choice, later team balancing, partial installs and custom placements remain outside this finding. No change was made to the fallback roster or the multiplayer host policy.

## Aggression handoff

**The stored slider and the script argument are separate.** The loader records the slider but the fresh arena VM initializes all eight script aggression arguments to one. I found no intervening transfer in the traced startup sequence. This weakens the Wave 142 assumption that adding one and subtracting one necessarily cancel.

* Token 50 at `1026fb38` names `1026fbfc`. `100d9981–100d9990` defaults the second output to 1. Dispatch `100da00d–100da031` uses byte `100dae96` = 8 and pointer `100dae7b` to `100daa56–100daa6b` for the integer. `100d761e–100d762c` adds one. `10006bd0–10006c44` resolves +f0, then stores the actor at +4+8i and the value at +8+8i. The later join at `10032c4d–10032c82` passes record +60. If bound, `1000a120–1000a185` rebinds the actor and resumes the thread via `10008240`.
* `100d781c` returns the slot block. `100d84a4–100d84d3` passes it to `10006d30` and retains the VM at world +2e4. `10006d9c–10006db4` links it at VM +1c. Loader calls `100089e2/100089ea` read threads and globals. `10008013–10008035` gates thread +10c0 on the actor. After file globals load, `10008452–100084b0` writes indices 0–7 at globals +0..1c and **literal 1** to all entries +20..3c (`100084a8`). `100f1709 → 10009580` binds actors at `10009256–10009268` from +4+8i. `100095a2 → 10009520 → 100082b0` relocates each parameter through VM +190 at `100082d8–100082ec`. The frame pointer at `1000838b` addresses the saved PC, leaving the two parameters at −3 and −2.
* `mbrawl.slc` (+fd0e78) and `mpotat.slc` (+fea508) each supply eight initial threads starting at decimal PC 3165 with two indices i and 8+i. Code starts at member +2914. For an in-car actor, opcode 5 at `1000e349 → 1000e4bc` passes those two global pointers to opcode 13 (`1000e7b2–1000e7d0`). Command 38 is setAgg at PC 3182 (+8c84) or 3178 (+8c64). The common routines at PC 444 and 847 also contain setAgg. `1000e1a6 → 1000baaa–1000bb25` dereferences the second pointer and subtracts one into actor +2dc → +1c → word 0. With the observed initialization alone that yields profile 0. I did not force every Open82 bot to zero on this evidence. An indirect change to the globals before execution has not been ruled out. The sim continues to use configured rows and the existing script overrides.
* Profile 4 and skills +c/+8 of 1.0 initialize at `100256ea/100256fd/10025707`. The tactical selector at `100253f0–10025436` indexes a 0x1b0 event's +19c totals by 4 × profile. Flee retains the target only when profile > rand() % 4 at `10022626–10022651`. `10022656–1002265a` skips the 0.5 branch. `10022712–1002273a` gives 8 + rand() % (3 × (profile + 1)) seconds. Ram sets a 7 s deadline (`10022a89`, `1022c438`) and CAR +52c = 1 at `10022acd`. The separate test at `10023230–10023267` reads skill +8. Weapon dispatch `10026880–100268cc` passes skill +c, rate 0.2 and team equality. The setSkill slot `1000e186` points to `1000dfcc` without a write. No additional slider-based weapon, ram or flee threshold was established.

## Score ticker

`100d601e–100d602f` passes the world to the ledger, saved at +4 at `10041af6`. `10041b67` tests Melee. `10041c1b–10041c32` schedules `100451e0` for now + 30.0 s (`1022cab8`, double). `10045246–10045265` exits for an inactive ledger or null world +2f8, **before** the repeat scheduling. `10046a21–10046a48` passes only a string pointer to +10. On that path `10046aa9–10046ac3` adds another 30.0 s.

World +2f8 starts null at `100cd63e`. `100d8427` sets +2f4. `100d8bd4–100d8c00` conditionally passes time to +8, `100d9734–100d975e` passes the render context to +c and `100d824f–100d82ab` releases and zeroes +2f8. I inspected the 38 non-frame +2f8 memory references in the disassembly. The other nonzero stores belong to the immunity setter `1004a17f` (e.g. `10088ed3`), a different table `10230e68` at `101195b3/10119693` and a float field at `101697ef`. No identified sink constructor or lifetime constant. **The visible duration remains unverified.** The host uses eight seconds. The sim still produces a one-step line every 30 seconds independently of sink creation.

## Wave 144B host hooks

1. Set `session.bail_out_dive` from the Lost Features toggle at session creation and when the toggle changes. Default false. The existing local rig override reads `ped.anim_state.clip()` and `ped.anim_time`. Use index 18 once, without looping or applying a second translation to the physics body. Check both doors visually for root offset and mirroring. Leave forced ejection and the stock speed limit alone.
2. Consume `SimEvent::BulletRicochet { position }` once through the existing positional sound handler. Retain `VehicleHit` and mapped `GateSound` cues. No client incidence calculation or new asset is required. For strict stock audio, review the host's unconditional inverted scrape and the reversed entry/exit filenames above. Keep mod substitutions separate.
3. Use m06/ais02 for Clown Town and m12/ais04 for Bad Area. Preserve the sim's selected roster. Do not spawn the seven SSS actors again. Treat a universal AI profile change as pending a live trace of VM globals 8–15 just before setAgg.
4. Keep copying `session.score_ticker` on each simulation tick before the next step clears it. Treat the existing eight-second HUD timeout as a presentation choice. No additional water or rollover event was introduced.

## Verification

All Rust work ran inside the 48-core `i82-builder:latest` container with the disk-backed mirror `/var/tmp/i82-builder/work/w144a`, read-only game data, and the specified target and registry volumes. Toolchain rustc 1.97.1, Node v18.20.4. No local Rust commands. The disposable Wave 143 adapter was extended in the target volume to export the three new tests after `wave143_voice`. Native debug and release used the same ordered test filters and a single test thread. The wasm32-unknown-unknown builds used fresh instances per fixture. Ordered main and supplemental name lists hashed to `6675c81bedfa50b93314d44594968b3dcf86fe28423267968645389169ccd133` and `96d5259f112acd81abe2e8def5c630b6d367a2e41dae541b3f09e10be7186080`.

* `cargo fmt -p i82-sim --check` and `cargo clippy -p i82-sim --all-targets -- -D warnings` passed.
* `cargo test -p i82-sim` passed **494/494** in 270.97 s with zero ignored or filtered, plus zero doctests. The three new fixtures cover the four selected m06 drivers, exit thresholds and animation completion, and six real projectile sweeps. The dive fixture uses a clear door to isolate the exit from later chassis collisions.
* `cmp` matched the LF-terminated MISSION, DAMAGE, Trip and t06 streams across native debug/release and wasm32 debug/release. Removing the three new rows matched the previous main file byte for byte. Supplemental output matched the prior file as well.
* The sim mirror matched the local source by checksum. Scoped whitespace checks passed.

| Stream | Fixtures | Rows | SHA-256 across all four builds |
|---|---:|---:|---|
| Wave 143 inherited | 160 | 414 | `b35c876bd86de9b87b26d9535c3b7c48833c726220ad066e65bd7346b63ac71e` |
| Wave 144 only | 3 | 3 | `7fbca1d51ccb4aebb983758022623069aac52f952a5b5265ff492147c07d0974` |
| Extended main | 163 | 417 | `ae11cefb5f14e33fc4f3c90708a71ec6e75de914d4c62c46ea97189c119627ab` |
| Supplemental | 6 | 13 | `f810477a86d5af73225782f512d3a3f5c15e4cfb4fed8e75ce3b41b7a5cb35f1` |
