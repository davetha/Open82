# Parity audit, Wave 26: MP edge cases, custom maps, arenas, pedestrian, audio

Method: code reading, `i82-inspect` dumps of all 15 MSA files, and the `wav.zfs` directory. Nothing was run: no two-client session, no browser, no custom addon load. No source changed. Wave 26A/B were editing concurrently, so line numbers are approximate. Wave 25 items (M1 to M12, H1, G1, L1) are not repeated unless new detail was found.

Labels: **C** confirmed in code or data (not observed at runtime), **I** inferred, **NR** not recovered.

## 0. Priority

| # | Gap | Sev | Label |
|---|---|---|---|
| R1 | A non-host who changes arena or mode (or drops a map) is kicked from the room | P0 | C |
| R2 | Room mod upload is capped at 2 MB, so a ~3 MB terrain cannot be shared; failure is silent | P0 | C |
| R3 | Dropped or room-supplied custom arenas can load incomplete or as an empty world | P0 | C (timing I) |
| R4 | Room mod routes have no auth and can override any asset name for peers; no room cap | P0 (security) | C |
| R5 | On-foot and `.45` handgun fire does no damage in MP | P1 | C |
| R6 | A player on foot can take a peer's car | P1 | C |
| R7 | Custom maps: `.aim`, water/reflection texture and dropped/mod WAVs are not loaded in web | P1 | C |
| R8 | Underground: fog range, sun, ambient level and clip distance do not change | P1 | C |
| R9 | All pedestrian rigs share one animation clip | P1 | C |
| R10 | `vfirblaz`/`eexonost` stack up to 3 copies | P2 | C |
| R11 | No lightning or `bthunder` in `m07`/`m15` | P2 | C (timing NR) |
| R12 | No pedestrian heal on regen pads | P2 | C |

## 1. Multiplayer

### R1. Non-host is ejected
- `switchArena` (`web/app.js` ~1105), the mode select handler (~2055) and the F6 `mode_changed` event (~1259) send `set_match` without checking host.
- The server answers a non-host with `error` (`mp.rs`, `SetMatch`).
- The client treats every `error` as a failed join: it opens the lobby and calls `leaveMultiplayer()` (~1375).
- Drag-and-drop ends in `switchArena`, so a guest who drops a map uploads it and is then removed.
- A rejected mid-match VDF follows the same path (Wave 25 M10).

Fix: send `set_match` only when `mpPeerId === mpHostPeerId`, and keep guests on the room's arena and mode. Give the server error a `fatal` flag (join failures only) and show the rest in chat.

### Mod limits and security (R2, R4)
- **C** `upload_room_mod` takes `Bytes` and no `DefaultBodyLimit` is set, so axum 0.8 limits the body to 2,097,152 bytes. `MAX_ROOM_MOD_BYTES` (32 MB per room) is never reached by one file. Retail terrains are 2.9 to 3.0 MB.
- **C** The client ignores the response status and swallows errors (`overlayDropped`).
- **C** `.zfs` is skipped. Only files dropped while already connected are uploaded; earlier drops and local-folder `addon/` content are never shared.
- **C** POST and GET check neither membership nor room password. Anyone can overwrite a file in any room, including official ones.
- **C** `syncRoomMod` skips only names the user added by hand (`shell.overlay`), not fetched game assets. So a room mod named like a stock `.vdf`, `.sbx` or texture replaces it for joiners.
- **C** `POST /api/rooms` is unlimited, and a room nobody joins is never removed. With 32 MB of mods each, memory is unbounded. WebSocket messages keep axum's large default, and chat and names have no length limit.

Fix: set a per-route body limit (e.g. 8 MB) and show upload errors. Require a join-issued peer token on both mod routes. Accept uploads from the host only. Allow only map extensions and reject names present in the base VFS. Cap rooms, expire empty ones, and set `max_message_size`.

### Password and join UX
- **C** The password field appears only for locked rooms, and a wrong password reopens the lobby with the message. This works.
- **C** No rate limit. Joining an id that no longer exists silently creates a new room with the joiner's password.
- **C** The lobby `host` name is not updated on host migration.

