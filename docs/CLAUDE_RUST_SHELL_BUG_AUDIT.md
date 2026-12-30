# Open82 Rust Shell Audit: Bugs, Regressions, Menu Design (Waves 162-170)

- **Audited:** `e3e1f900` (Wave 170), compared with pre-migration `d938db6d` and the retail `ui565.zfs`, `.ldl` and `.def` data.
- **Read-only.** No source file was changed. This report is the only output.

## Verdict

The shell draws and launches arenas, but it is not a 1:1 port, and the migration dropped a large part of the old web app (6,527 lines of `app.js` became 549).

Three problems matter most:

1. **What the menu says is not what you get.** The card and Garage show one loadout and the game gives you another (P0-1). Restart, Rematch and multiplayer throw your build away (P0-2).
2. **Multiplayer breaks at the points where matches change.** Rematch reopens the result screen over the new match, ESC freezes the host's bots for everyone, and desktop cannot join HTTPS servers.
3. **The screens are generic flex panels on stretched retail art.** Retail is a fixed 800x600 layout with known pixel positions. Tuning padding will not get there; the Main Menu, Customize Car and Loading screens need the layouts in sections A, C and D.

## Counts

| Severity | Count |
|---|---|
| P0 Broken / regressions | 14 |
| P1 Major bugs and missing features | 27 |
| P2 Visual and 1999 styling defects | 23 |
| P3 Polish | 11 |
| **Total** | **75** |

## Evidence labels

| Label | Meaning |
|---|---|
| **LIVE** | Reproduced against `http://127.0.0.1:8080` |
| **CODE** | Follows from the cited code. Not run |
| **SHOT** | Visible in a repo screenshot, the user's screenshot, or a live capture |
| **ASSET** | Read from retail data or the retail DLL |

Paths are shortened: `shell/x.rs` is `crates/i82-client/src/shell/x.rs`, `lib.rs` is `crates/i82-client/src/lib.rs`, `sim` is `crates/i82-sim/src/lib.rs`. "Old" means `d938db6d:web/`.

---

# P0: Broken / Regressions

### P0-1. The car you see is not the car you drive (CODE, ASSET)
- **Repro:** fresh start. The card says "$18175 | 4 mounted parts". Click QUICK DRIVE.
- **Shown:** `load_vehicle` picks the first variant that has weapons, "Preconfig A": 2x Light MG, Rocket Launcher, Heavy MG (`shell/garage.rs:413-420`).
- **Launched:** the build is sent only if `dirty_custom_vdf` is set (`shell/mod.rs:547`, `:642`, `:411`), and `load_variant` clears that flag (`shell/garage.rs:432`). So the launch sends just `litstock.vdf`. That retail file has an **empty** `Weapons {}` block, so the sim fits a starter kit instead: Light MG, Rocket, **IR Missile, Oil Dropper**, plus specials (`crates/i82-sim/src/weapons.rs:1051-1090`).
- **Also:** cycling VARIANT in the Garage (`shell/mod.rs:949-958`) never sets the flag. Choosing "Oiler" and then Quick Drive, Instant Action or MP join ignores it. Only EQUIP & DRIVE works.
- **Fix:** always send the VDF text for the displayed build. Add one helper, `current_loadout(shell, catalog) -> (vdf, vdf_text)`, use it in every launch and join path, and delete the `dirty_custom_vdf` gate.

### P0-2. Restart, Rematch and presets wipe your build and paint (CODE)
- **Cause:** `RestartCurrent` (`shell/mod.rs:567-581`), solo `ResultRematch` (`:1478-1491`) and `LaunchInstantPreset` (`:611-628`) pass `custom_vdf: None`. `queue_arena_launch` turns that into `clear_custom_vdf = true` (`:383-389`).
- **Fix:** store the last launch as a `LaunchSpec` (level, mode, vehicle, VDF text, bots, skill, limits, roster) and replay it. Use P0-1's helper for presets.

### P0-3. Restarting a Trip mission swaps in your garage car (CODE)
- **Cause:** `RestartCurrent` always sends the garage car plus `ia_bots` and `ia_skill` (`shell/mod.rs:567-581`). `process_pending_reload` applies the vehicle with no mission check (`lib.rs:11372-11383`).
- **Also:** `LaunchTrip` passes `None`, which keeps the previous sim's `persisted_vehicle_vdf`, time limit, score limit and AI roster (`lib.rs:11185-11192`, `:11229-11263`). Instant Action followed by New Trip leaks all of them into the mission.
- **Fix:** add `clear_vehicle_vdf` to `PendingSceneReload`. For mission launches, clear vehicle, VDF, roster and limits. `LaunchSpec` (P0-2) makes Restart correct.

### P0-4. Every multiplayer load drops your custom car (CODE)
- **Cause:** the `welcome` handler (`shell/mod.rs:1850-1859`) and the `match_launched` / `match_restarted` / `match_changed` handler (`:1980-1989`) call `queue_arena_launch(..., custom_vdf: None, ...)`. The join packet did carry your VDF, but your own sim clears it. The 20 Hz state packet then sends `custom_vdf: null` (`:1725`).
- **Fix:** pass the current loadout text in both places.

