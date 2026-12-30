# Open82 vs. retail Interstate '82: post-Wave-147 parity audit

**Audited tree:** HEAD `53542826` (Wave 146) plus the uncommitted Wave 147 working tree, 2026-12-29.
**Previous audit:** `docs/CLAUDE_1TO1_GAP_AUDIT.md` (Wave 140, baseline `31e6ea7e`, 40 items).

## 1. Result

**Open82 is not yet indistinguishable from retail.** The claim that Waves 141–147 closed 34 of the 40 gaps does not hold. I count **14 closed, 21 partial, 4 open and 1 withdrawn** (R9, which was my own error). Most partial items have the right feature in place but the wrong size, colour, trigger or placement.

This pass also found 32 gaps the first audit missed. The combined work list has 58 items:

| Domain | P0 | P1 | P2 | P3 | Total |
|---|---|---|---|---|---|
| Rendering and VFX | 1 | 5 | 6 | 1 | 13 |
| HUD, including world labels | 0 | 10 | 10 | 1 | 21 |
| Shell, garage and controls | 0 | 2 | 4 | 2 | 8 |
| Multiplayer | 0 | 2 | 4 | 1 | 7 |
| Audio | 1 | 2 | 4 | 0 | 7 |
| Simulation | 0 | 0 | 0 | 2 | 2 |
| **Total** | **2** | **21** | **28** | **7** | **58** |

The five that give the port away fastest:

1. **NR1 (P0):** the world is lit and tone-mapped differently, and is far too bright.
2. **NA1 (P0):** machine guns fired by anyone except the local player make no firing sound.
3. **NA2/NA3 (P1):** other cars have no engine sound, and the player's engine pitch curve is wrong.
4. **NH1 (P1):** the HUD does not scale with the screen; retail's does.
5. **R7 (P1):** the preset labelled "Classic 1999 (1:1 Default)" turns extended fog on.

### Method and limits

- Read-only static work: disassembly of `.game-data/re/i82sim.unpacked.dll` (image base `0x10000000`, file offset = VA − base), extracted retail archives, 1999 screenshots in `shots/real_1999/`, existing Open82 captures and the current source.
- I did not run Open82, retail, `cargo` or any test. "Closed" means the code matches the retail evidence, not that I watched it run.
- Line numbers refer to the tree above. Wave 147 is uncommitted, so they will drift.

**Severity.** P0: shows in ordinary play and breaks the illusion at once. P1: clearly wrong beside retail. P2: noticeable in particular screens or situations. P3: minor, unproven or blocked.

**Evidence.** **C** = confirmed on both sides. **I** = the retail side is inferred; the item says what is missing.

**Short names.** `ui` = `crates/i82-ui/src/lib.rs`, `client` = `crates/i82-client/src/lib.rs`, `sim` = `crates/i82-sim/src/lib.rs`, `audio` = `crates/i82-audio/src/lib.rs`, `mp.rs` = `crates/i82-server/src/mp.rs`, `render/` = `crates/i82-render/src/`. "@640" means retail's 640×480 layout units.

## 2. Corrections to the first audit

Some work in Waves 141–147 followed mistakes in my first audit. These are mine, not the implementers':

| Item | What I said | What the DLL or data shows |
|---|---|---|
| **H9** | The tach/speedo arc is a row of coloured segments (`0x10152a9c–0x10152c36`) | That loop draws **digits**. The arc is one `zlogtmtr.tga` sprite clipped left to right (`0x101528f9–0x101529d6`, clip helper `0x10145bf0`). The texture is already coloured, so it must not be tinted. |
| **H11** | Gauges fade when the camera changes | The `exp(−16t)` at `0x10152758` follows the **engine turning on or off** (car +0x3b4: +0x64 ≠ 0, +0x61 = 0, +0x68 ≠ 0). |
| **R9** | Retail has a smooth skyline; ours is blocky | The horizon art has almost purely on/off alpha (`ht03sl00.tga`: 49,979 pixels at 255, 15,043 at 0, 512 at 53), and `og_07.jpg` shows the same stair-steps. **Withdrawn. Do not smooth it.** |
| **Audio** | "No other audio gap was found" | There are seven; see section 4.5. |
| **Shadow** | `shadowmp.tga` is referenced at `0x1012aeb3…0x1012b89f` | Those instructions read the fill colour `0x80101010` at `0x10274d60`, which sits just before the filename string. This changes how the vehicle shadow works (NR4). |

