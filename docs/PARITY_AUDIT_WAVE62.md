# Wave 62A — Live Trip routes, bunker targeting and rolling impacts

The traces below use the local retail simulation DLL, the installed archive and the Open82 simulation at 80 Hz. DLL addresses are virtual addresses. Script PCs are zero-based instruction indices. Times and formation measurements are from Open82. No synchronized retail gameplay capture was available.

## Convoy and escort

**t09.** In the initial live run, team-zero convoy drivers selected one another as free-for-all targets. Creep7 and Creep5 fired slugs on the approach. Bridge14 broke at 82.19 s and Bridge13 at 84.31 s. The convoy turned back or fell through the missing deck. No player shot was required. Trip drivers now wait for their first order. Sit, path and follow orders suppress opportunistic fire, including droppers. Attack uses the named target.

The retail timer stores deciseconds. At `0x1000bd00–0x1000bd2a`, `0x1000c56f–0x1000c5a5` and `0x1000c640–0x1000c676` the clock is multiplied by 10, biased by 0.5 and converted with the double at `0x10274c88` (1.5 × 2⁵²). The signed comparisons test start plus limit strictly above or below the converted clock. Using an inclusive expiry with unadjusted rounding let the convoy start at 69.95 s. The corrected run started at 70.10 s.

At PC 5735 the limit is 700. Medium difficulty selects `exactPath` at 5892 with CrossPath1 and speed 24. The DLL stores the third argument of `goto` and `exactPath` at controller +0x84 and the path at +0x90 (`0x1000a655–0x1000a6bb`, `0x1000a71d–0x1000a783`). Open82 treats positive values as desired m/s and limits throttle and boost while retaining corner braking and recovery. Repeated orders preserve the waypoint index.

All five drivers Creep3 through Creep7 traversed the intact deck at heights between 26 and 28 m over Z 1970–2070. Creep3 reached the fourth point at 87.91 s. PCs 5857–5862 and the radio sequence produced mission failure at 91.12 s. Four cars reached all four points and the fifth had passed three when the mission ended. No vehicle positions or timers were advanced by the test.

**t14.** The fixture changes only the initial user spawn to (2603.31, 27, 3100), outside the 160 m trigger at PC 4220. The driving controller steers the player into it. No skip input is held during phase five. Every relocation thereafter comes from the retail script. The test covers the escort segment, excluding the long player approach from the chapter start.

- PCs 4816–4864 stage the cars at shotC5teleport. Skye and leader take shotC5path at speed 25. The previous unrestricted cruise took the leader over the rough approach at about 31 m/s and left it overturned. The new run reached the first bend before phase six.
- The goons' `follow` at PC 6352 supplies signed pairs (−5, −7) and (+5, −7). The DLL converts arguments five and six directly to floats at `0x1000d2a1–0x1000d2ef`. Argument three goes through object lookup at `0x1000d293`. Open82 rotates the offsets by leader yaw, looks 0.65 s ahead and adjusts speed by 0.8 times the longitudinal gap. These controller gains are implementation choices.
- The escort began at 16.11 s. Both goons were within 3 m of their assigned slots with the leader above 18 m/s for 1,062 ticks total (13.28 s). Skye switched to shotC8skyePath and advanced there. The radio gate at PCs 5207–5212 moves the script to phase six before the full five-point shotC5path can run. At 38.01 s the leader was attacking from its scripted +30 m deployment and Skye was hidden. The test respects this transition. It does not claim a complete five-point traversal.

## BUNK acquisition and firing

| Retail evidence | Interpretation |
| --- | --- |
| `0x1000a54f–0x1000a57b`, t14 PCs 6414, 6428, 6439, 6443, 6448 | Guard passes an object handle. The thread retains it through 210 m, checks gun and tower deaths and reissues guard. |
| `0x1004f3fc–0x1004f4ad` | The AI branch checks target +0x560, rejects flag 0x20000000 and requires horizontal distance squared below 40,000. |
| `0x1004f4f6–0x1004f5c8` | Up to six mounted slots. A repeated nonnegative group at +0x220 can reuse the previous result. Otherwise the weapon's virtual +0xb4 receives target, rate, skill and a flag. Successful slots call `0x101cb940`. |
| `0x1004f5cd–0x1004f83a`, `0x100505b9–0x100507a7` | Separate slot branches also honor burst flag +0x564. The AI predicate alone cannot establish the exact retail firing sequence. |
| `0x1004c3f4`, `0x1004fc59`, `0x1004fd5d–0x1004ff28` | Prediction +0x544 defaults on. The controller selects the weapon index at rack +0x70, divides 3D distance by its +0x168 speed and calls `0x10081c30` before applying target-frame offsets. The predictor can return the current position at `0x10081c9f` or use motion including rotation. |
| `0x101a405a–0x101a4081`, `0x101a54f0–0x101a5657` | Cutting laser vtable 0x10233528. Its acquisition test raises the target by 0.6 m and compares squared distance with 22,500 (150 m). The glaser WDF beam itself has 500 m reach. |
| `0x101ab22a–0x101ab251`, `0x101abe10–0x101ac14e` | Flame vtable 0x102337f8. Its predicate uses relative motion, a squared radius of 25 and roots within one second. The gflthro WDF specifies 12 m/s and 10 m. The previous generic loader floors changed these to 25 and 30. |
| `0x101beb18–0x101beb69`, `0x101bf494–0x101bf504`, `0x101c3510–0x101c35df` | LMG type 1 and Fire-Rite type 4 reach `0x101c2d80` directly or through `0x101c2970`. This routine uses projectile velocity and relative motion at `0x101c2fe0–0x101c30eb`. WDF speeds are 150 and 125 m/s and ranges are 300 and 500 m. |

