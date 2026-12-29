# Wave 110A — suspension, drivetrain, pedestrians and arena drivers

Static audit of the unpacked retail i82sim.dll, image base 0x10000000. All addresses are virtual addresses. The four-runtime comparisons exercise Open82 at 80 Hz. No retail process or retail trajectory capture was available. The evidence supports specific rules below. Whole-game 1:1 parity remains unverified.

## Wheel contact and landing

| Retail evidence | Result in [vehicle.rs](../crates/i82-sim/src/vehicle.rs) |
| --- | --- |
| 0x10056996–0x100569b6, 0x10056a76–0x10056a96 | Missing spring tiers changed from 1.3 to 1, differential from 3.1 to 3.538. Preserve real CDF values and the separate rig fallback. |
| 0x1005644a–0x1005655a → 0x100caf00, 0x100caf7f–0x100cb030 | Each mount Y supplies its own radius R (+0x230), with reciprocal at +0x234. Set droop D = 0.34 × spring tier × R and upward limit U = 0.20R. Use W = 0.25 × mass × **19.6** for preload, k = W/D and c = 1.5√((W/19.6)k). Previously world gravity changed preload. The roof spring at 0x100563ca–0x100563f0 uses 1.22 × 19.6 × mass and 3√(mass × k). |
| 0x100645b0–0x100648d4, 0x100cc2b0–0x100cc602, 0x100cc610–0x100cc791 | Full extension probe is R + D below hub along body up. Compression x is positive ground height above the probe. Use kx + cΔx/dt for either sign of Δx when dt > 0.0001. Nonpositive load unloads the wheel. Display travel stops at U. Strict x − D > U doubles positive load and reports excess depth. No second wheel impulse found. |
| 0x10062c74–0x10062ccf, 0x100630d8–0x10063129, 0x10063144–0x10063288 | On a new bottom-out, drop > 30 m destroys. Normal closing speed q = −v·n > 20 adds 5q(q−20). Inverted up·n < 0 with speed s > 10 adds 5s(s−10). Keep the separate corner and wheel tests. |
| 0x10063293–0x100632f8, 0x10274c88, 0x1013b6b0–0x1013b723, 0x1026c7b8 → 0x1006da70 → 0x1006d920–0x1006d9b7 | Replaced the position hash with a sequential 15-bit draw. Only wheel bottom-out and damage > 3000 consume a draw, even at rounded 0% or guaranteed damage. Compare draw % 100 strictly below nearest-even 0.015 × (damage−3000). Subtract one named SUSPENSI tier, saturating there. A ruined spring no longer passes damage to brakes. |

The support replay returned identical load bits at world gravities 19.6 and 9.8. Closing speeds 20, 21 and 56 m/s produced damage 0, 105 and 10,080. Two 5,400-damage trials drew remainders 36 and 26 against 36%. The second damaged suspension. The vehicle-local draw stream is shared with driver hits and retains its old serialized name. Retail uses a global register.

**Solver boundary.** The explicit chassis integrator still caps compression at D + U + 0.35 m, derivative at ±12 m/s and final force at 18W. Removing the limits caused T09 bridge landing regressions, including with just the force limit restored. These are Open82 stability limits. The port’s support ray, contact correction and two force passes remain approximations at discontinuities.

## Engine, gearbox and specials

