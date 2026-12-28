# Interstate '82 — Wave 16 Continuous 1:1 Original-Fidelity & Original-Assets Audit Report

Audited directly against the retail 1999 archives (`.game-data/i82/i82.zfs`, `tga.zfs`, `bmp.zfs`, `mrm.zfs`, `wav.zfs`, `Data/Shell/ui565.zfs`, `Data/Shell/spointr0.tga`, `font.tga`/`font.met`, and `.game-data/re/i82sim.unpacked.dll` image base `0x10000000`) and the live workspace (`crates/i82-{sim,render,ui,audio,client,server,formats}` and `web/`).

Zero Rust, JS, or HTML source files were modified by this audit.

---

## Executive Priority Summary

| Priority | Count | Highest-Impact Wave 16B Parity Gaps |
|---|---|---|
| **P0** (High-impact fidelity, physics & original-asset parity) | **5** | **1.** **Unwired Original 3D/2D VFX & Cockpit Assets (`a_magma.sbx`, `mfcannon.sbx`, `mflare1.sbx`, `pfx_wtrail.tga`, `pfxpaint.tga`, `lffred.tga`, `lffwhite.tga`, `vp_wndsh.tga`)**: 3 original `.sbx` meshes sit preload-only (`i82-client/src/lib.rs:4426, 4427, 4476`) while cannons have zero muzzle flash, flares render as flat quads, and MaGMA Karpoon beacons never spawn; `vp_wndsh.tga` (`cvpitdef.sbx` mat `[11]`, `flags=0x600`) renders with `AlphaMode::Mask(0.45)` instead of translucent glass (`model.rs:345, 387-393`); **2.** **CSS-Recreated DynaDyne Controls vs 350+ Unused Retail `.rim` Assets (`ui565.zfs`) & Cursor (`Data/Shell/spointr0.tga`)**: `web/` uses only 10 `.rim` screen backgrounds + vehicle `*snap.rim` / weapon `g*.rim` sprites while all buttons (`smannn*.rim`, `sgbn*.rim`, `svc_bn*.rim`), checkboxes (`sschekc*.rim`/`sscheku*.rim`), garage grid plates (`sgr*.rim`, `svcgr*.rim`), scrollbars (`sgsl*.rim`), LED gauges (`sopled*.rim`), MP frames (`smplby*.rim`, `smpjnply.rim`), and the 16x16 pointer (`spointr0.tga`) are recreated with flat CSS; **3.** **Asymmetric Heavy Truck OBB/Pill Center Offsets (`cxmilkn.sbx` `-3.19 m`, `cmcargon.sbx` `-2.16 m`, `cmxmarxn.sbx` `-1.29 m`)**: `VehiclePhysicsSpec` lacks `bbox_center` (`vehicle.rs:250-275`), causing front collision pills to hit empty air up to `3.19 m` ahead of the cab while the rear trailer/tank clips through walls and cars (`vehicle.rs:687-726, 1409-1495`); **4.** **Police Siren Loop (`siren.wav`) Dead Code + Global Siren Lightbar Bug (`cpolice.cdf` `siren` flag)**: `siren.wav` (`263 KB`) is preloaded (`lib.rs:4602`) but **never played** on WASM or native; native `[H]` never plays `sirenoff.wav` (`lib.rs:2325`); `VehiclePoliceLight` uses one global `sim_res.siren_active` (`lib.rs:3541-3547`) instead of per-vehicle `has_siren`/`siren_on && !destroyed`; **5.** **Broken `bindings.def` Camera/E-Brake Keys & Write-Only `look_back` Bug (`i82-client/src/lib.rs:121, 1450-1459, 1524-1577`)**: `F1`/`F2` are swapped vs retail (`F1`=Interior, `F2`=Chase), `F3` Target / `F4` Cinematic are missing, `KeyZ` is bound to `look_back` instead of retail `"E Brake" "Z"`, and `sim_res.look_back` is **never read anywhere** in the camera system! |
| **P1** (Notable 1999 retail fidelity & gameplay feel) | **6** | **1.** **HUD Flat-Color Panels, `target_t.tga` vs Single `t_rect3.tga` L-Bracket, & Static Cockpit Gauges (`pvpgdamb.bmp`/`pvpgarrw.bmp`)** in `crates/i82-ui/src/lib.rs` and `crates/i82-render/src/model.rs`; **2.** **Water Wake/Splash Physics & Surface Audio Override (`m02`/`m04`/`m09`)**: `submerged` wheels trigger zero `pfx_wtrail.tga` wakes, zero `twatimpa.wav` splash audio, and fail to switch road/skid loops to `twatroll.wav`/`twatslid.wav` over concrete/dirt riverbeds (`vehicle.rs:1037, 1287`, `i82-client/src/lib.rs:1980-1993`); **3.** **Airborne Pitch Nose-Dive & Ramp-Entry Suspension Spike (`vehicle.rs:995-1012, 1306-1350`)**: zero airborne angular damping causes nose-dives off ramps, and discontinuous ramp contact spikes `f_spring` up to `9 * m * g`; **4.** **Wall-Glancing Sticking, Corner Oscillation & Unscaled Lever Spin (`vehicle.rs:1371-1396`, `world.rs:769-890`)**: single-plane pushout + averaged normal + hardcoded `1.48 m` yaw lever pins cars into walls on grazing contact; **5.** **Missing DynaDyne Menu Hover Audio (`btover.wav`) & Main-Menu Click Wiring (`template.ldl`)**: `btover.wav` (`wav.zfs`, `template.ldl:134, 260, 452`) has zero references, and `web/app.js` DynaDyne navigation buttons play zero `btclick.wav`/`btover.wav` cues; **6.** **Browser Gamepad API & Native Bevy Gamepad Input (`steer_is_analog` Dead Path)**: `VehicleInput::steer_is_analog` (`vehicle.rs:374, 776`) is ready for 1:1 analog steering, yet `getGamepads` / `Gamepad` has zero references across `web/` and `crates/`. |
| **P2** (UX completeness & residual retail polish) | **4** | **1.** **Pre-Match Ready / Host Launch Staging (`launch.ldl`, `mp.rs`, `web/app.js`)**: `launchcreatewindow`/`launchjoinwindow` (`smphngbg.rim`, `smpjngbg.rim`, `launched.rim`, `locked.rim`) are unimplemented; joining an MP room skips staging straight into live sim; **2.** **Remaining Synthetic 3D/HUD Primitives**: Laser/LARS beams still use `Cuboid(0.16, 0.16, 4.5)` (`lib.rs:236, 2890-2894`), garage preview uses an untextured grey `Plane3d(80, 80)` (`lib.rs:1168-1180`), and 2D HUD uses Bevy default sans font instead of retail `font.tga` + `font.met`; **3.** **Residual Wave 14 Physics Clamps (`vehicle.rs:202, 257, 846`)**: `he` floor (`0.85, 0.55, 1.6`) still inflates `cxgolfct.sbx` (`0.97 x 1.14 x 1.78 m`) to sedan size, `engine_power` floors at `80.0` instead of `0x1005e58d` (`< 100.0 -> 260.0`), and `burnout_active` is still gated on `v.is_player` (`vehicle.rs:846`); **4.** **Remaining High-Value Unused `wav.zfs` Cues**: `esmarx.wav` (not preloaded on WASM!), `eexonost.wav`, `vfirblaz.wav`, `cough.wav`, `structo.wav`, `whacfire.wav`, `wgrdbnc.wav`, `tmudimpa/tsanimpa/tsnoimpa/twatimpa.wav`, and `missile.wav` (39/141 `wav.zfs` files still unreferenced). |

