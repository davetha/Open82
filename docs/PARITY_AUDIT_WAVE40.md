# Parity audit, Wave 40: water/surface DLL research, unused-asset inventory, mode edge cases

2026-12-28. Read-only audit; nothing was built, run, or modified except this file. Sources: **fresh byte-level disassembly of `.game-data/re/i82sim.unpacked.dll`** (PE base `0x10000000`; section table parsed in this session; `objdump -M intel` on the raw bytes at every cited VA), **full 4,141-entry VFS inventory** of `i82.zfs` / `wav.zfs` / `tga.zfs` / `bmp.zfs` / `mrm.zfs` / `Data/Shell/ui565.zfs` (via the prebuilt `target/debug/i82-inspect list` binary — no build was run) cross-diffed against (a) every asset-name string in all 1,547 `i82.zfs` entries and (b) every literal asset name in `crates/**` + `web/**`, full reads of `i82-sim/src/{modes,pedestrian}.rs`, targeted reads of `i82-sim/src/{lib,vehicle,world,weapons}.rs`, `readme.txt`, `Manual.PDF`, `Quick Reference Card.pdf`, and prior waves 30–39. Labels: **C** = byte/file-verified this session, **I** = inferred, **NR** = not recovered.

## Executive summary

| ID | Finding | Severity | Status |
|----|---------|----------|--------|
| O1 | Wave 38/39's DLL overlap-escalation reading is **wrong in one half**: the `[1.0,1.6,2.9,4.7]` m/s table is indexed by an argument that **every** static call site passes as `0` — the ladder's upper rungs are unreachable through any decoded path; the real escalation lives in (a) a per-contact stack-local `×3.0 / ×0.2` pair and (b) a pair-resident multiplier that only grows when `iter > 0` | **High** (port over-implements retail) | C (bytes) / I (conclusion) |
| W1 | `Water_Tidal_Rate` / `Water_Anim_Rate` parse into the environment object (fields `+0x30` / `+0x38`) and the global script-variable namespace `0x1026f634`; the **runtime consumer of those floats is still NR**, but the water-surface wave-update object (`0x100cc2b0`) and the wave-height query (`0x100de4c0`, 24 callers) are now mapped | Research | C parse / NR consumer |
| W2 | **No retail drowning/sinking/vehicle-damage-in-deep-water evidence exists anywhere**: zero `drown|buoy|sink|underwater` strings in `i82sim.dll`, zero matches in `Manual.PDF` / `Quick Reference Card.pdf`; peds and (implicitly) cars float on the water plane | Closes R1-adjacent question | C (absence) / I (float) |
| O2 | The retail "overturned" speed gate (`P6`, carried since Wave 38) remains **NR**, but the `isFlipped` FSM condition name (plus `isVehicleUsable/isVehicleDrivable/isGroovesFault`, …) is now byte-confirmed as an AI-scripting condition table in the DLL; shipped `ais*.cfg` scripts never reference it | Research | C name / NR gate |
| A1 | **11 WAVs that `i82sim.dll` itself references do not exist in any retail archive** (`brakdmg/engndmg/suspdmg/trnsdmg/regencar/regenped/ppushcar/picewalk/pmetwalk/whmgun/wvulcan.wav`) — and the port's code references 11 of the same names, so those sounds are dead in both | Medium (audio fidelity) | C |
| A2 | ~180 TGA / ~200 BMP / ~275 RIM / 16 SBX / 80 WAV originals are referenced by **no data file and no code**. Top visual candidates: 8-frame `xplna01-08.tga` explosion billboard animation, `xblastsph.sbx`/`xfirsph1.sbx` explosion & fire spheres, `tfx_spry/tfx_watr/wfx_wake` water spray, `pfx_acid/pfx_boil/pfx_dirt` particle sprites, `tfx_dirt/gras/snow` per-surface tire FX | High-value for Wave 41 VFX lanes | C |
| M1 | Hot Potato fallback hands the potato to **parked, unoccupied cars** — directly contradicting the round-robin rule the code itself cites (DLL `0x10044eb0`, "never parked empty cars") | Medium | C (code) / I (retail) |
| M2 | Scored-mode cash values (`(armor+internal)*0.14` clamp `[1500,9500]`, friendly-fire −2500) have **no DLL backing**: `0.14` and `9500.0f` appear nowhere in `.text`; `2500.0f` at `0x10068470` is the car-death blast damage, not a Scored penalty | Medium | C (absence) |
| M3 | No spawn invulnerability / spawn-kill protection exists in `i82-sim` (grep: zero hits); retail evidence NR | Research | C (port) / NR (retail) |