* 0x1006267f–0x100626e6 calls 0x10101b50–0x10101b9d and projects all three velocity components onto body forward. 0x10062835–0x100628a9 uses the left rear wheel reciprocal. Replaced flat road speed and a shared radius with abs(v·forward) × 9.5492964 / Rₗᵣ. 0x1007c960–0x1007caa2, 0x1022dd28 and 0x1007d450–0x1007d480 give 1050 + wheel RPM × (ratio × differential), ratios 2.6, 0, 2.52, 1.88, 1.46 and 1.
* 0x1007ded0–0x1007df42 picks the first forward gear strictly below 6000 RPM for throttle > 0.8, otherwise 3200. Equality advances, and downshifts use the same scan. With a 0.5 m rear wheel at 15 m/s the replay switches from second to first between 0.80 and 0.81. 0x1007cd73–0x1007cfb8 covers damaged transmission caps, neutral at 1050 and the 550 wheel-RPM free-rev split. 0x100ff7bf–0x100ff8b9 gates player direction at ±4 m/s and signed pedal ±0.4. Small brake inputs previously engaged reverse. Retain the handbrake guard. The delays at 0x1007c670 and 0x1007cc5a–0x1007cd08 are starter delays.
* 0x1007d550–0x1007d621, 0x1007d680–0x1007d730 retain 746 W/hp. Reverse above 3500 scales by 1−(rpm−3500)²/2250000. Forward above 5000 scales by 1−5e−10(rpm−5000)³. Burnout below 5000 uses 1−1e−9(rpm−5000)³. Floor at zero. Reverse factor is 4, burnout first above 0.8 uses 10, other burnout uses 1, ordinary first above 0.5 uses 8 and other forward drive uses 2. Apply 0.0005 × pedal × geared power × total ratio.
* 0x101c4fed–0x101c50e0 and table 0x101c5d43 check 2.5 s per object. The installed gspno2_1/2 and gspsccl1/2 WDFs each carry five charges. Their rates 0.15 and 0.2 do not set the lockout. [Weapons](../crates/i82-sim/src/weapons.rs) now report the fixed interval on the gauge. [Session](../crates/i82-sim/src/lib.rs) shares activation, charge debit, sound and events across drivers. Bot NO2 formerly omitted the event. Both car-specific effects check the chassis after debit.
* 0x101cb9e0–0x101cb9f5 passes local age zero. 0x101c5cb0–0x101c5cf6 → 0x1007d900–0x1007d956 adds 5−age seconds. 0x1007cd28–0x1007cd70 and 0x1007cfe7–0x1007d079 give 5× above 2 s and 5(0.5 + 0.25t) for 0 < t ≤ 2 before engine health. The two slots stack to 10 s, with 3.75× at one second.
* 0x101c50e7 and 0x101c545c–0x101c57da clear flag 0x40000 and add 14 × body up plus 0.25 × forward, negating the latter only for v·forward < 0. No ground requirement. The inverted replay fires at rest, fires a second unit in reverse while airborne and reuses the first on tick 200, after rejection on 199. The remote +0x16c path and packet age are outside this local replay.

The new projection changes T11 survivor steering at tick 3924 from 0xbda389af to 0xbda3868c. Escape moves 12777 → 12792 and failure 13234 → 13242. [Wave 72](../crates/i82-sim/src/mission/wave72.rs) pins all three. On M10 a_eramp1 the car clears the lip without wall hits, peak vertical speed 15.86 m/s, final x 1744.5. Replaced the old > 41 m apex assumption with 40.66 ± 0.05 m, retaining the speed and clearance assertions. These are Open82 regression measurements.

## Pedestrian and .45

