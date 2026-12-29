# Wave 125A · Driving, missile fields and Trip results

Base `dfb99e18`. Retail evidence comes from static x86 disassembly and archive bytes. Execution results below measure the Rust simulation. No retail process was run.

| Input | SHA-256 |
|---|---|
| `.game-data/re/i82sim.unpacked.dll` | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| `.game-data/i82/I82ShellDll.dll` | `ca540b9d2bc19fe4721b1c63cb78549af3fd8fe1f9df7d90b552f47db25dc0cd` |
| `.game-data/i82/i82.zfs` | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |

Subtract 0x10000000 from every unpacked sim VA for the exact file offset. For example, 0x1000a343, 0x1022ba70, 0x10180290 and 0x1000e90b correspond to 0xa343, 0x22ba70, 0x180290 and 0xe90b. Shell and archive file offsets are given separately.

## Attack command and tactic choice

- `attack` reads argument three at 0x1000a2aa–0x1000a2c4. The comparison with 2 at 0x1000a343 selects command 6 at 0x1000a360 and calls 0x100249e0 at 0x1000a381. Otherwise 0x1000a38b–0x1000a40e selects mesh command 3 or terrain command 1 according to +0x170 versus −1. The VM preserves the ram request alongside the attack target and clears it on an ordinary attack.
- TACTIC_RAM_ONLY at 0x10248320 has flags 2, entry 0x10022a20 and no time-up event at +0xe4. It bypasses the weighted draw and persists while ordered. Ordinary Ram at 0x10247158 has transitions at 0x1024723c. The forced case uses a synthetic command test. A search for literal 2 at PC−2 of Trip attack calls found no such immediate operand in the 17 SLCs checked. This cannot rule out computed arguments.
- Direct wheeled attacks now default to profile 4 (0x100256ea). The command checks at 0x10024930–0x10024983 and 0x10024b18–0x10024b2d distinguish a new command or target. On weighted entry, 0x10024bb4 calls 0x100253e0. At 0x10024bd5 the call to 0x10024990 draws again at 0x100249cf, and 0x10024bda overwrites the first choice. Time-up draws once at 0x10024cf5. The sim retains its choice at equality (0x10022ed0–0x10022f5f).
- With seed 1 and terrain row 4, the discarded draw is 41 % 13 = 2 (MinMax). The retained draw is 18467 % 13 = 7 (Gunner), followed by 6334 % 12 = 10 for a 22 s duration. A first implementation using a single draw missed the recorded t11 CHIP interception. Restoring the entry draw recovered boarding at tick 6834 after 107.3 m with the same input.

| Tactic | Selector registration | Timer path | Seconds |
|---|---|---|---|
| Ram / forced | 0 at 0x10018f4c / 0x10018fec | 0x10022a89 | 7 for ordinary Ram |
| Brave | 3 at 0x1001902c | 0x1002296d–0x100229a5 | 8 + draw % 16 |
| Gunner | 1 at 0x1001906c | 0x10022e4d–0x10022e81 | 12 + draw % 12 |
| MinMax | 6 at 0x100190ac | 0x10022b49 | 16 |
| Flee | 4 at 0x1001917c | 0x10022610–0x10022755 | 8 + draw % (3 × (profile + 1)) |
| Mesh | 0x1024ca40 and children 0x1024dc08 / 0x1024edd0 | 0x1001ce65–0x1001ce9d | 14 + draw % 4 |

This corrects Wave 124's Flee duration. 0x10022626–0x10022651 retains gun tracking only if profile > draw % 4. The zeroed register at 0x10022656–0x1002265a forces the jump to 0x100226c7, skipping the 0.5 s block. 0x1002270f–0x1002274f sets the longer deadline. The sim keeps the driving target when it drops gun tracking.

### Driving

0x10018f90–0x10018fa9 dispatches to 0x1001f9a0. 0x1001f630–0x1001f695 uses horizontal distance with strict upper edges 9, 24, 60 and 200 m. 0x1001f6a0–0x1001f71d centers eight sectors with π/8 offset and π/4 width. The two bearings at 0x1001fa14–0x1001fb72 feed the byte lookup at 0x1001fbdd–0x1001fc16. Its address is `0x1022ba70 + 0x140 × selector + 0x40 × band + 8 × own_sector + reciprocal_sector`. The sim encodes the four terrain matrices as hex digits, including a for action 10. Jump table at 0x1001fd8e.

