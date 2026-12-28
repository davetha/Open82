# Wave 61A — BUNK fire, demolition and escort routes, wakes and landings

The evidence below comes from the local unpacked retail simulation DLL, its disassembly and the installed retail archive. The tests exercise Open82. There was no synchronized retail playthrough or live physics capture.

## The t14 batteries

The retail artillery flag enables automated turret fire with the mounted VDF weapons. The two variants have different loadouts.

| Evidence | Behavior |
| --- | --- |
| `0x1000d6a2–0x1000d986` | The BUNK dispatcher writes enable at +0x548, rate at +0x534, speed at +0x52c, skill at +0x530 and offset at +0x538. The scalars use 0.2 at `0x1022b574` and offsets use 0.01 at `0x1022b558`. |
| `0x1004c285–0x1004c405` | Pitch and yaw rates start at π/2 rad/s. Pitch limits are ±0.34906587 rad. Speed defaults to 1, skill and rate to 0.5, offset to zero and firing to disabled. |
| `0x1004fd5d–0x1005018b` | The controller checks enable and target +0x560. It divides distance by the selected weapon speed at +0x168, calls the target predictor at `0x10081c30` and applies offset in the target's frame. |
| `0x100502a3–0x1005055a` | Axis noise uses 0.30 yaw and 0.15 pitch times previous normalized slew, (1 − skill) and (1 − 0.001 × (rand % 2000)). Angular steps are limited by axis rate × dt × speed. At t14's 0.4 speed the cap is 36°/s. |
| `0x100505b9–0x100507a7` | Once past +0x550 and below 0.25 squared residual angle, schedule a burst lasting 2 + U seconds until +0x558, then a pause of 1 + 5 × (1.1 − rate) × (1 + V) seconds. U and V are separate draws of (rand % 1000) × 0.001. The firing flag is +0x564. |
| `0x1004f346–0x1004f5c8`, `0x1004f5cd–0x1004f83a` | The target check compares horizontal distance squared with 40,000. The weapon loop visits up to six slots and calls `0x101cb940`. The slot branches also read +0x564. Open82 uses a strict 200 m firing limit throughout the burst. |
| t14 PCs 6372–6452 | t01–t20 wait for phase 4, t21–t41 for phase 6. The script enables at 200 m, retains the guard to 210 m, and checks the gun and tower separately at 6439 and 6443. The hide loop at 6451 shuts down the gun. |

The first battery uses t14bnk01, with a 150 m/s, 400 damage light machine gun at 6 Hz and a 125 m/s, 2,600 damage Fire-Rite rocket at 2 Hz. The rocket travels straight (`0x101c3c90–0x101c3cce`). Its impact uses 0.0025 × damage at `0x10083a40`, giving a 6.5 m radius and the quadratic falloff at `0x10079aa0`. The second battery includes t14bnk02's cutting laser and flame weapons as well as rocket-equipped posts. No special mortar launch was found.

Open82 loads the chassis and weapons once per variant and keeps individual ammo, cooldown, aim and health outside the driving roster. AAEBNKR1 has 15,000 armor and 10,000 internal HP. Its GNF1 and GNF2 mounts are approximately (0.486, 1.656, 1.136) and (−0.605, 1.658, 1.136) m. The muzzle uses the existing SBX mount and barrel calculation with extra clearance for the fixed collision box. Owner IDs use the high bit plus the placement index. A lethal hit disables the gun, removes its order and collider, emits a single destruction event and lets the retail thread retire via isDead. Hidden guns retain static cover.

The exact retail muzzle transform, random sequence and per-slot eligibility remain unverified. Open82 uses independent deterministic random streams, linear lead with the first mounted weapon, a vehicle target height of 0.9 m and the standard slot cooldowns. In-flight rounds persist after shutdown.

## Script progression

