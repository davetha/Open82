# Enhanced Graphics v5 (Photoreal): research and implementation

v5 adds seven opt-in realism layers on top of Enhanced v4. Every layer is computed at load time or
on the GPU from the original 1999 textures, meshes, `.msa` lighting and weather. No replacement art
ships. All layers default to `false`, and Classic 1999 is unchanged.

## What v4 already does

2x/4x texture upscaling, mipmaps with 16x anisotropy, multi-scale normal maps, map-load ray-traced
sun shadows, RTAO and one-bounce GI, Catmull-Rom terrain, PN-triangle peds and cars, sky IBL, Bloom,
FXAA and CAS. Desktop adds SSAO, SSR, contact shadows, motion blur and optional Solari ray tracing.

What still looked artificial:

- Every ground texture used one of three fixed roughness values.
- Surfaces were flat at close range.
- Rain arenas (m07, m15) were bone dry.
- Distant terrain met the horizon in a hard band (m10).
- Explosions, fires and missiles lit nothing around them.

## The v5 layers

| Bit | `RealismOptions` field | CLI name | Web toggle | What it does |
|---|---|---|---|---|
| 0 | `pbr_materials` | `pbr` | `opt-gfx-pbr` | Per-texel roughness, metal and cavity AO |
| 1 | `parallax_relief` | `parallax` | `opt-gfx-parallax` | Parallax occlusion on ground, roads and walls |
| 2 | `paint_flake` | `flake` | `opt-gfx-flake` | Metallic flake under a smooth clearcoat |
| 3 | `wet_surfaces` | `wet` | `opt-gfx-wet` | Darker, glossier surfaces in rain and snow arenas |
| 4 | `aerial_haze` | `haze` | `opt-gfx-haze` | Aerial perspective and sun glow in daylight arenas |
| 5 | `dynamic_lights` | `lights` | `opt-gfx-lights` | Pooled combat lights, HDR lamps and neon |
| 6 | `cinematic_grade` | `grade` | `opt-gfx-grade` | Exposure, contrast, vignette, slight lens fringe |

All seven run on WebGL2 and native, so none needs a platform gate.

Three more layers are desktop only and never part of Photoreal or `all`. The browser build logs a
warning, turns them off, and shows "Desktop only" in the options menu.

| Bit | `RealismOptions` field | CLI name | What it does |
|---|---|---|---|
| 7 | `neon_lights` | `neon` | Signs, lit windows and street lamps light night arenas |
| 8 | `wet_streets` | `wetstreets` | Damp, puddled streets in every night arena, not only rainy ones |
| 9 | `temporal_aa` | `taa` | Temporal anti-aliasing |
| 10 | `real_sky` | `sky` | Physically based sky, clouds, distant ranges, and the light that comes from them |
| 11 | `fine_ground` | `ground` | Original ground colors at a natural scale with generated relief |
| 12 | `ground_cover` | `cover` | Grass, dry shrubs and stones, without collision |

How to turn them on:

- **Web:** choose "Enhanced v5 (Photoreal)" or tick individual layers. Choices persist in
  `localStorage` under `i82_gfx_<name>`. The page passes them as a bit mask in the eighth argument
  of `set_graphics_options`.
- **Desktop:** `--photoreal-graphics` turns on v4 plus every layer. `--realism pbr,wet` picks layers
  and overrides the Photoreal set. `night` adds `neon` and `taa`. The full look is
  `--ultra-graphics --photoreal-graphics --realism all,night`. Only `wetstreets` makes dry levels wet.
  `world` adds `sky`, `ground`, `cover` and `taa`: `--realism all,world`. These need v4 lighting.

Changing any layer except `grade` and `taa` needs an arena reload. HDR lamps only bloom when v4 lighting is on.

### 1. Material intelligence

