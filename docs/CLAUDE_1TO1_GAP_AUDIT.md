# Open82 vs. retail Interstate '82: 1:1 gap audit

Date: 2026-12-29. Open82 baseline: commit `31e6ea7e`, and every line number refers to that commit. Another agent was editing `crates/i82-sim` during the audit, so those files have already shifted in the working tree.

**Method.** Read-only static analysis: disassembly of `.game-data/re/i82sim.unpacked.dll` (image base `0x10000000`, file offset = VA − base), the members of `i82.zfs`, `tga.zfs`, `bmp.zfs`, `wav.zfs` and `ui565.zfs`, the retail manual and `readme.txt`, the genuine 1999 captures in `shots/real_1999/`, and the existing Open82 captures in `shots/`. Nothing was built or run.

**Evidence labels**
- **C**: confirmed on both sides (retail bytes, data or screenshot, and Open82 source).
- **I**: the retail behavior is inferred from strong but indirect evidence. The item says what is missing.

## 1. Executive summary

40 open gaps. The simulation is close to retail after 140 waves. Most of what remains is presentation: whole retail render passes that Open82 does not have, and HUD or shell elements that retail does not have.

| Category | P0 | P1 | P2 | P3 | Total |
|---|---|---|---|---|---|
| Rendering and VFX (R) | 3 | 5 | 2 | 1 | 11 |
| In-game HUD (H) | 1 | 5 | 4 | 1 | 11 |
| Shell and controls (U) | 0 | 4 | 3 | 1 | 8 |
| Multiplayer (M) | 1 | 1 | 4 | 0 | 6 |
| Simulation and AI (S) | 0 | 1 | 1 | 1 | 3 |
| Audio (A) | 0 | 0 | 1 | 0 | 1 |
| **Total** | **5** | **16** | **15** | **4** | **40** |

- **P0**: a signature retail feature is missing and its absence shows in ordinary play.
- **P1**: clearly wrong to anyone comparing with retail.
- **P2**: noticeable in specific screens or situations.
- **P3**: minor, or blocked by missing data.

## 2. Top 25 highest-impact gaps

