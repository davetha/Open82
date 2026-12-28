# Wave 56 Parity Audit — Mission Beacons, Native MissionVo, `.slc` Actor Orders & 19-Arena Trip Audit

## Implemented in Wave 56
1. **Live Mission Nav Beacons (`RadarBlipKind::MissionBeacon`)**: `MissionRuntime` tracks the active objective waypoint evaluated by `isWithinNav` / `isWithinSqNav` / `isWithin` against `USER`/`USERcar` and projects it onto the 2D HUD radar, `[M]` wireframe map, and 3D cockpit `G_Radar` (`[90, 255, 150]` bright beacon).
2. **Scripted `.slc` Actor AI Orders (`ActorOrder`)**: `sit`, `goto`, `pathToTarget`, `exactPath`, `guard`, `follow`, and `attack` store live orders per script actor in `MissionRuntime`, overriding default deathmatch bot wandering so scripted actors hold position (`Sit`) or navigate to their `.slc` path/target.
3. **Native Desktop `MissionVo` Playback (`crates/i82-audio/src/lib.rs`)**: `SimEvent::MissionVo { clip }` maps to centered non-positional VO playback (`source = None`, `vol = 0.88`) through `I82AudioBank::load_or_get` (`Data/VO/` IMA ADPCM -> PCM16 decoder), matching browser WebAudio `playVoClip`.
4. **All-19 Trip & Training Arena Physics/Script Audit (`wave56_all_19_trip_and_training_arenas_spawn_and_drive`)**: deterministic 80 Hz verification across all 19 retail Trip & Training levels (`a01`, `a02`, `t01`, `t03`, `t04`, `t05`, `t06`, `t07`, `t08`, `t09`, `t11`, `t12`, `t14`, `t16`, `t17`, `t21`, `t23`, `t24`, `t25`) confirming `.slc` load, finite vehicle kinematics, and ground-support stability without fall-through.

## Next Priorities for Wave 57
1. **Interactive Keybinding Remapper (`keyconfigwindow` in `i82.ldl` / `bindings.def`)**: let players customize vehicle & pedestrian keys in DynaDyne Options and persist across sessions.
2. **Mission Actor Spawn & `destroy`/`respawn`/`teleport` Builtins**: wire `.slc` `teleport`, `teleportOffset`, `destroy`, `respawn`, and `allEnemyDead`/`allBlgDead` queries for full multi-stage Trip chapter progression (`t01`–`t25`).
3. **3D In-World Objective Waypoint Pillar / HUD Distance**: render a distance indicator and subtle 3D marker for the active `MissionBeacon` in Trip/Training modes.
4. **In-Game Trip Pause Actions (`Save Trip`, `Restart Chapter`, `Next Chapter`)**: surface quick Save/Restart/Advance buttons on mission completion (`SimEvent::FeedMessage("MISSION ACCOMPLISHED!")`).
5. **Continuous Vehicle Physics Micro-Audit**: verify mine/tunnel overhead clearances (`t07`/`t08`/`t23`) and `t09` bridge collision edges during high-speed driving.
