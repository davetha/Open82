# Interstate '82 Original 1999 UI, Menus & HUD Specification

Decoded directly from `.game-data/i82/Data/Shell/ui565.zfs`, `bmp.zfs`, `tga.zfs`, `i82.zfs` (`cft*.def`, `carlist.def`, `escmenu.def`, `simtext.txt`), and verified against `i82sim.unpacked.dll` (`docs/PHYSICS_RE.md` Section 11) and authentic Win98 gameplay captures.

Decoded visual reference sheets live in `shots/ref/`:
- `shots/ref/comp_main_menu.png` — DynaDyne 8200 Main Menu composite
- `shots/ref/comp_mp_lobby.png` — Multiplayer Lobby composite
- `shots/ref/comp_garage.png` — V-Net Garage / Weapon Outfitter composite
- `shots/ref/hud_spritesheet.png` — Complete in-game HUD sprite atlas

## 1. Visual Theme: The "DynaDyne 8200" Diagnostic Machine (`640x480` Base)
All out-of-game menus are framed inside the hammered-blue steel casing of a **DynaDyne 8200** garage diagnostic console (`smannbg.rim`), with corrugated metal hoses at the top corners, a dark CRT/panel recessed window, black push-buttons with glowing red LED indicators (`smannn11..13.rim`), and four signature colored backlit console keys along the bottom bezel:
- **Red** (`sgbnrd11..13.rim`) — Back / Cancel / Exit
- **Orange** (`sgbnor11.rim`) — Options / Rules / Secondary action
- **Blue** (`sgbnbl11.rim`) — Vehicle / Garage / Customize
- **Green** (`sgbngr11.rim`) — Go / Launch / Join / Accept

## 2. Menu Screens in `Data/Shell/ui565.zfs`
| Screen | Primary `.rim` Background | Key Child / Overlay Assets | Interactive Elements |
|---|---|---|---|
| **Main Menu** | `smannbg.rim` (`640x480`) | `smannwn.rim` (8-button recessed bay), `smanstuf.rim` / `smanstu2..4.rim` (O2/Mixture meters, Engine I4-V8 LEDs, Cyl 1/2..7/8 plugs), `wonlogo.rim` | 8 push-buttons: Campaign, Instant Action, Multiplayer, Garage / V-Net, Options, Controls, Credits, Quit |
| **Instant Action** | `siawbg01.rim` / `siawbggs.rim` | `siaaibg2.rim`, `siaaipwn.rim`, `fiasnap.bmp` / `*snap.bmp` Polaroid car preview | Arena selector, Mode selector, AI count, Vehicle picker, Green GO button |
| **Multiplayer Lobby** | `smplbybg.rim` | `sgbnrd11`, `sgbnor11`, `sgbnbl11`, `sgbngr11`, `smannn11` | Top-left room list (Name, Lock, GO, Open, Players), top-right player roster, bottom-left chat log + input, bottom-right game details, Host / Join / Refresh / Garage / Back |
| **Host Game / Rules** | `smphngbg.rim`, `smpgrsbg.rim`, `smpgscbg.rim` | `smpchssbg.rim`, `smpactbg.rim`, `smplstbg.rim` | Room name, Arena (`m01..m15` + custom), Game Mode (Capture the Trout, Hot Potato, Kill Fest, Scored, Race), Cash/Kill/Time limits, Team/Bot toggles |
| **Join Game** | `smpjngbg.rim` | `smpcontp.rim`, `smpsgsbg.rim` | Direct server address / room join, active server list |
| **V-Net Garage / Weapons** | `svcwbg01.rim` | `svcwcr01.bmp` (car silhouette), `svcwcr04.bmp` (bus silhouette), `sgr*hd1/rf1/bm1/tr1.bmp` & `svcgric4/2.bmp` (grid slots from `cftsml00/cftmed00/cftlrg00/cftbus00.def`), `*snap.bmp` Polaroid in top-right | 4 category tabs on left (Chassis, Weapons, Specials/Shields, Upgrades/Paint), middle weapon/upgrade list, right top-down Tetris hardpoint grid (`FrontSpace`, `RoofSpace`, `IntSpace1..3`, `RearSpace1..2`) |
| **Paint Shop** | `svcpant1.rim`, `svcpant2.rim` | `svcpalb1.rim`, `*snap.bmp` | Stock / Alt1 / Alt2 paints from `.cdf` + custom `.tga` skin overlay |
| **Options / Controls** | `sopwnbg1.rim`, `sopgrwn1.rim`, `sokeysbg.rim` | `sopled00..10.rim` (LED volume/slider meters) | Audio SFX/Music sliders, graphics/fog toggle, key bindings (`bindings.def`) |