- **t09 victory.** The test enters each guard group, records two bridge guard deaths, breaks Bridge11, records two tunnel guard deaths and breaks support1 and support2. The support threads increment the shared count at PC 6559. PCs 4963–4989 require more than one support and two guards. PC 5123 reveals objective 4. After four more guard deaths, both PTower and PTower2 must fall at PCs 5129–5137. The 40-decisecond timer and radio sequence lead to successAll at 5211. Completed objectives are 1, 2 and 4.
- **t09 failure.** The 700-decisecond timer at PC 5735 releases the convoy. Failure depends on a crossing. The test advances the clock and moves Creep3 through the four CrossPath1 points with the bridge intact. Repeated route orders retain the current waypoint. Only the last point satisfies isArrived. Medium difficulty takes PCs 5857–5862 to the failure sequence at 4931. getDifficulty now writes the selected skill to the output cell as at `0x1000df97–0x1000dfca`.
- **t14 escort.** The user enters the 160 m navigation trigger at PC 4220. The test releases the skip key so PC 2699 cannot skip phase 5. Skye and the leader receive the shotC5path route, and both goons follow the leader. PC 5212 advances to phase 6. Skye hides, the leader attacks, and PCs 5264–5312 deploy the user, leader and goons at X offsets 20, 30, 40 and 50 m from phase6teleport. The test activates t21, observes laser fire and destroys the tower through to success at PC 5703.
- **Teleport fix.** Both handlers at `0x1000c2ef` and `0x1000c3a8` pass a path to `0x10010830`. The helper uses the first point, adds 2 m vertically, converts arguments five and six from centimetres to world X/Z metres and converts negated hundredths of degrees to yaw. It forwards speed at `0x10010905–0x1001091a`. Open82 also floors the destination above terrain and resets airborne height and wake history.

Mission tests run the original threads with controlled positions, combat outcomes and clock advancement. They verify orders and transitions, without asserting that autonomous driving can negotiate every bend.

## Wakes and roof impacts

The global at `0x102edd18` receives the settings object at `0x100f0970`. Its +0x188 float defaults to 1.0 at `0x100f05fa`. Particle loops at `0x100c9806`, `0x100c9861` and `0x100c98b7` scale counts by 350, 300 and 650 respectively, adding 150, 100 and 150. This supports interpreting the value as particle detail. The exact menu binding remains unconfirmed.

The wheel reads the tire base at `0x100cb439`, sets wet at `0x100cb4ef`, and tests detail strictly above 0.01 at `0x100cb4f6–0x100cb519` (constant `0x10230004`). Squared displacement must exceed 4 at `0x100cb52c–0x100cb5cc`. The origin advances after emission at `0x100cb69f`. The new world setting gates wake emission alone. Detail 0 and 0.01 preserve wet state and the previous reference. At 0.0101 the pending 3 m displacement emits once.

The fatal drop check at `0x100630d8` uses strictly more than 30 m. At `0x10063144–0x100631eb`, closing speed c along the chosen contact normal contributes 5 × c × (c − 20) above 20 m/s. At `0x100631f1–0x1006322c`, a negative body-up dot contact normal adds 5 × s × (s − 10) above 10 m/s. The speed s comes from rigid-body +0x3c at `0x1006290a`, written after the vector magnitude calculation at `0x10100d8b–0x10100d96`.

The discrepancy was the additional suspension roll. `0x10063293–0x100632f8` requires damage above 3,000 **and** the wheel flag at ebp−0x78. Body contact has a separate flag at ebp−0x3c. A roof-only impact now skips this roll. On a flat bed a 40 m/s upright strike costs 4,000 armor and an inverted strike costs 10,000. An inverted (12, −16, 0) m/s impact costs 1,000. Continued roof contact does not repeat the charge.

## Verification

All three Wave 61 tests passed, including both retail mission tests with local game data. The landing and wake test uses a synthetic wet tile so it can run without the archive. All 80 simulation library tests passed. Simulation Clippy passed for all targets with warnings denied, as did formatting and whitespace checks. Workspace and WASM builds are outside this audit.

## Five priorities for Wave 62

1. Compare retail BUNK muzzle poses, per-slot fire eligibility, lead and burst timing against moving vehicle and pedestrian targets.
2. Drive the t09 convoy and t14 escort under live AI and verify formation offsets, bridge traversal and gate timing.
3. Trace the particle-detail setting to its configuration control and verify wake suppression in the renderer.
4. Capture synchronized upright, inverted and rolling landings to compare contact normals, damage and suspension rolls.
5. Verify bridge and emplacement destruction, late joins and rematch collision state over a live connection.
