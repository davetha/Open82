# Parity audit, Wave 30: shields HUD, shell windows, collision, multiplayer

2026-12-27. Read-only. Sources: `objdump` of `i82sim.unpacked.dll`; `.ldl`, `.wdf`, `shldicon.bmp` from the retail data; `Manual.PDF`; code reading. Nothing was run or clicked. Wave 30A-D were editing the tree, so line numbers are approximate.

Labels: **C** = confirmed in the binary, data or code. **I** = inferred. **NR** = not recovered.

## 0. Priority

| # | Gap | Sev | Label |
|---|---|---|---|
| M1 | A CTT match can load as Kill Fest: mode is applied to the old arena before the switch | P1 | C code |
| M2 | A mode change without an arena reload drops the time limit and potato timer | P1 | C code |
| M3 | Late joiner loses broken props when the room arena differs from the loaded one | P1 | C code |
| M4 | FFA to CTT switch with peers leaves everyone on team 0 | P1 | C code |
| P1 | Car-vs-car damage starts at 12 m/s; retail starts at 20 | P1 | C |
| S1 | Shield icons are missing from the HUD (draw routine now recovered) | P2 | C |
| M5 | Match clock is not synced; host migration can restart it | P2 | C code |
| M6 | Room mod upload needs no membership or password; implicit rooms bypass the 64 cap | P2 | C code |
| M7 | Solo bots stay, frozen, after joining a room on the same arena | P2 | I |
| U1 | Options has no volume sliders, difficulty or key config | P2 | C |
| U2 | No Kick Player or team/whisper chat | P2 | C |
| U3 | Local custom paint preview requests a server URL | P2 | C code |

## 1. Shield HUD (closes W29 H3)

### 1.1 Retail (all C unless marked)
- Table `0x10275708` = `wpnicon1.bmp`, `wpnicon2.bmp`, `shldicon.bmp`. The HUD ctor (`0x101550a0` area, loop at `0x1015510c`) loads them into `this+0x14/0x18/0x1c`.
- The draw method is `0x101552c0` (vtable `0x10231a68`, slot 1): weapon rows, then 5 special rows, then **shields** at `0x10157138..0x10157ca9`.
- One icon per equipped shield, in the vehicle's slot order, in a horizontal row at the top of the screen:

| Item | Value at 640x480 |
|---|---|
| First icon top-left | x = 115, y = 19 |
| Icon size | 24 x 24 |
| Step | 38 to the right |
| Source cell | 32x32 in `shldicon.bmp`, inset 1 px (30x30); `col = idx & 1`, `row = idx >> 1` |

- `idx` comes from the bit table `0x10275788`:

| idx | bit | `.wdf` type | Retail name |
|---|---|---|---|
| 0 | 0x08 | Radar_Missile_Shielding (`gshradrm`) | Radar Missile Shield |
| 1 | 0x04 | Heat_Missile_Shielding (`gsheatms`) | Heat Missile Shield |
| 2 | 0x10 | CHIP_Shielding (`gshpress`) | Smell-So-Swell |
| 3 | 0x02 | Acid_Shielding | no `.wdf` shipped |
| 4 | 0x01 | Flame_Shielding (`gshflame`) | Fire Shielding |
| 5 | 0x20 | Electro_Shielding (`gshlctro`) | Surge Shield |
| 6 | 0x40 | Energy_Shielding (`gshenrgy`) | Reflect-o-Shield |

- **Flash on block.** Each slot has a timer (`+0xac`). `0x101cb230(bit)` is called from the damage sites; if the car has that shield, `0x101cb0c0` sets the timer to 2.5 s. `0x101cb310` counts it down by `dt`.
- **Tint.** `h = timer / 2.5`, or 0 when idle. Icon ARGB lerps `0x40FFFFFF -> 0xFFFFFFFF` by `h`. Idle shields are 25% opaque.
- **Frame.** Four untextured 2 px bars around the icon, black, alpha `0x20 -> 0x90` by `h`.
- **I** The same function (`0x101cb0c0`) also restarts a sound, taken to be `shield.wav`.
- **NR** A further global fade (`ebp-0x3c`) that blends colours; whether the row is hidden in Interior view. It is drawn by the same routine as the weapon rows, which the retail cockpit capture does not show.
- `shldicon.bmp` has no other reference, so I found nothing that puts shields in the yellow slots of `G_weapons`. Leave those alone (**NR**).