> **Retail Archive Corrections Verified in Wave 16 (Do Not Implement Non-Existent Assets):**
> - **`cmbustop.sbx` does NOT exist in retail `i82.zfs`**: Exhaustive scan of all 1,547 files in `i82.zfs` shows only **`cxbusn.sbx`** (`cxbusn.cdf`, `'82 Moth Dudehauler`, `z = [-4.90, +5.04]`, `bbox_center.z = +0.07 m`, length `9.94 m`). The three strongly asymmetric heavy trucks are **`cxmilkn.sbx`** (`-3.19 m`), **`cmcargon.sbx`** (`-2.16 m`), and **`cmxmarxn.sbx`** (`-1.29 m`), plus **`costagn.sbx`** (`+0.47 m`).
> - **`a_magma.sbx` is the MaGMA Karpoon magnetic beacon, NOT a terrain lava pool**: Verified via `i82.zfs:gmakarpo.wdf`, `i82sim.unpacked.dll` (`0x10279824 "a_magma.six"`), and `i82-inspect model a_magma.sbx` (`60 verts, 90 tris`, texture `a_magma.tga`). It attaches to a target vehicle when `veh.threats.magma_beacon_timer > 0.0`.
> - **Already Verified Live (Wave 15/16A Landed Cleanly — No Rework Needed)**: `VehicleExteriorBody` hiding + `ModelLod::VpitHood` (`model.rs:102, 1138-1161`, `lib.rs:3500-3513`), `TrafficLightLens` 36 s N/S-E/W cycle (`scene.rs:294-335`, `lib.rs:3525-3539`), `ModelLod::Dead` ruins (`lib.rs:3244-3265`), `VehiclePoliceLight` node extraction (`model.rs:1311, 1415-1429`), garage `fit0..2.wav` / `notfit.wav` / `listclick.wav` (`web/garage.js:474, 486, 494, 505` + WASM preload `lib.rs:4603-4607`), `ping_ms` in `mp.rs`, and `mbrawl.slc`/`mpotat.slc` CB Radio VO (`lib.rs:2112-2142`).

---

## Area 1: Original Files vs Synthetic/Recreated Audit (`i82-render`, `i82-ui`, `i82-client`, `web/`)

### [P0-A1-1] Preload-Only & Unreferenced Original 3D/2D VFX Assets (`a_magma.sbx`, `mfcannon.sbx`, `mflare1.sbx`, `pfx_wtrail.tga`, `pfxpaint.tga`, `lffred.tga`, `lffwhite.tga`, `vp_wndsh.tga`)
- **Retail Archive Evidence**:
  - `i82.zfs:a_magma.sbx` (`5,117 B`, `60 verts / 90 tris`, tex `a_magma.tga`, `0x10279824 "a_magma.six"`): 3D MaGMA Karpoon magnetic beacon attached to tagged vehicles.
  - `i82.zfs:mfcannon.sbx` (`2,147 B`, `28 verts / 20 tris`, tex `muzzle.tga`): 3D muzzle flash for cannons/autocannons.
  - `i82.zfs:mflare1.sbx` (`2,068 B`, `26 verts / 32 tris`, tex `a_mort1.bmp`, `0x1026ed80 "mflare1.six"`): 3D countermeasure flare canister.
  - `tga.zfs:pfx_wtrail.tga` (`16,428 B`, `64x64 32bpp`, `0x1027973c`): water wake & splash spray sprite.
  - `tga.zfs:pfxpaint.tga` (`4,140 B`, `32x32 32bpp`, `0x1027972c`): Paint Sprayer rear mist/splat particle.
  - `tga.zfs:lffred.tga` (`5,862 B`, `32x32 32bpp`, `0x1027980c`) & `tga.zfs:lffwhite.tga` (`5,994 B`, `32x32 32bpp`, `0x1026cd10`): dedicated red and white lens flares (used by `Traffic_Light::ctor` at `0x100b92b1` and emergency lightbars).
  - `tga.zfs:vp_wndsh.tga` (`16,428 B`, `64x64 32bpp`, `0x1026f71c`): `cvpitdef.sbx` material `[11]` (`flags=0x600`, node `[33] Windshield`).
- **Current Implementation Gaps**:
  - `crates/i82-client/src/lib.rs:4426, 4427, 4476`: `a_magma.sbx`, `mfcannon.sbx`, and `mflare1.sbx` appear **only** in the WASM preload list — zero spawn calls exist anywhere!
    - `lib.rs:1891-1937` (`SimEvent::WeaponFired`): `WeaponClass::Cannon` falls into `_ => {}` (no muzzle flash at all) and `pending_muzzle_flashes` is a `bool` (`is_rocket`), unable to select `mfcannon.sbx`.
    - `lib.rs:1849-1876` (`SimEvent::CountermeasureDeployed { is_flare: true }`): spawns 4 flat `billboard_mesh` (`pfx_flare.tga`) quads instead of the 3D `mflare1.sbx` canister + trailing glow.
    - `lib.rs:2919-2969` & `SimEvent::KarpoonHit`: `WeaponClass::KarpoonMagma` never spawns `a_magma.sbx` attached to the victim vehicle while `veh.threats.magma_beacon_timer > 0.0`.
  - `pfx_wtrail.tga` and `pfxpaint.tga` have **0 references** anywhere: driving through water spawns dry dust (`lib.rs:3746-3762`), and `WeaponClass::DropperPaint` emits zero rear spray particles (`lib.rs:1891-1937` falls into `_ => {}`).
  - `lffred.tga` and `lffwhite.tga` have **0 references**: `crates/i82-render/src/model.rs:1326, 1363-1382` and `crates/i82-render/src/scene.rs:296` substitute `lfhhead.tga` (headlight halo) for police red/blue lightbars and traffic signal lenses.
  - `crates/i82-render/src/model.rs:345, 387-393`: `is_glass_mat = is_window && !is_vehicle_paint` is `false` for `cvpitdef.sbx`, so `vp_wndsh.tga` (`flags=0x600`, semi-transparent 32bpp glass) falls into `AlphaMode::Mask(0.45)` instead of `AlphaMode::Blend`, rendering either solid opaque or binary punched-out glass across the interior view.
- **Wave 16B Implementation Spec**:
  1. In `crates/i82-render/src/model.rs:345`, extend glass detection to `let is_glass_mat = (is_window || mat.texture_name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case("vp_wndsh.tga"))) && !is_vehicle_paint;` so `cvpitdef.sbx` node `[33] Windshield` renders with `AlphaMode::Blend`, `double_sided = true`, and specular gloss.
  2. Replace `pending_muzzle_flashes: Vec<(Vec3, Quat, bool)>` (`i82-client/src/lib.rs:124, 1891-1937, 3124-3151`) with `enum MuzzleFlashKind { MachineGun, Cannon, Rocket }` mapping to `"mfmachgn.sbx"`, `"mfcannon.sbx"`, and `"mfrocket.sbx"`, and trigger `MuzzleFlashKind::Cannon` on `WeaponClass::Cannon`.
  3. On `SimEvent::CountermeasureDeployed { is_flare: true }` (`lib.rs:1849`), spawn `mflare1.sbx` with `FlyingDebris`-style ballistic motion plus trailing `pfx_flare.tga` embers.
  4. Spawn `a_magma.sbx` (tagged `MagmaBeaconVisual { vehicle_id }`) on any vehicle with `threats.magma_beacon_timer > 0.0`, pulsing/rotating on the roof until the timer expires.
  5. Load `pfx_wtrail.tga` (`water_wake_mat`) and `pfxpaint.tga` (`paint_spray_mat`) in `VfxAssets::load` (`lib.rs:200-230`) + WASM starter list (`lib.rs:4460`); emit `pfxpaint.tga` spray clouds on `WeaponClass::DropperPaint` fire/`PaintSplat` and `pfx_wtrail.tga` wakes whenever `v.in_water && v.speed_mps > 2.5`.
  6. Load `lffred.tga` (for `cop_red_mat` in `model.rs:1363` and Red `TrafficLightLens` in `scene.rs:321`) and `lffwhite.tga` (for `cop_blue_mat` tinted blue and Green/Yellow `TrafficLightLens` core), adding both to the WASM starter preload list (`lib.rs:4472`).