| # | ID | Pri | Category | Retail evidence | Current Open82 behavior | Proposed fix and files |
|---|---|---|---|---|---|---|
| 1 | R1 | P0 | Rendering | Mirrored scene pass: matrix `0x1016a9c0–0x1016ab07`, water texture `hg44sa1.bmp` at `0x100e5d15`; `og_08.jpg` | One tinted plane textured with the vehicle environment map | Mirrored camera pass, clip plane, correct texture: `render/scene.rs`, `client/lib.rs` |
| 2 | R2 | P0 | Rendering | `paintdmg.tga` stamped into the car's paint at the hit UV: `0x1006b6b0`, `0x101a0130` | Cars never show dents or scuffs | Per-vehicle paint copy, hit UV, stamp: `render/model.rs`, `client/lib.rs` |
| 3 | M1 | P0 | Multiplayer | Names drawn in the world over cars, peds and trout bases: `0x100c08d0`, `0x10096330`, `0x10075f30` | No name labels at all | Projected, distance-scaled labels: `client/lib.rs`, `ui/lib.rs` |
| 4 | R3 | P0 | Rendering | Environment-map pass `0x10123cd0`, SBX flag `0x800`; paint alpha is the shine mask | PBR highlight, paint alpha discarded | Sphere-map pass from `Reflection_Map`: `render/model.rs` |
| 5 | H1 | P0 | HUD | HUD text drawn from `font.tga` + `font.met` | Both files are loaded, then never drawn; HUD uses the engine's default font | Bitmap text renderer: `ui/lib.rs` |
| 6 | R8 | P1 | VFX | Each flying chunk trails a tall fire column; black smoke over the hulk: `06_retro_explosion.jpg`, `og_04.jpg` | Short-lived puffs of 0.9–1.35 s | Longer, denser chunk emitters: `client/lib.rs` |
| 7 | R4 | P1 | Rendering | `litebeam.tga` is a solid disc used as a projected light texture: `0x101136c0`, `0x1011612f` | Visible crossed-quad light cones in the air | Remove cones, shape the spot light: `render/model.rs`, `client/lib.rs` |
| 8 | R7 | P1 | Rendering | `Fog_Min/Max` and `Clipping_Plane` per map (m10: 145/195/200 m) | Default multiplies fog by 2.5; camera far plane is 8000 m | Make authentic fog the default: `render/lib.rs`, `web/index.html` |
| 9 | H2 | P1 | HUD | Ammo is a shrinking green box, no digits: `0x101552c0–0x10156aa7`, manual | "500 / 25 / 10 / 560" printed in the boxes | Delete the digit text: `ui/lib.rs` |
| 10 | H3 | P1 | HUD | Player text comes from `simtext.txt` | Permanent "Entered m10.msa…" and "Leader:" banners, plus toasts | Remove invented strings: `sim/lib.rs`, `sim/modes.rs`, `client/lib.rs` |
| 11 | U1 | P1 | Shell | Retail gameplay is full screen | Web toolbar covers the top of the game view | Hide `#topbar` while playing: `web/index.html`, `web/app.js` |
| 12 | R5 | P1 | VFX | Star flares seen at any angle or range: `og_01.jpg`, `og_65.jpg` | Fixed 0.3–0.5 m quads, edge-on from the side | Camera-facing flares with occlusion: `render/model.rs`, `client/lib.rs` |
| 13 | H4 | P1 | HUD | "Current scores:" ticker, simtext #1–3, #33–40 | String is only parsed in a test | Add the ticker: `ui/lib.rs`, `sim/messages.rs` |
| 14 | H5 | P1 | HUD | Large "SALVAGE $89.19" text: `0x101402c0`, `og_04.jpg` | Cash changes silently | Show simtext #137–139: `sim/modes.rs`, `ui/lib.rs` |
| 15 | H6 | P1 | HUD | Kill and result wording, simtext #11–31, #41–62, #93–134 | "BAD FORM! A destroyed teammate B!", "VICTORY - …" | In progress in the working tree; finish and check: `sim/messages.rs`, `sim/modes.rs` |
| 16 | S1 | P1 | AI | `ais*.cfg` gives each named driver a car, tactic and skill | Only the name is used; seven fixed cars | Use all roster fields: `sim/lib.rs` |
| 17 | U2 | P1 | Shell | Splash screen has 8 buttons (`i82.ldl`) | 10 different buttons plus panels and subtitles | Rebuild from the LDL: `web/index.html` |
| 18 | U3 | P1 | Controls | `bindings.def`: numpad driving, Enter cycles weapons, E targets | WASD set, labelled "1999 default" | Offer the real retail set: `web/app.js`, `client/lib.rs` |
| 19 | U4 | P1 | Garage | Current Vehicle, Description and Cash Box panels: `07_gog_1.jpg` | Instruction text and a "Total cost" list | Match the LDL windows: `web/garage.js` |
| 20 | R6 | P1 | VFX | 7 lens-flare ghosts along the screen axis: `0x1008cb18–0x1008cb63` | None | Screen-space ghost pass: `client/lib.rs` |
| 21 | M2 | P1 | Multiplayer | Max value $4,000–$80,000, time 1–999 min, retail weight classes | Short dropdowns with other values and names | Free numeric fields: `web/index.html`, `server/mp.rs` |
| 22 | H7 | P2 | HUD | Bar between front and rear weapons: `0x10155900–0x10155dc0` | No bar | Add it: `ui/lib.rs` |
| 23 | H8 | P2 | HUD | Tach shows caption, arc and two digits | Extra yellow gear digit, "ENG OFF", "CRANK", "START" | Remove them: `ui/lib.rs` |
| 24 | R9 | P2 | Rendering | Smooth mountain skyline in the 1999 captures | Hard alpha cut-out, blocky skyline | Blend the horizon: `render/sky.rs` |
| 25 | M3 | P2 | Multiplayer | Public, Whisper and Team chat | Public and team only | Add private chat: `server/mp.rs`, `web/app.js` |

## 3. Detailed findings