### P0-5. Rematch reopens the old result screen over the new match (CODE)
- **Repro:** MP match ends, host presses Rematch.
- **Cause:** `handle_ws_packet` calls `queue_arena_launch`, which sets `prev_match_over = false` (`shell/mod.rs:377`). Later in the **same** system run, `:1649-1672` sees the old sim still at `match_over == true` and opens MatchResult again. The new arena then loads behind an open menu, and an open menu halts the sim (P0-6).
- **Solo:** the same on web, where loading is asynchronous. On native it is a system-order race.
- **Fix:** skip the match-over check while `loading_level.is_some()`, and set `prev_match_over` from the new sim when loading completes.

### P0-6. ESC in multiplayer freezes you, and the host's ESC freezes the bots (CODE)
- **Cause:** `step_simulation_system` returns whenever the shell is open (`lib.rs:3966`), with no MP check. Meanwhile `state` keeps sending the frozen position with its last non-zero velocity (`shell/mod.rs:1691-1745`). If the host opens ESC, the bots and match clock stop for the room.
- **Fix:** return early only when `net.local_peer_id.is_none()`. In MP keep stepping, and feed empty inputs as `typing_chat` already does (`lib.rs:3969-3971`).

### P0-7. A failed arena load leaves you on the loading screen (CODE)
- **Repro:** launch a level that fails to parse, or a custom map with a missing dependency.
- **Cause:** the `Err` branch (`lib.rs:11429-11447`) never clears `shell.loading_level`. Its web error goes to a queue nobody reads (P1-1).
- **Fix:** add `shell.loading_error: Option<String>`. On error clear `loading_level`, set `open = true` and show the message. Handle a 404 `.msa` in `wasm_poll_assets` the same way.

### P0-8. Desktop cannot join any HTTPS server (CODE)
- **Cause:** `ws_url()` produces `wss://` for an https base, but `parse_ws_host_port` accepts only `ws://` and `http://` (`shell/net.rs:396-416`). `tungstenite` is built with only the `handshake` feature (`Cargo.toml:66`).
- **Fix:** enable `rustls-tls-webpki-roots`, default to port 443 for `wss`, and connect with `tungstenite::client_tls`.

### P0-9. Desktop joins fail on links slower than about 25 ms (CODE)
- **Cause:** the socket gets a 25 ms read timeout **before** the handshake (`shell/net.rs:321-323`). A timeout there makes tungstenite return `HandshakeError::Interrupted`, and the code treats any error as fatal (`:326-331`). Localhost and LAN hide this.
- **Fix:** use a 10 s timeout for the handshake, then set the short timeout on the connected socket.

### P0-10. Lost Features vehicles do not work (LIVE for the files, CODE for the effect)

| Entry | File | Server |
|---|---|---|
| Attack Helicopter | `heligen01.vdf` | **404**. Typo; `helgen01.vdf` is 200 |
| Giant Boss Robot | `robot01.vdf` | **404** |
| Lost bike / Orphan Vault | `lostbike.vdf` | **404** |
| UFO | `ufogen01.vdf` | 200 |

- **Cause:** the typo is at `crates/i82-sim/src/catalog.rs:253`; the Garage uses the correct name, so the two cannot match. The launch passes only a filename (`shell/mod.rs:1177-1202`). A missing file silently becomes `fallback_muscle()`, a Lightning (`sim:6210`).
- **Old:** generated the VDF text and overlays first (`old app.js:3073-3084`).
- **Fix:** correct the typo, build VDF text for bike and robot from the Lost catalog entry, pass it as `custom_vdf`, and log and show an error when the fallback is used.

### P0-11. Lost weapons vanish when you drive (CODE)
- **Cause:** the Garage places parts from `weapons_with_lost(..)`, but `build_vdf_text` (`shell/garage.rs:724`), `compute_totals` (`:653`) and `load_variant` (`:453`) look only in `catalog.weapons` and skip unknown parts.
- **Effect:** the part shows in the grid but has no cost or weight and is absent from the car and the saved `.vdf`.
- **Fix:** pass the merged weapon list into all three.

### P0-12. Key bindings are ignored on the first launch (CODE)
- **Repro:** start in the menu with saved or changed bindings, then launch. Default keys apply.
- **Cause:** the reload copies bindings from the previous sim (`lib.rs:11264-11267`), and there is none on first launch. `shell.keybindings` reaches the sim only while rebinding (`shell/mod.rs:206-208`, `:1345-1347`).
- **Fix:** use `shell.keybindings` when `active_sim` is `None`, or better, make the shell the single owner.

### P0-13. The web build saves nothing (LIVE: `localStorage` empty; CODE)
- **Lost:** garage builds, bindings, six trip saves plus checkpoint, completed missions, and all graphics, audio and gameplay options. The old app wrote about 20 literal `i82*` keys, including `i82_custom_variants_v1`, `i82_trip_saves_v1` and `i82_trip_completed_v1`.
- **Native:** saves only bindings, only when the game folder is known, and ignores write errors (`shell/mod.rs:210-214`, `:1349-1353`).
- **Fix:** one serde `ShellSettings` struct. Use `localStorage` on web and the platform config directory on native. Keep the old key names so existing saves return.

