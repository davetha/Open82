# Interstate '82 — Wave 10 Continuous 1:1 Parity Audit Report

Audited directly against the retail 1999 binaries and archives (`.game-data/re/i82sim.unpacked.dll` image base `0x10000000`, `.game-data/i82/I82ShellDll.dll`, `.game-data/i82/i82.zfs`, `.game-data/i82/wav.zfs`, `.game-data/i82/Data/Shell/ui565.zfs`, `.game-data/i82/ais*.cfg`) and the current Rust/JS codebase (`crates/i82-{sim,render,ui,audio,client,server,formats}` and `web/`).

Zero Rust or JS source files were modified by this audit. Every finding cites primary retail evidence (exact x86 DLL virtual addresses, archive filenames, byte layouts, and config keys) alongside exact live source file paths and line numbers.

---

## Executive Priority Summary

| Priority | Count | Highest-Impact Wave 10 Parity Gaps |
|---|---|---|
| **P0** (High-impact gameplay / physics / visual parity) | **14** | Interactive `Gate_Object` doors (6 MP STFs) & `Switch_Object` (`aastsw00.stf`) frozen as permanent solid BSP walls (`0x10087770`, `0x100b5480`); Weapon-destructible & exploding structures (`aaeptwr1` 10k HP `Explodes`, `a_vctlr1` 5k HP, `a_mlgwl1..4` windows, `0x100794ee`, `0x100b24ac..0x100b2d4e`); `MaGMA Karpoon` (`gmakarpo.wdf`) implemented as fire instead of a Magnetic Guidance Missile Attractor (`0x1018b2f2`, `a_magma.six`, `magping.wav`); `Cutting_Laser` (`glaser.wdf`/`glasert.wdf`) firing finite `420 m/s` bolts instead of a 5 s rechargeable hitscan/beam (`lfhlaser.tga`); `L.A.R.S. Up-link` (`guplink.wdf`) instant drop lacking charge telegraph, `lars_wav.tga`, and 3-stage `wlarfira`/`b`/`c.wav`; `garmor.wdf` (`Armor_Points = 1500`) dropped whenever `vdf.armor` is present or listed in `Weapons {}`; Bot weapon-loop `break;` bug (`crates/i82-sim/src/lib.rs:1203-1217`) locking bots to weapon slot 0 even on cooldown/empty; Zero `.aim` `version:2` 3D navmesh parsing/A* (`m01..m15.aim` 100-byte triangle records); First-person pedestrian mode & `fpTaurus.sbx` (`0x10091cb8`) completely unimplemented (ped camera locked to 3rd-person); `cvpitdef.sbx` cockpit bugs (global visibility leak onto bot cars, static `steeringwheel`, unaligned `H_camera`, exterior roof clipping, missing `vp_wndsh.tga`/`paintdmg.tga`); Blown tire visuals (`wheel_blown[0..4]`) completely unwired in `i82-client`/`i82-render`; Remote peer `custom_vdf` `Paint` clobbered at 20 Hz by `upsert_remote_peer_state` + incomplete `ModeSync` payload; Post-match round transitions (`match_over`) & `Race` lap-completion never end matches or open `result.ldl`; Hot Potato carrier death/explosion deterministically reassigns potato to `vehicles[0]` and allows passing onto destroyed wrecks |
| **P1** (Notable retail fidelity) | **10** | `m01`/`m12` static `Bunker_Object` emplacements (`t14bnk01.vdf` x10) ignored by `SimWorld`; `Karpoon` (`mhakarpo.sbx`, `tfx_chip.tga`, `tfx_havik.tga`, `Wkarhit.wav`, `wkarhav2.wav`, `chiphiss.wav`) & `Paint_Sprayer` (`wpaispla.wav`, continuous spray) + `ProximityMine` splash/ped sniffer + `Fire_Rate` clamp (`0.15` breaks Karpoon `0.08`/`0.10`) + WASM `mrlfirit.sbx` missing preload; `SpecialFlare`/`SpecialChaff` decoy lure window + bot countermeasure deployment + `alrmshld.wav`/`ckradar0.wav`; Unloaded `ais*.cfg` named bot rosters & 5-attribute personality/vehicle records + turret 360-degree firing & projectile lead; 3-stage vehicle damage smoke progression (light smoke -> black smoke -> hood fire) + `H_DAMAGE` / `paintdmg.tga`; Upside-down roof-scrape `carroll.wav` & inverted burn/auto-eject rules; 4-team Capture the Trout (`m02.msa` `a_ctfba1..4.stf` Blue/Red/Gold/Grey) collapsed to 2 teams + dropped-trout timer HUD & on-foot pickup; Missing `peer_team_changed` handler & team selector UI in `web/app.js`; Missing `Race` checkpoint 3D gates/beacons, `Path` spline loading, and dedicated Lap/Checkpoint HUD; Missing `editgame.ldl` weapon restriction flags (`No_*` x10), `Max_Value`, `Max_Weight` validation & `launch.ldl` pre-match staging |
| **P2** (Polish & completeness) | **2** | `Traffic_Light` (`aastplt1.stf`, 29 instances in `m05.msa`) signal cycling; Real WebSocket `Ping`/`Pong` RTT replacing synthetic `18`/`22` ms scoreboard pings, alive-player `[R]` manual respawn heal exploit in `KillFest`/`Scored`, & `simtext.txt` 1st-vs-3rd person message templates |

> **Already Verified Present (Do Not Re-Implement in Wave 10):**
> - Underground lighting resource (`UndergroundLightingConfig` in `crates/i82-render/src/scene.rs:94`), `Light_Object_Header` point lights (`scene.rs:334`), `AnimatedWater` (`scene.rs:302`), and `AmbientPropAnimNode`/`SbxUvAnim` (`scene.rs:175`).
> - `SimWorld` 1.50 m bridge/ramp step-up clearance (`crates/i82-sim/src/world.rs:530`) and `Surface.Damage` application (`crates/i82-sim/src/vehicle.rs:985`).
> - Bot stuck-reverse (`bot_reverse_timer`), 2-ray whisker avoidance (`HANDLE_AVOID_CLSN`), low-HP Regen-Pad seeking, CTF home-base fire guard, and Hot Potato `carrier_vehicle_id` fleeing (`crates/i82-sim/src/modes.rs:669-858`).
> - Explosion `H_HULK` swap + `spawn_vehicle_chunks` (`crates/i82-client/src/lib.rs:2368-2425`) and `[R]` respawn block while carrying Trout/Hot Potato (`crates/i82-client/src/lib.rs:1400-1406`).
> - `mrlfirit.sbx` rocket model mapping on native (`crates/i82-client/src/lib.rs:2552` — only missing from the WASM preload list at `lib.rs:3932`).

---

## Frontier 1: Interactive Arena Objects & Destructibles

> **Retail Scope Verification:** Across all **494 `.stf` files** in `i82.zfs` and all **15 multiplayer `.msa` levels (`m01..m15`)**, retail Interstate '82 defines **10 STF object classes**: `Structure_Object` (461), `Gate_Object` (13 total / 6 in MP), `Pedestrian_Object` (6), `CTF_Base_Object` (4), `CTF_Flag_Object` (4), `Aspen_Tree_Object` (2), `Hot_Potato_Object` (1), `Regen_Object` (1), `Switch_Object` (1), and `Traffic_Light` (1), plus `Bunker_Object` in `.vdf`. Retail `i82.zfs` contains **no** `Train_Object`, `Mover_Object`, standalone jump-pad/booster STFs, or separate damage-zone STFs (surface damage lives in `.msa` `Surfaces` blocks: `Index 0 Light-Vegetation Damage: 3` and `Index 4 Rock Damage: 12`, already sampled by `world.rs:511` and applied in `vehicle.rs:985`; explosive props in MP are `aaeptwr1.stf`, while SP also ships `a_pbrrl2.stf`, `a_14twr1.stf`, `a_grtra2.stf`, `a_mitnt1.stf`, `a_swpwr2/3.stf`, `altnlspt.stf`).

