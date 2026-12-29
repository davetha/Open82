# Wave 128A · Reverse steering, frame order and committed Trip endings

Base `cb90caf851dbd07eaf9710fd56efbe24bd91d636`. Retail evidence is static x86 disassembly and direct archive decoding. All observed ticks are from the Rust simulation. No retail process was run.

| Input | SHA-256 |
|---|---|
| `.game-data/re/i82sim.unpacked.dll` | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| `.game-data/i82/i82.zfs` | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |
| `.game-data/i82/mrm.zfs` | `804bb3006af00f976939c933c591429fb3fb95b411e0c05ac372383b1d12f114` |

DLL file offsets equal VA − 0x10000000 throughout this unpacked image. ZFS offsets are absolute. PCs and ticks are decimal and zero based.

## Attack handlers

* **31**. The mode-2 contact at 0x10020758–0x1002077a supplies the normal copied from controller +0x3c at 0x100200a8–0x100200f4. A tipped chassis can recast horizontally at 0x100207b8 and fall back to negative forward. At 0x10020170–0x100201e8 (file 0x20170–0x201e8) the two calls to 0x1020ec1a take chassis forward X,Z and normal X,Z. 0x1009eac0 subtracts chassis yaw from normal yaw, wrapping only outside [−π,π]. Positive selects 0x100270d0 (negation at 0x10027107), zero or negative selects 0x10027030. The ±0.9999 request passes through the steering writer. Oppositely rotated walls produce ±0.49995 from a neutral axis even with conflicting input.
* **30**. At 0x10020474 a valid +0x170 reads the steering bank. The −1 branch calls 0x10019ae0 at 0x100204d4 (file 0x204d4) with position, mode 0 and 11 m. This compares the absolute XZ path heading to zero using the same sign rule. 0x10019c85–0x10019cac and 0x10019e87–0x10019ee3 select the first point or interpolate along later segments. Deadlines are 1.2 s after entry for 31 and 1.1 s for 30 (0x1002024a, 0x10020551), strict expiry at 0x10022400–0x10022468, speed request 10 at 0x100203e0 and 0x10020580.
* **Evade**. 0x1001d7a4–0x1001d809 selects mode 2 and 22 m below 90 m 3D separation, else mode 1 and 11 m. It advances the cursor, computes heading at 0x1001a360 and writes steering before reading it back. **0x1001d8da (file 0x1d8da) compares +0x84 to 5 only for PEDO**. The class test at 0x1001d80e–0x1001d825 sends cars to 0x1001d906. Absolute written turn strictly above 0.4 far or 0.6 near selects virtual +0x154 cruise. Otherwise the speed request is 50 (0x1001d931–0x1001d9ab). The port drops the extra close-point stop for mesh followers.
* **Cursor and exit**. 0x1001a960–0x1001ac16 (file 0x1a960–0x1ac16) advances +0xa8 across oriented portal lines. The final point sets +0x99/+0x98 inside 10 m XZ. Unless +0x88 is 1, a request point at +0x8c → +0x54 inside 30 m XZ sets +0x98 and increments +0xa0. Equality with +0xa4 resets it to zero and sets +0x9a. Attack checks follow termination before the 18 m test at 0x1001d4f7. Evade consumes wrap and sets +0x16c to 2 at 0x1001d55a–0x1001d584 before the >70 m exit at 0x1001d5ee. Parent selection at 0x1001cf20–0x1001cffd preserves +0x168 on wrap. Successful search clears +0x99/+0x9a at 0x1001d429–0x1001d43f. The port keeps the evade destination fixed during follow and invalidates the cached path for re-entry. The test crosses 30 m and the range limit together, then returns to attack after the next search.
* **Mode 3**. 0x10020cff and 0x10020d23 call 0x100ea910 with horizontal direction scaled by 0x3f7ffffe. Each hit overwrites the blocked flag, including a target on ray two (0x10020d31–0x10020d78). Cell lists +0x74/+0x78 reject invalid and self at 0x100eb032–0x100eb055 and 0x100eb398–0x100eb3bb. The first also skips STRU with +0x248 or +0x24b set and CTFB (0x100eb10b–0x100eb1c7). The +0x5c sphere requires |ΔY| < 1.2r before flattening and adding 1 m to r (0x100eb4af–0x100eb4f5). 0x100eb8e0–0x100eba1c rejects negative projection or discriminant. At 0x100eb9da it subtracts a **reciprocal** square root from projection. 0x1013ac10–0x1013acdc (file 0x13ac10–0x13acdc) builds an 8-bit seed table with slot 128 forced to 255, then uses one Newton step scaled by 1.00001. Only a nonnegative, strictly closer hit replaces the previous one. A centered r=1 sphere 5 m ahead gives float bits `408ffffc`.
* **Side**. 0x10021329–0x10021348 picks +1 for +0xbc < +0x68 and −1 on a tie. 0x100213ee–0x1002144b adds the 0.3f margin before comparison, with no intermediate float store. The port widens the sum. Equal, 0.29, 0.31 and equal again give −1, −1, +1, +1. 0x1002144e–0x10021554 applies the 1.1 rad cap and requests 6 m/s.

