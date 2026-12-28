# Interstate '82 — Wave 7 1:1 Parity Audit Report

Audited directly against the original 1999 game artifacts (`.game-data/re/i82sim.unpacked.dll` image base `0x10000000`, `.game-data/i82/i82.zfs`, `wav.zfs`, `tga.zfs`, `bmp.zfs`, `mrm.zfs`, `variant/*.vdf`, `shots/real_1999/`, `shots/atlas_check/`) and our current codebase (`crates/i82-sim`, `crates/i82-render`, `crates/i82-ui`, `crates/i82-audio`, `crates/i82-client`, `crates/i82-server`, `crates/i82-formats`, `web/`).

Every finding below is verified from primary evidence (x86 disassembly, shipped `.wdf`/`.cdf`/`.vdf`/`.msa`/`.def`/`.ldl` files, sprite atlases, and exact source line numbers). Zero Rust source files were modified by this audit.

---

## Executive Priority Summary

| Priority | Count | Highest-Impact Gaps |
|---|---|---|
| **P0** (High player-visible impact) | **14** | Top-5 driving physics gaps (Burnout/torque curve & 2× high-gear error; broken Yaw Stabilizer + fake angular damping; circle car-vs-car & zero-torque pill wall collisions; stale Pass-1/Pass-2 + 40/60Hz vs 80Hz RK2 + skid latch bug; RPM floor & Engine::Update coupling); 4/6 Shields never activate from `.vdf` IDs + Armor double-counted; all non-LMG weapons play `wlmgun.wav`; Cutting Laser & Flamethrower ammo/beam broken; L.A.R.S. horizontal bullet instead of orbital strike; Flares/Chaff interchangeable; `wpnicon2.bmp` missing & wrong `wpnicon1`/`shldicon` mapping; 45 UV-animated & 92 node-animated arena `.sbx` props frozen; `SfcAudio.def`/`EntAudio.def` misrouted (skid uses roll WAVs, bullet hits play pedestrian splat); MP `Welcome.team`, match timer, weapon class sync, and garage base chassis cost missing |
| **P1** (Medium impact) | **12** | Karpoon mechanics/tethers (`CHIP`/`HaVIK`/`MaGMA`); SuCCLeR thrust & overturn flip; Paint Sprayer `paintdmg.tga` & `pfxpaint.tga`; Homekeeper Cannon zero splash; Pedestrian clip indices wrong + `fptaurus.sbx` unused + invincible to cars/bullets/mines; animated water (`Water_Anim_Rate`) + wake/splash VFX; speedometer arc unmirrored + `life_bar.bmp`/`targshld.tga` unused + 4-weapon/2-special HUD cap; transmission gear-lockout & blown-wheel 20× drag; `BBox_Offsets` ignored; garage duplicate-shield/cost/weight limits; MP `SetMatch` unauthenticated + fake pings + `[R]` respawn exploit |
| **P2** (Polish / 1:1 fidelity) | **6** | `a_49swl1.sbx` 60-frame `VertexMorph`; Engine start/stop/empty-click/rollover/native `[P]` poetry audio; Radar sweep speed `5.0 s/rev` vs `2.6 s/rev`; HUD reticle & bitmap `MPH`/`RPM x100` labels; Pre-match `launch.ldl` staging & `result.ldl` end screen; map bounds `[32, 4064]` & `1.5m` bridge step-up |

---

## Area 1: Vehicle Physics (`crates/i82-sim/src/vehicle.rs` & `world.rs` vs `i82sim.unpacked.dll`)

### TOP 5 Concrete Physics Differences a 1999 Player Immediately Feels

#### [P0-PHYS-1] Missing `.cdf` `Burnout` Flag, Missing Low-RPM Torque Curve (`0x1007d550`), and Wrong High-Gear Multiplier (`0x1007d680`)
- **Original 1999 DLL Evidence**:
  - `Vehicle::ctor` (`0x100568f9`) initializes `Vehicle+0x558 = 1` (`Burnout = true`), parsed from `.cdf` (`0x1005e7e9..0x1005e80d`). Only 9 heavy/utility `.cdf`s disable it (`Burnout = 0` in `ccvann.cdf`, `cmcargon.cdf`, `cmxmarxn.cdf`, `cxbusn.cdf`, `cxgolfct.cdf`, `cxmilkn.cdf`, `cxmindrl.cdf`, `cxmindr2.cdf`, `crobot.cdf`); all 26+ muscle/sports/sedan cars (`colightn.cdf`, `cifiarel.cdf`, `cccameon.cdf`, etc.) have `Burnout = 1`.
  - In `Vehicle::UpdatePhysics` (`0x10062575..0x100625a2`): AI cars force `Engine+0x60 = 0`; player cars copy `Engine+0x60 = Vehicle+0x558`.
  - `Engine::PowerCurve` (`0x1007d550..0x1007d627`): when `Engine+0x60 == 1`, the cubic curve runs **even below 5000 RPM** with `coeff = -5.0e-10` (`0xb009705f`) above 5000 RPM and **doubled** (`coeff = -1.0e-9`) below 5000 RPM:
    ```c
    // 0x1007d5c3..0x1007d607
    float d = rpm - 5000.0f;
    float c = (rpm < 5000.0f) ? -1.0e-9f : -5.0e-10f;
    P = max(0.0f, P_max * (1.0f + c * d * d * d));
    // At 3000 RPM: P = 9.0 * P_max; 4000 RPM: 2.0 * P_max; 5000 RPM: 1.0 * P_max; 6000 RPM: 0.5 * P_max
    ```
  - `Engine::Drive` (`0x1007d680..0x1007d72d`):
    - Reverse (`gear == 0`): `mult = 4.0`.
    - When `Engine+0x60 == 1` (`Burnout = 1`, all muscle/sports cars):
      - 1st gear (`gear == 2`) AND `throttle > 0.8`: **`mult = 10.0`** (instant smoky rear wheelspin off the line!).
      - **2nd / 3rd / 4th gear OR `throttle <= 0.8`**: **`mult = 1.0`** (NOT `2.0`!).
    - When `Engine+0x60 == 0` (vans/trucks/buses/AI):
      - 1st gear (`gear == 2`) AND `throttle > 0.5`: `mult = 8.0`; else `mult = 2.0`.
- **Current Implementation Bug**:
  - `crates/i82-formats/src/ascii/cdf.rs` does not parse `Burnout` / `burnout`.
  - `crates/i82-sim/src/vehicle.rs:274-281` only applies the cubic drop above `5000 RPM` (missing the `rpm < 5000` low-end torque surge).
  - `crates/i82-sim/src/vehicle.rs:412-418` hardcodes `gear_mult = 2.0` for gears 2–4 and `8.0` for 1st gear — giving muscle cars **2× too much top-end force in gears 2–4** while completely eliminating their signature 1999 1st-gear `10×` burnout launch!
- **What the Player Feels**: Muscle cars feel sluggish/bogged off the line (no authentic peel-out/burnout) and then accelerate unrealistically hard at highway speed in 3rd/4th gear.
- **Exact Fix**:
  1. Add `pub burnout: bool` (default `true`) to `ChassisSection` in `crates/i82-formats/src/ascii/cdf.rs` (parse `Burnout` / `burnout` case-insensitively as `val != 0`) and copy to `VehiclePhysicsSpec.burnout`.
  2. In `crates/i82-sim/src/vehicle.rs`, implement `burnout_active = v.is_player && v.spec.burnout`. Pass it to `engine_power_watts()` (evaluating `1.0 + c * d^3` whenever `burnout_active || rpm > 5000.0`, with `c = if rpm < 5000.0 { -1.0e-9 } else { -5.0e-10 }`) and to `gear_mult` (`4.0` rev; if `burnout_active`: `10.0` in 1st when `throttle > 0.8` else `1.0`; if `!burnout_active`: `8.0` in 1st when `throttle > 0.5` else `2.0`).

---

