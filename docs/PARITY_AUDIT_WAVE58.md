# Wave 58 Parity Audit — `.slc` Destructible Prop Linking, 3D Retail Mission Beacon & Heavy-Vehicle Audit

## Implemented in Wave 58
1. **Named Breakable Props Linked to `.slc` Mission Runtime (`crates/i82-sim/src/{world.rs, lib.rs}`)**:
   - Populated `BreakableProp.name` from `ObjectPlacement.name` across all 3 breakable prop creation paths (windows/breakaways, mesh-based shootable structures, and bbox shootables).
   - Exported named breakables into `MissionWorldView.actor_positions` (so `.slc` `isDead(Bridge11)` / `isWithin(USER, Bridge11)` evaluate live prop state) and wired `MissionAction::DestroyActor` to trigger prop destruction + `SimEvent::PropBroken`/`Explosion`.
2. **Authentic 3D Mission Waypoint Beacon (`ra22ra22.sbx`, `crates/i82-client/src/lib.rs`)**:
   - Exposed `SimSession::active_mission_beacon()` and reused the retail `ra22ra22.sbx` rotating floating beacon (`RaceCheckpointVisual { slot: 0 }`) in non-Race Trip/Training missions whenever an active objective waypoint is set.
3. **Heavy-Vehicle Suspension Bump-Stop & Brake-Hold Audit (`wave58_heavy_vehicle_bumpstop_and_hill_hold`)**:
   - Verified `busstock.vdf` (`cbus`), `semstock.vdf` (`csemi`), and `t07rank.vdf` (`cxmindr2` Drill Rig) under a 1.2 m drop bump-stop recovery, 3 s full throttle acceleration, and 3 s brake+handbrake stop on real `m10.msa`.
4. **URL `?arena=` Override & `exit_enter` Keybinding Polish (`web/app.js`, `crates/i82-client/src/lib.rs`)**:
   - Fixed `currentArenaId()` to accept both `?level=` and `?arena=` (supporting direct deep links to Trip & Training maps like `?arena=t09`) and hooked `cmd.toggle_exit_enter` to `kb.exit_enter` instead of hardcoded `KeyCode::KeyX`.

## Next Priorities for Wave 59
1. **Native Desktop Keybinding File Persistence (`bindings_open82.json`)**: load/save `KeyBindings` alongside the game dir on native desktop builds.
2. **HUD Mission Waypoint Distance Readout**: display distance in meters to the active `MissionBeacon` beside `OBJ:` in `i82-ui`.
3. **`.slc` `allBlgDead` Group Scoping & `nearestBlg` Builtin**: implement `nearestBlg` for target-structure missions (`t09` bridges, `t14` tower, `a02` barrels).
4. **Multiplayer Scoreboard & Ready-Check Polish**: show AI bot difficulty badge in post-match `result.ldl` table and verify clean MP rematch restart with host-managed bots.
5. **Continuous Vehicle Physics Micro-Audit**: inspect water buoyancy/sinking & tire traction across snowy/icy arenas (`m13`, `t04`, `t11`).