Paths are shortened: `render/` is `crates/i82-render/src/`, and likewise for `client/`, `ui/`, `sim/`, `server/`, `audio/` and `formats/`.

### 3.1 Rendering, models and VFX

**R1 (P0, C). Water does not mirror the scene and uses the wrong texture.**
- Retail: `i82.cfg` ships `WaterReflections 1`, and all 34 `.msa` files set `Reflections: 1` (parsed at `0x100d26fb–0x100d2729`).
  - The mirror matrix is built at `0x1016a9c0–0x1016ab07`. It flips Y and adds `2 × water level` (`0x1016aac5–0x1016aacb`).
  - Reflected meshes draw with flags `0x40/0x80` at `0x100a983b–0x100a989b`, clipped to the water plane.
  - Water is drawn per wet 32 m tile (`0x100e45a2–0x100e46b7`) with `hg44sa1.bmp` (string `0x10270228`, load `0x100e5d11–0x100e5d20`).
  - `og_08.jpg` shows sky, cliffs, trees and the player's car reflected. `og_45.jpg` shows a barn reflected.
- Open82: `render/scene.rs:731–805` draws one large plane with a blue tint. When the map names no water texture, it falls back to `reflection_map` (lines 743–746), which is the car environment map. `hg44sa1.bmp` is not referenced anywhere.
- Fix: render a mirrored camera to a texture with a clip plane at water level, and use `hg44sa1.bmp` as the surface texture. A half-resolution target keeps WebGL2 cost down.

**R2 (P0, C). Cars never show dents or scuffs.**
- Retail: `0x1006b6b0` casts the hit against the `BDY` node (`0x100eba20`), multiplies the hit UV by the paint texture size, and calls `0x1017ee80` to stamp `paintdmg.tga` in mode 4 at that texel.
  - Collision callers: `0x10063340`, `0x101d15b2`, `0x101d1c64`.
  - Projectile hits do the same in `0x101a0130`, called from `0x1019f029`, `0x1019f671`, `0x1019fe4c` and `0x101a068a`. It checks for class `CAR` first.
  - The texture is a 32 × 32 mid-grey scuff with alpha. The damage builds up on that car's paint.
- Open82: `paintdmg.tga` is only a fallback for the windshield splat (`ui/lib.rs:403–405`) and a prefetch entry (`client/lib.rs:10642`). Wave 106 found the retail stamp, but it was never built.
- Fix: give each vehicle its own copy of the paint image, cast the hit to a UV, apply the stamp and re-upload. Reset it on respawn or repair. The mode 4 blend formula still needs decoding from `0x1017cfd0`; add-signed around mid-grey is a guess.

**R3 (P0, C). Chrome and paint lack the retail environment-map shine.**
- Retail: the material loader turns SBX flag `0x800` into render flag 2 when `EnvironmentMaps` is on (`0x1013d940–0x1013d973`). A dedicated pass at `0x10123cd0` draws it. 103 materials in 78 SBX files use the flag.
  - Each map names its texture: `envtest1.tga`, `envtest2.bmp`, `lvenv.bmp`, `rainenv.bmp` or `a49agenv.bmp`.
  - The manual and `strings.ldl` say the paint's alpha channel sets how shiny each area is. This affects custom paint jobs.
- Open82: `render/model.rs:1286–1412` gives paint a fixed PBR metallic and roughness value and does not use its alpha as a shine mask. The result is moving white streaks on the roof and trunk (`w140_m03_mall_qa.png`), which retail does not have.
- Fix: add a view-dependent sphere-map layer from `Reflection_Map`, multiplied by paint alpha and SBX reflectivity. Set the PBR specular to zero in Classic mode.

**R4 (P1, C). Headlights draw a visible cone that retail does not have.**
- Retail: `litebeam.tga` is a 64 × 64 solid white disc. `0x101136c0` stores the tangents of two half angles, and `0x1011612f` and `0x10116141` divide by them, which is texture projection. The headlight call at `0x10057668–0x10057687` passes 60, 50 and 30. `og_25.jpg` shows a lit pool on the ground and no beam in the air.
- Open82: `render/model.rs:3186–3203` and `3746–3800` build an additive crossed-quad cone 11.5 m long. Its comment describes the texture as a tapered beam, which does not match the file. The real spot light (`client/lib.rs:2397–2413`) uses a 75 m range.
- Fix: remove the cone mesh. Match the spot light to the retail range and angles, with a hard disc edge.