---

## 1. DLL water & surface physics (Wave 39 R1 carry-over + drowning)

### W1.1 Parse path — fully recovered this session (C)

Both water params are **map/environment keywords**, not physics globals. Two token tables in `.data`:

- **Level/world table** (entries `{char* name; u8 id; 0}` stride 12): `…Light_X(0x86) … Water_Level=0x8c, Water_Alpha=0x8d, Water_Tidal_Rate=0x8f, Water_Anim_Rate=0x90, Water_File=0x91, Audio_Data=0x93, Sky=0x92, Terrain_File=0x94…`, table start `0x1026de78`, 35 entries.
- **Environment table** (`0x1026f8f8`, 57 entries): `…Underground_Light_* (0x1f–0x23), Reflection_Map(0x24)…, Water_Level=0x28, Water_Alpha=0x29, Water_Tidal_Rate=0x2a, Water_Anim_Rate=0x2b, Water_File=0x2c, Sky(0x2d), Sky_Texture(0x2e)… Weather_* (0x37–0x3b)… Music_Track=0x3e…` — this is the table Wave 36 called "`0x1026df68` / `0x1026f97c`"; those two addresses are actually the **pointer cells** for `Water_Tidal_Rate` inside these tables (the string VAs `0x1026e44c–0x1026e488` are pointed at by the cells, and there are **zero direct code xrefs** to any `Water_*` string or table base — dispatch is table-indexed).

**Dispatch (C, byte-verified):** the environment parser switch at `0x100d390c` does `sub eax,0x28; cmp eax,0x29; ja default; jmp [sel*4+0x100d6ccc]` with selector bytes at `0x100d6ce4`. Handlers:

| Token | Handler | Behavior |
|---|---|---|
| `Water_Level` (0x28) | `0x100d3b48` | stores into env-object field `+0x28` (via the `0x1026f634` namespace setter `0x10157f30`) |
| `Water_Alpha` (0x29) | `0x100d3b68` | env `+0x2c` (slot `0x10270078`) |
| `Water_Tidal_Rate` (0x2a) | `0x100d3b85` | env `+0x30`; handler is **byte-identical** to Anim's |
| `Water_Anim_Rate` (0x2b) | `0x100d3ba2` | env `+0x38`; same slot `0x1026f634` |
| `Water_File` (0x2c) | `0x100d3937` | shared quoted-string reader |

Setter `0x10157f30` = skip-whitespace → read token → `0x1020ef20(name, namespace, value)` — i.e. both rates are **also defined as global script variables** in namespace object `0x1026f634`. A second parser (`0x100b3230`, the `.env`/binary-environment reader) writes the same fields of the env object (`+0x28` level, `+0x2c` alpha, `+0x30` tidal, `+0x34` via namespace `0x1026f630`, `+0x38` anim) and parks the env-object pointer in `ds:0x102e0e68`.

### W1.2 Runtime consumer — still NR, but the neighborhood is mapped

