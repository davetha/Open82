# Open82

**Open82** is a clean-room, open-source Rust + WebAssembly engine reimplementation for Activision's 1999 vehicular combat classic *Interstate '82*.

Run the original 1999 assets natively on modern **Linux / Windows / macOS** (Vulkan / DX12 / Metal) or directly in any modern **WebGL2 browser** (desktop, tablet, or phone) — with modern WebSocket multiplayer, all classic game modes, custom map/paint/variant support, and optional runtime graphics enhancements.

> **No copyrighted game files are included in this repository.**
> You must supply your own legally owned copy of *Interstate '82* (for example, the GOG Classic release). Open82 loads textures, models, terrain, UI sprites, audio, and music directly from your original retail archives without recreating or shipping any Activision assets.

---

## Highlights

- **1:1 Original Asset Pipeline (`i82-vfs` + `i82-formats`)**: Reads retail `ZFS3`/`ZFSF` archives, `LZB`-compressed `.mr~` terrains, `.mrm` heightmaps & roads, `.msa` arenas, `.cdf`/`.vdf`/`.wdf` vehicle & weapon definitions, `.sbx`/`.six` hierarchical models & animations, `.aim` 3D navmeshes, `RIMF` UI sprites, `.tga`/`.bmp` textures, `font.met`, and IMA ADPCM `.wav` / `.ogg` audio directly from your game directory.
- **80 Hz Vehicle & Pedestrian Simulation (`i82-sim`)**: RK2 vehicle physics tuned against the retail simulation (per-surface `terr_sq.def` rolling resistance, suspension & ramp launches, 42 weapons & specials, turret slew, NO2 curve, mortar ballistics, oil/fire/mine droppers, shields & countermeasures, regen pads, destructible props/glass, doors/gates/switches, on-foot pedestrian combat & car-jacking, and `.aim` navmesh AI).
- **All Original Multiplayer Modes + Host AI Bots (`i82-server`)**:
  - *Capture the Trout* (2–4 teams), *Hot Potato*, *Kill Fest* (FFA & 2–4 Team Kill Fest), *Scored*, and *Race*
  - Custom player-hosted rooms (auto-close at 0 players), Ready/Launch staging, password protection, `editgame.ldl` + `.msa` `No_*` weapon/cost/weight rules, host-managed AI bot slots (`0–7` bots with Easy/Med/Hard skill + host handoff), and live custom map/mod sharing.
- **Authentic 1999 Cockpit, HUD & DynaDyne 8200 Shell (`i82-render`, `i82-ui`, `web/`)**:
  - Live 3D `cvpitdef.sbx` dashboard (speedometer, tachometer, live radar, weapons panel, warning lamps), reflected Rear-View Mirror (`[N]`), and authentic in-car `.45` side-window shooting arms (`l_vshtta.sbx` / `r_vshtta.sbx`).
  - Full DynaDyne 8200 menu suite, 33-chassis picker (239 stock variants), drag-and-drop Tetris Garage, Repaint bay, and tactile mobile/tablet touch controls (`SLIDE TO STEER` thumb-slider).
- **Optional Modes (Classic 1999 1:1 is Default)**:
  - **Enhanced Graphics**: Opt-in runtime 4x detail-synthesizing world texture remastering, full GPU mipmaps + 16x anisotropic filtering, Sobel normal maps, dynamic sun shadows, and HDR bloom.
  - **Lost Features Mod (1999 Disc Vault)**: Optional showcase unlocking unused/hidden retail disc chassis (UFO, Attack Helicopter, `'82rina` Giant Robot, Drill Rig, Armored Turret Bunkers) and cut disc arenas.
- **Native Custom Maps, Paints & Variants**: Drop legacy Terraformer maps (`.msa`, `.mrm`/`.mr~`, `.stf`, `.sbx`), custom `.tga` paintjobs, or `.vdf` builds into your local folder or straight onto the browser window.

---

## Supplying Your Game Files

Provide your own extracted *Interstate '82* installation directory (containing `i82.zfs`, `mrm.zfs`, `bmp.zfs`, `tga.zfs`, `wav.zfs`, `Data/Shell/ui565.zfs`, `MUSIC/`, etc.):

1. **Browser Local Folder Mode (zero asset hosting)**: Launch the web shell and click **Load Custom Local Dir** (or drag-and-drop your extracted *Interstate '82* directory directly into the browser).
2. **Self-Hosted Server Mode**: Point `i82-server` at your local game directory to stream assets via HTTP Range requests and host WebSocket multiplayer rooms:
   ```bash
   cargo run --release -p i82-server -- \
     --game-dir /path/to/interstate82 \
     --bind 0.0.0.0:8080 \
     --web-dir ./web
   ```
3. **Native Desktop Client**:
   ```bash
   cargo run --release -p i82-client -- --game-dir /path/to/interstate82 --level m10
   ```

---

## Building from Source

### Prerequisites
- Rust toolchain (Edition 2024; see `docker/Dockerfile.builder` for the exact container environment)
- For WebAssembly builds: `rustup target add wasm32-unknown-unknown` and `wasm-bindgen-cli`

### Native Build & Tests
```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

### WebAssembly Client Build
```bash
./scripts/build-web.sh
```
This writes `web/pkg/i82_client.js` and `web/pkg/i82_client_bg.wasm`, ready to be served by `i82-server`.

### Asset Verification CLI
Verify 100% parse coverage against your extracted game directory:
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

See `docs/ARCHITECTURE.md` and `docs/ENGINE_NOTES.md` for architecture and format documentation.

---

## Legal & License

Open82 is dual-licensed under either **MIT** ([LICENSE-MIT](LICENSE-MIT)) or **Apache-2.0** ([LICENSE-APACHE](LICENSE-APACHE)), at your option.

*Interstate '82* and its original game assets are trademarks and copyrights of their respective owners (Activision / Microsoft). Open82 is an independent, non-commercial, clean-room engine project and is not affiliated with or endorsed by Activision.
