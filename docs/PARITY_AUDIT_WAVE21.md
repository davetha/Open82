# Parity Audit, Wave 21: retail constants for Wave 22

Static audit of `.game-data/re/i82sim.unpacked.dll` (base `0x10000000`) and retail data. Nothing was built or run. Wave 21A/B/C were editing the tree at the same time, so match on symbols, not line numbers.

**Confirmed** means read from the DLL or data bytes. **Inferred** and **not recovered** are labelled.

## 0. Priority

| P | ID | Finding | Status |
|---|----|---------|--------|
| P0 | N-1 | NO2 is engine torque x5 for 5 s. We use x1.85 for 3 s | Confirmed |
| P0 | N-2 | Specials have one fixed 2.5 s lockout. The path does not read `.wdf Fire_Rate` (this reverses Wave 20 W-2) | Confirmed for the fire function; see note |
| P0 | T-1 | Turrets slew at `Yaw_Rate`/`Pitch_Rate` rad/s, pitch -15..+45 deg, yaw +-180 deg | Confirmed |
| P1 | M-1 | Local-folder mode plays the wrong music track | Confirmed by code read |
| P1 | F-1 | `font.met` / `font.tga` layout | Confirmed |
| P1 | H-1 | Cockpit gauge node geometry; speed reads in mph | Geometry confirmed, needle model was wrong |
| P1 | V-1 | Retail bot and player radio triggers, 21 of the WAVs unwired | Confirmed |

## 1. Physics and weapons

### N-1. NO2 boost

Specials fire function `0x101c4f70`; type switch at `0x101c50e0`, table `0x101c5d43`. Types: 0 SuCCLeR, 1 Chaff, 2 Flare, 3 Fire-X, 4 NO2.

- NO2 case `0x101c5cb0` calls `0x1007d900(5.0 - elapsed, 5.0)` on the engine (vehicle `+0x3b4`). `elapsed` is 0 for a local press (`0x101cb9e9`) and nonzero for a network replay (`0x101cd6ee`). Constant at `0x10234b2c` = 5.0.
- `0x1007d900`: `engine.timer(+0x40) += 5.0 - elapsed` (it **adds**, so presses stack); `engine.mult(+0x3c) = 5.0`. Both values are stored XOR `0xecafdeef`.
- Applied to the torque-curve output before the gear stage (`0x1007cfe7..0x1007d05d`), timer decremented by `dt` (`0x1007cd38`):
  - `timer > 2.0`: `torque *= 5.0`
  - `0 < timer <= 2.0`: `torque *= (timer * 0.25 + 0.5) * 5.0` (5.0 falling to 2.5)
  - `timer <= 0`: unchanged
- Exhaust: while `timer > 0.01` (`0x1007d960`, called at `0x10061245`), byte `+0x198` is set on the two nodes held at vehicle `+0x87c` and `+0x880`, and cleared otherwise. I did not identify which node names those are (assigned at `0x10059a18`, `0x10059a89`).

Ours: `vehicle.rs:957` `boost_mul = 1.85`; `sim/lib.rs` sets `no2_timer = 3.0` (player ~1216 and bot ~1423).
Spec: `no2_timer += 5.0`; `boost_mul = if t > 2.0 {5.0} else if t > 0.0 {(t*0.25+0.5)*5.0} else {1.0}`. Keep the existing traction/grip limit; it is what will stop x5 from being absurd. Test the three branches.

### N-2. Special cooldown

`0x101c4fed..0x101c5009`: if `now - last_use < 2.5` (double at `0x10234b20`) the call returns false. `last_use` is object `+0x4c`, initialised to -1.0; `now` is in seconds. After that only ammo (`+0x14`) is checked. It applies to all five specials, and each special object has its own timer.

Note: I checked the two key-path callers (`0x1004f876`, `0x10060540`); they gate only on vehicle type. I found no `Fire_Rate` gate, but the specials' loader (`0x101c5d60`) reads only name, cockpit name, icon and `Max_Ammo`, which agrees.
Spec: replace `1.0 / fire_rate.max(0.05)` with `2.5` in both player and bot paths, and update the W-2 test (`sim/lib.rs` ~2862).

