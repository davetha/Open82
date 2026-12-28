# Parity audit, Wave 28: bot AI, all 42 weapons, garage grids, physics

2026-12-27. Method: code reading; retail files read from `i82.zfs` with a throwaway crate in `/tmp` that links our parsers; a few `objdump` reads of `i82sim.unpacked.dll`. Nothing was seen running: no browser, no match, no physics drive. No source changed. Wave 28A/B may be editing, so line numbers are approximate.

Labels: **C** = Confirmed in code or data (not observed at runtime). **I** = Inferred. **NR** = Not recovered.

## 0. Priority

| # | Gap | Sev | Label |
|---|---|---|---|
| B1 | Every `.vdf` placed in an MP map becomes a driving bot, including the m01/m12 bunkers | P0 | C |
| B2 | Bots are all on team 2 (or 2,2,1), so in free-for-all modes they ignore each other | P1 | C |
| B3 | CTT bots chase the teammate who carries the trout | P1 | C |
| W1 | Rear-mounted guns fire forward, but the lock cone for them points back | P1 | C code, I retail |
| B4 | Path search gives up on up to 14% of long routes, then drives straight | P1 | C |
| B5 | Bots lock missiles instantly, at any angle and range | P1 | C |
| R1 | Race checkpoints are made up from spawn points | P1 | C |
| W2 | `Fire_Deviation` is loaded but never applied | P2 | C code, I retail |
| W3 | Cutting laser recharges about 5x slower than its `.wdf` says, and depends on frame time | P2 | C |
| P1 | Blown-wheel rolling drag is half the retail multiplier | P2 | I |

## 1. Bot AI

### B1. Placed vehicles become bots (C)
`from_arena_with_mode` (`i82-sim/src/lib.rs` ~240) spawns every non-`user.vdf` `.vdf` object as an occupied AI vehicle. Retail MP maps place these:

| Map | Objects |
|---|---|
| m01 | 9 `t14bnk01`, `a49guard`, 2 `RngerWgn` |
| m12 | 9 `t14bnk01`, `a49guard` |
| m02 | 9 `m02golf` |
| m06 | 7 `roygen01` (the only ones with `Team: 2`), `t21wagon`, `clygen01` |
| m03, m14 | 5 `t05*` |
| m07, m15, m11 | 3 |
| m04, m05, m08, m09, m10, m13 | none, so 3 roster-named bots are added |

`t14bnk01.vdf` is a `Bunker_Object` ("Area 49 Emplacement", chassis `aaebnkr1.cdf`). `world.rs` ~373 already gives it a static box collider as an "emplacement", so each one is also a bot vehicle inside its own collider. Its `.cdf` power of 1 hp is floored to 80 (`vehicle.rs:259`), so it can try to drive.

Fix: never drive bunkers (skip the spawn, or spawn unoccupied stationary turrets). Whether retail MP shows or drives the other placed cars is **NR**; decide before removing them.

### B2. Teams (C)
`team = obj.team == 0 ? 2 : obj.team`; added bots get 2, 2, 1. `compute_bot_input` only targets `v.team != bot.team`. In KillFest, Scored, Hot Potato and Race, team-2 bots never fight each other; on maps with placed cars every bot hunts only the player. In CTT those maps are player alone against all bots.

Fix: in non-team modes give each bot its own team (or treat all as hostile); in CTT alternate 1/2. Note the HUD friendly/enemy cycling reads the same field.

### B3 and mode goals
| Mode | Bots do | Gap (C) |
|---|---|---|
| CaptureTheTrout | carry home; chase our thief; else go to the first non-own trout | If a teammate carries it, that trout's position is the teammate, so the bot drives into them. A dropped own trout is never recovered. With 4 teams only the first enemy trout is tried |
| HotPotato | carrier chases nearest; others flee straight away | Carrier can target the last giver, who cannot take it back. Flee point ignores walls |
| KillFest, Scored | chase and shoot nearest enemy | B2 only |
| Race | **do** drive to `next_checkpoint` | R1; also divert to regen pads below 35% |

No mode chases a teammate apart from the CTT case.

### B4. Navmesh use (`modes.rs` ~929)
`find_path(.., 1200)` runs every tick for every bot; on an empty result the bot steers straight at the goal. 300 random triangle pairs 50-400 m apart per mesh (all reachable with no cap):

