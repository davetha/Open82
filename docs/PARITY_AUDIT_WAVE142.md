# Wave 142A — Instant Action drivers, score ticker, cash and paint damage

Baseline `6a90462ce2d0d121339cbad11d166fb06aa1d31f`. This audit covers the roster and HUD gaps (S1 and H4/H5 in the gap list) and R2. It uses static disassembly and the supplied assets. No retail executable was run.

The shell chooses variants by class and VDF index. It writes one aggression value per driver. The stock fallback index previously labeled “skill” agrees with the VDF in all 110 records. The score ticker is a 30-second callback. The cash HUD animates a separate amount on top of the initial $10,000. A paint hit requests a full 32 × 32 stamp whose **upper left** is at the hit UV. Destination alpha controls whether each pixel can be modified.

## Inputs and address convention

Both x86 images use base `10000000`. Eight-digit addresses are VAs, field and archive offsets are hexadecimal and text IDs and gameplay quantities are decimal. Shell addresses below refer to the expanded image. All other code addresses refer to the unpacked sim.

| Supplied input | SHA-256 |
|---|---|
| `.game-data/re/i82sim.unpacked.dll` | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| `.game-data/i82/I82ShellDll.dll` | `ca540b9d2bc19fe4721b1c63cb78549af3fd8fe1f9df7d90b552f47db25dc0cd` |
| `.game-data/i82/i82.zfs` | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |
| `.game-data/i82/tga.zfs` | `8554fe2bf28f852166bebad6c4d5f012e634021541ac78815695c84761fae891` |

For the sim, subtract the image base for the file offset. For the shell, the on-disk text section has just 0xa00 bytes. I followed the unpacker at `10001828–10001955` and decoded the streams in the overlay at file +15800. Each starts with a little-endian output size and a byte count N of internal nodes. Read 2N nine-bit children LSB first, start each output byte at node 255+N and descend on one bit at a time until the value is below 256. Align the next stream to four bytes. Stream +15820 expands to 0xcf200 bytes at RVA 1000 and +be794 expands to 0x11800 bytes at RVA e6000. The raw region at +e00 maps to RVA d1000. I inspected the resulting x86 code with Intel-syntax objdump and followed the string, dispatch and virtual tables.

The ZFS3 directory starts at the pointer at +18. Follow linked blocks of 36-byte entries using the capacity at +0c. Each entry has offset +10 and size +18. The 1,547 i82 entries include `carlist.def` +579a78, `editplyr.ldl` +847c78, `m06.msa` +ced778, `simtext.txt` +1132cd0 and `strings.ldl` +122fdc0. The 487 tga entries include `paintdmg.tga` +1b986e8, 4,140 bytes, type 2, 32 × 32 × 32 bits, descriptor 08, SHA-256 `31ed765e58f82bbb55adff5520499668f9d2ac7a0568c9820996402d1c1d34b2`. The eight AI files, `igames.cfg` and 30 variant VDFs are loose files.

## Shell roster and vehicle selection

* Shell `1009091d–10090938` opens `ais.cfg` (`100ee1ac`) via `1006f3e0`. The Instant Action branch at `1009d51f–1009d54f` formats `ais%02.2x.cfg` (`100ef864`), copies the selection through `1009d629` to `aistemp.cfg` (`100ef858`) and calls `10090e10` at `1009d643`. The shipped preset order comes from the seven level names in `igames.cfg`.
* `1006f623` calls `10085420` to read the unsigned byte length and that many body bytes. Virtual decode at `1008545d` reaches the base reader `10085360–1008541b` for two NUL-terminated strings (ID and display name) and one team byte. All 110 team bytes are zero. An empty ID is valid. The apparent second NUL after the display name is the team byte. The sim extracts it before invoking the existing formats parser.
* `1006d0f0–1006d175` advances by five little-endian dwords. `1006ddd9–1006de14` copies these into the owned record. The first tail starts at file +0a, except +13 in `ais04.cfg`. The editor at `1008fb17–1008fb53` copies class, index and stock index from selection +12c, +128 and +130.