Also: `Max_Ammo` is multiplied by the purchased quantity (`0x101c4e83`).

### T-1. Turrets

The `.wdf` loader is `0x101c6e30`, token switch at `0x101c7ab4` (`token - 0x46`, table `0x101c847d`/`0x101c8451`).

| Token | Key | Stored |
|-------|-----|--------|
| `0x52` | `Fire_Rate` | rate at `+0x178`, interval `1/rate` at `+0x164` |
| `0x4d` | `Max_Range` | `+0x17c`; `+0x16c = Max_Range / (+0x168)` when `+0x168 > 0.001` (projectile lifetime, inferred) |
| `0x63` | `Yaw_Rate` | default 1.0 |
| `0x64` | `Pitch_Rate` | default 1.0 |

- Turret controller built only when weapon type `+0x21c == 2` and the model has the turret node (`0x101c830b..0x101c8437`).
- Clamps, `0x101c8417`: pitch `-0.261799 .. +0.785398` rad (-15..+45 deg), yaw `-pi .. +pi`.
- Update `0x10089780`: per axis `step = sign(remaining) * min(|remaining|, rate * dt)`; angle added at `0x10089b06`/`0x10089b21`, wrapped mod 2 pi, then clamped. The rate is added straight to radian angles, so the unit is **rad/s**. Flag bit 2 of `+0x164` is set when both axes are within one step (on target).

Spec: per turret slot store `yaw`, `pitch`; slew with the `.wdf` rates (2.0 rad/s), clamp as above, fire along the current angles, not at the target. A target below -15 deg or above +45 deg is not reachable. I found no slew code in `crates/i82-sim` when this was written.

### Recoil

The per-class launch code (`0x101bea40..0x101c0900`) makes no physics-module call and writes no velocity back to the shooter. That is evidence of **no recoil impulse**, not proof: I did not trace the projectile constructor's full call tree. Recommendation: add none.

### L.A.R.S. and missile lock

- `1600`, `1000`, `1200` are `.wdf Max_Range` values that reach `+0x17c` above.
- **Not recovered:** which code uses `+0x17c` for lock-on, and what LARS does with no target. Class registration is at `0x101b1840` (`Turreted_LARS_Uplink`).
- Spec (inferred): replace the fixed `dist < 450.0` (`sim/lib.rs` ~1858) with the selected weapon's `Max_Range`.

### Self-righting, air damping, roof friction

**Not recovered.** I did not isolate these terms in the physics step (`0x10061300..0x10065000`). Do not change `vehicle.rs` for this on the strength of this audit.

## 2. Cockpit (`cvpitdef.sbx`, in `i82.zfs`)

SBX v8, 25 materials, 40 nodes, 71,609 bytes. `ROOT > H_TOP > P_VPIT > {H_camera, H_GAUGES, H_GEO, H_MOUNTS}`. All group transforms are identity, so a node's local translation is its cockpit-space position. Axes: y up, z forward; `steeringwheel`/`lefthand` x values show the driver side at +x.

### Gauge quads (parent `H_GAUGES`, node 4; each 4 verts, 2 faces)

"Tilt" is the rows `[1,0,0],[0,0.9737,-0.2278],[0,0.2278,0.9737]` (13.2 deg about x). "I" is identity. Half sizes are the local bbox. All quads except radar and weapons use UV `(0,1),(1,1),(1,0),(0,0)` on verts `(+x,-y),(-x,-y),(-x,+y),(+x,+y)`.

