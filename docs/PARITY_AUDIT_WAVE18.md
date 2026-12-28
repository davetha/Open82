# Interstate '82 — Wave 18 Continuous 1:1 Parity Audit Report

Audited directly against the retail 1999 archives (`.game-data/i82/i82.zfs`, `tga.zfs`, `bmp.zfs`, `mrm.zfs`, `wav.zfs`, `Data/Shell/ui565.zfs`, `Data/VO/*.wav`, `font.tga`/`font.met`, `Manual.PDF`, `readme.txt`, and `.game-data/re/i82sim.unpacked.dll` image base `0x10000000`) and the live Rust/WASM workspace (`crates/i82-{sim,render,ui,audio,client,server,formats}` and `web/`).

Zero Rust, JS, or HTML source files were modified by this audit.

---

## Executive Priority Summary

| Priority | Count | Highest-Impact Wave 18B / 19 Parity Gaps |
|---|---|---|
| **P0** (Gameplay-breaking parity & visual bugs) | **6** | **1.** **Driveable Gates Lift Into the Sky & Delete Floor Collision (`aaedrjp1.stf` in `m01`/`m12`, `a_mldpd1.stf` in `m03`/`m14`)**: `world.rs:1022-1026` sets `mc.active = gate.open_progress <= 0.65` and `i82-client/src/lib.rs:3318` lifts the mesh vertically on ALL `Gate_Object`s, dropping cars through driveable jump ramps and mall drop-bridges; **2.** **Duplicate Coplanar Z-Fighting Water Planes Across All 7 Wet Arenas (`m02`, `m04`, `m06`, `m07`, `m09`, `m13`, `m15`)**: both `terrain.rs:444-477` (static plane) and `scene.rs:477-516` (`AnimatedWater` plane) spawn overlapping 4096×4096 water planes at `y = 0.50 m` (and `scene.rs` also spawns an unnecessary plane on 6 dry arenas); **3.** **Vehicle-vs-Vehicle T-Bone & Head-On Contact Bug (`vehicle.rs:1487-1505`)**: `resolve_vehicle_pair` computes `ca`/`cb` with `bbox_center` for SAT, then reverts to raw `a.position`/`b.position` for `sup_a`/`sup_b`/`r_vec_a`/`r_vec_b`, AND uses `0.0_f32.signum() == +1.0` which snaps dead-center head-on and T-bone impacts to extreme outer corners (violent unphysical spin); **4.** **Ramp-Entry Suspension Spike & Chassis-Normal Force Error (`vehicle.rs:1010-1085`)**: `a_eramp1.sbx` (`7.7°..38.2°` in `m06`/`m10`) and `aaedrjp1.sbx` (`20.7°..45.0°` in `m01`/`m12`) suffer `v_comp -> +12 m/s` + `f_spring *= 2.0` bottom-out spikes with zero transition guard and apply `f_spring` purely along chassis `up_world` instead of `contact.normal`; **5.** **Hot Potato MP Countdown Desync, Local Divergent Detonation & Missing 5s "No Give-Back" Rule (`modes.rs:334-365, 480-555`, `i82-client/src/lib.rs:5016-5074`)**: clients tick `step_hot_potato` independently with coarse `0.75 s` (`45`-tick) host `mode_sync` that omits `max_timer`, `handoff_cooldown`, and detonation events, and uses a global `1.2 s` cooldown instead of retail's 5.0 s per-giver immunity (`readme.txt:462-466`); **6.** **Race Mode Completely Invisible Checkpoints (`modes.rs:173-194`, `i82-client`, `i82-ui`)**: zero 3D checkpoint markers, zero radar blips, and zero HUD compass direction exist in Race mode — drivers hunt invisible 18 m circles. |
| **P1** (High-value 1999 fidelity, audio, ped & arena parity) | **7** | **1.** **Regen Pad `H_REGEN` Offset (`+9.53 m`) & False-Positive `aagyrpt1.stf` Registration Across 14/15 Arenas (`world.rs:416-421`)**: `aagyrpt1.stf` (`Structure_Object` power building, floating at `y=54.5 m` in `m07`/`m15` and buried `-4.18 m` in `m13`) is registered as a `RegenPad`, while `aagyrpt2.stf`'s real `H_REGEN` pad sits at local `(0, 10.03, +9.53 m)`; **2.** **Pedestrian Fidelity (`pedestrian.rs`, `i82-sim/src/lib.rs:990-1015, 1198-1221`, `i82-client/src/lib.rs:3448-3476, 4162-4186`)**: on-foot players can jack occupied moving enemy cars (`!v.occupied` unchecked), shoot only horizontally (`dir.y = 0`) with zero `fptaurus.sbx` recoil/muzzle flash (`POF`/`lffwhite.tga`), walk underwater at full run speed, lack `ppushcar.wav`/`regenped.wav`, and never heal on regen pads; **3.** **Unused Retail Visual & Cockpit Assets (`target_t.tga`, `lffred.tga`, `lffwhite.tga`, `pvpgdamb.bmp`, `pvpgarrw.bmp`)**: all 5 still have **0 references** across the workspace (`t_rect3.tga` stretches a single L-bracket; `lfhhead.tga` substitutes for red/white emergency & traffic flares; `cvpitdef.sbx` `H_GAUGES` stay frozen); **4.** **Audio Parity Gaps (`whacfire.wav`, `cough.wav`, `structo.wav`, `vfirblaz.wav`, `eexonost.wav`, & `master.vol` `[P]` Poetry)**: `whacfire.wav` is preload-only (`weapons.rs:214` still returns `"wmacfire.wav"` for HMG!); `cough.wav` is wired to `DriverEjected` instead of `KarpoonChip` (`0x101a2f3a`); `structo.wav` fires on any `>20 m/s` crash instead of `Structo_Bumper`; `vfirblaz.wav`/`eexonost.wav` play as repeating one-shots instead of fire-loop/dead-engine-crank; `[P]` poetry ignores `master.vol`'s 23-poem `Poetry_Data` (dumping all 68 `gnta*.wav` combat yells, missing 10 `ep*.wav` poems, broken on native and local-folder WASM); **5.** **No Spectator / Death-Orbit Camera During 4.5 s Respawn (`i82-client/src/lib.rs:1304-1356`)**: camera stays bolted inside the burnt hulk (`Interior`/`Hood`) or frozen behind it with zero orbit/killer-cam/spectator cycling; **6.** **Scored Mode Rules (`modes.rs:304`, `simtext.txt:69, 137-139`)**: flat `+$2500` per kill ignores victim vehicle `$` value salvage (`SALVAGE`) and lacks `BAD FORM` friendly-kill penalty; **7.** **Tire Blowout (`wheel_blown[0..4]`) Asymmetric Pull & Rim Drop (`vehicle.rs:602-604, 1054-1058, 1312-1320`)**: `10x` rolling resistance on asphalt `0.015` yields only `~0.04 m/s²` drag with zero grip loss, zero rim drop/tilt, and zero asymmetric steering pull. |
| **P2** (Polish & structural arena completeness) | **4** | **1.** **Unreachable `m04`/`m08` Switches (`world.rs:1001`)**: `m04` switches sit `1,200–1,900 m` from its two `A_swrbg1.stf` gates (beyond the `120 m` cap); `m08` has 1 switch with 0 gates and 0 regen pads; **2.** **6 of 15 Arenas Lack Retail `.aim` NavMeshes (`m02`, `m06`, `m08`, `m10`, `m11`, `m13`)**: bots revert to straight-line driving (notably hurting 4-team CTT on `m02` Country Club with 334 building/tree colliders and 64 water tiles) and `m02` spawn #9 sits `1.13 m` from `a_ctfba1.stf` wall; **3.** **Retail Bitmap Font (`font.tga` + `font.met`)**: 0 references (`font.met` decoded: `u32 count=256` + `256 × 7 f32` glyph metrics over 16×16 `font.tga` 256×256 32bpp); **4.** **29 Remaining Unused `wav.zfs` Cues**: notably `wgrdfire.wav` (Grenade Launcher), `wacidthr.wav` (Acid Thrower), `wmcan.wav`, `missile.wav`, `mortar.wav`, `tmudimpa/tsanimpa/tsnoimpa.wav`, `envrain2.wav`, `bthunder.wav`. |