| Owned offset | Legacy parser name | Meaning and evidence |
|---|---|---|
| +134 | `tactic` | Vehicle class. Shell `1001eb19` scans *.vdf and `1001eb35–1001eb79` checks va followed by S, M, L or O, case insensitive. Tables `1001ec34/1001ec10` give 0/1/2/3. |
| +138 | `vehicle_idx` | VDF Index in that class. `10021a75–10021aaf` uses `1000e6c0` (table +c4, bound +b4, stride 4) and `1000e790–1000e7ce` (list +104, compare Index +2c). |
| +13c | `skill` | VDF Stock_Index. Shell `1006cf4c–1006cf7d` falls back to the class and stock index in the editor. All records matched the corresponding VDF Stock_Index independently. |
| +140 | `team_or_paint` | Aggression. Editor `1008f990–1008f9a2` and `1008fab4–1008fb07` read and save the slider. `1000a810–1000a837` subtracts or adds the minimum. The 1–5 editor range in editplyr.ldl gives stored rows 0–4. |
| +144 | `active` | Launch iteration `10021a31–10021a64` skips zero, preserving the remaining order. |

Shell `10021ac8–10021af2` emits File and Name. `10021afa–10021b49` selects the avatar (player choice or random 1–4). `10021b51–10021b8f` uses ID +118 via `10085250`, team +130 via `10085280` and +140 for `Aggression: %d` at `100eafd8`. There is no separate per-record tactic flag or gun accuracy in this layout.

### Shipped selections

Each cell lists the one-based source record, VDF stem and zero-based aggression in launch order. All 110 class/index pairs resolved among the 30 loose variants, including the 72 disabled records. The 38 enabled entries have aggression frequencies 10, 15, 12, 1 and 0 for rows 0 through 4.

| File / level | Enabled / total | Record · VDF · aggression |
|---|---:|---|
| ais.cfg / fallback | 4 / 16 | 1 vasau999 2, 4 vaoan999 1, 15 vaoer998 0, 16 vamna999 0 |
| ais00 / m02 | 6 / 7 | 2 vaoan999 1, 3 vaoer998 0, 4 vamna999 0, 5 vaoen999 2, 6 vaoen999 2, 7 vaoen999 3 |
| ais01 / m05 | 4 / 16 | 8 vasny999 2, 9 vamta998 1, 10 vaspe999 2, 12 vamam998 1 |
| ais02 / m06 | 4 / 16 | 2 vaoer996 0, 3 vas0x999 1, 6 val_x999 1, 8 vasny999 2 |
| ais03 / m09 | 4 / 16 | 8 vasny999 2, 11 vasbs999 0, 12 vamam998 1, 16 vamna999 0 |
| ais04 / m12 | 6 / 7 | 1 vaoer996 0, 3 vasny999 2, 4 valal999 2, 5 valom999 1, 6 vaoer998 0, 7 valle999 2 |
| ais05 / m14 | 5 / 16 | 3 vas0x999 1, 6 val_x999 1, 9 vamta998 1, 12 vamam998 1, 14 valom999 1 |
| ais06 / m15 | 5 / 16 | 8 vasny999 2, 9 vamta998 1, 10 vaspe999 2, 11 vasbs999 0, 12 vamam998 1 |

### Sim handoff and port decisions

The sim registers `Aggression` at `1026fbfc` through `1026fb38`, token 0x50 of `1026f790`, at `100cd307`. Actor reader `100d98b0` defaults its second output to 1 at `100d9981–100d9990`. The lookup at `100d9fc4–100d9fea` and switch at `100da00d–100da031` subtract 0x41, read 8 at `100dae87+0xf`, then use `100dae5b+8*4`. At `100daa56–100daa6b`, `10157f30` parses `%d` (`1026c460`) into that output. Callers `100d5deb/100d60f3/100d7387` supply null. `100d7609` and `100d7723` supply storage. `100d761e–100d762c` adds one before `10006bd0`, where `10006be1–10006c44` resolves virtual +f0 and stores actor and value in one of eight 8-byte slots. `1000a120–1000a18a` optionally binds the slot and resumes its script.

