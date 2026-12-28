# Wave 63A — Trip vehicle ownership, targeting and scripted effects

Addresses are virtual addresses in the supplied unpacked simulation DLL. I matched the command names in the table around `0x102407f0–0x10240d60` to dispatcher IDs, then read the jump table at `0x1000dffa` used by `0x1000a27b`. Script PCs are zero-based indices in the installed ZFS archive. The simulation runs at 80 Hz. No synchronized retail gameplay capture was available.

## Drivers, chassis and identity

| Builtin | DLL evidence | Behavior |
| --- | --- | --- |
| `getVehicle(actor, out)` | `0x1000db61–0x1000dbbe`, `0x10009ee0–0x10009f1e` | Returns −1 on foot. The mounted case calls `0x10009720` with lookup mode 0 for the chassis. |
| `nearestUsableVehicle(actor, type, out)` | `0x1000dae0–0x1000db5c`, `0x10009f30–0x1000a113` | Excludes the origin. Type 1 restricts VHCL to CAR. Ranks usable candidates by strict 3D squared distance and returns a handle via mode 1. Initial bounds are 250,000 or 10¹⁰ depending on the global flag at +0x198. |
| `isVehicleUsable`, `isVehicleDrivable` | `0x10011080–0x100111b6` | Usability adds a speed ceiling of 2 at `0x1022b668`. Drivability checks the dead flag, a health ratio against 15 at `0x1022b670` and a counter at +0x37c. |
| `exitVehicle(actor)` | `0x1000da43–0x1000da7d`, `0x10010eb0–0x10010eee`, `0x10010f10–0x10010f39` | Only an occupied vehicle reaches virtual +0x178 with argument 0. Flag 0x400000 excludes empty vehicles. |
| `enterVehicle(actor, vehicle)` | `0x1000de93–0x1000df0a`, `0x10011710–0x100117bb` | Requires a pedestrian and squared distance strictly below 20.25. Returns the result of interaction at `0x1009a4a0` with flag 1. |
| `setCarjack(vehicle, enabled)` | `0x1000bc08–0x1000bc8a`, `0x100bd4e7`, `0x1009dd7b–0x1009ddbc` | VHCL byte +0x4e0 defaults to 1. Zero blocks interaction. The interaction speed ceiling is 5 m/s. |
| `setId(out, value)` | `0x1000d16e–0x1000d1ab` | Copies the second integer to the first cell. `isEqualId` resolves both arguments before comparing pointers at `0x1000cd4b–0x1000cd78`. |
| `objFrom(resource, source)` | `0x1000b681–0x1000b785` | Argument two supplies the actor. Flag 0x20000000 suppresses playback. The first argument indexes the resource table at +0x108 with stride 0x54. Calls `0x101f0820` and `0x101f00d0` start a positional sound. Neither argument is written. |

The resolver at `0x10008f10–0x1000902e` validates a slot and generation, then either returns the vehicle or follows virtual +0xf4. The reverse search at `0x10009720–0x100097fc` allocates on a miss. Open82 keeps stable per-mission chassis slots, reusing authored names and appending slots for unnamed vehicles. Drivers can transfer without renaming the parked chassis. Controls, lights and vehicle ownership are read live inside each VM tick.

The t04, t17 and t25 user headers specify a pedestrian with a separate parked user vehicle. Other missions can place additional copies of the user chassis, including t08's altCar1 and t11's fauxUSER. Dismounted NPCs use pedestrian movement for approach orders. A dismounted bunker crew stops firing. Positional samples use the existing GateSound event without occupying the CB channel.

**Limits.** The roster has no recycled slot generations. Open82 uses the 500 m initial search radius, wheeled chassis for CAR, combined condition and engine health for the drivability check, and vacant seats for scripted replacement. The exact +0x37c counter is unresolved. Scripted entry uses the requested chassis directly after the range and interaction checks. Retail scans nearby interactables. NPCs walk toward the current goal with terrain and obstacle collision. They lack complete on-foot combat and routing. Sound positions are sampled when dispatched.

## Brimstone orbital strikes

The t21 thread at PC 5445 binds LARS, USER and path 9, LarsShot1. The MSA places dellrs01.vdf with a Turreted_LARS_Uplink. The guplink WDF gives five rounds, a rate of 0.15 and damage of 70,000.

- `setLARS(vehicle, path)` at PC 5456 reaches `0x1000dd65–0x1000ddd1`, then `0x10011390–0x10011475`. It copies the first point to each matching slot among six. `0x101b23c0–0x101b23f0` stores the vector at +0x22c and sets +0x228.
- `fireLARS(vehicle, target)` at PCs 5480, 5686, 5708, 5730, 5936, 5956 and 5976 reaches `0x1000dcf7–0x1000dd60` and `0x10011480–0x1001156a`. The code selects the target through `0x100b5cf0` and invokes virtual +0xac on LARS slots.
- `0x101b1dd6–0x101b1e34` consumes the fixed X/Z once. The live branch at `0x101b1e40–0x101b1f60` adds velocity times (2 seconds minus update delay). The ground query, positional warning and beam creation run through `0x101b1f60–0x101b20d3`. The beam update at `0x1018abb0` uses the 1 and 1.5 second thresholds at `0x1023243c` and `0x10232448`.
- Open82 uses immediate dispatch, two seconds of lead, a warning at the strike point and a timed 3.5 s impact with the existing 64 m banded damage. A car or pedestrian crossing the visual beam cannot advance the timer. The first shot landed at X 1220.24, Z 3143.61 on tick 280. A cooldown retry produced no extra shot. The six alternative sites were each tested from a ready rack with a moving target. They do not constitute seven consecutive shots from five rounds.