> **Retail Archive Reality Checks Verified in Wave 18:**
> - **`a_check*.sbx` does NOT exist in retail `i82.zfs`**: Retail cut Race mode late in development (`simtext.txt` L4/L35/L72/L74 mark `laps`/`Laps`/`Last Lap` as `# obsolete`, and none of `m01..m15.msa` contain a `Race_Track` block). `i82sim.unpacked.dll` (`0x100dc358 "Race_Track"`, `0x100dc743 "ra22ra22.stf"`) uses `ra22ra22.sbx` (`4 tris`, `ra22ra22.tga` / `ra22_a22.bmp`) plus `a_ptcone.sbx` (`a_pltfcn.bmp`) and `a_ctffl1..4.sbx` for markers.
> - **Retail `Wheel+0x1d0` (`0x100cb4ef` / `0x100ccf6c`) is water submersion, NOT tire blowout**: Disassembly of `0x100cb4c4..0x100cb4ef` proves `BYTE PTR [wheel+0x1d0]` tests tile water bit `0x0800` and `y < ds:0x102ee4c8 (water_level)`, applying `20.0 * rolling_resistance * [wheel+0x238]` at `0x100ccf7a`. Retail models tire/suspension degradation via `internal_damage.suspension` (4-tier table), while our `wheel_blown[0..4]` extension (`vehicle.rs:462, 602-604`) needs proper asymmetric drag/grip/rim-drop physics to feel authentic when triggered.
> - **Retail Pedestrians (`i82sim.unpacked.dll` `0x10091300..0x10096500`) have NO swim or ladder-climb code**: Zero xrefs to `water_level` (`0x102ee4c8`) or `"swim"`/`"climb"` exist inside `Pedestrian_Object`. Retail `taurus.sbx` / `fptaurus.sbx` support walk/jog/run (`1.7 / 4.62 / 6.84 m/s`), jump (`2.0 m`), left/right roll, `.45 Handgun` (`h45chxxx.wav` + `POF` flash `lfhhead.tga`/`lffwhite.tga` at `0x100928cc`/`0x10092969`), car flip (`ppushcar.wav` `0x10091bda`), exit (`poutocar.wav` `0x10091b98`), and ped regen (`regenped.wav` `0x10091c1c`).

---

## Domain 1: Physics & Terrain Fidelity (`crates/i82-sim/src/{vehicle,world,pedestrian,lib}.rs`)

### [P0-P1] Ramp-Entry Suspension Spike & Chassis-Axis Force Error (`m06`, `m10`, `m01`/`m12`)
- **Retail Evidence**:
  - Exact SBX triangle slope audit across retail driveable ramps:
    - `a_eramp1.sbx` (`m06` Circus Brawl, `m10` Circle of Death): progressive curve `7.7° -> 15.2° -> 23.4° -> 31.0° -> 38.2°` (`|ny| = 0.991 -> 0.786`).
    - `a_eramp5.sbx` (`m10`): `15.6°` (`|ny| = 0.963`).
    - `aaedrjp1.sbx` (`m01`/`m12` Area 49 desert jump): steep curve `20.7° -> 31.9° -> 45.0°` (`|ny| = 0.936 -> 0.707`).
  - All ramp faces satisfy `|ny| >= 0.70` so `world.rs:297` classifies them as `floor_tris` (good), while `world.rs:724` uses retail's `1.50 m` step-up (`0x100e1550`).
- **Current Implementation Bugs (`crates/i82-sim/src/vehicle.rs:1002-1085`)**:
  1. **No ramp-entry `prev_wheel_comp` transition guard (`L1014-1025`)**: When front wheels transition from flat terrain onto a `20.7°` (`aaedrjp1.sbx`) or curved ramp lip at high speed, `raw_comp` jumps discontinuously in one tick, slamming `v_comp` to `+12.0 m/s` and hitting `comp - rest_droop >= max_up_travel` -> `f_spring *= 2.0` (up to `4.5 * m * g`), kicking the nose abruptly upward or pitching unevenly.
  2. **Spring force applied purely along chassis `up_world` (`L1076-1077`)**: `f_p1_body = wheel_local_rot * Vec3::new(0.0, f_spring, f_drive_wheel); force_pass1 += v.rotation * f_p1_body;` ignores `contact.normal` entirely, so on a `20°–38°` ramp before the chassis finishes pitching up, the spring pushes straight vertically in chassis space instead of along the ramp normal (and `f_drive_wheel` pushes horizontally into the ramp face).
  3. **30° `SLOPE_CUTOFF_30DEG` kills drive on upper launch segments (`L1053`)**: On `a_eramp1.sbx` (`31.0°–38.2°`) and `aaedrjp1.sbx` (`31.9°–45.0°`), `slope_factor` drops to `0.0` mid-ramp; while authentic for steep terrain cliffs (`0x100ccbc6`), applying full cutoff on `contact.on_driveable_prop` ramps stalls low-speed climbs on `m06`/`m10`/`m01` jumps.
- **Wave 18B Implementation Spec**:
  1. Store `prev_wheel_on_prop: [bool; 4]` and `prev_wheel_grounded: [bool; 4]` on `VehicleState`; when a wheel first contacts a `contact.on_driveable_prop` surface (or slope angle jumps `> 10°`), seed `prev_wheel_comp[i] = comp.min(rest_droop)` on that tick to eliminate the 1-tick `v_comp = +12 m/s` shock spike.
  2. For `contact.normal.y < 0.985`, project `f_spring` along `(up_world * 0.35 + contact.normal * 0.65).normalize()` (and project rear drive tangent onto the slope plane `(fwd - contact.normal * fwd.dot(contact.normal)).normalize()`), and clamp `slope_factor >= 0.35` when `contact.on_driveable_prop` is true so cars accelerate smoothly up `31°–38°` stunt ramps.

