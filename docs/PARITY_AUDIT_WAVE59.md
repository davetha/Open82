# Wave 59A — Mission buildings, tire grip and water entry

## What the retail scripts do

All 21 scripts in `i82.zfs` declare `nearestBlg` and `allBlgDead`. A scan of opcode 13 by command name found **zero calls to either**. Script command indices and DLL dispatch IDs differ. In `i82sim.unpacked.dll`, the lookup at `0x10008d50–0x10008da6` writes the resolved ID to command record +0x50. The dispatcher at `0x1000a24c–0x1000a27b` indexes the jump table at `0x1000dffa`.

| Command | Script index | DLL name record | Dispatch ID | Destination |
| --- | ---: | --- | --- | --- |
| nearestBlg | 46 | `0x10240b50` | `0x55` | `0x1000dfcc` |
| allBlgDead | 81 | `0x102408ec` | `0x22` | `0x1000dfcc` |
| nearestEnemy | 45 | `0x10240b44` | `0x54` | `0x1000c138` |

Both building entries go straight to the common exit, which advances the PC and resets the argument pointer. No group signature can be recovered from these entries. The adjacent `nearestEnemy` reads an origin and output reference, compares squared 3D distances and writes a handle via `0x10009ec2–0x10009ed3`. A null pointer converts to −1 at `0x10009729–0x10009732`.

**The live mission bug was a one-slot shift.** The VM now reads and returns zero-based object indices, including attacker and nearest-enemy results. Retail handle lookup at `0x10008f19–0x10008fa5` accepts slot zero, uses the low 16 bits as the index and checks generation separately. Open82 uses stable per-session indices and does not yet model generation reuse.

- `t09.slc` thread 5700 binds `ArgVal(-22)` at PC 5739 to global 3, value 3, object `Bridge11`. PCs 5740/5744/5748/5752 test the four spans with `isDead`. The named structures comprise four bridges, two power towers and four supports. The team-zero arena also contains unrelated structures.
- `t14.slc` thread 6372 binds `ArgVal(-4)` at PC 6442 to object 5, `tower`. PC 6443 calls `isDead`. Its team is 2 and `a_14twr1.stf` declares 55,000 HP and Explodes.
- `a02.msa` has 29 team-zero `a_pbrrl2.stf` barrels sharing the name `Untitled`. The seven script objects omit the barrels. The training script reveals objective 3 at PC 3557, tests proximity with `isWithinNav` at 3575 and uses a timer at 3590 before clearing it at 3603. Wave 59A leaves this sequence intact.

### Open82 compatibility behavior

The following signatures are implementation choices for the unused commands. `nearestBlg(origin, out[, team])` selects the closest live structure other than the origin, breaking ties by placement order and writing −1 on a miss. `allBlgDead([team])` requires a nonempty group whose members are all broken. The default scope includes shootable structures in the script object table. An explicit team selects all shootable structures on that MSA team, including team zero. Windows and breakaways are excluded.

The VM borrows live breakables. Unlisted structures use the object count plus their stable breakable index. A script can query or destroy a single unnamed barrel without breaking every `Untitled` placement. Destruction clears HP, disables the matching mesh and emits the existing break and optional explosion events. Building queries remain separate from nearest-enemy candidates.

`wave59_slc_nearest_blg_and_group_dead` runs the original bridge and tower instruction pairs before and after destruction. It injects calls to the unused commands against real loaded tables and checks 10, 1 and 29 distinct targets respectively, empty groups, retargeting, collider removal and unrelated survivors.

## Tire and water audit

All six MSAs set water at 0.50 m. Counts below come from the 65,536 raw MRM quadrant references per arena, before road overlays. Wet tiles have at least one terrain vertex below that plane.

| Arena | Texture IDs and counts | Wet tiles |
| --- | --- | ---: |
| m13 | SM 62,647 · SW 2,889 | 2 |
| t04 | DY 43,157 · FT 16,502 · FB 5,300 · GW 568 · AS 9 | 8,743 |
| t11 | LP 42,743 · FT 22,426 · GY 367 | 69 |
| m03 | VZ 57,740 · GY 5,806 · MR 1,196 · AS 606 · FW 133 · FT 55 | 0 |
| m06 | LP 44,231 · FT 20,938 · GY 367 | 69 |
| t09 | KY 53,295 · DY 12,241 | 395 |

