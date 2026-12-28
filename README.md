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

### Classic 1999 1:1 (Default) vs. Optional Enhanced Graphics v3

| Classic 1999 (Default 1:1 Parity) | Optional Enhanced Graphics v3 (Runtime) |
| :---: | :---: |
| ![Classic 1999 m10](docs/screenshots/m10_classic.jpg) | ![Enhanced Graphics v3 m10](docs/screenshots/m10_enhanced.jpg) |
| Exact original 1999 nearest/bilinear look, fog, and lighting | On-the-fly 4× detail-synthesizing upscaler, full GPU mipmaps + 16× AF, Sobel normal maps, dynamic sun shadows & HDR bloom |

### DynaDyne 8200 Shell, Multiplayer AI Bots & Lost Features Vault

| DynaDyne 8200 Tetris Garage | Multiplayer Lobby + Host AI Bots |
| :---: | :---: |
| ![DynaDyne 8200 Tetris Garage](docs/screenshots/dynadyne_garage.jpg) | ![Multiplayer Lobby with Host AI Bots](docs/screenshots/mp_lobby_bots.jpg) |
| 33 stock chassis (239 variants), drag-and-drop grid, live weight/cost/restriction validation, custom `.vdf` export & Repaint bay | Player-hosted rooms (auto-close at 0 players), Ready/Launch staging, `editgame.ldl` + `.msa` rules, and `0–7` host-managed AI bots |

<details>
<summary><b>Optional "Lost Features" Mod (1999 Disc Vault) — Operable Hidden Chassis</b></summary>

<br/>

![Lost Features Vault UFO](docs/screenshots/lost_vault_ufo.jpg)

Unlock hidden/cut 1999 disc vehicles — including the hovering **UFO** (`cheliufo`), **Attack Helicopter** (`chelicop1`), **`'82rina` Giant Robot** (`crobot`), **Rank's Drill Rig**, and **Armored Turret Bunkers** — inside an optional showcase toggle while keeping normal gameplay strictly 1:1 stock.

</details>

---

## Key Features

- **1:1 Original Asset Pipeline (`i82-vfs` + `i82-formats`)**: Reads retail `ZFS3`/`ZFSF` archives, `LZB`-compressed `.mr~` terrains, `.mrm` heightmaps & roads, `.msa` arenas, `.cdf`/`.vdf`/`.wdf` vehicle & weapon specs, `.sbx`/`.six` hierarchical models & skeletal animations, `.aim` 3D navmeshes, `RIMF` UI art, `.tga`/`.bmp` textures, `font.met`, and IMA ADPCM `.wav` / `.ogg` audio directly from your game files.
- **80 Hz Vehicle & Pedestrian Simulation (`i82-sim`)**: RK2 vehicle physics with retail `terr_sq.def` per-surface rolling resistance, suspension & ramp launches, 42 weapons & specials, turret slew, NO2 boost curve, 44.4° mortar ballistics, continuous oil/fire/mine droppers, shields & flare/chaff countermeasures, all 14 regen-pad arenas, destructible props/glass, animated doors/gates/switches, on-foot pedestrian combat & car-jacking, and `.aim` navmesh bot AI.
- **Modern WebSocket Multiplayer (`i82-server`)**:
  - All classic modes: **Capture the Trout** (2–4 teams), **Hot Potato**, **Kill Fest** (FFA & 2–4 Team Kill Fest), **Scored**, and **Race**.
  - Custom player-hosted rooms (auto-closing at 0 players), password protection, Ready/Launch staging, `editgame.ldl` + `.msa` `No_*` restrictions, host-managed AI bot slots (`0–7` bots with host migration), and live custom map/mod sharing.
- **Cross-Platform Desktop, Web & Mobile**:
  - Native Vulkan / DX12 / Metal desktop binary (`i82-client`) + WebAssembly WebGL2 browser build (`web/`).
  - Responsive mobile/tablet DynaDyne menus and multi-touch driving overlay with a tactile `SLIDE TO STEER` analog thumb-slider, plus Gamepad API support.
- **Native Custom Maps, Paints & Variants**: Drop legacy Terraformer maps (`.msa`, `.mrm`/`.mr~`, `.stf`, `.sbx`), custom `.tga` skins, or `.vdf` variants into `addon/` / `paint/` / `variant/` or drag-and-drop them straight into the browser.

---

## Controls Quick Reference

| Action | Keys |
| --- | --- |
| Drive / Steer / Handbrake | `W A S D` or Arrow Keys · `Space` (Handbrake / Hover Climb) |
| Fire Weapon / In-Car `.45` | `Ctrl` / `LMB` (Active Weapon) · `K` (In-Car `.45` Side-Window Handgun) |
| Cycle Weapon / Group Weapons | `Tab` (Next Weapon) · `1–6` (Direct Slot) · `G` (Group All) |
| Specials & Countermeasures | `E` / `Right Alt` (Activate) · `Q` (Next Special) · `7–0` (Direct Slot) |
| Target Lock | `T` (Next Enemy) · `Y` (Next Friendly) |
| Camera & Look | `F1` Interior · `F2` Chase · `F3` Target · `F4` Cinematic · `F5` Scoreboard · `N` Mirror · `[` / `]` / `V` Look Left / Right / Back |
| Exit / Enter Car & Interact | `Enter` (Exit/Enter Car) · `X` (Use Switch) · `P` (Taurus Poetry VO) · `H` (Horn) · `M` (Wireframe Map) · `Esc` (DynaDyne 8200 Menu) |

---

## Supplying Your Game Files

Provide your own extracted *Interstate '82* installation directory (containing `i82.zfs`, `mrm.zfs`, `bmp.zfs`, `tga.zfs`, `wav.zfs`, `Data/Shell/ui565.zfs`, `MUSIC/`, etc.):

1. **Browser Local Folder Mode (zero asset hosting):**
   Open the web client and click **Load Custom Local Dir** (or drag-and-drop your extracted *Interstate '82* folder straight onto the browser window). All assets stay local in your browser.
2. **Self-Hosted Server Mode (HTTP Range streaming + WebSocket Multiplayer):**
   ```bash
   cargo run --release -p i82-server -- \
     --game-dir /path/to/interstate82 \
     --bind 0.0.0.0:8080 \
     --web-dir ./web
   ```
   Then open `http://localhost:8080` in any WebGL2 browser.
3. **Native Desktop Client:**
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
| `crates/i82-formats` | Pure-Rust parsers for `.msa`, `.mrm`, `.sbx`/`.six`, `.cdf`/`.vdf`/`.wdf`, `.stf`, `.aim`, `RIMF`, `font.met`, `.tga`/`.bmp` |
| `crates/i82-sim` | 80 Hz vehicle/pedestrian physics, weapons, specials, shields, AI drivers, and game modes |
| `crates/i82-render` | Bevy terrain, roads, water, sky, SBX models/animations, Rear-View Mirror, VFX, and optional Enhanced Graphics pipeline |
| `crates/i82-ui` | 1999 HUD renderer (`wpnicon2.bmp`, `shldicon.bmp`, radar, bitmap font banners, `[M]` wireframe map) |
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
