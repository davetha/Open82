# Interstate '82 — Wave 8 Continuous 1:1 Parity Audit Report

Audited directly against the original 1999 game artifacts (`.game-data/re/i82sim.unpacked.dll` image base `0x10000000`, `.game-data/i82/I82ShellDll.dll`, `.game-data/i82/ais*.cfg`, `.game-data/i82/i82.zfs`, `wav.zfs`, `bmp.zfs`, `tga.zfs`, `Data/VO/`, and `shots/real_1999/og_05.jpg`) and the post-Wave-7B codebase (`crates/i82-sim`, `crates/i82-render`, `crates/i82-ui`, `crates/i82-audio`, `crates/i82-client`, `crates/i82-formats`, `crates/i82-server`, `web/`).

Zero Rust or JS source files were modified by this audit. Every finding below cites primary evidence (exact x86 DLL virtual addresses, shipped archive filenames, and exact Rust/JS file paths and line numbers).

---

## Executive Priority Summary

| Priority | Count | Highest-Impact Wave 8 Gaps |
|---|---|---|
| **P0** (Core feel & gameplay parity) | **11** | 80 Hz player sub-step + true 2-stage RK2 between Pass 1 & Pass 2 (`0x100625b6`, `0x10100cd0`, `0x10101170`); Landing/ramp physics bugs (upright bumper-scrape snagging, premature airborne flag, missing 30 m fatal fall & landing `SUSPENSI` damage, `0.55 m` vs `1.5 m` bridge step-up); `slope_cutoff` misapplied to lateral grip + `wheel+0x1d0` is per-wheel `400x` water drag; OBB car-vs-car lever-arm (`horiz` vs `contact_pt`) & missing Baraff rotational denominator + front-arc contact bonus gate; Discrete 2.5%-bucket/25%-roll internal component damage tables (`0.0` dead engine/brakes); AI bot navigation & combat overhaul (9 `.aim` 3D navmeshes, `HANDLE_AVOID_CLSN`/`HANDLE_REVERSE`, multi-weapon cycling + target locks, CTF bots firing at their own home base, Hot Potato bots fleeing `nearest_other` instead of `whoHasPotato`, regen-pad seeking); Underground fog/lighting altitude transitions (`m01`/`m04`/`m08`/`m09`/`m12`); Interactive `Gate_Object` doors (6 STFs) & `Switch_Object` (`aastsw00.stf`) currently frozen as solid BSP walls; Weapon-destructible & exploding arena structures (`aaeptwr1.stf` 10k HP `Explodes`, `a_vctlr1.stf` 5k HP, `a_mlgwl1..4.stf` `Death_Sound`); Dead audio hooks in `i82-audio` (`surface_roll_wav`, `ped_footstep_wav`, `mode_announcement_wav` have zero callers in `i82-client`/`web/app.js`); Hot Potato countdown (`ckalarm1.wav`) + Capture the Trout audio/VO callouts (`sirenon`/`magping`/`bcheerup`/`Data/VO/antrav*.wav`) |
| **P1** (High-visibility fidelity) | **9** | Analog steering corrupted by digital `0.3` keyboard ramp + unauthentic `SUSPENSI` steer scaling (`0x100fd44c`, `0x10067e80`); Reverse gear controller `4.0 m/s` hysteresis & `0.1*mass` off-engine hold (`0x100ff7b0`, `0x10064780`); Handbrake & longitudinal wheelspin skid latch (`0x100cbeb0`, `0x100cce88`); Named 1999 bot rosters & personalities from `ais*.cfg` (`Stubbs`, `Radiator Mother`, `The Chef`, etc.) + `mbrawl.slc`/`mpotat.slc` tactics; Unplayed `.msa` `Global_Env_Sound` ambient loops & timed one-shots (`m01`/`m06`/`m12`); `zlogtmtr.tga` right speedometer arc mirrored backwards + missing `0xff585858` unlit segment backdrop (`0x101527a8`, `shots/real_1999/og_05.jpg`); 4-corner converging `lockgraf.tga` animation + unused `target_t.tga`/`t_rect3.tga` (`0x10153205..0x101537a9`); Engine audio `engine_stock` vs `engine_performance` tier selection, ignition crank/stop timers (`0x1007c6ae`), & 6 unplayed drivetrain/component damage WAVs (`engndmg`/`brakdmg`/`suspdmg`/`trnsdmg`/`eexodama`/`eexonost`); Police siren (`siren.wav`/`sirenon`/`sirenoff`) + `alrmshld.wav` shield deflection + `ckradar0.wav` radar warning + `ricochet.wav`/`phitvehi.wav`/`carroll.wav`/`wpnclick.wav` |
| **P2** (Polish & completeness) | **4** | `Traffic_Light` (`aastplt1.stf` in `m05`) signal cycling & `Breakaway_Sound` audit (`btoysdes`/`bgantatt`/`bcactusx`/`bchainlk`); `editgame.ldl` weapon restriction bitmasks (`restrict0..9`), `Max_Value`, `Max_Weight` validation & `launch.ldl`/`result.ldl` staging/post-match flow; Real RTT ping (`ClientPacket::Ping`/`Pong`) & `[R]` respawn abuse guard; Native desktop `[P]` Taurus poetry (`Data/VO/gnta*.wav`) & `wpnicon2.bmp` bitmap `MPH`/`RPM x100` captions + Chase-view reticle hiding |

---

## Area 1: Deep Vehicle Physics & Collision Parity (`i82sim.unpacked.dll` vs `crates/i82-sim/src/vehicle.rs`, `world.rs`, `lib.rs`)

### [P0-PHYS-1] Missing 80 Hz Player Sub-stepping & True 2-Stage RK2 Between Pass 1 and Pass 2 (`0x100625b6`, `0x10100cd0`, `0x10101170`, `0x10105890`, `0x10105970`)
- **Original 1999 DLL Evidence**:
  - `Vehicle::UpdatePhysics` (`0x100625b6..0x10062637`) sub-steps the player vehicle at **`80 Hz`** (`ds:0x1022d238 = 80.0f`, `dt = 0.0125 s`) and AI vehicles at **`40 Hz`** (`ds:0x1022d234 = 40.0f`, `dt = 0.025 s`).
  - Pass 1 (`RigidBody::Pass1` `0x10100cd0` -> `0x10105c20` -> RK2 stepper `0x10105890`) integrates Buffer 1 (suspension, rear drive, gravity, 8-corner bumpers) via a 2-stage predictor (`y_tmp = y + dt*f1(y); y += dt*f1(y_tmp)`), updating **position, linear velocity, body angular velocity, AND orientation quaternion `q`**, and immediately rebuilds the rotation matrix (`0x10101013..0x10101022`) and `I_world_inv` (`0x10101035`) **before** Pass 2 runs.
  - Only AFTER Pass 1 updates orientation and velocity does `0x10064490` accumulate Pass 2 forces (tire traction, braking, rolling resistance, aerodynamic drag), followed by `RigidBody::Pass2` (`0x10101170` -> `0x10105c40` -> `0x10105970`: `y_tmp = dt*f2(y); y += dt*f2(y_tmp)` without double-adding `v*dt` to position).
