# Parity audit, Wave 37: vehicle visuals, audio, custom maps

2026-12-27. Read-only. Sources: code reading, `i82.zfs`/`wav.zfs` parsed with Python, `i82-inspect model` (the existing debug binary), string scans of `i82sim.unpacked.dll` and `web/pkg/i82_client_bg.wasm`. **Nothing was built, tested or run in a browser.** Wave 37 was editing the tree, so line numbers are approximate.

**C** = confirmed in code, data or binary. **I** = inferred. **NR** = not recovered.

## 0. Priority

| # | Gap | Sev | Label |
|---|---|---|---|
| B1 | Browser build fetches 12 of 42 `.wdf`: most weapons silently vanish | **P0** | C |
| B2 | Browser build never fetches `.aim`: bots have no navmesh | P1 | C |
| M1 | Custom `.wav` in dropped or room mods never plays in the browser | P2 | C |
| M2 | Mod upload failures (403, 413, quota) are swallowed | P2 | C |
| M3 | A failed custom map load is silent | P2 | C |
| V1 | Shots leave from fixed offsets, not the car's weapon hardpoints | P2 | C code, I retail |
| V2 | Ped exits 2.4 m from centre, not at the car's `H_PED` point | P2 | C data, I use |
| M4 | `.mr~` terrain gets no textures | P3 | C |
| M5 | Asset cache is stale after changing source or leaving a room | P3 | C |
| M6 | Custom vehicles never appear in the vehicle list | P3 | C |
| A1 | Horn not heard from other players; `horn=` in a `.cdf` ignored | P3 | I / C |

## 1. Browser asset fetching

The WASM VFS is an in-memory overlay with nothing under it (`i82-client/src/lib.rs`, `wasm_main`). A file exists only if it was fetched by name or dropped. The native client reads the real VFS and has neither B1 nor B2.

**B1.** `WeaponCatalog::load_from_vfs` (`i82-sim/src/weapons.rs` ~346) lists `.wdf` files in that overlay. `wasm_start_level_fetch` (~6006) requests 12 by name. Nothing derives `.wdf` names from a `.vdf`: the dependency scan takes only the chassis and paint. `build_loadout` skips any weapon it cannot find, without a message.

Not fetched: Heavy MG, turreted Heavy and Light MG, cannon and turreted cannon, turreted rocket, radar missile, turreted laser and flamethrower, fire dropper, paint sprayer, all three karpoons, cutters, bumper, armor, L.A.R.S., all six shields, chaff, and the second tiers of flare, fire-X, N2O and SuCCLeR (30 files). The shipped WASM contains `gmlight1.wdf` but not `gmheavy1.wdf` or `gccannon.wdf`.

Effect: a garage or multiplayer car with these parts drives without them, and `find_weapon_def` draws no mesh for them. Stock cars have empty weapon lists and get the starter kit, which is fetched, so solo play looks normal.

Fix: fetch `{name}.wdf` for every weapon, special and shield item in each `.vdf` that arrives or is applied, and add the 30 stock names to the preload as a floor. The catalog is built once per session, so these must arrive before the session is created, or the catalog must be reloaded. Also log each skipped weapon.

**B2.** `enqueue_fetch` returns early for any key ending `.aim` (~5851), so the two later calls for `.aim` do nothing. `m01`, `m03`, `m04`, `m05`, `m07`, `m09`, `m12`, `m14` and `m15` name a navmesh in their `.msa`; `modes.rs` ~1046 and ~1130 use it for bot routing. Fix: delete that condition. A 404 on a map without one is harmless. If the exclusion was deliberate, no comment says why.

## 2. Custom maps and mods

**M1.** `loadWavBuffer` (`web/app.js` ~77) reads the local folder or `/assets/file/`, never the overlay. Dropped and room-mod sounds are loaded into WASM only, and the server's asset route does not serve room mods. Fix: keep overlay `.wav` bytes in JS, as `overlayTgaBytes` already does.

**M2.** `overlayDropped` posts each file with `.catch(() => {})` and never checks `res.ok`. The server rejects stock names (403), files over 8 MB (413) and rooms over 32 MB. The host sees the map work; other players get stock or missing files. Fix: report failures by name.

**M3.** In `FetchingMsa`, a missing or unparseable `.msa` leaves the loader waiting forever with no message (~6772). Failed fetches are also dropped without a log. Fix: show the file name and error. This breaks the "fail loud" rule.

**M4.** The dependency scan reads textures only from names ending `.mrm` (~6795). A dropped or Local Folder `.mr~` is stored under its own name, so its textures are never requested. Stock terrain is plain `.mrm` in `mrm.zfs`, so only packs are hit. Fix: match both and decompress.

**M5.** `loader.requested` is never cleared and the overlay is never emptied. After picking another folder, stock-named files fetched earlier are not re-read, so a pack's replacements are ignored. `syncRoomMod` skips any name already held without comparing `sha256`, and room files persist after leaving.

