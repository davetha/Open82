# Wave 101A simulation audit

Balancing frame counts reduced the original banked car 8 offset from **2,411.625 to 433.428 mm**. Moving the projected minor coordinate one step closer to the requested position helped the original run but left a **212.095 µm overlap** on an older ratio. The production projection is unchanged. The pedestrian solver now rejects oversized corrections and fallbacks that deepen an existing fixed obstruction. The retail load path can resolve the mine sensor to a driver independently of damage ownership.

## Matched compression schedules

[The fixture](../crates/i82-sim/src/mission/wave82.rs) uses the Wave 99 and 100 placements, 27.7:1 ratio, 0.25 mm slack and alternating traversal, forward first for banked and reverse first for pitched. Each schedule contains 10,240 frames including frame zero for settling. In index order the original counts are

* Seed 90 — 1290, 1262, 1252, 1295, 1246, 1347, 1235, 1313.
* Seed 305419896 — 1276, 1230, 1280, 1285, 1312, 1272, 1290, 1295.

The paired control uses 1,280 of each frame. It replaces only 125 or 62 entries respectively, the minimum possible. An accumulator spreads the replacements over occurrences of each surplus frame. Deficits are filled in ascending frame order. Each mirrored placement and panel width gets the same schedule. The measured displacement excludes settling, leaving 5,119 even and 5,120 odd inputs. Changing even one input can affect the rest of the trajectory.

Original and paired columns give signed final transverse displacement of car 8 in mm. Peak and the three contributions also use mm and describe the paired run. SAT and covered roof minima in µm include all adjacent pairs or all eight free cars across the entire run.

| Tilt | Width (m) | Original | Paired | Peak | Steering | Grid | Input rounding | SAT | Covered |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Banked | 8 | 2411.625 | 433.428 | 1046.591 | 163.961 | 261.352 | 8.115 | 0.072542 | 499.010 |
| Banked mirror | 8 | 2375.781 | 769.897 | 1055.223 | 96.888 | 670.925 | 2.084 | 0.056215 | 499.249 |
| Pitched | 8 | −504.308 | −154.957 | 989.274 | 329.815 | −472.370 | −12.403 | 0.058493 | 499.010 |
| Pitched mirror | 8 | −348.848 | 164.983 | 862.995 | 338.878 | −165.182 | −8.714 | 0.061963 | 499.010 |
| Banked | 12 | 2411.625 | 433.428 | 1046.591 | 163.958 | 261.355 | 8.115 | 0.072542 | 498.891 |
| Banked mirror | 12 | 2375.781 | 769.897 | 1055.223 | 96.888 | 670.925 | 2.084 | 0.056215 | 498.772 |
| Pitched | 12 | −574.161 | −181.831 | 963.372 | 335.469 | −513.835 | −3.465 | 0.058394 | 498.772 |
| Pitched mirror | 12 | −321.718 | 280.806 | 774.298 | 314.801 | −54.056 | 20.062 | 0.061963 | 498.772 |

The extra 81,920 solves include 737,280 adjacent f64 SAT checks and 5,406,720 unordered repeat-contact probes. The paired plane and covered minima agree in every row. The original banked 8 m runs still have overhangs with plane minima of 468.731 and 469.089 µm, covered minima 499.010 and 499.129 µm. All existing checkpoint and ratio bounds remain active.

**Ordering sensitivity.** A preliminary control placed each pair of opposite headings consecutively, permuting pairs without replacement in every block of eight. It failed the unbounded plane check on car 7 at −15.855 µm. Another ordered each block by first appearance, appending missing frames in index order. The banked mirror reached 431.180 µm on the plane by 5,120. These are failures of the plane controls. They do not establish penetration of a finite triangle. The matched schedules above retain much more of the original history.

