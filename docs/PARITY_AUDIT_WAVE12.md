# Interstate '82 — Wave 12 Continuous 1:1 Parity Audit Report

Audited directly against the retail 1999 binaries and archives (`.game-data/re/i82sim.unpacked.dll` image base `0x10000000`, `.game-data/i82/i82.zfs`, `.game-data/i82/wav.zfs`, `.game-data/i82/tga.zfs`, `.game-data/i82/bmp.zfs`, `.game-data/i82/Data/VO/`) and our current Rust/web codebase (`crates/i82-{sim,render,ui,audio,client,server,formats}` and `web/`).

Zero Rust, JS, or HTML source files were modified by this audit. Every finding cites primary retail evidence (exact x86 DLL virtual addresses, constants, archive filenames, and byte/node layouts) alongside exact live source file paths and line numbers.

---

## Executive Priority Summary

| Priority | Count | Highest-Impact Wave 12 Parity Gaps |
|---|---|---|
| **P0** (High-impact physics / weapon / gameplay / camera parity) | **6** | **1.** True 2-stage RK2 split across Pass 1 & Pass 2 (`0x10062e7a -> 0x10100cd0 -> 0x10105890`, `0x10062e85 -> 0x10064490`, `0x10062ea4 -> 0x10101170 -> 0x10105970`): our `step_vehicle` updates only velocity between passes and omits Pass 1 pose/quaternion advancement; **2.** `Cutting_Laser` (`glaser.wdf`/`glasert.wdf`, `0x101a40f9`, `0x101b28e5..0x101b2a90`) firing finite slow `420 m/s` bolts with zero recharge instead of a `5 s` rechargeable (`2.5 s` full recharge) continuous `500 m` raycast beam rendered with `tfx_lasr.tga` + `lfhlaser.tga` + `lffred.tga`; **3.** `L.A.R.S. Up-link` (`guplink.wdf`, `0x101b18b0..0x101b2070`, `0x1019a6be..0x1019a7d8`, `0x1018a83f`) dropping a `0.25 s` tiny bolt instead of a `2.0 s` lead-predicted orbital telegraph (`lars_wav.tga` 75 m wave ring + `tfx_lars.tga` column + `shockwav.tga` + `wlarfira.wav`/`wlarfirb.wav`/`wlarfirc.wav`); **4.** 4-Team Capture The Trout (`m02.msa` `a_ctfba1..4.stf` all with `Team: 0`) broken in `world.rs:332-342` (collapses `ctfba3`/`ctfba4` into Team 1) + client/radar/flag visuals + dropped-trout auto-return timer (`10 s`/`12 s` vs retail `30.0 s` at `0x100433e6`); **5.** `cvpitdef.sbx` `H_camera` eye placement (`Position = (0.59, 1.82, 0.41)`, `Interest = (0.61, 2.23, 2.24)`) ignored in `CameraMode::Interior` (`lib.rs:1234-1246`, placing camera `0.40 m` too low and `0.60 m` too far forward inside the dash) + exterior `H_LOD1` chassis roof never hidden in Interior mode (`lib.rs:3186-3200`); **6.** Discrete 2.5%-bucket / 25%-roll internal component damage (`0x100793a2..0x100794b4`, `0x1006d920`) and exact retail LUTs (`0x1026d5d0` engine `[0.0, 0.2, 0.6, 0.85, 1.0]`, `0x1026d618` brakes `[0.0, 0.25, 0.5, 0.75, 1.0]`) replaced by continuous linear `amount / 2500.0` drift and wrong tier thresholds (`vehicle.rs:384-396, 692-720`) |
| **P1** (Notable retail fidelity) | **7** | **1.** Longitudinal wheelspin skid latch (`0x100cbeb0..0x100cc000`): missing rear wheel `v_wheel = rpm * (1/30) * PI * r` vs ground `v_loc_z` opposite-sign / `> 5.0 m/s` latch; **2.** Analog vs keyboard steering ramp (`0x100fd44c..0x100fd697`): keyboard `0.3` snap + `2.0/s` ramp wrongly applied to analog/AI steering inputs instead of direct passthrough; **3.** Static `t14bnk01.vdf` (`Bunker_Object`, `aaebnkr1.cdf` x10 in `m01`/`m12`) completely skipped by `SimWorld` (`world.rs:344`); **4.** `Paint_Sprayer` (`gdpspray.wdf`, `0x101b3d20..0x101b43a0`) & `Karpoon` (`gchipkpo`/`ghakarpo`/`gmakarpo`, `0x101a2ed6..0x101b53b2`) audio/visual/damage bugs (0-damage WDF fallback turning CHIP & Paint into `400` dmg, Paint Sprayer firing 1 slow bullet every `4 s` instead of continuous `14 s` `pfxpaint.tga` cloud + `wpaispla.wav`, unused preloaded `a_magma.sbx`/`tfx_chip.tga`/`tfx_havik.tga`, missing `Wkarhit.wav`/`wkarhav2.wav`/`chiphiss.wav`/`cough.wav`, missing `surge_shield` guard on MaGMA); **5.** `editgame.ldl` weapon/component restrictions (`restrict0..9`), `Max_Value`, and `Max_Weight` (`maxweight1..5`) completely unimplemented in server/shell/garage validation; **6.** Announcer VO (`Data/VO/antrav00..38.wav` & IMA ADPCM format tag `17` decoding) — primary audit reveals `antrav*.wav` are SP Arena 01/02 (`a01.slc`/`a02.slc`) Travis announcer clips, all encoded in IMA ADPCM (`0x0011`), requiring an ADPCM decoder + `Data/VO/` VFS exposure before MP event mapping; **7.** Vehicle surface damage (`paintdmg.tga` at `0x1006b828`, `vp_wndsh.tga` at `0x100be054`) & structure `H_DAMAGE` nodes (78 arena `.sbx` files; **0/39** vehicle chassis `.sbx` files contain `H_DAMAGE`) + Chase-camera reticle suppression (`0x10154070..0x10154132`, `0x100c63e0`) |
| **P2** (Polish & completeness) | **3** | **1.** Real WebSocket `Ping`/`Pong` RTT replacing hardcoded `0`/`18`/`22` ms scoreboard pings (`modes.rs:212, 272`, `mp.rs:120-260`); **2.** `Traffic_Light` (`aastplt1.stf`, 29 instances in `m05.msa`) 36-second N/S vs E/W signal cycle (`15.0 s` Green / `3.0 s` Yellow / `15.0 s` Red / `3.0 s` Yellow, `0x100b9124..0x100bacfb`); **3.** `wpnicon2.bmp` bitmap `MPH` & `RPM x100` HUD captions (`0x10152e70..0x10152fdc`, exact pixel rects in `128x128` atlas) replacing plain font text in `crates/i82-ui/src/lib.rs:1532, 2006` |

> **Important Retail Corrections Verified in This Audit (Avoid False Assumptions in Wave 12):**
> - **`H_DAMAGE` on vehicles**: Exhaustive scan of all **39 vehicle chassis `.sbx` files** referenced by `*.cdf` in `i82.zfs` confirms **0 of 39** contain an `H_DAMAGE` node. All **78** `H_DAMAGE` nodes in `i82.zfs` belong to arena structures (`35` `a_*.sbx`: `a_mlgwl1..4`, `a_vctlr1`, `aaeptwr1`, `aaebrdg1`, etc.) and highway signs (`43` `s_*.sbx`/`sd*.sbx`). Retail renders progressive vehicle damage via **`paintdmg.tga`** (`0x1006b828`) composited over the chassis paint, **`vp_wndsh.tga`** (`0x100be054`) on the cockpit windshield, and **`frm-H_HULK`** (`0x10068645`) on destruction.
> - **`Data/VO/antrav*.wav` provenance & codec**: All **38** files (`antrav00..18.wav` + `antrav20..38.wav`; `antrav19.wav` does not exist) are referenced solely by **`a01.slc`** (00–18) and **`a02.slc`** (20–38) — the single-player Arena 01 & Arena 02 scripts — NOT by `i82sim.unpacked.dll` multiplayer code (`mbrawl.slc`/`mpotat.slc` use `an103v*`/`gntauv*`/`gnskyv*`/`gncopv*`). Critically, all 38 WAVs use **Microsoft IMA ADPCM (`wFormatTag = 17 / 0x0011`)**, which browsers cannot decode via native `AudioContext.decodeAudioData`.
> - **`wlarfirb.wav`**: Shipped in `wav.zfs` alongside `wlarfira.wav` and `wlarfirc.wav`, while `i82sim.unpacked.dll` explicitly loads `wlarfira.wav` (`0x101b1988`, target-point orbital telegraph) and `wlarfirc.wav` (`0x101b19d0`, beam impact/detonation).

