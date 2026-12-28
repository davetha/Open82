# Interstate '82 — Wave 14 Continuous 1:1 Parity Audit Report

Audited directly against the retail 1999 binaries and archives (`.game-data/re/i82sim.unpacked.dll` image base `0x10000000`, `.game-data/i82/i82.zfs`, `.game-data/i82/wav.zfs`, `.game-data/i82/tga.zfs`, `.game-data/i82/bmp.zfs`, `.game-data/i82/Data/VO/`, `.game-data/i82/variant/`) and our current Rust/web codebase (`crates/i82-{sim,render,ui,audio,client,server,formats}` and `web/`).

Zero Rust, JS, or HTML source files were modified by this audit. Every finding cites primary retail evidence (exact x86 DLL virtual addresses, archive files, `.sbx` node hierarchies, and `.slc` tables) alongside exact live source file paths and line numbers.

---

## Executive Priority Summary

| Priority | Count | Highest-Impact Wave 14 Parity Gaps |
|---|---|---|
| **P0** (High-impact gameplay, physics, visual & multiplayer parity) | **5** | **1.** **33-Chassis Edge-Case Physics Clamps & Off-Center OBBs (`vehicle.rs:103, 198, 256-258, 590, 924-929, 1199-1255`)**: `cxgolfct.cdf` (`'79 Greens-Queen` Golf Cart) wheel radius (`0.20 m`) forcibly clamped to `0.28 m` (+40% lift / -29% torque) and OBB inflated to sedan size; `cxmindrl.cdf` (`'80 Drill King MoleMaster`) `tire_friction` (`5.0..9.4`) & `tire_skid_friction` (`3.9..5.2`) slashed 50–73% by `[0.5, 2.5]`/`[0.3, 2.0]` clamps; asymmetric heavy trucks (`cxmilkn.sbx` `z=-7.31..+1.66`, `cmcargon.sbx` `z=-5.48..+0.74`) collide around origin instead of `bbox_center`; missing coasting engine-braking (`0x1007d730`); **2.** **Cockpit `VehicleExteriorBody` Dead Marker & Missing `H_VPIT/Hood` (`i82-render/src/lib.rs:94`, `model.rs:67, 1114-1158`, `i82-client/src/lib.rs:3251, 3284-3292`)**: `VehicleExteriorBody` is declared but NEVER inserted or queried anywhere — exterior roof/A-pillars still clip across `CameraMode::Interior`, while every chassis `.sbx`'s authentic `H_VPIT/Hood` mesh is skipped; **3.** **Real `ping_ms` Never Reaches HUD Scoreboard (`modes.rs:222, 271`, `mp.rs:12-34, 82-112, 310`, `web/app.js:1282-1286`)**: WebSocket `Ping`/`Pong` updates only the corner banner string, leaving the TAB/F1/Delete HUD scoreboard (`i82-ui/src/lib.rs:1761..1824`) stuck on hardcoded `0 / 18 / 22 ms` fake pings; **4.** **Custom Map Folder Drag-and-Drop Silently Drops All Files After the First (`web/app.js:1559-1576`)**: `entryFiles` calls `resolve(...)` inside recursive `visit()` on the first file, dropping `.mrm` terrain/textures whenever a custom map folder is dragged onto the window; **5.** **Server-Side Room Restriction Bypass (`crates/i82-server/src/mp.rs:537-578, 750-820`)**: `max_value`, `max_weight_class`, and `restrict_flags` are stored and broadcast to clients, but `mp.rs` never validates `Join`/`State` vehicle/VDF submissions server-side (`simtext.txt` #112/#113) |
| **P1** (Notable 1999 retail fidelity) | **6** | **1.** **Multiplayer CB Radio & Arena Announcer VO (`mbrawl.slc`/`mpotat.slc` 68-clip VO table + `a01.slc`/`a02.slc` `antrav*.wav`)**: IMA ADPCM decoding (`/assets/vo/{name}` + `i82-audio`) is live, yet **0** `Data/VO/` announcer or combat/taunt clips play during MP events (`i82-audio/src/lib.rs:274-295` still maps banners only to 4 SFX); **2.** **Police Siren (`cpolice.cdf` `siren` flag + `siren.wav` loop + `sirenoff.wav` + `CLGTB`/`CLGTR` lightbar flares)**: `VehiclePhysicsSpec` drops `cdf.chassis.siren`, `siren.wav` (`0x1007c594`) and `sirenoff.wav` are 0% used, and `cpolice.sbx`'s `CCR1_CLGTB` / `CCR1_CLGTR` lightbar nodes (`0x10057a09`/`0x10057d9d`) never flash; **3.** **`TrafficLightVisual` (`aastplt1.stf`, 29 poles in `m05.msa`) Never Animated (`scene.rs:232-241`, `i82-client/src/lib.rs`)**: `TrafficLightVisual { phase_offset }` is tagged on spawn with zero query/system driving the 6 `null1`/`null2` lens flares (`0x100b92b1`, `0x100ba280`, 36 s N/S vs E/W cycle); **4.** **Destructible Arena `H_DAMAGE` (`frm-H_ANIM` + `frm-H_DEAD`) Structures (`model.rs:65`, `i82-client/src/lib.rs:3017-3130`)**: non-window destructible buildings (`aaeptwr1.sbx`, `a_vctlr1.sbx`, `a_eshlv1..2.sbx`, `a_bkfnc3.sbx`, `aarobsgn.sbx` — 78 `.sbx` models) launch as spinning whole-building `FlyingDebris` instead of transitioning `H_LOD1` -> `H_DAMAGE/H_ANIM` -> `H_DAMAGE/H_DEAD` rubble (`0x100b28df..0x100b2cc9`); **5.** **Pedestrian-vs-Vehicle Ram Collision & `phitvehi.wav` (`crates/i82-sim/src/lib.rs:1460-1500`)**: `phitvehi.wav` is preloaded (`lib.rs:4406`) and `ped_hit_by_vehicle_wav()` exists (`i82-audio/src/lib.rs:340`), but `SimSession::step` never tests vehicle-vs-pedestrian impacts; **6.** **Native vs WASM Audio Gaps & Unmapped Retail `wav.zfs` Cues**: native `i82-client` omits `[I]` ignition crank (`elg5star.wav`/`esmarx.wav`/`gearwalk.wav`) and cop siren (`lib.rs:2218-2260`); WASM preload omits `esmarx.wav`, `siren.wav`, `sirenoff.wav`, `eexonost.wav`, `cough.wav`, `vfirblaz.wav`, `structo.wav`, `wgrdbnc.wav`, `whacfire.wav`, and garage `fit0..2.wav`/`notfit.wav` |
| **P2** (UX polish & retail completeness) | **4** | **1.** **Pre-Match Ready / Staging Lobby (`launch.ldl`, `mp.rs`, `web/app.js`)**: joining an MP room drops immediately into live arena sim with no pre-match Ready check or Host Launch gate; **2.** **Keyboard Bindings vs `bindings.def` & Cockpit Look Keys (`crates/i82-client/src/lib.rs:1443-1589`)**: `F1` toggles scoreboard and `F2` cycles mode instead of retail `F1..F4` cameras (`Interior/Chase/Target/Cinematic`); missing Numpad driving (`8/2/4/6`), `Z` E-Brake, `Enter` weapon cycle, `F` friendly target, `-` Special 5, and `Left/Right/Down` cockpit look-around; **3.** **Gamepad & Mobile/Touch Controls (`web/app.js`, `i82-client`)**: 0% `navigator.getGamepads()` / Bevy `Gamepad` / touch-overlay support despite `VehicleInput::steer_is_analog` already existing in `vehicle.rs:375`; **4.** **UFO / Helicopter Boss Craft (`cheliufo.cdf` / `ufogen01.vdf` / `chelicop1.cdf`)**: verified as SP `t17.msa` `Bunker_Object` hover/scripted bosses (`aavhrcg1.sbx` + `eufo.wav`, 0 wheels, `setHeliHeight`), not a driveable MP car — safeguard `engine_power < 100.0` fallback (`0x1005e58d`) and add hover-altitude handling if spawned in custom maps |