**Limits.** AIM supplies smoothed points and a single request goal. The 30 m wrap subsumes a 10 m finish at that same goal. The adapter still approximates the portal walk, separate request arrays, evade destination search and steering bank timing. Mode 2 uses oriented box faces for vehicle and breakaway proxies, triangle normals for meshes and sampled ground for terrain. Initial overlap and corner normals can differ. Mode 3 uses port vehicle bounds and active solid geometry. STRU flag mapping, grid order, special terrain edge bits at 0x100ecb12–0x100ed253 and full x87 precision remain open.

## Frame and lifetime

The unpaused path starts at 0x100d8800 (file 0xd8800), pause check 0x100d8916. The +0x5c list aliases 0x102edd14 at 0x100cd815–0x100cd81e. Registration at 0x100d5ecf and 0x100d6640 appends via 0x1003a840–0x1003a8be. **Creation order controls the shared object pass.** There is no global class sort.

| Sequence | Verified calls |
|---|---|
| Controller pass | 0x100d89bb virtual +0x138, CAR 0x1005f6e0, then +4 validity at 0x100d89cd |
| Object pass | 0x100d8c54 virtual +0x38, +4 at 0x100d8c5f. Invalid entries release a reference, call slot 0 at zero (0x100d8ca5) and unlink the node before advancing (0x100d8da9–0x100d8e27) |
| Physics and second pass | 0x100d8e46 calls 0x101d5140, then 0x100d8ea7 virtual +0x3c and +4 at 0x100d8eb6 |
| VM and later managers | 0x100d91a4 calls 0x1000e8b0. Separate +0x58 list virtual +0x40 at 0x100d9361. 0x100d95fb → 0x100a8820, oil at 0x100d9614 → 0x101b7e10 and fire at 0x100d962d → 0x101a7200 precede 0x100d963f → 0x10078e00 on 0x102be1b0 |

| Object | Vtable VA / file offset | +0x38 evidence |
|---|---|---|
| CAR | 0x1022d4b0 / 0x22d4b0 | 0x10061030 samples oil at 0x100616ce and fire at 0x10061880, adding type 4 at 0x100618e7. +0x3c is 0x100609a0 |
| HaVIK | 0x10233bd8 / 0x233bd8 | 0x101b0bc0, lifetime at 0x101b0bf6–0x101b0c29 |
| MaGMA | 0x102341d0 / 0x2341d0 | 0x101b56a0 delegates to 0x101b0bc0 at 0x101b58f6 |
| Fire-X | 0x102320c8 / 0x2320c8 | 0x10186ed0, wreck retirement at 0x10186f1b–0x10186f38, burn removal at 0x10186f77–0x10186fb2 |
| Free rounds | 0x102330f0 / 0x2330f0 and 0x10234a60 / 0x234a60 | 0x101bd210, +0x3c is 0x1002e770 |

0x10078e44 and 0x10078e67 validate the status actors. 0x100790d7 applies damage before the time subtraction at 0x100790df–0x100790e8. 0x100796cb refreshes duration without replacing the source. The session now separates chassis integration, strip contact, existing attachments, projectile/hazard processing, VM and status damage. Oil contact grants 4.5 s even if the strip expires later that tick. Fire contact burns on its first tick. Expiring Fire-X can remove that contact before damage. A lethal slug wins attribution over an existing lethal burn. Standalone vehicle stepping still includes attachments and status. The session groups objects and integrates chassis in one pass. Older rounds interleaved with newer darts, mine order, strip retirement relative to the VM, pedestrian damage timing, per-status list order and the separation of object and physics passes remain approximations.