| Map | fail at 1200 | Map | fail at 1200 |
|---|--:|---|--:|
| m01, m03 | 14% | m07 | 2% |
| m12 | 11% | m15 | 1% |
| m14 | 9% | m09 | 0% |
| m04, m05 | 4% | | |

- **C** m02, m06, m08, m10, m11 and m13 ship no `.aim`. On m08 (and the others) bots only have the two front whiskers. So "clean on m08" cannot come from the navmesh.
- **C** Fix: raise the cap to the triangle count; uncapped searches averaged well under 1 ms natively (wasm cost not measured). Cache the path and replan every 0.5 s.
- **NR** Actual wall or ramp sticking: not observed. The only recovery is reverse after 1.35 s under 1.2 m/s, with turn direction fixed by vehicle id.

### B5 and roster
- **C** `lib.rs` bot fire: `locked = nearest_enemy.is_some()`. No 2 s ramp, cone or 300 m limit, unlike the player.
- **C** `ais*.cfg` is used only for names, and only on maps with no placed cars. `tactic`, `vehicle_idx`, `skill`, `team_or_paint`, `active` are ignored; bot cars are always `camstock`/`panstock`/`copstock`. The meaning of the numeric fields is **I**.

### R1. Race (C)
`modes.rs` ~172 takes 6 spawn points, sorts them by angle, 3 laps. None of the 15 `m*.msa` maps has checkpoint objects. `a01.msa`/`a02.msa` do (`RaceStartPath`, `RaceEndPath`, `CheckPoint1..4`). **I** these are the retail race courses. Fix: load `CheckPointN` when present and offer a01/a02 for Race; label other maps as improvised.

## 2. All 42 weapons

**Classification is correct for all 42** (C, ran `WeaponSlot::from_wdf` on each). None falls back to a generic slug. Ammo and damage match except the unit conversions noted. Every non-special `.wdf` says `wlmgun.wav` (shields say `shield.wav`); our replacement sounds all exist in the archive, but that retail picks them is **I**.

For the Rust parser, specials and shields also get filler values (damage 400, speed 25 or 140) that nothing reads.