### [P0-A1-2] CSS-Recreated DynaDyne Controls vs 350+ Unused Retail `.rim` Assets (`ui565.zfs`) & Cursor (`spointr0.tga`)
- **Retail Archive Evidence**:
  - `Data/Shell/ui565.zfs` ships **374** original 1999 `.rim` shell textures; `web/app.js:527-540` only binds **10** screen backgrounds (`smannbg`, `smannwn`, `smanstu2`, `siawbg01`, `smplbybg`, `smpgscbg`, `svcwbg01`, `sgvcrp01`, `sopwnbg1`, `smpstsbg`) and `web/garage.js` binds `*snap.rim` / `g*.rim` sprites.
  - **Unused authentic `.rim` assets verified in `ui565.zfs`**:
    - **DynaDyne 3-state buttons (`template.ldl:127-144, 253-260, 306-312`)**: `smannn11/12/13.rim` (main buttons normal/hover/pressed), `smannn21/22/23.rim` (small buttons), `sgbnrd11..13.rim` / `sgbnor11..13.rim` / `sgbnbl11..13.rim` / `sgbngr11..13.rim` (red/orange/blue/green DynaDyne hardware keys — currently flat `#a61e1c`/`#c45f12`/`#195b9c`/`#1d7f36` CSS boxes at `web/index.html:244-258`!), `svc_bn11/12/13.rim` (garage tabs), `ssbnm11/12/13.rim` (prev/next/close/help).
    - **Garage grid plates & mount icons**: `sgrlgbm1.rim`, `sgrlghd1.rim`, `sgrlgrf1.rim`, `sgrlgtr1.rim`, `sgrlgin2.rim`, `sgrlgin4.rim`, `sgrmdbm1/hd1/rf1.rim`, `sgrsmbm1/hd1/rf1.rim`, `sgrtkbm1/hd1/rf1/tr1.rim`, plus `svcgrbm1/hd1/rf1/tr1.rim` and `svcgric0..5.rim` — currently `web/garage.js:878-895` + `web/index.html:576-593` render flat CSS squares (`rgba(65,245,110,0.72)`).
    - **Checkboxes, scrollbars, sliders, LEDs**: `sschekc1..3.rim` / `sscheku1..3.rim` (checked/unchecked boxes vs `<input type="checkbox">` at `web/index.html:316-331, 906-915`), `sgslver1.rim` / `sgthumb1.rim` / `sgslbvu1..2.rim` / `sgslbvd1..2.rim`, `sopled00..10.rim` (11-step Options LED bar), `pbar0.rim`/`pbar1.rim` (progress bar).
    - **MP Lobby & Launch frames (`launch.ldl`)**: `smphngbg.rim`, `smpjngbg.rim`, `smplbyin.rim` (game info box), `smplnyct.rim` (chat log), `smplbyic.rim` (chat input), `smpjnply.rim` (players table), `launched.rim` / `locked.rim` / `open.rim` / `closed.rim` status icons.
    - **Retail Shell Cursor**: `.game-data/i82/Data/Shell/spointr0.tga` (`16x16 24bpp`, `812 B`) — ZERO references in `crates/i82-server` or `web/` (`web/index.html:75, 289, 327, 491, 597` uses default browser `cursor: pointer`/`grab`).
- **Wave 16B Implementation Spec**:
  1. Expose `Data/Shell/spointr0.tga` via `/assets/ui/spointr0.tga` (PNG-transcoded with black-key transparency in `crates/i82-server/src/lib.rs::asset_ui_png`) and set CSS `cursor: url("/assets/ui/spointr0.tga") 0 0, auto` on `#dd-overlay` / `#dd-console` (plus data-URL fallback in local-folder mode).
  2. Replace flat CSS `.dd-key-{red,orange,blue,green}` (`web/index.html:244-258`) with `sgbnrd11/12/13.rim`, `sgbnor11/12/13.rim`, `sgbnbl11/12/13.rim`, `sgbngr11/12/13.rim` (normal / `:hover` / `:active`), `.dd-pushbtn` with `smannn11/12/13.rim`, garage tabs with `svc_bn11/12/13.rim`, and `.dd-check-pill` checkboxes with `sscheku1.rim` / `sschekc1.rim`.
  3. In `web/garage.js:835-910`, render the retail `sgr{sm,md,lg,tk}{bm1,hd1,rf1,tr1}.rim` / `sgrlgin{2,4}.rim` grid plates behind each mount zone (mapping `Small`/`Medium`/`Large`/`Truck` + `Bumper`/`Hood`/`Roof`/`Trunk`/`Internal`) instead of solid CSS grid boxes, and bind `smplbyin.rim`/`smplnyct.rim`/`smpjnply.rim`/`open.rim`/`locked.rim`/`launched.rim` in the MP lobby.

### [P1-A1-3] HUD Synthetic Flat Panels, `target_t.tga` vs Single `t_rect3.tga` L-Bracket, & Static Cockpit Gauges (`pvpgdamb.bmp`/`pvpgarrw.bmp`)
- **Retail Archive Evidence**:
  - `tga.zfs:target_t.tga` (`8x8 32bpp`, `0x102754a8`): full hollow square target box (2 px border all around). `tga.zfs:t_rect3.tga` (`8x8 32bpp`, `0x10275698`): single bottom-left L-bracket corner meant to be drawn 4x (mirrored corners) around a target.
  - `bmp.zfs:pvpgdamb.bmp` (`64x64 24bpp`, `12,342 B`) & `bmp.zfs:pvpgarrw.bmp` (`32x32 24bpp`, `3,126 B`): mapped directly onto `cvpitdef.sbx` nodes `[16] G_dammeter` (ammeter/damage meter) and `[13] G_ARROW` (compass/objective arrow), alongside `[9..22]` `G_alacid/fire/heat/radar`, `G_dabrake/engine/susp/trans`, `G_speed`, `G_tachometer`, `G_Radar`, `G_weapons`.
- **Current Implementation Gaps**:
  - `crates/i82-ui/src/lib.rs:320, 2752`: loads a single `t_rect3.tga` L-bracket (`target_rect`) and stretches it as one image over the target box — `target_t.tga` has **0 references**!
  - `crates/i82-ui/src/lib.rs` still contains **34** `BackgroundColor(...)` and **11** `BorderColor` flat-color HUD widgets (e.g., `MapOverlayPanel` L660, `TimerBadgePanel` L768, weapon/special slot boxes L859/994, ammo tracks L909/1044, `ScoreboardPanel` L1737 using plain colored rectangles instead of `box0.rim`/`pbar0.rim`/`pbar1.rim` or `life_bar.bmp`, and radar blips L624/2656 using flat squares instead of tinted `userblip.tga`).
  - `cvpitdef.sbx` `H_GAUGES` nodes (`G_dammeter` `pvpgdamb.bmp`, `G_ARROW` `pvpgarrw.bmp`, `G_al*`, `G_da*`) are spawned completely frozen in 3D cockpit view (`model.rs:1164-1189`) — none hide/glow on damage/threats or rotate toward the targeted enemy/objective, and neither `pvpgdamb.bmp` nor `pvpgarrw.bmp` is used in `crates/i82-ui/src/lib.rs:333-344`.
