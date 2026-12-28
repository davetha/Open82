# Parity Audit, Wave 20 (scope for Wave 21)

Static audit only: nothing was built or run. "Confirmed" means read in both our code and the retail data. "Unverified" means retail behaviour was not established. Wave 20A was editing the tree in parallel, so line numbers may have drifted; match on symbols.

## Executive priority table

| P | ID | Finding | Status | Lane |
|---|----|---------|--------|------|
| P0 | MP-1 | Mode sync sends the host's local car id (`1`); clients also call their own car `1` | Confirmed by code read | A |
| P0 | MP-2 | Remote hits damage the victim twice (replayed projectile + `damage` packet) | Confirmed by code read | A |
| P0 | MP-3 | `fire` replication resends a stale or wrong projectile (specials, droppers, grouped fire) | Confirmed by code read | A |
| P0 | MP-4 | Status effects (paint, Karpoons, flame) never reach a remote victim | Confirmed by code read | A |
| P0 | W-1 | Any roof-mounted (`Top`) fixed weapon auto-aims like a turret | Confirmed | B |
| P0 | W-2 | NO2 and SuCCLeR cooldowns clamped to 4 s (`.wdf` gives 6.7 s and 5 s) | Confirmed | B |
| P1 | W-3 | Turrets snap instantly; `Yaw_Rate`/`Pitch_Rate: 2.0` ignored in sim | Confirmed | B |
| P1 | W-4 | Proximity mines expire silently; manual says they detonate on a timer | Confirmed (duration unverified) | B |
| P1 | W-5 | No .45 from inside the car | Confirmed (manual) | B |
| P1 | H-1 | Cockpit needles, radar and damage/alert lamps (`G_*`) not animated | Confirmed no code references | C |
| P1 | H-2 | Rear-view mirror, binoculars, Look Left/Right, Target View, Friendly Target missing | Confirmed missing | C |
| P1 | S-1 | 7 of the retail game-setup restrictions missing; Auto-Respawn toggle not found | Confirmed | D |
| P1 | A-1 | `.msa Global_Env_Sound` parsed but never played | Confirmed | E |
| P1 | A-2 | `rockhit.wav` collision cue and 3 landing-impact cues unused | Confirmed | E |
| P2 | H-3 | Retail `font.tga`/`font.met` unused | Confirmed | C |
| P2 | A-3 | Weather, grenade-bounce and unmapped VO cues | Partly unverified | E |
| P2 | P-1 | Weapon recoil impulse, NO2 thrust factor | Unverified | none |

## A. Multiplayer sync (P0)

**MP-1. Id namespaces collide.**
- The local car is always spawned as id `1` (`crates/i82-sim/src/lib.rs:209-224`). Server peer ids start at 100 (`crates/i82-server/src/mp.rs:581,791`).
- The `mode_sync` packet writes raw `carrier_vehicle_id` and `scores[].vid` (`crates/i82-client/src/lib.rs` ~5125-5180).
- The server relays it unchanged (`mp.rs` ~1096-1120), and `apply_authoritative_mode_sync` (`sim/lib.rs:569`) applies ids verbatim.
- Result: when the host holds the potato or trout, every client thinks it does; when a client holds it, that client looks for id 10x, which it does not have locally.
- Spec: translate at the wire boundary only. Outbound, local `1` becomes `my_peer_id`; inbound, `my_peer_id` becomes `1` and `1` cannot appear. Pass `my_peer_id` into the wasm bridge from `web/app.js` (`shell.mpPeerId`, ~1351). Apply to trout carriers, potato carrier, score rows and `last_giver_id`.
- Check: two-session unit test, host carrier and client carrier, both directions.

