# Wave 60A — Bridge replication, demolition missions and water

## Replicated destruction

The world associates meshes with MSA placement IDs. A single placement can own a static mesh and a moving leaf. Remote replay, script destruction, weapon damage and breakaway impacts now share the same break transition. It zeros HP, records the first impact velocity and disables the structure's meshes. Gate animation checks the broken state before reactivating a collider. A repeated or unknown ID emits no event. A fresh arena constructs new, active colliders.

`wave60_remote_prop_break_removes_bridge_deck_support_once` samples a real Bridge11 floor triangle on t09. After remote replay the ground falls by more than a metre, only that placement loses collision and exactly one `PropBroken` survives duplicate and invalid IDs. Reloading the arena restores the original deck height and every mesh. This exercises the simulation entry point shared by live and late-join updates. It does not test transport or client rendering.

## Script evidence and progression

The tests use the installed retail `i82.zfs` and the audit uses the local unpacked DLL and disassembly. The mission test runs all original threads at 80 Hz with the keypress skip, controlled player positions, guard deaths and structure damage. It advances the VM independently of vehicle combat.

- **t09.** PC 4547 reveals objective 1. The four span branches at 4553, 4592, 4631 and 4670 also require two guard deaths. The threads at 5568 use the MSA driver IDs PointCreep1 and PointCreep2, distinct from their car names. The simulation now resolves both aliases. A stationary actor with no movement order no longer passes `isArrived` and falsely reports a crossing. After Bridge11 falls, PC 4584 completes objective 1 and PC 4954 reveals objective 2. The test checks the beacon moving from the bridge to support1 and then support2. Threads at 6554 count broken supports.
- **Objective scope.** The DLL dispatcher at `0x1000bd31` forwards the index to `0x1014d1a0`. The separate `successAll` handler begins at `0x1000bdbc`. Open82 completes one objective on `success(index)` and ends the mission on `successAll`. Completion removes the associated beacon. Terminal results clear active objectives and prevent later threads from restoring a target or emitting another result.
- **Beacon policy.** OBX provides descriptions without a target handle. Open82 explicitly binds t09 objectives 1, 2 and 4 to the ordered span, support and power tower groups, and t14 objective 1 to the tower. It selects the first intact target. For other objectives, only the revealing thread can set a proximity beacon. This is a navigation aid inferred from the scripts.
- **t14.** The 41 BUNK placements bind through Driver_ID t01–t41. They retain their static world collision and stay out of the driving roster. At PC 4234, `hpLesser(tower, 1, 30)` needs the tower's HP. The DLL at `0x10011048–0x10011075` compares integer percent against argument three. The VM now reads the matching breakable. The alternative route through PC 4246 uses `isDead(tower)`.
- **Range and shutdown.** The 6372 threads wait for their assigned phase, enter at 200 m and disengage beyond 210 m. PCs 6387–6414 set rate, speed and skill to 2, offset to zero and artillery on. The DLL checks BUNK at `0x1000d6a2–0x1000d986`. Rate, speed and skill use the 0.2 multiplier at `0x1022b574` and offsets use 0.01 at `0x1022b558`. The test checks 0.4 for each scalar. The BUNK guard branch at `0x1000a54f` resolves an actor, so PC 6448 tracks the player even though path 0 also exists.
- **Hide.** The DLL at `0x1000a49f` queues order 0x1d. PCs 6422 and 6451 repeat it while out of range or after tower loss. Open82 treats it as inactivity for the current script tick, drops guard orders and disables the gun. Hidden vehicles remain queryable by the script while excluded from driving, radar, targeting, contact and weapon hits. The test covers distances 220, 199, 205, 211 and 180 m, tower loss at PC 6443, shutdown, success at PC 5703 and a separate player-death failure at PC 2809. Rendering and live bunker projectile generation remain outside this simulation change.

## Shoreline and drops

The wake comparison measures **distance since the previous wake**. The DLL copies the tire base from wheel +0x218 at `0x100cb439`, tests wet tile bit 0x800 and water height, then checks a separate global value at +0x188 against 0.01. At `0x100cb52c–0x100cb5cc` it subtracts wheel +0x1bc, squares all three components and requires a sum strictly greater than 4.0. The effect call at `0x100cb610` precedes the reference update at `0x100cb69f`. No division by elapsed time occurs. Open82 exposes one-tick wheel wake points on the water plane and initializes reference positions on the first physics sample. The global effect gate remains unidentified and is assumed enabled.

`wave60_shoreline_crossing_and_wake_threshold` checks displacements of 1.99, 2.00, 2.01 and 2.02 m from the initial position. Only 2.01 emits, as that emission advances the reference. A reset clears the history. The continuous run starts at XZ (640, 1971) on t09 with 10 m/s forward speed and 60% throttle. It crosses the unchanged 0.50 m plane, reaches the zero-height bed and exits past Z 2012. Observed wet transitions occurred near Z 1974.93 and 2008.76 with 57 per-wheel wake points and no intermediate dry ticks.

At `0x100630d8` the fatal branch compares peak height minus current height against 30 m. At `0x10063144–0x100631df` the upright impact term uses closing speed along the normal and adds `5 × speed × (speed − 20)` above 20 m/s. The existing bottom-out path already uses these thresholds. On the t09 bed at XZ (1616, 2000) the 1 m drop caused no damage, the 20 m drop cost about 970 armor and the 31 m drop destroyed the car. These are Open82 observations against static DLL evidence. A synchronized retail physics trace remains outstanding.

## Five priorities for Wave 61

1. Trace BUNK fire scheduling, muzzle transforms, skill dispersion and shell impacts from the active t14 orders. Include damage to individual emplacements.
2. Drive the remaining t09 support and power tower phases through final success and timeout. Verify the phase-six t14 battery and escort route.
3. Connect the hidden flag and wheel wake points to client rendering and verify audio timing. Identify the DLL's global wake gate.
4. Capture comparable retail shore and drop traces, including normal speed, suspension travel, bottom-out damage and inverted landings.
5. Exercise bridge loss over a live connection, delayed Welcome replay, duplicates and rematch. Compare deck support and visual state on each peer.

## Verification

With local game data, all three Wave 60 tests and all 77 simulation library tests passed. Clippy passed for all simulation targets with warnings denied. Workspace and WASM builds are handled separately.