- **Current Implementation Gap**:
  - `crates/i82-sim/src/lib.rs:27, 1208`: All vehicles run a single `60 Hz` step (`FIXED_DT = 1.0 / 60.0`); there is no `80 Hz` sub-step for the player vehicle.
  - `crates/i82-sim/src/vehicle.rs:555-610`: Pass 1 updates `v.velocity` and `v.angular_velocity` using 1st-order Euler and **does NOT integrate `v.position` or `v.rotation` between Pass 1 and Pass 2** (`rot_mat = Mat3::from_quat(v.rotation)` at line 568 reuses the stale pre-Pass-1 orientation!).
- **Exact Targets**: `crates/i82-sim/src/lib.rs:27, 1208`, `crates/i82-sim/src/vehicle.rs:555-615`.
- **Fix**: Sub-step player vehicles at 80 Hz (`2` sub-steps of `dt * 0.5` when `dt > 0.014`, or native 80 Hz accumulator), integrate `(position, velocity, omega_body, rotation)` via the exact 2-stage RK2 predictor in Pass 1 (rebuilding `rot_mat` before Pass 2), and apply Pass 2's incremental RK2 update without double-integrating `v * dt`.

---

### [P0-PHYS-2] Landing Compression, Ramp Launch Pitch/Bounce Bugs & Missing 30 m Fatal Fall (`0x1006081c`, `0x10062f8b..0x100632fd`, `0x10064bc0`, `0x100cc2b0`, `0x100e1550`)
- **Original 1999 DLL Evidence**:
  - **Underbody corners (`0x1006081c..0x10060841`)**: While alive (`(flags_0x19c & 0x20000000) == 0`), **only roof/hood corners `4..7`** are probed against terrain/ramps. Underbody corners `0..3` are ONLY enabled once the car is destroyed (`0x20000000`).
  - **Bumper scraping friction (`0x10064bc0..0x1006502d`)**: ONLY applied when destroyed OR inverted (`dot(vehicle_up, ground_normal) < 0`), scaled by `-dot(up, n)` when alive, and accumulated into **Pass 2 (Buffer 2)** with full `r × F_fric` torque.
  - **Airborne flag (`0x10062f8b..0x10063094`)**: Bit `0x4` (`airborne`) is set ONLY when **ALL 4 wheels** have `wheel+0x180 != 0` (`wheels_on_ground == 0`).
  - **Landing damage, `SUSPENSI` blowout & 30 m fatal fall (`0x1006304c..0x100632fd`)**:
    - Tracks peak airborne height `Vehicle+0xa04 = max(Vehicle+0xa04, pos.y)`.
    - On touchdown (bump-stop bottomed out `[ebp-0x78] != 0` OR corner hit `[ebp-0x3c] != 0`):
      - If `peak_y - pos.y > 30.0 m` (`ds:0x1022d308 = 30.0` f64): **instant vehicle destruction** (`vtable+0x88` at `0x10063129`).
      - Computes `v_imp = -dot(v, n)`. If `v_imp > 20.0`, deals `5 * v_imp * (v_imp - 20.0)`; if inverted (`dot(up, n) < 0`) and `prev_speed > 10.0`, adds `5 * prev_speed * (prev_speed - 10.0)`.
      - If landing damage `> 3000.0` (`0x1022d314`) and bump-stop triggered, rolls `rand() % 100 < (dmg - 3000) * 0.015` (`0x1022d318`) to degrade `SUSPENSI` by 1 tier (`0x100632e5..0x100632f8`).
  - **Ramp/bridge step-up clearance (`0x100cc4be`, `0x100e1550`)**: `Wheel::RaycastGround` passes `full_droop_probe.y` to `TerrainCluster::GetHeight`, which casts downward from **`query_y + 1.5 m`** (`ds:0x1023029c = 1.5f`).
