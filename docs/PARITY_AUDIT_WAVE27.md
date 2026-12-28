# Parity audit, Wave 27: cockpit, vehicles, weapons, remote visuals, audio

Method: code reading, `i82-inspect` SBX dumps, assets fetched through a local `i82-server`, and a few decoded textures. Nothing was seen running: no browser, no two-client session. No source changed. Wave 27A/B were editing during the audit (files touched at 18:06-18:07), so line numbers are approximate and Wave 26 items may already be fixed.

Labels: **C** = Confirmed in code or data (not observed at runtime). **I** = Inferred. **NR** = Not recovered.

## 0. Priority

| # | Gap | Sev | Label |
|---|---|---|---|
| K1 | Lisbon and Camera cockpits are never positioned or scaled (16 VDFs) | P0 | C |
| K2 | Damage meter draws its placeholder texture, the words "damage bar" | P0 | C |
| K3 | Interior camera ignores the cockpit's own eye and look-at | P1 | C data, I retail use |
| K4 | Speed, tach, weapon panel and radar are static (Wave 25 G1) | P1 | C |
| V1 | `csx420xn` (2 VDFs) has no hood in Interior view | P2 | C |
| W1 | Fire-X cloud and chipper gas materials load but are never spawned | P1 | C |
| W2 | Carbide Kutters never play `wcarbcut.wav`, no contact effect | P2 | C |
| M | Remote cars: no steer, brake, lights, NO2, blown tyres (M7); one ped clip (R9); body/loadout can be lost (M8) | P1 | C |
| A | Web audio: no distance attenuation, voice cap or negative cache; R10 stacking | P1/P2 | C |

## 1. Cockpit

### K1. Handle node lookup (C)
`model.rs` ~1183 uses `find_node("H_VPITHANDLE")`, an exact match. `calisbon.sbx` has `H_VPITHANDLE_4` (scale 0.68) and `cccameon.sbx` has `H_VPITHANDLE_3` (scale 0.644). Both cockpits fall back to identity: about 1.5x too big and about 0.6 m high.

Fix: match the first node whose name starts with `H_VPITHANDLE`, ignoring case.

### K3. Eye, look-at, near plane, FOV
- **C** `cvpitdef.sbx` `H_camera` has `Position` (0.5932, 1.8239, 0.4061) and `Interest` (0.6075, 2.2305, 2.2361).
- **C** `handle_matrix * Position` equals `H_POV` on 10 of 13 bodies sampled, including scaled ones (lightning 0.70, coupe 0.562, custom 0.504). `cfdclydn` and `cfpalmnn` differ by under 0.09 m in y; the non-playable `crobot` differs by over 1 m.
- **C** We use `pov_local + (0, 0.34, -0.14)` in unscaled metres and look almost level (`client/lib.rs` ~1463 and ~1547). On a 0.5 scale cockpit this offset is twice as large in cockpit terms.
- **C** The Interior eye also passes through the `ground + 0.9` clamp meant for chase views.
- **I** Retail eye = `Position`, look-at = `Interest`, both through the handle. That pitches up about 12.5 degrees, framing the dash below and the overhead radar and weapon panel above.

Spec:
1. Compute `cockpit_eye` and `cockpit_look` from the handle matrix (full scale) next to `pov_local`; use them in both pose functions, with no ground clamp.
2. In Interior only: near 0.05 (now 0.2, which would clip the overhead panel on small cars: it sits about 0.12 m ahead at scale 0.56) and vertical FOV about 75 degrees (now 65, which puts the lower dash half off screen). Restore both on leaving.
3. Retail FOV is **NR**; 75 is chosen from the quad positions. Tune by eye.

### K2 and K4. Gauges
**C** `spawn_sbx_model_opts` gives special handling only to the `G_al*`/`G_da*` lamps. `H_GAUGES` local transforms equal cockpit space. Screen right is model -x, and the gauge quads have u=0 on their +x (screen-left) edge.

