# Wave 143A — Retail cheats, alternate dialogue, pedestrian landings and Instant Action equipment

Baseline `cef984d5c5944a9286f2de96bee17c8e81c95e29`. This covers sections 1.1, 1.2 and 6 of the lost features audit and finding S2 of the gap audit. Evidence comes from static x86 disassembly, the supplied assets and the sim tests. No retail process was run.

Three details affect how to test this work. LOVE requests another target before every kill, so a lone already-selected enemy survives. Retail registers NUKEME even when it skips the other eight handlers. The garage limits purchases, while the sim can instantiate a more heavily equipped scripted car.

## Evidence and conventions

Both images load at `10000000`. Addresses are hexadecimal VAs in the unpacked sim unless marked shell. Structure and archive offsets are hexadecimal. The shell uses the expanded sections and the archive uses the ZFS directory procedure described in [Wave 142](PARITY_AUDIT_WAVE142.md). I followed the registration arguments, virtual dispatch tables, jump tables and data references with Intel-syntax objdump.

| Supplied input | SHA-256 |
|---|---|
| `.game-data/re/i82sim.unpacked.dll` | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| `.game-data/i82/I82ShellDll.dll` | `ca540b9d2bc19fe4721b1c63cb78549af3fd8fe1f9df7d90b552f47db25dc0cd` |
| `.game-data/i82/i82.zfs` | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |
| `.game-data/i82/readme.txt` | `6304360d0e751843ed5a671ee5a2594dd53bdf9cb3b22b23eb54bab79005fc97` |

## Cheat entry and dispatch

`100f41b0–100f427a` scans 256 keyboard bytes for the high bit, ignores scan codes `1d/2a/38`, latches at `+0c` and retains up to 15 characters at `+110` with length at `+124`. The sim accepts a completed code, trimmed and ASCII case-folded. Keyboard collection remains a host responsibility.

The registration helper is `100f4480`. At `100f400e–100f4047`, settings `+198 != 0 && +1ac == 0` branch directly to `100f40dd`. This leaves the last registration reachable online. By request the port blocks **all nine** when `local_peer_id.is_some()`. Attaching a peer also clears queued cheat effects, toggles and per-actor cheat guards. Scripted invincibility is independent.

| Code | Registration | String | Handler | Effect |
|---|---|---|---|---|
| KISS | `100f404d` | `10274348` | `100f4c00` | Destroy the selection, no fallback |
| LOVE | `100f405f` | `10274340` | `100f4c20` | Select and destroy eligible enemies in a synchronous loop |
| CUDDLE | `100f4071` | `10274338` | `100f4cb0` | Toggle USER protection |
| HUGS | `100f4083` | `10274330` | `100f4cd0` | Toggle teammates individually |
| CARESS | `100f4095` | `10274328` | `100f4da0` | Refill mounted weapons and special banks |
| IMLAME | `100f40a7` | `10274320` | `100f4c90` | Request a mission win with text 83 |
| SYRUP | `100f40b9` | `10274318` | `10049040` | Strand other vehicles |
| MRFREEZE | `100f40cb` | `1027430c` | `10049070` | Suspend other vehicle, bunker and pedestrian updates |
| NUKEME | `100f40dd` | `10274304` | `100f4c50` | Destroy the current USER body |

### Targeting and destruction

* KISS uses `100f4be0` to get USER PEDO (`102edd0c`), virtual `+114` (table `1022e9c8`, function `10091640`). `100b6b00–100b6b79` returns on a null selection at `+08` or the network guard. Otherwise virtual `+f4` (`10091660–10091689`) resolves PEDO `+3bc` to the occupied body or self. Virtual `+88` dispatches to CAR `10067f80` (table `1022d4b0`) or PEDO `1009a7f0`. There is no team or proximity search here.
* LOVE at `100f4c24–100f4c48` calls the selector with `1,1,1`. `100b6f30–100b6f4a` forwards the last two arguments to `100b6bc0–100b6dff`. `100b6cb6` skips the current pointer **before** validation at `100b6cca`. `100b61a0–100b62fb` excludes self, non-PEDOs, unseated or wrecked bodies (bit `20000000`) and checks the engine via `+3b4` (`+64` nonzero, `+61` clear, `+68` set). For USER the XZ distance squared must be strictly below 300² (`100b5ba4`, `100b6140–100b6190`, shooter exception at `100b6212–100b62a1`).
* `100b6f50–100b6ffe` distinguishes nonzero opponents and handles Melee with fewer than two teams. For a selection on the same side, virtual `+128` (`100984c0–100984ef`) tests age `+39c` against 3 seconds (`1022e970`). Prefer the next recent entry, then the nearest remaining candidate by 3D squared distance with initial bound 1e10, then wrap to the first recent entry. `100b6de3` selects via `100b5cf0`. The return at `100b6df2` controls the next destruction. There is no inter-kill timer.
* The port traverses cars followed by visible mission artillery in stable object order for LOVE. Solo free-for-all drivers share team zero in this sim, so they count as opponents for LOVE and receive no HUGS protection. KISS consumes the existing target ID, including a bunker ID if supplied. The ordinary target-cycle UI still enumerates cars. Scripted bunker death removes the collider through the existing destruction path.
* NUKEME gives USER as its own source through `10082250–100822fc`, setting `+208` and dispatching `+88`. PEDO `1009a7f0–1009a847` requests state 22 unless `+3a8` sends it to death at `1009a850`. The port uses its existing on-foot death and respawn flow. Vehicle destruction is immediate. The usual car death blast and ordered destruction events pass into the next step once for damage and scoring. There is no area search around the player.

