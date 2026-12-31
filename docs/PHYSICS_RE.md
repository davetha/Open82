# Interstate '82 Vehicle Physics Reverse-Engineering (`i82sim.unpacked.dll`)

Extracted directly from `.game-data/re/i82sim.unpacked.dll` (PE image base `0x10000000`) and all 39 `.cdf` / `.def` / `.msa` definitions in `i82.zfs`.

## 1. Architecture & Tick Rate
- **Tick rate (`0x10054fe0`)**: `dt = 1.0 / 40.0` (`0.025 s`, 40 Hz fixed step).
  - **Correction (Wave 227, measured on the retail build under Wine)**: the simulation actually steps every 4-5 ms (12 ms at most), so the "40 Hz tick" wording below is wrong. The port steps every 12.5 ms.
  - The player tire gain (grip x 12, uncapped) is stable at 4-5 ms but flips sign every tick at 12.5 ms. The port therefore limits each tire's force to what stops its slip within one tick; cornering then matches a 4 ms reference run (yaw rate 0.264 vs 0.264, lateral 7.10 vs 7.13 m/s^2).
- **Gravity (`0x1026c860`)**: `19.6 m/s^2` (`2.0 * 9.8`; `Gravity_Scale` in `.msa` divides by `9.8` at `0x100726da`).
- **Simulation structure (`Vehicle::UpdatePhysics` around `0x10062780..0x10062efa`)**:
  - True **6-DOF Rigid Body** (`this + 0x1e4`): position, orientation matrix, linear velocity, angular velocity, mass (`Weight * 0.45359237 kg`), inertia tensor.
  - **4 independent Wheel raycast objects** (`this + 0x804, 0x808` front left/right; `0x80c, 0x810` rear left/right): Rear-Wheel Drive (`drive_force = 0` on fronts; `drive_force = engine_drive - engine_brake` and `handbrake` on rears).
  - **8 Chassis Bounding-Box Spring Bumpers** (`this + 0x5c8`, `0x100563b0` & `0x100648e0`): 8 body corners with `k = 1.22 * 19.6 * mass` and `c = 3.0 * sqrt(mass * k)` so roof/bumpers/belly bounce realistically off terrain, ramps, and walls (hard velocity reflection with `0.2` restitution if penetration exceeds `2.0 m`).

## 2. Engine, Gears & Torque (`0x1007c980..0x1007d7d1`)
- **6-slot transmission (`0x1022dd28[0..5]`)**:
  - `0` Reverse: `2.60 * rear_differential[trans_tier]`
  - `1` Neutral: `0.0`
  - `2` 1st: `2.52 * rear_differential[trans_tier]`
  - `3` 2nd: `1.88 * rear_differential[trans_tier]`
  - `4` 3rd: `1.46 * rear_differential[trans_tier]`
  - `5` 4th: `1.00 * rear_differential[trans_tier]`
- **Power conversion (`0x1007ca90`)**: `P_watts = engine_power[engine_tier] * 746.0` (XOR-obfuscated in memory with `0xecafdeef`).
- **Torque/Power Curve (`0x1007d550`)**:
  - Reverse (`gear == 0`): if `rpm > 3500`, `P = P_watts - (rpm - 3500)^2 * (P_watts / 2_250_000)`.
  - Forward: if `rpm > 5000` (or burnout active), `P = P_watts * (1.0 - 5e-10 * (rpm - 5000)^3)` (doubled drop coefficient below 5000 during burnout), clamped `>= 0`.
- **Rear-wheel drive force (`0x1007d680`)**:
  - `F_drive = 0.0005 * throttle * mult * P * (gear_ratio * rear_diff)`
  - `mult`: `4.0` (Reverse); with Burnout: `10.0` (1st gear, `throttle > 0.8`), `1.0` otherwise (`0x1007d6a6..0x1007d6d1`); without Burnout: `8.0` (1st gear, `throttle > 0.5`), `2.0` (2nd/3rd/4th gear).
- **Engine braking & redline (`0x1007d730`, verified under Wine)**:
  - `ds:0x1022ddb8 = 128451760.0f` (`1.28e8`), so retail has zero coasting or redline engine braking; deceleration off-throttle is pure aerodynamic + rolling drag.
- **RPM smoothing (`0x1007cef0..0x1007cfb8`)**:
  - Idle `1050 RPM` (`0x44834000`), throttle target `1050 + 3950 * throttle` (low speed `< 550`) or `1050 + 5450 * throttle`, smoothed toward target at `4 * dt`.

## 3. Wheel Suspension & Slope Traction Cutoff (`0x100cc610..0x100ccc70`)
- **Spring-damper (`0x100cc682..0x100cc786`)**:
  - `v_comp = (compression - prev_compression) / dt`
  - `F_spring = k_wheel * compression + c_wheel * v_comp`
  - If `F_spring <= 0`: wheel is airborne (`F_spring = 0`).
  - Bump stop (`0x100cc74a`): if `compression + rest_offset >= max_travel`, `F_spring *= 2.0`.
- **30-degree slope traction cutoff (`0x100ccbc6..0x100ccbe5`)**:
  - Constant `0x40eece54 = 7.4626865 = 1.0 / (1.0 - cos(30 deg))`.
  - `slope_factor = max(0.0, 1.0 - 7.4626865 * (1.0 - surface_normal.y))`
  - On any slope steeper than **30 degrees** (`normal.y <= 0.866`), wheel traction drops linearly to **zero** — vehicles cannot climb steep walls or cliffs.

## 4. Tire Friction Circle, Braking & Rolling Resistance (`0x10064700`, `0x100cccf0..0x100cd078`)
- **Effective normal force (`0x100ccc70`)**: `N_eff = F_spring * msa_surface.friction`
- **Grip vs. Skid (`0x100ccdf4..0x100cce32`)**:
  - `F_grip = N_eff * tire_friction[susp_tier]`
  - `F_active = skidding ? (N_eff * tire_skid_friction[susp_tier]) : F_grip`
- **Lateral cornering force (`0x10064717`, `0x100cce32`)**:
  - `F_lat = clamp(-F_grip * cornering_stiffness * v_wheel_local_x, -F_active, +F_active)`
  - `cornering_stiffness = 12.0` (`0x41400000`) for player vehicle, `1.0` for AI.
