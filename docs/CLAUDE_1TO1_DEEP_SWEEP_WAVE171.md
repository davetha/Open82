# Open82 1:1 deep sweep (Wave 171)

- **Audited:** commit `e3e1f900` (Wave 170). All line numbers refer to that commit. Other uncommitted client edits appeared in the tree while this ran, so `i82-client` line numbers may have moved. The sim, audio, UI, render and server files were unchanged.
- **Read-only.** No source file was changed. Tests ran in a scratch copy, `/tmp/sweep171`.

## Result

The bridge bug is found, reproduced and has a tested fix. It is much bigger than bridges: the same code sinks cars into the ground at every Capture the Trout base.

| ID | Priority | Problem | Evidence |
|---|---|---|---|
| P0-1 | P0 | Cars are pushed down through bridges, ramps and trout-base ramps | Measured, fix tested |
| P0-2 | P0 | One HaVIK dart switches a bot off for the rest of its life | Measured, retail code read, fix tested |
| P0-3 | P0 | Multiplayer ignores the room's rules and your team | Code |
| P1-1 | P1 | You can fall through the roofs of ordinary buildings | Measured; retail behaviour inferred |
| P1-2 | P1 | Half of the stock Light MG's shots make no sound | Measured |
| P1-3 | P1 | Desktop has no engine, siren or ambient loops from anything but your own car | Code |
| P1-4 | P1 | Other cars' sirens are silent on web too | Code and arithmetic |
| P1-5 | P1 | Far hills are flat grey cut-outs | Screenshot; retail mechanism not decoded |
| P1-6 | P1 | The target box floats above the car | Code, screenshot, retail code read |
| P1-7 | P1 | Remote players' blown tires and on-foot animations never show | Code |
| P2-1 to P2-7 | P2 | HUD, audio and clean-up items | See below |

**Evidence labels.** *Measured*: ran the real sim on retail maps. *Code*: follows from the cited lines, not run. *Retail code read*: checked in `i82sim.unpacked.dll`. *Inferred*: not proven.

**Shell and menus** are covered by `docs/CLAUDE_RUST_SHELL_BUG_AUDIT.md`. They are not repeated here, except where something was missed.

---

# P0

## P0-1. Cars are pushed down through decks

### Root cause
The mesh loader throws away which way each triangle faces. `crates/i82-sim/src/world.rs:723`:

```rust
normal: if n.y < 0.0 { -n } else { n },
```

After that, the top of a bridge deck looks the same as the underside of a ceiling. Two "don't poke through the ceiling" clamps then treat the deck **under** the car as a ceiling **above** it, and push the car down:

1. **`VehicleState::resolve_roof`** (`vehicle.rs:2201-2219`) calls `SimWorld::roof_limits` (`world.rs:1645`, triangle loop at `:1714`). Any floor triangle above the middle of the hull counts as a ceiling. The only guard is `drop * up_y < half_height` (`vehicle.rs:2214`), so one tick can push the car down about 0.65 m and cancel its upward speed.
2. **`SimWorld::ceiling_hit`** (`world.rs:1983`, loop at `:2004`), called for the roof corners at `vehicle.rs:3724`. A rolled car righting itself on a deck sweeps a roof corner up through the deck top and is pushed down.

### Why the Wave 162 fix did not hold
Wave 162 lifts the car back onto the deck, but `resolve_roof` runs **after** it, at `vehicle.rs:3836`, and undoes it. Its test (`vehicle.rs:6215`) uses flat synthetic decks with no rails or slopes, so it cannot catch this.

### Triggers
- Touching a curb or rail with a sloped top
- Landing hard, or at speed, on a sloped or arched deck
- Driving up a ramp edge at an angle
- Rolling over on a deck

### Reproductions (stock `litstock.vdf`)

| Map | Object | Start | Result |
|---|---|---|---|
| m04 | `a_swrbb1` | pos (2224.54, 60.85, 1991.72), quat (0, -0.6665286, 0, 0.74547946), 25 m/s, full throttle | Touches the rail at ~69 mph around tick 117. Sinks from 60.75 to about 58.1 |
| m10 | `a_eramp1` | Level car landing at -20 m/s on the ramp | Drops 23.59 to 22.78 in one tick with the deck at 23.63, then stays under |
| m07 | `aaebdmo3` | Level landing at 55 m/s | Pushed 0.57 m into the deck, then falls to the ground |

### Measurements

