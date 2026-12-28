# Interstate '82 Complete Original Feature Specification

Compiled directly from `.game-data/i82/Manual.PDF`, `.game-data/i82/Quick Reference Card.pdf`, `bindings.def`, `cftsml00/cftmed00/cftlrg00/cftbus00.def`, `paint/chart.txt`, `editgame.ldl`, `simtext.txt`, `Data/VO/*.wav`, and `i82sim.unpacked.dll`.

## 1. Driving, Vehicles & Controls (`bindings.def` + Manual pp. 30–42, 53–54)
- **33 Stock Vehicles across 4 Classes** (`carlist.def`): Small (10), Medium (7), Large (9), Other/Trucks/Bus/Cart/Drill (7).
- **Engine Ignition & Stealth Radar** (`I` / `S`): Turning off the engine shuts off engine audio/drive AND hides the vehicle from enemy radar blips ("Hint: Turn your engine off to disappear from radar").
- **Headlights Toggle** (`L`): Toggles twin forward headlights illuminating dark arenas (`m05` Vegas, `m01` hangars, tunnels).
- **Horn** (`H`): Plays `vhorn4xx.wav`.
- **Poetry / Quips** (`P`): Plays Taurus voice/poetry lines (`Data/VO/gnta*.wav`).
- **Look Controls & Views**: Interior (`H_POV` + `H_VPIT` 3D cockpit), Chase (damped `tau_yaw=0.25s`, `tau_pitch=0.30s`), Target View, Cinematic View, FreeCam; Look Left/Right/Back.
- **Map & Scoreboard**: `[M]` toggles 256×256 green wireframe arena map (`mXX.tga` + `UserBlip.tga`); `[F1]` / `[B]` / `[Delete]` shows mode-specific scoreboard.