**Ignition and replacement.** Manual input checks the wreck and driver at 0x1005f9a2–0x1005f9f5 before 0x1005fd6b. If +0x37c is nonzero, 0x1005fa00–0x1005fad9 substitutes a fresh bank and copies only pedal, steering and +0x94. Ignition +0x24 initializes to zero at 0x100f66b3–0x100f66e5 and its reader 0x100f78f0 tests >0.75. A manual toggle on the last attached tick is ignored, then works next tick. Last HaVIK release at 0x1005f550–0x1005f5a3 checks +0x37c and controller +0x2dc → +0x138. 0x1007c5e0 checks the count and ignition, with no separate wreck test. 0x1007d7e7–0x1007d8b1 requires zero starter delay, then rand()%4 below engine +0x64 gives one second on success, three on failure. Driverless shutdown is at 0x1007cbcd–0x1007cc02. A still-valid scripted wreck can roll ignition on release but cannot drive. The simulation keeps its vehicle-local random stream. Wreck flags at 0x10067fac–0x10067fee are distinct from +4 validity. 0x1006838e → 0x1007d9a0 resets boost.

0x100d8091 checks Melee +0x198 before the +0x19c wreck mask 0x20000000 and fire/auto request bit 0x80000000 at 0x100d813e. Regeneration stages at 0x100610a0–0x10061239 remove the outgoing actor. Replacement runs at 0x10034e3e–0x10034f19. Pending cars skip local ignition. Story wrecks no longer use the arena timer. Solo arena timing, host bot requests and in-place state replacement remain port policies.

## Live Trip results

`wave128_trip_progression` loads the original MSA, MRM, SLC and bots. It advances every thread from its initial PC through ordinary `SimSession::step(FIXED_DT, …)` calls at 80 Hz. Fixtures stage poses, velocities and inputs, reduce targeted cars to zero armor and one internal HP, and lower generator HP to one. Damage, interactions, objective transitions, timers and verdicts run through simulation code. There are no PC jumps, global writes or injected results. These are headless staged runs with synchronous camera completion. Each run keeps stepping past the first announcement and asserts one locked win.

| Trip | SLC / instruction 0 in i82.zfs | Active objectives by tick | Announced → committed | successAll PC / offset |
|---|---|---|---|---|
| t04 | 0x1327710 / 0x132c25c | 40 [1], 488 [1,2], 2607 [] | 2607 → 2927 | 4693 / 0x1335504 |
| t06 | 0x1455668 / 0x145c510 | 41 [1], 800 [3], 1416 [4], 1729 [5], 2447 [] | 2447 → 2687 | 5434 / 0x1466ee0 |
| t07 | 0x14c8460 / 0x14cd270 | 40 [1], 608 [], 648 [2], 1108 [] | 1108 → 1508 | 5340 / 0x14d7950 |
| t16 | 0x164e690 / 0x1656004 | 0 [1], 314 [2], 1523 [2,5], 2167 [2,6], 2975 [2,7], 3783 [2,8], 3911 [] | 3911 → 4151 | 5410 / 0x1660914 |
| t23 | 0x192a7e8 / 0x1935210 | 0 [1], 210 [4], 800 [3,4], 1903 [4], 2750 [5], 3000 [6], 3829 [] | 3829 → 4229 | 4933 / 0x193ec38 |

Each instruction is an eight-byte opcode/operand pair. Its offset is instruction 0 + 8 × PC.