- **Braking (`0x100ccd5c`)**:
  - `F_brake = clamp(-brake_input * brakes_force[brake_tier] * 0.3 * v_wheel_local_z, -brakes_force, +brakes_force)`, clamped by `Wheel::ClampTractionForce`.
- **Combined friction circle (`0x100cce88..0x100cced8`)**:
  - If `F_lat^2 + F_brake^2 > F_active^2`, rescale `(F_lat, F_brake)` to magnitude `F_active`.
- **Rolling resistance (`0x100ccf7a..0x100cd075`)**:
  - Subtracts `msa_surface.rolling_resistance * wheel_drag_scale * v_wheel_horiz` (`x20` when damaged/off-surface).
- **3D Force & Torque application (`0x100645b0`, `0x10064700`)**:
  - Each wheel applies `(F_lat, F_spring, F_drive + F_brake)` in world space at `r = wheel_pos - cg_pos`, accumulating `torque += r.cross(F)` (with `r.y` zeroed when anti-roll/stabilizer flag `0x138` is active).

## 5. Aerodynamic Drag (`0x10064490`)
- **`F_drag = -coef_drag[engine_tier] * |v| * v`** (in Newtons, applied directly to the rigid body).
- This directly explains the wide per-chassis `.cdf` `coef_drag` range across all 39 vehicles:
  - Sports/muscle cars (`cifiarel.cdf`, `colightn.cdf`): `0.0 .. 10.0`
  - Vans/wagons (`ccvann.cdf`, `cfwagonn.cdf`): `15.9 .. 50.0`
  - Heavy buses/trucks (`cxbusn.cdf`, `cmcargon.cdf`, `cxmilkn.cdf`): `235.2 .. 300.2`
  - Golf cart (`cxgolfct.cdf`): `960.0 .. 200.0`
  - Mine drill (`cxmindrl.cdf`): `2150.0 .. 2070.0`

## 6. Per-Vehicle & Per-Surface Data Files in `i82.zfs`
- **39 `.cdf` files**: per-chassis `Weight`, `armor`, `internal`, 4-tier `engine_power`, 4-tier `coef_drag`, 4-tier `rear_differential`, 3-tier `brakes_force`, 3-tier `tire_friction`, `tire_skid_friction`, `springs`, `cg_offset`, audio WAVs, paints, and `.sbx` geometry (whose `H_WHEELS` nodes give exact per-car wheelbase & track width and `H_LOD1` gives exact body extents).
- **4 `.def` chassis-class files** (`cftsml00.def`, `cftmed00.def`, `cftlrg00.def`, `cftbus00.def`): V-Net Garage weapon grid layouts (`FrontSpace`, `RoofSpace`, `IntSpace1..3`, `RearSpace1..2`) and Engine/Transmission/Suspension/Brakes upgrade names & costs.
- **`carlist.def`**: 33 stock vehicles grouped into `Small_Car`, `Medium_Car`, `Large_Car`, `Other_Car`.
- **`.msa` `Surface_Data`**: per-arena tile `Friction`, `Rolling_Resistance`, `Roughness`, `Damage`.
- **`sfcaudio.def` & `entaudio.def`**: per-surface rolling, skid, footstep, impact, and weapon-hit WAV tables across all 8 surface types.

---

## 7. Steering, Digital Ramp & Front Wheel Turning (`0x100fd370`, `0x1005f8a6..0x1005fbe1`, `0x10067e80`, `0x100cb280`)

### 7.1 Keyboard Digital-to-Analog Ramp (`CInputBinding::update`, `0x100fd370..0x100fd6d2`)
Steering is registered at `0x100f7b9a` as an `ANALOG` (`type = 3`) paired binding (`"Steer Left"` / `"Steer Right"`).
- **Analog joystick/mouse (`device_type == 3 || device_type == 5`, `0x100fd44c..0x100fd461`)**: `axis_val = raw_axis` directly (`[-1, +1]`).
- **Digital keyboard keys (`0x100fd466..0x100fd697`)**: combines `raw = left_key - right_key`:
  - **Turn-in (`raw > 0.75`, `0x100fd49b..0x100fd536`)**:
    - `axis_val = min(1.0, axis_val + 2.0 * dt)` (`0x10230718 = 2.0f`)
    - Instant minimum kick (`0x100fd519..0x100fd536`): `if axis_val < 0.3 { axis_val = 0.3 }` (`0x10230720 = 0.3f`, `0x3e99999a`) -> `0.35 s` from tap to full lock.
  - **Opposite turn-in (`raw < -0.75`, `0x100fd53b..0x100fd5d6`)**:
    - `axis_val = max(-1.0, axis_val - 2.0 * dt)`
    - Instant counter-steer kick (`0x100fd5bc..0x100fd5d6`): `if axis_val > -0.3 { axis_val = -0.3 }` (`0x1023072c = -0.3f`, `0xbe99999a`).
  - **Return-to-center (`|raw| <= 0.75`, `0x100fd5db..0x100fd697`)**:
    - Moves linearly toward `0.0` at **`4.0 / s`** (`0x10230730 = 4.0f`), clamping at `0.0` (`0.25 s` from full lock to center).

### 7.2 Quadratic Response Curve & Engine-Off Scaling (`Vehicle::ProcessInput`, `0x1005fadc..0x1005fbe1`)
- Player path (`0x1005fb0c..0x1005fb3b`) calls `0x100f87b0(axis_val)` with deadzone `0.0` (`0x10230678`) and scale `1.0` (`0x1023067c`):
  - `steer_input = sign(axis_val) * axis_val^2` (AI path at `0x1005fb3d..0x1005fb6f` computes identical `|axis_val| * axis_val`).
- If `Vehicle+0x37c != 0` (disabled/countdown override, `0x1005fa00..0x1005fadc`): forces throttle to `-0.1` (`0xbdcccccd`) and scales steer by `0.2` before `0x100f87b0`.
- If engine is off, stalled, or in neutral (`[engine+0x64] == 0 || [engine+0x61] != 0 || [engine+0x68] == 0`, `0x1005fb75..0x1005fbe1`): `steer_input *= 0.2` (`0x1022d2a0`).

