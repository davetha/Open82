# Parity audit, Wave 24: rendering, terrain, sky, materials, VFX, HUD font

Method: static disassembly of `.game-data/re/i82sim.unpacked.dll` (base `0x10000000`), plus retail assets extracted from the ZFS archives to a temp directory. Nothing was run in retail or in our build, and no source changed. Line numbers are as of this audit; Wave 24B is editing concurrently, so re-check them.

Labels: **C** Confirmed (read directly from DLL, data or our code), **I** Inferred, **NR** Not Recovered.

## 0. Priority

| # | Gap | Impact | Label |
|---|---|---|---|
| 1 | Terrain tile rotations 1 and 3 are swapped | Very high, every map | C |
| 2 | Horizon ring is about 3.5x too short and repeats 3x instead of 4x | High | C |
| 3 | Thunderstorm (m07, m15) and snow (m13) flags are never parsed | High | C |
| 4 | Water plane stretches the environment map once over 4096 m | High on m02, t03, t04 | C (ours), I (retail look) |
| 5 | Material animations: flipbooks become fast scrolls, scale ignored | Medium-high | C |
| 6 | Cars and env-mapped props get no `Reflection_Map` | Medium-high | C (ours), I (retail blend) |
| 7 | HUD ignores `font.tga`/`font.met` | High (visual) | C |
| 8 | Underground keeps surface sun and fog range | Medium | C |
| 9 | Missiles have no trail; retail trail textures unused | Medium | C / I |
| 10 | Roads are 4.5 m per lane; retail is 5.0 m | Low | C |
| 11 | Sky dome V mapping differs | Low-medium | C |
| 12 | Street-lamp glow nodes (`H_LGTC`) hidden; `litebeam.tga` unused | Low-medium | C / I |
| 13 | `MAT_FLAG_CLAMP` ignored; ambient and sun clamped | Low-medium | C |

## 1. Terrain, roads, water

### 1.1 Tile UV rotation (top fix)

`terrain.rs` `transform_quad_uv`: **cases 1 and 3 are swapped** (**C**, from data).

Test: for neighbouring cells that use different blend textures, compare edge pixels (mean absolute RGB difference, lower is better).

| Map | Ours | Rot 1↔3 swapped |
|---|---|---|
| m13 | 75.07 | 23.34 |
| m10 | 34.75 | 15.99 |
| m02 | 25.67 | 16.61 |
| m06 | 23.82 | 19.13 |
| m01 | 15.18 | 10.49 |

A free search over all 8 orientations for each of the 16 `(flip_u, flip_v, rot)` keys, from 12 starting tables, lands on exactly the swapped table on m13, m02 and m06. On m10 and m01 a few rarely used keys differ, with a score within 0.04. Flip order and quadrant order in our code are correct.

Fix: exchange the bodies of `1 =>` and `3 =>`. Add a seam-score test on m13 (threshold about 40). The DLL terrain renderer was not read.

### 1.2 Geometry, lighting

- **C** Every tile in the sampled maps is `grid_dim` 3 with 16 m cells, so one texture per cell is right.
- **NR** Diagonal bit. Our reading picks the flatter diagonal in only 55 to 58% of non-tied cells. Other bit orders score about the same, so this proves neither right nor wrong. Do not change it without DLL evidence.
- **C** Normals come from the MRM normal table. No terrain vertex colours are parsed or used.
- **NR** `Light_Object` `prelight` baking. Terrain mipmaps: we upload one mip level; retail behaviour not checked.

### 1.3 Roads

- **C** Retail full width is `lanes * 5.0` (`0x100a5975` × `0x1022f0b0` = 5.0, halved inside `0x100a6b50`). Ours `lanes * 4.5` (`terrain.rs:211`).
- **C** Textures used: `ra11_a11`, `ra22_a22`, `ra42_a42`, `ra62_a62`, `rd22_d22`, `rt11_t11`; all run along V, which matches ours.
- **NR** Retail V repeat length, lift above terrain, subdivision count.

### 1.4 Water