| file | id | name | mount | rate | ammo | dmg | vel | range | wdf sound | yaw | class | sound we play | difference |
|---|---|---|---|--:|--:|--:|--:|--:|---|--:|---|---|---|
| garmor | Armor | Armor Mount | None | 0 | 0 | 0 | 0 | 0 | wlmgun | - | Shield | none (not fired) | - |
| gbumper | Structo_Bumper | Structo Bumper | Bumper | 0 | 0 | 2000 | 0 | 0 | wlmgun | - | ContactBumper | none (not fired) | no slot; damage×0.25 ram bonus (Wave 27 W2) |
| gcarbide | Carbide_Cutters | Karbide Kutters | Bumper | 0 | 0 | 10400 | 0 | 0 | wlmgun | - | ContactCutters | wcarbcut | no slot; damage×0.25 ram bonus (Wave 27 W2) |
| gccannon | Cannon | Homekeeper Cannon | None | 1 | 100 | 6000 | 100 | 750 | wlmgun | - | Cannon | wcanfire | life clamp 6 s = 600 m of 750 |
| gccannot | Turreted_Cannon | Turreted Homekeeper Cannon | None | 1 | 100 | 6000 | 100 | 750 | wlmgun | 2.0 | Cannon | wcanfire | life clamp 6 s = 600 m of 750 |
| gchipkpo | CHIP_Launcher | CHIP Karpoon | None | 0.08 | 5 | 0 | 60 | 150 | wlmgun | - | KarpoonChip | wkarfire | - |
| gdfire | Fire_Dropper | Lava-Boy Fire Dropper | Dropper | .25 | 8 | 3000 | 0 | 0 | wlmgun | - | DropperFire | wfiredrp | - |
| gdmine | Mine_Dropper | BM21 Mine Dropper | Dropper | .5 | 20 | 7500 | 0 | 0 | wlmgun | - | DropperMine | wminedrp | - |
| gdoil | Oil_Dropper | Oil Dropper | Dropper | .25 | 14 | 000 | 0 | 0 | wlmgun | - | DropperOil | wsmodrop | damage forced to 2500 but oil only sets a slick timer (harmless) |
| gdpspray | Paint_Sprayer | Paint Sprayer | None | .25 | 14 | 0 | 0 | 0 | wlmgun | - | DropperPaint | wpaidrop | ammo 14→140 ticks, rate .25→10 |
| gflthro | Flame_Thrower | FX-21 Fire-Fry Flame Projector | None | 1000 | 12 | 1200 | 12.0 | 10 | wlmgun | - | Flame | wflamthr | vel 12→25, range 10→30 (parsed values; projectile still 12 m/s, 0.85 s); ammo 12→120 ticks, rate 1000→10 |
| gflthrot | Turreted_Flame_Thrower | Turreted FX-21 Fire-Fry Flame Projector | None | 1000 | 12 | 1200 | 12 | 10 | wlmgun | 2.0 | Flame | wflamthr | vel 12→25, range 10→30 (parsed values; projectile still 12 m/s, 0.85 s); ammo 12→120 ticks, rate 1000→10 |
| ghakarpo | HaVIK_Launcher | HaVIK Karpoon | None | 0.08 | 5 | 500 | 60 | 140 | wlmgun | - | KarpoonHavik | wkarfire | - |
| glaser | Cutting_Laser | L5000 Cutting Laser | None | .5 | 5 | 4800 | 1500 | 500 | wlmgun | - | Laser | wcutlase | 600 m/s (wdf 1500); idle recharge too slow (W3); ammo 5→50 ticks |
| glasert | Turreted_Cutting_Laser | Turreted L5000 Cutting Laser | None | .5 | 5 | 4800 | 1500 | 500 | wlmgun | 2.0 | Laser | wcutlase | 600 m/s (wdf 1500); idle recharge too slow (W3); ammo 5→50 ticks |
| gmakarpo | MaGMA_Launcher | MaGMA Karpoon | None | 0.1 | 5 | 500 | 60 | 150 | wlmgun | - | KarpoonMagma | wkarfire | - |
| gmheavy1 | Heavy_Machine_Gun | Heavy Machine Gun | None | 15 | 600 | 400 | 300 | 300 | wlmgun | - | Slug | whacfire | - |
| gmheavyt | Turreted_Heavy_Machine_Gun | Turreted Heavy Machine Gun | None | 15 | 600 | 400 | 300 | 300 | wlmgun | 2.0 | Slug | whacfire | - |
| gmlight1 | Light_Machine_Gun | Light Machine Gun | None | 6 | 500 | 400 | 150 | 300 | wlmgun | - | Slug | wlmgun | - |
| gmlightt | Turreted_Light_Machine_Gun | Turreted Light Machine Gun | None | 6 | 500 | 400 | 150 | 300 | wlmgun | 2.0 | Slug | wlmgun | - |
| gmortar | Mortar | 82mm Mortar | None | 1.5 | 25 | 7000 | 100 | 1500 | wlmgun | - | Mortar | wmortarx | fixed lob, range about 170 m of 1500 (NR) |
| grlfirit | Rocket_Launcher | Fire-Rite Rocket | None | 2 | 25 | 2600 | 125 | 500 | wlmgun | - | Rocket | wrockfire | - |
| grlfirtt | Turreted_Rocket_Launcher | Turreted Fire-Rite Rocket | None | 2 | 25 | 2600 | 125 | 500 | wlmgun | 2.0 | Rocket | wrockfire | - |
| grlirmis | IR_Missile_Launcher | AIM-nein IR Missile | None | .5 | 10 | 7500 | 100 | 1000 | wlmgun | - | IrMissile | wmisfire | - |
| grradmis | Radar_Missile_Launcher | Dr. Radar Missile | None | .5 | 8 | 10000 | 100 | 1200 | wlmgun | - | RadarMissile | wmisfire | - |
| gsheatms | Heat_Missile_Shielding | Heat Missile Shield | None | 0 | 0 | 0 | 0 | 0 | shield | - | Shield | none (not fired) | - |
| gshenrgy | Energy_Shielding | Reflect-o-Shield | None | 0 | 0 | 0 | 0 | 0 | shield | - | Shield | none (not fired) | - |
| gshflame | Flame_Shielding | Fire Shielding | None | 0 | 0 | 0 | 0 | 0 | shield | - | Shield | none (not fired) | - |
| gshlctro | Electro_Shielding | Surge Shield | None | 0 | 0 | 0 | 0 | 0 | shield | - | Shield | none (not fired) | - |
| gshpress | CHIP_Shielding | Smell-So-Swell | None | 0 | 0 | 0 | 0 | 0 | shield | - | Shield | none (not fired) | - |
| gshradrm | Radar_Missile_Shielding | Radar Missile Shield | None | 0 | 0 | 0 | 0 | 0 | shield | - | Shield | none (not fired) | - |
| gspchaf1 | Chaff_Special_1 | Threat-be-gone Chaff | None | 2 | 5 | 0 | 1 | 1 | mortar | - | Chaff | mortar | - |
| gspchaf2 | Chaff_Special_2 | Threat-be-gone Chaff | None | 2 | 5 | 0 | 1 | 1 | mortar | - | Chaff | mortar | - |
| gspfire1 | Fire-X_Special_1 | Fire-X | None | 2 | 5 | 0 | 1 | 1 | exting | - | Extinguisher | exting | - |
| gspfire2 | Fire-X_Special_2 | Fire-X | None | 2 | 5 | 0 | 1 | 1 | exting | - | Extinguisher | exting | - |
| gspflar1 | Flare_Special_1 | Sure-Hot 350 Flare | None | 2 | 5 | 0 | 1 | 1 | mortar | - | Flare | mortar | - |
| gspflar2 | Flare_Special_2 | Sure-Hot 350 Flare | None | 2 | 5 | 0 | 1 | 1 | mortar | - | Flare | mortar | - |
| gspno2_1 | NO2_Special_1 | N2O | None | .15 | 5 | 0 | 1 | 1 | bnitro | - | No2 | bnitro | - |
| gspno2_2 | NO2_Special_2 | N2O | None | .15 | 5 | 0 | 1 | 1 | bnitro | - | No2 | bnitro | - |
| gspsccl1 | SuCCLeR_Special_1 | SuCCLeR | None | .2 | 5 | 0 | 1 | 1 | succler | - | Succler | succler | - |
| gspsccl2 | SuCCLeR_Special_2 | SuCCLeR | None | .2 | 5 | 0 | 1 | 1 | succler | - | Succler | succler | - |
| guplink | Turreted_LARS_Uplink | L.A.R.S. Up-link | None | .15 | 5 | 70000 | 15000 | 1600 | wlmgun | - | OrbitalUplink | wlarfira | fires from a "Top" mount; retail VDFs use Top_Turret |

