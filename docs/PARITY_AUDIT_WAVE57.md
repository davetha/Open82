# Wave 57 Parity Audit — Multi-Stage `.slc` Builtins, Tunnel/Bridge Trip Physics & `keyconfigwindow`

## Implemented in Wave 57
1. **Multi-Stage `.slc` Trip Builtins (`crates/i82-sim/src/{mission.rs, lib.rs, weapons.rs}`)**:
   - Implemented `destroy`, `teleport`, `teleportOffset`, `setHP`, `setInvincibility`, `isArrived`, `isAtFollow`, `canSee`, `nearestEnemy`, `allEnemyDead`, `allBlgDead`, `isAttacked`, `isShot`, `isRammed`, `whoAttacked`/`whoShot`/`whoRammed`, `isKeypress`, and `SimEvent::MissionResult { succeeded, quip }`.
   - Protected script-invincible actors from lethal damage while `setInvincibility(actor, 1)` is active.
   - Verified `a02.slc` and `t01.slc` scripted progression plus 3-second 80 Hz driving across tunnel & bridge Trip maps (`t07`, `t08`, `t09`, `t23`).
2. **Removed `[K]` Horn Collision (`crates/i82-client/src/lib.rs`)**:
   - Pressing `[K]` fires the in-car `.45` side-window handgun cleanly without honking the horn or toggling police sirens (`[H]` remains dedicated to Horn/Siren).
3. **Interactive Keybinding Remapper (`i82.ldl` `keyconfigwindow` parity) & Trip Result Flow (`crates/i82-client/src/lib.rs`, `web/index.html`, `web/app.js`)**:
   - Added `KeyBindings` Bevy resource + `set_keybindings_json` WASM bridge supporting live rebinding of Throttle, Brake, Steer Left/Right, Handbrake, Fire, Special, Cycle Weapon, Cycle Special, In-Car `.45`, Horn, Exit/Enter, Map, and Rear-View Mirror with `localStorage` persistence (`i82_keybindings_v1`) and one-click Reset to 1999 Defaults.
   - Bridged `SimEvent::MissionResult` into the web shell so completing a Trip chapter marks completion, advances to the next story chapter (`t01` -> `t03` -> ... -> `t25`), or lets the player save/replay.

## Next Priorities for Wave 58
1. **Live 3D Objective Waypoint Beacon (`MissionBeacon` in `i82-client`)**: spawn a pulsing vertical beacon ring over the active `MissionBeacon` world coordinate in Trip/Training modes.
2. **`.slc` Dynamic Actor Spawning & Destructible Target Linking (`t06` DecoyVan, `t09` Bridge11..14, `a02` Barrels)**: bind `.msa` prop/destructible names into `actor_positions` so `isDead(Bridge11)` and `destroy(Bridge11)` link directly to destructible world props.
3. **Native Desktop Keybinding Config Persistence (`bindings.def`)**: read/write the same keybinding map on native desktop builds.
4. **Multiplayer Spectator / Free-Look Camera on Wreck**: let wrecked MP players orbit/spectate cleanly until respawn without losing HUD updates.
5. **Continuous Vehicle Physics Micro-Audit**: verify high-speed suspension bump-stop recovery & steep-hill handbrake starts across heavy vehicles (`cbus`, `csemi`, `cxmindr2`).