The VM's setAgg at `1000bb16–1000bb25` subtracts one. The tactical chooser `100253e0–10025436` reads actor +2dc → +1c → word 0 and indexes +19c by profile × 4 in the selected 0x1b0-byte table. Default profile 4 at `100256ea` and separate gun skill 1 at `100256fd` agree with Wave 139. I did not establish every intervening script read of the slot. Using +140 directly as the tactical row is the port's interpretation of the two conversions. Global difficulty and gun accuracy keep their existing controls.

`roster.rs` sorts VFS filenames for a deterministic class/index lookup and checks the chassis. The sim loads the selected VDF, weapons and specials under map restrictions. Missing definitions fall back through class stock entries and finally the legacy preset kit. Initial arena bots take enabled entries. An explicit count can draw reserves in file order up to the existing seven-slot limit. Solo creation honors a nonzero team byte and otherwise uses mode defaults. Multiplayer retains its host team balancer and restores the roster loadout on promotion. Wheeled arena attacks now use `ai::attack_order` with the driver's profile when the arena goal permits firing. Scripted orders, navigation and repair goals retain precedence.

One map needs a port-specific decision. On non-mission m06 with ais02 available, the seven driven roygen01.vdf / sss.stf placements would consume the bot slots and suppress the four selected drivers. The sim skips those placements while keeping parked vehicles. This replacement policy, reserve selection and fallback behavior for missing assets have not been verified in a live shell.

## Periodic score ticker

`10041b62–10041b67` checks Melee at settings +198. At `10041b95–10041bca` ledger +50 receives the mode from settings +1b0 → +4 or zero if absent. `10041c1b–10041c32` queues `100451e0` through `10029850` for now + 30.0 seconds (double `1022cab8`). `100451fc–10045277` gets team count from settings +1b0 → +1c, defaults to 2 without that settings block and treats counts ≤1 as individual play. An inactive callback or missing sink +2f8 exits. `10046a48` dispatches via virtual +10 and `10046aa9–10046ac3` schedules the repeat. The callback at `10046a4b–10046a9b` uses `1037e5ac` × nonzero `1037e5b0`, otherwise `1037e5a4` × 0.001 (`1022caa0`, zero at `1022caa8`).

**Visibility remains conditional.** World +2f8 is zeroed at `100cd63e` and released at `100d824f–100d82ab`. The frame paths at `100d8bd4–100d8c00` and `100d9734–100d975e` conditionally call virtual +8 with time and +c with the render context. `100d8427` stores a different object at +2f4. I found no direct nonzero assignment to world +2f8 in this image. The unrelated +2f8 write at `1004a17f` is the vehicle Hot Potato immunity field. The 30-second schedule and formatted text are verified. Actual retail sink creation, placement, motion and on-screen lifetime are unresolved. The hook makes the line available independently of that sink.

`10045277–1004528e` resolves simtext #1 via `1013bee0` and uses `%s:  ` at `1026c418`. The row iterator uses `10029180/10029120` and `1004532d` calls `10041810` for the statistics. Name is at +8. `100458b2–100458e3` separates entries with `  /  ` at `1026c3f8`. The fragments at `1026c414/1026c40c/1026c400` are two spaces, `  %d %s` and `  %.2fs %s`. Both +1 and −1 use singular text.

| Individual mode | Path | Values after name |
|---|---|---|
| Scored (0) | `100453ae–100454c6` | #32 `$%.2f` on the ledger delta, then net kills #33/#2 |
| KillFest (1) | `100454cb–100455e4` | Net kills #33/#2, deaths #34/#3. The shipped plural is “died”. |
| Race (5) | `100455ea–10045740` | Laps #35/#4, then only for completed laps total seconds #6 and last seconds #5 |
| Hot Potato (2), Capture the Trout (3) | `10045745–100458b2` | Points #45/#61, wins minus losses or catches via `10043e30` |