| Idx | Node | Offset | Position (x, y, z) | Half (w, h) | Rot | Texture / flags |
|-----|------|--------|--------------------|-------------|-----|-----------------|
| 9 | `G_alacid` | `0x97f` | 0.478, 2.0545, 0.63 | .020, .0185 | Tilt | `pvpgacid.bmp` 0x100 |
| 10 | `G_alfire` | `0xa84` | 0.4335, 2.0545, 0.63 | .0185, .0185 | Tilt | `pvpgafir.bmp` 0x100 |
| 11 | `G_alheat` | `0xb89` | 0.343, 2.0545, 0.63 | .021, .0185 | Tilt | `pvpgheat.bmp` 0x100 |
| 12 | `G_alradar` | `0xc8e` | 0.389, 2.0545, 0.63 | .019, .0185 | Tilt | `pvpgrdr.bmp` 0x100 |
| 13 | `G_ARROW` | `0xd94` | 0.1335, 1.6132, 1.2017 | .0272, .0162 | I | `pvpgarrw.bmp` 0x100 |
| 14 | `G_dabrake` | `0xe98` | 0.1672, 1.5321, 1.202 | .0432, .034 | I | `pvpgdbrk.bmp` 0x100 |
| 15 | `G_daengine` | `0xf9e` | 0.375, 1.5321, 1.202 | .0417, .034 | I | `pvpgdngn.bmp` 0x100 |
| 16 | `G_dammeter` | `0x10a5` | 0.5464, 1.6132, 1.2017 | .3721, .0162 | I | `pvpgdamb.bmp` 0x100 |
| 17 | `G_dasusp` | `0x11ac` | 0.2704, 1.5321, 1.202 | .0427, .034 | I | `pvpgdsps.bmp` 0x100 |
| 18 | `G_datrans` | `0x12b1` | 0.4789, 1.5321, 1.202 | .0446, .034 | I | `pvpgdtrs.bmp` 0x100 |
| 19 | `G_Radar` | `0x13b7` | 0.7816, 2.0254, 0.6286 | .0498, .0485 | rows `[.994,-.025,-.1069] [0,.9737,-.2278] [.1098,.2265,.9678]` | `zr8dt001.tga` 0x104 |
| 20 | `G_speed` | `0x14bb` | 0.827, 1.5259, 1.2017 | .0885, .0638 | I | `zlogtmtr.tga` 0x700 |
| 21 | `G_tachometer` | `0x15bf` | 0.6362, 1.5263, 1.2017 | .0843, .0632 | I | `zlogtmtr.tga` 0x700 |
| 22 | `G_weapons` | `0x16c8` | 0.6134, 2.0288, 0.6402 | .097, .053 | Tilt | `zsoctwea.bmp` 0x0 |

`G_Radar` is not a perfect rectangle: verts `(.0498,-.0485)`, `(-.0488,-.0475)`, `(-.0498,.0485)`, `(.0498,.0455)`; UVs `(1,1),(.01,.99),(0,0),(1,.031)`. Upload the mesh as stored.

Textures are in `bmp.zfs` / `tga.zfs`.

### There are no needles

`zlogtmtr.tga` is a curved bar graph (yellow to red), not a dial, and `G_ARROW`'s texture is a chevron. There are no angles to animate. The DLL contains no `G_*` or `H_GAUGES` string, so how it binds these widgets to the nodes is **unresolved**.

What the DLL does show:
- Speed number is mph: `speed_mps * 2.236936` (`0x101416d8..0x101416e7`, constant `0x10231460`).
- LED digits use `zlogtfn0..9.tga` (names at `0x10275548..0x102755d8`), 4 or 2 digits (divisor table `0x10275538`, widget `0x101526d0`). Which value each instance shows is not traced.
- That widget fades and wipes in over `1 - exp(-16 t)` after the engine starts (reverse on stop), `t` = engine `+0x114` (`0x10152764`).
- Lamp textures load at `0x10140f2c..0x101412c5`; radar face at `0x1014dc2a` (`zr8dt001`) and `0x1014dd29` (`zr8dt002`). Blink rates not traced.

### Other nodes

| Idx | Node | Position | Note |
|-----|------|----------|------|
| 34 | `lefthand` | 0.9616, 1.7453, 0.4255 | empty mount |
| 35 | `righthand` | 0.3909, 1.7931, 0.3667 | empty mount |
| 36 | `steeringwheel` | 0.6166, 1.5313, 1.0072 | empty mount; no wheel mesh here |
| 8 | `Position` (under `H_camera`) | 0.5932, 1.8239, 0.4061 | likely eye point |
| 7 | `Interest` (under `H_camera`) | 0.6075, 2.2305, 2.2361 | likely look-at |

The `Position`/`Interest` roles are inferred from names. Our Interior camera uses `.vdf pov_local` plus hand-tuned offsets (`client/lib.rs` ~1372); compare visually before swapping.