**MP-2. Double damage.**
- The shooter simulates a hit on the remote car and sends `damage` (`client/lib.rs` ~1762-1775).
- The victim also spawns the replayed projectile with full damage (`sim/lib.rs:776`, `spawn_remote_projectile`), which hits it in `step_projectiles_and_hazards`; then `apply_remote_damage` (`:814`) applies it again.
- Replicated mines follow the same two paths (`spawn_remote_hazard`, `:487`).
- Spec: make shooter authority. Mark replayed projectiles and hazards `cosmetic`, so they collide and explode but skip `apply_damage` and status effects. Fire patches call `apply_damage` directly (`weapons.rs`, hazard loop) and need the same guard.

**MP-3. Wrong projectile replicated.**
- On each `WeaponFired`, the client sends the *last* projectile owned by the player (`.iter().rev().find(owner)`, `client/lib.rs` ~1712-1735).
- Specials also emit `WeaponFired` (`sim/lib.rs` ~1190), so pressing NO2 while a rocket is in flight re-sends the rocket. Grouped fire sends one weapon N times. Droppers send `drop_hazard` and may also resend a projectile.
- Spec: carry `projectile_id: Option<u64>` in `SimEvent::WeaponFired`, and send only that projectile.

**MP-4. Effects and countermeasures.**
- `apply_special_effect` mutates only the shooter's local copy of the victim; `ClientPacket::Damage` carries just `amount`.
- `ClientPacket::Fire` (`mp.rs:171`) has no target id, so replayed missiles fly straight, and the victim's flare/chaff cannot affect the shooter's homing missile.
- There is no packet for flare/chaff decoys.
- Spec: add `weapon_class` to `damage` and run the effect on the victim; add `target_peer_id` to `fire`; add a `decoy` packet. Zero-damage hits (paint, CHIP) must still send `damage`.

Late join already replays broken props and the latest mode sync (`mp.rs` ~905-950). Live hazards are not replayed (they last 28 s, so P2).

## B. Weapons and specials

All 42 `.wdf` files were listed against `weapons.rs`. None falls through to generic slug behaviour for a weapon class. The gaps are behavioural.

**W-1.** `turreted` is true when the mount name contains `top` (`weapons.rs:187-189`), but `Top` is just the roof slot (for example `16groov2.vdf` mounts a fixed `Light_Machine_Gun` there).
- Retail marks turrets as separate items with `Yaw_Rate`/`Pitch_Rate` (the 6 `*t.wdf` files).
- The renderer and server already use `yaw_rate.is_some()` (`i82-render/src/model.rs:1275`, `i82-server/src/lib.rs:491`).
- Spec: `turreted = wdf.yaw_rate.is_some()`, and keep the LARS uplink's targeting as is. Add a test with a fixed gun on `Top` firing along `forward()`.

**W-2.** `sim/lib.rs` ~1116 uses `spec_slot.fire_rate.max(0.25)`. `gspno2_*` is `0.15` and `gspsccl*` is `0.2`. Lower the floor to 0.05. The bot path hardcodes 6 s and 3 s (~1315-1335); align it.

**W-3.** `fire_weapon_slot` points turrets straight at the target. Store per-slot yaw/pitch and slew at the `.wdf` rate (units assumed rad/s, unverified); feed the same angles to `VehicleWeaponTurret`.

**W-4.** Hazards vanish at `remaining_life <= 0`. Mines should explode there instead. Pedestrians are also never checked against mines, although the manual describes a personnel "sniffer".

**W-5.** Manual: the handgun works "either from inside the car or out". The headshot path requires `owner_vehicle_id == 0` (`weapons.rs`, `apply_special_effect`), which only the pedestrian uses. Needs a key, a shooter id that keeps the headshot rule, and `h45chxxx.wav`.