The game's authors already labelled their surfaces. Terrain names carry `terr_sq.def` surface IDs
(`AS` asphalt, `SL` ice lake, `MR` marble), and prop names carry material codes (`a_wd…` wood,
`a_st…` steel, `la_br…` brick). Those codes choose a material class. The pixels supply the detail:

- A band-pass of luminance removes baked shading and leaves crack- and pebble-scale height.
- On paved and built surfaces only the dark or minority tone recesses, so lane paint stays flush.
- Brick mortar recesses whether it is lighter or darker than the brick.
- Warm, saturated texels on metal become matte rust. Dark, featureless texels on towers become glass.

Occlusion, roughness and metal share one RGBA8 texture. Its mips use Toksvig's method: where the
normal map averages out, roughness rises, so distant ground does not sparkle.

### 2. Parallax relief

Depth is 3 to 11 cm on a 16 m ground quad, which keeps the effect below a pixel in the distance. Two
details matter:

- MRM quads rotate and mirror their tiles, so depth tapers to zero at each tile border.
- Bevy's parallax expects the opposite tangent handedness from this renderer. Relief meshes flip
  tangent `w`, and their material sets `flip_normal_map_y`, so normals are unaffected.

Cutouts, glass, unlit art, vehicles, animated props and Solari mode skip relief. The march uses 20
layers on native and 8 in the browser.

### 3. Paint flake

Random micro-tilts go into the paint normal map. The retail TGA alpha (the shine mask) excludes
rubber and chrome, and dark neutral texels exclude painted-on windows. Bevy shades the clearcoat with
the geometric normal, so the coat stays smooth over the sparkle.

### 4. Wet weather

Based on Lagarde's wet-surface model: porous surfaces darken and all surfaces gain gloss, with a
clearcoat acting as the water film. Wetness comes from the `.msa` weather record: rain and
thunderstorm 1.0, snow 0.3, everything else 0.

### 5. Aerial haze

Exponential fog with blue scattering out faster than red replaces the linear ramp. A
vertex-colored sky shell adds the matching horizon band and sun glow. Night and storm arenas (m04,
m05, m07, m09, m12, m15) keep the 1999 linear ramp, because black haze hid their streets and thinner
haze exposed far hills the original fog concealed. The sun glow fades out underground.

### 6. Dynamic lights

Explosions, muzzle flashes, missiles, flares, fire patches, burning hulks, NO2 and brake lights
compete for a fixed pool of unshadowed point lights: 16 on native, 6 in the browser. Selection is by
brightness over distance. Solari mode does not use the pool.

### 7. Cinematic grade

Bevy switches its shadow, midtone and highlight sections at hard thresholds. Different values per
section visibly posterized m05's asphalt, so v5 uses one shared curve.

### 8. Neon, wet streets and temporal anti-aliasing

All of it is in [`night.rs`](../crates/i82-render/src/night.rs).

- **Lights:** each glowing texel of the original signs, and each lit window, adds its color and area.
  Nearby patches of similar color merge into one point light. Street lamps use the retail
  `h_lgtc` cone, which the game never draws. t01 gives about 4,300 lights. The 144 that matter most to
  the camera are on, and they fade instead of popping. They cast no shadows, so light can pass
  through walls.
- **Walls:** Vegas walls ship unlit, so no light could reach them. Painted walls become lit; signs
  stay self-lit. In levels with 12 or more lit buildings, moonlight and sky light are lowered.
- **Dry streets (the default):** paved ground is rough, so lights make soft pools and no mirror
  images. Its generated relief is also flattened, because raking light made roads look rippled.
- **Wet streets:** with `neon` on, night levels whose authored weather is rain (m07, m15, t14) get
  damp asphalt with patchy puddles. `wetstreets` does the same on dry levels. Grip and weather do
  not change. Bevy's screen-space reflections only see deferred surfaces, so wet streets render
  solid materials deferred. Car paint stays forward because the G-buffer has no clearcoat, so cars are missing from
  reflections. Off-screen objects are missing too.
