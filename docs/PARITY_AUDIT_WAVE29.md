# Parity audit, Wave 29: DLL physics, cockpit and HUD, shell menus

2026-12-27. Read-only. Sources: `objdump` of `i82sim.unpacked.dll`; one runtime read of the retail `i82sim.dll` (loaded under a throwaway Wine prefix in `/tmp`, no game run); retail `.sbx`, `.bmp`, `.tga`, `.ldl` from `i82.zfs`; 1999 captures in `shots/real_1999`; code reading. The port was not run; port screenshots are older waves'. Wave 29A/B may be editing, so line numbers are approximate.

Labels: **C** = confirmed in the binary, data or code. **I** = inferred. **NR** = not recovered.

## 0. Priority

| # | Gap | Sev | Label |
|---|---|---|---|
| P1 | Coasting engine braking does not exist in retail; we add it | P1 | C |
| H1 | 2D HUD panels stay on top of the 3D cockpit, whose own panel stays blank | P1 | C |
| H2 | Weapon and special rows print text names; retail shows icons only | P2 | C |
| S1 | `Fire_Deviation` is never read by retail: do not add spread from it (closes W28 W2) | P1 (avoid) | C |
| P2 | Keep blown-wheel drag as is: `+0x1d0` is "wheel in water" (refutes W28 P1) | - | C |
| M1 | Create Game lacks score/kill/lap limit, team count, respawn and AI-player count | P2 | C |
| H3 | Equipped shields are not shown anywhere on the HUD | P2 | C gap, I placement |
| M2 | Max Players offers 12 and 16; retail maximum is 8 | P3 | C |
| P3 | Yaw stabiliser flips its target in reverse; retail does not | P3 | C |

## 1. DLL physics

### 1.1 `Fire_Deviation` (S1)
- **C** The loader's keyword table (`0x1026dcc0..0x1026de4c`) has `Fire_Rate`, `Max_Ammo`, `Bullet_Velocity`, `Burst`, `NextBurst`, `Min_Range`, `Max_Range`, `Mount_Point`, `Yaw_Rate`, `Pitch_Rate` and others. It has no `Fire_Deviation`. No `deviation` string exists anywhere in the unpacked DLL. So there is no formula or unit to recover: the `.wdf` value is dead data.
- **NR** Whether retail has a hardcoded muzzle jitter. CRT `rand` is at `0x1020ec40` with 66 call sites; I did not tie any to bullet spawn.
- Action: keep guns accurate. Drop `WeaponSlot::deviation` or comment it as unused by retail.

### 1.2 Wheel byte `+0x1d0` (P2)
- **C** Only writers: init `0x100c9f6a` (0), clear `0x100cb45b`, set `0x100cb4ef`. The set path requires a surface flag (`[surface+0x4c]` bit 11) and wheel `y` below the water level (`[0x102ee4c8]`). It means **submerged**, not blown.
- **C** `0x100ccf7a`: submerged rolling drag is `20 (0x10230054) x rr x drag_scale`. `vehicle.rs:1426` already matches (400 total).
- The x10 for `wheel_blown` (`vehicle.rs:1428`) and the flat-tyre steering pull have no retail source found (**NR**). Do not change x10 to x20 on the old evidence.
- **C** Side finding: retail uses `rr = 1.0` when the surface value is below `1e-5` (`0x100ccf4d..0x100ccf5d`); we floor at `0.01`. Matters only for zero-rr surfaces.

### 1.3 Yaw stabiliser `0x10064190` (P3)
- **C** Player only; speed (`body+0x3c`) > 8.1; all four wheel bytes `+0x19a` set.
- **C** `target = pi * [vehicle+0x330]`, linear in the stored steer input. That input is already the squared curve (`0x1005fb21..0x1005fb35`), times 0.2 when the engine cannot drive (`0x1005fbc3`). So there is one squaring, not two.
- **C** `t = (speed - 8.1)/5.3` clamped at 1 from 13.4; `goal = lerp(omega_y, target, t)`; moves from the previous omega at `1.0*dt`; applied only if it reduces `|omega - goal|`.
- **C** No `v_fwd` sign anywhere in the function. `vehicle.rs:1463` multiplies by `-1` in reverse: remove that factor (keep the leading minus, our axis convention, **I**).
- **C** `+0x19a` is the per-wheel skid latch (set at `0x100cc65f`, `0x100cbf33`, `0x100ccb74`), so our "all four skidding" condition is right. Retail does not also require four grounded wheels in this function.