## 3. Exact 1999 In-Game Driving HUD Layout (Normalized `640x480`, Verified Against `i82sim.unpacked.dll`)
1. **Top-Left Circular Radar (`zr8dt001.tga` / `zr8dt002.tga`)**:
   - Rect: `(5, 3, 104x104)` -> normalized `(0.0078, 0.0063, 0.1625, 0.2167)`, circular sweep radius `46.3 px` (`0.0964 * H`).
   - Heading-up player-centered radar with colored enemy/ally/trout/potato blips.
2. **Toggleable Wireframe Map Overlay (`[M]`, `mXX.tga` + `mXX.map` + `UserBlip.tga`)**:
   - `256x256` (`0.40*W x 0.5333*H`) green wireframe arena map + rotating `UserBlip.tga` (`8x8`) + objectives.
3. **Top-Right Weapon & Special List (`wpnicon1.bmp`, `wpnicon2.bmp`, `shldicon.bmp`, `wpselect.tga`)**:
   - Stacked rows at `y = 0.025*H + row*(19/480)*H`, icon size `72/640 x 16/480` (2x8 sprite atlas cells in `wpnicon1/2.bmp`, red/cyan/green active tint; yellow/orange/green for specials/shields in `shldicon.bmp`) with numeric ammo count and reload bar beside each row.
4. **Center Aiming Reticle (`reticle.tga` + `lockgraf.tga`)**:
   - Rect: `(300, 220, 40x40)` -> normalized `(0.469, 0.4585, 0.062, 0.083)`, yellow-green crosshair swapping to red lock box on missile lock.
5. **Bottom Console Strip (Left-to-Right)**:
   - **4 Internal Damage Lamps** (`pvpgdngn.bmp`, `pvpgdtrs.bmp`, `pvpgdsps.bmp`, `pvpgdbrk.bmp`): `30x30 px` at `y = 411/480 (0.85625)`, `x = 7, 41, 75, 109 / 640`.
   - **Left Arc Tachometer (`zlogtmtr.tga`)**: `(147, 407, 90x44)` (`0..6000 RPM`), paired with green 7-segment `zlogtfn0..9.tga` digits + `RPM x100` badge.
   - **Right Arc Speedometer (`zlogtmtr.tga`, horizontally mirrored)**: `(403, 407, 90x44)` (`0..120 MPH`), paired with green 7-segment `zlogtfn0..9.tga` digits + `MPH` badge.
   - **4 Threat Indicator Lamps** (`pvpgafir.bmp`, `pvpgacid.bmp`, `pvpgheat.bmp`, `pvpgrdr.bmp`): `30x30 px` at `y = 411/480 (0.85625)`, `x = 501, 535, 569, 603 / 640`.
   - **Full-Width Condition Bar (`life_bar.bmp`)**: bottom bar at `(74, 455, 492x20)` -> normalized `(0.1156, 0.9479, 0.7688, 0.0417)`, tinted green -> yellow -> red.
6. **Mode & Target Indicators**:
   - Carried Trout icon (`trout.tga`, rainbow/red or blue trout) + Hot Potato countdown timer.
   - Target overhead health bar (`72x8 px` above locked vehicle) and screen-edge target arrows (`t_arrow.tga`).
