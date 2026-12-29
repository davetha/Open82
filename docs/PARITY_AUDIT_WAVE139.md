# Wave 139A · Wrecks, AI controls and camera input

Base `10934ed52fe6f494a17f0c8b31d39064b765fa60`. Static analysis of the supplied unpacked x86 DLL and data, with executable tests of the Rust port. No retail session was instrumented. The biggest gameplay change is that a dead CAR continues falling and scraping while other cars pass through it. Two Trip rows change as a result. Primary fire now follows the side-window input. The AI audit found no support for adding a global difficulty multiplier to weapon skill.

## Reading the evidence

PE addresses below are hexadecimal VA/file-offset pairs in compact form. Remove the leading `10` for the exact six-digit file offset at either end of any range. For example `100306dc–10030701` means VA `0x100306dc–0x10030701`, file `0x0306dc–0x030701`. The section starts are .text 10001000/001000, .rdata 1022b000/22b000 and .data 10240000/240000. Pointers to runtime storage identify the virtual slot, not a captured runtime value. Field displacements, masks and table IDs are hex. Times, distances, script arguments and test ticks are decimal. The payload index below gives absolute archive offsets and raw byte hashes.

| Supplied input under .game-data | SHA-256 |
|---|---|
| re/i82sim.unpacked.dll | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| i82/i82.zfs | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |
| i82/mrm.zfs | `804bb3006af00f976939c933c591429fb3fb95b411e0c05ac372383b1d12f114` |

## CAR destruction and retirement

1. The CAR vtable at `1022d4b0` has +88 at `1022d538` pointing to `10067f80`. Script `destroy` (string `10240ff4`, decimal ID 92, `1000c49b–1000c4da`) invokes that slot. `10067fac–10067fee` tests then sets +19c mask 20000000 once. +4 at `1022d4b4` still reads object validity at +8 via `100013e0`. The driver path is `10068271–100682b1`. The held object at +2f4 gets +114 at `100682bd–100682ec`. The rest requires mask 40000000 via `100682f2–10068306` and `1007f960–1007f981`.
2. `10068365–1006838e` includes the boost reset at `1007d9a0–1007d9dc`. Sound stops at `10068422`. +58(1,1) at `10068439` goes through `1004c5b0` to the +c4 flag at `1010e080–1010e0a5`. The +174 collision object leaves the manager at `1006843c–1006844f`. Follow `101d4de0` through the list removal at `101d4e19–101d4ede` and cell walk at `101d4f22–101d4fdd` to `100e0800–100e0824` and the +78 removal at `100edf90`. Restoration at `10069650–100696e4` clears the wreck mask and registers again via `101d4ab0`.
3. The call at `1006845a` enters `10069770–1006986b`. CRT rand modulo four selects the vector in `102babd0` initialized at `10055273–100552e1`. The signs of (π/8, 0, π/16) in order are ++, +−, −+, −−. Two separate draws from `1013b6b0–1013b724` are masked to 15 bits **before** division by 65535. Replace spin with the vector times (2 + 2u), preserve XZ and set Y to min(20, old Y + 6 + 6v). Constants are `1022d3f8`, `1022d28c`, `1022d40c`, `1022d2f4`. Setters are `10102140` and `10102290`. The port uses isolated deterministic draws derived from actor ID and damage state. Retail global draw ordering and x87 rounding remain approximate. Peer snapshots retain the sending owner's velocity.
4. `1006845f–10068489` calls `10082300` for attribution and `10079aa0` at CAR +40 with radius 7.5 and damage 2500. See `10079b37–10079bfe` for filtering and `10079dc1–10079dd3` for falloff. Script destruction now feeds the same bounded death-blast queue and downstream blast processing once per visible victim. The port uses an unattributed script blast and mission visibility as a proxy for the active flag. Exact owner mapping and inactive-actor effects remain unverified.
5. Inventory +370 is walked at `10069624–10069630` → `101cc370–101cc3be` → `101c91a0`. Fire-X invalidates at `10186ede–10186f38`. Existing burn entries check participant validity at `10078e30–10078e86` and expire via `10079890`. Damage rejects a wreck at `1007918d–100791a5`. Attached darts still have their own lifetime test at `101b0bcf–101b0c29`. No unconditional damaging fire timer or blanket status clear was found at death.

### What can still touch a wreck

The ray walk at `100eb343–100eb398` uses the cell list, with the mode-2 test at `100eb567–100eb5b6`. Removal above explains why no separate death test is needed in every ray. The sim now excludes wrecks from pair impulses, cutter obstruction and AI probes. Ordinary bullet, missile and splash candidates already require active actors in weapons.rs. A live empty car retains its body. A driverless wreck cannot be pushed by car contact or boarded. `1009dd55–1009dd76` returns false before the two door checks at `1009dfab` and `1009e140`.