### 7.3 Speed-Sensitive Steering Falloff & `H_WHEELS` Wheel Turning (`0x10067e80..0x10067f7a`, `0x100cb280..0x100cb3cc`)
```c
// Vehicle::UpdateSteering(float dt) @ 0x10067e80
float v_fwd = dot(rigid_body.linear_vel, vehicle.forward);            // this+0x34
float speed_scale = max(0.1f, 1.0f - fabsf(v_fwd) * 0.0217f);         // 0x1022d3e0=0.0217, 0x1022d2a8=0.1
float steer_rad = 0.78539819f * this->steer_input * speed_scale;      // 0x1022d3e4 = pi/4 = 45 deg max

wheel_FL->SetSteerAndSpin(steer_rad, v_fwd, dt);                      // this+0x804 (WHLF)
wheel_FR->SetSteerAndSpin(steer_rad, v_fwd, dt);                      // this+0x808 (WHRF)
wheel_RL->SetSteerAndSpin(0.0f,      v_fwd, dt);                      // this+0x80c (WHLB)
wheel_RR->SetSteerAndSpin(0.0f,      v_fwd, dt);                      // this+0x810 (WHRB)
```
- **Speed falloff**: linear from `1.0` at `0 m/s` down to `0.10` (`4.5 deg` max lock) at `|v_fwd| >= 41.47 m/s` (`~92.8 mph`). Both front wheels receive identical `steer_rad` (no Ackermann split); rear wheels always receive `0.0`.
- **Wheel visual & local basis update (`Wheel::SetSteerAndSpin`, `0x100cb280..0x100cb3cc`)**:
  - Spin angle `this+0x1d4 += dt * v_fwd * inv_wheel_radius` (reset to `0` if `|angle| > 1608.4955 = 256 * 2*pi`, wrapped into `[0, 2*pi)`).
  - Builds local steer-only Y-rotation matrix `this+0x1dc` via `0x101040f0(steer_rad)`: row0 = `(cos, 0, -sin)`, row1 = `(0, 1, 0)`, row2 = `(sin, 0, cos)` (used by tire traction to rotate local wheel velocity and forces).
  - Builds visual 3x4 transform `this+0x1c` via `0x10103fb0(yaw=steer_rad, pitch=spin_angle, roll=0, pos=this+0x40)`.
- **Wheel node attachment (`Vehicle::AttachWheelMeshes`, `0x1005f030..0x1005f546`)**:
  - Looks up `"frm-H_WHEELS"` in the chassis `.sbx` (`0x1005f080`), then 4 named sub-hardpoints (`0x1005f171..0x1005f49a`):
    - `"WHLF"` -> `this+0x804` (flags `0x9` = FRONT|LEFT, mesh `"frm-H_LEFT"`)
    - `"WHRF"` -> `this+0x808` (flags `0x5` = FRONT|RIGHT, mesh `"frm-H_RIGHT"`)
    - `"WHLB"` -> `this+0x80c` (flags `0xa` = REAR|LEFT, mesh `"frm-H_LEFT"`)
    - `"WHRB"` -> `this+0x810` (flags `0x6` = REAR|RIGHT, mesh `"frm-H_RIGHT"`)

---

## 8. Wheel Suspension Init & Vehicle Mass/CG Setup (`0x1005e526`, `0x10058e80..0x10059269`, `0x100563b0..0x10056595`, `0x100caf00..0x100cb139`)

### 8.1 Mass, CG & Chassis Defaults
- **Mass (`0x1005e549`, `0x100591b8..0x100591e1`)**:
  - `mass_kg = max(100.0f, cdf.Weight * 0.454545f)` (`0x1022d2a4 = 0.454545f = 1 / 2.2`; minimum clamp `100.0 kg` at `0x100591d7`).
  - Note: `coef_drag[0..3]` is multiplied by `0.1f` on parse (`0x1005e645`, `0x1022d2a8 = 0.1f`), and `engine_power[0..3]` is only stored if tier-0 `>= 100.0` (`0x1005e58d`).
- **Center of Gravity (`0x10058e80..0x100590b2`)**:
  - `cg_local = 0.25 * (WHLF_pos + WHRF_pos + WHLB_pos + WHRB_pos)` (centroid of the 4 `H_WHEELS` hardpoint translations).
  - `cg_local.y = max(0.0f, cg_local.y + cdf.cg_offset[susp_tier])` (`this+0x58c[susp_tier]`, default `0.0`).
- **Default `.cdf` fallbacks (`Vehicle::ctor`, `0x10056900..0x10056aad`)**: `brakes_force = [1,1,1]`, `tire_friction = [2,2,2]`, `tire_skid_friction = [1,1,1]`, `springs = [1,1,1]`, `cg_offset = [0,0,0]`, `engine_power = [260,260,260,260]`, `coef_drag = [0,0,0,0]`, `rear_differential = [3.538,3.538,3.538,3.538]`.

