# Parity audit, Wave 46: mortar ballistics (W-M1 closure), high-impact 1999 VFX bindings, shell/HUD edge sweep

2026-12-28. Read-only audit; nothing was built, run, or modified except this file. No cargo builds/tests were run (per instructions). Sources: **fresh byte-level disassembly of `.game-data/re/i82sim.unpacked.dll`** (PE base `0x10000000`; every cited VA disassembled with `objdump -M intel` in this session; section table: `.text` 0x10001000, `.rdata` 0x1022b000, `.data` 0x10240000; VA = file offset + 0x10000000 throughout), **archive inventory via the prebuilt `target/debug/i82-inspect list|model` binary** (no build performed), raw byte scans of `i82.zfs` (the `gmortar.wdf` text block was located at decimal offset 8,082,208 region and read verbatim), byte comparison of `wfx_burn.tga` vs `wfx_rain.tga` payloads, full-file reads of `crates/i82-client/src/lib.rs` grep windows (skid/rain/cockpit/lock/mortar), `crates/i82-sim/src/vehicle.rs` grep windows (slope/skid), `web/app.js` + `web/index.html` + `web/garage.js` grep windows, and prior waves' audits (W43 W-M1, W40 A2/A1, W30 HUD).

Labels: **C** = byte/file-verified in this session, **I** = inferred from C evidence, **NR** = not recovered.

---

## Executive summary