**Rejected projection.** In a disposable copy of [project_supported](../crates/i82-sim/src/vehicle.rs), the major search and ranking stayed unchanged. When the nearest minor coordinate was farther outward than the selected one, the trial took one representable step toward it. Original banked 8 m grid travel fell from 691.426 to 474.843 mm and net travel from 2411.625 to 2224.706 mm. Mirror net fell from 2375.781 to 2292.756 mm. The original Wave 99 run later failed car 6's unbounded plane check at −9.537 µm. Wave 90 at 2:1, first slack and cycle zero still had contact (4, 5) with gap −212.095 µm. Wave 91 measured −102.388 µm even with an empty repeat-contact list. Wave 83 measured −242.572 µm. Wave 92 exceeded its 125 mm peak limit at 128.469 mm. Ten of the 19 historical tests in the wave82 module failed. A separate run of the final balanced control passed the trial's guards, but banked 8 m drift increased to 579.505 mm and pitched 8 m changed sign to +255.412 mm. This rules out the extra step as a general solution.

## Tip, face and second wall

[The dual sweep](../crates/i82-sim/src/mission/wave78.rs) reuses the seven Wave 100 translating and rotating poses, both angular signs, and the 1.20 → 1.04 → 1.20 m opening. At (2048, 12, 2048) the fixed corner is at local Z = 520 mm and X = 180 through 206 mm at 1 mm intervals. Its two spans point along +X and +Z. A second fixed panel spans X = ±1 m at Z = −591 mm. All 54 rolls approach within 552 mm of the tip and subsequently within 552 mm of the +X face.

The walker stays below the corner. The analytic minimum tests the chord ends, the closest chord point to the tip and the switch at the tip's X coordinate. The rear gap is linear with its minimum at an end. The moving bound subtracts half a sample interval of maximum relative travel from the minimum over 1,025 equally spaced times. Values are in mm.

| Steps | Rear | Tip or face | Moving lower bound | Moving endpoint |
| --- | ---: | ---: | ---: | ---: |
| 1 | 583.130 | 550.269 | 550.313 | 550.377 |
| 2–5 | 550.659 | 550.440 | 519.291 | 519.425 |
| 6 | 550.659 | 550.659 | 519.552 | 550.685 |
| 7 | 557.617 | 550.659 | 550.282 | 550.360 |

Of 378 chords, 155 took one pass, 222 took two and one took three. Maximum travel was 107.216 mm. The release starts in a crushed pose. The 518.5 mm moving guard applies through that chord and both fixed walls retain 550 mm throughout.

A tighter exploratory configuration with the rear at −582 mm, X = 200 mm and negative rotation yielded 505.093 mm at the first crushed endpoint and a 504.965 mm moving bound. Both fixed distances remained above 550 mm. A separate endpoint witness at local (+121.25, −31.98) mm rounded to the stored grid raised the moving bound to 519.814 mm, with 550.236 mm at the tip and 550.049 mm at the rear. Both fixed gaps fall inside the solver's 1.8-spacing detection margin (439.453 µm here). This witness tests one chord only. It shows that the nominal radii allow more motion than the conservative fixed-wall constraints. The static constraints take priority when the moving planes need slack. The 518.5 mm guard is specific to the tested opening and obstacle placement. It does not hold across arbitrary placements.

To reproduce the tight witness in a disposable copy, set the dual range to `200..=200` and the rear offset to `0.582`. Log `end` and `swept` before the moving assertions on leg 1 of the first sign. For the witness only, use `(base + Vec3::new(0.12125, 0., -0.03198)).as_dvec3()` as the oracle's `b` on that leg and stop after its assertions. Run `wave101_dual` in the builder for both measurements.

### Eight-pass limit and obstructed starts

[The wedge test](../crates/i82-sim/src/pedestrian.rs) runs the actual solver against two triangulated panels at (258, 12, 258). Storage spacing is 1/32768 m. A fixed face lies one nominal spacing beyond the 550 mm radius. A leaf approaches from 600 mm along a normal proportional to (slope, 0, −1). A test-only flag distinguishes leaving the loop after eight rejected chords from returning a candidate on pass eight.