### 8.2 Per-Wheel Suspension Parameters (`0x1005644a..0x1005655f`, `0x100caf00..0x100cb139`)
```c
// Vehicle::InitPhysics @ 0x1005644a -> Wheel::Init @ 0x100caf00 (called identically for all 4 wheels)
float g = 19.6f;                                                      // ds:0x1026c860
float wheel_static_load = 0.25f * mass_kg * g;                        // 0x1022d27c = 0.25
float spring_param      = 0.34f * cdf.springs[susp_tier];             // 0x1022d280 = 0.34
float brakes_torque     = 1000.0f * cdf.brakes_force[brake_tier];     // 0x1022d284 = 1000.0
float wheel_drag_scale  = 20.0f;                                      // 0x41a00000 (passed as arg5 -> wheel+0x238)

// Inside Wheel::Init(wheel_static_load, spring_param, tire_fric, tire_skid_fric, wheel_drag_scale, brakes_torque):
float wheel_radius      = wheel.local_mount_pos.y;                    // wheel+0x230 = H_WHEELS node Y (hub height)
float inv_wheel_radius  = 1.0f / wheel_radius;                        // wheel+0x234
float max_up_travel     = 0.2f * wheel_radius;                        // wheel+0x178 (bump-stop above nominal ride height)
float rest_droop        = -spring_param * wheel_radius;               // wheel+0x17c = -0.34 * springs[susp_tier] * R (negative!)
float brake_force_max   = brakes_torque * inv_wheel_radius;           // wheel+0x23c = (1000 * cdf.brakes_force) / R

float k_wheel = -wheel_static_load / rest_droop;                      // = (0.25 * mass * 19.6) / (0.34 * springs * R)
float c_wheel = 1.5f * sqrtf((wheel_static_load / g) * k_wheel);      // = 1.5 * sqrt(0.25 * mass * k_wheel)  [damping ratio zeta = 0.75]
```
- **No separate unsprung wheel mass**: there is no wheel rigid body; quarter-car sprung mass `m_q = 0.25 * mass_kg` sets `c_wheel`, while `20.0f` (`wheel+0x238`) is the rolling-resistance drag multiplier (`F_roll = -surface.rolling_resistance * 20.0 * v_horiz`, or `* 400.0` when the wheel is blown/damaged, `0x100ccf7a..0x100cd02a`).
- **Raycast & Compression Geometry (`Wheel::RaycastGround`, `0x100cc2b0..0x100cc602`)**:
  - `hub_world = vehicle_xform * local_mount`
  - `tire_bottom_nominal = hub_world - vehicle_up * wheel_radius` (`wheel+0x218`)
  - `full_droop_probe = tire_bottom_nominal + vehicle_up * rest_droop` (extends `R * (1.0 + 0.34 * springs)` below hub)
  - Queries `ground_y = TerrainAndSurfaceHeight(probe.x, probe.y, probe.z, &normal, &surface, true)` (`0x100de4c0`)
  - `compression = ground_y - probe.y`; if `< 0`, `airborne = true`, `compression = 0`
  - Visual hub offset from nominal: `delta_y = min(max_up_travel, rest_droop + compression)` in `[-0.34 * springs * R, +0.2 * R]`
  - Bump-stop trigger (`0x100cc72e..0x100cc786`): when `rest_droop + compression >= max_up_travel` (total compression `>= (0.2 + 0.34 * springs) * R`), `F_spring *= 2.0`.

---

## 9. Rigid-Body Inertia Tensor, Two-Pass Integrator, Stabilizer & Anti-Roll (`0x10100260..0x10101400`, `0x10064190..0x100648dc`, `0x100651c0`)

### 9.1 Dual Diagonal Inertia Tensors (`RigidBody::ctor`, `0x10100494..0x101006f8`)
From chassis mesh AABB half-extents `(hx, hy, hz) = 0.5 * (bbox_max - bbox_min)` (`0x10058b40..0x10058c2e`), `RigidBody::ctor` computes **two** diagonal body-space inertia tensors:
1. **Dynamic / Driving Inertia `I_dyn` (`+0x44..0x4c`, inverse at `+0x50..0x58`)** — used in ODE integration (`0x10100b0b`):
   - `I_dyn.x = (1/3) * m * (hy^2 + hz^2)` (exact solid cuboid `(1/12)*m*(H^2 + L^2)`)
   - `I_dyn.y = (1/3) * m * (hx^2 + hz^2)`
   - `I_dyn.z = (1/3) * m * (hx^2 + hy^2)`
2. **Collision / Impulse Inertia `I_col` (`+0x68..0x70`, inverse at `+0x74..0x7c`)** — rotated to world `I_world_inv` (`+0xb0`, `0x10101ba0..0x10101c9f`) and used for ALL collision impulses (`0x100a1da0`, `0x10102860`):
   - `I_col.x (pitch) = 2.0 * m * (hy^2 + hz^2) = 6.0 * I_dyn.x`
   - `I_col.y (yaw)   = (2/3) * m * (hx^2 + hz^2) = 2.0 * I_dyn.y`
   - `I_col.z (roll)  = 2.0 * m * (hx^2 + hy^2) = 6.0 * I_dyn.z`
   - Making pitch/roll impulses 6x stiffer than driving inertia and yaw 2x stiffer prevents car-on-car and wall hits from wildly flipping vehicles while still spinning them out naturally in yaw.
- Infinite-mass sentinel (`0x10100457`, `0x101005a9`): if `m >= 1e15`, sets `inv_I_dyn = inv_I_col = (0, 0, 0)`.

### 9.2 13-Float State Vector & Two-Pass RK2 Integrator (`0x101009f0..0x10101400`, `0x10105890..0x10105a34`)
- **State `y[0..12]`**: `p(0..2)` world pos, `v(3..5)` world linear vel, `omega_body(6..8)` body-frame angular vel, `q(9..12) = (w, x, y, z)` orientation quaternion.
- **Derivatives `f(y)` (`0x101009f0..0x10100c71`)**:
  - `dp/dt = v`
  - `dv/dt = F_active / m`
  - `d(omega_body)/dt = inv_I_dyn * tau_active` (no gyroscopic `omega x (I * omega)` term in ODE derivative)
  - `dq/dt = (1 - |q|^2) * q + 0.5 * quat_mul(q, (0, omega_body))` (built-in Baumgarte unit-norm stabilization)
- **Two-pass split per 40 Hz tick (`0x10062e60..0x10062ea9`)**:
  - **Pass 1 (`0x10100cd0` -> stepper `0x10105890`)**: integrates Buffer 1 (`+0xf8/+0x104`: suspension normal/drive forces, gravity, 8-corner bumper springs) via 2-stage full-step predictor: `y_tmp = y + dt * f1(y); y += dt * f1(y_tmp)`.
  - **Pass 2 (`0x10101170` -> stepper `0x10105970`)**: after `0x10064490` accumulates aerodynamic drag + tire traction/braking/rolling resistance into Buffer 2 (`+0xe0/+0xec`), integrates via `y_tmp = dt * f2(y); y += dt * f2(y_tmp)` (omitting `+ y` in `y_tmp` so Pass 2 does NOT double-add `v * dt` to `p`, contributing only `dt^2 * a2` to position and `dt * a2` to velocity).
- **Post-pass clamps (both passes, `0x10100dee..0x10100fa6` & `0x1010128e..0x101013fe`)**:
  - **Angular speed cap**: if `|omega_body|^2 >= 25.0`, rescales `|omega_body| = 5.0 rad/s` (`0x10230890 = 25.0`, `0x10230898 = 5.0`).
  - Re-normalizes `q`, rebuilds world rotation matrix from `q*`, updates `I_world_inv` (`+0xb0`) and `omega_world` (`+0xa4`).