| ID | Finding | Severity | Status |
|----|---------|----------|--------|
| M1 | **The retail mortar ballistic chain is recovered end-to-end** (wdf → parser → weapon builder → fire → shell ctor → flight step → impact → splash): launch speed = **0.25 × Bullet_Velocity** along the mount's forward axis (`0x101b7707` `fmul ds:0x10234470`, 0x10234470 = 0.25f), gravity = **−19.6 m/s²** (`[shell+0x180]` = `−ds:0x1026c860`), flight lifetime = **Max_Range / Bullet_Velocity = 1500/100 = 15.0 s** (`0x101c81de` divide), blast radius = **0.0025 × Damages = 17.5 m** (`0x10083a5b` `fmul ds:0x1022df70`), speed clamp 1000 m/s, swept-segment impact test with 1.7 m pre-extension | High (closes W-M1) | C |
| M2 | **The retail launch speed math caps the mortar's ballistic arc at ≈ 32 m** (v²/g = 25²/19.6), in direct tension with `Max_Range 1500` (which the sim only uses as the fuse numerator). The port's current `0.75·100 + 22 m/s vertical, life 6 s` model has **zero DLL backing** (22.0f appears nowhere in `.rdata/.data`; 28 unrelated 0.75f hits, none in the projectile path). Wave 47 must gate any change on a Wine/original comparison — retail may genuinely be a short-lob weapon with a long dud fuse | High (behavior) | C bytes / I conclusion |
| M3 | **Splash falloff recovered exactly**: weapon-impact path uses the **parabolic** curve `(r² − d²)/r²`; an alternate 3-band curve (full ≤ r/8; `1 − 0.975·(d − r/8)/(r/8)` to r/4; `0.025·(1 − (d − 3r/8)/(3r/8))` beyond, going negative past 3r/8) exists for other callers; actors with a `[+0x2dc]+0x138` flag take ×0.4; the attacker entity is skipped | Medium | C |
| M4 | **AI artillery (BUNK class) bindings**: `setArtillery` id 0x76, `setArtilleryRate` 0x77 → `[BUNK+0x534] = scriptval × 0.2`, `setArtillerySpeed` 0x7e → `[BUNK+0x52c] = scriptval × 0.2`; solver `[BUNK+0x2e0] = sqrt(19.6·0.8·4/[BUNK+0x53c])`; lead time = `[+0x330]·[+0x53c]·5.0`; aim steer = clamp(−Δangle·1.8/(π/4), −1, 1) | Medium (AI mortar parity) | C |
| V1 | **`skid1.tga` system recovered**: retail skid marks are **812-byte "strip" objects of 32 × 24-byte segments** (continuous tire streaks, not single decals), world Y = contact + **0.05 m**, lifetime **10.0 s** (`0x41200000` @ `0x100a8a48`), one active strip per vehicle (`[veh+0x1cc]`), new strip on slip start (`0x100cc246`), global list at `ds:0x102dd708`; skid **sound** is a per-surface family (`"Skid"` + `[surface+0x40]`) swapped instantly on surface change | Medium | C |
| V2 | **`pfx_acid.tga`** = texture of the "acid" projectile class (vtable `0x10232db8`, ctor `0x1019e760`, singleton `ds:0x103a7790`), a sibling of the script-driven **"Wiggler"** effect family (`Wiggler`/`WigglerCmd` @ `0x1019d990`). No construction call site for the acid subclass exists in `.text` (the mine dropper instantiates only its base class `0x101a5960`); the port already loads the texture for its own acid spray | Low (curiosity) | C / NR live-use |
| V3 | **`wfx_bul1.tga`** = bullet-impact spark texture cached in global `ds:0x1038ff70` by an N-particle burst emitter; **`wfx_rain.tga`/`wfx_wake.tga`** = the weather effect class pair (mode-selected; rain scale = `intensity×0.1`, fall accel = `intensity×0.2 + 0.5`, base drift 0.4); **`wfx_burn.tga` is a retail orphan** (no code/data reference anywhere; the port repurposed it as blast scorch) | Low/Medium | C |
| V4 | **`l/r_vshtta.sbx` are pedestrian arm rigs, not vehicle shatter** (task premise corrected): node trees `camera → arm → forearm → hand(_1) → gun → POF`, textures `tua_arm1.bmp` + `gun_v_pit`, spawned by the ped class as two 404-byte objects at `[ped+0x164]/[ped+0x168]` (ctor `0x1007aca0`, `[ped+0x58] = 3.0`), cached/re-attached via registry lookups | Medium (on-foot visuals) | C |
| V5 | **Model node trees recovered** for `anim-gmortar.sbx` (animated mortar: `H_TOP→GMOP11MT→GMOP11GN→GMOP1_PF` muzzle point at (0, 0.66, 0.49)), `gmortar.sbx` (mounted: internal `GMOI11GN` + top tube + 2 fire points), `mmortar1.sbx` (shell: single `cyl1`, 26 v/32 t, `a_mort1.bmp`), `ped_arm1.sbx` (full arm+gun rig, 719 v, `LLARM/RLARM/R_HAND→POF`) — all previously unverified | Medium | C |
| S1 | **`RearViewMirror` is a shipped, user-configurable retail render feature** (config keyword + options-dump entry in i82sim.dll) with **no port counterpart** (grep: zero mirror/rearview hits in `crates/` or `web/`) | Medium (HUD fidelity) | C presence / NR viewport |
| S2 | **2D per-class cockpit art exists and is unported**: 12 `cft*.rim` dash overlays in `ui565.zfs` (`cftbik01/02` bike, `cftint00-04`, `cftlrg01-04`, `cftmed01-03`, `cftsml01-03`, `cfttrk01-04`) + `cft{bus,lrg,med,sml}00.def` layouts in `i82.zfs`; the port renders the 3D `cvpitdef.sbx` cockpit (already DLL-exact per K3) but has no 2D dash layer and no bike cockpit | Medium | C |
| S3 | **Shell screen inventory**: 17 `.ldl` screens in `i82.zfs` (`i82`, `chglobby`, `editgame`, `editplyr`, `game`, `joingame`, `launch`, `lobby`, `netshell`, `newacct`, `result`, `selcnct`, `selgame`, `selplyr`, `selserv`, `strings`, `template`) + 374 `ui565.zfs` rims (buttons, 80,536-byte `*snap.rim` previews, weapon icons, logos, `locked/open/closed/launched` states); the port's DynaDyne screens cover the single-player/MP flow but not the per-screen art | Low (browser shell is a deliberate restyle) | C |
| S4 | **Map-level weapon restriction flags**: `No_Armor`, `No_Shields`, `No_Specials`, `No_Droppers`, `No_Mortars`, `No_Bumpers`, `No_Energy_Weapons`, `No_Liquid_Throwers` (contiguous string block `0x1026e224..0x1026e298`); the port exposes only `no_weapons/no_shields/no_bumpers` as MP host toggles and has no map-driven restrictions | Low/Medium | C strings / I binding |
| S5 | **Steep-hill physics is already retail-exact** in the port (`vehicle.rs:1300-1322` cites `0x100ccdf4`/`0x100ccb90`, 30° cutoff `7.4626865`); the only audio edge-case deltas found: skid-sound surface swap is instant in retail vs the port's 350 ms debounce (`app.js:273`), and retail restarts the loop per surface change unconditionally | Low | C |
| S6 | **Weapon wdf parser quirks**: `Firing_Sound` is parsed-but-ignored (class builders hardcode sounds — mortar = `wmortarx.wav`); `Fire_Rate` is read with `%i` (1.5 → 1); `Weapon_Cockpit_Name` is parsed with a **`%f` format** (a shipped retail bug — the string match fails and stale stack data lands in `[+0x178]/[+0x164]`) | Low | C |

---

## 1. Mortar ballistics in `i82sim.unpacked.dll` (W-M1 from Wave 43)

### 1.1 Ground truth from the shipped `gmortar.wdf` (C)

The wdf text block inside `i82.zfs` (string scan, decimal offset ≈ 8,082,208):

```
Weapon_Name Mortar
	Max_Ammo: 25
	Bullet_Velocity: 100
	Max_Range: 1500
	Fire_Rate: 1.5
	Damages: 7000
	Firing_Sound: wlmgun.wav
	Fire_Deviation: 0.1
	Mission_Available: 1
	Manuf: Gun Co.
	Name: 82mm Mortar
	Weapon_Cockpit_Name: gmortar1
	...
	Geometry_File
		gmortar.six
```

### 1.2 The wdf parser: keyword table → weapon fields (C)

The wdf keyword hash table is registered at DLL init (`0x101c6ab0`, table head `0x1026dca0`, hash obj `ds:0x103bc600`, matcher `0x10075280`). Table walk (12-byte entries `{char* name; u32 id; u32 next}`, terminator at `0x1026de50`) gives the definitive id bindings; the parser switch dispatches on `id−0x46` via byte table `0x101c847d` + jump table `0x101c8451`:

| Keyword (id) | Handler | Stores |
|---|---|---|
| `Bullet_Velocity` (0x4b) | `0x101c7c83` | `%f` → `[weapon+0x168]` (obfuscated `^0xecafdeef` at rest) |
| `Max_Range` (0x4d) | `0x101c7cde` | `%f` → `[weapon+0x17c]` (same key) |
| `Damages` (0x75) | `0x101c7c40` | `%i` → `[weapon+0xfc]` (int, same key) |
| `Fire_Rate` (0x52) | `0x101c7b9d` | `%i` (truncates!) → `[weapon+0x170]` |
| `Min_Range` (0x4c), `Burst` (0x4e) | `0x101c7d5a` / `0x101c7d3a` | branched internally per id |
| `Firing_Sound` (0x49) | default case | **ignored** |
| `Weapon_Cockpit_Name` (0x51) | `0x101c7aff` | `%f` (retail bug, see S6) → `[+0x178]` + `1.0/value → [+0x164]` |

At block close (`0x101c8194`), the derived **fuse** is computed (`0x101c81de..0x101c8256`):

```
if Bullet_Velocity > 0.001 (0x10234c18):
    [weapon+0x16c] = [weapon+0x17c] / [weapon+0x168]   ; = Max_Range / Bullet_Velocity
else:
    [weapon+0x16c] = [weapon+0x17c]                     ; raw Max_Range
```

**For gmortar: fuse = 1500/100 = 15.0 s** (C). The weapon object also holds `[+0x228]` = weapon-type id (set by the class builder) and `[+0x208]` = the mount/turret object whose 4×3 transform provides the aim.

### 1.3 Weapon class builder — the "Mortar" case (C)

The builder strcmp-chain at `0x101c0326`: on `"Mortar"` (string `0x10279e20`) it sets `[weapon+0x228] = 0xb` (type 11), `[+0x220] = 6`, binds sound `wmortarx.wav` (`0x10279e8c`) via `0x101f0820`/`0x101f0720` (params 0xc, 6, 8, `[+0x21c]`; then 0x28, 0x96), copies `"gmortar.wdf"` into `[weapon+0x180]`, and constructs one **452-byte (0x1c4) mortar shell template** via ctor `0x101b7610` stored at `[weapon+0x230]` (refcounted; released by the weapon dtor `0x101c0ae0`). The wdf's `Firing_Sound: wlmgun.wav` is never used.

### 1.4 Fire path (C)

The fire dispatcher `0x101c0c20` switches on `[weapon+0x228]−1` (jump table `0x101c20db`, 16 cases). **Case 11 (Mortar) → `0x101c1b05`**:

