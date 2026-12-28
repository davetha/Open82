# Parity audit, Wave 38: HUD geometry, garage VDF round-trip, physics edges

2026-12-28. Read-only; nothing was built, run or tested. Sources: full reads of `i82-ui/src/lib.rs` (3275 lines), `web/garage.js` (1363), `i82-formats/src/ascii/vdf.rs`, `i82-server/src/mp.rs` (validation), `i82-sim/src/vehicle.rs` (1807) and `world.rs` (1223), targeted reads of `i82-sim/src/lib.rs`, `modes.rs`, `pedestrian.rs`, `i82-render/src/model.rs`, `i82-client/src/lib.rs`; all 30 retail `.vdf` files parsed from `.game-data/i82/variant/`; `simtext.txt` extracted from `i82.zfs` with a Python ZFS+LZB reader; docs `UI_AND_MENUS_RE.md`, `PHYSICS_RE.md` §11, `GAME_FEATURES_RE.md`, `MENUS_AND_GARAGE_1TO1_RE.md`, Wave 36/37 reports. Known Wave 36/37 items and the pending Wave 38 implementation lanes (B1/B2 web fetch, M1-M6, V1/V2 hardpoints — note V1 hardpoint firing is already in the tree at `vehicle.rs:217-260` / `weapons.rs:729`) are **not** re-reported.

**C** = confirmed in code + primary data (retail files, DLL-derived docs). **I** = inferred. **NR** = not recovered.

## 0. Priority

| # | Gap | Sev | Label |
|---|---|---|---|
| H1 | Radar: fixed 152 px panel, wrong sweep speed, 7 px blips vs retail 104 px / 5 s/rev / 4 px | P2 | C |
| H2 | Gauges 168x54 px vs retail 90x44; no gear glyph at all | P2 | C |
| H3 | Scoreboard: Kill Fest missing retail `Time` column; Race shows columns simtext marks obsolete | P2 | C |
| G1 | Server VDF validation scans only the `Weapons` block: shield cap / no_shields / no_armor are dead letters | P2 | C |
| G2 | `max_weight_class` room rule never enforced server-side | P2 | C |
| P1 | Sim runs 80 Hz; retail tick is 40 Hz (`0x10054fe0`) | P2 | C both |
| P2 | No car-vs-car multi-pass overlap escalation (`j *= (iter+5)*0.2`, separation [1.0,1.6,2.9,4.7]) | P2 | C code, C DLL |
| H4 | No numeric ammo counts beside weapon rows | P3 | C vs doc |
| H5 | Threat lamp order heat/radar swapped vs retail x order | P3 | C |
| H6 | Reticle rect slightly small | P3 | C |
| H7 | `[M]` map lacks retail frame + off-map blip compression | P3 | C |
| H8 | Weapon rows cap 6 (retail variants reach 6; more constructible); no active-icon blink | P3 | I |
| G3 | Malformed custom `.vdf` passes room validation silently | P3 | C |
| G4 | `buildVdfText()` omits 7 fields every retail `.vdf` writes | P3 | C |
| G5 | Armor-under-Specials counts toward the 2-special cap (retail ships such files) | P3 | C |
| P3 | Blown-tire rolling drag 200x total vs retail 400x | P3 | C |
| P4 | Chassis with tier-0 power < 100: retail drops table to 260 hp default; port keeps tiny value | P3 | I |
| P5 | N2O multiplier: docs conflict (1.85x vs 5.0x→2.5x) | P3 | I |
| H9/H10, G6, P6 | Small items, see sections | P3 | I |

## 1. HUD & cockpit (`crates/i82-ui/src/lib.rs`, `i82-render/src/model.rs`, `i82-client/src/lib.rs`)

All coordinates below compare the port against the exact DLL draw-table in `docs/PHYSICS_RE.md` §11.2/§11.3 and `docs/UI_AND_MENUS_RE.md` §3 (640x480 base, scaled linearly by the DLL).