### [P0-F1-1] Interactive `Gate_Object` Doors (6 MP STFs) & `Switch_Object` (`aastsw00.stf`) Frozen as Permanent Solid Colliders
- **Retail Evidence**:
  - `i82sim.unpacked.dll`:
    - `Gate_Object` class registered at `0x10086a34` (`"Gate_Object"` `0x1026eb4c`, `"Gate_Data"` `0x1026eb40`, scripted `triggerGate` `0x10240fcc`).
    - `Gate_Object::InitAnim` (`0x100876c0..0x10087766`) resolves `"frm-H_ANIM"` (`0x1026eb58`) via `0x1013a8a0`.
    - `Gate_Object::Trigger(bool open)` (`0x10087770..0x100877b1`) writes `byte [this+0x298] = open` and calls `0x1010e180(0, open ? 0 : 8, 1)` (plays `frm-H_ANIM` forward `0` or reverse `8`).
    - `Switch_Object` registered at `0x100b4744` (`"Switch_Object"` `0x1026f6ac`, `"Switch_Data"` `0x1026f6a0`, sound `"bswitchn.wav"` `0x1026cd74` xref `0x10056888`).
    - `Switch_Object::Toggle` (`0x100b5480..0x100b54ce`) flips `byte [this+0x298] ^= 1` and plays `frm-H_ANIM` (`0x100b53fe`) forward/reverse (`0x1010e180`).
  - Shipped MP placements in `i82.zfs`:
    - `m01.msa`: `aa49tndr.stf` x2 (Area 49 tunnel blast doors), `aaedrjp1.stf` x1 (driveable jump/drawbridge gate).
    - `m12.msa`: `aa49tndr.stf` x4, `aaedrjp1.stf` x2.
    - `m03.msa` & `m14.msa`: `a_mldpd1.stf` x12 (driveable mall dock gate), `a_mldpt3.stf` x3 (one named `jumpshop`).
    - `m04.msa`: `a_swrbg1.stf` x2 (one named `RiverGate`) + `aastsw00.stf` x2 (`Switch3`, `Switch4`).
    - `m08.msa`: `aastsw00.stf` x1 (`switch1a`).
    - `m09.msa`: `a_swtng1.stf` x2 (sewer tunnel gates).
- **Current Implementation Gap**:
  - `crates/i82-formats/src/ascii/stf.rs:153,159` parses `ObjectClass::Gate` and `ObjectClass::Switch`, but `crates/i82-sim/src/world.rs` and `crates/i82-render/src/scene.rs` have **zero** runtime handling (`grep ObjectClass::Gate|ObjectClass::Switch crates/i82-{sim,render}` returns 0 hits).
  - Gates with `BSP_Collision` are baked into permanent static `mesh_colliders` (`world.rs:395-433`), blocking tunnels forever, while `scene.rs:163-179` blindly attaches looping `AmbientPropAnimNode` to any node-animated `.sbx`. `bswitchn.wav` and `bdoor49o.wav`/`bdoor49c.wav` never play.
- **Wave 10 Implementation Spec**:
  1. In `crates/i82-sim/src/world.rs`, add `GateInstance { prop_id: u32, name: String, stf_file: String, position: Vec3, collider_index: usize, is_open: bool, open_progress: f32, hold_timer: f32 }` and `SwitchInstance { prop_id: u32, name: String, position: Vec3, radius: f32, active: bool, cooldown: f32, linked_gate_ids: Vec<u32> }`.
  2. Tag `MeshCollider` with `pub enabled: bool` (checked in `sample_ground` and `resolve_horizontal_collision`); disable a gate's collider when `open_progress >= 0.65` (for non-`Driveable` gates; for `Driveable` drawbridges like `aaedrjp1`/`a_mldpd1`, keep floor tris updated or toggle state per anim).
  3. Trigger switches on vehicle/ped proximity (`<= 12 m`) or weapon hit (`SwitchInstance::cooldown = 1.5 s`), emit `SimEvent::GateToggled` / `SimEvent::SwitchToggled` (`bswitchn.wav`, `bdoor49o.wav`/`bdoor49c.wav`), and auto-open proximity gates (`aa49tndr`, `a_swtng1`, `a_mldpt3`) when a vehicle approaches within `18 m` (closing after `5.0 s` clear).
  4. In `crates/i82-render/src/scene.rs:163`, do NOT attach looping `AmbientPropAnimNode` to `ObjectClass::Gate` or `ObjectClass::Switch`; instead attach `GateAnimVisual { prop_id }` / `SwitchAnimVisual { prop_id }` driven by `open_progress` / `active` in `crates/i82-client/src/lib.rs`.

### [P0-F1-2] Weapon-Destructible & Exploding Arena Structures Unimplemented (`aaeptwr1`, `a_vctlr1`, `a_mlgwl1..4`)
- **Retail Evidence**:
  - `i82sim.unpacked.dll`:
    - `Structure_Data` keyword table at `0x1026f3c0..0x1026f420`: `Breakaway` (`0x8`), `AI_Ignore` (`0xa`), `Destructible` (`0x4`), `Hit_Points` (`0x5`), `Explodes` (`0xb`), `Window` (`0xc`), `Breakaway_Sound` (`0xd`), `Death_Sound` (`0xe`).
    - `ApplyDamage` `'STRU'` (`0x53545255`) branch (`0x100794ee..0x10079565`): applies weapon damage to structure HP (`[this+0xf8] ^ 0xecafdeef`), storing impact direction vector into `[this+0x260..0x26c]` on lethal hit.
    - `Structure_Object::OnDestroy` (`0x100b24ac..0x100b2da0`):
      - If `Explodes` (`byte [this+0x251] != 0`) or `[this+0x28c] == 1`: offsets `pos.y += 10.0` (`0x1022f408` for type 1), calls `CreateExplosion` (`0x10083a40`, type `2` if radius `> 4.0 m` (`0x1022f42c`), else type `3`) which calls `ApplySplashDamage` (`0x10079aa0`) causing **chain reactions** to nearby structures and vehicles.
      - Iterates `"frm-H_CHUNK"` (`0x1026c83c`) children (`0x100b2546..0x100b28da`), spawning physics debris chunks (`0x1006ca50`, lifetime `10.0 s` `0x41200000`, XZ velocity `±4.0 m/s` `0x1022f42c`, upward Y `0..15.0 m/s` `0x1022f430`).
      - Plays `"frm-H_ANIM"` (`0x1026eb58`) directional topple (`0x100b28df..0x100b2a24`, flipping sign if `dot(impact_dir, forward) < 0`), OR swaps intact geometry to `"frm-H_DEAD"` (`0x1026f4f4`, `0x100b2cc4..0x100b2d4e`).
  - Shipped MP `Destructible` STFs in `i82.zfs`:
    - `aaeptwr1.stf` (`m07.msa` x2, `m15.msa` x2): `Driveable | Destructible | BSP_Collision | Explodes | Hit_Points = 10000` (power tower!).
    - `a_vctlr1.stf` (`m07.msa` x3, `m15.msa` x3): `Driveable | Destructible | BSP_Collision | Hit_Points = 5000` (construction trailer).
    - `a_mlgwl1..4.stf` (`m03.msa`, `m14.msa` x32 total): `Destructible | BSP_Collision | Window | Breakaway` with `Death_Sound` (`bglasslg.wav`, `bglassmd.wav`, `vcrashlt.wav`).
    - Plus 14 additional SP/mod `Destructible`/`Explodes`/`Explosion` STFs (`a_pbrrl2.stf`, `a_14twr1.stf`, `a_grtra2.stf`, `a_mitnt1.stf`, `a_swpwr2/3.stf`, `aaebdmo2.stf`, `altnlspt.stf`, `a_strge2.stf`, `aauhng02..05.stf`, `a_efncw1.stf`).
- **Current Implementation Gap**:
  - `crates/i82-formats/src/ascii/stf.rs:35-145`: Does **not** parse `Hit_Points` or `Explodes`/`Explosion` into `ObjectDef` (they fall into untyped `extra_properties`).
  - `crates/i82-sim/src/world.rs:348-433` & `crates/i82-sim/src/weapons.rs:695-820`: Zero destructible structure HP tracking, zero projectile/splash hit testing against structures or `breakables` (Mall glass walls `a_mlgwl1..4` can only be rammed, never shot out; `aaeptwr1` and `a_vctlr1` are completely indestructible).
- **Wave 10 Implementation Spec**:
  1. Add `pub hit_points: Option<f32>` and `pub explodes: bool` to `ObjectDef` in `crates/i82-formats/src/ascii/stf.rs` (match `Explodes` and `Explosion`, plus `Hit_Points = <f32>`).
  2. In `crates/i82-sim/src/world.rs`, add `DestructibleStructure { prop_id: u32, center: Vec3, radius: f32, hp: f32, max_hp: f32, explodes: bool, death_sound: Option<String>, collider_index: Option<usize>, destroyed: bool, impact_dir: Vec3 }`.
  3. In `crates/i82-sim/src/weapons.rs::step_projectiles_and_hazards`, test projectiles and splash explosions against `world.breakables` (1-hit shatter) and `world.destructibles` (decrement `hp`). On `hp <= 0`: mark destroyed, disable `mesh_colliders[idx]`, emit `SimEvent::StructureDestroyed { prop_id, position, impact_dir, explodes, sound }`, and if `explodes`, trigger a `16.0 m` / `8000 dmg` blast that recursively damages nearby vehicles and other destructibles (chain reaction!).
  4. In `crates/i82-client/src/lib.rs`, handle `SimEvent::StructureDestroyed` by spawning `frm-H_CHUNK` debris, playing `frm-H_ANIM` directional topple or swapping to `frm-H_DEAD`, spawning an SBX explosion if `explodes`, and playing `death_sound` / `btowfall.wav`.