1. `new(0x1c4)` → ctor **`0x101b7610`** `(this, owner=[weapon+0x208], speed=+[0x168]^, fuse=+[0x16c]^, damage=fild(+[0xfc]^))` — per-shot shell.
2. Ctor chain: base `0x101bc3d0(this, owner, "mmortar1.six", 0)` (loads the shell model; copies the owner's 4×3 transform into `[shell+0x1c..+0x4c]` via `0x1010e6e0`), then:
   - vtable = `0x10234488` (mortar shell vtable),
   - **launch velocity**: `v = (0, 0, arg2 × 0.25)` transformed by the rotation-only copy of the owner matrix (`0x10104950`, `fmul ds:0x10234470` where **0x10234470 = 0.25f**) → `[shell+0x170..+0x178] += 0.25·Bullet_Velocity·row2` — row2 is the mount's forward axis (the bullet ctor `0x101a0290` uses the identical transform with **no multiplier**, confirming the convention),
   - `[shell+0x180] = −ds:0x1026c860` = **−19.6 m/s²** (the only 19.6f in the image; bullets set `[+0x180] = 0`),
   - `[shell+0x17c] = [shell+0x184] = 0` (no drag; bullets identical),
   - `[shell+0x1a0] = fuse` (15 s), `[shell+0x1a8] = 7000.0` (damage; the int is `fild`-converted — matching the `%i` parse),
   - `[shell+0x1b8..] = [shell+0x164..]` (aim/impact point seeded to spawn pos).
   - The base init `0x101bc550` sets `[+0x188] = 1000.0` (max speed clamp), `[+0x1a0] = [+0x1a4] = 0`, `[+0x1ac] = 0` (pure-ballistic ground mode; the ground-following path with the 5.0 m/s min-bounce is for other projectile classes).
3. Muzzle FX: effect **11** at the mount transform's translation row (`0x101c1cf5`, `0x1018e4a0(ecx=ds:0x102edd30, 11, pos, 0,0,0)`).
4. The fired shell is refcounted into the global projectile list (`ds:0x102edd14`) and the collision grid (`0x100e8180`).

### 1.5 Flight step `0x101bd210` (vtable slot +0x38) (C)

Per sub-step `dt` (the entity tick calls the sub-stepper `0x101bda30` via vtable+0x94, which splits a frame into `floor(dt/1.0)+1` slices, capped by arg, each ≤ the max sub-step):

```
fuse [+0x1a4] += dt;  if fuse >= [+0x1a0] (15 s): call vtable+0xa4 (slot 41 = 0x101b7a50) → detonate at current pos; return
prev pos [+0x18c..] = cur [+0x164..]
pos.x [+0x40] += vel.x [+0x170]·dt ; pos.z [+0x48] += vel.z [+0x178]·dt
if byte [+0x1ac] (ground-follow): terrain query 0x100e7d60; slope-fit; vy-from-ground; vy floor 5.0 m/s (0x10234714)
else:            pos.y [+0x44] += vel.y [+0x174]·dt
cur [+0x164..] = pos
if [+0x17c] ≠ 0: vel.x += [+0x17c]·dt          ; 0 for mortar
if [+0x180] ≠ 0: vel.y += [+0x180]·dt          ; −19.6 → gravity
if [+0x184] ≠ 0: vel.z += [+0x184]·dt          ; 0 for mortar
if |vel| > [+0x188] (1000): clamp uniformly
swept collision: 0x100ea910(grid, prev−1.7·dir, cur, mode 2, &hit)   ; 1.7 m = 0x3fd9999a back-extension
   on hit (entity): if IsA("STRU") store impact point at [entity+0x254]; call vtable+0x9c (slot 39 = 0x101b7850) = IMPACT
always: vtable+0x98 (slot 38 = 0x101b78f0): copy aim point to pos; spawn effect 7 (shell trail) at pos
```

### 1.6 Impact & splash (C)

Impact handler `0x101b7850`: fires the damage event `0x10079110` (world `ds:0x102be1b0`) then calls **`0x10083a40(4, &[shell+0x164], damage=7000, target, hitEntity)`** — the weapon-impact dispatcher: blast radius `= 0.0025 (0x1022df70) × damage = 17.5 m`, then splash scan `0x10079aa0(world, pos, radius, damage, target, 0)`, then effect **25** (explosion) at the impact pos and a 420-byte explosion entity (`0x1019a600`). All five type cases (0..4) in `0x10083a40` are byte-identical (effect 25 + explosion entity) — the type switch is vestigial.

Splash falloff `0x10079aa0` (skips the attacker, skips flagged/dead entities, `d ≤ r` gate):

- **flag = 0 (the weapon-impact path)**: `mult = (r² − d²)/r²` — parabolic, full at center, 0 at radius.
- **flag ≠ 0** (other callers): 3-band — full inside `r/8`; `1 − 0.975·(d − r/8)/(r/8)` in `(r/8, r/4]`; `0.025·(1 − (d − 3r/8)/(3r/8))` beyond (negative past `3r/8` — a retail quirk; no clamp observed).
- Final damage `= mult × damage × actorFactor` where actorFactor = 0.4 (`0x3ecccccd`) when both the target arg and the entity are actors with the `[+0x2dc]+0x138` flag, else 1.0.

### 1.7 The reach question (C bytes / I conclusion — the W-M1 verdict)

With launch = 0.25 × 100 = 25 m/s and g = 19.6, the maximum ballistic ground range is `v²/g ≈ 31.9 m` regardless of aim angle; the 15 s fuse exists so duds detonate. `Max_Range 1500` is consumed **only** as the fuse numerator (`1500/100`), never as a physics distance. Two readings:

1. **Retail is a short-lob suppression weapon** (the wdf description "low velocity … dramatically arched trajectory … shelling into zones of fire" is consistent with a ~30 m indirect lob), and 1500 is a garage stat. (I)
2. Retail scales something else we have not recovered (the aim/turret pitch solver that would need v ≈ 170 m/s for 1500 m is **NR**). (I)

What is certain: **the port's current model (`0.75·100 = 75 m/s + 22 m/s vertical`, `life 6 s`, `~460 m` reach) matches neither reading** — 0.75 and 22.0f have no backing anywhere in the DLL (0.25f at `0x10234470` is the only velocity multiplier in the mortar path; 22.0f has zero occurrences in `.rdata/.data`).

**Recommended Wave 47 action:** implement the exact recovered constants behind a feature flag (launch `0.25·Bullet_Velocity` along the mount forward, gravity 19.6, fuse `Max_Range/Bullet_Velocity`, clamp 1000, sub-stepped swept impact, parabolic splash `(r²−d²)/r²`, r `0.0025·damage`), and gate the switch on one Wine/original-game observation (fire at 45°, measure impact distance) — this is precisely the primary-evidence standard the Wave 43 self-review demanded.

### 1.8 AI artillery attachments (C)

`setArtillery*` are FSM command tokens (`setArtillery` id 0x76, `Rate` 0x77, `Speed` 0x7e — jump-table handlers `0x1000d6a2/0x1000d723/0x1000d7a4`); all resolve operands via `0x10008f10(handle, 1)` and gate on `IsA("BUNK")`. Speed/Rate are stored `scriptval × 0.2` (`0x1022b574`) at `[BUNK+0x52c]/[+0x534]`. The artillery cluster (`0x1006a000..0x1006b000`, and `0x100627a0..0x10063e60`) computes `[BUNK+0x2e0] = sqrt(19.6·0.8·4/[BUNK+0x53c])` (default 1.0), lead time `[+0x330]·[+0x53c]·5.0`, and the steering fraction `clamp(−wrapAngle(a,b)·1.8/(π/4), −1, 1)` (`0x1006a300`; wrap via `0x1009eac0` ±π/2π). The debug dumper in that cluster prints `"Velocity: x = %.4f y = %.4f z = %.4f"` / `"Front Vector: …"` (`0x1026cfa8/0x1026cfe8`) — artillery lead uses target velocity + front vector. (Also: `No_Mortars` is a level flag string, `0x1026e25c` — see S4.)

---

## 2. Remaining high-impact original 1999 VFX assets (Wave 40 A2 follow-up)

All asset existence below is C via `i82-inspect list` (sizes from the ZFS directory; ZFS data offsets for the wfx pair read directly from `tga.zfs`: burn @ 0x22e1660, rain @ 0x22e2690).

### 2.1 `skid1.tga` — tire skid marks (C)

- **File**: `tga.zfs`, 1,068 bytes.
- **Texture load**: singleton skid manager (`0x100a85xx`): 12-byte list head at `ds:0x102dd708` + a 0x58-byte texture-holder (`0x10179260`/`0x101790c0`) whose `+0x14` = the `skid1.tga` handle (`0x1017e350(texture_mgr ds:0x1038fe58, "skid1.tga", 3, 0)` at `0x100a86a1`); also preloaded once by the global effects-texture table at `0x101874b7` (flags 3).
- **Emission**: strip objects are **812 bytes (0x32c)** = 32 segments × 24 bytes + 0x2c header (`0x100a8970` ctor: refcount base, vtable `0x1022f1b0`→`0x1022f198`, links at `+0x1c/+0x20`). `skid_add(mark, contact_pos)` (`0x100a8a09` tail): `pos = (x, y + 0.05 (0x1022f17c), z)`, `[+0x24] = 1`, **`[+0x28] = 10.0 s` lifetime**, head-insert into `ds:0x102dd708`, count++. Expiry loop `0x100a8820` removes marks whose `[+0x28]` falls behind the clock; scene reset walks the list (`0x100109e0`).
- **Trigger**: one active strip per vehicle at `[veh+0x1cc]`, replaced by `new(0x32c)` + `0x100a8970` at `0x100cc246` when slip starts; skid conditions in vehicle physics (`0x100652c0` region): surface object present, speed > 3.0 (`0x1022d278`), wheel-slip flag `[veh+0x19c] & 4`, handbrake byte `[veh+0x41c]`.
- **Sound**: `"Skid"` (`0x1026cee4`) is a per-surface sound family — on surface-type change (`[surface+0x40] ≠ [veh+0x784]`) retail stops the old loop and starts `Skid<surface>` (`0x101f8130` lookup, `0x101f0820` play, params 6/8, then `0x101f0720` with 5/0x32) — **instant swap, no debounce**.
- **Port state**: `SkidMarkVfx` exists (`i82-client/src/lib.rs:735`) but as individual decal quads with `max_age 24.0` (retail 10.0) and y-offset 0.06/0.07 (retail 0.05) used for scorch decals; tire skid visuals + the 350 ms skid-audio debounce (`app.js:273`) differ from retail's instant per-surface swap. `tire_skid_friction` (`0x1026cbc4`) has no static xref (table/keyword bound — NR).

### 2.2 `pfx_acid.tga` (C / NR live-use)

- **File**: `tga.zfs`, 19,672 bytes. **Port**: already loaded (`lib.rs:298`, acid-spray fallback).
- **DLL binding**: the "acid" projectile class — ctor `0x1019e760` (vtable `0x10232db8`): calls shared projectile base `0x101a5960(this, a, b, c, d, 1)`, then creates singleton `ds:0x103a7790` (0x58-byte texture holder) and stores the `pfx_acid.tga` handle at `+0x14` (`0x1019e7f2`, flags 1). Sibling of the script-registered **Wiggler** effect (`0x1019d970` registers `"WigglerCmd"` via `0x1010bbc0`; vtable `0x10232d18`; allocates a `[arg]`-count sprite array). The resource cluster around it in `.data` (`0x10279930+`: `Wiggler`, `WigglerCmd`, `pfx_acid.tga`, `a_can1.six`, `BULL_HIT`, `ricochet.wav`, `mbullet3.six`) confirms this is the effect/projectile family block.
- **Live use: NR** — no `call 0x1019e760` or vtable-pointer reference exists; the mine dropper (type 0x0c, builder `0x101c04c3` = `"Mine_Dropper"`, fire case 12 `0x101c1d0e`) instantiates only the base `0x101a5960` (472-byte object + effect 6). Either the acid class is orphaned retail code or instantiated via a data-driven path we did not recover. `gshacid.rim` (acid-shield HUD icon, `ui565.zfs`) is the only other "acid" reference shipped.

### 2.3 `wfx_bul1.tga`, `wfx_burn.tga`, `wfx_rain.tga`, `wfx_wake.tga` (C)

- **`wfx_bul1.tga`** (300 bytes): bullet-impact spark texture — burst emitter `0x10180a00` creates N × 76-byte particles (`0x101807b0`/`0x10180840`), then loads the texture into global handle **`ds:0x1038ff70`** (`0x10180a60`); also in the preload table (`0x10187593`). Port: loaded and used for metallic impact sparks (`lib.rs:297, 2394`). ✓ wired.
- **`wfx_rain.tga` / `wfx_wake.tga`** (both 4,140 bytes; **not byte-identical** — distinct 32×32×32bpp uncompressed TGA payloads, same header/footer): the weather effect class (`0x1019cb60`, vtable `0x10232c50`) — mode 0 singleton `ds:0x103a772c` + `wfx_wake.tga` (fields `[+0x188]=0, [+0x180]=0.4, [+0x17c]=0.4`, scale 1.0); mode 1 singleton `ds:0x103a7728` + `wfx_rain.tga` with **`scale = intensity × 0.1`, fall accel `[+0x180] = intensity × 0.2 + 0.5`** (`0x10232c28/0x10232c2c/0x10232c30 = 0.1/0.2/0.5`), `[+0x188]=1`. Port: wake texture wired (`lib.rs:266`); rain currently uses `pfx_rain.tga` (`lib.rs:294`) — retail's weather rain is `wfx_rain.tga` with the intensity-scaled parameters (port's rain is a fixed-tint material, `lib.rs:627`). Fidelity delta, low effort to match.
- **`wfx_burn.tga`**: **retail orphan** — zero references in i82sim.dll strings, I82ShellDll.dll, AForce.dll, and zero hits in any `i82.zfs` data file (only its own `tga.zfs` directory entry). The port's blast-scorch use (`lib.rs:296, 2281`) is an invented (but visually plausible) binding — keep, but do not cite it as retail behavior; the retail explosion visual is effect 25 + the 420-byte explosion entity (§1.6), with no scorch decal recovered (NR).

