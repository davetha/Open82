# Classic Activision Vehicular-Combat Reimplementation Blueprint (Interstate '82 & Interstate '76)

> **Purpose**: A concrete, copy-paste-ready engineering guide based on our working **Interstate '82** Rust reimplementation, adapted so you (or a coding agent) can follow the exact same blueprint to build **Interstate '76 (+ Nitro Pack)** natively for **Windows / macOS / Linux** *and* **WebAssembly (WebGL2/WebGPU)** with modern multiplayer, original assets, custom maps, and automated screenshot verification.

---

## 1. Non-Negotiable Ground Rules (Feed These Straight to Your Agent)

1. **Never ship copyrighted assets** in git. Keep extracted game files in a gitignored `.game-data/` directory.
2. **Require an already-extracted game directory** (do not put `.exe` installer unpacking in the app). Support two interchangeable base asset sources:
   - Local extracted directory (`--game-dir /path/to/game` on native; browser folder picker on web)
   - Optional HTTP-hosted extracted directory (`--assets-url https://...` using HTTP `Range` or an integrated `axum` server)
3. **Never write 3D rendering code until Phase 0 hits 100% parse coverage (0 errors)** across every single shipped file in the game's archives (`inspect verify <game-dir>`).
4. **Keep pure-Rust crates (`formats`, `vfs`, `inspect`) completely free of Bevy**. They compile in <1 second and keep reverse-engineering fast.
5. **Verify both native AND `wasm32-unknown-unknown` at the end of every phase**, and verify every visual phase with **automated offscreen PNG screenshots** (`--screenshot out.png`).
6. **Check real engine binaries & test data instead of guessing**:
   - Verify terrain X/Z axis orientation by checking placed object Y heights against `terrain.sample_height(x, z)` (median `|dy|` must be ~`0.00 m`).
   - Verify mesh triangle winding by computing `(v1 - v0).cross(v2 - v0).dot(stored_normal)` on a real car mesh before rendering.
   - Verify binary parsers consume **exact EOF (`remaining == 0`)** on 100% of corpus files.

---

## 2. Exact Pinned Rust Stack & Config (Zero Version Conflicts)

Weaker models frequently hallucinate old Bevy 0.12–0.15, Axum 0.7, or mismatched crate versions. Pin these exact versions (all verified compatible on Rust `1.97+` / `1.100`):

### `.cargo/config.toml` (Linux fast builds + shared cache across parallel workers)
```toml
[build]
rustc-wrapper = "/usr/bin/sccache"   # optional; omit if sccache is not installed

[env]
PKG_CONFIG = "/usr/bin/pkg-config"   # avoids Homebrew pkg-config shadowing system libs on Linux

[target.x86_64-unknown-linux-gnu]
linker = "clang"
rustflags = ["-C", "link-arg=-fuse-ld=/usr/bin/mold"]
```

### Root `Cargo.toml` (Workspace)
> **CRITICAL BEVY 0.20 TRAP**: Do **NOT** enable `smaa_luts` or `tonemapping_luts` in Bevy `0.20.1` — they pull in `ktx2` → `zstd` → `ruzstd ^0.9.0` which fails Cargo version resolution. Use the exact feature list below.