`1004598c–10045ed6` collects teams. Scored adds floating cash at `10045b95–10045ba8` before integer ranking via `10043e30` at `10045d88–10045db7` and `10045e6b–10045e90`. The loop `10045ee6–10045f20` walks teams 0–4, skipping empty teams. `10045f55–10045f68` uses #36 + team and `%s:` (`1026c3f4`). `10045fb7–1004629e` writes aggregate cash and the leading contributors using #32. `100462dd–10046522` emits team kills and up to two names with their counts. Join fragments at `1026c3f0/1026c3ec/1026c3e8/1026c3e4/1026c3d8/1026c3d4` are `  (`, one space, comma-space, closing parenthesis, `  %d %s  (` and ` %d`. Race leader and point branches follow at `10046561–100469c0`.

The port uses the fixed-step match clock crossing each 30-second boundary in active non-mission play. A jump across several boundaries yields one snapshot. It uses ledger order, stable ties, team mode for Capture the Trout and the existing race and objective counters. Only USER's local cash ledger retains fractional dollars. Other entries use the available whole-dollar score. Team race tie handling and network clock corrections have not been checked against a live session.

## Scored cash HUD

* `100f00bd` initializes `1027046c` to 0x461c4000 (10,000.0). The ledger floor at `100415d5–10041610` is −10,000 and `10042192` writes cash. `101400ca–101400d6` initializes displayed +8 to base and settled time +c to −1. `10140260–101402ac` queries USER via `10042f80` and returns max(0, base + balance).
* `101400f0–10140254` computes target minus displayed and limits nonnegative frame time to 0.1. `10231390/10231398` contain doubles 0 and 0.10000000149011612. The floats from `102313a0` through `102313c8` are 0, 0.01, 2.4, 5, −1, −1.25, 0.15, 1, 0.5, 0.9 and 1.5. A nonzero absolute difference under 0.01 snaps to target and starts settled time at zero. Otherwise the moving amount adds difference × dt × 5. Equal amounts advance an active timer and reset it to −1 after 2.4 seconds.
* `101402c0–10140308` gives a rising amount 0xff60ff90 and falling amount 0xffff4040. At equality `1014030d–101404ce` hides inactive totals. It computes exp(−1.25 × settled seconds) via `10213cda` (descriptor `1027ec6a`), hides values below 0.15 and interpolates every ARGB channel from zero to 255. At `1014039c/101403ef/10140442/10140490` it adds the double 1,572,864.0 (1.5 × 2²⁰ at `10274c90`). `10140499–101404cb` extracts the low word of each high dword and packs the channels. For the fade range this truncates. At 0.2 s the color is 0xc6c6c6c6. `101404da` uses `$%.2f` at `10275140`.
* `1014053e–10140559` places the amount at x = 0.5 × (width − amount width), y = 0.9 × (height − amount height). `1014059c–101405e9` resolves #137 SALVAGE, #138 BAD FORM or #139 TOTAL. `1014062e–10140649` centers the label independently, 1.5 label heights above the amount. Both draws use `101438d0` at `10140584/10140674`, with argument 0x0e.

Retail selects a nonzero double at `1037e5b0` or the float at `1037e5a8` (`1014010d–1014013f`). The port advances this animation on sim steps. It preserves USER's fractional delta while its truncated value agrees with the displayed score row. A replacement network or cheat score takes precedence when those values disagree. The ticker shows the ledger delta. The cash HUD includes the base.

## Paint damage

### Trigger and projection