### P0-14. Setting SFX volume to 0% makes sounds loud on web (CODE)
- **Cause:** `Number(volume) || 0.75` (`web/app.js:291`). Zero is falsy, so 0% becomes 0.75.
- **Fix:** `const v = Number(volume); const effVol = Number.isFinite(v) ? clamp(v, 0, 1) : 0.75;`. The same pattern is at `:324` (VO). Music (`:341`) is safe because it returns early at 0.

---

# P1: Major Bugs and Missing Features

### P1-1. Dead web event queue (CODE)
`WASM_OUTBOUND_MP` is written at `lib.rs:4454` (rumble), `:11443` (arena error), `:14015` (mode sync) and `:14627` (mission result). The shell drains a **different** queue, `SHARED_OUTBOUND_MP` (`lib.rs:27`), and `app.js` never calls `drain_mp_events_json`. Rumble and arena errors are lost, and the queue grows without limit. **Fix:** route errors and results through shell state, drain rumble in `app.js`, and delete the rest.

### P1-2. Gamepad support is gone on web (CODE)
Old: `pollGamepadFrame`, `old app.js:4552`. New: `set_gamepad_input` is called only for touch (`web/app.js:518-528`). Native has no gamepad backend either; no `bevy_gilrs` feature is enabled. **Fix:** port the poll loop, then add `bevy_gilrs` and menu navigation.

### P1-3. In-game graphics options restart the match (CODE)
`OptionsCyclePreset` (`shell/mod.rs:1227-1241`) and every `OptionsToggleRealism` (`:1242-1255`) reload the level, lose progress, and set no loading state. Seven toggles mean seven reloads. **Fix:** collect changes, show "Apply (restarts match)", and reload only for options that need it.

### P1-4. TEAM and WHISPER lobby messages sent with Enter go to everyone (CODE)
The Enter handler builds a bare chat packet with no channel (`shell/mod.rs:235-242`). The Send button and in-game chat use `send_mp_chat_message` correctly. **This is a privacy bug. Fix it first in P1.** **Fix:** call `send_mp_chat_message` there too.

### P1-5. Whispers can go to the wrong player (CODE)
The target is an index into a live peer list (`shell/mod.rs:157-164`). If someone leaves while you type, it shifts. **Fix:** store the target `peer_id` and cancel if that peer leaves.

### P1-6. Team choice never reaches the game (CODE)
`MpCycleTeam` and `peer_team_changed` update only the roster (`shell/mod.rs:755-761`, `:1900-1906`), and `welcome.team` is stored but not applied (`:1807`). `team_count` in match packets is ignored. **Fix:** call `apply_local_team_and_relocate` when loading completes and on team changes.

### P1-7. Host arena/mode controls overwrite the room's bots (CODE)
`set_match` sends the local form's `host_ai_bots` and `host_ai_skill` (`shell/mod.rs:800`, `:822`), not `net.room_ai_bots`. A migrated host silently resets bots. Each arrow click also reloads the arena for everyone. **Fix:** send the room's values, and stage changes behind one Apply button.

### P1-8. "Synchronize Launch" is bypassed (CODE)
`match_changed` always launches (`shell/mod.rs:1959-1990`), even when the packet says `sync_launch: true`. **Fix:** when it is true, update the lobby only and wait for `match_launched`.

### P1-9. Ready state goes stale after a launch (CODE)
The server clears every `ready` flag on launch (`crates/i82-server/src/mp.rs:2649-2653`). The client clears neither `local_ready` nor the roster. The next Ready click therefore sends `false`. **Fix:** clear both on `match_launched`.

### P1-10. Exit and disconnect leave multiplayer ghosts (CODE)
`ExitToMainMenu` (`shell/mod.rs:582-586`) and `WsClosed` (`:1566-1575`) do not call `set_local_peer_id(None)`; `MpLeaveRoom` does (`:738-746`). Remote cars stay, and the next solo game loads without bots because the peer id is preserved (`lib.rs:11302`). **Fix:** one `leave_multiplayer()` helper used by all three.

### P1-11. "Restart" in multiplayer reloads only you (CODE)
`RestartCurrent` has no MP check. **Fix:** the host sends `restart_match`; hide or disable it for guests.

### P1-12. Same-level restart on web skips the loading screen (CODE)
Loading is "done" when the level name matches and `next_level` is `None` (`shell/mod.rs:1596-1607`). On web that is already true for a same-level restart. Join-time hazards, broken props and remote cars are then applied to the **old** sim and lost. **Fix:** use a load generation counter, not the level name.

### P1-13. Garage has no room rule checks (CODE)
`RoomSummaryDto` has no `max_value`, `max_weight_class` or `restrict_flags` (`shell/net.rs:8-28`), although the server sends them. You learn your car is illegal only when the server rejects you. Old: `validateRoomRules` and "BANNED" tags (`old garage.js`). **Fix:** parse the fields, port the validator, dim illegal parts and block Accept.

