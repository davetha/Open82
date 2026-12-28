# Wave 102A simulation audit

The reported **−15.855 µm** corner was outside the finite roof. At that solve the same car had **499.964 µm** of covered clearance. The equal-slack experiments did not justify a production projection change. A pedestrian wedged beside a fixed face now has a bounded escape from a sweeping leaf. Mode 5 compares a signed packed score before testing its nine lap bits. A retail session load constructs an empty status pool before reading the saved actors.

All DLL addresses below are virtual addresses in the supplied `.game-data/re/i82sim.unpacked.dll`, SHA-256 `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5`. The retail evidence is static. All measured executions used the Rust port in remote Docker.

## Opposite headings and the finite taper

[The compression test](../crates/i82-sim/src/mission/wave82.rs) uses the [Wave 101](PARITY_AUDIT_WAVE101.md) two seeds, mirrors, traversal orders, 27.7:1 row, 0.25 mm slack and 8 m panel. Each new block consumes eight seeded indices followed by 0 through 7 as needed. FirstSeen takes each index once in encounter order. Adjacent also emits the opposite yaw (`f ^ 1`) immediately and marks both used. Each schedule has 1,280 occurrences of every frame, including settling at frame zero.

The oracle checks every top corner against the infinite plane and clips the four top edges to local Z = ±4 m for the covered minimum. The covered points must also lie in X = [−2, 24] m. Only the two new schedules allow negative plane values at overhanging corners. The negative count is car-frames with a negative corner, and the frame and car identify the lowest plane value. Displacement is signed final car 8 travel excluding settling. Gaps are minima across the entire 10,240 solves per row.

| Schedule | Placement | Car 8 mm | Negative | Frame, car | Plane µm | Covered µm | SAT µm |
| --- | --- | ---: | ---: | --- | ---: | ---: | ---: |
| Adjacent | Banked | 688.901 | 3,145 | 8057, 7 | −15564.442 | 498.891 | 0.076077 |
| Adjacent | Banked mirror | 495.069 | 1,677 | 9131, 6 | −2592.325 | 499.010 | 0.087859 |
| Adjacent | Pitched | −114.608 | 144 | 10193, 5 | −286.460 | 499.010 | 0.055912 |
| Adjacent | Pitched mirror | 34.877 | 0 | 213, 8 | 499.129 | 499.129 | 0.061963 |
| FirstSeen | Banked | 1138.644 | 0 | 8964, 7 | 499.010 | 499.010 | 0.070775 |
| FirstSeen | Banked mirror | 1106.584 | 2,430 | 9069, 6 | −5541.086 | 499.249 | 0.056460 |
| FirstSeen | Pitched | −314.224 | 0 | 549, 6 | 499.010 | 499.010 | 0.054622 |
| FirstSeen | Pitched mirror | −400.787 | 0 | 2077, 8 | 499.010 | 499.010 | 0.062331 |

The first negative Adjacent reading was frame 3,871, car 7. FirstSeen banked mirror reproduced **431.180 µm** at the 5,120 cut, with 499.249 µm covered. Its first negative plane reading was frame 5,270, car 6, at −28.491 µm versus 500.679 µm covered. Across the extra 81,920 solves there were 737,280 adjacent SAT checks and 5,406,720 unordered pair probes with zero repeat contacts.

**Scope of the new controls.** Adjacent banked exceeded the historical 1,550 and 3,100 mm peak budgets at the last two cuts. The solver-only peaks were 1,876.543 and 4,017.338 mm. Including input rounding they were 1,856.531 and 3,984.741 mm. The new Adjacent test uses 1,900 and 4,050 mm at those two cuts. For both new schedules the center must remain inside the finite panel in Z, replacing the narrower half-vehicle-length test for these runs only. Both keep all travel path bounds and the 490 µm covered minimum. The original, wide and balanced tests retain every historical bound. These new overhang cases establish finite clearance even when the old travel controls would fail.

### Two disposable projection trials

Both trials keep the existing major search reach, outward minor rounding, sideways cap and original first acceptable candidate as a reference. After acceptance they inspect remaining candidates for a shorter distance to the unrounded f64 target. The production [project_supported](../crates/i82-sim/src/vehicle.rs) remains unchanged.

* **Equal projected displacement.** Require exact equality of the f64 dot products of the two stored displacements with the same normal, with both meeting the outward depth. The four long-schedule tests passed in 54.48 s. There were zero exact ties in these runs.
* **Existing near-equality tolerance.** Allow an excess difference up to 0.001 minor spacing, equivalent to that distance times the absolute minor normal component in projection. **19 of 20** historical tests passed in 365.36 s. Wave 91 exceeded its 37 mm peak limit at **37.777766 mm** with path 66.556466 mm. The 256-cycle row had 1.820555 µm minimum SAT gap, 28.952267 mm solver peak and 8.825499 mm input peak. The original and balanced banked car 8 offsets remained 2,411.625 and 433.428 mm. This trial changes the search cost without solving the drift and breaks a ratio guard.