```toml
[workspace]
resolver = "2"
members = [
    "crates/i76-formats",
    "crates/i76-vfs",
    "crates/i76-inspect",
    "crates/i76-render",
    "crates/i76-server",
    "crates/i76-client",
    # Add in Phases 2-3: "crates/i76-sim", "crates/i76-audio", "crates/i76-ui"
]

[workspace.package]
edition = "2024"
license = "MIT OR Apache-2.0"
version = "0.1.0"

[workspace.dependencies]
axum = "0.8"
bevy = { version = "0.20", default-features = false, features = [
    "std",
    "async_executor",
    "bevy_asset",
    "bevy_color",
    "bevy_core_pipeline",
    "bevy_gizmos",
    "bevy_image",
    "bevy_log",
    "bevy_mesh",
    "bevy_pbr",
    "bevy_picking",
    "bevy_post_process",
    "bevy_render",
    "bevy_scene",
    "bevy_sprite",
    "bevy_state",
    "bevy_text",
    "bevy_ui",
    "bevy_ui_render",
    "bevy_window",
    "bevy_winit",
    "default_font",
    "multi_threaded",
    "png",
    "x11",
    "wayland",
    "webgl2",
] }
# Phase 2-3 crates (all verified Bevy 0.20 compatible):
# avian3d = "0.8"
# lightyear = "0.31"
# bevy_enhanced_input = "0.27"
# bevy_egui = "0.43"
# bevy_kira_audio = "0.27"
clap = { version = "4.5", features = ["derive"] }
ehttp = "0.8"
glam = "0.34"
image = { version = "0.25", default-features = false, features = ["bmp", "tga", "png"] }
serde = { version = "1.0", features = ["derive"] }
serde_json = "1.0"
sha2 = "0.11"
thiserror = "2.0"
tokio = { version = "1", features = ["macros", "rt-multi-thread", "net", "signal", "fs"] }
tower-http = { version = "0.6", features = ["cors", "compression-gzip", "compression-br", "fs"] }
wasm-bindgen = "0.2"
web-sys = { version = "0.3", features = ["Window", "Location", "UrlSearchParams", "Document", "HtmlCanvasElement"] }
console_error_panic_hook = "0.1"

[profile.dev]
opt-level = 1

[profile.dev.package."*"]
opt-level = 3
```

---

## 3. API Cheat Sheet (Fixes the Top Mistakes Weaker Models Make)

### Bevy `0.20` (Do NOT Use Bevy 0.13/0.14 Patterns!)
- **Meshes & Materials**: Use `Mesh3d(handle)` + `MeshMaterial3d(mat_handle)` + `Transform::from_xyz(...)` — **`PbrBundle` and `Camera3dBundle` no longer exist**.
- **Parent-Child Hierarchy**: Attach children via `ChildOf(parent_entity)` component — do not call deprecated `set_parent`.
- **Ambient Light**: Insert resource `GlobalAmbientLight { color, brightness, ..default() }` (in Bevy 0.20, `AmbientLight` is per-camera; `GlobalAmbientLight` is the global resource).
- **Camera + Distance Fog**:
  ```rust
  commands.spawn((
      Camera3d::default(),
      Transform::from_xyz(0.0, 20.0, 50.0).looking_at(Vec3::ZERO, Vec3::Y),
      DistanceFog {
          color: Color::srgb_u8(r, g, b),
          falloff: FogFalloff::Linear { start: 300.0, end: 800.0 },
          ..default()
      },
  ));
  ```
- **Custom Mesh Creation**:
  ```rust
  use bevy::asset::RenderAssetUsages;
  use bevy::mesh::{Indices, PrimitiveTopology};

  let mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
      .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions) // Vec<[f32; 3]>
      .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)     // Vec<[f32; 3]>
      .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)           // Vec<[f32; 2]>
      .with_inserted_indices(Indices::U32(indices));
  ```
  > **Winding rule**: Bevy is right-handed Y-up (`+X` right, `+Y` up, `+Z` toward viewer) with **counter-clockwise (CCW)** front faces. For horizontal upward-facing terrain/road triangles `(a, b, c)`, assert `(b - a).cross(c - a).y > 0.0` in a unit test!
- **RGBA8 Texture Creation**:
  ```rust
  use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
  use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

  let mut img = Image::new(
      Extent3d { width, height, depth_or_array_layers: 1 },
      TextureDimension::D2,
      rgba8_bytes,
      TextureFormat::Rgba8UnormSrgb,
      RenderAssetUsages::RENDER_WORLD,
  );
  img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
      address_mode_u: ImageAddressMode::Repeat,
      address_mode_v: ImageAddressMode::Repeat,
      mag_filter: ImageFilterMode::Linear,
      min_filter: ImageFilterMode::Linear,
      mipmap_filter: ImageFilterMode::Linear,
      ..default()
  });
  ```