New selection rejects wrecks at `100b61f5`, `100b6369` and `100b63e5`. Already launched seekers can still guide toward a valid object. `101ad347–101ad37e` checks +4 and `101ad55a–101ad571` calls +ac. IR passes 1 at `101b05b4–101b05d1`, bypassing the wreck check via `100bf5d7–100bf614`. Radar passes 0 at `101c3ac4–101c3ada`, bypassing it via `100bf537–100bf574`. Proximity, countermeasures and actual collision are separate decisions. Existing Wave 127 tests cover this distinction.

### Ground contact and the 30-second clock

- `10062097–100620df` takes the wreck path at `10063690`. `1006378b` calls `100607f0`, enabling all eight corners at `1006081c–10060843`. `100637c2–10063837` uses the contact flag +74c and the existing body +1e4 mass at +34. No replacement mass was found. Corner springs at `100648e0` precede pass one at `10063850`. The drag path `10063858` → `10064490` skips the wheel calls at `10064541–1006459d` and reaches pass two at `10063871`. `1006387b–1006388c` calls the corner-contact limiter `100651c0–1006526e` (threshold 2, increasing speed scaled back to 0.8 of the previous value, `1022d240`, `1022d260`).
- `10064bc0–10064f10`, particularly `10064c29–10064c51` and `10064ebd–10064ede`, uses tangential point velocity. Above squared speed 0.01 the opposing magnitude is 4 × load × min(1, speed × 0.05). Wrecks skip the orientation factor. Existing scrape and drag math remains. The sim now unloads springs at the wheels, clears stale tire cues and braking, stops wheel spin updates and uses corner support for grounding. Exact rest pose, sleeping, water and detached-piece interactions remain unverified.
- `10030582–1003058e` skips nonlocal records through `10039390–100393b4` (record +8 versus `1003d000`). `10030594–10030606` requires the +4 actor, death bit, mask 00400000 and null +2f4. See `100399a8–100399ef` for vacant records and `100be6bf–100be6d7` / `100be8bd–100be8cf` for boarding and exit. A negative record +60 starts the clock at `1003060c–10030684`. The fallback time conversion uses 0.001 at `1022c830`. `100306dc–100306f0` compares timestamp + 30.0 (double `1022c858`) **strictly less than now**. Equality survives. `10030701` calls `10080830` and `1003071a` removes the record through +14.
- The local Melee adapter uses unoccupied, nonremote wrecks outside regeneration, with Potato/Trout ownership as the held-object guard. The first eligible observation starts at zero. At 80 Hz the next 2400 ticks survive. Holding an objective skips removal without resetting the timestamp. Retirement hides the slot, clears threats and retires emitters, preserving score identity and replacement bookkeeping. This clock is local and transient across serialization. The roster is not a one-to-one retail record list. No universal Trip cleanup or timeout for an occupied player awaiting respawn was added.

### Debris for presentation

| Path | PE evidence and effects |
|---|---|
| Radial burst | `10068594–10068636` emits 16 type-10 hex effects at 22.5° increments and speed 8 (`1022d3ec`, `1022d31c`). |
| Optional hulk | `10068640–10068661` looks up `frm-H_HULK` (`1026cef8`) on +204. `1006868a–1006869b` constructs (15, 0, node). `100686ce–100686fb` composes node +20 with CAR +1c. `100686fd–10068778` gives (0,5,0) and three signed draws divided by 32768 times 0.628318548 (`1022d3f0`, `1022d3f4`). Parent velocity is added at `1006884c–10068886`, then launch at `100688c5` and registration at `100689b7`. |
| Four separate parts | `10068a21–10068ae5` loops four times using +28, (5, 0f, part) and `1006c880`. Parent velocity, launch, registration and +58(1,1) are at `10068ffd`, `10069087`, `10069179`, `100691ee`. Exact part-to-model mapping is unverified. |
| Chunks | `100691fa–10069235` looks up `frm-H_CHUNK` (`1026c83c`), descends +5c and follows +58 siblings via `1006961f`. `1006923b–100692e3` uses (10, 0f, node) and X/Z signed draws × 4/32768, Y masked draw × 15/65535 (`1022d350`, `1022d3fc`). Add the node +44 direction normalized to 4.999999523 (`10069345–100693ce`, `1022d408`), three signed spin draws × 6.283185482/32768 (`100693d7–10069437`, `1022d404`) and parent velocity at `10069453`. Launch at `100694cc`, register at `100695be`. |
| Lifetime | `1006ca50–1006cb38` initializes elapsed +164 and lifetime +168. Type 0f adds the +16c effect via `10185ea0` with 1.5 and callback `1006d320`. `1006cd17–1006cd53` clears +8 once elapsed exceeds a positive lifetime. `1006d157–1006d166` increments elapsed. At terrain contact `1006cf2f–1006d038` reverses XZ on ascent, otherwise snaps Y and multiplies vertical speed by −0.5. Below rebound speed 5 it stops motion (+170). Constants are `1022d680`, `1022d688`, `1022d68c`. |