The exact comparison over the 20 historical tests produced **18 passes and 2 failures** in 526.45 s. It visited 525,048 equal alternatives and replaced the current candidate 14,474 times before the failed tests stopped. These counts include intermediate choices. Both failures used seed 90 at 4:1. Isolated repeats failed in 13.06 and 16.11 s. Counting completed 256-frame records within this seed and ratio identified runs 41 and 161. Both use the second offset, first slack and forward traversal first, with Z major then X major respectively. A disposable unmodified-projection control replayed that ratio in 13.22 s.

| Case | Solver peak mm, original → trial | Combined peak mm, original → trial | Peak limit mm | Solver path mm, original → trial | Minimum SAT µm, original → trial |
| --- | ---: | ---: | ---: | ---: | ---: |
| Wave 90 | 26.821813 → 65.073281 | 29.428773 → 67.680241 | 40 | 107.945025 → 81.772922 | 4.712922 → 4.712747 |
| Wave 91 | 9.176758 → 43.756917 | 7.845696 → 41.271321 | 37 | 90.240711 → 61.759354 | 1.820555 → 1.820555 |

A synthetic 2:1 normal at (2050, 0, 2050) confirms that a local improvement is possible. At requested depth 0.45 major spacings divided by the major normal component, the choice changed from (0, 2) to (1, 0) grid steps in X and Z. Outward depth slack stayed **95.535113 µm**, while target error fell from 447.059084 to 145.078911 µm. The 4:1 regressions show why minimizing one projection's error is insufficient.

## Seven chords at the tight rear wall

[The dual-static test](../crates/i82-sim/src/mission/wave78.rs) keeps the 200 mm tip offset, 520 mm face and −582 mm rear at (2048, 12, 2048). Both rotation signs use the same seven opening poses as Wave 101. The independent path starts at the stored origin, targets (+20.5, −0.37) mm on the first chord, then Z = −31.98 mm. It keeps the negative-sign second target X = 121.25 mm and otherwise follows the opening center at that Z, X = x + Z tan(signed angle). Each target is rounded to world f32 before becoming the next start.

The fixed minimum uses both chord ends, the closest approach to the tip and the tip-to-face switch. The rear minimum is at an end. Each moving column is a continuous lower bound for linearly interpolated segment endpoints. From the least of 1,025 samples subtract (walker travel + largest endpoint travel) / 2,048. All distances below are mm. The moving columns describe the solver and the independent path respectively.

| Chord | Negative solver | Negative path | Positive solver | Positive path |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 550.413 | 550.413 | 550.429 | 550.429 |
| 2 | 504.965 | 519.814 | 507.719 | 519.691 |
| 3 | 505.008 | 519.829 | 507.763 | 519.746 |
| 4 | 475.529 | 519.829 | 519.818 | 519.772 |
| 5 | 475.486 | 519.831 | 519.780 | 519.770 |
| 6 | 519.785 | 519.792 | 519.765 | 519.731 |
| 7 | 550.529 | 599.706 | 550.522 | 599.805 |

The negative solver's second endpoint reproduces 505.093 mm, then the fourth ends at 475.586 mm. Across both signs the solver retained at least 550.455 mm at the corner and 550.537 mm at the rear. The independent path retained 550.236 and 550.049 mm respectively, inside the solver's 439.453 µm fixed detection margin. The opening narrows to 1,040 mm, so two 550 mm moving clearances are impossible there. The path certifies the weaker 518.5 mm moving guard through the crush and release, with 550 mm on each fixed wall throughout. It is a feasibility witness, with no optimality claim. The solver still gives up more moving clearance than necessary in this configuration. The new test bounds the measured shortfall separately and keeps the original −591 mm guards unchanged.

### Stationary fallback crossed by a leaf

At (258, 12, 258) the fixed Z face is 550.018 mm from the start. One spacing is 1/32768 m. A translating leaf starts 600 mm away, with normal proportional to (slope, 0, −1). Its final distance is set to the radius minus 5, 10, 20 or 40 nominal spacings. In the original probe the fallback returned zero travel for both tested positive slopes and the mirrored 0.0055 slope. The stationary circle intersects the incoming leaf despite clearing the fixed face.

[The fallback](../crates/i82-sim/src/pedestrian.rs) now intersects the nearby fixed tangent through the stored start with all moving half-planes. It uses the nearest feasible point within half a radius. [The fixed-wall check](../crates/i82-sim/src/world.rs) requires separation over the entire rounded chord for every nearby fixed triangle and conservatively declines the slide near solid boxes. An obstructed start retains the Wave 101 escape rule. An empty tangent interval still cannot guarantee moving clearance.

| Absolute slope | Nominal inward spacings | Stationary leaf mm | Slide magnitude mm | Final leaf mm |
| ---: | ---: | ---: | ---: | ---: |
| 0.00550 | 5 | 549.844 | 36.346 | 550.043 |
| 0.00550 | 10 | 549.691 | 64.117 | 550.043 |
| 0.00550 | 20 | 549.386 | 119.690 | 550.043 |
| 0.00550 | 40 | 548.775 | 230.804 | 550.043 |
| 0.00775 | 5 | 549.852 | 24.689 | 550.043 |
| 0.00775 | 10 | 549.699 | 44.373 | 550.043 |
| 0.00775 | 20 | 549.394 | 83.740 | 550.043 |
| 0.00775 | 40 | 548.783 | 162.506 | 550.043 |