* With slope 0.00775 and two spacings of leaf margin, all eight passes were exhausted. The stationary solution retained 550.018 mm of fixed clearance.
* With slope 0.0055 and three spacings, the eighth candidate had displacement (548.828, 8.606) mm in X and Z. The old guard bounded the incoming request only. The returned chord now has its own half-radius guard. The fallback stayed at 550.018 mm.
* At 500 mm initial fixed clearance and a receding parallel leaf, a 100 mm request into the wall formerly returned 399.994 mm. The fallback now compares the deepest static pushes and stays at 500 mm. The outward control still reaches 600.006 mm. Both took two passes.

An already obstructed start cannot have a fully clear chord. The fallback tests endpoint improvement and preserves vertical motion. It does not prove monotone recovery along arbitrary paths through multiple obstructions.

## Retail object order and mine identity

All addresses are VAs in the supplied `.game-data/re/i82sim.unpacked.dll`, SHA-256 `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5`. These are static findings. The measured runs below use the Rust port. No live retail process or retail save file was observed.

1. **Save actors first.** At 0x1008e23e..0x1008e257 the writer starts at the head of [0x102ee14c]. It follows node+0 at 0x1008e2ad..0x1008e2be, uses node+8 as the object, writes the name from object+0x190 at 0x1008e2f0..0x1008e2fe and dispatches slot +0x68 at 0x1008e319. It ends the list at 0x1008e33c and writes the reference from 0x102edd1c at 0x1008e354. The second list [0x102edd14] starts at 0x1008e39a. At 0x1008e44a..0x1008e459 it skips pointers already in the first list (equality at 0x1008e079), then writes the other objects via +0x68 at 0x1008e487.
2. **Restore actors in file order.** The loader reached at 0x100f1478 reads through the sentinel 1 at 0x1008ed97. Each name goes through 0x1008edb1 → 0x1008edd0, then +0x64 at 0x1008edf3. Only afterward does it insert the object at node+8 (0x1008ee58). The first entry sets head, cursor and tail at 0x1008eebb..0x1008eed8. Later entries link old tail → new node at 0x1008eeec and replace the tail at 0x1008ef0c. After the reference at 0x1008f022, a second walk invokes +0xa4 and +0x90 at 0x1008f1b8/0x1008f1da. Vehicle +0xa4 also visits an existing driver at 0x100c06e4..0x100c0701.
3. **The seated driver is nested.** Vehicle table 0x1022d4b0 maps +0x68 to 0x1006ac40 → 0x1006ae19 → 0x100bf990. A non-null +0x338 writes presence and dispatches the driver's +0x68 at 0x100bf9cb..0x100bf9fc. The vehicle read slot is 0x1006ae70 → 0x1006b20d → 0x100bfcf0. The presence byte at 0x100bfd75 gates 0x100be2a0, which reuses +0x338 or creates the named actor via 0x100be309. The load stores +0x338 at 0x100bfdae, rejects null and reads the driver at 0x100bfde8. Thus this slot is available before the vehicle joins the restored list.
4. **Mine references follow.** The mine table installed at 0x101b66e2 is 0x10234338. Its save slot 0x101b71f0 writes tag 0x1b and two references, +0x164 at 0x101b7217 and +0x168 at 0x101b722f. The second-list switch at 0x1008f46f..0x1008f48b indexes 0x100901ef by tag minus 14. Entry 13 goes to 0x1008faa5, construction at 0x1008fad8 and +0x64 at 0x1008fb23. That slot is 0x101b7280. Reads at 0x101b728f and 0x101b732c assign the two retained pointers at 0x101b7324 and 0x101b73c1. The subsequent scalar reads at 0x101b73d2 and 0x101b73f7 are separate.
5. **Both slots remap.** Wrappers 0x100823e0 and 0x10082400 select write/read at 0x100823f1/0x10082412. On write 0x10082651..0x10082678 maps PEDO via +0xf4 (0x1022e9c8 → 0x10091660) to its associated vehicle or itself. The head-first search at 0x100826e2..0x10082735 uses zero-based indices, with −1 for null or a failed search of a nonempty list. Index transfer occurs at 0x10082754. On read 0x1008277d..0x10082823 walks the restored list. Every non-null hit invokes +0xf0 at 0x10082834 before assignment at 0x10082843. Vehicle 0x1004c60c..0x1004c629 returns its driver if present, otherwise itself. The tail at 0x10082845..0x1008290d restores the list cursor.