**No mirror mesh:** this file has no `G_mirror` node. `cvpitdef.log` lists a `G_mirror` with `x_mirror.tga`, so it was dropped from the shipped model.

## 3. Font

`font.met` (7,172 bytes) = `u32 count = 256`, then 256 records of 7 little-endian `f32` (28 bytes each):

`[x_offset, height, width, u0, v0, u1, v1]`

- Index = byte value (Latin-1 layout). `0x00..0x1F` and `0x80..0x9F` are box glyphs.
- `font.tga`: 256x256, 32-bit, 16x16 grid of 16 px cells. All 256 records satisfy `u0 = (c % 16)/16`, `v1 = 1 - (c / 16)/16`. **v is bottom-origin**: `v0` is the glyph's bottom. With a top-origin sampler use `v_top = 1 - v1`, `v_bot = 1 - v0`.
- Examples `(x_off, h, w)`: space `(0,18,5)`, `0` `(1,18,11)`, `A` `(-1,18,13)`, `W` `(0,18,19)`, `i` `(1,18,4)`.

Loader fix-ups (`0x10142e9a..0x10143059`), apply them in the same order:
1. Half-texel inset, `d = 1/(2*256)`, on two fields only: `v0 += d` (bottom edge) and `u1 -= d` (right edge). `u0` and `v1` stay as stored.
2. `if width > 15.0 { width = 15.0 }` (`%`, `@`, `W`, `m`, `1/4`, `1/2`, `3/4`, `AE`, `ae`).
3. `'W'` (0x57): `width -= 2.0`.
4. Scale `x_offset` and `width` by the x scale, `height` by the y scale.

The pen-advance formula (whether `x_offset` adds to the advance) was not disassembled. Inferred: draw at `pen + x_offset`, advance by `x_offset + width`.

## 4. Music

`MUSIC/` has `Track02..Track11.ogg`; there is no `Data/Music/`. `.msa Music_Track`:

| Level | Track | Level | Track | Level | Track |
|-------|-------|-------|-------|-------|-------|
| a01 | 0 | m07 | 10 | t04 | 6 |
| a02 | 0 | m08 | 7 | t05 | 3 |
| m01 | 5 | m09 | 4 | t06 | 9 |
| m02 | 6 | m10 | 8 | t07 | 7 |
| m03 | 2 | m11 | 2 | t08 | 2 |
| m04 | 4 | m12 | 3 | t09 | 5 |
| m05 | 9 | m13 | 10 | t11 | 6 |
| m06 | 3 | m14 | 10 | t14 | 9 |
| t01 | 0 | m15 | 5 | t16 | 8 |
| t03 | 4 | t12 | 0 | t17, t23 | 5 |
| t21 | 10 | t24, t25 | 0 | | |

**M-1.** Server mode passes the `.msa` value through (`i82-server/src/lib.rs` `ArenaInfo.music_track`) and `web/app.js:1101` uses it. The local-folder path builds `arenas` without `music_track` (`app.js` ~1730, also custom uploads ~1344 and ~1842), so it falls into a hard-coded table that is wrong for 12 of m01..m15 (only m05, m11, m12 match).
Spec: parse `Music_Track:` next to `msaDescription()` in all three places and delete the fallback table. Tracks 0 currently become 02; what retail plays for 0 was not established (there is no Track00).

## 5. Voice-over scripts (`.slc`)

### File format

`u32 n` + `n * char[40]` engine function names (135); then `u32` + 40-byte labels; `u32 68` + 40-byte WAV names (table at `0x16a4`); object tables; finally `u32 count` + `count` instructions of `{u32 op, i32 arg}` (code at `0x2910`: 3,804 instructions in `mbrawl`, 4,070 in `mpotat`). Ops as used here: `1` push constant, `5` push local, `4 k` set argument k, `13 n` call engine function n, `9` jump if false, `8` call, `10` jump, `6` function entry.

`cb(i)` plays entry `i` of the WAV table (inferred: 68 entries, indices 0..67 all used). `mbrawl.slc` and `mpotat.slc` have identical WAV tables. `mpotat` adds only AI potato behaviour (`isPotato`, `whoHasPotato`, `nearestPotatoTarget`, `evade`).