- **Headless Offscreen Screenshot Capture (`--screenshot out.png`)**:
  ```rust
  use bevy::camera::RenderTarget;
  use bevy::render::RenderPlugin;
  use bevy::render::render_resource::{PollType, TextureFormat};
  use bevy::render::renderer::RenderDevice;
  use bevy::render::view::screenshot::{Screenshot, save_to_disk};
  use bevy::window::ExitCondition;
  use bevy::winit::WinitPlugin;

  let mut app = App::new();
  app.add_plugins(
      DefaultPlugins
          .set(WindowPlugin { primary_window: None, exit_condition: ExitCondition::DontExit, ..default() })
          .set(RenderPlugin { synchronous_pipeline_compilation: true, ..default() })
          .disable::<WinitPlugin>(),
  );
  app.finish();
  app.cleanup();
  let mut sub_apps = std::mem::take(app.sub_apps_mut());

  let mut target = Image::new_target_texture(1280, 720, TextureFormat::Rgba8UnormSrgb, None);
  target.asset_usage = RenderAssetUsages::RENDER_WORLD;
  let target_handle = sub_apps.main.world_mut().resource_mut::<Assets<Image>>().add(target);

  // Spawn scene + Camera3d with RenderTarget::Image(target_handle.clone().into()), then:
  // 1) Pump 2 warm-up updates + device.wgpu_device().poll(PollType::Wait { .. })
  // 2) Spawn Screenshot::image(target_handle) with .observe(save_to_disk(out_path))
  // 3) Pump 4 more updates so GPU readback flushes PNG to disk.
  ```

### Axum `0.8` (Asset Host Server)
- **Route parameters use braces, NOT colons**: `.route("/assets/file/{*name}", get(serve_file))` and `.route("/api/arenas/{id}", get(get_arena))`.
- **Never apply `CompressionLayer` to `206 Partial Content` HTTP Range routes** (`/assets/raw/{*path}`), or byte offsets for `.zfs` Range reads will break. Apply `CompressionLayer` only to `/assets/index.json`, `/assets/file/{*name}`, and `/api/*`.

### Lightyear `0.31` + Avian3D `0.8` (Phase 3 Multiplayer)
```rust
app.add_plugins(LightyearAvianPlugin {
    replication_mode: AvianReplicationMode::Position { sync_to_transform: false },
    ..default()
});
app.add_plugins(
    PhysicsPlugins::default()
        .build()
        .disable::<PhysicsTransformPlugin>()
        .disable::<PhysicsInterpolationPlugin>(),
);
app.component::<Position>()
    .replicate_filtered::<With<RigidBody>>()
    .predict()
    .add_linear_interpolation()
    .add_correction();
app.component::<Rotation>()
    .replicate_filtered::<With<RigidBody>>()
    .predict()
    .add_linear_interpolation()
    .add_correction();
```
- Listen simultaneously on `UdpEndpoint` (native clients), `WebTransportEndpoint`, and `WebSocketEndpoint` (browser clients) in one server so native and web players join the exact same match.

---

## 4. Core VFS Contract (Copy This Trait Design)

Every crate reads assets strictly through this trait so local directories, hosted HTTP servers, custom `ADDON/` maps, and browser drag-and-drop overlays are 100% interchangeable:

```rust
pub trait VfsProvider: Send + Sync {
    fn read_bytes(&self, name: &str) -> VfsResult<Vec<u8>>;
    fn exists(&self, name: &str) -> bool;
    fn list_files(&self) -> Vec<String>;
    fn list_by_ext(&self, ext: &str) -> Vec<String>;
    fn entry_info(&self, name: &str) -> Option<VfsEntryInfo>;
}
```