---

## Domain 1: Physics Deep Pass 3 (`crates/i82-sim/src/vehicle.rs`, `world.rs`)

### [P0-P3-1] Missing True 2-Stage RK2 Pose/Quaternion Integration Between Pass 1 and Pass 2
- **Retail Evidence**:
  - `i82sim.unpacked.dll` (`Vehicle_Object::UpdatePhysics` `0x10062d02..0x10062ea9`):
    1. **Pass 1 forces** (`0x10062d02..0x10062e06`): accumulates 4 wheel spring + drive forces (`0x100645b0`), gravity (`0x10102f70`), and 8 chassis corner springs (`0x100648e0`).
    2. **Pass 1 RK2 integration** (`0x10062e7a -> 0x10100cd0 RigidBody::IntegratePass1 -> 0x10105c20 -> [this+0x28]`):
       - Integrator selector `0x101057b0` sets default mode `1` to `[+0x28] = 0x10105890` (2-stage RK2) and `[+0x2c] = 0x10105970` (zero-base Pass 2 RK2) (mode `0` = Euler `0x10105820`, mode `2` = RK4 `0x10105a40`).
       - `0x10105890(dt)` evaluates `k1 = deriv(y)` (`call [eax+0x8]`), forms `y_tmp[i] = y[i] + dt * k1[i]` across the full 13-float rigid-body state (`pos[3], quat[4], P[3], L[3]`), evaluates `k2 = deriv(y_tmp)`, and commits **`y[i] += dt * k2[i]`**, then normalizes `quat` (`0x10100d45..0x10100dd6`) and clamps `|omega| <= 5.0 rad/s` (`ds:0x10230890 = 25.0`, `0x10100e04`)!
    3. **Pass 2 forces** (`0x10062e85 -> 0x10064490 -> 0x10064700` x4 wheels): evaluates lateral cornering, braking, rolling resistance, and aero drag using the **post-Pass-1 updated `pos`, `quat`, `vel`, and `omega`**.
    4. **Pass 2 RK2 integration** (`0x10062ea4 -> 0x10101170 RigidBody::IntegratePass2 -> 0x10105c40 -> [this+0x2c] = 0x10105970`):
       - `0x10105970(dt)` evaluates `k1 = deriv(y)`, computes `y_tmp[i] = dt * k1[i]` (delta-only velocity/momentum step so Pass 2 friction does not double-integrate Pass 1 position), evaluates `k2 = deriv(y_tmp)`, and commits `y[i] += dt * k2[i]`, followed by `quat` renormalization (`0x101011e5..0x1010127c`).
- **Current Implementation Gap**:
  - `crates/i82-sim/src/vehicle.rs:1012-1135`: After Pass 1, lines 1019-1025 only advance `v.velocity` and `v.angular_velocity` via single-step explicit Euler (`v0 + a1 * dt`) while leaving `v.position` and `v.rotation` frozen during Pass 2, then applies a single combined midpoint step at lines 1126-1135. Because `v.rotation` is not advanced with `w1` before Pass 2, wheel contact velocities (`vel_body_p2`, `omega_body_p2`) and gyroscopic coupling `omega x (I * omega)` are evaluated in the stale pre-Pass-1 frame, causing subtle pitch/roll overshoot on fast ramp launches and high-yaw spinouts.
- **Wave 12 Implementation Spec**:
  1. Extract a small `struct RigidState { cg: Vec3, rot: Quat, vel: Vec3, ang_mom_world: Vec3 }` and `fn eval_deriv(s: &RigidState, force: Vec3, torque_world: Vec3, inv_mass: f32, inv_i_body: Vec3) -> RigidDeriv` in `crates/i82-sim/src/vehicle.rs` (incorporating world-space inertia tensor `I_inv_world = R * diag(inv_i_body) * R^T` so gyroscopic precession matches `RigidBody::Deriv`).
  2. **Pass 1 (`0x10105890`)**: after accumulating `force_pass1` and `torque_pass1_world`, run the 2-stage RK2 step (`y_tmp = y + dt * k1`, `k2 = deriv(y_tmp)`, `y = y + dt * k2`, normalize `rot`, clamp `|omega| <= 5.0`), updating `v.position`, `v.rotation`, `v.velocity`, and `v.angular_velocity` **before** Pass 2.
  3. **Pass 2 (`0x10105970`)**: recompute `rot_mat = Mat3::from_quat(v.rotation)` and evaluate Pass 2 wheel lateral/brake/roll/drag forces, then apply the delta-only 2-stage velocity/momentum RK2 (`0x10105970` — zero position/quat re-advancement, integrating only `vel`/`ang_mom` delta plus `quat` renormalization and `|omega| <= 5.0` clamp).

### [P0-P3-2] Discrete 2.5%-Bucket / 25%-Roll Internal Component Damage & Exact LUTs
- **Retail Evidence**:
  - `i82sim.unpacked.dll` (`ApplyDamage` `'VHCL'` branch `0x100793a2..0x100794b4`):
    - After armor absorbs what it can (`0x10079358..0x100793a0`), the overflow damages internal HP (`[mgr+0x1cc]` / max `[mgr+0x1d8]`).
    - Computes integer basis-points before & after internal damage: `bp = (int)((internal * 100.0 / max_internal) * 100.0)` (`0..10000`, `0x100793a5..0x100793f9`).
    - Divides by **`0xfa` (`250` basis points = exact `2.5%` internal HP buckets)** at `0x1007937f`, `0x100793ff..0x10079422`: `buckets = (before_bp / 250) - (after_bp / 250)`.
    - For each crossed bucket (`0..buckets`, `0x1007942d..0x100794b2`), rolls `(rand() & 0xffff) / 32768.0 * 100.0 < 25.0` (**exact `25%` chance**, `ds:0x1022dad8 = 25.0` at `0x10079469`).
    - On hit, picks a random component `idx = floor((rand() & 0xffff) / 32768.0 * num_components)` (`0x10079476..0x100794a1`) and calls `DamageComponent(idx, 1)` (`0x1006d920..0x1006d9d6`), which decrements that component's discrete integer tier (`[mgr + idx*0x1c + 4] ^ 0xecafdeef`) by `1` (clamping at `0`); if the chosen component is already at `0`, it wraps around `(idx + 1) % num_components` to hit the next undamaged component!
  - Exact discrete tier lookup tables in `.data` (`0x1026d5d0..0x1026d628`):
    - **Engine power scale (`0x1026d5d0`, 5 tiers `0..=4`, xref `0x1007d06f`, `0x1007d347`)**: `[0.0, 0.20, 0.60, 0.85, 1.00]`.
    - **Suspension / handling scale (`0x1026d5e4`, 6 tiers `0..=5`)**: `[0.0, 0.40, 0.65, 0.80, 0.90, 1.00]`.
    - **Transmission max gear (`0x1026d5fc`, 6 tiers `0..=5`, enforced at `0x1007ce30..0x1007ce6f`)**: `[0, 1, 2, 3, 4, 4]` (tier `0` caps to gear 1 at `0x1007ce62`, tier `1` -> gear 2, tier `2` -> gear 3, tier `>=3` -> gear 4).
    - **Brakes force scale (`0x1026d618`, 5 tiers `0..=4`, xref `0x1005ff2c`)**: `[0.0, 0.25, 0.50, 0.75, 1.00]`.
- **Current Implementation Gap**:
  - `crates/i82-sim/src/vehicle.rs:384-396`: `InternalDamage::apply_damage` adds continuous float `amount / 2500.0` to `seed % 4` on **every** hit (even 5-damage scrapes!), causing deterministic, non-bucketed drift.
  - `crates/i82-sim/src/vehicle.rs:692-720`: Uses approximate hand-tuned thresholds (`1.0 / 0.75 / 0.45 / 0.0` for engine; `1.0 / 0.72 / 0.40 / 0.0` for brakes) instead of the exact 5-tier retail LUTs `[0.0, 0.20, 0.60, 0.85, 1.00]` and `[0.0, 0.25, 0.50, 0.75, 1.00]`, and `wheel_blown` only triggers at `suspension > 0.72` instead of discrete wheel/suspension hits.