> **Important Retail Corrections Verified in Wave 14 (Preventing False Implementations):**
> - **UFO (`ufostock.vdf` does NOT exist in retail)**: Exhaustive scan of all 182 `.vdf` files in `i82.zfs` + 30 loose `.vdf` files in `.game-data/i82/variant/` (209 unique) confirms **there is no `ufostock.vdf`**. Retail ships **`ufogen01.vdf`** (`Bunker_Object`, `Chassis = cheliufo.cdf`, geometry `aavhrcg1.six` -> `aavhrcg1.sbx`, `eufo.wav`, `Armor = 60000`, `mass = 1.0`, `engine_power = 1.0`, **0 `H_WHEELS` nodes**) and **`chelicop1.cdf`** (`aavhrcg2.sbx`), used strictly as scripted airborne bosses (`ALEXUFO`, `ALEXCHOP`) in single-player mission `t17.msa`/`t17.slc` via `setHeliHeight`. All 33 selectable MP chassis are enumerated in `i82.zfs:carlist.def`.
> - **`Data/VO/antrav00..38.wav` vs `mbrawl.slc`/`mpotat.slc`**: Direct header + duration + `.slc` table analysis proves all 38 `antrav*.wav` clips (`antrav00..18.wav` in `a01.slc`, `antrav20..38.wav` in `a02.slc`, durations `0.92 s` to **`44.92 s`**) are **Travis Driving School / Training Course** narration (`RaceStartPath`, `DConeDetectPath`, `DHairpin`, `DJumpPath`, `DCheckPoint1..4`) — NOT multiplayer arena announcer lines. Actual retail MP scripts **`mbrawl.slc`** and **`mpotat.slc`** instead embed an identical **68-slot CB Radio VO table** (`[0..67]` starting at `0x16a4`, played via SLC builtins `cb(52)`, `cbFrom(57)`, `cbPrior(95)`, `cbFromPrior(96)`) drawing from `gntauv*`, `gnskyv*`, `gncopv*`, `gnsssv*`, `gnoklv*`, `an103v*`, `an005v*`, `an113v*`, and `an118v*` (short 0.55–5.17 s combat/taunt/kill radio lines!). Note also that `an005v22.wav` and `an005v23.wav` referenced at slots `[30..31]` are absent from retail `Data/VO/`.
> - **Already Verified Clean in Wave 13 (No Wave 14 Work Needed)**: `crobot.cdf`'s multi-line `BBox_Offsets\n\t{` parses cleanly in `crates/i82-formats/src/ascii/common.rs:185-198`; `BulletRicochet` (`weapons.rs:835`) is properly guarded to `WeaponClass::Slug && hit_target_idx.is_none()` and preloaded (`lib.rs:4421`); `WeaponEmptyClick` (`weapons.rs:552`) -> `wpnclick.wav` (`i82-audio/src/lib.rs:437`, preloaded `lib.rs:4426`) is wired; `clockon2.wav` (acquiring) vs `clockon3.wav` (locked) are both wired on WASM (`lib.rs:2149-2160`) and native (`lib.rs:2301-2314`).

---

## Area 1: 33-Chassis Physics & Handling Edge Cases (`crates/i82-sim/src/vehicle.rs` vs 39 `.cdf` / 209 `.vdf` & `i82sim.unpacked.dll`)

### [P0-A1-1] Non-Retail Clamps Break Golf Cart (`cxgolfct.cdf`), MoleMaster (`cxmindrl.cdf`), and Bunker/UFO (`cheliufo.cdf`)
- **Retail Evidence**:
  - `i82sim.unpacked.dll` CDF parser (`0x1005e566..0x1005e7e4`) stores `brakes_force`, `tire_friction`, `tire_skid_friction`, `rear_differential`, `springs`, and `cg_offset` with **zero min/max clamps**; `engine_power` (`0x1005e58d`) skips overwriting default `[260, 260, 260, 260]` only when tier-0 `< 100.0` (`ds:0x1022d29c`).
  - `Wheel::Init` (`0x100caf00`) sets `wheel_radius = wheel.local_mount_pos.y` directly with **no `0.28 m` floor**.
  - Exhaustive audit of all 39 `.cdf` + `.sbx` chassis files in `i82.zfs` found three classes severely distorted by artificial clamps in `vehicle.rs`:
    1. **Golf Cart (`cxgolfct.cdf` / `cxgolfct.sbx` — `'79 Greens-Queen`, `Burnout = 0`, `Weight = 1500 lb`, `EP = 145`, `CD = 960..200`, `RD = 5.9..6.3`, `CG_Offset = -3.0`)**:
       - Exact `H_WHEELS` nodes in `cxgolfct.sbx`: `CXG_WHL* = (±0.28, 0.20, +0.53 / -0.83)` -> true `wheel_radius = 0.20 m`, wheelbase `1.36 m`, track `0.56 m`.
       - `vehicle.rs:103` clamps `avg_y.clamp(0.28, 1.15)` -> forces `wheel_radius = 0.28 m` (**+40% too large**), lifting the cart `8 cm` off the ground, cutting rear drive force `net_rear_drive / r_wheel` by **29%**, and skewing gear shift RPM by **40%**.
       - `vehicle.rs:198` clamps `he = ((bbox_max - bbox_min) * 0.5).max(Vec3::new(0.85, 0.55, 1.6))`, inflating the tiny `1.0 m x 1.8 m` Golf Cart OBB & rotational inertia to full-size sedan extents (`1.70 m x 3.20 m`).
    2. **Drill King MoleMaster (`cxmindrl.cdf` — `Weight = 115,200 lb`, `Burnout = 0`, `EP = 1200..2000`, `CD = 2150..2070`, `CG_Offset = -1.1..-1.2`)**:
       - Retail `tire_friction = [5.0, 7.2, 9.4]` and `tire_skid_friction = [3.9, 4.05, 5.2]` (intentionally 4x normal cars so a 52-ton mining rig can steer/brake without sliding uncontrollably).
       - `vehicle.rs:256-258` clamps `tire_friction.clamp(0.5, 2.5)` and `tire_skid_friction.clamp(0.3, 2.0)` — **destroying 50% to 73% of its retail traction**.
    3. **Bunkers / Airborne Bosses (`aaebnkr1.cdf`, `aaepbkr1.cdf`, `cheliufo.cdf`, `chelicop1.cdf`)**:
       - Retail `engine_power = 1.0`, `mass = 1.0`, 0 `H_WHEELS` nodes. `vehicle.rs:248` clamps `1.0.max(80.0)` instead of matching `0x1005e58d` (`< 100.0` keeps default `260.0`), and ignores `cdf.chassis.siren` entirely.
- **Current Implementation Gap**:
  - `crates/i82-sim/src/vehicle.rs:103, 198, 248, 256-258`.
- **Wave 14 Implementation Spec**:
  1. Lower `wheel_radius` floor in `crates/i82-sim/src/vehicle.rs:103` from `0.28` to `0.15` (`avg_y.clamp(0.15, 1.25)`) so `cxgolfct.sbx` runs at its exact retail `0.20 m` wheel radius.
  2. Lower `he` floor in `vehicle.rs:198` from `Vec3::new(0.85, 0.55, 1.6)` to `Vec3::new(0.45, 0.40, 0.85)` so small chassis (`cxgolfct.sbx`, `cecharp1.sbx`, `celansel.sbx`, `cestein.sbx`) keep true OBB & inertia dimensions.
  3. Raise `tire_friction` and `tire_skid_friction` upper clamps in `vehicle.rs:256-258` to `(0.5, 12.0)` and `(0.3, 8.0)` so `cxmindrl.cdf` (`5.0..9.4` / `3.9..5.2`) runs unclipped.
  4. In `vehicle.rs:248`, match `0x1005e58d`: if tier-0 `engine_power < 100.0`, fall back to `260.0`.