`terr_sq.def` sets friction / rolling resistance / damage to 1.0 / 0.2 / 0 for SM, 1.0 / 6 / 15 for SW, 1.0 / 0 / 0 for SL and 2.1 / 0.01 / 0 for AS. The lookup uses texture bytes 1–2 (`0x100b4401–0x100b44b4`). The wheel reads friction at `0x100ccc95` and resistance at `0x100ccf2f`. Resistance below 1e−5 becomes 1.0, including on SL. The water flag multiplies ordinary rolling drag by 20 (`0x100ccf4d–0x100cd027`).

No shipped MRM quadrant in the 35-file scan used SL. The test keeps the real m13 patch at XZ (1968, 1968) and substitutes SL and AS texture IDs in memory for controls. At (2288, 1616) on t04 a paved overlay covers DY. With the same fallback muscle car at 80 Hz, the observed speeds in m/s were as follows. Each braking or sliding trial starts separately at 15 m/s.

| Surface | After 1 s throttle | After 0.1 s braking | After 0.1 s sideways slip |
| --- | ---: | ---: | ---: |
| m13 SM | 9.89 | 13.13 | 13.08 |
| m13 SL control | 9.68 | 13.07 | 13.02 |
| m13 AS control | 22.57 | 11.11 | 11.04 |
| t04 road | 21.95 | 11.19 | 11.10 |

Both slick surfaces reduced acceleration, braking and lateral grip. All four trials turned, stayed upright and slowed under braking. No grip retuning was indicated.

**Water entry fix.** The previous check required a loaded spring and compared the bed height to the plane. Retail sets tile bit 0x800 at `0x100e4f30–0x100e4f4c`, stores the hub minus the wheel radius at wheel +0x218 before droop (`0x100cc387–0x100cc431`) and tests that point against the water level at `0x100cb4c1–0x100cb4ef`. Open82 now marks the car wet during descent before bottom contact. Submerged supporting tires retain the rolling drag multiplier. Water clears both fire timer and burn multiplier.

`wave59_snow_ice_and_water_physics_audit` drops the car onto the real t09 bed at (1616, 2000). The lowest m03 terrain vertex is 6.40 m, so the test first checks the dry tile and raises the plane to 10.50 m over the 10 m bed at (2032, 2032). Both cars descended to the bed without impact damage. After 0.5 s coasting from 15 m/s, t09 retained 11.69 wet versus 14.79 dry and m03 retained 14.90 wet versus 14.97 dry. Each wet/dry pair retained equal armor. Lowering the plane cleared wet state and throttle accelerated the car again. This is a controlled exit test. Shoreline traversal, deep-water flotation and rendered splashes remain unverified.

The DLL checks wheel movement squared against 4.0 before calling `0x1019cb20` at `0x100cb610`. The effect references the water plane at `0x1019cd34`. No separate buoyancy or drowning force was identified in the inspected wheel path. The simulation exposes wet state, without adding a buoyancy force or a dedicated splash event. `sfcaudio.def` maps water roll, skid and impact to `Twatroll.wav`, `Twatslid.wav` and **`Tsnoimpa.wav`** respectively.

## Five priorities for Wave 60

1. **Mission progression.** Exercise t09 through span loss and t14 through tower loss. Implement the missing `hide` and artillery controls around t14 PCs 6387–6452 and verify the effect on live turret orders.
2. **Physics and audio.** Compare actual shore crossings and deep drops against a retail trace, including wet-wheel timing, bottom-out damage, wake spacing and the water impact mapping above.
3. **Weapons and VFX.** Trace t14 artillery shots from the scripted skill, speed and offset inputs to impact. Verify muzzle placement, impact timing and blast effects against the same encounter.
4. **UI.** Bind the mission beacon to the current objective and clear stale targets on completion or failure. The VM currently updates the beacon from proximity checks and keeps the last position.
5. **Multiplayer.** Verify bridge loss on a remote peer and late join. The remote prop-break path marks the prop broken but leaves its mesh active. Check that every peer loses deck support once and that a rematch restores it.

## Local verification

With installed game data, both Wave 59 tests and all 74 simulation library tests passed. The simulation test target passed Clippy with warnings denied. Workspace and WASM verification belong to the parent build.
