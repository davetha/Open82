# Interstate '82 Rust Reimplementation Architecture

## Target Platforms
- **Native Desktop**: Windows (DX12/Vulkan), macOS (Metal), Linux (Vulkan) via `bevy 0.20` (`wgpu`) + native UDP (`lightyear 0.31`).
- **Web Browser**: `wasm32-unknown-unknown` + WebGL2/WebGPU via `bevy 0.20` + WebTransport (QUIC) / WebSocket (`lightyear 0.31`), cross-playing in the same rooms as native desktop clients.

## Asset & Mod Loading (`i82-vfs`)
- Requires an already-extracted Interstate '82 directory (no `.exe` installer unpacking in the app).
- Dual-mode base asset providers:
  1. **Local extracted directory**: native filesystem (`--game-dir` / folder picker) or browser folder picker / OPFS cache.
  2. **Hosted HTTP directory**: static host via HTTP `Range` requests against uncompressed `ZFS3` archives, or integrated `i82-server --serve-assets` (`axum`) serving `/assets/index.json` + `/assets/file/<name>` with compression and immutable caching.
- Exact `where`-compatible case-insensitive overlay precedence:
  1. User local overlay (`addon/`, `paint/`, `variant/`)
  2. Active match server overlay (auto-synced custom maps & opponent `.tga` paintjobs by SHA-256)
  3. Base extracted directory loose files & `ZFS3` archives (`i82.zfs`, `mrm.zfs`, `bmp.zfs`, `tga.zfs`, `wav.zfs`, `Data/Shell/ui565.zfs`)
- Transparent `.mr~` LZB decompression for Terraformer custom maps.

## Workspace Crates
- `crates/i82-vfs`: `ZFS3`/`ZFSF`, `LZB` (`.mr~`), `where` config, `LocalDirProvider`, `MemoryOverlayProvider`, `HttpRangeProvider`, `LayeredVfs`.
- `crates/i82-formats`: Pure-Rust parsers for `.msa`, `.cdf`, `.vdf`, `.wdf`, `.stf`, `.def`, `.map`, `simtext.txt`, `paint/chart.txt`, `.mrm` terrain (`ZONV`/`ZONE`/`CLHM`), `.sbx`/`.six` binary meshes & BSP trees, `RIMF`/`ALPH`, `.bmp`, and `.tga`.
- `crates/i82-inspect`: Verification & inspection CLI (`verify`, `stats`, `dump`) validating 100% parse coverage against an extracted game directory.
- *(Phase 1+)* `i82-render`, `i82-sim` (`avian3d 0.8` + `lightyear 0.31`), `i82-ui` (`bevy_egui 0.43`), `i82-audio` (`bevy_kira_audio 0.27`), `i82-client`, `i82-server`.

## Multiplayer Modes
1. **Capture-the-Trout** (`a_ctfba1..4` Trout Zones + `a_ctffl1..4` trout, 2 teams, home-trout-required scoring, carrier-death swim-back + Save credit)
2. **Hot Potato** (`a_potato`, FFA, 15–300 s bomb timer, collision handoff, detonation)
3. **Kill Fest** (FFA or 2–4 teams, kill/time limit)
4. **Scored** (Cash/salvage combat, FFA or 2–4 teams)
5. **Race** (Checkpoint/lap mode along `.msa` `Road`/`Path` splines)