* Body collisions use `1006b6b0–1006b860`. At `1006b6c5` a negative CAR paint handle +88c exits. `1006b6d3` sets the initial hit parameter to 2.0 (0x40000000). `1006b6da–1006b788` builds P−N and P+N component by component and queries `100eba20` on the supplied body. Callers find BDY (`1026cca0`) through `1010e5a0`. A miss exits. Width +34 and height +38 come from the destination texture table under `1038fe58`. A null +40 pixel store triggers `1017e940` with mode 4 at `1006b7c0–1006b7e9`. `1006b7e9–1006b81b` uses hit +3c/+40 and `1020edd0` to truncate u × width and v × height. `1006b823–1006b85b` loads `paintdmg.tga` (`1026d068`) via `1017e350` with 5 and 0, then calls `1017ee80` with mode 4.
* The rigid contact law at `101cff0f–101cfffb` uses effective speed s = min(60, impulse × (1/m₁ + 1/m₂)), with a 100,000 kg default at `101cff16` for the absent body. Damage is zero through 20 and 5 × s × (s − 20) above 20. `101d150e–101d1555` and `101d1b48–101d1b8f` gate each CAR on pass zero and nonzero original damage (zero at `10234e14`). `101d15b2/101d1c64` use contact +30 with opposite directions from +3c. The test precedes any requirement for a particular amount of final armor loss. Both cars can be marked.
* On landing, `10062c74–10062ccf` tracks a penetrating body corner using `100607f0`. `10063144–10063243` adds 5 × s × (s − 20) for closing speed above 20 and, when upside down, 5 × speed × (speed − 10) for speed above 10. These terms lack the rigid pair's cap. `100632fd–10063340` requires both damage and a corner. A wheel-only bottom-out gives no stamp.
* Gun hits already carry UV. After `10079110`, `1019f01f–1019f029` and `101a0680–101a068a` test hit +44. `1019f641–1019f671` and `1019fe1c–1019fe4c` accept +44 or +48. The shared `101a0130` requires hit +4, virtual +14 class CAR (0x43415200) and a nonnegative +88c. `101a01a1–101a01b3` ensures pixels, `101a01c1–101a01ed` converts existing +3c/+40 UV, then `101a01f5–101a0224` loads and stamps as above. These paths have no separate HP threshold. The port approximates them with unblocked direct Slug (including handgun) and Cannon impacts. Its projectile sweep gives a proxy point and reverse shot direction. It lacks the original triangle, material flags and UV. Cosmetic replays, splash, beams, bunkers and inactive actors generate no mark.

### Segment to UV

The direction passed to the DLL is the direction of travel through the surface. The public hook exposes the opposite, outward normal. For an exterior contact with outward axis H, use DLL N = −H. That makes the segment start at P+H and end at P−H.

* `100ebb5c–100ebbf6` recursively visits +104 then +100 with the same result. `100ebc02–100ebc27` gets geometry by virtual +28 and requires +30. The transform path uses `1010e6e0` at `100ebc3c`, `10003fc0` at `100ebd3c`, `101045b0` at `100ebd74` and `10105420` on each endpoint at `100ebd9b/100ebdb0`. The local segment vector D is end minus start A at `100ebdb5–100ebe24`.
* Without a spatial tree, `100ebf44–100ebf68` walks the list at +44 linked by +1c. `100ebf6e–100ec015` reads the face normal F at +8, +c, +10 and requires F·D < 0. `100ec01a–100ec085` computes t = −(F·A + plane constant at +14)/(F·D), requiring 0 ≤ t ≤ 1 and t strictly below the saved fraction at hit +c. Constants are double zero at `10230280` and float one at `10230274`. `100ec08a–100ec15f` constructs A + tD and reads three position indices from face +18 at 6-byte strides.
* `100ec161–100ec412` drops the dominant absolute normal component. In the remaining two coordinates, solve Q − V₀ = b(V₁ − V₀) + c(V₂ − V₀). `100ec412–100ec4ba` solves c first, then b using the larger absolute component of the first edge. It accepts −0.01 ≤ c ≤ 1.01, b ≥ −0.01 and b+c ≤ 1.01 (`10230328/1023032c`). `100ec4bf–100ec574` saves the fraction, face +4c and weights. `100ec606–100ec6c0` reads u16 UV indices at +4, +a, +10 in the face's index block and float pairs from geometry +2c with stride 8. `100ec70b–100ec755` writes UV₀ + b(UV₁ − UV₀) + c(UV₂ − UV₀) to hit +3c/+40, stores geometry in +44 and clears +48.
* With a tree at +50, `100ebe2a–100ebe57` calls `10132ea0` with bounds 0 and 1. `10132fda–10133043` classifies endpoint plane distances using ±0.005 (`10231208/1023120c`). A crossing uses a negative denominator and fraction in [0,1] at `10133098–101330f2` (`10231210/10231214`). The projected solve at `101332b4–1013377c` uses double zero and 0.005 (`10231218/10231220`) and the same −0.01, 1.01 limits (`10231228/1023122c`). `10133920–1013396f` interpolates both texture coordinates. The recursive calls include `101339be/10133a1f/10133a76/10133ad7`. The caller records the object and geometry at `100ebf1f–100ebf38`. A nearest-centroid guess on a complete miss has no support in either path.

