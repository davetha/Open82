# Wave 134A · Special banks, chassis damage and pedestrians

Base `d352a2670bebcafb3e5a9c08be93ac3b48eabe0b`. Static x86 disassembly and direct ZFS3 reads only. Subtract 0x10000000 from the DLL VAs below for file offsets in .text, .rdata and .data. ZFS offsets are absolute. No retail executable was run.

| Input | SHA-256 |
|---|---|
| .game-data/re/i82sim.unpacked.dll | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| .game-data/i82/i82.zfs | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |
| .game-data/i82/mrm.zfs | `804bb3006af00f976939c933c591429fb3fb95b411e0c05ac372383b1d12f114` |

## Stock special inventory

0x101cac68–0x101cacc8 constructs five empty banks at inventory +0x58 + 4i. Both NAME tables (0x1027a060, 0x1027a0a8) give the same indices to suffixes 1 and 2. 0x101c495d tries the second table on sentinel 5. The VDF loop at 0x1005d2f1–0x1005d32f calls 0x101c45d0 and increments a count. 0x1005d34d–0x1005d3a1 writes maximum +0x18 and current +0x14 from base capacity +0x1c times count. The constructor saves the base before multiplication at 0x101c4e77. This corrects Wave 133. Table 0x1027a0f0 uses the second Fire-X and NO2 definitions. All five give five charges each.

| Bank | Dispatch via 0x101c5d43 | i82.zfs file | Start | Max_Ammo token |
|---|---|---|---|---|
| 0 SuCCLeR | 0x101c50e7 | gspsccl1.wdf | 0x8d6b58 | 0x8d6b7b |
| 1 Chaff | 0x101c57e5 | gspchaf1.wdf | 0x8c7d10 | 0x8c7d31 |
| 2 Flare | 0x101c59bf | gspflar1.wdf | 0x8cfab8 | 0x8cfad9 |
| 3 Fire-X | 0x101c5afc | gspfire2.wdf | 0x8cc640 | 0x8cc662 |
| 4 NO2 | 0x101c5cb0 | gspno2_2.wdf | 0x8d6800 | 0x8d681f |

* **Example.** valon998.vdf at 0x1cfb620, 1,391 bytes, SHA-256 `08465aff606c42332c6e7f986031f0143c616b2a130dcb7cee48fe3fcf56a293`. The NAME lines at 0x1cfb809, 0x1cfb846 and 0x1cfb883 fit NO2 three times, followed by Chaff and Flare at 0x1cfb8c0 and 0x1cfb8ff. The compact list gives key 7 Chaff ×5, 8 Flare ×5 and 9 NO2 ×15. Armor has no dispatch case.
* **Selection.** 0x1005d44a seeds +0x74 to 4 then cycles. 0x10060110–0x10060120 requests manual cycling. 0x101cb7d0–0x101cb932 scans the other banks cyclically for positive charge, remembering the first depleted alternative for manual fallback. 0x100bdde1 → 0x101cb36f–0x101cb456 accumulates USER empty time and cycles without fallback only after **>0.8 s** (0x10234d48). A charged selection clears that accumulator.
* **Use.** 0x10060504–0x10060540 calls 0x101cb9e0 with the selected physical index. The five following calls through 0x1006062d independently pass 0–4 to 0x101cbaa0. It skips negative fractions (zero capacity gives −1), counts empty fitted banks and calls 0x101cb9e0 without changing selection. Open82 now groups and sorts at load, keeps selection per car and handles selected use before the direct key.
* **Clock.** 0x101c4f47 initializes the float stamp to −1. 0x101c4f96–0x101c5009 uses signed tick 0x1037e5ac × double step 0x1037e5b0, or unsigned millisecond difference 0x1037e5a4 − 0x1037e5a0 × 0.001 when step is zero. It rejects elapsed <2.5 (0x10234b20). 0x101c5072–0x101c50b7 (file 0x1c5072) stores a float timestamp before decrement, then signals empty and clamps negative ammo to zero. The first eligible time is 1.5 s from clock zero. The fixture fires at ticks 120 and 320, including simultaneous use of a different bank.
* **Limits.** The port retains the f32 mission clock and carries its rounding residual for double-precision elapsed time using supplied scaled steps. There is no wall-clock fallback. HUD cooldown is derived from the stamp. The command can express only one direct key per tick. Custom Acid-X and Radar-X follow the stock list and keep immediate first use and countdowns. VDF aliases, starter kits and multiplayer timing remain Open82 conventions.

## Damage and wheels

