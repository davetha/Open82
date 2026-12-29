# Wave 130A · Attack routes, steering, impact response and multiplayer endings

Base `a04f6dfc8ae0a17e2afb6fcd4585841cb2545b6b`. I inspected the supplied x86 DLL with Intel-syntax disassembly and read the ZFS directory and payloads directly. DLL file offsets below equal VA minus 0x10000000. Archive offsets are absolute. These are static retail observations and Open82 simulation tests at 80 Hz. No retail process was run.

| Input | SHA-256 |
|---|---|
| `.game-data/re/i82sim.unpacked.dll` | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| `.game-data/i82/i82.zfs` | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |

## Attack search and path construction

* At 0x100143fd the loader narrows the flags into triangle +2. At 0x100146dc–0x10014744 it reads the final cost word into +4 only when strictly above 1.01 (0x1022b788), otherwise writing 1. The 100-byte records on disk become 0xb0-byte triangles. In `m01.aim` (ZFS 0x925730, first record 0x93b4b6), 2,020 of 10,760 costs lie in (1,1.01], including triangle 75 at 0x93d262. Across the version 2 AIM entries I counted 26,971 such costs among 119,529 triangles.
* The call at 0x1001d169 reaches 0x100050c0 (file 0x50c0). Both seed and expansion use 0x10002940, including successors without flag 1. At 0x100029c3 → 0x10002e20 the increment is squared centroid distance in XZ times the destination step weight. The attack heuristic at 0x10005258 and 0x100053e3 → 0x10002f40–0x10003056 is squared XZ distance to goal times the product of the next cost and heuristic weight. The sum at 0x1000526c and 0x100053f7 orders the open tree. Equal totals prefer the smaller signed triangle ID (0x10003180–0x100031c9). Reparenting requires strictly lower accumulated cost (0x10003260–0x1000328d).

| First applicable destination flags | Step | Attack heuristic |
|---|---:|---:|
| 0x01 clear | 15 | 3 |
| 0x01 and 0x20 | 0.6 | 0.8 |
| 0x01 and 0x10 | 0.8 | 0.9 |
| 0x01 and 0x08 | 0.9 | 0.95 |
| Other 0x01 | 1 | 1 |

* The pop at 0x100052b2/0x100052cf precedes the root, target and 200-expansion checks at 0x100052d7–0x100052f7. The final ID comparison at 0x10005439 can still accept a goal. Evade (0x10005960, file 0x5960) skips its last candidate at 0x10005b71, can restrict successors to roads and uses the inverted distance heuristic at 0x10003060. On the cap, attack preserves the remaining trees at +0x119f0/+0x119f4 (0x100054a8–0x100054c6), skipping the popped non-goal. The sim now retains this work per bot. A synthetic fork checks the cap, resume, height independence, ties and the 1.01 boundary.
* Both call 0x10004f70 at 0x10005467/0x10005e28. For at least three nodes, 0x10004e40 reverses parent IDs and 0x10004d70 copies ordered XZ edge pairs from the preceding triangle. The count at 0x10004f2e is nodes minus two. Attack appends a short diagonal around the requested XZ (±0.1 at 0x1001d17d–0x1001d258). Evade uses the last pair's midpoint at 0x1001d371–0x1001d3df. The port uses the attack center and the evade midpoint. The shipped search from 1 to 172 returns 18 attack edges before endpoint substitution. Its first edge runs from vertex 6081 to 6077 (ZFS 0x93744a → 0x93741a). Triangle 0 reaches 1 directly but fails to expand it toward 2.

The heap, duplicate relaxation, short paths, allocation exhaustion, request scheduling, cache invalidation and floating-point evaluation remain approximations. The one- and two-node branches at 0x10004f7b and 0x10004fdf write duplicated integer coordinates. The adapter keeps its existing direct-edge behavior there. Generic arena navigation still uses the formats crate.

## Steering and firing