- **C** Every MSA has `Water_Level 0.50` (m10, m11: 0.00), alpha 128, **no water texture**.
- **C** Height samples below water: m02 62.6%, t03/t04 49.6%, t09 1.8%, t21 1.3%, m06/m07/m15/t11 under 0.3%, m04/m09 0.06%, m13 0%. The "7 wet arenas" premise does not hold: among the shipped `m` maps only m02 is substantially wet.
- **C** `scene.rs:487-525` falls back to `Reflection_Map` (a 128×128 sphere map) as an ordinary planar texture with UV 0..1 across the whole 4096 m plane.
- **C** There is no water UV scroll. `animate` code (`i82-client/src/lib.rs:3537`) only bobs the plane ±0.06 m.
- **C** Retail has a `WaterReflections` option (`0x1026d3a8`) and parses `Water_Anim_Rate`/`Water_Tidal_Rate`.
- **NR** Retail water mesh, UVs, scroll speed and blend. **I** The reflection map is view-dependent there.
- Recommended: sample the map by reflected view vector (same code as §3.2), alpha 128/255.
- `wfx_wake.tga` (wake outline) and `wfx_rain.tga` (ripple ring) load together at `0x1019cbc5`/`0x1019cc92` (**C**): retail water effects. We use `pfx_wtrail.tga`.

## 2. Sky, horizon, weather, lighting

### 2.1 Horizon (`0x100aace0`, built from `0x100a9500`)

- **C** A 16-segment ring on the unit sphere, 22.5° per segment. Vertices are normalised `(x, ±h/2, z)` with `h = Horizon_Height`, so it spans elevation **±atan(h/2)**: ±8.5° at 0.3, ±14° at 0.5, ±19° at 0.7.
- **C** Each segment takes half the texture width. Segment pairs alternate between the top and bottom 128-row strips. One strip covers 45°, both cover 90°, so the pair **repeats 4 times**.
- **C** Ours (`sky.rs`, `build_horizon_ring_mesh(3100, -90, h*760, 64, 3.0)`): at h=0.3 it spans about −1.7° to +2.6°, and repeats 3 times.
- Fix: half-height `radius * h/2`, centred on camera height (`y_offset` 0), `repeat_u` 4.0. Keep the stitched 512×128 image.
- **NR** Which strip is at azimuth 0; any exact vertical offset.

### 2.2 Sky dome (`0x100a9990`)

- **C** 16 sectors, 8 elevation steps of 11.25°, hemisphere only. `u = sector * 0.25` (4 repeats, ours matches). `v = 1 - sin(elevation)`.
- Ours: elevation linear, `v = (1 - v_frac) * 1.12` clamped. At 45° ours is about 0.47, retail 0.29.
- **C** The object's update (`0x100a979f`) places it at camera height minus 10.0. **NR** dome radius, so the angular effect is unknown. **NR** cloud scrolling.

### 2.3 Weather (missing entirely)

- **C** Bare keywords in `World_Data`: `Weather_Thunderstorm` (m07, m15, t14), `Weather_Snowing` (m13, t12). The DLL also accepts `Weather_Raining`, `Weather_Windy`, `Weather_Bugs` (table `0x1026f9f0`, ids `0x37..0x3b`); no shipped MSA uses them.
- **C** `ascii/msa.rs` `parse_world_data` skips lines without a key/value pair, so all are dropped. No rain or snow code exists in our crates.
- **C** `0x100c957c`..`0x100c95bc`: mode 1 or 2 starts looping `envrain2.wav`. Textures `pfx_rain`, `pfx_snow`, `wfx_rain` exist.
- **NR** Particle counts, fall speed, wind, lightning timing and colour. Tune by eye and say so in code.

### 2.4 Lighting, fog, reflections

- **C** `sky.rs` clamps diffuse to 0.45..1.5 and ambient brightness to 380..950. Retail values go down to diffuse 0.1 (t09, t21) and ambient 0.15 (m07, m15), so storm and night contrast is flattened.
- **C** Underground (`i82-client/src/lib.rs` ~4570): ambient and fog colour blend; fog start/end (`Underground_Fog_Min/Max`, e.g. m01 75/150 vs surface 150/200), the directional sun and `Underground_Clipping_Plane` do not change. `Underground_Light_Diffuse` is unused.
- **C** `Fog_Intensity` (0.0 on m12, 0.5 on several) is parsed and unused. **NR** its retail formula.
- Fog scale 2.5 by default is a deliberate modern option, with `authentic_1999_fog` for retail ranges. Not a gap.
- **C** `Reflection_Map` per map: `envtest1.tga`, `envtest2.bmp`, `lvenv.bmp` (Vegas), `rainenv.bmp` (storm), `a49agenv.bmp`. All are round sphere maps.
- m05 is not an underground map by our detection (`Fog_Altitude -10`); m04, m08, m09 are (**C**).

