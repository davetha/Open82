# Interstate '82 1:1 Pre-Game Menus & Tetris Chassis Grid Garage Spec

Reverse-engineered directly from `i82.zfs` (`i82.ldl` 87 KB, `strings.ldl`, `selgame.ldl`, `editgame.ldl`, `selplyr.ldl`, `editplyr.ldl`, `lobby.ldl`, `launch.ldl`, `joingame.ldl`, `result.ldl`, `cftsml00/cftmed00/cftlrg00/cftbus00.def`, all 42 `.wdf` files, all 239 `.vdf` files, `igames.cfg`) and `Data/Shell/ui565.zfs` (all 374 `.rim` sprites).

## 1. Global 800×600 DynaDyne 8200 Console Frame (`backgroundwindow`, `i82.ldl` L2180)
Every pre-game screen lives inside an `800×600` frame backed by `smannbg.rim` with **4 backlit console keys** along the bottom:
- **Red key**: `(214, 527) 104×67` (`sgbnrd11/12/13.rim`), label at `(217, 512)`
- **Orange key**: `(334, 527) 104×67` (`sgbnor11/12/13.rim`), label at `(336, 512)`
- **Blue key**: `(452, 527) 104×67` (`sgbnbl11/12/13.rim`), label at `(454, 512)`
- **Green key**: `(572, 527) 104×67` (`sgbngr11/12/13.rim`), label at `(573, 512)`

## 2. Screen Navigation Flow
1. **Main Menu (`splashwindow`)**: `(108, 55) 250×437` (`smannwn.rim`), 8 stacked pushbuttons (`y = 51 + i*43`): `New Trip`, `Load Trip`, `Training`, `Instant Action`, `Multiplayer`, `Options`, `Credits`, `Exit`. Right side shows `smanstu2.rim` `(436, 0)`, `smanstu3.rim` `(585, 102)`, `smanstu4.rim` `(570, 134)`.
2. **Instant Action (`igameselectwindow`, `siawbg01.rim`)**:
   - Lists official `igames.cfg` presets (*Golf Party / m02*, *City Dat Neva Creeps / m05*, *Clown Town / m06*, *Fecal Infraction / m09*, *Bad Area / m12*, *Desert Hills Mall / m14*, *Construction Junction / m15*) plus all 34 arenas & custom dropped maps.
   - Columns: `Name | Locale | Type | Condition`.
   - Actions: `New`, `Change Setup` (`igameeditwindow`, `siawbggs.rim`), `Delete`, `Customize Car` -> Vehicle Customization, `Launch` -> 3D arena.
3. **Multiplayer Flow (`selplyr` -> `lobby` -> `editgame` / `launch`)**:
   - **Select/Edit Player (`selplyr.ldl` / `editplyr.ldl`)**: driver callsign, bio, chosen custom vehicle variant, Customize Car button.
   - **Multiplayer Lobby (`lobby.ldl`, `smplbybg.rim`)**: active games table (`Room | Arena | Type | Players`), Game Info box (`smplbyin.rim`), Lobby Chat (`smplbych.rim` + `smplbyic.rim`), Host Game (`editgame.ldl` with Password, Description, Game Type, Locale, Max Players, Potato Bomb timer, Time Limit, Teams, Auto-Respawn, Max `$` / Max Weight / Weapon-class restrictions), Join Game, Customize Car.
4. **Purchase Chassis (`purchasechassiswindow`, `i82.ldl` L2440)**:
   - Left 4 weight-class tabs (`x=0, y=61/131/201/271`): **Compact Cars** (`Small`), **Mid-size Cars** (`Medium`), **Full-size Cars** (`Large`), **Truck/Other** (`Other`).
   - Center list (`svcwlb01.rim`): all 33 stock models + all shipped variants (e.g., `stock`, `Preconfig A`, plus user-saved custom variants).
   - Right column: Polaroid (`*snap.rim` at `558, 32`), Vehicle Info (`svcwbg02.rim` at `558, 215`), Cash/Actions (`svcwbg03.rim` at `558, 421`).