- **Wave 16B Implementation Spec**:
  1. In `crates/i82-ui/src/lib.rs:320`, either render 4 corner `t_rect3.tga` `ImageNode`s (flipped X/Y at the 4 corners of the target frame) OR use `target_t.tga` for the full closed target box (and preload `target_t.tga` in `i82-client/src/lib.rs:4490`).
  2. Tag `cvpitdef.sbx` `H_GAUGES` child entities (`G_ARROW`, `G_alacid/fire/heat/radar`, `G_dabrake/engine/susp/trans`, `G_dammeter`) in `model.rs` so `i82-client` toggles warning lamps on active `threats` / `internal_damage > 0.25` and rotates `G_ARROW` (`pvpgarrw.bmp`) toward the active target/trout base in `CameraMode::Interior`.
  3. Replace flat radar blip `BackgroundColor` squares (`i82-ui/src/lib.rs:624, 2656`) with tinted `userblip.tga` sprites, and skin `ScoreboardPanel` / `TimerBadgePanel` with `box0.rim` / `smplbyin.rim` frames (and `life_bar.bmp` for ammo/reload tracks).

### [P2-A1-4] Remaining Synthetic 3D Meshes & Default System Font
- **Current Implementation Gaps**:
  - `crates/i82-client/src/lib.rs:236, 2890-2894`: `WeaponClass::Laser` and `WeaponClass::OrbitalUplink` still render as synthetic `Cuboid(0.16, 0.16, 4.5)` beams (`laser_beam_mesh`) instead of camera-aligned ribbon/cross quads textured with `tfx_lasr.tga`/`tfx_lars.tga` + `lfhlaser.tga`/`lars_wav.tga` endpoints.
  - `crates/i82-client/src/lib.rs:1168-1180`: Garage 3D preview sits on an untextured solid-grey `Plane3d(80, 80)` (`Color::srgb(0.24, 0.25, 0.27)`) instead of a retail concrete/garage floor texture from `bmp.zfs`/`tga.zfs` (e.g. `a_concr1.bmp` or `svcwbg01.rim`).
  - `crates/i82-ui/src/lib.rs`: uses Bevy's built-in sans font everywhere instead of the retail bitmap font `.game-data/i82/font.tga` (`256x256 32bpp`) + `font.met` (`7,172 B`, zero references in workspace).
- **Wave 16B Implementation Spec**:
  1. Replace `laser_beam_mesh` cuboid with a crossed two-plane additive ribbon textured with `tfx_lasr.tga` / `tfx_lars.tga`.
  2. Texture the garage preview floor (`lib.rs:1168`) with a tiled retail concrete texture from `bmp.zfs` + `shadowmp.tga` under the showcase car.
  3. Parse `font.met` + `font.tga` for retro HUD kill-feed/scoreboard bitmap text (optional polish after P0/P1).

---

## Area 2: Vehicle Physics & Multi-Car Edge Cases (`crates/i82-sim/src/vehicle.rs`, `world.rs`)

### [P0-A2-1] Asymmetric Heavy Truck OBB & Pill Collision Center Offsets (`cxmilkn.sbx`, `cmcargon.sbx`, `cmxmarxn.sbx`, `cxbusn.sbx`)
- **Retail Evidence** (verified via `i82-inspect model --json` across all 39 `.cdf` / `.sbx` chassis):

| Chassis CDF | Geometry SBX | Vehicle Name | `H_LOD1` Z Span | **`bbox_center.z`** | Full Size `(W, H, L)` | `H_WHEELS` Z Span |
|---|---|---|---|---|---|---|
| `cxmilkn.cdf` | `cxmilkn.sbx` | `'82 Moth Tanker` | `[-9.01, +2.62]` | **`-3.19 m`** | `(3.84, 3.73, 11.62)` | `[-7.31, +1.66]` |
| `cmcargon.cdf` | `cmcargon.sbx` | `'82 Moth Loadmaster` | `[-7.21, +2.88]` | **`-2.16 m`** | `(3.72, 4.27, 10.10)` | `[-5.48, +0.74]` |
| `cmxmarxn.cdf` | `cmxmarxn.sbx` | `'82 Moth Cab-over` | `[-5.12, +2.54]` | **`-1.29 m`** | `(3.85, 3.71, 7.66)` | `[-4.10, +1.49]` |
| `costagn.cdf` | `costagn.sbx` | `'82 Dover Stag Pickup` | `[-2.98, +3.93]` | **`+0.47 m`** | `(2.56, 2.64, 6.91)` | `[-1.28, +3.00]` |
| `cxbusn.cdf` | `cxbusn.sbx` | `'82 Moth Dudehauler` *(no `cmbustop.sbx` in retail)* | `[-4.90, +5.04]` | **`+0.07 m`** | `(2.92, 3.14, 9.94)` | `[-2.30, +2.62]` |
| `cxgolfct.cdf` | `cxgolfct.sbx` | `'79 Greens-Queen` | `[-1.14, +0.64]` | **`-0.25 m`** | `(0.97, 1.14, 1.78)` | `[-0.83, +0.53]` |

  - `i82sim.unpacked.dll` (`0x10058c2e..0x10058cc1`) builds the collision OBB centered at `0.5 * (bbox_min + bbox_max)` rather than `(0, 0, 0)`.
- **Current Implementation Gaps**:
  - `crates/i82-sim/src/vehicle.rs:250-276`: `VehiclePhysicsSpec` stores `bbox_min`/`bbox_max` but **no `bbox_center: Vec3`**.
  - `vehicle.rs:687-726` (`resolve_pill_world_collision`): samples `[pos + fwd * nose_tail, pos, pos - fwd * nose_tail]` symmetrically around `pos`. On `cxmilkn.sbx` (`L = 11.62 m`, `center.z = -3.19 m`), the front pill sits **`3.19 m` in front of the bumper** (invisible wall hits in open space!) while the rear **`3.19 m` of the milk tank passes straight through buildings**. In addition, 3 pills of radius `half_width` leave unguarded flank gaps on `9.9–11.6 m` vehicles (`cxbusn.sbx`, `cxmilkn.sbx`, `cmcargon.sbx`) where `half_length > 2.5 * half_width`.
  - `vehicle.rs:1409-1495` (`resolve_vehicle_pair`): computes `delta = b.position - a.position`, support points `sup_a`/`sup_b`, and lever arms `r_vec_a`/`r_vec_b` around `a.position`/`b.position` instead of `pos + rotation * spec.bbox_center`!
  - **Residual Wave 14 Clamps still live**: `vehicle.rs:202` still clamps `he = ((bbox_max - bbox_min) * 0.5).max(Vec3::new(0.85, 0.55, 1.6))` (inflating `cxgolfct.sbx` from `0.97x1.78 m` to `1.70x3.20 m`), `vehicle.rs:257` clamps `engine_power.max(80.0)` instead of `0x1005e58d` (`< 100.0 -> 260.0`), and `vehicle.rs:846` still gates `burnout_active = v.is_player && v.spec.burnout` (giving AI bots 2x drive force in gears 2-4).