## 3. Vehicle and prop materials

### 3.1 Flag census (608 SBX files)

| Flag | Materials | Ours |
|---|---|---|
| `0x4` two-sided | 2266 | done |
| `0x80000` unlit | 633 | done |
| `0x100` "additive" | 203 | treated as self-lit |
| `0x200` clamp (142 of them also carry `0x400`) | 142 | **ignored**, textures repeat |
| `0x800` env map (all 103 have `reflectivity > 0`) | 103 | metallic 0.22 hack |
| `0x40` | 35 | unknown (**NR**) |
| `0x1` alpha test | 1 | done (texture alpha also used) |

### 3.2 Env map and chrome

- **C** No environment light or reflection shader exists. `SbxMaterial.reflectivity` (0.25 on the car bodies checked) is never read. With `metallic 0.22` and no environment, paint only gets darker.
- Recommended: a small `ExtendedMaterial` for `0x800` that samples the arena's sphere map by view-space normal and mixes it by `reflectivity`. This avoids converting sphere maps to cubemaps for `GeneratedEnvironmentMapLight`. **I**: retail's exact blend was not read.

### 3.3 Material animations (`model.rs` `derive_uv_scroll_speed`)

- **C** Key value is `[u_off, v_off, u_scale, v_scale]`; key times are seconds (`param1` = first, `param2` = last on samples).
- **C** `0xF002` tracks are step flipbooks (doors, `la_vdwl1`, neon `lv_ngzir` uses `0x7002`). Their first and last offsets are often equal, so ours takes the first nonzero window (−0.5 over 0.03 s) and scrolls at about 16 UV/s.
- **C** Scale values such as 0.39, 0.25 and 0.02 (`lv_ng009`, `lv_ng024`) are dropped. Anything unrecognised scrolls at `(0, 0.35)`.
- Fix: sample keys by time modulo duration and write `uv_transform` with offset and scale. Hold-then-jump pairs are already encoded as two keys 0.033 s apart, so linear sampling works (**I**).

### 3.4 Lamps, shadows, LODs

- **C** `H_LGTC` nodes (7 models: `a_pklit1..3`, `a_pstlg1`, `a_milgt1`, `a_bldlmp1`, `crobot`) are skipped by `should_render_node`. The DLL turns `H_LGT` + `C`/`S` nodes into light objects with `litebeam.tga`, a soft white disc (`0x1010c4f0`..`0x1010c5bb`). **I**: it is a lamp glow billboard. Additive billboard at the node is the cheap equivalent.
- `shadowmp.tga` car shadow, brake/tail/head flares, `H_DEAD` ruins and `H_CHUNK` debris are implemented. **NR**: retail shadow projection onto slopes and light anchor offsets.

## 4. VFX textures

| Texture | Looks like | DLL use | Ours | Proposal |
|---|---|---|---|---|
| `tfx_irm` | grey smoke | `0x1018a0f9` (**C**) | unused | IR missile trail (**I**) |
| `tfx_radm` | pink smoke | `0x10198582`, near `trails.tga` (**C**) | unused | radar missile trail (**I**) |
| `tfx_havk` | blue ring | `0x1018db23` | uses `tfx_havik` | check which is visible in retail (**NR**) |
| `tfx_mgma` | orange ring | effect table only | unused | magma Karpoon (**I**) |
| `tfx_chip` | green ring | effect table | used | none |
| `chipgas` | yellow-green, half alpha | `0x101a2fc1`, beside `chiphiss.wav`, `cough.wav` (**C**) | unused | gas cloud on Chip Karpoon hit |
| `pfx_firx` | white puffs | `0x1018d9d2` | unused | Fire-X burst (**I**) |
| `wfx_bul1` | 8×8 bullet dot | `0x10180a61` | unused | tracer/impact (**I**) |
| `wfx_wake`, `wfx_rain` | wake, ripple | `0x1019cbc5`+ | unused | water effects (§1.4) |
| `litebeam` | white disc | 5 sites | unused | lamps (§3.4) |

