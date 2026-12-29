# Interstate '82 lost features audit

Read-only forensic sweep of `.game-data/` on 2026-12-29. No code was changed.

**Status labels**
- **NEW**: not in Open82's source or its Lost Features Mod.
- **PARTIAL**: the file or a stub is present, but its meaning or behaviour is missing or wrong.
- **HAVE**: already in Open82, listed only for context.

**Feasibility**: `Easy`, `Medium`, `Hard`, `Cosmetic-Only`.

VAs are for `i82sim.unpacked.dll` unless marked *shell* (`I82ShellDll.dll`) or *stub* (`i82stubz.exe`). I unpacked both of those for this audit.

## Top 15 coolest new lost features to wire next

| # | Feature | Proof | Effort |
|---|---|---|---|
| 1 | **Uncensored voice track.** Retail ships 35 lines twice: `…a…` (censored) and `…x…` (uncut). Scripts name the censored one, and a hidden `Profanity` setting swaps in the uncut one. | Swap at `0x10008eae`–`0x10008edb` | Easy |
| 2 | **DLL-true cheats.** Seven of Open82's nine cheats do something different from retail. LOVE kills every enemy, NUKEME kills *you*, SYRUP strands other cars. | Handlers at `0x100f4c00`–`0x100f4da0` | Easy |
| 3 | **Cut car bail-out dive.** Clip 18 on all six character rigs starts seated, dives about 3 m sideways and ends on the ground. The DLL never loads it. | Clip table `0x1026eec8` | Medium |
| 4 | **Cut arm-swing move.** Clip 17 winds up, swings the right arm across and returns to idle. It reads as a punch or throw. The DLL never loads it. | Same table | Medium |
| 5 | **Fall, hard landing and splat.** Retail plays clip 1 (arms-out fall), then clip 3 (crouch recovery) or clip 2 (collapse). Collapse needs a drop over 6 m or an impact over 10 m/s. | States 9–11, `0x100991f3`, `0x1009924c` | Easy |
| 6 | **Drive-through redwood log tunnel** plus fallen log, two pines and a cypress: a cut redwood forest set. | `a_strtn1`, `a_trlog1`, `a_pinet1/2`, `a_pcypt1` | Easy |
| 7 | **"Welcome to Fabulous RED BASE / BLUE BASE Nevada"** signs, plus I-82 "Red Base ¼, ½, 1 mile" road signs for Capture the Trout. | `sdcfrb00`–`03`, `sdcfrr00`–`03` | Easy |
| 8 | **Secret unlock files.** Empty files named `zz_autobahn.cfg`, `zz_creditline.cfg` and `zz_airlift.cfg` unlock 3 exotic cars, unlimited garage cash and mission select. | *shell* `0x1001bd80`, `0x1001bdc0`, `0x1001be00` | Easy |
| 9 | **Turreted IR and Radar missile launchers.** Code, HUD names and finished garage icons ship. Only the two `.wdf` stat files are missing. | `0x101bf95e`, `0x101bfcab` | Easy |
| 10 | **Park Rangers Scott and Allen.** Three cut radio lines from mission t23. | `an123v16`–`18` | Easy |
| 11 | **Named race and brawl tracks**: Sewer Speedway, Vegas Indy, Zion Race, Redwoods Race, Slick Track Oval, Snowy Run and more. | `strings.ldl` 1379–1425 | Medium |
| 12 | **Seven unused mission cars**, including `t12jumper` (Cavera with a turret, two SuCCLeRs and NO2) and the armored `t24wagon` ("spaz4"). No mission loads them. | Section 3.3 | Easy |
| 13 | **Developer `I82>` console and debug overlays**: car telemetry, frame timing, entity-hopping camera. | `0x100f8265`, `0x1006a12f`, `0x100c415b` | Medium |
| 14 | **62 m Vegas neon sign and Area 49 lab set**: two hangar buildings, computers, tanks and amber cave crystals. | `aabngsgn`, `a_49*`, `a_micry1/2` | Easy |
| 15 | **Interstate '76 keychain and "LAMA" matchbook** main-menu props. | `sms3bx11.rim`, `sms4bx11.rim` | Cosmetic-Only |

**Suggested order:** 1, 2 and 5 first. They fix behaviour, need no new art, and 1 is the biggest surprise on the disc.

## 1. Hidden config, CLI and cheat hooks