The sim represents the live wreck and blast. Separate rendered debris, effect trails, exact node transforms and their visibility are host work. No independent collision damage from these pieces was established.

## AI and scripting

### Selection, steering and the trigger bank

At `100253f0–10025426` the selector reads CAR +2dc → +1c → word 0. The event is descriptor +e4 + index × 1b0. Candidate count is +18, IDs start at +1c, weights at +5c + profile × 40 and totals at +19c + profile × 4. `100250c0` builds totals. `10025440–1002550e` draws modulo the sum, calls `100252f0`, tests candidate +18 and discards a rejected weight. The initial terrain event at `10242b1c` (descriptor `10242a38`) lists 9,4,7,8,d,0,0. Both trailing weights are zero throughout. The mesh event `10246074` (descriptor `10245f90`) lists a,4,7,8,d. Its nonzero weights are 59/49/39/29/19 for a and 1 for 8. Ordinary time-up tables `1024723c`, `102495cc`, `1024a794`, `1024b95c`, `1025007c` list 4,7,8,d,9,a.

- **Circle.** ID e at `10251160`, registered at `100191a0–100191ad`, flags and event count zero. Entry `10022cb0–10022d84` writes now + 30 + rand modulo 5 (+158 → +d0, double `1022c3f0`), calls `100265d0` with a null target, clears +130 and writes 1 to CAR +52c. Drive `10022d90–10022de0` asks for speed 10 via `10026f10–10026f52` → CAR +144 (`1006a1a0`) and heading atan2(+34,+3c) + 1 radian (`1022c380`) via `10026f90–10026ff6` → +148 (`1006a280`). It has no independent aimed-fire command. The selector returns e on a zero sum at `10025430–1002543b` or exhaustion at `100254da–10025513`. Some handler records, e.g. `1025240c` and `102535d4`, name e, but `10024c86–10024cb9` pops nested handlers before base reselection at `10024cbb–10024cf5`. No normal attack row above draws Circle directly. No verified all-rejected case for the port's valid rows, so no speculative orbit, timer transition or mapping of an invalid profile to Circle.
- **Ram Only.** `10248320` has ID 6, flags 2 and the same +5c entry as Ram at `10247158`. Registration `10018fd0–10018ff6` leads through `1022b850` → `10018f90` → `1001f9a0` selector 0 and matrix `1022ba70`. `10022a20–10022acd` writes now + 7 (`1022c438`), installs the enemy, clears +130 and writes CAR +52c = 1. The event count at +e0 is zero. The three +8c interrupts at `102483ac` call `100205f0`, `10021ee0`, `100208b0`. Forced Ram therefore keeps the shared steering, targeting and normal fire checks across the unused deadline. No draw or automatic seven-second exit.
- **Min/Max Mesh.** `1024ca40` has ID a, flags 3, update `1001d000`, entry `1001ce00`, zero +e0 events. `1001ce65–1001ceaa` sets now + 14 + rand modulo 4 (`1022b9e8`) and installs the enemy. `1024cacc` lists `1001cf20` and `1001cf90` for b/c. Attack `1024dc08` and evade `1024edd0` update at `1001d9c0` and `1001d630`. Attack tests follow termination first (`1024dcec`, `1001c3b0`), then strict 3D distance squared < 324 at `1001d480–1001d507` (`1022b9f8`). Evade checks wrap before > 4900 at `1001d55a–1001d5fe` (`1022ba00`). Equality retains the child. The port keeps its AIM route adapter, including the projected escape waypoint and approximate search/follow behavior. It does not redraw on that deadline.
- **Guns.** Controller +1c → +c initializes to 1 at `100256fd`. `10026845–100268d2` iterates slots, compares +194 teams, supplies rate 0.2 and that separate skill, tests +b4 and invokes +ac on success. `101c2e39–101c2e91` accepts three CRT draws modulo 1000 summed ≤ 500 × rate + 300 (`10234834/38`), hence 400. `101c30eb–101c315e` uses closest approach along the actual bore via `101c8df0`. Add (draw modulo 1000 − 500) × (1 − skill) × 1.1 × 0.0005, floor at zero and require < 4 seconds (`10234800`, `1023483c`, `10234840`, `10234848`, `10234810`). `101c345c–101c34f5` checks a raised ray and writes the 1.3 s latch for classes 1 and 2. Changing a weighted tactic does not directly twist a fixed bore or rescale this gate.

