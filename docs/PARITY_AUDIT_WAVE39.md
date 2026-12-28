# Parity audit, Wave 39: DLL-verified N2O, dt-cadence sweep, web shell, render edges

2026-12-28. Read-only audit; nothing was built, run or tested. Sources: **direct disassembly of `.game-data/re/i82sim.unpacked.dll`** (PE base `0x10000000`, section table parsed, `objdump` on the raw bytes at the cited VAs — first time this repo has byte-verified the N2O block rather than citing a prior wave), full reads of `i82-sim/src/vehicle.rs`, `modes.rs`, `pedestrian.rs` (grep-level), `weapons.rs` (grep-level), `i82-client/src/lib.rs` (keybind + visual-update systems), full reads of `web/index.html`, `web/app.js`, `web/garage.js`, targeted reads of `i82-render/src/{lib,scene,sky,terrain,texture,model}.rs`, `i82-server/src/{lib,mp}.rs`, prior waves 21/31–38, `PHYSICS_RE.md`, `GAME_FEATURES_RE.md`, `UI_AND_MENUS_RE.md`.

**Important timing note:** the Wave 39 implementation lanes were landing *while this audit ran*; the tree changed mid-read (e.g. `water_or_blown_mul` went `10.0` → shared `20.0`, `resolve_vehicle_pair` gained the escalation table, `mp.rs` gained the Shields-block validation, `ScoreRow` gained `time_in_game`). Everything below reflects the tree as of the last read of each file. Where a Wave 38 item landed during the audit, it is marked **LANDED (Wave 39)** and is not re-raised as a gap.

**C** = confirmed by reading code or raw bytes. **I** = inferred. **NR** = not recovered.

## 0. Priority

| # | Gap | Sev | Label |
|---|---|---|---|
| P5 | N2O conflict **resolved from DLL bytes**: 5.0x / 2.5x taper is exact; `GAME_FEATURES_RE.md` 1.85x is the stale doc | — | C (byte-verified) |
| W1 | One `[P]` press plays up to **three overlapping poetry clips** (wasm VO event + MP-poetry drain + app.js keydown) | P2 | C |
| W2 | Garage and shell imagery is **dead in local-folder mode**: `/assets/ui/*` is not intercepted by the fetch bridge | P2 | C |
| W3 | Host "Max Weight Class: Super Heavy/Bus" is **unenforceable in the garage client** (`normalizeWeightClass("bus") → ""`), so the garage shows COMPLIANT while the server now rejects at join | P2 | C |
| N1 | Remote-player N2O replay under-boosts: flag path sets `no2_timer = 1.0`; retail replays `5.0 − elapsed` (stacking) | P3 | C code, C Wave 21 DLL |
| P4 | Low-power chassis fallback landed only **half-way** (`max(100.0)` clamp vs retail whole-table `[260; x4]` replacement) | P3 | C code, I retail rule |
| P1 | 80 Hz vs retail 40 Hz remains the only cadence divergence; **no dt-scaling-unit bugs found anywhere in the sim** | P2 | C |
| W4 | Options/legend keycap text contradicts the bindings (F1/F2 are cameras, scoreboard is F5/B/Del, mode cycle is F6) | P3 | C |
| W5 | Music volume slider not applied to a music element created later (`startArenaMusic` hard-codes 0.28) | P3 | C |
| W6 | Garage undo/tier/place/paint paths skip `onStateChange` → top-bar/main-menu vehicle caption goes stale until Accept | P3 | C |
| W7 | No responsive layout at all (fixed 315–356 px grid columns, zero media queries, zero touch input) | P3 | C |
| H3 | Kill Fest `Time` column: sim side LANDED (`ScoreRow.time_in_game`); UI column still to wire | P2 | C |
| H1 | Radar sweep rate LANDED (`TAU/5`); panel rect still fixed 152 px (retail 104 px @ 640x480) | P2 | C |
| R1 | Water: vertex bob is real-time-correct but **no UV scroll at all**; bob driven by `anim_rate` fallback contradicts all-ships `Tidal_Rate 0.00` | P3 | C code, NR retail consumer |
| R2 | Horizon ring top edge ↔ sky dome seam is untested/unknown; both unlit opaque, ring inside dome | P3 | I |
| R3 | `AlphaMode::Add` flare/beam/light quads rely on Bevy's transparent-phase sorting; same-vehicle quad ordering is unmanaged | P3 | I |