### 1.1 Uncensored voices (NEW mechanism, clips PARTIAL)

1. The `.slc` loader checks whether the sixth character of each `.wav` name is `a` or `A`. If the profanity flag (config object `+0x134`) is set, it changes that character to `x`.
2. The flag comes from `Profanity 1` in `i82.cfg`. I found no other gate in the sim.
3. The shell hides its "Edited for TV" checkbox unless `nlang.cfg` exists with checksum `0x90a88e1a` (*shell* `0x1001bcd0`). The disc has no `nlang.cfg`, so the shipped UI never offers the option.

- All 35 `a` clips have an `x` partner, and all 35 `a` names are referenced by scripts.
- Open82 already lists the `x` clips in its jukebox, but as unexplained "alt" clips. It has no toggle.
- To wire it: apply the same one-letter swap when loading script audio, behind an off-by-default option.

Eleven more `x` clips have no censored partner, so the switch cannot reach them: `an102x05`, `ep013x00`, `ep014x00`, `gnskyx24`, `gntaux34`, `gntaux50`, `gntaux51`, `gntaux57`, `gntaux59`, `gntaux69`, `gntaux88`.

### 1.2 Cheats: retail versus Open82 (PARTIAL, Easy)

| Code | Retail behaviour | Open82 today |
|---|---|---|
| KISS | Destroys your current target | Repairs you |
| LOVE | Destroys every enemy, one after another | Refills ammo |
| CUDDLE | Toggles your invincibility | Correct |
| HUGS | Toggles invincibility for your *teammates* | Unlimited ammo |
| CARESS | Refills all weapons and specials | NO2 boost |
| IMLAME | Ends the mission as a win, with "Cheater!" | Correct |
| SYRUP | Other vehicles cannot move | Slow motion |
| MRFREEZE | Other cars, bunkers and pedestrians stop updating | Freezes AI bots |
| NUKEME | Destroys *you* | Destroys nearby enemies |

MRFREEZE is close, but retail also freezes bunkers and pedestrians. Retail reads cheats straight from the keyboard with no prompt (`0x100f41b0`) and blocks them in multiplayer.

### 1.3 Secret unlock files (NEW, Easy)

The shell only checks that the file exists in the game folder.

| File | Effect | Open82 |
|---|---|---|
| `zz_autobahn.cfg` | Shows the last three small cars: '65 Charpanet 3WC, Stein PappKarton ($467), '69 Lansell 800cc | Cars appear unconditionally, since the server lists all of `carlist.def` |
| `zz_creditline.cfg` | Sets the garage budget to about 10 billion | None |
| `zz_airlift.cfg` | Lists every mission on the load-trip screen | None by this name |

### 1.4 Command line (NEW)

| Switch | Effect | Effort |
|---|---|---|
| `-glide`, `-redline`, `-d3d`, `-powervr` | Picks the renderer DLL | Cosmetic-Only |
| `-N`, `-NH[=setup]`, `-NJ` | Network launch, host, join | Medium |
| `-L<save>` | Loads a save | Easy |
| `-M=<n>` | Stores a number at `+0x1b8`, later range-checked. Meaning not confirmed. | n/a |
| `-V` | Clears flag `+0x199`. Meaning not confirmed. | n/a |

- The parser is at `0x10072840` and accepts `-` or `/`.
- The launcher's default mission is `e3daya.msa`, which looks like an E3 demo map. It is not on this disc copy.
- The launcher also handles `.anet820` web-launch files (*stub* `0x401210`).

## 2. Cut gameplay, modes and debug tools