- **Current Implementation Bugs**:
  - `crates/i82-sim/src/vehicle.rs:519-546`: Enables underbody corners `0..3` whenever `up_world.y < 0.35` (steep jumps/ramps!), applies high `4.0 * f_n` scraping friction on **EVERY** corner touch (even upright ramp transitions!) directly into `force_pass1` with **zero torque** — causing nose-snags and bizarre pitch kicks on ramp entries and hard landings.
  - `crates/i82-sim/src/vehicle.rs:511`: Sets `v.grounded = wheels_on_ground >= 2` instead of `wheels_on_ground > 0`, prematurely flipping into `free_rev_mode` while rear wheels are still pushing off a ramp lip!
  - `crates/i82-sim/src/vehicle.rs:442` & `crates/i82-sim/src/world.rs:530`: Wheel probe uses `hub_world.y + 0.35` and `world.rs:530` caps `max_step_up = pos.y + 0.55` (total `0.90 m` vs DLL's `1.5 m`), causing steep ramp lips (`a_eramp1`/`a_eramp3`/`a_eramp5`) to miss or jump discontinuously into a `v_comp` damper spike.
  - `crates/i82-sim/src/vehicle.rs`: Missing `peak_airborne_y`, `30.0 m` fatal fall check, inverted roof-landing damage, and `SUSPENSI` bottom-out damage roll; also has an artificial `f_spring.min(mass * g * 4.5)` cap (`L457`) and `v_comp.clamp(-12, 12)` (`L451`) absent from `0x100cc682..0x100cc786`.
- **Exact Targets**: `crates/i82-sim/src/vehicle.rs:437-550, 621-629`, `crates/i82-sim/src/world.rs:530`.

---

### [P0-PHYS-3] `slope_cutoff` Misapplied to Lateral Cornering Grip & `wheel+0x1d0` Is Per-Wheel `400x` Water Submersion Drag (`0x100cb455..0x100cb4f5`, `0x100ccb90`, `0x100ccdf4`, `0x100ccf6a`)
- **Original 1999 DLL Evidence**:
  - **Lateral vs Longitudinal Slope Cutoff**: `Wheel::ClampTractionForce` (`0x100ccb90..0x100ccc5e`, called ONLY for drive at `0x100cca42` and brake at `0x100ccdde`) multiplies `N_eff` by `slope_factor = max(0, 1 - 7.4626865 * (1 - normal.y))`. In `Wheel::ComputeTractionForce` (`0x100ccde6..0x100cce85`), lateral cornering force `F_lat` calls `Wheel::GetEffectiveNormalForce` (`0x100ccc70`) **WITHOUT `slope_factor`**.
  - **True Meaning of `wheel+0x1d0` (`0x100cb455..0x100cb4f5`, `0x100ccf6a..0x100ccf8f`)**: Disassembly proves `wheel+0x1d0` is **NOT** a blown tire — it is cleared every tick (`0x100cb45b`), set to `1` (`0x100cb4ef`) whenever the terrain cell has the water bit (`cell+0x4c` bit 11) AND `tire_bottom.y < g_water_level` (`ds:0x102ee4c8`). Inside `Wheel::ComputeTractionForce` (`0x100ccf7a..0x100ccf89`), `wheel+0x1d0 == 1` multiplies that wheel's rolling resistance by **`20.0 * wheel_drag_scale(20.0) * surface.rolling_resistance = 400.0 * rolling_resistance`**!
- **Current Implementation Bugs**:
  - `crates/i82-sim/src/vehicle.rs:471-473`: Applies `slope_factor` to `f_grip` and `f_skid` globally, zeroing out **lateral** grip on banked hills and steep ramps (`> 30 deg`) so cars slide sideways off banks.
  - `crates/i82-sim/src/vehicle.rs:586-590`: Uses an unauthentic whole-chassis exponential slowdown `v.velocity *= 1.0 - (depth * 1.45 * dt)` instead of per-wheel `400.0 * rolling_resistance` drag (which naturally pulls the car toward whichever wheels dip into water).
- **Exact Targets**: `crates/i82-sim/src/vehicle.rs:471-473, 586-590, 1132`.

---

### [P0-PHYS-4] Vehicle-vs-Vehicle OBB Lever-Arm Bug, Missing Baraff Rotational Denominator & Ungated `contact_damage_bonus` (`0x100a1da0`, `0x10102860`, `0x101d0d35`)
- **Original 1999 DLL Evidence**:
  - `ComputeCollisionImpulse` (`0x100a1da0`) uses the full Baraff denominator `inv_mA + inv_mB + (rA × n)^2 / I_col_A + (rB × n)^2 / I_col_B` using the **actual OBB contact point** `r = flatten_y(p_contact - cg)` normalized to `|r| = 1.48 m` (`0x102308a8`), plus persistent overlap escalation (`j *= (iter + 5) * 0.2` + `[1.0, 1.6, 2.9, 4.7] m/s`, `0x101d0d35`, `0x1027a580`).
  - Front bumper / Carbide Cutters bonus only triggers when the impact normal lies within the front arc (`dot(n, forward) > 0.832`).
- **Current Implementation Bugs**:
  - `crates/i82-sim/src/vehicle.rs:696`: `let impulse = -1.60 * sep_vel / inv_sum;` omits the rotational inertia term from the denominator (over-impulsing off-center hits).
  - `crates/i82-sim/src/vehicle.rs:701-704`: Computes `r_vec_a = horiz.normalize_or(n) * 1.48` (center-to-center vector instead of `p_contact - cg`!). On a T-bone or fender clip where `horiz` aligns with `n`, `r_vec_a.cross(n) ≈ 0` — producing **zero realistic spinout torque**!
  - `crates/i82-sim/src/vehicle.rs:724-725`: Adds `contact_damage_bonus` (`2,600` for Carbide Cutters!) on **all** collision directions (even when rear-ended!), missing the `n.dot(forward) > 0.832` front-arc gate.
- **Exact Targets**: `crates/i82-sim/src/vehicle.rs:680-730`.

---

### [P0-PHYS-5] Internal Component Damage Uses Linear Continuous Decay Instead of 1999's 2.5%-Bucket / 25%-Roll Discrete Failure Tables (`0x10079328..0x100794b4`, `0x1026d5d0`, `0x1026d618`)
- **Original 1999 DLL Evidence**:
  - Confirmed: `i82sim.unpacked.dll` uses a **single global `Armor` pool (`+0x1c8`) + single `Internal` pool (`+0x1cc`)** — NOT separate Front/Rear/Left/Right directional armor pools (`0x1006dae0..0x1006dc40`, `0x10079328..0x100794b4`).
  - When damage overflows `Armor` into `Internal`, `ApplyDamage` (`0x100793a2..0x100794b4`) divides `Internal` into **40 buckets of `2.5%` each** (`floor(internal / max_internal * 10000 / 250)`, `0xfa = 250` at `0x1007937f`). For every bucket crossed, it rolls a **`25%` chance** (`ds:0x1022dad8 = 25.0`, `0x10079469`) to pick a random component (`ENGINE__`, `TRANSMIS`, `SUSPENSI`, `BRAKES__`) and decrement its discrete health tier (`4 -> 3 -> 2 -> 1 -> 0`, wrapping to the next live component if already `0`, `0x1006d920`).
  - **Exact discrete degradation tables**:
    - `ENGINE__` (`0x1026d5d0`): `[0.0, 0.20, 0.60, 0.85, 1.0]` — **tier 0 = completely dead engine (0% power!)** and plays `eexodama.wav` (`0x1007d104`).
    - `BRAKES__` (`0x1026d618`): `[0.0, 0.25, 0.50, 0.75, 1.0]` — **tier 0 = total brake failure (0% braking!)** and plays `brakdmg.wav` at volume `[100, 80, 60, 40, 0]` (`0x1026c870`).
    - `TRANSMIS` (`0x1007ce30..0x1007ce6f`): caps max gear (`4/3 -> 4th`, `2 -> 3rd`, `1 -> 2nd`, `0 -> 1st`) with **NO extra power multiplier**; plays `trnsdmg.wav` on shifts when `< 4` (`0x1007d149`).
    - `SUSPENSI` (`0x10062c1e`, `0x1026c880`): triggers suspension clunk (`suspdmg.wav`) above travel-delta thresholds `[0.02, 0.05, 0.10, 0.15, 0.30]`; does NOT scale `steer_angle`.
- **Current Implementation Bugs**:
  - `crates/i82-sim/src/vehicle.rs:212-222`: `InternalDamage::apply_damage` deterministically adds `amount / 2500.0` to `seed % 4` on every hit (ignoring the 2.5% bucket / 25% roll).
  - `crates/i82-sim/src/vehicle.rs:376-378, 412`: Uses continuous linear floors (`engine_health >= 0.45`, `brake_health >= 0.50`) so engines and brakes can NEVER fail completely, and invents an unauthentic `trans_health = 1.0 - 0.40 * transmission` power penalty.
- **Exact Targets**: `crates/i82-sim/src/vehicle.rs:205-238, 350, 376-415`.

---

### [P1-PHYS-6] Analog Steering Corrupted by Keyboard Digital Ramp & Unauthentic `SUSPENSI` Steer Reduction (`0x100fd44c..0x100fd697`, `0x10067e80`)
- **Original 1999 DLL Evidence**:
  - `Vehicle::UpdateSteering` (`0x10067e80..0x10067f7a`) confirms there is NO per-chassis `Turn_Radius` override: every chassis uses `steer_rad = 0.78539819 (pi/4) * steer_input * max(0.1, 1.0 - |v_fwd| * 0.0217)` and does **NOT** scale by `SUSPENSI`.
  - `CInputBinding::update` (`0x100fd44c..0x100fd697`) bypasses the keyboard `0.3` jump / `2.0/s` ramp / `4.0/s` recenter for analog devices (`device_type == 3 || 5`), feeding raw `[-1, +1]` directly into `sign(x) * x^2`.
- **Current Implementation Bugs**:
  - `crates/i82-sim/src/vehicle.rs:334-352`: Runs the digital `0.3`-kick keyboard ramp on **all** `input.steer` values (destroying gamepad/wheel analog steering precision with a deadband at `0.05` and sudden jump to `0.3`), and multiplies `v.steer_angle` by `susp_health = 1.0 - 0.35 * internal_damage.suspension`.
- **Exact Targets**: `crates/i82-sim/src/vehicle.rs:200, 334-354`. Add `pub steer_is_analog: bool` to `VehicleInput` so analog axes bypass the digital ramp, and remove `* susp_health` from `v.steer_angle`.

---

### [P1-PHYS-7] Reverse Gear `4.0 m/s` Hysteresis, Engine-Off Brake Scale & `0.1 * mass` Static Hold (`0x100ff6c0..0x100ff8c8`, `0x10064780`)
- **Original 1999 DLL Evidence**:
  - Default auto-reverse controller (`0x100ff7b0..0x100ff8c8`, mode 1): uses a **`4.0 m/s`** speed threshold (`0x40800000`) when engine is running, **`±0.4`** input threshold (`0x10230818`/`0x1023081c`), and linear ramp `(speed - 1.0) / 3.0` between `1..4 m/s`; when engine is off (`0x100ff73a`), brake is multiplied by `0.75` and `Vehicle::ApplyWheelTractionForce` (`0x10064780..0x1006479b`) passes a static holding drag of **`0.1 * mass`** (`0x1022d2a8`).
- **Current Implementation Gap**: `crates/i82-sim/src/vehicle.rs:365-373` flips abruptly into reverse at `v_fwd <= 0.8` with `brake_in > 0.05` (no `1..4 m/s` hysteresis transition and no `0.1 * mass` off-engine/stalled holding force).
- **Exact Targets**: `crates/i82-sim/src/vehicle.rs:365-375, 1130-1140`.

---

### [P1-PHYS-8] Handbrake Low-Speed Skid Clear & Missing Longitudinal Wheelspin Latch (`0x100cbeb0..0x100cc000`, `0x100cce88`)
- **Original 1999 DLL Evidence**:
  - `Wheel::ComputeTractionForce` (`0x100cce88..0x100cced8`) rescales `(F_lat, F_brake)` to the friction circle WITHOUT clearing `wheel+0x19a` (skid flag).
  - `Wheel::UpdateSkidState` (`0x100cbeb0..0x100cc000`) latches `wheel+0x19a = 1` when handbrake is held, drive/brake saturates grip, `|v_loc_x| > 5.0 m/s`, OR rear wheel surface speed `v_wheel = wheel_rpm * (pi/30) * R` opposes `v_loc_z` OR `|v_wheel| - |v_loc_z| > 5.0 m/s`.
- **Current Implementation Bugs**:
  - `crates/i82-sim/src/vehicle.rs:1121-1129`: Inside the combined friction-circle clamp, sets `v.wheel_skidding[i] = v_pt_wheel.length_squared() > 2.0;` — which **clears `wheel_skidding` even while `hb_wheel` (handbrake) is held** at low speeds! Also omits the `|v_wheel| - |v_loc_z| > 5.0` longitudinal wheelspin latch from `0x100cbf71..0x100cbff4`.
- **Exact Targets**: `crates/i82-sim/src/vehicle.rs:1104-1131`.

---

## Area 2: AI Bot Driving & Combat (`ais*.cfg`, `*.aim`, `*.slc`, `i82sim.unpacked.dll` vs `crates/i82-sim/src/modes.rs`, `lib.rs`)

### [P0-AI-1] Zero `.aim` 3D Navigation Mesh Support & Zero Obstacle Avoidance / Stuck-Reverse Recovery (`m01..m15.aim`, `0x100191d0..0x100193ed`)
- **Original 1999 Assets & DLL Evidence**:
  - 9 multiplayer arenas ship precomputed **`version:2` 3D navigation meshes (`.aim`)** inside `i82.zfs` (referenced in `AI_Mesh { file: "mXX.AIM" }`): `m01.aim` (1.16 MB, 7,455 nodes), `m03.aim` (735 KB), `m04.aim` (1.05 MB), `m05.aim` (487 KB), `m07.aim` (381 KB), `m09.aim` (81 KB), `m12.aim` (923 KB), `m14.aim` (701 KB), `m15.aim` (381 KB).
  - `i82sim.unpacked.dll` registers **23 discrete AI tactics/handlers** at `0x10018e40..0x100193ed`: `TERRAIN_ATTACK`, `MESH_ATTACK`, `TACTIC_RAM`, `TACTIC_RAM_ONLY`, `TACTIC_BRAVE`, `TACTIC_GUNNER`, `TACTIC_MIN_MAX`, `TACTIC_MIN_MAX_MESH`, `HANDLE_MIN_MAX_MESH_ATTACK`, `HANDLE_MIN_MAX_MESH_EVADE`, `TACTIC_FLEE`, `TACTIC_CIRCLE`, **`HANDLE_REVERSE`** (`0x100191d0`), **`HANDLE_AVOID_CLSN`** (`0x10019200`), `HANDLE_PATH_TO_TARGET`, `HANDLE_FOLLOW_PATH_TO_TARGET`, `DO_SEARCH`, `DO_EVADE_SEARCH`, `DO_RACE_SEARCH`.
- **Current Implementation Gap**:
  - `crates/i82-sim/src/modes.rs:640-738` (`compute_bot_input`) drives in a pure straight line toward `goal` with zero `.aim` navmesh parsing, zero wall/building whisker probes, and zero unstuck reverse recovery (when wedged nose-first into a wall at `speed == 0`, `forward_dot > -0.2` holds `throttle = 0.78` indefinitely!).
- **Exact Targets**: New `crates/i82-formats/src/aim.rs` (parse `version:2` `.aim` graph), `crates/i82-sim/src/modes.rs:640-738`, `crates/i82-sim/src/lib.rs:1141-1154`.
- **Fix**: Parse `.aim` navmeshes (or build lightweight A* over `.aim` nodes + open-terrain fallback), add 3-ray forward whisker collision avoidance (`HANDLE_AVOID_CLSN` via `world.resolve_horizontal_collision`), and add a per-bot `stuck_timer` triggering a 1.5 s reverse+counter-steer recovery (`HANDLE_REVERSE`).

---

### [P0-AI-2] Bots Only Ever Fire Weapon Slot 0 With `None` Target Lock & Zero Multi-Weapon/Special Usage (`0x1002685f..0x100268d2` vs `crates/i82-sim/src/lib.rs:1155-1174`)
- **Original 1999 DLL Evidence**:
  - `AI::UpdateWeapons` (`0x1002685f..0x100268d2`) loops over **all** equipped weapons in `veh+0x370+0x20+ecx*4`, evaluates each weapon's firing arc (`vtable+0xb4`, tolerance `0.2` = `0x3e4ccccd`, including friendly-fire checks), and fires all valid weapons (front guns, aimed turrets, locked missiles, and rear mine/oil/fire/paint droppers when pursued).
- **Current Implementation Bug**:
  - `crates/i82-sim/src/lib.rs:1161-1171`: Hardcodes `if let Some(slot) = self.vehicle_weapons[vi].first_mut()` and passes `None` for `locked_target`! Bots **never** fire weapon slots `1..5` (rockets, IR/Radar missiles, mortars, flamethrowers, mines, oil droppers, Karpoons), never achieve missile lock, never aim turrets, never lead moving targets, and never trigger specials (`NO2`, `Flare`, `Chaff`, `Fire-X`, `SuCCLeR`).
- **Exact Targets**: `crates/i82-sim/src/lib.rs:1155-1175`, `crates/i82-sim/src/modes.rs:640-738`.

---

### [P0-AI-3] Broken Mode-Specific AI in Capture the Trout, Hot Potato & Missing Regen-Pad Seeking (`mbrawl.slc`, `mpotat.slc`, `0x100078c4`, `0x10026950` vs `crates/i82-sim/src/modes.rs:650-730`)
- **Original 1999 Assets & DLL Evidence**:
  - `mbrawl.slc` (40.9 KB) and `mpotat.slc` (43.1 KB) in `i82.zfs` implement the retail multiplayer AI FSMs with explicit primitives: `nearestRegen` / `isNearestRegen` / `ammoLesser` / `regen1..8` (bots actively route to Regen Pads when low on HP or ammo, validated at `0x100078c4`), `whoAttacked` / `whoRammed` (`0x10026950` retaliation memory), `isPotato` / `whoHasPotato` / `nearestPotatoTarget`, and `TACTIC_CIRCLE` / `TACTIC_MIN_MAX` / `TACTIC_RAM` / `TACTIC_FLEE`.
- **Current Implementation Bugs in `crates/i82-sim/src/modes.rs:650-730`**:
  1. **Capture the Trout (`L651-668, 720-728`)**:
     - When a bot is carrying the enemy Trout, `goal` is set to its **own home base** (`world.trout_zones`), and `L720-728` unconditionally sets `should_fire = true` when `dist < 85 && forward_dot > 0.92` — **making Trout-carrying bots shoot at their own home base**!
     - Bots never chase an enemy carrying their team's stolen Trout (zero defensive recovery) and never escort a friendly Trout carrier.
  2. **Hot Potato (`L669-687`)**:
     - Non-carrier bots flee from `nearest_other` (ANY car!) instead of fleeing specifically from `p.carrier_vehicle_id` (`whoHasPotato`) — causing non-potato bots to flee from each other straight into the actual potato carrier!
  3. **No Regen-Pad Seeking**: Bots never divert to `world.regen_pads` even at `< 25%` HP or `0` ammo, and have no `whoAttacked` retaliation or `TACTIC_CIRCLE`/`TACTIC_RAM` tactical variety.
- **Exact Targets**: `crates/i82-sim/src/modes.rs:640-738`.

---

### [P1-AI-4] Unloaded `ais*.cfg` Named Bot Rosters & Per-Bot Skill/Aggression Profiles (`.game-data/i82/ais*.cfg`)
- **Original 1999 Asset Evidence**:
  - `ais.cfg` (575 B) and `ais00.cfg..ais06.cfg` store the 16 canonical Interstate '82 bot rosters (`Stubbs`, `Radiator Mother`, `Griffin Farquar`, `The A Group`, `The Chef`, `Dr. Wrinkles`, `Mr. Citrus`, `Blue Llama`, `Lillian Chill`, `Them!`, `Magram Private Dick`, `Night Writer`, `Romeo Dare`, `Ice Trey`, `BDJ & the Boar`, `Sprocket`, plus `Golfer1..3` in `ais00.cfg` for Country Club and `Ping Envy` in `ais04.cfg`) with 5 integer attributes per bot (`personality/tactic`, `vehicle_idx`, `skill`, `team/paint`, `active`).
- **Current Implementation Gap**: `crates/i82-sim/src/lib.rs` spawns bots with generic names and uniform hardcoded driving parameters (`throttle = 0.78`, fixed fire cone `0.92`).
- **Exact Targets**: New parser in `crates/i82-formats` + bot spawning in `crates/i82-sim/src/lib.rs:230-310`.

---

## Area 3: Arena Interactables, Special Props & Sky/Lighting (`m01..m15.msa`, `*.stf` vs `crates/i82-render`, `crates/i82-sim`, `crates/i82-audio`)

> Note: Audit confirmed `crates/i82-render/src/scene.rs:342-355` **already spawns** `msa.lights` (`Light_Object_Header`, including the 102 blue sewer point lights in `m04`/`m09`), `AnimatedWater`, `AmbientPropAnimNode`, and `SbxUvAnim`. The gaps below are the remaining unimplemented arena systems.

### [P0-WORLD-1] Missing Underground Lighting & Fog Altitude Transitions (`Underground: 1`, `Fog_Altitude`, `Underground_Fog_*`, `Underground_Light_*`)
- **Original 1999 Asset Evidence**:
  - 5 MP arenas define explicit altitude-triggered surface-to-underground atmosphere transitions:
    - `m01.msa` (Area 49 Brawl): `Underground: 1`, `Fog_Altitude: 120.0 -> 115.0`, `Light_Ambiant: 0.40 -> 0.10`, `Light_Diffuse: 0.60 -> 0.30`, `Underground_Light_RGB: (150, 150, 150)`, `Underground_Fog: 75..150 m` black.
    - `m04.msa` (Urban Riverbed Brawl) & `m09.msa` (Action Sewers): `Underground: 1`, `Fog_Altitude: 35.0 -> 30.0`, `Light_Ambiant: 0.20 -> 0.10`, `Underground_Fog: 75..150 m` black (paired with the 102 blue sewer `Light_Object_Header` point lights!).
    - `m08.msa` (Rank's Pit): `Underground: 1`, `Fog_Altitude: 121.0 -> 101.0`, `Underground_Light_Ambiant: 0.00`, `Underground_Light_Diffuse: 0.00`, `Underground_Fog_Intensity: 1.0` black.
    - `m12.msa` (Area 49 Surface): `Fog_Altitude: 120.0 -> 110.0`.
- **Current Implementation Gap**:
  - `crates/i82-formats/src/ascii/msa.rs` already parses all `underground_fog` and `underground_light` fields, but `crates/i82-render/src/sky.rs:117-205` and `scene.rs` **never read them** — underground tunnels in `m01`, `m04`, `m08`, and `m09` remain flooded with bright outdoor sunlight and outdoor sky fog!
- **Exact Targets**: `crates/i82-render/src/sky.rs:106-206`, `crates/i82-render/src/scene.rs:77-92`, `crates/i82-client/src/lib.rs` (add per-frame camera-altitude blend between surface and underground `DirectionalLight`, `GlobalAmbientLight`, and `DistanceFog`).

---

### [P0-WORLD-2] Interactive `Gate_Object` Doors (6 STFs) & `Switch_Object` (`aastsw00.stf`) Stuck as Permanent Solid BSP Colliders (`0x10086a34`, `0x100b4744`)
- **Original 1999 Assets & DLL Evidence**:
  - `i82sim.unpacked.dll` implements `Gate_Object` (`0x10086a34`, `0x1026eb4c`, scripted `triggerGate`) and `Switch_Object` (`0x100b4744`, `0x1026f6ac`, `bswitchn.wav`).
  - Shipped MP arenas use **6 `Gate_Object` STFs** and **1 `Switch_Object` STF**:
    - `aa49tndr.stf` (`m01`, `m12`): Area 49 tunnel blast doors (`bdoor49o.wav` / `bdoor49c.wav`).
    - `aaedrjp1.stf` (`m01`, `m12`): Driveable drawbridge/jump gate.
    - `a_mldpd1.stf` & `a_mldpt3.stf` (`m03`, `m14`): Mall loading-dock & security gates.
    - `a_swrbg1.stf` (`m04`) & `a_swtng1.stf` (`m09`): Sewer floodgates / tunnel gates.
    - `aastsw00.stf` (`m04`, `m08`): Interactive floor/wall switch.
- **Current Implementation Gap**:
  - `crates/i82-formats/src/ascii/stf.rs` and `crates/i82-sim/src/world.rs` have zero `GateObject`/`SwitchObject` runtime state: gates are baked into permanent static `mesh_colliders`, blocking tunnels even while `AmbientPropAnimNode` visually loops the door open/closed! Neither `bdoor49o.wav`/`bdoor49c.wav` nor `bswitchn.wav` ever play.
- **Exact Targets**: `crates/i82-formats/src/ascii/stf.rs`, `crates/i82-sim/src/world.rs`, `crates/i82-render/src/scene.rs`.
- **Fix**: Model `GateInstance { prop_id, position, open_progress, open_timer, sound_open, sound_close }` in `SimWorld`; disable its collider when `open_progress > 0.65`, trigger open on vehicle proximity (`< 18 m`) or `Switch_Object` hit/proximity (`bswitchn.wav`), drive its `SbxAnimatedNode` time from `open_progress` instead of looping blindly, and play `bdoor49o.wav`/`bdoor49c.wav`.

---

### [P0-WORLD-3] Weapon-Destructible & Exploding Arena Structures Ignored (`aaeptwr1.stf`, `a_vctlr1.stf`, `a_mlgwl1..4.stf`, `0x100794ed..0x10079565`)
- **Original 1999 Assets & DLL Evidence**:
  - `ApplyDamage` (`0x100794ed..0x10079565`) has an explicit `'STRU'` (`0x53545255`) weapon-damage branch that decrements structure `Hit_Points`, triggers `Explodes` blast damage, plays `Death_Sound`/`btowfall.wav`, and switches to rubble/topple animation (visible in `shots/real_1999/og_05.jpg` where the power tower explodes and collapses across the highway!).
  - MP arenas contain **6 `Destructible` STFs**:
    - `aaeptwr1.stf` (`m07`, `m15`): `Destructible`, `Explodes`, `Hit_Points = 10000` (power tower!).
    - `a_vctlr1.stf` (`m07`, `m15`): `Destructible`, `Hit_Points = 5000` (construction trailer!).
    - `a_mlgwl1..4.stf` (`m03`, `m14`): `Destructible`, `Window`, `Breakaway`, with per-window `Death_Sound` (`bglasslg.wav`, `bglassmd.wav`, `vcrashlt.wav`).
- **Current Implementation Gap**:
  - `crates/i82-formats/src/ascii/stf.rs` does **not** parse `Hit_Points`, `Explodes`, or `Death_Sound`.
  - `crates/i82-sim/src/weapons.rs` never tests projectiles/explosions against destructible structures — `aaeptwr1` and `a_vctlr1` in `m07`/`m15` are completely indestructible, and Mall windows can only be rammed, never shot out!
- **Exact Targets**: `crates/i82-formats/src/ascii/stf.rs`, `crates/i82-sim/src/world.rs`, `crates/i82-sim/src/weapons.rs`, `crates/i82-client/src/lib.rs`.

---

### [P1-WORLD-4] Unplayed `.msa` `Audio_Data` `Global_Env_Sound` Ambient Loops & Timed One-Shots (`m01`, `m06`, `m12`)
- **Original 1999 Asset Evidence**:
  - `m01.msa` & `m12.msa`: continuous ambient loop `adeserta.wav` (`0.00, 0.00`) + random timed one-shots `bplaneov.wav` (`60..180 s`, jet flyover) and `bhawkcry.wav` (`55..300 s`, desert hawk).
  - `m06.msa` (Circus Brawl): continuous loop `adesertd.wav` (`0.00, 0.00`) + random `bdesertc.wav` (`1..10 s`) and `bcrkshut.wav` (`30..120 s`).
  - `wav.zfs` also ships `a49under.wav`, `acountry.wav`, `avegtraf.wav`, `brivlarg.wav` for underground/country/Vegas/riverbed ambience.
- **Current Implementation Gap**: `crates/i82-formats/src/ascii/msa.rs` parses `env_sounds`, but `i82-sim/src/world.rs`, `i82-audio`, `i82-client`, and `web/app.js` have **zero references** to `env_sounds` or any of these WAVs.
- **Exact Targets**: `crates/i82-sim/src/world.rs` (store `env_sounds`), `crates/i82-audio/src/lib.rs`, `crates/i82-client/src/lib.rs`, `web/app.js`.

---

### [P2-WORLD-5] Static `Traffic_Light` (`aastplt1.stf` in `m05`) & `Breakaway_Sound` Coverage
- `aastplt1.stf` (`Traffic_Light`, `0x100b9124` in `m05.msa` Vegas) is parsed in `stf.rs` but has no red/yellow/green signal cycle in `i82-render`.
- 19 MP breakaway STFs specify `Breakaway_Sound` (`btoysdes.wav`, `bgantatt.wav`, `bcactusx.wav`, `bchainlk.wav`); verify all 4 WAVs route cleanly through `SimEvent::PropBroken` and are preloaded in WASM `web/app.js`.
- `m02.msa` defines **4** `CTF_Base_Object` pads (`a_ctfba1..4.stf`) for 4-team Capture the Trout (`Blue`/`Red`/`Gold`/`Grey`), whereas `modes.rs` currently defaults to 2-team trouts.
- **Exact Targets**: `crates/i82-render/src/scene.rs`, `crates/i82-sim/src/world.rs`, `crates/i82-sim/src/modes.rs`.

---

## Area 4: HUD, Audio & Menu 1:1 Details (`i82sim.unpacked.dll`, `I82ShellDll.dll`, `*.ldl`, `SfcAudio.def`, `EntAudio.def`, `Data/VO/`, `shots/real_1999/`)

> Note: `.game-data/i82/I82ShellDll.dll` is SafeDisc-packed on disk (`.text` raw size `0xa00` vs virtual size `0xcf200`), so the unpacked `.ldl` / `.def` / `simtext.txt` files in `i82.zfs` and `i82sim.unpacked.dll` are the primary unpacked authorities.

### [P0-AUD-1] Dead Audio Functions in `i82-audio` — Road Rolling Noise, Footsteps & Mode Announcements Never Play (`crates/i82-audio/src/lib.rs:135-198` vs `crates/i82-client/src/lib.rs`, `web/app.js`)
- **Original 1999 Asset & DLL Evidence**:
  - `SfcAudio.def` defines continuous per-surface `RoadNoise` (`tconroll`/`tdirroll`/`tsanroll`/`tsnoroll`/`ticeroll`/`tmudroll`/`tmetroll`/`twatroll.wav`) and `PedWalk` (`pconwalk`/`pdirwalk`/`psanwalk`/`psnowalk`/`pmudwalk`/`pwatwalk.wav`).
- **Current Implementation Bug**:
  - `crates/i82-audio/src/lib.rs` defines `surface_roll_wav()` (`L135`), `ped_footstep_wav()` (`L156`), and `mode_announcement_wav()` (`L176`), **but `crates/i82-client/src/lib.rs` has ZERO calls to any of them (`0` occurrences!)** and `web/app.js` has no `roadRoll` loop voice or footstep trigger!
- **Exact Targets**: `crates/i82-client/src/lib.rs` (audio sync system), `crates/i82-audio/src/lib.rs`, `web/app.js:38-206`.
- **Fix**: Add a continuous `RoadRollAudioMarker` loop sink (native + WebAudio `roadRoll` slot) playing `surface_roll_wav()` scaled by `(speed_mps / 40.0).clamp(0, 1)` while grounded and not skidding; trigger `ped_footstep_wav()` on pedestrian stride cycle while moving on foot; wire `mode_announcement_wav()` (or explicit mode events below) on every mode callout.

---

### [P0-AUD-2] Missing Capture the Trout & Hot Potato Countdown Audio/VO Callouts (`Data/VO/antrav*.wav`, `wav.zfs`, `simtext.txt`, `0x1004942e`)
- **Original 1999 Asset & DLL Evidence**:
  - `Data/VO/` ships **38 Arena/Announcer VO clips (`antrav00.wav`..`antrav38.wav`)**, plus 68 Taurus (`gnta*.wav`), 20 Skeeter (`gnsk*.wav`), and 6 Cop (`gncopv00..05.wav`) voice clips.
  - `wav.zfs` ships dedicated MP mode cues: **`ckalarm1.wav`** (`0x1004942e`, Hot Potato / missile warning alarm), **`sirenon.wav` / `sirenoff.wav`** (Trout stolen alarm), **`magping.wav`** (`0x101b539a`, Trout returned/saved), **`bcheerup.wav`** (Trout scored / victory cheer), **`end.wav`** / **`btover.wav`** (match over).
  - `simtext.txt` (`#41, 46-62, 96-109, 134`) defines exact first-person vs third-person mode banners (`"You have taken Blue team's trout"`, `"<name> has taken your trout!"`, `"<name> has scored with your trout!"`, `"You have saved your trout"`, `"<name> has the hot potato!"`).
- **Current Implementation Gap**:
  - Zero Hot Potato countdown tick audio (`ckalarm1.wav` accelerating in the final 5 s before explosion).
  - Zero Trout stolen / captured / returned audio or `antrav*.wav` announcer callouts wired in `i82-client` or `web/app.js`.
- **Exact Targets**: `crates/i82-sim/src/modes.rs` (emit structured `SimEvent::ModeAudioCue` on Trout stolen/captured/saved, Hot Potato transfer, final-5 s countdown ticks, and match end), `crates/i82-client/src/lib.rs`, `crates/i82-audio/src/lib.rs`, `web/app.js`.

---

### [P1-HUD-1] `zlogtmtr.tga` Right Speedometer Arc Mirrored Backwards & Missing `0xff585858` Unlit Gauge Track (`0x101524ea..0x101529d6`, `shots/real_1999/og_05.jpg`)
- **Original 1999 DLL & Screenshot Evidence**:
  - Verified visually in `shots/real_1999/og_05.jpg` and disassembled at `0x101524ea..0x101529d6`:
    - **Both** left RPM (`x = 0.23 * W`) and right MPH (`x = 0.629687 * W`) arcs use the **unflipped** `zlogtmtr.tga` growing **left-to-right** (short left bar -> tall right bar).
    - At `0x101527a8..0x1015286b`, the DLL first draws a full-width **unlit background copy of `zlogtmtr.tga` tinted `0xff585858`** (dim charcoal segment slots), then overlays the lit orange-to-red foreground slice clipped left-to-right to `[0..fraction]`.
    - `zlogtfn0..9.tga` numeric readouts are bright lime green (`RPM 54`, `71 MPH`), and `RPM x100` / `MPH` captions use the bitmap sprites in `wpnicon2.bmp` Col 1 Rows 6–7 (`0x102755f8`).
- **Current Implementation Bugs**:
  - `crates/i82-ui/src/lib.rs:326, 1366-1382`: Horizontally flips `speed_gauge_dial` (`flip_x = true`) and anchors `SpeedArcClip` to `right: Val::Px(0.0)`, making the speedometer fill **right-to-left** (backwards vs `og_05.jpg`!).
  - Neither Tach nor Speedo draws the `0xff585858` unlit background arc track, so low RPM/speed leaves an empty gap instead of dimmed segment slots.
- **Exact Targets**: `crates/i82-ui/src/lib.rs:325-327, 1265-1415`.

---

### [P1-HUD-2] Static Single-Sprite Target Lock Bracket vs 4-Corner Converging `lockgraf.tga` Animation & Unused `target_t.tga`/`t_rect3.tga` (`0x10153205..0x101537a9`, `0x1014dd0e`)
- **Original 1999 DLL Evidence**:
  - At `0x10153205..0x10153268`, `i82sim.unpacked.dll` creates **4 separate `lockgraf.tga` corner sprites** (`this+0x38, 0x3c, 0x40, 0x44`) and animates all 4 corners converging onto the target bounding box (`0x101536d0..0x101537a9`) as lock progresses `0 -> 1`, playing `clockon2.wav` (`0x101533ad`) while locking and `clockon3.wav` (`0x101533cd`) on full lock.
  - Also loads `target_t.tga` (`0x1014dd0e`) and `t_rect3.tga` (`0x10275698`) for target selection framing.
  - Note on **Directional Hit Indicator**: Confirmed from `0x10275300..0x10275800` and `shots/real_1999/` that original 1999 Interstate '82 had **no** FPS red directional hit arc; hit feedback relied on `wmgr1.wav`, camera kick, condition-bar drop, and `alrmshld.wav`/component-damage WAVs (see `P1-AUD-4` below).
- **Current Implementation Gap**:
  - `crates/i82-ui/src/lib.rs:1108-1119` renders a single fixed `42x32` `TargetBracket` image (`0` converging 4-corner animation), and `target_t.tga` / `t_rect3.tga` have `0` references.
- **Exact Targets**: `crates/i82-ui/src/lib.rs:315-330, 1045-1125, 1900-1960`.

---

### [P1-AUD-3] Engine Sound Tier Selection, Ignition Crank/Stop Crossfade & 6 Unplayed Component-Damage WAVs (`0x1007c670..0x1007d420`, `0x10056ea9..0x10056ef0`)
- **Original 1999 DLL Evidence**:
  - `Engine::InitAudio` (`0x1007c700..0x1007c980`) selects `engine_stock` vs `engine_performance` WAV (`engxohig.wav`, `eimarx.wav`, `eufo.wav`) by engine upgrade tier (`0x1007c710`), and plays a **`0.5 s` crank-start timer** (`0x1007c6ae` -> `engine_start`: `elg5star.wav`/`esmarx.wav`/`eufo.wav`) and **`1.0 s` shutdown fade** (`0x1007c6d3` -> `engine_stop`: `gearwalk.wav`).
  - Loads and plays **6 distinct component-damage WAVs** present in `wav.zfs`:
    - `eexodama.wav` (`0x1007c864`, engine blown at tier 0)
    - `eexonost.wav` (`0x1007c8a3`, cranking a dead engine)
    - `engndmg.wav` (`0x1007c8e3`, damaged engine sputtering)
    - `trnsdmg.wav` (`0x1007c924`, gear-shift grind at `0x1007d149` when `TRANSMIS < 4`)
    - `brakdmg.wav` (`0x10056ea9`, brake squeal scaled by `[100, 80, 60, 40, 0]` at `0x1026c870`)
    - `suspdmg.wav` (`0x10056ef0`, suspension bottom-out clunk at `0x10062c1e`)
- **Current Implementation Gap**:
  - `crates/i82-sim/src/vehicle.rs:195` ignores `vdf.engine` tier when picking `engine_stock` vs `engine_performance` and drops `engine_stop` (`gearwalk.wav`).
  - `crates/i82-audio/src/lib.rs:306` uses a single flat linear pitch ramp (`0.62 + rpm/6500 * 1.18`) with zero throttle-load volume crossfade and zero ignition crank/stop fade.
  - `crates/i82-client/src/lib.rs` has **0 references** to `start_sound`, `engine_stop`, `gearwalk`, `engndmg`, `brakdmg`, `suspdmg`, `trnsdmg`, `eexodama`, or `eexonost`.
- **Exact Targets**: `crates/i82-sim/src/vehicle.rs:195-200`, `crates/i82-audio/src/lib.rs:280-335`, `crates/i82-client/src/lib.rs`, `web/app.js`.

---

### [P1-AUD-4] Police Siren (`siren.wav`), Shield Deflection (`alrmshld.wav`), Radar Warning (`ckradar0.wav`) & Missing Impact/Roll/Click Audio (`0x10056bfd`, `0x1007c594`, `0x101c4e30`)
- **Original 1999 DLL Evidence**:
  - Horn: `Vehicle::ctor` (`0x10056bfd`) sets `"vhorn4xx.wav"` as the default horn (the only horn WAV in `wav.zfs`), while police/emergency chassis toggle **`siren.wav`** (`0x1007c594`, plus `sirenon.wav`/`sirenoff.wav`).
  - Combat & vehicle feedback WAVs present in `wav.zfs` & `i82sim.unpacked.dll` but **completely unplayed (`0` calls in `i82-client`)**:
    - `alrmshld.wav` (`0x1027a768`): passive shield deflection cue when Fire/Energy/Electro/CHIP/Missile shield absorbs damage.
    - `ckradar0.wav` (`0x1027a758`): incoming radar lock warning beep.
    - `carroll.wav`: roof-scrape/rollover audio.
    - `wpnclick.wav` (`0x101c4e30`): empty-ammo trigger click (preloaded at `i82-client/src/lib.rs`, never triggered on `ammo == 0` fire).
    - `ricochet.wav` & `phitvehi.wav`: ground/wall bullet ricochet vs vehicle-hits-pedestrian splat (`EntAudio.def`).
- **Exact Targets**: `crates/i82-audio/src/lib.rs:200-260`, `crates/i82-client/src/lib.rs`, `web/app.js`.

---

### [P2-UI-1] Remaining Menu & Multiplayer Rules Parity (`editgame.ldl`, `launch.ldl`, `result.ldl`, `escmenu.def`)
- `editgame.ldl` + `strings.ldl` define **10 weapon restriction flags (`restrict0..restrict9`)**, **`Max_Value` (`$`)**, and **`Max_Weight` class cap**; neither `web/garage.js` nor `crates/i82-server/src/mp.rs` enforces them yet (`0` occurrences of `restrict`, `max_cost`, `max_weight`).
- `launch.ldl` (synchronized pre-match staging with Ready toggle & team picker) and `result.ldl` (dedicated post-match results screen with Rematch/Lobby actions) are not yet wired into `web/index.html` / `crates/i82-server/src/mp.rs`.
- Scoreboard `ping_ms` (`modes.rs`) still reports synthetic constants rather than real WebSocket `Ping`/`Pong` RTT, and `[R]` manual respawn (`lib.rs:655`) still lacks a Trout-drop / Hot-Potato / alive-exploit guard.
- Native desktop `[P]` Poetry (`gnta*.wav`) remains a WASM-only hook; HUD `MPH` / `RPM x100` captions use plain text instead of `wpnicon2.bmp` Col 1 Rows 6–7, and Chase view shows a center reticle even when no turret/target lock is active (absent in `shots/real_1999/og_05.jpg`).
- **Exact Targets**: `web/index.html`, `web/app.js`, `web/garage.js`, `crates/i82-server/src/mp.rs`, `crates/i82-sim/src/lib.rs:655`, `crates/i82-ui/src/lib.rs`.

---

## Recommended Wave 8 Implementation Order

1. **Track A — Vehicle Physics & Collision (`crates/i82-sim`)**:
   - `P0-PHYS-1` (80 Hz player sub-step + true 2-stage RK2 between Pass 1 & Pass 2)
   - `P0-PHYS-2` (fix upright bumper-scrape snagging, `wheels_on_ground > 0`, `1.5 m` bridge step-up, 30 m fatal fall & landing `SUSPENSI` damage)
   - `P0-PHYS-3` (remove `slope_cutoff` from lateral grip; per-wheel `400x` water rolling drag)
   - `P0-PHYS-4` (OBB true contact-point lever arm, Baraff rotational denominator, front-arc `contact_damage_bonus`)
   - `P0-PHYS-5` (2.5%-bucket / 25%-roll discrete component damage tables with `0.0` total engine/brake failure)
   - `P1-PHYS-6/7/8` (analog steer flag, reverse `4.0 m/s` hysteresis, handbrake low-speed skid & longitudinal slip latch)
2. **Track B — AI Bots (`crates/i82-formats`, `crates/i82-sim`)**:
   - `P0-AI-3` (fix CTF self-base shooting + Trout defense/escort; fix Hot Potato `whoHasPotato` flee target; add Regen-Pad seeking)
   - `P0-AI-2` (multi-weapon slot cycling, target lock passing, turret aim, rear droppers, specials)
   - `P0-AI-1` (`.aim` 3D navmesh parser + A* pathing + `HANDLE_AVOID_CLSN` whiskers + `HANDLE_REVERSE` unstuck)
   - `P1-AI-4` (`ais*.cfg` named bot rosters & skill/aggression personalities)
3. **Track C — Arena Interactables & Atmosphere (`crates/i82-formats`, `crates/i82-sim`, `crates/i82-render`)**:
   - `P0-WORLD-1` (altitude-blended `Underground` fog & lighting transitions for `m01`/`m04`/`m08`/`m09`/`m12`)
   - `P0-WORLD-2` (interactive `Gate_Object` doors & `Switch_Object` triggers + `bdoor49o/c.wav` & `bswitchn.wav`)
   - `P0-WORLD-3` (weapon-destructible & exploding structures: `aaeptwr1` 10k HP `Explodes`, `a_vctlr1` 5k HP, `a_mlgwl1..4` `Death_Sound`)
   - `P1-WORLD-4` (`Global_Env_Sound` ambient loops & timed one-shots in `m01`/`m06`/`m12`) & `P2-WORLD-5`
4. **Track D — HUD, Audio & Menus (`crates/i82-audio`, `crates/i82-ui`, `crates/i82-client`, `crates/i82-server`, `web/`)**:
   - `P0-AUD-1` (wire dead `surface_roll_wav`, `ped_footstep_wav`, `mode_announcement_wav` in native + WebAudio)
   - `P0-AUD-2` (Hot Potato `ckalarm1.wav` countdown + Trout stolen/captured/saved audio & `antrav*.wav` VO)
   - `P1-HUD-1` (unflip right `zlogtmtr.tga` speedometer arc + add `0xff585858` unlit track backdrop)
   - `P1-HUD-2` (4-corner converging `lockgraf.tga` animation + `target_t.tga`/`t_rect3.tga`)
   - `P1-AUD-3/4` (`engine_stock`/`engine_performance` tier selection, crank/stop timers, 6 component-damage WAVs, `siren.wav`, `alrmshld.wav`, `ckradar0.wav`, `carroll.wav`, `wpnclick.wav`, `ricochet.wav`, `phitvehi.wav`) & `P2-UI-1`