- **Wave 12 Implementation Spec**:
  1. Replace continuous damage accumulation in `InternalDamage` (`crates/i82-sim/src/vehicle.rs:376-402`) with discrete integer tiers (`engine_tier: u8` `0..=4`, `trans_tier: u8` `0..=4`, `susp_tier: u8` `0..=5`, `brakes_tier: u8` `0..=4`) while exposing normalized `f32` fractions (`1.0 - tier / max_tier`) for HUD/UI compatibility.
  2. In `VehicleState::apply_damage` (`vehicle.rs:536-565`), compute `before_bucket = ((self.internal * 10000.0 / self.spec.max_internal) as i32) / 250` and `after_bucket` after subtracting overflow; for each crossed bucket, run a deterministic LCG roll (`< 0.25`) to pick a component index (including wrap-around if already at tier `0`, matching `0x1006d9b9`) and decrement its tier by `1` (emitting a component-damage sound cue via `component_damage_wav`).
  3. Index the exact retail LUTs in `step_vehicle`: `ENGINE_TIER_LUT = [0.0, 0.20, 0.60, 0.85, 1.00]`, `BRAKE_TIER_LUT = [0.0, 0.25, 0.50, 0.75, 1.00]`, `SUSP_TIER_LUT = [0.0, 0.40, 0.65, 0.80, 0.90, 1.00]`, `TRANS_MAX_GEAR = [1, 2, 3, 4, 4]`.

### [P1-P3-3] Missing Longitudinal Wheelspin Skid Latch (`0x100cbeb0`)
- **Retail Evidence**:
  - `i82sim.unpacked.dll` (`Wheel::UpdateSkidLatch` `0x100cbeb0..0x100cc00d`, called for all 4 wheels at `0x10067d11..0x10067d5d`):
    - Front wheels (`+0x804`, `+0x808`) pass `wheel_rpm = 0.0`; rear drive wheels (`+0x80c`, `+0x810`) pass engine-coupled `drive_wheel_rpm` (`0x1007d490`).
    - If wheel is airborne (`[this+0x180] != 0`): clears `skid_latch` (`[this+0x19a] = 0`).
    - Else if not yet skidding (`[this+0x199] == 0`): computes local wheel contact velocity (`0x100cc7a0`: `[+0x224] = v_loc_x`, `[+0x22c] = v_loc_z`, `[+0x230] = r_wheel`):
      - If `|v_loc_x| > 5.0` (`ds:0x10230028 = 5.0`, `ds:0x1023002c = -5.0`): sets `skidding = 1` AND `skid_latch = 1`.
      - Else if `skid_latch != 0`:
        - If `wheel_rpm == 0.0`: clears `skid_latch = 0`.
        - Else computes tangential tire surface speed `v_wheel = wheel_rpm * (1/30) * PI * r_wheel` (`ds:0x10230030 = 0.0333333`, `ds:0x10230034 = 3.14159`, `0x100cbf71..0x100cbf89`).
        - If **`v_wheel * v_loc_z < 0.0`** (wheels spinning opposite to ground velocity — e.g. reverse burnout / rock-back!) OR **`|v_wheel| - |v_loc_z| > 5.0` m/s** (`0x100cbfbb..0x100cbff4`): latches BOTH `skidding = 1` and `skid_latch = 1`; otherwise clears `skid_latch = 0`.
- **Current Implementation Gap**:
  - `crates/i82-sim/src/vehicle.rs:1084-1091`: Has no `wheel_skid_latch: [bool; 4]` state and never compares driven `v_wheel` against `v_loc_z`. Rear tires drop out of skid state as soon as `req_drive <= f_active_long`, preventing authentic sustained burnout drifts and reverse-spin skidding.
- **Wave 12 Implementation Spec**:
  1. Add `pub wheel_skid_latch: [bool; 4]` to `VehicleState` (`vehicle.rs:420`), cleared on spawn/reset and whenever a wheel is airborne.
  2. After Pass 2 wheel velocity computation (`vehicle.rs:1080`), compute `drive_wheel_rpm = if total_gear_ratio > 0.0 { (v.rpm - IDLE_RPM).max(0.0) / total_gear_ratio * (if v.gear < 0 { -1.0 } else { 1.0 }) } else { 0.0 }` for rear wheels (`0.0` for fronts), then run the exact `0x100cbeb0` check (`|v_loc_x| > 5.0`, or if latched: `v_wheel * v_loc_z < 0.0` or `|v_wheel| - |v_loc_z| > 5.0`).

### [P1-P3-4] Analog vs Keyboard Steering Ramp (`0x100fd44c`)
- **Retail Evidence**:
  - `i82sim.unpacked.dll` (`CInputBinding::update` `0x100fd44c..0x100fd697`):
    - Checks input device type `[ebp-0xc]` (`0x100fd44c..0x100fd461`): if `dev_type == 3 || dev_type == 5` (analog joystick / wheel / mouse axis), assigns **`axis = raw_input` directly** with **zero ramp and zero 0.3 snap**.
    - Only for digital keyboard bindings (`dev_type != 3 && dev_type != 5`):
      - `raw > 0.75` (`ds:0x10230708 = 0.75`): `axis = (axis + 2.0 * dt).clamp(0.3, 1.0)` (`0x100fd4e4..0x100fd536`, immediate `0.3` floor snap!).
      - `raw < -0.75` (`ds:0x10230724 = -0.75`): `axis = (axis - 2.0 * dt).clamp(-1.0, -0.3)` (`0x100fd584..0x100fd5d6`).
      - Deadzone (`|raw| <= 0.75`): returns toward `0.0` at `4.0 * dt` (`ds:0x10230730 = 4.0`, `0x100fd610..0x100fd697`).
- **Current Implementation Gap**:
  - `crates/i82-sim/src/vehicle.rs:365-374, 647-661`: `VehicleInput` has no `steer_is_analog: bool` flag, and `step_vehicle` unconditionally forces the keyboard `0.3` snap + `2.0/s` ramp on ALL inputs whenever `|raw_steer| > 0.05`. This breaks analog gamepad sticks (which get laggy ramp instead of 1:1 steering) AND causes AI bot micro-steering (`0.06..0.75`) to stutter around the `0.3` jump threshold.
- **Wave 12 Implementation Spec**:
  1. Add `#[serde(default)] pub steer_is_analog: bool` to `VehicleInput` (`crates/i82-sim/src/vehicle.rs:365`).
  2. Set `steer_is_analog = true` for bot AI inputs (`crates/i82-sim/src/modes.rs`) and gamepad/mouse-steer inputs (`crates/i82-client/src/lib.rs`, `web/app.js`), and `false` for keyboard `A`/`D`/`Left`/`Right`.
  3. In `step_vehicle` (`vehicle.rs:647`), if `input.steer_is_analog`, assign `v.steer_axis = raw_steer` directly; otherwise use the exact retail thresholds (`raw_steer > 0.75` -> `(v.steer_axis + 2.0 * dt).clamp(0.3, 1.0)`, `raw_steer < -0.75` -> `(v.steer_axis - 2.0 * dt).clamp(-1.0, -0.3)`, else recenter at `4.0 * dt`).

### [P1-P3-5] Static `t14bnk01.vdf` Bunker Emplacements Ignored in `m01` / `m12`
- **Retail Evidence**:
  - `i82.zfs`: `t14bnk01.vdf` declares `Bunker_Object` with `Chassis = aaebnkr1.cdf` (`AAEBNKR1.six` -> `aaebnkr1.sbx`, `armor = 15000`, `internal = 10000`, `Weight = 5200`, `Light_Machine_Gun` + `Rocket_Launcher`).
  - `m01.msa` (Area 49) and `m12.msa` (Area 49 Extended) each place **10** `t14bnk01.vdf` bunkers (`aaebnkr1.sbx` has `H_LOD1`, `H_HULK`, `H_CHUNK`, `H_POV`, `H_POV1`, `H_POV2`, `aaturbn1.bmp`).