Stack providers via `LayeredVfs(Vec<Arc<dyn VfsProvider>>)` from highest to lowest priority:
1. `MemoryOverlayProvider` — user drag-and-drop custom maps / skins / variants
2. `MemoryOverlayProvider` — server-synced custom match assets (cached by SHA-256)
3. Base provider — either `LocalDirProvider::open(game_dir)` OR `HttpRangeProvider::connect_server_index(url)` / `HttpRangeProvider::connect_static_dir(url)`

**Hosted asset endpoints (compatible with both desktop and WASM)**:
- `GET /health` → `{"status":"ok","arenas":N,"vfs_entries":M}`
- `GET /api/arenas` → JSON arena catalog (marking `ADDON/` maps with `"is_custom": true`)
- `GET /assets/index.json` → `VfsIndex { version: 1, entries: [{ name, source, size, sha256 }] }`
- `GET /assets/file/{*name}` → resolved member bytes (with gzip/br + `Cache-Control: public, max-age=31536000, immutable`)
- `GET /assets/raw/{*path}` → raw extracted directory files supporting `Range: bytes=start-end` (`206 Partial Content`, rejecting `..` traversal)

---

## 5. Exact Interstate '76 (+ Nitro Pack) Binary Format Specs

> **Key engine difference**: Interstate '82 uses Activision's 1999 **Dark Side** engine (`.msa`/`.mrm`/`.sbx`/`.cdf`/`.vdf`/`.wdf` in uncompressed `ZFS3`). Interstate '76 (1997) uses Activision's **MechWarrior 2** engine (`ZFSF` LZO-compressed archives + `PAK`/`PIX` + `BWD2` chunks + `.GEO` + `.TER` + `.MAP`/`.ACT`). Everything above `i76-formats` and `i76-vfs` stays **identical**!