`mount` is the `.wdf` `mount_point`; the retail "where it fits" rule is the grid mask (section 3).

### W1. Rear mounts (C)
`fire_weapon_slot` ignores `slot.mount`: every non-turret gun leaves from `+fwd*2.8`. `update_target_lock` (`lib.rs` ~2073) treats `Back*` mounts as rear-facing. Retail VDFs put LMG, HMG, flame, laser and rocket in `Back1/Back2`. Fix: rear mounts use `-fwd`. Retail direction is **I** from the mount names and the lock rule.

### W2. Spread (C)
`deviation` is stored (0.1 on every weapon) and never read, so all guns are perfectly accurate. Units and retail formula are **NR**: recover them from the DLL before applying any spread.

### W3. Laser recharge (C)
`lib.rs` ~1118 adds 1 of 50 units when `(sim_time*80) % 20 == 0`, about every 15 ticks at 60 Hz: about 12 s for a full cell. `glaser.wdf` comment: "max_ammo x fire_rate = # of seconds to recharge" = 2.5 s. Fix: accumulate `dt * 20 units/s`.

### Also
`WeaponClass::from_slug` lacks `dropper_*`, `bumper`, `cutters`, specials and `shield`; they decode as `Slug`. Seen path: remote mine damage (`dropper_mine`) gets slug hit effects. Low.

## 3. Garage grids

**No mismatch found** between `web/garage.js` placement and retail data (C). The row-major 32-bit mask fits 1036 of 1043 positioned mounts in the 209 retail `.vdf`s; the 7 misses are NPC files (`rbtgen01`, `t07rank*`). All 33 cars map to the grid their `.cdf` `Chassis_Type` names (golf cart = small).

| Grid | Chassis (`.vdf` prefix) |
|---|---|
| Small | del cop fia vmw pny shv dsn chp stn lns gol |
| Medium | pal cam man pan per rel pas |
| Large | lit roy pol cus lis cly stg wgn hot |
| Bus | bus van mlk trk crg drl |