| Test on real maps | Now | With the fix |
|---|---|---|
| Driving along decks, 10-55 m/s | 83 of 5,052 fell | 7 |
| Landing on decks, soft to very hard | 184 of 4,803 fell | 17 |
| Driving into rails at an angle | 36 of 2,526 fell | 3 |
| **Crossing trout bases, 5-30 m/s** | **247 of 768 sank** (up to 1.81 m) | 8 |
| Bots' total time at least 0.6 m underground, all maps, 5-minute matches | **3,076 s** (76 cars) | 77 s (17 cars) |

- **Trout bases** are `a_ctfba1.stf` to `a_ctfba4.stf`, with ramps 1.72 m high. In 49 of the 76 underground cases the car first sank at one of them.
- Some bots stay buried for a whole match, for example 284 s on m09.
- Worst decks by count: `a_mldpt1` 58, `a_mlscbn` 56, `a_swtcp1` 49, `a_swrm03` 33, `aaebdmo4` 21. By rate: `a_eramp1`, 18 of 91.

### Fix (tested)
1. Add `faces_up: bool` to `MeshTri` (`world.rs:45`), set from the raw `n.y > 0.0` before the flip.
2. In `roof_limits`, skip a triangle when `t.faces_up && mesh.is_support` and `recovery_center.is_none()`.
3. In `ceiling_hit`, skip a triangle when `tri.faces_up && mc.is_support`.

**Keep the `is_support` condition.** Skipping every up-facing triangle breaks six existing tests that model gate leaves as one-sided panels: `wave76_driving_overhang`, `wave76_tight_gap`, `wave77_pair_under_beam`, `wave77_stepped_gap`, `wave78_chain_under_leaf` and `wave78_diversion`.

**Test status.** With the rule above, 449 tests passed and `wave78_diversion` failed. That test checks exact values, including pathfinding work counts; I did not find out which one changed. Pedestrians also use `ceiling_hit` (`pedestrian.rs:469`, `:1645`), so try filtering only the vehicle call first. The `mission::wave7*` group did not finish within my time limit, with or without the fix, so run the full suite.

**Facing is reliable in the retail art.** On every real deck I checked, the top surface has raw `n.y > 0`. Tunnel ceilings (`a_swtn*`, `a_swrm02`) face down, so they keep working.

**What remains:** `a_eramp5` is double-sided, so its down-facing twin still counts as a ceiling. Also ignore a "ceiling" that was at or below the hull on the previous tick.

**Regression tests to add:** the three poses above, plus eight headings across a trout base at 5, 15 and 30 m/s.

### The files named in the request
- `sdgnbrig.stf` is a road **sign**, not a bridge.
- `aaebrdg1.stf` is not placed on any shipped map.
- `a_swrbs1` and `a_swrbc1` are solid but not `Driveable` in retail data. They give no wheel support, which matches their flags (see P1-1).
- No deck is flagged `Breakaway` or `Window`, none is scaled, and every `Driveable` placement does get support. The data is fine.

`docs/CODEX_PHYSICS_DEEP_AUDIT.md` already recommended keeping signed faces for overhead collisions. It was never done.

---

## P0-2. One HaVIK dart switches a bot off for good

- **Symptom:** a bot at full health coasts to a stop and sits there until someone destroys it.
- **Measured:** in 5-minute matches on every map, 21 bots stalled for 3,001 s in total. Ten of them were off for more than 100 s, and three for 299 s of 300.
- **Root cause:** `vehicle.rs:1751-1757`. When the dart expires, the engine restarts only if `self.script_controlled`. Arena bots never set that flag, and nothing in the AI presses the ignition.

**Retail has two versions of this handler, and we ported the wrong one for bots.** Both sit at vtable slot `+0x198`:

| Class | Vtable | Handler | Restarts when |
|---|---|---|---|
| Player-input car | `0x1022d4b0` | `0x1005f550` | Script control is on. The player presses ignition |
| Base `CAR` (everyone else) | `0x1022cfd0` | `0x10053be0` | Script control is on, **or** the car has a driver (`+0x338`, tested at `0x10053c3d`) |

- **Fix:** use `self.script_controlled || (!self.is_player && self.occupied)`.
- **Tested:** total stall time falls from 3,001 s to 229 s, which is mostly the dart's own 8 seconds.
- **Update one test:** `wave105_shields` (`mission/wave78.rs`, around `:4093-4105`) expects an unscripted car to stay off. That is right only for the player's car.
- **Also check:** a damaged engine can fail its start roll. Nothing retries for a bot.

---

## P0-3. Multiplayer ignores the room's rules and your team

The server sends these in `Welcome` (`crates/i82-server/src/mp.rs:485-526`). The client's `welcome` handler (`shell/mod.rs:1767-1868`) never reads them:

| Field | Effect of ignoring it |
|---|---|
| `time_limit_min`, `condition_limit` | The host's time and score limits do nothing. Limits from an earlier solo game can carry over |
| `potato_timer_sec`, `team_count` | Defaults are used |
| `auto_respawn` | Never set. `mp_auto_respawn` is written only by the old JS exports (`lib.rs:13103`, `:13367`), which nothing calls now |
| `restrict_flags`, `max_value` | Banned parts are not enforced locally |
| `custom_bots` | The host's named AI roster is lost. The Wave 159 ledger lists this (M4) as closed |

**Team:** `team` is stored at `shell/mod.rs:1807` and never reaches the sim. `apply_local_team_and_relocate` is called only from the old JS path (`lib.rs:1355`, `:13394`) and on reload with the *previous* team (`lib.rs:11338`).

- **Cause:** Wave 162 replaced `app.js`, which used to make these calls.
- **Fix:** store the rules on `ShellNetClient`. When the arena finishes loading, call `set_local_peer_id`, `apply_local_team_and_relocate` and the match-options setter. Do the same for `match_launched`, `match_changed` and `peer_team_changed`.
- **Status:** the shell audit covers the team part (its P1-6). The rule fields are new here, and the uncommitted shell edits did not handle them when I checked.

---

# P1

## P1-1. You fall through the roofs of ordinary buildings
- **Measured:** 1,104 of 1,104 cars dropped onto more than 30 building types ended up inside. Examples: `a_49garg`, `a_49offc`, `a_mlstra` to `a_mlstrf`, `aadsands`, `aamonaco`.
- **Cause:** `ground_in` skips any mesh without `is_support` (`world.rs:1505-1517`). Other solid buildings only have side walls.
- **Retail:** the wheel ray also requires `Driveable` (`0x100e17f5-0x100e1811`), so no wheel grip is correct. That the car *body* still rests on the roof is **inferred**; I did not trace the body solver.
- **Fix:** add body-only vertical contact against up-facing triangles of `BSP_Collision` meshes, without wheel support. Do P0-1 first, because it needs the same facing flag.

## P1-2. Half of the stock Light MG's shots are silent
- **Measured:** 4,626 of 9,135 of the player's own `wmacfire.wav` shots were dropped. Only 128 were blocked by another car's gun.
- **Cause:** one-shot sounds are limited to one per 0.22 s (`crates/i82-audio/src/lib.rs:673-677`), but the gun fires faster than that. The limiter is keyed on the file name alone (`allow_one_shot`, `:132`), so a distant bot can also mute your gun.
- **Fix:** key the limiter on shooter and file, and set the interval from the weapon's own fire rate.

## P1-3. Desktop is missing most looping sound
The per-car voice pool is inside a `wasm32`-only block (`lib.rs:5583` onward, pool at `:5673-5770`). Native plays only your engine, skid, road, one weapon loop, sticky sounds and music. It has no:
- engine loops from other cars
- siren loop, including your own police car
- map ambience (`level_ambient_wav`, `:5614`)
- extra loops for linked guns

The Wave 159 ledger lists NA2/NA7 as closed; that is true only for web. **Fix:** build the voice list on both platforms and feed native `AudioSink`s from it.

## P1-4. Other cars' sirens are silent on web too
- **Cause:** the siren uses a minimum distance of 0 (`audio:1363`). The gain curve turns that into 0.0001 / distance, and voices under 0.015 are skipped (`lib.rs:5722`). A siren is audible only within 7 mm.
- **Retail** does pass 0 and 64 (`0x1007c5ac-0x1007c5c0`), so the inputs are right. How loud Miles made that is **not established**.
- **Fix:** give the siren a sensible near distance and check it by ear against retail.

## P1-5. Far hills are flat grey cut-outs
On m10, distant terrain turns into solid fog-grey shapes in front of the mountain panorama. In the 1999 shots `og_06` and `og_07`, far terrain blends into the panorama.
- This is **NR2** in `CLAUDE_FINAL_1TO1_AUDIT.md`. The Wave 159 ledger neither closes it nor mentions it.
- **Cause (ours):** terrain fades to one fog colour (`crates/i82-render/src/sky.rs:790`) while the panorama ignores fog.
- **Fix:** decode the retail draw state near the clip plane first. The likely answer is fading terrain *alpha* over the last stretch.