All 16 signed cases passed in four to six passes. Both moving endpoints and the walker interpolate linearly. The test projects their relative positions on one fixed unit axis at both ends, which bounds the full chord. These leaves cross the stationary circle boundary, without crossing its center. The older eight-pass exhaustion, oversized correction and already-obstructed start controls still pass.

## Retail scores and clocks

### What Mode 5 measures

The match object copies settings +4 to +0x50 at 0x10041b95..0x10041bc2. The mode-specific update at 0x10041635..0x10041667 checks for 5, adds argument two to record +0x30, and only for a +1 increment copies the float at argument one to +0x38 and adds it to +0x34. The getters at 0x10043030, 0x100430c0 and 0x10043160 require mode 5 and return the first integer, second float and third float respectively from the 12-byte copy at 0x10041819..0x1004182f. This is consistent with laps, accumulated completed-lap time and last lap time. No direct call to the update at 0x10041620 was found. The actual retail checkpoint trigger and whether a given arena enables this path remain unconfirmed.

At 0x100443e1 the selector fetches the record and at 0x1004455f scores it. The sixth jump-table entry at 0x10043ebe targets 0x10043e61. It computes

```text
score = i32_wrapping(((count + 1) << 22) - trunc(total_seconds * 100))
progress = (score & 0x7fffffff) >> 22
```

The float at 0x1022cad8 is 100.0. The conversion helper changes the x87 rounding control to truncation, converts to a signed 64-bit integer and restores the control word at 0x1020edd6..0x1020edec. The subtraction uses the low 32 bits in EAX at 0x10043e7d. The inverse display computation at 0x10044874..0x100448a7 adds one to the nine-bit field, shifts, subtracts the score and divides by 100. For positive elapsed hundredths below 2²² the high field normally matches completed laps. Zero hundredths, borrowing across a field boundary and sign wrapping make a raw lap comparison unsafe. Only 0 through 511 fit the decoded field.

The signed best starts at 0x80000001 at 0x10044236. With teams the Mode 5 comparison at 0x10044647..0x10044681 keeps each team's maximum. Other modes sum at 0x10044580..0x10044598. For an individual, the score becomes the candidate directly at 0x10044683. At 0x10044689..0x1004469d a lower signed score is skipped. At 0x100446a3..0x100446b1 the masked field must meet the limit. The best has already been updated when 0x100446b3..0x100446f4 tests equality and the prior winner. Thus a second qualifying leader in a non-team race sets the tie bit even when strictly faster. The record pointer is replaced at 0x10044718..0x10044721. Timeout at 0x100444c3..0x1004451b tests equality against the **previous** best.

[The port](../crates/i82-sim/src/modes.rs) accumulates f32 completed-lap times per vehicle in RaceState, uses a wider multiply before truncation and stores the packed score separately from the lap count. It scans results in row order after advancing all racers. The port exposes team configuration for Kill Fest only. It does not introduce a retail team Race lobby. The [replay](../crates/i82-sim/src/mission/wave78.rs) uses 1.125 s then 2.375 s, producing 8,388,496 then 12,582,562. A lower signed score with bit 31 set and four decoded laps loses to a positive leader one unit below the three-lap threshold. Two equal qualifiers draw. Scores 12,582,912 then 12,582,913 draw on condition, reverse order wins for Faster, and the first order wins for Faster on timeout.

### Condition settings

0x10041fe9..0x10042006 returns zero when settings +0x198 is clear. Otherwise 0x10042008..0x1004201c uses the signed dword at [[0x102edd18]+0x1b0]+0x10. 0x10044260..0x10044275 clamps nonpositive values to zero. 0x10044547 skips the condition branch for zero. The ordinary comparison at 0x100445d4..0x100445d7 is signed ≥. The two tables at 0x10042058 and 0x10043eaa give these cases.

| Index | Limit target | Score target | Interpretation |
| ---: | --- | --- | --- |
| 0 | 0x10042038 | 0x10043e4d | Scored, integer goal × 800, truncated float cash |
| 1 | 0x10042043 | 0x10043e59 | Kill Fest, raw goal, second dword |
| 2 | 0x10042048 | 0x10043e83 | Hot Potato, raw goal, wins minus losses |
| 3 | 0x1004204d | 0x10043e95 | Capture the Trout, raw goal, first dword |
| 4 | 0x10042052 | 0x10043e9c | Zero for both |
| 5 | 0x10042043 | 0x10043e61 | Race, raw goal, packed count and time |

The port applies this scaling to configured match options. Scored with a setting of 2 stayed open at 1,599 and finished at 1,600. Hot Potato finished at +2 with limit 2. A sixth catch with limits 0, 6 and 7 yielded open, closed and open. Race and trout no longer impose unconditional three-lap and five-catch wins. [Session options](../crates/i82-sim/src/lib.rs) also clear an earlier positive race goal on reset to zero. Directly setting a positive RaceState total still works. This does not reconstruct the retail multiplayer settings object, ordinary kill accounting or every network and team ranking rule.