| Item | What it is | Open82 | Effort |
|---|---|---|---|
| Turreted IR/Radar missiles | See Top 15 #9. Icons `grlirmit.rim` and `grradmit.rim`; `.wdf` files absent. | PARTIAL: HUD icons mapped; the UFO names the radar one | Easy |
| Race locales | Seven track names, plus nine brawl locales | PARTIAL: Race mode exists, names do not | Medium |
| Motorcycle class | Garage tab and multiplayer weight class strings | HAVE (cut bike) | n/a |
| Developer console | Prompt `I82>`. Its commands `set texcounts` and `set locdisplay` are empty in retail. | NEW | Medium |
| Vehicle telemetry | Torque, power, RPM, gear, velocity, position (`0x1006a12f`) | NEW | Easy |
| Network/FPS line | Packets, bytes, ping and fps (`0x10041a82`) | NEW | Easy |
| Free Eye View | Working fly camera, 1–100 m altitude, absent from the default bindings (`0x100c69c0`) | HAVE (FreeCam) | n/a |
| View Next/Last/User Entity | Camera hops between objects; blocked in multiplayer (`0x100c415b`) | NEW | Easy |
| Toggle Binoculars | Action still sets an input bit (`0x100c6b9e`). I did not find what reads it. | NEW | Medium |
| Show Notepad | Registered, but nothing reads it: dead in retail | NEW | Medium |
| Track Distance, Shift LOD | Registered actions missing from the default bindings | NEW | Easy |
| `Weather_Bugs` | Valid weather type that no shipped mission uses | HAVE (parsed) | n/a |
| `Weather_Windy`, `Weather_Raining` | Also valid and also unused by shipped missions | HAVE (parsed) | n/a |
| Pine and RedWood tree classes | `Pine_Tree_Object`, `RedWood_Tree_Object`: no shipped `.stf` uses them | NEW | Easy |

### Mission-script verbs no shipped mission calls

I decoded all 21 `.slc` files. Of the 136 names in the script table, 36 are never called.

- **Working in the DLL but unused:** `race`, `fail`, `setHP`, `whoRammed`, `whoShot`, `ammoLesser`, `timeLesser`, `isAtFollow`, `camIsArrived`, `whichVehicle`, `setAnimation`, `musicStop`, `cbFrom`, `cbFromPrior`, `false`.
- **Empty stubs:** `playMovie`, `salvage`, `isGroovesFault`, `setHeliHeight`, `setUserRadar`, `startCar`, `stopCB`, `control`, `controlAll`, `controlDone`, `driveControl`, `behave`, `do`, `test`, `nearestBlg`, `allBlgDead`, `allEnemyDead`, `isWithinEnemy`, `setAvoid`, `toggleAvoid`, `setMaxAttackers`.

`getDifficulty` works in the DLL (`0x1000df97`) but is missing from every script's name table. `race` and `setAnimation` are the two worth exposing (Medium).

## 3. Unreferenced models, vehicles and props

104 of 608 models are unreachable from any mission, object file, config or DLL string. Open82 mentions 15 of them, leaving **89 NEW**. Sizes are metres, X × Y × Z, from the mesh. I checked names, sizes and textures but did not render the models.

### 3.1 Props (all NEW, Easy unless noted)

| Theme | Models |
|---|---|
| Redwood forest | `a_strtn1` tunnel (25 × 8 × 9; internal name `TreeTunnel01`), `a_bpost1.stf` (points at the tunnel), `a_trlog1` log, `a_pinet1/2` pines, `a_pcypt1` cypress |
| Desert | `a_stnnl1` canyon tunnel (85 × 55 × 105), an alternate sandstone skin of the used `a_stnnl9`; `aaebrdg1` bridge (60 m) |
| Area 49 | `a_49tnx1`, `a_49tny3` (buildings about 100 m wide), `a_49pip1`, `a_49cmbn`, `a_49cmc1`, `a_49cmp1`, `a_49tnlt` |
| Mine | `a_micry1`, `a_micry2` amber crystals; `a_micel1` steel structure (35 × 16 × 32) |
| Vegas | `aabngsgn` neon sign (62 m tall), `aabnsgn2`, `lvasgn05` "Mondo Burger", `lvasgn19`, `mlssgn14/20/22/24` mall signs, `a_mlmnq4` breakaway mannequin |
| Roadside | `a_wsign1` "Haulin' Oats Truck Stop", `a_newsp1` newspaper box, `a_crsgn1` One Way sign, `a_ogfnc1` fence |
| People | `a_cbsky1`, `a_llsky1`: static, unanimated Skye bodies. Purpose unknown. |
| Road pieces | `ra22la11`, `ra22ra11`, `ra42la11`, `rd11yd11`, `rtr_gg22` |

`a_mitnt2.stf` points at `a_mitnt2.six`, which does not exist.

### 3.2 Road signs (NEW, Easy): 52 models