| Evidence | Behavior and limits |
| --- | --- |
| 0x1026f00c–0x1026f030, 0x10094e8b–0x10094ecb, 0x100986e2–0x100988cb, 0x1009a360 | Installed Taurus, Skye, Contra and SSS STF walk/jog/run speeds are 1.7/4.62/6.84. Dickie and Sheriff use 1.658/4.62/5.056. All six declare jump height 2. The four shipped on-foot USER starts select Taurus. Normalized turn × 4 and signed 0.2, 0.3 and 0.5 state tests are visible. The port accepts yaw in radians/s, caps diagonal speed, uses walk for backward travel and the requested gait for strafe. The state-dependent animation vector at 0x10095203–0x10095489, alternate NPC gaits and caller input mapping remain outside that approximation. |
| 0x10096bde–0x10096cce, 0x10096d1c–0x10096e4c, 0x10096fba–0x10097059, 0x10097261–0x10097291 | [Pedestrian](../crates/i82-sim/src/pedestrian.rs) now integrates velocity first using 9.8 m/s² and a −40 m/s floor. Formerly it used 19.6 and an analytic half-step. The port derives launch speed √(2gh) ≈ 6.261 m/s from the height field. Its fixed-step apex is 1.961 m. No independent positive jump writer was established. Retail also probes for > 0.5 m support separation, while Open82 retains its sweep and snap solver. |
| 0x100991f3–0x10099243, 0x1009924c–0x10099396 → 0x1009a850–0x1009a8d8 | Previously all falls were harmless. Preserve support height through flight. Before snapping, drop > 6 or full velocity squared > 100 kills locally. Exactly 6 and velocity (6,−8,0) survive. The replay survives 2 m and records a death with no attacker at tick 95 from 7 m. Invincibility and the existing one-death scoring path still apply. |
| 0x1009dd40–0x1009ddfb, 0x1009ded0–0x1009df8f, 0x1009e01b–0x1009e0de, 0x1009e1d7–0x1009e2aa, 0x1001179d, 0x10060767–0x1006078a | Entry rejects speed > 5 m/s and horizontal range > 10 m. Both mirrored doors test a strict 1.8 m radius with vertical displacement weighted by 0.1, facing the chassis with dot > 0.3. Added the strict scripted 5.5 m check behind the VM’s 4.5 m gate. Exit requires speed < 10. Tests cover 5 vs 5.001, denied/allowed occupied cars and a first window shot after boarding. Passage sweeps, team and remote-ownership restrictions are port rules. |
| 0x10093de1, 0x1026eec8 + 0x28, 0x10092434–0x10092497, 0x10097889–0x100978ed, 0x10098409–0x1009843e | Taurus animation index 23 ends at 0.45 s. Replaced the common 0.35 s interval and epsilon reset. At 80 Hz stored float elapsed time after 36 updates is 0.44999984. Held trigger fires on ticks 0, 37, 74, 111. |
| 0x1007b86f–0x1007b8d4, 0x1007adf7–0x1007ae09, 0x1007b1e0–0x1007b295, 0x1007be61–0x1007bea5, 0x1007bf74–0x1007bfb8 | L/R_VSHTTA arm clips end at 1 and 0.966667 s. Recoil starts at 0.666667, with 0.0001 end tolerance. Include one update entering recoil and one returning to ready. Held left shots occur at 0, 29, 58, 87 and right at 0, 26, 52, 78. Reset the old foot clock on entry. This models a ready arm. Initial deploy, lowering and side-transition animation are unmodeled. Forward aim uses left timing. |
| 0x1007b549–0x1007b56e and 0x1009b231–0x1009b259 → 0x1019f230–0x1019f347, 0x101bd36c | Both use the same 100 m/s, 1.5 s, 10-damage projectile. Nominal reach 150 m before discrete expiration or collision. No magazine, ammo debit or reload found on either trigger path. |

## AI and objectives

* 0x100260d4–0x1002610a constructs a 0.2 s smoother at 0x101038d0. 0x10026ced → 0x10103910–0x101039b5 interpolates by min(dt/0.2,1). 0x10026e0e–0x10026e3a writes analog steer. [Arena drivers](../crates/i82-sim/src/ai.rs) now start a full turn at 0.0625 instead of the keyboard minimum 0.3. 0x10026e46–0x10026ea0, 0x10026f10–0x10026f86 and 0x100c19a8/0x100c2307 show signed control writes, virtual throttle +0x144 and a 0.5 fallback. The tactical blend at 0x10026f90–0x100271de, authored route handling, speed planning, braking, recovery and skill bands remain approximations.
* 0x10026847–0x100268d7 calls +0xb4 then +0xac for **each** accepted mount. Removed the first-success break and moved aiming from the nose to the mount’s actual rear, fixed or slewed bore. Two front guns and one rear gun now take their respective shots. 0x101c3510–0x101c35e5 dispatches by class. 0x101c29a0–0x101c2a49 requires full seeker progress and reports IR/radar warnings to the user via 0x101421d0. The port keeps its explosive clearance checks and skill cones. Generic lead, burst selection at 0x101c2d80 and simultaneous independent seeker locks remain incomplete.
* Oil/fire constructor 0x101b3bea–0x101b3d73 and table 0x102340f0 + 0xb4 → 0x101b4c70–0x101b50e1. Paint 0x101bb53a–0x101bb5c9 and 0x102345d0 + 0xb4 → 0x101bbbe0–0x101bbfc9. Mine 0x101c04c3–0x101c053f sets class 12, selecting 0x101c2530–0x101c2964. Class 14 at 0x101c0621–0x101c069d selects smoke at 0x101c2130, distinct from paint.
* Replaced a common 3–32 m rear cone with minimum shooter speeds 7/3/8 m/s for oil or fire/paint/mine and pursuer speed ≥ 4. Require charge ≥ draw × capacity × (0.35/1/0.4) / 33000, nonnegative shooter forward speed except paint, and both shooter and 20 m aft point within 80 m. Require distance² ≤ next draw × 6400 / 33000. Project horizontal separation onto pursuer forward, reject negative projection or distance² − projection² above width². Width is 6 m for paint, otherwise 6 + 8(1−|forward dot|). Oil/fire retain a per-mount 0.8 s burst. The replay produces three strip contacts with no second draw pair. Open82 uses its session effects stream.
* The special selector at 0x10060504–0x1006062d and activation at 0x101cb9e0 are separate from the weapon loop. 0x1004f876–0x1004f963 also references the inventory enumerator 0x101cbaa0–0x101cbb4a. No warning-to-automatic-flare/chaff dispatch was established in this controller. No guessed reaction timer was added. Fire-X while burning and NO2 on a long straight remain Open82 policies. Shared activation prevents charging a locked or empty slot and emits one firing event.