Smaller items:
- LARS ignores `Max_Range: 1600` and strikes 95 m ahead with no target (retail no-target behaviour unverified).
- Missile lock range is a fixed 450 m (`sim/lib.rs` ~1726), against `Max_Range` 1000 (IR) and 1200 (radar).
- All `.wdf` `Geometry_File` entries are used for mounted models. Projectile models exist for rocket, missile, mortar, slug and Karpoon; `mfcannon.sbx`, `mflare1.sbx` and `mfmachgn.sbx` ship and are candidates for cannon, flare and MG.
- Unused effect textures: `tfx_irm/radm/havk/mgma/chip` (trails), `pfx_firx`, `pfx_drop`, `chipgas`, `litebeam`, `wfx_bul1`, `wfx_wake`, `wfx_rain`, `pfx_rain`, `pfx_snow`.

## C. Cockpit and HUD

**H-1.** `cvpitdef.sbx` has `H_GAUGES` with `G_speed`, `G_tachometer`, `G_Radar`, `G_weapons`, `G_ARROW`, `G_dammeter`, `G_al{acid,fire,heat,radar}` and `G_da{engine,trans,susp,brake}`. No `G_*` name appears in `crates/`; only the 2D HUD (`i82-ui/src/lib.rs`) shows this data.
- Spec: in `CameraMode::Interior`, look up these nodes; rotate `G_ARROW` from `condition_frac` over `zlogtmtr.tga`; toggle or blink the `G_al*` and `G_da*` nodes from `ThreatFlags` and `InternalDamage` (manual: blink rate scales with damage); draw speed, rpm and radar on their nodes. Needle sweep angles are unverified, so take them from the node geometry.

**H-2.**
- `RearViewMirror` is a persisted retail option (string `0x1026d390`, referenced at `0x10071bde`). Its on-screen layout is unverified.
- `Toggle Binoculars` (`0x10274640`, referenced at `0x100f7cd6`).
- `bindings.def`: `Look Left/Right/Back` = arrows; `F3` = **Target View**. Our F3 is Hood, and the comment at `client/lib.rs` ~1540 wrongly calls that retail.
- `Enemy Target` = E, `Friendly Target` = F; we only cycle all vehicles, on T (`cycle_target`, `sim/lib.rs:1660`).
- Spec: add team filtering to `cycle_target`, a target camera, look L/R yaw offsets, an FOV zoom, and a second small camera for the mirror (check the WebGL cost).

**H-3.** The DLL loads `font.tga` (`0x1026c464`) with `font.met`; neither is referenced in the client or UI crates.

Radar already hides engine-off cars as the manual describes. Minor: retail colours neutral cars green (ours grey) and tints a flag carrier's blip with the flag colour (not checked in ours).

## D. Shell, garage, game setup

Garage slot rules (bumper, dropper to rear, turret to `Turreted = 1` roof, internals, `.cdf` masks) already match the manual (`web/garage.js:225-240`). LARS needs a 4x4 turret roof through its mask, so no extra chassis rule is needed.

**S-1.** `strings.ldl` lists these restrictions: No Weapons, Specials, Armor Mounts, Shielding, Slug Throwers, Flamethrowers or Mortars, Energy Weapons, Rockets or Missiles, Bumpers, Droppers.
- We have `no_missiles`, `no_droppers`, `no_specials` and `no_lasers` (`mp.rs:403-495`), with only the first three in the UI (`web/index.html:1111-1113`).
- Spec: add `no_weapons`, `no_armor`, `no_shields`, `no_slug`, `no_flame_mortar`, `no_bumpers`, expose `no_lasers` (retail "Energy Weapons", includes LARS), and mirror all of them in `garage.js:79-140`.
- Retail validation messages: Max $ value 4,000 to 80,000; CTT exactly 2 teams; Hot Potato 0 teams, timer 15 to 300 s; Kill Fest 2 to 4 teams; 2 to 8 players; time limit 1 to 999 min. Our potato input is `min=10 max=120` (`index.html:1154`).
- Retail also has Auto-Respawn and Synchronize Launch; no auto-respawn option was found in the host form.

## E. Audio