#### [P0-PHYS-2] Broken Yaw Stabilizer & Unauthentic Blanket Angular Damping (`0x10064190`, `0x10100cd0`)
- **Original 1999 DLL Evidence**:
  - `Vehicle::Stabilizer` (`0x10064190..0x1006436a`) ONLY runs for the player vehicle when `speed > 8.1 m/s` AND **ALL 4 WHEELS ARE SKIDDING** (`wheel+0x19a != 0` checked on `0x80c`, `0x810`, `0x804`, `0x808` at `0x100641cd..0x10064268`).
  - When active, it computes:
    ```c
    float w_target = 3.1415927f * steer_input; // 0x1022d32c = pi (NOT 0.55*pi)
    float t = clamp((speed - 8.1f) / 5.3f, 0.0f, 1.0f);
    float w_goal = omega_body.y + t * (w_target - omega_body.y);
    float alpha = 1.0f * dt; // 0x1022d244 = 1.0 (NOT 2.5*dt)
    float w_new = (alpha >= 0.95f || fabsf(w_goal - prev_omega.y) < 0.005)
                  ? w_goal : prev_omega.y + alpha * (w_goal - prev_omega.y);
    if (fabsf(w_new - w_goal) < fabsf(omega_body.y - w_goal)) // ONLY damp excess spin!
        omega_body.y = w_new;
    ```
  - `RigidBody::Pass1`/`Pass2` (`0x10100cd0`, `0x10101170`) has **ZERO blanket angular damping** — only the `|omega_body| <= 5.0 rad/s` clamp (`0x10100dee`).
- **Current Implementation Bug**:
  - `crates/i82-sim/src/vehicle.rs:582`: `v.angular_velocity *= (-0.55 * dt).exp();` artificially kills pitch/roll/yaw momentum in mid-air on jumps and during drifts.
  - `crates/i82-sim/src/vehicle.rs:587-595`: triggers whenever `wheels_on_ground == 4 && spd_mag > 8.1` (even during normal non-skidding turns!), targets `-PI * steer_curved * 0.55` at `2.5 * dt`, and **unconditionally overwrites `omega_body.y`** (both pulling yaw up and forcing yaw down on dry turns).
- **What the Player Feels**: Cars feel artificially "on rails" and muted on fast corners (the stabilizer fights counter-steering and caps drift angles), while mid-air jumps lose natural nose pitch/roll inertia because of `exp(-0.55 * dt)`.
- **Exact Fix**:
  1. Remove `v.angular_velocity *= (-0.55 * dt).exp();` at `vehicle.rs:582`.
  2. Gate the stabilizer on `v.is_player && v.wheel_skidding.iter().all(|&s| s) && spd_mag > 8.1`, store `prev_omega_body` from before integration, compute `w_target = -PI * steer_curved` (matching handedness), `w_goal = omega_body.y + blend * (w_target - omega_body.y)`, `w_new = prev_omega_body.y + (1.0 * dt) * (w_goal - prev_omega_body.y)`, and apply ONLY if `(w_new - w_goal).abs() < (omega_body.y - w_goal).abs()`.

---

#### [P0-PHYS-3] Circle Car-vs-Car & Zero-Torque 3-Sphere Wall Collisions vs Real 3D OBB Impulse (`0x100a1da0`, `0x10102860`, `0x101d0d35`)
- **Original 1999 DLL Evidence**:
  - Vehicle-vs-vehicle and vehicle-vs-wall use full **3D OBB collision** (`0x101cfee2..0x101d150e`) with exact contact points, Baraff impulse using collision inertia `I_col` (`6×` pitch/roll, `2×` yaw), restitution **`e = 0.60`** car-vs-car (`0x100a1eee`) and **`e = 0.20`** car-vs-wall (`0x100a233c`), and `RigidBody::ApplyCollisionImpulse` (`0x10102860..0x10102da1`) applying `omega_world += I_col_world_inv * (r × J)` with `r` flattened to `r.y = 0` and normalized to **`|r| = 1.48 m`** (`0x102308a8`).
  - Persistent overlap escalation (`0x101d0d35..0x101d0f63`): scales `j *= (iter + 5) * 0.2` and adds separating velocity `[1.0, 1.6, 2.9, 4.7] m/s` (`0x1027a580`).
  - Collision damage (`0x101cff0f..0x101d0539`): zero damage for `v_eff <= 20.0`, `5.0 * v_eff * (v_eff - 20.0)` for `20..60`.
- **Current Implementation Bug**:
  - `crates/i82-sim/src/vehicle.rs:658-664`: `resolve_vehicle_pair` uses a **2D circle of radius `a.half_width + b.half_width + 0.45`**, completely ignoring `half_length`! A Lightning (`5.3 m` long, `half_width = 1.12 m`) or Moth Bus (`~10.5 m` long) passes **2–4 meters** through other vehicles' hoods and trunks before colliding!
  - `crates/i82-sim/src/vehicle.rs:285-315, 634-650`: Wall collision uses a 3-sphere centerline pill, applies **ZERO angular torque** (clipping a building corner never spins you out), applies an artificial `0.92` velocity bleed (`v.velocity.x *= 0.92; v.velocity.z *= 0.92`), and uses a single push-out instead of OBB SAT contact points.
- **What the Player Feels**: T-boning or ramming another car clips deep through hoods/trunks and bounces off an invisible center sphere; scraping/clipping a wall or corner deadens speed awkwardly without realistic fender spinout.
- **Exact Fix**:
  1. Replace `resolve_vehicle_pair` circle check with 2D oriented bounding box (OBB) SAT in XZ using `(half_width, half_length)` (with height overlap check on Y) to produce exact contact point `p_contact`, minimum translation normal `n`, and penetration `pen`. Compute Baraff denominator `inv_mA + inv_mB + (rA × n).y^2 / I_col_A.y + (rB × n).y^2 / I_col_B.y` with `r` flattened (`r.y = 0`) and normalized to `1.48 m`, and apply both linear and yaw impulse.
  2. For static wall/building hits (`resolve_pill_world_collision` / OBB corner probes), record the exact `contact_point` (nearest OBB corner or hit sample), apply `RigidBody::ApplyCollisionImpulse` (`e = 0.20`, `|r| = 1.48 m` lever arm yaw impulse via `inertia_col.y`), and remove the artificial `* 0.92` velocity bleed.

---

#### [P0-PHYS-4] Stale Pass-2 Velocity, Missing 2-Pass RK2 & 80 Hz Player Sub-stepping, Premature Skid Reset, and Hard Chassis Y-Clamp (`0x100625b6`, `0x10062e60`, `0x100cbeb0`, `0x10100cd0`)
- **Original 1999 DLL Evidence**:
  - **Sub-step rate (`0x100625b6..0x100625f2`)**: Player car sub-steps at **`80 Hz`** (`0x1022d238 = 80.0`, `dt = 0.0125 s`), AI cars at **`40 Hz`** (`0x1022d23c = 40.0`).
  - **Two-pass split (`0x10062e60..0x10062ea9`)**: Pass 1 (`RigidBody::Pass1`, `0x10100cd0`, 2-stage RK2 `0x10105890`) integrates suspension + drive + gravity + bumpers FIRST, updating `v`, `omega`, `p`, `q`; THEN `0x10064490` recomputes `Wheel::ComputeTractionForce` + AeroDrag using the **post-Pass-1 velocity and orientation** and integrates Pass 2 (`0x10101170`, `0x10105970`).
  - **Skid State Latching (`Wheel::UpdateSkidState`, `0x100cbeb0..0x100cc000`)**:
    - `wheel+0x19a` latches ON when: handbrake (`0x100cc65f`), drive/brake exceeds grip (`0x100ccb74`), lateral velocity `|v_loc_x| > 5.0 m/s` (`0x100cbf03`), OR rear wheel surface speed `v_wheel = wheel_rpm * (pi/30) * R` opposes `v_loc_z` OR `|v_wheel| - |v_loc_z| > 5.0 m/s` (`0x100cbf71..0x100cbff4` — true longitudinal wheelspin!).
    - Only clears when airborne (`0x100cbec8`) or `|v_loc_x| <= 5.0` AND longitudinal slip `<= 5.0`.
  - **No hard `position.y` clamp**: Suspension bump-stop (`F_spring *= 2.0` at `comp >= (0.2 + 0.34*springs)*R`, `0x100cc74a`) + 8-corner bumper springs (`0x100648e0`) handle hard jump landings naturally.
- **Current Implementation Bug**:
  - `crates/i82-sim/src/vehicle.rs:437-575`: Computes Pass 1 AND Pass 2 inside the SAME loop using **pre-Pass-1** `vel_body` and `omega_body_cur`, then runs 1st-order Euler at 60 Hz (`FIXED_DT`).
  - `crates/i82-sim/src/vehicle.rs:505`: Clears `v.wheel_skidding[i] = false` inside the traction loop whenever `v_loc_x.abs() < 2.2` — **instantly erasing rear wheelspin skidding on the very same tick `req_drive > f_active` set it!**
  - `crates/i82-sim/src/vehicle.rs:621-629`: Hard-clamps `if v.position.y < post_ground.height - 0.15 { v.position.y = post_ground.height - 0.15; v.velocity.y = -v.velocity.y * 0.12; }`, causing jarring vertical snags/bounces when landing hard off ramps or hitting steep hill bases.