### P1-14. Retail part limits are missing (CODE)
The old `canPlace` allowed at most **1 shield** (armor excluded) and **2 specials**. The Rust `can_place` (`shell/garage.rs:496-559`) checks neither. **Fix:** port both rules.

### P1-15. Upgrades do not use internal space (CODE)
Each tier above Stock should reserve one internal cell, filling from the end of IntSpace3 back, 10 cells in total (old `lockedInternalMap`, `setUpgradeTier`). In Rust, upgrades are free (`shell/mod.rs:1066-1082`), and `internal_used` counts parts, not cells (`shell/garage.rs:657-659`). **Fix:** port the lock map.

### P1-16. Clicking an empty notch removes the part (CODE)
`remove_at` tests the bounding box (`shell/garage.rs:609-612`), while placement uses the mask. This affects the 11 parts with notched shapes, mainly turrets. **Fix:** also require `part_cell_filled(wp, x - pl.x, y - pl.y)`.

### P1-17. The selected part can be invisible (CODE)
Changing filter or bay keeps `selected_part_idx` (`shell/mod.rs:918-927`). A grid click then mounts a part that is not listed. Auto-Fit silently picks another part if the selected one does not fit (`:988-996`). **Fix:** clear the selection on change, and require one for Auto-Fit.

### P1-18. In-game Equip fails silently (CODE)
`GarageEquipAndDrive` ignores the `bool` from `set_player_custom_vdf` (`shell/mod.rs:1090-1093`), stores the VDF and closes the menu. On web, a chassis whose `.cdf` is not yet downloaded returns `false`, so nothing changes. **Fix:** check the result. On web, fetch dependencies first as `WasmBridgeCmd::ApplyCustomVdf` does.

### P1-19. Remote cars on web can stay as fallbacks (CODE)
`peer_state` applies remote VDFs directly (`shell/mod.rs:2045-2051`) and discards failures. The old bridge fetched missing files and retried. Every packet also carries the full VDF text at 20 Hz. **Fix:** send the VDF only when it changes, and queue the asset fetch on failure.

### P1-20. Trip save/load and debrief are gone (CODE)
"Load Trip" is a mission list. Six save slots, auto checkpoint and completed-mission tracking are missing. "Exit Mission" never ends the mission or shows the debrief (old `end_mission_incomplete`, `old app.js:6441`), and the "MISSION PAUSED" strip stays because `has_launched_game` is never cleared. **Fix:** restore saves on top of P0-13 and add a real end-mission path.

### P1-21. Missing audio features (CODE)
- Subtitles and captions (`old app.js:418-440`)
- Two-part Taurus poetry sequence (`old app.js:510`)
- Profanity VO name lookup (`old app.js:454`)
- The menu's Profanity button does nothing before the first launch, and always reads "TOGGLE" (`shell/mod.rs:1308-1321`)

### P1-22. "Test Taurus Poetry" cannot play on web (CODE)
It requests `Data/VO/<clip>` as a sound file (`shell/mod.rs:1331`), not the working `/assets/vo/<clip>` route used by `playVoClip`. **Fix:** queue a `vo` event.

### P1-23. Missing options and setup controls (CODE)
- **Options:** particle detail, auto-respawn, subtitles, rumble, bail-out dive, and the retail-1999 vs WASD key preset (`old app.js:5910`)
- **Host game:** time limit is always 10 min and score limit always 0 with no control (`shell/mod.rs:904-905`); no team count, potato timer or auto-respawn; no `no_energy_weapons`, `no_liquid_throwers`, `no_slug` or `no_missiles`
- **Instant Action:** the custom roster changes only aggression on fixed bots (`shell/ui.rs:1574-1585`). Name, car and team editing are gone

### P1-24. Volume and mute changes wait until you resume (CODE)
Mix values update only in `step_simulation_system`, which is halted in the menu. On web, `app.js` reads stale state. On native I found no code that pauses the loop sinks, so engine and weapon loops probably keep playing at their last volume; I did not listen to it. **Fix:** a small system that applies mix and pause state every frame.

### P1-25. Room browser hides what you need (CODE, SHOT)
No password lock icon although `has_password` is parsed, no description, limits or bot count, and only the first 8 rooms (`shell/ui.rs:1976-1993`). `join_password` falls back to your **host** password (`shell/mod.rs:417-423`), which sends it to unrelated servers. **Fix:** show the columns, add scrolling, remove the fallback.

### P1-26. Local folder and custom map loading (CODE)
- Native reads only the top level of the folder and loads everything into memory on the main thread (`shell/mod.rs:1385-1396`)
- Archives (`.zfs`, `.vol`) are inserted as raw files and never opened, on both platforms (`web/app.js:388`)
- Native "Load Custom .MSA" reads every file beside the map, which could be all of `~/Downloads` (`shell/mod.rs:1423-1435`)
- Web "Load Custom .MSA" calls `switch_arena` without telling the shell, so the map loads behind the open menu (`web/app.js:425-433`)
- Drag and drop is gone (`old app.js:4350`)

**Fix:** mount through the VFS archive code, load only files the map references, and add a `launch_custom_map(name)` export that calls `queue_arena_launch`.