### [P1-F1-3] Static `Bunker_Object` Emplacements (`t14bnk01.vdf` x10 in `m01`/`m12`) Ignored by `SimWorld`
- **Retail Evidence**:
  - `m01.msa` and `m12.msa` each place **10** `t14bnk01.vdf` (`Bunker_Object`, `Chassis = aaebnkr1.cdf`, `Light_Machine_Gun` + `Rocket_Launcher`: `Base1Bunk1..2`, `Base2Bunk1`, `Base3Bunk1..2`, `WestBunk1..2`, `EastBunk1..2`). `m06.msa` also places 7 `roygen01.vdf` placements.
- **Current Implementation Gap**:
  - `crates/i82-sim/src/world.rs:329` has `if !file_low.ends_with(".stf") { continue; }`, skipping all `.vdf` placements in `.msa` (zero bunker colliders in `SimWorld`, and `scene.rs:235` only spawns them if `cfg.spawn_static_vehicles` is true).
- **Wave 10 Implementation Spec**:
  - In `crates/i82-sim/src/world.rs::from_arena`, when a placement ends in `.vdf` and parses as `VehicleObjectKind::Bunker`, load its `.cdf` chassis `.sbx` and add its `H_COLL`/LOD1 geometry as a destructible structure (or static solid box collider) so cars cannot drive straight through Area 49 bunkers.

### [P2-F1-4] Static `Traffic_Light` (`aastplt1.stf`, 29 Instances in `m05.msa`) Never Cycles Signals
- **Retail Evidence**: `i82sim.unpacked.dll` registers `Traffic_Light` (`0x100b9124`, `"Traffic_Light"` `0x1026f6c0`); `m05.msa` (Las Vegas Strip) places **29** `aastplt1.stf` poles.
- **Current Implementation Gap**: Parsed as `ObjectClass::TrafficLight` in `stf.rs:160`, but rendered static with no red/yellow/green material/emissive cycle in `crates/i82-render/src/scene.rs`.
- **Wave 10 Implementation Spec**: Tag `ObjectClass::TrafficLight` entities in `scene.rs` with a `TrafficLightPhase` component (oriented by placement yaw N/S vs E/W) and cycle red/green/yellow emissive tint in `crates/i82-client/src/lib.rs`.

---

## Frontier 2: All 42 Weapons, 10 Specials, and 6 Shields Exact Parity Check

> **Complete Retail Inventory (`i82.zfs` — 42 `.wdf` files verified):**
> - **25 Weapons (`Type: 0`)**: `gmlight1`/`gmlightt` (LMG / Turreted), `gmheavy1`/`gmheavyt` (HMG / Turreted), `gccannon`/`gccannot` (Homekeeper Cannon / Turreted), `grlfirit`/`grlfirtt` (Fire-Rite Rocket / Turreted), `grlirmis` (AIM-nein IR Missile), `grradmis` (Dr. Radar Missile), `gflthro`/`gflthrot` (FX-21 Flame Thrower / Turreted), `glaser`/`glasert` (L5000 Cutting Laser / Turreted), `gmortar` (82mm Mortar), `guplink` (L.A.R.S. Up-link), `gchipkpo` (CHIP Karpoon), `ghakarpo` (HaVIK Karpoon), `gmakarpo` (MaGMA Karpoon), `gdoil` (Oil Dropper), `gdfire` (Lava-Boy Fire Dropper), `gdmine` (BM21 Mine Dropper), `gdpspray` (Paint Sprayer), `gbumper` (Structo Bumper), `gcarbide` (Karbide Kutters).
> - **10 Specials (`Type: 1`, 5 functions × 2 grid orientations `2x1` / `1x2`)**: `gspno2_1/2` (N2O), `gspflar1/2` (Sure-Hot 350 Flare), `gspchaf1/2` (Threat-be-gone Chaff), `gspfire1/2` (Fire-X), `gspsccl1/2` (SuCCLeR).
> - **6 Shields + 1 Armor Mount (`Type: 2`)**: `gsheatms` (Heat Missile Shield), `gshradrm` (Radar Missile Shield), `gshflame` (Fire Shielding), `gshlctro` (Surge Shield), `gshpress` (Smell-So-Swell / CHIP Shielding), `gshenrgy` (Reflect-o-Shield / Energy Shielding), and `garmor` (Armor Mount, `Armor_Points: 1500`).

### [P0-F2-1] `MaGMA Karpoon` (`gmakarpo.wdf`) Implements Completely Wrong Mechanic (Fire Instead of Missile Attractor)
- **Retail Evidence**:
  - `gmakarpo.wdf`: `"In the case of the MaGMA (Magnetic Guidance Missile Attractor) Karpoon a successful hit on a target's car will cause incidental and subsequentialy launched airborne missiles to loose lock on their intended targets and be guided to the [victim]."` (`Damages: 500`, `Max_Ammo: 5`, `Bullet_Velocity: 60`, `Max_Range: 150`, `Fire_Rate: 0.1`).
  - `i82sim.unpacked.dll`: Attaches `"a_magma.six"` (`0x10279824`, xrefs `0x1018b2f2`, `0x1018b31b`), plays impact `"Wkarhit.wav"` (`0x101b5375`) and beacon ping `"magping.wav"` (`0x101b539a`). Countered by `Electro_Shielding` (`surge_shield`), NOT `Flame_Shielding`.
- **Current Implementation Bug**:
  - `crates/i82-sim/src/weapons.rs:867-870`:
    ```rust
    WeaponClass::KarpoonMagma => {
        if !veh.spec.shields.fire_shield {
            veh.threats.fire_timer = veh.threats.fire_timer.max(7.0);
        }
    }
    ```
    Confused "MaGMA" with lava/fire! Zero missile-attraction logic, zero `a_magma.sbx` visual attachment, zero `magping.wav` audio.
- **Wave 10 Implementation Spec**:
  1. Add `pub magma_beacon_timer: f32` to `VehicleThreats` (`crates/i82-sim/src/vehicle.rs:403`).
  2. On `KarpoonMagma` hit (`weapons.rs:867`), if `!veh.spec.shields.surge_shield`, set `veh.threats.magma_beacon_timer = 15.0` (else emit `alrmshld.wav` deflection cue).
  3. In `step_projectiles_and_hazards` (`weapons.rs:703`), for any airborne `IrMissile` or `RadarMissile`, if ANY alive vehicle (excluding shooter) within `220 m` has `magma_beacon_timer > 0.0`, override `proj.target_vehicle_id = Some(beacon_vid)`.
  4. In `crates/i82-client/src/lib.rs`, attach `a_magma.sbx` to vehicles with `magma_beacon_timer > 0.0` and play `Wkarhit.wav` + periodic `magping.wav`.

### [P0-F2-2] `Cutting_Laser` (`glaser.wdf`, `glasert.wdf`) Fires Finite Slow Bolts Instead of Rechargeable Continuous Beam
- **Retail Evidence**:
  - `glaser.wdf` / `glasert.wdf`: `Max_Ammo: 5 //number of seconds of charge`, `Bullet_Velocity: 1500`, `Max_Range: 500`, `Fire_Rate: .5 //max_ammo x fire_rate = # of seconds to recharge` (= 2.5 s full recharge), `Damages: 4800 //damage per second`.
  - `i82sim.unpacked.dll`: Uses continuous beam texture `"lfhlaser.tga"` (`0x102797ec`, xrefs `0x10187378`, `0x101b296e`) and `"wcutlase.wav"` (`0x10279a64`).
- **Current Implementation Bug**:
  - `crates/i82-sim/src/weapons.rs:186-187, 647-659`: Converts `max_ammo` to `50` finite shots with **zero capacitor recharge** (permanently empty until Regen Pad!), and spawns slow `420 m/s` projectiles with an unauthentic `splash_radius: 1.5`.