- **Wave 16B Implementation Spec**:
  1. Add `pub bbox_center: Vec3` (`(bbox_min + bbox_max) * 0.5`, `Vec3::ZERO` in `fallback_muscle`) to `VehiclePhysicsSpec` (`vehicle.rs:54`).
  2. In `resolve_pill_world_collision` (`vehicle.rs:687`), compute `center_world = pos + Quat::from_rotation_y(yaw) * Vec3::new(spec.bbox_center.x, 0.0, spec.bbox_center.z)` and dynamically choose `n_pills = ((spec.half_length * 2.0) / (radius * 1.4)).ceil().clamp(3.0, 6.0) as usize` evenly spaced along `[-nose_tail, +nose_tail]` around `center_world` (eliminating flank gaps on `cxbusn.sbx` / `cxmilkn.sbx` / `cmcargon.sbx`).
  3. In `resolve_vehicle_pair` (`vehicle.rs:1409`), transform both centers `center_a = a.position + a.rotation * a.spec.bbox_center` and `center_b = b.position + b.rotation * b.spec.bbox_center` for broadphase, SAT `horiz`, `sup_a`/`sup_b`, and `r_vec_a`/`r_vec_b` (keeping `r_vec` relative to `cg_world` for torque!).
  4. Lower `he` floor (`vehicle.rs:202`) to `Vec3::new(0.45, 0.40, 0.85)`, apply `if ep < 100.0 { 260.0 } else { ep }` (`vehicle.rs:257`), and set `let burnout_active = v.spec.burnout;` (`vehicle.rs:846`). Add unit tests covering `cxmilkn.sbx`, `cmcargon.sbx`, `cxbusn.sbx`, and `cxgolfct.sbx` wall & vehicle-to-vehicle OBB alignment.

### [P1-A2-2] Water Wake, Splash Physics & Submerged Audio Override (`m02`, `m04`, `m09`)
- **Retail Evidence**:
  - `m02.msa` (Country Club), `m04.msa` (Urban Riverbed Brawl), and `m09.msa` (Action Sewers) all declare `Water_Level: 0.50` (`Water_Alpha: 128`, `Water_Anim_Rate: 0.20..2.00`).
  - Retail uses `tga.zfs:pfx_wtrail.tga` (`0x1027973c`), `wav.zfs:twatimpa.wav` (water splash entry), `twatroll.wav` (driving through water), and `twatslid.wav` (skidding in water).
- **Current Implementation Gaps**:
  - `crates/i82-sim/src/vehicle.rs:1037-1040, 1287-1294` checks `let submerged = world.water_level > 0.01 && contact.height < world.water_level;`, extinguishes fire, and applies `400x` rolling drag (`20.0 * 20.0 * rolling_resistance`), **but discards `submerged` at the end of the tick!**
  - `VehicleState` has no `pub in_water: bool` / `pub submerged_wheels: u8` / `pub water_depth: f32`, and `VehicleStepEvents` has no `pub water_splash_speed: f32`.
  - Consequently: (a) driving into water in `m04`/`m09`/`m02` triggers **zero `pfx_wtrail.tga` wake/spray particles** (`i82-client/src/lib.rs:3746` still emits dry dust `pfx_dust.tga`!), (b) **zero `twatimpa.wav` splash audio** on water entry, and (c) `i82-client/src/lib.rs:1980-1993` only selects `twatroll.wav`/`twatslid.wav` if the terrain surface name contains `"water"` — so concrete/dirt riverbeds submerged below `water_level = 0.50` in `m04`/`m09` play dry concrete rolling audio!
- **Wave 16B Implementation Spec**:
  1. Add `pub in_water: bool` and `pub water_depth: f32` to `VehicleState` and `pub water_splash_speed: f32` to `VehicleStepEvents` (`vehicle.rs`). Set `water_splash_speed = v.speed_mps` when transitioning `!was_in_water && now_in_water` (or landing from airborne into water when `v.velocity.y < -3.0`).
  2. Emit a `SimEvent::WaterSplash { position, speed }` mapped in `crates/i82-audio/src/lib.rs` to `"twatimpa.wav"` (preload in `i82-client/src/lib.rs:4585`).
  3. In `crates/i82-client/src/lib.rs:1980-1993`, override `sfc_name` to `Some("Water")` whenever `v.in_water` is true so `twatroll.wav` / `twatslid.wav` always play in `m04`/`m09`/`m02` water basins.
  4. In `crates/i82-client/src/lib.rs:3746`, when `v.in_water && v.speed_mps > 2.5`, emit twin V-wake `pfx_wtrail.tga` spray plumes from the submerged wheels (plus a splash burst on `SimEvent::WaterSplash`) instead of dry dust.

### [P1-A2-3] Jump / Airborne Pitch Nose-Dive & Ramp-Entry Suspension Spike (`vehicle.rs`, `world.rs`)
- **Current Implementation Gaps**:
  - **Unchecked airborne pitch spin (`vehicle.rs:1096-1113, 1306-1350`)**: When a car crests a ramp lip, the front wheels leave contact ~1–3 physics ticks before the rear wheels. The rear spring impulse pitches the nose downward (`omega_body.x > 0`), and once `wheels_on_ground == 0`, `step_vehicle` applies **zero aerodynamic pitch/roll angular damping** (`f_drag` at `L1307` only damps linear velocity!). The nose continues rotating downward throughout flight, causing unrealistic nose-dives and tumbles off small jumps (`m01`/`m02`/`m03` ramps).
  - **Discontinuous ramp-entry kick (`world.rs:721-765`, `vehicle.rs:995-1012`)**: When front wheels transition from flat terrain onto a steep driveable ramp mesh (`best_prop_y > contact.height - 0.15`), `raw_comp` can jump abruptly in a single tick. `v_comp` hits `+12.0 m/s` and `comp - rest_droop >= max_up_travel` doubles `f_spring *= 2.0` (`L1009`) before clamping at `4.5 * m * g` (`L1012`), producing a harsh front-end bounce or catching the chassis nose on steep ramp lips.
- **Wave 16B Implementation Spec**:
  1. When `wheels_on_ground == 0` (`vehicle.rs:1306`), apply mild retail-feel airborne angular damping (`v.angular_velocity *= (1.0 - 1.35 * dt).max(0.0)`) plus a gentle aerodynamic nose-leveling torque proportional to forward airspeed (`-0.65 * pitch_error` clamped softly so big stunts still tumble naturally when struck, without involuntary ramp-lip nose-dives).
  2. When a wheel transitions from `!was_grounded` or `contact.on_driveable_prop` changes onto a ramp (`vehicle.rs:1002`), initialize `v.prev_wheel_comp[i] = comp.min(rest_droop)` on the first contact tick of a new slope discontinuity so `v_comp` does not spike from `0 -> +12 m/s` on ramp entry; also align suspension force direction with `(up_world + contact.normal).normalize_or(up_world)` on slopes >12° (`contact.normal.y < 0.978`) for smooth ramp pitch-up transition.

### [P1-A2-4] Vehicle-vs-Wall Glancing Friction vs Sticking & Corner Oscillation (`vehicle.rs:1371-1396`, `world.rs:769-890`)
- **Current Implementation Gaps**:
  - **Single-plane pushout + averaged normal mismatch (`vehicle.rs:698-722`, `world.rs:775-888`)**: `resolve_horizontal_collision` returns only the single deepest penetration across all wall triangles and boxes; `resolve_pill_world_collision` then sums normals across pills (`normal_sum += h.normal`) while keeping only one pill's `total_push`. At 90° wall corners or multi-box seams (hangars in `m01`, Vegas blocks in `m05`, sewer walls in `m09`), pushing out of Plane A moves the car into Plane B, causing oscillation and wall-sticking.
  - **Wall-pinning yaw torque on glancing contact (`vehicle.rs:1377-1386`)**: `r_horiz` is normalized and forced to `* 1.48` even for tiny side grazes, and the resulting impulse yaw torque often rotates the opposite end of the car *into* the wall on shallow angles (`< 20°`), pinning the vehicle along guardrails.
  - **Missing tangential wall scrape friction vs clean slide**: `v.velocity` has zero tangential scrape damping (`v_tan` untouched), while `1.20` restitution (`e = 0.20`) bounces vehicles off walls even at near-zero normal impact (`impact < 1.5 m/s`), preventing clean arcade wall-rubbing.