- **What the Player Feels**: Launching hard or power-sliding never sustains a real rear-wheel burnout/drift (skidding snaps off every frame), high-speed steering feels less crisp than 80 Hz two-pass RK2, and landing big jumps snags on the artificial `position.y` floor clamp.
- **Exact Fix**:
  1. Split the wheel loop into Pass 1 (suspension + rear drive + gravity + 8-corner bumpers -> integrate Pass 1 RK2) followed by Pass 2 (recompute `rot_mat`, `vel_body`, `omega_body` -> aero drag + tire lateral/brake/rolling forces -> integrate Pass 2 RK2), sub-stepping player vehicles at 80 Hz (`2` substeps per 40 Hz or `dt = 0.0125`).
  2. Move skid latch update to a post-step `update_skid_state()` matching `0x100cbeb0` (`|v_loc_x| > 5.0` or `v_wheel * v_loc_z < 0` or `|v_wheel| - |v_loc_z| > 5.0`), removing the premature `v_loc_x.abs() < 2.2` reset at `vehicle.rs:505`.
  3. Remove the hard `position.y < post_ground.height - 0.15` clamp (keep only a deep emergency failsafe at `ground.height - 1.2` if all corners fail).

---

#### [P0-PHYS-5] RPM Free-Rev Floor Bug & Missing Airborne/Skid Coupling (`0x1007cdc3..0x1007cf49`)
- **Original 1999 DLL Evidence**:
  - `Engine::Update` (`0x1007cdc3..0x1007cf49`) checks `flags_0x19c & 0x6` (Bit 1 `0x2` = `>= 2` wheels skidding from `0x10067e40`, Bit 2 `0x4` = airborne):
    - **Gripped & Grounded (`(flags & 6) == 0`)**: `target_rpm = 1050 + wheel_rpm * gear_ratio * rear_diff` (`0x1007ce9c..0x1007ceaf`). No free-rev override!
    - **Skidding OR Airborne (`(flags & 6) != 0`)**: `target_rpm = (throttle < 0.002) ? 1050 : (wheel_rpm < 550 ? 1050 + 3950*throttle : 1050 + 5450*throttle)` (`0x1007cefa..0x1007cf46`).
  - `Engine::Brake` (`0x1007d730..0x1007d7d1`): compares `rpm` against `ds:0x1022ddb8` (`0x4cf50016` = `1.2845e8`, effectively disabling off-throttle engine braking below redline in the shipped DLL, while `vehicle.rs:421` applies strong off-throttle engine braking constantly!).
- **Current Implementation Bug**:
  - `crates/i82-sim/src/vehicle.rs:378-386`: Always computes `target_rpm = driven_rpm.max(free_rev_rpm * 0.55)` even when gripped on dry pavement! At standstill with full throttle, RPM jumps straight to `~3575 RPM` (skipping the low-RPM torque band), while mid-air or during a burnout it caps free-rev at `0.55 * 6500 = 3575 RPM` instead of revving freely to `6500 RPM`!
  - `vehicle.rs:365-374`: `shift_rpm` has no transmission-damage gear cap (`0x1007ce30..0x1007ce6f` caps max gear to 3rd/2nd/1st as `TRANSMIS` degrades).
- **What the Player Feels**: Tachometer and engine audio never rev freely over jumps or during burnouts, cars feel sluggish coasting off-throttle, and taking transmission damage doesn't lock out higher gears like the 1999 game.
- **Exact Fix**:
  1. Branch `target_rpm` strictly on `skidding || !grounded` matching `0x1007cdc3..0x1007cf46` (no `* 0.55` hack).
  2. Cap max gear by `TRANSMIS` damage tier (`state 2 -> max 3rd`, `state 1 -> max 2nd`, `state 0 -> max 1st`, `0x1007ce30`), use exact `ENGINE__` discrete power table `[0.0, 0.20, 0.60, 0.85, 1.0]` (`0x1026d5d0`), and add `blown_wheel` `20×` rolling resistance (`400 * roll_res`, `0x100ccf7a`).

---

### Secondary Physics & World-Collision Findings

- **[P1-PHYS-6] Per-CDF `BBox_Offsets` Ignored (`crates/i82-formats/src/ascii/cdf.rs`, `vehicle.rs:521`)**
  - `cxmindrl.cdf` (`Front_Offset=2.7, Rear_Offset=0.7, Left/Right=0.5, Top=3.5, Bottom=0.4`), `cxmindr2.cdf`, and `crobot.cdf` (`Left/Right=6.0, Top=10.0`) define `BBox_Offsets` read at `0x10058c2e..0x10058cc1`. `vehicle.rs:521` hardcodes only the base margins `(0.06, 0.0, 0.16)` / `(0.06, 0.0, 0.08)`, giving the Mine Drill a massive oversized collision box.
  - **Fix**: Parse `BBox_Offsets` in `cdf.rs` and apply in `vehicle.rs` OBB construction.
- **[P1-PHYS-7] Water Surface Damage Too Weak & Missing Water Splash/Drag Feedback (`world.rs:372`, `vehicle.rs:451`)**
  - Disassembly confirms `i82sim.unpacked.dll` has NO separate buoyancy solver; water physics operates via `m02.msa` `Surface_Data` (`Rolling_Resistance: 0.20`, `Damage: 12`, `Audio_Type: Water`) + `Wheel::UpdateParticles` (`0x100cba16`) water splashes (`tfx_watr.tga`, `wfx_wake.tga`, `pfx_wtrail.tga`). Currently `vehicle.rs:451` deals `contact.damage_per_sec * 0.25 * dt` where `world.rs:372` sets `def.damage * 4.0`, yielding only `12 HP/s` against 20,000 HP (27 minutes to die!), and zero water splash/wake VFX exist.
  - **Fix**: Scale surface hazard damage meaningfully when submerged below `world.water_level` (matching toxic/water hazard feel), apply `Water_Level` submersion drag when `hub_world.y < world.water_level`, and emit `tfx_watr.tga`/`wfx_wake.tga` splashes + `twatroll.wav`/`twatslid.wav`.
- **[P2-PHYS-8] Map Bounds & Bridge Step-Up Clearance (`vehicle.rs:617`, `world.rs:384`)**
  - `i82sim.unpacked.dll` uses `[32.0, 4064.0]` (`0x10061ef7..0x10061f27`) and `1.5 m` vertical step-up clearance (`0x1023029c`) for ramps/bridges (`0x100e1550`). Currently `vehicle.rs:617` clamps `[48.0, 4048.0]` and `world.rs:384` uses `pos.y + 0.55` (`0.90 m` total above hub).
  - **Fix**: Update bounds to `[32.0, 4064.0]` and step-up to `hub_world.y + 1.5` (with downward ray from `query_y + 1.5` to `y_terrain - 1.5`).

---

## Area 2: Weapons, Specials & Shields (`crates/i82-sim/src/weapons.rs` & `lib.rs` vs all 42 `.wdf` & `i82sim.unpacked.dll`)

#### [P0-WPN-1] 4 of 6 Passive Shields NEVER Activate From `.vdf` Files, Plus Armor Double-Counted (`crates/i82-sim/src/vehicle.rs:144-162`)
- **Evidence**:
  - Shipped `.vdf` files (`variant/*.vdf`) and Garage `.vdf` exports store the `.wdf` `Weapon_Name` ID inside `Shields { ... }`, NOT the display name:
    - `gshflame.wdf` -> `Flame_Shielding` (`vehicle.rs:149` checks `contains("fire")` -> **NEVER MATCHES!**)
    - `gshenrgy.wdf` -> `Energy_Shielding` (`vehicle.rs:151` checks `contains("refl") || contains("las")` -> **NEVER MATCHES!**)
    - `gshlctro.wdf` -> `Electro_Shielding` (`vehicle.rs:153` checks `contains("surg") || contains("emp")` -> **NEVER MATCHES!**)
    - `gshpress.wdf` -> `CHIP_Shielding` (`vehicle.rs:155` checks `contains("air") || contains("pine") || contains("fresh")` -> **NEVER MATCHES!**)
  - `garmor.wdf` has `Armor_Points: 1500` and is **already summed into `vdf.Armor`** (verified in `variant/vaL_X999.vdf`: base `12500 + 4 * 1500 = 18500`, and in `web/garage.js:366`). Yet `vehicle.rs:158` adds ANOTHER `bonus_armor += 2500.0` per `Armor` mount, giving `+4,000` per armor block (`28,500` instead of `18,500` on `vaL_X999.vdf`)!
  - Furthermore, `weapons.rs:479` checks `shields.surge_shield` against `KarpoonChip`, whereas in `i82sim.unpacked.dll` (`0x1026cdcc`, `gshpress.wdf`), **`CHIP_Shielding` (Smell-So-Swell)** is the counter to `CHIP_Launcher` gas (`chipgas.tga`, `chiphiss.wav`) and **`Electro_Shielding` (Surge Shield)** is the counter to `HaVIK_Launcher`!