* 0x10027030/0x100270d0 (files 0x27030/0x270d0) read bank +0x10 and virtual +0x140, with negation at 0x10027107. Constants at 0x1022c640, 0x1022c644 and 0x1022c648 give the half-step and ±0.9999. The immediate write and full target at 0x10103be0 are distinct. Controller +0x10c is initialized with 0.2 at 0x100260d4. The periodic call at 0x10026ced → 0x10103910 stores the increment before checking overshoot and copies the target on saturation. 0x10026e0e–0x10026e3a writes the result. Reverse entries call the forced turn writers, while 0x100203e0 and 0x10020580 only command the pedal. The port now applies one half-step followed by smoothing during reverse. From zero the next absolute bank has bits 0x3f07fc85. The prior simulated axis stands in for the independent smoother state. Mixed bank writes, nonstandard timesteps and controller scheduling can differ.
* VDF token 0x21 at 0x1026ca48 is Top_Turret. The jump table at 0x1005d41e selects 0x1005c10a, which stores mount 2 at 0x1005c140. Ordinary Top stores 1 at 0x1005c0fb. Follow 0x1005c844/0x1005c856 → 0x101ca77c/0x101ca790 → 0x10234924 → 0x101c3650 → 0x101bead5 (+0x21c). Mount 2 selects the special gun check at 0x101c32c2–0x101c333e. For squared horizontal range below 10,000 the strict miss radius is 100 m, otherwise 3 m. Standard mounts retain 3/6/10 m below 12/25 m and beyond. The test uses the parsed mount group, including numbered robot mounts. Model GN presence independently gates turret construction at 0x101c830b–0x101c8437.
* 0x100266ad tests VHCL. The loop at 0x10026845–0x100268d7 calls +0xb4 with 0.2 and skill, then +0xac on acceptance. The gun path at 0x101c2d97–0x101c2e8c accepts a live burst or checks three CRT draws modulo 1000 against 400. 0x101c8df0–0x101c8ee6 computes closest approach on the actual bore. The fourth draw adds skill error before clamping time to zero and rejecting ≥4 s (0x101c30f3–0x101c315e). 0x101c345c–0x101c34f5 retains the USER-team visibility check and 1.3 s latch for types 1/2. 0x101c85b9 decrements it. No additional class-specific gun cone was evident. The four chassis types pass the same staged gun check with seed 904946. This covers the shared decision, with model pivots, acquisition, outer range gates, global RNG ordering and rare class-specific overrides still approximate.
* Archive checks include Top_Turret on `egg1.vdf` at 0x849bdb and `t09crp01.vdf` at 0x15c7fd9. `gmheavyt.wdf` (0x8a1008), `gmlightt.wdf` (0x8a6bb8) and `gccannot.wdf` (0x869af8) specify yaw and pitch rates 2, projectile speeds 300/150/100 and fire rates 15/6/1 respectively.

## Collision response

0x101d5140 (file 0x1d5140) calls 0x101d1f00 at 0x101d584e and 0x101d604e. Follow 0x101d1f36 → 0x101cfb00 → 0x101cfeeb → 0x100a1da0. Point velocities use the full offset from CG. 0x100a1db8 biases admitted slow contacts. The paired numerator at 0x100a1eee is −1.6 times signed normal speed. The denominator at 0x100a21ac–0x100a21d0 sums inverse masses and each full-arm (r × n)·I⁻¹(r × n). The one-body path at 0x100a21d8–0x100a2487 shortens the denominator arm and uses 1 + restitution, with 0.2 at 0x101e761d for ordinary walls.

* 0x101d1112–0x101d11c4 and 0x101d1947 apply normal impulse at the contact. The traced path has no independent tangential impulse or Coulomb clamp. The force solver for tires and scraping is separate. The collision inertia factors 6/2/6 follow from 0x10100497–0x10100593 (mass times paired squared half-extents times 2, 2/3, 2). 0x10102941–0x10102a35 removes local Y, rotates back, normalizes and scales to 1.48 m. 0x10102b06–0x10102bce applies the cross product through the collision tensor. A tilted normal can induce roll without another torque term.
* Corrected the normalization numerator to 0x3f7ffffe for both shortened arms (0x100a22eb, 0x101029ea) and positive-pass separation (0x101d0ef5). The pass scale at 0x101d0d38 is 0.2 × (pass + 5). The kick table starts at 0x1027a580. The first pass uses effective speed at 0x101cffa1. Bumper comparisons at 0x101d037c/0x101d0510 require forward dot >0.832 and multiply self/other damage by 0.2/3. Cutter traces at 0x101a130e/0x101a1330 call the damage path at 0x101a13ea. `gcarbide.wdf` at ZFS 0x861818 supplies 10,400 per second. Neither changes the normal impulse.
* The new oblique test checks both angular components, rotation covariance and the full paired denominator. Equal masses at 25 m/s closing separate at 15 m/s with 7 m/s tangent preserved. Existing wall, bumper and cutter checks remain. The collision proxies, four impulse passes, projection sweeps, degenerate zero arms, spin limits and special surfaces remain approximate.
* Two regression recordings changed. In T09 the second landing roof peak is 683,322.9 N, with independent reconstructed-load error below 1 N. Reverse order, 1.4 m lead and 15-tick delay now require car index 1 to right itself on tick 638. In T11 leaving at 3750 made USER's car (handle 17) available when SSS1 chose transport. Exit now waits for the script to choose the van (33). The single CHIP, ejection, walk, boarding and resumed attack remain asserted.