- **Wave 16B Implementation Spec**:
  1. Run up to **2 sequential depenetration iterations** in `resolve_pill_world_collision` (accumulating pushout per pill rather than taking only the max single push) so 90° wall corners resolve cleanly without oscillation.
  2. In `vehicle.rs:1375-1387`:
     - Use velocity-dependent restitution (`e = if impact < 2.5 { 0.02 } else { 0.20 }`) so shallow grazes slide smoothly instead of chattering off walls.
     - Compute `r_horiz` from the actual contact point clamped to `min(len, 1.48)` (NEVER stretching a `0.2 m` side graze out to `1.48 m`!) and scale wall-yaw spin down smoothly when the impact angle is shallow (`|fwd.dot(hit.normal)| < 0.35`) so glancing scrapes deflect the nose *parallel* to the wall rather than pinning it.
     - Apply modest Coulomb tangential scrape friction (`mu_wall = 0.18 * j_mag`, clamped to `v_tan.length()`) when scraping a wall, and emit spark/scrape SFX when `v_tan.length() > 5.0`.

---

## Area 3: Garage & Menu Original Audio + Emergency Vehicle Behavior (`wav.zfs`, `template.ldl`, `cpolice.cdf`)

### Exact `wav.zfs` & Retail `.ldl` Verification Table

| Retail File | Archive & Size | Retail Source / Role | Current Status in Workspace |
|---|---|---|---|
| `fit0.wav` | `wav.zfs` (`13,693 B`) | `template.ldl:460` `CARSPACESOUND.fitsound1` (garage snap 1) | **Wired** in `web/garage.js:494` & preloaded `lib.rs:4603` |
| `fit1.wav` | `wav.zfs` (`26,472 B`) | `template.ldl:461` `CARSPACESOUND.fitsound2` (garage snap 2) | **Wired** in `web/garage.js:494` & preloaded `lib.rs:4604` |
| `fit2.wav` | `wav.zfs` (`14,928 B`) | `template.ldl:462` `CARSPACESOUND.fitsound3` (garage snap 3) | **Wired** in `web/garage.js:494` & preloaded `lib.rs:4605` |
| `notfit.wav` | `wav.zfs` (`3,499 B`) | `template.ldl:463` `CARSPACESOUND.notfitsound` (`0x1027a798`) | **Wired** in `web/garage.js:474, 486` & preloaded `lib.rs:4606` |
| `listclick.wav` | `wav.zfs` (`3,995 B`) | `template.ldl:456, 464` `LISTBOXSOUND` & `CARSPACESOUND.grabsound` | **Partial**: played on part removal (`garage.js:505`), **NOT** on part grab/dragstart or MP/arena/chassis list row selection! |
| `btclick.wav` | `wav.zfs` (`3,383 B`) | `template.ldl:133, 259, 451` `BUTTONSOUND.executesound` | **Partial**: played in `garage.js:320, 811` only — **0 calls in `web/app.js`** for DynaDyne main/MP/host/options buttons! |
| `btover.wav` | `wav.zfs` (`553 B`) | `template.ldl:134, 144, 260, 452` `BUTTONSOUND.activatesound` (hover) | **MISSING (0 references)** across entire workspace! |
| `sirenon.wav` | `wav.zfs` (`35,220 B`) | Police siren engage transition + CTT trout alert | **Wired** on WASM (`lib.rs:2162`) & native (`lib.rs:2326`) |
| `siren.wav` | `wav.zfs` (`263,228 B`) | `i82sim.unpacked.dll` `0x1007c594` (`0x1026d744`): looping cop siren | **MISSING LOOP**: preloaded at `lib.rs:4602` only — **never played** on WASM (`app.js:205-223`, `lib.rs:2100`) or native (`i82-audio/src/lib.rs:507`)! |
| `sirenoff.wav` | `wav.zfs` (`80,682 B`) | Police siren disengage transition | **WASM-only** (`lib.rs:2164`): native branch (`lib.rs:2325-2329`) plays `sirenon.wav` on BOTH on and off! |

### [P0-A3-1] Police Siren Loop (`siren.wav`), `cpolice.cdf` `siren` Flag, & Per-Vehicle `CCR1_CLGTB`/`CCR1_CLGTR` Lightbar
- **Retail Evidence**:
  - `i82.zfs:cpolice.cdf` declares standalone keyword **`siren`** inside `Chassis_Data` (already parsed by `crates/i82-formats/src/ascii/cdf.rs:42, 160` as `cdf.chassis.siren: bool`).
  - `i82.zfs:cpolice.sbx` defines roof lightbar nodes `[47] CCR1_CLGTB` `world=(-0.40, 1.71, 0.34)` (Blue) and `[48] CCR1_CLGTR` `world=(0.41, 1.71, 0.34)` (Red) under `H_LOD1` (and `[41..42] CCR4_CLGTB/R` under `H_HULK`).
  - `i82sim.unpacked.dll` (`0x1007c580..0x1007c670`) runs a continuous looping `siren.wav` voice whenever a siren-equipped vehicle has its siren active, paired with alternating `CLGTB`/`CLGTR` flares (`0x10057a09`/`0x10057d9d`).
- **Current Implementation Gaps**:
  - `VehiclePhysicsSpec` (`crates/i82-sim/src/vehicle.rs`) still drops `cdf.chassis.siren` (`has_siren` has 0 references), forcing 3 duplicated string checks (`vdf_file.contains("pol") || name.contains("cruiser") || name.contains("police")`) in `crates/i82-client/src/lib.rs:1581, 2155, 2320`.
  - `siren.wav` is preloaded (`lib.rs:4602`) but **never streamed**: `lib.rs:2100` (`set_audio_state_json`) omits `sirenVol`/`sirenWav`, `web/app.js:205-223` has no `syncLoopVoice("siren", ...)`, and `crates/i82-audio/src/lib.rs:507` has no `SirenAudioMarker` sink!
  - Native horn handler (`lib.rs:2325-2329`) plays `"sirenon.wav"` even when toggling the siren OFF (ignoring `sim_res.siren_active` and never playing `"sirenoff.wav"`).
  - `crates/i82-client/src/lib.rs:3540-3547`: `police_light_q` queries `(&VehiclePoliceLight, &mut Visibility)` without `&ChildOf` or vehicle ID, toggling **every** police cruiser in the arena (including AI cops and destroyed hulks!) from one global `sim_res.siren_active` boolean!