### P1-27. Web catalog failures are silent (CODE)
`fetch_remote_catalog` ignores every error (`shell/net.rs:170-197`), leaving a near-empty Garage with no message. Failed art downloads are marked requested and never retried (`shell/art.rs:56-74`). **Fix:** emit an error event with a Retry button, and retry art with a limit.

---

# P2: Visual and 1999 Styling Defects

**Main Menu** (spec in section A; SHOT, ASSET)

| ID | Defect | Cause | Fix |
|---|---|---|---|
| P2-1 | Everything is laid out by flexbox, not the retail grid | `shell/ui.rs:304-345`, `:1048-1373` | 800x600 canvas, absolute positions |
| P2-2 | Art distorted: 800x600 drawn at about 918x666 inside a dark blue gutter | 960x690 console, 3 px border, 18/12 px padding, `:315-330` | No border or padding, keep 4:3 |
| P2-3 | Left buttons stretched to about 11.5:1 (native 3.83:1); LED smeared; bay bolts and frame covered | `width: 100%, height: 34`, `:3502-3506` | 161x42, native ratio |
| P2-4 | Eight buttons crammed at the top, lower bay empty | 5 px row gap, `:1092` | 43 px pitch from y=106 |
| P2-5 | Invented header bar covers the bezel and hoses | `render_header`, `:987-1045` | Remove. Retail has no header |
| P2-6 | Invented sublabels ("17 MISSIONS", "ESC") sit on the button's end cap | `:1098-1165` | Remove |
| P2-7 | Vehicle card, six buttons and footer cover the gauges and sockets | `:1176-1372` | Move extras to a second screen |
| P2-8 | Bottom keys have unequal widths and miss their sockets, with visible seams | `flex_grow: 1` and percentage padding, `:744-762`, `:879-885` | Fixed 104x67 at fixed positions |
| P2-9 | Key labels printed on the jewels in black boxes, metal label slots empty | `:888-904` | Text in the slots at y=512 |
| P2-10 | Monospace font everywhere | Bevy `default_font` | Bold italic sans, section A |
| P2-11 | "Exit / Drive" starts a drive instead of exiting; native adds a ninth button | `:1154-1174` | EXIT quits on native, returns to splash on web |

**Garage, Chassis, Repaint** (spec in section C; SHOT, ASSET)

| ID | Defect | Cause | Fix |
|---|---|---|---|
| P2-12 | One bay at a time behind tabs named `FrontSpace`, `IntSpace1` | `shell/ui.rs:2263-2272` | All bays at once with retail names |
| P2-13 | No car outline. `silhouette_file` is never drawn | `render_garage_screen`, `:2190` | Draw `svcwcr01` / `svcwcr04` |
| P2-14 | Cells are 40x30, so plates and part art are distorted, under green and amber boxes | `:2280-2338` | 22 px square cells, no CSS-style boxes |
| P2-15 | Wrong bay plates: every internal bay, plus rear bays **swapped** on Large and Truck/Bus | `grid_plate_rim` hardcodes names, `shell/garage.rs:752-778` | Use the `.def` filename |
| P2-16 | Parts list text wraps out of its button; 26x20 thumbnails | `shell/ui.rs:2499-2515`, `:3540-3550` | Retail scrolling list |
| P2-17 | No Polaroid, Vehicle Info or Cash Box; armor shown raw (`12500`, retail `125 pts.`) | `:2238-2249` | Right column, section C |
| P2-18 | Chassis screen uses the **Repaint** background, tiny thumbnails, and shows no prices | `:595`, `:2698-2714` | Purchase layout |
| P2-19 | Repaint is a list of raw `.tga` names with no preview | `:2745-2798` | Preview pane |

**Other screens** (SHOT)

| ID | Defect | Cause | Fix |
|---|---|---|---|
| P2-20 | Loading screen: blue console behind the logo, amber frame, white bar stuck at 72%, invented text | `:482-581` | Section D |
| P2-21 | Host/Join: the art's own table lines and icons show through unrelated rows | `smplbybg` stretched under flex rows, `:593` | Use the art's table cells from `selgame.ldl` / `editgame.ldl` |
| P2-22 | Sub-screens stretch dialog art (444x425, 610x425) over the whole console and cut the DYNADYNE logo | `:589-641` | Draw each at native size and LDL position |
| P2-23 | Credits has two lines of text instead of the retail scroll | `:3239-3273`; `credit.txt` is available (LIVE 200) | Scroll it in the 772x504 `socredit` window |

---

# P3: Polish