- **Red and Blue Base:** `sdcfrb00`–`03`, `sdcfrr00`–`03`.
- **Las Vegas Railway:** `sd01rail`, `sd01tsnl`, `sd01tsnr`.
- **Route 95 / I-515 / Loop 695 gantries:** 22 `sd06*` models. Their artwork includes "Hazard Ahead, Combat Zone, Stay in Car".
- **Sewer signs ("Main Gate Control Station", "Tamville"):** `sd23bbd0`, `sd23bbd7`.
- **Other:** 12 `sdgn*` warning signs, `sd11clam`, `sd11thrl`, `sd16redx`, `sd16subw`, `sd16surf`.

### 3.3 Vehicle setups no mission loads

| File | Contents | Open82 | Effort |
|---|---|---|---|
| `t12fuzzrunner.vd` | Same police car as the shipped `t12fuzzrun.vdf`, plus three extra Armor specials. The `.vd` name means it never loads. | NEW, minor | Easy |
| `t12jumper.vdf` | Cavera with turret, two SuCCLeRs and NO2 | NEW | Easy |
| `t24wagon.vdf` ("spaz4") | Wagon, 15,000 armor, four weapon entries | NEW | Easy |
| `t01custom`, `t01palamino`, `t01royal` | Unused opening-mission cars | NEW | Easy |
| `t05dead1`, `t05dead2` | Unused mission 5 cars | NEW | Easy |
| `copgen01`, `drlgen01`, `golgen01`, `lisgen01`, `mangen01`, `palgen01`, `pnygen01`, `polgen01`, `vangen01` | Generic test loadouts | NEW | Easy |
| `bnkgen01`, `val_x999`, `valle999`, `valon998` | Bunker, Oiler, US Army, Family Tank | HAVE | n/a |

## 4. Unused UI, art and maps

| Item | What it shows | Open82 | Effort |
|---|---|---|---|
| `sms3bx11.rim`, `sms4bx11.rim` | Interstate '76 keychain; LAMA matchbook with bullets | NEW | Cosmetic-Only |
| `wonlogo.rim`, `wonsplashwindow`, `wonconnectwindow` | World Opponent Network login screens | NEW | Cosmetic-Only |
| `gspacid2.rim`, `gspcloa2.rim` | Second garage icons for Acid-X and Radar-X | PARTIAL: base items exist | Easy |
| `ldscrn.bmp`, `loadbar.bmp` | Loading screen with car, Taurus and Skye | PARTIAL: `loadbar` referenced | Cosmetic-Only |
| `ht07sk00.bmp`, `ht07sl00.tga` | Storm sky and desert horizon for mission 7, which ships using set 06 | NEW | Easy |
| `tsb_`, `tsf_`, `tsl_`, `tsn_*.bmp` and 3 blends | Seven extra snow ground tiles | NEW | Easy |
| `t49_4900`–`4903.bmp` | Area 49 tarmac tiles with hazard stripes | NEW | Easy |
| `gs1_pht1.bmp`, `lv_plsbv.bmp`, `lv_plshs.bmp` | "Phantom 309 Truck Stop", "Vacation Inn Casino", "Las Vegas Hospital" | NEW | Cosmetic-Only |
| `sg_101frt.tga`, `sg_280frn.tga` | US 101 and I-280 California shields | NEW | Cosmetic-Only |
| `x_mirror.tga`, `zledtmtr.tga`, `zsoctspe.tga` | Mirror frame and two gauge-like images | NEW | Cosmetic-Only |
| `delsquare.bmp` | Car skin template, apparently the De Landau | NEW | Cosmetic-Only |
| `nofingerwindow` | Unused shell dialog, still wired at *shell* `0x100254c0` | NEW | Cosmetic-Only |

In total, 40 TGAs and 87 BMPs have no reference. 37 and 86 of those are NEW; most are building wall textures.

**Hidden text (NEW, Cosmetic-Only).** `strings.ldl` contains "INFOCOM SOFTWARE, INC. / V-NET VEHICLE CUSTOMIZATION TOOLSET" and leftover placeholders beginning "I hate rainbows!". `t21.obx` and `t23.obx` hold secret objectives, including "For this, the Gods are pleased."

**Developer leftovers in `i82.zfs`:** `swap.bat`, `connect.bak` (player "CaemlynMan"), three model-export logs, and `cvpitdef.log`. The last lists an acid warning gauge (`G_alacid`) and gunner seats.

## 5. Unused audio, VO and cut story lines