- The **water-surface update** is the thiscall at **`0x100cc2b0`** (called from `0x100cb0df`, `0x100cc61c`): it grabs the env object into `this+0x170` when `this+0x24c >= 0.0f`, integrates `this+0x17c` toward `+0x178`, flags `+0x180` when `+0x174 − target` crosses 0, computes surface heights into `+0x204` / `+0x44` from `+0x210` / `+0x230`, and calls **`0x100de4c0`** (result → `+0x174`).
- **`0x100de4c0`** is the *surface normal/height query*: if the water/terrain controller at `ds:0x102ee554` is live it delegates to `0x100e7d60`, else it returns normal `(0,1,0)` and height `0x10230278 (=0.0f)`. **24 internal callers** — this is how vehicles and objects sample ground-vs-water height (implicit "everything rides the plane").
- What is **still NR**: the exact function that reads env `+0x30` (tidal) / `+0x38` (anim) floats and converts them into UV scroll / vertex bob. Field-level grep for `[x+0x170]` derefs (239 hits — it is a common "env pointer" field on many classes) did not isolate a water-specific read of `+0x30/+0x38`. **All shipped maps have tidal 0.00** (Wave 36), so the practical surface area is `Water_Anim_Rate` only — matching the port's anim-driven bob is still a guess (I), and the Wave 36 note "the port's bob driven by anim rate is probably wrong" remains unresolved.

### W1.3 Drowning / sinking / deep-water damage — no such system found (C absence)

- `strings` over the whole DLL: **zero** hits for `drown|buoy|sink|underwater|submerge` (the only water-adjacent runtime strings are `Water_File/Level/Alpha/Tidal_Rate/Anim_Rate` and the graphics-option dumper format `WaterReflections %i%s` at `0x1026d3a8`, whose sole xref `0x10071b9e` is the options printer).
- `Manual.PDF` and `Quick Reference Card.pdf`: zero mechanics matches (one decorative "power of water from the cave roof").
- The sim-side damage hooks the port already has (`900*dt` fire, `dmg_per_sec*0.25*dt` surface) cite Wave 33-era offsets; nothing in this session contradicts them, but no retail deep-water damage code was recovered either.
- **Conclusion (I):** retail water is a *plane you drive/swim on*, not a volume you die in — consistent with underwater driving on the riverbed maps (m02/m04/m09, Wave 16) and with `0x100de4c0` returning a single height for everything. Peds already swim in the port (`pedestrian.rs`: swim plane `water_level − 1.10`, hard-coded; no drowning). **No port change indicated; close the drowning question as "retail has none."** (I, backed by C absence-evidence.)

---

## 2. Car-overlap escalation — the Wave 38/39 reading needs a correction (O1)

All byte-verified this session (C):

- Pair resolver = thiscall **`0x101cfb00`** (pair object in `ecx`; `[ebp+0x8]` = escalation index). Guard chain at `0x101d0d5a..0x101d0e25`: both bodies alive (`[+4]`/`[+8]` non-null, both `body->0x68` non-null, both vtable+0 "alive" calls return nonzero, both `byte [+0x21] == 0`).
- On success: `pair->x1c->x28 *= (iter + 5.0f) * 0.2f` (`0x101d0d38..0x101d0d53`; consts `0x10234dd8 = 5.0`, `0x10234de8 = 0.2`), then separation velocity `normalize(posA − posB) * table[iter]` applied to the pair, **table `0x1027a580 = [1.0, 1.6, 2.9, 4.7]` m/s** (floats re-read this session, exact).
- **The ladder index is pinned at 0.** All **12 static call sites** of `0x101cfb00` pass `push 0x0` — except the sweep `0x101d1f00`, which forwards *its own* argument to every pair in the pair array (`[ecx+0x640]` count). The sweep's two callers (`0x101d584e`, `0x101d604e`) pass `0` and `[ebp-0x8]`, and `[ebp-0x8]` is **set to 0** at `0x101d5853` and never incremented anywhere in the physics-step region (byte search for `83 45 f8 xx` / `ff 45 f8` / `cmp/mov [ebp-0x8],4` over `0x101d5000..0x101d6400`: zero hits). The outer sweep loop re-runs *within one physics step* while contacts remain (per-slot contact counts at `0x103bced8`, slot counter `0x103bd524` wrapping **modulo 2**), calling `sweep([ebp-0x8]=0)` each time.
- Separately, a **per-contact escalation exists inside the resolver**: when the separating velocity along the contact normal exceeds the threshold at `0x10234de4`, `[ebp-0xc] *= 0.2` and `[ebp-0x8-local] *= 3.0` (`0x101d0389..0x101d03a1`, flag `byte[ebp-0x28]=1`), accumulating across contacts within one call.
- The pair-resident multiplier `x1c->x28` is initialized to `1.0f` at four sites (`0x100b45c8`, `0x1013d91b`, `0x1013debb`, `0x10179122`) — with `iter` always 0 the update multiplies by `(0+5)*0.2 = 1.0`, i.e. **it never grows through any decoded path**.