- **Exact Fix**:
  1. In `crates/i82-sim/src/vehicle.rs:144-162`, match all canonical `.wdf` IDs AND stems:
     - `radar_shield`: `contains("rad")` (`Radar_Missile_Shielding`, `gshradrm`)
     - `heat_shield`: `contains("heat") || contains("ir")` (`Heat_Missile_Shielding`, `gsheatms`)
     - `fire_shield`: `contains("fire") || contains("flame")` (`Flame_Shielding`, `gshflame`)
     - `reflect_shield`: `contains("refl") || contains("las") || contains("enrgy") || contains("energy")` (`Energy_Shielding`, `gshenrgy`)
     - `surge_shield`: `contains("surg") || contains("emp") || contains("lctro") || contains("electro")` (`Electro_Shielding`, `gshlctro`)
     - `air_freshener` (rename/comment as `chip_shield`): `contains("chip") || contains("press") || contains("air") || contains("pine") || contains("fresh")` (`CHIP_Shielding`, `gshpress`)
  2. Only add `1500.0` per `Armor` mount if `vdf.armor.is_none()` (never double-count when `vdf.armor` is present!).
  3. In `weapons.rs:479`, gate `KarpoonChip` on `!veh.spec.shields.air_freshener`, `KarpoonHavik` on `!veh.spec.shields.surge_shield`, and `KarpoonMagma` on `!veh.spec.shields.fire_shield`.

---

#### [P0-WPN-2] Almost Every Weapon Plays `wlmgun.wav` Instead of Its Real `wav.zfs` Sound (`crates/i82-sim/src/weapons.rs:120-142`)
- **Evidence**:
  - In `i82.zfs`, **all 27 standard weapon `.wdf` files** (`gccannon.wdf`, `grlfirit.wdf`, `grlirmis.wdf`, `grradmis.wdf`, `gflthro.wdf`, `glaser.wdf`, `gmortar.wdf`, `gdmine.wdf`, `gdoil.wdf`, `gdfire.wdf`, `gdpspray.wdf`, `gchipkpo.wdf`, `ghakarpo.wdf`, `gmakarpo.wdf`, `guplink.wdf`, `gmheavy1.wdf`, etc.) have the template string `Firing_Sound: wlmgun.wav` because `i82sim.unpacked.dll` assigns real weapon sounds by weapon class in code.
  - Because `wdf.firing_sound` is non-empty (`"wlmgun.wav"`), `weapons.rs:138` (`if wdf.firing_sound.trim().is_empty() { default_sound } else { wdf.firing_sound }`) **bypasses `default_sound` for every weapon**, making Cannons, Missiles, Lasers, Flamethrowers, Mortars, Mines, Droppers, Karpoons, and L.A.R.S. all play the Light Machine Gun loop!
  - Real verified WAVs in `wav.zfs`: `wlmgun.wav` (LMG), `wmacfire.wav` (HMG), `wcanfire.wav` (Cannon), `wrockfire.wav` (Rocket), `wmisfire.wav` (IR/Radar Missile), `wflamthr.wav` (Flame), `wcutlase.wav` (Laser), `wlarfira.wav`/`wlarfirb.wav`/`wlarfirc.wav` (L.A.R.S.), `wmortarx.wav` (Mortar), `wminedrp.wav` (Mine), `wsmodrop.wav` (Oil), `wfiredrp.wav` (Fire Dropper), `wpaidrop.wav`/`wpaispla.wav` (Paint), `wkarfire.wav`/`wkarhit.wav`/`wkarhav2.wav`/`chiphiss.wav` (Karpoons), `wcarbcut.wav` (Carbide Cutters).
- **Exact Fix**: Always derive `firing_sound` from `WeaponClass` (and `id` for HMG `wmacfire.wav` vs Cannon `wcanfire.wav` vs LMG `wlmgun.wav`), only consulting `wdf.firing_sound` when it is NOT `"wlmgun.wav"` and NOT `"shield.wav"` (e.g., `bnitro.wav`, `exting.wav`, `succler.wav`).

---

#### [P0-WPN-3] L5000 Cutting Laser & FX-21 Flamethrower Ammo/Beam Mechanics Completely Broken (`crates/i82-sim/src/weapons.rs:116, 321-355`)
- **Evidence**:
  - `glaser.wdf`: `Max_Ammo: 5 //number of seconds of charge`, `Fire_Rate: .5 //max_ammo x fire_rate = # of seconds to recharge`, `Damages: 4800 //damage per second`, `Bullet_Velocity: 1500`, `Max_Range: 500`. Visuals in `tga.zfs`: `lfhlaser.tga`, `tfx_lasr.tga`.
  - `gflthro.wdf`: `Max_Ammo: 12` (12 seconds of fuel), `Fire_Rate: 1000`, `Max_Range: 10`, `Bullet_Velocity: 12.0`, `Damages: 1200` (DPS).
  - Current `weapons.rs`:
    - `Cutting_Laser` fires **5 discrete 320 m/s slow pellets** once every 2.0 seconds and never recharges!
    - `Flame_Thrower` clamps `fire_rate` to `25.0`, `max_range` to `30.0`, `bullet_velocity` to `42.0`, draining all `12` ammo in **0.48 seconds** instead of 12 seconds of continuous flame jet!
- **Exact Fix**:
  1. Add `pub charge_secs: f32` (float) to `WeaponSlot` for continuous weapons (`Laser`, `Flame`).
  2. For `Laser`: holding fire performs an instant raycast up to `500 m` applying `4800 * dt` DPS (reduced to `0.35×` by `Energy_Shielding`), renders a continuous beam quad (`lfhlaser.tga` + `tfx_lasr.tga` hit spark), drains `charge_secs -= dt`, and recharges automatically when not firing (`charge_secs += dt / 0.5` -> full 5s in 2.5s per WDF comment).
  3. For `Flame`: holding fire drains `charge_secs -= dt` over 12s, emits dense short-range (`10–16 m`, `18 m/s`) `pfx_flam.tga` flame cone particles dealing `1200 * dt` DPS + igniting targets (`fire_timer = 5.0`), looping `wflamthr.wav`.

---

#### [P0-WPN-4] L.A.R.S. Orbital Up-link Fires a Horizontal Bullet Instead of an Orbital Strike Beam (`weapons.rs:321-334`, `i82sim.unpacked.dll` `0x10240e18`, `tfx_lars.tga`, `lars_wav.tga`)
- **Evidence**: `guplink.wdf` (`Damages: 70000`, `Max_Range: 1600`, `Fire_Rate: 0.15`, `Max_Ammo: 5`) + `i82sim.unpacked.dll` (`fireLARS`, `setLARS`, `tfx_lars.tga`, `lars_wav.tga`, `wlarfira.wav`/`wlarfirb.wav`/`wlarfirc.wav`).
- **Current Bug**: `weapons.rs:321-334` spawns a horizontal `320 m/s` projectile from the roof with `splash_radius: 10.0`.
- **Exact Fix**: Raycast forward (or lock onto targeted enemy position within `1600 m`) to get ground impact point `P`, play `wlarfira.wav` (lock/charge `0.8s`), then trigger a **vertical sky-to-ground beam** (`tfx_lars.tga` vertical cylinder from `P + (0, 240, 0)` to `P`) + expanding horizontal shockwave ring (`lars_wav.tga`, radius `0 -> 28 m`) + `wlarfirb.wav`/`wlarfirc.wav`, dealing `70,000` splash damage (`0.35×` vs `Energy_Shielding`).

---

