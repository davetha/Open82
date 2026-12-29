# Wave 141A — BUNK, mission state and retail messages

Baseline `3ea8f65aa69c75e4059575712db457440c3466dc`. This audit uses static x86 disassembly and the supplied retail archives. It distinguishes instructions traced in the DLL from decisions in the port. No live retail executable was run.

**Findings.** A standard bunker has 15,000 armor and 10,000 internal HP. T24 adds 60,000 armor. BUNK death switches the pivot and chunk hierarchy and creates an effect. Only the CAR path calls the radial wreck damage routine. Attack sources survive both consumption and quiet frames. Regen availability is a validated eight-slot mask set during binding. Several plausible English strings, including the empty-bunker announcements, have no call in the traced branches.

## Reproduction and inputs

Eight-digit code and data addresses below are virtual addresses in the image based at `10000000`. Subtract that base for the file offset. Fields and archive offsets are hexadecimal, string IDs and gameplay quantities decimal. Disassemble with `objdump -D -Mintel --no-show-raw-insn`. Follow the token and virtual tables in addition to the direct calls. In ZFS3 read the initial block pointer at `0x18`, use the directory block capacity at `0x0c`, follow linked blocks and read each 36-byte entry's payload offset at `+10` and length at `+18`.

| Input | SHA-256 |
|---|---|
| `.game-data/re/i82sim.unpacked.dll` | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| `.game-data/i82/i82.zfs` | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |
| `simtext.txt` at `1132cd0`, 7,975 bytes | `7394bdac4c19c2e862740c1510571d8c3b9e5d59cfaccdf18e0985d4743dfdc3` |

## Loader and damage

`1004bff7` registers the BUNK dictionary `1026c4a0`. Chassis is token 7, Armor 17 at `1026c560`, Internal 18 at `1026c56c` and weapons 21 at `1026c590`. VDF dispatch at `1004d44b–1004d46f` subtracts 5, indexes the byte map `1004e021` then jumps through `1004dfd9`. Chassis dispatch `1004dbe1 → 1004dc06 → 1004e060` loads the CDF. Its dispatcher at `1004e74e–1004e76a` subtracts 9 and uses entries 8 and 9 of `1004e9ba`.

| Field in damage object at BUNK +4d0 | CDF initialization | VDF addition |
|---|---|---|
| Armor current +1c8, maximum +1d4 | `1004e771–1004e79f → 1006db00` | `1004dd29–1004dd57 → 1006db30` |
| Internal current +1cc, maximum +1d8 | `1004e7a9–1004e7d7 → 1006dbd0` | `1004dd61–1004dd8f → 1006dc00` |

CAR uses the same adders at `1005cc2d` and `1005cc65`. There is no 2,000 HP constructor floor. The simulation removes that floor and reads an optional signed VDF Internal from the parser's extra fields. No shipped VDF in this scan supplied that key. The low-HP regression therefore uses synthetic input. At `10079358–100794df` damage up to and including remaining armor subtracts from armor. Only overflow reaches internal via `1006db70`. Both paths reach the internal ≤ 0 test at `100794b4`. The port now checks this boundary even on the armor-only path. Existing damage scaling, damage bands and script HP commands are separate.

### Archive check

Among 182 VDFs, 11 declare `Bunker_Object`. Below, numbers following filenames are absolute ZFS payload starts. HP pairs are armor / internal after loading.