### What the configuration actually reaches

The built-in jump table base is `1000dffa`. Each descriptor supplies a decimal index multiplied by four.

| Name | Descriptor / string / jump slot | Consumer |
|---|---|---|
| setSkill | `10240bec / 10240fa4 / 1000e186` (99) | Direct to the common exit `1000dfcc`. No assignment. |
| setAgg | `10240c34 / 10240f68 / 1000e1a6` (107) | `1000baaa–1000bb25` writes argument minus one to the profile word, default 4 at `100256ea`. |
| getDifficulty | `10240da8 / 10240dc0 / 1000e21a` (136) | `1000df97–1000dfca` copies settings `102edd18` +138 to the destination. |
| setArtillerySkill | `10240d24 / 10240e54 / 1000e1ee` (125) | `1000d825–1000d89b` checks BUNK then stores the second argument × 0.2 (`1022b574`) at +530. |
| destroy | `10240b98 / 10240ff4 / 1000e16a` (92) | `1000c49b–1000c4da` dispatches +88. |
| camSetFOV | `102409d0 / 1024118c / 1000e0d2` (54) | `1000ab7b–1000abb0` stores signed argument × 0.01 (`1022b558`) at +18. |

**Aggression has a real parser.** String `1026fbfc` at `1026fb38` has token 50 in table `1026f790` registered at `100cd307`. Broad dispatches `100d0f9c–100d0fc0`, `100d390c–100d3930` and `100d42c3–100d42e7` fall through for that token. The actor reader `100d98b0` is different. At `100d9981–100d9990` it substitutes a local when output argument two is null and sets the output to 1. `100da00d–100da031` indexes byte `100dae96` (8) and jump slot `100dae7b`. `100daa56–100daa6b` parses %d (`1026c460`) directly into that output. `100d5dda–100d5deb`, `100d60dd–100d60f3` and `100d7379–100d7387` supply null. The call at `100d7609` uses a local, then `100d761e–100d762c` adds 1 and sends the pair to `10006bd0`. `10006be1–10006c44` resolves +f0, stores actor and value in one of eight slots and optionally calls `1000a120–1000a18a` to bind a script object and resume a thread. The sibling call at `100d7723` also supplies storage. No direct write to gun skill or a proven subsequent script read of that stored integer was established.

The second registration path `10032c4d–10032c82` supplies input +60. The link from that field to any specific loose roster word is **unverified**. No case-insensitive ASCII or UTF-16LE `ais.cfg`, `ais0` or `ais%` in this DLL, and no such archive member in 1547 i82 or 35 mrm entries. The loose rosters have a five-dword tail beginning at file 0a in the first entry (13 for ais04). The names used by the format reader are hypotheses for gameplay purposes. The sim keeps its roster selection and existing default profile. It does not treat a roster integer as accuracy. The only literal “Aggression” match across the two archives was in strings.ldl, not an authored mission override.

**Difficulty.** `Difficulty_Level` at `1026e8b8` is token 36 at `1026da38` in table `1026d828`, referenced at `1006e14d`. Dispatch `1006ed70–1006ed9a`, byte `100712d3`, slot `1007128d` lead to `1006ef3a–1006ef61` and `100745d0`. Damage pairs load at `10074c57–10074dda` and select via `100744a0–1007455c`. `1007918a–1007927a` distinguishes nonzero victim teams relative to USER outside multiplayer. Loose DLevel.cfg fields at file 0f/21, 49/5e and 83/97 give opposing/same factors 3/0.33, 1.75/0.5 and 1/1. No demonstrated path from settings +138 into the generic gun's skill word. Existing difficulty.rs scaling and VM reads remain. Legacy fallback driving heuristics in ai.rs are approximations.