### A. `ZFSF` Archive (`I76.ZFS`, `NITRO.ZFS`)
- **Header (`0x20` bytes, little-endian)**:
  - `0x00`: `[u8; 4]` magic = `b"ZFSF"` (`b"ZFS3"` in I'82)
  - `0x04`: `u32` version (`1`)
  - `0x08`: `u32` name_len (`16`)
  - `0x0C`: `u32` entries_per_block (`100`)
  - `0x10`: `u32` total_file_count
  - `0x14`: `u32` reserved (`0`)
  - `0x18`: `u32` first_block_offset (`0x1C` in I'76/I'82 — note `u32 next_block` sits at `0x1C`, entries at `0x20`)
- **Directory Blocks**:
  - Each block starts with `next_block_offset: u32` (`0` = last block), followed by `entries_per_block` × **36-byte entries**:
    - `name: [u8; 16]` (NUL-padded ASCII)
    - `offset: u32`, `dir_index: u32`, `stored_size: u32`, `dos_timestamp: u32`, `flags: u32`
- **Decompression (`flags`)**:
  - `flags & 0x02 != 0` → **LZO1X** (`M1 base 0x800`, `M2 offset ((t >> 2) & 7) + (b << 3)`, `M2 len (t >> 5) + 1`)
  - `flags & 0x04 != 0` → **LZO1Y** (`M1 base 0x400`, `M2 offset ((t >> 2) & 3) + (b << 2)`, `M2 len (t >> 4) - 1`)
  - Neither bit set → stored uncompressed. Allocation hint = `flags >> 8`; end-of-stream marker is authoritative.
  - Reference implementation: `https://github.com/Tatsh/dade/blob/master/dade/i76/lzo.py` (~120 lines, easy to port cleanly to Rust).

### B. `.PAK` + `.PIX` Bundles (Horizon Strips, etc.)
- `.PAK` is raw concatenated member bytes with no internal header.
- Sibling `.PIX` is a plain text index: line 1 = member count; remaining lines = `<name> <byte_offset> <byte_length>` (ignore blank lines or lines with <3 tokens).

### C. `BWD2` FOURCC Chunk Container (`.MSN`, `.LVL`, `.CBT`, `.RAC`, `.CF*`, `.SDF`)
- Flat sequence of chunks: `tag: [u8; 4]` (ASCII FOURCC), `size: u32` (**includes the 8-byte header**), `payload: [u8; size - 8]`.
- Certain container tags (like `WRLD`, `OBJ `, etc. — see `dade.i76.bwd2.DEFAULT_CONTAINER_TAGS`) recursively nest sub-chunks inside their payload.

### D. `.GEO` Mesh Format (`ParseGeoModel`)
- 9 × `u32` header:
  - `dword[0]`: magic `b".GEO"` (little-endian)
  - `dword[6]`: `vertex_count`
  - `dword[7]`: `face_count`
- Followed by `vertex_count × [f32; 3]` positions, then `vertex_count × [f32; 3]` normals.
- Each face record has `vertex_count` at record offset `+4`, and vertex index records starting at offset `+0x37` with stride `0x10`.
- Reference: `https://github.com/Tatsh/dade/blob/master/dade/i76/geo.py` and `r1sc/Open76`.

### E. `.MAP` Textures + `.ACT` Palettes + `.HZD` Horizons
- `.ACT`: 768 bytes = 256 × `[R, G, B]` palette entries.
- `.MAP`: 8-bit indexed image (expanded to RGBA8 using the level's `.ACT` palette; index `0` or transparency index handled per flag).
- `.HZD`: text list of `NH_<set>_NN.MAP` strip names inside `nhoriz<set>m.pak`; stitch left-to-right into a 360° panorama cylinder.
- Reference: `https://github.com/Tatsh/dade/blob/master/dade/i76/textures.py` and `horizon.py`.

### F. `.TER` Terrain, `.VDF` / `.VCF` / `.GDF`, and `ADDON/` Custom Maps
- `.TER`: 5 m grid terrain tiles; verify axis orientation by checking placed `.MSN`/`.LVL` object Y positions against `terrain.sample_height(x, z)`.
- `ADDON/` custom maps: `.LVL` (or Nitro `.CBT`/`.RAC`/`.CF*`) + `.TER` + `.NPT` overlaid in `ADDON/` above `I76.ZFS` / `NITRO.ZFS`.
- Reference repos (study these before writing parsers — almost everything in I'76 is already decoded):
  - **`Tatsh/dade`** (`dade/i76/`): https://github.com/Tatsh/dade
  - **`therealjkvalentine/i76-everywhere`** (`re/`, `docs/records/`, `tools/zfs_extract.py`): https://github.com/therealjkvalentine/i76-everywhere
  - **`vahokif/i26`** (Godot I'76 remake — terrain, cars, garage, multiplayer): https://github.com/vahokif/i26
  - **`r1sc/Open76`** (Unity I'76 remake — ZFS, MSN, TER, GEO, VDF, GDF, mission stack VM): https://github.com/r1sc/Open76
  - **`Nielk1/ZorkFileSystemTools`** (ZFSF/ZFS3): https://github.com/Nielk1/ZorkFileSystemTools

---

## 6. Step-by-Step Build Prompts / Checklist (Weaker-Model Friendly)

Give your agent **one phase at a time** with explicit file ownership and a hard exit gate:

### Phase 0 — VFS & 100% Format Parsers (No Bevy Yet!)
- [ ] Extract your GOG `Interstate '76` (+ `Nitro Pack`) into `.game-data/i76/` (gitignored).
- [ ] Build `crates/i76-vfs`: `ZFSF` + `LZO1X`/`LZO1Y` + `PAK`/`PIX` + `ADDON/` overlay + `LocalDirProvider` + `MemoryOverlayProvider` + `LayeredVfs` + `HttpRangeProvider`.
- [ ] Build `crates/i76-formats`: `BWD2` walker, `.GEO`, `.SDF`, `.TER`, `.MSN`/`.LVL`, `.VDF`/`.VCF`/`.GDF`, `.MAP`/`.ACT`, `.HZD`.
- [ ] Build `crates/i76-inspect` with `verify`, `list`, `index`, `level`, `model`, `vehicle`.
- [ ] **HARD GATE**: `cargo test --workspace`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo run -p i76-inspect -- verify .game-data/i76` pass with **0 failures** across every archive entry, and `level` median `|obj.y - terrain(obj.x, obj.z)| < 0.05 m`.

### Phase 1 — Native + WASM 3D Arena Viewer, Asset Host & Screenshots
- [ ] Add `crates/i76-render` (`terrain.rs`, `sky.rs`, `texture.rs`, `model.rs`, `scene.rs`), `crates/i76-server` (`axum 0.8` hosting `/health`, `/api/arenas`, `/assets/index.json`, `/assets/file/{*name}`, `/assets/raw/{*path}` with Range), `crates/i76-client` (native flycam + WASM `web/` shell + `--screenshot out.png`).
- [ ] **HARD GATE**:
  1. `cargo test --workspace` & `cargo clippy --workspace --all-targets -- -D warnings` pass.
  2. `cargo check --target wasm32-unknown-unknown -p i76-client` passes with 0 errors.
  3. Capture and visually inspect real PNG screenshots of 3+ arenas + 1 hero car (e.g. Piranha / Courcheval) via `i76-client --level ... --screenshot shots/arena.png` — confirm right-side-up normals, correct textures, grounded props, sky/horizon, and fog.
  4. Verify dropping a custom `ADDON/` map loads without conversion.

### Phase 2 — Authentic Driving Physics, Weapons, Audio & HUD
- [ ] Add `crates/i76-sim` (`avian3d 0.8` `RigidBody::Dynamic` + custom 4-wheel raycast suspension tuned to `.VDF` stats & ~24 Hz feel, armor/chassis locational damage, all `.GDF` weapons + droppers + specials), `crates/i76-audio` (`bevy_kira_audio` RPM loops + SFX + CD `.ogg` funk soundtrack), `crates/i76-ui` (`bevy_egui` HUD + radar + rear-view mirror).
- [ ] **HARD GATE**: Drive, drift, shoot, take locational damage, and switch cameras smoothly in any arena; screenshot HUD + driving view.

### Phase 3 — Authoritative Multiplayer & All Modes
- [ ] Add `lightyear 0.31` + `LightyearAvianPlugin` to `i76-sim` and `i76-server` (`UdpEndpoint` + `WebTransportEndpoint` + `WebSocketEndpoint` + `CrossbeamIo` host-server).
- [ ] Implement Auto Melee (FFA & Team), Capture the Flag, and Racing modes + lobby, chat, weapon/weight/chassis rules, and scoreboard.
- [ ] **HARD GATE**: Automated multi-client integration tests for scoring/damage/CTF rules + live native desktop + browser client playing in the same room.

### Phase 4 — 3D Garage, Custom Map Sync & Packaging
- [ ] Interactive 3D garage (`VCF` export compatible with original I'76), automatic SHA-256 `ADDON/` map transfer on join, native release binaries, Docker image for `i76-server`, and static WASM bundle.

---

## 7. Quick Checklist for Working With a Weaker Model
- **Give it ONE crate or module per prompt** (e.g., *"Implement ONLY `crates/i76-vfs/src/lzo.rs` and unit tests"*), never *"build the whole engine"*.
- **Always paste the target file's existing public trait/struct signatures** into the prompt so it cannot invent incompatible types.
- **Require a real test against `.game-data/i76/`** on every task — weaker models will happily claim a parser works on a 10-byte synthetic test while crashing on real 1997 files.
- **Never let it suppress warnings or skip failing corpus files** — require `0 failures` on `i76-inspect verify` and `cargo clippy -- -D warnings`.
- **Inspect screenshots yourself** after every visual change; weaker models miss inverted UVs, inside-out meshes, or alpha-as-transparency bugs unless you show them the PNG.