**A-1.** `i82-formats` parses `env_sounds` (file, min, max interval; `msa.rs:443`), but nothing outside the parser reads it. Ambient audio is a hardcoded per-level table (`i82-audio/src/lib.rs` ~420). Spec: play each entry as a one-shot at a random interval (0/0 means loop). Example, `m01.msa`: `adeserta.wav 0 0`, `bplaneov.wav 60 180`, `bhawkcry.wav 55 300`.

**A-2 and A-3.** `wav.zfs` names not referenced in our Rust or JS (20A owns `wacidthr` and `wgrdfire`):

| File | Retail evidence | Where it goes |
|------|-----------------|---------------|
| `rockhit.wav` | `entaudio.def` `Collision` set (all surfaces; pedestrians `phitvehi`) | `i82-audio` vehicle/world collision (~465) |
| `tmudimpa`, `tsanimpa`, `tsnoimpa` | `sfcaudio.def` impact set | landing impacts, `client/lib.rs` ~2168 |
| `bhawkcry`, `bplaneov` | `a01/a02/m01/m12.msa` | covered by A-1 |
| `bcrkshut`, `littled` | `m06/t11.msa`, `t05.msa` | covered by A-1 |
| `bthunder`, `envrain2` | DLL `0x1026f744`, `0x1026f754` near `Weather_Thunderstorm` | weather |
| `wgrdbnc` | DLL `0x10279be0` | likely mortar or grenade bounce (unverified) |
| `balarmsb`, `bbarndes`, `bguardbk`, `brobsera` | `t23.slc` | campaign scripts, P2 |
| `blavapit`, `btoxicws`, `brockamb` | `t16.vol`, `t07.vol` | level sound volumes, P2 |
| `bchaincl`, `bpowline`, `bwolvesh`, `envdrop1`, `wmcan`, `credits` | no placement found (`credits`: shell) | P2 |

VO: `Data/VO/` has 589 files. Unreferenced families include `antrav00-38`, `an216v00-17`, `gncopv03-05` and `gngrov04`. I did not listen to them or find their script triggers, so map them from the `.slc` scripts before wiring.

`Data/Music/` was not audited (`MUSIC/` holds `Track02-11.ogg`; `.msa` selects with `Music_Track`).

## Physics

Speed-sensitive steering, keyboard ramp, handbrake, reverse hysteresis, gear and damage tables, tire smoke, skid marks and NO2 flames are already in (`vehicle.rs` ~793-975, `client/lib.rs` ~3870-3990). This pass did not re-derive their constants from the DLL.

- **Recoil:** none in `weapons.rs`. No `.wdf` field exists, and I located no DLL constant. The manual mentions cannon "recoil characteristics", which is not enough to implement from.
- **NO2:** `1.85x` for 3 s (`vehicle.rs` `boost_mul`, `sim/lib.rs` ~1124) has no cited retail source.
- **Self-righting:** the manual says gyros right a car "during normal combat" but a car resting on its roof must be flipped from outside. We match the second half; the first is not implemented as such (only air damping).

## Wave 21 parallel plan

| Lane | Items | Owns | Notes |
|------|-------|------|-------|
| A | MP-1 to MP-4 | `i82-server/src/mp.rs`, `client/lib.rs` wasm bridge, `web/app.js`, `sim/lib.rs` remote functions | Do MP-1 and MP-3 first |
| B | W-1 to W-5 | `sim/src/weapons.rs`, `sim/lib.rs` specials block | Shares `sim/lib.rs` and `SimEvent` with A; merge A first |
| C | H-1 to H-3 | `i82-ui`, `i82-render/src/model.rs`, client camera code | Shares `client/lib.rs` with A and E |
| D | S-1 | `web/index.html`, `web/garage.js`, `mp.rs` restrictions | Coordinate `mp.rs` with A |
| E | A-1, A-2 | `i82-audio`, client audio and preload list | New WAVs must be added to the wasm preload list (~`client/lib.rs:4710`) |

Each lane: add a unit test that fails first, then `cargo test -p <crate>` and the wasm check.