#### [P0-WPN-5] Flares & Chaff Are Interchangeable and Spawn No Decoys (`crates/i82-sim/src/lib.rs:582-589`)
- **Evidence**: `mflare1.six` (`0x1026ed80`), `pfx_flare.tga` (`0x1027978c`), `gspflar1/2.wdf`, `gspchaf1/2.wdf`. Flares ONLY spoof IR Missiles (`WeaponClass::IrMissile`); Chaff ONLY spoofs Radar Missiles (`WeaponClass::RadarMissile`).
- **Current Bug**: `lib.rs:582-589` clears `target_vehicle_id` on ALL missiles regardless of whether Flare or Chaff was used, and spawns zero physical decoy flare/chaff entities.
- **Exact Fix**: Filter by class (`SpecialFlare` -> `IrMissile` only; `SpecialChaff` -> `RadarMissile` only), spawn a rear-ejected decoy entity (`mflare1.sbx` + `pfx_flare.tga` glow for flares; metallic glitter cloud for chaff, lifetime `4.0 s`), and redirect incoming matching missiles' `homing_pos` toward the decoy so missiles visibly veer off and detonate on the decoy.

---

#### [P1-WPN-6] Karpoons (`CHIP`, `HaVIK`, `MaGMA`) Missing Latching, Real Effects & Original VFX/Audio
- **Evidence**:
  - `mhakarpo.sbx`, `a_magma.six` (`0x10279824`), `chipgas.tga` (`0x102799c4`), `chiphiss.wav` (`0x102799dc`), `tfx_chip.tga`, `havik_fx.tga` (`0x10279bfc`), `tfx_havik.tga`, `tfx_mgma.tga`, `wkarfire.wav`, `wkarhit.wav`, `wkarhav2.wav`.
  - Current `weapons.rs:470-483` & `i82-client/src/lib.rs:2300`: Karpoons spawn as tiny generic `slug_mesh` cylinders with zero harpoon model (`mhakarpo.sbx`), zero latching VFX, wrong shield checks (see `P0-WPN-1`), and `HaVIK` just sets `stall_timer` instead of scrambling steering/firing/electronics.
- **Exact Fix**: Render Karpoon projectiles with `mhakarpo.sbx` + colored trail (`tfx_chip.tga` / `tfx_havik.tga` / `tfx_mgma.tga`). On hit:
  - `CHIP`: unless `air_freshener` (`CHIP_Shielding`), emit green `chipgas.tga` cloud + `chiphiss.wav` for 2.5s then eject driver.
  - `HaVIK`: unless `surge_shield` (`Electro_Shielding`), add `threats.havik_timer = 5.0` that randomly inverts/jitters steering & weapon triggers while emitting `havik_fx.tga` arcs + `wkarhav2.wav`.
  - `MaGMA`: unless `fire_shield` (`Flame_Shielding`), attach `a_magma.sbx` onto vehicle + sustained burn (`fire_timer = 7.0`).

---

#### [P1-WPN-7] Homekeeper Cannon Classified as Zero-Splash Slug (`weapons.rs:47, 342`)
- **Evidence**: `gccannon.wdf` / `gccannot.wdf` (`Damages: 6000`, `Bullet_Velocity: 100`, `Max_Range: 750`, `wcanfire.wav`, `mfcannon.sbx`).
- **Current Bug**: `WeaponClass::classify` falls through to `WeaponClass::Slug`, giving `splash_radius = 0.0` (no explosion on impact) and `wlmgun.wav`.
- **Exact Fix**: Add `WeaponClass::Cannon` (match `low.contains("cannon")`), play `wcanfire.wav`, spawn `mfcannon.sbx` muzzle flash, and set `splash_radius = 4.5` with `Explosion` event on hit.

---

#### [P1-WPN-8] SuCCLeR Jump Jets, Paint Sprayer Visuals, Bumper/Cutters & Proximity Mine Gaps
- **SuCCLeR (`gspsccl1/2.wdf`, `lib.rs:572`)**: Currently adds raw `velocity.y += 12.0` with no thruster flame VFX and cannot flip an overturned car. **Fix**: Apply impulse along `v.up() * 14.0 + Vec3::Y * 4.0` (if overturned, trigger `flip_upright()` + launch!), spawn 4 undercarriage `pfx_flam.tga` jets + `succler.wav`.
- **Paint Sprayer (`gdpspray.wdf`, `pfxpaint.tga`, `paintdmg.tga`, `wpaidrop.wav`, `wpaispla.wav`)**: Currently fires an invisible `slug_mesh` backward and shows a flat solid pink CSS box (`i82-ui/src/lib.rs:424`). **Fix**: Emit `pfxpaint.tga` spray particles on fire, play `wpaispla.wav` on hit, and render the shipped `paintdmg.tga` sprite in `PaintSplatterVeil` (fading out over `paint_blind_timer`).
- **Proximity Mine (`gdmine.wdf`, `weapons.rs:416`)**: Ignores pedestrians (`PedestrianState` / `RemotePedestrian`). **Fix**: Check pedestrian distance `<= 2.6 m` in `step_projectiles_and_hazards` and trigger mine detonation.
- **Carbide Cutters (`gcarbide.wdf`, `wcarbcut.wav`, `lib.rs:281, 1320`)**: `contact_damage_bonus = slot.damage * 0.25` (`2,600` for Cutters, `500` for Bumper) is applied on ANY collision direction (even rear-end hits!) instead of front-arc `dot(n, forward) > 0.832`, and `wcarbcut.wav` is never played. **Fix**: Gate `contact_damage_bonus` on front-arc `n.dot(forward) > 0.832` and play `wcarbcut.wav` on Carbide Cutter impact.

---

## Area 3: World, Rendering, Animations, HUD, Pedestrian & Audio

#### [P0-ANIM-1] 45 UV-Animated `.sbx` Models (Vegas Neon, Trout Zones, Regen Pads, Tank Treads) Are Frozen (`crates/i82-render/src/model.rs`, `scene.rs`)
- **Evidence**:
  - `crates/i82-formats/src/sbx.rs` already parses `SbxMaterial.uv_animations: Vec<SbxMaterialAnim>` (`HEADER_FLAG_MATERIAL_ANIM = 0x02`) across **45 `.sbx` models** in `i82.zfs`:
    - **Vegas Strip (`m05.msa`)**: `aamonaco.sbx`, `aamonsgn.sbx`, `aadsands.sbx`, `aasndsgn.sbx`, `aabngkok.sbx`, `aabngsgn.sbx`, `aabnsgn2/3.sbx`, `aahyanis.sbx`, `aahysign.sbx`, `aanero1.sbx`, `aarobot.sbx`, `aarobsgn.sbx`, `aazirsgn.sbx`, `aadtblk2/4/6.sbx`, `lvasgn11/15.sbx`.
    - **Every MP Arena (`m01..m15`)**: `a_flgbs1.sbx` (Trout Zone glowing arrows), `aagyrpt2.sbx` (Regen Pad energy rings).
    - **Area 49 (`m01`/`m12`)**: `a_49hngr.sbx`, `a_49cntw.sbx`, `a_49bgrm.sbx`, `a_49tnl1.sbx`, `a_49tnst1.sbx`.
    - **Sewers (`m04`/`m09`)**: `a_swpwf1.sbx`, `a_swpwr1.sbx` (scrolling waterfalls/sewage!).
    - **Mine Drill vehicle**: `cxmindrl.sbx` (tank treads!).
  - `crates/i82-render/src/model.rs` **completely ignores `mat.uv_animations`** — zero references in `i82-render` or `i82-client`!
- **Exact Fix**: Attach an `SbxUvAnim { anims: Vec<SbxMaterialAnim> }` component to spawned submeshes whose `SbxMaterial.uv_animations` is non-empty, and add a Bevy system that samples keyframe `(u_offset, v_offset)` / scroll rate each frame and updates `StandardMaterial.uv_transform = Affine2::from_translation(Vec2::new(du, dv))` (with texture `ImageAddressMode::Repeat`).

---