| ID | Issue | Where | Fix |
|---|---|---|---|
| P3-1 | Status message sticks across screens ("Graphics preset..." in the Garage) and shifts the layout | `shell/ui.rs:712-733` | Clear on Nav, expire after 4 s, overlay it |
| P3-2 | "SELECT A GAME MODE TO LAUNCH" on every screen | `:1034` | Remove with the header |
| P3-3 | `credits.wav` (164 s) keeps playing after you leave, and stacks on native | `shell/mod.rs:529-538` | Tag the entity and stop it on Nav |
| P3-4 | Lost audio pager: 8 per page in the handler, 7 in the view, so the last page can be unreachable | `mod.rs:1218`, `ui.rs:2885` | One shared constant |
| P3-5 | Password shown in clear text | `ui.rs:3725-3731` | Mask it |
| P3-6 | Text fields: no paste, caret, or Tab; clicking empty space does not unfocus; 80-**byte** limit | `mod.rs:223-287` | Shared text-input helper |
| P3-7 | Rebind allows duplicate keys with no warning | `mod.rs:205` | Detect and offer to swap |
| P3-8 | Chat key `T` is hardcoded and can clash with a binding | `mod.rs:343` | Make it bindable |
| P3-9 | Cheat result discarded: the shell always says "Applied" | `mod.rs:250`, `:1368` | Use the return value |
| P3-10 | V4 and V5 presets never set `ultra_post_fx`, so it depends on the previous state; the Fog button may not update live fog | `state.rs:150-167`, `mod.rs:1256-1259` | Set every field; share the hotkey path |
| P3-11 | Phone targets are about 18 px tall at 844x390 (LIVE), and touch has no pressed state | `ui.rs:242-272` | Larger touch layout; track active touches |

---

# A. Main Menu rebuild spec

**One change makes the rest simple.** `UiScale` is already `min(w/960, h/720)` (`crates/i82-ui/src/lib.rs:865-869`). An 800x600 LDL layout times **1.2** is exactly 960x720. So make the console a borderless, unpadded 960x720 node and place children with `px(v) = v * 1.2`.

All values below are retail 800x600 coordinates from `i82.ldl`.

| Element | Art | x, y | Size |
|---|---|---|---|
| Background | `smannbg` | 0, 0 | 800x600 |
| Gauge panel | `smanstu2` | 436, 0 | 302x485 |
| Panel overlay | `smanstu3` | 585, 102 | 215x347 |
| Panel overlay | `smanstu4` | 570, 134 | 230x323 |
| Left bay | `smannwn` | 108, 55 | 250x437 |

**Left buttons**, 161x42, `smannn11` / `12` hover / `13` pressed, all at x=150:

| Label | y | Label | y |
|---|---|---|---|
| NEW TRIP | 106 | MULTIPLAYER | 278 |
| LOAD TRIP | 149 | OPTIONS | 321 |
| TRAINING | 192 | CREDITS | 364 |
| INSTANT ACTION | 235 | EXIT | 407 |

**Bottom keys**, 104x67 at y=527. Labels are separate 112x16 text boxes at y=512, in the metal slots:

| Key | Art | Key x | Label x |
|---|---|---|---|
| Red | `sgbnrd11/12/13` | 214 | 217 |
| Orange | `sgbnor11/12/13` | 334 | 336 |
| Blue | `sgbnbl11/12/13` | 452 | 454 |
| Green | `sgbngr11/12/13` | 572 | 573 |

**Type**, from `strings.ldl`:

| Style | Font | Size | Colour |
|---|---|---|---|
| Menu buttons (`splashstyle`) | Arial Bold Italic, centred | 10 | 190,190,190 |
| Key labels (`backgroundstyle`) | Arial Bold | 12 | 190,190,190 |
| Headings | Arial Bold Italic | 16 | 190,190,190 |
| Info boxes | Arial Bold | 10 | 16,255,32 |
| Disabled | same | same | 128,105,105 |

Arial cannot be shipped. **Liberation Sans** has the same metrics under an open licence. The LDL sizes are probably points; compare against a real capture before fixing the pixel size.

**Extras** (Lost Features, Local Dir, Load .MSA) need a home that is not the gauge panel. Put them on one "Open82" screen, opened from a bottom key.

---

# B. Hover sound: why you do not hear it

`btover.wav` is requested and served correctly. It is lost for these reasons.

**Browser (LIVE, isolated Chromium session):**

| Step | Result |
|---|---|
| Hover 6 buttons before any click | **0 sounds.** No AudioContext exists |
| Click an empty margin | 3 queued hover sounds play **at once** |
| Hover again | Sounds play, at gain 0.9 |

1. The AudioContext is created only on click or key press (`web/app.js:109-131`). Browsers require this, but the page never asks for that first click.
2. `tickAudioFrame` returns before draining events while audio is locked (`:349`), so hovers pile up and burst on the first click.
3. Even when it plays it is tiny: **23 ms long, peaking at -16 dB** (ASSET).

**Desktop (CODE, ASSET):** it plays, but at 0.35 x 0.65 (default SFX volume) = 0.23 gain (`shell/mod.rs:494`, `crates/i82-audio/src/lib.rs:1311`). That peaks near **-29 dBFS**, effectively silent. `btclick.wav` is about 14 dB louder and 151 ms long, which is why clicks are heard.

**Also:** hover is tracked by entity id (`shell/ui.rs:274`), and each rebuild makes new ids, so it can re-fire with the mouse still. On web, `play_shell_sfx` ignores volume and mute (`shell/mod.rs:453-457`, `lib.rs:15505`).