* **t04**. Handgun kills A1–A4 and B1–B3 at 676, 793, 1009, 1209, 1459, 1659 and 1859. PCs 5012/5015 (0x1335efc) count scripted deaths. PCs 5379, 5393 and 5407 control the waves. PC 4521 sets phase 3. The script checks seven deaths at 4545 or 4572 and also handles six with occupancy and 100 m checks at 4579–4590. The trace took the six-death branch. A3’s vehicle kill at 1009 did not increment global 28. At 1987, 4572 was false, 4579 true, 4583 false and 4590 false. PC 4619 set global 25 to 4 at 2151 before the final camera and CB.
* **t06**. DickieLeader and Dickie2 die at 952 and 1082. PCs 5114–5152 advance to phase 6. At tick 1600 stage Dickie3 at path 47 and the player 30 m away. PCs 6266/6273 (0x14688e0) check 50 m and 405 m. PCs 6278/6282 save handle 5 in global 22 and set phase 7. Teleports 5272/5280 precede phase 8 and the 4 → 5 objective change. After staging the player at path 45 at 2150, both 300 m checks at 5362/5370 return false at 2231. PC 5397 sets phase 9 at 2319. In `wave128_t06_no_survivors` killing all five instead reaches PC 5213 at tick 1416 (0x14667f8), `failAllObj(3,9)`, global 26 = 5 and one locked **loss at 1656**.
* **t07**. Approach C1 at 190. C1–C3 die at 202, 322 and 442. After the empty interval, shoot realRank at 850 (kill at 852). PCs 5275/5280 test occupancy and death. PC 5288 (0x14d77b0) destroys drillVehicle. PC 5297 sets global 47 to 5 after CB at 980.
* **t16**. Present the first key at 20. With input on tick zero, thread 0 (entry 4215) can take isKeypress at 4251 (0x165e4dc) and set phase 2 at 4262 (0x165e534) before guard threads at 5780, 6008 and 6178 observe phase 1 in the port. Retail scheduling of that race remains unverified. Approach DedSSSCar at 150. Fire on successive active Broncos from 640 through 1520. Twelve kills advance global 81 to 12. PCs 5241, 5271 and 5285 test the count. Global 52 reaches 5. PCs 5298, 5320, 5349 and 5380 reveal timed objectives alongside 2.
* **t23**. Exit at 150 and use Switch1 and Switch2 at 210/310 (PCs 4560 and 5841). Visit path 37 at 600 (5454, 0x193fc80), when 5841 reads Switch2, and path 28 at 700 (7457, 0x1943b18). Shoot twelve TurretPower objects at 800–1900. PCs 7432/7435 (increment at 0x1943a68) feed global 94, reaching twelve at 1902. PCs 4801/4818 complete 3. Use Switch4 at 2750 (4849). PCs 5941/5945 and 5981 test 75 m, the switch and 10 m. Reboard at 3000 and approach path 15 at 3700. PCs 6025/6030/6036 require 30 m and the vehicle saved by 5863 in global 20. PC 6041 sets global 74 to 3.

A disposable diagnostic build logged selected builtin PCs, conditions and globals. Its nine progression and loss rows matched the uninstrumented native debug output. The same fixture retains t03, t12 and t24 wins at 977, 1400 and 2049. The five continuations did not establish a separate VM opcode or collider defect.

## Wave 128B host hooks

Consume the single committed `SimEvent::MissionResult` and keep stepping during CB, camera waits and empty objective sets. Preserve simultaneous objectives and refresh after the complete pass. Forward actual key edges, on-foot interaction, handgun fire and boarding. Avoid synthesizing a skip at mission creation, especially on t16. Keep the original vehicle identity for t23. Render wrecks independently of ignition and reserve arena respawn input for Melee. No new host API is needed.

## Verification

All Rust formatting, builds, tests, tracing and WASM runs used `i82-builder:latest` with 48 CPUs on `dave@192.168.1.252`, workspace `/tmp/i82-build-w128a`, registry and target volumes `i82-cargo-cache` and `i82-target-cache`. Both mounted archives under read-only `/tmp/i82-build-w17/.game-data/i82` matched the local hashes. The test copy and local sim sources matched by checksum. Local `git diff --check` passed.

* `cargo fmt --check -p i82-sim` and `cargo clippy -p i82-sim --all-targets -- -D warnings` passed. Workspace `cargo fmt --check` reported seven diffs outside scope in i82-formats (ascii/def.rs, mod.rs and msa.rs), i82-render (lib.rs and scene.rs) and i82-server (lib.rs). Those files were left alone.
* `cargo test -p i82-sim` passed **411 tests** in 418.03 s, with zero failures, ignored, measured or filtered tests and zero doctests. All seven Wave 128 fixtures ran.
* **Four-build replay**. The Wave 127 selection of 62 tests plus `wave128_cursor`, `wave128_object_order`, `wave128_probe`, `wave128_reverse`, `wave128_story_wreck`, `wave128_t06_no_survivors` and `wave128_trip_progression` gave **69 passes** on each native build. Native debug and release used `cargo test --offline --locked -p i82-sim` with the selected names, `--nocapture --test-threads=1`, in 11.05 s and 8.80 s respectively.
* A temporary cdylib under the target volume exported the same fixtures from a source copy using `cargo rustc --target wasm32-unknown-unknown --lib -- --cfg test` in debug and release. Node 18.20.4 instantiated each fixture separately. The test loader used an in-memory VFS populated from the mounted i82.zfs, mrm.zfs, DLevel and AIS files. All eight Trip wins and the loss were present on WASM too.
* All three `cmp` comparisons against native debug passed. Each LF-terminated stream contained **253 rows, 16,344 bytes** (168 MISSION, 76 DAMAGE, eight Trip rows and one t06 loss), SHA-256 `822590d72cf2a1f59265b28e4477b9da85a9c731db8c83652697e281cea69adc`. Equality covers these outputs and assertions only.