## 3. Re-score of the original 40 items

| ID | Status | Current evidence | What remains |
|---|---|---|---|
| R1 water mirror | **PARTIAL** | Mirrored camera at `client:10709–10872`; shader `render/planar_water.wgsl` | Low resolution, unfogged, double tone-mapped, invented tint and ripple. See R1 below. |
| R2 paint dents | **CLOSED** | `client:8972–9258` stamps `paintdmg.tga` | – |
| R3 car shine | **PARTIAL** | `Reflection_Map` used at `render/sky.rs:453–534`, `client:11077–11099` | Physically based highlight rather than retail's separate sphere-map pass |
| R4 headlights | **CLOSED** | Cones gone, one left-hand projector, local car only: `render/model.rs` ~3260–3300 | P3: disc mask and switch-off decay |
| R5 star flares | **PARTIAL** | Camera-facing and distance-scaled: `client:7587–7668` | No occlusion or fade test; no minimum screen size |
| R6 lens-flare ghosts | **PARTIAL** | Ghost chain at `client:8900–8970` | Sun only; retail also makes ghosts from other lights |
| R7 fog and draw distance | **OPEN** | `render/lib.rs:85–87` defaults to 2.5× fog, 3.5× clip, authentic fog off; `web/app.js:5169, 5212` | Default is not retail |
| R8 explosion | **CLOSED** | 16 radial fire parents: `client:4456–4553` | Extra invented layers remain (NR5) |
| R9 skyline | **WITHDRAWN** | Section 2 | – |
| R10 shell casings | **CLOSED** | `client:4793–4820` | – |
| R11 underground map swap | **CLOSED** | Present in client | – |
| H1 bitmap font | **PARTIAL** | Used for the feed, mode subtitle, ticker, salvage and world labels (`ui:2807`) | Scoreboard, gauge captions and other text still use the engine font |
| H2 ammo digits | **CLOSED** | Digits removed | The bar shrinks along the wrong axis (NH2) |
| H3 invented text | **PARTIAL** | `ui:3723–3761`, `3874–3879`, `client:5790` | Eight or more invented strings remain |
| H4 score ticker | **CLOSED** | `client:9143–9183` | – |
| H5 SALVAGE text | **PARTIAL** | Shown, but joined into one line at `client:9185` | Wrong position and layout |
| H6 kill/result wording | **CLOSED** | `crates/i82-sim/src/messages.rs` | Network messages are tracked under M6 |
| H7 weapon divider | **PARTIAL** | 1 px green line in the weapon panel | Wrong size, colour and blending |
| H8 gauge clutter | **PARTIAL** | Gear digit removed | "CRANK" `ui:3790`, "ENG OFF" `ui:3797` and "START"; "SKID" `ui:3820` |
| H9 gauge arc | **PARTIAL** | `retail_gauge_arc_color`, `ui:752` | Tints an already coloured texture (my error) |
| H10 scoreboard | **PARTIAL** | One padded text block, `ui:3106–3335` | Not retail columns, font or colours |
| H11 gauge fade | **PARTIAL** | `HudCameraFadeState`, `ui:722–750` | Wrong trigger (my error); now part of NH4 |
| U1 toolbar over game | **CLOSED** | `web/index.html:51` | Still shown in shell menus (NU1) |
| U2 splash screen | **OPEN** | `web/index.html:1594–1633` | 10 buttons with subtitles and panels; retail has 8 |
| U3 retail controls | **PARTIAL** | Preset at `web/app.js:5607–5629` | Default is still WASD; arrow keys are hard-wired to driving |
| U4 garage | **PARTIAL** | Current Vehicle and cash box: `web/garage.js:1923–1971, 2026` | Layout and buttons differ |
| U5 key config | **PARTIAL** | 21 rows, `web/app.js:5630–5652` | Retail has 42 |
| U6 graphics options | **PARTIAL** | Lens flares, car shine and water present | Retail window layout and several options missing |
| U7 shell art and layout | **OPEN** | 51 of 86 images named in `i82.ldl` never appear in the web source | Most windows are browser forms |
| U8 intro/cut-scene video | **OPEN, blocked** | No `.bik` files available | Needs source data |
| M1 world name labels | **PARTIAL** | `client:8781–8895` | Text size and height rule wrong |
| M2 host limits | **CLOSED** | `web/index.html:1806–1885` | P3: weight-class names |
| M3 whisper chat | **PARTIAL** | Server routing at `mp.rs:2572–2625`; web only through `/w` (`app.js:4959–4967`) | No in-game recipient switching |
| M4 AI players | **PARTIAL** | Per-driver roster for solo games (`app.js:4750`) | Multiplayer has only a count and 3 skill levels |
| M5 room options | **PARTIAL** | Auto-Respawn done (`mp.rs:147`) | Synchronize Launch absent |
| M6 network messages | **PARTIAL** | Illegal vehicle and booted text: `mp.rs:893–949` | #110, #111 and #113–117 missing; no version check |
| S1 AI rosters | **CLOSED** | `crates/i82-sim/src/roster.rs` | – |
| S2 loadout cap | **CLOSED** | Solo cap of 1 shield and 2 specials | – |
| S3 rumble | **CLOSED** | `web/app.js:4291–4298` | – |
| A1 sound distances | **CLOSED** | `audio:1295–1375` | – |