**One armor pool.** cfwagonn.cdf at i82.zfs 0x64ea28 has armor 22000 and internal 7500 at 0x64ec38/0x64ec48. valon998.vdf overrides armor to 27000 at 0x1cfb6e4. 0x1005e87c/0x1005e8ae → 0x1006db00/0x1006dbd0 set current and maximum pairs +0x1c8/+0x1d4 and +0x1cc/+0x1d8 on vehicle +0x4d0. Direct hits (0x1019f017, 0x1019f639), splash (0x10079e77) and contact damage (0x101d142d/0x101d1509) converge on 0x10079110. 0x10079345–0x1007939d subtracts from armor alone through equality. Excess drains internal HP via 0x1006db70. No local hit-sector test or directional HP array appears here. The six signed-axis fixture gives identical results and no punctures.

**Signed damage.** 0x1006db7a–0x1006db9b subtracts the full excess. 0x100793a2–0x10079422 computes signed bands of truncated HP × 10000 / max HP divided by 250 before testing destruction at 0x100794b4. Open82 now keeps negative wreck HP. 0x10079447–0x100794ad draws once per lost band via 0x1013b6b0–0x1013b727. Below 8192, round a second 15-bit draw × 4 / 32768 to nearest even. Index 4 consumes a probe before wrapping to 1. 0x1006d920–0x1006d9ce skips exhausted entries and tries at most four. Registration at 0x1005cb31–0x1005cbf5 and 0x1006d740 starts each at 4.

| Part | Observed effect |
|---|---|
| ENGINE | Power factors 1, .85, .60, .20, 0 as health falls (0x1007d06f, 0x1026d5d0). At zero starter delay, rand % 4 < health starts the engine. Ordinary success and failure delays are 1 and 3 s (0x1007d7f0–0x1007d8b1). No independent random stall appeared in the damage loop. HaVIK tests running state and toggles at 0x100bf698–0x100bf6b0. Its 8 s attachment expires strictly after the deadline (0x101b092a, 0x101b0c14). |
| TRANSMIS | With grip, health 2/1/0 caps the gear index at 3/2/1, with 1 neutral (0x1007cddc–0x1007ce6f). |
| SUSPENSI | Stroke cue thresholds .30/.15/.10/.05/.02 (0x10062c1e, 0x1026c880). A bottomed landing above 3000 tests draw % 100 against rounded (damage − 3000) × .015 (0x1006328d–0x100632f8). 0x1006da70 → 0x1006da9b uses the same cyclic search. A spent suspension now redirects to brakes first. |
| BRAKES | Service pedal factors 1/.75/.5/.25/0 with strict .4 checks before and after scaling (0x1005fe96, 0x1005ff2c, 0x1005ff93, 0x1026d618). |

Wheel +0x1d0 clears at 0x100cb45b and sets on tile bit 0x800 below water at 0x100cb4c4–0x100cb4ef. No persistent blowout writer was found in these hit, landing or wheel paths. Imported flat flags remain a compatibility feature. Random streams are per car in Open82. Shared draw order, x87 rounding and arbitrary contact geometry remain approximate.

## Pedestrians