### [P0-A1-2] Off-Center OBB & Pill Collision on Asymmetric Heavy Trucks (`cxmilkn`, `cmcargon`, `cmxmarxn`, `crobot`)
- **Retail Evidence**:
  - Heavy chassis `.sbx` meshes are NOT centered at `z = 0`:
    - `cxmilkn.sbx` (`'82 Moth Tanker`): `H_WHEELS` span `z = -7.31..+1.66` (geometric center `z ≈ -2.83 m`).
    - `cmcargon.sbx` (`'82 Moth Loadmaster`): `H_WHEELS` span `z = -5.48..+0.74` (center `z ≈ -2.37 m`).
    - `cmxmarxn.sbx` (`'82 Moth Cab-over`): `H_WHEELS` span `z = -4.10..+1.49` (center `z ≈ -1.31 m`).
    - `crobot.sbx` (`'82rina`): body `cro11_BDY` at `y = 12.21 m`, `BBox_Offsets` `Top_Offset = 10.0`.
  - `i82sim.unpacked.dll` (`0x10058c2e..0x10058cc1`) constructs the collision OBB from `bbox_center = 0.5 * (bbox_min + bbox_max)` rather than `(0, 0, 0)`.
- **Current Implementation Gap**:
  - `crates/i82-sim/src/vehicle.rs:590-619` (`resolve_pill_world_collision`): samples `[pos + fwd * nose_tail, pos, pos - fwd * nose_tail]` symmetrically around `pos` — on `cxmilkn.sbx`, the front pill pokes **~2.8 m ahead of the cab** into empty air while the rear 2.8 m of the milk tank clips straight through walls!
  - `crates/i82-sim/src/vehicle.rs:1199-1255` (`resolve_vehicle_pair`): computes `delta = b.position - a.position` and support vertices around `a.position`/`b.position` instead of `a.position + a.rotation * a.spec.bbox_center`!
- **Wave 14 Implementation Spec**:
  1. Add `pub bbox_center: Vec3` (`(bbox_min + bbox_max) * 0.5`) to `VehiclePhysicsSpec` (`vehicle.rs:47`, default `Vec3::ZERO` for `fallback_muscle`).
  2. In `resolve_pill_world_collision` (`vehicle.rs:590`), offset `center_world = pos + Quat::from_rotation_y(yaw) * spec.bbox_center` before computing `samples`.
  3. In `resolve_vehicle_pair` (`vehicle.rs:1199`), compute `pos_a = a.position + a.rotation * a.spec.bbox_center` and `pos_b = b.position + b.rotation * b.spec.bbox_center` for SAT separation, support points, and `r_vec_a`/`r_vec_b` lever arms.

### [P1-A1-3] Missing Coasting Engine-Braking Term (`0x1007d730`) & `Burnout` / Van Power Curve Verification
- **Retail Evidence**:
  - `i82sim.unpacked.dll` (`Engine::GetEngineBrake`, `0x1007d730..0x1007d7cb`):
    - Computes `k = 0.25 * total_gear_ratio` (`0x1022dd7c = 0.25` at `0x1007d773`).
    - When `rpm >= idle`, applies coasting engine brake **`ebrake = (rpm - idle) * k * (1.0 - throttle)`** (`0x1007d77f..0x1007d796`), **plus** redline over-rev brake **`(rpm - 6500.0) * 0.5 * k`** (`0x1007d7a9..0x1007d7c1`, clamping `rpm = 6500.0`).
  - `Engine::GetDriveForce` (`0x1007d680..0x1007d72d`) & `Engine::GetPower` (`0x1007d550..0x1007d627`):
    - Verified `vehicle.rs:911-922` (`gear_mult`: `4.0` Rev, `10.0`/`1.0` when `burnout == true`, `8.0`/`2.0` when `burnout == false`) matches `0x1007d6a3..0x1007d703`, EXCEPT `vehicle.rs:849` sets `burnout_active = v.is_player && v.spec.burnout` — whereas retail `Engine::ctor` (`0x1007c41a`) sets `engine+0x60 = cdf.burnout` for ALL vehicles (`Vehicle_Object` at `0x1005e7e9`), meaning AI muscle cars currently get `gear_mult = 2.0` in gears 2–4 while the player in the exact same car gets `gear_mult = 1.0`!
- **Current Implementation Gap**:
  - `crates/i82-sim/src/vehicle.rs:924-929`: omits the coasting `(rpm - IDLE_RPM) * 0.25 * total_gear_ratio * (1.0 - eff_throttle)` term completely — cars coast endlessly with zero engine braking off-throttle (especially noticeable on low-drag `Burnout = 0` heavy vans like `ccvann.cdf` `1246–1380 HP`, which freewheel at >100 MPH off-throttle).
  - `crates/i82-sim/src/vehicle.rs:849`: gating `burnout_active` on `v.is_player` gives AI bots 2x drive force in gears 2–4 on all `Burnout = 1` muscle/sports cars.
- **Wave 14 Implementation Spec**:
  1. In `crates/i82-sim/src/vehicle.rs:924-929`, add the coasting engine brake term `((v.rpm - IDLE_RPM).max(0.0) * 0.25 * total_gear_ratio * (1.0 - eff_throttle))` alongside the redline term `if v.rpm > REDLINE_RPM { (v.rpm - REDLINE_RPM) * 0.125 * total_gear_ratio } else { 0.0 }`.
  2. Set `let burnout_active = v.spec.burnout;` (for both player and AI, matching `0x1005e7e9..0x1005e813`) and add unit tests verifying steady-state top-speed ordering across all 6 chassis classes (`Sports > Muscle > Cop/Large > Van > Bus/Truck > Golf Cart > MoleMaster`).

### [P1-A1-4] Police Car (`cpolice.cdf`) `siren` Flag & `CLGTB`/`CLGTR` Flashing Lightbar Ignored
- **Retail Evidence**:
  - `i82.zfs:cpolice.cdf` declares standalone keyword **`siren`** inside `Chassis_Data` (parsed at `0x1026c958`, `id = 0x10` in the CDF keyword table).
  - `i82.zfs:cpolice.sbx` defines roof lightbar hardpoints **`[47] CCR1_CLGTB`** `world=(-0.40, 1.71, 0.34)` (Blue) and **`[48] CCR1_CLGTR`** `world=(0.41, 1.71, 0.34)` (Red) under `H_LOD1`.
  - `i82sim.unpacked.dll`:
    - `0x10057a09..0x10057b20` (`CLGTB`) and `0x10057d9d` (`CLGTR`) attach alternating red/blue lightbar flares (`[this+0x824]`, `[this+0x828]`, flag `[this+0xa0e] = 1`, `[this+0x838] = 1`).
    - `0x1007c580..0x1007c670` loads looping **`siren.wav`** (`0x1026d744`, `[engine+0xf4]`) whenever a vehicle has `siren` enabled!
- **Current Implementation Gap**:
  - `crates/i82-formats/src/ascii/cdf.rs:42, 160` already parses `cdf.chassis.siren: bool`, **but `VehiclePhysicsSpec` (`vehicle.rs:28-68`) never copies it**, `VehicleState` has no `pub siren_on: bool`, and `crates/i82-client/src/lib.rs:2095` uses a fragile string heuristic (`vdf_file.contains("pol") || name.contains("police")`) on WASM only, playing a 1-shot `sirenon.wav` with zero flashing lights!
- **Wave 14 Implementation Spec**:
  1. Add `pub has_siren: bool` to `VehiclePhysicsSpec` (from `cdf.chassis.siren`) and `pub siren_on: bool` to `VehicleState` (`vehicle.rs`), toggled by `[H]` (or `[K]`) on siren-equipped cars (`cpolice.cdf`).
  2. In `crates/i82-render/src/model.rs::spawn_vehicle_model`, detect `CLGTB` and `CLGTR` nodes in `body_model`, spawn additive `lfhhead.tga` billboards (Blue `(0.15, 0.45, 1.0)` and Red `(1.0, 0.15, 0.15)`) tagged `VehiclePoliceLight { vehicle_id, is_red: bool }`, and alternate them at `~4 Hz` in `i82-client` whenever `veh.siren_on && !veh.destroyed`.
  3. Wire the looping `siren.wav` voice + `sirenon.wav` / `sirenoff.wav` transition cues (see Area 5 `[P1-A5-1]`).