- **Current Implementation Gap**:
  - `crates/i82-sim/src/world.rs:344`: `if !file_low.ends_with(".stf") { continue; }` skips every `.vdf` placement in `.msa`.
  - `crates/i82-render/src/scene.rs:236`: Only spawns `.vdf` placements when `cfg.spawn_static_vehicles` is enabled (disabled during live sim), so all 10 Area 49 bunkers in `m01` and `m12` are completely invisible AND non-collidable!
- **Wave 12 Implementation Spec**:
  1. In `crates/i82-sim/src/world.rs::from_arena` (before line 344), when `file_low.ends_with(".vdf")` and `parse_vdf` returns `VehicleObjectKind::Bunker` (e.g. `t14bnk01.vdf`), load its `.cdf` chassis `.sbx` (`aaebnkr1.sbx`), register its `H_LOD1` mesh into `mesh_colliders` AND register a weapon-destructible `BreakableProp` (`weapon_only: true`, `hp: 25000.0`, `explodes: true`, `sound: "btowfall.wav"`).
  2. In `crates/i82-render/src/scene.rs:236`, spawn `Bunker_Object` `.vdf` placements unconditionally (independent of `cfg.spawn_static_vehicles`) tagged with `ArenaPropVisual { prop_id }` so they render intact in `m01`/`m12` and swap to `H_HULK` + chunks when destroyed.

---

## Domain 2: Signature Weapon & Special Visual/Audio Fidelity (`crates/i82-sim/src/weapons.rs`, `crates/i82-client/src/lib.rs`)

### [P0-W2-1] `Cutting_Laser` (`glaser.wdf`, `glasert.wdf`) Fires Finite Slow Bolts Instead of Rechargeable 5 s Continuous Beam
- **Retail Evidence**:
  - `glaser.wdf` / `glasert.wdf`: `Max_Ammo: 5 //number of seconds of charge`, `Fire_Rate: .5 //max_ammo x fire_rate = # of seconds to recharge`, `Bullet_Velocity: 1500`, `Max_Range: 500`, `Damages: 4800 //damage per second`, `Geometry_File: glaser.six`.
  - `i82sim.unpacked.dll`:
    - Constructor (`0x101a40e4..0x101a41f3`): scales `max_charge = Max_Ammo * 40.0` (`ds:0x102334f8 = 40.0` -> `200.0` units), sets `wcutlase.wav` (`0x101a41da`) as the looping beam audio.
    - Update (`0x101a4430..0x101a5268`): while firing, drains charge at `40.0 * dt` (exact `5.0 s` continuous duration) and performs an instant raycast beam up to `Max_Range` (`500 m`) dealing `4800 * dt` DPS (mitigated by `Reflect_Shield`). When trigger is released, recharges automatically back to `max_charge` over `Max_Ammo * Fire_Rate = 2.5 s` (`80.0 units/s`).
    - Beam FX constructor (`0x101b28e5..0x101b2a92`): loads **`tfx_lasr.tga`** (`0x10279c60` beam ribbon), **`lfhlaser.tga`** (`0x102797ec` muzzle/impact flare halo), and **`lffred.tga`** (`0x1027980c` red flash), rendered as a 20-segment (`0x14`) continuous beam strip (`0x101b2a8e`).
- **Current Implementation Gap**:
  - `crates/i82-sim/src/weapons.rs:192-200, 630-643`: Converts `Max_Ammo = 5` into `50` finite discrete shots that **never recharge**, and fires slow `420 m/s` bolt projectiles (`life = 0.25..1.4 s`) instead of a `500 m` instant hitscan beam.
  - `crates/i82-client/src/lib.rs:2645, 4083`: `"lfhlaser.tga"` is preloaded in the WASM list (`lib.rs:4083`) but **zero** code ever loads or renders `lfhlaser.tga`, `tfx_lasr.tga`, or `lffred.tga` — laser bolts draw as a plain untextured `vfx.laser_beam_mesh` cylinder.
- **Wave 12 Implementation Spec**:
  1. In `crates/i82-sim/src/weapons.rs`, add `pub charge_secs: f32` / `pub max_charge_secs: f32` (or recharge `slot.ammo` up to `slot.max_ammo` at `2.0 / s` = `20 ticks/s` when not firing `WeaponClass::Laser`), and add `ActiveBeam { owner_id, start, end, hit_pos, class, ttl }` to `SimSession`.
  2. On `WeaponClass::Laser` fire tick, perform an immediate raycast against terrain, static colliders, breakables, and enemy vehicles up to `500.0 m`, apply `4800.0 * dt` damage directly to the first hit (respecting `reflect_shield` `0.35x` deflection), emit `wcutlase.wav` looping cue, and publish the `ActiveBeam` segment `[muzzle, hit_pos]`.
  3. In `crates/i82-client/src/lib.rs`, load `tfx_lasr.tga`, `lfhlaser.tga`, and `lffred.tga` (also add `tfx_lasr.tga` and `lffred.tga` to the WASM preload list at `lib.rs:4083`) and render active laser beams as an additive ribbon (`tfx_lasr.tga`) spanning `start..end` with `lfhlaser.tga` + `lffred.tga` additive flare billboards at muzzle and hit point.

### [P0-W2-2] `L.A.R.S. Up-link` (`guplink.wdf`) Missing 2.0 s Telegraph, `lars_wav.tga` / `tfx_lars.tga` Visuals, and Multi-Stage Audio
- **Retail Evidence**:
  - `guplink.wdf`: `Max_Ammo: 5`, `Bullet_Velocity: 15000`, `Max_Range: 1600`, `Fire_Rate: .15`, `Damages: 70000`, `Geometry_File: guplink.six`.
  - `i82sim.unpacked.dll`:
    - Constructor (`0x101b18b0..0x101b1a05`): loads **`wlarfira.wav`** (`0x10279c44`, `[+0x23c]`) and **`wlarfirc.wav`** (`0x10279c34`, `[+0x240]`); `wav.zfs` also ships **`wlarfirb.wav`**.
    - Strike targeting (`0x101b1e6c..0x101b2070`): computes **2.0 s target lead** `strike_pos = target.pos + target.vel * (2.0 - delay)` (`ds:0x10233e90 = 2.0` at `0x101b1e92`), raycasts vertically from `y + 1000.0` (`ds:0x10233e94 = 1000.0` at `0x101b1ff1`), clamps `y >= water_level`, plays **`wlarfira.wav`** at `strike_pos` (`0x101b2045..0x101b206b`), and spawns the orbital strike effect.
    - Visuals (`0x1019a6be..0x1019a855` & `0x1018a835..0x1018a900`):
      - Ground telegraph & expanding wave ring: **`lars_wav.tga`** (`0x10279920`, `radius = 75.0 m` `0x42960000`, `32` segments `0x20`, duration `1.333 s` `0x3faaaaab`, vertical scale `20.0` `0x41a00000`), paired with **`shockwav.tga`** (`0x1027971c` at `0x1019a830`).
      - Sky-to-ground orbital beam column: **`tfx_lars.tga`** (`0x102796c4`, 12 vertical ribbon segments `0xc` at `0x1018a89c`).
- **Current Implementation Gap**:
  - `crates/i82-sim/src/weapons.rs:645-666`: Drops a single bolt from `gy + 120 m` at `-480 m/s` (detonating in `0.25 s` with zero warning/lead), plays only `wlarfira.wav`, and uses `vfx.laser_beam_mesh` (`lib.rs:2646`).
  - `crates/i82-client/src/lib.rs:4084, 4211`: `"lars_wav.tga"` is preloaded (`lib.rs:4084`) but NEVER rendered; `tfx_lars.tga`, `shockwav.tga`, `wlarfirb.wav`, and `wlarfirc.wav` are neither preloaded nor used.