| Action | Retail VAs | Sim behavior on direct approach |
|---|---|---|
| 0 / 1, 2 / 3 | 0x1001ebd0 / 0x1001ec30, 0x1001ec80 / 0x1001ece0 | Turn −π/4 or +π/4 at cruise or full request |
| 7, 10 | 0x1001f3e0–0x1001f4e2, 0x1001ed30 | Choose turn side from both signed bearings, or continue straight at full request |
| 5 | 0x1001e980–0x1001ebc1, 0x1001e280–0x1001e376 | Intercept at speed request 1000. Clamp closest approach time to 0.01–5 s. Relative speed squared below 0.01 gives the upper limit |
| 4, 8 | 0x1001e5d6–0x1001e976, 0x1001f4f0–0x1001f55b | Subtract 20 m from predicted range with zero floor. Split at 0.1 rad and target speed 1 m/s. Aligned stationary request max(3, (gap − 1) × 0.5), moving branches at 1, 50 and 150 m. Action 8 requests 3 within 24 m and 0.15 rad |
| 6 | 0x1001edc0–0x1001f1cf, 0x1001f1e0–0x1001f3cf | Lead by range / (speed + 25), clamped to 0.4–1.75 s, then adjust closing velocity. For a stationary target within 0.14 rad request max(3, 0.2 × (distance − 60)), otherwise cruise |

Prediction at 0x1001dfb5–0x1001e273 adds 0.09 s (0x1022c1f8). It uses linear motion below absolute local yaw rate 0.05 and a local circular arc otherwise. Cruise follows virtual +0x154 returning +0x2e0 (0x100495ca), wheel separation at 0x10057278–0x1005735c and 0x1006a369–0x1006a3c9. The sim uses hubs 0 and 2 in √(4 × 19.6 × 0.8 × 2 × wheelbase). The existing steering and pedal paths apply the requests (0x1006a1a0–0x1006a354 and 0x10026f90).

MinMax bypasses the matrix at 0x1001f9b6–0x1001f9ca. 0x1001f792–0x1001f7f0 uses cruise outside the inclusive 25–60 m interval. At XZ distance squared < 225, save the turn point (0x1001f81e–0x1001f84c). Escape uses a reflected target at full request (0x1001f8ce–0x1001f8f8) until enemy distance squared > 4900 or displacement **squared** from the turn point > 150 (0x1001f926–0x1001f988). Mesh uses XYZ distance squared < 324 and > 4900 (0x1001d480–0x1001d507 and 0x1001d589–0x1001d5fe). Mode changes affect the following decision.

**Limits.** Mesh support uses previous wheel contacts. Existing pathfinding and a reflected escape waypoint approximate the mesh graph and conditional drive at 0x1001d9da–0x1001da68. Obstacle, waypoint and reverse recovery can override requests. The sim uses the reciprocal bearing for live cars. The virtual +0x150 override to sector 4 at 0x1001fb51 tests +0x19c mask 2 (0x10058790), whose corresponding sim state is unresolved. Gear approximates +0x52c direction (0x10058770), and steering and heading error approximate controller feedback. Command changes use target and profile identity. Full event transitions, shared retail CRT scheduling and x87 precision remain open.

### Loose AI rosters

The first five-word tail starts at file offset 0x0a except in `ais04.cfg` at 0x13. `ais.cfg` and 01–03, 05–06 have 16 entries each, 00 and 04 have seven. The observed ranges at tail offsets +0, +4, +8, +12 and +16 were 0–3 (tactic), 7–18 (vehicle_idx), 0–6 (skill), 0–3 (team_or_paint) and 0–1 (active).

The packed shell's .text section header at file offset 0x1c8 gives VA 0x10001000, virtual size 0xcf200 and only 0xa00 raw bytes at file offset 0x400. ASCII and UTF-16LE searches for `ais.cfg`, `ais0` and `ais%` did not identify a loader in either supplied DLL. In the sim, the reference to “Aggression” (0x1026fbfc) at 0x1026fb38 belongs to token 0x50 in the world table at 0x1026f790 registered at 0x100cd307. That establishes a world token only. `setAgg` at 0x1000baaa–0x1000bb25 writes the profile via +0x2dc → +0x1c. Separate gun skill +0xc starts at 1 (0x100256fd) and is read at 0x1002689b–0x100268b3. No verified data flow connects either field to the roster tail. Roster consumption remains unchanged.

## MaGMA, flare and chaff

IR uses mask 0x12 at 0x101b0417–0x101b041d and radar uses 0x22 at 0x101c3927–0x101c392d. Both call 0x10180290. The traversal at 0x1018033b–0x101803b9 starts at the head of 0x1038ff38 and filters +0x164. 0x101803dd–0x101803e8 supplies zero extra radius, then 0x10180406 calls virtual +0x90. 0x1018021e–0x10180279 squares the radius, stores XYZ differences as floats and tests the sum of squares before rounding it to float. The x87 status test against 0x41 admits equality. The sim widens the sum and admits exact tangency without a tolerance.