**BUNK accuracy.** `1004c39e–1004c3b8` initializes speed/skill/rate to 1/0.5/0.5. `100502a3–100503e9` and `1005040e–10050554` perturb yaw and pitch by prior normalized slew (+510/+514) × (0.3 or 0.15) × (1 − skill) × (1 − random). Each random is an independent CRT draw modulo 2000 × 0.001. Traverse limits use dt × axis rate (+51c/+518) × +52c. `100505b9–100507a7` requires now > +550 and squared residual < 0.25 to schedule a burst lasting 2 + u with gap 1 + 5 × (1.1 − rate) × (1 + v), where u,v are draws modulo 1000 × 0.001. See `1022cf14`, `1022cf30`, `1022cf40–1022cf54`. +558 is burst end, +550 next start, +564 is the firing flag. `1004f4f6–1004f62d` also handles six slot groups (+220), +b4 with rate and skill and the +564 branch. The existing shared slew and burst model matches the scalar formulas. Exact per-mount group dispatch, random sequencing, target prediction and x87 precision are still approximate. Level 5 removes slew noise in the T14 probe without moving the burst deadline.

## Camera, binoculars and shooting

### An input bit with no demonstrated zoom

`Toggle Binoculars` (`10274640`) is bound at `100f7cd6–100f7cef` to `102ee9b0`. The other absolute references to that slot are at file 0c6b9e and 0c6ba6. `100c6b9c–100c6bcd` calls +14, masks the low bit and packs it as bit 6. `100c6c40–100c6c62` passes the word to view +8. I checked the following dispatch targets.

| Vtable | +8 target and tested controls |
|---|---|
| `1022fd40` | `100c3020–100c30db` uses bits 1, 0 and 3 with +a8/+ac/+b0 initialized at `100c2f40–100c2f5a` to +90°, −90°, −180° nominal. |
| `1022fd90` | `100c3df0–100c4440` uses bits 2–5 and 1/0. See `100c3e1a–100c3ead` and `100c3f8f–100c411f`. |
| `1022fde0`, `1022fe30`, `1022fe80` | `10011b20–10011b2a` has no control response. |
| `1022fed0` | `100c2d40–100c2dbf` prioritizes bit 1 (+90°, bits 3fc90fd9), then bit 0 (−90°, bfc90fd9), then bit 3 (back, 40490fd9, compare `1022fca4`), else zero. |

No tested +8 handler consumes bit 6. All six +20 slots use `10011bd0–10011be0`, returning +18 initialized to 90° at `100c2948`. For this path the verified binocular effect is **unchanged projection (1×)**. There is no verified zoom range, latch, weapon gate, reticle change or special lock radius. Other modules, indirect consumers and retail visual behavior remain unverified.

Script FOV is separate. The built-in above has no local clamp. `100c6cd2–100c6cea` invokes +4 then +20 and calls `10169cb0–10169d27`. Equal FOV skips the update. Otherwise +2d8 stores degrees, +2b4 gets tan(degrees × 0.008726646) and +2c4 gets width / (2 × +2b4). Constants are `10231b78` (double) and `10231b84`. See `10169a00–10169a56` for viewport dimensions +2d0/+2d4 derived from +464/+468. This is a horizontal field of view. The negative input in the fixture tests VM storage only.

### Looking and firing

- `100f8040–100f8065` binds Look Right / Look Left (`102744cc / 102744c0`) to `102ee904`. Look Back (`102744b4`) has its own slot `102ee988` at `100f806a–100f8079`. `100c6ad8–100c6b99` packs back as bit 3 and the side axis as bits 0/1 strictly below −0.5 / above +0.5 (doubles `1022fd10 / 1022fd18`).
- `1006021f–100602fe` tests the local actor `102edd1c` and the same side thresholds (`1022d2b0 / 1022d2b8`) before the normal selected/linked trigger. The six direct latches at `10060303–100604ff` remain independent. `1007bd00–1007bda1` reads the side axis with `1022db60 / 1022db68` and Weapon Fire `102ee930` +14, disabling these requests for a nonlocal owner. Negative side table `1007c0a4`, state 7, calls the +168 arm and goes to 8 at `1007be61–1007be7f`. Positive table `1007c0c8`, state 3, uses +164 and goes to 4 at `1007bf74–1007bf91`. See recoil `1007b1e0–1007b295` and neutral retraction `1007bfc7–1007c068`. Back alone does not request the .45.
- `1007b86f–1007b8d4` uses L_VSHTTA.six and R_VSHTTA.six (`1026d718 / 1026d708`). `1007ae76–1007aeb2` references POF and frm-H_POV (`1026d6f4 / 1026c480`). `1007b2a0–1007b3f9` copies the transform at +174, samples terrain with a 2 m offset, transforms +184 and reads +180. `1007b410–1007b4aa` constructs axes by cross products. `1007b549–1007b56e` invokes `1019f230`, with 100 m/s, 1.5 s and 10 damage at `1019f303–1019f347`. The sim keeps its approximate chassis-space muzzle, side cooldown and explicit handgun key. Full arm raise, animation phase, terrain alignment and arbitrary continuous host yaw remain unverified.
- The candidate range check is at `100b6140–100b6196` (under 300 m), validity at `100b61a0–100b62fb`, power at `100b6440–100b6556` and chassis/rear axes at `100b6556–100b66f6`. Turret target transformation and slew are at `100898c9–100899bf` and `100899ee–10089d5e`. No link from these inputs to lock selection, turret traverse or fixed-gun direction was found. The port redirects primary fire for snapped side views without changing the lock, direct slots or back-view fire.
- No named shake control was found by ASCII/UTF-16LE search of this DLL or a verified impulse call in the traced death, firing or view-update paths above. Camera motion in a host, another call path or an animation is **unverified**. No damage-to-shake coefficient was inferred.