- **Wave 12 Implementation Spec**:
  1. Add `PendingOrbitalStrike { id, owner_id, position: Vec3, timer: f32, phase: u8, damage: f32, radius: f32 }` to `SimSession` (`crates/i82-sim/src/weapons.rs`).
  2. On `WeaponClass::OrbitalUplink` fire: compute lead target `tgt.position + tgt.velocity * 2.0` (or `shooter.position + aim_dir * 95.0` if unlocked), sample ground/water height, spawn `PendingOrbitalStrike` with `timer = 2.0`, and emit `wlarfira.wav` (telegraph charge).
  3. At `timer <= 0.65 s` (phase 1 -> 2): emit `wlarfirb.wav` (orbital lock/beam descent) and render the full-height `tfx_lars.tga` sky-to-ground column; at `timer <= 0.0`: emit `wlarfirc.wav` + `Explosion { radius: 22.0 }`, apply `70_000` splash damage (with `reflect_shield` `0.35x`), and expand the `lars_wav.tga` + `shockwav.tga` ground shockwave ring (`1.333 s`).
  4. Preload `tfx_lars.tga`, `shockwav.tga`, `wlarfirb.wav`, and `wlarfirc.wav` in `crates/i82-client/src/lib.rs:4080-4250`.

### [P1-W2-3] `Paint_Sprayer` (`gdpspray.wdf`) & `Karpoon` (`gchipkpo`/`ghakarpo`/`gmakarpo`) Gameplay, Visual & Audio Gaps
- **Retail Evidence**:
  - **`Paint_Sprayer` (`gdpspray.wdf`, `0x101b3d20..0x101b43a0`)**: `Max_Ammo: 14 //seconds`, `Damages: 0`, drains continuous charge at `40.0 * dt` (`ds:0x102340c8 = 40.0` at `0x101b4362`), loops **`wpaispla.wav`** (`0x10279c8c` at `0x101b3d73`), and sprays a continuous rear particle cloud using **`pfxpaint.tga`** (`0x1027972c`, xrefs `0x10187490`/`0x1018da36`).
  - **All 3 Karpoons (`0x101a2ed6`, `0x101aefc4`, `0x101b5374`)**:
    - Play **`Wkarhit.wav`** on impact.
    - **CHIP (`gchipkpo.wdf`, `0x101a2e80..0x101a2fc5`)**: **`Damages: 0`**, plays **`chiphiss.wav`** (`0x101a2efb`) + **`cough.wav`** (`0x101a2f39`), renders **`chipgas.tga`** (`0x101a2fc1`) + **`tfx_chip.tga`** (`0x101874e0`) green toxic gas cloud around victim cabin.
    - **HaVIK (`ghakarpo.wdf`, `0x101aef70..0x101aff2e`)**: `Damages: 500`, plays **`wkarhav2.wav`** (`0x101aefe9`), renders **`tfx_havik.tga`** (`0x10187508`) + **`havik_fx.tga`** (`0x101aff2e`) electrical arc overlay on stalled vehicle.
    - **MaGMA (`gmakarpo.wdf`, `0x101b5320..0x101b53b2`, `0x1018b2f2`)**: `Damages: 500`, attaches **`a_magma.sbx`** (`"a_magma.six"` -> `frm-H_TOTAL`) to the victim car, plays **`Wkarhit.wav`** + **`magping.wav`**, and is countered by `Electro_Shielding` (`surge_shield`).
- **Current Implementation Gap**:
  - **0-damage WDF bug (`crates/i82-sim/src/weapons.rs:248-252`)**: `damage: if wdf.damages > 0.0 { wdf.damages } else { 400.0 }` turns retail `Damages: 0` weapons (`gchipkpo.wdf` CHIP Karpoon and `gdpspray.wdf` Paint Sprayer) into `400`-damage attacks!
  - **Paint Sprayer (`weapons.rs:221, 598-611`, `lib.rs:2650`)**: Fires 1 discrete bullet every `4.0 s` (`fire_rate = 0.25`) instead of a continuous `14 s` spray stream (`10 Hz` cloud puffs); plays `wpaidrop.wav` instead of looping `wpaispla.wav`; renders paint projectiles as `slug_mesh` bullets instead of `pfxpaint.tga` clouds.
  - **Karpoon visuals & audio (`weapons.rs:932-959`, `lib.rs:4081-4086`)**:
    - `"a_magma.sbx"`, `"tfx_chip.tga"`, and `"tfx_havik.tga"` are preloaded at `lib.rs:4081-4086` but **NEVER rendered** anywhere in `crates/i82-client/src/lib.rs`!
    - `Wkarhit.wav`, `wkarhav2.wav`, `chiphiss.wav`, `cough.wav`, and `wpaispla.wav` have **0 hits** across the entire codebase!
    - `KarpoonMagma` (`weapons.rs:932-938`) does not check `veh.spec.shields.surge_shield`.
- **Wave 12 Implementation Spec**:
  1. Fix `weapons.rs:248`: preserve `0.0` damage for `WeaponClass::KarpoonChip`, `WeaponClass::DropperPaint`, `WeaponClass::DropperOil`, specials, and shields.
  2. Treat `WeaponClass::DropperPaint` like `WeaponClass::Flame` in `WeaponSlot::from_wdf` (`max_ammo = 14 * 10 = 140`, `fire_rate = 10.0`, `firing_sound = "wpaispla.wav"` added to `is_looping_weapon_wav` in `i82-audio/src/lib.rs:106`), spawning rear paint cloud particles (`pfxpaint.tga`) that blind trailing cars for `5.0 s`.
  3. Add `SimEvent::KarpoonAttached { target_id, class, position }` on CHIP/HaVIK/MaGMA hit (with `surge_shield` guard on MaGMA), play `Wkarhit.wav` + class loop/one-shot (`chiphiss.wav` + `cough.wav` / `wkarhav2.wav` / `magping.wav`), attach `a_magma.sbx` onto vehicles with `magma_beacon_timer > 0.0`, emit `tfx_havik.tga`/`havik_fx.tga` electric arcs while `stall_timer > 0.0`, and emit `tfx_chip.tga`/`chipgas.tga` gas cloud on CHIP hit.
  4. Preload `pfxpaint.tga`, `chipgas.tga`, `havik_fx.tga`, `wpaispla.wav`, `wkarhit.wav`, `wkarhav2.wav`, `chiphiss.wav`, and `cough.wav` in `crates/i82-client/src/lib.rs:4080-4250`.

---

## Domain 3: Multiplayer Modes, 4-Team CTT, Announcer VO & Shell Staging (`crates/i82-sim/src/modes.rs`, `crates/i82-server/src/mp.rs`, `web/`)

### [P0-M3-1] 4-Team Capture The Trout (`m02.msa` `a_ctfba1..4.stf`) Collapsed to Team 1 & Wrong Dropped-Trout Auto-Return Timer
- **Retail Evidence**:
  - `m02.msa` (4-team Capture The Trout arena) places all 4 bases with `Team: 0` in the `.msa` header, distinguishing teams by filename suffix:
    - `a_ctfba1.stf` `(1053.50, 9.96, 705.23)` -> Team 1 (Blue)
    - `a_ctfba2.stf` `(1024.98, 11.50, 1834.01)` -> Team 2 (Red)
    - `a_ctfba3.stf` `(1439.73, 16.25, 1247.66)` -> Team 3 (Gold)
    - `a_ctfba4.stf` `(639.68, 13.50, 1376.82)` -> Team 4 (Grey)
  - `i82.zfs` ships all 4 base STFs (`a_ctfba1..4.stf`) and all 4 team trout flags (`a_ctffg1..4.stf`), and `simtext.txt` lines 14–17 & 37–40 define all 4 teams (`Blue team`, `Red team`, `Gold team`, `Grey team`).
  - **Dropped-trout auto-return timer**: `i82sim.unpacked.dll` (`CTFGame::Update` `0x100433dd..0x10043403`) compares `now - flag->drop_time >= 30.0` (**`f64(0x1022cab8) = 30.0` seconds** at `0x100433e6`) before auto-returning a dropped trout to its home base!