The live constructor stores the root chassis at 0x101b69bd. After loading a second-list mine whose layer resolves to an occupied vehicle, +0x164 can instead point at its driver. The sensor compares the incoming pointer directly at 0x101b75be..0x101b75d5 and then requires VHCL at 0x101b75d7..0x101b75e4. That chassis can therefore trigger the restored mine. A displaced driver saved on foot can remain the independent +0x168 damage source. This depends on the actual saved references.

[Hazard::restore_retail_mine_references](../crates/i82-sim/src/weapons.rs) is an explicit import step for a decoded record and restored roster. A named driver or USER binds the sensor once. A distinct supplied source survives, and a chassis source follows the loaded occupant. The simulation has no complete retail save importer. Unmodeled occupants without a distinct identity keep the chassis fallback. Live drops, network inserts and legacy records default `mine_sensor_is_driver` to false. External Rust literals must supply this new field. Ordinary Serde restoration preserves it without rerunning the retail lookup.

[The replay](../crates/i82-sim/src/mission/wave78.rs) puts one live and one restored mine on the layer, changes occupancy after resolution, then steps both. Empty and dismounted cases retain both mines and 10,000 armor. Occupied and swapped cases retain only the live mine and 2,500 armor. The swapped and dismounted cases both retain “Driver” as source.

### Active status lifetime

0x100ce65e..0x100ce6b7 constructs a 0x1c24-byte manager at [0x102be1b0]. 0x10078d27 clears its active head. 0x10078d31..0x10078d9b links 256 records of 0x1c bytes starting at +0x1c. 0x10079629..0x10079643 requires VHCL. Type 2 selects 500 and 7 s at 0x10079669..0x1007967e. The patch path at 0x100618e7 uses type 4, 900 and 7 s at 0x10079691..0x100796c1. The existing-record write at 0x100796cb resets only time. The subsequent writes at 0x100796e1/0x100796eb mark two bytes on the vehicle's +0x3b0 object. 0x100797e0..0x10079889 takes a free record, prepends it, retains target/source at +0xc/+0x10 and stores rate, type and time at +0x14/+0x18/+8. The update at 0x100d963f enters 0x10078e00, checks both actor references and unlinks invalid or expired entries at 0x10078e7e/0x10078f59. The manager release at 0x100cfbcd decrements its reference count via 0x10010d90.

The direct references to [0x102be1b0] and the active head +0x1c1c show no status-list transfer in 0x1008e090..0x1008e629 or 0x1008e640..0x100901de. Other object, patch and VM sections have separate calls at 0x1008e4b9/0x1008e4d8/0x1008e523 and 0x100900d7/0x100900f6/0x1009017d. None of those observations proves whether an existing manager survives a particular reload or a patch reignites a target on the following tick. No speculative burn reset was added. A Docker JSON check retained a 3.25 s burn, multiplier 0.4, owner 9, source Driver and the controller bit. It also checked a missing sensor flag and a true resolved flag across a second round trip.

### Match exit and global +0x40

0x100cedb0 initializes the byte to zero. All four direct calls below reach 0x100d86d0. The first call with +0x40 clear sets it immediately at 0x100d86ed and stores the low bytes of arguments one and two at +0x41/+0x42. 0x100d86de..0x100d86e5 rejects repeats before these writes or any deadline change. The settings byte +0x198 at 0x100d8709 gates later side effects only.