**R5 (P1, C). Light flares are fixed to the car.**
- Retail: headlight, brake and tail flares are flare objects (`0x100573c5–0x100575ed`) drawn in screen space after an occlusion test (`0x1008c895`). `og_01.jpg` shows large star flares. `og_65.jpg` shows headlights as bright stars far down a tunnel.
- Open82: `render/model.rs:3164–3290` attaches flat 0.32–0.54 m quads to the car body with no camera-facing step, and `sync_vehicle_lights_system` (`client/lib.rs:7323`) only switches visibility. They vanish side-on and shrink to nothing at range.
- Fix: turn them to the camera each frame, hold a minimum screen size, and fade with an occlusion ray.

**R6 (P1, C). Lens-flare ghosts are missing.**
- Retail: with `LensFlares` on (`0x1008ca6a`), a loop at `0x1008cb18–0x1008cb63` draws 7 ghosts on the line from the light through the screen centre, using `lffwhite.tga`. They are visible in `og_01.jpg`.
- Open82: no ghost code exists. `lffwhite.tga` is used only as the blue police light (`render/model.rs:3159, 3233`).
- Fix: a screen-space ghost pass that reuses the occlusion result from R5.

**R7 (P1, C). The default view distance is not retail.**
- Retail: each map sets fog and a clipping plane. m10 uses `Fog_Min 145`, `Fog_Max 195` and `Clipping_Plane 200`.
- Open82: `I82RenderConfig::default` uses `fog_scale 2.5` and `authentic_1999_fog: false` (`render/lib.rs:64–68`). The underground ranges are scaled by 1.6 (`render/sky.rs:93`). The camera far plane is 8000 m (`client/lib.rs:2983`). The option is on by default (`web/index.html:2211`). In `w140_m10_circle_qa.png` this shows as flat grey silhouettes in front of the mountains.
- Fix: use retail ranges in the Classic preset and move the extended range to Enhanced. Wave 31 calls the scaling a deliberate choice, so confirm with the owner first.

**R8 (P1, C for the look, I for emitter values). Vehicle explosions are too small and too short.**
- Retail: `06_retro_explosion.jpg` shows about six fire columns, each following a flying part and rising well above the palm trees, with thick black smoke over the hulk. The chunk code starts at `0x1006c89e`; its emitters are created with parameter 1.5 at `0x1006c934` and `0x1006c9b2`.
- Open82: chunk trails live 0.9 s and grow to 2.4 m (`client/lib.rs:8338–8377`). The main burst is ten particles of 1.35 s (`client/lib.rs:4286–4312`).
- Fix: decode the emitter at `0x10185ea0`, then set lifetime, rate and rise speed from it.

**R9 (P2, C for Open82, I for retail blending). The mountain skyline is blocky.**
- Retail: horizon art is 32-bit TGA (for example `ht03sl00.tga`), and the skyline is smooth in `og_04.jpg` and `og_45.jpg`.
- Open82: `render/sky.rs:603–611` uses `AlphaMode::Mask(0.45)` outside the ray-tracing mode, and `w140_m10_circle_qa.png` shows stair-steps.
- Fix: use alpha blending in Classic mode and check the sort order against the sky dome.

**R10 (P2, C for Open82, I for retail). Shell casings ignore the car's direction.**
- Retail: `og_04.jpg` shows a spray of about a dozen casings at different angles around the car.
- Open82: `client/lib.rs:4555–4571` gives every casing the same world-axis velocity, without the car's rotation or speed. At speed they fly off in the wrong direction. The sprite never spins and lives 0.65 s.
- Fix: rotate the velocity by the vehicle, add the vehicle's velocity, and give each casing a random spin.

**R11 (P3, C). `Underground_Reflection_Map` is parsed but not used.** All 34 `.msa` files set it (token `0x1026fd78`). `formats/ascii/msa.rs:66–67` stores it and nothing reads it. Swap it in with R3 when the camera goes underground.