- **Current Implementation Gap**:
  - `crates/i82-sim/src/world.rs:332-342`:
    ```rust
    if file_low.contains("ctfba") {
        let team = if file_low.contains("ctfba2") || placement.team == 2 { 2 } else { 1 };
    ```
    Collapses `a_ctfba3.stf` and `a_ctfba4.stf` into **Team 1 (Blue)**, creating 3 Blue bases and 0 Gold/Grey bases in `m02`!
  - `crates/i82-sim/src/modes.rs:326` sets `trout.dropped_timer = 12.0`, while `modes.rs:413` sets `trout.dropped_timer = 10.0` — contradicting both each other and retail's **`30.0 s`** (`0x100433e6`)!
  - `crates/i82-ui/src/lib.rs:2427-2428`: Only defines `RadarBlipKind::TroutBlue` and `RadarBlipKind::TroutRed` (no `TroutGold` / `TroutGrey` radar blips), and there is no HUD countdown indicator when a trout is dropped on the ground.
  - `crates/i82-client/src/lib.rs:620-640`: Verify `TroutVisual` spawns for all teams `1..=4` (using `a_ctffg1..4.sbx` or tinted team trout models) rather than only teams `1..=2`.
- **Wave 12 Implementation Spec**:
  1. In `crates/i82-sim/src/world.rs:332-342`, map `ctfba1` -> `1`, `ctfba2` -> `2`, `ctfba3` -> `3`, `ctfba4` -> `4` (falling back to `placement.team` if `1..=4`, else `1`), and ensure bot team assignment in `crates/i82-sim/src/lib.rs` distributes bots across `world.trout_zones.len().clamp(2, 4)` teams on 4-base maps like `m02`.
  2. Standardize `const TROUT_AUTO_RETURN_SECS: f32 = 30.0;` across both `modes.rs:326` (`record_kill`) and `modes.rs:413` (`step_ctt`).
  3. Add `RadarBlipKind::TroutGold` (`Color::srgb(1.0, 0.82, 0.18)`) and `RadarBlipKind::TroutGrey` (`Color::srgb(0.75, 0.78, 0.82)`) in `crates/i82-ui/src/lib.rs:2427`, spawn `TroutVisual` for every `trout.team` present in `sim.mode_runtime.trouts`, and surface dropped-trout countdown (`"Gold trout returns in 24s"`) in the mode banner / HUD.

### [P1-M3-2] `editgame.ldl` Weapon/Component Restrictions (`restrict0..9`), `Max_Value`, and `Max_Weight` Unimplemented
- **Retail Evidence**:
  - `i82.zfs:editgame.ldl` (lines 332–528) and `i82.zfs:strings.ldl` (lines 1434–1555, 1787–1835), plus `i82sim.unpacked.dll` (`"Max_Value"` `0x1026e2c8`, `"Max_Weight"` `0x1026e2bc`):
    - **`Max_Value`** (`maxvalueswitch` + `maxvaluetextfield`, 6-digit dollar cap): rejects any vehicle whose total chassis + upgrades + weapons/specials/shields price exceeds `max_value` (`"Your vehicle is valued at %s - The limit is %s."`).
    - **`Max_Weight` (`maxweight1..5`)**: 5 chassis weight classes (`No Limit`, `Small Chassis`, `Medium Chassis`, `Large Chassis`, `Motorcycles`).
    - **10 Restriction Bitflags (`restrict0..9`)**:
      - `restrict0`: `No Weapons`
      - `restrict1`: `No Specials`
      - `restrict2`: `No Armor Mounts` (`garmor.wdf`)
      - `restrict3`: `No Shielding` (`gsh*.wdf`)
      - `restrict4`: `No Slug Throwers` (Machine Guns + Cannons)
      - `restrict5`: `No Flamethrowers or Mortars`
      - `restrict6`: `No Energy Weapons` (Cutting Laser + L.A.R.S. Up-link)
      - `restrict7`: `No Rockets or Missiles`
      - `restrict8`: `No Bumpers` (Structo Bumper + Carbide Cutters)
      - `restrict9`: `No Droppers` (Oil, Fire, Mine, Paint Sprayer)
- **Current Implementation Gap**:
  - Zero occurrences of `max_value`, `max_weight`, or `restrict0..9` across `crates/i82-server/src/mp.rs`, `crates/i82-sim/`, `web/app.js`, `web/garage.js`, and `web/index.html`. Hosts cannot configure room caps or banned weapon categories, and clients can bring $90k L.A.R.S. builds into any lobby.
- **Wave 12 Implementation Spec**:
  1. Add `#[derive(Default, Clone, Serialize, Deserialize)] pub struct RoomRules { pub max_value: Option<u32>, pub max_weight_class: u8, pub restrict_mask: u16 }` to `crates/i82-server/src/mp.rs` (`Join`, `Welcome`, `RoomSummary`), defaulting to unrestricted (`None`, `0`, `0`) for full backwards compatibility.
  2. Add a pure validator `validate_vdf_against_rules(vdf, cdf, catalog, rules) -> Result<(), Vec<String>>` in `crates/i82-sim/src/weapons.rs` (using the exact 10 `restrict0..9` mappings from `strings.ldl:1491-1552`) and enforce it server-side on `Join`/`State` custom VDF submission (returning `ServerPacket::Error` with the violation list) and client-side in `web/app.js` / `web/garage.js`.
  3. Add the collapsible `Restrictions` panel (`Max $ Value`, `Max Weight` dropdown `0..=4`, and `restrict0..9` checkboxes) to the Host Game modal in `web/index.html` and display active room restrictions in the lobby list in `web/app.js`.

### [P1-M3-3] Announcer VO (`Data/VO/antrav00..38.wav`) & IMA ADPCM Audio Decoding
- **Retail Evidence**:
  - `.game-data/i82/Data/VO/` contains **589** WAV files including **38** `antrav*.wav` files (`antrav00..18.wav` + `antrav20..38.wav`, sizes `10 KB..498 KB`), plus `an001..an118*` (434), `gntauv*` (48), `gnskyv*` (19), `ep*` (18).
  - Cross-archive scan of `i82sim.unpacked.dll`, `I82ShellDll.dll`, and all 1,547 files in `i82.zfs` proves:
    - `antrav00..18.wav` are referenced in **`a01.slc`** (Arena 01 script) and `antrav20..38.wav` in **`a02.slc`** (Arena 02 script) — Travis / arena announcer commentary clips!
    - `mbrawl.slc` and `mpotat.slc` reference `an103v06/07/17/18.wav`, `gnskyv15/27.wav`, `gntauv61..65/89/90/96.wav`, `gncopv00..02.wav`.
    - **Critical Codec Blocker**: All 38 `antrav*.wav` files use **IMA ADPCM (`wFormatTag = 17 / 0x0011`)** (`wave.open` fails with `unknown format: 17`), NOT uncompressed PCM (`wFormatTag = 1`).
- **Current Implementation Gap**:
  - `crates/i82-audio/src/lib.rs:176-198`: `mode_announcement_wav` only maps banners to 4 generic SFX from `wav.zfs` (`bcheerup.wav`, `ckalarm1.wav`, `magping.wav`, `sirenon.wav`) and never plays any `Data/VO/` announcer clips.
  - `crates/i82-vfs/src/provider.rs` / `crates/i82-server/src/lib.rs` / `web/app.js`: Even if `Data/VO/antrav*.wav` is fetched, browsers (`WebAudio decodeAudioData`) reject IMA ADPCM format tag `17` unless transcoded to PCM16 WAV on serve or decoded in Rust/JS!
- **Wave 12 Implementation Spec**:
  1. Add a lightweight ~70-line **IMA ADPCM (`0x0011`) -> PCM16 (`0x0001`) decoder** in `crates/i82-audio` (and/or server `/api/asset` WAV pass-through for `Data/VO/*.wav`) so both native Bevy/rodio and WASM WebAudio play `Data/VO/*.wav` cleanly with zero external dependencies.
  2. Audit/audition `antrav00..38.wav` via PCM transcode (or inspect `a01.slc`/`a02.slc` trigger blocks) to map verified announcer voice lines onto MP match-start, trout-captured/scored, kill-streak, hot-potato-boom, and victory events in `crates/i82-audio/src/lib.rs::mode_announcement_wav` (with a toggleable VO channel volume and fallback to `bcheerup.wav`/`sirenon.wav` if `Data/VO/` is absent).

### [P2-M3-4] Real WebSocket `Ping`/`Pong` RTT Replacing Synthetic `18`/`22` ms Scoreboard Pings
- **Retail Evidence**:
  - Retail `score.ldl` / TAB scoreboard displays live per-peer network latency in milliseconds (`Ping` column).