### Protection, inventory and result

* `100823a0–100823db` switches `+1a4` between 0 and 1, leaving other values alone. CUDDLE uses the current actor at `102edd1c`. HUGS at `100f4ce4–100f4d9c` walks `102ee14c`, compares team `+194` and excludes the current actor. The sim keeps cheat protection separate from mission flags, including for bunkers and walkers. CUDDLE follows the player out of the car. Neither toggle restores lost health or grants ammunition.
* CARESS requires `VHCL` (`5648434c`) and calls the loadout at `+370`. `101cbbc0–101cbc3a` walks weapon count `+14`, pointers `+20`, virtual `+a8`. Table `102331d0` reaches `101a0d50` (`+170 → +174`), table `10233528` reaches `101a4210` (also `+22c → +228`). Five specials at `+58` copy `+18 → +14`. Slots refill to maximum with the current cooldown preserved. NO2 gets ammo only.
* IMLAME at `100f4c93` routes text 83 (“Cheater!”) through `1013bee0` and passes 1 to `100f0130` with the state-5 gate at `100f0136`. The sim uses the existing mission result lock. An already locked result stays locked. Melee gains no kills or cash.

### Motion switches

SYRUP uses `102a9254` (getter `10049060`) and MRFREEZE uses `102a9258` (getter `10049090`). Both reset at `1004916c–10049179`. For a non-USER bunker SYRUP sends zero to `100c22d0` at `1004fc6f–1004fcbd`. CAR `1006242b–10062465` passes −1 and clears `+330`. `10063a9f–10063b17` takes the same path as flag `400000` and zeroes motion via `10102140` and `10102290`. The sim zeros chassis velocity, angular velocity and speed while allowing weapon clocks to advance. Mission artillery already has a fixed base.

MRFREEZE bypasses non-USER updates in BUNK at `1004fc05`, CAR at `100612df` and PEDO at `1009506f`. Frozen vehicles preserve velocity and skip integration, bot control and weapon updates. Mobile and frozen actors use the existing contact solver with zero inverse mass on the frozen side. Artillery and script walkers skip their updates. Neither switch scales the simulation clock. The VM, world, existing projectiles and external damage still run, so scripts and world changes can affect these actors.

## Hidden dialogue setting

`10008dba–10008dbf` reads config `102edd18 +134`. `10008e43–10008e8b` checks the final three letters against `wav` at `10241514` via `102110d0`. In `10008e8d–10008eef`, the table at `+108` uses stride `54`. At `10008eae–10008edb`, byte 5 equal to `61` or `41` becomes `78` (lowercase x). The entry has a marker at `+50` set to 1.

Case-folding the supplied `Data/VO` filenames gave 35 matching pairs and 11 x-only recordings. The sorted `VO_PAIRS` in `mission.rs` contains only stems with both recordings. The pure resolver accepts a bare script token or a .wav filename and preserves the other bytes, including extension case. Disabled, unknown, short, non-WAV and x-only inputs pass through. The switch is applied at emission so it can change between lines. The original VM strings, CB duration and priority remain intact. The four builtins `cb`, `cbPrior`, `cbFrom` and `cbFromPrior` share `MissionAction::PlayVoiceOver` and `SimEvent::MissionVo`. There is no separate PlayVo event in this crate.

## PEDO airborne and touchdown states

The entry dispatcher at `1009919c–100991b8` indexes `1009a2d9` by state minus one. Update dispatch at `10098673–1009868f` uses `1009905e`. The clip indices come from the table at `1026eec8`, rows 16–18 at `1026ef08–1026ef10`. PEDO reads offsets `40/44/48` through `+420` and calls `1010e180` on `+748`. The durations below are the Handle position track endpoints in `taurus.sbx` (archive `+1c79b58`, Handle `+1c79dc9`).