| Field | Mask and radius VAs | Registration VAs | Callback filter |
|---|---|---|---|
| Flare | 0x10 at 0x101ac3af, 150 m at 0x1019224a | 0x101922ce, 0x10192377–0x10192394 | IRMS at 0x101ac4f1 |
| Chaff | 0x20 at 0x101a27bf, 150 m at 0x101a215f | 0x101a21b6, 0x101a2223–0x101a2234 | RDMS at 0x101a2901 |
| MaGMA | 0x02 at 0x101b617f, 300 m at 0x101b5d8b | 0x101b5de5, 0x101b5e52–0x101b5e63 | GDMS at 0x101b62c1 |

**Registration order determines which callback sees which lock.** Each callback reads the target at +0x1b4 left by the previous callback. A later magnet can take a decoy lock. A later matching decoy can take a magnet lock if it passes the directional test. A third magnet then compares against that decoy, even if an earlier magnet was closer. Session deployments and local and remote impacts now share a sequence across vehicles and decoys.

- MaGMA tests for an existing AFXM at 0x101b6414–0x101b6435. Only a strictly nearer magnet replaces a magnet (0x101b6592–0x101b65ae). Other targets are replaced unconditionally at 0x101b65b0–0x101b65ba. There is no cone or missile-owner exclusion in this callback. 0x101b65bf–0x101b65e2 bursts only when the incoming target was that exact field and distance squared is < 64.
- Flare at 0x101ac644–0x101ac902 and chaff at 0x101a2a54–0x101a2d12 both burst at distance squared < 64 with a live target. A same-field callback then exits. For another target T, redirect when forward dotted with (field − T) / distance from missile to field is ≥ −0.3. A null target skips proximity and uses (field − missile) / distance squared instead. Coincidence with a null target fails the comparison.
- 0x101aeba0–0x101aec4d retains the replacement. Leaving the radius alone does not release it. Invalid objects are cleared at 0x101ad347–0x101ad37e. At 0x101ad514–0x101ad545 the final AFXM target clears launch latch +0x1d4. A magnet displaced earlier in the same walk cannot clear that latch.

Legacy timer-only snapshots lack chronology and use registration 0. Unstamped standalone attachments sort last until assigned a session sequence. Ties there follow iteration order. The sim returns on a burst and does not simulate further callbacks on a destroyed missile.

## Mission results and Wave 125B handoff

`successAll(delay)` loads argument zero at 0x1000bdbc–0x1000bdcb. 0x1000bdd1–0x1000be27 derives time from the tick product (0x1037e5ac, 0x1037e5b0) or the alternate clock delta. 0x1000be39 adds signed integer seconds, 0x1000be41 stores a float deadline at +0x1a8 and 0x1000be4d stores 1 at +0x1a4. Success text uses resource 0x52 at 0x1000be57–0x1000bec0. The failure store for `failAll` is at 0x1000bf50–0x1000bf5c. `failAllObj(delay, row)` reads its arguments at 0x1000bfd7–0x1000c004, stores the deadline and verdict 0 at 0x1000c06d–0x1000c081 and selects the second string of the one-based objective row at 0x1000c0b0–0x1000c131.

0x1000e90b–0x1000e92c tests deadline ≤ now before the thread walk. Even zero delay reaches this gate on the next VM pass. 0x100f0136–0x100f0152 accepts a verdict only while 0x102702a8 equals 5, writes it to that global and 0x10270468, then 0x100f017e sets +0x2e0 if the object exists. The pending verdict can be replaced before the gate fires.

- Consume `SimEvent::FeedMessage` for the immediate announcement. Objective and beacon cleanup also occurs on announcement. `MissionRuntime::is_succeeded()` and `is_failed()` expose that provisional verdict.
- `result_deadline()` gives optional absolute simulation seconds. `result_locked()` marks the committed verdict. Use the single `SimEvent::MissionResult { succeeded, quip }` for host transitions. Adding a host countdown would double the delay.
- The sim uses its fixed-step clock. It ends the announcing pass at the next PC, resumes pending scripts next tick and stops the VM once locked. Retail continues into the thread walk at 0x1000e948. Exact same-pass competing calls and post-lock script side effects remain open. The existing plain `fail` alias uses zero delay. Cheat paths are unchanged.

### Trip coverage

`wave125_trip_chapters` loaded each arena through the headless VFS with bots, stepped 120 fixed ticks at 0.3 throttle and checked roster size, playing music, FOV, objectives, beacon and absence of a pending result. All had objective 1. Only t03 also had 2. Only t01 and t25 had a beacon. A dash denotes an unset scripted FOV. Archive locations are absolute hexadecimal byte offsets. Each instruction starts at the instruction base + 8 × decimal PC.