- **Current Implementation Gap**:
  - `crates/i82-sim/src/modes.rs:212, 272`: Hardcodes `ping_ms: if v.is_player { 0 } else { 18 }` (and `22` in `ensure_score_row`).
  - `crates/i82-server/src/mp.rs:120-260`: `ClientPacket` and `ServerPacket` have **zero** `Ping`/`Pong` message variants; `PeerPose` carries no `ping_ms` field.
- **Wave 12 Implementation Spec**:
  1. Add `ClientPacket::Ping { client_ts_ms: u64 }` and `ServerPacket::Pong { client_ts_ms: u64, peer_pings: Vec<(u32, u32)> }` (plus `#[serde(default)] pub ping_ms: u32` on `PeerPose` and `ClientPacket::State` or updated directly on server when client reports/echoes RTT) in `crates/i82-server/src/mp.rs`.
  2. In `web/app.js`, send `{ type: "ping", client_ts_ms: performance.now() | 0 }` every `2.0 s` over the active room WebSocket, compute EMA RTT on `pong`, report it to the WASM client bridge (`set_peer_pings`), and write live `ping_ms` into `sim.mode_runtime.scores` (keeping `0` ms for local bots / solo play).

---

## Domain 4: Cockpit (`cvpitdef.sbx`), HUD & Visual Polish (`crates/i82-ui`, `crates/i82-render`, `crates/i82-client`)

### [P0-C4-1] `cvpitdef.sbx` `H_camera` Eye Placement Mismatch & Unhidden Exterior Chassis Roof in Interior Mode
- **Retail Evidence**:
  - Direct inspection of `cvpitdef.sbx` (`i82-inspect model .game-data/i82 cvpitdef.sbx`):
    - Node `[3] H_camera` (under `[2] P_VPIT`) defines the exact cockpit eye & look target:
      - **`[8] Position`**: `world = (0.59, 1.82, 0.41)`
      - **`[7] Interest`**: `world = (0.61, 2.23, 2.24)`
    - Dashboard gauges sit at `y = 1.53..2.05`, `z = 0.63..1.20` (`G_alacid..G_alradar` at `y = 2.05, z = 0.63`; `G_dabrake`/`G_daengine` at `y = 1.53, z = 1.20`; `G_ARROW`/`G_dammeter` at `y = 1.61, z = 1.20`).
  - Vehicle chassis (`colightn.sbx`): `[2] H_VPITHANDLE` is at `(0.00, 0.00, -0.21)`, while `[6] H_POV` is at `(0.42, 1.28, 0.08)`.
  - Thus in vehicle-local space, `H_VPITHANDLE + H_camera/Position` is **`(0.59, 1.82, 0.20)`** — NOT `H_POV`!
  - In retail Interior (cockpit) view, the player vehicle's exterior body (`H_LOD1`) is hidden so only the cockpit `cvpitdef.sbx` (and forward hood/weapons if mounted) are visible from inside the windshield.
- **Current Implementation Gap**:
  - `crates/i82-render/src/model.rs:1133-1158`: Spawns `cvpitdef.sbx` at `H_VPITHANDLE` (`(0.00, 0.00, -0.21)`) but never extracts `H_camera/Position` or `H_camera/Interest`, and never tags the exterior `H_LOD1` body mesh separately from `VehicleCockpitVpit`.
  - `crates/i82-client/src/lib.rs:1234-1246, 1297-1309`: Places `CameraMode::Interior` eye at `(pov_local.x, pov_local.y + 0.14, pov_local.z + 0.72)` = `(0.42, 1.42, 0.80)` — **`0.40 m` below and `0.60 m` ahead of `H_camera/Position`**, clipping directly into the dashboard/steering wheel and cutting off the lower gauges!
  - `crates/i82-client/src/lib.rs:3186-3200`: Toggles `VehicleCockpitVpit` visibility on in `CameraMode::Interior`, **without hiding the player vehicle's exterior `H_LOD1` body**, so the exterior roof and A-pillars clip right across the cockpit windshield!