**Fix:**
1. Web: show "CLICK TO START" on the boot splash and create the AudioContext there.
2. Web: always drain events. Discard them while audio is locked.
3. Add a separate UI volume (default 1.0), not multiplied by `sfx_volume`. Use gain **1.0** for `btover` and 0.55 for `btclick`. To go louder than the source on desktop, normalise the sample at load, because gain is clamped at 1.0.
4. Send the real volume and mute state in `wasm_push_audio_event`.
5. Compare hovered **actions**, not entities.

Retail uses these same two files for buttons (`template.ldl`: `activatesound btover.wav`, `executesound btclick.wav`). Lists use `listclick.wav`.

---

# C. Customize Car rebuild spec

**Recommendation: replace `render_garage_screen`, do not patch it.** Keep the data model, masks and VDF writer in `shell/garage.rs` after P0-1, P0-11 and P1-14 to P1-17. Port behaviour from old `garage.js` (`TetrisGarage`, line 1011). Reference: `shots/real_1999/07_gog_1.jpg`.

### Layout (800x600, multiply by 1.2)

| Area | Art | x, y | Size |
|---|---|---|---|
| Window | `svcwbg01` | 0, 0 | 561x504 |
| Title "Vehicle Customization" | text | 190, 44 | 300x22 |
| Parts Catalog tabs (4, vertical) | | 66, 68 | tabs at y +61, +131, +201, +271 |
| Parts list | `svcwlb01` | right of the tabs | 201x409, scrollbar |
| Car outline | `svcwcr01`; `svcwcr04` for Truck/Bus | 366, 68 | 183x409 |
| Polaroid | `<car>snap` | 558, 32 | 220x183 |
| Hovered-part info | | 552, 125 | 185x160 |
| Vehicle Info | `svcwbg02` | 558, 215 | 218x206 |
| Cash Box | `svcwbg03` | 558, 421 | 218x83 |

Tabs: Weapons, Specials, Shielding, Internal Comp.

### Bays: draw all of them, 22 px cells, at these positions

`#` is a usable cell; rows are separated by `/`.

| Chassis | Bay | x, y | Cells | Correct plate | Rust now |
|---|---|---|---|---|---|
| Small | Front | 413, 101 | `#####/###..` | `sgrsmhd1` | ok |
| | Roof | 433, 278 | `###/###/###` | `sgrsmrf1` | ok |
| | Rear1 | 443, 368 | `#/#/#/#` | `sgrsmbm1` | ok |
| Medium | Front | 413, 101 | `#####/####.` | `sgrmdhd1` | ok |
| | Roof (turret) | 433, 257 | `..#/###/###/###` | `sgrmdrf1` | ok |
| | Rear1 | 443, 368 | `##/##/.#/.#` | `sgrmdbm1` | ok |
| Large | Front | 413, 88 | `#####/####./..##.` | `sgrlghd1` | ok |
| | Roof (turret) | 421, 257 | `...#/####/####/.###` | `sgrlgrf1` | ok |
| | Rear1 | 408, 361 | `#/#/#/#` | `sgrlgbm1` | **`sgrlgtr1`** |
| | Rear2 | 481, 361 | `##/##/##/.#` | `sgrlgtr1` | **`sgrlgbm1`** |
| Truck/Bus | Front | 421, 95 | `#####/####./.###.` | `sgrtkhd1` | ok |
| | Roof (turret) | 421, 249 | `...#/####/####/####` | `sgrtkrf1` | ok |
| | Rear1 | 415, 362 | `##/##/##/.#` | `sgrtkbm1` | **`sgrtktr1`** |
| | Rear2 | 473, 362 | `##/##/#./#.` | `sgrtktr1` | **`sgrtkbm1`** |
| All | Int1 | 421, 167 | `####` | `svcgric4` | **`sgrlgin4`** |
| | Int2 | 421, 195 | `####` | `svcgric4` | **`sgrlgin4`** |
| | Int3 | 421, 223 | `##..` (max 2) | `svcgric2` | **`sgrlgin4`** |

**Bikes (cut content):** all three bays in `bike_chassis_grid()` sit at 0,0 (`shell/garage.rs:223-265`), and their plate names are ignored. They need real positions once all bays show together.

Bay labels: "Bumper/Hood", "Internal Space", "Roof/Turret", "Rear Bumper/Trunk". Plate rule: take the `.def` `Filename` and swap `.bmp` for `.rim`. For internal bays, use `svcgric{open cells}` so reserved cells look closed.

### Behaviour

1. **Drag and drop.** Drag from the list to a bay, between bays, or off the car to remove. Keep click-to-place for touch.
2. **Preview** under the cursor: green fits, red does not, amber blocked by another part. Snap to the nearest legal cell (old `resolveSnapAnchor`).
3. **Double-click** auto-places in the first legal bay.
4. **Sounds** (`CARSPACESOUND`): `listclick` on grab, random `fit0/1/2` on success, `notfit` on failure. None are used today.
5. **Internal Comp** tab: four stepped vertical sliders (`slidebkv`). Engine and transmission 0-3, suspension and brakes 0-2, with name and price. Each tier reserves an internal cell (P1-15).
6. **List rows:** sprite at native size, name, price, weight, ammo. Dim illegal parts.
7. **Cash Box:** Previous Balance, Cost of Changes, Cash Box.
8. **Accept / Cancel:** edit a working copy. Cancel restores it. Today every click applies at once with no undo.
9. **Saved variants:** editable name, save, load, delete. Rust exports a `.vdf` but cannot load one back.
10. **Unsaved work:** changing the Instant Action vehicle silently discards the build (`shell/mod.rs:683-692`). Ask first.