### 2.4 `anim-gmortar.sbx`, `ped_arm1.sbx`, `l_vshtta.sbx`, `r_vshtta.sbx` (C — node trees via `i82-inspect model`)

| Model | Nodes (parent chain) | Geometry | Textures |
|---|---|---|---|
| **`anim-gmortar.sbx`** (v8, anim flag) | `ROOT → H_TOTAL → H_TOP → GMOP11MT → GMOP11GN → GMOP1_PF` | 106 v / 60 t; `GMOP11MT` = tube body (82v/44t), `GMOP11GN` = base ring (24v/16t); **`GMOP1_PF` = muzzle/fire point at (0, 0.66, 0.49)** | `genbdy_6.bmp` |
| **`gmortar.sbx`** (v9, anim flag) | `ROOT → H_TOTAL → {H_INTERNAL → GMOI11GN → GMOI1_PF, H_TOP → GMOP11MT → GMOP11GN → GMOP1_PF}` | 130 v / 76 t; two fire points: internal `GMOI1_PF` (0, 0.27, 0.12), top `GMOP1_PF` (0, 0.41, 0.34) | `genbdy_6.bmp` |
| **`mmortar1.sbx`** (v8) | `ROOT → cyl1` | 26 v / 32 t (the shell) | `a_mort1.bmp` |
| **`ped_arm1.sbx`** (v8) | `ROOT → H_LOD1 → {LLARM, RLARM → R_HAND → POF}` | 719 v / 676 t / 319 BSP; `POF` = muzzle at (−0.12, 1.61, 0.89) | `tua_arm1.bmp`, `gun_v_pit.tga` |
| **`l_vshtta.sbx`** (v9) | `ROOT → H_TOTAL → H_LOD1 → {Old_Lod_Object, camera → arm → forearm → hand_1 → gun → POF}` | 825 v / 458 t / 148 BSP | `tua_arm1.bmp`, `gun_v_pit.bmp` |
| **`r_vshtta.sbx`** (v8) | same shape: `camera → arm → forearm → hand → gun → POF` | 492 v / 458 t / 148 BSP | `tua_arm1.bmp`, `gun_v_pit.tga` |