- **Wave 12 Implementation Spec**:
  1. In `crates/i82-render/src/model.rs:1133-1158`, read `vpit_model.find_node("Position")` and `vpit_model.find_node("Interest")` (children of `H_camera`), combine them with `vpit_tf` (`H_VPITHANDLE`), and store `pub cockpit_eye_local: Vec3` and `pub cockpit_look_local: Vec3` on a `VehicleCockpitPose` component (or `VehiclePhysicsSpec`).
  2. Tag the exterior `H_LOD1` body subtree with `VehicleExteriorBody { vehicle_id }` (keeping `VehicleWeaponTurret` and `VehicleCockpitVpit` outside it).
  3. In `crates/i82-client/src/lib.rs:1234-1246` & `1297-1309`, drive `CameraMode::Interior` directly from `vpit_tf * H_camera/Position` looking along `(Interest - Position).normalize()` (with level horizon clamping so `Interest` pitch doesn't point skyward).
  4. In `crates/i82-client/src/lib.rs:3186-3200`, when `show_vpit` is true, set `Visibility::Hidden` on the local player's `VehicleExteriorBody` (restoring `Visibility::Inherited` in Chase/Hood/Cinematic/OnFoot modes).

### [P1-C4-2] Vehicle Surface Damage (`paintdmg.tga` / `vp_wndsh.tga`), Structure `H_DAMAGE`, and Chase-Camera Reticle Suppression
- **Retail Evidence**:
  - **Vehicle progressive damage (`i82sim.unpacked.dll`)**:
    - **0 of 39** vehicle chassis `.sbx` files have `H_DAMAGE` nodes; instead, retail composites **`paintdmg.tga`** (`0x1026d068`, xref `0x1006b828 -> 0x1017ee80`) onto the vehicle body texture as armor/internal drops, and composites **`vp_wndsh.tga`** (`0x1026f71c`, xref `0x100be054 -> 0x1017ecf0`, alpha/crack level `[this+0x508]` `0..256`) onto the `cvpitdef.sbx` windshield!
    - **78** arena structures & signs (`35` `a_*.sbx` including `a_mlgwl1..4.sbx`, `a_vctlr1.sbx`, `aaeptwr1.sbx`, `aaebrdg1.sbx`, plus `43` `s_*.sbx`/`sd*.sbx`) DO contain `H_DAMAGE` nodes for damaged structure geometry.
  - **Chase-camera reticle suppression (`i82sim.unpacked.dll` `Reticle::Draw` `0x10154070..0x10154132`)**:
    - Calls `CameraManager::IsFirstPerson()` (`0x100c63e0` at `0x10154088`). When `false` (**Chase / external camera**), it jumps straight to `0x10154132` — **never drawing `reticle.tga`** — and only draws the 4-corner target bracket (`t_rect3.tga` / `lockgraf.tga`) if a target is selected (`[this+0x24] != 0`)!
    - Even in First-Person (`IsFirstPerson() == true`), for vehicles (non-`PEDO`), it hides `reticle.tga` whenever `|look_yaw| >= 0.05 rad` (`ds:0x10231990 = 0.05` at `0x10154105`).
- **Current Implementation Gap**:
  - `crates/i82-render/src/model.rs:65`: Unconditionally skips `H_DAMAGE` nodes on arena structures (`|| has_anc("H_DAMAGE")`), and neither `paintdmg.tga` nor `vp_wndsh.tga` damage compositing is wired in `crates/i82-render` or `crates/i82-client`.
  - `crates/i82-ui/src/lib.rs:2214-2225`: Renders `HudImageRole::Reticle` (`reticle.tga`) unconditionally in Chase camera even when no target is locked! (`HudSnapshot` does not even carry `is_chase_camera: bool` or `camera_mode`).
- **Wave 12 Implementation Spec**:
  1. **Chase Reticle (`crates/i82-ui/src/lib.rs:2214`, `crates/i82-client/src/lib.rs`)**: Add `pub first_person_cam: bool` to `HudSnapshot` (`true` for `CameraMode::Interior | CameraMode::Hood`, or `OnFoot` first-person). In `HudImageRole::Reticle`, set `node.display = if snap.first_person_cam || snap.lock_state.locked { Display::Flex } else { Display::None }` so unlocked Chase camera has a clean retail viewport.
  2. **Vehicle `paintdmg.tga` & `vp_wndsh.tga`**: When a vehicle's `condition_fraction()` crosses `< 0.70` / `< 0.40`, blend `paintdmg.tga` scorch/bullet overlay onto a per-vehicle cloned body texture (or darken/tint `base_color` + apply cracked `vp_wndsh.tga` opacity on the cockpit windshield material in `cvpitdef.sbx`).
  3. **Structure `H_DAMAGE`**: For destructible arena structures (`aaeptwr1`, `a_vctlr1`), spawn their `H_DAMAGE` subtree hidden and toggle it visible when structure `hp < 0.5 * max_hp`.

### [P2-C4-3] `Traffic_Light` (`aastplt1.stf`, 29 Poles in `m05.msa`) 36 s Signal Cycle
- **Retail Evidence**:
  - `i82sim.unpacked.dll`:
    - `Traffic_Light` (`0x100b9124`, vtable `0x1022f6e8`, `aastplt1.stf` -> `aastplt1.sbx` x29 in `m05.msa`) spawns **6 lens flares** per pole (`lfhhead.tga` `0x1026cd20` + `lffwhite.tga` `0x1026cd10`) anchored on `null1..null3` (`0x100b9222..0x100b96e8`), toggled in pairs via `Traffic_Light::SetSignalState(int state)` (`0x100ba280`: `0` = Green, `1` = Yellow, `2` = Red).
    - Global `TrafficLightManager` (`0x102e1794`, ctor `0x100ba360`, update `0x100ba780..0x100bacfb`) drives an exact **36.0 s** 4-phase cycle across orthogonal N/S vs E/W intersections:
      - **`15.0 s`** (`0x41700000` at `0x100ba3aa`, `0x100ba81c`, `0x100ba838`) Green / Red
      - **`3.0 s`** (`0x40400000` at `0x100ba7e4`, `0x100ba800`) Yellow / Red
      - **`15.0 s`** Red / Green
      - **`3.0 s`** Red / Yellow
- **Current Implementation Gap**:
  - `crates/i82-formats/src/ascii/stf.rs:160` parses `ObjectClass::TrafficLight`, but `crates/i82-render/src/scene.rs` and `crates/i82-client/src/lib.rs` have **0** runtime handling — all 29 Las Vegas Strip traffic lights in `m05.msa` remain permanently dark/static.
- **Wave 12 Implementation Spec**:
  1. In `crates/i82-render/src/scene.rs`, when spawning `ObjectClass::TrafficLight`, attach 3 emissive lens billboards (`lfhhead.tga` additive quad at the `null1..null3` / top housing offsets) tagged with `TrafficLightVisual { axis_ns: bool, phase_slot: u8 }` (`axis_ns = fwd.z.abs() >= fwd.x.abs()`).
  2. In `crates/i82-client/src/lib.rs`, step `t = sim.sim_time % 36.0` to compute N/S state (`0..15` Green, `15..18` Yellow, `18..36` Red) and E/W state (`0..18` Red, `18..33` Green, `33..36` Yellow), toggling the 3 lens visibilities (`Green #22ff44`, `Yellow #ffcf22`, `Red #ff2222`).

### [P2-C4-4] `wpnicon2.bmp` Bitmap `MPH` & `RPM x100` HUD Captions
- **Retail Evidence**:
  - `bmp.zfs:wpnicon2.bmp` (`128x128`, 24bpp) contains the retail bitmap captions used by the HUD analog gauge class (`i82sim.unpacked.dll` `0x10152410..0x10152fdc`).
  - Exact UV rects hardcoded in `0x10152e70..0x10152fdc` (drawn at `0x10152c3b..0x10152e5e` with tint `0xffa0a0a0`):
    - **`MPH`** (gauge type 3, `[+0x40..0x5c]`): `u = [0.5078125, 0.7265625]` (`x = 65..93`, `28 px`), `v = [0.7890625, 0.875]` (`y = 101..112`, `11 px`).
    - **`RPM`** (gauge type 4, `[+0x60..0x7c]`): `u = [0.5078125, 0.6875]` (`x = 65..88`, `23 px`), `v = [0.90625, 0.984375]` (`y = 116..126`, `10 px`).
    - **`x100`** (gauge type 4, `[+0x80..0x9c]`): `u = [0.7109375, 0.90625]` (`x = 91..116`, `25 px`), `v = [0.90625, 0.984375]` (`y = 116..126`, `10 px`).
- **Current Implementation Gap**:
  - `crates/i82-ui/src/lib.rs:266-285` already loads `wpnicon2.bmp` for weapon icons, but lines `1532` and `2006` draw plain Bevy font `Text::new("MPH")` / `"RPM x100"` labels instead of cropping the authentic retail captions from `wpnicon2.bmp`.
- **Wave 12 Implementation Spec**:
  1. In `crates/i82-ui/src/lib.rs:266-285`, crop three alpha-keyed `Handle<Image>` sub-textures out of `wpnicon2.bmp` using the exact DLL pixel rects `(65, 101, 28, 11)` (`mph_caption`), `(65, 116, 23, 10)` (`rpm_caption`), and `(91, 116, 25, 10)` (`x100_caption`) (note BMP bottom-up row order vs top-down decoded `RgbaImage` — verify Y polarity when cropping!).
  2. Replace the `"MPH"` / `"RPM x100"` text nodes on the right/left gauge dials (`crates/i82-ui/src/lib.rs:1532, 2006`) with `ImageNode` widgets tinted `Color::srgba(0.63, 0.63, 0.63, 0.92)` (`0xffa0a0a0`) matching `0x10152c9e`.

---

## Suggested Wave 12 Parallel Execution Tracks

| Track | Scope & Files | Parity Items |
|---|---|---|
| **Track A (Sim Physics & World)** | `crates/i82-sim/src/vehicle.rs`, `crates/i82-sim/src/world.rs` | `P0-P3-1` (2-stage RK2 Pass 1/Pass 2), `P0-P3-2` (2.5%-bucket/25%-roll discrete component damage + exact LUTs), `P1-P3-3` (longitudinal wheelspin skid latch), `P1-P3-4` (analog vs keyboard steering), `P1-P3-5` (`t14bnk01.vdf` bunkers), `P0-M3-1` (`world.rs` `a_ctfba1..4` team parsing) |
| **Track B (Signature Weapons & Audio)** | `crates/i82-sim/src/weapons.rs`, `crates/i82-audio/src/lib.rs`, `crates/i82-client/src/lib.rs` (weapon VFX/audio) | `P0-W2-1` (Cutting Laser rechargeable 5 s hitscan beam + `tfx_lasr`/`lfhlaser`/`lffred`), `P0-W2-2` (LARS 2.0 s telegraph + `lars_wav`/`tfx_lars`/`shockwav` + `wlarfira/b/c`), `P1-W2-3` (Paint Sprayer continuous cloud + `wpaispla`/`pfxpaint`, Karpoon `0`-dmg fix, `a_magma`/`tfx_chip`/`tfx_havik` + `Wkarhit`/`wkarhav2`/`chiphiss`/`cough`), `P1-M3-3` (IMA ADPCM decoder + `Data/VO/` announcer VO) |
| **Track C (Multiplayer, CTT & Shell)** | `crates/i82-sim/src/modes.rs`, `crates/i82-server/src/mp.rs`, `web/app.js`, `web/garage.js`, `web/index.html` | `P0-M3-1` (4-team CTT + `30.0 s` auto-return timer), `P1-M3-2` (`editgame.ldl` `restrict0..9`, `Max_Value`, `Max_Weight` validation & UI), `P2-M3-4` (real WebSocket `Ping`/`Pong` RTT) |
| **Track D (Cockpit, HUD & Visual Polish)** | `crates/i82-render/src/model.rs`, `crates/i82-render/src/scene.rs`, `crates/i82-ui/src/lib.rs`, `crates/i82-client/src/lib.rs` (camera/cockpit/lights) | `P0-C4-1` (`cvpitdef.sbx` `H_camera` eye + hide exterior roof), `P1-C4-2` (Chase reticle suppression + `paintdmg.tga`/`vp_wndsh.tga`/structure `H_DAMAGE`), `P2-C4-3` (`Traffic_Light` 36 s cycle), `P2-C4-4` (`wpnicon2.bmp` `MPH`/`RPM x100` captions) |