### 1.4 Engine braking `0x1007d730` (P1)
- **C** `if rpm < [0x1022ddb8] return 0.0`, else `(rpm - [0x1022ddb8]) * 0.25 * ratio * (1 - throttle)` plus redline braking above 6500 and an rpm clamp.
- **C** `[0x1022ddb8]` is a float32 (`fcomp DWORD`), bytes `16 00 f5 4c` = `0x4cf50016` = **128451760.0**. The same value was read from the loaded retail DLL, next to the expected neighbours (8.0, 6500.0), so it is not a dump artefact.
- **C** The only two references are the reads at `0x1007d745` and `0x1007d782`; one caller, `0x1007d0b1`. Rpm never comes near that value, so the function always returns 0: **no coasting braking and no redline braking in retail**.
- **I** Nothing patches it during a match (no direct writer; `.rdata` is read-only). The runtime read was at DLL load, not mid-match.
- Action: `vehicle.rs:1029-1037`, set `ebrake_mag = 0.0` (both branches). Coasting slowdown is then aero drag plus rolling resistance. This changes feel noticeably; it is retail behaviour.

### 1.5 Suspension, bumpers, landing
- **C** Bump stop `0x100cc74a` multiplies the wheel force when `rest + compression > max_travel`. We match the x2.
- **C** Port-only limiters in `vehicle.rs`: compression rate clamped to +-12 m/s, wheel force to 4.5 g, bumper penetration rate to +-15 m/s, bumper force to 6 g, slope factor floor 0.35 on props, blended spring direction on slopes, under-ground rescue at -1.15 m.
- **I** Retail has none of the bumper clamps (`PHYSICS_RE.md` 10.2; `0x10064961` not re-read). These look like deliberate anti-glitch guards. Do not remove them without a driving test.
- No proven rebound or damping mismatch.

## 2. Cockpit and HUD

### 2.1 Data (C)
- `cvpitdef.sbx`: `G_weapons` is a static 0.194 x 0.105 quad textured with all of `zsoctwea.bmp` (128x128). `G_Radar` is a 0.10 x 0.10 quad textured with `zr8dt001.tga` (64x64). `zr8dt002.tga` (32x32) is the sweep wedge.
- We render both as static textures (`model.rs:494-510` animates only lamps and the three bars).
- `zlogtfn0..9.tga` are 16x16 green digits. `wpnicon1/2.bmp` hold 64x16 weapon icons; `shldicon.bmp` holds 7 yellow shield icons (two left columns) and 5 orange special icons.

### 2.2 H1: cockpit view
- **C** `shots/real_1999/08_localditch_i82.jpg` (retail cockpit) shows radar and weapon panel only on the 3D dash: lit cyan lamp on the selected row, red icon in the red window, bright green box, rings, sweep and square blips on the radar. No top-right or top-left 2D overlay.
- **C** `shots/w28_m10_lisbon_cockpit.png`: our 2D radar and weapon rows draw over the cockpit, and the dash panel behind is blank. `i82-ui` uses `cam_mode` only for the reticle.

**Wave 30 spec, `G_weapons`** (low risk: one CPU-composited 128x128 image used as that material):
- Base: `zsoctwea.bmp`. Rects are texels, measured by eye to about 1 px (**I**):

| Element | x | y |
|---|---|---|
| Weapon icon window | 19-68 | 6-21, 24-39, 42-57, 60-75, then 88-103, 106-121 |
| Weapon lamp centre | 13 | row middle |
| Weapon ammo box | 72-82 | same rows |
| Special window (orange) | 103-119 | 10-20, 24-34, 38-48, 52-62, 66-76, 80-90 |
| Special ammo sliver | 121-124 | same rows |
| Yellow pair | 97-107, 112-122 | 99-118 |

- Scale the 64x16 `wpnicon` cell into the window; lamp cyan when selected; ammo box filled by fraction; text none.
- **I** Upper four rows are front/roof guns, lower two are rear guns and droppers (the capture lights rows 1, 2 and 5). Confirm against a second capture before hard-coding.
- Redraw only on change of selection or ammo bucket.

**Wave 30 spec, `G_Radar`:**
- Render the same radar model the 2D HUD uses (ring art, sweep, blips) into a 64x64 image on `G_Radar`.
- **C** UVs run u=1 at model +x, unlike `G_weapons` (u=0 at +x). **I** The image therefore needs a horizontal flip; check with a contact on a known side.
- Then hide the 2D radar, weapon and special panels when the camera is in cockpit view. Ship both together, or the player loses the information.
- Keep the life bar, speed and lamps as they are until the dash versions are verified on every vehicle (**NR**).