## Routes and visual state

- `exactPathTarget(actor, path, speed, target)` at `0x1000a78d–0x1000a87d` stores speed at controller +0x84, path at +0x90 and submits the fourth argument with mode 0x22 to `0x100249e0`. All six t25 sites from PC 4724 to 4804 use speed 16 and USER. The waypoint drives steering while the named target drives turret aim and fire. A pedestrian supplies a motion sample outside the vehicle roster.
- `evade` at `0x1000a882–0x1000a9cb` uses the same four arguments. It chooses 0x14 or 0x16 according to the path's first link. Open82 follows the authored waypoints, suppresses opportunistic fire and biases steering away from a threat inside 35 m by up to 12 m. These gains approximate the two retail modes. t04 PC 5116 uses wave1feignPath and t06 PC 6350 uses BigAssPath at speed 40.
- `timeToPoint(actor, path, radius, deciseconds)` at `0x1000ddd6–0x1000de8e` calls `0x10011640–0x10011706`. The X/Z residual from the first point after constant-velocity prediction must have squared length strictly below radius squared. The scale at `0x1022b680` is 0.1. t03 PC 5543 tests 60 m and 30 deciseconds. The test covers equality, approach, recession, ignored height and live coasting.
- `setLights` at `0x1000d5bf–0x1000d69d` and `isLit` at `0x1000cc54–0x1000cd06` call VHCL virtuals +0x188 and +0x18c. The setter also passes a graphics setting comparison. The simulation uses the existing headlights flag. `setSiren` at `0x1000d462–0x1000d4e0` calls `0x1007c630` on +0x3b4 with the normalized argument and 1. Both observable flags default off.
- `SimSession::bunker_visual_states()` returns the MSA placement index, absolute world yaw in radians and death flag for every bound gun, including disabled or destroyed ones. The t14 test found 41 entries, observed t01 turn more than 0.5 radians and verified the same index and yaw after a lethal hit.

## Verification

The fixtures load the installed retail MSA, SLC, terrain and weapon assets. They isolate original thread parameters and instruction ranges, using a temporary yield after selected calls. This measures specific branches and live simulation steps. Full chapter playthroughs and client rendering remain unverified.

| Test | Coverage |
| --- | --- |
| `wave63_trip_vehicle_ownership_setid_and_objfrom` | t05 repeated dismounts of three crews, six bus locks and denied then enabled entry. t08 PCs 7466–7492 map all three player cars to their alternate handles. t11 PC 4829 writes a local. After PC 6032 the original car is marked destroyed and a replacement staged 10 m away. PCs 6599, 6611 and 6668 drive lookup, approach, entry and repeat lookup. t23 PC 5863 returns a chassis then −1 on foot. PCs 7547 and 7552 emit distinct switch and gate sounds without changing handles. |
| `wave63_t21_scripted_lars_and_t25_exact_path_target` | All seven t21 fire sites, t25's six routes and on-foot start, t03 prediction and tower sound, t06 PC 6278 global assignment and live movement on t04, t06 and t25. |
| `wave63_scripted_lights_siren_and_bunker_visual_states` | t07 and t08 dark, lit, dismounted and re-entered branches. t16 on and off, t24 paired lights, t12 siren on, t23 siren on and off, t14 live and destroyed turrets. |

- `cargo test -p i82-sim --lib wave63_` passed all 3 tests with assets present.
- `cargo clippy -p i82-sim --all-targets -- -D warnings` passed.
- `cargo test -p i82-sim --lib --quiet` passed all 86 tests.

## Five Wave 64 priorities

1. **Trip progression and UI.** Run t03, t05, t06, t08, t11, t21, t23 and t25 continuously. Trace camera completion, switch conditions, objective transitions, skip controls and failure recovery past the isolated branches.
2. **Physics and driver AI.** Compare damaged drivetrain thresholds, rollover and door selection, pedestrian obstacle routing and both evade modes with retail motion traces. Check t04 and t17 on-foot starts and long t11 replacement walks.
3. **Weapons and VFX.** Compare LARS warning, beam widening, reflection and fade against a timed capture. Verify bunker grouped fire, muzzle alignment and destroyed mesh swaps across placements.
4. **Audio.** Trace moving object emitters, attenuation, siren looping, CB interruption and mission music cues. Check the t23 switch and gate pair against a recorded mix.
5. **Multiplayer.** Verify ownership handoff, light and siren replication, authoritative strike timing and duplicate impact suppression across host, client and reconnect. These Trip tests exercise local simulation only.