**How retail uses the VSHTTA pair (C):** the DLL references `L_VSHTTA.six`/`R_VSHTTA.six` (`0x1026d718/0x1026d708`; the loader maps the `.six` request onto the shipped `.sbx` files, same as `mmortar1.six`→`mmortar1.sbx`). The ped-side owner object creates **two 404-byte (0x194) sub-objects** via `0x1007aca0(obj, [owner+0x16c], "L/R_VSHTTA.six")` stored at `[owner+0x164]` (left) and `[owner+0x168]` (right), and sets `[owner+0x58] = 3.0` (`0x1007b840..0x1007b91e`). A re-attach path (`0x1007ba50`) re-resolves `L_VSHTTA.six` through registry `ds:0x1037d624` (`0x10131040`), refcount++ (`0x1013a7e0`), and re-links. **These are armed-pedestrian rigs** (arm → forearm → hand → gun → point-of-fire), *not* vehicle-shatter debris as the Wave 46 task brief assumed — the correct Wave 47 wiring target is the on-foot ped visual: two-handed gun-holding arms with the `POF` node as the ped muzzle (matching the fire-of-foot code path).

**anim-gmortar.sbx**: no reference in i82sim.dll or any data file (orphan, like Wave 40 A2's SBX set); it is the *animated top-only* variant of `gmortar.sbx` (muzzle 0.66 high vs the mounted 0.41) — the natural retail-style muzzle-flash/recoil source for the mortar fire animation, with `GMOP1_PF` as the exact effect-11 spawn point.

**ped_arm1.sbx**: orphan in retail data; a complete single arm+gun rig (`LLARM/RLARM/R_HAND`, textures `tua_arm1.bmp` + `gun_v_pit.tga`) — usable directly for peds carrying weapons (the VSHTTA pair supersedes it in the live ped path).

---

## 3. Shell / HUD / vehicle-physics edge-case sweep

### 3.1 Retail shell surfaces (C)

- **`.ldl` screens** (all in `i82.zfs`): `i82.ldl` (87,063 B — main shell), `chglobby`, `editgame`, `editplyr`, `game`, `joingame`, `launch`, `lobby`, `netshell`, `newacct`, `result`, `selcnct`, `selgame`, `selplyr`, `selserv`, `strings.ldl` (56,013 B — MP/endgame strings: "entered the game", score-ticker categories, "You have won!"), `template`. `Data/Shell/` additionally ships `ui555.zfs` + `ui565.zfs` (the 565/555 RGB-format variants of the same shell art) + `spointr0.tga`.
- **`ui565.zfs` (374 rims)**: `bbut0*.rim` buttons, `box0*.rim`, `hsw1/hsw2*.rim` (hot-switch panels), 24 × 80,536-byte `*snap.rim` garage/car previews, per-weapon `g*.rim` icons (incl. `gmortar.rim`, `gshacid.rim`, all specials `gsp*1/2.rim`), `logo0-4.rim`, `locked/open/closed/launched.rim` states, and the **`cft*` cockpit dash family** (S2).
- **Port state**: DynaDyne console screens (`dd-screen-main/instant/mp/host/garage/chassis/repaint/options` in `web/index.html`) cover the flow; 108 ldl-name matches in `web/app.js` show the MP screens' semantics are handled. The browser shell is a deliberate restyle (per project history); the remaining *functional* gaps are below.

### 3.2 Gaps found (the sweep's genuine items)

1. **RearViewMirror (S1, C presence)**: config keyword `RearViewMirror` (`0x1026ea6c`) + options-dump entry `"RearViewMirror\t\t%i%s"` (`0x1026d390`, xref `0x10071bde` — the same options printer as `SkidMarks`/`WaterReflections`). A user-toggled render feature with no port equivalent (no mirror/rearview anywhere in `crates/` or `web/`). The actual mirror viewport geometry is **NR** (render consumer not traced). Wave 47: one research + implement item — a cockpit-view rearward render (texture or second camera) toggled from options.
2. **2D cockpit dashes (S2, C)**: 12 `cft*.rim` overlays + 4 `cft*00.def` layouts. Retail ships per-class dash art including **`cftbik01/02.rim` (bike cockpit)** — the port's cockpit is 3D `cvpitdef.sbx` (already exact per Wave 44 K3: H_camera + H_VPITHANDLE) with composited `G_weapons`/`G_Radar` panels. No 2D dash layer, no bike cockpit. Wave 47: decide whether the 2D dash was retail's actual in-car backdrop (the coexistence of both art sets is unresolved — NR) before wiring; the bike cockpit is the concrete missing piece either way.
3. **Map weapon restrictions (S4)**: the `No_*` level flag block (`0x1026e224..0x1026e298`: `No_Armor`, `No_Shields`, `No_Specials`, `No_Droppers`, `No_Mortars`, `No_Bumpers`, `No_Energy_Weapons`, `No_Liquid_Throwers`) — retail maps can strip weapon classes. Port: only `no_weapons/no_shields/no_bumpers` exist as MP host toggles (`web/index.html:1478-1486`, `app.js:2754-2762`); no map-driven restriction. Wave 47: parse the flags in the level loader and enforce in the garage/weapon filter.
4. **Audio loop edge cases (S5)**: retail swaps the per-surface skid loop instantly on surface change; the port debounces 350 ms (`app.js:267-280`). Also retail's skid loop restart is unconditional per surface id change — the port's `desiredSkid` heuristics approximate it. Low-effort alignment in `app.js`.
5. **Steep-hill physics**: already retail-exact in the port (`vehicle.rs:1300-1322`, 30° cutoff 7.4626865 citing `0x100ccdf4/0x100ccb90`) — **no gap found**; the mortar shell's ground-following cousin (5.0 m/s min-bounce, `0x10234714`/`0x10234718`=1.3 slope thresholds, `0x1023471c`=0.85, `0x10234720`=2.0) is only relevant if projectile ground-hugging is ever ported (NR need).
6. **Parser quirks worth mirroring (S6, C)**: `Fire_Rate` parsed `%i` (mortar 1.5→1 — the port uses 1.5); `Firing_Sound` ignored (port already hardcodes class sounds, matching retail); `Weapon_Cockpit_Name` parsed with `%f` — a shipped retail bug (the string parse fails; stale stack data lands in `[+0x178]/[+0x164]`). No port change indicated beyond awareness.

---

## 4. Wave 47 prioritized parallel implementation lanes

| Lane | Work | Exact targets | Evidence |
|---|---|---|---|
| **A (highest)** | Mortar ballistic constants: launch `0.25×Bullet_Velocity` along mount forward, gravity 19.6, fuse `Max_Range/Bullet_Velocity`, 1000 m/s clamp, sub-stepped swept-impact (1.7 m pre-extension), splash `(r²−d²)/r²` with r `0.0025×damage`, behind a feature flag; **gate on one Wine/original observation (45° shot, measure impact distance) before flipping** | `crates/i82-sim/src/weapons.rs` (fire/projectile update), `crates/i82-sim/src/lib.rs` (projectile tick), tests in `i82-sim` | §1.2–1.7 (C) |
| **B** | Ped arm rigs: spawn `l/r_vshtta.sbx` as left/right 404-byte-style attach objects at `[ped+0x164]/[ped+0x168]`, `[ped+0x58]=3.0`, `POF` as ped muzzle; optionally `ped_arm1.sbx` for single-arm variants | `crates/i82-client/src/lib.rs` (ped visual spawn), `crates/i82-render/src/model.rs` (node attach), `crates/i82-sim/src/pedestrian.rs` (muzzle point export) | §2.4 (C) |
| **C** | Skid-mark strips: replace decal-quads with 32-segment continuous strips (812 B layout), lifetime **10 s** (not 24), y-offset **0.05**, per-wheel strip replacement on slip start; instant per-surface skid-sound swap (drop the 350 ms debounce) | `crates/i82-client/src/lib.rs` (`SkidMarkVfx`, spawn sites 2285/2353), `web/app.js:267-280` | §2.1 (C) |
| **D** | Rain/wake fidelity: switch rain sprite to `wfx_rain.tga`, `scale = intensity×0.1`, fall `intensity×0.2+0.5` | `crates/i82-client/src/lib.rs:294,627` | §2.3 (C) |
| **E** | Mortar fire animation: `anim-gmortar.sbx` top rig with `GMOP1_PF` as the effect-11 muzzle point (align the muzzle FX + shell spawn to the model's fire node; retail mounts use `gmortar.sbx` `GMOP1_PF`/`GMOI1_PF`) | `crates/i82-client/src/lib.rs` (weapon model + fire FX), muzzle-point plumbing | §2.4 (C) |
| **F** | RearViewMirror: trace the render consumer in i82sim (keyword `0x1026ea6c`), then implement a cockpit-view mirror toggle in options + a rearward camera/RTT | `web/index.html` (options), `crates/i82-client/src/lib.rs` (cockpit camera path), `crates/i82-ui/src/lib.rs` | §3.2-1 (C presence / NR geometry) |
| **G** | Map `No_*` weapon restrictions (8 flags) in the level loader + garage filter; align MP host toggles to the same set | `crates/i82-sim/src/` (level parse), `crates/i82-formats/src/`, `web/garage.js`, `web/app.js` | §3.2-3 (C strings / I binding) |
| **H (research)** | Bike/2D cockpit decision: determine whether `cft*.rim` dashes were the retail in-car layer (shell DLL/render consumer) before wiring `cftbik01/02` | `crates/i82-client/src/lib.rs` (cockpit layer), pending I82ShellDll RE | §3.2-2 (C art / NR usage) |

**Explicitly not recommended:** changing mortar reach to "fix" the 1500 m figure without the Wine gate (M2 — the bytes say 25 m/s; only behavioral evidence can arbitrate), and citing `wfx_burn.tga` scorch decals as retail behavior in code comments (retail-orphan, §2.3).

---

### Appendix: key addresses (all C, `objdump -M intel`)

| VA | What |
|---|---|
| `0x101c0326` | weapon builder "Mortar" case (type 0xb, `wmortarx.wav`, template at `weapon+0x230`) |
| `0x101c0c20` | fire dispatcher (switch `[+0x228]−1`, jump table `0x101c20db`) |
| `0x101c1b05` | mortar fire (case 11): shell ctor + effect 11 muzzle FX |
| `0x101b7610` | mortar shell ctor (vtable `0x10234488`, `mmortar1.six`, `×0.25` launch, `−19.6` gravity, fuse, damage) |
| `0x101bd210` | flight step (vtable+0x38): fuse timer, ballistic integrate, gravity, 1000 clamp, swept impact, trail (slot 38 `0x101b78f0`), impact (slot 39 `0x101b7850`), fuse detonate (slot 41 `0x101b7a50`) |
| `0x101bda30` | sub-stepping integrator (vtable+0x94) |
| `0x10083a40` | weapon-impact dispatcher (radius `0.0025×damage`, effect 25, 420-B explosion entity) |
| `0x10079aa0` | splash scan + falloff (parabolic / 3-band) |
| `0x101c7c83/0x101c7cde/0x101c7c40` | wdf parsers: Bullet_Velocity / Max_Range / Damages |
| `0x101c81de` | fuse computation `Max_Range/Bullet_Velocity` |
| `0x1007b840` | ped L/R VSHTTA arm spawn (`0x1007aca0`, `[ped+0x164]/[+0x168]`, `[+0x58]=3.0`) |
| `0x100a8970/0x100a8a09` | skid strip ctor / add (32×24-B segments, y+0.05, 10 s) |
| `0x100cc246` | per-vehicle skid strip replacement (`new(0x32c)`) |
| `0x100652c0` | skid trigger + per-surface "Skid" sound family |
| `0x1019e760` | acid class ctor (`pfx_acid.tga`, singleton `ds:0x103a7790`) |
| `0x1019cb60` | weather class (wake/rain, `wfx_wake/wfx_rain.tga`) |
| `0x10180a00` | bullet-spark burst emitter (`wfx_bul1.tga` → `ds:0x1038ff70`) |
| `0x1006a360` | AI artillery solver (`sqrt(62.72/[+0x53c])`) |
| `0x1000d6a2/0x1000d723/0x1000d7a4` | FSM handlers `setArtillery`/`setArtilleryRate`/`setArtillerySpeed` (BUNK-gated, ×0.2) |