### Objective evidence

The installed scripts use opcode 13 (0x1000e7b2 → 0x1000a200). Resolve command names at 0x10008d50–0x10008da6 before indexing 0x1000dffa. PC numbers below identify actual call sites. [Mode logic](../crates/i82-sim/src/modes.rs) now excludes hidden, regenerating and unoccupied targets and shares a single planner with the live AI.

| Mode | Evidence and replay decision |
| --- | --- |
| Kill Fest | mbrawl.slc PCs 3188/3204 nearestEnemy (0x1000c138 → 0x10009d00), 3425/3480 pathToTarget at 24, 3501/3556 hpLesser(actor,1,50), 3504/3508 isNearestRegen/nearestRegen and 3535/3596 attack. 0x1000c98d–0x1000c9f7 → 0x10010fc0–0x10011041 compares combined current HP (+0x1c8/+0x1cc) to maxima (+0x1d4/+0x1d8), initialized at 0x1006db0d–0x1006dc28. Changed the 35% armor/condition policy to < 50% combined in these two scripted modes. Healthy bot targets nearest enemy 2. |
| Hot Potato | mpotat.slc PCs 3404/3407/3410 and 3466/3469/3472 query isPotato, whoHasPotato and nearestPotatoTarget (0x1000c18d, 0x1000c1b2, 0x1000c1f3 → 0x10009a50–0x10009cf6). The carrier branch tests HP at 3533 before attack at 3567. Removed the unsupported 8 s override. PCs 3800/3862 evade the holder toward a pad at 24. Pad dispatch 0x1000c24e/0x1000c293 → 0x100095c0–0x100096f5. Carrier selects 4 over immune 2 and vacant 3 for driving and combat. Non-carrier fleeing, repair routing and no-giveback eligibility remain simplified. |
| Capture the Trout | Save/kill dispatch at 0x100426bd–0x10042717 distinguishes killing an enemy holding the attacker’s trout. Catch scoring uses 0x10042a16 → 0x10041730. Turret, lock and combat now track thief 4 over nearer 2 unless already carrying. Preserve return-home, recovery and capture priorities. |
| Race | 0x1004163d–0x10041667 and 0x10043e30–0x10043eaa account for completed lap times. Replay keeps the next checkpoint as the driving goal while tracking enemy 2. The a01/a02 training scripts issue pathToTarget and attack commands. They do not establish multiplayer Race AI. |

Neither the score switch nor the installed script set establishes a complete CTT or Race priority tree. Bot steering and objective replays verify the port’s decisions. They cannot establish a retail tactical trace.

## Verification

Only remote Docker on dave@192.168.1.252, i82-builder:latest with 48 CPUs. Rust 1.97.1 (8bab26f4f), rustfmt 1.9.0, Node v18.20.4, Chromium 156.0.8078.159. Local and remote DLL and sorted sim source manifests matched. Rustfmt checked all eight changed Rust files. Clippy passed with warnings denied, 27 focused tests passed and all 322 tests passed in 308.32 s with 24 test threads. The export-only WASM build with test configuration emitted 174 warnings from the test harness and unused code. That build succeeded.