| State | Entry | Update | Clip and mode | Archive endpoint | Duration and sim behavior |
|---|---|---|---|---|---|
| 9 Falling | `100991f3` | `10098982` | 1, mode 2 | `+1c79fd8` | 0.8 s loop until touchdown |
| 10 Landing | `1009924c` | `10098fc7` | 3, mode 0 | `+1c7a05c` | 0.733333 s, 59 updates at 80 Hz |
| 11 Collapse | `100993d3` | `10099056` | 2, mode 0 | `+1c7a01a` | 0.466667 s, 38 updates then hold |

1. State 9 records Y from `+44` at `+358` and sets `+354` to 1. The update queries support through `100de4c0` at `100989a8` and writes support height at `100989cc` before forcing state 10. Measuring against an overshot integration point can misclassify a borderline drop.
2. `10099258–1009930e` tests **drop > 6 m OR vx² + vy² + vz² > 100 m²/s²** before clearing velocity (`1022e988/1022e98c`, damage path with `+16c == 0`). Equality alone survives. `1009a850–1009a8d8` sets dead flag `20000000` at `+19c` and encoded −1 at `+f8`. The sim represents death as zero health. There is no graduated fall damage. `10099313–10099349` redirects to state 11.
3. A survivor clears `+208` at `1009934b–10099382`. The DLL zeroes velocity at `10099387–100993ce`. The port clears vertical speed at contact and all velocity for a fatal fall. It preserves surviving horizontal control during the animation for compatibility with the existing Wave 107 traversal test. The override does not lock input. A protected player recovers instead of remaining collapsed.
4. `10098fc7` requests idle through the `+348` bit `10` gate at `1009910c–1009913d` (animation update `100922c6`, `1012dd64–1012de74`). The sim substitutes the measured clip duration for this completion signal. State 11 holds the end pose while the body remains present. Respawn clears the override and takeoff height. Existing mission and death rules determine when the body disappears.

## S2 — Instant Action equipment

The shipped readme lines 434–441 limit Instant Action and multiplayer cars to one non-armor shield and two specials. The shell and sim have different roles.

* Shell `1001ef50–1001ef7c` lists 25 weapons (type 0), 10 specials (type 1, `100e6b20`) and seven shielding entries (type 2, `100e6f08`). Armor comes first. `100294d0–1002951e` counts installed type 2 entries with nonzero index through `10029270` (mask 7) and `10006a90–10006ab9` (type `+2c`, index `+24`). `10029520–10029577` counts type 1 entries.
* Shell `1000b52f–1000b573` tests class `+12c` (also `1000e681`, `10013079`). For ordinary classes the shield threshold is 1 and the special threshold is 2 (`ffffd8f2 + 2710` with 32-bit wrap). The −1 path at `10010952` uses 2 and 10,000. `1000b604–1000b656` disables the relevant garage tile when the count reaches the threshold.
* Sim `1005d11c–1005d247` walks shield names, including Acid. `1005d308–1005d331` counts specials by name through `101c45d0`, then `1005d33b–1005d3a4` populates five banks using the copy counts. This code imposes no global two-entry cutoff.
* Dover's `litstock.vdf` at archive `+8f85c0` names `colightn.cdf`, has an empty Weapons section and supplies no specials. The extra SuCCLeR came from the port's starter fallback order of NO2, flare, SuCCLeR. The new Melee starter keeps NO2 and flare, then displays them in bank order (flare, NO2).

The chosen conversion for a prebuilt over-limit arena loadout keeps the first non-armor retail shield and the first two retail special entries in source order **before** merging duplicate banks. This ordering is a port decision because the shell prevents an extra purchase. Armor, cut Acid shielding and specials outside the five stock banks retain their independent slots. The initial non-mission arena player and generated roster use this policy. Later solo changes and custom cars use it while no peer is attached. An arena subsequently connected to multiplayer keeps its initial loadout. Attached-peer replacement, raw VDF/catalog construction, placed actors and scripted Trip/training sessions retain their existing paths. The simulation uses the presence of a mission runtime to distinguish scripted sessions. No host garage or network validation code was changed here.

## Wave 143B host hooks

1. Pass completed input to `SimSession::apply_cheat_code(&mut self, raw_code: &str) -> String`. Display the returned status once. Accepted commands also write the feed, with localized text 83 for a successful IMLAME. Read the locked mission result immediately. Continue consuming step events for explosions, deaths and scores. Do not add a second local blast or score. Attach the online peer before accepting commands. `cheat_syrup` replaces the old slow-motion flag. The unlimited-ammo flag is gone.
2. Set `session.profanity_vo` on session creation and option changes, default false. Play `SimEvent::MissionVo { clip }` as received via case-insensitive lookup. For a host-only script preview, call `i82_sim::resolve_profanity_vo_clip(name, enabled)` once. With a partial or modified installation, fall back to the original a recording if the known x file is absent. The pure helper knows the supplied disc inventory and performs no runtime I/O.
3. Read `session.pedestrian.anim_state.clip()` before ordinary gait and roll selection. On `Some((index, seconds))` sample the rig at `anim_time` seconds, or `anim_time / seconds` for a normalized sampler. Only `i82_sim::PedAnimState::Falling` loops. Clamp Collapse to the final pose while visible. On `None` resume normal locomotion. The sim owns the time and transition decisions.
4. Count fitted garage entries before bank merging. Exclude Armor and cut items. Grey out further retail selection at one shield and two specials for arena builds. Show the actual banks from the session and leave scripted and cut-item loadouts intact.