## Wave 139B host hooks

1. Send the snapped look yaw in `PlayerCommand.in_car_handgun_yaw` on every driving tick. Map an axis above +0.5 to +π/2 and below −0.5 to −π/2. Keep equality neutral, resolve side before simultaneous back, and use π for back alone. Send ordinary primary fire once. Preserve direct slot keys. The separate handgun key is a port extension.
2. Use the mission presentation FOV as horizontal degrees. For a vertical-FOV renderer use 2 atan(tan(horizontal / 2) / aspect) in radians. Guard invalid projections in the renderer. Keep binocular zoom and shot-induced shake optional pending retail evidence. Keep target-view reacquisition separate from looking sideways.
3. Show the launched wreck at the sim pose until hidden or replaced. Stop tire, engine and boost loops. Retain existing burn visuals for their own remaining duration. Attach hulk and chunk effects once using the model hierarchy, timers and rebound rules above. Do not apply the blast again or create targetable debris.
4. Drive arm animation and audio from the actual .45 fire event and the side look. Use POF/H_POV for visual alignment. Check the raise/retract delay, simultaneous keys and projection on both desktop and web. No client, audio, UI or web files changed.

## Verification and recording exceptions

All Rust and WASM work ran inside the remote 48-core `i82-builder:latest` Docker environment, rustc 1.97.1, Node 18.20.4. The final clean sim passed `cargo fmt -p i82-sim --check`, `cargo clippy -p i82-sim --all-targets -- -D warnings` and `cargo test -p i82-sim` (467 passed, zero failed or ignored, 308.57 s, zero doc tests). The five additions in mission/wave78.rs are wave139_wreck, wave139_destroy, wave139_window, wave139_tactics and wave139_controls. They cover launch and removal, duplicate VM death and neighboring damage, four trigger combinations, forced Ram and mesh thresholds, script controls and T14 slew.

The temporary builder-only export harness used the Wave 138 fixture list plus these five, the same six supplemental fixtures, an asset bridge and a fresh WASM instance per fixture. Native debug and release ran serially with output capture disabled. WASM debug and release used wasm32-unknown-unknown and the same test bodies. Compared ordered LF-terminated MISSION, DAMAGE, Trip and t06 rows with cmp, including both native fixture orders.

| Rows | Fixtures | Count | SHA-256 identical on all four runtimes |
|---|---:|---:|---|
| Main | 136 | 390 | `e9cd18fe25602664e504e05a1a0c55c6e6fed1735f642da35bfdc8340ab06a24` |
| Supplemental | 6 | 13 | `f810477a86d5af73225782f512d3a3f5c15e4cfb4fed8e75ce3b41b7a5cb35f1` |
| New rows alone | 5 | 12 | `3c1b9084bf34dab6f58098b53ee303fe4d86a259c2fe24083b025e59e3e5849d` |

Wave 138 main SHA-256 was `4dceb87cefeac112f78399bdb4da7d5291f7b9ef25c42719cc9debe48a8155c1`. Excluding the 12 new rows gives `a9d00c68f223e922feea52e8309020ca23f6364b3b78e6a9e2177b54e9c0c9ac`. Exactly **376 of 378** old main rows and **13 of 13** supplemental rows stayed byte-identical. A control build of the base with only the pair-contact exclusion reproduced both timing changes and the T11 miss. The DLL unregisters the body at `1006844f`. These are intentional port effects of that correction, not measurements of absolute retail ticks.

- Main row 21, T16 kill nine (vehicle 11), moved from 1352 to 1351. A new exact assertion pins it. Phase, announcement, outcome and all other kills stayed fixed.
- Main row 23, T24, still kills vehicle 7 at 852. The last path phase and announcement moved from 1809 to 1812 and the successful result from 2049 to 2052. Exact assertions cover all three. Applying only those two row edits to the prior file reproduced the full 378-row subset byte for byte.
- T11's closed-loop CHIP test formerly fired 32.69 m away with lateral direction error −0.0713 after the collision fix. The shot missed. The test driver's steering gain changed from 1.5 to 2.5, keeping the firing thresholds and all assertions. The shot now has lateral error −0.00805 at 32.66 m. SSS1 boards at tick 5501 after walking 69.9 m and resumes attacking. Its diagnostic line is outside the four row prefixes. No stored campaign input recording was rewritten.