- **Wave 10 Implementation Spec**:
  1. Add `pub charge_secs: f32` (or treat `ammo` as centiseconds `0..=500`) on `WeaponSlot` for `WeaponClass::Laser`; when not firing, recharge at `1.0 / fire_rate` (= `2.0 s/s` so `5.0 s` recharges in `2.5 s`, matching `glaser.wdf`).
  2. Replace slow projectile bolt with instant raycast (`max_range = 500.0`, `splash_radius = 0.0`, continuous `4800.0 * dt` DPS) and render a muzzle-to-hit beam quad textured with `lfhlaser.tga` in `crates/i82-client/src/lib.rs`.

### [P0-F2-3] `L.A.R.S. Up-link` (`guplink.wdf`) Missing Charge Telegraph, Ground Wave (`lars_wav.tga`), and 3-Stage Audio
- **Retail Evidence**:
  - `guplink.wdf`: `Max_Ammo: 5`, `Bullet_Velocity: 15000`, `Max_Range: 1600`, `Fire_Rate: .15`, `Damages: 70000`.
  - `i82sim.unpacked.dll`: Plays `"wlarfira.wav"` (`0x101b1989`, uplink lock) -> `"wlarfirb.wav"` (charge) -> `"wlarfirc.wav"` (`0x101b19d1`, orbital discharge), rendering expanding ground warning wave `"lars_wav.tga"` (`0x1019a712`) + vertical beam `"tfx_lars.tga"` (`0x102796c4`).
- **Current Implementation Bug**:
  - `crates/i82-sim/src/weapons.rs:660-678`: Drops a projectile `120 m` up at `-480 m/s` (detonating in `0.25 s` with zero telegraph or dodge window!), never plays `wlarfirb.wav` or `wlarfirc.wav`, and never renders `lars_wav.tga`.
- **Wave 10 Implementation Spec**:
  - Add a `PendingOrbitalStrike { owner_id, target_pos, delay: 1.8, max_delay: 1.8, damage: 70000.0, radius: 22.0 }` queue in `SimSession`: emit `wlarfira.wav` on fire, render pulsing `lars_wav.tga` ground ring during the `1.8 s` charge (`wlarfirb.wav`), then fire the full vertical `tfx_lars.tga` beam with `wlarfirc.wav` and `22 m` splash damage (reduced by `Reflect-o-Shield` / `Energy_Shielding`).

### [P0-F2-4] `garmor.wdf` (`Armor_Points = 1500`) Silently Ignored When `vdf.armor` Is Set or Placed in `Weapons {}`
- **Retail Evidence**:
  - `garmor.wdf`: `Weapon_Name Armor`, `Armor_Points: 1500`, `Weight: 750`, `Price: 195`, `Type: 2`. Appears inside `Shields {}` in 10 retail `.vdf` files and is stackable in the garage grid (`web/garage.js`).
- **Current Implementation Bug**:
  - `crates/i82-sim/src/vehicle.rs:246`: `else if low.contains("arm") && vdf.armor.is_none() { bonus_armor += 1500.0; }` — skips `garmor.wdf` whenever `vdf.armor` is `Some(...)`.
  - `crates/i82-sim/src/weapons.rs:57,344`: Classifies `"armor"` as `WeaponClass::Shield` and discards it in `build_loadout`.
- **Wave 10 Implementation Spec**:
  - Audit `web/garage.js`'s `totals.armor` calculation vs `VehiclePhysicsSpec::from_vdf_cdf_sbx`: either treat `vdf.armor` strictly as base chassis armor and ALWAYS sum `1500.0` per `Armor` entry in `vdf.shields`/`vdf.weapons`, OR emit base chassis armor in `Armor =` from `garage.js` so retail `.vdf` files and custom garage `.vdf` files obey one consistent additive rule.

### [P1-F2-5] Missing Projectile Models (`mhakarpo.sbx`), Karpoon/Paint FX & Audio, `Fire_Rate` Clamp Bug, and WASM `mrlfirit.sbx` Preload
- **Retail Evidence & Current Gaps**:
  1. **`Fire_Rate` clamp breaks Karpoons (`crates/i82-sim/src/weapons.rs:193`)**: `wdf.fire_rate.clamp(0.15, 25.0)` forces `gchipkpo.wdf` (`0.08` = 12.5 s), `ghakarpo.wdf` (`0.08` = 12.5 s), and `gmakarpo.wdf` (`0.10` = 10 s) up to `0.15` (6.67 s — nearly 2× too fast!). Lower clamp floor to `0.05`.
  2. **Missing `mhakarpo.sbx` projectile model (`crates/i82-client/src/lib.rs:2551-2556`)**: `sbx_name` omits `KarpoonChip`/`KarpoonHavik`/`KarpoonMagma` (all 3 render as generic `slug_mesh` pellets instead of `mhakarpo.sbx`).
  3. **WASM rocket model fallback (`crates/i82-client/src/lib.rs:3932`)**: Preloads `"mfrocket.sbx"` (muzzle flash) instead of `"mrlfirit.sbx"` (the rocket projectile loaded at `lib.rs:2552`), so in WASM builds Fire-Rite rockets fail to find `mrlfirit.sbx` and fall back to a synthetic capsule! Add `"mrlfirit.sbx"`, `"mhakarpo.sbx"`, `"a_magma.sbx"`, `"mfcannon.sbx"`, `"mfmachgn.sbx"`, `"lfhlaser.tga"`, `"lars_wav.tga"`, `"tfx_chip.tga"`, `"tfx_havik.tga"`, `"havik_fx.tga"` to the WASM preload list.
  4. **Missing Karpoon & Paint impact audio/FX**: `Wkarhit.wav`, `wkarhav2.wav` (`0x101aefea`), `chiphiss.wav` (`0x101a2efc`), `magping.wav` (`0x101b539a`), `wpaispla.wav` (`0x101b3d74`), `tfx_chip.tga`, `tfx_havik.tga`, `havik_fx.tga` have **0 calls** across `crates/`.
  5. **`Paint_Sprayer` (`gdpspray.wdf`, `Max_Ammo: 14 //seconds`)**: Currently fires a single invisible backward `slug_mesh` bolt (`weapons.rs:620-632`) instead of a continuous rear paint mist cloud (`Fire_Rate` / continuous ammo drain) that splatters trailing cars with `wpaispla.wav`.
  6. **`ProximityMine` (`gdmine.wdf`, `Damages: 7500`)**: `weapons.rs:800-822` damages only the single triggering car (`break;`) with zero `7.5 m` splash to nearby vehicles and ignores pedestrians (retail `gdmine.wdf` has a "personnel sniffer").
  7. **`Flame_Thrower` (`gflthro.wdf` / `gflthrot.wdf`)**: `Max_Range: 10`, `Bullet_Velocity: 12.0` vs `weapons.rs:686-690` (`vel_speed = 22.0`, `life = 0.65` = `14.3 m` range); align to retail `12.0 m/s` / `~0.85 s` (`10 m` cone) with `pfx_flame.tga` spread.

### [P1-F2-6] Countermeasures (`Flare`/`Chaff`), Shield Deflection (`alrmshld.wav`) & Radar Lock Warning (`ckradar0.wav`)
- **Retail Evidence**:
  - `gspflar1/2.wdf` & `gspchaf1/2.wdf`: `Firing_Sound: mortar.wav`, `Max_Ammo: 5`, `Fire_Rate: 2`.
  - `i82sim.unpacked.dll`: `"alrmshld.wav"` (`0x1027a768`) plays when any of the 6 passive shields deflects/blocks an effect or lock; `"ckradar0.wav"` (`0x1027a758`) warns of incoming Radar Missile lock.
- **Current Implementation Gap**:
  - `crates/i82-sim/src/lib.rs:1063-1097`: `SpecialFlare` / `SpecialChaff` only clears `target_vehicle_id` on missiles already airborne at the exact deployment frame — there is no `3.0 s` active decoy lure (steering missiles toward `mflare1.sbx` / chaff cloud) or temporary lock-jam window, and bots (`lib.rs:1222-1239`) **never** deploy Flare, Chaff, or SuCCLeR.
  - `alrmshld.wav`, `ckradar0.wav`, and `mortar.wav` are not played in `crates/i82-client/src/lib.rs` (0 callers for `alrmshld`/`ckradar0`).
- **Wave 10 Implementation Spec**:
  - Track active `CountermeasureDecoy { position, velocity, is_flare, ttl: 3.0 }` in `SimSession` so incoming IR/Radar missiles steer toward matching decoys and lock acquisition is jammed for `2.5 s`.
  - Emit `SimEvent::ShieldDeflected` (`alrmshld.wav`) whenever `fire_shield`, `surge_shield`, `air_freshener`, `reflect_shield`, `heat_shield`, or `radar_shield` negates/reduces an attack, and trigger `ckradar0.wav` when a Radar Missile is tracking the player.
  - Let bots deploy `SpecialFlare`/`SpecialChaff` when an enemy missile targets them, and `SpecialSuccler` when overturned.