- **Wave 16B Implementation Spec**:
  1. Add `pub has_siren: bool` (`cdf.chassis.siren`) to `VehiclePhysicsSpec` and `pub siren_on: bool` to `VehicleState` (`crates/i82-sim/src/vehicle.rs`), replacing all 3 string heuristics in `i82-client` and auto-clearing `siren_on = false` when `v.destroyed`.
  2. Add `"sirenWav":"siren.wav","sirenVol":...` to `set_audio_state_json` (`lib.rs:2100`), add `syncLoopVoice("siren", st.sirenWav || "", muted ? 0 : (st.sirenVol || 0), 1.0)` in `web/app.js:224`, and add a native `SirenAudioMarker` looping sink in `crates/i82-audio/src/lib.rs`.
  3. Fix native `[H]` (`lib.rs:2325`) to play `"sirenon.wav"` when turning on and `"sirenoff.wav"` when turning off.
  4. In `lib.rs:3540-3547`, query `(&ChildOf, &VehiclePoliceLight, &mut Visibility)` and resolve the owning vehicle via `veh_vis_q` so only active, non-destroyed siren vehicles flash their `CCR1_CLGTB`/`CCR1_CLGTR` flares (using `lffred.tga` / `lffwhite.tga`).

### [P1-A3-2] DynaDyne Menu Hover (`btover.wav`), Menu Click (`btclick.wav`), & Garage Grab/List (`listclick.wav`) Wiring
- **Retail Evidence**:
  - `i82.zfs:template.ldl:450-465`:
    - `BUTTONSOUND`: `executesound "btclick.wav"`, `activatesound "btover.wav"`
    - `LISTBOXSOUND`: `executesound "listclick.wav"`
    - `CARSPACESOUND`: `fitsound1..3 "fit0..2.wav"`, `notfitsound "notfit.wav"`, `grabsound "listclick.wav"`
- **Current Implementation Gaps**:
  - `btover.wav` has **0 references** anywhere in `crates/` or `web/` and is missing from the WASM preload list (`lib.rs:4585-4620`).
  - `web/app.js` has **0 calls** to `__i82PlaySfx` for DynaDyne main menu, instant action, multiplayer lobby, host setup, repaint, or options buttons/lists — all DynaDyne shell navigation outside `garage.js` is completely silent!
  - `web/garage.js` plays `listclick.wav` on remove (`L505`) and `btclick.wav` on click (`L811`), but omits `listclick.wav` on `dragstart` (grab) and on chassis/paint list selection, and omits `btover.wav` on button hover.
- **Wave 16B Implementation Spec**:
  1. Add `"btover.wav"` (and `"esmarx.wav"`, `"eexonost.wav"`, `"vfirblaz.wav"`, `"cough.wav"`, `"structo.wav"`, `"whacfire.wav"`, `"twatimpa.wav"`) to the WASM audio preload list (`crates/i82-client/src/lib.rs:4585-4620`).
  2. In `web/app.js`, attach delegated event listeners on `#dd-console`: `click` on `.dd-pushbtn, .dd-key, button` -> `__i82PlaySfx("btclick.wav", 0.48)`, `pointerenter` (throttled `>= 80 ms`) on `.dd-pushbtn, .dd-key` -> `__i82PlaySfx("btover.wav", 0.32)`, and `click` on `.dd-table tbody tr, .tg-chassis-card, .tg-part-item` -> `__i82PlaySfx("listclick.wav", 0.42)`.
  3. In `web/garage.js`, play `__i82PlaySfx("listclick.wav", 0.45)` on part `dragstart` (`CARSPACESOUND.grabsound`), matching `template.ldl:464`.

---

## Area 4: Input & Multiplayer Usability (`bindings.def`, `steer_is_analog`, `launch.ldl`, `mp.rs`, `web/app.js`)

### [P0-A4-1] `bindings.def` Camera / Cockpit-Look / E-Brake Mismatches & Write-Only `look_back` Dead State
- **Retail Evidence** (`i82.zfs:bindings.def` verbatim):
  - `"Accelerate"` = `Numpad 8`, `"Brake"` = `Numpad 2`, `"Steer Left"` = `Numpad 4`, `"Steer Right"` = `Numpad 6`, `"E Brake"` = **`Z`**, `"Ped Roll Left/Right"` = `Numpad 7 / Numpad 9`.
  - `"Interior View"` = **`F1`**, `"Chase View"` = **`F2`**, `"Target View"` = **`F3`**, `"Cinematic View"` = **`F4`**.
  - `"Look Left"` = **`Left Arrow`**, `"Look Right"` = **`Right Arrow`**, `"Look Back"` = **`Down Arrow`**.
  - `"Weapon Cycle"` = **`Enter`**, `"Special 5"` = **`-`**, `"Friendly Target"` = **`F`**, `"Show Scores"` = **`Delete`**, `"Team Chat Input"` = `End`, `"Chat Input"` = `PgDn`.
- **Current Implementation Gaps (`crates/i82-client/src/lib.rs`)**:
  1. **`sim_res.look_back` is dead write-only state**: Written at `lib.rs:1459` (`sim_res.look_back = keys.pressed(KeyCode::KeyZ);`), and **never read anywhere** in `chase_camera_pose_from_sim` (`lib.rs:1275-1338`) or the camera update system (`lib.rs:3868-3904`). Holding `Z` does nothing at all!
  2. **Camera keys swapped/missing (`lib.rs:1450-1458`)**: `F1` selects `Chase` and `F2` selects `Interior` (**backwards from retail `F1`=Interior, `F2`=Chase**); `F3` selects `Hood` (no Target View tracking locked enemy); `F4` selects `FreeCam` instead of `CameraMode::Cinematic` (which already exists at `lib.rs:1302` but has no F-key!).
  3. **Missing cockpit Look Left / Look Right / Look Back**: Zero `look_yaw_offset` support in `CameraMode::Interior` or `CameraMode::Chase`.
  4. **Missing retail vehicle keys (`lib.rs:1524-1577`)**: `Z` does not engage `cmd.vehicle.handbrake` (only `Shift` does); `Numpad 8/2/4/6` (drive) and `Numpad 7/9` (ped roll) are unbound; `Enter` does not cycle weapons (only `Tab` does); `Minus` (`-`) Special 5 is missing (`Digit7..0` only binds slots `0..3`); `KeyF` is unbound for Friendly Target (toggles fog instead).
- **Wave 16B Implementation Spec**:
  1. Restore retail `F1..F4` (`F1` = `Interior`, `F2` = `Chase`, `F3` = `Target` / fallback `Hood`, `F4` = `Cinematic`; move `FreeCam` to `F8` and keep `C` cycling all modes).
  2. Bind `KeyZ` (alongside `ShiftLeft`/`ShiftRight`) to `cmd.vehicle.handbrake` (retail E-Brake), add `Numpad8`/`Numpad2`/`Numpad4`/`Numpad6` alongside WASD, `Numpad7`/`Numpad9` for ped roll, `Enter` (alongside `Tab`) for `cmd.cycle_weapon`, and `Minus` for `cmd.use_special_slot = Some(4)`.
  3. Replace dead `look_back: bool` with `pub look_yaw_offset: f32` (0, `+FRAC_PI_2` Look Left, `-FRAC_PI_2` Look Right, `PI` Look Back), triggered by `ArrowLeft`/`ArrowRight`/`ArrowDown` when in `CameraMode::Interior` (or `Q`/`E`/`V` when WASD-driving, keeping `ArrowUp`/`Down`/`Left`/`Right` optional or configurable in Options), and apply `Quat::from_rotation_y(sim_res.look_yaw_offset)` inside `chase_camera_pose_from_sim` (`lib.rs:1287-1315`) so Look Left / Look Right / Look Back actually turn the camera!

### [P1-A4-2] Browser Gamepad API & Native Bevy Gamepad Input (`steer_is_analog` Unwired)
- **Retail Evidence & Existing Sim Support**:
  - `crates/i82-sim/src/vehicle.rs:374, 776-778` ALREADY implements the exact `0x100fd44c` retail analog steering branch: `if input.steer_is_analog { v.steer_axis = raw_steer; }` (bypassing the keyboard `0.3` jump and `2.0/s` ramp).