### Purchase Chassis
Four left tabs (Compact, Mid-size, Full-size, Truck/Other), a `svcwlb01` list with prices, a full-size Polaroid, Vehicle Info with description, and the Cash Box.

### Repaint
Background `sgvcrp01`. Groups for Stock, Alternate and Custom, a 256x256 live preview, and Import `.tga`. Name entries "Stock", "Paint 2", "Custom 1", as the old app did.

---

# D. Loading screen spec

### What is wrong
- **Blue behind the logo:** the loading UI is a child of the console, whose image is `smannbg` (`shell/ui.rs:304-332`, `:465-471`). A 94% opaque box over it does not hide it.
- **White bar:** `redbar.tga` is a 16x16 **greyscale mask** (R=G=B=A). Retail colours it at draw time; Rust draws it with `Color::WHITE` (`:559`).
- **Stuck at 72%:** the width is a constant (`:564`).
- **Invented:** the amber frame, "DYNADYNE 8200 - LOADING ARENA" and "Streaming original 1999..." text. Retail has no text.

### Retail routine
Decoded from `i82sim.dll` at `0x100eee6d`-`0x100efd80`, on a **640x480** screen:

| Layer | Asset | Rect | Blend |
|---|---|---|---|
| 1 | solid black | full screen | opaque |
| 2 | `logload1.bmp` | x 60-315, y 112-367 | normal |
| 3 | `logload2.bmp` | x 315-570, y 112-367 | normal |
| 4 | `redbar.tga` | x 147 to 147 + 347p, y 214-219 | additive |
| 5 | `lfhhead.tga`, 4 stacked glows | centred on the bar tip, y 216 | additive |

`p` is progress from 0 to 1. The bar is **5 px high and drawn across the logo**. Glow sizes: 64x64, 32x32, then 16x16 twice.

**Colour needs one check.** The constants are `0xff2380ff` (bar) and `0xff23ff80` (glow). Other HUD colours in this DLL are ARGB, which makes the bar **blue (35,128,255)** with a **green (35,255,128)** tip, despite the name `redbar`. If this path were ABGR, the bar would be orange. Keep both as named constants and confirm with one real capture. The old web version's red bar was invented.

### Implementation
1. Add a separate root, `LoadingScreenRoot`, at `GlobalZIndex(230)` with `BackgroundColor(Color::BLACK)`. Do not parent it to the console. Hide the console while loading.
2. Inside it, centre a 960x720 node and multiply the 640x480 rects by **1.5**.
3. Tint through `ImageNode.color`. Bevy UI has no additive blend, but alpha blending the mask over the logo is close. Use a `UiMaterial` for an exact match.
4. **Real progress on web:** `WasmAssetLoader` already has `requested` and `in_flight` (`lib.rs:12461-12477`). Reset `requested` per load, then use `p = (requested.len() - in_flight) / requested.len()`. Never let it go backwards, reserve the last 10% for spawning, and add a failed count.
5. **Real progress on native:** the load blocks one frame. First draw one frame with black and the logo, then load on the next. For a moving bar, split `spawn_playable_arena` into terrain, props, vehicles and HUD stages, one per frame.
6. On failure, use `loading_error` (P0-7).

---

# Suggested order

1. **Loadout and launch state:** P0-1 to P0-5, P0-11, P0-12. `LaunchSpec` plus one loadout helper fixes most of them.
2. **Quick wins:** P1-4 (private chat), P0-14, P0-10 typo, P0-9, hover sound.
3. **Loading screen** (section D, P0-7, P1-12).
4. **800x600 canvas and Main Menu** (section A), which the Garage also needs.
5. **Customize Car rebuild** (section C, P1-13 to P1-18).
6. **Persistence** (P0-13), then trip saves (P1-20).
7. **Multiplayer:** P0-6, P0-8, P1-5 to P1-11.

# What was and was not verified

**Done:** read all of `shell/*.rs`, `web/app.js` and `web/index.html`; read the related parts of `lib.rs`, the sim, audio and server crates; compared against old `app.js` and `garage.js`; read retail `.ldl`, `.def` and sprite sizes; decoded the DLL loading routine; reviewed the listed screenshots; ran a live Chromium probe of the menu, hover audio, HTTP assets and three window sizes.

**Not done:**
- No `cargo build` or `cargo test` was run.
- The native client was not run. Native audio findings come from code and measured sample levels.
- No two-player session was run. Multiplayer findings come from client and server code.
- Loading bar colour order is inferred (section D).
- LDL font sizes in pixels are not confirmed (section A).

**Checked and not bugs:** the shell scales with the window (`UiScale`). Part **placement** respects masks. Solo bots are removed when a peer id is set (`sim:1698`). Web engine and weapon loops are silenced while the menu is open (`web/app.js:356-368`). `--menu --screenshot` has the plugin it needs.