**Conclusion (I, from C bytes):** the reachable retail behavior is *constant* 1.0 m/s separation per resolve pass (plus the ×0.2/×3.0 per-contact modulation and repeated re-sweeps until the contact count clears) — the `[1.6, 2.9, 4.7]` rungs are dead code for the car-vs-car path. Wave 39 landed a port-side 4-pass per-tick escalation `[1.0,1.6,2.9,4.7]`, which likely **over-separates** compared to retail. Wave 41 should either simplify the port to `1.0 m/s × repeated-sweep-until-clear` (with the ×3.0 contact escalation if depth persists) or keep the ladder only if a dynamically-computed `iter > 0` shows up in regions of `0x101d5000..0x101d6058` that linear disassembly could not fully align — caveat flagged, confidence medium-high.

### P6 carry-over: overturned / self-right gate — still NR, one new fact

- `vehicle.rs:1002` still gates `overturned = up.y < 0 && speed < 4.0` (the 4.0 is a port addition; unchanged since Wave 39).
- New (C): the DLL contains an **FSM condition-name table** at `0x10241238..`: `sit, attack, behave, null, enterVehicle, timeToPoint, canSee, allEnemyDead, allBlgDead, controlDone, camIsArrived, isInVehicle, isFlipped, isVehicleUsable, isVehicleDrivable, isGroovesFault, isAtFollow, isCBEmpty, isOpen, isKeypress, isAirborne, isAttacked, isWithinEnemy, isWithinSqNav, isWithinNav, isEqualId, isArrived, timeLesser, timeGreater, isLit, isDead, isRammed, ammoLesser, hpLesser, isPotato, isShot, isNearestRegen, isWithin, test, isLesser, isGreater, isEqual, false, true` — retail bot logic can query **`isFlipped`**. The shipped `ais*.cfg` scripts never use it (grep: zero hits), and the condition evaluator itself is string/table-dispatched with no static xrefs (same tokenizer pattern as the env parser), so the flip predicate's speed gate is **NR**.
- The bot "4.5 s self-right" timer in the port (`lib.rs:2298`) remains **port-invented** — note the DLL's real 4.5 s constant (Wave 33) belongs to the *oil-patch wheel timer* (`0x100616ce`), not self-righting. Retail self-righting evidence: player X-key gyro flip (readme/manual), ped push flip, and an AI **recovery-action** logger string `At marker 0x%02x, recovery action %d` (`0x1027aef8`, no static xref). **Wave 41 lane: hunt the FSM condition evaluator via the `isFlipped` string-block tokenizer to recover the actual predicate.**

---

## 3. Unused original 1999 asset audit (A1/A2) — C

Method (C): full archive listing (4,141 entries) → for each of `.sbx/.tga/.wav/.bmp/.rim/.mrm`, subtract (a) every same-extension name found as a substring in **any** of the 1,547 `i82.zfs` entries' bytes (catches CDF/VDF/WDF/MSA/aim/def/STF data-file references, e.g. per-chassis `w<name>.sbx` wheel models come from `Wheels { w<name>.six }` in the CDFs), and (b) every literal name in `crates/**` + `web/**`. What remains is genuinely unreferenced by retail data *and* the port.

### A1. Sounds the retail sim itself references but that ship in NO archive (C)