| Call site | Conditions and arguments |
| --- | --- |
| 0x1003d5ca | 0x1003d54c..0x1003d554 requires the argument to equal the record returned by 0x1003d000 (cached +0x54 or the first local list entry). +0xe0 selects a message, including a null default. Flags are 0, 0. Upstream dispatches include bit 0x200 at 0x1003d505, equal records with argument 2 at 0x1003d51f..0x1003d531 and bit 0x100 at 0x1003d789..0x1003d799. |
| 0x1003f05f | Callback 0x1003f040, registered through slot +0x70 at 0x1003c98a..0x1003c99d, unconditionally supplies 0, 0 and string 0x7b before calling 0x1003db10. The callback body does not identify the external event that invoked it. |
| 0x10043c23 | At 0x1004383a..0x10043874 the interface must be absent or its +0x48 call true. Winner +0x60 and tie +0x64 must both be clear at 0x100438ce..0x100438e5. 0x100439a4..0x100439b0 requires 0x10044220 to succeed. The local win byte starts false. With local record +0x4c present, compare team fields +0xc for team count greater than one and a winner, otherwise compare pointers (0x100439e9..0x10043a58). The second flag is +0x64. |
| 0x10047059 | Callback 0x10046c80 requires argument four equal to 4 and the sender resolved by slot +0x3c to be non-null and equal to the +0x44 result (0x10046d23..0x10046d59). Payload 0xfa01 diverts through 0x1003d400. Any other nonzero ID must resolve via 0x10044d20. Win compares team fields or record pointers at 0x10046dcd..0x10046e93. A zero ID sets the tie flag at 0x10046efc and skips the win calculation. The tie path ignores the first byte at result time. |

For the local selection, 0x10043903..0x1004399b initializes deadline +0x58 from now and settings +0x18 if nonzero and the old deadline is −1. 0x10044260..0x1004426e clamps the limit from 0x10041fe0 to nonnegative. A positive deadline strictly in the past at 0x100442fe..0x1004437f selects score ranking at 0x100443ef..0x10044424. Otherwise a positive limit is required at 0x10044547. The ordinary threshold uses score ≥ limit at 0x100445d4..0x100445d7. Mode 5 requires the leading score and compares its high bits ((score & 0x7fffffff) >> 22) to the limit at 0x10044697..0x100446b1. Success requires +0x60 non-null at 0x10044750..0x10044754 and returns one at 0x100448ad.

0x100d88b1..0x100d88ba repeats the call to 0x100fcf50 with zero while the latch is set. The original setter at 0x100d8768..0x100d87b5 stores **now + 20.0 s** at +0x48. The clock uses [0x1037e5ac] × [0x1037e5b0] for nonzero step, otherwise unsigned [0x1037e5a4] × 0.001. At 0x100d97b3..0x100d9829 the test is strictly now > deadline. If +0x42 is set, 0x100d9881 reports one, otherwise 0x100d986a reports Boolean +0x41. A controller update can see the latch earlier and clear +0x138 at 0x10026cd4. The VM path at 0x1000e90b..0x1000e92c goes directly to 0x100f0130. No general equivalence to a VM result or every port `match_over` assignment was established. The Wave 100 result tests remain in the replay.

## Verification

All Rust work ran inside Docker on dave@192.168.1.252 (48 cores). The five edited Rust files matched by SHA-256 between the builder and checkout. Rustfmt and all-target Clippy with warnings denied passed. Wave 101 passed 4/4 in 18.20 s and the Wave 99/100 paired baselines passed 2/2 in 18.04 s. The final full suite passed **266 tests, 0 failed, 0 ignored** in 487.28 s. The doc-test target contained zero cases.

The 12 replay cases passed in 19.38 s on i82-builder:latest and 19.70 s on rust:1.97-slim-bookworm. The disposable capture copy passed 4/4 in 18.34 s. Its 200-file bundle was 7,783,370 bytes (`a7f51b508c544553fdc47fd966901a06695a515cf4c97986b7aeb0f5c8fd32d2`). The test-only WASM was 9,517,813 bytes (`cfdd1eb5c4a9d413358be34ffc9c2763c904ea4b76746c03cb9d8ef1434394c3`). Building the temporary test code as a library emitted 169 warnings.