### [P0-P2] Vehicle-vs-Vehicle T-Bone & Head-On Contact Point / `bbox_center` Bug (`vehicle.rs:1441-1565`)
- **Retail Evidence**:
  - `i82sim.unpacked.dll` (`0x100a1da0..0x100a21d3`): uses restitution `e = 0.60` (`0x1022ef04 = -1.60f`), computes world contact point on the actual clipped OBB overlap manifold, forms `r_A = P_contact - CG_A` and `r_B = P_contact - CG_B`, and solves full Baraff denominator `1/m_A + 1/m_B + ((I_A^-1 (r_A x n)) x r_A).n + ((I_B^-1 (r_B x n)) x r_B).n`.
- **Current Implementation Bugs (`crates/i82-sim/src/vehicle.rs:1448-1518`)**:
  1. **Ignores `ca`/`cb` (`bbox_center`) after SAT (`L1487-1501`)**: `L1448-1449` computes OBB centers `ca`/`cb` using `spec.bbox_center` (vital for `cxmilkn.sbx` `-3.19 m`, `cmcargon.sbx` `-2.16 m`, `cmxmarxn.sbx` `-1.29 m`), but `L1487-1501` immediately discards `ca`/`cb` and computes `sup_a`, `sup_b`, `r_vec_a`, `r_vec_b` around raw `a.position`/`b.position`!
  2. **`0.0_f32.signum() == +1.0` snaps head-on & T-bone impacts to outer corners (`L1487-1492`)**:
     - On a dead-center **head-on** collision (`n == ax_f`, so `n.dot(ax_r) == 0.0`), `0.0_f32.signum()` evaluates to `+1.0`, forcing `sup_a` onto Car A's front-right corner and `sup_b` onto Car B's front-left corner. Any width mismatch or 1 mm lateral offset creates a large phantom yaw lever arm, violently spinning cars on straight head-on rams.
     - On a **T-bone** (`Car A` nose hits `Car B` broadside, `n == bx_r`), `(-n).dot(bx_f) == 0.0` snaps `sup_b` all the way to Car B's front or rear bumper (`+b_hl`), giving the exact same spin whether Car A hits Car B's dead-center door (`r_b ≈ 0`, should mostly push laterally) or Car B's rear quarter panel (`r_b ≈ -half_length`, should PIT-spin Car B!).
  3. **Fixed `1.60` restitution even on low-speed nudges (`L1515`)**: causes rubbery bouncing when cars touch at `< 3 m/s`.
