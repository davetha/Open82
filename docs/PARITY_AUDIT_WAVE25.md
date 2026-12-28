# Parity audit, Wave 25: multiplayer, HUD font, physics, cockpit, lamps

Method: code reading, plus a throwaway physics probe (outside the repo, against `i82-sim` and retail assets on a flattened m10) and `i82-inspect` dumps of `cvpitdef.sbx` and `a_pstlg1.sbx`. No source changed. Multiplayer findings are from code only; no two-client session was run. Wave 25A was editing concurrently, so re-check line numbers, mainly in `i82-client`.

Labels: **C** confirmed in code/data, **I** inferred, **NR** not recovered.

## 0. Priority

| # | Gap | Sev | Label |
|---|---|---|---|
| M1 | Every arena reload drops MP identity and the custom car | P0 | C |
| M2 | Clients auto-drop mines/oil from peers' and idle bots' cars | P0 | C |
| M3 | Kills between non-host players are never scored | P0 | C |
| M4 | Remote HP is a local shadow that a respawn does not reset | P0 | C |
| M5 | Stored XSS in the lobby room info | P0 (security) | C |
| M6 | Kill Fest / Hot Potato assign two teams, so half the lobby are "teammates" | P1 | C |
| M7 | Remote cars: 20 Hz snapping; no steer, lights, brake or NO2 | P1 | C |
| M8 | Remote custom car applied once, lost if its CDF is not loaded yet | P1 | C |
| M9 | Garage allows more than 1 shield and 2 specials | P1 | C |
| M10 | Mid-match car swap is a free full repair and rearm | P1 | C |
| M11 | Match clock not synced; 8 KB VDF rebroadcast at 20 Hz; lag drops events | P2 | C |
| M12 | No Auto-Respawn or Synchronize Launch option | P2 | C |
| H1 | HUD ignores `font.tga`/`font.met`; no potato number | P1 | C |
| G1 | Cockpit gauges are static quads | P1 | C |
| L1 | Street lamps do not glow; cars have no reflection sheen | P2 | C |

Physics: no regression found (section 3).

## 1. Multiplayer

### M1. Reload drops state
`process_pending_reload` (`i82-client/src/lib.rs:4755`) rebuilds through `spawn_playable_arena`, which calls `from_arena_with_mode(.., None, ..)` (`:1050`), so the car becomes `litstock.vdf` (`i82-sim/src/lib.rs:226`). It restores only camera, mode and MP status. Lost: `local_peer_id`, team, time limit, potato timer, custom VDF, broken props, remote custom VDFs.

Triggers: join into another arena (`web/app.js:1385`; the identity commands are queued before the reload), `match_launched` and `match_restarted` (`:1507`, `:1531`, which reload even on the same arena), Instant Action on another arena, `[`/`]`. JS does not resend: `mpPeerVdfs` (`:1315`) dedupes remote VDFs. Without `local_peer_id`, `to_wire_vid` sends the host's own car as id 1.

Fix: keep a persistent `SessionCarryover` resource (peer id, team, match options, player VDF text, peer VDF texts, broken props) that bridge commands write, and apply it after every `spawn_playable_arena`.

### M2. Phantom droppers
The weapon loop at `i82-sim/src/lib.rs:1429` runs for every non-player vehicle. Droppers fire when an enemy is within 32 m behind, without checking `b_in.fire` (`:1447`). It does not skip `remote_vehicle_ids`, and idle arena bots remain in MP. The resulting hazards are `cosmetic: false`, so they damage the local player although no peer dropped anything. Fix: skip the loop for remote ids, and for bots when `!run_bots`. Also decide whether idle bots should be removed in MP.

### M3. Kill credit
`record_kill` runs only from local `VehicleDestroyed` events (`:1869`). `PeerDamaged` is applied only by its target; the host just sees `destroyed=true` in peer state, which emits no event. The victim's client records the kill, then the host's `mode_sync` overwrites `scores`. Only kills the host's own simulation produces count. Fix: the victim sends `killed { attacker_peer_id }`, the server relays it, and the host calls `record_kill`.

### M4. Shadow HP
Local hits and collisions damage remote vehicles (and can destroy them locally). `upsert_remote_vehicle` (`:948`) overwrites `destroyed` but never restores `armor`/`internal`. After the peer respawns, the next local hit re-destroys the shadow, and on the host that can score a repeat kill. Fix: do not apply HP damage to remote ids (keep the `VehicleHit` event), or send HP fractions in `state` and overwrite.

### M5. Stored XSS
`web/app.js:665-682` puts room `name`, `host` and `description` into `innerHTML`; `create_room` only trims them. Anyone who can create a room runs script in every lobby visitor's browser. `:467` does the same with preset names. Fix: build the nodes with `textContent`.