## 2. Combat, Weapons, Specials & Shields (`Manual.PDF` pp. 32–33, 43–51)
- **Hardpoints & Grouping**: Direct-fire keys `1..6`, cycle weapon (`Tab`/`Enter`), Group/Link weapons (`G`), Specials `7..0/-` or `E`/`Q`.
- **360° Turreted Roof Weapons**: Roof-mounted weapons (`RoofSpace { Turreted = 1 }` on Medium/Large/Bus chassis) automatically track the targeted vehicle; otherwise face forward.
- **Weapon Lock & Audio**: Facing a targeted enemy starts lock convergence (`magping.wav` acquiring beep -> `clockon2.wav` solid lock tone + `lockgraf.tga` green/red lock box).
- **All 8 Weapon Classes (42 `.wdf` definitions)**:
  1. **Slug Throwers**: `.52` LMG (`wlmgun.wav` continuous loop), `9.47mm` HMG, Homekeeper Cannon.
  2. **Self-Propelled**: Fire-Rite Unguided Rocket, AIM-Nein IR Missile (defeated by Sure-Hot Flares / Heat Shield), Dr. Radar Missile (defeated by Threat-Be-Gone Chaff / Radar Shield).
  3. **Liquid Throwers**: FX-21 Fire-Fry Flame Projector (`wflamthr.wav` continuous loop, ignites target).
  4. **Karpoons (Electronic Warfare)**: CHIP (stalls engine/electronics), HaVIK (disrupts steering/damage), MaGMA (ignites vehicle) — countered by **Surge Shield**.
  5. **Droppers (Rear Bumper)**: Oil Dropper (loss of traction), CH18 Lava-Boy Fire Dropper (burning hazard), BM21 Proximity Mine (triggers on cars & stealthy pedestrians, finite arming window), Paint Sprayer (temporarily obscures target's windshield).
  6. **Contact Weapons**: Structo-Bumper (`0.2x` self / `3.0x` target ram multiplier), Carbide Cutters (heavy melee ramming damage).
  7. **Lobbed**: 82mm Mortar (high ballistic arc indirect fire).
  8. **Energy**: L5000 Industrial Cutting Laser (`wcutlase.wav` continuous loop), L.A.R.S. Orbital Up-link (orbital strike beam) — countered by **Reflect-O-Shield**.
- **5 Specials**: Sure-Hot 350 Flares (breaks IR lock), Threat-Be-Gone Chaff (breaks Radar lock), N02 Nitrous Oxide (`5.0x` torque for 3s tapering linearly to `2.5x` over the final 2s, stacking, byte-verified in `i82sim.unpacked.dll` `0x1007cfe7..0x1007d05d` + exhaust flame), Fire-X Extinguisher (puts out fires), SuCCLeR (undercarriage car-launching jump rockets).
- **7 Passive Shields / Armor**: Armor Mount (`+armor`), Radar Missile Shield, Heat Missile Shielding, Fire Shield (asbestos — fire immunity), Reflect-O-Shield (chrome — cuts energy weapon damage), Surge Shield (blocks Karpoon effects), PurePine Air Freshener (gas protection).

## 3. Pedestrian Mode (`Manual.PDF` pp. 33–34)
- **Exit Speed Limit**: Cannot exit a car while moving at high speed (must slow down first).
- **Animated Character Models**: `taurus.sbx`, `skye.sbx`, `dickie.sbx`, `sheriff.sbx`, `contra.sbx`, `sss.sbx` with 28 Softimage skeletal keyframe clips (`clip[20]` Idle, `clip[7]` Walk/Jog, `clip[0]` Run, `clip[3]` Jump, `clip[22]` Shoot).
- **Pedestrian Dodge-Roll** (`Numpad 7/9` or `Q`/`E` on foot): Quick lateral evade roll left/right.
- **Flip Overturned Car & Commandeering**: Approach any overturned vehicle's door and press `X` to trigger the door-wired stabilizing gyro flip; press `X` by any empty car to enter and drive it. Retail's `isFlipped` test (`i82sim.dll` `0x100111c0`) is `up.y <= 0.0` with **no speed term** - a car exactly on its side counts as flipped (port: `VehicleState::overturned`). The bot 4.5 s self-right timer is **port policy**: retail exposes `isFlipped` to scripts, but no shipped mission uses it.
- **`.45` Handgun Headshot ("Waxing a Chump")**: Shots against heavily damaged enemy vehicles have an increasing chance to pierce the windshield and eject/kill the driver while leaving the car intact to commandeer.

## 4. V-Net Garage & Vehicle Customization (`cft*.def`, `paint/chart.txt`, Manual pp. 27–30)
- **4 Chassis Grid Templates**: `cftsml00.def` (Small), `cftmed00.def` (Medium), `cftlrg00.def` (Large), `cftbus00.def` (Bus/Truck).
  - `FrontSpace` (5×2 or 5×3 hood/bumper), `RoofSpace` (3×3 to 4×4, `Turreted = 1` on Med/Lrg/Bus), `IntSpace1..3` (4 + 4 + 2 = 10 internal cells), `RearSpace1..2` (rear bumper/trunk).
- **Internal Space Trade-off**: Each upgrade tier above Stock for **Engine** (Intake/Header $495 -> Cam/HEI $1,495 -> Heads/Cylinder Bore $2,995), **Transmission** (Cooler $495 -> Shift Kit $1,495 -> Torque Converter $2,995), **Suspension** (Custom Springs $495 -> Rally Shocks $1,495), and **Brakes** (Vented Discs $295 -> ABS $895) consumes **1 internal slot** from the 10-slot internal bay, trading off directly against Specials and Shields.
- **Custom Paintjobs**: Stored in `paint/<3-letter-prefix>*.tga` (`paint/chart.txt`). Alpha channel controls gloss/shininess. Automatically uploaded and synced to all opponents in multiplayer.
- **Standard `.vdf` Export/Import**: Custom variants save/load in the exact original `.vdf` ASCII format.

## 5. Multiplayer Rules & Modes (`Manual.PDF` pp. 23–26, `editgame.ldl`)
- **Capture the Trout**: 2 teams (Blue/Red). Touch enemy Trout at enemy Trout Zone to carry it overhead; return to your own Trout Zone to score. **Official rule**: you cannot score while your own team's Trout is stolen — recover it first! If the carrier dies, the trout swims back home.
- **Hot Potato**: FFA time-bomb (`Potato_Timer`, 15–300s). Only way to ditch it is colliding with another player. Timer expiry destroys the carrier.
- **Kill Fest**: Most kills wins (optional time/kill limit).
- **Scored**: Cash/salvage score from kills & captures. The port's cash formula (`(armor + internal) * 0.14` clamped to `$1500..$9500`, `-2500` for friendly kills) is **port-chosen**: no DLL backing was found (`0.14` and `9500.0` appear nowhere in `i82sim.dll` `.text`; Wave 40 M2).
- **Race**: Multi-lap checkpoint racing along arena splines.
- **Host Restrictions & Sync**: Room name, password, max players, arena, game mode, max `$` value / max weight limits, team & public lobby chat, synchronized launch, and automatic custom map/paint upload to peers.

## 6. Real 1999 Visual Screenshot Parity Audit (`shots/real_1999/` from MobyGames, Old-Games.RU, Retro-Replay)
Direct side-by-side comparison against 12 authentic 1999 Windows captures (`02_moby_1.webp`, `05_oldgames.jpg`, `06_retro_explosion.jpg`, `og_01/05/08/15/25/45/55/65.jpg`) revealed these critical visual differences:
1. **Frameless Translucent HUD**: No opaque boxes or borders behind the radar, weapons, tach, speedo, or feed — every element floats cleanly over the 3D viewport.
2. **Rotating Radar Sweep**: Top-left circular radar (`zr8dt001.tga`) has a continuously rotating bright-green sweep beam (`zr8dt002.tga`) + hollow yellow square around the targeted vehicle blip.
3. **Top-Right Side-by-Side Weapon & Special Columns**: Left column = Weapons (glowing cyan circle indicator + translucent red weapon silhouette from `wpnicon1/2.bmp` + translucent green ammo bar + thin yellow reload bar); Right column = Specials (glowing yellow circle indicator + translucent orange special icon from `shldicon.bmp` + green charges bar).
4. **Progressive Segmented Arc Gauges**: `zlogtmtr.tga` clips horizontally proportional to `rpm/6000` (left) and `mph/120` (right mirrored) so only the active orange segments illuminate.
5. **Two-Zone Condition Bar**: Left 30% yellow (internal health), right 70% green (armor), shrinking smoothly leftward over a dark translucent bar.
6. **Dim Translucent Dash Lamps**: Bottom-left 4 internal damage icons and bottom-right 4 threat icons sit dim/translucent (~40% alpha) when inactive, lighting bright red/amber only on damage or active threat.
7. **In-World Targeting Overlay**: Floating `72x8` yellow/green health bar + red 4-corner bracket projected over the targeted enemy car, plus blue screen-edge arrow (`t_arrow.tga`) pointing toward off-screen targets.
8. **3D Combat & Driving VFX**: Visible mounted 3D weapons on every car's `H_WEAPONS` hardpoints (even stock starter kits); flying burning `H_CHUNK` car panels & wheels trailing fire/smoke plumes (`pfx_flam.tga` + `pfx_smk2.tga`) on explosion; twin dark tire skid tracks laid on terrain/roads; ejected golden brass shell casings when firing machine guns; dirt dust clouds behind tires; glowing headlights (`[L]`) + red brake/tail lights in night/underground arenas; and a closer, lower chase camera looking right over the rear deck.

## 7. Retail-Backed vs Port-Chosen Notes (Wave 46A accuracy pass)
Details and byte evidence: `docs/PHYSICS_RE.md` section 12, `docs/PARITY_AUDIT_WAVE40.md`, `docs/PARITY_AUDIT_WAVE43.md`.
- **Flipped predicate (retail)**: the FSM `isFlipped` condition resolves to `i82sim.dll` `0x100111c0`, which tests `up.y <= 0.0` with **no speed term**; a car exactly on its side (`up.y == 0`) counts as flipped. The port's `VehicleState::overturned` matches it; the bot **4.5 s self-right timer is port policy**.
- **`0x1027aef8` is not AI**: the `At marker 0x%02x, recovery action %d` string is an IJG libjpeg `jpeg_message_table` entry (marker-resync diagnostics), not a bot self-righting logger.
- **Water rates are inert in the sim DLL**: `Water_Tidal_Rate` / `Water_Anim_Rate` parse into the environment object but have **no recovered runtime consumer**; the retail water surface is a 4-component sine-wave field driven by per-map wave arrays.
- **Scored cash formula is port-chosen**: `(armor + internal) * 0.14` clamped to `$1500..$9500` and the `-2500` friendly-fire penalty have **no DLL backing** (Wave 40 M2).
- **Car-vs-car overlap separation is `1.0 m/s`**: the retail pair resolver's `[1.0, 1.6, 2.9, 4.7]` m/s table is indexed by an argument that is `0` at every decoded call site, so only the `1.0 m/s` entry is reachable; the port applies it on persistent-overlap ticks.