Y = fits somewhere. Letters: F front, R roof, B back.

| Parts | Small | Medium | Large | Bus |
|---|---|---|---|---|
| LMG, rocket, flame, laser (2x2) | F R | F R B | F R B | F R B |
| HMG, mortar, IR, 3 karpoons | R | R | F R B | F R B |
| Homekeeper, Dr. Radar (3x3) | R | R | R | F R |
| Turret LMG, rocket, flame, laser | - | R | R | R |
| Turret HMG | - | R | R | R |
| **Turret Homekeeper, L.A.R.S. (4x4)** | - | - | - | **R** |
| Oil, fire, mine droppers | B | B | B | B |
| Paint sprayer | B | R B | R B | R B |
| Bumper, Kutters | F | F | F | F |
| Armor | all | all | all | all |
| 6 shields | internal | internal | internal | internal |
| Specials, horizontal (`_1`) | F R int | F R B int | F R B int | F R B int |
| Specials, vertical (`_2`) | F R B | F R B | F R B | F R B |

**L.A.R.S. report:** the uplink fits vans, the bus and the big trucks (6 bus-grid chassis), and the garage already allows that by code reading. It does not fit Large-grid pickups: that roof mask is missing exactly one cell the 4x4 part needs. Retail `.vdf`s mount it only on bus-grid cars. If the user saw it refused on a van, that is a runtime UI bug to reproduce, not a mask bug (**NR**). Small difference: garage writes `Top`, retail writes `Top_Turret`.

Weight and armor (C): +1500 armor per Armor Mount matches retail VDF armor deltas; upgrade costs are identical in all four `cft*.def`. Order in which upgrades lock internal cells is **NR**.

## 4. Physics (`vehicle.rs`)

| Item | Finding | Label |
|---|---|---|
| Brake force | `0x100ccd5c`: `-vz * brake * Fmax * 0.3`, clamped to `Fmax`. We match. Same on all 4 wheels; no bias term there | C |
| Surfaces | `.msa` friction 1.5-2.1 and rolling resistance 0.01-0.2 are loaded and used | C |
| Rolling drag | `0x100ccf7a` multiplies by 20 when wheel byte `+0x1d0` is set, on top of the 20 drag scale. We use x10 for a blown wheel (x20 submerged). Fix to 20 if `+0x1d0` is the blown flag | I |
| Handbrake | rears locked, skid friction, full brake: matches `PHYSICS_RE.md` | I |
| Low-speed steering | 0.3 jump, 2/s ramp, squared curve: matches the documented DLL values; not re-read | I |
| Hill start | no hill hold; rolling back faster than 0.8 m/s turns throttle into brake first. Code cites `0x100ff7b0`; not re-read | I |
| Yaw stabiliser | doc: target `pi * steer_input`; code uses the squared curve and flips sign in reverse. Check `0x10064190` | I |
| Engine braking | `0x1007d730` returns 0 while rpm < a `.rdata` value of about 1.3e8, which would disable it, redline included. Wave 7 and Wave 14 disagree on this. We use 0.022 coasting and 0.125 redline. Needs a runtime read of `0x1022ddb8` before any change | NR |

No new physical mismatch is proven beyond the blown-wheel candidate. Feel was not tested.

## 5. Wave 29 lanes

| Lane | Work | Files | Check |
|---|---|---|---|
| A. Bot spawn and teams | B1, B2 | `i82-sim/lib.rs` (`from_arena_with_mode`) | m01 has no occupied bunker; two KillFest bots target each other |
| B. Bot goals and paths | B3, potato target, B4 cap and cache | `i82-sim/modes.rs` | teammate carrier is not the goal; long m01 route returns a path |
| C. Weapons | W1, B5, W3, `from_slug` | `weapons.rs`, `lib.rs` | rear shot has negative forward velocity; bot needs 2 s to lock; full laser cell in 2.5 s |
| D. Race data | R1 | `world.rs`, `modes.rs`, arena list | a01 yields 4 checkpoints in order |
| E. RE reads | spread formula, `+0x1d0`, yaw stabiliser, engine brake; then W2 and P1 | DLL, `vehicle.rs` | a cited address per change |

A and C both edit `lib.rs`; B and D both edit `modes.rs`. Run A and B first in parallel, then C and D. E can run alongside as read-only. No garage lane is needed.