73 of 588 voice clips are never named by a script, volume list or DLL. All 73 are already in Open82's jukebox, but mostly as bare file names. 46 are the `x` clips from section 1.1. The other 27 include:

| Clip | Machine transcript (approximate) | Suggested use |
|---|---|---|
| `an123v16`–`18` | "Yes, Ranger Scott, there they are." / "I'm going as fast as I can, Ranger Allen." / "I'm sorry, Ranger Scott, it's over." | t23; its sibling `an123v15` is used there |
| `an006v11` | "This is Dickie Leader to Dickie Five. Run back to base… Situation critical. Request assistance." | t06 |
| `an005v06` | Game-show host: "…you're still conscious! … A champion or a pile of dickies?" | t05 arena |
| `an015v06` | "Groove, open your mouth, drop it, drop it…" | t16 |
| `an218v23`–`25` | "Skye, you okay back there?" / "Groove, you okay back there?" / "Yeah." | t23 |
| `gnskyv11` | "…You're just too old for this kind of work." | Banter |
| `ep006v00` | Full 38-second mission recap. Retail uses it split into shorter clips. | Mission 7 intro |

Two `x`-only clips matter for the story. `ep014x00` is a 33-second Area 49 speech, and `an102x05` is a radio call from "Oklahoma Crude One". Open82 labels the `ep` files "Epilogue", but the ones above are recaps and mission narration.

**Named in scripts but never reached (NEW, Easy).** By static analysis of script flow, 17 lines sit in code that never runs:
- `an118v02`–`05`, `v08`, `v09`, `v11`–`v13`: passenger damage reactions, such as "Easy, Nitro, you got passengers."
- `an005v20`–`23`: arena cheers. Files `v22` and `v23` are missing from the disc.
- `an116v08`, `gncopv04`, `gncopv05`, `gnsssv01`.

**Sound effects:** 14 WAVs have no retail reference. Open82's source mentions all of them (HAVE).

**Music:** the ten tracks are CD audio addressed by number, so I could not test them for orphans by name.

## 6. Unused animation clips and Easter eggs

`taurus`, `skye`, `dickie`, `sheriff`, `contra` and `sss` all share the same 28 clip durations. I computed the poses for Taurus.

| Clip | Motion | Retail | Open82 | Effort |
|---|---|---|---|---|
| 17 | Right-arm wind-up and swing, 1.53 s | **Never loaded** | NEW | Medium |
| 18 | Seated, dives about 3 m sideways, ends on the ground, 1.53 s | **Never loaded** | NEW | Medium |
| 1, 3, 2 | Arms-out fall, crouched landing, collapse | States 9, 10, 11 | NEW: uses clip 9 in the air | Easy |
| 12 | Short step settling into idle, 0.4 s | State 3 | NEW | Easy |
| 13, 14 | Standing with feet at different heights, like slope stances | Used | NEW | Easy |
| 16 | Crouch-and-rise, 1.7 s | States 26, 27 | NEW | Easy |
| 19 | Small sway, 0.8 s | State 21 | NEW | Easy |
| 8, 10, 11 | Leg-cycling poses with the hips held still | In the table; no direct use found | NEW | Medium |

- Open82 uses clips 4, 5, 6, 7, 9, 15, 23 and 26.
- `anim-gmortar.sbx`, an animated mortar, is unreferenced in retail and already mentioned in Open82 (HAVE).
- I found no hidden `H_*` nodes on the characters beyond the normal rig, LOD and camera markers.
- The `egg1`–`egg5` cars are HAVE.

## 7. Method and limits

- **Archives:** all 3,379 members of the six archives (bmp, i82, mrm, tga, wav, ui565) were extracted. There are no duplicates and no hidden data between entries.
- **References:** I traced reachability from missions, scripts, configs, UI files and both DLLs' strings. `fcheck.txt` was excluded because it lists nearly everything. Names built at run time can cause false orphans; I excluded the numbered sequences I recognised.
- **VO transcripts:** made locally with the small Whisper `tiny.en` model. Expect wrong words. Listen before quoting or subtitling.
- **Not on this disc copy:** `i82.exe`, `sbx.zfs` (its models are in `i82.zfs`), `subtitle.txt`, `movies/*.bik`, `e3daya.msa`, `nlang.cfg`. I could not check these for lost content.
- **Not tested:** nothing was run in the retail game. DLL behaviour comes from disassembly.