`i82sim.dll` string table contains: `brakdmg.wav, engndmg.wav, suspdmg.wav, trnsdmg.wav, regencar.wav, regenped.wav, ppushcar.wav` (plus `picewalk.wav, pmetwalk.wav, whmgun.wav, wvulcan.wav` cited by the port). **None of the 11 exist in `wav.zfs` (141 wavs), `i82.zfs`, `bmp/tga/mrm.zfs`, or loose `Data/VO/`** — retail's Miles Sound System would have silently failed on all of them. The port's code references 11 of the same names → those events are silent in both. Closest real retail assets to re-point at (all present, currently unused): `regen.wav` (regen), `phitvehi.wav` (ped hit by vehicle), `rockhit.wav`, `ricochet.wav`. `picewalk/pmetwalk` have real per-surface ped-walk siblings already used (`pcon/pdir/pmud/psan/psno/pwatwalk.wav`) — `pice/pmet` simply don't exist in retail (ice/metal ped-walk never shipped).

### A2. Highest-impact originals sitting unused (all C: present in archives, zero data-file and zero code references)

**Visual — VFX (top picks for Wave 41):**

| Asset | Size | What it almost certainly is |
|---|---|---|
| `xplna01.tga … xplna08.tga` | 4,140 B ×8 | 8-frame **explosion billboard animation** (the port currently explodes with `exbd_cld/exbd_fbl.sbx` + ad-hoc quads) |
| `xblastsph.sbx` | 3,300-ish B | **explosion sphere mesh** |
| `xfirsph1.sbx` | similar | **fire sphere mesh** (vehicle fire ball) |
| `tfx_spry.tga` / `tfx_watr.tga` / `wfx_wake.tga` | 4,140 / 16,428 / 16,428 B | water spray / wake sprites (same 16,428 B footprint as the already-loaded `pfx_wtrail.tga`) |
| `pfx_acid.tga`, `pfx_boil.tga`, `pfx_dirt.tga`, `pfx_drop.tga`, `pfx_leaf.tga` | 19,672 / 6,666 / 12,332 / 1,068 / 4,140 B | particle sprites; **`pfx_acid` is the original acid-weapon spray** (port currently renders acid with cockpit lamp + `pvpgacid.bmp` only) |
| `tfx_dirt/gras/snow.tga` | 4,140 B each | **per-surface tire throw-off FX** (dirt/grass/snow roost behind wheels) |
| `wfx_bul1.tga`, `wfx_burn.tga`, `wfx_rain.tga` | 300 / 4,140 / 4,140 B | bullet impact flash, burn decal, rain streak |
| `tfx_havk.tga`, `tfx_mgma.tga`, `tfx_ldrt.tga`, `tfx_oil.tga`(used) family | ~3–4 KB | per-weapon/ground-decal tint sprites |
| `skid1.tga` | 1,068 B | **skid/tire mark sprite** — the port's `skidding` flag (snapshot `lib.rs:118`) is consumed by nothing visual; retail's tire-mark decal sprite is sitting right there |

**Visual — models:** `anim-gmortar.sbx` (animated mortar), `grlirmis.sbx` / `grradmis.sbx` (guided/radar missile projectiles — port uses `missile1.sbx`/`mfrocket.sbx` for everything), `ped_arm1.sbx` (ped arm/weapon model), `l_vshtta.sbx` / `r_vshtta.sbx` (shield-hit taunt anims L/R), `ref-road.sbx`, map props `a_49tnst/a_bmdno1/a_can1/a_frzro1/a_mlstrt/a_swsts1.sbx`, `sd16txc00.sbx`.

**Shell/UI:** 275 unused `.rim` — mostly **cockpit interior art per vehicle class** (`cftsml01-03`, `cftmed01-04`, `cftlrg01-04`, `cftint00-04`, `cftbik01-02` = bike cockpits!) plus `bussnap/camsnap` snapshots and button states (`bbut0a*`, `box0*`). 203 unused `.bmp` — `grdf*` (×16, likely Grizzly fan-decal set), vehicle snapshot cards (`del0/chp0/cly0/cop0/cus0/…` pairs), `t14t/tftc/tmr_` UI families.