## 4. All remaining gaps

`N…` IDs are new in this audit.

### 4.1 Rendering and VFX

| ID | Pri | Ev. | Retail | Open82 now | Fix |
|---|---|---|---|---|---|
| **NR1** Lighting and tone | **P0** | C (result), I (exact combine) | Fixed-function: texture × (ambient + diffuse·N·L), no tone map. m10 uses ambient .20, diffuse .60. Sand from source texture averaging 175,143,109 appears as **136,107,85** (`og_07`) and **154,121,96** (`og_06`). | The same sand is **206,183,150** in `w145_m10_retail_scoreboard.png`, brighter than its own texture. Ambient ×1600 and a 14,000 sun (`render/sky.rs:63–65`), then ACES film tone mapping (`client:3103, 10901, 14385`; `main.rs:667`; `render/water.rs:116`). | In Classic: `Tonemapping::None` on every camera, and a vertex-lit material that multiplies in gamma space. Keep the current path for Enhanced and RT. |
| **R7** Fog and draw distance | P1 | C (default), I (setting's effect) | Per-map `Fog_Min/Max` and clip plane; m10 is 145/195/200 m, fog 92,92,92. Per-vertex fog (`0x1016a940–0x1016a9b2`, `0x10173df7–0x10173e38`). | Fog ×2.5, clip ×3.5 (`render/lib.rs:85–87`); camera far plane 8000 (`client:3113`). Distant hills become flat grey slabs. | Make authentic fog the Classic default in Rust and in the web preset. First decode what `Far_Clipping_Plane 2` in the shipped `i82.cfg` does to these values. |
| **R1** Water mirror | P1 | C | Sharp full mirror (`og_08`). Vertex colour `0x7f7f7f7f` (`0x100e4540`), one quad per wet 32 m tile (`0x100e4529–0x100e46b7`), mirror matrix `0x1016a9c0–0x1016ab07`. | 256×144 target (`render/water.rs:67–72`), ACES applied twice, no fog added, no clip plane at the water, only the first water plane, fixed 16:9. Invented blue tint (`scene.rs:767`), ripple, and .78→.36 view-angle blend (`planar_water.wgsl:28–38`). | Render at window size and aspect, clip at the water plane, add fog, and blend a plain 50 %. Remove tint, ripple and view-angle blend. Texture repeat should be 32 m (inferred), not 64 m. |
| **NR2** Hills fade into the sky | P1 | I | In `og_06`, `og_07` and `og_09` far terrain dissolves into the panorama. The mechanism was not decoded. | Terrain fades to a flat fog colour in front of the panorama. | Decode terrain draw state near the clip plane first, then fade terrain alpha toward the clip distance. |
| **NR3** No mipmaps | P1 | C (ours), I (shipped default) | Has a `MIPMapping` option (`0x10071e7b`); shipped `i82.cfg` sets `TriLinearFiltering 1` and `AntiAliasing 1`. | Classic turns world filtering off (`render/texture.rs:151, 292–294`), so distant windows and tiles shimmer. | Generate mips and use trilinear filtering in Classic. |
| **NR4** Vehicle shadow | P1 | C | Draws the car's real triangles into a shadow texture (`0x1012ad09–0x1012b43c`, triangle fill `0x1012b680`, colour `0x80101010`), so the shadow has the car's outline. | One blurred `shadowmp.tga` rectangle sized to the car (`render/model.rs:3312–3345`). | Render the car's silhouette from the light direction into a small per-car texture and project that. |
| **R3** Car shine | P2 | C | Separate sphere-map pass (`0x10123cd0`) × paint alpha. | A cubemap attached to the camera, so terrain and props also receive it. Dome mapping is guessed from the file extension. | Sphere-map term in the vehicle material only. |
| **R5** Star flares | P2 | C | Visibility and fade test at `0x1008c895`. | Flares show through walls and shrink away with distance. | Raycast for occlusion, fade, and set a minimum screen size. |
| **R6** Flare ghosts | P2 | C (screenshot) | `og_01` shows ghosts from ordinary lights. | Sun only. | Feed visible vehicle and map flares into the ghost pass. |
| **NR5** Extra explosion layers | P2 | C (ours), I (absence) | 16 radial fire parents (`0x10068594–0x10068636`). | The same, plus a ground shockwave ring, an `xplna` billboard and 10 extra puffs (`client:4383–4553`). | Trace the retail effect list, then remove the layers it does not contain. |
| **NR6** Map light brightness | P2 | I | Uses each map light's own data. | Every light gets intensity 140,000 (`render/scene.rs:810`) and at least 25 m range. | Derive both from the `.msa` light record as part of NR1. |
| **NR7** Tile seams | P2 | C (our captures) | None visible in the 1999 shots. | Thin lines at tile borders on m10; hard road ends on t14. | Clamp or inset edge texture coordinates; recheck after NR3. |
| **R4** leftovers | P3 | C | Circular `litebeam.tga` mask and switch-off decay. | Plain spot light, instant off. | Mask the spot; add the decay. |

Brightness figures are averages of similar sand areas, not aligned pixels. The gap appears in four separate Open82 captures, so camera position does not explain it.

### 4.2 HUD

| ID | Pri | Retail | Open82 now | Fix |
|---|---|---|---|---|
| **NH1** Scaling | P1 | Everything scales linearly from 640×480 (`0x10144df0`, `0x10144e30`). | Fixed pixels; the scale never goes above 1.0 (`ui:831`). At 1080p the HUD is under half its retail size. | Scale from window width/640 and height/480. Do this first. |
| **NH2** Ammo bar | P1 | 20/640 wide, anchored at the bottom, shrinks **downward** (`0x10156a24–0x10156a44`); lit `0x4400ff00`, off `0x0000ff00`. | Shrinks sideways (`ui:3921`). | Change height from the bottom edge. |
| **NH3** Weapon recharge | P1 | The icon itself fills left to right: lit `0x90ffffff`, dim `0x40ffffff` (`0x10155fd9–0x101561ee`). | Separate yellow bar (`ui:1864`, `3938`). | Split the icon at the charge fraction; delete the bar. |
| **NH4** Engine-off power-down (includes H11) | P1 | Weapons and radar fade at rate 10 (`0x1015534f`, `0x1014e3d1`), gauges at 16 (`0x10152758`), when the engine stops. Radar goes grey `0xff808080`. | No power-down; a fade tied to camera changes instead (`ui:722–750`). | Replace it with a fade driven by engine state and time since the change. |
| **NH5** Target box and lock | P1 | Radius = clamp(focal·size/depth, 23, 150); box is .6r × .4r per half; four `t_rect3.tga` corners, always red (`0x10153c40–0x10153ed8`). Locking: four `lockgraf.tga` pieces close in, yellow to green. Shielded: `targshld.tga` over the box (`0x1015424e–0x101544d9`). | Fixed 64 px box with tinted corners (`ui:4203`). | Implement the retail geometry. |
| **NH6** On-foot HUD | P1 | No weapon panel (`0x101552ec`), radar (`0x1014e34d–0x1014e359`) or tach. | Shows a ".45" row (`ui:3829`) and the radar. | Hide them. |
| **NH7** Message feed | P1 | One message, 5.0 s, scale 0.8, black shadow then white, y = .0875 H (`0x100fad50`, `0x100fb798–0x100fb7c9`, `0x100fb898–0x100fb942`). A second kind sits at (.5 W, .35 H) for 5 s (`0x100fada0`). | The latest line stays forever; no timestamps (`sim:3102`). | Add expiry, position and the second kind. |
| **H5** SALVAGE | P1 | Amount centred at y = .9 (H − h), label 1.5 lines above it. | One line at top 22 %. | Two lines at the retail position. |
| **H1** Bitmap font | P1 | All HUD text uses `font.tga`/`font.met`. | Several areas use the engine font. | Move all remaining Classic text over. |
| **H3** Invented text | P1 | Player text comes from `simtext.txt` and mission scripts. | "OBJ:", "MISSION:", "MISSION BRIEFING", "HOT POTATO … RAM SOMEONE!", "CARRYING TROUT …", "[MUTED]", "RESPAWNING...", "KILLED/WRECKED - PRESS FIRE …" (`ui:3723–3879`), "Results in Ns [Enter]" (`client:5790`), car prompt banner, objective tick, large trout badge and scoreboard key legend. | Hide in Classic; keep under Enhanced if wanted. |
| **NH8** Damage/threat lamps | P2 | Idle: left `0x66550000`, right `0x66555500`. Lit: `0xaaff0000`, `0xaaffff00` (`0x10140f09–0x101412d8`). | Greyish when idle; invented orange stage. | Use the retail colours and two states. |
| **NH9** Radar | P2 | (5,3,104,104)@640; blips 4×4, target `target_t.tga` 8×8; trout carriers blink at 4 Hz (`0x1014e2c4–0x1014e333`). The player arrow belongs only to the full map (`0x10149b82`). | Player arrow, 5–8 px blips, dark backing. | Match sizes; remove the arrow and backing. |
| **NH10** Condition bar | P2 | Scale 1/(20 + max armor + max internal); green `0x9000ff00`, yellow `0x90ffff00`, red 20-unit stub, grey `0x90707070` (`0x101428ec–0x10142a80`). | Fixed 30/70 split. | Use the vehicle's real maximums. |
| **NH11** Empty weapon | P2 | Icon and lamp turn grey (`og_09`). | No such state. | Add it. |
| **NH12** Weapon rows | P2 | Icon 72×15, row pitch 19, no frame; `wpselect.tga` lamp only on selected or grouped weapons. | Framed 96×22 boxes with a dim dot on every row (~`ui:3560`). | Match the sizes; draw no idle lamp. |
| **H7** Divider | P2 | 4/480 high, icon-wide, additive `0x99663300` fading to `0x44444444` (`0x10155900–0x10155dc0`). | 1 px green line. | Replace it. |
| **H8** Gauge captions | P2 | RPM and MPH captions in `0xffa0a0a0` only. | "ENG OFF", "CRANK", "START", "SKID". | Remove them in Classic. |
| **H9** Gauge arc | P2 | Untinted sprite, colour `0xff585858` × fade; (147,407,90,44) and (403,407,90,44)@640. | Extra green-to-red tint. | Remove the tint. |
| **H10** Scoreboard | P2 | Real columns on `textbg.tga`, "You" (#135), team lines, `0xff9f9f9f` (`0x1014f360–0x1014f730`). | One padded text block with an invented header. | Rebuild as columns. |
| **M1** World labels | P2 | Fixed text size; only the height above the target changes with distance, clamped to 23–150. | Text shrinks with distance (`ui:570`, `client:8781–8895`). | Fixed size; use the retail offset −(h + .5333 r). |
| **NH13** Reticle | P3 | Plain white; hidden when the view is turned away. | Cream, pulses red. | White, no pulse. |

Every HUD item is confirmed (C) on both sides.

### 4.3 Shell, garage and controls

| ID | Pri | Ev. | Retail | Open82 now | Fix |
|---|---|---|---|---|---|
| **U2** Splash | P1 | C | 8 buttons at x 42, y 51–352, step 43: New Trip, Load Trip, Training, Instant Action, Multiplayer, Options, Credits, Exit. | 10 buttons plus "Return To Arena", subtitles, title bar, vehicle card, drop hint and 4 coloured keys. | Rebuild from `splashwindow`; move the extras elsewhere. |
| **U3** Default controls | P1 | C | `bindings.def`: numpad driving; Left/Right/Down Arrow look left/right/back. | WASD default (`app.js:5583`, `client:378`). Arrows always drive (`client:3833–3853`); looks are fixed to `[`, `]` and `V` (`client:3693–3697`). | Make retail the Classic default, keep WASD as a preset, and free the arrows. |
| **U4** Garage | P2 | C | Cancel/Purchase/Repaint; cash box at 558,421, 218×83, with 37×25 accept/revert/cancel. | Header, tabs, Save/Undo/Clear/.VDF and four keys (`index.html:1901–1949`). | Match the window; move the extras to a secondary menu. |
| **U5** Key config | P2 | C | 42 actions. | 21, three of them not retail. Missing: ped roll L/R, Escape, hardpoints 1–6, specials 1–5, views, looks, Show Scores, Chat, Team Chat. | Add actions and bindings. |
| **U6** Graphics options | P2 | C | `graphicoptionswindow`, 621×440. | Display, special-effects, car and world controls missing. No shadow, vegetation or traffic switches. | Rebuild and connect the options. |
| **U7** Windows and art | P2 | C | Bitmap windows: options 444×425, key config and credits 772×504, load trip 444×373, training 426×303, mission result 426×224. | Browser inputs and selects; 51 named images unused. | Build one LDL-style layout component and port the windows one at a time. |
| **NU1** Toolbar in menus | P3 | C | None. | Visible outside gameplay. | Hide in Classic. |
| **U8** Video | P3 | – | Bink cut-scenes. | No source files. | Blocked. |

### 4.4 Multiplayer

| ID | Pri | Ev. | Retail | Open82 now | Fix |
|---|---|---|---|---|---|
| **NM1** Remote movement | P1 | C (ours), I (retail) | Not analysed (`net.dll`). | Remote cars and people jump to each packet's position, about every 50 ms (`sim:2829–2925`, ~`2318–2345`). No turn rate is sent (`mp.rs:244–277`). | Interpolate or extrapolate, with a snap limit for large errors. |
| **NM2** Remote state | P1 | C | The target bar needs remote armor; engine-off hides a car from radar. | Packet carries no health, armor, engine state, turret angle or selected weapon. | Add optional fields. |
| **M3** Whisper chat | P2 | C | Chat prompt shows and switches the recipient: all, team or a player (simtext #85, #86). | Must type `/w name text`. | Add recipient switching in the in-game prompt. |
| **M4** AI players | P2 | C | Add, change and delete individual AI drivers; five levels (`editplyr.ldl`). | Count plus 3 levels (`mp.rs:343–352`). | Per-bot list in `SetMatch`; reuse the solo editor. |
| **M5** Synchronize Launch | P2 | C | Host option. | Absent. | Add the flag and hold the start until all players are ready. |
| **M6** Network messages | P2 | C | #110–117: timeout, lost connection, booted, invalid assets, version mismatch. | Two kinds, one with extra parser detail appended (`mp.rs:893`). | Use the retail strings; add a version check at join. |
| **M2** leftovers | P3 | C | Weight list includes "Motorcycles". | Missing, and there is an extra "Other (Bus / Truck)". | Correct the names. |

### 4.5 Audio

| ID | Pri | Ev. | Retail | Open82 now | Fix |
|---|---|---|---|---|---|
| **NA1** Silent guns | **P0** | C (ours) | Every shooter's gun can be heard. | Looping gun sounds are skipped for **every** shooter (`audio:310, 644`) and played back only for the local player (`client:4995–5025`). `wlmgun`, `whmgun`, `wvulcan`, `wcutlase` and `wflamthr` are silent for AI and remote cars. With two different loops linked, only one plays (`client:5021`). | One positional loop per firing car and weapon. |
| **NA2** Other engines | P1 | C | One engine loop per car (`0x1007c700–0x1007c7ad`), updated while running (`0x1007d1e2–0x1007d22e`); 3D for other cars. | Only the player's engine (`client:5069`). | Positional engine loops for nearby cars, with a voice limit. |
| **NA3** Engine pitch | P1 | C | Pitch % = clamp(45 + (rpm − 1050) × .0211009, 45, 160); constant base volume 55 (`0x101ef436–0x101ef4bf`). | .62 + rpm/6500 × 1.18, and volume rises with rpm (`audio:927–931`, `client:5299–5303`). At 1050 rpm: .81 against .45. | One shared retail function. |
| **NA4** Invented ambience | P2 | C | Most missions declare no ambient sound. Only m01, m06 and m12 do. | `level_ambient_wav` adds loops (`audio:601`). | Use only what the map declares. |
| **NA5** Invented stings | P2 | C | `bcheerup.wav` appears only in `t23.slc`; `sirenon.wav` is never referenced. | Played on mode banners (`audio:488`). | Remove in Classic. |
| **NA6** Announcer | P2 | I | Clips are named in `mbrawl.slc` and `mpotat.slc`; triggers not decoded. | Chosen at random from English feed text (`client:5442–5475`, `audio:424`). | Decode the script triggers, then drive them from events. |
| **NA7** Siren, fire, stall | P2 | C (siren), I (others) | Siren per car, distances 0/0x40 (`0x1007c580–0x1007c5c0`). | One siren voice with 120 m linear falloff (`client:5360`); fire and stall loops for the player only. | Use the same per-car loop system as NA2. |

### 4.6 Simulation

No placeholder or unimplemented code turned up in the simulation. Two P3 items remain:

- **NS1:** two hot-potato values are marked approximate: the pedestrian socket (`crates/i82-sim/src/modes.rs:387`) and the touch bounds (`modes.rs:1577`).
- **NS2:** choices recorded by earlier waves without retail proof: reserve-driver order, the direct tactic-row mapping, trimming order for oversized loadouts, the bail-out dive and the `carroll.wav` substitution.

## 5. Already right: do not change

- No Doppler effect. Retail has none here.
- Skid and road sounds are for the local player only (`0x10065290`).
- Radar warning sound: retail slot 9 is `ckradar0.wav` (table `0x1027a730`, use `0x1014e0b0–0x1014e148`), and Open82 plays the same file.
- The target's name is stored (`0x10154149`), but I found no code that draws it. Do not add it.
- Scorch marks stay in Lost Features. The rear-view mirror is off by default (`0x1006eea4`).
- The blocky horizon edge is retail art (section 2).

## 6. Four-track plan

**A short setup step must come first.** Four agents can work without sharing files, but not from today's tree: `HudSnapshot` lives in `sim` (line 167) and is read by `ui` and `client`, so adding a field in one track would break another track's build. One agent should first commit Wave 147, then add the shared fields below with safe defaults and no behaviour change. All four tracks branch from that commit.

### Step 0: shared interfaces

| Interface | Additions | Filled by | Used by |
|---|---|---|---|
| `HudSnapshot` (`sim:167`) | Engine on/off and seconds since change; max armor and internal; same for the target; per-weapon charge fraction and usable flag; target radius; shielded flag; feed entries with kind and time | D | B |
| `HudState`, world labels, ghosts (`ui`) | Projected target radius; label height offset; list of visible flares; SALVAGE label and amount as separate fields | A | B |
| `KeyBindings` (`client:354`) and its JSON | IDs for all 42 retail actions | A | C |
| Audio state JSON (`client:5413`) | `voices: [{id, wav, pitch, vol, pos, min, max}]` | A | C |
| Engine and distance functions (`audio`) | `retail_engine_pitch(rpm)`; per-car loop description | D | A |
| `State` packet (`mp.rs:244`) | Optional health, armor, engine, turret, angular velocity and selected weapon | A exports, C sends, D relays | A, C |
| `SetMatch` and join (`mp.rs:343`) | `sync_launch`, per-bot list, client version | C | D |

New packet fields need `#[serde(default)]` so older clients still connect.

### Track A: Render and client

**Owns:** `crates/i82-render/**`, `crates/i82-client/**`

1. NR1 with NR6. Every later visual comparison depends on this.
2. NR3, R7, then NR2.
3. NA1, NA2 and NA7: build the per-car voice list; use Track D's pitch function for NA3.
4. R1, NR4.
5. R3, R5, R6, NR5, NR7.
6. Client side of U3/U5 (free the arrow keys, add actions), H5, M1 and NM2; remove the results-countdown suffix (H3).
7. R4 leftovers.

**Done when:** m10 sand is within about 10 levels per channel of the 1999 shots from a similar camera; an enemy machine gun is audible; still water shows a clear mirror.

### Track B: HUD

**Owns:** `crates/i82-ui/**`

1. NH1, the base for every other size.
2. H1, H3, H8, NH6: correct font, invented elements gone.
3. NH2, NH3, NH11, NH12, H7: weapon panel.
4. NH4, H9: engine-off fade and gauges.
5. NH5, NH9, NH8, NH10.
6. NH7, H5, M1, H10.
7. NH13.

**Done when:** element rectangles match the retail numbers at 640×480, 1024×768 and 1920×1080, and no Classic string is missing from `simtext.txt` or the mission data.

### Track C: Web shell

**Owns:** `web/**`

1. R7 preset and U3 default controls (small, high value).
2. Browser playback of the voice list (NA1, NA2, NA7).
3. U2, then the shared LDL layout component for U7.
4. U4, U5, U6.
5. M3 prompt; M4 and M5 host controls; NM2 packet sending; M2 names.
6. The remaining U7 windows; NU1.

**Done when:** each rebuilt window matches the positions in `i82.ldl`, and all 42 actions can be rebound and saved.

### Track D: Server, simulation and audio

**Owns:** `crates/i82-server/**`, `crates/i82-sim/**`, `crates/i82-audio/**`

1. Fill the new `HudSnapshot` fields. Track B cannot show real data until this lands.
2. NA3 function; stop discarding other shooters' loops (NA1); remove NA4 and NA5.
3. NM1 smoothing; NM2 relay and storage.
4. NH7 feed kinds and times.
5. M4, M5, M6.
6. NA6 after decoding the scripts; NS1, NS2.

**Done when:** tests cover pitch at 1050 and 6500 rpm (.45 and about 1.60), remote smoothing, old-client packets, and expiry after 5 s.

### Merge order

Merge **D, A, B, C**, then do one joint check. NA1–NA3, NM2, M1, H5, U3 and U5 each span more than one track and are not finished until that check passes.

## 7. Not covered or not proven

- **Live comparison.** No side-by-side run with retail was done. Overall colour, water and sound balance need one.
- **Water.** None of the Wave 146 captures I viewed (m09, m13, t14) shows a clear mirror, so R1 is unproven visually.
- **Retail networking.** `net.dll` was not analysed. Smoothing in NM1 is needed for quality, but its exact retail form is unknown.
- **Still to decode:** far-terrain fading (NR2), `Far_Clipping_Plane` levels (R7), announcer triggers (NA6), and the full explosion effect list (NR5).
- **Not checked closely:** cockpit view details, subtitle position, and mission-by-mission script timing.

This list is everything I found, not proof that nothing else exists. A live side-by-side after NR1 lands will probably expose more, because the present brightness hides smaller differences.