[Wave 78](../crates/i82-sim/src/mission/wave78.rs) exports four additional replays named wave110_ai, wave110_drivetrain, wave110_pedestrian and wave110_suspension. The native selectors ran 66 tests per profile including four new unit tests. WASM exported 47 replay cases. All six extracted streams passed byte comparison across native test, native release, Node WASM and Chromium WASM. Raw WASM logs also matched each other.

| Input, artifact or stream | Lines | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| Retail DLL | — | 4,042,752 | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| Local i82.zfs | — | 30,595,960 | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |
| Sorted sim manifest | — | — | `dea813964b01e894c09248307f71aae7044174f8c8548576ccbd823acc9c73dd` |
| Embedded VFS bundle | — | 7,783,970 | `97aa714a0fa76a985fbd7600972321df58130fbdeab872dd5489eda7eddb0ea3` |
| sim.wasm | — | 9,877,880 | `f577136bfec195d88a359f5ac1438311662ac03fee8f6b8285145c29f354628c` |
| Node / Chromium log | 220,404 | 57,269,856 | `e4ac3be9b68c4b78a2cae7283370539465f6c0d124e70980b69b45455ffd8459` |
| Wave 110 rows | 29 | 1,397 | `6b54b0d818d2cbd18e2d8c3ac8334baffa28d1922ea4ed5fbc34c37234ed1def` |
| TRACE | 110,004 | 39,574,956 | `9f5bad133a43e70466ff56e97c4833c80d8d96519dfc2bf0eb70559cb467d7df` |
| PAIR | 110,004 | 17,670,918 | `34645e49f48ce4dba2309c0710abbfb0b700359b0eec628841fe9aab9c986570` |
| MISSION | 166 | 10,223 | `e51b45ea5c2958b5778d4b356c5c988b60b35e471fdc53b24561cab2522f6c40` |
| PAIR\|MISSION | 110,170 | 17,681,141 | `6532b22cd8d51997dbc1442390ff64b844585fe96df076f9989ffd86e24c3343` |
| driver | 1 | 167 | `9449eb0aae4e007c719c4a967bf58ecf26f1fecb60921e533b3cedf94b1b5d74` |
| DAMAGE | 185 | 7,418 | `8983209f4430c37bc5cd9060cd63b4e1745c84575695aa120a70266f8ca7a4b9` |

## Reproduction

From the repository root, inspect the local files read-only. The archive loop reads the seven SLC sections as described in [Wave 55](PARITY_AUDIT_WAVE55.md).

