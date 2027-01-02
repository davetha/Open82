<div align="center">

# Open82

**Clean-room Rust + WebAssembly engine reimplementation for *Interstate '82* (1999)**

[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-blue.svg)](LICENSE-MIT)
[![Rust 2024](https://img.shields.io/badge/rust-edition%202024-orange.svg)](Cargo.toml)
[![WebAssembly / WebGL2](https://img.shields.io/badge/target-Native%20%2B%20WASM%20WebGL2-brightgreen.svg)](scripts/build-web.sh)
[![Bring Your Own Game Files](https://img.shields.io/badge/assets-BYO%20Retail%20Copy-amber.svg)](#supplying-your-game-files)

<img src="docs/screenshots/vegas_night.jpg" alt="Open82 — Las Vegas Night Arena (m05) with Rear-View Mirror and 1999 HUD" width="100%" />

*Las Vegas at night (`m05`) running in a modern WebGL2 browser using the original 1999 retail assets — live reflected Rear-View Mirror, 4-corner target lock, authentic HUD sprites, and optional Enhanced Graphics.*

</div>

---

> **Legal Notice — No Copyrighted Game Files Included**
> Open82 contains **zero** Activision / *Interstate '82* textures, models, maps, audio, or binaries.
> You must supply your own legally owned copy of *Interstate '82* (such as the GOG Classic release). Open82 loads every texture, 3D `.sbx` model, `.mrm` terrain, `.rim` UI sprite, `.wav` effect, and music track directly from your original retail archives.

---

## Screenshots

### Authentic 3D Cockpit, Rear-View Mirror & In-Car `.45` Side-Window Shooting

| 3D `cvpitdef.sbx` Cockpit & Live Radar / Mirror | In-Car `.45` Side-Window Shooting (`r_vshtta.sbx`) |
| :---: | :---: |
| ![3D Cockpit View](docs/screenshots/cockpit_3d.jpg) | ![In-Car .45 Side-Window Shooting](docs/screenshots/side_window_45.jpg) |
| Live 3D dashboard, circular 1:1 reticle, radar sweep, warning lamps, and reflected Rear-View Mirror (`[N]`) | Retail `l_vshtta.sbx` / `r_vshtta.sbx` arm rigs firing out the side windows (`[K]` + Look Left/Right) |

### Classic 1999 1:1 (Default) vs. Enhanced Graphics v5 (Photoreal) & Hardware Ray Tracing

| Classic 1999 (Default 1:1 Parity) | Optional Enhanced Graphics v5 (Photoreal — Web + Native) |
| :---: | :---: |
| ![Classic 1999 m10](docs/screenshots/m10_classic.jpg) | ![Enhanced Graphics v5 Photoreal m10](docs/screenshots/09_enhanced_v5_photoreal_m10.jpg) |
| Authentic 1999 fixed-function lighting, fog, mipmaps, projected car silhouette shadows, scaled HUD & positional audio | 7 opt-in on-the-fly realism layers from 100% original 1999 textures: PBR roughness/AO, parallax relief, metallic-flake clearcoat, wet weather, aerial haze, dynamic combat lights & cinematic grade |

| Enhanced Graphics v5 Photoreal — Las Vegas (`m05`) | DynaDyne 8200 Authentic 8-Button Splash & 42 Retail Keys |
| :---: | :---: |
| ![Enhanced Graphics v5 Photoreal Vegas](docs/screenshots/10_enhanced_v5_photoreal_vegas.jpg) | ![DynaDyne 8200 8-Button Splash](docs/screenshots/11_dynadyne_8btn_splash.jpg) |
| Retail `HLGTL` 60 m headlight projector, parallax asphalt, cast shadows & real-time clearcoat reflections | Exact 8-button retail `splashwindow` layout, authentic `.rim` sprites, bitmap-font scoreboard & all 42 `bindings.def` keys |

<details>
<summary><b>Native Desktop Hardware Ray Tracing (Bevy Solari — ReSTIR DI+GI & Unbiased Path Tracer)</b></summary>

<br/>

![Native Hardware Path Tracing on Intel Arc B70 Pro](docs/screenshots/08_hardware_raytracing_b70pro.png)

Built into native desktop releases via `--features raytracing` (Vulkan `VK_KHR_ray_query` / DX12 DXR / Metal RT). Run `open82 --ray-tracing` for real-time ReSTIR DI+GI ray-traced shadows and multi-bounce indirect lighting, or `open82 --pathtracer` for progressive unbiased hardware path tracing.

</details>

### DynaDyne 8200 Shell, Multiplayer AI Bots & Lost Features Vault

| DynaDyne 8200 Tetris Garage | Multiplayer Host — Synchronize Launch & Restrictions |
| :---: | :---: |
| ![DynaDyne 8200 Tetris Garage](docs/screenshots/dynadyne_garage.jpg) | ![Multiplayer Host with Synchronize Launch](docs/screenshots/12_mp_host_sync_launch.jpg) |
| 33 stock chassis (239 variants), drag-and-drop grid, retail Cash Box & `pts.` armor math, custom `.vdf` export & Repaint bay | Player-hosted rooms (auto-close at 0 players), Synchronize Launch ready gate, Room-Wide Auto-Respawn, 5-level AI roster & smooth remote sync |

<details>
<summary><b>Optional "Lost Features" Mod (1999 Disc Vault) — Cut Motorcycle, Playable Bosses & Orphan Museum</b></summary>

<br/>

| Restored Cut `"WIDE RIDE"` Motorcycle (`cce_bik1.sbx`) | Playable Hovering UFO (`cheliufo`) |
| :---: | :---: |
| ![Lost Features Cut Motorcycle](docs/screenshots/13_lost_cut_motorcycle.jpg) | ![Lost Features Vault UFO](docs/screenshots/lost_vault_ufo.jpg) |

Unlock hidden/cut 1999 disc artifacts — including the restored **Cut Motorcycle** (`cce_bik1.sbx`), hovering **UFO** (`cheliufo`), **Attack Helicopter** (`chelicop1`), **`'82rina` Giant Robot** (`crobot` / `rbtgen01.vdf`), **Rank's Drill Rig**, the orphaned 35th terrain (`m07a.mrm`) with 20 unplaced `.sbx` models, and all **119 unreferenced retail audio/VO clips** in an in-game jukebox — inside an optional showcase toggle while keeping normal gameplay strictly 1:1 stock.

</details>

---

## Key Features

- **1:1 Original Asset Pipeline (`i82-vfs` + `i82-formats`)**: Reads retail `ZFS3`/`ZFSF` archives, `LZB`-compressed `.mr~` terrains, `.mrm` heightmaps & roads, `.msa` arenas, `.cdf`/`.vdf`/`.wdf` vehicle & weapon specs, `.sbx`/`.six` hierarchical models & skeletal animations, `.aim` 3D navmeshes, `RIMF` UI art, `.tga`/`.bmp` textures, `font.met`, and IMA ADPCM `.wav` / `.ogg` audio directly from your game files.
- **80 Hz Vehicle, Pedestrian & Trip Campaign Simulation (`i82-sim`)**: RK2 vehicle physics with retail `terr_sq.def` per-surface rolling resistance, suspension & ramp launches, 42 weapons & specials, turret slew, NO2 boost curve, 44.4° mortar ballistics, continuous oil/fire/mine droppers, shields & flare/chaff countermeasures, all 14 regen-pad arenas, destructible props/glass, animated doors/gates/switches, on-foot pedestrian combat & car-jacking, `.aim` navmesh bot AI, and a full **SLC Mission VM** running the 17-mission Trip Campaign with authentic `subtitle.txt` captions & objective checkmarks.
- **Modern WebSocket Multiplayer (`i82-server`)**:
  - All classic modes: **Capture the Trout** (2–4 teams), **Hot Potato**, **Kill Fest** (FFA & 2–4 Team Kill Fest), **Scored**, and **Race**.
  - Custom player-hosted rooms (auto-closing at 0 players), password protection, Ready/Launch staging, `editgame.ldl` + `.msa` `No_*` restrictions, host-managed AI bot slots (`0–7` bots with host migration), and live custom map/mod sharing.
- **Unified Cross-Platform Rust DynaDyne 8200 Shell (Desktop, Web & Mobile)**: Both the native Vulkan / DX12 / Metal desktop app (`open82`) and the WebAssembly WebGL2 build (`web/`) compile the exact same Rust/Bevy DynaDyne 8200 shell (`crates/i82-client/src/shell/`) rendered with authentic 1999 `ui565.zfs` `.rim` art, pure-black retail `logload1/2.bmp` loading screen, interactive dropdown menus, responsive mobile portrait/landscape layouts, persistent settings & Trip Campaign completion, Trip (17 missions), Training Tapes 1 & 2, Instant Action, authentic top-down Tetris Vehicle Garage (`svcwbg01`/`svcwcr01`, MSB-first bitmasks, internal-upgrade cell locking, `Revert`, `Save .VDF` & `Load .VDF`), live `.tga` Paint Shop swatches, 43-key rebind with automatic conflict swap & 1999 Numpad preset, Options (Particle Detail, Bail-Out Dive, Debug Overlay), pixel-aligned retail `font.met` Scoreboard, Match/Mission Debriefing, and Cross-Play `ws://`/`wss://` Multiplayer (Host time/score/potato/auto-respawn controls, paged V-Net room browser, `PgDn` in-game chat + `Tab` ALL/TEAM/WHISPER).
- **Cross-Platform Desktop, Web & Mobile**:
  - Native Vulkan / DX12 / Metal desktop binary (`open82`) + WebAssembly WebGL2 browser build (`web/`).
  - Multi-touch mobile/tablet driving overlay with a tactile `SLIDE TO STEER` analog thumb-slider, plus Gamepad API support.
  - Built-in freeze-proof onscreen diagnostic overlay (`?debug=1` on web, `--debug-overlay` on native, or **`F9`** anywhere) showing GPU/WebGL2 renderer & SwiftShader detection, FPS/frame time, stage-by-stage boot trace, and `localStorage` stall breadcrumbs.
- **Native Custom Maps, `.zfs` Packs, Paints & Variants**: Drop legacy Terraformer maps (`.msa`, `.mrm`/`.mr~`, `.stf`, `.sbx`), `.zfs` archive packs, custom `.tga` skins, or `.vdf` variants into `addon/` / `paint/` / `variant/` or drag-and-drop them straight onto the browser window.

---

## Controls Quick Reference

| Action | Keys |
| --- | --- |
| Drive / Steer / Handbrake | `W A S D` or Arrow Keys · `Shift` (Handbrake / Hover Climb) |
| Fire Weapon / In-Car `.45` | `Space` / `LMB` (Active Weapon) · `K` (In-Car `.45` Side-Window Handgun) |
| Cycle Weapon / Group Weapons | `Tab` (Next Weapon) · `1–6` (Direct Slot) · `G` (Group All) |
| Specials & Countermeasures | `E` (Activate) · `Q` (Next Special) · `7–0` / `-` (Direct Slot) |
| Target Lock | `T` (Next Enemy) · `Y` (Next Friendly) · `F` (Cycle Friendly) |
| Camera & Look | `F1` Interior · `F2` Chase · `F3` Target · `F4` Cinematic · `C` Cycle Cam · `F5` / `Delete` Scoreboard · `N` Mirror · `[` / `]` / `V` Look Left / Right / Back · with Lost Features on: `O` Binoculars, `,` / `.` Watch Other Cars (solo), Numpad `+` / `-` Chase Distance |
| On Foot | `W A S D` · `Shift` (Sprint) · `Ctrl` (Walk) · `Space` / `LMB` (Fire) · `Q` / `E` (Dodge Roll) · `J` (Jump) |
| Exit / Enter Car & Interact | `X` (Exit/Enter Car & Use Switch) · `L` (Headlights) · `R` (Respawn) · `P` (Taurus Poetry VO) · `H` (Horn / Police Siren) · `M` (Wireframe Map) · `PgDn` (In-Game Chat) · `F9` (Debug Overlay) · `Esc` (DynaDyne 8200 Menu) |

---

## Download & Play (Windows, macOS, Linux & Web)

Pre-built installers and bundles are built automatically on [GitHub Releases](https://github.com/davetha/Open82/releases) by [`.github/workflows/release.yml`](.github/workflows/release.yml):

| Platform | Recommended Download | How to Run |
| --- | --- | --- |
| **Windows (x64)** | `Open82-Setup-windows-x64.exe` *(or portable `.zip`)* | Run the installer and launch **Open82** from the Start Menu or Desktop. |
| **macOS (Apple Silicon / Intel)** | `Open82-macos-arm64.dmg` / `Open82-macos-x64.dmg` | Open the `.dmg`, drag **Open82.app** into **Applications**, and double-click it. |
| **Linux (x64 / SteamOS)** | `Open82-linux-x64.flatpak` *(or portable `.tar.gz`)* | Install with `flatpak install --user Open82-linux-x64.flatpak` (or double-click in Discover / GNOME Software) and launch **Open82** from your app menu. |
| **Web Browser (Any OS)** | `Open82-web-wasm.zip` | Host statically or open locally, then click **Load Custom Local Dir** to select your *Interstate '82* folder. |

**Easy Game-Folder Setup (Zero Config):**
1. On first launch, Open82 automatically checks common GOG/retail *Interstate '82* locations (`GOG Games/Interstate '82`, etc.).
2. If not found, a **native OS folder picker** opens automatically (Windows Explorer, macOS Finder, or Linux XDG Desktop Portal) — just select the folder containing `i82.zfs` once.
3. Open82 remembers your folder in `open82_config.json` and launches straight into the native **DynaDyne 8200** interface, Tetris Garage, Trip Campaign, and Cross-Play Multiplayer (identical to the WebAssembly build).
4. Need to switch folders later? Use the **Choose Interstate '82 Game Folder...** shortcut (or run with `--pick-dir`).
5. **Native Desktop 3D Client (`open82`):** Supports `--enhanced-graphics` (v4 remaster), `--photoreal-graphics` (Enhanced Graphics v5 — all 7 realism layers, or `--realism pbr,parallax,flake,wet,haze,lights,grade`; add `night` for neon that lights the street and temporal anti-aliasing, `wetstreets` for wet roads on dry levels, and `world` for a physically based sky with matching light, natural-scale ground, grass, shrubs and stones), `--ultra-graphics` (SSAO + SSR + Contact Shadows + Motion Blur), `--ray-tracing` (live Bevy Solari ReSTIR hardware ray tracing), and `--pathtracer` (progressive unbiased path tracing).

---

## Supplying Your Game Files

Provide your own extracted *Interstate '82* installation directory (containing `i82.zfs`, `mrm.zfs`, `bmp.zfs`, `tga.zfs`, `wav.zfs`, `Data/Shell/ui565.zfs`, `MUSIC/`, etc.):

1. **Native Folder Picker (Windows / macOS / Linux):**
   Just double-click `open82` or `open82-server` — Open82 checks `OPEN82_GAME_DIR`, your saved `open82_config.json`, and common GOG/Activision install directories, and opens a native Explorer/Finder/Portal folder picker if not found. Use `--pick-dir` to change folders later.
2. **Browser Local Folder Mode (zero asset hosting):**
   Open the web client and click **Load Custom Local Dir** (or drag-and-drop your extracted *Interstate '82* folder straight onto the browser window). All assets stay local in your browser.
3. **Self-Hosted Server Mode (HTTP Range streaming + WebSocket Multiplayer):**
   ```bash
   cargo run --release -p i82-server -- \
     --game-dir /path/to/interstate82 \
     --bind 0.0.0.0:8080 \
     --web-dir ./web
   ```
   Then open `http://localhost:8080` in any WebGL2 browser.
4. **Native Desktop Client (CLI):**
   ```bash
   cargo run --release -p i82-client -- --game-dir /path/to/interstate82 --level m10
   ```

---

## Building from Source

### Prerequisites
- Rust toolchain (**Edition 2024**; see `docker/Dockerfile.builder` for the exact Linux/WASM container environment)
- For WebAssembly browser builds: `rustup target add wasm32-unknown-unknown` and `wasm-bindgen-cli`

### Native Build, Lint & Tests
```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

### WebAssembly Browser Build
```bash
./scripts/build-web.sh
```
Writes `web/pkg/i82_client.js` and `web/pkg/i82_client_bg.wasm`, ready to serve via `i82-server`.

### Asset Verification CLI
Verify 100% parse coverage against your own extracted *Interstate '82* directory:
```bash
cargo run -p i82-inspect -- verify /path/to/interstate82
```

---

## Workspace Layout

| Crate | Purpose |
| --- | --- |
| `crates/i82-vfs` | `ZFS3`/`ZFSF` archive reader, `LZB` decompressor, `where` overlay, local & HTTP Range providers |
| `crates/i82-formats` | Pure-Rust parsers for `.msa`, `.mrm`, `.sbx`/`.six`, `.slc` mission scripts, `.cdf`/`.vdf`/`.wdf`, `.stf`, `.aim`, `RIMF`, `font.met`, `.tga`/`.bmp` |
| `crates/i82-sim` | 80 Hz vehicle/pedestrian physics, weapons, specials, shields, AI drivers, SLC Trip Campaign VM, and multiplayer game modes |
| `crates/i82-render` | Bevy terrain, roads, water, sky, SBX models/animations, Rear-View Mirror, VFX, and optional Enhanced Graphics pipeline |
| `crates/i82-ui` | 1999 HUD renderer (`wpnicon2.bmp`, `shldicon.bmp`, `t_arrow.tga`, `chckm_on/off.tga`, `textbg`/`textbg2`, radar, bitmap font banners, `[M]` wireframe map) |
| `crates/i82-audio` | Retail WAV/VO/CB-radio audio & native 3D stereo spatialization |
| `crates/i82-server` | Axum HTTP Range asset server + authoritative WebSocket multiplayer lobby/room hub |
| `crates/i82-client` | Native desktop & WASM game client and JS/WebAudio/Multiplayer bridge |
| `crates/i82-inspect` | CLI asset corpus verifier and inspector |
| `web/` | DynaDyne 8200 web shell, Tetris Garage, multiplayer lobby, mobile touch controls, and WebAudio engine |

See [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) and [`docs/ENGINE_NOTES.md`](docs/ENGINE_NOTES.md) for architecture and format documentation.

---

## Legal & License

Open82 is dual-licensed under either **MIT** ([LICENSE-MIT](LICENSE-MIT)) or **Apache-2.0** ([LICENSE-APACHE](LICENSE-APACHE)), at your option.

*Interstate '82* and its original game assets are trademarks and copyrights of their respective owners (Activision / Microsoft). Open82 is an independent, non-commercial, clean-room engine project and is not affiliated with or endorsed by Activision.