**M6.** The vehicle list comes from `/api/garage` (server VFS) even in Local Folder mode. A pack's `.vdf` never appears, and its custom `.wdf` is not fetched (B1). The local-folder arena list does include custom arenas.

Also:
- `indexGameDir` reads every `.zfs` in a folder; the native VFS opens only the seven standard names (`provider.rs` ~30), so a pack shipped as `.zfs` works in the browser and not on the server (C). Whether retail loads extra archives is NR.
- `enqueue_fetch` does not URL-encode names; a `#`, `?` or `%` in a pack file name would break the request (I).
- A peer can switch to a room arena before its mod downloads finish (I, not reproduced).
- Lookups are lower-cased on both sides; no case-sensitivity bug found. The `.msa` parser skips unknown keys.
- Not audited: `.sbx` and TGA/BMP variants that 1999 mod tools may emit. No sample pack is in the tree.

## 3. Vehicles

Checked and closed, no work (C, all 33 `carlist.def` chassis):
- No car has `H_DAMAGE`, `H_SMOKE` or `H_FIRE` nodes. Damage geometry is `H_CHUNK` and `H_HULK` only, so there are no dented variants to add. The DLL references `paintdmg.tga`; how retail applies it is NR.
- Every car has four `H_WHEELS` dummies and the port uses their transforms. `cxmindrl.cdf` comments out its second wheel model, so using the first is right.
- `c6x6`, `cufo` and `cmower` do not exist in `i82.zfs`. The golf cart is `cxgolfct`; the bus is `cxbusn`.

**V1.** Every car has `H_WEAPONS` dummies `GNF1/2`, `GNT1/2`, `GNR1/2`, `GND1/2`, `BUMPL/R` (golf cart: one `GND`, one `GNR`). The renderer mounts meshes on them, but `weapons.rs` ~730 fires from `±2.8 m` along the car at `+1.05 m` (turret `+1.65 m`). Examples: semi `cxmilkn` rear point is at z = -9.0, bus front at z = +5.05, golf cart front at z = +0.44. Fix: put the hardpoint positions in `VehiclePhysicsSpec` and use the slot's own. Retail firing from them is I.

**V2.** `H_DUMMIES/H_PED` marks a point beside the driver's door: `colightn` (1.10, 0, -0.31), `cxbusn` (1.46, 0, 4.00), `cxmindrl` (2.59, 0, -1.07). The DLL looks up `H_PED` next to the chassis keywords (`0x1026c77c`). `spawn_beside_vehicle` uses 2.4 m from centre. Use `H_PED` for exit **and as the door point for the Wave 37 entry rule (P3 there)**; this replaces that lane's side-midpoint fallback.

## 4. Audio

- **Horn.** `wav.zfs` has one horn, `vhorn4xx.wav`, and no shipped `.cdf` sets `horn` (C). Trucks and buses sounding like cars is correct. The DLL chassis keyword table does have `horn` (`0x1026cc6f`), so a mod may set it; the port parses only `siren` (C).
- Horn presses are not in the multiplayer flags (bits 1, 2, 4 = brake, lights, N2O) (C). That retail broadcasts them is I.
- **Engine pitch.** Retail curve is **NR**: no formula was recovered, so the linear `0.62 + rpm/6500 * 1.18` stands. Native and web differ only slightly in volume (0.28 vs 0.26 per RPM).
- **Skid.** Surface-to-wav mapping matches `sfcaudio.def`. Retail trigger threshold and volume are NR.
- **Ambience.** `m06.msa` names `bdesertc.wav`, which is not in `wav.zfs`: a retail data defect. Retail pitch and volume for `Global_Env_Sound` are NR. No change.

## 5. Wave 38 lanes

| Lane | Work | Files | Check |
|---|---|---|---|
| A. Web fetch | B1, B2, M4 | `i82-client/src/lib.rs` | In the browser, a garage car with Heavy MG and cannon keeps both; `m01` logs a navmesh. A native unit test cannot catch this: test the list of names to fetch |
| B. Web shell | M1, M2, M3, M5 | `web/app.js`, loader error in `lib.rs` | Drop a pack with a `.wav` and a stock-named file: sound plays, rejection is shown |
| C. Hardpoints | V1, V2 | `i82-sim/vehicle.rs`, `weapons.rs`, `pedestrian.rs` | unit: semi rear muzzle z < -8; bus exit point z near 4 |
| D. Small | M6, A1 | `web/app.js`, `cdf.rs`, `mp.rs` | custom `.vdf` listed; `horn=` honoured |

Order: A first (B1 is the only P0). A and B both touch `lib.rs` but in different functions. C depends on Wave 37's `lib.rs` and `vehicle.rs` changes landing. D is independent apart from `web/app.js` with B.