## 1. Physics / DLL verification

### P5. N2O multiplier — RESOLVED, byte-verified (C)

Disassembled `.game-data/re/i82sim.unpacked.dll` directly this wave (RVA→file-offset via the PE section table; `.text` VA `0x1000`, raw `objdump -b binary -m i386`):

- `0x1007cfe7`: `flds timer; fcomps [0x1022dd78]` where `[0x1022dd78] = 2.0f`. If `timer >= 2.0` → `torque(0x54) *= mult(+0x3c)` (XOR-obfuscated `0xecafdeef`).
- If `0 < timer < 2.0` (`0x1007d01d..0x1007d05d`): `torque *= (timer * [0x1022dd7c]=0.25f + [0x1022dd80]=0.5f) * mult`.
- `mult(+0x3c)` is written by `0x1007d900` from the constant `[0x10234b2c] = 5.0f`, and `timer(+0x40) += 5.0 − elapsed` — it **adds**, so presses stack, exactly as Wave 21 N-1 recorded.
- `0x1007d960` (exhaust-flame gate) returns true while `timer > [0x1022ddc0] = 0.01f`.
- `0x1007cd38`: `timer -= dt`, clamped at 0.

Conclusion: **the DLL says 5.0x for the first 3 s, tapering linearly to 2.5x across the final 2 s** — exactly what `vehicle.rs:1181-1189` implements (`if no2_timer > 2.0 { 5.0 } else if > 0.0 { (no2_timer*0.25+0.5)*5.0 }`). `GAME_FEATURES_RE.md` line 27's `1.85x` is the stale claim (it predates Wave 21's reversal and was never updated). **Action: update `GAME_FEATURES_RE.md` §Specials to 5.0x→2.5x; close P5.** No code change.

### N1. Remote N2O replay under-boosts (P3, C code / C Wave 21 DLL)

`i82-sim/src/lib.rs:970` (`set_remote_vehicle_visuals`): `v.no2_timer = if (flags & 4) != 0 { 1.0 } else { 0.0 }`. The retail network path (`0x101cd6ee`, Wave 21 N-1) calls `0x1007d900(5.0 − elapsed, 5.0)` which **adds** the remaining duration to the timer; the port instead pins the remote timer to 1.0 s (boost 3.75x falling to 2.5x within 1 s) and **zeroes it whenever the peer's flag bit is off**, so a 5 s retail boost renders as a 1 s flicker and remote cars get ~⅕ of the boost acceleration of the firing client. Mitigation: remote vehicles are position-fed, so only the exhaust flame + any residual local integration are visibly wrong. Fix: on a rising edge of bit 4 set `no2_timer = max(no2_timer, 5.0)` (or carry an elapsed like retail); do not zero on falling edge — let it decay.

### P1 + dt-scaling sweep — no unit bugs found (C)

Read every `dt` consumer in `vehicle.rs` (60+ sites), `weapons.rs`, `pedestrian.rs`, `modes.rs`, `world.rs`:

- All timers are `(t − dt).max(0.0)` (no2, fire, fire_x, stall, paint, magma, shield flash ×7, respawn 4.5 s, bot stuck/overturn/path, hazard life/arm, decoy ttl, trout dropped, potato timers). All damage rates multiply dt (`900*dt` fire, `dmg_per_sec*0.25*dt` surface). All velocity/position integrations multiply dt. All smoothers are `(target − x) * (rate*dt).min(1)` (rpm `4.0*dt` ×3 paths). All thresholds that mention dt are genuine rates (`|steer_axis| <= 4.0*dt`, `v_comp = Δcomp/dt` clamped ±12, bumper-pen velocity clamp ±15 m/s). Bot lock progress `dt * lock_rate`. Pedestrian gravity/integration dt-based.
- The only multiplicative per-step factor in the sim is `d.velocity *= 0.35` (`lib.rs:2434`) — a one-time ground-contact impulse for decoys, not a per-tick decay. Clean.
- **Cadence-sensitive spots at 80 Hz vs retail 40 Hz** (P1, still open, measure-first per Wave 38): skid-latch rule 1 (`|v_lat| > 5.0`) and release logic evaluate twice per retail tick, so transient sub-threshold slip unlatches earlier in real time than retail; `v_comp` clamp sees half the per-tick compression delta; the player yaw stabilizer's `dt.min(0.95)` lerp converges slightly differently; `resolve_vehicle_pair`'s new 4-pass escalation runs its passes at 2x retail frequency (note: retail escalation constants `[1.0,1.6,2.9,4.7]` were captured at 40 Hz — at 80 Hz the escalation reaches the same separation velocity in half the wall time). If P1 is ever fixed to 40 Hz, re-tune nothing — the constants are all per-second; but the escalation *pass count per tick* semantics should be checked against `0x101d0d35` (whether retail iterates per tick or per frame is NR).