### Stamp and lifetime

`1017ee80–1017eee2` checks both handles and passes source (0,0), full source dimensions, destination x/y and mode to `1017cfd0`. Clipping at `1017d006–1017d0a2` intersects the rectangle with the destination bounds. The 32 × 32 footprint begins exactly at the truncated UV coordinate. There is no subtraction of 16, V inversion at the blit, wrapping, distance falloff or damage-dependent radius.

Table `1017d1dd` entry 4 selects `1017d173–1017d18b`, calling `1017d520–1017d5ff`. The three byte operations at `1017d553–1017d5b2` saturate independently. At `1017d5b7–1017d5d5` the comparison is against **destination** alpha. A value above 128 skips the whole write. Otherwise, in 8-bit channel space with widened intermediate arithmetic, use

```text
out.rgb = clamp(dst.rgb + src.rgb - 128, 0, 255)
out.a   = (dst.a * src.a) >> 8
```

Alpha 128 participates. Process overlapping stamps in arrival order and keep the original texture bytes for replacement.

CAR construction writes −1 at +88c at `10056b28/1005c982/1005ed35`. Binding paths `1005cac0/1005f5dd` call `10069c60`, rebind paint at `10069e52` and upload at `10069ec1` via `1017eb10`. The outgoing path references the handle at `1005af94`. The replacement paths at `10034e3e/10035820` include pose restoration at `10034f0b` and handoff at `10034ff7`. This supports resetting paint on chassis replacement. I found no independently proven clear on a health increase or mere pose reset. The port increments a generation when resetting replacement state, including regen and respawn.

## Wave 142B host hooks

1. Read `SimSession::score_ticker.as_deref()` after **each** `SimSession::step`, including intermediate steps in a catch-up frame. Enqueue the string once when present and preserve its spaces and punctuation. The next step clears it. The host owns scrolling, lifetime and bitmap font drawing. No feed event is needed.
2. Sample `SimSession::salvage_hud()` each render frame. `Some(i82_sim::SalvageHud { label, amount, argb })` contains both ready-to-draw strings, including the dollar sign, and packed AARRGGBB. Use the two centered positions above with retail font metrics. Draw nothing on `None`. Avoid a second animation or a second base cash addition.
3. After each step inspect every `VehicleState`. Before processing hits, compare `paint_generation: u32` with the previous value for that vehicle ID. Restore an instance-private copy of the clean paint on change, model/paint change, vehicle removal or session replacement. Two cars using vaoen999.vdf must never share mutable pixels. A model swap can occur without changing the ID.
4. Consume `paint_dents: Vec<i82_sim::PaintDentHit>` in order exactly once per step. Copy into a pending queue if rendering later. `local_point` is inverse chassis rotation × (world point − position). `local_normal` is the normalized inverse-rotated outward axis or reverse projectile velocity. `intensity` is 1.0. Use the same chassis-to-BDY pivot and axes as rendering. Start at local_point + local_normal and end at local_point − local_normal. Resolve a painted triangle, interpolate its UV, skip misses and apply the mode-4 rule above in decoded texture space. A proxy collision can miss the visual mesh. The sim transmits neither UV nor texture bytes. Both paint fields are transient and excluded from serde. A remote damage packet without a contact point cannot reconstruct a dent.
5. `VehicleState::bot_aggression` exposes the optional zero-based row. Use the simulated driver, VDF and loadout. The host needs to expose `ais.cfg`, `ais00.cfg` through `ais06.cfg`, variant basenames via VFS enumeration and the associated VDF/CDF resources. To use the enabled roster size, keep the sim's initial count until an explicit bot-count override.