### [P2-A1-5] Airborne Boss Craft (`cheliufo.cdf` / `ufogen01.vdf` / `chelicop1.cdf`) Safeguards
- **Retail Evidence**:
  - `ufogen01.vdf` (`Bunker_Object`, `cheliufo.cdf`, `aavhrcg1.sbx`, `eufo.wav`, `Armor=60000`, `mass=1.0`, `engine_power=1.0`, 0 `H_WHEELS` nodes) and `chelicop1.cdf` (`aavhrcg2.sbx`) are `t17.msa` SP bosses steered by `t17.slc` `setHeliHeight`, NOT in `carlist.def`.
- **Current Implementation Gap**:
  - If loaded via custom maps/console, `extract_sbx_vehicle_geometry` falls back to default sedan wheel positions (`vehicle.rs:78-81`), and `engine_power = 1.0` gets clamped to `80.0` (`vehicle.rs:248`).
- **Wave 14 Implementation Spec**:
  1. Keep `ufogen01.vdf` excluded from the 33-car `carlist.def` garage roster, apply the `0x1005e58d` `engine_power < 100.0 -> 260.0` fallback, and flag `is_hover_craft = wheel_pts.is_empty() && cdf_file.contains("heli")` so custom-map `cheliufo`/`chelicop1` spawns hover smoothly above terrain with `eufo.wav` rather than dragging on phantom wheels.

---

## Area 2: Arena Announcer & Multiplayer CB Radio VO Mapping (`Data/VO/`, `mbrawl.slc`, `mpotat.slc`, `a01.slc`, `a02.slc`, `simtext.txt`)