---

## Frontier 3: Retail AI Navigation & Personalities (`.aim` + `ais*.cfg`)

### [P0-F3-1] Bot Weapon-Loop `break;` Bug Locks All Bots to Weapon Slot 0 (`crates/i82-sim/src/lib.rs:1203-1217`)
- **Retail Evidence**:
  - `AI::UpdateWeapons` (`0x1002685f..0x100268d2`) iterates through **all** equipped hardpoints (`veh+0x370+0x20+ecx*4`), evaluating each weapon's arc (`tolerance = 0.2`), range, and lock state so bots simultaneously fire machine guns, rockets, locked missiles, mortars, and Karpoons.
- **Current Implementation Bug**:
  - `crates/i82-sim/src/lib.rs:1203-1217`:
    ```rust
    } else if !is_dropper && b_in.fire {
        let locked = nearest_enemy.is_some();
        fire_weapon_slot(...);
        break;
    }
    ```
    Because `break;` executes unconditionally after the first non-dropper slot — **even when `fire_weapon_slot` returns `false` due to cooldown or `ammo == 0`** — bots STILL NEVER fire weapon slots `1..N` (rockets, IR/Radar missiles, mortars, lasers, Karpoons)! Furthermore, `let locked = nearest_enemy.is_some();` bypasses lock-on time and `heat_shield`/`radar_shield`!
- **Wave 10 Implementation Spec**:
  - Remove the unconditional `break;` (or `continue` when `slot.cooldown > 0.0 || slot.ammo == 0`), check `slot.max_range >= dist`, require a per-bot lock timer (`1.4 s`) that respects `tgt.spec.shields.heat_shield` / `radar_shield` for `requires_lock()` slots, and allow bots to fire turreted weapons (`slot.turreted == true`) at targets outside the front cone (`fwd.dot < 0.88`)!

### [P0-F3-2] Zero `.aim` (`version:2`) 3D Navmesh Parsing & Pathfinding (`m01..m15.aim`)
- **Retail Evidence (Exact Binary Spec Verified Across All 17 `.aim` Files in `i82.zfs`)**:
  - 9 MP arenas ship `.aim` 3D navmeshes (`m01.aim` 7,455 verts / 10,760 tris; `m03.aim` 4,837 / 6,769; `m04.aim` 6,665 / 9,691; `m05.aim` 3,334 / 4,473; `m07.aim` 2,195 / 3,550; `m09.aim` 488 / 747; `m12.aim` 5,723 / 8,542; `m14.aim` 4,744 / 6,439; `m15.aim` 2,196 / 3,551).
  - Exact byte layout (zero trailing bytes in all 17 files):
    - `0x00..0x0A`: ASCII magic `b"version:2\0"` (10 bytes)
    - `0x0A..0x0E`: `u32 n_verts`
    - `n_verts × 12 B`: `[f32; 3]` world-space `(x, y, z)` vertices
    - Next `4 B`: `u32 n_tris`
    - `n_tris × 100 B`: Triangle navmesh node records:
      - `+0x00`: `u32 num_edges` (`3`)
      - `+0x04`: `u32 tri_flags` (e.g. `0, 1, 3, 4, 9, 17, 19` — jump/ramp/tunnel/hazard bits)
      - `+0x08`: `[f32; 3]` plane normal
      - `+0x14`: `f32 plane_d` (`-dot(n, v)`)
      - `+0x18`: `[f32; 3]` centroid `(cx, cy, cz)`
      - `+0x24`: `[u32; 3]` vertex indices `[v0, v1, v2]`
      - `+0x30`, `+0x40`, `+0x50`: 3 × 16-byte portal edges `{ v_start: u32, v_end: u32, neighbor_tri: i32 (-1 = wall), edge_flags: u32 }`
      - `+0x60`: `f32 traversal_cost` (`1.0` interior .. `> 3.0` boundary/narrow clearance)
  - `i82sim.unpacked.dll` uses this graph for `MESH_ATTACK`, `HANDLE_PATH_TO_TARGET`, `HANDLE_FOLLOW_PATH_TO_TARGET`, `TACTIC_MIN_MAX_MESH`, `DO_EVADE_SEARCH` (`0x10018e40..0x100193ed`).
- **Current Implementation Gap**:
  - `crates/i82-formats` has NO `.aim` parser; `crates/i82-client/src/lib.rs:3874` explicitly skips `.aim` files.
  - `crates/i82-sim/src/modes.rs:669-858` (`compute_bot_input`) drives straight-line 2D XZ vectors toward `goal` with 2-ray whiskers — completely failing multi-level navigation in Area 49 tunnels (`m01`/`m12`), Sewers (`m04`/`m09`), and Desert Hills Mall (`m03`/`m14`), and fleeing straight into arena walls in Hot Potato (`modes.rs:777`).
- **Wave 10 Implementation Spec**:
  1. Add `crates/i82-formats/src/aim.rs` (`AimNavMesh::parse`) decoding the exact 100-byte triangle graph above + spatial XZ grid bucket index for `O(1)` nearest-triangle lookup (including Y-layer disambiguation for underground tunnels!).
  2. Attach `pub nav_mesh: Option<AimNavMesh>` to `SimWorld`, and add per-bot cached waypoint path (`Vec<Vec3>`, recomputed every `0.75 s` via A* weighted by `edge_dist * tri.traversal_cost`, with funnel/lookahead smoothing 2 nodes ahead).
  3. Keep the existing 2-ray whisker + `bot_reverse_timer` as local reactive avoidance on top of the `.aim` path (and fallback for open-terrain arenas `m02`/`m06`/`m08`/`m10`/`m11`/`m13` that ship no `.aim`).

### [P1-F3-3] Unloaded `ais*.cfg` Named Bot Rosters, Personalities, Aim Spread & Tactical FSMs
- **Retail Evidence (Exact Binary Spec Verified on `.game-data/i82/ais*.cfg`)**:
  - `ais.cfg` (575 B, 16 bots), `ais00.cfg` (234 B, includes `Golfer1..3` with vehicle idx `7`), `ais04.cfg` (248 B, includes `Ping Envy`), `ais01..03,05..06.cfg`.
  - Exact record framing (verified to byte 575/575):
    - `u8 record_len` (bytes following `record_len` in this record)
    - Header: bot `index` (`u8` for record 0 = `0x00`, `u16 LE` for subsequent records — or parse as leading non-ASCII index bytes followed by NUL-terminated ASCII name + `\0\0`, then the **trailing 20 bytes** are `<5I>`!)
    - Trailing 5 × `u32` attributes: `(personality_tactic: 0..3, vehicle_idx: 7..18, aggression_paint: 0..6, skill_tier: 0..3, active_flag: 0..1)`.
    - Canonical roster: `Stubbs`, `Radiator Mother`, `Griffin Farquar`, `The A Group`, `The Chef`, `Dr. Wrinkles`, `Mr. Citrus`, `Blue Llama`, `Lillian Chill`, `Them!`, `Magram Private Dick`, `Night Writer`, `Romeo Dare`, `Ice Trey`, `BDJ & the Boar`, `Sprocket`.
  - `i82sim.unpacked.dll` registers 8 combat tactics (`0x10018f34..0x100191a4`): `TACTIC_RAM`, `TACTIC_RAM_ONLY`, `TACTIC_BRAVE`, `TACTIC_GUNNER`, `TACTIC_MIN_MAX`, `TACTIC_MIN_MAX_MESH`, `TACTIC_FLEE`, `TACTIC_CIRCLE`, plus `whoAttacked`/`whoRammed` (`0x10026950`).
- **Current Implementation Gap**:
  - `ais*.cfg` is completely unparsed (`0` hits in `crates/`); bots spawn with uniform hardcoded driving (`throttle = 0.82`), fixed aim cone (`0.88`), zero projectile lead prediction, zero per-bot aim spread, and zero tactical personality differentiation.
- **Wave 10 Implementation Spec**:
  - Add `crates/i82-formats/src/ais.rs` parsing `ais*.cfg`, assign canonical bot names/vehicles/skill/tactic profiles in `SimSession`, map `personality_tactic (0..3)` to `TACTIC_GUNNER` (standoff `35..65 m`), `TACTIC_CIRCLE` (orbit strafe), `TACTIC_RAM` (boosted ramming), and `TACTIC_BRAVE`/`MIN_MAX`, and scale aim lead accuracy + `fire_deviation` by `skill_tier`.