| Chassis and evidence | Variant and result |
|---|---|
| `aaebnkr1.cdf dd718`, `aaepbkr1.cdf ece90` with 15,000 / 10,000 at relative `+136/+149` and `+126/+139` respectively | `bnkgen01 56d898` twin rocket, `bnkgen04 56da48` laser/flame. `t14bnk01 164cb78` light MG/rocket and `t14bnk02 164cd08` flame/laser/flame retain 15,000 / 10,000. |
| Police bunker | `t24bnkr`, `t24bnkr2` through `t24bnkr5` at `1be42f8, 1be4478, 1be4620, 1be47c8, 1be4968` add 60,000 at `+e2`. Each has 75,000 / 10,000. The pairs are light MG, HaVIK, rocket, CHIP and flame. |
| `chelicop1.cdf 65a308`, `cheliufo.cdf 65a4e0` each 50,000 / 20,000 at `+136/+149` | `helgen01 8dcc10 +f9` adds 120,000 for 170,000 / 20,000. `ufogen01 1cfaf38 +f1` adds 60,000 for 110,000 / 20,000. Both are BUNK with front light MG/cannon and top heavy MG/rocket. |
| `crobot.cdf 74da78 +131/+145` has 100,000 / 100,000 | `rbtgen01 1017900 +ca` adds 300,000 for 400,000 / 100,000. This is a Vehicle_Object. |
| `cxmindr2.cdf 7a6bf0 +211/+224` has 30,000 / 7,500 | `t07rank 15592d0` and `t07rank2 15598b8` add 60,000 at `+cc` for 90,000 / 7,500. Weight at `+71` replaces chassis weight with 18,800 lb. |

For these shipped combinations `VehiclePhysicsSpec::is_bunker` covers static emplacements and hover aircraft. It infers dispatch from chassis classification. A custom VDF that mixes an unrelated class and chassis could differ. BUNK `1004c2f7–1004c322` seeds +350 with (0.4, 0.1, −4.5). `1004c51a–1004c555` looks up `H_PED` at `1026c77c` and copies its local translation if present. The simulation retains that default for a missing frame. The constructor dereferences pivot frames at `1004c494–1004c504`. This trace gives no safe general missing-SBX dimensions. Existing finite boxes, including the special robot and rig boxes, remain port fallbacks.

A second archive pass resolved all 39 CDFs' first SIX names to 38 distinct SBX payloads. `cxmindr2` and `cxmindrl` share `cxmindrl.sbx`. Exactly four payloads lack the `H_PED` string, namely `aaebnkr1`, `a_pbnkr1`, `aavhrcg1` and `aavhrcg2`. All four use BUNK. Thus the missing-frame default applies to real assets, whereas the no-model box test is synthetic. CAR has its own present-frame path at `10057366–100573bf` with an additional X adjustment from `1022d28c` (2.0). The port's CAR door interaction still uses the SBX world point. Its interaction distances and coordinate conversion need a separate check before applying that adjustment to entry and exit.

## BUNK lifecycle and guns

* Constructor `1004c250` installs vtable `1022cfd0`. Slot +14 at `1004c6d0` recognizes BUNK, VHCL and ACTR. The mission VM now resolves bound artillery as a VHCL for predicates. `10011100–100111b6` requires a live vehicle, clear +37c and at least 15% combined health. `10011080–100110fa` also requires full speed at most 2 via +bc, `100821c0`. Occupancy, carjacking and forward drive belong to separate interaction logic. Slot +120 at `1004c630` reads the airborne mask 0x04. BUNK starts at `+19c = 00400001` and death sets `20000000`. Neither sets the airborne flag. Tests cover live and dead mission guns.
* Destruction +88 at `10052770` guards repeat death at `1005279c` and sets the bit at `100527d2`. `10052b9b → 10083de0` creates an effect with a 20-second field at +178. CAR calls `10068489 → 10079aa0` for radial damage. There is no equivalent call here. The simulation retires target, burst, orders and collider once, including script destruction. Direct, chain, mine, burning and scripted BUNK deaths skip CAR wreck damage. The visual explosion is staged after pedestrian damage. Its existing 7.5 display radius is a port choice.
* `10052d1a/10052d31` select `PIVOTY` and `frm-H_CHUNK` at `1026c78c/1026c83c`. The recursive switch uses `100532aa → 101cc370`, `100532b7 → 1011cf40` and `10053320`. Slot +100 at `10053390–10053467` reverses it. References to `frm-H_DEAD` at `1026f4f4` lead to scenery at `100b1b27/100b2aa6/100b2cc8`. Neither `aaebnkr1.sbx d57b8` nor `a_pbnkr1.sbx 457be8` contains H_DEAD. Both contain the chunk, both pivots and GNI1/2 and GNT1/2.
* Weapon dispatch `1004d91b` and `1004d9fd–1004dae4` resolve GNI1/2 then GNT1/2 at `1026c800/c7f8/c7f0/c7e8`. The side mounts allocate the first and second occurrence to lower and top guns. The weapon bank at +370 has six pointers at +20 + 4i. Constructor fields +518/+51c/+520 start at π/2 and +524/+528 bound pitch to ±20°. `1004ddeb–1004dfc2` can override those parameters. No such override appeared in the shipped BUNK variants.
* The controller starts with speed 1 at +52c, skill and rate 0.5 at +530/+534, zero local offset at +538, lead enabled at +544 and the gun disabled at +548. It uses +560 for target and +564 for fire. See `1004c39b–1004c405` and script setters `1000d6a2–1000d983`. `1004fc59` reads selected slot +70. `1004fd2c–1004fddd` checks death, enable, +37c, target, weapon and target life. `1004fe23–1005018b` uses projectile speed +168, prediction via `10081c30` and target-local offset. `100502a3–10050554` slews with noise and limits. `100505b9–100507a7` uses residual squared below 0.25 and burst timers.
* The horizontal squared-distance check below 40,000 at `1004f413–1004f4ad` belongs to the firing path. The port now tracks before applying that firing gate, uses the initial selected weapon for prediction through cooldown and checks disable state. At `1004f4f6–1004f5c8` a repeated group other than −1 at +220 can reuse eligibility. Otherwise the DLL calls weapon virtual +b4 with target, rate, skill and team context. `1004f5cd–1004f83a` also combines per-slot inputs with +564. The port still approximates eligibility, grouping, moving-target prediction and RNG. The 200 m check is not proven for every input branch. Dynamic slot switching, full mounted status effects and exact retail firing cadence remain open.