#### [P0-ANIM-2] 92 Node-Animated Arena `.sbx` Props (Doors, Spinning Regen Pads, Vent Fans, Radar Dishes) Are Frozen (`crates/i82-render/src/scene.rs:144`, `i82-client/src/lib.rs:2660`)
- **Evidence**:
  - `i82.zfs` contains **92 `.sbx` models** with `HEADER_FLAG_NODE_ANIM` (`0x01`), including `aa49tndr.sbx` (Area 49 tunnel blast doors in `m01`/`m12`), `aagyrpt1.sbx` (spinning gyro regen pad in ALL arenas `m01..m15`), `a_mifan1.sbx` (mine vent fans in `m08`), `a_vcrcr1.sbx` (circus props in `m06`), `aaeptwr1.sbx` / `aaebdmo2.sbx` (oil derricks/radar dishes in `m07`/`m10`/`m11`/`m12`/`m13`/`m15`).
  - `crates/i82-render/src/scene.rs:144` spawns ALL `.stf` arena objects via `spawn_sbx_model_opts()` (which discards `node.animations`), NEVER calling `spawn_sbx_animated_rig()`.
  - Furthermore, `animate_pedestrian_rig_system` (`i82-client/src/lib.rs:2660`) queries `(&SbxAnimatedNode, &mut Transform)` **globally** without a `PedestrianRigNode` marker and early-returns whenever `!on_foot && remote_pedestrians.is_empty()`!
- **Exact Fix**:
  1. Split `SbxAnimatedNode` into `PedestrianRigNode` (for character rigs) vs `AmbientPropAnimNode` (for arena props).
  2. In `scene.rs:144`, if `(model.header_flags & HEADER_FLAG_NODE_ANIM) != 0` and any node has `!node.animations.is_empty()`, spawn via `spawn_sbx_animated_rig()` tagging nodes with `AmbientPropAnimNode` (default looping `clip[0]`).
  3. Add an unconditional `animate_arena_props_system` advancing `AmbientPropAnimNode` every frame (and proximity-triggered open/close for doors like `aa49tndr.sbx` with `bdoor49o.wav`/`bdoor49c.wav`).

---

#### [P0-HUD-1] HUD Weapon & Special Icons Completely Mismapped (`wpnicon2.bmp` Never Loaded, `shldicon.bmp` Wrong Order, 4-Weapon Cap) (`crates/i82-ui/src/lib.rs:15-16, 215-260`)
- **Evidence (visually verified against `shots/atlas_check/wpnicon1.bmp.png`, `wpnicon2.bmp.png`, `shldicon.bmp.png`, and `shots/p6_m10_driving_final.png` vs `shots/real_1999/02_moby_1.webp` & `og_05.jpg`)**:
  - `crates/i82-ui/src/lib.rs:215-243` **NEVER loads `wpnicon2.bmp`** (even though `i82-client` preloads it!) and guesses sequential row offsets in `wpnicon1.bmp` — resulting in Oil Dropper showing a Rocket icon, IR Missile showing a Cannon icon, Flamethrower/Mortar/Karpoons/L.A.R.S. showing wrong icons!
  - **Verified exact 2×8 (`64×16`) atlas coordinates**:
    - `wpnicon1.bmp` Col 0 (`x=0`): `y=0` LMG, `16` Turret LMG, `32` HMG, `48` Turret HMG, `64` Cannon, `80` Turret Cannon, `96` Rocket, `112` Turret Rocket.
    - `wpnicon1.bmp` Col 1 (`x=64`): `y=0` IR Missile, `16` Turret IR, `32` Radar Missile, `48` Turret Radar, `64` Cutting Laser, `80` Turret Laser, `96` Mortar, `112` Bumper/Cutters.
    - `wpnicon2.bmp` Col 0 (`x=0`): `y=0` Flame Thrower, `16` Turret Flame, `32` Acid, `48` CHIP Karpoon, `64` MaGMA Karpoon, `80` HaVIK Karpoon, `96` Fire Dropper, `112` Mine Dropper.
    - `wpnicon2.bmp` Col 1 (`x=64`): `y=0` Oil Dropper, `16` Paint Sprayer, `32` L.A.R.S. Up-link, `96` `"MPH"`, `112` `"RPM x100"`.
  - **`shldicon.bmp` right column (`x=64`, 5 orange icons)** is also mapped backwards in `i82-ui/src/lib.rs:155-163`:
    - Actual order in `shldicon.bmp` top-to-bottom: `y=0` **SuCCLeR**, `y=25` **Chaff**, `y=50` **Flare**, `y=75` **Fire-X**, `y=100` **N2O**! (Current code maps `0=NO2, 1=Flare, 2=Chaff, 3=Fire-X, 4=SuCCLeR`, swapping NO2<->SuCCLeR and Flare<->Chaff!)
  - `i82-ui/src/lib.rs:15-16` caps `MAX_WEAPON_ROWS = 4` and `MAX_SPECIAL_ROWS = 2`, hiding weapons 5–6 and specials 3–5, and draws truncated text (`"Light Machine Gu"`) inside the red icon bars instead of clean 1999 icon-only `72×16` sprites (see `shots/real_1999/og_05.jpg`).
- **Exact Fix**: Load both `wpnicon1.bmp` and `wpnicon2.bmp`, key weapon icons by `(WeaponClass, turreted)` using the verified table above, fix `special_icon_key()` (`SuCCLeR=0, Chaff=1, Flare=2, Fire-X=3, NO2=4`), increase `MAX_WEAPON_ROWS = 6` and `MAX_SPECIAL_ROWS = 5`, and remove the truncated text overlay inside weapon/special icon boxes.

---

#### [P0-AUD-1] `SfcAudio.def` & `EntAudio.def` Misrouted: Missing Road Rolling Noise, Wrong Skid WAVs, Wrong Impact WAVs (`crates/i82-audio/src/lib.rs:115-175`)
- **Evidence**:
  - `sfcaudio.def` in `i82.zfs` defines **4 distinct per-surface tables** across 8 surfaces (`Concrete`, `Dirt`, `Sand`, `Snow`, `Ice`, `Mud`, `MetalGrating`, `Water`):
    - `RoadNoise`: `Tconroll`, `Tdirroll`, `Tsanroll`, `Tsnoroll`, `Ticeroll`, `Tmudroll`, `Tmetroll`, `Twatroll`
    - `Skid`: `Tconskid`, **`Tdirslid`**, **`Tsanslid`**, **`Tsnoslid`**, **`Ticeslid`**, **`Tmudslid`**, `Tmetskid`, **`Twatslid`**
    - `PedWalk`: `Pconwalk`, `Pdirwalk`, `Psanwalk`, `Psnowalk`, `Picewalk`, `Pmudwalk`, `Pmetwalk`, `Pwatwalk`
    - `Impact`: `Tconimpa` (water: `Tsnoimpa`)
  - `entaudio.def` defines: `Weapon_Collision` (`wmgr1.wav` on Metal/Vehicle, `ricochet.wav` on Concrete/Wood/Dirt/Glass/etc.) and `Collision` (`phitvehi.wav` on Pedestrian ONLY, `rockhit.wav` on Vehicle/Walls).
  - **Current bugs in `crates/i82-audio/src/lib.rs`**:
    1. `surface_skid_wav()` (`L115-133`) plays `tsanroll.wav`, `tdirroll.wav`, `tmudroll.wav`, `twatroll.wav`, `tsnoroll.wav`, `ticeroll.wav` as **skid** sounds instead of `*slid.wav`!
    2. Continuous surface `RoadNoise` (`*roll.wav` scaled by speed) is **completely missing**!
    3. `PedWalk` footstep WAVs (`p*walk.wav`) are **never played**!
    4. `event_audio_cue()` (`L169`) plays `phitvehi.wav` (pedestrian splat!) for **bullet hits on vehicles**, instead of `wmgr1.wav` (vehicle/metal bullet hit) and `ricochet.wav` (ground/wall bullet hit)!
- **Exact Fix**: Parse `sfcaudio.def` and `entaudio.def` from VFS at arena load; add a continuous `RoadNoise` sink (volume/pitch scaled by `speed_mps / 40.0` while grounded and not skidding); map `Skid` strictly to `sfcaudio.def` `Skid` (`*slid.wav`/`*skid.wav`); play `PedWalk` footsteps on stride phase while on foot; map bullet-hit-vehicle to `wmgr1.wav`, bullet-hit-terrain/wall to `ricochet.wav`, and vehicle-hit-pedestrian to `phitvehi.wav`.

---