Order by visible payoff: missile trails (none today; only fire, smoke, NO2, dust, wake particles exist), rain/snow, chip gas, Fire-X, lamp glow. NO2 flames already use `pfx_flam.tga`; no better retail texture was identified. **NR** for every retail emitter: rate, size, lifetime, blend.

## 5. HUD font and Hot Potato number

### 5.1 Retail rules

- **C** Draw text `0x101438d0`; line widths `0x10143160`. Advance = glyph `width` × scale. `\t` = 8 × space width, literal `\n`/`\t` two-character escapes are honoured, byte `0x0A` breaks the line.
- **C** Atlas: 256×256, 16×16 cells, 32-bit alpha. `font.rs` already applies the loader fix-ups and `uv_top_origin()`.
- **I** `x_offset` shifts the quad without changing the advance; `height` is the line and quad height. Confirm visually.

### 5.2 Bevy 0.20 design

Use plain UI nodes, no new shader or text pipeline.

- Component `BitmapText { text: String, scale: f32, color: Color }` on a `Node`.
- One system on `Changed<BitmapText>` rebuilds children: one absolutely positioned `ImageNode` per glyph with `rect: Some(glyph pixel rect)` (`bevy_ui-0.20.1/src/widget/image.rs:40`), `color` as tint, size `16 × scale` (check against `width`/`height`). Set the parent's width and height from the metrics so layout still works.
- Reuse child entities and only update `rect`/position, since timers change every frame. Shadow = a second dark glyph offset by 1 px.
- Zero regression: keep the existing `Text` path when `HudArtwork` has no font, and log it once. Migrate one `HudTextRole` at a time, keeping a single source string so tests can read it. The existing test `hud_renders_bitmap_captions_when_loaded_and_falls_back_to_text` shows the pattern.
- The bitmap captions from `wpnicon2.bmp` stay as they are. The scoreboard aligns columns with spaces, which breaks with a proportional font: place its columns explicitly or leave it for last.
- Add `font.tga`/`font.met` to the WASM prefetch list in `i82-client`.

### 5.3 Hot Potato countdown (`0x100888ab`..`0x10088a35`)

- **C** Text is `"%.0f"` of the remaining time. Green `0xFF00FF00` while above T/2, yellow while above T/4, then red; at ≤10 s the alpha toggles (`0xFFFF0000`/`0x00FF0000`) on a 0.5 s rhythm.
- **C** It is drawn with the 2D font renderer, not a 3D mesh. It is shifted left by half the text width; a vertical factor 0.055 and text height are used.
- Design: project `potato.position` with `Camera::world_to_viewport` (the client already does this for target boxes) and place a `BitmapText` there; hide when behind the camera.
- **NR** Exact world/screen anchor offset and font scale.

## 6. Wave 25 lanes

| Lane | Work | Files | Check |
|---|---|---|---|
| A. Terrain | §1.1 rotation swap, road 5.0 m | `i82-render/src/terrain.rs` | seam-score test on m13 |
| B. Sky and light | §2.1 horizon, §2.2 sky V, §2.4 clamps and underground range/sun | `sky.rs`; underground block in client `lib.rs` | elevation/UV unit tests |
| C. Weather | parse bare flags; rain, snow, `envrain2.wav` | `ascii/msa.rs`, new `i82-client/src/weather.rs` | parser test on m07/m13/m15 |
| D. Materials | keyframe sampling, env sphere map, clamp, lamp glow, then water using the same map | `model.rs`, `texture.rs`, `scene.rs`, client animate system | flipbook sampler test; visual |
| E. VFX | missile trails, chip gas, Fire-X, ripples | new `i82-client/src/vfx.rs` preferred | typecheck; visual |
| F. HUD font | `BitmapText`, potato number | `i82-ui` (new module), client prefetch | layout test with real `font.met` |

Order and conflicts: A is tiny and independent; do it first. B, C, D and E all touch `i82-client/src/lib.rs`, so keep each touch to a registration line or one function and merge in that order. F is independent of A to E but waits for Wave 24B to finish in `i82-ui` and client `lib.rs`.

## 7. Not audited

Cockpit gauge art, menus, particle behaviour in retail, camera FOV, retail draw distance, and any side-by-side screenshot comparison.