## Regression coverage and verification

Seven new fixtures in `crates/i82-sim/src/mission/wave143.rs` follow `wave141_sources` and precede `wave67_t11_chip_ejection_and_replacement_from_startup` in the native runner's module order.

| Fixture | Coverage |
|---|---|
| wave143_bunkers | Real T14 t01 shooter, freeze, KISS, LOVE, death and collider removal |
| wave143_cheats | Selection, separate mission guards, refill and cooldown, no Melee bonus, car and foot deaths, one-shot events and all nine MP rejections |
| wave143_garage | Real m03 starter, duplicate NO2 copies before merging, uncapped catalog, armor, shields and cut items |
| wave143_landing | Falling, survival, lethal drop, 59/38 ticks, protected landing and respawn reset |
| wave143_motion | Preserved frozen velocity, stranded velocity, weapon cooldown, unscaled time and walker pause/resume |
| wave143_targets | Selected-only stop, strict 300 m boundary, engine gate, victim order and solo free-for-all |
| wave143_voice | All 35 pairs, opt-out, absent partners, mixed case, UTF-8 and CB emission through a script |

The existing Wave 141 fixture also checks the locked mission win and exact “Cheater!” feed. The pedestrian boundary test covers exactly 6 m, exactly 10 m/s, the next representable height above 6 and a diagonal impact above 10 m/s. A directory comparison independently matched all 35 allowlisted stems.

All Rust commands ran inside `i82-builder:latest` on the remote 48-core builder. Final verification used the disk-backed mirror `/var/tmp/i82-builder/work/w143a`, the read-only mount `/var/tmp/i82-builder/data/i82:/work/.game-data/i82:ro`, the target cache volume and `/usr/local/cargo/bin` on PATH. The toolchain was rustc 1.97.1 and Node v18.20.4.

Native debug and release used `cargo test -p i82-sim` with the fixture filters, `--test-threads=1 --nocapture` and a comparison of the actual test names. The first harness order put the new tests too late. I matched the WASM export list to the actual native order and reran both WASM profiles. A disposable copy of the Wave 142 harness exported the seven new tests with `cargo rustc -p i82-sim --target wasm32-unknown-unknown` and `-- --cfg test`, adding `--release` for release. Each fixture ran in a fresh instance with the same archive, roster and loose variant imports as Wave 142.

The ordered main and supplemental lists have SHA-256 `eedd5b6694e6d61ac2737ae83034bb83811a5280fdeeb6803156eeca249b7f62` and `96d5259f112acd81abe2e8def5c630b6d367a2e41dae541b3f09e10be7186080`. The comparison used LF-terminated rows beginning with `MISSION `, `DAMAGE `, `Trip ` or `t06 `. Both streams matched byte for byte with `cmp` across all four runtimes. Removing the seven rows containing ` w143 ` reproduced the Wave 142 main file. The supplemental bytes also matched Wave 142.

| Stream | Fixtures | Rows | SHA-256 on native debug, native release, wasm32 debug and wasm32 release |
|---|---:|---:|---|
| Inherited main | 153 | 407 | `7a161412430a92b8d307d5358fc5ff7d31d0965f807fa53b1f468b9b7e785916` |
| Wave 143 only | 7 | 7 | `93ce5c769f17cd1e0c57c3b24a252c31ca11fc8a02177cc24cd2307fb77420b2` |
| Extended main | 160 | 414 | `b35c876bd86de9b87b26d9535c3b7c48833c726220ad066e65bd7346b63ac71e` |
| Supplemental | 6 | 13 | `f810477a86d5af73225782f512d3a3f5c15e4cfb4fed8e75ce3b41b7a5cb35f1` |

* `cargo fmt -p i82-sim --check` passed.
* `cargo clippy -p i82-sim --all-targets -- -D warnings` passed.
* `cargo test -p i82-sim` passed 491 tests in 267.94 s, up from 484. There were zero failures, ignored or filtered tests and no doctests.
* `git diff --check` and a whitespace check of the new files passed. A checksum-based dry run found no differences between the local sim and the final remote mirror.