```bash
dll=.game-data/re/i82sim.unpacked.dll
sha256sum "$dll" .game-data/i82/i82.zfs
find crates/i82-sim -type f -print0 | sort -z | xargs -0 sha256sum | sha256sum
for span in \
 10008d50-10008da7 100095c0-10009ed4 1000a200-1000a27c 1000c138-1000c2eb \
 1000c98d-1000c9fc 1000e7b2-1000e80a 10010fc0-1001107c 10011740-100117c0 \
 10026000-100271df 10041630-10041790 10042672-10042749 100429e0-10042a28 \
 10043e30-10043eaa 1004f876-1004f96a 100563ca-1005655b 10056996-10056aa7 \
 10060504-10060790 1006267f-100628af 10062c74-10062cd0 100630d8-10063300 \
 100645b0-100648d5 1006d920-1006dc29 1007adf7-1007ae10 1007b1e0-1007b570 \
 1007b86f-1007b8df 1007be61-1007bfc3 1007c670-1007c724 1007c960-1007d07a \
 1007d450-1007d785 1007d900-1007d957 1007ded0-1007df46 10092434-1009249d \
 10093d9c-10093e33 10094e8b-10094ecc 10095203-100954a0 10096bde-10097497 \
 10097889-100978ee 10098409-100988ed 100991f3-10099398 1009a360-1009a3d0 \
 1009a850-1009a8d9 1009b231-1009b25a 1009dd40-1009e2fc 100c19a8-100c19f0 \
 100c2307-100c2350 100caf00-100cb031 100cc2b0-100cc792 100ff7bf-100ff8ba \
 10101b50-10101ba0 101038d0-101039b6 1013b6b0-1013b724 101421d0-10142220 \
 1019f230-1019f348 101b3bea-101b3d74 101b4c70-101b50e2 101bb53a-101bb5ca \
 101bbbe0-101bbfd1 101bd36c-101bd3a0 101c04c3-101c06a2 101c2130-101c35e5 \
 101c4fed-101c5d43 101cb9e0-101cbb4b; do
 objdump -d -Mintel --start-address="0x${span%-*}" --stop-address="0x${span#*-}" "$dll"
done
python3 - <<'PY'
import struct,re
b=open('.game-data/re/i82sim.unpacked.dll','rb').read()
def va(a,fmt='I'): return struct.unpack_from('<'+fmt,b,a-0x10000000)[0]
print(struct.unpack_from('<6f', b, 0x22dd28), va(0x10274c88, 'd'))
print(va(0x1026eec8 + 0x28), b[0x26d708:0x26d728], b[0x26f00c:0x26f048])
for a in [0x102340f0, 0x102345d0, 0x10234868]: print(hex(a), hex(va(a + 0xb4)))
for a in [0x1024079c,0x102407b4,0x102407c0,0x10240aa8,0x10240ab4,0x10240b44,0x10240b5c]:
 print(hex(a),hex(va(0x1000dffa + va(a+4)*4)))
import struct,re
f=open('.game-data/i82/i82.zfs','rb')
_,n,c,t,_,off=struct.unpack('<6I',f.read(28)[4:])
d={}
while t:
 f.seek(off); off,=struct.unpack('<I',f.read(4))
 for i in range(min(c,t)):
  name=f.read(n).split(b'\0')[0].decode('latin1').lower()
  x,_,z,_,w=struct.unpack('<5I',f.read(20));d[name]=(x,z,w)
 t-=c
 if t<=0: break
def read(name):
 x,z,w=d[name];f.seek(x);return f.read(z)

import io
for fn in ['a01.slc','a02.slc','mbrawl.slc','mpotat.slc']:
 raw=io.BytesIO(read(fn))
 def u(): return struct.unpack('<I',raw.read(4))[0]
 def strings(n): return [raw.read(n).split(b'\0')[0].decode('latin1') for i in range(u())]
 cmd=strings(40);obj=strings(48);strings(40)
 for i in range(u()):raw.read(40);raw.read(12*u())
 raw.read(u()*168);raw.read(u()*4)
 code=[(u(),u()) for _ in range(u())];assert not raw.read()
 calls=[(i,cmd[a]) for i,(op,a) in enumerate(code) if op==13]
 print(fn,[(i,a) for i,a in calls if re.search('potato|enemy|hpLesser|regen|attack|evade|pathToTarget',a,re.I)])
for k in sorted(d):
 if k.endswith('.stf') and read(k).startswith(b'Pedestrian_Object'): print(k,read(k).split(b'Pedestrian_Data')[-1])
 if k.startswith(('gspno2','gspsccl')) and k.endswith('.wdf'): print(k,read(k))
PY
```

The following Bash uses [Wave 100](PARITY_AUDIT_WAVE100.md) for capture, temporary test exports and comparisons, extending the [Wave 109](PARITY_AUDIT_WAVE109.md) selectors. All Rust commands, including the optional animation probe, run inside remote Docker. Keep the game-data mount read-only. The last commands remove only this run’s workspace and targets.