### 3.2 In-game HUD

**H1 (P0, C). HUD text is not drawn in the retail font.**
- Retail: `font.tga` and `font.met` ship in the game folder. `06_retro_explosion.jpg` and `og_04.jpg` show the thin sans-serif font.
- Open82: `ui/lib.rs:42–43, 407–411` loads both files. No other code reads those fields, and every `TextFont` leaves the font unset, so captures show a monospaced font.
- Fix: a bitmap text widget driven by `BitmapFontMetrics`, used for feed, banners, scoreboard, chat and labels.

**H2 (P1, C). Ammo counts are printed as numbers.**
- Retail: the weapon panel code (`0x101552c0–0x10156aa7`) has no text call. The manual says the green box "shrinks as ammo is used up". `og_00`, `og_04`, `og_08` and `og_25` show plain green boxes.
- Open82: `ui/lib.rs:160` (`hud_display_ammo`) and the text spawns near 1406 and 1566 print the count.
- Fix: delete the text nodes and keep the shrinking bars.

**H3 (P1, C). Invented banners and toasts.**
- Retail: none of these strings are in `simtext.txt`, and no 1999 capture shows a standing banner.
- Open82 strings to remove or move out of the HUD:
  - `sim/lib.rs`: "Entered …" (1063), "Mode switched to" (1282), "Switched vehicle to" (1344), "Respawned on foot!" (2311), "Vehicle respawned!" (2335), "Exited vehicle…" (2910), "Switch activated!" (3314), "Slow down before exiting vehicle!" (3323), "Entered <car>" (3359), "[X] Push/Enter" (4998–5001), "OBJECTIVE:" (5268).
  - `sim/modes.rs`: "- Fight!" (592) and the status banners at 1106–1132, 1251, 1332 and 1404.
  - `client/lib.rs:5528`: "Results in Ns [Enter]".
  - `ui/lib.rs:3095–3112`: "LOCKED", "LOCKING %" and the wreck prompt.
- Fix: gate them behind a non-Classic "helper text" option, off by default.

**H4 (P1, C for the text, I for the layout). The score ticker is missing.** The comments in `simtext.txt` #1 describe it: "Current scores: PLAYERNAME 5 kills / PLAYERNAME …". Teams use #37–40 and other modes use #45 and #61. The score text code reads #2 and #33 at `0x10045450`, `0x10045462`, `0x100454e7`, `0x100454f9`, `0x1004630d` and `0x1004631f`. In Open82 the phrase appears only in a test (`formats/ascii/mod.rs:440`). Position and timing still need decoding from those callers.