5. **Vehicle Customization — Exact Tetris Chassis Grid (`customcarwindow`, `i82.ldl` L1584)**:
   - Left (`66, 68`, `285×409`): 4 tabs — **Weapons**, **Specials**, **Shielding**, **Internal Comp**.
     - First 3 tabs show draggable list items with each part's actual `.rim` piece sprite (`gmlight1.rim`, `gmlightt.rim`, `gspn02_1.rim`, `garmor.rim`, etc.), name, and `$` price.
     - **Internal Comp** tab shows 4 vertical quantized sliders:
       - **Engine** (`0..3`): Stock ($0), Intake/Header ($495), Cam/HEI Ignition ($1495), Heads/Cylinder Bore ($2995).
       - **Transmission** (`0..3`): Stock ($0), Transmission Cooler ($495), Shift Kit ($1495), Torque Converter ($2995).
       - **Suspension** (`0..2`): Stock ($0), Custom Springs ($495), Rally Shocks ($1495).
       - **Brakes** (`0..2`): Stock ($0), Vented Discs ($295), ABS ($895).
       - **Rule**: Each upgrade tier above Stock consumes **1 internal slot** from `IntSpace1..3` (10 cells total: `4 + 4 + 2`).
   - Center (`366, 68`, `183×409`): Top-down chassis blueprint (`svcwcr01.rim` for cars, `svcwcr04.rim` for trucks/bus) with exact 22px-per-cell grids from `cft*.def`:
     - **Bitmask encoding (32-bit MSB-first row-major)**: cell `(col, row)` is valid/occupied iff `(mask & (1 << (31 - (row * width + col)))) != 0`.
     - **Turret Key geometry**: `RoofSpace` on Medium (`3×4`, `0x3ff00000`), Large (`4×4`, `0x1ff70000`), and Bus (`4×4`, `0x1fff0000`) has a single top-right `#` cell on row 0 that matches the top-right turret key of `gmlightt (2×4, 0x7f000000)`, `gmheavyt (3×4, 0x3ff00000)`, and `gccannot / guplink (4×4, 0x1fff0000)`. Small cars (`3×3`) lack row 0 and cannot fit turreted weapons; Large cars miss bottom-left cell `(0,3)` so `4×4` Turreted Cannon / L.A.R.S. only fit on Bus/Truck chassis.
     - **Mount placement rules**:
       - `Mount_Point = Bumper` (`gbumper 5×1`, `gcarbide 5×2`) -> `FrontSpace` only (`Bumper` mount in `.vdf`).
       - `Mount_Point = Dropper` (`1×4`) -> `RearSpace1` / `RearSpace2` only (`Dropper1` / `Dropper2`).
       - `Yaw_Rate > 0` (turreted weapons) -> `RoofSpace` with `Turreted = 1` (`Top_Turret`).
       - Fixed `Type = 0` weapons -> `FrontSpace` (`Front`), `RoofSpace` (`Top`), or `RearSpace1/2` (`Back1`/`Back2`).
       - `Type = 1` Specials (`2×1` or `1×2`) & `Type = 2` Shields (`4×1`) / Armor (`1×1`) -> `IntSpace1/2/3`, or any matching open grid cells (e.g. `Armor 1×1` fits anywhere; `SuCCLeR` can mount on `Top`).
   - Right column: Polaroid (`*snap.rim`), hovered part `infoboxwindow` (Name, Price, Weight, Ammo, Manufacturer Description) or Vehicle Info (`Chassis`, `Price`, `Weight`, `Armor`), and `cashboxwindow` (Total Cost, Total Weight, Internal Slots, Accept / Undo / Cancel).
   - Bottom 4 keys: **Red** `Cancel`, **Orange** `Repaint` (`repaintwindow` with Stock/Alt/Custom `.tga` + 256×256 live preview), **Blue** `New Chassis` (`purchasechassiswindow`), **Green** `Accept / Drive`.
   - Exported `.vdf` format uses exact `Vehicle_Object` -> `Vehicle_Data { Variant_Name, Chassis, Cost, Weight, Armor, Paint, Engine, Transmission, Suspension, Brakes, Weapons { Front/Bumper/Top/Top_Turret/Dropper1/Back2 { Name, X, Y } }, Specials { ... }, Shields { ... } }`.

## 3. Wine Verification Findings (`i82stubz.exe`)
- Tested `.game-data/i82/i82stubz.exe` directly in Wine Staging 11.23 (WoW64) on Xvfb (`800×600×24`).
- `i82stubz.exe` is an Activision-compressed launcher stub (`EXE/DLL Compression/Decompression`) that loads `anet2.dll`, `net.dll`, and GOG's `winmm.dll`/`libvorbisfile-3.dll` shim, and under headless Xvfb without DirectDraw/Direct3D acceleration (or missing registry/CD entries) exits/idles before rendering a visible surface. All UI geometry, sprites, strings, bitmasks, and physics formulas have therefore been verified directly against the unpacked `i82sim.unpacked.dll` binary, `i82.ldl` + all 16 companion `.ldl` files, `cft*.def`, all 42 `.wdf`s, all 239 `.vdf`s, `Data/Shell/ui565.zfs`, `Manual.PDF`, and 18 real 1999 Windows captures in `shots/real_1999/`.