### Match selection and delayed exit

Settings +0x18 is added to current time at 0x1004398c..0x1004399b. A positive deadline is expired strictly after equality at 0x100442fe..0x1004437f. 0x100443ef..0x1004441f then takes the timeout branch before the condition test. Selection at 0x100439a4 leads to 0x10043c23. The independent local-record branch at 0x1003d54c..0x1003d5ca passes zero flags. Slot +0x70 at 0x1003c98a..0x1003c99d registers 0x1003f040. The callback passes string 0x7b and two zero flags at 0x1003f04a..0x1003f05f, then calls 0x1003db10. That routine iterates the list at +0x34 and ends with 0x1002cf40 at 0x1003db8e. These instructions do not identify the external event.

0x100d86de..0x100d86e5 rejects repeats. 0x100d86ed..0x100d8700 stores the latch at +0x40 and two flag bytes. 0x100d8768..0x100d87b5 computes now from signed [0x1037e5ac] × double [0x1037e5b0] when the step is nonzero, else unsigned [0x1037e5a4] × 0.001. It adds the 20.0 double at 0x10230188 and writes +0x48. The test at 0x100d97b3..0x100d9829 repeats that clock selection and requires now > deadline. The dispatch at 0x100d986a uses the Boolean win flag, while 0x100d9881 reports one for a tie.

ModeRuntime latches the local result immediately, stops further mode updates while advancing match time and exposes `match_exit_due()` against the existing simulation match clock. The first result at 3.5 s set a deadline of 23.5 s. At equality it remained pending. One further simulation step made it due, without another result event or deadline change. The time-limit test also stayed open at 1.0 s and closed on the next step. A remote snapshot flag alone supplies no host latch time. There is no new client transition, automatic VM mission result or external callback emulation. The port clock still advances in f32 steps and can accumulate rounding relative to a retail absolute clock.

## Active status on reload

**The successful session setup path replaces the pool.** After allocation at 0x100f09b3 and object construction at 0x100f09e1, 0x100f0a11 installs [0x102ee630]. 0x100f0c43..0x100f0c50 calls 0x100cd5d0 and requires success. The two early jumps over the pool initialization at 0x100cdbb1 and 0x100cdd1b return zero. At 0x100ce65e..0x100ce6b7 the successful initialization allocates 0x1c24 bytes, calls 0x10078cd0 and replaces [0x102be1b0]. The constructor clears active head +0x1c1c at 0x10078d27 and builds the 256-entry free list through +0x1c20 at 0x10078d31..0x10078d9b. Success returns one at 0x100cee04.

0x100f0cd1 resumes at 0x100f0d6a. With +0x198 clear, 0x100f0d97 branches to 0x100f135d. Success from 0x100d7830 reaches 0x100f1457. Nonzero settings +0x204 then selects the save loader at 0x100f1478. This orders the pool reset **before** the actor reads, resolving the earlier uncertainty about retaining the old in-memory list on this path.

| Section | Save | Load | Observed transfer |
| --- | --- | --- | --- |
| Actors and other objects | 0x1008e319, 0x1008e487 | 0x1008edf3, e.g. 0x1008fb23 | Object slots +0x68 and +0x64, then list sentinel written at 0x1008e4aa |
| Pool [0x103bb594] | 0x1008e4b9 → 0x101b7fd0 | 0x100900d7 → 0x101b8040 | Record writer 0x101bab30, reader 0x101babd0 at 0x101b818e |
| Patch pool [0x103a7e0c] | 0x1008e4d8 → 0x101a73f0 | 0x100900f6 → 0x101a7460 | Writer 0x101aa6e0 and reader 0x101aa790 transfer a reference at 0x101aa723 and 0x101aa85d |
| Optional VM | 0x1008e4f0..0x1008e53d | 0x10090127..0x10090191 | Presence byte, then global +0x2e4 at 0x1008e523 → 0x1000eb20 and 0x1009017d → 0x1000f0b0 |

No direct active-list transfer was found in these sections. The direct callers of status application 0x10079620 are 0x100618e7, 0x10185bea and 0x10185ce2. The patch path can create a fresh type 4 entry via 0x10079691..0x100796c1. A new application or an indirect side effect after load is distinct from retaining the old pool. No live retail save was executed.

[VehicleState::reset_retail_burn_status](../crates/i82-sim/src/vehicle.rs) is an explicit import step for a reused live vehicle. It drops the previous timer, multiplier, owner and driver. It leaves wreck timers, separate hazard records and ordinary simulation snapshots alone. With an old 3.25 s burn, multiplier 0.4, owner 9 and source Driver, both fixtures had zero armor loss on the first tick. Away from patches the next tick still lost zero. On a restored patch the first tick installed a fresh seven-second burn from owner 99, followed by 11.25 armor loss on the second. The port has no complete retail save reader. These are controlled port outcomes.