### Host migration
- **C** The new host is the lowest remaining peer id; `latest_mode_sync` and `broken_props` survive. Mid-lobby, ready flags persist.
- **C** `ModeSync` has no `match_time`, so a new host runs its own clock (Wave 25 M11).
- **I** Anything else the old host alone simulated and that `ModeSync` omits resumes from the new host's local state. Scores, trouts and potato carrier and timer are synced.

### R5, R6. On foot in MP
- **C** Handgun projectiles use `owner_vehicle_id: 0` (`i82-sim/src/lib.rs` ~1385, ~1414). The client sends `damage` only when `attacker_id` equals the player's vehicle id, so neither the in-car nor the on-foot handgun hurts peers.
- **C** On foot, `p_vid` is `None`, so no `fire` packet is sent and peers see and hear nothing.
- **C** Remote pedestrians are not projectile targets.
- **C** Entering accepts `!v.occupied || (v.team == 1 && v.speed_mps < 2.5)` (`lib.rs` ~1160). A parked peer car is unoccupied, and a slow team-1 peer car qualifies. The local player then drives a shadow that the next packet overwrites.
- **C** While on foot, the pose falls back to `vehicles.first()`. **I** After swapping cars and exiting, peers see the car jump to the original one.

Fix: give handgun shots the player's vehicle id plus a `from_ped` flag; add ped targets to hit tests; exclude `remote_vehicle_ids` from entry.

### M7 replication packet (still open)
`PeerPose` has on-foot fields but no `steer`, `braking`, `headlights`, `no2`, `wheel_blown` or HP. Add them to `State`, `PeerPose` (all `serde(default)`), the pose JSON and `upsert_remote_peer_state`. Suggested form: `steer: f32`, `flags: u8` (brake, lights, NO2), `wheel_blown: u8` bitmask.

### Late joiners

| State | Status |
|---|---|
| Team scores, trouts, potato | **C** synced (server replays last `ModeSync`, host resends) |
| Match time | **C** missing |
| Custom VDFs | **C** sent with peers; apply can fail on CDF cache miss (M8). VDFs over 8192 bytes are dropped silently, which also skips room rules |
| Broken props | **C** `welcome` calls `syncMatch` (deferred reload) and then applies breaks to the old arena, so they are lost if the arena differs. Check that 26B's carryover covers this |
| Break replay | **C** each replayed prop emits `PropBroken` with sound and debris, a burst on join. Add a `silent` flag |
| Mods | see R3 |

## 2. Custom maps

### R3. Load failures
1. **C** Drag-and-drop: `addOverlayFile` puts the `.msa` in the overlay before `switch_arena`. The client then takes the `vfs.overlay.exists(&msa_name)` shortcut (`i82-client/src/lib.rs` ~5802) and skips the dependency walk. Stock textures, objects, sky or terrain not already cached are never fetched.
2. **C** MP join: `syncRoomMod` calls are not awaited and run after `syncMatch`. If `.msa` arrives before `.mrm`, the terrain request returns 404, stays in `requested` forever, and the stage advances to `Ready`. How often this happens is **I**.
3. **C** `process_pending_reload` despawns the old arena before spawning the new one. On failure it only logs, leaving an empty world with no message.

Fix: always run the dependency walk (the overlay already short-circuits cached files). Fetch all room mods, then switch. Clear failed names from `requested` when a file is added. Show the load error and keep the old arena.

### R7. Missing custom content (web)
- `enqueue_level_radar` fetches `.aim` only for the nine retail stems, so a custom navmesh is ignored.
- The dependency walk never requests `msa.water.texture` or `reflection_map`, which `scene.rs` ~487 reads. This applies to retail water too unless the file is cached for another reason.
- `loadWavBuffer` reads only the local folder or `/assets/file/`, never the overlay, so dropped or room-mod WAVs are silent in MP and solo-hosted play.
- `loadWavBuffer` has no negative cache; a missing loop WAV is re-requested every frame.

### Modes that look sound
- **I** Local folder: `addon/` arenas are listed and resolve through the fetch bridge, so dependencies load (apart from R7).
- **I** Hosted server: `addon/` inside the server's game directory is listed (`is_custom`) and served to everyone. Server tests cover listing. This is the closest to the original workflow and should be the documented path.
- **C** An MP room whose arena exists only in the host's local folder cannot be joined correctly: nothing is shared.

## 3. Arenas