Open82 resolves the guarded body on every tick. The user handle follows the player through a real vehicle exit, using pedestrian velocity, yaw and the 0.95 m collision center. Cars use their rotation, velocity and 0.9 m center. The first eligible loaded slot guides shared slew. Each projectile uses its cleared muzzle and preserves shared aiming error while matching the target's transverse velocity. Hitscan has zero flight time. Cooldowns and laser recharge are shared with vehicle weapons.

The moving-target test sets skill to 1 after activation to isolate lead from intentional random error. After slew settles, the closest-approach miss against constant velocity was below 0.01 m for both vehicle rounds and the running pedestrian. The measured flight times were about 0.52 s for a slug, 0.63 s for a rocket and 0.52 s for the pedestrian slug. This measures launch geometry. Terrain, steering and random aim can still cause misses in play.

At 160 m t21 withheld fire. At 140 and 11 m only the laser fired. At 9 m both flame slots joined it. Two lethal hit submissions produced one destruction and removed the collider. Two subsequent out-of-range and in-range cycles left the gun disabled with no guard or new shots.

The six-slot cap, WDF ranges, laser acquisition radius, ammo and cooldown are enforced throughout bursts. Using the pivot for laser distance, individual constant-velocity intercepts and deterministic aim noise are Open82 approximations. The full per-weapon stochastic predicates, flame swept-volume timing, grouped decisions and the interaction with the separate burst path remain unverified.

## Landing contacts

The DLL accepts either a wheel or body contact at `0x100630a5–0x100630bd`. The wheel flag is set on positive excess travel at `0x10062998–0x100629ba`. The 30 m fatal drop comparison at `0x100630d8` is strict. The contact latch at `0x10063134` skips repeat charges and is set at `0x10063616`.

For closing speed c = −velocity · normal above 20, damage is 5c(c − 20). When body up · normal is negative, speed s above 10 adds 5s(s − 10) (`0x10063144–0x1006322c`). At `0x10063293–0x100632f8` only a wheel strike over 3,000 damage can add suspension damage. The comparison uses a random remainder modulo 100 against the rounded integer (damage − 3000) × 0.015. Open82 now uses that integer comparison with its deterministic hash.

The synthetic contact fixture verifies both ±90° rolling strikes and an upright strike at 56 m/s cost 10,080 each. Only the upright case adds 0.25 suspension damage. A 40 m/s roof strike costs 10,000. A sliding roof stays above the 10 m/s threshold for five subsequent contact ticks without another charge. On a 3:4 grade the normal (−0.6, 0.8, 0) gives 35 m/s closing for velocity (25, −25, 0). Both sides take 2,625 and only the negative-dot side adds the speed term. Falls of 30 and 30.01 m exercise the fatal boundary.

## Remaining Trip scripts

The survey counted opcode 13 sites in each retail instruction stream and compared their command names with the VM handlers. PCs below identify chapter-specific sites. Shared helper calls can be unreachable, so static counts alone do not prove a progression blocker.

| Chapter | Missing or stubbed behavior and example PCs |
| --- | --- |
| t03 | timeToPoint 5543, 5580, 6058, 6078, 6098. objFrom 6127. enterVehicle 7054. |
| t04 | setCarjack 4148 and evade 5116. |
| t05 | Sixteen additional exitVehicle calls from 4912 to 7042 and six setCarjack calls from 6827 to 7018. |
| t06 | exitVehicle 5981–6045, enterVehicle 6142, setId 6278, evade 6350. |
| t07 | isLit 5480, 6002 and 6013, setLights 6025 and 6245. |
| t08 | getVehicle 7466, setId 7476–7492, isLit 7508 and 7519, setLights 7531. |
| t11 | Seven setId calls at 4829–4877. getVehicle 6599, nearestUsableVehicle 6611 and enterVehicle 6668. |
| t12 | setCarjack 5981 and setSiren 6542. |
| t16 | setCarjack 6653 and setLights 7459, 7486. |
| t17 | setCarjack 4799 and 4876. |
| t21 | setLARS 5456 and fireLARS 5480, 5686, 5708, 5730, 5936, 5956, 5976. |
| t23 | getVehicle 5863, 6030, 6083. 76 objFrom sites from 7547 to 8506. setSiren 8590 and 8604. |
| t24 | setLights 4149 and 4154, setCarjack 5357. |
| t25 | exactPathTarget 4724, 4740, 4756, 4772, 4788 and 4804. |

## Five Wave 63 priorities

1. Implement actor and vehicle ownership transitions, including getVehicle, nearestUsableVehicle, exitVehicle, enterVehicle and setCarjack. Exercise t11's explicit replacement sequence and t05's repeated dismounts.
2. Trace setId and objFrom handle semantics in the dispatcher and test round trips in t08, t11 and t23 before relying on those identities for target selection.
3. Wire t21's setLARS and seven fireLARS calls to the existing orbital weapon simulation. Verify targeting, warning and impact timing.
4. Carry exactPathTarget's target through the path controller for t25. Check timeToPoint in t03 and evade in t04 and t06 against live movement.
5. Implement setLights and isLit as observable state and test both branches in t07 and t08. Include setSiren for t12 and t23.

## Verification

All three Wave 62 tests ran locally with retail assets available. The full simulation library suite passed all 83 tests. Clippy passed for all simulation targets with warnings denied. Workspace and WASM builds are outside Wave 62A.