**H5 (P1, C). Cash rewards are not shown.** Retail prints SALVAGE, BAD FORM and TOTAL (simtext #137–139, read at `0x1014059c–0x101405e9`) with `$%.2f` (`0x101404da`), in large green text. `og_04.jpg` shows "SALVAGE $89.19". Open82 computes the amounts (`sim/modes.rs:276–320`) but never displays them. Emit an event with the label and amount, and draw it for a few seconds.

**H6 (P1, C). Kill-feed and match-result wording differs. Partly fixed in uncommitted work.**
- Retail examples: "You roasted The A Group in a burning wreck" (`06_retro_explosion.jpg`), "was killed by their own stupidity", "It's a tie!!", "has won!".
- Open82 at `31e6ea7e` prints its own sentences (`sim/modes.rs:814, 990–1009`, and "burned up!" at `sim/lib.rs:4335`). The working tree adds `sim/messages.rs`, which maps many simtext entries and keeps the old strings as fallbacks.
- To check when that work lands: unoccupied cars and bunkers (#26, #27, #30, #31), unnamed pedestrians (#21, #23, #125), hot potato pedestrian kills (#42, #44) and burn deaths.

**H7 (P2, C). No divider between front and rear weapons.** Retail draws a thin bar between the two groups (`0x10155900–0x10155dc0`), visible in `og_04.jpg` and `og_08.jpg`. Open82 lists all weapons at equal spacing.

**H8 (P2, C). The tachometer has extra content.** Retail draws a caption, an arc and two digits (`0x10152410–0x10152e63`). Open82 adds a yellow gear digit (`ui/lib.rs:827, 3019`) and swaps the caption for "ENG OFF", "CRANK" or "START" (`ui/lib.rs:2991–3010`).

**H9 (P2, C). Gauge arcs and weapon recharge work differently.**
- Retail arcs are drawn segment by segment with a colour ramp (loop at `0x10152a9c–0x10152c36`) and sit below the digits. Unlit segments are hidden (`og_08.jpg`, `og_45.jpg`). Open82 clips one image by width and offsets it from the digits (`ui/lib.rs:3132–3139`).
- The manual says the weapon icon itself fills from left to right as it recharges. Open82 draws a separate thin bar, and divides by a fixed 0.8 s for every weapon (`ui/lib.rs:3171`).

**H10 (P2, C). The scoreboard has a non-retail header and layout.** Retail column names are simtext #8, #68–79, #87–88 and #95. Open82 adds "INTERSTATE '82 SCOREBOARD - …" and dashed rules in monospaced text (`ui/lib.rs:2348–2352`). Rebuild it on `textbg.tga` with the H1 font.

**H11 (P3, C for retail, I for Open82). HUD elements do not fade on camera changes.** Retail uses `exp(−16·t)` at `0x10152758–0x101527a3`. No matching fade was found in `ui/lib.rs`.

### 3.3 Shell, garage and controls

**U1 (P1, C). The web toolbar covers the game.** `#topbar` (`web/index.html:1496`) stays over the top of the view during play, with arena, mode, car, team and music controls. It is visible in every capture from `w130` to `w140`. Hide it while playing and reveal it with the menu.

**U2 (P1, C). The main menu is not the retail splash screen.**
- Retail `i82.ldl` (`splashwindow`) has eight buttons at x 42, y 51 to 352 in steps of 43: NEW TRIP, LOAD TRIP, TRAINING, INSTANT ACTION, MULTIPLAYER, OPTIONS, CREDITS, EXIT.
- Open82 (`web/index.html:1576–1613`) shows ten buttons with small captions, a vehicle card, a file-drop hint, a title bar and four coloured keys.
- Fix: rebuild the eight-button layout. Move Lost Features, local folder and vehicle entries under Options or a separate mod page.

**U3 (P1, C). Default keys are labelled "1999" but are not retail.**

| Action | Retail (`bindings.def`) | Open82 (`web/app.js:5056–5072`) |
|---|---|---|
| Drive | Numpad 8, 2, 4, 6 | W, S, A, D |
| E Brake | Z | Left Shift |
| Weapon cycle | Enter | Tab |
| Use / cycle special | Right Alt / Right Shift | E / Q |
| Enemy / friendly target | E / F | T / Y |
| Start engine | S | I (legend) |

Keep WASD as a modern preset. Make "Reset 1999 Defaults" (message at `web/app.js:5542`) load the real table.

**U4 (P1, C). The garage information panels differ.** `07_gog_1.jpg` and `i82.ldl` show Current Vehicle (chassis, weight, "175 pts." armor), the car's written description, and a Cash Box with previous balance, cost of changes and new balance. Open82 shows instruction text (`web/garage.js:1880`), raw armor such as 12500, and a cost list (`web/garage.js:1909`). The "175 pts." conversion factor still needs decoding.

**U5 (P2, C). Only 15 actions can be remapped.** `bindings.def` lists 42 keyboard actions. `KEYBINDING_LABELS` (`web/app.js:5073–5089`) has 15. Missing ones include Start Engine, Headlights, Poetry, Hardpoints 1–6, Specials 1–5, Friendly Target, views, looks, Show Scores, chat and Ped Roll.

**U6 (P2, C). Retail graphics toggles are missing.** `strings.ldl` lists Lens Flares, Car Shine, Water Reflections, Shadows, Vegetation, Traffic and several detail levels. Open82's page (`web/index.html:2200–2217`) has its own enhancement switches instead. Add Lens Flares, Car Shine and Water Reflections with R6, R3 and R1.

**U7 (P2, C). Much of the retail shell art is unused.** Of 197 art names in the shell `.ldl` files, 129 never appear in the web source. Names built at run time could lower that count. Clear cases are the slider set `sgslb*`, checkboxes `box0*`, switches `hsw1*/hsw2*`, the AI setup screens `siaai*`, the game setup art `siagsgd1/gn1/gt1/kil`, the component box art `svcpcr01`, and the lobby pieces `smpgsb0*`. Browser-styled controls stand in for them.

**U8 (P3, C, blocked). Trip movies do not play.** `strings.ldl` and the `moviewindow` in `i82.ldl` show the shell expects them, but no `.bik` file exists in `.game-data`. The script command `playMovie` is a no-op in the retail DLL as well (shared exit `0x1000dfcc`), so this is a shell feature only.

### 3.4 Multiplayer

**M1 (P0, C). No names float over players or bases.**
- Retail: the vehicle draw method `0x100c08d0` (vtable slot `0x1022fb10`) projects the driver's name above the car.
  - It scales with distance and clamps between `0x17` and `0x96` (`0x100c0b5d–0x100c0b73`).
  - It runs only when the multiplayer flag (config `+0x198`) is set, and skips wrecks (bit `0x20000000`) and empty names.
  - Colour comes from virtual `+0xa0`. Some labels draw without depth testing (`0x100c0c32`), apparently for teammates. That reading is inferred.
  - Pedestrians have the same method at `0x10096330`. Trout bases show "Blue Base" and so on (simtext #64–67) at `0x10075f30`. Cheaters are labelled "Loser" (#63).
- Open82: the only world-to-screen projection is the target box (`client/lib.rs:8586`). `HudSnapshot.target_name` is filled in (`sim/lib.rs:5049`) but never drawn, and "Blue Base" appears nowhere.
- Fix: project a label per remote vehicle, pedestrian and base. Use the H1 font, team colours and retail size limits. The eligibility test at `0x100b6310` depends on game mode and needs a full decode.

**M2 (P1, C). Host settings use different limits and names.** Retail error strings give max value $4,000–$80,000, time limit 1–999 minutes and potato timer 15–300 seconds. Weight choices are No Limit, Small, Medium, Large and Motorcycles. Open82 offers $6,000, $10,000, $18,000 or unlimited (`web/index.html:1775–1781`), five time limits (1833–1841), and Light to Super Heavy (1784–1791).

**M3 (P2, C). There is no private chat.** Retail has Public, Whisper and Team switches (`strings.ldl`), and an in-game "To:PLAYERNAME>" prompt (simtext #85). No whisper code exists in `server/mp.rs` or `web/app.js`. Team chat works.

**M4 (P2, C). AI players cannot be managed one by one.** Retail has Add AI, Change AI, Delete AI, AI Player Info and five aggression levels from Very Easy to Very Hard. Open82 has a bot count and three skill levels for the whole room (`web/index.html:1736–1749`).

**M5 (P2, C). Two room rules are missing.** Retail hosts can set Synchronize Launch and Auto-Respawn for everyone. Open82's Auto-Respawn is a local preference (`web/index.html:2194`, `web/app.js:4646`), so players in one room can follow different rules.

**M6 (P2, C). Rejection messages are not retail text.** Simtext #7 and #110–117 cover illegal vehicles, invalid assets, version mismatch and lost connections. None of the booted or illegal-vehicle strings appear in the client or server. The server's own limit messages are at `server/mp.rs:918–936`.

### 3.5 Simulation and AI

**S1 (P1, C). AI drivers lose their identity.** Each `ais*.cfg` record holds a tactic, vehicle index, skill, team or paint, and active flag. `formats/ais.rs:11–19` parses all of them. `bot_roster` (`sim/lib.rs:1517–1535`) keeps only the names, and cars come from `BOT_PRESETS`, a fixed list of seven stock cars (`sim/lib.rs:336`). It also loads preset rosters only for m02 and m12, although `ais00`–`ais06` ship for all seven presets. In retail, "Sprocket" and "The A Group" each have a set car and skill. Map `vehicle_idx` to the retail car list before wiring it up; that mapping is not decoded.

**S2 (P2, C for the rule). Solo play allows three specials.** `readme.txt` limits Instant Action and Multiplayer cars to one shield and two specials. The server (`server/mp.rs:908–936`) and the garage (`web/garage.js:1236–1254`) enforce this. The solo sim has no such check, and the default Dover carries three specials in Kill Fest (`w140_m03_mall_qa.png`).

**S3 (P3, C). No force feedback.** Retail ships `IFORCE2.dll`, `AForce.dll`, `ForceFeedback_Gain` in `i82.cfg`, and force-feedback binding files. Open82 supports gamepads but has no rumble call. The browser gamepad API could cover this.

### 3.6 Audio

**A1 (P2, C for the mechanism, I for the audible effect). Distance falloff uses a different model.** Retail gives each 3D sound its own minimum and maximum distance through Miles (`_AIL_set_3D_sample_float_distances`, called at `0x101f56da` and `0x101f5889`). Open82 uses one straight-line fade to silence at 140 m for every one-shot sound (`audio/lib.rs:1387–1390`). The per-sound retail distances were not found, so decode the callers of `0x101f5650` before changing anything.

No other audio gap was found. Every `wav.zfs` member is referenced in Open82.

## 4. Already 1:1 or verified complete

Do not reopen these without new evidence.

- **No Doppler in retail.** The DLL imports no Miles 3D velocity function, so adding Doppler would be a regression.
- **No-op script commands.** `setHeliHeight`, `setMaxAttackers`, `controlAll`, `salvage`, `playMovie` and others share one empty exit in retail (`0x1000dfcc`). `sim/mission.rs:1865–1868` matches.
- **Wreck shockwave ring.** Retail uses `shockwav.tga` for wrecks too (`0x100684c3` → `0x1019a600`).
- **Scorch decal** (`wfx_burn.tga`) is correctly limited to the Lost Features mod.
- **DLL-only actions.** Binoculars, notepad and free eye appear in the DLL action table but not in `bindings.def`. They look like cut or debug features, not gaps.
- **Procedural pine and redwood classes.** These exist in the DLL, but no shipped `.msa` places them. Aspen trees are handled.
- **Surface sounds** follow `sfcaudio.def`, and `.vol` files set per-sound volume.
- **Instant Action presets** come from the real `igames.cfg` (seven games, with descriptions).
- **Present and working:** Escape menu entries, pedestrian roll, cheats, trip save slots, kick player, host change, ready and launch, subtitles, server-side vehicle limits, room restrictions.
- **Closed by earlier waves, not re-derived here:** armor and damage tiers, wreck physics, AI tactics, siren, weather timing, gates and switches, pedestrian replacement, turrets, melee, police lights, traffic lights, Vegas facade lightmaps, wheel detail levels, the 3D cockpit, NO2 flames, skid marks and the life bar.

## 5. Not covered or not proven

- No build, test or live run was done. Open82 behavior comes from source and existing captures.
- `simtext.txt` work was in progress during the audit. Re-check H6 after it is committed.
- Retail values still to decode: chunk emitter settings (R8), paint stamp blend (R2), name label rules (M1), `vehicle_idx` mapping (S1), sound distances (A1), ticker layout (H4) and the armor "pts." factor (U4).
- Network smoothing was only read. Remote cars snap to each update and coast on their last velocity between updates (`sim/lib.rs:2714`, `3858`). Retail's method in `net.dll` was not analysed, so this is not listed as a gap.
- Overall brightness and contrast look stronger than in the 1999 captures. Different monitors and capture tools make that comparison unreliable, so it is not listed.

## 6. Suggested order of work

1. **Quick removals:** H2, H3, H8, R4 (cone mesh), U1. These mostly delete code and give the largest visible gain per hour.
2. **Shared pieces:** H1 (bitmap font), then M1, H4, H5 and H10, which all need it.
3. **Render passes:** R3, R2, R1, then R5 with R6.
4. **Explosions and range:** R8, then R7 once the owner confirms the default.
5. **Shell and rules:** U2, U3, U4, M2, S1, S2.