| Node | Texture (decoded) | Spec |
|---|---|---|
| `G_dammeter` (half 0.372 x 0.016) | `pvpgdamb.bmp`: placeholder text | Never draw the file. Plain colour bar, width = `condition_fraction()`. Retail colours **NR** |
| `G_speed` (0.089 x 0.064), `G_tachometer` (0.084 x 0.063) | `zlogtmtr.tga`: 8 segments, yellow to red | Reveal `u` in `[0, f]`. Tach `f = rpm/6500`; speed `f = mph/160` (our scale, retail **NR**). Quantise `f` to eighths |
| `G_weapons` | `zsoctwea.bmp`: 6 empty rows | Ammo digit quads from `zlogtfn0..9` over the rows. Row to slot mapping **I** |
| `G_Radar` | `zr8dt001.tga` face; `zr8dt002.tga` sweep wedge (DLL `0x1014dc2a`, `0x1014dd29`) | Rotating sweep child and small blip quads, heading-up. Range and blip art **NR** |
| `G_ARROW` | `pvpgarrw.bmp`: chevrons | Leave static. It sits at the screen-right end of the damage bar; its use is **NR**. No data supports rotating it |

Implementation, low risk:
- Add a `CockpitGauge { kind, half_w }` component in the same `match` that assigns lamp kinds.
- Each animated gauge needs its own `Mesh` handle (already true per spawn). Keep the +x edge fixed, set the other to `hw - 2*hw*f`, set its `u = f`.
- Mutate only when the quantised value changes, and only for the player's car.
- Test: `f=0.5` gives half width and `u=0.5`; a model without these nodes spawns unchanged.

No steering wheel or hand mesh is in `cvpitdef.sbx` (`steeringwheel`, `lefthand`, `righthand` are empty mounts), and no `.sbx` in the index looks like one. So `VehicleSteeringWheel` never attaches to the cockpit. Retail source **NR**.

## 2. Vehicles (33 stock)

Checked from node data for all 33; placement was not inspected visually.

| Check | Result |
|---|---|
| Wheels | **C** 4 `H_WHEELS` dummies on every car |
| Head, tail, brake lights | **C** 2 of each on every car; police also has 2 `clgt` |
| Weapon hardpoints | **C** 10 per car, golf cart 8 (one rear, one dropper). None has an inverted up axis |
| Hood | **C** V1: `csx420xn.sbx` has no `H_VPIT`; its `Hood` mesh is under `H_POV` |
| Eye height | **C** `H_POV` present; see K1 and K3 |

V1 fix: let `ModelLod::VpitHood` accept meshes under `H_POV`, and exclude them from `Lod1`.

## 3. Weapons and specials

Not all 42 were audited one by one. The names `gkarpon1`, `goildrp1`, `gflmdrp1`, `gcutlas1`, `gcarbcut` do not exist; the files are `gchipkpo`/`ghakarpo`/`gmakarpo`, `gdoil`, `gdfire`, `glaser`, `gcarbide`.

| Item | Finding | Spec |
|---|---|---|
| Fire-X | **C** `firx_mat` (`pfx_firx.tga`) has no user. Use only clears `fire_timer` and plays `exting.wav` | Spawn 8-12 puffs around the car on `WeaponFired` with `SpecialExtinguisher`; also for bots, whose path emits no event |
| Chipper | **C** `chip_gas_mat` (`chipgas.tga`) has no user; the hit uses `tfx_chip` | Add a green cloud on `KarpoonHit` for `KarpoonChip`. Duration **I** |
| Kutters, bumper | **C** `build_loadout` turns them into `contact_bonus` and drops the slot | On a ram with cutters, play `wcarbcut.wav` and sparks. Retail arc **NR** |
| Oil, fire dropper | **C** radius 4.6 m and 4.2 m, decals 9.7 m and 8.0 m; `.wdf` has no size key | No change without retail evidence (**NR**) |
| Cutting laser | **C** drawn as a 4.5 m box projectile at 1500 m/s; `litebeam.tga` is only prefetched | A muzzle-to-hit beam would be closer (**I**); retail look **NR** |

## 4. Multiplayer remote visuals (Wave 28)

### Current state (C)
- `PeerPose` and `ClientPacket::State` carry none of steer, brake, lights, NO2 or tyres.
- Remote cars skip physics (`sim/lib.rs` ~1582). Wheels spin; steer, `braking`, `headlights_on` and `no2_timer` stay at defaults.
- `animate_pedestrian_rig_system` applies one `clip_idx` and one phase to every rig.
- M8 is still open: `upsert_remote_vehicle` keeps the fallback Lightning spec with no weapons until `set_remote_custom_vdf` succeeds. That fails if the CDF is not cached, and JS does not retry. Fix first: hold the pending VDF, retry after fetch, and load the named `.vdf` when no custom text arrives.