### [P1-A2-1] Zero `Data/VO/` Announcer or Combat CB Radio VO Wired to Multiplayer Events
- **Retail Evidence**:
  - `.game-data/i82/Data/VO/` ships **589** 22,050 Hz mono IMA ADPCM (`wFormatTag = 17`) WAVs:
    - `an*` (434), `gntauv*` (48), `antrav*` (38), `gnskyv*` (19), `ep*` (18), `gnta*` (11), `gntaux*` (8), `gncopv*` (6), `gnsssv*` (2), `gngrov04.wav`, `gnoklv02.wav`, `gnskyx24.wav`, `gntaua63.wav`.
  - **Actual Retail MP Scripts (`i82.zfs:mbrawl.slc` & `mpotat.slc`)**:
    - Both scripts have 8 actors (`A1..A8`) and an identical **68-entry VO table** (`0x16a4..0x2144`, 40-byte stride) invoked via SLC CB Radio builtins `cb(52)`, `cbFrom(57)`, `cbPrior(95)`, `cbFromPrior(96)`:
      - `[0..1]`: `an103v17.wav` (1.11s), `an103v18.wav` (1.57s) — match/combat intro & callouts
      - `[2..5]`: `gnskyv15.wav` (3.14s), `an103v06.wav` (4.24s), `an103v07.wav` (0.60s) — Skye / announcer reactions
      - `[6..10]`: `gntauv61.wav` (0.55s), `gntauv62.wav` (2.21s), `gntaua63.wav` (1.84s), `gntauv64.wav` (2.12s — also directly referenced in `i82sim.unpacked.dll` at `0x10095613`!), `gntauv65.wav` (2.77s) — Taurus combat / kill reactions
      - `[11..17]`: `gnskyv27.wav` (1.71s), `gntauv96.wav` (1.11s), `gnoklv02.wav` (0.97s), `gncopv00.wav` (3.18s), `gnsssv03.wav` (0.88s), `gncopv01.wav` (2.40s), `gncopv02.wav` (0.65s) — cop & rival taunts/hits
      - `[18..22]` (repeated for 4 bot groups at `[32..36]`, `[43..47]`, `[53..57]`): `gntauv89..93.wav` (1.15–2.72s) — Taurus vehicle-destroyed / multi-kill banter
      - `[23..29]`: `an005v15..21.wav` (0.97–5.17s; note `[30..31]` `an005v22/23.wav` are missing from retail `Data/VO/`!)
      - `[37..42]`: `an113v08..13.wav` (1.20–3.83s) — hot-combat / pursuit radio lines
      - `[48..52]`: `gnsssv01.wav` (2.81s), `gncopv01.wav`, `gnsssv03.wav`, `gncopv02.wav`, `gnoklv02.wav`
      - `[58..67]`: `an118v02..05.wav`, `an118v08..13.wav` (1.25–4.06s) — victory / arena climax lines
  - **Travis Arena Course VO (`a01.slc` `antrav00..18.wav`, `a02.slc` `antrav20..38.wav`)**:
    - Most `antrav*.wav` clips are long SP driving-school tutorials (`12–44.92 s`), **NOT** suitable for fast MP banners; only the short punchy stings (`antrav02.wav` 0.92s, `antrav23.wav` 1.94s, `antrav22.wav` 2.63s, `antrav13.wav` 2.91s, `antrav07.wav` 3.51s) are short enough for optional Arena 01/02 course start/finish stings.
  - **`simtext.txt` exact MP event strings**:
    - Match Win (#11–19): `"It's a tie!!"`, `"Your team has won!"`, `"Blue/Red/Gold/Grey team has won!"`, `"You have won!"`
    - CTT Trout (#46–60, #96–109): `"has scored with ... trout"`, `"has saved ... trout"`, `"has taken ... trout"`, `"You scored with ... trout"`
    - Hot Potato (#41–42, #62): `"has the hot potato!"`, `"held the hot potato too long!"`
    - Kills (#20–31): `"roasted ... in a burning wreck"`, `"mowed down"`, `"barbequed ... in a burning bunker"`
- **Current Implementation Gap**:
  - `crates/i82-audio/src/lib.rs:109-189` and `crates/i82-server/src/lib.rs:579, 740-780` (`/assets/vo/{*name}`) ALREADY transcode IMA ADPCM -> PCM16 transparently.
  - Yet `crates/i82-audio/src/lib.rs:274-295` (`mode_announcement_wav`) ONLY returns 4 generic SFX (`bcheerup.wav`, `ckalarm1.wav`, `magping.wav`, `sirenon.wav`), and `web/app.js:500` ONLY uses `/assets/vo/` for Taurus Poetry (`[P]` key)! Zero CB Radio / announcer VO clips ever fire on match start, trout taken/scored/saved, hot potato transfer/boom, kills, multi-kills, or victory.
- **Wave 14 Implementation Spec**:
  1. Add `pub fn mode_announcer_vo(event_kind: AnnouncerEvent, seed: u32) -> &'static str` in `crates/i82-audio/src/lib.rs` (mapping directly from the verified `mbrawl.slc`/`mpotat.slc` 68-entry table, strictly excluding missing `an005v22/23.wav` and excluding multi-minute `antrav*` monologues):
     - `MatchStart`: `["an103v17.wav", "an103v18.wav", "gncopv00.wav"]` (plus `antrav02.wav`/`antrav23.wav` exclusively on `a01`/`a02`)
     - `TroutTaken`: `["gnskyv15.wav", "gncopv01.wav", "an113v08.wav"]` (layered with `sirenon.wav`)
     - `TroutSaved`: `["gntauv96.wav", "gnoklv02.wav", "gncopv02.wav"]` (layered with `magping.wav`)
     - `TroutScored`: `["gntauv64.wav", "gnskyv27.wav", "an118v04.wav"]` (layered with `bcheerup.wav`)
     - `HotPotatoPass` / `HotPotatoBoom`: `["an103v07.wav", "gnsssv03.wav"]` / `["gntauv62.wav", "an118v08.wav"]` (layered with `ckalarm1.wav`)
     - `Kill` / `MultiKill`: `["gntauv61.wav", "gntaua63.wav", "gntauv65.wav", "gntauv89.wav", "gntauv90.wav", "gntauv91.wav", "gntauv92.wav", "gntauv93.wav"]` (throttled `>= 4.5 s` so CB radio never spams)
     - `Victory`: `["an118v02.wav", "an118v03.wav", "an118v05.wav"]`
  2. In `crates/i82-client/src/lib.rs`, emit `{"vo":"<clip>.wav","vol":0.78}` through `queue_audio_event_json` on WASM (and play via `Data/VO/<clip>` through `I82AudioBank` on native, ensuring `LocalDirProvider` resolves `Data/VO/` clips transparently).
  3. In `web/app.js`, add a single non-overlapping `voChannel` player (fetching `/assets/vo/<clip>` — or decoding via `localRead` in local-folder mode!) with a VO volume slider / mute guard so announcer lines never talk over each other or Taurus Poetry.

---

## Area 3: Cockpit (`VehicleExteriorBody`), Traffic Lights (`TrafficLightVisual`), & `H_DAMAGE` Arena Structures

### [P0-A3-1] `VehicleExteriorBody` Never Inserted or Hidden in `CameraMode::Interior` & Retail `H_VPIT/Hood` Mesh Skipped
- **Retail Evidence**:
  - `i82sim.unpacked.dll` (`"BDY"` xrefs `0x10055374`, `0x10063310`, `0x100bfb58`): in Interior (cockpit) view, retail hides the player vehicle's exterior body (`H_LOD1/*_BDY`) while keeping mounted roof/hood weapons (`H_WEAPONS`), wheels (`H_WHEELS`), `cvpitdef.sbx` (`H_VPITHANDLE`), AND the chassis's dedicated interior **`H_VPIT/Hood`** mesh visible through the windshield!
  - Direct `i82-inspect` verification across chassis `.sbx` files confirms every driveable chassis ships an `H_VPIT` -> `Hood` mesh specifically for Interior view:
    - `colightn.sbx`: `[7] H_VPIT` -> `[15] Hood` (`64 verts, 36 faces`)
    - `cpolice.sbx`: `[7] H_VPIT` -> `[15] Hood` (`74 verts, 36 faces`)
    - `cecharp1.sbx`: `[7] H_VPIT` -> `[15] Hood` (`64 verts, 36 faces`)
    - `cxmindrl.sbx`: `[7] H_VPIT` -> `[11] hood` (`41 verts, 21 faces`)
- **Current Implementation Gap**:
  - `crates/i82-render/src/lib.rs:94` declares `pub struct VehicleExteriorBody;`, **with ZERO insertions and ZERO queries anywhere in the workspace!**
  - `crates/i82-render/src/model.rs:1114-1158`: `spawn_vehicle_model` spawns `body_model` (`ModelLod::Lod1`) directly as `car_root`, making exterior body meshes direct siblings of `VehicleCockpitVpit`, `VehicleWheel`, and `VehicleWeaponTurret`.
  - `crates/i82-render/src/model.rs:67`: `ModelLod::Lod1` skips `has_anc("H_VPIT")`, so `H_VPIT/Hood` is never spawned at all.
  - `crates/i82-client/src/lib.rs:3251, 3284-3292`: `step_vfx_and_extras_system` toggles `VehicleCockpitVpit` visibility on in `CameraMode::Interior` **without hiding the exterior body**, causing the exterior roof, A-pillars, and windshield frame to clip right through `cvpitdef.sbx`!
- **Wave 14 Implementation Spec**:
  1. Add `ModelLod::VpitHood` in `crates/i82-render/src/model.rs:22` (`has_anc("H_VPIT") && !has_anc("H_COLL")`).
  2. In `spawn_vehicle_model` (`crates/i82-render/src/model.rs:1114-1158`):
     - Spawn an empty `car_root` container entity (`(Transform, Visibility, GlobalTransform)`).
     - Spawn `body_model` (`lod`) as a child of `car_root` tagged **`VehicleExteriorBody`** (for `lod != ModelLod::Hulk`).
     - If `body_model.find_node("H_VPIT").is_some()`, spawn `body_model` with `ModelLod::VpitHood` (preserving the car's `paint` override!) as a child of `car_root` tagged **`(VehicleCockpitVpit, Visibility::Hidden)`**.
     - Keep `vpit_ent` (`cvpitdef.sbx`), `VehicleWheel`, `VehicleWeaponTurret`, `VehicleHeadlightFlare`, and `VehicleBrakeLight` as direct children of `car_root` (outside `VehicleExteriorBody`) so roof/hood weapons and wheels stay visible in cockpit view!
  3. In `crates/i82-client/src/lib.rs:3251-3292`, add `mut ext_body_q: Query<(&ChildOf, &mut Visibility), (With<VehicleExteriorBody>, Without<VehicleCockpitVpit>)>` and set `*vis = if show_vpit && Some(parent.parent()) == player_veh_ent { Visibility::Hidden } else { Visibility::Inherited }`.

### [P1-A3-2] `TrafficLightVisual` (`aastplt1.stf`, 29 Poles in `m05.msa`) Has Zero Runtime Animation or Lens Flares
- **Retail Evidence**:
  - `i82.zfs:aastplt1.sbx` (29 poles in `m05.msa` Las Vegas Strip, textures `a_stfct2.bmp`, `a_vablk1.bmp`, `a_glslt1.tga`):
    - **`[8] null1`** `(-8.43, 12.38, 0.00)` (inner lane head): `[10] cube5` Red `(-8.43, 13.52, 0.21)`, `[12] cube5_2` Yellow `(-8.43, 12.70, 0.21)`, `[11] cube5_1` Green `(-8.43, 11.90, 0.21)`.
    - **`[9] null2`** `(-12.63, 12.70, 0.00)` (outer lane head): `[15] cube5_3` Red `(-12.70, 13.50, 0.21)`, `[17] cube5_6` Yellow `(-12.70, 12.69, 0.21)`, `[16] cube5_4` Green `(-12.70, 11.89, 0.21)`.
  - `i82sim.unpacked.dll`:
    - `Traffic_Light::ctor` (`0x100b9124`, `null1` at `0x100b92b1`, `null2` at `0x100b9783`) attaches **6 additive flares** (`lfhhead.tga` + `lffwhite.tga`, radius `6.0` = `0x40c00000` at `0x100b937e`, Red RGB `(1.0, 0.2, 0.2)` at `0x100b9346..0x100b9355`).
    - `Traffic_Light::SetSignalState` (`0x100ba280..0x100ba350`) enables flares `[+0x2a4/+0x2a8]` (`0` = Green), `[+0x2ac/+0x2b0]` (`1` = Yellow), or `[+0x2b4/+0x2b8]` (`2` = Red).
    - `TrafficLightManager` (`0x100ba780..0x100bacfb`) runs an exact **36.0 s** orthogonal cycle (`15.0 s` Green / `3.0 s` Yellow / `15.0 s` Red / `3.0 s` Yellow).
- **Current Implementation Gap**:
  - `crates/i82-render/src/scene.rs:232-241` attaches `TrafficLightVisual { phase_offset }` (`0.0` N/S vs `18.0` E/W) to all 29 poles in `m05.msa`, **but zero systems in `i82-render` or `i82-client` ever query `TrafficLightVisual` or spawn its 6 lens flares!** Every Las Vegas traffic light remains permanently dark.
- **Wave 14 Implementation Spec**:
  1. Add `#[derive(Component)] pub struct TrafficLightLens { pub phase_offset: f32, pub signal_state: u8 }` (`0` = Green, `1` = Yellow, `2` = Red) in `crates/i82-render/src/lib.rs`.
  2. In `crates/i82-render/src/scene.rs:232-241`, for `ObjectClass::TrafficLight`, extract the 6 lens child positions from `model` (`cube5`/`cube5_2`/`cube5_1` under `null1` and `cube5_3`/`cube5_6`/`cube5_4` under `null2`, falling back to the exact `aastplt1.sbx` offsets above) and spawn 6 additive unlit `lfhhead.tga` quads (size `~0.95 m`, `z + 0.08` offset forward, tinted Red `(1.0, 0.18, 0.15)`, Yellow `(1.0, 0.85, 0.15)`, Green `(0.15, 1.0, 0.28)`) as children of `ent` tagged `TrafficLightLens`.
  3. Add a lightweight system in `crates/i82-client/src/lib.rs` (running every frame) computing `t = (sim.sim_time + lens.phase_offset) % 36.0`, `active = if t < 15.0 { 0 } else if t < 18.0 { 1 } else { 2 }`, and toggling `Visibility::Inherited` vs `Visibility::Hidden`.

### [P1-A3-3] Destructible Arena Structures (`H_DAMAGE` -> `frm-H_ANIM` / `frm-H_DEAD`) Launch Whole Buildings Instead of Showing Retail Ruins
- **Retail Evidence**:
  - **78** `.sbx` models in `i82.zfs` (appearing in every MP arena `m01..m15`: `aaeptwr1.stf`, `a_vctlr1.stf`, `a_mlgwl1..4.stf`, `a_eshlv1..2.stf`, `a_bkfnc3.stf`, `a_phaybl.stf`, `aarobsgn.stf`, `aaedrjp1.stf`, `aadtblk6/8.stf`) use a standardized 3-subtree destruction hierarchy:
    - `H_LODS/H_LOD1`: intact structure (e.g., `aaeptwr1.sbx` `TowerBase`, `a_vctlr1.sbx` `HG1_BLD1_1`)
    - **`H_DAMAGE/H_ANIM`** (`frm-H_ANIM`, `0x100b28e4`): keyframed collapse/shatter animation (`aaeptwr1.sbx` `ATowerBase1`/`ATowerTop1`/`ACrossarmL1`, `a_mlgwl1.sbx` `glass11..18`), directionally mirrored when `dot(impact_dir, forward) < 0` (`0x100b2975`).
    - **`H_DAMAGE/H_DEAD`** (`frm-H_DEAD`, `0x100b1b28`, `0x100b2aa7`, `0x100b2cc9`): permanent post-destruction rubble/ruin mesh (`aaeptwr1.sbx` `DTowerBase1`/`DTowerTop1`, `a_vctlr1.sbx` `HG1_BLD1`/`HG1_STR1`), paired with `H_CHUNKS` (`a_vctlr1.sbx` `cube1..4`) for flying debris.
- **Current Implementation Gap**:
  - `crates/i82-render/src/model.rs:65` skips `H_DAMAGE` on `ModelLod::Lod1` and has no `ModelLod::Dead` (`H_DEAD`) variant.
  - `crates/i82-client/src/lib.rs:3017-3130` (`sync_breakable_props_system`): ONLY handles `bp.is_window` via `spawn_sbx_damage_shards`; for EVERY non-window destructible structure (`aaeptwr1` power towers, `a_vctlr1` trailers, `a_eshlv1..2` shelves, `a_bkfnc3` fences, `aarobsgn` signs), lines `3101-3123` attach `FlyingDebris` to the **entire intact building entity**, launching entire power towers and house trailers tumbling into the sky like cardboard boxes and then despawning them into thin air after `3.4 s`!
- **Wave 14 Implementation Spec**:
  1. Add `ModelLod::Dead` (`has_anc("H_DEAD")`) and `ModelLod::DamageChunks` (`has_anc("H_CHUNKS") || has_anc("H_CHUNK")`) in `crates/i82-render/src/model.rs:22`.
  2. In `crates/i82-client/src/lib.rs:3060-3125`, when a non-window `BreakablePropVisual` breaks:
     - Load `&bp.geom_file` (`SbxModel`).
     - If `model.find_node("H_DEAD").is_some()` (towers `aaeptwr1`, trailers `a_vctlr1`, signs, fences): **despawn** the intact `H_LOD1` entity, **spawn `ModelLod::Dead`** statically at `bp.initial_transform` (permanent retail rubble!), and spawn `H_CHUNKS` (or `H_ANIM` sub-meshes if no `H_CHUNKS`) as `FlyingDebris` (with `emit_fire_smoke: true` when `prop.explodes`)!
     - Only fall back to launching the single entity as `FlyingDebris` for lightweight breakaway props (`!has_h_dead`, e.g., cacti, cones, hay bales).

---

## Area 4: Multiplayer Polish, Lobby & Browser Parity (`launch.ldl`, `escmenu.def`, `bindings.def`, `mp.rs`, `web/`)

### [P0-A4-1] Real WebSocket RTT (`ping_ms`) Never Propagates to the In-Game HUD Scoreboard
- **Retail Evidence**:
  - `simtext.txt` #95 (`Ping`) & `score.ldl`: TAB/Delete scoreboard displays live per-player RTT in milliseconds for all connected peers.
- **Current Implementation Gap**:
  - `crates/i82-server/src/mp.rs:204, 310, 1026-1028` and `web/app.js:1058-1060, 1282-1286` DO measure `shell.mpRttMs` every 2 seconds, **but ONLY display it in the corner `set_mp_status` text!**
  - `PeerPose` (`mp.rs:12-34`) and `ModeScoreEntry` (`mp.rs:82-112`) have **no `ping_ms` field**; `ClientPacket::State` does not report client RTT to the room; `crates/i82-sim/src/modes.rs:222, 271` STILL hardcodes `ping_ms: if v.is_player { 0 } else { 18 }` (and `22`), so `crates/i82-ui/src/lib.rs:1761..1824` renders fake `0 / 18 / 22 ms` pings on every scoreboard mode!
- **Wave 14 Implementation Spec**:
  1. Add `#[serde(default)] pub ping_ms: u32` to `PeerPose`, `ClientPacket::State`, and `ModeScoreEntry` in `crates/i82-server/src/mp.rs` (store latest `ping_ms` per peer in `RoomState` and include it in `PeerState` / `Welcome`).
  2. Add `WasmBridgeCmd::SetPeerPing { vehicle_id: u32, ping_ms: u32 }` (and `set_local_ping_ms(ms: u32)`) in `crates/i82-client/src/lib.rs` updating `sim.mode_runtime.scores` (setting bots to `0 ms` in solo/host sim instead of synthetic `18`/`22`).
  3. In `web/app.js:1066, 1282`, include `ping_ms: shell.mpRttMs || 0` in outgoing `state` packets, pass `shell.mpRttMs` to `shell.wasm?.set_local_ping_ms?.(...)`, and pass `merged.ping_ms || 0` into `upsert_remote_peer` (and display per-peer `ping_ms` in `renderMpRoster()`).

### [P0-A4-2] Custom Map Folder Drag-and-Drop Silently Discards All Files After the First (`web/app.js:1559-1576`)
- **Retail Evidence**:
  - Custom Interstate '82 maps ship as multi-file bundles (`.msa` + `.mrm`/`.mr~` + optional custom `.stf`/`.sbx`/`.tga`).
- **Current Implementation Gap**:
  - `web/app.js:1559-1576` (`readDataTransfer` -> `entryFiles`):
    ```js
    const entryFiles = (entry) =>
      new Promise((resolve, reject) => {
        const visit = async (node, path) => {
          if (node.isFile) {
            const file = await new Promise((done, fail) => node.file(done, fail));
            resolve({ path: `${path}${node.name}`, file }); // BUG: resolves once on first file!
          } else if (node.isDirectory) { ... }
          resolve(null);
        };
    ```
    Dropping a folder resolves the `Promise` on the **very first file** and silently drops the rest of the folder (e.g., loads `.msa` without its `.mrm` terrain, or vice versa!).
  - Furthermore, in `web/app.js:1606-1611`, `overlayDropped` only uploads dropped files to `/api/rooms/{room}/mods/{name}` if `shell.hosted` is true, and never awaits upload completion before calling `switchArena(arena.id)` -> `set_match`, creating a race where peers receive `match_changed` before the custom `.msa`/`.mrm` finishes uploading to the room!
- **Wave 14 Implementation Spec**:
  1. Refactor `entryFiles(entry)` in `web/app.js:1559-1586` to collect all files into an array `const files = [];` across `visit(...)` and return `files` (`dropped.push(...await entryFiles(entry))`).
  2. In `overlayDropped` (`web/app.js:1606-1625`), `await Promise.all(uploads)` for every dropped custom map/asset before calling `switchArena(arena.id)` so remote peers always find the `.msa`/`.mrm` ready in `/api/rooms/{room}/mods/`.

### [P0-A4-3] Server-Side Room Restriction Enforcement Missing (`crates/i82-server/src/mp.rs`)
- **Retail Evidence**:
  - `i82.zfs:editgame.ldl` + `simtext.txt` #7, #112, #113: `"You have an illegal vehicle!"`, `"You were booted for having an invalid vehicle!"`.
- **Current Implementation Gap**:
  - `crates/i82-server/src/mp.rs:537-578, 750-820` stores and broadcasts `max_value`, `max_weight_class`, and `restrict_flags` in `RoomState` / `Welcome` / `RoomSummary`, **but performs zero server-side validation** when a client sends `ClientPacket::Join` or `ClientPacket::State` with `vehicle`/`custom_vdf`! Enforcement exists only in `web/garage.js` client UI.
- **Wave 14 Implementation Spec**:
  1. Add a server-side `validate_vehicle_for_room(vehicle_file, custom_vdf, &catalog, &room) -> Result<(), String>` helper in `crates/i82-server/src/mp.rs` checking `max_value`, `max_weight_class` (`light`/`medium`/`heavy`/`other`), and all 10 `restrict_flags` (`no_weapons`, `no_specials`, `no_armor`, `no_shields`, `no_slugs`, `no_flame_mortar`, `no_energy`, `no_missiles`, `no_bumpers`, `no_droppers`).
  2. On `ClientPacket::Join` violation, reject with `ServerPacket::Error { message: "Invalid vehicle for room rules: ..." }`; on `ClientPacket::State` custom VDF violation, broadcast `ServerPacket::Error` and refuse the illegal swap.

### [P2-A4-4] Pre-Match Ready/Staging (`launch.ldl`), Retail Keybindings (`bindings.def`), & Gamepad/Mobile Controls
- **Retail Evidence**:
  - `i82.zfs:launch.ldl`: pre-match staging room with `playerslistbox`, `gameinfobox` (live room settings & restrictions), `chatbox` (All/Team/Whisper switches), Ready toggle, and Host Launch button.
  - `i82.zfs:bindings.def`: `F1` = Interior View, `F2` = Chase View, `F3` = Target View, `F4` = Cinematic View, `Delete` = Show Scores, `Enter` = Weapon Cycle, `Z` = E-Brake, `Numpad 8/2/4/6` = Drive, `Numpad 7/9` = Ped Roll, `F` = Friendly Target, `-` = Special 5, `Left/Right/Down Arrow` = Cockpit Look Left/Right/Back.
  - `i82.zfs:escmenu.def`: `Options`, `Restart Mission`, `Exit Mission`, `Exit Game`, `Return To Game`.
- **Current Implementation Gap**:
  - **Pre-match staging**: 0% implemented (`mp.rs` has no `SetReady` / `LaunchMatch` packet; joining immediately spawns into live sim).
  - **Keybinding mismatches (`crates/i82-client/src/lib.rs:1443-1589, 3894`)**:
    - `F1` toggles Scoreboard (`lib.rs:1446`) and `F2` cycles Game Mode (`lib.rs:1452`), conflicting directly with retail `F1..F4` camera views!
    - Missing: `F3` Target View, `F4` Cinematic View, `Z` E-Brake, `Numpad 8/2/4/6` drive, `Enter` weapon cycle (in vehicle), `-` (`Minus`) Special 5, `F` friendly target (`KeyF` toggles fog at `lib.rs:3894`), and cockpit glance Left/Right/Back!
  - **Gamepad & Touch**: 0 matches for `getGamepads`, `Gamepad`, or `touchstart` across `crates/` and `web/`, even though `VehicleInput::steer_is_analog` (`vehicle.rs:375`) is already ready for 1:1 analog sticks.
- **Wave 14 Implementation Spec**:
  1. Add optional `staging: bool` + `ready: bool` on `PeerPose` and `ClientPacket::SetReady { ready: bool }` / `ClientPacket::LaunchMatch` in `mp.rs`, displaying a Ready toggle and live room-settings summary box (`Arena`, `Mode`, `Time Limit`, `Max Value`, `Max Weight`, active `Restrict Flags`) inside the DynaDyne MP lobby panel (`web/index.html`, `web/app.js`).
  2. Support retail `F1..F4` camera views (`F1`=Interior, `F2`=Chase, `F3`=Target/Hood, `F4`=Cinematic) while keeping `Tab`/`B`/`Delete` for Scoreboard, adding `Z` (E-Brake), `Numpad 8/2/4/6` (Drive), `Enter` (Weapon Cycle), `Minus` (Special 5), and `Q`/`E` or `J`/`K`/hat-switch cockpit glance in `CameraMode::Interior`.
  3. Wire Bevy `Query<&Gamepad>` (native) + HTML5 `navigator.getGamepads()` bridge (WASM) setting `steer_is_analog = true`, plus a collapsible mobile/touch HUD overlay (`@media (pointer: coarse)`) in `web/index.html`/`web/app.js`.

---

## Area 5: Audio Engine, Police Siren, Ignition Crank & Unmapped `wav.zfs` Cues

### [P1-A5-1] Police Siren Loop (`siren.wav` + `sirenoff.wav`), Heavy-Truck Ignition (`esmarx.wav`), & Native Ignition Parity
- **Retail Evidence**:
  - `i82sim.unpacked.dll`:
    - **`siren.wav`** (`0x1026d744`, xref `0x1007c594`): looping police siren (`263 KB` in `wav.zfs`), started/stopped on siren-equipped cars (`cpolice.cdf` `siren` flag), paired with `sirenon.wav` / `sirenoff.wav` (`80 KB` in `wav.zfs`).
    - **`esmarx.wav`** (`106 KB` in `wav.zfs`): `engine_start` sound declared by ALL 6 heavy diesel chassis (`cxbusn.cdf`, `cmcargon.cdf`, `cmxmarxn.cdf`, `cxmilkn.cdf`, `cxmindrl.cdf`, `crobot.cdf`), while cars declare `elg5star.wav`, and `engine_stop` is `gearwalk.wav`.
    - **`eexonost.wav`** (`208 KB` in `wav.zfs`, xref `0x1007c8a4`): dead/disabled engine failed-crank sound when trying to start a destroyed/engine-dead car (`engine_health == 0.0`).
- **Current Implementation Gap**:
  - `siren.wav` and `sirenoff.wav` have **0 references** across the entire codebase! On WASM (`crates/i82-client/src/lib.rs:2094-2104`), `[H]` on a police car only plays a 1-shot `sirenon.wav` (no continuous loop, no turn-off sound).
  - On **native** (`crates/i82-client/src/lib.rs:2218-2260`): `[H]` ALWAYS plays `vhorn4xx.wav` (never siren!), AND pressing `[I]` (`cmd.vehicle.toggle_engine`) plays **ZERO sound at all** (the `elg5star.wav`/`gearwalk.wav` block at `lib.rs:2106-2129` only exists inside `#[cfg(target_arch = "wasm32")]`)!
  - On **WASM** (`crates/i82-client/src/lib.rs:4289-4435`): `esmarx.wav` is **NOT in the preload list**, so toggling ignition `[I]` in any Bus, Truck, Tanker, or MoleMaster plays silence!
- **Wave 14 Implementation Spec**:
  1. Add a dedicated looping `siren` voice in both `crates/i82-audio/src/lib.rs` (`SirenAudioMarker` sink) and `web/app.js` (`syncLoopVoice("siren", ...)`), driven by `veh.siren_on && !veh.destroyed` -> `"siren.wav"`, playing `"sirenon.wav"` on toggle-on and `"sirenoff.wav"` on toggle-off.
  2. Mirror the `[I]` ignition audio block (`start_sound` on start -> `elg5star.wav`/`esmarx.wav`/`eufo.wav`, `eexonost.wav` if `engine_health <= 0.0` or `stall_timer > 0.0`, and `gearwalk.wav` on shutoff) into the native branch of `crates/i82-client/src/lib.rs:2218-2260`.
  3. Add `"siren.wav"`, `"sirenoff.wav"`, `"esmarx.wav"`, and `"eexonost.wav"` to the WASM preload list (`crates/i82-client/src/lib.rs:4350-4435`).

### [P1-A5-2] Missing Pedestrian-vs-Vehicle Ram Collision (`phitvehi.wav` Dead Code)
- **Retail Evidence**:
  - `wav.zfs:phitvehi.wav` + `simtext.txt` #20–21 (`"mowed down"`, `"mowed down a pedestrian"`): driving into an on-foot pedestrian launches/kills the pedestrian and plays `phitvehi.wav`.
- **Current Implementation Gap**:
  - `crates/i82-audio/src/lib.rs:340` defines `ped_hit_by_vehicle_wav() -> "phitvehi.wav"`, and `crates/i82-client/src/lib.rs:4406` preloads `"phitvehi.wav"`, **but `crates/i82-sim/src/lib.rs:1460-1500` ONLY runs `resolve_vehicle_pair` on vehicles** — there is zero vehicle-vs-pedestrian collision check for either the local on-foot player or `remote_pedestrians`, and `phitvehi.wav` is NEVER triggered anywhere!
- **Wave 14 Implementation Spec**:
  1. Add `SimEvent::PedestrianRam { attacker_vehicle_id: u32, position: Vec3, fatal: bool }` in `crates/i82-sim/src/weapons.rs` and map it in `crates/i82-audio/src/lib.rs::event_audio_cue` to `ped_hit_by_vehicle_wav()` (`"phitvehi.wav"`, vol `0.85`).
  2. In `crates/i82-sim/src/lib.rs:1465-1500`, when `player_control == ControlMode::OnFoot` (and for `remote_pedestrians`), test horizontal distance `< veh.spec.collision_radius + 0.65` and `|dy| < 2.2` against moving vehicles (`speed_mps > 3.5`); apply knockback impulse, deduct pedestrian HP (fatal if `speed_mps > 11.0`, emitting `"<driver> mowed down <ped>"` per `simtext.txt` #20), and push `SimEvent::PedestrianRam`.

### [P1-A5-3] High-Value Unmapped Retail `wav.zfs` Combat, Fire, Surface & Garage Cues (44/141 Currently Unused)
- **Retail Evidence** (exact `i82sim.unpacked.dll` xrefs & `wav.zfs` inventory):
  - **`cough.wav`** (`140 KB`, `0x101a2f3a`): CHIP Karpoon gas hit plays BOTH `chiphiss.wav` AND `cough.wav` (`i82-audio/src/lib.rs:445` only plays `chiphiss.wav`).
  - **`vfirblaz.wav`** (`153 KB`, `0x10083f3c`, `0x101875ce`): looping fire-blaze sound while vehicle is on fire (`veh.threats.fire_timer > 0.0` or burning hulk).
  - **`structo.wav`** (`29 KB`, `0x1027a238`): heavy metallic crunch on Structo Bumper front ram (`has_front_bumper && front_ram`).
  - **`wgrdbnc.wav`** (`6.5 KB`, `0x101acac4`): mortar/grenade bounce sound; **`whacfire.wav`** (`51 KB`, `0x101bee7c`): Heavy Autocannon fire sound (currently falls back to `wcanfire.wav`/`wlmgun.wav`); **`missile.wav`** (`72 KB`): looping in-flight rocket/missile whoosh.
  - **`tmudimpa.wav`, `tsanimpa.wav`, `tsnoimpa.wav`, `twatimpa.wav`**: surface-specific landing impact cues (`SfcAudio.def`, currently all landings use `tconimpa.wav`).
  - **`fit0.wav`, `fit1.wav`, `fit2.wav`, `notfit.wav`, `listclick.wav`**: V-Net Garage weapon-drop success (`fit0..2.wav`), grid-collision reject (`notfit.wav`, `0x1027a798`), and list scroll click (`listclick.wav`) — currently `web/garage.js` reuses `btclick.wav`/`wpnclick.wav` for everything.
  - **Paint Sprayer loop (`wpaispla.wav`)**: `is_looping_weapon_wav` (`crates/i82-audio/src/lib.rs:207-212`) only lists `wlmgun`, `wflamthr`, `wcutlase`, `wvulcan`, `whmgun` — omitting `wpaispla.wav` (`0x101b3d74`).
- **Wave 14 Implementation Spec**:
  1. Add `"wpaispla.wav"` to `is_looping_weapon_wav` (`i82-audio/src/lib.rs:207`); trigger `cough.wav` alongside `chiphiss.wav` on `KarpoonChip` hit; map `Heavy_Autocannon` firing sound to `whacfire.wav`; play `structo.wav` on bumper-boosted vehicle rams; add a looping `fire` channel for `vfirblaz.wav` when player vehicle is burning (`threats.fire_timer > 0.0`).
  2. Add `surface_impact_wav(surface_name)` mapping Mud/Sand/Snow/Water to `tmudimpa`/`tsanimpa`/`tsnoimpa`/`twatimpa.wav` (default `tconimpa.wav`).
  3. Wire `fit0.wav`/`fit1.wav`/`fit2.wav`, `notfit.wav`, and `listclick.wav` into `web/garage.js` drag-drop weapon placement & list selection, and preload all added cues in `crates/i82-client/src/lib.rs:4350-4435`.

---

## Suggested Wave 14 Parallel Execution Tracks

| Track | Scope & Files | Wave 14 Parity Items |
|---|---|---|
| **Track A (33-Chassis Physics & Ped Ram)** | `crates/i82-sim/src/vehicle.rs`, `crates/i82-sim/src/lib.rs`, `crates/i82-sim/src/weapons.rs` | `P0-A1-1` (unclamp Golf Cart `0.20 m` wheel/OBB, MoleMaster `5.0..9.4` friction, `<100 HP` fallback), `P0-A1-2` (`bbox_center` OBB/pill collision for heavy trucks), `P1-A1-3` (coasting engine brake `0x1007d730` + AI/player `burnout` parity), `P1-A1-4` (`has_siren`/`siren_on` state), `P2-A1-5` (hover craft guard), `P1-A5-2` (`PedestrianRam` collision + `phitvehi.wav`) |
| **Track B (Cockpit, Traffic Lights & `H_DAMAGE`)** | `crates/i82-render/src/lib.rs`, `crates/i82-render/src/model.rs`, `crates/i82-render/src/scene.rs`, `crates/i82-client/src/lib.rs` (render/camera/props) | `P0-A3-1` (wire `VehicleExteriorBody` hiding + `ModelLod::VpitHood` `H_VPIT/Hood`), `P1-A1-4` (`cpolice.sbx` `CLGTB`/`CLGTR` flashing police lights), `P1-A3-2` (`TrafficLightLens` 6-flare 36 s N/S-E/W cycle in `m05`), `P1-A3-3` (`ModelLod::Dead` `H_DAMAGE/H_DEAD` ruins + `H_CHUNKS` debris on destroyed towers/trailers/structures) |
| **Track C (MP Scoreboard Ping, Restrictions, Mods & Controls)** | `crates/i82-server/src/mp.rs`, `crates/i82-sim/src/modes.rs`, `crates/i82-client/src/lib.rs` (input/bridge), `web/app.js`, `web/garage.js`, `web/index.html` | `P0-A4-1` (live `ping_ms` in `PeerPose`/`ModeScoreEntry`/HUD scoreboard), `P0-A4-2` (fix `readDataTransfer` multi-file folder drop + await room mod upload), `P0-A4-3` (server-side `max_value`/`max_weight_class`/`restrict_flags` validation), `P2-A4-4` (pre-match Ready/staging UI, `F1..F4` & `bindings.def` keys, Gamepad + mobile touch controls) |
| **Track D (Announcer VO, Police Siren & `wav.zfs` Polish)** | `crates/i82-audio/src/lib.rs`, `crates/i82-client/src/lib.rs` (audio/preload), `web/app.js`, `web/garage.js` | `P1-A2-1` (`mbrawl.slc`/`mpotat.slc` CB Radio & Arena Announcer VO via `/assets/vo/` + native `Data/VO/`), `P1-A5-1` (looping `siren.wav` + `sirenon`/`sirenoff`, `esmarx.wav`/`eexonost.wav`, native `[I]` ignition parity), `P1-A5-3` (`cough.wav`, `vfirblaz.wav`, `structo.wav`, `whacfire.wav`, `wpaispla.wav` loop, surface impacts, garage `fit0..2`/`notfit`/`listclick.wav`) |