**H1. Radar geometry and sweep (P2, C).** `crates/i82-ui/src/lib.rs` ~14: `RADAR_DIAMETER_PX = 152.0`, panel at fixed `left: 10px, top: 8px`. Retail: rect `(5, 3, 104x104)` normalized `(0.0078, 0.00625, 0.1625W, 0.2167H)` — the port panel is ~46% too large at 640x480 and does not scale with the viewport. Blips are `7px` squares (10 targeted) vs retail `4x4 px`. Sweep rotates at `t_now * 2.4` rad/s (`update_driving_hud_images_and_radar`, ~2790) = 2.62 s/rev; the DLL spec is a 72x5-degree sweep at **5 s/rev** (1.257 rad/s). Blip layout itself is correct: heading-up rotation (`rel_right`/`rel_fwd` around player yaw, `lib.rs:2962-2975`), edge clamping to the disk, engine-off stealth filter `engine_running || !occupied` (`lib.rs:2923`, matches the manual's "turn your engine off to disappear from radar"). Fix: derive the panel rect from `(0.0078W, 0.00625H, 0.1625W, 0.2167H)`, 4 px blips, `2π/5` rad/s sweep.

**H2. Gauges and the missing gear glyph (P2, C).** Port dial boxes are 168x54 px with 20x24 digits at `left/right: 22.8%, bottom: 5.8%` (`tach_box`/`speed_box`, ~1780/1840). Retail: `(147, 407, 90x44)` tach, mirrored speedo at `(403, 407, 90x44)`, digits 16x16 at `x0+0.053W + i*0.025W`. The port is nearly double size and fixed-pixel. Worse, retail draws a **gear glyph at `x0 + 0.02375W` on the tach** — `HudSnapshot.gear` is produced by the sim (`lib.rs:3099`) but no HUD node ever reads it (`grep gear crates/i82-ui` = only test fixtures). Ranges are correct: arc clip `rpm/6000` and `mph/120`, speed digits clamp 999, 2-digit `RPM x100`, leading-zero suppression. Fix: resize to the retail rects and add the gear glyph (bitmap `zlogtfn` digit or text at the retail offset).

**H3. Scoreboard columns vs `simtext.txt` (P2, C).** Retail column headers extracted from `i82.zfs` `simtext.txt`: `Player` #8, `Vehicle` #68, `Cash` #69 (scored), `Kills` #70 (scored/killfest/CTT), `Deaths` #71 (scored/killfest), `Laps` #72 **obsolete**, `Last Lap` #74 **obsolete**, `Score` #75 (hot potato/CTT), `Wins` #76, `Losses` #77, `Catches` #78, `Saves` #79, `Time` #87 ("Time in game score column header **(kill feast game)**"), `Carries` #88 (hot potato), `Ping` #95. Against `format_scoreboard` (`i82-ui/src/lib.rs` ~880):
- Kill Fest shows `Kills | Deaths | Ping` — **missing the retail `Time` (time in game) column**.
- Race shows `Laps | Last Lap` — both strings are marked *obsolete* in retail; what retail's race board shows is **NR** (likely time-based). The port's columns are certainly not retail.
- CTT order is `Score | Catches | Saves | Kills`; retail header numbering implies `Score | Kills | Catches | Saves` (I, minor).
- Hot Potato `Score | Wins | Losses | Carries` and Scored `Cash | Kills | Deaths` match exactly (C). Ping present everywhere (C).

**H4. No numeric ammo counts (P3, C vs doc).** `UI_AND_MENUS_RE.md` §3.3: each weapon row has a "numeric ammo count and reload bar". The port renders only the green ammo *fraction* bar; `WeaponLabel` is force-hidden when icon art loads (`~2340`, "retail 2D weapon rows show icons only") and no numeric text node exists. Fix: small right-aligned ammo number per row (suppress when `max_ammo == 0`).

**H5. Threat lamp order (P3, C).** Retail right-side lamps, left-to-right: `acid/fire/radar/heat` at x = 501/535/569/603 (`PHYSICS_RE.md` §11.2). Port `threat_icons` array is `[acid, fire, heat, radar]` (`load_for_level`, ~290) with threats `[oil, fire, ir_lock, radar_lock]` — the last two icons are swapped on screen. Semantics are right (IR→heat lamp, radar→radar lamp); positions are not. Fix: swap the array order.

**H6. Reticle rect (P3, C).** Port `left: 47.2%, top: 46%, w: 5.6%, h: 7.8%`; retail `(0.469, 0.4585, 0.062W, 0.083H)`. The reticle is ~10% too small and 0.15% off vertically.

**H7. `[M]` map overlay (P3, C).** Retail: total overlay `0.80W x 0.633H` (512x304) with the 256x256 map in a 16 px border frame; blips outside the map are **compressed asymptotically** into a 13x13 px margin (`m*d/(d+m)`) while shrinking blip scale (`PHYSICS_RE.md` §11.3). Port: bare 256x256 panel at `left: 172px, top: 10px` with hard clamping (`(u*256-3.5).clamp(2, 247)`) and no frame. Off-map blips therefore pile on the edge instead of stacking in the margin band. `world_to_radar_uv` (`world.rs` ~1150) matches the DLL world→map math (`(x/4096)*ws - off` ≡ `(x - off*4096/ws)*(ws/4096)`) but hard-codes a 256 px output and a Z flip; retail derives map size from the `.map` file (I: if any `.map` has `map_size != 256`, blips misplace).

**H8. Weapon row capacity and blink (P3, I).** `MAX_WEAPON_ROWS = 6`. A loadout is `Front (multiple) + Bumper + Top + Top_Turret + Back1 + Back2 + Dropper1 + Dropper2`; retail variant `vaOer995.vdf` carries exactly 6 guns, and a garage build (3 front MGs + 2 top + droppers) can exceed 6 — rows silently truncate. Retail also blinks the active weapon icon at 0.10 s period with a `1 - exp(-10t)` fade (`PHYSICS_RE.md` §11.2); the port's active dot is static. Whether 1999 shows >6 rows is NR; cap 8 or make rows dynamic.

**H9. `[Delete]` scoreboard binding (P3, I).** `GAME_FEATURES_RE.md` §1 lists `[F1]/[B]/[Delete]` for the scoreboard; `i82-client/src/lib.rs:1721` binds only F5/KeyB (F5 not in the retail doc, Delete missing; F1 is the retail Interior-camera key per `PHYSICS_RE.md` §11.1, so the doc's F1 entry is likely stale). Add Delete; drop or keep F5 deliberately.

**H10. NR retail cues.** Radar world range (port picks 260.0 m, `lib.rs:2920`); retail radar range and zoom behavior NR. Skid lamp retail cue NR (port replaces the MPH caption with `SKID` text). Trout badge position NR. `hot_potato_timer_color` (green >= 20 s / yellow 10-20 / flash < 10) cites DLL `0x100888ab` — not re-verified this wave. Shield-row placement (18%, 4%) matches the DLL note.

**Verified correct (spot-checked against the DLL table):** two-zone condition bar `(74,455,492x20)` → left 11.56% / width 76.88% / internal 30% yellow + armor 70% green; lock box 140→48 px convergence with `lockgraf`/`t_rect3` 4-corner brackets, shielded-target `targshld.tga` overlay; weapon/special icon atlas slices (wpnicon1/2, shldicon 2x8 + 7 shield icons); trout/potato carrier blip re-tinting; target overhead 76x9 ≈ retail 72x8; cockpit compositors `G_weapons`/`G_Radar` and `H_VPIT` LOD gating in `model.rs`; Interior mode hiding all `HudCockpitDuplicate` 2D panels (Wave 33A, test-covered).

## 2. Garage Tetris & Variant `.vdf` round-trip (`web/garage.js`, `i82-formats::ascii::vdf`, `i82-server::mp`)

Round-trip shape verified against all 30 retail files in `.game-data/i82/variant/` (parsed with Python; CR line endings, tab indentation confirmed).

**Verified correct (C):**
- Mount vocabulary of `canonicalSpaceToVdfMount` is exactly retail's: every mount header across the 30 files ∈ {`Bumper`, `Front`, `Dropper1`, `Dropper2`, `Top`, `Top_Turret`, `Back1`, `Back2`, `IntSpace1..3`}; specials in RoofSpace are written as `Top`, shields use raw space names (`IntSpace3`, `Front`, `Back2`) — the port matches, including Armor-on-roof → `Top` (`vaL_X999`).
- X/Y are space-local cell coordinates in retail (e.g. `Front X=2 Y=1` for the second LMG slot) — the port's placement coords are the same system.
- `Cost = N.00` format, integer `Weight`, CRLF + tab byte shape, `Paint` line only when set, empty `Shields { }` block emitted (`vaMAm998` does the same), `parse_vdf` preserves unknown per-item and per-vehicle fields (`extra_fields`), `Index`/`Stock_Index` parse into options.
- Armor math: retail `vaL_X999` Armor = 18500 = colightn 12500 + 4x1500; the port adds `wp.armor_points` (1500/plate, `vehicle.rs` `bonus_armor += 1500.0`) on top of `vdf.armor` — identical.
- Garage limits match the server: 1 non-armor shield, 2 specials (`canPlace` in garage.js ↔ `validate_custom_vdf_for_room`).
- `build_loadout` (`weapons.rs:364`): Weapons/Specials/Shields routed by block, `Armor`-under-Specials skipped (Wave 37 W3), starter kit only when empty, contact bonus 25%.
- MP path: join/launch validates `custom_vdf`, sanitizes (>8192 bytes or empty dropped), dedups unchanged VDFs out of the 20 Hz `PeerState` broadcast (N4), clients call `set_remote_custom_vdf` → `build_loadout` per peer.

**G1. Shield rules scan the wrong block (P2, C).** `mp.rs` `validate_custom_vdf_for_room` (~540): `shield_count`, `no_shields` and `no_armor` all iterate `def.weapons` only. But both the port garage (`buildVdfText` puts item_type 2 in `Shields {}`) and every retail file put shields/armor in the `Shields` block → `def.shields`, which is never read. The 1-shield cap and both restrict flags are therefore unenforceable against garage output; only a hand-written VDF that misplaces shields into `Weapons` is caught. Fix: scan `def.shields` (and `def.specials` for `no_armor`) as well; keep the `Weapons` scan for legacy shapes.

**G2. `max_weight_class` never enforced server-side (P2, C).** The field exists on `RoomState` and reaches the client (`setRoomRules` → chassis-class check in `validateRoomRules`), but `validate_custom_vdf_for_room` never references it. A modified client joins with any class. Retail's editgame offers max `$` and max weight; whether retail's limit is class-based or literal pounds is NR. Fix at minimum: classify `def.chassis` against the room's max class server-side.

**G3. Parse failure passes validation (P3, C).** `let Ok(def) = parse_vdf(raw) else { return Ok(()) }` — a corrupt VDF is accepted, then equips as an empty loadout client-side (starter kit). Violates the fail-loud rule; return the parse error instead.

**G4. `buildVdfText()` omits 7 always-present fields (P3, C).** Every one of the 30 retail files writes `TopSpeed = 0`, `ZeroToSixty = 0.00`, `Turn = 0`, `Lateral = 0.00`, `Stop = 0`, `Index = N`, `Stock_Index = N` between `Armor`/`Paint` and the blocks. The port writes none. `parse_vdf` tolerates the absence and retail values are zeros, but the export is not byte-faithful and a retail-format consumer may expect them. Fix: emit the five zero stats plus best-effort `Index`/`Stock_Index`.

**G5. Armor-in-Specials counts toward the 2-special cap (P3, C).** `special_count = def.specials.len() + …` counts `Armor` entries placed under `Specials` — exactly what 29 campaign/egg VDFs do (Wave 36 W3). A retail-shaped VDF with 2 real specials + Armor is rejected where retail accepts it. Skip `Armor` (and non-special-class names) in that count.

**G6. Retail `Weight` is internally inconsistent (P3, I).** Some shipped files write chassis-only weight (`vaL_X999` colightn 3500), others chassis + exact part-weight sum (`vaLup999`: 3420 + LMG 600x2 + radar missile 3800 + radar shield 2000 = 10420, exact; `vaSny999` matches with the `Electro_Shielding` weight *not* counted). The port always writes chassis + parts — defensible; no action, documented for the record.

Checked, no action: `muzzle_local_for_mount` prefix map covers every vdf mount name except `Bumper` (falls to `gnt`; contact weapons never fire, so harmless, P3-I if hardpoints ever matter for bumpers); Tetris bitmask encoding `31 - (row*width+col)` matches the `cft*.def` spec; internal-upgrade slot reservation (10 cells, bottom-up lock fill, placement eviction on upgrade) is self-consistent; restrict-flag substring lists are identical between garage.js and mp.rs (both name-based; retail's actual restriction categories NR).

## 3. Physics edge cases (`vehicle.rs`, `world.rs`, `lib.rs`, `modes.rs`)

**P1. Tick rate (P2, C both).** `FIXED_DT = 1.0/80.0` (`lib.rs:31`) vs retail `dt = 1.0/40.0` (`0x10054fe0`, `PHYSICS_RE.md` §1). All force formulas are dt-invariant, but integration accuracy, `v_comp` clamp (±12 m/s), skid-latch timing and collision resolution cadence differ from retail at 2x rate. Halving to 40 Hz (or running two 80 Hz substeps per retail tick with retail-matched accumulator) is the 1:1 move; flag for measurement before changing since WASM stability may depend on it.

**P2. No multi-pass overlap escalation (P2, C code / C DLL).** `resolve_vehicle_pair` runs one SAT resolution per pair per tick (`lib.rs:2398-2406`). Retail escalates persistent overlap: `j *= (iter+5)*0.2` plus separating velocity `normalize(posA-posB)` of `[1.0, 1.6, 2.9, 4.7]` m/s per iteration (`0x101d0d35..0x101d0f63`, `PHYSICS_RE.md` §10.3). Without it, two cars locked in prolonged contact (head-on pushing, T-bone wedges) rely on positional correction alone and can jitter or sink into each other. Fix: iterate the pair 4x when still overlapping, applying the escalation table.

**P3. Blown-tire rolling drag (P3, C).** Retail rolling resistance is `rr * 20 * v`, **x400 total** (mult 20) when a wheel is blown (`PHYSICS_RE.md` §8.3: `wheel_drag_scale 20.0`, "*400.0 when the wheel is blown"). `step_vehicle` (`vehicle.rs` ~1660) uses `water_or_blown_mul = 10` for blown → x200 total, half retail. Submerged x20 (x400) is correct.

**P4. Low-power chassis fallback (P3, I).** Retail discards the `engine_power` table unless tier-0 >= 100 (`0x1005e58d`), falling back to `[260; x4]` — so `aaebnkr1/chelicop1/cheliufo.cdf` (power 1.0) run 260 hp in retail. The port keeps the tiny table (`pick_tier(...).max(80.0)`). Only matters if bunker/heli chassis become drivable; align for safety.

**P5. N2O multiplier conflict (P3, I).** `vehicle.rs` ~1180 cites exact DLL `0x1007cfe7..0x1007d05d` for **5.0x for 5 s tapering to 2.5x** over the final 2 s; `GAME_FEATURES_RE.md` says **1.85x boost**. One is stale; verify against the DLL before trusting either (the offset-cited constant is more likely right).

**P6. Overturned gate (P3, I).** Wave 37 defined overturned as `up.y < 0`; the port adds `&& speed_mps < 4.0` (`vehicle.rs` ~977), so a fast-rolling car is never "overturned" for the bot 4.5 s self-right and ped flip paths. Retail speed condition NR.

**Edge-case sweep, no bugs found (C unless noted):**
- **Narrow bridges/ramps**: `sample_ground` adopts driveable mesh-floor triangles up to the retail 1.5 m step-up clearance (`0x100e1550`); ramp lips guarded against 1-tick v_comp spikes (`prev_wheel_on_prop`); slope cutoff is the exact `7.4626865` constant, applied to longitudinal traction only, with the documented deliberate `max(0.35)` override on driveable props (38-45 deg retail ramps) — deviation is commented and intentional.
- **Tunnel ceilings**: the port never collides with ceilings (floor-tris only adopted downward, wall-tris near-vertical) — retail's `TerrainAndSurfaceHeight` is likewise a downward vertical ray only, so this matches; SuCCLeR jumps through overhangs behave as retail (I).
- **Water**: submerged wheels apply x20 rolling drag (x400 total, exact), fire extinguishes on submersion; no buoyancy/drown — retail water-death behavior NR. Spawn-in-water guard exists (`lib.rs:3899`).
- **Vehicle-vs-vehicle**: e=0.60, damage `5*v*(v-20)` zero below 20 m/s capped at 60, mass-ratio split, front-bumper 0.2x/3.0x at cos 33.7 deg, 1.48 m lever arm — all exact (`PHYSICS_RE.md` §10.3).
- **Static walls**: `j = -1.20*into` (e=0.2), 8-corner spring `k=1.22*19.6*m`, deep-pen 2.0 m reflection with 0.2 restitution, underbody corners only when wrecked, collision speed cap 0.8x prev — exact.
- **Inertia tensors** dyn (m/3 rows) / col (6x, 2x, 6x), 5 rad/s angular cap, two-pass midpoint integration, AI anti-roll `r.y = 0`, player yaw stabilizer (speed > 8.1, all-4 skid latch) — exact per §9.
- **Fall damage**: fatal > 30 m, `(closing-20)*closing*5`, inverted-impact term, `(dmg-3000)*0.015%` suspension roll — exact per §10.2 notes.
- **Steering**: 2.0/s ramp + 0.3 kick, 4.0/s return, quadratic curve, `0.0217` speed falloff to 0.1 floor, engine-off x0.2, blown-tire pull — matches §7 (the port's 0.05 raw threshold vs retail 0.75 gate is behaviorally identical for digital keys since the ramp target clamps at `raw`).
- **Drive train**: gear ratios 2.60/2.52/1.88/1.46/1.00 x diff, power curve with reverse quadratic and burnout cubic, gear mult 4/10/8/2, zero engine braking (`1.28e8`), rpm smoothing 4*dt from idle 1050, reverse hysteresis 4.0/0.8 — exact.
- **Damage system**: armor-first absorption, 40x2.5% internal buckets with 25% roll, discrete ENGINE/BRAKES/TRANSMIS tables, fire 900/s x mult (0.2/0.4/1.0), Fire-X 0.5 s countdown — exact.
- **Bots**: stuck 1.35 s → 1.15 s reverse, overturned self-right at 4.5 s, `.aim` corridor following with 0.5 s re-path (`modes.rs:1044`); navmesh absence clears paths gracefully (B2 fetch fix pending per Wave 38 lane A).
- **World**: 32..4064 position clamp (retail boundary behavior NR), switch 2.0 m facing > 0.5 (S1 exact), gate open at 0.85/s with collider deactivation at 0.65 progress (retail gate speeds NR).

## 4. Wave 39 lanes

| Lane | Work | Files | Check |
|---|---|---|---|
| A. HUD geometry | H1, H2, H5, H6 (+ gear glyph, numeric ammo H4) | `crates/i82-ui/src/lib.rs` | unit: panel rect == (0.0078, 0.00625, 0.1625, 0.2167) at 640x480; sweep rate π*2/5; gear node exists and binds `snap.gear`; screenshot vs `shots/ref/hud_spritesheet.png` |
| B. Scoreboard | H3 (KillFest `Time`, race decision, CTT order) | `i82-ui/src/lib.rs`, `i82-sim/src/lib.rs` (row `time_in_game`), client plumbing | unit: KillFest board contains `Time` header; row seconds monotonic |
| C. Server VDF rules | G1, G2, G3, G5 | `crates/i82-server/src/mp.rs` | unit: Shields-block Heat Shielding x2 rejected; no_armor catches Shields-block Armor; malformed vdf → Err; max_weight_class enforced; Armor-in-Specials not counted |
| D. Export parity | G4 (+ G6 note) | `web/garage.js` | unit: `buildVdfText()` contains all 17 retail field keys; diff against `vaMAm998.vdf` shape |
| E. Pair physics | P2, P3, P1 (measure first) | `crates/i82-sim/src/vehicle.rs`, `lib.rs` | unit: wedged pair separates ≥1.0 m/s on iter 0; blown wheel stops ~2x sooner at speed |
| F. Verify N2O | P5 (DLL read only) | none | record which multiplier `0x1007cfe7` supports in PHYSICS_RE.md |

A and B both touch `i82-ui/src/lib.rs`; run A first. C and D are independent of the UI. E is independent but touches `vehicle.rs` — land after Wave 38's hardpoint/entry work merges. F is a 30-minute DLL lookup with no code change.