**Audio:** 80 unused WAVs = 73 announcer/dialog VO lines (`an0xx/an1xx`, taunts `gnta*/gnsk*` ×62, boss taunts `b*`) + `missile.wav` (dedicated missile launch — port uses generic fire sounds), `wmcan.wav` (machine-cannon loop; the DLL cites the *missing* `whmgun.wav`/`wvulcan.wav` instead), `envdrop1.wav` (air-drop), `bchaincl/bpowline/bwolvesh.wav` (ambient). The 538→80 collapse between "name-grep unused" and "true unused" is because `an*/gnta*/b*` lines are referenced by mission/`stf` data files — only 80 have **no** referencing file anywhere.

**Also flagged (C):** `Data/Shell/ui555.zfs` and `ui565.zfs` are byte-identical in size (28,624,872 B each) — 555 vs 565 bit-depth variants; the port already loads only 565.

---

## 4. Mode & pedestrian edge cases (M1–M3 + sweep) — full reads of `modes.rs`, `pedestrian.rs`

**Verified-correct behavior (C unless noted):** CTT trout drop on carrier death *and* on carrier exit/OnFoot (`step_ctt` clears carrier when `!destroyed || !occupied` fails, 5.0 s home-return per DLL `0x10030c78`); CTT catch requires own trout home (I — uncited rule); CTT save-on-kill of enemy trout carrier (DLL `0x100421a0`, Wave 36); CTT catch +1 (`0x10043e30`); Hot Potato 60 s (DLL `0x10087ce1`), quadratic spin (DLL `0x10088a50`), 5 s no-give-back (readme.txt:462-466 + DLL), round-robin `0x10044eb0`, score = wins − losses (`0x10043e30`); Kill Fest FFA + team (M1) both honor `condition_limit`; `time_in_game` per Wave 39; Race last-lap timing; bot regen-pad retreat at <35% condition (`0x100078c4` cited); ped handgun damage 10 (DLL `0x1019f570`), cooldown 0.35 s (I), headshot ejection via `from_handgun` (manual W-5/R5).

**Findings:**

- **M1 (C bug vs own citation):** `pick_next_alive`'s fallback in `step_hot_potato` drops the `v.occupied` filter (`alive = vehicles.filter(!destroyed)`), so when everyone is on foot the potato teleports to **parked empty cars** — the code's own DLL citation says "never parked empty cars" (`0x10044eb0`). With all players OnFoot and one parked wreck-adjacent car, the potato's BOOM can kill an empty car and credit `wins` to nobody.
- **M2 (C absence / NR retail):** Scored cash formula `(max_armor + max_internal) * 0.14` clamp `[1500, 9500]` and friendly-fire `−2500` have no DLL backing (`0.14f` = `0x3E0F5C29` and `9500.0f` appear **zero** times in `.text`; the single `2500.0f` at `0x10068470` is the Wave 33 car-death blast damage). Retail's actual Scored/Salvage cash table is **NR** — flag the port values as invented in `GAME_FEATURES_RE.md` when it's next touched.
- **M3 (C port, NR retail):** zero spawn-protection/invulnerability anywhere in `i82-sim` (grep `invuln|spawn_protect|immunity` = 0). `reset_at` restores full HP+ammo at a spawn point chosen with only a 4 m live-vehicle exclusion (`pick_team_spawn`, `lib.rs:195-230`); instant respawn-after-death (`lib.rs:2254-2262`, fire-button early respawn at `respawn_timer <= 3.3`) enables spawn-kill loops. Retail evidence NR; do not add protection without retail proof.
- **CTT neutral-team sink (C, minor):** a team-0 (neutral) vehicle can pick up any trout (`v.team != trout.team` is true for 0) and scoring indexes `team_scores[(0 as usize).min(4)] = team_scores[0]` — increments land in the never-displayed slot 0. Retail behavior NR.
- **Race (C, carries Wave 39):** CP radius `18.0 m` and `total_laps: 3` remain hard-coded with NR retail values; no wrong-way detection; `score = laps` updates only on lap completion so the time-limit tiebreak `(score, kills)` ignores partial-lap progress; banner uses the player row else `scores.first()` (row-order assumption).
- **Hot Potato wins (I):** every living *occupied* vehicle gets `wins += 1` on each boom — uncited detail; retail's exact credit rule NR.
- **Pedestrian (C port / NR retail):** swim plane `water_level − 1.10` hard-coded; no drowning; `velocity.y = 0` pin at plane; jump-from-swim allowed; roll impulse 8.6 m/s for 0.36 s (uncited); run-over damage `speed * 4.5` (`lib.rs:2717`, uncited constant); world clamp `32..4064` assumes full-size maps (breaks on any non-4096 arena, I); `RemotePedestrian` has no health field — remote ped damage applies locally only (P1 design, Wave 38).
- **handle_vehicle_collision cooldown (I):** Hot Potato handoff cooldown `0.45 s` uncited; retail NR.