Node 22.14.0 and headless Chrome 159.0.8154.107 ran offline in design-harvester:chrome. Complete logs matched byte for byte, 220,102 lines and 57,252,263 bytes. All 18 stream comparisons against the builder passed in emitted order. DAMAGE rows 6–9 are new. Removing them restores the [Wave 100](PARITY_AUDIT_WAVE100.md) hash `a7ded6cd3c48156050b518216ceabd190628fad77e8a60c275731c594953de3d`. The long geometry tests run natively.

| Stream | Rows | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| TRACE | 109,998 | 39,572,812 | `ea343c34e04fab3513cfed54ef9db26b014a1b4ee03ff9707b75394ababb63b4` |
| PAIR | 109,998 | 17,669,976 | `2c534a72c3b121c7f5c3fa243b0c3752d8d900fcb7c273c8654d802109d5cf8c` |
| MISSION | 24 | 1,980 | `fb03fd5df53e8586e400e3625ddaedabf533d2cb6b6cccd5cde5ad8f0b75a4a7` |
| PAIR\|MISSION | 110,022 | 17,671,956 | `653e347e45cfef0447834fc3d42f8cfe7f087e605453567caeec69aa386e91b8` |
| driver | 1 | 167 | `9449eb0aae4e007c719c4a967bf58ecf26f1fecb60921e533b3cedf94b1b5d74` |
| DAMAGE | 37 | 1,153 | `dc64b3195b3047b1e7be3d8c8ec06c94c6d28f15758126101a71913e6bbc0b55` |

## Wave 102 priorities

1. Measure the adjacent opposite-heading failures against the clipped roof separately from the infinite plane. Try choosing among feasible projections with the same projected slack, keeping both schedules and all earlier checks.
2. Extend the −582 mm witness through all seven chords and compare with a continuous feasible-path oracle. Exercise wedges where a stationary fallback is clear of fixed geometry but a moving leaf still crosses it.
3. Capture a retail save with a burning vehicle away from all patches, inspect the first status tick after load and record both mine pointers before and after a swap. Verify the external callback event and match-exit clock on a live host/client pair. Repeat the streams on physical ARM64 when available.

## Reproduction

From the workspace root, use Bash and a fresh remote directory. The local commands inspect the DLL, prepare the replay script and copy sources. All Rust commands below are input to remote Docker.

```bash
set -eo pipefail
dll=.game-data/re/i82sim.unpacked.dll
sha256sum "$dll"
for span in 100823e0-10082913 10078cd0-10079aa0 101b66a0-101b7610 \
  1008dff0-100901ef 1006ac40-1006b640 100bf990-100c0714 \
  100be2a0-100be3c0 1004c600-1004c630 10091660-10091690 \
  100ce65e-100ce6bc 100cfbbe-100cfbd2 10010d90-10010de9 \
  1003c98a-1003c9ac 1003d000-1003d096 1003d400-1003d6e9 \
  1003d759-1003d7a0 1003f040-1003f072 10043826-10043d7b \
  10043e30-10043eaa 10044220-100448b4 10046c80-10047063 \
  10061872-100618ec 100f135d-100f147e 101a73f0-101a74e0 101b7fd0-101b80c0 \
  100d86d0-100d988a 10026cb0-10026edb 1000e90b-1000e934; do
  objdump -d -Mintel --no-show-raw-insn --start-address=0x${span%-*} \
    --stop-address=0x${span#*-} "$dll"
done
objdump -d -Mintel --no-show-raw-insn "$dll" | grep -E \
 '0x102be1b0|0x1c1c\]|call +0x100(79620|797e0|8e640|d86d0)|^100cedb0:'
python3 - <<'PY'
import struct
d=open('.game-data/re/i82sim.unpacked.dll','rb').read()
for table in [0x22d4b0,0x22e9c8,0x234338]:
 print(hex(table),[hex(struct.unpack_from('<I',d,table+i)[0]) for i in (0x64,0x68,0x90,0xa4,0xf0,0xf4)])
print(hex(struct.unpack_from('<I',d,0x901ef+(0x1b-14)*4)[0]))
print([struct.unpack_from('<d',d,i)[0] for i in [0x22caa0,0x22caa8,0x22cac8,0x2300f8,0x230180,0x230188]])
PY
server=dave@192.168.1.252
wave101_container() {
  ssh "$server" "docker run -i --rm -w /work/w101a \
    -v /tmp/i82-codex-work:/work -v /tmp/i82-codex-target:/tmp/i82-codex-target \
    -v /tmp/i82-build/.game-data:/work/.game-data:ro \
    -v /tmp/i82-cargo-cache:/usr/local/cargo/registry \
    -v /tmp/i82-sccache:/root/.cache/sccache \
    -e CARGO_TARGET_DIR=/tmp/i82-codex-target -e RUSTC_WRAPPER=sccache \
    $* bash -e"
}

ssh "$server" 'mkdir /tmp/i82-codex-work/w101a'
rsync -a Cargo.toml Cargo.lock crates "$server:/tmp/i82-codex-work/w101a/"
wave101_container i82-builder:latest <<'BUILD'
ln -s ../.game-data .game-data
cp /usr/bin/sccache .
rustup component add rustfmt
rustfmt --edition 2024 --check crates/i82-sim/src/{lib,weapons,pedestrian,mission/wave{78,82}}.rs
cargo clippy -p i82-sim --locked --all-targets -- -D warnings
cargo test -p i82-sim --locked -- --test-threads=16
cargo test --locked -p i82-sim --lib -- wave101_ --test-threads=1 --nocapture >focused.log
cargo test --locked -p i82-sim --lib -- wave99_mirrored wave100_wide --test-threads=1 --nocapture >baseline.log
grep -E 'wedge|DAMAGE restored|test result' focused.log
BUILD
```