## P1-6. The target box floats above the car
- **Ours:** the anchor is `position + (half_height * 2 + 0.9)` (`lib.rs:10243`), about 0.9 m above the roof. The screenshot shows the box clear of the car.
- **Retail** projects the centre of the target's bounding sphere (`+0x4c`, read at `0x10153b6e` and transformed by the car's pose). `og_06` shows the box over the body.
- **Fix:** project the hull centre. Keep the condition bar above the box.
- **Size (code only):** the radius is worked out in window pixels (`lib.rs:10254-10255`), then scaled again by `UiScale` (`ui:865`). At 1080p that should make it 1.5 times too big. Divide by `UiScale`. Offscreen screenshots do not apply `UiScale`, so I could not confirm this visually.

## P1-7. Remote blown tires and on-foot animations never show
The client's `state` packet (`shell/mod.rs:1717-1745`) leaves out `wheel_blown` and `ped_anim`. The server relays both (`mp.rs:181-183`) and the sim applies both (`sim/lib.rs:2120-2147`), so remote players always show 0. **Fix:** send them.

---

# P2

| ID | Problem | Where | Fix |
|---|---|---|---|
| P2-1 | Classic shows invented text: "OBJ: ...", "MISSION: ...", "MISSION BRIEFING". The ledger lists H3 as closed | `crates/i82-ui/src/lib.rs:4059-4073`; seen on t05 | Gate it behind `show_helper_banners` like the lines below it |
| P2-2 | Weapon icons sit off-centre in a pale frame. At 720p retail's 72x15 icon would be 108 px wide; ours is 78 px in a 96 px box. The ledger lists NH12 as closed | `ui:1823-1870` | Remove the frame and the empty label's gap; use 108x22 |
| P2-3 | "Motorcycles" is missing from the weight classes, and "Truck / Other" is extra (M2 regressed) | `shell/state.rs:90-96` | Restore the four retail names |
| P2-4 | Web applies the SFX volume twice to sticky map sounds | `lib.rs:5572` and `web/app.js:363` | Drop one |
| P2-5 | The lock box reads as an "H" at its smallest size, because the corner art overlaps | `ui:3903-3936`; seen on m12 | Scale or clip the corners |
| P2-6 | The in-game chat bar covers the RPM and MPH gauges | `shots/wave170_mp_host_bots.png` | Move it up; check retail's position first |
| P2-7 | A car wedged between railings jitters about 1 m every tick | m10, near (1953.6, 45.2, 2175.8) | Resolve opposing walls together |

---

# Ledger corrections

These are marked closed in `PARITY_AUDIT_WAVE159.md` but are not, or not everywhere:

| Item | Actual state |
|---|---|
| NA2 / NA7 | Web only; sirens silent on both (P1-3, P1-4) |
| NH5 | Size done, anchor wrong (P1-6) |
| NH12 | Frame and icon size still wrong (P2-2) |
| H3 | Objective text still shown (P2-1) |
| M2 | Regressed in the Rust shell (P2-3) |
| M4 | Works in Instant Action, not in multiplayer (P0-3) |
| NM2 | Tire and animation fields no longer sent (P1-7) |
| NR2 | Open, and missing from the ledger (P1-5) |

# Checked and healthy

- **All 79 map and mode sessions** ran for 5 minutes each with no crash, no invalid positions and no runaway speeds.
- **Pedestrians:** 7,380 walks and jumps across ramps, decks and bases, with no fall-through.
- **Handling:** every drivable `.vdf` (200 of 209; the rest are bunkers) accelerates, brakes and reverses. None rolled over in full-lock turns on flat ground at 15, 25 or 35 m/s, with or without the handbrake.
- **Mission scripts:** the ignored commands are listed in one place, with a comment saying retail ignores them too (`mission.rs:2008-2010`).

# Suggested order

1. P0-1, with its regression tests
2. P0-2, a one-line change plus one test
3. P0-3 and P1-7, together with the shell work already under way
4. P1-2, P1-6 and P2-1 to P2-4, all small
5. P1-3 and P1-4
6. P1-1
7. P1-5, after decoding the retail behaviour

# Not covered

- **Missions were not played through.** The player car sat idle in the 5-minute runs.
- **Multiplayer was not run live.** Those findings come from reading both sides of the protocol.
- **Audio was not listened to.** Shot-sound loss was counted by replaying the limiter's rules on real sim events.
- **Weapon damage, ammo and lock-on numbers** were not re-checked against the `.wdf` files. Earlier audits did that.
- **Top speed and 0-60 times** were not compared with retail. Some look quick: the stock Lightning reaches 60 mph in about 1.5 s.
- **Not examined closely:** glass, skid marks, smoke, water, the rear-view mirror, side-window shooting, carjacking, regen pads and the upside-down burn timer.
- **Enhanced v4/v5** got two screenshots and no detailed review. Neither showed an obvious defect.