## Regression coverage and verification

The five new fixtures in `src/wave142.rs` run in the following order before the final Wave 141 main filter `wave129_probe_edges`.

| Fixture | Coverage |
|---|---|
| wave142_contact | Below threshold, both opposing normals on a damaging contact and no repeat on solver pass one |
| wave142_paint | Rotated chassis hit, handgun, cosmetic and beam exclusions, clean respawn generation |
| wave142_roster | All seven arenas and the default roster, names, selected vehicles, golf cart CDF, profiles and live tactical assignment |
| wave142_salvage | T17 kill, $10,062.50 first frame, $11,000.00 settled total, exact 0xc6c6c6c6 fade, clamped penalty and mode exit |
| wave142_ticker | First boundary, single-step visibility, negative singular, plural deaths, best two of three contributors and fractional team cash |

The earlier m02/m12 assertions now check six enabled drivers first, explicit resize and reserve position. The parked car and multiplayer checks remain. The real-data fixture rows confirm the assets were available. The tests do not exercise renderer pixels or a running retail process.

All Rust commands ran inside `i82-builder:latest` on the 48-core remote builder, with `/tmp/i82-data/i82:/work/.game-data/i82:ro`, Cargo on PATH and an isolated target directory. The toolchain reported rustc 1.97.1 and Node v18.20.4. Native debug and release used `cargo test -p i82-sim` with the ordered filters, `--test-threads=1 --nocapture` and a check of the actual test names. The supplemental filters were unchanged. A disposable copy of the Wave 141 WASM harness added the five test exports and 30 sorted loose variant inputs. Both WASM profiles used `cargo rustc -p i82-sim --target wasm32-unknown-unknown` with or without `--release`, followed by `-- --cfg test`. A fresh instance per fixture consumed the archive and loose-file imports.

The comparison retained LF-terminated rows beginning with `MISSION `, `DAMAGE `, `Trip ` or `t06 ` in fixture order. Native debug, native release, wasm32 debug and wasm32 release matched via `cmp` for both streams. Removing the five rows containing ` w142 ` reproduced the original Wave 141 main bytes. The supplemental file also compared equal to Wave 141.

| Stream | Tests | Rows | SHA-256 on all four runtimes |
|---|---:|---:|---|
| Inherited main | 148 | 402 | `238cc784e3cb40f10e69d8465f2fae589a7781a67de7e0fa2924dce8ae3edf4c` |
| Wave 142 only | 5 | 5 | `95c1722a73753747e4213a071c1769ccc62f85863f2abf3735f205dc4531dc9b` |
| Extended main | 153 | 407 | `7a161412430a92b8d307d5358fc5ff7d31d0965f807fa53b1f468b9b7e785916` |
| Supplemental | 6 | 13 | `f810477a86d5af73225782f512d3a3f5c15e4cfb4fed8e75ce3b41b7a5cb35f1` |

The ordered main and supplemental filter files have SHA-256 `f08282bda5ed876205844bfd1864ec579c078f28c69cfde1c86b13e685cfe82b` and `96d5259f112acd81abe2e8def5c630b6d367a2e41dae541b3f09e10be7186080`, respectively.

Final checks on the same sim source used for the hashes passed.

* `cargo fmt -p i82-sim --check` passed.
* `cargo clippy -p i82-sim --all-targets -- -D warnings` passed.
* `cargo test -p i82-sim` passed 484 tests in 270.49 s, up from 479. There were zero failures, ignored tests or filtered tests and no doctests.
* `git diff --check -- crates/i82-sim` passed. A checksum-based dry run found no differences between the local sim and the builder mirror.