<details>
<summary>Rejected minor step and measurement extraction</summary>

Use only a disposable copy for the rejected experiment. The historical failures were collected during the first adjacent-pair trial. The commands below separate the historical tests from the final equal-count control. The first test command is expected to fail.

```bash
wave101_container i82-builder:latest <<'BUILD'
mkdir probe
cp -a crates Cargo.* probe/
cd probe
ln -s ../../.game-data .game-data
export CARGO_TARGET_DIR=/tmp/i82-codex-target/w101a-probe
python3 - <<'PY'
p='crates/i82-sim/src/vehicle.rs'
s=open(p).read().replace('candidate[minor] = rounded;', '''candidate[minor] = if (target[minor] - rounded) * n[minor] > 0. {
                    if n[minor] > 0. { rounded.next_up() } else { rounded.next_down() }
                } else {
                    rounded
                };''')
open(p,'w').write(s)
PY
if cargo test -p i82-sim --locked --lib -- wave82:: --skip wave101_equal --nocapture --test-threads=16 > ../trial.log 2>&1; then
  echo 'Unexpectedly passed'
else
  grep -A1 panicked ../trial.log
fi
cargo test -p i82-sim --locked --lib -- wave101_equal --nocapture --test-threads=1 >../trial-paired.log
cd ..
python3 - <<'PY'
import re
from collections import Counter
for f in ['baseline','focused','trial-paired']:
 print(f)
 for line in open(f+'.log'):
  p=line.split()
  if 'angled 10240 ' in line: gap=float(p[2])*1e6; roof=float(p[-1])*1e6
  if 'grid8 ' in line and ' 10240 ' in line: plane=float(p[-1])*1e6
  if re.match('trajectory .* 8 10240 ',line):
   print(*[round(float(a),3) for a in p[-6:-1]],round(gap,6), round(plane,3),round(roof,3))
s=open('focused.log').read()
rows=[list(map(float,l.split())) for l in re.findall(r'jamb (.*)',s)]
rear=[list(map(float,l.split()[:5])) for l in re.findall(r'dual (\d+ .*?) \[',s)]
print(len(rows),len(rear),Counter(r[3] for r in rows),max(r[8] for r in rows))
for k in [[0],[1,2,3,4],[5],[6]]:
 print(k, min(r[3] for r in rear if r[2] in k),*[min(r[i] for r in rows if r[2] in k) for i in [4,6,7]])
for seed in [90,0x12345678]:
 x=[0]
 for i in range(10239):
  seed=(seed*1664525+1013904223)%2**32
  x.append(seed>>29)
 print([x.count(i) for i in range(8)],sum(max(0,x.count(i)-1280) for i in range(8)))
PY
BUILD
```