### Triggers

| `cb` | WAVs | Trigger in `mbrawl` |
|------|------|---------------------|
| 0, 1 | `an103v17`, `an103v18` | intro, at nav radius 275 then 175 |
| 2, 3 | `gnskyv15` | a shot opponent: hit by a particular id, then timed |
| 4, 5 | `an103v06`, `an103v07` | same actor below the HP threshold |
| 6..10 | `gntauv61`, `62`, `gntaua63`, `gntauv64`, `65` | one at random on a death that then ends the match (`failAllObj(3)`) |
| 11, 12 | `gnskyv27`, `gntauv96` | both, on another death that ends the match |
| 13..17 | `gnoklv02`, `gncopv00`, `gnsssv03`, `gncopv01`, `02` | bot A: random line when in vehicle or attacked |
| 23..31 | `an005v15..v23` | bot B, same pattern (random 1 of 9) |
| 37..42 | `an113v08..v13` | bot C (1 of 6) |
| 48..52 | `gnsssv01`, `gncopv01`, `gnsssv03`, `gncopv02`, `gnoklv02` | bot D (1 of 5) |
| 18..22, 32..36, 43..47, 53..57 | `gntauv89..93` | reply to bot A/B/C/D |
| 58..65 | `an118v02,04,08,09,10,11,12,13` | random 1 of 8 when attacked, airborne or flipped; then a cooldown `timeGreater(.,80)` (units not established) |
| 66, 67 | `an118v03`, `an118v05` | random follow-up to 58..65 |

Which vehicle each script function is bound to was not decoded, so "bot A..D" are script slots, not names.

**Unwired in our code (21):** `an103v06`, `an005v15..v23`, `an113v09..v13`, `an118v09..v13`, `gnsssv01`.

**No mode announcements here.** Neither script has Capture the Trout, Kill Fest, "scored" or potato-explosion cues, and there is no CTF `.slc`. Our `AnnouncerEvent` mapping (`i82-audio/src/lib.rs` ~294) reuses these taunt lines; the scripts do not support that mapping. I did not listen to any WAV, and did not search `I82ShellDll.dll` for announcement cues.

## 6. Camera, mirror, binoculars, targeting

`bindings.def` (confirmed):

| Action | Key | Ours |
|--------|-----|------|
| Interior / Chase / Target / Cinematic View | F1 / F2 / **F3** / F4 | F3 = Hood, with a comment wrongly calling it retail (`client/lib.rs` ~1540) |
| Look Left / Right / Back | Left / Right / Down arrow | |
| Enemy / Friendly Target | E / F | we cycle all on T |
| Special Use / Cycle | Right Alt / Right Shift | |
| Special 1..5 | 7 8 9 0 - | |
| Hardpoint 1..6 Fire | 1..6 | |

- Binding registration: `0x100f7cb0..0x100f8200` (`Toggle Binoculars` stored at `0x102ee9b0`).
- `RearViewMirror` is a config key (`0x1026d390`, written at `0x10071bde`).
- The level scripts give FOV in hundredths of a degree (`camSetFOV(4500)`), which suggests but does not prove the engine's unit.
- **Not recovered:** default FOV, binocular FOV, look-angle values, mirror rendering, Target View camera offsets and the E/F selection rule. These need the action handlers traced from the registered slots; no constants here are safe to ship as "retail".

Spec: rebind F3 to a target view and move Hood elsewhere; add E (enemy) and F (friendly) with team filtering. Camera distances and FOVs will be our own values and should be labelled so.

## 7. Wave 22 order

| Lane | Items | Files |
|------|-------|-------|
| A | N-1, N-2 | `i82-sim/src/vehicle.rs`, `lib.rs` specials |
| B | T-1 (after A, shared `sim`), server/renderer turret angles | `weapons.rs`, `i82-render/src/model.rs` |
| C | M-1 | `web/app.js` |
| D | F-1 | `i82-ui` |
| E | H-1 lamps and mph digits | `i82-render`, client |
| F | V-1 | `i82-audio`, preload list |

Reverse-engineering still owed: self-righting and air damping, LARS no-target and lock gating, gauge-to-node binding, mirror/binocular/target-view constants.