### M6. Teams in free-for-all
`mp.rs:977` alternates team 1/2 in every mode. Targeting skips same-team cars, and `is_friendly_kill` (`modes.rs:326`) then costs a Kill Fest point. Fix: team 0 in Kill Fest, Scored, Hot Potato and Race unless the host enables teams; make the "enemy" filters treat 0 as hostile to all.

### M7. Remote smoothing and VFX
- `step` only does `position += velocity * dt` plus a ground clamp (`i82-sim/src/lib.rs:1528`). No rotation extrapolation, no packet timestamps, each packet snaps. Fix: buffer snapshots and render about 100 ms behind with lerp/slerp, or at least ease the position error over 100 ms.
- `State` carries no `steer`, `braking`, `headlights`, `no2`, `wheel_blown` or HP. So peers have straight front wheels, no brake or headlight flares, no NO2 flame, no damage smoke. The renderers already read these fields, so adding them to `ClientPacket::State`, `PeerPose` (all `serde(default)`), the pose JSON and `upsert_remote_peer_state` is enough. Pass JSON across wasm instead of growing the argument list.
- Remote `wheel_spin` uses unsigned speed (reverse spins forward) and is not wrapped.
- Remote pedestrians: yaw snaps. `animate_pedestrian_rig_system` (`i82-client/src/lib.rs:3870`) picks one clip for all rigs, so peers copy the local player's animation.
- A team change replays the cached peer pose (`app.js` `upsert`), which teleports that car back briefly.

### M8. Peer loadout
`upsert_remote_vehicle` sets only the VDF name; the chassis stays the fallback Lightning until a custom VDF applies. `RemoteCustomVdf` (`i82-client/src/lib.rs:5523`) queues the CDF fetch and applies immediately, so it fails silently on a cache miss and JS never retries. Stock cars sent without `custom_vdf` always render as a Lightning. Fix: hold pending peer VDFs until assets arrive, log failures, and load the named VDF when there is no custom text.

### M9. Garage limits
The readme limit is 1 shield (armor excluded) and 2 specials (Wave 23). `canPlace` (`web/garage.js:522`) only rejects a duplicate of the same shield. `validate_custom_vdf_for_room` does not count either. Fix in both; also cover presets loaded by `loadItems`. The server skips all room rules when `custom_vdf` is absent or unparsable.

### M10, M11, M12
- `set_player_custom_vdf` and `set_player_vehicle` call `reset_at` and replace the loadout. Fix: in MP, queue the swap until the next respawn. A server rule rejection of a mid-match VDF sends `error`, and the client leaves the room.
- `match_time` is not in `ModeSync`, so late joiners show a wrong clock and host migration can extend a timed match. Add it.
- `PeerState` carries the stored `custom_vdf` every time (`mp.rs:1097-1106`). Send it only when it changes, and in `welcome`.
- `recv().await.ok()` (`mp.rs:1433`) swallows `Lagged`, which silently drops damage, fire or `host_changed`. Log it at least.
- Auto-Respawn and Synchronize Launch are absent from `web/`. Ready and host Launch already exist. The semantics of "off" are **I**: confirm the design first.

Not audited: mod size limits, password handling, the result screen.

## 2. HUD bitmap font and potato countdown

Current state: no crate uses `BitmapFontMetrics`; all HUD text is Bevy `Text`. `font.tga`/`font.met` are already in the WASM prefetch list (`i82-client/src/lib.rs:5146`).

### 2.1 Design (new file `crates/i82-ui/src/bitmap_text.rs`)
Keep `Text` as the single source of truth and mirror it into a **sibling** node. Do not add children to a `Text` node, and do not touch the two large update systems, so no new query filters are needed there.

```rust
#[derive(Component)]
pub struct BitmapMirror { pub source: Entity, pub scale: f32 }
#[derive(Component)]
pub struct BitmapGlyph;

pub struct Quad { pub rect: Rect, pub pos: Vec2, pub size: Vec2 }

/// Pure, unit-testable. Returns quads and the block size.
pub fn layout(font: &BitmapFontMetrics, text: &str, scale: f32) -> (Vec<Quad>, Vec2)
```

`layout` rules (from Wave 24 section 5):
- Byte = `c` if `<= 0xFF`, else `-` for dashes and `?` otherwise.
- `rect` = `uv_top_origin() * 256`; size = rect size × scale.
- `pos.x = pen + x_offset * scale`; advance = `width * scale`.
- `\n` adds `height * scale`; `\t` advances 8 × space width.
- Space advances and emits no quad.