---

## 5. Wave 41 parallel lanes

| Lane | Work | Files | Notes |
|---|---|---|---|
| **A (DLL, high)** | Overlap-escalation correction (O1): re-simplify port separation to constant 1.0 m/s × sweep-until-clear + per-contact ×3.0 depth escalation; drop or gate the `[1.0,1.6,2.9,4.7]` per-tick ladder | `i82-sim` collision pair code (Wave 39 lane), `docs/PHYSICS_RE.md` §255 | Byte evidence in §2; verify against `0x101d5000..0x101d6058` regions linear disasm couldn't align |
| **B (DLL, research)** | Recover the FSM condition evaluator via the `isFlipped` string-block tokenizer → retail overturned predicate (P6) + `recovery action` dispatcher (`0x1027aef8`) | `i82sim.dll` | Lane O2; unblocks the overturn gate + bot self-right questions open since Wave 36 |
| **C (VFX, high)** | Wire the 8-frame `xplna01-08.tga` explosion anim + `xblastsph.sbx`/`xfirsph1.sbx` spheres into vehicle/hazard explosions; `pfx_acid.tga` for acid spray; `tfx_spry/tfx_watr/wfx_wake.tga` for water; `tfx_dirt/gras/snow.tga` roost; `skid1.tga` tire marks consuming the existing `skidding` flag | `i82-client/src/lib.rs`, `i82-render` | All original 1999 artifacts already in `.game-data/i82` (Dave's standing rule: original assets only) |
| **D (audio, quick)** | Re-point the 11 archive-less WAVs (A1) at real retail files (`regen.wav`, `phitvehi.wav`, `rockhit.wav`, `ricochet.wav`, per-surface `p*walk.wav`); play `missile.wav` on missile-family launch, `wmcan.wav` loop on machine-cannon | `i82-audio`, `i82-sim/weapons.rs` | DLL itself fails silently on these in retail — matching that exactly means *silence*; using nearest retail sounds is the better play, disclose in code comment |
| **E (modes, quick)** | M1 fix: Hot Potato fallback must keep `v.occupied` (or spawn a loose potato at the last holder's wreck position per retail NR); M2: annotate Scored cash constants as port-invented in `GAME_FEATURES_RE.md`; CTT neutral-trout sink guard | `i82-sim/src/modes.rs` | All small diffs |
| **F (water, research)** | Finish W1.2: find the reader of env `+0x30/+0x38` — trace callers of `0x100e7d60` (water controller) and `0x100cb0df`'s owner; confirm whether tidal/anim ever reach the surface mesh | `i82sim.dll` | Closes the Wave 36 "probably wrong bob" caveat |

---

### Method notes & caveats

- All DLL VAs are file-offset-verified against the section table of the *unpacked* DLL; `0x101d5000..0x101d6058` contains data embedded in code flow that limits linear disassembly alignment — conclusions drawn there carry the explicit caveat above.
- The asset diff counts assume the ZFS listing is complete (`i82-inspect list` = 4,141 entries incl. `ui565.zfs`); `ui555.zfs` was not separately parsed (byte-size identical to 565).
- `Manual.PDF` text extraction via `pdftotext`; scoring/MP sections are thin there — `readme.txt` remains the only shipped rules text (Hot Potato no-give-back only).