- **No blanket linear/angular exponential damping**: all linear/angular slowdown comes physically from aero drag (`0x10064490`), tire rolling resistance (`0x100ccf7a`), roof scrape friction (`0x10064bc0`), collision speed cap (`0x100651c0`), and player yaw stabilizer (`0x10064190`).

### 9.3 Anti-Roll Flag `0x138`, Collision Speed Cap & Player Yaw Stabilizer
- **Anti-roll flag `0x138` (`0x10064649..0x10064674` & `0x10064828..0x1006485a`)**:
  - Both `ApplyWheelSuspensionForce` (`0x100645b0`) and `ApplyWheelTractionForce` (`0x10064700`) check `this->ai_controller != NULL && this->ai_controller->is_active (+0x138) != 0`.
  - When active (AI-driven cars), **`r.y = 0.0`** in `r = wheel_pos_local - cg_local` before `tau = r x F`, preventing lateral cornering forces from rolling/flipping AI vehicles. (Player cars keep full `r.y`, enabling realistic body roll and rollovers.)
  - Also in `0x10064780..0x1006479b`: when engine is off/neutral/stalled, passes static holding brake force `0.1 * mass` to `Wheel::ComputeTractionForce`.
- **Collision Speed Cap (`0x100651c0..0x10065276`, called at `0x10062ebf`)**:
  - Runs ONLY when `0x100607f0` detected chassis-corner penetration (`pen > 0.0`).
  - If `new_speed > 2.0` AND `new_speed > prev_speed` (pre-step speed), rescales velocity vector to **`0.8 * prev_speed`** (`v *= 0.8 * prev_speed / new_speed`), preventing bumper springs from catapulting a car faster than impact speed.
- **Player High-Speed Yaw Stabilizer (`0x10064190..0x1006436a`, called at `0x10062ed5`)**:
  - Player vehicle only (`this == g_player_vehicle`), active when `speed > 8.1 m/s` (`0x1022d328`) and all 4 wheels have flag `+0x19a != 0` (skid/handbrake contact flag set at `0x100cc65f`):
  ```c
  float w_target = 3.1415927f * this->steer_input;                    // 0x1022d32c = pi
  float t = clamp((speed - 8.1f) / 5.3f, 0.0f, 1.0f);                 // full at 13.4 m/s (0x1022d330)
  float w_goal = lerp(omega_body.y, w_target, t);
  float alpha = 1.0f * dt;
  float w_new = (alpha >= 0.95f || fabsf(w_goal - prev_omega.y) < 0.005)
                ? w_goal : prev_omega.y + alpha * (w_goal - prev_omega.y);
  if (fabsf(w_new - w_goal) < fabsf(omega_body.y - w_goal))           // only damp excess spin
      omega_body.y = w_new;
  ```
- Note: `0x10064370` (unreferenced dead helper in binary) computes `-500 * arg` downforce along vehicle up and `500 * speed * steer_input / dt` per grounded front wheel, with zero callers in `i82sim.unpacked.dll`.

---

## 10. Ramps, Terrain, Walls & Vehicle-vs-Vehicle Collisions (`0x100e1550..0x100e18c6`, `0x100607f0`, `0x100648e0..0x100650d7`, `0x100a1da0..0x100a2487`, `0x10102860`, `0x101cfb00..0x101d150e`)

### 10.1 Terrain + Driveable Ramps / Bridges (`TerrainCluster::GetHeight`, `0x100e0bf0..0x100e18c6`)
- Evaluates the heightfield triangle plane `y_terrain` and surface normal at `(x, z)`.
- If `check_structures == true` (passed as `1` by both wheel raycasts `0x100cc4be` and chassis corner probes `0x10060863`) and the terrain cluster contains structures (`+0x74 != NULL`):
  - Casts a vertical downward ray from `(x, query_y + 1.5, z)` to `(x, y_terrain - 1.5, z)` (`0x1023029c = 1.5f` step-up clearance — allows driving cleanly onto ramps AND underneath bridges more than `1.5 m` overhead).
  - Tests all active `'STRU'` objects with driveable flag `[obj+0x248] != 0` and all `'CTFB'` (CTF base/ramp) objects via AABB (`0x100eb670`) + polygon raycast (`0x100eba20`).
  - Takes the highest hit `hit_y > best_y` and adopts its polygon normal.

### 10.2 8-Corner Chassis Bounding Box vs. Terrain/Ramps (`0x100607f0`, `0x100648e0..0x100650d7`)
- **Collision OBB margins (`0x10058c2e..0x10058cc1`)**: chassis AABB is shrunk inward before creating the OBB (`0x101d7280`):
  - `min += (0.06 + Left_Offset, Bottom_Offset, 0.16 + Rear_Offset)`
  - `max -= (0.06 + Right_Offset, Top_Offset, 0.08 + Front_Offset)`
- **Active corners (`0x1006081c..0x10060841`)**: while alive (`(flags_0x19c & 0x20000000) == 0`), **only top corners `4..7` (roof/hood)** are probed against `TerrainAndSurfaceHeight`; corners `0..3` (underbody) are skipped because the 4 wheels support the underside. Once destroyed/wrecked (`flags & 0x20000000`), all 8 corners `0..7` are active.
- **Per-corner spring-damper (`0x100563ca..0x10056448`, `0x10064961..0x10064a20`)**:
  - `k = 1.22 * 19.6 * mass`, `c = 3.0 * sqrt(mass * k)`
  - `F_n = k * pen + c * (pen - prev_pen) / dt` (skipped if `F_n < 0`; on first contact frame `prev_pen = 0`).
- **Deep penetration hard reflection (`0x10064a2a..0x10064b55`)**:
  - If `pen >= 2.0 m` and `dot(v, n) < 0`: reflects velocity `v = 0.2 * (v - 2 * dot(v, n) * n)` (`0x1022d2a0 = 0.2f` restitution applied to entire reflected vector) and skips spring force.