New public fields RaceState.completed_lap_secs and ModeRuntime.match_exit_deadline have Serde defaults. External struct literals must supply them. Legacy snapshots lack a complete history of elapsed lap times, and the wire format has no host exit deadline. No transport format was changed.

## Verification

All Rust commands and test executables ran inside Docker on dave@192.168.1.252 (48 logical CPUs). SHA-256 matched for all seven edited Rust files between the checkout, test workspace and frozen replay copy. Rustfmt with edition 2024 passed. All-target Clippy with warnings denied passed in 6.44 s. The five focused Wave 102 tests passed in 18.37 s. The full suite passed **271 tests, 0 failed, 0 ignored** in 390.01 s. The doc-test target had zero cases.

The native replay passed 14/14 on both i82-builder:latest (18.73 s) and rust:1.97-slim-bookworm (18.01 s). Both reported rustc 1.97.1. The four capture cases passed in 18.41 s and yielded the unchanged 200-file, 7,783,370-byte bundle `a7f51b508c544553fdc47fd966901a06695a515cf4c97986b7aeb0f5c8fd32d2`. The temporary test-only WASM was 9,541,997 bytes, SHA-256 `1f2491f42d48081275c755f131b8464773e873d22854aa1cadb2e6c4a80dd2a1`. Compiling test code as a library in that copy emitted 172 warnings.

An initial comparison straddled the addition of three race-order rows. Its native MISSION streams first differed at line 26, byte 2,053. The following results use a single frozen copy including all three cases. Node 22.14.0 and headless Chrome 159.0.8154.107 ran offline in design-harvester:chrome. Their entire logs matched, **220,112 lines and 57,252,696 bytes**, SHA-256 `5b5e3ad0be11ae93d291767dd6e7c2de4a725bf8eca7b8ee048f9d8dffbbf36b`. Each of the following six streams matched the builder in all three other runtimes in emitted order, **18/18**. The long geometry cases ran natively.

| Stream | Rows | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| TRACE | 109,998 | 39,572,812 | `ea343c34e04fab3513cfed54ef9db26b014a1b4ee03ff9707b75394ababb63b4` |
| PAIR | 109,998 | 17,669,976 | `2c534a72c3b121c7f5c3fa243b0c3752d8d900fcb7c273c8654d802109d5cf8c` |
| MISSION | 32 | 2,342 | `33726e7323a78052b53489ddee4e418636cbd17e9e1f6ef91847486460fb482e` |
| PAIR\|MISSION | 110,030 | 17,672,318 | `0b78a99790a2fa5a88ee5d1f6805ddcd6b5f91629aaeb1abc42415af46749ca9` |
| driver | 1 | 167 | `9449eb0aae4e007c719c4a967bf58ecf26f1fecb60921e533b3cedf94b1b5d74` |
| DAMAGE | 39 | 1,224 | `1d0a61e955569f7844b30349a97d2cb74bbdce3b5af6dcd920a574889bd23689` |

Removing the eight `MISSION limits` and two `DAMAGE reload` rows restores the Wave 101 hashes `fb03fd5df53e8586e400e3625ddaedabf533d2cb6b6cccd5cde5ad8f0b75a4a7` and `dc64b3195b3047b1e7be3d8c8ec06c94c6d28f15758126101a71913e6bbc0b55`. A native JSON probe loaded a legacy Race object with both new fields absent, round-tripped a 3.5 s lap sum and 23.5 s deadline, and verified the exit test at equality and the next f32. A separate live burn survived ordinary Serde, cleared on explicit retail reset and retained a 12 s wreck timer when destroyed.

## Wave 103 priorities

1. Isolate car 7's late Adjacent drift at frame 8,057. Test a projection choice that accounts for the next compression, retaining the exact 4:1 witnesses and every older guard.
2. Narrow the fixed-wall padding only with a continuous fixed-geometry certificate. Target the fourth negative chord at −582 mm, then add rotated fixed faces, blocking boxes and infeasible sweeps to the wedge cases.
3. Trace a live Mode 5 record update and concurrent finishes on a host and client. Compare the absolute clock to accumulated simulation time. Capture the first status tick after loading a burning vehicle both away from and on a patch, including actor references. Repeat stream comparisons on physical ARM64 when available.

## Reproduction

Use Bash from the workspace root. Only the DLL inspection, source transfer and assembly of the remote commands run locally. Start with no w102a directory. The common target, registry and compiler cache are shared.