### 2.3 2D HUD (chase view)
| Item | Retail captures | Port | Label |
|---|---|---|---|
| Radar top-left, life bar bottom, RPM/MPH, arcs | present | present, same places | C |
| 4 boxes bottom-left and 4 bottom-right | present | present | C |
| Weapon/special rows | lamp, icon window, green box; no text | adds truncated names ("Light Machine G") (`lib.rs:2243,2250`) | C |
| Target brackets, name, health bar | present (`04_moby_3`) | implemented | C code |
| Speed caption | "MPH" in all captures seen | switches to "SKID" text | C code, NR retail |
| Equipped shields | - | not displayed; `shldicon` yellow columns never loaded | C |

- **I** The four cockpit icons top-right in the retail capture are the threat lamps (`pvpgacid/afir/heat/rdr`), which we already load; they are not shield icons.
- **I** Shields may belong in the two yellow slots of `zsoctwea`. **NR**: no capture shows a shield equipped, and the draw routine was not traced (`shldicon.bmp` is referenced from the table at `0x10275708`).

## 3. Shell menus

`editgame.ldl`, `result.ldl` and `strings.ldl` were read from `i82.zfs`, `launch.ldl` only in part. The main, options, garage, purchase and debrief windows are in `i82.ldl` (there is no `main.ldl` or `garage.ldl`); they and the lobby layouts (`lobby.ldl`, `joingame.ldl`) were **not audited**. Nothing was clicked.

### 3.1 Create Game vs `editgame.ldl` (`gameeditwindow`, `igameeditwindow`)
| Retail control | Web | Label |
|---|---|---|
| Condition box (+/-, max 999, label "kills") beside game type | missing | C |
| Team switch + team count (max 4) | only a per-player team picker | C |
| Respawn switch | missing | C |
| Launch switch | missing (effect NR) | C |
| AI players (max 8) and Change AI (`igameeditwindow`) | missing | C |
| Max players, max 8 | 2..16 | C |
| Time limit switch + field (max 999) | presets 5/10/15/30 | C |
| Max weight: 5 entries | 4 entries | C |
| 10 restrictions (`strings.ldl` `restrict0..9`) | same 10 | C, no gap |

Race laps are fixed at 3 (`modes.rs:212`), which the missing condition box would set.

### 3.2 Results vs `result.ldl`
- **C** Retail columns: Name, Make, Score, Kills, Skill; plus Player Info and Standings buttons. Web shows Driver, Team, Score, K/D (mode variants), with no Make. Adding Make is cheap; Skill and Standings need persistent stats.

### 3.3 Arena picker and Race
- **C** `a01`/`a02` are listed (server test expects 34 arenas, `a01` = "Commence head punching"). Both `.msa` files have `CheckPoint1..4`, and `modes.rs` now uses them (R1 landed).
- **C** The picker does not mark them as race courses or react to Game Type = Race; other maps silently get improvised checkpoints. Label or sort `a01`/`a02` first in Race.

### 3.4 Garage paint and preview
- **C** `uiAssetUrl` (`app.js:468`) always builds a server URL, while the repaint list includes local overlay `.tga` names (`garage.js:1273,1294`). **I** A custom paint that exists only in the browser's local folder shows a broken preview. Reproduce before fixing.
- **C** In-game, `ApplyCustomVdf` fetches the paint and applies the VDF. Visual result not tested.

## 4. Wave 30 lanes

| Lane | Work | Files | Check |
|---|---|---|---|
| A. Physics | P1 (zero engine braking), P3 (reverse sign), `rr < 1e-5 -> 1.0`, mark deviation unused | `vehicle.rs`, `weapons.rs` | coasting at zero throttle loses speed only to drag and rolling; reverse target keeps the forward sign |
| B. Cockpit panels | `G_weapons`, `G_Radar`, then hide duplicate 2D panels in cockpit | `i82-render`, `i82-client`, `i82-ui` | cockpit shot shows lit rows and blips, no overlay |
| C. HUD polish | remove row text; shields only after a capture or DLL trace | `i82-ui/lib.rs` | rows match `04_moby_3` |
| D. Menus | condition limit, team count, respawn, max 8, Make column, Race labelling | `web/`, `i82-server/mp.rs`, `modes.rs` | a 5-kill limit ends the match |

A, B and D can run in parallel; B and C both edit `i82-ui`.