### 1.2 Port
- `i82-ui/src/lib.rs:299` loads only the right-hand special column of `shldicon.bmp`.
- `ShieldFlags` (`vehicle.rs:21`) has all six shipped types: `surge` = Electro, `reflect` = Energy, `air_freshener` = CHIP.
- Spec: keep the shields in loadout order, add a per-slot flash timer set wherever a flag blocks something (`weapons.rs` 945, 1075, 1159, 1170-1210, 1265), draw per 1.1. Replicating the flash to peers is not needed: the HUD is local.

## 2. Shell windows

Windows found: `i82.ldl` (splash, training, graphics, options, keyconfig, customcar, vehiclebox, debrief, repaint, custompaint, import paint, load/save trip, load/save keyconfig, exit, credits), `lobby.ldl` (lobby, join/create/leave/password dialogs), `joingame.ldl` (join list), `launch.ldl` (host and guest staging, two limit dialogs). Comparison is by control names, not pixels.

| # | Retail control | Web | Sev | Label |
|---|---|---|---|---|
| U1 | `optionswindow`: Sound, Speech, Music, Audio volume sliders | one on/off audio button; fixed volumes in `app.js` | P2 | C |
| U1 | Difficulty high/medium/low, subtitles, force feedback | none found | P2 | C (difficulty effect NR) |
| U1 | `keyconfigwindow`: ~60 bindable actions, save/load sets | hard-coded keys in `i82-client` | P2 | C |
| U2 | `launchcreatewindow`: Kick Player; "host has kicked you" string | no packet | P2 | C |
| U2 | Chat switches Whisper / Team / Public | `Chat{text}` is public only | P2 | C |
| M1 (W29) | AI players list with Add / Change / Delete, `toomuchai` dialog | still none | P2 | C |
| - | Player Info button (lobby and launch) | none | P3 | C |
| - | `graphicoptionswindow`: screen, display, 5 detail sliders | none | P3 | C |
| - | Training: two tapes | none | P3 | C |

- **Instant Action.** `i82.ldl` has only the splash button, no AI or vehicle picker window. Retail's list is `igames.cfg`, which we already show. Do not invent a picker for parity; AI control belongs in the MP staging window.
- **U3.** `garage.js:1273` merges local-folder `.tga` names into the paint list, but `garage.js:1294` sets `uiAssetUrl(paint)`, which is always a server URL (`app.js:468`). A paint that exists only in the browser should show a broken preview. Fix: decode the overlay bytes to a blob URL, or say "preview unavailable". Not reproduced.

## 3. Collision, damage, handling

### 3.1 P1: car-vs-car damage threshold
- **C** `0x101cffc1`: `v_eff = j*(mA+mB)/(mA*mB)`; `if v_eff <= 20 (0x10234dd0) return`; else `v = min(v_eff, 60)`, `dmg = 5*v*(v-20)`, split by the other car's mass share; front bumper x0.2 to self, x3 to target.
- `vehicle.rs:1640-1649` adds `(v_eff - 12) * 65` for 12..20. No retail source; `PHYSICS_RE.md` 10.3 already says zero. Walls already use 20 (`vehicle.rs:1526`).
- Fix: gate on `v_eff > 20.0`. Effect: up to about 500 fewer raw damage per medium bump.

### 3.2 Smaller differences
| Item | Retail | Port | Label |
|---|---|---|---|
| Lever arm | always 1.48 m (`PHYSICS_RE.md` 10.3) | `clamp_length_max(1.48)`, so shorter arms stay short | C doc, not re-read |
| Persistent overlap | adds 1.0/1.6/2.9/4.7 m/s separation | positional push only | I |
| Bumper ram test | direction from car to contact vs forward | collision normal vs forward | C doc, P3 |

The restitution (0.6) and the mass-ratio split match.