| Trip | SLC | Instruction base | OBX | Cars | Music PC / track | FOV | Win start → call / seconds | Loss start → call / seconds |
|---|---|---|---|---:|---|---|---|---|
| t01 | 0x123ea80 | 0x1243d80 | 0x12ca4d0 | 12 | 4227 / 5 | — | 4717 → 4721 / 1 | 2804 → 2809 / 3 |
| t03 | 0x12ed038 | 0x12f486c | 0x13260d8 | 15 | 4238 / 4 | 60° | 5917 → 5921 / 2 | 2804 → 2809 / 3 |
| t05 | 0x1385680 | 0x138b224 | 0x1359008 | 24 | 4230 / 3 | 90° | 5380 → 5388 / 1 | 2804 → 2809 / 3 |
| t06 | 0x1455668 | 0x145c510 | 0x1455328 | 15 | 4233 / 9 | — | 5428 → 5434 / 3 | 2804 → 2809 / 3 |
| t08 | 0x1583af0 | 0x158c168 | 0x155acb8 | 6 | 4244 / 2 | 45° | 5538 → 5542 / 3 | 6067 → 6073 / 3 |
| t21 | 0x19152d0 | 0x191cc14 | 0x1929b78 | 22 | 4221 / 10 | — | 4913 → 4917 / 3 | 6334 → 6349 / 6 |
| t23 | 0x192a7e8 | 0x1935210 | 0x192a4b8 | 25 | 4135 / 5 | 60° | 4929 → 4933 / 5 | 2714 → 2719 / 3 |
| t25 | 0x1c6c848 | 0x1c6f610 | 0x1c78d70 | 7 | 4227 / 8 | — | 4540 → 4546 / 5 | 2804 → 2809 / 3 |

Each startup clone isolated an original terminal thread with its global references, zeroed locals and empty CB queue. The 16 branches check PC after announcement, verdict, cleanup, immediate message, every intervening tick, the first due result with exact quip and no repeat on the next tick. Full playthroughs remain unverified.

- t05 tests the 120-decisecond gate from PC 5380 with a zero timer. Starting at 11.98 s then stepping leaves the verdict unset. Restarting at 12.01 s then stepping reaches PC 5388 (0x1395a84). Its failure quip is absent.
- t06 reaches `startTimer` at 5431 before success at 5434 (0x1466ee0). t08 uses the separate death thread at 5559 and loss call 6073 (0x1597f30).
- t21 executes `cbPrior` at 6344 and emits voice on the six-second failure path at 6349 (0x192927c). t25 executes `success(1)` at 4542 before `successAll` at 4546 (0x1c78420).
- Existing result assertions now distinguish the original announcement point from the later locked event. The t09, t11, t14 and t17 recordings retain their input sequences.

## Verification

All Rust commands and the four runtime runs used disposable `i82-builder:latest` containers on `dave@192.168.1.252`. The workspace and target mounts were `/tmp/w125a-work` and `/tmp/w125a-target`, with `i82-cargo-cache` and read-only `/tmp/i82-build-w17/.game-data/i82`. The mounted archive matched the input hash. The checksum-based rsync dry run found no sim source differences.

| Command | Final result |
|---|---|
| `cargo fmt --check -p i82-sim` | Passed |
| `cargo clippy -p i82-sim --all-targets -- -D warnings` | Passed in 5.01 s |
| `cargo test --locked -p i82-sim` | 390 passed, 0 failed, 0 ignored, 0 measured, 0 filtered out in 316.00 s. Zero doctests |

The focused run passed all five `wave125_*` tests plus the t11 CHIP and t09/t14 progression tests in 2.49 s, with 383 filtered out. The new tests cover forced and default orders, the six driving choices, missile callback order for both seeker types, deadline overwrite and equality, and archive-backed Trip paths.

### Ordered replay

The 45 Wave 124 fixtures gained `wave125_attack_orders`, `wave125_driving`, `wave125_field_order` and `wave125_result_deadline`. The archive-backed chapter test ran natively. The harness sorted the 49 function names from `mission/wave78.rs`, ran them serially in both native profiles and exported the same tests from a disposable release wasm32-unknown-unknown library copy. Node 18.20.4 and headless Chromium 156.0.8078.159 each instantiated fresh WASM per fixture. Native debug and release each passed 49 with 341 filtered out in 0.02 s.

All three comparisons against native debug passed `cmp`. Each ordered stream contained 128 MISSION and 68 DAMAGE lines with LF terminators, 196 rows and 12,872 bytes. SHA-256 for all four was `d2c1de8e6b50d7df9f4999c52658ba89e8ec1b997f0c0266b266ca52fbb1bb4c`. Agreement covers the emitted fixture rows only.