```bash
set -eo pipefail
dll=.game-data/re/i82sim.unpacked.dll
sha256sum "$dll"
for span in 1003c98a-1003db97 1003f040-1003f072 10041620-10041670 \
  10041810-100418e0 10041b8b-10041bd1 10041fe0-10042058 \
  10043030-100431f8 10043826-10043eaa 10044220-100448b4 1020edd0-1020edf7 \
  100d86d0-100d87f8 100d97b3-100d9889 100f09ac-100f147e \
  100cd5d0-100cee1c 10078cd0-10078da8 10079620-10079890 \
  1008e090-1008e629 1008e640-100901de 1000eb20-1000fc00 \
  101a73f0-101a75d2 101aa6e0-101aa940 101b7fd0-101b81b2 101bab30-101bad00; do
    objdump -d -Mintel --no-show-raw-insn --start-address=0x${span%-*} \
      --stop-address=0x${span#*-} "$dll"
done
objdump -d -Mintel --no-show-raw-insn "$dll" | grep -E \
  '0x102be1b0|0x1c1c\]|call +0x100(41620|79620|797e0|78cd0|8e640|cd5d0|d86d0)'
python3 - <<'PY'
import struct
b=open('.game-data/re/i82sim.unpacked.dll','rb').read()
for i in (0x42058,0x43eaa):
 print(hex(i),[hex(j) for j in struct.unpack_from('<6I',b,i)])
for i in (0x22cad8,0x22caa8,0x2300f8,0x230180,0x230188):
 print(hex(i),struct.unpack_from('<f' if i==0x22cad8 else '<d',b,i))
PY

server=dave@192.168.1.252
dest=/tmp/i82-codex-work/w102a
wave102_container() {
  ssh "$server" "docker run -i --rm -w /work/w102a \
    -v /tmp/i82-codex-work:/work -v /tmp/i82-codex-target:/tmp/i82-codex-target \
    -v /tmp/i82-build/.game-data:/work/.game-data:ro \
    -v /tmp/i82-cargo-cache:/usr/local/cargo/registry \
    -v /tmp/i82-sccache:/root/.cache/sccache \
    -e CARGO_TARGET_DIR=/tmp/i82-codex-target -e RUSTC_WRAPPER=sccache \
    $* bash -e"
}
ssh "$server" "mkdir $dest"
rsync -a Cargo.toml Cargo.lock crates "$server:$dest/"
sha256sum crates/i82-sim/src/{lib,vehicle,modes,pedestrian,world,mission/wave{78,82}}.rs
wave102_container i82-builder:latest <<'BUILD'
ln -s ../.game-data .game-data
cp /usr/bin/sccache .
rustup component add rustfmt
sha256sum crates/i82-sim/src/{lib,vehicle,modes,pedestrian,world,mission/wave{78,82}}.rs
rustfmt --edition 2024 --check crates/i82-sim/src/{lib,vehicle,modes,pedestrian,world,mission/wave{78,82}}.rs
cargo clippy -p i82-sim --locked --all-targets -- -D warnings
cargo test -p i82-sim --locked -- --test-threads=24
cargo test --locked -p i82-sim --lib -- wave102_ --test-threads=1 --nocapture >focused.log
grep -E 'first negative|crossing |MISSION limits|DAMAGE reload|test result' focused.log
python3 - <<'PY'
s=open('focused.log').read()
for l in s.splitlines():
 if l.startswith("trajectory ") and " 8 10240 " in l: net=round(float(l.split()[-3]),3)
 if l.startswith("clipped ") and " 10240 " in l:
  print(net,l.split("10240 ")[1])
 if 'dual 200 ' in l: rear=l.split('dual ')[1].split()[3]
 if l.startswith("tight "):
  row=l.split()
  print(' '.join(row[1:4]),*[round(float(v)*1e3,3) for v in [rear,*row[-4:-1]]])
 if l.startswith('wedge ') and ' -' in l: print(l)
PY
BUILD
```

<details>
<summary>Disposable projection experiments</summary>

Run the near-equality trial once and keep its probe directory for the strict equality change. Wave 91 fails in the first run and Waves 90 and 91 fail in the second. The extra two prints in the second run count exact ties and replacements.