### 3.3 Blown tires
- **NR** No retail trigger found. The DLL's only "tire" strings are `Tire_Smoke` and the two friction keys, and the manual does not mention flats.
- Ours: `vehicle.rs:666` blows a wheel chosen by `seed & 3` once suspension damage passes 0.72, from any damage source. Keep it, but treat it as a port invention until a retail writer is found. Do not add mine or weapon tire rules.

### 3.4 Overturned cars
- **C** manual p.33: gyros tend to right the car; a car resting on its top can be flipped on foot with X; the gyro can also do it from inside, at some risk.
- Port: on-foot flip and exit-while-overturned exist; bots self-right after 4.5 s. Missing: the in-car flip (trigger and risk **NR**). `overturned = up.y < 0.25` (`vehicle.rs:849`) also counts a car on its side; retail text says "on its top" (**I**, P3).
- **NR** Any upside-down fire or ejection.

## 4. Multiplayer

All **C** by code reading unless marked; none reproduced with two clients.

- **M1.** `syncMatch`, `match_launched`, `match_restarted` and Instant Action call `set_game_mode` before `switch_arena`. `set_game_mode` turns CTT into Kill Fest if the *current* world has no trout zones (`i82-sim/src/lib.rs:407`), and the arena swap preserves that mode (`i82-client/src/lib.rs:5120`). Fix: preserve the *requested* mode and apply the fallback against the new world only.
- **M2.** `set_game_mode` builds a new `ModeRuntime` with `time_limit_sec: 0.0` (`modes.rs:258`). `welcome` sends options first, then the mode, so a same-arena joiner has no limit; so does any mode-only change. Fix: keep both options on the session and reapply them inside `set_game_mode`.
- **M3.** `app.js` applies `welcome.broken_props` right after `switch_arena`, which only queues an async load. The props are broken in the old world and lost. Nothing resends them. Fix: keep the set in the loader and apply after spawn; clear it on arena change or restart. (Trout, potato and scores heal through the periodic `mode_sync`.)
- **M4.** Teams are assigned only at `Join` (0 in non-CTT). `SetMatch` does not reassign, and `set_game_mode` skips rebalancing when remote peers exist. Fix: server reassigns on a mode change and broadcasts `peer_team_changed`.
- **M5.** `ModeSync` has no match time. Every client counts from its own join, so a late joiner shows the wrong clock, and after host migration to them the match runs longer. Add `match_time` to the packet and `apply_authoritative_mode_sync`.
- **M6.** `POST /api/rooms/{room}/mods/{name}` checks only the stock-asset name and size. Anyone who knows a room key can add or overwrite its mods, even in a password room. Require a per-peer token from `welcome`. Separately, `Join` with an unknown key creates a room without the 64-room check; apply the same cap.
- **M7 (I).** `run_bots` is false once any remote vehicle exists (`lib.rs:1569`), but solo bots are not removed unless the arena reloads. The first player has idle bot cars that others do not see. Remove them on join.
- **Lesser (C):** a lagged broadcast receiver silently drops messages, including `match_changed` and `prop_broken` (`mp.rs` `recv().await.ok()`); chat text and names have no length cap; `set_match` does not validate the arena id; `Damage`, `Killed` and `BreakProp` are trusted from clients.

## 5. Wave 31 lanes

| Lane | Work | Files | Check |
|---|---|---|---|
| A. Match state | M1, M2, M3, M7 | `i82-sim/lib.rs`, `i82-client`, `app.js` | unit: CTT requested from a no-trout world stays CTT; limit survives `set_game_mode` |
| B. Server | M4, M5 packet, M6, lag notice, length caps | `mp.rs`, `i82-server/lib.rs` | upload without token is 403; mode switch gives teams 1/2 |
| C. Collision | P1 | `vehicle.rs` | 15 m/s hit does no damage, 25 m/s does |
| D. Shield HUD | S1 | `vehicle.rs`, `weapons.rs`, `i82-ui` | blocked hit brightens its icon for 2.5 s |
| E. Shell | U1 volumes, U3, then key config; kick and team chat after B | `web/` | sliders change playback volume; local paint previews |

C goes first (one line, shares `vehicle.rs` with D). A and B share only the M5 field. E is independent apart from kick and team chat.