- **Current Implementation Gaps**:
  - **0 references** to `navigator.getGamepads`, `Gamepad`, or `steer_is_analog` anywhere in `crates/i82-client/src/lib.rs` or `web/app.js`!
  - `crates/i82-client/src/lib.rs` has no WASM export (e.g. `set_gamepad_input(...)`) to feed browser HTML5 Gamepad axes/buttons into `PlayerCommand`, and no native Bevy `Query<&Gamepad>` reader.
- **Wave 16B Implementation Spec**:
  1. Add `pub struct GamepadInputState { pub active: bool, pub steer: f32, pub throttle: f32, pub brake: f32, pub handbrake: bool, pub fire: bool, pub use_special: bool, pub cycle_weapon: bool, pub cycle_target: bool, pub toggle_exit: bool, pub look_yaw: f32 }` in `crates/i82-client/src/lib.rs`.
  2. Export `#[wasm_bindgen] pub fn set_gamepad_state_json(json: &str)` in `crates/i82-client/src/lib.rs` and poll `navigator.getGamepads?.()` each `requestAnimationFrame` in `web/app.js` (standard mapping: Left Stick X with `0.12` radial deadzone -> `steer` with **`steer_is_analog = true`**, RT `buttons[7].value` -> `throttle`, LT `buttons[6].value` -> `brake`, A/RB -> `fire`, B -> `handbrake`, X -> `use_special`, Y -> `toggle_exit`, LB -> `cycle_weapon`, D-pad Left/Right/Down -> cockpit glance).
  3. On native (`#[cfg(not(target_arch = "wasm32"))]`), read `Query<&Gamepad>` in `drive_sim_system` (`lib.rs:1430`) and merge analog axes into `cmd.vehicle` with `cmd.vehicle.steer_is_analog = true` whenever stick deflection exceeds `0.12`.

### [P2-A4-3] `launch.ldl` Pre-Match Ready / Host-Launch Staging (`web/app.js` + `crates/i82-server/src/mp.rs`)
- **Retail Evidence**:
  - `i82.zfs:launch.ldl` defines two staging screens before dropping players into the 3D arena: `launchcreatewindow` (background `smphngbg.rim` — Host view with `playerslistbox` `smpjnply.rim`, `gameinfobox` `smplbyin.rim`, `chatbox` `smplnyct.rim`, Kick/Edit Setup/Launch buttons, and `launched.rim` per-player ready/launched status icons) and `launchjoinwindow` (background `smpjngbg.rim` — Client view with Ready toggle, Game Info, Team select, and pre-match chat).
- **Current Implementation Gaps**:
  - `crates/i82-server/src/mp.rs:12-35, 125-320`: `PeerPose` has no `ready: bool`, `RoomState` has no `launched: bool` (or `staging: bool`), and `ClientPacket` / `ServerPacket` lack `SetReady { ready: bool }`, `PeerReadyChanged { peer_id, ready }`, `LaunchMatch`, and `MatchLaunched`.
  - `web/app.js`: `connectMpRoom()` immediately hides the lobby or spawns into the live arena without waiting for players to ready up or the host to press Launch; room restrictions (`max_value`, `max_weight_class`, `restrict_flags`) are shown only as a short header string rather than `launch.ldl`'s `gameinfobox` summary.
- **Wave 16B Implementation Spec**:
  1. Add optional `#[serde(default)] pub ready: bool` to `PeerPose`, `pub staging: bool` (default `false` for instant drop-in compatibility, enabled when room created with `staging: true`) to `RoomState` / `CreateRoomRequest` / `Welcome`, and `ClientPacket::SetReady { ready: bool }` / `ClientPacket::LaunchMatch` -> `ServerPacket::PeerReadyChanged` / `ServerPacket::MatchLaunched` in `crates/i82-server/src/mp.rs`.
  2. In `web/index.html` + `web/app.js`, add a Staging sub-view inside the MP lobby using `smphngbg.rim`/`smpjngbg.rim` + `smplbyin.rim`/`smpjnply.rim`/`smplnyct.rim`/`launched.rim`, displaying live room rules, per-peer Ready checkmark + ping + chassis + team selector, a **Ready** toggle for clients, and a **Launch Match** button for the host (allowing late-joiners to drop straight into an already-launched match).

---

## Suggested Wave 16B Parallel Execution Tracks

| Track | Primary Files | Deliverables |
|---|---|---|
| **Track A (Original 3D/2D VFX, Cockpit Glass & Police Lightbars)** | `crates/i82-render/src/model.rs`, `crates/i82-render/src/scene.rs`, `crates/i82-client/src/lib.rs`, `crates/i82-ui/src/lib.rs` | `P0-A1-1` (`vp_wndsh.tga` `AlphaMode::Blend`, `mfcannon.sbx`, `mflare1.sbx`, `a_magma.sbx`, `pfx_wtrail.tga`, `pfxpaint.tga`, `lffred.tga`/`lffwhite.tga`), `P1-A1-3` (`target_t.tga` / 4-corner `t_rect3.tga`, animated `cvpitdef` `H_GAUGES` `pvpgdamb.bmp`/`pvpgarrw.bmp`, `userblip.tga` blips), `P0-A3-1` (per-vehicle `VehiclePoliceLight` gating) |
| **Track B (Heavy-Truck OBB, Water/Ramp/Wall Physics)** | `crates/i82-sim/src/vehicle.rs`, `crates/i82-sim/src/world.rs`, `crates/i82-sim/src/weapons.rs` | `P0-A2-1` (`bbox_center` in `resolve_pill_world_collision` & `resolve_vehicle_pair`, multi-pill flank coverage for `cxmilkn`/`cmcargon`/`cmxmarxn`/`cxbusn`, unclamp `cxgolfct` `he`, `0x1005e58d` EP fallback, AI/player `burnout`), `P1-A2-2` (`in_water`/`water_splash_speed` + `WaterSplash`), `P1-A2-3` (airborne pitch damping + ramp-entry spring smoothing), `P1-A2-4` (2-pass corner wall depenetration + glancing scrape friction) |
| **Track C (Original `.rim` UI, Cursor & Menu/Siren Audio)** | `crates/i82-server/src/lib.rs`, `crates/i82-audio/src/lib.rs`, `crates/i82-client/src/lib.rs`, `web/index.html`, `web/app.js`, `web/garage.js` | `P0-A1-2` (`spointr0.tga` cursor, `sgbn*.rim`/`smannn*.rim`/`svc_bn*.rim` buttons, `sschekc/u*.rim` checkboxes, `sgr*.rim` garage grid plates), `P0-A3-1` (`has_siren`/`siren_on`, looping `siren.wav` on WASM + native, native `sirenoff.wav`), `P1-A3-2` (`btover.wav` hover + DynaDyne `btclick.wav`/`listclick.wav` wiring + missing WASM audio preloads) |
| **Track D (Input Bindings, Gamepad API & `launch.ldl` Staging)** | `crates/i82-client/src/lib.rs`, `crates/i82-server/src/mp.rs`, `web/app.js`, `web/index.html` | `P0-A4-1` (`F1..F4` retail cameras, `Z` E-Brake, `Numpad 8/2/4/6`, `Enter` weapon cycle, `-` Special 5, working `look_yaw_offset` Left/Right/Back), `P1-A4-2` (HTML5 `navigator.getGamepads()` + native Bevy `Gamepad` feeding `steer_is_analog`), `P2-A4-3` (`SetReady`/`LaunchMatch` + `launch.ldl` staging lobby UI) |