### P4. Low-power chassis fallback — half-landed (P3, C code / I retail)

`vehicle.rs:396` is now `pick_tier(&cdf.chassis.engine_power, vdf.engine, 260.0).max(100.0)`. Retail (`0x1005e58d`, Wave 38 P4): if the table's **tier-0** value is `< 100`, the whole table is discarded and replaced with `[260, 260, 260, 260]`. The port now clamps the *selected* tier to ≥100 hp instead — `aaebnkr1/chelicop1/cheliufo` (tier values 1.0) would get tier N ≥ 100 rather than the flat 260-hp ladder. Only matters for non-drivable chassis today. Fix: check `values[0] < 100.0` → use the 260 ladder.

### P6. Overturned gate still speed-gated (P3, I)

`vehicle.rs:1002`: `v.overturned = up_world.y < 0.0 && v.speed_mps < 4.0`. The `< 4.0 m/s` condition is a port addition; retail speed condition remains NR (Wave 38 P6). Unchanged.

### Modes: Kill Fest `Time`, Race completeness (C unless noted)

- **H3 LANDED (sim side).** `ScoreRow.time_in_game` exists (`modes.rs:116`), initialized 0 (`:252/:304`) and accumulated `r.time_in_game += dt` once per mode step (`:500`). Remaining work is UI-only: `format_scoreboard` (i82-ui) must render the `Time` header (#87 in simtext, "(kill feast game)") for Kill Fest. Row ordering semantics (retail sorts the board how?) NR.
- **Race (`modes.rs:845-885`), read in full:** checkpoint radius is a hard-coded `18.0 m` (retail checkpoint trigger radius NR); `total_laps: 3` hard-coded at construction (`:215-217`) — per-level lap counts (`a01`/`a02` `.msa` data) NR; `score = laps`; last-lap timing exists and is correct (`match_time − lap_start_time`); victory banner "VICTORY - {driver} wins the Race!" + FeedMessage exist; live status banner shows `Lap x/y | CP n/m` from the first score row (player-vehicle row order assumption, I). **No wrong-way detection exists** in the sim (no heading-vs-checkpoint check anywhere in `modes.rs`); whether retail's race mode had one is NR (not in the simtext header list recovered so far). Bots in Race (`compute_bot_goal`, `:1035-1040`) simply target the next checkpoint position — no racing-line, no lead-car pursuit, no avoidance beyond the generic stuck/overturn timers; retail bot racing behavior NR.
- **Remote N2O flag** (N1 above) is also the only remaining divergence found in the MP flag replay path; braking/headlights/wheel-blown/ped-anim replay all match retail semantics (Wave 37).

## 2. Web shell & browser UX (`web/index.html`, `web/app.js`, `web/garage.js`)

### W1. `[P]` poetry triple-play (P2, C)

One `P` press with the canvas focused triggers three independent playback paths:

1. `i82-client/src/lib.rs:1770` (wasm): queues an audio event `{vo: clip}` → app.js `tickWebAudio` drain → `playVoClip()` → `shell.voAudio`.
2. Same wasm site also queues outbound `{type:"poetry"}`; app.js's MP drain loop (`app.js` `ev.type === "poetry"` → `playTaurusPoetry()`) fires locally too → `shell.poetryAudio`.
3. app.js window keydown (`event.code === "KeyP" && document.activeElement === dom.canvas` → `playTaurusPoetry()`).

`voAudio` and `poetryAudio` are separate `Audio` elements, so 2+3 play two random retail poems simultaneously; 1 adds a third on top. Retail plays exactly one. Fix: delete the app.js `KeyP` keydown branch, and have the MP-drain `poetry` branch skip self-originated events (or drop the drain-side local play entirely — the wasm audio event already covers local playback).

### W2. Local-folder mode: every `/assets/ui/*` image is dead (P2, C)

- The fetch bridge (`installFetchBridge`, app.js) intercepts **only** `ASSET_FILE_ROUTE = /\/assets\/file\/(.+)$/`. The i82-server converts `.rim`/`.tga` to PNG at `/assets/ui/{*name}` (`i82-server/src/lib.rs:618`, `asset_ui_png`) — hosted mode is fine.
- In local-folder / offline mode (no server), everything that goes through `uiAssetUrl()` 404s: car polaroids (`snap_file`), garage part thumbnails (`sprite_file`), Tetris grid plates (`sgr*/svc*` rims, `resolveGridPlateRim`), chassis silhouette board, repaint previews for stock paints, MP locked/open icons, and the volume LED meters.
- Additionally `index.html` hard-codes three absolute refs outside the hosted-guard: `<img src="/assets/ui/sopled10.rim|sopled05.rim|sopled09.rim">` (Options sliders) and CSS `.dd-result-console { url('/assets/ui/smpgrsbg.rim') }`. `applyDynaDyneSkins()` correctly early-returns when `!shell.hosted`, but these hardcoded refs are not guarded and render broken in local mode (and `.rim` is not a browser-renderable format even if served raw).
- Fix options: route `/assets/ui/` through the local VFS with a TGA/RIM→PNG canvas decode (the `__i82LocalTgaPreview` decoder already exists for 24/32-bit TGAs and could be generalized), or hide image-dependent chrome in local mode. At minimum, replace the hardcoded HTML/CSS `.rim` refs with runtime-set hosted-only URLs (like `DYNA_RIM_VARS`).

### W3. "Bus" max-weight-class rule unenforced in the garage client (P2, C)

Host form offers `host-max-weight` values `any|light|medium|heavy|bus` (index.html). The server (Wave 39 lane, landed) normalizes `"other"|"bus"|"super_heavy"` → `"bus"` and enforces it. The client `normalizeWeightClass` (garage.js) maps only `light|medium|heavy` and returns `""` for `bus`; `weightClassRank("")` is `Infinity`, so `validateRoomRules` reports a bus-class chassis **COMPLIANT** in the garage, and `formatRoomRulesLine` even displays "Max Bus" in the lobby. The player then hits a server rejection at join (visible only as a room-rule chat line). Fix: mirror the server's table in `garage.js` (add `other|bus|super_heavy → "bus"` and rank bus above heavy) and classify `vehicleWeightClassInfo` for bus chassis accordingly.

### W4. Options screen and legend contradict the real bindings (P3, C)

Actual wasm bindings (`i82-client/src/lib.rs:1702-1826`): F1=Interior cam, F2=Chase cam, F3=Target, F4=Cinematic, F7=Hood, F5/KeyB/Delete=scoreboard, F6=cycle mode, KeyL=headlights, KeyM=map, KeyU=mute, KeyP=poetry. HTML legend says "Del / F1 / B / F2 — scoreboard / cycle game mode" and the Options screen says "F1 / F2 / U — Scoreboard / Cycle Mode / Mute Audio". Both are wrong (F1/F2 are cameras; scoreboard is F5/B/Del; mode cycle is F6). Retail `bindings.def` cites F1=Interior etc. — the docs text is the stale side. Fix the two HTML blocks.

### W5. Music volume slider vs late music element (P3, C)

`bindVolSlider("opt-vol-music", …)` updates `shell.musicAudio.volume` only in its `input` handler. `startArenaMusic` creates `shell.musicAudio` with hard-coded `volume = 0.28` and never reads `shell.volMusic`. If the user sets music volume before the first arena switch (or after a reload with saved `localStorage`), the slider shows 50% but playback runs at 0.28 until the next slider wiggle. Fix: `shell.musicAudio.volume = shell.volMusic` on creation.

### W6. Garage state changes skip `onStateChange` (P3, C)

`TetrisGarage.onStateChange` (which refreshes the top-bar/main-menu polaroid caption) is invoked only from `loadVehicle` and the repaint click. `placePart`, `removePlacement`, `setUpgradeTier`, `tg-btn-clear`, `tg-btn-undo` call `renderCustomizer()` but not `onStateChange` → the "ACTIVE VEHICLE" card shows a stale part count/variant name until Accept & Drive. Cosmetic.

### W7. No responsive/touch story (P3, C)

Viewport meta exists and `touch-action: none` is set on the canvas, but: zero media queries in `index.html`; `.dd-main-grid` (356px col), `.tg-layout` (315/226px), `.pc-grid` (140/…/228px), `.rp-grid` (230px) are fixed-px so the overlay clips on <1000 px viewports (`body { overflow: hidden }` hides the overflow — no scroll, no squeeze); no touch driving input exists (pointerdown on canvas only focuses/fires; no virtual stick/throttle). Desktop-first is a defensible owner call; recorded so it is a decision, not an oversight.

### Verified correct (web shell) — C

- **No dead buttons.** Every `id` in index.html is cached in `cacheDom` and every control has a wired handler; `data-dd-nav`/`data-dd-action`/`data-tg-tab`/`data-pc-class` are all wired by query. The only unwired-looking element (`#dd-mp-join-go`) is wired explicitly.
- **Escape stack** is correct and ordered: match-result → chat bar → overlay toggle; chat input handles its own Escape with `stopPropagation`.
- **MP lifecycle**: `leaveMultiplayer` clears the 50 ms timer, closes ws (guarded), removes all remote peers from wasm, clears peer-VDF map, resets rules, resets the toggle label; `ws close`/`error` both funnel into it (no zombie ws). Kicked flow shows reason in `ddMpErr`, reopens the lobby screen, leaves. Ready state resets on `welcome`, `match_launched`, and `match_restarted` for everyone. Host-only gating enforced on both button state and click for launch/rematch/kick. Room-list selection is retained across refreshes and falls back to row 0.
- **Chat**: lobby Enter/click send, `/t` team prefix, in-game bar opens on Enter (canvas-focused only), max 5 HUD lines with 11 s expiry, input events stopPropagation so driving keys don't fire.
- **Drop pipeline**: `.zfs` skipped with a status message, duplicates overwritten, folder drops recursive, `addon/` priority sort, mod upload errors surfaced in lobby chat, first `.msa` switches arena; picker cancel (AbortError) is silent by design; failed `showDirectoryPicker` disables the buttons with a title hint.
- **Garage rules flow**: `enforceRoomRules` gates Save/Accept/Drive with visible warning strip + sfx; Tetris placement respects mask/locked-cell/1-shield/2-special caps client-side; export VDF (G4, LANDED) emits all 17 retail keys in retail order with CRLF, paint only when set, `Index` best-effort — diffed shape against `vaMAm998` matches; G5 LANDED server-side (`is_armor_item_name` excluded from the special count, `mp.rs` ~619-700); malformed VDF now rejected loudly (G3 LANDED, `parse_vdf` → Err); shields scanned in the `Shields` block (G1 LANDED); `max_weight_class` enforced server-side (G2 LANDED — modulo W3 client gap).
- **Match result screen**: per-mode columns and winner logic match the sim row fields; solo rematch re-enters the arena; `match_changed`/`match_restarted` clear the overlay and stale `matchOverShown`.

## 3. Render & material edge cases

### R1. Water (P3, C code / NR retail consumer)

- `animate_world_props_and_uvs_system` (`i82-client/src/lib.rs:4218-4222`): `y = base_y + sin(elapsed_secs * rate) * 0.06` with `rate = tidal_rate` if > 0.01 else `anim_rate * 0.5` else `0.8`. **Real-time based (`Res<Time>`), no dt-scaling bug** — correct at any tick rate.
- **No UV scroll on water**: the water material (`scene.rs:546-556`) sets a static `Affine2::from_scale(64)` on the reflection-map texture; `SbxUvAnim` scrolling exists only for tagged prop materials. Wave 35 W2 (every retail map ships `Water_Tidal_Rate 0.00`, so the port's anim-rate-driven bob is probably wrong) and Wave 36 (both `Water_*` consumers NR in the DLL) remain open and unresolved. If the DLL consumer is ever found, expect texture scroll driven by `Anim_Rate` and a static or none bob.
- Water alpha is clamped `0.45..0.82` (`scene.rs:545`) — a port invention on top of `alpha/255` (all maps ship 128 → 0.50, inside the clamp, so currently invisible); metallic 0.72 / roughness 0.08 material is also port-invented (Wave 31). Plane is `double_sided, cull_mode: None` — visible from underwater; retail NR.
- Single-plane discipline verified: `terrain.rs:446-450` documents/comments out duplicate coplanar planes (Wave 24C z-fighting fix holds).

### R2. Sky / horizon seam (P3, I)

- Dome radius 3400 spanning elevation −0.18·π/2 … +1.18·π/2 (extends ~16° below horizon), follows camera with `y_offset: −80`; horizon ring radius 3100, spans `±h_half` where `h_half = 3100 * clamp(horizon_height,0.15,0.95)*0.5`, repeats 4× around (DLL `0x100aace0` note), follows camera at y_offset 0; camera far plane 8000 (`i82-client/src/lib.rs:1315`) so neither can clip. Terrain corners reach ~2896 m from center — inside both.
- Both are `unlit, fog_enabled: false`. The ring is `AlphaMode::Mask(0.45)` when the horizon texture has alpha (trees/skyline cutouts) else Opaque. **Seam risk:** ring top edge (radius 3100, up to ±~1480 m vertical span) sits *inside* the dome; where the ring's masked alpha ends, the dome texture shows through — alignment between `horizon_height` and the dome's painted horizon band is not validated anywhere, and `build_horizon_ring_mesh`'s comment says "spans ±atan(h/2)" while the code passes a *length* (`3100 * h*0.5`), i.e. the small-angle equivalent — at the ring's height the effective angular span differs from the comment's formula (I). Visual seam quality needs a screenshot pass, not a code fix.
- Fog color (`build_distance_fog`) comes straight from `msa.world.fog.color_rgba` — matches the DLL-sourced fog; horizon ring is not fog-tinted (by design, unlit).

### R3. Transparency / alpha modes (P3, I)

Inventory: `Blend` — water, blob shadow (`model.rs:1923`), glass/window props via the shared chooser at `model.rs:685/:934/:964/:1204/:1240` (Blend when alpha < 255, `Mask(0.45)` for hard cutouts, Opaque otherwise); `Add` — brake/tail/head light quads, headlight beam (`litebeam.tga` crossed-quad, dimensions NR per comment), cop red/blue flares, `scene.rs:354` (flare sprite), muzzle flash; `Mask(0.45)` — sky horizon ring, foliage-style props. `texture.rs` sets Repeat wrap for terrain/sky roles, ClampToEdge elsewhere.
- **Ordering**: Bevy renders Blend/Add in the transparent phase sorted by view depth (engine-managed, I), so water-vs-shadow vs glass across *different* objects is usually right; but **same-vehicle additive quads** (brake + tail + head + beam, all `double_sided, cull_mode: None`, all at slightly different z) can beat each other's depth writes — with Add the visual damage is mild (over-add), with Blend (shadow under glass) wrong ordering shows as shadow-above-glass flicker. No explicit depth-write control is set anywhere (`NR` whether Bevy's StandardMaterial Blend writes depth in this Bevy version — verify once on a screenshot, not worth code churn blind).
- Additive quads on the *same* draw surface as the body (blob shadow at y+0.04 above ground, ground z-fighting at grazing angles) rely on the 0.04 m offset; on steep terrain the shadow plane is not slope-aligned (flat quad) — retail shadow behavior NR.
- **Wave 35 W2/36 consumer questions remain the only real fidelity gaps here**; no new defect introduced by the current material choices.

### R4. Vehicle wheel / cockpit rendering on unusual chassis (P3, C code / NR retail)

- Wheels spawn per `H_WHEELS` dummy (`model.rs:1622-1656`): index from `(is_front, is_left)` quadrant → 0..3. **A chassis with ≠4 dummies misbehaves**: >4 (hypothetical 6-wheel) → duplicate wheel_index entities sharing the same travel/steer/spin (two visuals driven identically — no crash, wrong look); 3 or 5 → the sim's 4-wheel physics was already built on 4 quadrants. **Moot today**: Wave 37 verified `c6x6`, `cufo`, `cmower` do not exist in `i82.zfs` and every drivable chassis has exactly 4 dummies (`cxgolfct`, `cxbusn`, `cxsemi`-family included). Guard costs nothing if modded chassis ever add axles: clamp `wheel_index = min(idx, 3)` is already the de-facto behavior; document rather than fix.
- Wheel visual update (`i82-client/src/lib.rs` wheel system): spin from sim `wheel_spin` (integrated as `(signed_spd / radius) * dt` mod TAU in `step_vehicle` — real-time correct), steer visual `-steer * 0.52` rad while the sim steers up to π/4 — the 0.52 factor is a port choice (retail wheel visual rotation NR, I); blown tire = z-wobble `(spin*1.5).sin()*0.24` + 0.14 m squat (retail flat-tyre visual NR, Wave 35). All real-time; no dt coupling.
- Cockpit: `extract_sbx_vehicle_geometry` derives `cockpit_eye/look` from `H_VPITHANDLE*` + retail cvpitdef constants with sane fallbacks; `H_VPIT` LOD gating verified in Wave 33A. For `cbus`/`csemi` (tall bbox), eye/look derive from the model — no hard-coded passenger-car numbers found. No defect.

### Verified correct (render) — C

- Terrain blend-tile seam work from Wave 24C still in place (`terrain.rs:77`); `water_spawned` stat no longer spawns a second plane.
- Sky dome mesh is camera-relative via `SkyFollowCamera` component consumed by the client follow system (no per-frame sky reset issues; dome center offset −80 m keeps the below-horizon skirt under terrain).
- `SbxUvAnim` translation overwrite (`Affine2::from_translation`) is applied only to its own tagged materials — it cannot clobber the water's 64× scale (separate material handles).
- Fog ranges respect `authentic_1999_fog` config with the exact `clipping_plane.max(150)` base (unit-tested in `sky.rs`).

## 4. Wave 40 lanes

| Lane | Work | Files | Check |
|---|---|---|---|
| A. Poetry de-dupe | W1: drop app.js KeyP branch; make MP-drain `poetry` skip local-origin events | `web/app.js` | one `[P]` press → exactly one clip audible (voAudio only) |
| B. Local-mode UI images | W2: intercept `/assets/ui/` in the fetch bridge with a local RIM/TGA→PNG decoder (generalize `__i82LocalTgaPreview`); guard the 3 hardcoded HTML `.rim` refs | `web/app.js`, `web/index.html` | garage renders part thumbs + polaroid with no server; Options LEDs show or hide gracefully |
| C. Bus weight rule | W3: mirror server table in `normalizeWeightClass` + `weightClassRank` + `vehicleWeightClassInfo` | `web/garage.js` | bus room rule: bus chassis flagged NON-COMPLIANT client-side |
| D. Remote N2O | N1: rising-edge `no2_timer = max(timer, 5.0)`, no zeroing on falling edge | `crates/i82-sim/src/lib.rs` | replay test: flag on → timer ≥ 5.0, boost 5.0x branch active |
| E. P4 exactness | P4: tier-0 < 100 → whole table replaced by `[260; x4]` | `crates/i82-sim/src/vehicle.rs` | unit: cheliop1 (tier0 1.0) → 260 hp at every tier |
| F. Keybind text | W4: fix legend + Options keycap text (F5/B/Del scoreboard, F6 mode, F1/F2 cameras) | `web/index.html` | visual diff only |
| G. Music volume | W5: apply `shell.volMusic` when creating `musicAudio` | `web/app.js` | set slider 80% → reload → track plays at 0.8 |
| H. Radar panel rect | H1 remainder: panel `(0.0078W, 0.00625H, 0.1625W, 0.2167H)`, 4 px blips | `crates/i82-ui/src/lib.rs` | screenshot vs Wave 38 lane A check |
| I. KillFest Time column | H3 UI remainder: render `Time` header + `row.time_in_game` mm:ss for Kill Fest | `crates/i82-ui/src/lib.rs` | board shows Time; value monotonic |
| J. Water DLL consumer | R1: disassemble retail water update (search callers of the `Water_*` tables `0x1026df68`/`0x1026f97c` from Wave 36); record scroll-vs-bob truth in PHYSICS_RE.md, then align | none → `i82-client` after | DLL evidence note first; code second |
| K. Same-vehicle Add order | R3: one screenshot pass on brake+head+beam simultaneously; only touch code if artifacts visible | screenshots | visual only |

A–C are web-only and parallel-safe. D/E touch `i82-sim` (D lib.rs, E vehicle.rs — different regions, parallel-safe after Wave 39's vehicle.rs work settles). F/G are trivial web. H/I both touch `i82-ui/src/lib.rs` — run H first. J is a pure DLL-research lane (no code). K is a verification-only lane.