### R8. Underground (`sync_sky_to_camera`)

| Arena | Surface fog min/max | Underground min/max | Altitude band | UG ambient / diffuse | Clip surface / UG |
|---|---|---|---|---|---|
| m01 | 150/200 | 75/150 | 120 to 115 | 0.1 / 0.3 | 299 / 150 |
| m04, m09 | 150/250 | 75/150 | 35 to 30 | 0.1 / 0.3 | 300 / 150 |
| m08 | 150/200 | 100/140 | 121 to 101 | 0.0 / 0.0 | 200 / 150 |
| m12 (`Underground: 0`) | 89/299 | 75/150 | 120 to 110 | 0.1 / 0.3 | 300 / 150 |

- **C** Only ambient colour, ambient brightness and fog colour change.
- **C** Fog start and end, the directional sun, `Underground_Light_Diffuse` and the clip distance do not change.
- **C** Ambient brightness targets a fixed 140 and ignores `Underground_Light_Ambiant`. `m08` should be black (0.0/0.0).
- **I** Blend by camera altitude between the two `Fog_Altitude` values, not by time.

Spec: store both fog ranges (through `effective_fog_range`), sun colour and illuminance, and ambient values in `UndergroundLightingConfig`; interpolate all of them, and `far`, by the altitude factor.

### Hazards
- **C** No arena defines lava or acid surfaces. The only damaging surfaces in `m01` to `m15` are `Light-Vegetation` (3) and `Rock` (12), scaled to the same numbers in HP/s while moving. Retail units **NR**.
- **C** Exploding props damage vehicles within 18 m (1800, linear falloff) but not pedestrians or other props.
- **C** `apply_remote_prop_broken` emits no explosion or blast damage. **I** Usually the peer's cosmetic projectile breaks the prop first; if `break_prop` wins the race, the blast is skipped.
- Mall glass and jump ramps: no mismatch found by reading. Not run.

## 4. Pedestrian and audio

- **R9, C** `animate_pedestrian_rig_system` (~3900) picks one `clip_idx` and phase for every rig. Remote rigs copy the local jump, roll and fire, or use the fastest peer's speed. Fix: tag rig nodes with their owner and keep per-owner clip and phase.
- **C** Remote ped yaw snaps.
- **R12, C** No ped regen-pad heal.
- `ppushcar.wav` and `regenped.wav` are **not a porting gap**: the DLL names them, but neither is in this install's archives. If a ped heal cue is wanted, `regen.wav` exists (**I**).
- **R10, C** `vfirblaz.wav` (3.46 s) retriggers every 1.4 s and `eexonost.wav` (4.72 s) every 1.8 s. Make each a loop slot (web `syncLoopVoice`; native looped entity) that stops when the state clears. Retail loop or repeat **NR**.
- **C** Web one-shots have no voice cap, and a one-shot requested while its WAV is still loading is dropped.
- **R11, C** `bthunder.wav` is prefetched but never played and there is no flash. `m07` has no `env_sounds` that would supply it. Spec: every 8 to 25 s on `Thunderstorm`, raise ambient and sun for about 150 ms, then play thunder 0.5 to 2 s later. Values are tuned by eye (**NR**).

## 5. Wave 27 lanes

| Lane | Work | Files | Check |
|---|---|---|---|
| A. Room safety | R1, R2, R4 | `app.js`, `i82-server` | guest `set_match` keeps the socket; 3 MB upload succeeds; tokenless upload rejected |
| B. Custom load | R3, R7 | client `lib.rs` loader, `app.js` | loader test: overlay `.msa` still queues dependencies; failed reload keeps arena |
| C. Ped in MP | R5, R6, R12 | `i82-sim` | sim tests: handgun emits damage to a remote; remote car not enterable; pad heals |
| D. Remote visuals | M7 packet, R9 | `mp.rs`, client animation | packet round-trip with old-client defaults |
| E. Underground and storm | R8, R11 | `i82-render/sky.rs`, client sky sync | pure blend test at both altitudes |
| F. Audio | R10, voice cap, negative cache | `app.js`, `i82-audio` | one loop instance while burning |

Order: A first (small, independent). B and D both touch client `lib.rs`; merge B first. C, E and F can run in parallel once Wave 26 lands.