- **Inverted / Wrecked scraping friction (`0x10064bc0..0x1006502d`)**:
  - Active when destroyed OR upside-down (`up_dot_n = dot(vehicle_up, n) < 0`):
  - `v_tan = v_corner - dot(v_corner, n) * n` where `v_corner = v + R * (omega_body x corner_local)`.
  - If `|v_tan|^2 > 0.01`: `F_fric = 4.0 * F_n * min(1.0, 0.05 * |v_tan|)` (linear ramp below `20.0 m/s`), further multiplied by `-up_dot_n` if alive; applied opposite `v_tan` into Buffer 2 (`0x10102df0`) with torque `r x F_fric`.

### 10.3 Vehicle-vs-Vehicle & Vehicle-vs-Wall/Building Impulse + Damage (`0x100a1da0..0x100a2487`, `0x10102860`, `0x101cfee2..0x101d150e`)
- **Normal impulse (`ComputeCollisionImpulse`, `0x100a1da0..0x100a2487`)**:
  - If `v_rel_n >= -0.001`, nudges `v_rel_n -= 0.001` (`0x100a1db8..0x100a1dda`).
  - **Restitution `e`**:
    - **Vehicle-vs-Vehicle (`0x100a1eee`)**: **`e = 0.60`** (`-(1 + e) = -1.6f` at `0x1022ef04`).
    - **Vehicle-vs-Static/Wall/Building (`0x100a233c`, `0x101dcf0b`, `0x101e120b`, `0x101e51ac`, `0x101e761d`)**: **`e = 0.20`** (`0x3e4ccccd`; `0.50` at `0x101dd1b8`/`0x101e5d01` for sphere/edge bounces).
  - **Standard Baraff impulse using `I_col_inv` (`this+0xb0`)**:
    `j = -(1 + e) * v_rel_n / (inv_mA + inv_mB + n · ((I_col_inv_A * (rA x n)) x rA) + n · ((I_col_inv_B * (rB x n)) x rB))`
    (For static collisions, `inv_mB = 0` and `rA` has local `y = 0` normalized to fixed `1.48 m` lever arm, `0x100a22a3..0x100a2330`.)
  - **Multi-pass overlap escalation (`0x101d0d35..0x101d0f63`)**: scales `j *= (iter + 5) * 0.2`; for persistent car-vs-car overlap (`iter > 0`), adds separating velocity along `normalize(posA - posB)` of magnitude `[1.0, 1.6, 2.9, 4.7][iter]` m/s (`0x1027a580`). **Every static call site of the pair resolver `0x101cfb00` passes `iter = 0`** (the sweep `0x101d1f00` forwards its own argument, which both callers set to `0` and never increment), so the reachable retail behavior is `j *= 1.0` plus a constant **`1.0 m/s`** kick per resolve pass - the `1.6 / 2.9 / 4.7` rungs are dead code (Wave 40 O1; the port applies the `1.0 m/s` kick on persistent-overlap ticks).
- **Impulse application (`RigidBody::ApplyCollisionImpulse`, `0x10102860..0x10102da1`)**:
  - Transforms `r = contact_point - cg_world` to local space, **zeros `r.y = 0`**, transforms back to world, normalizes, and sets fixed lever arm length **`|r| = 1.48 m`** (`0x102308a8 = 1.48f`) so side/corner impacts never induce pitch/roll flipping torque.
  - `v += inv_m * J`, `omega_world += I_col_world_inv * (r x J)` (rotated back into `omega_body`).
- **Collision damage scaling (`CollisionEvent::Resolve`, `0x101cff0f..0x101d0539`)**:
  ```c
  float mA = bodyA ? bodyA->mass : 100000.0f;                         // 0x47c35000 for static walls
  float mB = bodyB ? bodyB->mass : 100000.0f;
  float v_eff = j * (mA + mB) / (mA * mB);                            // effective closing speed
  if (v_eff <= 20.0f) return;                                         // 0x10234dd0: zero damage <= 20
  v_eff = min(v_eff, 60.0f);                                          // 0x10234dd4: cap at 60
  float base_dmg = 5.0f * v_eff * (v_eff - 20.0f);                    // 0x10234dd8: 0..12000 raw dmg

  // Car-vs-Car mass-ratio split (0x101d0203..0x101d0220):
  float dmgA = base_dmg * mB / (mA + mB);                             // lighter car takes more damage
  float dmgB = base_dmg * mA / (mA + mB);

  // Front-bumper ramming bonus (0x101d0221..0x101d0539):
  // If Vehicle::HasBumper() && dot(normalize(contact - pos), forward) > 0.832f (cos 33.7 deg):
  //   rammer_dmg *= 0.2f (0x10234de8);  target_dmg *= 3.0f (0x10234dec);
  ```

---

## 11. Camera System & Exact In-Game HUD Draw Coordinates

### 11.1 Camera Modes, Follow Offsets & Lag Dampers (`0x100c2850..0x100c36c4`, `0x100c5530..0x100c9444`)
Interstate '82 has 5 player camera modes (`CameraController::SetMode`, `0x100c6750..0x100c69e6`): `0 = Interior View`, `1 = Chase View`, `2 = Target View`, `3 = Cinematic View`, `5 = Free Eye View` (there is **no** separate "Hood View" — Mode 0 uses the chassis `frm-H_POV` hardpoint). Default vertical/horizontal camera FOV stored on `BaseOrbitCamera+0x18` is **`90.0 deg`** (`0x42b40000`, `0x100c2948`).

- **First-order lag damper (`SmoothDamper::Update`, `0x10103910..0x101039ba`)**:
  - `val += (target - val) * clamp(dt / tau, 0.0, 1.0)` (snaps if `dt >= tau`).