```bash
set -eo pipefail
server=dave@192.168.1.252
dest=/tmp/i82-codex-work/w110a
wave110_container() {
 ssh -F /dev/null "$server" "docker run -i --rm --cpus=48 -w /work/w110a -v $dest:/work/w110a -v /tmp/i82-codex-target:/tmp/i82-codex-target -v /tmp/i82-build/.game-data:/work/.game-data:ro -v /tmp/i82-cargo-cache:/usr/local/cargo/registry -v /tmp/i82-sccache:/root/.cache/sccache -e CARGO_TARGET_DIR=/tmp/i82-codex-target/w110a -e RUSTC_WRAPPER=sccache i82-builder:latest bash -e"
}
ssh -F /dev/null "$server" "! compgen -G '/tmp/i82-codex-target/w110a*' && mkdir $dest"
rsync -a -e 'ssh -F /dev/null' Cargo.toml Cargo.lock crates "$server:$dest/"
wave110_container <<'BUILD'
ln -s ../.game-data .game-data
sha256sum .game-data/re/i82sim.unpacked.dll
rustc -V
rustup component add rustfmt
rustfmt --version
rustfmt --edition 2024 --check crates/i82-sim/src/{ai,lib,modes,pedestrian,vehicle,weapons,mission/wave{72,78}}.rs
cargo clippy -p i82-sim --locked --all-targets -- -D warnings
cargo test -p i82-sim --locked -- wave110_ wave109_ wave53_ wave45_ wave55_ wave105_pedestrian wave106_handgun wave107_controller wave72_t11 --test-threads=24
cargo test -p i82-sim --locked -- --test-threads=24
find crates/i82-sim -type f -print0 | sort -z | xargs -0 sha256sum | sha256sum
BUILD
{
 echo "wave110_container <<'BUILD'"
 sed -n '/^export I82_TRACE_DRIVE=1 I82_TRACE_POST=1$/,$p' docs/PARITY_AUDIT_WAVE100.md | sed '/^\x60\x60\x60/,$d' | sed \
 -e 's/w100a/w110a/g' -e 's/wave100_container/wave110_container/g' \
 -e 's/wave100_result --nocapture/wave100_result wave101_restored wave102_match wave102_retail wave103_ wave104_ wave105_ wave106_ wave107_ wave108_ wave109_ wave110_ --nocapture/g' \
 -e "s/'wave100_result'))/'wave100_result','wave101_restored','wave102_match','wave102_retail','wave103_','wave104_','wave105_','wave106_','wave107_','wave108_','wave109_','wave110_'))/" \
 -e 's/cases.length!==11/cases.length!==47/' -e 's|cp /usr/bin/sccache .|rustc -V|' \
 -e 's/wave110_container rust:1.97-slim-bookworm/wave110_container/' \
 -e 's/slim-fresh/release/g' -e '/> release.log/s/cargo test/cargo test --release/' \
 -e 's/w110a-slim/w110a-final-release/' -e 's/wave110_container i82-builder:latest/wave110_container/' \
 -e 's/wave110_container --network=none design-harvester:chrome/wave110_container/' \
 -e '/^cat > replay.js/i apt-get update > apt.log 2>\&1 \&\& apt-get install -y --no-install-recommends nodejs chromium >>apt.log 2>\&1' \
 -e 's/google-chrome/chromium/g'
} | (export -f wave110_container; export server dest; bash -e)
# Optional asset probe, isolated from the verified crate and replay exports
wave110_container <<'BUILD'
mkdir inspect
cp -a Cargo.* crates inspect/
cd inspect
cat >> crates/i82-sim/src/lib.rs <<'RS'

#[test]
fn w110inspect() {
    use i82_formats::sbx::{SbxModel, SbxNodeAnim};
    let v = i82_vfs::LocalDirProvider::open(std::path::Path::new("/work/.game-data/i82")).unwrap();
    for name in ["taurus.sbx", "l_vshtta.sbx", "r_vshtta.sbx", "fptaurus.sbx"] {
        let m = SbxModel::parse(&v.read_bytes(name).unwrap()).unwrap();
        for n in &m.nodes {
            if matches!(n.name.to_lowercase().as_str(), "h_total" | "arm") {
                for (index, a) in n.animations.iter().enumerate() {
                    if let SbxNodeAnim::Transform { duration, .. } = a {
                        println!("{name} {} {index} {duration}", n.name);
                    }
                }
            }
        }
    }
}
RS
cargo test -p i82-sim --locked --lib -- w110inspect --nocapture
BUILD
wave110_container <<'BUILD'
wc -lc node.log chrome.log
sha256sum bundle sim.wasm node.log chrome.log
grep 'generated .* warnings' wasm.build
grep ' w110 ' node.log | sha256sum
grep -v ' w110 ' node.log | sha256sum
BUILD
wave110_container <<'BUILD'
cd /work
rm -rf /tmp/i82-codex-target/w110a{,-replay,-final-release}
find /work/w110a -mindepth 1 -delete
BUILD
ssh -F /dev/null "$server" "rmdir $dest && test ! -e $dest && ! compgen -G '/tmp/i82-codex-target/w110a*'"
```
