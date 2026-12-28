# Interstate '82 Engine Reverse-Engineering Notes (`i82sim.dll`)

All virtual addresses below refer to the statically unpacked GOG `i82sim.dll` (`image_base = 0x10000000`, entry point RVA `0x214110`, section-aligned dump).

## Key Format Loaders
- **`.sbx` / `.six` binary mesh & BSP loader**: string xrefs at `0x10027a23` (`.six`), `0x10027a3f` (`.sbx`), `0x10027a8c` (`.six`); `H_LOD1` node lookup at `0x101c91ee`.
- **`.mrm` terrain loader (`ZONV` / `ZONE` / `CLHM`)**:
  - `ZONV` xrefs: `0x100e9ae5`, `0x100ea342`
  - `CLHM` tile xrefs: `0x100e4d13`, `0x100e9dd0`
- **Vehicle & Chassis ASCII parser (`.vdf` / `.cdf`)**:
  - Keyword table at `0x1026c898` (54 tokens `0x01..0x36`), initialized at `0x1005515d`:
    - Mount slots: `Front` (`0x1f`), `Top` (`0x20`), `Top_Turret` (`0x21`), `Back1` (`0x22`), `Back2` (`0x23`), `Dropper1` (`0x24`), `Dropper2` (`0x25`), `Bumper` (`0x26`)
    - Physics arrays: `engine_power` (`0x27`), `coef_drag` (`0x28`), `brakes_force` (`0x29`), `tire_friction` (`0x2a`), `tire_skid_friction` (`0x2b`), `rear_differential` (`0x2c`), `springs` (`0x2d`), `cg_offset` (`0x2e`), `burnout` (`0x2f`)
    - Bounds: `BBox_Offsets` (`0x30`), `Front_Offset`..`Right_Offset` (`0x31..0x36`)
    - Audio: `engine_start`, `engine_stop`, `engine_stock`, `engine_performance`, `horn`, `siren`, `Death_Sound`
    - Geometry/skins: `Stock_Paint`, `Paint`, `Wheels`, `Wheels_LOD`

## Multiplayer Mode Object Vtables
- **`CTF_Base_Object`** (`a_ctfba1..4.stf`): registered at `0x10075514`, vtable `0x1022d760` (update `0x10075e90`, handler `0x10075ef0`, trigger `0x10075f30`).
- **`CTF_Flag_Object`** (`a_ctffl1..4.stf`, Capture-the-Trout fish): registered at `0x10077334`, vtable `0x1022d908` (trigger `0x10078000`).
- **`Hot_Potato_Object`** (`a_potato.stf`): registered at `0x10087b14`, vtable `0x1022e3e8` (update `0x10088a50`, collision/handoff `0x10088830`).
- **`Regen_Object`** (`aagyrpt2.stf`, `Trigger_Radius = 3.0`): registered at `0x1009eff4`, vtable `0x1022edd0` (update `0x1009f920`).
- **`Pedestrian_Object`** (`contra`/`dickie`/`sheriff`/`skye`/`sss.stf`): registered at `0x100913b4`.

## Vehicle Internal Component & Damage Subsystem (`i82sim.dll`)
- `.vdf` upgrade tier indices stored on `Vehicle`: `+0x548` (`Suspension`), `+0x54c` (`Brakes`), `+0x550` (`Engine`), `+0x554` (`Transmission`).
- Damage subsystem (`Vehicle + 0x4d0`, `0x1006d6b0`) maps the 4 internal component identifiers to damage slots:
  - `TRANSMIS` → slot `0xb`
  - `ENGINE__` → slot `0xc`
  - `SUSPENSI` → slot `0xd`
  - `BRAKES__` → slot `0xe`
- `Hot_Potato_Object::update` (`0x10088a50`) spins the potato mesh from `1.2566 rad/s` (`2π/5`) up to `12.5664 rad/s` (`4π`) as the bomb timer approaches zero.

## Vehicle Physics & Audio Subsystems (`i82sim.dll`)
- Telemetry debug dump (`0x10069fdc`–`0x1006a140`): prints `Car position`, `Front Vector`, `Velocity`, `Engine Gear` (`0x1006a0a8`), `Engine RPM` (`0x1006a0d1`), `Engine power` (`0x1006a100`), and `Engine torque` (`0x1006a12f`).
- Vehicle audio triggers: `_DRIVING` (`0x100652b3`), `Skid` (`0x10065330`), `RoadNoise` (`0x10065437`), `Impact` (`0x100635ce`).
- Wreck & debris swap: `frm-H_HULK` (`0x10068645`), `paintdmg.tga` (`0x1006b828`), `Chunk` (`0x1006c89f`).