* **Roll.** 0x100f8092–0x100f80d4 maps left/right to +0xa0/+0xa4. 0x10094f7d–0x10094fb4 writes +0x341/+0x342. 0x1009847c tests left before right. States 4/5 at 0x100994c6/0x100994fa use rows 5/6 of 0x1026eec8 → Taurus clips 4/5. 0x100924a1 looks up Handle. 0x10092562–0x100926ac divides penultimate minus first position by their time difference. 0x1009532e–0x100954df transforms this velocity and applies animation rate. taurus.sbx at i82.zfs 0x1c79b58, SHA-256 `337c57fc77eae102537238773a4c68adb0ef511f466b27a98dc23bf528b765b1`, has duration **1.533333 s** at 0x1c7a09e/0x1c7a530. Position keys at 0x1c7a0cc/0x1c7a50c and 0x1c7a55e/0x1c7a99e give +3.754583 and −4.576651 m over 1.511111 s. At rate 1 the port now moves left at 2.48465 and right at 3.02867 m/s.
* **Completion.** 0x100922c6 connects animation +0x20 to PEDO +0x348. 0x1012dd64–0x1012de74 sets bit 0x10 at clip end. 0x1009892d/0x10098941 request state 1 through the gate at 0x1009910c. No extra cooldown or immunity appeared here or in PEDO damage at 0x10079567–0x100795b7. Open82 models completion with a timer and one return update. Earlier gate stress matrices now explicitly request their synthetic 8.6 m/s, 0.36 s stride.
* **Gait and landing.** taurus.stf at 0x1c79a00 supplies 1.7/4.62/6.84 m/s and jump height 2 (0x1c79b02/0x1c79b15/0x1c79b28/0x1c79b3b). 0x1009553f → 0x10096b70 integrates velocity, floors Y at −40 (0x10096c45) and uses gravity −9.8 (0x10096fba). Support and friction at 0x10096d1c/0x10097261 continue under water. No swim transition or drowning timer was identified. 0x10099258–0x1009930e kills locally on drop >6 m **or** full speed squared >100 before snapping. No progressive damage curve appeared. The port keeps its acceleration, jump launch and swept support solver.
* **Ram versus push.** 0x101cffa1–0x101d0007 uses effective speed v = min(60, impulse × sum of inverse masses). Above 20, damage is 5v(v − 20). 0x101d010c–0x101d021e suppresses damage below car speed 1 for the flagged pedestrian. The front bumper test at 0x101d037c/0x101d0510 uses dot >.832 and triples the other share. A centered 15 m/s fixture gives 480 damage during a roll. Door interaction separately checks car speed ≤5 and horizontal range ≤10 (0x1009ddaf/0x1009ddfb), weighted door distance <1.8 and facing >.3 (0x1009e043/0x1009e0c0). Inverted up.y <0 calls 0x1009dbf0 for signed side ×2 − up ×4.5 and signed angular Z ×3. ppushcar.wav is registered at 0x10091bd9 and used at 0x1009dd0c. Open82 retains point-mass contact, parked overlap suppression and simplified door clearance.
* **.45.** 0x10092434–0x10092497 uses clip 23 (0.45 s at taurus.sbx 0x1c7bcf6). 0x10097889–0x100978ed tests stored elapsed time, giving 37 updates at 80 Hz. 0x10098418 → 0x1009ae60 selects forward or either side (0x1009af18–0x1009af77). 0x1009b231–0x1009b259 → 0x1019f2f5–0x1019f347 gives 100 m/s, 1.5 s, nominal 150 m and 10 damage. No random spread draw was found. After damage, 0x1019f639–0x1019f7da checks a local occupied vehicle. Compare draw / 32767 ≤ (1 − armor fraction) × .035 − .005 while armored, otherwise (1 − internal fraction) × .15 + .10. Open82 now widens intermediate arithmetic and compares the signed threshold rounded once to f32. Muzzle placement, forward-only input and skeletal targeting remain approximations.

## Wave 134B host integration

Keep key ordinals and HUD rows in the supplied compact order, including empty banks. Read pooled ammo and cooldown from the snapshot. The current client collapses simultaneous direct keys to one. Full multi-key input would require a command extension. Keep rolls on clips 4/5 and use the exported duration for local and remote animation. Clamp negative wreck HP for display only. Avoid adding swim, armor-sector or tire effects from these findings. No host or wire code changed.

## Verification

All Rust and WASM commands ran inside `i82-builder:latest` on dave@192.168.1.252 with 48 CPUs, Rust 1.97.1 and Node 18.20.4. The sorted SHA-256 manifest of crates/i82-sim matched the local tree (`1744c0d1826ef8ca79e53805caaa4868d9ac3ac32bf5d91183d9779ee65af8bd`). The read-only game mount matched both archive hashes. The m03.mrm terrain payload at mrm.zfs 0xb753a8 is 2,989,540 bytes, SHA-256 `a612862e43bb173f095730975f2ed01a1ff0365c6f6681ea1468121bb5d13464`.

* Native debug and release each passed 113 fixtures with `--nocapture --test-threads=1`. The Wave 133 selection gained `wave134_banks`, `wave134_damage_routes`, `wave134_roll_and_impact` and `wave134_starter`. WASM debug and release used the disposable cdylib test adapter with memory VFS, output capture and one Node instance per fixture.
* All three byte comparisons to native debug passed. Each stream contained **334 rows and 21,538 bytes** (211 MISSION, 103 DAMAGE, 19 Trip, one t06). SHA-256 `2baf0005ae368c968805bfc8c6177167a4c1c3aea91a05af95364d61118f6cd9`. Removing the four new rows reproduced the previous 330 rows byte for byte. These comparisons cover selected assertions and outputs. The Trip lines include alternate outcomes for the same level.
* Three additional assertions-only fixtures passed separately on all four runtimes. Wave 56 loaded and drove all 19 arenas (17 Trip and two training). Wave 61 covered T09 demolition and T14 phase six, and Wave 67 covered T17 handoff and finale. These added no selected rows.
* `cargo fmt -p i82-sim --check` and `cargo clippy -p i82-sim --all-targets -- -D warnings` passed. `cargo test -p i82-sim` passed **443 tests** in 281.39 s with zero failed, ignored or filtered and zero doctests. Cargo builds and tests used `--locked --offline`. The separate WASM export harness emits unused-code warnings because it exports only selected tests.