```bash
wave102_container i82-builder:latest <<'BUILD'
mkdir probe
cp -a crates Cargo.* probe/
cd probe
ln -s ../../.game-data .game-data
export CARGO_TARGET_DIR=/tmp/i82-codex-target/w102a-probe
python3 - <<'PY'
p='crates/i82-sim/src/vehicle.rs'
s=open(p).read().replace('let mut candidate = target;', '''let mut candidate = target;
        let mut accepted = false;
        let desired = pos.as_dvec3() + n.as_dvec3() * f64::from(depth);''',1)
s=s.replace('if excess + f64::from(minor_step) * 0.001 < best {','''let tie = f64::from(minor_step) * 0.001;
            if (excess - best).abs() <= tie {
                let mut alt = target;
                alt[major] = value;
                alt[minor] = rounded;
                if alt.as_dvec3().distance_squared(desired) < candidate.as_dvec3().distance_squared(desired) {
                    candidate = alt;
                }
            } else if !accepted && excess + tie < best {''',1).replace('if best <= tolerance {\n                    break;\n                }','accepted = best <= tolerance;',1)
open(p,'w').write(s)
PY
cargo test -p i82-sim --locked --lib -- wave82:: --skip wave102_clipped --nocapture --test-threads=16 >../trial.log 2>&1 || { grep -A1 -E '^error|panicked' ../trial.log; }
tail -3 ../trial.log
BUILD
wave102_container i82-builder:latest <<'BUILD'
cd probe
cp ../crates/i82-sim/src/mission/wave82.rs crates/i82-sim/src/mission/
export CARGO_TARGET_DIR=/tmp/i82-codex-target/w102a-probe
python3 - <<'PY'
p='crates/i82-sim/src/vehicle.rs'
s=open(p).read().replace('if (excess - best).abs() <= tie {','''if best.is_finite() && (excess - best).abs() <= tie {''').replace('if alt.as_dvec3().distance_squared(desired) < candidate.as_dvec3().distance_squared(desired) {','''let projection = |p: Vec3| (p.as_dvec3()-pos.as_dvec3()).dot(n.as_dvec3());
                if projection(alt) == projection(candidate) && projection(alt) >= f64::from(depth.next_up()) {
                    println!("equal-slack");
                    if alt.as_dvec3().distance_squared(desired) >= candidate.as_dvec3().distance_squared(desired) {
                        continue;
                    }
                    println!("changed-slack");''')
open(p,'w').write(s)
PY
cargo test --locked -p i82-sim --lib -- wave99_mirrored wave100_wide wave101_equal wave102_clipped --nocapture --test-threads=1 >../exact.log 2>&1 || tail -10 ../exact.log
cd ..
grep -c equal-slack exact.log || :
grep -c changed-slack exact.log || :
tail -4 exact.log
cd probe
set -o pipefail
cargo test --locked -p i82-sim --lib -- wave82:: --skip wave102_clipped --nocapture --test-threads=16 2>&1 | \
 awk '/equal-slack/{e++} /changed-slack/{c++} /panicked|test result:|FAILED/{print} END{print "ties",e+0,"shorter",c+0}' || echo "Check the two expected failures above"
BUILD
wave102_container i82-builder:latest <<'BUILD'
cd probe
export CARGO_TARGET_DIR=/tmp/i82-codex-target/w102a-probe
for n in 90 91; do
 cargo test --locked -p i82-sim --lib -- wave82::wave${n}_ --nocapture --test-threads=1 >../strict$n.log 2>&1 &
done
wait
grep -B3 -A1 'panicked' ../strict*.log
grep 'test result' ../strict*.log
BUILD
wave102_container i82-builder:latest <<'BUILD'
cd probe
export CARGO_TARGET_DIR=/tmp/i82-codex-target/w102a-probe
python3 - <<'PY'
p='crates/i82-sim/src/vehicle.rs'
s=open('../'+p).read()
a=s.index('fn project_supported(')
b=s.index('pub(crate) fn resolve_vehicle_contact',a)
with open(p,'a') as f:
 f.write('\n#[cfg(test)]\n'+s[a:b].replace('fn project_supported(', 'fn original_supported('))
 f.write('''
#[test]
fn wave102_synthetic_tie() {
    let p=Vec3::new(2050.,0.,2050.);
    let step=p.x.next_up()-p.x;
    let n=Vec3::new(2.,0.,1.).normalize();
    let depth=0.45*step/n.x;
    let want=p.as_dvec3()+n.as_dvec3()*f64::from(depth);
    let a=original_supported(p,n,depth,None);
    let b=project_supported(p,n,depth,None);
    let slack=|q:Vec3|(q.as_dvec3()-p.as_dvec3()).dot(n.as_dvec3())-f64::from(depth.next_up());
    assert!(slack(a)>=0. && slack(a)==slack(b));
    assert!(b.as_dvec3().distance(want)<a.as_dvec3().distance(want));
    println!("grid {:?} {:?} slack {} errors {} {}",(a-p)/step,(b-p)/step,slack(a)*1e6,a.as_dvec3().distance(want)*1e6,b.as_dvec3().distance(want)*1e6);
}
''')
PY
cargo test --locked -p i82-sim --lib -- wave102_synthetic_tie --nocapture >../demo.log 2>&1 || { tail -26 ../demo.log; exit 1; }
tail -12 ../demo.log
BUILD
wave102_container i82-builder:latest <<'BUILD'
cd probe
export CARGO_TARGET_DIR=/tmp/i82-codex-target/w102a-probe
cp ../crates/i82-sim/src/vehicle.rs crates/i82-sim/src/vehicle.rs
cat >>crates/i82-sim/src/mission/wave82.rs <<'RS'

#[test]
fn wave102_ratio_control() {
    for tilt in [Tilt::Single, Tilt::Neighbors] {
        println!("control {tilt:?}");
        run_minor(true, Compression::Wide {seed:90, tilt}, -1. / f32::hypot(4.,1.));
    }
}
RS
cargo test --locked -p i82-sim --lib -- wave102_ratio_control --nocapture --test-threads=1 >../control.log 2>&1
cd ..
for f in strict90.log strict91.log; do awk '/wide 90 4/{n=0} /^irregular 256/{n++} END{print FILENAME,n}' "$f"; done
awk '/control Single/{n=0;cut=41} /control Neighbors/{n=0;cut=161} /^irregular 256/{n++;if(n==cut)print n,$0}' control.log
tail -3 control.log
BUILD
```

</details>

<details>
<summary>Snapshot checks with the matching debug libraries</summary>