```rust
fn sync_bitmap_text(
    mut commands: Commands,
    art: Res<HudArtwork>,
    mut src: Query<(&Text, &TextColor, &mut Node), (Without<BitmapMirror>, Without<BitmapGlyph>)>,
    mut mirrors: Query<(Entity, &BitmapMirror, &mut Node, Option<&Children>),
        (Without<Text>, Without<BitmapGlyph>)>,
    mut glyphs: Query<(&mut ImageNode, &mut Node),
        (With<BitmapGlyph>, Without<Text>, Without<BitmapMirror>)>,
)
```

The three queries are disjoint by `Without`, so there is no B0001 conflict.
- If `art.font` or `art.font_atlas` is `None`: set mirrors to `Display::None`, leave `Text` alone.
- Otherwise: hide the source, size the mirror to the block, update existing glyph children in place, spawn missing ones, set surplus ones to `Display::None`. New glyph: `ImageNode { rect: Some(q.rect), color, ..ImageNode::new(atlas) }`.
- Own `display` in one place: when a font is loaded this system overrides the source's `display`; schedule it `.after(update_driving_hud_panels_and_bars).before(bevy::ui::UiSystems::Layout)`.
- Skip unchanged text (compare a cached `String` on the mirror) because `**text =` marks changed every frame.
- Shadow: a second glyph set, dark, offset 1 px.

`HudArtwork`: add `font: Option<BitmapFontMetrics>` and `font_atlas: Option<Handle<Image>>` (`load_ui_image("font.tga", .., false)`). Parse `font.met` in `load_for_level`; on error `warn!` once.

Migrate: `FeedTop`, `PromptBanner`, `ReticleStatus`, `TimerBadge`, then `WeaponLabel`/`SpecialLabel`. Leave the captions (already bitmap) and the scoreboard (space-aligned columns).

### 2.2 Potato number
Use a new resource, not a new `HudState` field (that would touch every constructor):

```rust
#[derive(Resource, Default)]
pub struct HudPotatoMarker { pub screen_norm: Option<[f32; 2]>, pub secs: f32, pub max: f32 }
```

A small new client system sets it from `mode_runtime.potato` (`position`, `timer`, `max_timer`) with `camera.world_to_ndc`, the same mapping as the target box; `None` when behind the camera or no potato. A new system would also avoid the 16-parameter limit on the big VFX system.

Retail colour (`0x100888ab`, **C**): text `"%.0f"`; green while `secs > max/2`, yellow while `> max/4`, else red; at `secs <= 10` alpha toggles on a 0.5 s rhythm. Center horizontally on the point. Anchor offset (+1 m) and scale (2.0) are **NR**.

Tests:
- `layout`: `"A W"` pen positions from real `font.met` values (space width 5, `A` x_offset -1 width 13); `\n` height; skip if the asset is absent, plus one synthetic-metrics test that always runs.
- `potato_color(secs, max)`: pure function at the thresholds.
- App test like `hud_renders_bitmap_captions_when_loaded_and_falls_back_to_text`: without a font the `Text` stays visible; with one, glyph children appear; run `update` twice and assert the child count is stable.

## 3. Vehicle physics

Probe results:
- **NO2**: faster than without it on every car tried, from a standing start and rolling (e.g. `litstock` 5 s: 95 vs 71 mph standing, 107 vs 77 rolling). The traction latch does not make NO2 slower.
- **33 carlist cars**: all reverse, return to forward and steer; `up.y >= 0.98` through a 3 s full-lock turn (flat ground).
- **Golf cart**: 21 mph forward, 16 reverse.
- **Drill rig** (52 t): still reversing at 6 mph after 8 s of throttle; from rest it reaches 26 mph in 5 s. Brakes are weak for its mass. Retail behaviour **NR**; leave it.
- `copstock` wobbles (yaw rate up to 0.46 rad/s) on a straight, with under 0.05 rad net heading change. Watch only.
- Reverse tops out at 36 to 67 mph. Retail **NR**.

Code-only observations, low:
- Fixed damage seeds mean wall hits always blow wheel 1 and surface damage wheel 3 (`apply_damage`, `seed & 3`).
- Above about 30° on terrain, drive and brake are zero (documented retail `slope_factor`).

Not tested: ramps, walls, hill starts, bot navigation, UFO (no such car in `carlist.def`). No change to `vehicle.rs` is recommended.

## 4. Cockpit gauges, lamps, chrome

### 4.1 `cvpitdef.sbx` quads (**C**)
All under `H_GAUGES`; lamps already work. The rest render as static geometry.