</details>

<details>
<summary>Component persistence with the matching debug libraries in the shared target</summary>

```bash
wave101_container i82-builder:latest <<'BUILD'
d=$CARGO_TARGET_DIR/debug/deps
rustc --edition 2024 -L dependency="$d" \
 --extern i82_sim="$(ls "$d"/libi82_sim-*.rlib)" \
 --extern glam="$(ls "$d"/libglam-*.rlib)" \
 --extern serde_json="$(ls "$d"/libserde_json-*.rlib)" -o roundtrip - <<'RS'
use i82_sim::{vehicle::{VehicleState,VehiclePhysicsSpec}, weapons::Hazard};
use serde_json::{json,to_value,from_value};
fn main(){
    let v=VehicleState::spawn(9,2,"test",true,true,VehiclePhysicsSpec::fallback_muscle(),glam::Vec3::ZERO,glam::Quat::IDENTITY);
    let mut car=to_value(&v).unwrap();
    car["script_controlled"]=json!(true);
    car["fire_driver"]=json!("Driver");
    car["threats"]["fire_owner"]=json!(9);
    car["threats"]["fire_rate_mult"]=json!(0.4_f32);
    car["threats"]["fire_timer"]=json!(3.25);
    let loaded=from_value::<VehicleState>(car.clone()).unwrap();
    let out=to_value(&loaded).unwrap();
    for k in ["fire_driver","script_controlled","threats"]{
        assert_eq!(car[k].to_string(),out[k].to_string());
    }
    let mut mine=from_value::<Hazard>(json!({"id":42,"owner_vehicle_id":9,"kind":"ProximityMine","source_driver":"Driver","position":[1,2,3],"radius":3.0,"damage":7500.0,"remaining_life":7.0,"arm_delay":0.0})).unwrap();
    assert!(!mine.mine_sensor_is_driver);
    mine.restore_retail_mine_references(&[loaded]);
    let restored=from_value::<Hazard>(to_value(&mine).unwrap()).unwrap();
    assert!(restored.mine_sensor_is_driver);
    assert_eq!(restored.source_driver.as_deref(),Some("Driver"));
    println!("{out_driver} {} {}",out["threats"],restored.mine_sensor_is_driver,out_driver=out["fire_driver"]);
}
RS
./roundtrip
BUILD
```

</details>

The following reuses the Wave 100 capture and offline replay block. It adds the new test to both native commands and the WASM export list. Run once after the full suite, with no preexisting replay directory or raw capture.

```bash
{
  echo "wave101_container i82-builder:latest <<'BUILD'"
  sed -n '/^export I82_TRACE_DRIVE=1 I82_TRACE_POST=1$/,$p' docs/PARITY_AUDIT_WAVE100.md | sed '/^\x60\x60\x60/,$d' | sed \
 -e 's/w100a/w101a/g' -e 's/wave100_container/wave101_container/g' \
 -e 's/wave100_result --nocapture/wave100_result wave101_restored --nocapture/g' \
 -e "s/'wave100_result'))/'wave100_result','wave101_restored'))/" \
 -e 's/cases.length!==11/cases.length!==12/' -e 's|cp /usr/bin/sccache .|rustc -V|'
} | (export -f wave101_container; export server; bash -e)
wave101_container i82-builder:latest <<'BUILD'
grep -oE 'DAMAGE .*' builder.log | grep -v '^DAMAGE restored ' | sha256sum
BUILD
```

After all jobs exit, remove the workspace and only its private target directories.

```bash
wave101_container i82-builder:latest <<'BUILD'
cd /work
rm -rf /work/w101a /tmp/i82-codex-target/w101a-{probe,replay,slim}
BUILD
```
