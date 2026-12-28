# Wave 100A simulation audit

The original banked row ends with **2,411.625 mm** of transverse travel on car 8. The seed favors the positive heading, and the supported contact solver adds a second positive bias. The wider roof changes clearance but leaves both banked final offsets unchanged. A rolling pedestrian could cut through a fixed corner between clear endpoints. The corrected minimum across 714 steps is **550.440 mm**. Retail fire patches and mines retain a driver reference that can differ from the chassis after a carjack.

## Car 8 and the roof

[The paired tests](../crates/i82-sim/src/mission/wave82.rs#L248) use the [Wave 99](PARITY_AUDIT_WAVE99.md) 27.7:1, 0.25 mm cases. Banked uses seed 90, forward first, pitched uses 305419896, reverse first. The mirrors exchange X and Z placement and headings. Each test carries eight offsets across 10,240 compressions per case. The 12 m panel extends the actual taper triangles from local Z = ±4 to ±6 m before the original pivot transform. The independent oracle clips top edges at the corresponding width. Plane and covered columns give the minimum vertical margin across all cars and cycles against the analytic taper. All corners are covered in the 12 m case. The SAT gap uses the inset hulls. Motion in mm excludes the first settling shove.

| Row | Panel (m) | Steering | Grid | Input | Net | Peak | SAT gap (µm) | Plane (µm) | Covered (µm) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Banked | 8 | 1723.990 | 691.426 | −3.791 | 2411.625 | 2419.458 | 0.078770 | 468.731 | 499.010 |
| Banked | 12 | 1723.991 | 691.426 | −3.791 | 2411.625 | 2419.458 | 0.078770 | 498.891 | 498.891 |
| Banked mirror | 8 | 1714.514 | 668.994 | −7.728 | 2375.781 | 2383.728 | 0.056215 | 469.089 | 499.129 |
| Banked mirror | 12 | 1714.514 | 668.994 | −7.728 | 2375.781 | 2383.728 | 0.056215 | 498.772 | 498.772 |
| Pitched | 8 | −311.205 | −203.572 | 10.469 | −504.308 | 1166.585 | 0.057907 | 499.010 | 499.010 |
| Pitched | 12 | −311.888 | −275.164 | 12.892 | −574.161 | 1166.585 | 0.057789 | 498.772 | 498.772 |
| Pitched mirror | 8 | −292.417 | −35.990 | −20.441 | −348.848 | 950.003 | 0.061963 | 499.010 | 499.010 |
| Pitched mirror | 12 | −289.100 | −19.097 | −13.520 | −321.718 | 1008.032 | 0.061963 | 498.772 | 498.772 |

The additional 40,960 compressions passed 2,703,360 unordered pair probes and 368,640 adjacent f64 SAT checks, immovable ends, floor and repeat-solve controls. The 490 µm covered guard and all existing ratio and checkpoint budgets remain. The wider panel changes the pitched paths, so extrapolating the previous plane alone would miss real solver differences.

### Where the banked drift enters

[Test instrumentation](../crates/i82-sim/src/vehicle.rs#L2974) records requested translation, ordinary f32 multiply/add displacement and actual displacement for each move. The [reconstruction](../crates/i82-sim/src/mission/wave82.rs#L874) checks intent and total against the stored offset to 1e−12 m each cycle. Every recorded move of car 8 in the eight runs was due to car 7. Car 8 itself has a ±0.005 rad yaw in the row frame. The sign changes with the **frame index** parity, independently of cycle parity. For the original banked run the bins below sum projected movements in mm.

| Pair step | Frame | Moves | Request | Ordinary rounding | Extra from supported projection |
| --- | --- | ---: | ---: | ---: | ---: |
| Equal support | Even | 35,304 | −14596.836 | 70.870 | 0 |
| Equal support | Odd | 36,372 | 14849.280 | −171.130 | 0 |
| One body supported | Even | 5,022 | −33355.792 | 20.422 | 1260.510 |
| One body supported | Odd | 5,217 | 34827.338 | −0.970 | −488.275 |

Seed 90 selects frames 0 through 7 respectively 1,289, 1,262, 1,252, 1,295, 1,246, 1,347, 1,235 and 1,313 times after settling. The signed request **per cycle** averages −9.548512 mm on even frames and +9.522066 mm on odd frames. For counts E, O and signed means e, o, the count term (O−E)(o−e)/2 gives **+1859.381 mm** and the equal-count term (O+E)(o+e)/2 gives **−135.391 mm**. The net is +1723.990 mm. The pitched seed instead has 5,157 even and 5,082 odd frames, giving −710.547 and +399.342 mm respectively. This decomposition holds the observed conditional means fixed. Reordering frames would also change the history.

Ordinary rounding sums to **−80.809 mm**. [project_supported](../crates/i82-sim/src/vehicle.rs#L2699) compensates for the rounded major coordinate by solving the remaining projected depth on the minor axis and rounding outward. On this skew pair the minor coordinate carries most of the transverse movement. A disposable finer split of the last column found 9,751 moves retaining the nearest major coordinate. Of these, 5,142 positive corrections added 4727.023 mm, 4,248 negative ones removed 3860.766 mm and 361 were zero. That is **+866.257 mm**. The 488 moves changing major coordinate contributed **−94.022 mm**. The resulting +772.235 mm over ordinary rounding accounts for the positive grid term. The mirror also has a positive extra projection (+762.343 mm) and negative ordinary rounding (−93.349 mm).

The split compares displacements at the same pre-contact positions. It does not establish that ordinary rounding would separate the row. The [Wave 98 heading experiments](PARITY_AUDIT_WAVE98.md#compression-trajectories) broke other controls. No production vehicle projection or tolerance changed.

## Moving jambs, fixed corner and release

[The regression](../crates/i82-sim/src/mission/wave78.rs#L2687) follows one roll per case at (2048, 12, 2048). Each 4 m leaf translates and rotates. Seven center X offsets are 70, 120, 180, 240, 300, 360 and 420 mm. Angles are ±(0.02, 0.04, 0.02, 0, −0.02, −0.04, −0.02) rad. The gap starts at 1.20 m, stays at 1.04 m for steps 2–5 and returns to 1.20 m for steps 6–7. Two oblique segments meet at local (X, Z) = (380…430, 400) mm in 1 mm increments. The 550 mm walker radius creates a circular contact boundary at the tip.

At X = 380 mm on the first crushed step the old endpoint check accepted **550.942 / 551.982 mm** of fixed clearance for negative / positive rotation, while the chord reached **547.291 / 548.006 mm**. Corrected chord minima are **550.656 / 550.550 mm**. With the chord check alone and credit for the already crushed start, two of the 102 paths still exceeded the 275 mm substep bound. Positive rotation at 391 and 404 mm produced steps of 330.508 and 331.800 mm.

[The solver](../crates/i82-sim/src/pedestrian.rs#L980) restarts from the stored pose when alternating wall projections have moved the proposed end beyond half a radius. It accounts for the existing deficit in the middle Bernstein constraint. It samples each proposed chord against [fixed geometry](../crates/i82-sim/src/world.rs#L1536) at √(radius × spacing) intervals, up to 128, with 1.8 spacings of detection margin. A deficit at fraction t needs 1/t as much endpoint displacement. It adds the most violated tangent and solves again. Moving constraints alone can relax. If no bounded solve succeeds it prefers a stationary chord when the start is statically clear. The eight-pass limit remains.

The independent static check proves both closest projections remain at the shared endpoint and minimizes squared distance along the chord analytically. The moving check samples each stored segment at 1,025 points and subtracts (walker travel + fastest tip travel)/2,048. Results below are minima in mm. The first release chord starts in the crushed pose.

| Steps | Static chord | Moving chord lower bound | Moving endpoint |
| --- | ---: | ---: | ---: |
| 1 | 550.440 | 550.287 | 550.351 |
| 2–5 | 550.440 | 518.700 | 518.849 |
| 6 | 550.445 | 519.366 | 550.391 |
| 7 | 550.445 | 550.274 | 550.351 |

The 714 solves took one pass 203 times, two passes 510 times and three passes once. None exhausted the cap. Maximum chord length was **145.704 mm**. A 1.04 m opening cannot accommodate a 1.10 m diameter. The 518.5 mm regression floor allows 1.5 mm below nominal half-width during crush. These numbers cover the supplied linear edge sweeps and the stated geometry. Arbitrary rotating surfaces and starts already inside fixed geometry remain unproved.

## Controller and source identity in the supplied DLL

All addresses are virtual addresses in `.game-data/re/i82sim.unpacked.dll`, SHA-256 `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5`. This is static disassembly. The numerical results come from the Rust simulations in Docker. No retail runtime capture was used.

**Save and restore.** ACTR follows +0x2dc at 0x1004a39e / 0x1004a3fe into 0x10027340 / 0x10027550. Between +0x134 and +0x13c, 0x10027461 reads byte +0x138 and 0x1002746c calls 0x10138fd0. The restore side passes its address at 0x100276d0 to 0x10138ff0 at 0x100276da. The controller routine returns false on a failed read at 0x100276eb. Its outer caller continues at 0x1004a409. The wrappers pass write/read selectors 1/0 to 0x10139010. Binary paths transfer one byte at 0x101390a7..af and 0x101390c0..c8. The text read stores the low byte at 0x1013908d.

Both simulation actor records now serialize `script_controlled` with a false default for missing fields, matching the clear constructor at 0x10025fb4. A separate JSON probe round-tripped true and false on both records, read omitted fields as false, and retained driver “Driver” with chassis 9 in both hazard kinds and an active burn. This verifies component records only. The port has no complete retail save loader.

**Result versus controller update.** The controller vtable at 0x1022c658 has 0x10026cb0 in slot +0x14. Calls at 0x1004ecaf and 0x1005f8f1 read the flag back at 0x1004ecbe and 0x1005f900. The update reads [0x102ee630]+0x40 at 0x10026cb9..be. A nonzero value clears +0x138 at 0x10026cd4 and returns via 0x10026ed5. The setter at 0x100d86d0 checks for an existing transition, sets +0x40 at 0x100d86ed and stores two arguments in +0x41/+0x42. Direct callers are 0x1003d5ca, 0x1003f05f, 0x10043c23 and 0x10047059.

The +0x40 transition schedules a later result. At 0x100d87ac..b5 it adds the f64 constant 20.0 at 0x10230188 to the simulation clock and stores the deadline at +0x48. The alternative millisecond clock uses 0.001 at 0x102300f8. The check at 0x100d97b3..9829 waits until the deadline is past. If +0x42 is clear, 0x100d9860..6a passes the Boolean value of +0x41 to 0x100f0130. Otherwise 0x100d9874..81 passes one. Thus the controller clear can precede the reported result on this path.

The script dispatcher writes a deadline to VM+0x1a8 and a result to +0x1a4. The stores for successAll are 0x1000be41/4d, failAll 0x1000bf50/5c, failAllObj 0x1000c075/81. When due, 0x1000e90b..2c calls 0x100f0130. After checking state 5 at 0x100f0136, that path writes the result to 0x102702a8 and 0x10270468 and sets [0x102ee630]+0x2e0 at 0x100f017e. The loop decrements it at 0x100f17f7..1815. These writes do not establish a +0x40 transition on the script result tick. The [result test](../crates/i82-sim/src/mission/wave78.rs#L2939) keeps a flagged self burn through each result and the following step, **4.5 total** in all three runs. No new interpretation of the global transition or VM timing was added.

**Carjack and dismount.** enterVehicle calls 0x10011710 at 0x1000def4 and reaches 0x1009a4a0 at 0x100117af. exitVehicle calls 0x10010f10 at 0x1000da75, requesting slot +0x178 with zero at 0x10010f32. The swap logic compares the incoming pedestrian with the existing +0x338 driver at 0x10099f20..43. A different, non-null occupant triggers +0x178 with one at 0x10099f90 before +0x174 at 0x1009a006. Vehicle table 0x1022d4b0 maps these to 0x10069b80 and 0x100be3c0. The exit request with argument zero can fail at 0x10069bdd. A successful exit calls 0x100be7e0 at 0x10069be6.

Dismount nulls +0x338 at 0x100be80b and clears the pedestrian's +0x3bc association via 0x100be8da → 0x1009c3ed. It saves team +0x194 to +0x198 and zeros +0x194 at 0x100be8f1..909. With a VM at global +0x2e4 (0x100be937), it calls 0x100265d0 and clears the vacated chassis controller at 0x100be95f. Boarding writes +0x338 at 0x100be6bf, associates the new driver at 0x100be6f6 and copies the team at 0x100be733. There is no corresponding controller byte copy. [Named mission drivers](../crates/i82-sim/src/mission.rs#L630) now retain their separate bit while seated. USER retains the pedestrian bit on dismount.

**Mines.** The constructor follows the +0x108 parent chain through 0x10084990 at 0x101b68f6. It retains the root in mine+0x164 at 0x101b69bd. The sensor rejects that actor at 0x101b75be..d3. The constructor also calls root slot +0xf0 at 0x101b69c7. In all three tables checked (0x1022cfd0, 0x1022d4b0, 0x1022fad0) this is 0x1004c600, which returns driver +0x338 when present and otherwise the vehicle. The reference is retained separately in +0x168 at 0x101b6a65..a7. Detonation passes +0x168 via 0x101b71c2..dc → 0x10083a6d..83 → 0x10079aa0. Live controller checks at 0x10079af9 and 0x10079e1e gate the ×0.4 at 0x10079e39.

**Fire.** The dropper follows the root at 0x101b4839..7f and substitutes a non-null VHCL driver at 0x101b48ad..ce. It passes that actor to 0x101a75e0 at 0x101b48f7..4912. The patch retains it at +0x294 (0x101a84ea), passes it to the next patch at 0x101a893d..4f and returns it at 0x101a73ad..bc. The vehicle applies type 4 at 0x100618d4..e7. A fresh status retains target/source at +0xc/+0x10 (0x10079835/53), and 0x100796cb refreshes only duration. Actor equality at 0x10078f84..8a and controller reads at 0x10078fc6, 0x10079033 and 0x10079079 select self ×0.2 or distinct ×0.4. A driver burning the former chassis is a distinct actor. The direct projectile paths at 0x10185bac..ea and 0x10185c9b..e2 pass the owner root without the dropper's explicit driver substitution. Those paths retain their prior source model.

**Reference persistence.** Mine slots serialize separately at 0x101b7217/2f and restore at 0x101b728f/732c with stores at 0x101b7324/73c1. Patch +0x294 uses 0x101aa723 and 0x101aa85d..6b. The common helper 0x10082630 maps PEDO through slot +0xf4 on write (0x10082672, table 0x1022e9c8 → 0x10091660, associated vehicle or self), writes an object index at 0x10082754 and calls slot +0xf0 on non-null lookup at 0x10082834. Thus actual load order could affect which actor a restored reference resolves to. No live retail evidence establishes the occupant at that instant. The port retains the named identity across its own record round trips.

[Source resolution](../crates/i82-sim/src/weapons.rs#L1844) reads USER or the named driver's current controller for the damage multiplier. The chassis ID remains available for sensor exclusion and existing event accounting. Legacy hazards without `source_driver` use the chassis, as do actors lacking a distinct modeled driver. The standalone weapons helper has no mission actor table and treats explicit drivers as uncontrolled. External Rust struct literals for `Hazard` must supply the new optional field.

[The carjack test](../crates/i82-sim/src/mission/wave78.rs#L2825) drops a mine and a fire patch with an ordered driver, then switches to USER. The mine stays armed on the same chassis. With the chassis flagged and the original driver flagged / clear, burn damage per tick is **4.5 / 11.25** and the center blast is **3,000 / 7,500**. A refresh from the chassis retains the original driver. Two burn steps plus the blast yield **3,009 / 7,522.5**. A separate dismount preserves the USER bit until popCam.

## Verification

All Rust execution ran inside Docker on the 48-core host dave@192.168.1.252. SHA-256 matched the seven edited Rust files in the checkout and builder. Rustfmt and Clippy with warnings denied passed. The final Wave 100 filter passed **4/4 in 7.05 s**. The final full suite passed **262 tests, 0 failed, 0 ignored** in 337.90 s. The doc-test target had no cases.

Both native images used rustc 1.97.1 (8bab26f4f). Both passed 11/11 replay tests, in 19.48 s on i82-builder:latest and 18.90 s on rust:1.97-slim-bookworm. The capture copy passed 4/4 tests in 18.31 s. The 200-file bundle measured 7,783,370 bytes (`a7f51b508c544553fdc47fd966901a06695a515cf4c97986b7aeb0f5c8fd32d2`). The test-only WASM measured 9,513,684 bytes (`b88afcd94287690cdd7c0bb69850931a249dcfaa356cc49bb3c0b1206f745a22`). The disposable export copy emitted 166 warnings from building test code as a library.

Node 22.14.0 and headless Chrome 159.0.8154.107 ran offline in design-harvester:chrome. Their complete logs matched, **220,098 lines and 57,252,121 bytes**. All **18** comparisons with the builder passed. An initial global lexical sort of WASM exports ran wave100 before wave72, moving the three result rows from the end to the beginning of MISSION. The replay below invokes tests in Rust module order and compares emitted rows without sorting them.

| Stream | Rows | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| TRACE | 109,998 | 39,572,812 | `ea343c34e04fab3513cfed54ef9db26b014a1b4ee03ff9707b75394ababb63b4` |
| PAIR | 109,998 | 17,669,976 | `2c534a72c3b121c7f5c3fa243b0c3752d8d900fcb7c273c8654d802109d5cf8c` |
| MISSION | 24 | 1,980 | `fb03fd5df53e8586e400e3625ddaedabf533d2cb6b6cccd5cde5ad8f0b75a4a7` |
| PAIR\|MISSION | 110,022 | 17,671,956 | `653e347e45cfef0447834fc3d42f8cfe7f087e605453567caeec69aa386e91b8` |
| driver | 1 | 167 | `9449eb0aae4e007c719c4a967bf58ecf26f1fecb60921e533b3cedf94b1b5d74` |
| DAMAGE | 33 | 1,011 | `a7ded6cd3c48156050b518216ceabd190628fad77e8a60c275731c594953de3d` |

The first 21 MISSION rows, first 110,019 combined rows and last 28 DAMAGE rows individually reproduce the Wave 99 hashes. The five added DAMAGE rows are two driver swaps and three results. Long compression and jamb tests run natively. WASM covers the eleven replay cases.

## Wave 101 priorities

1. Compare paired equal-count frame schedules with the original ordering. Test a minor-coordinate selection that limits accumulated drift while retaining every SAT, roof and historical path guard.
2. Combine the swept crush with a change from tip to face contact and a second fixed obstacle. Exercise cap exhaustion and initially obstructed stationary fallbacks.
3. Capture retail object-list restoration order for occupied and swapped drivers. Check sensor exclusion after loading, active status persistence and the timing of global +0x40 in live match exits. Repeat the expanded streams on physical ARM64 when available.

## Reproduction

Run the Bash blocks in order from the workspace root. Local work is limited to reading the DLL and copying source. The workspace must be fresh. Use the existing remote cache and game-data mounts.

```bash
set -e
dll=.game-data/re/i82sim.unpacked.dll
sha256sum "$dll"
for span in 1004a390-1004a430 10027340-10027826 10138fd0-101390e0 \
  10026cb0-10026edb 1004ec7c-1004ecd2 1005f8be-1005f912 \
  1000bdbc-1000c090 1000e90b-1000e934 100f0130-100f01be 100d86d0-100d87fe 100d97ab-100d9889 \
  1000da43-1000da82 1000de93-1000df0f 10010f10-10010f3a 10011710-100117bc \
  10099f1a-1009a00c 10069b80-10069bf1 100be3c0-100be9ff 1009c3e0-1009c3f8 \
  101b68e1-101b6ab8 1004c600-1004c630 101b71a0-101b73ff 101b7590-101b7604 \
  10083a40-10083a88 10079acb-10079b1b 10079dd3-10079e40 \
  101b4839-101b4917 101a84e1-101a8526 101a8937-101a8954 101a7370-101a73de \
  10061872-100618ec 10079691-100796d2 100797e0-1007988c 10078f66-100790a0 \
  10185bac-10185ce8 101aa718-101aa890 10082630-10082845 10091660-10091690; do
  objdump -d -Mintel --no-show-raw-insn --start-address=0x${span%-*} \
    --stop-address=0x${span#*-} "$dll"
done
objdump -d -Mintel --no-show-raw-insn "$dll" | grep -E 'call +0x100d86d0|BYTE PTR \[e..\+0x138\]'
python3 - <<'PY'
import struct
d=open('.game-data/re/i82sim.unpacked.dll','rb').read()
print([struct.unpack_from('<d',d,k)[0] for k in [0x2300f8,0x230180,0x230188]])
for base in [0x22c658,0x22cfd0,0x22d4b0,0x22fad0,0x22e9c8]:
    print(hex(0x10000000+base),[hex(struct.unpack_from('<I',d,base+k)[0]) for k in [0x14,0xf0,0xf4,0x174,0x178]])
PY

server=dave@192.168.1.252
ssh "$server" 'mkdir /tmp/i82-codex-work/w100a'
rsync -a Cargo.toml Cargo.lock crates "$server:/tmp/i82-codex-work/w100a/"
wave100_container() {
  ssh "$server" "docker run -i --rm -w /work/w100a \
    -v /tmp/i82-codex-work:/work -v /tmp/i82-codex-target:/tmp/i82-codex-target \
    -v /tmp/i82-build/.game-data:/work/.game-data:ro \
    -v /tmp/i82-cargo-cache:/usr/local/cargo/registry \
    -v /tmp/i82-sccache:/root/.cache/sccache \
    -e CARGO_TARGET_DIR=/tmp/i82-codex-target -e RUSTC_WRAPPER=sccache \
    $* bash -e"
}
wave100_container i82-builder:latest <<'BUILD'
ln -s ../.game-data .game-data
rustup component add rustfmt
rustfmt --edition 2024 --check crates/i82-sim/src/{lib,mission,vehicle,weapons,pedestrian,mission/wave{78,82}}.rs
cargo clippy -p i82-sim --locked --all-targets -- -D warnings
cargo test -p i82-sim --locked -- --test-threads=16
cargo test -p i82-sim --locked --lib -- wave100_ --nocapture --test-threads=1 >focused.log
cargo test -p i82-sim --locked --lib -- wave99_mirrored wave100_wide --nocapture --test-threads=1 >roofs.log
grep -E 'DAMAGE|test result' focused.log
grep -E 'pair8|grid8 .* 10240 |trajectory .* 8 10240 |angled 10240' roofs.log
python3 - <<'PY'
import re
from collections import Counter
rows=[list(map(float,l.split())) for l in re.findall(r'jamb (.*)',open('focused.log').read())]
print(len(rows),Counter(r[3] for r in rows))
for sign in [-1,1]:
 s=[r for r in rows if r[1]==sign]
 print(sign, 'fixed',min(r[4] for r in s),'end',min(r[5] for r in s),'max chord',max(r[8] for r in s))
 for legs in [[0],[1,2,3,4],[5],[6]]:
  t=[r for r in s if r[2] in legs]
  print(legs,[min(r[k] for r in t) for k in [4,5,6,7]],max(r[3] for r in t))
 print('first crush 380',s[1])
PY
python3 - <<'PY'
import ast
for l in open('roofs.log'):
 if l.startswith("pair8"):
  p=ast.literal_eval(l[l.index('{('):].title())
  a,b=[sum(p[x,i][1] for x in (True,False)) for i in [0,1]]
  n,m=[p[True,i][0] for i in [0,1]]
  c,d=[sum(p[x,i][2] for x in (True,False)) for i in [0,1]]
  e,f=[p[True,i][3] for i in [0,1]]
  print('contrib',a,b,c,d,e,f,'means',a/n,b/m,'skew/count', (a/n+b/m)*(n+m)/2,(b/m-a/n)*(m-n)/2,'nearest',c+d,'extra',e+f)
 if l.startswith('angled 10240 '): print('gap',float(l.split()[2])*1e6,'roof',float(l.split()[-1])*1e6)
 if l.startswith('grid8 ') and ' 10240 ' in l: print('plane',float(l.split()[-1])*1e6)
PY
BUILD
```

For the finer split only, in a disposable source copy replace the `contributions` key in wave82 with the following and rerun wave99_mirrored. Group the last column by whether the major difference is zero and by the sign of the transverse difference.

```rust
let extra = step.stored - step.nearest;
let major = if axis.x.abs() > axis.z.abs() { 0 } else { 2 };
let key = (step.supported, frame % 2, extra[major].total_cmp(&0.),
           extra.dot(lateral).total_cmp(&0.));
```

<details>
<summary>Component JSON round trips using the builder's existing dependency artifacts</summary>

The shared debug target had one matching rlib each for i82_sim, glam and serde_json. This standalone check requires those compatible artifacts.

```bash
wave100_container i82-builder:latest <<'BUILD'
d=$CARGO_TARGET_DIR/debug/deps
rustc --edition 2024 -L dependency="$d" \
 --extern i82_sim="$(ls "$d"/libi82_sim-*.rlib)" \
 --extern glam="$(ls "$d"/libglam-*.rlib)" \
 --extern serde_json="$(ls "$d"/libserde_json-*.rlib)" \
 -o roundtrip - <<'RS'
use i82_sim::{pedestrian::PedestrianState, vehicle::{VehicleState,VehiclePhysicsSpec}, weapons::Hazard};
use serde_json::{json, to_value, from_value};
fn main(){
    let v=VehicleState::spawn(9,2,"test",true,false,VehiclePhysicsSpec::fallback_muscle(),glam::Vec3::ZERO,glam::Quat::IDENTITY);
    let p=PedestrianState::default();
    for mode in [None,Some(false),Some(true)] {
        let mut car=to_value(&v).unwrap();
        let mut ped=to_value(&p).unwrap();
        for record in [&mut car,&mut ped] {
            if let Some(flag)=mode { record["script_controlled"]=json!(flag); }
            else {record.as_object_mut().unwrap().remove("script_controlled");}
        }
        car["fire_driver"]=json!("Driver");
        car["threats"]["fire_owner"]=json!(9);
        car["threats"]["fire_timer"]=json!(5.0);
        let restored=to_value(from_value::<VehicleState>(car).unwrap()).unwrap();
        let walker=to_value(from_value::<PedestrianState>(ped).unwrap()).unwrap();
        assert_eq!(restored["script_controlled"],json!(mode.unwrap_or(false)));
        assert_eq!(walker["script_controlled"],restored["script_controlled"]);
        assert_eq!(restored["fire_driver"],"Driver");
        assert_eq!(restored["threats"]["fire_owner"],9);
        println!("controller {:?} => {} {}",mode,restored["script_controlled"],walker["script_controlled"]);
    }
    for kind in ["FirePatch","ProximityMine"]{
        let mut h=json!({"id":42,"owner_vehicle_id":9,"kind":kind,"position":[1,2,3],"radius":3.0,"damage":7500.0,"remaining_life":7.0,"arm_delay":0.0});
        assert!(from_value::<Hazard>(h.clone()).unwrap().source_driver.is_none());
        h["source_driver"]=json!("Driver");
        let restored=to_value(from_value::<Hazard>(h.clone()).unwrap()).unwrap();
        assert_eq!(restored["source_driver"],"Driver");
        assert_eq!(restored["owner_vehicle_id"],9);
        println!("{} {} {}",kind,restored["source_driver"],restored["owner_vehicle_id"]);
    }
}
RS
./roundtrip
BUILD
```

</details>

<details>
<summary>Rebuild the 11 native and WASM cases and compare all six streams</summary>

Only the disposable replay copy gets the capture loader, embedded inputs, emit hook and exports. The slim target and replay target are private. Any unimplemented WASM import throws if called.

```bash
wave100_container i82-builder:latest <<'BUILD'
export I82_TRACE_DRIVE=1 I82_TRACE_POST=1
cargo test --locked -p i82-sim --lib -- wave72_t09 wave72_t11 wave73_t09 wave74_t09 wave97_driver wave98_fire wave98_patch wave99_controller wave99_mine wave100_driver wave100_result --nocapture --test-threads=1 > builder.log
tail -3 builder.log
cp /usr/bin/sccache .
mkdir replay
cp -a crates Cargo.* replay/
cd replay
export CARGO_TARGET_DIR=/tmp/i82-codex-target/w100a-replay
ln -s ../../.game-data .game-data
python3 - <<'PY'
from pathlib import Path
p=Path("crates/i82-sim/src/lib.rs")
s=p.read_text().replace('        let vfs = LocalDirProvider::open(&dir).unwrap();\n        let msa_name = format!("{level}.msa");', r'''
        struct Capture(LocalDirProvider);
        impl VfsProvider for Capture {
            fn read_bytes(&self, name:&str)->i82_vfs::VfsResult<Vec<u8>>{
                use std::io::Write;
                let data=self.0.read_bytes(name)?;
                let mut f=std::fs::OpenOptions::new().create(true).append(true).open("/work/w100a/raw").unwrap();
                let name=name.replace('\\',"/").to_lowercase();
                f.write_all(&(name.len() as u32).to_le_bytes()).unwrap();
                f.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
                f.write_all(name.as_bytes()).unwrap();
                f.write_all(&data).unwrap();
                Ok(data)
            }
            fn exists(&self,n:&str)->bool{self.0.exists(n)}
            fn list_files(&self)->Vec<String>{self.0.list_files()}
            fn list_by_ext(&self,e:&str)->Vec<String>{self.0.list_by_ext(e)}
            fn entry_info(&self,n:&str)->Option<i82_vfs::VfsEntryInfo>{self.0.entry_info(n)}
        }
        let vfs=Capture(LocalDirProvider::open(&dir).unwrap());
        let msa_name = format!("{level}.msa");''',1)
assert 'struct Capture' in s
p.write_text(s)
PY
cargo test --locked -p i82-sim --lib -- wave72_t09 wave72_t11 wave73_t09 wave74_t09 --test-threads=1 > ../capture.log
cd ..
python3 - <<'PY'
import struct
d={}
with open('raw','rb') as f:
 while h:=f.read(8):
  n,k=struct.unpack('<II',h)
  name=f.read(n)
  d[name]=f.read(k)
with open('bundle','wb') as f:
 for name,b in sorted(d.items()):f.write(struct.pack('<II',len(name),len(b))+name+b)
print(len(d))
PY
wc -c bundle; sha256sum bundle
tail -3 capture.log
cp -a crates/i82-sim/src/. replay/crates/i82-sim/src/
cd replay
python3 - <<'PY'
from pathlib import Path
import re
root=Path('crates/i82-sim/src')
p=root/'lib.rs'
s=p.read_text()
a=s.index('        let dir = Path::new',s.index('pub(super) fn load_test_session_mode'))
b=s.index('        let msa_name =',a)
s=s[:a]+'''
        let vfs=i82_vfs::MemoryOverlayProvider::new();
        let mut data=include_bytes!("/work/w100a/bundle").as_slice();
        while !data.is_empty(){
            let n=u32::from_le_bytes(data[..4].try_into().unwrap()) as usize;
            let k=u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
            vfs.insert(std::str::from_utf8(&data[8..8+n]).unwrap(),data[8+n..8+n+k].to_vec());
            data=&data[8+n+k..];
        }
''' +s[b:]
p.write_text(s)
for wave in [72,73,74,75,78]:
 p=root/f'mission/wave{wave}.rs'
 s=p.read_text()
 s=re.sub(r'std::env::var_os\("I82_TRACE_(DRIVE|POST)"\).is_some\(\)','true',s)
 s='''macro_rules! println {
    ($($t:tt)*) => {{
        let msg=format!($($t)*);
        #[link(wasm_import_module="env")] unsafe extern "C" { fn emit(p:*const u8,n:usize); }
        unsafe { emit(msg.as_ptr(),msg.len()) }
    }};
}
'''+s
 for name in re.findall(r'#\[test\]\s+fn (\w+)\(',s):
  if name.startswith(('wave72_t09','wave72_t11','wave73_t09','wave74_t09','wave97_driver','wave98_fire','wave98_patch','wave99_mine','wave99_controller','wave100_driver','wave100_result')):
   s=re.sub(r'#\[test\]\s+fn '+name+r'\(', '#[unsafe(no_mangle)]\npub extern "C" fn '+name+'(',s)
   print(name)
 p.write_text(s)
PY
cargo rustc --locked --release --lib -p i82-sim --target wasm32-unknown-unknown --crate-type cdylib -- --cfg test >../wasm.build 2>&1 || { grep -E '^error|rust-lld: error:' ../wasm.build | cut -c1-220 | head -12; exit 1; }
cp /tmp/i82-codex-target/w100a-replay/wasm32-unknown-unknown/release/i82_sim.wasm ../sim.wasm
wc -c ../sim.wasm; sha256sum ../sim.wasm
BUILD
wave100_container rust:1.97-slim-bookworm <<'BUILD'
rustc -V
export PATH=$PWD:$PATH CARGO_TARGET_DIR=/tmp/i82-codex-target/w100a-slim
export I82_TRACE_DRIVE=1 I82_TRACE_POST=1
cargo test --locked -p i82-sim --lib -- wave72_t09 wave72_t11 wave73_t09 wave74_t09 wave97_driver wave98_fire wave98_patch wave99_controller wave99_mine wave100_driver wave100_result --nocapture --test-threads=1 > slim-fresh.log
tail -3 slim-fresh.log
BUILD
wave100_container --network=none design-harvester:chrome <<'BUILD'
cat > replay.js <<'JS'
async function replay(bytes) {
  const wasm=await WebAssembly.compile(bytes), decoder=new TextDecoder(), rows=[];
  const cases=WebAssembly.Module.exports(wasm).map(e=>e.name).filter(n=>n.startsWith('wave')).sort();
  // Match native module order, then lexical test name within wave78.
  const group=n=>/^wave7[234]_/.test(n)?0:1;
  cases.sort((a,b)=>group(a)-group(b));
  if(cases.length!==11)throw Error('missing tests');
  for(const name of cases) {
    const imports={};
    for(const i of WebAssembly.Module.imports(wasm)) {
      (imports[i.module]??={})[i.name]=()=>{throw Error(i.name)};
    }
    imports.env.emit=(p,n)=>rows.push(decoder.decode(new Uint8Array(instance.exports.memory.buffer,p,n)));
    const instance=await WebAssembly.instantiate(wasm,imports);
    instance.exports[name]();
  }
  return rows.join('\n')+'\n';
}
if(typeof document==='undefined')replay(require("fs").readFileSync("sim.wasm")).then(s=>process.stdout.write(s));
JS
python3 - <<'PY'
import base64
b=base64.b64encode(open('sim.wasm','rb').read()).decode()
open('run.html','w').write('<!DOCTYPE html><body><script>'+open('replay.js').read()+'replay(Uint8Array.from(atob("'+b+'"),c=>c.charCodeAt(0))).then(t=>document.body.textContent=t).catch(e=>document.body.textContent=e.stack);</script></body>')
PY
node --version; google-chrome --version
node replay.js > node.log &
n=$!
google-chrome --headless --disable-gpu --disable-dev-shm-usage --no-sandbox --no-first-run --disable-background-networking --user-data-dir=/tmp/isolated --virtual-time-budget=120000 --dump-dom file:///work/w100a/run.html > chrome.html 2> chrome.err
wait "$n"
python3 - <<'PY'
from html import unescape
s=open('chrome.html').read().split('<body>',1)[1].rsplit('</body>',1)[0]
open('chrome.log','w').write(unescape(s))
PY
wc -lc node.log chrome.log
cmp node.log chrome.log
BUILD
wave100_container i82-builder:latest <<'BUILD'
set -eo pipefail
export LC_ALL=C
cmp node.log chrome.log
for stream in TRACE PAIR MISSION 'PAIR|MISSION' driver DAMAGE; do
    grep -oE "($stream) .*" builder.log > reference
    printf '%s ' "$stream"
    wc -lc < reference
    sha256sum reference
    for target in slim-fresh node chrome; do
        grep -oE "($stream) .*" "$target.log" > actual
        cmp reference actual
    done
done
BUILD
```

</details>

After all jobs exit, remove the disposable workspace and private targets. Leave the shared builder caches in place.

```bash
wave100_container i82-builder:latest <<'BUILD'
cd /work
rm -rf /work/w100a /tmp/i82-codex-target/w100a-{replay,slim,probe}
BUILD
```