## Payload index

The table uses absolute hexadecimal start offsets, decimal payload lengths and SHA-256 of the raw member bytes. Loose files start at zero. These are evidence and scenario inputs, not a manifest of all transitive assets.

- In each of the four SLCs, camSetFOV, setSkill, setAgg, destroy, setArtillerySkill and getDifficulty occur at payload +2d4, +554, +5f4, +75c, +138c and +151c. Dictionary entries alone do not establish execution. The VM tests inject commands. The T11 MSA contains SSS1 at +da4e. T14 MSA contains t01 at +31ee and t14bnk at +43b4.
- strings.ldl contains Binocular, Look Left, Look Right, Look Back and Aggression substrings at +2a5f, +2abf, +2af6, +2b2d and +6b80 (case insensitive). The supplied arm SBXs contain POF at +96a8 (left) and +7720 (right).
- H_POV, H_CHUNK and H_HULK occur at +338/+4a8/+504 in ccvann.sbx, +37d/+4ed/+549 in cpolice.sbx and +33c/+451/+4ad in csx420xn.sbx. The archive stores short node names while the DLL lookup adds frm-. Across i82.zfs, 38 payloads match H_HULK and 50 match H_CHUNK case insensitively. Neither string occurs in mrm.zfs.

| Source | Name | Offset | Bytes | SHA-256 |
|---|---|---:|---:|---|
| i82.zfs | ccvann.sbx | `005e7828` | 33196 | `6422b797fc4856799b48ee7ba3b20eb38fdd686499d30cb747048dccc18ba695` |
| i82.zfs | cpolice.sbx | `00721588` | 46952 | `16abfc4909d7153286fd93ab8a585c8666a15fadd5ed762e4cd73cc253e99c83` |
| i82.zfs | csx420xn.sbx | `00759650` | 55000 | `3020e51c946c84c5ebf9f9ab3beceef75c5acabee472e6f005eed49abc0837a8` |
| i82.zfs | gchipkpo.wdf | `00869ed0` | 998 | `774ad959900bd861add12eee4a36d774526f5750fe6e7645686b27bb31091249` |
| i82.zfs | l_vshtta.sbx | `00902b38` | 38722 | `9773359e79e1df342176ce7c66cbcaeceac9ef3c9e24e3f35f434e29557ccc32` |
| i82.zfs | r_vshtta.sbx | `01024240` | 30648 | `2e84ed475b3923e0daffa824c860d8d15f6b933c4d6ce181ac610cd908373418` |
| i82.zfs | strings.ldl | `0122fdc0` | 56013 | `c57df871abdbef8deb4b9d03463ec9ada5497ee9d4f7cf393e6b14b1079c7b00` |
| i82.zfs | t11.map | `015f22a0` | 125 | `c3dc87eda86c85032359a8de5e512c7c7bc81cfb2375b76e1b7e747c54ca8536` |
| i82.zfs | t11.msa | `015ca428` | 84351 | `66e6b02ddc1b8416161bcd1d142a69938c2ac0256570558bd0ce4d0b77b60046` |
| i82.zfs | t11.obx | `015f2108` | 402 | `70e949baefb3702586519b1b4854ee9a7f3772e2235a2c7b71e5cf353d23c5b8` |
| i82.zfs | t11.slc | `015deda8` | 78684 | `d547a651be2e6b52d747bcb3711192b4d8557d2383423b68998127f7c5c641ec` |
| i82.zfs | t14.map | `0164caf8` | 120 | `38acfb41bebbe02e6c0f351fe32724cde0e9a0adf47849a7ad2d346882e3e4c7` |
| i82.zfs | t14.msa | `0162c878` | 48157 | `acbdc3bd8e78f9a265e032f33ea6e5256702fd299a5a03cdb965fef3b60884c0` |
| i82.zfs | t14.obx | `0164c9e0` | 279 | `ccd639e62c67446f0c770e40d520469af996cb182800f08b680fe86eb9ccf038` |
| i82.zfs | t14.slc | `01638498` | 83268 | `8f7a62cb2a33162f6029aa116b496f3b52cc0ea5d8a9cd01df018397b7196b58` |
| i82.zfs | t14bnk01.vdf | `0164cb78` | 396 | `2f1f1d730b61602eef8dd17eb09b9f1a2516beafc0eb0af76fd90182c4613c73` |
| i82.zfs | t14bnk02.vdf | `0164cd08` | 430 | `828e74e649239fc4c01074c0603afdbaf41d74e91df7f74fb76f5680ef411433` |
| i82.zfs | t16.aim | `01685ab8` | 1161186 | `0e41ae322a1b535dd1bd62634316b3629bafd0a5a10a6c998bfee4d2ac270960` |
| i82.zfs | t16.map | `017a12a0` | 122 | `114edc6a1771290c1fbfec876117c77bf555c94a333a7739a582f8c7aef1aa40` |
| i82.zfs | t16.msa | `016661a0` | 129303 | `3b94e9360f3ad5d90f53e945710d3e8e497654f6bf1e36ead4d277c3f5075ad3` |
| i82.zfs | t16.obx | `0164e4a8` | 483 | `f112377a3695cc1bc2de8922b303016681ea12d8cd11842c8901249c1bebcc14` |
| i82.zfs | t16.slc | `0164e690` | 97036 | `675d624e11cfb6bfbef5ab9520005b568247f8c4cf7410f946d81c643d50bf7a` |
| i82.zfs | t16.vol | `017a1320` | 459 | `9b9986150a08ea07d829decb49633c1bfe4ba42b3b150ce56f39fd52d0f63a66` |
| i82.zfs | t24.aim | `01b6b568` | 494862 | `83a5d942af5eca5c8efa618690753443e97c3a4f5985f82aaa79391bacec04cf` |
| i82.zfs | t24.map | `01be4278` | 125 | `c9e41334a6c35041e01bba88c97551d2a9ea7b88d5f928b57b9661dcaea8284d` |
| i82.zfs | t24.msa | `01b53598` | 98041 | `8bb20eb32ea38b6caebb6c7ee4969e3ca8afa23b986d6281be1105bffaa875b8` |
| i82.zfs | t24.obx | `01b6b498` | 203 | `254567bac02a818a32ad86124848b0322621d29e4428170e9b2bfdb854a3e2b4` |
| i82.zfs | t24.slc | `01b43688` | 65292 | `2410a750db4f9b4f69ab1eca041fe07fa9c110159519e5df47cff0a2e9823620` |
| mrm.zfs | t11.mrm | `04a409c0` | 2993230 | `302f9d6eb1d707506a37e5bbb46aa16606b29d18f89e01dcda2e7b6cc6bd91b9` |
| mrm.zfs | t14.mrm | `04ff83c8` | 3038856 | `0db284631c21755f7e1f0331f1d26de89f8283d20a028b5292fec4e40c8afb2c` |
| mrm.zfs | t16.mrm | `052de258` | 3005797 | `a9aa332f94baeca4df24d2fb561993729ac2bf6f2e433721661a061ea8f1a8bf` |
| mrm.zfs | t24.mrm | `05e52e38` | 2994193 | `ae5bcfc2704a5e71e73bcd1de477c6c51e19ca4bfa6d4eabd84ec0b64c5457d7` |
| loose | DLevel.cfg | `00000000` | 169 | `455c250da8f86c0570be26192fcca4738438293bcb9c65b46110d350ecdd5a59` |
| loose | ais.cfg | `00000000` | 575 | `520a45194c6b3c68f03d160a4826d43b5ac2d57ef3a2b7e321c19ead1d8017b3` |
| loose | ais00.cfg | `00000000` | 234 | `8f9f62c9d96e7f01a533a6988dc2b9072f3bb43d25c9b4248e1845e25281039b` |
| loose | ais01.cfg | `00000000` | 575 | `1e5edee47041a28a12dd7529d842deb5b9dcd97e073e2dd90ee25a1821412c31` |
| loose | ais02.cfg | `00000000` | 575 | `956ed9997784932af70ce3658fe08890421d34f84fdb47bc33755f1b727a3a4e` |
| loose | ais03.cfg | `00000000` | 575 | `b7759882e71173b0f3c15ad70c85dd8625676727345f1a87d3abe44b8e60912e` |
| loose | ais04.cfg | `00000000` | 248 | `8190d7751576bb140b7d8490e14987883e518cf2dc175868ccb6e76b975672c8` |
| loose | ais05.cfg | `00000000` | 575 | `b73cc18a87dc623ea73d1a17488b51eeb9207dbbc2db1c8276b349565f2ff5b1` |
| loose | ais06.cfg | `00000000` | 575 | `0a7b5188c140acb57e8e21b7ac404c364adf024fc0ecf1b945ea1fe0bf73193e` |