---

## Frontier 4: First-Person Ped (`fptaurus.sbx`), Cockpit (`vpit`), Camera Modes & Vehicle Visual Damage

### [P0-F4-1] First-Person Pedestrian Mode & `fpTaurus.sbx` Completely Unimplemented
- **Retail Evidence**:
  - `i82.zfs` ships `fptaurus.sbx` (32,014 bytes; nodes `ROOT / H_TOTAL / H_LOD1 / gun_v_pit` — Taurus's first-person right arm & `.45` handgun).
  - `i82sim.unpacked.dll` loads `"fpTaurus.sbx"` (`0x1026f07c`, xrefs `0x10091cb8`, `0x10091ce9`, `0x10091d64`) into `Pedestrian+0x3c8` for first-person on-foot view (`F1`/`C` toggle).
- **Current Implementation Gap**:
  - `crates/i82-client/src/lib.rs:1242-1255, 1299-1310`: Whenever `sim.player_vehicle_index().is_none()` (on foot), the camera is **hardcoded to 3rd-person over-the-shoulder** (`ppos - fwd * 4.4 + right * 0.65 + Vec3::Y * 2.2`) regardless of `sim_res.cam_mode`!
  - `fptaurus.sbx` has **0 references** across the entire repository.
- **Wave 10 Implementation Spec**:
  1. When on foot and `cam_mode` is `CameraMode::Interior` or `CameraMode::Hood` (or add `CameraMode::FirstPerson` / default Interior on foot), place camera at eye height `ppos + Vec3::Y * 1.65` looking along `(pyaw, ped_pitch)` and hide the 3rd-person `taurus.sbx` body mesh.
  2. Spawn `fptaurus.sbx` (`ModelLod::Lod1`) parented to the camera with walk-bob + `.45` recoil kick animation (and add `"fptaurus.sbx"` to the WASM preload list in `crates/i82-client/src/lib.rs:3930`).

### [P0-F4-2] `cvpitdef.sbx` (`vpit`) Interior Cockpit Visibility Leak, Static Steering Wheel, Misaligned Camera & Exterior Clipping
- **Retail Evidence**:
  - 34/39 `.cdf` chassis files reference `CVPITdef.six` (`cvpitdef.sbx` in `i82.zfs`) as `Geometry_Files[1]`.
  - Verified `cvpitdef.sbx` node hierarchy: `ROOT`, `H_GEO`, `H_TOP`, `H_MOUNTS`, `H_GAUGES`, `H_camera`, `steeringwheel`, plus windshield texture `vp_wndsh.tga` (`0x1026f71c`, xrefs `0x100be054`, `0x1013dd2c`, `0x1013de68`).
- **Current Implementation Bugs**:
  1. **Bot vpit visibility leak (`crates/i82-client/src/lib.rs:3116-3123`)**: `for mut vis in &mut vpit_q { *vis = if show_vpit { Visibility::Inherited } else { Visibility::Hidden }; }` unhides `vpit` on **EVERY vehicle in the arena** (including bots and remote peers!) instead of matching `vehicle_id == player_vid`.
  2. **Static `steeringwheel` (`crates/i82-render/src/model.rs:1128-1155`)**: `cvpitdef.sbx` is spawned flat with no `VehicleSteeringWheel` marker on the `steeringwheel` node, so the wheel never rotates with `v.steer_angle`.
  3. **Hardcoded camera offset & exterior body clipping (`crates/i82-client/src/lib.rs:1211-1224`)**: Interior camera ignores `cvpitdef.sbx`'s `H_camera` node (hardcoding `pov_local + (0.0, 0.14, 0.72)`) and never hides the player vehicle's exterior cabin/roof `H_LOD1` meshes while inside `vpit`, causing roof/A-pillar clipping.
  4. **Missing windshield damage/paint overlay**: `vp_wndsh.tga` and `paintdmg.tga` (`0x1026d068`, xref `0x1006b828`) are unused in cockpit view.
- **Wave 10 Implementation Spec**:
  1. Store `vehicle_id: u32` on `VehicleCockpitVpit` and only set `Visibility::Inherited` for `player_vid`; tag exterior cabin body meshes (`VehicleExteriorBody { vehicle_id }`) so `Interior` mode hides the exterior shell (keeping hood/front weapons visible).
  2. Tag `steeringwheel` during `vpit` spawn with `VehicleSteeringWheel { vehicle_id, base_rotation }` and rotate around its local axis by `-v.steer_angle * 4.5` (up to ~`±200 deg`).
  3. Read `H_camera` transform from `cvpitdef.sbx` (composed with `H_VPITHANDLE`) to position the `CameraMode::Interior` eye accurately.

### [P0-F4-3] Blown Tire Visuals (`wheel_blown[0..4]`) Completely Unwired in Renderer
- **Retail Evidence**:
  - `crates/i82-sim/src/vehicle.rs:435, 559, 1233` simulates per-wheel `wheel_blown: [bool; 4]` (with 20× rolling drag). In retail `i82sim.unpacked.dll`, blown tires visibly wobble/drop to rim height and throw metal scraping sparks.
- **Current Implementation Gap**:
  - `crates/i82-client/src/lib.rs` and `crates/i82-render/src/model.rs` have **0 references** to `wheel_blown`! Every `VehicleWheel` spins smoothly at full height even when blown.
- **Wave 10 Implementation Spec**:
  - In `crates/i82-client/src/lib.rs`'s wheel update loop, check `v.wheel_blown[w.wheel_index]`: either hide the blown tire mesh (or compress Y scale by `0.72` + add `±0.18 rad` roll wobble sinusoidal with `v.wheel_spin`) and emit metallic orange spark particles from the blown hub while `v.grounded && v.speed_mps > 3.0`.

### [P1-F4-4] Progressive Vehicle Damage Smoke -> Black Smoke -> Engine Fire & `H_DAMAGE` / `paintdmg.tga`
- **Retail Evidence**:
  - `i82sim.unpacked.dll` uses `"paintdmg.tga"` (`0x1026d068`, xrefs `0x1006b828`, `0x101873a0`, `0x101a01fa`), `H_DAMAGE` chassis geometry nodes, and progressive hood damage states (white/grey smoke -> thick black smoke -> active engine hood flames -> explosion with `frm-H_HULK` `5.0 m/s` vertical pop `0x10068704` + `frm-H_CHUNK` debris).
- **Current Implementation Gap**:
  - `crates/i82-client/src/lib.rs:3266-3297` only has a single smoke tier (`condition_fraction() < 0.58`) using one fixed `vfx_a.smoke_mat` until `fire_timer > 0.0` or `destroyed`.
  - `crates/i82-render/src/model.rs:65` skips `H_DAMAGE` unconditionally and never swaps/enables damaged panels or composites `paintdmg.tga`.
- **Wave 10 Implementation Spec**:
  - Add `light_smoke_mat` (pale grey `srgba(0.82, 0.82, 0.84, 0.55)`) and `black_smoke_mat` (charcoal `srgba(0.14, 0.14, 0.16, 0.88)`) using `pfx_smk2.tga`:
    - `condition_fraction() < 0.65` (or `armor <= 0`): light white/grey hood smoke (`tick_phase % 6 == 0`).
    - `condition_fraction() < 0.40`: dense dark-black hood smoke (`tick_phase % 4 == 0`, larger scale).
    - `condition_fraction() < 0.18` (or `engine_tier == 0` / `fire_timer > 0`): active hood fire (`pfx_oilfire.tga`) + thick black smoke (`tick_phase % 2 == 0`).
  - Toggle `H_DAMAGE` sub-nodes on vehicles when `armor <= 0` and apply darkened/scratched `paintdmg.tga` blend or material darkening.

### [P1-F4-5] Upside-Down Vehicle Behavior Missing Roof-Scrape Audio (`carroll.wav`) & Inverted Burn/Auto-Flip Rules
- **Retail Evidence**:
  - `wav.zfs` ships `carroll.wav` for rollover/roof scraping. `i82sim.unpacked.dll` (`0x10063200..0x100632b0`, `0x10064bc0`) applies roof scraping friction + sparks when `dot(up, ground_normal) < 0` and inverted impact damage when `prev_speed > 10.0`.
- **Current Implementation Gap**:
  - `crates/i82-sim/src/vehicle.rs:727` sets `v.overturned = up_world.y < 0.25 && v.speed_mps < 4.0`, and `crates/i82-sim/src/lib.rs:927` only allows flipping upright by exiting on foot (`[E]` -> walk up -> `[E]`) or firing `SuCCLeR`. `carroll.wav` is never played, no roof-scrape sparks emit when sliding upside-down, and AI bots that flip upside-down (`!is_player && v.overturned`) sit turtle-shelled forever until killed!
- **Wave 10 Implementation Spec**:
  - Play `carroll.wav` + roof sparks when `v.up().y < 0.0 && v.speed_mps > 2.5`; add a `bot_overturned_timer` so bots either fire `SpecialSuccler` or self-right/respawn after `5.0 s` overturned; show a clear HUD prompt (`"OVERTURNED — [E] Exit & Flip or use SuCCLeR"`) when `v.overturned` for the player.

---

## Frontier 5: Shell Menus, Multiplayer & Game Mode Edge Cases

### [P0-F5-1] Remote Peer `custom_vdf` Paint Clobbered at 20 Hz & Incomplete `ModeSync` State
- **Retail / Protocol Evidence & Current Implementation Bugs**:
  1. **20 Hz Paint Clobber (`web/app.js:793-813` + `crates/i82-sim/src/lib.rs:622-624`)**:
     - When a remote peer uses a custom garage `.vdf` (`Paint = custom.bmp`), `web/app.js:809-812` calls `apply_remote_custom_vdf(peer_id, peer.custom_vdf)` ONCE (cached by `shell.mpPeerVdfs`).
     - On EVERY subsequent 20 Hz `peer_state` tick, `web/app.js:793-798` calls `upsert_remote_peer(..., peer.paint || "", ...)`, which runs `crates/i82-sim/src/lib.rs:623`: `v.spec.paint_override = paint_override;`. Whenever `peer.paint` is empty/stale in `ClientPacket::State`, this **immediately wipes out the custom VDF's `Paint`** and triggers a mesh respawn flicker at `crates/i82-client/src/lib.rs:2370`!
  2. **`set_remote_custom_vdf` omits `has_front_bumper` (`crates/i82-sim/src/lib.rs:527-542`)**: Present in `set_player_custom_vdf` (`lib.rs:421-425`) but missing from `set_remote_custom_vdf`.
  3. **Incomplete `ModeSync` (`crates/i82-sim/src/lib.rs:545-580`)**: `apply_authoritative_mode_sync` only syncs `team_scores`, `trouts` (without `dropped_timer`), `potato`, and `(vid, score, kills, deaths, catches, saves)` — it **omits `match_over`, `scores[].laps`, `next_checkpoint`, `last_lap_secs`, `cash`, `wins`, `losses`, `carries`, and `ping_ms`**! Non-host clients in Race, Scored, and Hot Potato see frozen 0s for mode-specific columns and never see `match_over`.
- **Wave 10 Implementation Spec**:
  1. In `crates/i82-sim/src/lib.rs:623`, only overwrite `v.spec.paint_override` when `paint_override.is_some()` (never clobber an existing custom VDF paint with `None`), AND in `web/app.js:748` include `paint: shell.tetris?.state?.paint || ""` in `ClientPacket::State`.
  2. Copy `spec.has_front_bumper` calculation into `set_remote_custom_vdf`.
  3. Extend `ClientPacket::ModeSync` / `ServerPacket::ModeSync` (`crates/i82-server/src/mp.rs:124,218`) and `apply_authoritative_mode_sync` to sync `match_over`, `trout.dropped_timer`, and full `ScoreRow` fields (`laps`, `next_checkpoint`, `last_lap_secs`, `cash`, `wins`, `losses`, `carries`).

### [P0-F5-2] Post-Match Round Transitions (`match_over`), Win Conditions & `result.ldl` Screen Completely Missing
- **Retail Evidence**:
  - `i82.zfs` ships `result.ldl` (`gameresultwindow`: winner banner, per-player stats table, Rematch / Next Match / Return to Lobby actions) and `simtext.txt` `#12-17` (`"Your team has won!"`, `"Blue/Red/Gold/Grey team has won!"`).
  - `i82sim.unpacked.dll` (`0x1026e2ec..0x1026e2f8`): supports `Time_Limit`, `Condition` (kill/score/capture/lap target), and automatic round transition.
- **Current Implementation Gap**:
  - `crates/i82-sim/src/modes.rs:407`: Only `time_limit_sec` ever sets `self.match_over = true` — **winning `total_laps` in `Race` (`modes.rs:629-650`) NEVER sets `match_over = true`** (racers keep driving Lap 4/3, 5/3 forever!), and there is no capture/kill/score limit.
  - `crates/i82-ui/src/lib.rs` and `web/app.js` have **0 occurrences of `match_over`, `rematch`, or `result` screen** — when a timed match ends, vehicles keep fighting indefinitely with only `"MATCH OVER |"` prepended to the top banner!
- **Wave 10 Implementation Spec**:
  1. In `crates/i82-sim/src/modes.rs`, add `score_limit: i32` (default: 5 captures in CTT, 15 kills in KillFest, $25,000 in Scored, 5 rounds in Hot Potato, `total_laps` in Race) and trigger `match_over = true` + `SimEvent::MatchEnded { winner_name, winner_team }` when reached.
  2. Freeze combat scoring once `match_over == true`, expose `match_over` + winner summary in `HudSnapshot` / WASM event bridge, and render a retail-styled `result.ldl` modal in `web/index.html` / `web/app.js` (and native `crates/i82-ui/src/lib.rs`) with a 15 s auto-rematch countdown + Host **Rematch / Change Arena / Leave Lobby** buttons (backed by `ClientPacket::RestartMatch` in `crates/i82-server/src/mp.rs`).

### [P0-F5-3] Hot Potato Respawn Always Assigns Potato to `vehicles[0]` & Allows Passing to Destroyed Wrecks
- **Retail Evidence**:
  - `i82sim.unpacked.dll`: `"a_potato.stf"` (`0x102700a4`, xref `0x100d0736`), `"Potato_Timer"` (`0x1026e2dc`), `strings.ldl`: `"Potato can't be played with teams."` and `"Potato time limit must be between 15 and 300 seconds."`.
- **Current Implementation Bugs**:
  1. **Unfair `vehicles[0]` bias (`crates/i82-sim/src/modes.rs:584-592, 610`)**: After detonation OR carrier death, `potato.carrier_vehicle_id = vehicles.iter().find(|v| !v.destroyed).map(|v| v.id);` — because `vehicles[0]` is the local human player, **the human player is handed the potato on almost every single round**!
  2. **Passing onto dead wrecks (`crates/i82-sim/src/modes.rs:342-375`)**: `handle_vehicle_collision` never checks that the target vehicle is `!destroyed && occupied` — bumping a burning wreck transfers the potato to the dead car, which immediately hands it to `vehicles[0]` on the next tick!
  3. **Timer clamp mismatch (`crates/i82-server/src/mp.rs:367`)**: Clamps `potato_timer_sec` to `10..120` instead of retail `15..300`, and does not enforce `teams == 0`.
- **Wave 10 Implementation Spec**:
  1. In `modes.rs:355`, require target `!v.destroyed && v.occupied` before transferring the potato.
  2. On round start / post-explosion, either spawn a neutral pickup `a_potato.stf` in the arena center (or pick a deterministic-pseudorandom alive vehicle via `(self.match_time.to_bits() ^ round_count) % alive.len()`, never always index 0).
  3. Update `mp.rs:367` clamp to `15..=300` and force FFA (`team = 0` / distinct per-vehicle teams) in Hot Potato.

### [P1-F5-4] 4-Team Capture the Trout (`m02.msa` Blue/Red/Gold/Grey), Dropped-Trout Timer HUD & On-Foot Pickup
- **Retail Evidence**:
  - `m02.msa` ships **4** `CTF_Base_Object` pads (`a_ctfba1..4.stf`); `i82.zfs` ships `a_ctffl1..4.stf` (`0x10270094` `"a_ctffl%d.stf"` at `0x100d098b`); `simtext.txt` `#14-17, 37-40, 47-60, 96-109` defines all 4 team names (`Blue`, `Red`, `Gold`, `Grey`).
- **Current Implementation Gaps**:
  - `crates/i82-sim/src/world.rs:285`: Collapses `ctfba3`/`ctfba4` into team `1` (`if file_low.contains("ctfba2") || placement.team == 2 { 2 } else { 1 }`).
  - `crates/i82-render/src/scene.rs:212`: Only spawns 2 trout models (`a_cptflb.sbx` / `a_cptflr.sbx`).
  - `crates/i82-sim/src/modes.rs:514` & `crates/i82-ui/src/lib.rs:2427-2476`: Only display Blue & Red scores (0 mentions of Gold/Grey).
  - `crates/i82-sim/src/modes.rs:320, 442, 454`: Dropped-trout return timer is inconsistent (`12.0 s` on kill vs `10.0 s` on disconnect), hidden from HUD, and ignores on-foot pedestrians (`ControlMode::OnFoot`) for dropped-trout pickup/save (and exiting a vehicle on foot does not drop a carried Trout).
- **Wave 10 Implementation Spec**:
  - Parse team `1..=4` cleanly from `ctfba1..4` / `placement.team` in `world.rs:285` and spawn team-tinted/distinct models (`a_ctffl1..4.stf`) in `scene.rs:212`; show all active teams with authentic team color badges (`Blue #3b82f6`, `Red #ef4444`, `Gold #eab308`, `Grey #9ca3af`) in `i82-ui` and `modes.rs`; standardize dropped-trout return timer to `15.0 s`, display `"DROPPED (Xs)"` on HUD, drop Trout on `force_exit_to_pedestrian()`, and allow on-foot pickup/save within `5.0 m`.

### [P1-F5-5] Missing `peer_team_changed` Handler & Team Selector UI in `web/app.js` / `web/index.html`
- **Retail Evidence**: `launch.ldl` and `editgame.ldl` provide team selection (`Blue`/`Red`/`Gold`/`Grey`) synchronized across lobby peers (`ServerPacket::PeerTeamChanged` already exists at `crates/i82-server/src/mp.rs:190` and `ClientPacket::SetTeam` at `mp.rs:139`).
- **Current Implementation Gap**:
  - `web/app.js` never handles `msg.type === "peer_team_changed"` (0 hits!) and never sends `{ type: "set_team", team }`; `web/index.html` has no team picker or colored team badges in the MP roster.
- **Wave 10 Implementation Spec**:
  - Add a Team selector (`Blue / Red / Gold / Grey`) in `web/index.html`'s DynaDyne MP lobby/HUD bar, send `{ type: "set_team", team }` + call `shell.wasm.set_local_team(team)` on change, handle `msg.type === "peer_team_changed"` in `web/app.js` to update `shell.mpPeers` and call `upsert_remote_peer`, and render colored team badges in `renderMpRoster()`.

### [P1-F5-6] Race Mode Missing 3D Checkpoint Beacons, `Path`/`Race_Track` Loading & Dedicated Lap/Checkpoint HUD
- **Retail Evidence**: `i82sim.unpacked.dll` parses `Race_Track` (`0x10270158`, xref `0x100dc358`) and `mLaps` (`0x10241404`, xref `0x10007533`).
- **Current Implementation Gap**:
  - `crates/i82-sim/src/modes.rs:155-182`: Synthesizes checkpoints from `spawn_points.step_by(...)` with zero 3D visual gate/beacon/arrow in `crates/i82-client/src/lib.rs`, and `crates/i82-ui/src/lib.rs` has **no** Race Lap / Checkpoint / Split-time HUD widget (only `Tab` scoreboard column at `L1707`).
- **Wave 10 Implementation Spec**:
  - Parse `Race_Track` / `Path` blocks in `crates/i82-formats/src/ascii/msa.rs` (falling back to perimeter-ordered spawn loop when an arena lacks a `Race_Track`), spawn a glowing 3D ring/pillar beacon + radar blip at the active `next_checkpoint` in `i82-client`, add a compact top-right `LAP X/Y · CP A/B · TIME` HUD widget in `i82-ui`, and finish the match (`match_over = true`) when a racer completes `total_laps`.

### [P1-F5-7] Unenforced `editgame.ldl` Weapon Restrictions, `Max_Value`, `Max_Weight` & Missing `launch.ldl` Pre-Match Staging
- **Retail Evidence**:
  - `i82sim.unpacked.dll` (`0x1026e200..0x1026e2f8`) & `editgame.ldl`: Defines 10 restriction toggles (`No_Armor`, `No_Shields`, `No_Specials`, `No_Droppers`, `No_Mortars`, `No_Bumpers`, `No_Energy_Weapons`, `No_Liquid_Throwers`, `No_Slug_Throwers`, `No_Weapons`), `Max_Value` (`$`), and `Max_Weight` (5 chassis weight tiers `maxweight1..5`).
  - `launch.ldl` (`launchcreatewindow`): Synchronized pre-match staging room showing player roster, Ready checkmarks, chosen car/team, and Host Launch button.
- **Current Implementation Gap**:
  - `crates/i82-server/src/mp.rs:41` (`CreateRoomRequest`), `web/index.html`, and `web/garage.js` have **0** support for `restrictions`, `max_value`, `max_weight`, or pre-match `Ready` staging (`0` hits in `web/index.html` & `web/garage.js`).
- **Wave 10 Implementation Spec**:
  - Extend `CreateRoomRequest`, `RoomSummary`, and `ServerPacket::Welcome` with `restrictions: u16` (10-bit mask matching `restrict0..9`), `max_value: u32`, `max_weight: u32`, and `staging: bool`. Validate custom garage loadouts against active room rules in `web/garage.js` (highlighting disallowed parts in red) and reject non-compliant `custom_vdf` on `Join` in `mp.rs`. Add `ClientPacket::SetReady { ready: bool }` / `ServerPacket::PeerReady` and a `launch.ldl` staging panel before host starts the match.

### [P2-F5-8] Synthetic `ping_ms`, Alive `[R]` Heal Exploit & `simtext.txt` 1st-Person Templates
- **Current Implementation Gaps**:
  - `crates/i82-sim/src/modes.rs:208, 270`: Hardcodes `ping_ms` to `0` / `18` / `22`; `mp.rs` lacks `ClientPacket::Ping { ts }` / `ServerPacket::Pong { ts }` RTT measurement.
  - `crates/i82-client/src/lib.rs:1400-1406`: Blocks `[R]` respawn when carrying Trout/Hot Potato, but an alive low-HP player in `KillFest`/`Scored` can still press `[R]` to heal to 100% with zero death penalty. Require `v.destroyed || v.overturned || v.speed_mps < 1.0` with a `+1 death` suicide penalty (or 3 s stationary channel) when alive.
  - `crates/i82-sim/src/modes.rs:475-505`: Always prints 3rd-person `"Driver has taken Blue team's trout!"` instead of using `simtext.txt` `#96-104, 134` (`"You have taken Blue team's trout"`, `"You held the hot potato too long!"`) for the local player.

---

## Recommended Wave 10 Parallel Implementation Tracks

| Track | Scope & Target Files | Findings Covered |
|---|---|---|
| **Track A — Arena Interactables & Destructibles** | `crates/i82-formats/src/ascii/stf.rs`, `crates/i82-sim/src/world.rs`, `crates/i82-sim/src/weapons.rs`, `crates/i82-render/src/scene.rs`, `crates/i82-client/src/lib.rs` | `P0-F1-1`, `P0-F1-2`, `P1-F1-3`, `P2-F1-4` |
| **Track B — Weapons, Specials & Shields Parity** | `crates/i82-sim/src/weapons.rs`, `crates/i82-sim/src/vehicle.rs`, `crates/i82-sim/src/lib.rs`, `crates/i82-audio/src/lib.rs`, `crates/i82-client/src/lib.rs` | `P0-F2-1`, `P0-F2-2`, `P0-F2-3`, `P0-F2-4`, `P1-F2-5`, `P1-F2-6` |
| **Track C — Retail AI (`.aim` + `ais*.cfg` + Combat)** | New `crates/i82-formats/src/aim.rs` & `ais.rs`, `crates/i82-sim/src/world.rs`, `crates/i82-sim/src/modes.rs`, `crates/i82-sim/src/lib.rs` | `P0-F3-1`, `P0-F3-2`, `P1-F3-3` |
| **Track D — First-Person Ped, Cockpit & Visual Damage** | `crates/i82-render/src/model.rs`, `crates/i82-client/src/lib.rs`, `crates/i82-sim/src/vehicle.rs` | `P0-F4-1`, `P0-F4-2`, `P0-F4-3`, `P1-F4-4`, `P1-F4-5` |
| **Track E — Shell Menus, MP Sync & Mode Edge Cases** | `crates/i82-server/src/mp.rs`, `crates/i82-sim/src/modes.rs`, `crates/i82-sim/src/lib.rs`, `crates/i82-ui/src/lib.rs`, `web/{index.html,app.js,garage.js}` | `P0-F5-1`, `P0-F5-2`, `P0-F5-3`, `P1-F5-4`, `P1-F5-5`, `P1-F5-6`, `P1-F5-7`, `P2-F5-8` |