#### [P1-HUD-2] Speedometer Arc Unmirrored, `life_bar.bmp` & `targshld.tga` Unused (`crates/i82-ui/src/lib.rs:270, 1244-1274, 1344-1370`)
- **Evidence**:
  - Comparing `shots/real_1999/og_05.jpg` with `shots/p6_m10_driving_final.png`:
    - The right-side speedometer `zlogtmtr.tga` arc MUST be **horizontally flipped (`flip_x = true`)** so both orange arcs symmetrically curve upward away from the center car! Currently `SpeedDial` is unflipped.
    - `HudArtwork.life_bar` (`life_bar.bmp`, shaded beveled bar) is loaded at `L270` and **never assigned** to `InternalCondFill`/`ArmorCondFill` (which draw flat solid rectangles).
    - `targshld.tga` (shield indicator around targeted shielded vehicles) is never loaded or rendered in `TargetOverheadBox`.
    - `WeaponReload(idx)` (`L1684`) hardcodes `/ 0.8` instead of using `WeaponSlot::recharge_fraction()` (`1.0 - cooldown / (1.0 / fire_rate)`), breaking reload bars for slow-firing weapons (Mortar, Missiles, Karpoons, L.A.R.S.).
- **Exact Fix**: Set `ImageNode { flip_x: true, .. }` on `SpeedDial` (and align its clip box to grow from right-to-left or left-to-right matching `og_05.jpg`), apply `art.life_bar` to condition bars, display `targshld.tga` over targets with active shields, and use `w.recharge_fraction()` for `WeaponReload`.

---

#### [P1-PED-1] Pedestrian Animation Clips Wrong, `fptaurus.sbx` Unused, and Pedestrians Invincible (`crates/i82-client/src/lib.rs:2683`, `crates/i82-sim/src/pedestrian.rs`, `weapons.rs`)
- **Evidence**:
  - `docs/GAME_FEATURES_RE.md §3` & `taurus.sbx` 28 Softimage clips: `clip[20]` = Idle, `clip[7]` = Walk/Jog, `clip[0]` = Run, `clip[3]` = Jump, `clip[22]` = Shoot.
  - `crates/i82-client/src/lib.rs:2683-2694` uses `clip[15]` for Idle, `clip[20]` for Shoot, and `clip[0]` for ALL movement (never distinguishing Jog `clip[7]` vs Sprint `clip[0]`).
  - `fptaurus.sbx` (32 KB first-person Taurus arms + `.45` pistol) and `ped_arm1.sbx` (43 KB) in `i82.zfs` have **zero references** in the codebase — switching to `Interior` view on foot shows no first-person pistol/arms.
  - `crates/i82-sim/src/weapons.rs` & `lib.rs` NEVER test vehicle-vs-pedestrian collisions (cannot run over on-foot players) and NEVER test projectile/explosion hits against `pedestrian` or `remote_pedestrians` (on-foot players are completely invincible!).
  - `lib.rs:601`: `.45` handgun fires purely horizontally (`dir.y = 0.0`), ignoring camera/look pitch.
- **Exact Fix**: Fix clip mapping (`Idle=20, Jog=7, Run=0, Jump=3, Shoot=22, RollL=4, RollR=5`), spawn `fptaurus.sbx` attached to the camera when `OnFoot && Interior`, add pedestrian hitboxes (`r = 0.55 m, h = 1.8 m`) to vehicle collision (`phitvehi.wav` splat at `speed > 6 m/s`) and projectile/explosion/mine damage, and use camera pitch for `.45` aim direction.

---

#### [P1-WORLD-1] Static Water Plane Ignores `Water_Anim_Rate` / `Water_Tidal_Rate` (`crates/i82-render/src/scene.rs:251-285`)
- **Evidence**: All 34 `.msa` arenas specify `Water_Anim_Rate` (`0.20` on `m02`/`m05`/`m08`, `2.00` on `m01`/`m03`/`m10`, etc.) and `Water_Tidal_Rate`. `scene.rs:251-285` spawns a single static `Plane3d` quad with no `WaterSurface` marker, no UV tiling/scrolling, and no tidal Y oscillation.
- **Exact Fix**: Tag the water plane entity with `AnimatedWater { base_y, anim_rate, tidal_rate }`, tile UVs across `4096 m` (e.g. `64×64` repeats), and scroll `StandardMaterial.uv_transform` by `anim_rate * dt` + optional `sin(t * tidal_rate)` height bob.

---

#### [P2-ANIM-3] `VertexMorph` Discarded (`a_49swl1.sbx`) (`crates/i82-render/src/model.rs:725`)
- `a_49swl1.sbx` (Area 49 morphing mesh: 60 frames, 146 vertices) is parsed by `sbx.rs` but dropped at `model.rs:725` (`SbxNodeAnim::VertexMorph { .. } => None`).
- **Fix**: Store morph frames in an `SbxMorphMesh` component and interpolate `Mesh::ATTRIBUTE_POSITION` between adjacent keyframes each frame.

---

#### [P2-AUD-2] Missing Engine Start/Stop, Empty-Ammo Click, Rollover, and Native `[P]` Poetry Audio
- `VehiclePhysicsSpec.start_sound` (`elg5star.wav` / per-CDF `engine_start`) is stored in `vehicle.rs:197` and never played when toggling ignition ON (`I`/`S`), and `cdf.chassis.engine_stop` (`gearwalk.wav`) is not copied to `VehiclePhysicsSpec` at all.
- `wpnclick.wav` is preloaded (`i82-client/src/lib.rs:3708`) but never triggered when pressing fire on an empty weapon (`ammo == 0`).
- `carroll.wav` (`wav.zfs`) is never played on roof scrape/overturn.
- `[P]` Poetry (`i82-client/src/lib.rs:1356`) ONLY queues a WASM JS event — on native desktop builds it is a no-op instead of playing a random `Data/VO/gnta*.wav` clip.

---

#### [P2-HUD-3] Minor HUD Fidelity Polish vs `shots/real_1999/` & `i82sim.unpacked.dll`
- Radar sweep speed (`i82-ui/src/lib.rs:1760`) is `2.4 rad/s` (`2.6 s/rev`) instead of DLL's `14.4 steps/s × 5 deg = 1.2566 rad/s` (`5.0 s/rev`, `PHYSICS_RE.md §11.2`).
- Use `wpnicon2.bmp` Col 1 Rows 6–7 (`MPH` and `RPM x100` bitmap sprites) instead of plain text labels, and suppress reticle when no target/turret is active in Chase view (`shots/real_1999/og_05.jpg`).

---

## Area 4: Menus, Garage & Multiplayer (`crates/i82-server`, `crates/i82-sim/src/modes.rs`, `web/`)

#### [P0-GAR-1] Garage Omits Base Chassis Cost (`web/garage.js:353-373`) and Has No Budget/Weight/Duplicate-Shield Enforcement
- **Evidence**:
  - `crates/i82-server/src/lib.rs:75` sends `GarageVehicle.cost` (e.g. `$14,995` for Dover Lightning from `colightn.cdf`), but `web/garage.js:355-366` `computeTotals()` starts `let cost = engine_tier.cost + ...` and **never adds `car.cost || 0`**! A stock Lightning shows `TOTAL COST: $0` and exports `Cost = 0.00` into `.vdf`.
  - `web/garage.js:230` allows placing multiple identical passive shields (e.g. 2× `Flame_Shielding`) even though in 1999 only `Armor` (`garmor`) is stackable.
  - Neither `web/garage.js` nor `crates/i82-server/src/mp.rs` enforces host `Max_Value` (`$`), `Max_Weight` class limit (`Compact`/`Mid-size`/`Full-size`/`Truck`/`Any`), or the 10 `editgame.ldl` weapon restrictions (`restrict0..restrict9` in `strings.ldl`: No Weapons, No Specials, No Armor, No Shielding, No Slug, No Flame/Mortar, No Energy, No Rockets/Missiles, No Bumpers, No Droppers).
- **Exact Fix**:
  1. In `web/garage.js:355`, initialize `let cost = car.cost || 0;`.
  2. In `partAllowedInSpace` / `canPlace`, reject placing a `item_type === 2` shield (except `garmor`) if `this.state.placements` already contains `part.id`.
  3. Add a `validateAgainstRoomRules(rules)` helper in `garage.js` AND server-side `.vdf` validation in `mp.rs` on `ClientPacket::Join` / `State` returning `ServerPacket::Error` with the exact violation message (`strings.ldl` `maxvalue` / `restrict0..9`).

---