| Node | Size (m) | Texture, flags | Wave 26 behaviour |
|---|---|---|---|
| `G_speed` | 0.177 × 0.128 | `zlogtmtr.tga`, `0x700` | arc clip `mph/120` |
| `G_tachometer` | 0.169 × 0.126 | `zlogtmtr.tga`, `0x700` | arc clip `rpm/6000` |
| `G_dammeter` | 0.744 × 0.032 | `pvpgdamb.bmp`, `0x100` | width = 0.3·internal + 0.7·armor (yellow/green split as in 2D HUD, **I**) |
| `G_Radar` | 0.10 × 0.097 | `zr8dt001.tga`, `0x104` | radar ring plus blips and sweep |
| `G_weapons` | 0.194 × 0.105 | `zsoctwea.bmp`, `0x0` | selected weapon icon and ammo (**I**) |
| `G_ARROW` | 0.054 × 0.032 | `pvpgarrw.bmp`, `0x100` | objective/target direction (**NR**; skip) |

Implementation:
- Tag these in `model.rs` next to `lamp_kind` with `VehicleCockpitGauge { kind }`, and give each its **own material clone**: the two dials share one material.
- Dials and bar: UV `u=0` is at `+x`, which is the driver's left. To clip to `f`, set `scale.x = f`, shift local `x` by `+half_w·(1−f)`, and set `uv_transform` scale `(f, 1)`. Set clamp sampling (`0x200`). Whether the speedo mirrors, as the 2D HUD does, is **NR**: match the 2D HUD.
- Radar and weapons: render-to-texture or a CPU-composited `Image` at 128 px, updated at 10 Hz. CPU is simpler on WebGL2.
- When the cockpit is shown, hide the duplicate 2D dials and radar only once the 3D ones work.
- Test: pure `gauge_transform(frac, half_w)` (left edge fixed at `frac` 0, 0.5, 1), and the tags are present after spawn.

### 4.2 Street lamps (`H_LGTC`)
- **C** In `a_pstlg1`, `h_lgtc` sits at local (-6.78, 14.74, -0.13) under `H_Lights`. Its mesh is an untextured 8-face cone reaching 17.6 m down with 9.1 m radius, with `ldistance` and `lradius` child markers. `model.rs:105-107` excludes it.
- **C** (Wave 24) The DLL makes light objects with `litebeam.tga` for 7 models: `a_pklit1..3`, `a_pstlg1`, `a_milgt1`, `a_bldlmp1`, `crobot`.
- Spec: collect `H_LGTC` node transforms at prop spawn; do not render the cone. Add an unlit additive billboard with `litebeam.tga`, about 2.5 m, at the node. Share one mesh and material. Optional ground disc of 9 m radius at low alpha. No real `PointLight`s. Remove the glow when the pole breaks.
- **NR**: billboard size, colour, whether it is night only. The texture is already prefetched.

### 4.3 `Reflection_Map` sheen
- **C** 103 materials carry `0x800` with `reflectivity > 0`; only a metallic hack exists (Wave 24 §3.2).
- Spec: an `ExtendedMaterial<StandardMaterial, EnvSphere>` for `0x800` materials, sampling the arena sphere map by view-space normal and mixing by `reflectivity`. Retail blend is **I**.
- Risk: it changes the material type, so paint swap, damage and hulk code that queries `MeshMaterial3d<StandardMaterial>` must be checked. Verify the 0.20 `MaterialExtension` API and a WebGL2 build first.
- If Wave 25A already added a sphere-map sampler for water, reuse it.

## 5. Wave 26 lanes

| Lane | Work | Files | Check |
|---|---|---|---|
| A. MP sim correctness | M2, M3, M4, M6 | `i82-sim` `lib.rs`, `modes.rs`; `mp.rs`; `app.js` relay | sim tests: no hazard from a remote car; non-host kill scored; respawned shadow has full HP |
| B. MP session | M1, M8, M10, M11 | client `lib.rs` bridge and reload; `app.js` | reload test keeps peer id, team, VDF |
| C. Web and rules | M5, M9 | `app.js`, `garage.js`, `mp.rs` validator | server test for 2 shields and 3 specials |
| D. HUD font | section 2 | `i82-ui` new module; one small client system | section 2 tests |
| E. Remote visuals | M7 | `mp.rs` packet, client pose and interpolation | packet round-trip with old-client defaults |
| F. Cockpit and lamps | §4.1, §4.2 | `model.rs`, new client modules | gauge transform test |
| G. Chrome | §4.3 | `i82-render` | native and wasm build |
| Later | M12 | needs a design decision | |

Order: C and D are independent and can start now. A before E (both touch `mp.rs` and remote vehicle code). B, E and F each add only a registration line to client `lib.rs` where possible; merge B first. All client lanes wait for Wave 25A to land.