## Attack timestamps and source identity

The controller's +24 block contains two kinds of state. `10026950` first resolves seated pedestrians through +3a8/+3a0. The following stores are relative to that block.

| Event | Timestamp stores | Source stores | DLL |
|---|---|---|---|
| Ram | +04, +08 | +10, +18 | `100269ce–100269f2` |
| Shot | +00, +08 | +14, +18 | `10026a59–10026a7c` |

* `10026ad8–10026b16` handles stale timestamps. `isAttacked` at `10026b30–10026b98` accepts the current or preceding tick and clears all three timestamps to −10. Ram and shot checks at `10026c00–10026c4f` and `10026c60–10026cac` consume only their own timestamps. These paths leave the source words alone.
* Token records `10240a90/10240a9c/10240b74` carry hex IDs 46/47/59. `1000d0f6–1000d167` calls `10026be0/10026bc0/10026ba0` for ram, shot and aggregate source. No age check occurs. `10009720` maps null to −1 and can allocate an object handle via `10009910`. A null write overwrites the prior destination.
* The VM retains three last-writer source handles per victim independently of its two consumable frames. Each event updates its own and the aggregate source. A quiet frame retires temporary shot provenance normally. Bunker projectile impacts now participate before shot cleanup. The port uses bound script identities. Generic runtime allocation for arbitrary unbound objects and every alias after a seat swap remain unverified.

## Regen binding

The call chain `100f1709 → 10009580 → 100095aa → 10008be0` initializes VM +1c. At `10008c46–10008c56` nonempty point lists at +50 seed availability bytes +44 through +4b. `10008ca9 → 10017730` locates a containing triangle in XZ and records the index at +58. A −1 result clears the **whole slot** at `10008cdb`. `10008cf6–10008d3a` counts eight flags into +4c. No per-tick occupancy or respawn cooldown writer was identified.

`isNearestRegen` at `1000c24e–1000c288` checks the count alone. `nearestRegen` at `1000c2dd → 100095c0–100096df` scans enabled slots in order and compares squared 3D distance to the first point, strictly below the initial 10¹⁰. The earlier index wins ties. No candidate returns −1.

The port keeps the original path data and indices when validation fails. It validates every point against the existing containing-triangle query at bind time. A missing nav mesh retains nonempty slots for the port's synthetic worlds. Rebinding can re-enable a slot. The normal session launcher currently constructs mission VMs for Trip and training. The tests inject regen paths directly and do not establish a full multiplayer script launch.

## String-table consumers