## Multiplayer results and Wave 130B hooks

The two six-entry tables at 0x10042058 and 0x10043eaa (files 0x42058 and 0x43eaa) feed 0x10044220. The signed limit is clamped at 0x10044268. An effective limit of zero disables condition selection. The sim retains its Race fallback to `total_laps` when callers set that field directly.

| Mode | Condition | Ranking |
|---|---|---|
| 0 Scored | limit × 800 | Truncated cash, 0x10043e4d |
| 1 Kill Fest / Team Kill Fest | net kills | Signed second word, 0x10043e59 |
| 2 Hot Potato | wins minus losses | Wrapping subtraction, 0x10043e83 |
| 3 Capture the Trout | catches | First word, 0x10043e95 |
| 5 Race | masked bits 22–30 | ((laps + 1) << 22) − truncated hundredths, 0x10043e61 |

Team count ≤1 selects individual ranking. Team rows use running sums, except Race uses a running maximum (0x10044436–0x100444bd and 0x1004457a–0x10044683). Conditions compare each qualifier to the prior winner. Race updates best before its tie check (0x10044689–0x100446f4). Timeout compares to the previous best (0x100444c3–0x10044542) and takes precedence at 0x100443ef. Same-team rows can clear an earlier tie. The draw path at 0x10043aed proceeds to 0x10043c23. No overtime extension appeared in this selector.

0x10044326–0x1004437f evaluates the fixed clock as tick count times a double step, with a millisecond fallback. 0x100d86dc guards the latch. 0x100d877c–0x100d87b5 adds 20.0 (0x10230188) and stores the double deadline. 0x100d9815–0x100d9829 dispatches strictly after equality. The simulation now accumulates ticks in f64, keeps public seconds in f32 and rebases authoritative clock updates. Existing snapshots default the new field and can seed it from public time. A committed banner no longer gets a running countdown prefix.

`wave130_match_endings` steps two simulated peers through all six variants. The condition cases stage a remote kill, trout return, fuse expiry, finish checkpoint or imported cash at tick 80. Equal-score timeouts commit at tick 81. Each case checks one matching feed event and an unchanged banner/deadline, false through 1,600 further steps and true on 1,601. A separate one-hour case chooses 3 over 2 when both qualify on timeout. The fixtures use synthetic geometry and staged score inputs. They exercise simulation and peer callbacks without a live transport.

**Wave 130B.** Keep stepping after the first result and use the host's `match_exit_due()` for automatic transition. A displayed zero countdown alone can still be at equality. Preserve the host due flag for guests, including late joins. A bare match-over snapshot lacks the latch time. The browser's missing-flag fallback uses local wall time and ≥20 seconds, so it can differ. No new client or server API is needed for the local result.

## Verification

All Rust and WASM checks ran in 48-CPU `i82-builder:latest` Docker on `dave@192.168.1.252` under `/tmp/i82-build-w130a` with Rust 1.97.1. The read-only ZFS mount matched the SHA-256 above. A checksum comparison matched the tested sim sources to the checkout.

* `cargo fmt -p i82-sim --check` and `cargo clippy -p i82-sim --all-targets -- -D warnings` passed.
* `cargo test -p i82-sim` passed **427 tests in 329.68 s** with zero failures, ignored, measured or filtered tests and zero doctests. Local `git diff --check` passed.
* Native debug and release each passed **89 tests** with `--locked --offline` and `--nocapture --test-threads=1`. The selection adds all five Wave 130 fixtures, `wave112_impulses`, `wave67_t11_chip_ejection_and_replacement_from_startup` and `wave74_t09_reverse_wave75_depth` to Wave 129’s 81.
* WASM debug and release each ran the same 89 fixtures in native order. A disposable cdylib built with `cargo rustc --target wasm32-unknown-unknown --lib -- --cfg test` exported each fixture. Node 18.20.4 created a fresh instance per test. The Wave 129 memory VFS adapter provided i82.zfs, mrm.zfs, DLevel.cfg and AIS files. Test exports, VFS and print adapters stayed in the remote harness.
* All three byte comparisons against native debug passed. Each output contained **298 ordered rows, 19,460 bytes** (193 MISSION, 85 DAMAGE, 19 Trip and one t06), including 21 Wave 130 rows. SHA-256 `ac7a5304ab8de4c7122560ea08d74597d19caa25072411c80876219a3ddfcb01`. This checks fixture assertions and the selected output rows. It does not establish frame-by-frame equivalence with a running retail game.