- **Chase View (`Mode 1`, `0x100c2dd0..0x100c2e5f`, `0x100c5560..0x100c560b`, `0x100c8c00..0x100c9444`)**:
  - Target pivot = entity world bounding-sphere center (`entity+0x4c`), with bounding radius `R_b` (`CameraController+0xfc`, `0x100c60e5..0x100c617d`).
  - Desired parameters (`0x100c2de6..0x100c2e5a`):
    - `yaw_target = atan2(vehicle_forward.x, vehicle_forward.z) + look_yaw` (look-left `+pi/2`, look-right `-pi/2`, look-back `+pi`, `0x100c2d40`)
    - `pitch_target = 0.17453291 rad` (**`10.0 deg`** downward tilt, `0x3e32b8c1`)
    - `roll_target = 0.0`
    - `dist_base = min(1.5f, 5.5f / R_b) * R_b = min(1.5f * R_b, 5.5f)` (`0x1022fca8 = 5.5`, `0x1022fcac = 1.5`)
    - `z_mult = -1.57f` (`0xbfc8f5c3`), `y_mult = +0.50f` (`0x3f000000`)
  - **Exact 6 damper time constants (`CameraController::ctor`, `0x100c5560..0x100c560b`)**:
    - `yaw`: `tau = 0.25 s` (`0x3e800000`, wrapped mod `2*pi` via `0x10103b50`)
    - `pitch`: `tau = 0.30 s` (`0x3e99999a`)
    - `roll`: `tau = 0.50 s` (`0x3f000000`)
    - `dist_base`, `z_mult`, `y_mult`: `tau = 0.50 s` each (`0x3f000000`)
  - **Final chase world position (`0x100c92cb..0x100c9444`)**:
    - `R_cam = RotY(yaw) * RotX(pitch)`
    - `cam_pos = pivot_world + dist_base * (z_mult * R_cam.forward + (0, y_mult, 0))`
    - i.e., `1.57 * min(1.5 * R_b, 5.5)` meters behind (`~6.6..8.6 m` for typical cars) and `0.5 * min(1.5 * R_b, 5.5)` meters above (`~2.1..2.75 m`), looking down at `10 deg`.
  - **Camera occlusion pull-in**: 16-sample terrain ray (`0x100c2960..0x100c2d37`, `step = 1/16 = 0.0625`, clearance slope `2.2 * |near| / 16`) pitches camera up over hills; 3-ray building occlusion (`0x100c7210..0x100c7c58`) pulls `dist` inward if structures block sightline.
- **Interior View (`Mode 0`, `0x100c2e70..0x100c36c4`)**:
  - Looks up `"POV"` child (`0x100c3277`), else `"frm-H_POV"` in chassis `.sbx` (`0x100c352b`, local offset at `+0x44`), rigidly mounted to `vehicle_xform`.
  - Look-around yaw damper `tau = 0.20 s` (`0x3e4ccccd`, `0x100c2859`): look-left `+90 deg`, look-right `-90 deg`, look-back `-180 deg`; clamped pitch `[-30 deg, +80 deg]`, roll `[-30 deg, +30 deg]` (`0x100c57d0..0x100c57f3`).

### 11.2 Exact In-Game HUD Draw Coordinates (Normalized `[0..1]` of `W x H`, Base `640 x 480`)
All widgets query screen `(W, H)` via `0x10144df0` / `0x10144e30` and scale linearly from `640 x 480`:

| HUD Widget / Asset | Address | Normalized Rect `(x0, y0, w, h)` | `@ 640x480 px` | Notes |
|---|---|---|---|---|
| **Reticle** (`reticle.tga`) | `0x10153345..0x1015338a` | `(0.469, 0.4585, 0.062, 0.083)` | `(300, 220, 40, 40)` | Centered; companion sprites `t_arrow.tga`, `t_rect3.tga`, `lockgraf.tga`, `targshld.tga` |
| **Speedometer bar** (`zlogtmtr.tga`, type `3`) | `0x101524ec..0x10152534` | `(0.6296875, 0.8479167, 0.140625, 0.0916667)` | `(403, 407, 90, 44)` | Bar range `0..120 MPH`, digit cap `999`; engine fade `1 - exp(-16*t)` |
| **Speedo digits** (`zlogtfn0..9.tga`) | `0x10152a03..0x10152c36` | `x = x0 + 0.003*W + i*0.025*W`, `y = y0 + 0.010*H`, `size = 0.025*W` sq | `(405 + i*16, 412, 16, 16)` | 4 places (`1000,100,10,1`), leading zeros suppressed; `"MPH"` label from `wpnicon2.bmp` at `x0 + 0.1075*W, y0 + 0.015*H`, `0.03*W x 0.015*W` |
| **Tachometer bar** (`zlogtmtr.tga`, type `4`) | `0x1015253c..0x10152584` | `(0.2296875, 0.8479167, 0.140625, 0.0916667)` | `(147, 407, 90, 44)` | Bar range `0..6000 RPM`, digit cap `9999`; gear glyph at `x0 + 0.02375*W` |
| **Tach digits** (`zlogtfn0..9.tga`) | `0x10152a1a..0x10152c36` | `x = x0 + 0.053*W + i*0.025*W`, `y = y0 + 0.010*H`, `size = 0.025*W` sq | `(181 + i*16, 412, 16, 16)` | 2 digits (`RPM/100`); `"RPM"` label at `x0 + 0.02*W, y0 + 0.015*H`, `0.03*W x 0.015*W` |
| **Player Armor/Health bar** (`life_bar.bmp`) | `0x10142635..0x1014267a` | `(0.115625, 0.9479167, 0.76875, 0.0416667)` | `(74, 455, 492, 20)` | Total scale `20 + max_armor + max_internal`; colors green `0x9000ff00` / gray `0x90707070` |
| **Target Overhead bar** (`life_bar.bmp`) | `0x10142827..0x10142881` | Centered above target projected bbox, `-10 px` Y | `72 x 8 px` | Fixed pixel size (`72 x 8`, offset `-10 px` above bbox top) |
| **Status/Damage Lamps** (`pvpg*.bmp`, 8 icons) | `0x10140f09..0x101412d8` | `y = 0.85625`, `w = 0.046875`, `h = 0.0625`; `x =` see notes | `y=411, 30x30 px` (`x = 7,41,75,109` & `501,535,569,603`) | Left (`TRANSMIS/ENGINE/SUSPENSI/BRAKES`): `x = 0.0109375, 0.0640625, 0.1171875, 0.1703125`; right (`acid/fire/radar/heat`): `x = 0.7828125, 0.8359375, 0.8890625, 0.9421875` (stride `34/640`) |
| **Weapon Icons** (`wpnicon1.bmp`, `wpnicon2.bmp`, `shldicon.bmp`) | `0x1015540c..0x10156690` | Top-right: `x = W - (178/640)*W - 0.0333*H`, `y = 0.025*H + row*(19/480)*H`, icon `72/640 x 0.0333*H` | `(446, 12 + row*19, 72, 16)` | 2x8 sprite atlas: `u = col*0.5 + 0.0078125` (`w=0.484375`), `v = row*0.125 + 0.0078125` (`h=0.1171875`); blink period `0.10 s`; fade `1 - exp(-10*t)` |
| **Corner Radar** (`zr8dt001.tga`, `zr8dt002.tga`, `target_t.tga`) | `0x1014dc6f..0x1014deb0` | `(0.0078125, 0.00625, 0.1625, 0.2166667)` | `(5, 3, 104, 104)` | Top-left; center `(x0+0.507*w, y0+0.5*h)`, disk radius `0.0964167*H` (`46.3 px`), 72x5 deg sweep at `14.4 steps/s` (`5 s/rev`), blips `4x4 px` |
| **Loading Bar** (`redbar.tga`, `logload1/2.bmp`, `lfhhead.tga`) | `0x100ef010..0x100ef125` | `x: 0.2296875 .. (0.2296875 + 0.5421875*p)`, `y: 0.445833..0.45625` | `x: 147..494, y: 214..219` | Loading screen only (not in-game HUD); background `logload1/2` spans `x: 0.09375..0.890625`, `y: 0.233333..0.764583` |