- **`--ultra-graphics` alone** also turns on screen-space reflections, but nothing is deferred there,
  so they show nothing. That is unchanged.
- **Hardware ray tracing** turns all three off with a warning.

### 9. Outdoor world (desktop, `world`)

Everything is generated at map load from the original level files, in `outdoor/`.

- **Sky:** the painted 1999 sky decides the mood (day, low sun, overcast, storm or night), the cloud
  cover and part of the hue. Day skies come from single scattering plus Hillaire's multiple-scattering
  term. Clouds are ray-marched once into a panorama and drift by crossfading, so they do not change
  shape. Generated ranges replace the painted horizon strip, except at night. City nights keep their strip.
- **Light:** sun color, ambient light, reflections, fog color and exposure all come from that sky.
  The compass direction of the sun never changes. On red levels the light stands a few degrees
  higher than the drawn sun, or no light would reach the ground between the hills.
- **Least brightness:** `DARKEST_DAY`, `DARKEST_STORM` and `DARKEST_NIGHT` in `outdoor/sky.rs` set
  the light on average ground, and near-black asphalt and turf art is lightened up to 1.9 times.
  Under a roof (t03 starts in a tunnel) the ambient light rises as the eye adapts.
- **Fog:** exponential-squared with the authored end distance, so sight lines do not grow. The
  generated ranges start as hazy as the arena's own hills where the fog ends, in the same color.
- **Ground:** natural tiles are drawn again every 6.5 m instead of 16 m, from two shifted copies.
  Transition tiles keep their shape. Paving and roads keep their artwork and lose the stretched relief.
- **Cover:** placed by ground code, slope, roads, buildings and water, from a hash of the position.
  Plants stay under 0.62 m and stones under 0.2 m because cars drive through them.
  Everything shrinks into the ground before the edge of its range, so nothing pops.

Each layer logs why it is off: browser build, hardware ray tracing, or v4 lighting off.

## Evaluated and not included

| Option | Why not |
|---|---|
| Volumetric sun shafts | Built and tested on desktop in m02, m03, m05, m06 and m10. No shafts were visible: the suns sit about 55 degrees up and shadow maps end at 128 m. It only darkened the image. |
| Bevy procedural atmosphere | Has no clouds, and is not available on WebGL2. The `sky` layer computes its own. |
| SSAO, SSR, contact shadows | Already in `--ultra-graphics`. |
| Auto-exposure | Needs compute shaders, and would pump between neon and black sky. |
| Separate clearcoat textures | Exceeds WebGL2's texture-unit limit with IBL and shadows. |

## Known v4 issue, left unchanged

`build_mipmapped_rgba8_image` treats every linear texture as a normal map. v4's metallic-roughness
textures therefore get wrong values in every mip below the first. Fixing it would change v4 and
Classic car shine, so v5 uses its own mip builder and v4 is untouched.

## Verification

- Unit tests cover defaults, bit order, determinism, odd sizes, tile-border pinning, wet response,
  roughness mips, flake masking, haze, light selection and the light pool.
- Retail-data tests build every ground texture in m10, m05, m01 and m07, and spawn m10, m05 and m01
  in both Classic and v5.
- Before-and-after screenshots came from a software Vulkan renderer. In Classic, m10, m05, m01 and
  m07 were pixel-identical outside one animated HUD strip, which also varies between runs of the
  unmodified build. Enhanced v4 matched its baseline the same way.
- Not measured: frame rate on real GPUs, and rendering in a real WebGL2 browser.

## Sources

- S. Lagarde, "Water drop 3b: Physically based wet surfaces" (2013).
- M. Toksvig, "Mipmapping Normal Maps" (2005).
- Bevy 0.20.1 source: `parallax_mapping`, `fog`, `tonemapping`, `volumetric_fog`, `effect_stack`.
- Retail data: `terr_sq.def`, `.msa` world records, vehicle paint TGA alpha.