`1013bee0` resolves IDs. `100fad50` receives the formatted message. `1026c33c/1026c854/1026c848` join two, three or four arguments with one space. The following tables give arguments in display order. Identifiers beginning with # are decimal simtext entries. The implementation uses the archive text verbatim, including punctuation and a trailing separator for empty English #136.

### Death and match results

`10052804–1005284e` and `10068014–1006805e` test Melee at settings +198 and mode 1 at ledger +50. `1009ab0b–1009ab45` has the corresponding pedestrian check. The second pedestrian caller at `1009dace–1009daed` also checks mode 1. The ledger at `10042326` dispatches through `100428ee`. The port gates these named lines to Kill Fest outside the mission VM and keeps scoring independent.

| Victim and formatter | Local attacker | Local victim | Other viewer |
|---|---|---|---|
| PEDO `1009ac40` | #124 victim #136 | attacker #131 | attacker #20 victim #136 |
| CAR `10067a40` | #127 victim #25 | attacker #132 | attacker #24 victim #25 |
| BUNK `10053470` | #129 victim #29 | attacker #133 | attacker #28 victim #29 |

An absent, self, associated-driver or unnamed attacker reaches the suicide branch, exemplified by `1005351c–10053555` and `1005365a/1005367c`. The viewer sees #126 for their own death or victim + #22 otherwise. The port treats a driver and their car as one score identity. For an absent or empty victim name the checks at `1009ad03–1009ad1e`, `10067b2b–10067b46` and `1005355b–10053576` skip the formatter. The port suppresses unoccupied vehicle messages. No calls to #21, #23, #26–27, #30–31, #44, #125, #128 or #130 were found in these branches. The archive's descriptions alone would incorrectly suggest those lines should appear.

Result selection at `10043b00–10043bee` and `10046f45–10047018` uses #11 for a tie, #12 for the local team, #13 + team for a different team, #19 for the local winner and winner + #18 otherwise. The port's active teams are 1–4. Non-archive tests retain the prior fallback labels.

### Objectives

For Capture the Trout let T be the trout's team, 1 through 4. The named actor is the scorer, rescuer, taker or lost carrier as appropriate. The own-trout column refers to the viewer's team.

| Action | DLL | Local actor | Own trout | Other trout |
|---|---|---|---|---|
| Score | `10042a24–10042ad5` | #95 + T | name #46 | name (#46 + T) |
| Save | `10042728–100427ef` | #100 | name #51 | name (#51 + T) |
| Take | `10042b5f–10042c15` | #100 + T | name #56 | name (#56 + T) |
| Killed carrying | `100427f4–100428b2` | no first-person template | name #105 | name (#105 + T) |

Save and loss branches suppress the other-trout line when the local viewer is the victim. A credited save names the killer. The uncredited loss names the carrier. PEDO can detach an objective before the kill callback, while the vehicle ledger sees its attachment. The fixture verifies the save callback emits exactly one localized line.

Hot Potato transfer uses recipient + #62 at `10042cc2`. Ordinary self/environment death uses #126 or name + #22 at `100424f0/1004251b`. Fuse expiry at `10042617/10042645` uses #134 locally or name + #41 remotely. The session avoids echoing the generic wreck payload alongside localized lines. #45 and #61 are singular/plural point labels at `1004577d/1004578f`, `10045839/1004584b` and `1004678f/100467a1`. #63 appears at `1009646b/100c0987` and #64–67 are base labels at `10075f4c`. These labels are outside the kill formatter.

### Mission endings

The VM announcement uses #82 at `1000be57` and #80 at `1000bf66`. The failure quip path at `1000c0b0–1000c131` remains separate from the delayed verdict. The em dash between label and quip is a port display convention. A standalone VM without an archive keeps its previous uppercase fallback.

`10148628–10148635` passes #81 and false directly to `100f0130`. A separate startup path at `100f1836–100f1895` does so when the global is clear, +198 is set and +1ac is clear. That path concerns a network launch. The new explicit offline interruption hook models the menu verdict only. `100f4c93–100f4ca0` passes #83 and true. Offline IMLAME now delivers that string and locks the result immediately. Both hooks clear pending camera state and honor the one-verdict guard at `100f0136`.

## Wave 141B host hooks