- **Wave 18B Implementation Spec**:
  1. Compute the true 2D contact point by clipping the incident OBB edge against the reference OBB face (or clamping the reference box's center projection along the tangent axis onto the overlap interval `[max(min_a, min_b), min(max_a, max_b)]` using `ca`/`cb`, NOT `a.position`/`b.position`).
  2. Compute `r_vec_a = p_contact - cg_a_xz` and `r_vec_b = p_contact - cg_b_xz` (clamped to `min(len, max(half_length * 0.85, 1.48))`). Dead-center head-on and dead-center door T-bones now have `r_cross_n ≈ 0` (clean bounce/push), while off-center PIT/quarter-panel T-bones generate authentic spin proportional to hit offset!
  3. Taper restitution smoothly for low-speed contact: `e = if impact < 2.5 { 0.15 } else { 0.60 }`.

### [P1-P3] Pedestrian Weapons, Recoil, Car-Jacking & Water/Regen (`pedestrian.rs`, `i82-sim/src/lib.rs`, `i82-client/src/lib.rs`)
- **Retail Evidence**:
  - `i82.zfs:taurus.stf`, `skye.stf`, `dickie.stf`, `sheriff.stf`: speeds `(1.7, 4.62, 6.84)` / `(1.658, 4.62, 5.056)` and `Jump_Height = 2.0` (already matched in `pedestrian.rs:64-67`).
  - `taurus.sbx` node `[40] POF` `(-0.10, 1.50, 1.02)` under `ped1_Rhand`; `fptaurus.sbx` node `[6] POF` `(-0.71, 1.59, -0.03)` under `R_HAND`.
  - `i82sim.unpacked.dll`: `.45 Handgun` uses `h45chxxx.wav` (`0x10091b56`) + muzzle flash `lfhhead.tga`/`lffwhite.tga` (`0x100928cc`/`0x10092969`), car flip plays `ppushcar.wav` (`0x10091bda`), ped regen plays `regenped.wav` (`0x10091c1c`). No swim/climb code exists in retail DLL, though ped water wading should slow movement instead of full dry sprinting on submerged riverbeds.
- **Current Implementation Bugs**:
  1. **Hijacking occupied/moving enemy vehicles (`crates/i82-sim/src/lib.rs:990-1015`)**: `nearest` filters ONLY `!v.destroyed` — it NEVER checks `!v.occupied` or `v.speed_mps < 9.0`. An on-foot player can teleport into an AI bot's 90 MPH moving car, deleting the bot driver and hijacking the car mid-chase.
  2. **Horizontal-only `.45 Handgun` & zero `fptaurus.sbx` recoil/flash (`i82-sim/src/lib.rs:1198-1221`, `i82-client/src/lib.rs:4162-4186`)**: handgun direction is hardcoded `Vec3::new(yaw.sin(), 0.0, yaw.cos())` (cannot aim up/down at elevated cars or sloped terrain); `fptaurus.sbx` applies zero recoil pitch/kickback when `handgun_cooldown > 0` and spawns zero muzzle flash (`lffwhite.tga`) at `POF`.
  3. **Global shared pedestrian clip & missing shoot-while-moving (`i82-client/src/lib.rs:3448-3476`)**: `animate_pedestrian_rig_system` picks ONE `clip_idx` for both local and all remote pedestrians (`if horiz_speed > 0.25 { 0 } else if handgun_cooldown > 0.05 { 20 }`), so firing while walking/strafing never plays the firing pose.
  4. **Missing ped audio, regen pad healing & water wading drag (`pedestrian.rs`, `i82-sim/src/lib.rs:999-1006`, `i82-audio/src/lib.rs`)**: `ppushcar.wav` and `regenped.wav` have **0 references**; standing on a regen pad on foot never restores `pedestrian.health`; `pedestrian.rs` never checks `world.water_level` (wading underwater at full `6.84 m/s` run speed with zero splash) or steep slope cutoff (`> 45°` walls climbed freely via `1.50 m` step-up).
- **Wave 18B Implementation Spec**:
  1. In `crates/i82-sim/src/lib.rs:990-1015`, require `!v.destroyed && (!v.occupied || v.overturned) && v.speed_mps < 9.0` to enter an empty car (allowing car-jacking of **unoccupied** cars and flipping overturned cars, while rejecting occupied moving enemy cars with a `"Vehicle is occupied!"` feed message; emit a `SimEvent::PedFlipCar` mapped to `"ppushcar.wav"` on flip!).
  2. Add `aim_pitch: f32` to `PedestrianState`/`PedestrianInput` (driven by mouse Y / look pitch) so `.45 Handgun` fires in 3D, add recoil kickback `(pitch +0.22 rad, -0.07 m back)` decaying over `handgun_cooldown` to `fptaurus.sbx` (`lib.rs:4175`), and spawn a brief `lffwhite.tga` flash at `POF`.
  3. In `pedestrian.rs::step`, check `world.is_on_regen_pad(self.position)` to heal `+22 HP/s` (emitting `regenped.wav`), apply `0.55x` wading speed + `pfx_wtrail.tga` ripples when `world.water_level > 0.01 && ground.height < world.water_level` (plus buoyancy/swim bob if depth `> 1.3 m`), and reject step-up onto non-driveable terrain slopes with `ground.normal.y < 0.65`.

### [P1-P4] Tire-Blowout Asymmetric Pull & Rim Drop (`wheel_blown[0..4]`)
- **Current Implementation Gaps (`crates/i82-sim/src/vehicle.rs:602-604, 1054-1058, 1312-1320`)**:
  - `wheel_blown[(seed as usize) & 3] = true` triggers when `internal_damage.suspension > 0.72` (`L602`), and its ONLY physics effect is `water_or_blown_mul = 10.0` at `L1312`.
  - On asphalt (`rolling_resistance = 0.015`), `roll_k = 0.015 * 20.0 * 10.0 = 3.0 N/(m/s)` -> at `20 m/s`, just `60 N` (`0.037 m/s²` on a `1,600 kg` car — completely imperceptible!).
  - `f_grip_lat`/`f_skid_lat`/`f_grip_long`/`f_skid_long` (`L1055-1058`) are completely unchanged on a blown wheel, hub radius `r_wheel` never drops (no lean toward the blown corner), and blown front tires exert no asymmetric steering pull.
- **Wave 18B Implementation Spec**:
  1. For any `v.wheel_blown[i]`: reduce effective wheel radius by `0.18 * r_wheel` (dropping that corner visually & physically onto the rim), cut `f_grip_lat`/`f_grip_long` by `0.42x` and `f_skid_*` by `0.55x`, and add rim-drag force `-(v.spec.mass_kg * 0.25 * GRAVITY * 0.28) * v_loc_z.signum()` (producing a genuine asymmetric yaw pull torque via `gw.r_local.cross(f_p2_body)` toward the blown side, plus sparks/rim scrape audio in `i82-client` when `v.speed_mps > 5.0`).

---

## Domain 2: Original 1999 Assets Still Unused or Partially Wired

### Complete Audit Table of Targeted 1999 Assets

| Retail Asset | Source Archive & Size | Retail Role (`i82sim.unpacked.dll` / `master.vol`) | Current Workspace Status | Priority |
|---|---|---|---|---|
| `target_t.tga` | `tga.zfs` (`300 B`, `8×8 32bpp`) | `0x1014dd0e`: full hollow square target lock box | **UNUSED (0 refs)**; `i82-ui/src/lib.rs:320, 2495` stretches a single `t_rect3.tga` corner L-bracket | **P1** |
| `lffred.tga` | `tga.zfs` (`5,862 B`, `32×32 32bpp`) | `0x10187350`, `0x101b29f6`: red lens flare (police lightbar + red traffic signal) | **UNUSED (0 refs)**; `model.rs:1330` & `scene.rs:296` substitute tinted `lfhhead.tga` | **P1** |
| `lffwhite.tga` | `tga.zfs` (`5,994 B`, `32×32 32bpp`) | `0x100574a5`, `0x10092969`, `0x100b928d`: white core lens flare (ped muzzle flash, traffic light core, police blue core) | **UNUSED (0 refs)**; `model.rs:1330` & `scene.rs:296` substitute `lfhhead.tga` | **P1** |
| `pvpgdamb.bmp` | `bmp.zfs` (`12,342 B`, `64×64 24bpp`) | `cvpitdef.sbx` node `[16] G_dammeter` (cockpit ammeter / damage gauge) | **UNUSED in HUD (0 refs)**; 3D `H_GAUGES` mesh in `cvpitdef.sbx` is completely static | **P1** |
| `pvpgarrw.bmp` | `bmp.zfs` (`3,126 B`, `32×32 24bpp`) | `cvpitdef.sbx` node `[13] G_ARROW` (cockpit target/objective directional arrow) | **UNUSED in HUD (0 refs)**; 3D `G_ARROW` in `cvpitdef.sbx` never rotates toward target/objective | **P1** |
| `font.tga` + `font.met` | Root loose (`262,162 B` `256×256 32bpp` + `7,172 B`) | `0x10048a3a..0x10154565` (11 xrefs): retail 16×16 bitmap HUD font (`u32 count=256`, `256 × 7 f32` metrics) | **UNUSED (0 refs)**; `i82-ui/src/lib.rs` uses Bevy default sans font | **P2** |
| `whacfire.wav` | `wav.zfs` (`50,956 B`) | `0x101bee7c` (`Heavy_Machine_Gun` / `gmheavy1.wdf`) & `0x101bf013` (`gmheavyt.wdf`) | **PRELOAD-ONLY (`i82-client/src/lib.rs:4769`)**: `weapons.rs:213-214` explicitly checks `heavy`/`hmg` and returns `"wmacfire.wav"`! | **P1** |
| `cough.wav` | `wav.zfs` (`139,994 B`) | `0x101a2f3a` (beside `chiphiss.wav` & `chipgas.tga`): Chipper Karpoon gas coughing | **MISWIRED**: `i82-audio/src/lib.rs:495` plays it only on `DriverEjected`, NOT on `WeaponClass::KarpoonChip` (`L483` plays only `chiphiss.wav`) | **P1** |
| `structo.wav` | `wav.zfs` (`28,970 B`) | `0x1027a238` / `0x1027a244`: `Structo_Bumper` heavy ramming impact | **OVER-BROAD**: `i82-audio/src/lib.rs:461` plays on ANY `impact_speed > 20.0` collision regardless of bumper/ramming | **P1** |
| `vfirblaz.wav` | `wav.zfs` (`152,782 B`) | `0x10083f3c`, `0x101875ce`: continuous looping vehicle blaze fire sound | **PARTIAL**: `i82-client/src/lib.rs:2152-2154` triggers it as a repeating `1.40 s` one-shot (overlapping/gapping a 152 KB loop) | **P1** |
| `eexonost.wav` | `wav.zfs` (`208,492 B`) | `0x1007c8a4` (beside `eexodama.wav`, `engndmg.wav`): engine no-start / cranking failure | **PARTIAL/MIS-TIMED**: `i82-client/src/lib.rs:2155-2157` fires it every `1.80 s` even while coasting/idling whenever `engine >= 0.75`, instead of on failed starter/throttle crank | **P1** |
| `Data/VO/gnta*.wav` (`[P]` Poetry) | `Data/VO/` (68 `gnta*.wav` + 10 `ep*.wav` poems) | `i82.zfs:master.vol` `Poetry_Data` (`23 Poem` clips: `ep001v01..ep023v00` + `gnta4v10..12` + `gntauv00..09`; plus Skye `Request`/`Thanks`/`NotNow`) | **BROKEN/INCOMPLETE**: `i82-server/src/lib.rs:259` grabs all 68 `gnta*.wav` (playing death yells & combat chatter, missing all 10 `ep*.wav` poems); `[P]` (`lib.rs:1539`) is **WASM-only** (no-op on native) and fails in Local-Folder WASM mode (`web/app.js:526` requires `/assets/vo/`) | **P1** |

- **Additional High-Value Unused `wav.zfs` Cues (29 / 141 still unreferenced)**:
  - **Weapons**: `wgrdfire.wav` (Grenade Launcher fire — `master.vol`), `wacidthr.wav` (Acid Thrower — `master.vol`), `wmcan.wav`, `missile.wav`, `mortar.wav`.
  - **Pedestrian**: `ppushcar.wav` (`0x10091bda`, car flip on foot), `regenped.wav` (`0x10091c1c`, ped regen pad heal).
  - **Terrain / Weather**: `tmudimpa.wav`, `tsanimpa.wav`, `tsnoimpa.wav`, `envrain2.wav`, `bthunder.wav`.

### Wave 18B / 19 Implementation Spec (Assets & Audio)
1. **Quick P1 Wins (Wave 18B)**:
   - `crates/i82-sim/src/weapons.rs:214`: change `"wmacfire.wav"` -> `"whacfire.wav"` for `heavy`/`hmg`; also map `WeaponClass::Grenade` -> `"wgrdfire.wav"` and `WeaponClass::Acid` -> `"wacidthr.wav"`.
   - `crates/i82-audio/src/lib.rs:460-496`: play `"cough.wav"` when `WeaponClass::KarpoonChip` hits the player (alongside `"chiphiss.wav"`), and gate `"structo.wav"` on `has_front_bumper` / `contact_damage_bonus > 0.0` collisions (using `"tconimpa.wav"` / `"vcrashlt.wav"` otherwise).
   - `crates/i82-client/src/lib.rs:2152-2157`: move `vfirblaz.wav` to a dedicated looping voice (`fireVol` in `set_audio_state_json` + native `FireAudioMarker`) when `fire_timer > 0.0`, and trigger `eexonost.wav` only when `!pv.engine_running && (throttle > 0.2 || keys.just_pressed(KeyCode::KeyS))` or `stall_timer > 0.0`.
   - **Fix `[P]` Poetry (`crates/i82-server/src/lib.rs:259`, `crates/i82-client/src/lib.rs:1539`, `crates/i82-audio/src/lib.rs`)**: parse `i82.zfs:master.vol` `Poetry_Data` (`SoundType: Poem` -> exact 23 retail poems: `ep001v01`, `ep002v00`..`ep023v00`, `gnta4v10..12`, `gntauv00..09`), wire `[P]` on **native** too via `i82-audio`, and support local-folder IMA-ADPCM decoding in `web/app.js` when `assetBaseUrl()` is empty.
   - **Visual Flares & Reticle (`model.rs:1330`, `scene.rs:296`, `i82-ui/src/lib.rs:320`)**: load `lffred.tga` + `lffwhite.tga` (add to WASM starter preload) for police lightbars, traffic lights, and ped muzzle flash; load `target_t.tga` for the closed target lock box (or render 4 mirrored `t_rect3.tga` corners).
   - **Animate `cvpitdef.sbx` `H_GAUGES` (`model.rs`, `i82-client/src/lib.rs`)**: tag `G_ARROW` (`pvpgarrw.bmp`) and `G_dammeter` (`pvpgdamb.bmp`) + `G_al*`/`G_da*` in `cvpitdef.sbx` so `G_ARROW` rotates in real time toward the locked target / enemy trout / next race checkpoint and `G_dammeter` reflects vehicle condition; also show `pvpgarrw.bmp` on the 2D HUD compass when not in Interior view.
2. **Bitmap Font (Wave 19 P2)**:
   - Parse `font.met` (`u32 count = 256`, followed by 256 structs of `[pad_x, width, height, u0, v0, u1, v1]: [f32; 7]`) paired with `font.tga` (`256×256 32bpp`) in `crates/i82-ui` for authentic 1999 bitmap HUD score/kill-feed/ticker rendering.

---

## Domain 3: Multiplayer & Modes Edge Cases (`modes.rs`, `mp.rs`, `i82-client`, `i82-sim`)

### [P0-M1] Hot Potato Countdown Sync Desync & Missing 5-Second "No Give-Back" Rule
- **Retail Evidence**:
  - `readme.txt:462-466`: *"5 SECOND 'NO GIVE-BACK' RULE FOR HOT POTATO: ...the giver is safe from a return of the potato for 5 seconds."*
  - `strings.ldl:1214-1215`: Hot Potato timer configurable `15..300 s`.
- **Current Implementation Bugs**:
  1. **Client-side divergent timer & detonation (`crates/i82-sim/src/lib.rs:1633`, `crates/i82-client/src/lib.rs:5016-5074`)**: Every non-host client runs `self.mode_runtime.step(dt, ...)` locally, decrementing `potato.timer`, detonating locally at `0.0`, and picking a different next carrier via local `(self.match_time * 13.0) as usize`. Host `mode_sync` only broadcasts every **`45` ticks (`0.75 s`)** (`lib.rs:5018`), causing `0.75 s` timer snaps and missed detonations when host resets `timer` to `25.0` before a client reaches `0.0`.
  2. **Missing sync fields (`crates/i82-client/src/lib.rs:5033-5042`, `i82-sim/src/lib.rs:587-590`)**: `potato_json` only sends `carrier` and `timer` — omitting `max_timer` (breaks spin-rate scaling when host customizes `potato_timer_sec`), `last_giver_id`, and `no_giveback_timer`, and never broadcasts an explicit `PotatoDetonated` / `PotatoTransferred` event.
  3. **Wrong handoff cooldown (`crates/i82-sim/src/modes.rs:334-365`)**: uses one global `handoff_cooldown = 1.2` seconds (blocking ALL passes for 1.2 s, then allowing instant give-back ping-pong at 1.2 s instead of retail's 5.0 s per-giver immunity!).
- **Wave 18B Implementation Spec**:
  1. Replace `handoff_cooldown: f32` with `last_giver_id: Option<u32>` + `no_giveback_timer: f32` (`5.0 s`) + `min_transfer_debounce: f32` (`0.25 s`) in `HotPotatoState`, rejecting transfers only back to `last_giver_id` while `no_giveback_timer > 0.0`.
  2. Increase host `ModeSync` cadence in Hot Potato mode to **10 Hz** (`every 6 ticks`) + immediate event-triggered flush on carrier transfer or detonation, include `max_timer`, `last_giver_id`, `no_giveback_timer`, and `seq: u32`, and gate `step_hot_potato` detonation/carrier-reassignment to the **authoritative host** (clients only visually interpolate `timer` and spin angle between authoritative packets, applying explosion/damage on host `PotatoDetonated` packet).

### [P0-M2] Race Mode Has Zero 3D Checkpoint Visuals, Radar Blips, or HUD Direction
- **Retail Evidence**:
  - `i82sim.unpacked.dll` `0x100dc358 "Race_Track"` + `0x100dc743 "ra22ra22.stf"` (`ra22ra22.sbx`); retail arenas also ship `a_ptcone.sbx` (traffic cone) and `a_ctffl1..4.sbx` (team flags).
- **Current Implementation Gaps (`crates/i82-sim/src/modes.rs:173-194`, `crates/i82-client/src/lib.rs`, `crates/i82-ui/src/lib.rs`)**:
  - `modes.rs:174` synthesizes 6 checkpoints from `world.spawn_points` (`18 m` invisible radius).
  - Across ALL of `i82-render`, `i82-client`, and `i82-ui`, there are **ZERO 3D checkpoint entities**, **ZERO radar map blips for checkpoints**, and **ZERO directional arrow/distance readouts**! In `m06`, `m08`, `m10`, `m13` (and all arenas), Race mode is completely unplayable without blind guesswork.
- **Wave 18B Implementation Spec**:
  1. In `crates/i82-client/src/lib.rs`, when `mode == GameMode::Race`, spawn retail `a_ptcone.sbx` twin gate pylons (14 m apart perpendicular to track tangent) + a floating `ra22ra22.sbx` / `a_ctffl1.sbx` beacon + vertical translucent beam at every checkpoint, highlighting the player's **active** `next_checkpoint` in bright pulsing gold/green and dimming completed/future checkpoints.
  2. In `crates/i82-ui/src/lib.rs`, render the active checkpoint as a pulsing yellow/white `userblip.tga` icon on the radar map, drive `pvpgarrw.bmp` (3D `G_ARROW` + HUD arrow) to point directly toward the active checkpoint, and display distance in meters + `CP X/N` in the HUD banner.
  3. Order `modes.rs` race checkpoints by nearest-neighbor TSP loop around the arena perimeter (instead of raw `.msa` declaration order, which criss-crosses spawns chaotically on `m06`/`m08`/`m10`/`m13`) and sync the checkpoint list in `ModeSync` / `Welcome` so all MP peers race the exact same course.

### [P1-M3] Scored Mode Missing Vehicle-Value `SALVAGE`, `BAD FORM` Penalty & Optional `$` Bounty Pickups
- **Retail Evidence**:
  - `i82.zfs:simtext.txt` L32 (`$%.2f`), L69 (`Cash`), L137 (`SALVAGE` — gaining cash from killing an enemy), L138 (`BAD FORM` — losing cash from killing a normal/friendly), L139 (`TOTAL`).
  - `i82.zfs:m01..m15.msa` embed `Cash: 50.0` / `Cash: 100.0` on vehicles, and `i82.zfs:strings.ldl:1551` tracks every vehicle's exact dollar `Value` (`$4,000..$80,000`).
- **Current Implementation Gaps (`crates/i82-sim/src/modes.rs:299-325`)**:
  - `record_kill` awards a hardcoded flat `+$2500` on every kill regardless of whether the victim drove a `$4,000` golf cart or a `$45,000` Moth Tanker.
  - Zero `BAD FORM` cash penalty when killing a teammate (`attacker.team == victim.team && victim.team != 0`) or committing suicide.
  - No physical salvage/bounty `$` drop crate or kill-streak bounty escalation.
- **Wave 18B Implementation Spec**:
  1. Store `pub vehicle_value: i32` on `VehiclePhysicsSpec` (computed from chassis + mounted weapons/specials value matching `web/garage.js` / retail `.vdf` pricing, defaulting to `$10,000`).
  2. In `modes.rs::record_kill` for `GameMode::Scored`: award `SALVAGE = (victim.spec.vehicle_value / 4).clamp(1000, 15000)` + streak bounty bonus (`+$500 * victim_kill_streak`) on enemy kills, and deduct `BAD FORM` (`-$2500`) on friendly kills/suicides, formatting feed lines with `simtext` #137 (`SALVAGE`) / #138 (`BAD FORM`).
  3. Optionally spawn a glowing salvage pickup crate (`a_ctfba1` / salvage crate prop) at the wreck site for 15 s worth an extra `+$1,000` cash bonus on drive-through pickup.

### [P1-M4] Missing Spectator / Death-Orbit Camera While Waiting for Respawn
- **Current Implementation Gaps (`crates/i82-client/src/lib.rs:1304-1356`, `crates/i82-sim/src/vehicle.rs:607`)**:
  - `chase_camera_pose_from_sim` never checks `v.destroyed`. During the `4.5 s` `respawn_timer` (or indefinitely if Auto-Respawn is off / match is over), `Interior`/`Hood` cameras remain stuck inside the charred `H_HULK` shell and `Chase` freezes behind the wreck, with **0** spectator support (`spectat` has 0 references workspace-wide).
- **Wave 18B Implementation Spec**:
  1. In `crates/i82-client/src/lib.rs:1307-1355`, when `v.destroyed` is true:
     - Automatically pull out of `Interior`/`Hood` into a smooth elevated **Death-Orbit Camera** (`radius = 12.0 m`, `height = 4.8 m`, orbiting `v.position` at `0.55 rad/s` for the first `2.0 s`, or tracking `last_attacker_id` if known).
     - Allow pressing `Left/Right` (or `LMB`/`RMB` / `[` `]`) while dead or during `match_over` to cycle `spectate_target_id: Option<u32>` across living vehicles/peers, showing a compact HUD banner `"DESTROYED — Respawning in X.Xs | [<- / ->] Spectate: <Driver>"`.
     - Reset `spectate_target_id = None` automatically upon respawn.

---

## Domain 4: All 15 Retail MP Arenas (`m01..m15`) Automated Smoke Audit

Every single `.msa`, `.mrm`, `.map`, `.aim`, `.stf`, `.sbx`, sky/horizon/reflection texture, terrain texture, spawn point (`412` `a_spawn.stf` + `15` `User_Header`), water plane, gate, switch, regen pad, and trout base was programmatically audited against `.game-data/i82/`.

### Per-Arena Health Matrix (`m01`–`m15`)

| Arena | Description | Height `[min, max]` m | Water Level / Wet Tiles (in play) | Sky / Horizon | Spawns (by team) | Trouts / Regens (`gyrpt1`+`gyrpt2`) | Gates / Switches | `.aim` | Verified Glitches Found |
|---|---|---|---|---|---|---|---|---|---|
| **m01** | Area 49 Brawl | `[1.00, 203.00]` | `0.50` / `0 (0)` | `ht03sk00.bmp` / `ht03sl00.tga` | `24` `{0:8,1:8,2:8}` | `2` / `1+2` | `3` / `0` | Yes | **P0** Driveable gate `aaedrjp1.stf` vanishes & lifts on approach; **P1** `aagyrpt1` false regen + `aagyrpt2` `H_REGEN` `+9.53m` offset; wasted water plane |
| **m02** | Country Club | `[0.00, 121.50]` | `0.50` / `10508 (64)` | `ht03sk00.bmp` / `ht03sl00.tga` | `40` `{0:8,1:8,2:8,3:8,4:8}` | `4` / `1+2` | `0` / `0` | **No** | **P0** Double Z-fighting water planes; **P1** `aagyrpt1` false regen + `H_REGEN` offset; **P2** spawn #9 (`1040.6, 703.7`) `1.13m` from `a_ctfba1` wall; spawn #2 `dy=+3.06m`; no `.aim` navmesh |
| **m03** | Mall Brawl | `[6.40, 60.00]` | `0.50` / `0 (0)` | `ht04sk00.bmp` / `ht04sl00.tga` | `26` `{0:10,1:8,2:8}` | `2` / `1+4` | `15` / `0` | Yes | **P0** Driveable gates `a_mldpd1.stf` lift & lose floor collision; **P1** `aagyrpt1` false regen + `H_REGEN` offset; wasted water plane |
| **m04** | Urban Riverbed Brawl | `[0.00, 157.00]` | `0.50` / `50 (50)` | `ht23sk00.bmp` / `hblacksl.tga` | `24` `{0:8,1:8,2:8}` | `2` / `1+2` | `2` / `2` | Yes | **P0** Double Z-fighting water planes; **P1** `aagyrpt1` false regen + `H_REGEN` offset; **P2** 2 switches (`dy=+15.1m/+20.0m` on upper decks) are `1,200–1,900m` from `A_swrbg1` gates (> `120m` cap -> dead switches) |
| **m05** | Vegas, Baby | `[1.00, 136.28]` | `0.50` / `0 (0)` | `ht01sk00.bmp` / `ht01sl00.tga` | `26` `{0:10,1:8,2:8}` | `2` / `1+1` | `0` / `0` | Yes | **P1** `aagyrpt1` false regen + `H_REGEN` offset; wasted water plane *(wall-mount `a_bldlmp1.sbx` verified authentic)* |
| **m06** | Circus Brawl | `[0.00, 101.50]` | `0.50` / `69 (18)` | `ht04sk00.bmp` / `ht04sl00.tga` | `27` `{0:11,1:8,2:8}` | `2` / `1+2` | `0` / `0` | **No** | **P0** Double Z-fighting water planes + `a_eramp1.sbx` ramp-entry spike (`38.2°`); **P1** `aagyrpt1` false regen + `H_REGEN` offset; **P2** no `.aim` navmesh |
| **m07** | Construction Site Brawl | `[0.00, 133.73]` | `0.50` / `74 (70)` | `ht14sk00.tga` / `ht14sl00.tga` | `23` `{0:7,1:8,2:8}` | `2` / `1+1` | `0` / `0` | Yes | **P0** Double Z-fighting water planes; **P1** `aagyrpt1` false regen floating at `y=54.50m` (`dy=+44.73m`!) + `H_REGEN` offset |
| **m08** | Rank's Pit | `[0.50, 185.10]` | `0.50` / `0 (0)` | `ht06sk00.bmp` / `ht06sl00.tga` | `26` `{0:10,1:8,2:8}` | `2` / `0+0` | `0` / `1` | **No** | **P2** 0 regen pads (authentic pit), 1 orphan switch `aastsw00.stf` with 0 gates, wasted water plane, no `.aim` navmesh |
| **m09** | Action Sewers | `[0.00, 157.00]` | `0.50` / `49 (3)` | `ht23sk00.bmp` / `hblacksl.tga` | `24` `{0:10,1:8,2:6}` | `2` / `1+1` | `2` / `0` | Yes | **P0** Double Z-fighting water planes; **P1** `aagyrpt1` false regen + `H_REGEN` offset *(note: Team 2 has 6 spawns vs Team 1's 8)* |
| **m10** | Circle of Death | `[1.00, 108.80]` | `0.00` / `0 (0)` | `ht03sk00.bmp` / `ht03sl00.tga` | `30` `{0:10,1:10,2:10}` | `2` / `1+1` | `0` / `0` | **No** | **P0** `a_eramp1.sbx` ramp-entry spike; **P1** `aagyrpt1` false regen + `H_REGEN` offset; **P2** no `.aim` navmesh |
| **m11** | 3 the Hard Way | `[10.00, 164.17]` | `0.00` / `0 (0)` | `ht03sk00.bmp` / `ht03sl00.tga` | `29` `{0:13,1:8,2:8}` | `2` / `1+2` | `0` / `0` | **No** | **P1** `aagyrpt1` false regen + `H_REGEN` offset; **P2** spawn #17 `dy=+2.06m`; no `.aim` navmesh |
| **m12** | Area 49 Surface | `[1.00, 205.50]` | `0.50` / `0 (0)` | `ht17sk00.bmp` / `ht17sl00.tga` | `24` `{0:8,1:8,2:8}` | `2` / `1+2` | `6` / `0` | Yes | **P0** Driveable gate `aaedrjp1.stf` lifts & drops floor; **P1** `aagyrpt1` false regen + `H_REGEN` offset; wasted water plane |
| **m13** | On High | `[0.00, 131.00]` | `0.50` / `2 (0)` | `ht12sk00.bmp` / `ht12sl00.tga` | `28` `{0:10,1:9,2:9}` | `2` / `1+1` | `0` / `0` | **No** | **P0** Double Z-fighting water planes (on 2 edge tiles); **P1** `aagyrpt1` false regen buried at `y=95.82m` (`dy=-4.18m`) + `H_REGEN` offset; **P2** no `.aim` navmesh |
| **m14** | Action Mall | `[6.40, 60.00]` | `0.50` / `0 (0)` | `ht04sk00.bmp` / `ht04sl00.tga` | `26` `{0:10,1:8,2:8}` | `2` / `1+4` | `15` / `0` | Yes | **P0** Driveable gates `a_mldpd1.stf` lift & lose floor collision; **P1** `aagyrpt1` false regen + `H_REGEN` offset; wasted water plane |
| **m15** | Action Construction Site | `[0.00, 133.73]` | `0.50` / `74 (70)` | `ht14sk00.tga` / `ht14sl00.tga` | `24` `{0:8,1:8,2:8}` | `2` / `1+1` | `0` / `0` | Yes | **P0** Double Z-fighting water planes; **P1** `aagyrpt1` false regen floating at `y=54.50m` (`dy=+44.73m`) + `H_REGEN` offset |

**Clean Checks Verified Across All 15 Arenas (`0` defects):**
- **Zero missing assets**: 100% of `.stf`, `.sbx`/`.six`, SBX material `.bmp`/`.tga`, `.mrm` terrain textures, `Sky_Texture` (including `ht14sk00.tga` on `m07`/`m15`), `Horizon_Texture`, `Reflection_Map`, `m01..m15.map`, and `m01..m15.tga` radar textures resolve cleanly in retail ZFS archives.
- **Zero broken/zero-vertex props**, **zero OOB spawns**, **zero underwater spawns**, **zero duplicate/overlapping spawns (< 4 m)**, and **zero spawns inside solid box colliders** across all 412 spawn points + 15 user spawns.

### Arena Glitch Implementation Specs (Wave 18B)
1. **[P0-A1] Eliminate Duplicate Z-Fighting Water Plane (`crates/i82-render/src/terrain.rs:444-477`, `crates/i82-render/src/scene.rs:477-516`)**:
   - Remove the duplicate static water plane from `terrain.rs:444-477` (keep `AnimatedWater` as the single authoritative water surface in `scene.rs:477`), AND gate `scene.rs:477` on `msa.water.level > 0.01 && (msa.water.texture.is_some() || min_terrain_y < msa.water.level - 0.05)` so dry arenas (`m01`, `m03`, `m05`, `m08`, `m12`, `m14`) don't spawn an unused 4096×4096 transparent quad under the map.
2. **[P0-A2] Never Lift or Disable Floor Collision on Driveable Gates (`crates/i82-sim/src/world.rs:537, 1022-1026`, `crates/i82-render/src/scene.rs:267`, `crates/i82-client/src/lib.rs:3318`)**:
   - Store `pub is_driveable: bool` on `GateInstance` (`stf_def.driveable`). For driveable gates (`aaedrjp1.stf` in `m01`/`m12`, `a_mldpd1.stf` in `m03`/`m14`), keep `mc.active = true` at all times (never drop floor collision!) and do NOT apply `tf.translation.y += lift_height` (animate only sub-nodes like `Door_left`/`Door_right` or keep static driveable ramp intact).
3. **[P1-A3] Fix `RegenPad` Class Filtering & `H_REGEN` Node Offset (`crates/i82-sim/src/world.rs:416-421`)**:
   - Register a `RegenPad` **only** when `stf_def.class == ObjectClass::Regen` (`aagyrpt2.stf`), never on `aagyrpt1.stf` (`Structure_Object`) or generic `trigger_radius.is_some()`.
   - When `model.find_node("H_REGEN")` exists on `aagyrpt2.sbx`, place the `RegenPad` center at `pos + rot * Vec3::new(h_regen.x, 0.0, h_regen.z)` (moving the trigger zone by `+9.53 m` into the actual glowing repair bay!) with `radius = stf_def.trigger_radius.unwrap_or(3.0).max(4.5)`.
4. **[P2-A4] Switch-to-Gate Pairing, `m02` Spawn Clearance & Missing-`.aim` Bot Waypoints**:
   - In `world.rs:1001`, allow switches to toggle the nearest arena gate(s) even beyond `120 m` (fixes `m04` riverbed switches `1,200–1,900 m` from `A_swrbg1.stf`).
   - On arenas without a retail `.aim` navmesh (`m02`, `m06`, `m08`, `m10`, `m11`, `m13`), generate a lightweight coarse runtime waypoint graph from `spawn_points` + `trout_zones` + `regen_pads` (filtered for LOS/water/solid colliders) in `SimWorld::from_arena` so bots navigate around `m02`'s 334 obstacles and water basins cleanly.
   - Add a `1.5 m` mesh-wall nudge during spawn placement (`SimSession::new` / respawn) so `m02` spawn #9 clears `a_ctfba1.stf` cleanly.

---

## Recommended Wave 18B / 19 Parallel Execution Tracks

| Track | Scope & Target Files | Deliverables |
|---|---|---|
| **Track A (Arena & Render Fixes — P0)** | `crates/i82-render/src/{terrain,scene,model}.rs`, `crates/i82-sim/src/world.rs`, `crates/i82-client/src/lib.rs` | `P0-A1` (remove duplicate Z-fighting water plane), `P0-A2` (protect driveable gates `aaedrjp1`/`a_mldpd1` from lifting & losing floor), `P1-A3` (`ObjectClass::Regen`-only + `H_REGEN` `+9.53 m` offset), `P1` `lffred.tga`/`lffwhite.tga` emergency & traffic flares, `P2-A4` (`m04` switch pairing + fallback nav graph for 6 non-`.aim` arenas) |
| **Track B (Physics & Ped Fidelity — P0/P1)** | `crates/i82-sim/src/{vehicle,pedestrian,lib}.rs`, `crates/i82-client/src/lib.rs` | `P0-P1` (ramp-entry `prev_wheel_comp` guard + `contact.normal` suspension/drive projection), `P0-P2` (true clipped OBB `ca`/`cb` contact point in `resolve_vehicle_pair` fixing head-on & T-bone spin), `P1-P3` (empty-car-only car-jacking, 3D handgun pitch + `fptaurus.sbx` recoil/flash, `ppushcar.wav`/`regenped.wav`, ped wading & regen), `P1-P4` (true `wheel_blown` rim drop, grip loss & asymmetric pull) |
| **Track C (MP Modes, Race Visuals & Dead Cam — P0/P1)** | `crates/i82-sim/src/modes.rs`, `crates/i82-server/src/mp.rs`, `crates/i82-client/src/lib.rs`, `crates/i82-ui/src/lib.rs` | `P0-M1` (authoritative 10 Hz Hot Potato sync + `max_timer` + 5 s per-giver No Give-Back rule), `P0-M2` (3D Race checkpoint gates using `a_ptcone.sbx`/`ra22ra22.sbx`, radar blips, `pvpgarrw.bmp` compass + ordered loop), `P1-M3` (Scored `SALVAGE` by vehicle `$` value + `BAD FORM` penalty), `P1-M4` (Death-Orbit & Spectator cycle camera during respawn/match-over) |
| **Track D (1999 Assets, Audio & HUD — P1/P2)** | `crates/i82-sim/src/weapons.rs`, `crates/i82-audio/src/lib.rs`, `crates/i82-server/src/lib.rs`, `crates/i82-ui/src/lib.rs`, `crates/i82-client/src/lib.rs`, `web/app.js` | `P1` `whacfire.wav` (HMG), `wgrdfire.wav`/`wacidthr.wav`, `cough.wav` (`KarpoonChip`), `structo.wav` (`Structo_Bumper`), `vfirblaz.wav` loop + `eexonost.wav` crank trigger, `master.vol` 23-poem `Poetry_Data` on native + WASM + local-folder, `target_t.tga`, animated `cvpitdef.sbx` `G_ARROW`/`G_dammeter` (`pvpgarrw.bmp`/`pvpgdamb.bmp`), `P2` `font.tga`+`font.met` bitmap HUD renderer |