```bash
wave102_container i82-builder:latest <<'BUILD'
d=$CARGO_TARGET_DIR/debug/deps
rustc --edition 2024 -L dependency="$d" \
 --extern i82_sim="$(ls "$d"/libi82_sim-*.rlib)" \
 --extern glam="$(ls "$d"/libglam-*.rlib)" \
 --extern serde_json="$(ls "$d"/libserde_json-*.rlib)" -o snapshot - <<'RS'
use i82_sim::{vehicle::{VehicleState,VehiclePhysicsSpec}, modes::ModeRuntime};
use serde_json::{json, to_value, from_value};
fn main(){
    let mut mode: ModeRuntime = from_value(json!({
      "mode":"Race", "race":{"checkpoints":[[1,2,3]],"total_laps":2},
      "trouts":[], "potato":null, "scores":[], "team_scores":[0,0,0,0,0],
      "match_time":0, "time_limit_sec":0, "match_over":false, "status_banner":""
    })).unwrap();
    assert_eq!(mode.match_exit_deadline,None);
    let t=&mut mode.race.as_mut().unwrap().completed_lap_secs;
    assert!(t.is_empty());
    t.insert(9,3.5);
    mode.match_exit_deadline=Some(23.5);
    mode.match_over=true;
    mode.match_time=23.5;
    let mut loaded:ModeRuntime=from_value(to_value(mode).unwrap()).unwrap();
    assert_eq!(loaded.race.as_ref().unwrap().completed_lap_secs[&9],3.5);
    assert!(!loaded.match_exit_due());
    loaded.match_time=23.5_f32.next_up();
    assert!(loaded.match_exit_due());
    let mut car=to_value(VehicleState::spawn(9,2,"test",true,true,VehiclePhysicsSpec::fallback_muscle(),glam::Vec3::ZERO,glam::Quat::IDENTITY)).unwrap();
    car["fire_driver"]=json!("Driver");
    car["threats"]["fire_owner"]=json!(9);
    car["threats"]["fire_rate_mult"]=json!(0.4_f32);
    car["threats"]["fire_timer"]=json!(3.25);
    let mut v: VehicleState=from_value(car.clone()).unwrap();
    let out=to_value(&v).unwrap();
    assert_eq!(car["fire_driver"],out["fire_driver"]);
    assert_eq!(car["threats"],out["threats"]);
    v.reset_retail_burn_status();
    assert_eq!(v.threats.fire_timer,0.);
    v.destroyed=true;
    v.threats.fire_timer=12.;
    v.reset_retail_burn_status();
    assert_eq!(v.threats.fire_timer,12.);
    println!("legacy and round-trip passed");
}
RS
./snapshot
BUILD
```

</details>

### Native and offline WASM replay

The following uses the capture block in [Wave 100](PARITY_AUDIT_WAVE100.md) with the three additional exports and a frozen source copy. The helper's working directory changes for this block. Run once per fresh workspace.

```bash
set -eo pipefail
server=dave@192.168.1.252
dest=/tmp/i82-codex-work/w102a
wave102_container() {
  ssh "$server" "docker run -i --rm -w /work/w102a/final \
    -v /tmp/i82-codex-work:/work -v /tmp/i82-codex-target:/tmp/i82-codex-target \
    -v /tmp/i82-build/.game-data:/work/.game-data:ro \
    -v /tmp/i82-cargo-cache:/usr/local/cargo/registry \
    -v /tmp/i82-sccache:/root/.cache/sccache \
    -e CARGO_TARGET_DIR=/tmp/i82-codex-target -e RUSTC_WRAPPER=sccache \
    $* bash -e"
}
wave102_container i82-builder:latest <<'BUILD'
cp -a ../crates ../Cargo.* ../sccache .
ln -s ../../.game-data .game-data
sha256sum crates/i82-sim/src/{lib,vehicle,modes,pedestrian,world,mission/wave{78,82}}.rs
BUILD
{
  echo "wave102_container i82-builder:latest <<'BUILD'"
  sed -n '/^export I82_TRACE_DRIVE=1 I82_TRACE_POST=1$/,$p' docs/PARITY_AUDIT_WAVE100.md | sed '/^\x60\x60\x60/,$d' | sed \
 -e 's/w100a/w102a/g' -e 's|/work/w102a/|/work/w102a/final/|g' -e 's/wave100_container/wave102_container/g' \
 -e 's/wave100_result --nocapture/wave100_result wave101_restored wave102_match wave102_retail --nocapture/g' \
 -e "s/'wave100_result'))/'wave100_result','wave101_restored','wave102_match','wave102_retail'))/" \
 -e 's/cases.length!==11/cases.length!==14/' -e 's|cp /usr/bin/sccache .|rustc -V|'
} | (export -f wave102_container; export server; bash -e)
wave102_container i82-builder:latest <<'BUILD'
grep -oE 'MISSION .*' builder.log | grep -v '^MISSION limits ' | sha256sum
grep -oE 'DAMAGE .*' builder.log | grep -v '^DAMAGE reload ' | sha256sum
BUILD
```

Remove only this wave's workspace and private targets after all jobs finish.

```bash
wave102_container i82-builder:latest <<'BUILD'
cd /work
rm -rf /work/w102a /tmp/i82-codex-target/w102a-{probe,replay,slim}
BUILD
```