* Read `SimSession::bunker_visual_states()` as placement, yaw and destroyed state. Switch the intact pivot and chunk hierarchy on death and reverse on reset. Keep the visual explosion out of damage processing.
* On explicit interruption of an unfinished offline mission, call `SimSession::end_mission_incomplete()` before discarding the session. A false return means no new result. Drain `SimEvent::MissionResult` immediately, including after IMLAME. Keep ordinary success/failure announcements separate from the delayed verdict.
* Display the localized feed once. Do not repeat `VehicleDestroyed.message` or synthesize an empty-vehicle announcement. Keep the recipient's local identity and team when rendering objective text. Network startup failure, multiplayer VM launch and host UI wiring remain outside this change.

## Regression coverage

Six deterministic fixtures in `src/mission/wave141.rs` cover real T14/T24 guns, exact HP depletion and duplicate death suppression, synthetic low HP and missing geometry, CAR versus BUNK blasts, source ordering and consumption, invalid and restored regen slots, death perspectives, match victories, hot potato, trout callbacks and the locked mission banners.

Deliberate assertion updates preserve the distinct behaviors under test.

* Wave 53 checks #22 and #127 + #25 while retaining the score and penalty checks.
* Waves 73, 76, 77 and 78 now expect the last matching write for same-frame attacks. The manual Wave 73 setup enters through the controller update.
* Waves 74, 75 and 81 retain source handles through quiet frames. The shared cleanup assertions still check transient shot state.
* Waves 123 and 140 refresh availability after directly replacing synthetic paths. The Wave 127 triangle mesh helper is shared. Wave 125 checks the archive's ordinary success and failure labels.

## Verification

All Rust commands ran in the remote 48-core `i82-builder:latest` Docker environment with the retail data mounted read-only at `/work/.game-data/i82`, Rust 1.97.1 and Node 18.20.4. The test source matched the working tree by checksum. The WASM-only test adapters lived in an isolated copy on the builder.

* `cargo fmt -p i82-sim --check` passed.
* `cargo clippy -p i82-sim --all-targets -- -D warnings` passed.
* `cargo test -p i82-sim wave141 -- --nocapture` passed all six fixtures.
* `cargo test -p i82-sim` passed all 479 tests with zero failures, ignored or filtered tests. The doc-test target had no tests.

Native debug and release used `--nocapture --test-threads=1` with the ordered filters. Both native runs checked the names actually executed against the manifests. WASM used `cargo rustc -p i82-sim --target wasm32-unknown-unknown` with and without `--release` followed by `-- --cfg test`. The external harness exported the selected test functions, supplied the archive imports and captured emitted lines with a fresh WebAssembly instance per fixture. Both paths retained LF-terminated rows starting with `MISSION `, `Trip `, `DAMAGE ` or `t06 ` in fixture order. Comparisons used `cmp` on the raw files before hashing.

Insert `wave141_bunker`, `wave141_fleet_edges`, `wave141_messages`, `wave141_objectives`, `wave141_regen` and `wave141_sources` immediately after `wave129_training_racers` in the Wave 140 main order. The supplemental order is unchanged. The LF-delimited manifest hashes are `8cce823fc5935b7b5f2c7c2d9167b95e091febbe4932096470008eb59ffdd026` and `96d5259f112acd81abe2e8def5c630b6d367a2e41dae541b3f09e10be7186080`.

| Output | Fixtures | Rows | SHA-256, identical across all four builds |
|---|---:|---:|---|
| Extended main | 148 | 402 | `238cc784e3cb40f10e69d8465f2fae589a7781a67de7e0fa2924dce8ae3edf4c` |
| Supplemental | 6 | 13 | `f810477a86d5af73225782f512d3a3f5c15e4cfb4fed8e75ce3b41b7a5cb35f1` |
| Main excluding rows containing ` w141 ` | 142 | 396 | `84fc758fc482fd042b1ee546edb8f6545f128f8ec5881d387912554c726ab706` |
| New rows alone | 6 | 6 | `187e58a93b329e66c3de246e1fafdf613c93205936f4bd34a430104c7229ae00` |

Both inherited streams also matched the original Wave 140 files byte for byte. This verifies agreement between the four port builds for these fixtures. It does not measure frame-level agreement with a running retail DLL.