#### [P0-MP-1] Server-Assigned `Welcome.team` Ignored by Local Sim, No Team Selection or Team Chat (`mp.rs:514`, `i82-sim/src/lib.rs:197`, `web/app.js:849`)
- **Evidence**:
  - `crates/i82-server/src/mp.rs:514` auto-assigns `team = if peers.len() % 2 == 0 { 1 } else { 2 }` and sends it in `ServerPacket::Welcome { team, .. }`.
  - `web/app.js:849` does NOT forward `msg.team` to the WASM simulation, and `SimSession::from_arena_with_mode` (`crates/i82-sim/src/lib.rs:197`) hardcodes the local player's vehicle to `team = 1` (Blue)! Thus every even-numbered player who joins a Capture the Trout room is simulated on **Team 1 locally while peers see them on Team 2**, breaking Trout pickup, scoring, and radar ally/enemy colors!
  - Zero UI or packet exists for choosing/switching teams (`Blue`/`Red`/`Gold`/`Grey`, up to 4 teams per `editgame.ldl` `gameteamstextfield maxvalue 4`) or sending team-only chat (`groupswitch` in `launch.ldl`/`result.ldl`).
- **Exact Fix**:
  1. Expose `set_player_team(team: i32)` on `SimSession` + WASM bridge and call it immediately on `ServerPacket::Welcome` (and on team switch).
  2. Add `team: Option<i32>` to `ClientPacket::Join`, a `ClientPacket::SetTeam { team: i32 }` / `ServerPacket::PeerTeamChanged`, and `team_only: bool` on `ClientPacket::Chat` (filtered by server to matching `peer.team`).

---

#### [P0-MP-2] Match Timer, Win Condition Limits, and `potato_timer_sec` Are Stored in `RoomState` But Never Sent or Enforced (`mp.rs:149, 274`, `modes.rs:106-140`)
- **Evidence**:
  - `CreateRoomRequest` & `RoomState` (`mp.rs:42-59, 274-275`) accept and store `time_limit_min` and `potato_timer_sec`, and `web/app.js:1281` sends them — **but `ServerPacket::Welcome` (`mp.rs:149-160`) omits both fields!**
  - `ModeRuntime` (`crates/i82-sim/src/modes.rs:133`) hardcodes `potato.timer = 25.0`, has NO `time_limit_secs`, NO `score_limit` / `kill_limit` (`condtextbox` in `editgame.ldl`), NO `match_over` / `winner` detection, and NO post-match results screen (`result.ldl`).
- **Exact Fix**:
  1. Include `time_limit_min`, `potato_timer_sec`, `score_limit`, `auto_respawn`, `max_cost`, `max_weight`, and `restrictions: u32` bitmask in `CreateRoomRequest`, `RoomState`, `RoomSummary`, and `ServerPacket::Welcome`.
  2. Pass `time_limit_secs`, `score_limit`, and `potato_timer_sec` into `ModeRuntime::new()`, display countdown in `status_banner`, freeze combat and emit `MatchEnded { winner, scores }` when timer expires or a player/team hits `score_limit` (or `laps >= total_laps`), and show a `result.ldl`-styled post-match summary overlay with Rematch / Lobby buttons.

---

#### [P0-MP-3] Remote Peer Projectiles Drop `WeaponClass` (`mp.rs:101`, `i82-sim/src/lib.rs:451`)
- **Evidence**: `ClientPacket::Fire` (`mp.rs:101`) only transmits `{ origin, velocity, damage, splash, sound }`, and `SimSession::spawn_remote_projectile()` (`i82-sim/src/lib.rs:451`) guesses `if splash_radius > 1.0 { Rocket } else { Slug }`. Remote peers' Mortars (gravity arc!), Lasers, L.A.R.S. strikes, Flames, Karpoons (CHIP/HaVIK/MaGMA status effects!), Paint Sprayer, and Flares/Chaff are all downgraded to plain slugs/rockets!
- **Exact Fix**: Add `weapon_class: String` (and optional `target_peer_id: Option<u32>`) to `ClientPacket::Fire` / `ServerPacket::PeerFired` and dispatch the exact `WeaponClass` in `spawn_remote_projectile()`.

---

#### [P1-MP-4] Unauthenticated `SetMatch`, Fake Scoreboard Pings, and Unconstrained `[R]` Respawn Exploit (`mp.rs:688`, `modes.rs:170`, `i82-sim/src/lib.rs:416`)
- **Evidence**:
  - `ClientPacket::SetMatch` (`mp.rs:688-702`) does NOT check `r.host_peer_id == Some(peer_id)` — any non-host client can forcibly switch everyone's arena/mode mid-match!
  - `ScoreRow.ping_ms` (`modes.rs:170, 224`) is hardcoded (`0` local, `18`/`22` fake constant for peers/bots) — zero RTT ping measurement.
  - `SimSession::respawn_player_vehicle()` (`lib.rs:416`, bound to `[R]`) has zero guard against respawning while alive, carrying the enemy Trout, or holding the Hot Potato (allowing instant teleport back to spawn or dodging damage/potato!).
- **Exact Fix**:
  1. Require `r.host_peer_id == Some(peer_id)` in `ClientPacket::SetMatch` (return `ServerPacket::Error` otherwise).
  2. Add lightweight `ClientPacket::Ping { ts_ms }` -> `ServerPacket::Pong { ts_ms }` every 3s, reporting real `ping_ms` in `PeerState`/`ScoreRow`.
  3. Restrict `[R]` manual respawn to `destroyed || overturned || stuck (speed < 1.0 for 2s)` with a 5s cooldown, and drop any carried Trout / count a death if used while holding Hot Potato; respect room's `auto_respawn` toggle.

---

#### [P2-MP-5] Missing Pre-Match Staging Room (`launch.ldl`) & Synchronized Launch
- Joining a multiplayer room currently jumps straight into live gameplay without a `launch.ldl` staging view where players pick teams, verify their vehicle passes room restrictions, toggle Ready, and wait for Host Launch (when `launchswitch` / synchronized launch is enabled in `editgame.ldl`).
- **Fix**: Add optional `launched: bool` state to `RoomState` (default `true` for 24/7 official rooms, `false` when host enables Synchronized Launch), with `ClientPacket::SetReady` / `ClientPacket::StartMatch` (host-only) and a DynaDyne `launch.ldl` pre-match lobby screen in `web/index.html` + `web/app.js`.

---

## Recommended Wave 7 Implementation Order

1. **Track A — Vehicle Physics (`crates/i82-sim`, `crates/i82-formats`)**: `P0-PHYS-1` (Burnout + cubic low-RPM curve + 1×/10× multipliers) -> `P0-PHYS-2` (Stabilizer 4-wheel skid gate + remove fake angular damping) -> `P0-PHYS-4` (2-pass RK2 + 80 Hz player sub-step + skid latch + remove Y clamp) -> `P0-PHYS-5` (RPM free-rev coupling + trans gear lockout + engine damage table) -> `P0-PHYS-3` (OBB car-vs-car & torque wall collisions) -> `P1-PHYS-6/7`, `P2-PHYS-8`.
2. **Track B — Weapons, Specials, Shields & Pedestrian (`crates/i82-sim`, `crates/i82-client`)**: `P0-WPN-1` (4 broken shield IDs + armor double-count + CHIP/Surge routing) -> `P0-WPN-2` (fix `wlmgun.wav` sound override) -> `P0-WPN-3` (Laser capacitor beam + Flame 12s stream) -> `P0-WPN-4` (L.A.R.S. vertical orbital beam) -> `P0-WPN-5` (Flare vs Chaff split + physical decoys) -> `P1-WPN-6/7/8` & `P1-PED-1`.
3. **Track C — Animations, HUD & Audio (`crates/i82-render`, `crates/i82-ui`, `crates/i82-audio`, `crates/i82-client`)**: `P0-HUD-1` (`wpnicon2.bmp` + exact `wpnicon1`/`shldicon` mapping + 6-weapon/5-special rows) -> `P0-ANIM-1` (45 UV-animated `.sbx` materials) -> `P0-ANIM-2` (92 node-animated arena `.sbx` props) -> `P0-AUD-1` (`SfcAudio.def` RoadNoise/Skid/PedWalk + `EntAudio.def` `wmgr1`/`ricochet`/`phitvehi`) -> `P1-HUD-2`, `P1-WORLD-1`, `P2-ANIM-3`, `P2-AUD-2`, `P2-HUD-3`.
4. **Track D — Garage & Multiplayer (`crates/i82-server`, `crates/i82-sim/src/modes.rs`, `web/`)**: `P0-GAR-1` (base chassis cost + unique shields + room restrictions) -> `P0-MP-1` (`Welcome.team` wiring + team select/chat) -> `P0-MP-2` (match timer + score limit + `potato_timer_sec` + end screen) -> `P0-MP-3` (preserve `WeaponClass` in `Fire`) -> `P1-MP-4`, `P2-MP-5`.