### Wire format
Add to `PeerPose` and `ClientPacket::State`, all `#[serde(default)]`:

```rust
steer: f32,      // VehicleState.steer_angle, raw
flags: u8,       // 1 brake, 2 headlights, 4 NO2
wheel_blown: u8, // bits 0..3 = wheel index
ped_anim: u8,    // 0 idle, 1 run, 2 air, 3 roll left, 4 roll right, 5 fire
```

### Rust and JS
1. `mp.rs`: add the fields, copy them in the `State` arm, default them in the join initialiser and the two test literals. Server should replace a non-finite `steer` with 0 and clamp it.
2. Client pose JSON: emit the four keys. `app.js` already spreads `...pose` and merges peers.
3. Do not extend the 25-argument `upsert_remote_peer`. Add `set_remote_peer_visuals(id, steer, flags, wheel_blown, ped_anim)`, call it right after, with a matching bridge command.
4. Sim: set `steer_angle`, `braking`, `headlights_on`, `wheel_blown`; set `no2_timer` to 1.0 or 0.0 (remote cars never tick it down). Add `anim: u8` to `RemotePedestrian`.
5. R9: put `PedRig { peer_id: Option<u32>, phase: f32 }` on each rig root. In the animate system, find each animated node's root through `ChildOf` and use that owner's clip and phase. Clips: idle 15, run 0, air 3, roll 4/5, fire 20. Local uses the same enum.

Tests: packet round-trip with an old client's JSON; flags apply and clear; two remote peds with different `anim` select different clips.

## 5. Audio

| Item | Finding | Spec |
|---|---|---|
| R10 | **C** `vfirblaz` (every 1.4 s) and `eexonost` (every 1.8 s) were still one-shots (`client/lib.rs` ~2437) | Loop slots that stop with the state |
| Distance | **C** `event_audio_cue` returns wav, volume, interval and no position, so far fights play at full volume | Add an optional position; scale by `clamp(1 - d/R, 0, 1)`. Curve and `R` are **I** |
| Voice cap | **C** `playWebAudioOneShot` creates a source every time | Keep a set; cap about 24 total, 3 per wav |
| Negative cache | **C** a failed load is not recorded; `syncLoopVoice` retries it on later frames | `webAudio.missing` set, cleared when an overlay file is added |
| Dropped first play | **C** a second request while loading gets `null` and is discarded | Store the promise per key |

Unreferenced `b*`/`w*` effects (`balarmsb`, `bbarndes`, `bchaincl`, `bguardbk`, `blavapit`, `bpowline`, `brobsera`, `brockamb`, `btoxicws`, `bwolvesh`, `envdrop1`, `wacidthr`, `wgrdbnc`, `wgrdfire`, `wmcan`) are not named by any `.msa`, `.wdf`, `.cdf` or `.stf`, nor literally in our code. Retail triggers are **NR**; do not wire them by guesswork. `bcrkshut`, `littled` and `mortar` are data-driven and need no literal.

## 6. Wave 28 lanes

| Lane | Work | Files | Check |
|---|---|---|---|
| A. Cockpit placement | K1, K3, V1 | `i82-render/model.rs`, `i82-sim/vehicle.rs`, client camera | test: eye within 0.1 m of `H_POV` for lightning, Lisbon, Camera, bus; `dsnstock` has a cockpit hood |
| B. Gauges | K2, K4 (dammeter, speed, tach first) | `i82-render`, one client system | mesh width and `u` tests |
| C. Peer loadout | M8 | client bridge, `app.js` | CDF cache miss still ends with the right body |
| D. Remote visuals | M7, R9 | `mp.rs`, `i82-sim`, client, `app.js` | section 4 tests |
| E. Weapon VFX | W1, W2 | client VFX, `i82-sim` events | one event gives one effect |
| F. Audio | R10, cap, caches, distance | `app.js`, `i82-audio`, client | one loop instance while burning |

Order: A before B (the camera decides what is visible). C before D. A, C, E and F can start together, but A, B, D, E and F all edit `client/lib.rs`, so use separate worktrees and merge one at a time.