### 11.3 Full-Screen / Overlay Map (`mXX.tga` + `mXX.map` + `UserBlip.tga`, `0x10149a50..0x1014b000`)
- **`.map` file parser (`0x10149ce0..0x1014a4a6`)**: strips arena extension, loads `<stem>.map` and `<stem>.tga` (fallback `no_map.tga`). Parses two tokens in `640x480` pixel units and rescales to current `(W, H)`:
  - `map_w = map_size_640 * W / 640`, `map_h = map_size_640 * H / 480` (`+0x4c, +0x50`)
  - `off_x = off_x_640 * W / 640`, `off_y = off_y_640 * H / 480` (`+0x54, +0x58`)
- **World-to-Map mapping (`0x10149ac4..0x10149b1c`, `0x1014a569..0x1014a596`, `WORLD_SIZE = 4096.0 m` at `+0x70`)**:
  ```c
  double scale_x = (double)map_w / 4096.0;                            // +0x60
  double scale_y = (double)map_h / 4096.0;                            // +0x68
  double orig_wx = (double)off_x * (4096.0 / (double)map_w);          // +0x78
  double orig_wz = (double)off_y * (4096.0 / (double)map_h);          // +0x80

  float map_px = (float)((world_x - orig_wx) * scale_x);              // +0x88
  float map_py = (float)((world_z - orig_wz) * scale_y);              // +0x8c
  ```
- **Map panel & `UserBlip.tga` (`0x1014a5b6..0x1014afea`)**:
  - Overlay total frame: `0.80 * W x 0.633333 * H` (`512 x 304 px` @ 640x480); map image occupies the left `0.40 * W x 0.533333 * H` (`256 x 256 px` @ 640x480) with `0.025 * W` (`16 px`) horizontal border and `0.033333 * H` (`16 px`) vertical border.
  - Positions outside `[0, 0.40*W] x [0, 0.533333*H]` are compressed asymptotically into a `0.0203125 * W x 0.0270833 * H` (`13 x 13 px`) margin via `m * d / (d + m)` while shrinking blip scale by `m / (d + m)`.
  - `UserBlip.tga` is drawn as a heading-rotated quad (`half_size = 8.0 * blip_scale` px, `0x10231688 = 8.0f`) aligned to normalized player `(forward.x, forward.z)`.

---

## 12. Wave 43 Recovered Predicates & Dead Configuration
Details and byte evidence: `docs/PARITY_AUDIT_WAVE43.md` (F1-F4); port changes landed in Wave 46A.

### 12.1 FSM `isFlipped` Predicate (`0x100111c0`)
- Dispatch: FSM token `isFlipped` (id `0x1c`, token table `0x10240748`) -> jump table `0x1000dffa` -> predicate `0x100111c0`:
  ```c
  flipped = ([obj+0x2c] <= 0.0f)      // 0x1022b674 = 0.0f; +0x2c is m11 of the 3x3 orientation = vehicle up.y
          && (dot(v, v) <= 1.0);      // 0x1022b678 = 1.0; the same vfunc is called twice, so this is a
                                      // tautological normalization guard
  ```
- **No speed term**, and the comparison is `<=`: a car exactly on its side (`up.y == 0`) counts as flipped.
- Capability with no shipped content: all 21 `isFlipped` occurrences in `i82.zfs` are NUL-padded symbol-table entries; no shipped script uses it.
- **Port**: `VehicleState::overturned = up.y <= 0.0` (Wave 46A removed the Wave 38 `speed < 4.0 m/s` gate, which had no retail backing). The bot 4.5 s self-right timer is port policy, kept and gated on `overturned && speed < 4.0 m/s`.

### 12.2 `0x1027aef8` Is libjpeg, Not AI Self-Righting
`At marker 0x%02x, recovery action %d` (`0x1027aef8`) is an entry of the IJG `jpeg_message_table` at `0x10235600..0x10235788` (next to `RST%d`, `Not a JPEG file: ...` and `Copyright (C) 1998, Thomas G. Lane`). It is libjpeg's marker-resync diagnostic; the Wave 40 lead that read it as a bot flip-recovery logger is void.

### 12.3 `Water_Tidal_Rate` / `Water_Anim_Rate`: Parsed, No Recovered Runtime Consumer
- Both keywords parse into the environment object (`env+0x30` / `env+0x38`) and the script-variable namespace, but no runtime reader was found in `i82sim.dll` (all five `.text` readers of the env pointer enumerated, 239 `[x+0x170]` load sites chained).
- The retail water surface is a **4-component sine-wave field** (wave nodes at `water+0x804..0x814`, seeded from the map wave arrays at `+0x55c/+0x568/+0x574/+0x580`, amplitude cap `0.2 * wavelength`), sampled through a 128x128 cell grid (`0x100de4c0` -> `0x100e7d60`). Wave motion comes from that field, not from the env rates.

