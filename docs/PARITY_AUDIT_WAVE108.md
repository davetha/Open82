# Wave 108A — Directed energy, ground hazards, ordnance and chassis contacts

Static audit of the unpacked retail simulation DLL at image base `0x10000000`. The timing results use Open82's 80 Hz step and the DLL's stored single-precision counters. The four-runtime replay checks agreement across Open82 builds. A retail process was not run.

| System | Before | After |
| --- | --- | --- |
| L.A.R.S. | Five expendable shots, one 280-step countdown | Reusable five-division gauge, independent cooldown, 282-step warning, support and overhead checks |
| Cutting Laser | 500 m, sphere tests and 2.5 m probes, 400 samples recharged in 2.5 s | 100 m first contact, 200 float units, 10 s from empty with immediate idle recharge |
| Flame Thrower | 12 m/s projectile every 0.1 s with carrier velocity and 0.85 s life | Per-mount particle reach, curved centerline, clipped damage ray each held update |
| Oil and fire | 10 Hz interpolated points, 0.35 s oil delay, global eviction | Two initial centers, one row per qualifying update, shared strip lifetime, immediate contact |
| Mortar | Half-gravity position term, partial last step, 35 cm probes | Advance by incoming velocity, gravity afterward, extended segment, strict pre-movement expiry |
| Mine | Extra rear offset and bounce cue | Mount projection onto support. Retain live sensor, owner exclusion and timed blast |
| Chassis | Missing drag tier defaulted to 0.6, fixed gravity, wall damage based on incoming speed | Zero missing drag, global gravity scale, static damage from solved impulse and mass |

## Dispatch and common queries

The 100-byte registry records start at 0x10275dd8 / 0x10275e3c (flame), 0x10275fcc / 0x10276030 (oil/fire), 0x10276094 (mine), 0x10276224 (mortar), 0x10276288 / 0x102762ec (laser) and 0x10276350 (uplink). These are strings in data. Name references in code include 0x101a3f54 / 0x101a3fd4, 0x101ab124 / 0x101ab1a4, 0x101b1844, 0x101b3ae4 / 0x101b3b64 and 0x101be964 / 0x101be9c4. The WDF reader at 0x101c7aff–0x101c7b92 maintains rate +0x178 and reciprocal +0x164. It sets capacity +0x170 at 0x101c7bd6 and calls virtual +0xa8 at 0x101c7bea. Integer gauges use 0x1020edd0–0x1020edf6, which sets both x87 rounding bits and truncates. [Weapon slots](../crates/i82-sim/src/weapons.rs#L352) retain the fractional charge separately.

The height query at 0x100e7d60–0x100e7e0e dispatches through +0x24 at 0x102303f4 → 0x100e0bf0. With the final flag set, 0x100e167a–0x100e16c7 casts from probe Y + 1.5 to terrain Y − 1.5. The active STRU / CTFB filters at 0x100e1730–0x100e1811 and hit tests at 0x100e1840–0x100e189e retain a higher support. Mines and both strip edges use this query. The uplink supplies 1e16 for Y.

Mode 2 calls at 0x100ea910 use finite segments. [Scene queries](../crates/i82-sim/src/world.rs#L1548) test oriented boxes, active mesh faces and breakaways. The bed test checks crossings of X, Z, X + Z and X − Z on the 16 m grid, then bisects to the first hit. All 573,440 CLHM records in the installed mrm.zfs have 3 × 3 vertices and step 16. [Weapon contact](../crates/i82-sim/src/weapons.rs#L1280) compares vehicle box entry fractions in local space and clips pedestrian sweeps to the winning endpoint.

## L.A.R.S. and Cutting Laser

- **Selection.** 0x101b18b0–0x101b194c initializes the uplink before the WDF load via 0x101c6e30. The ready state at 0x101b24a0 copies +0x170 to +0x174. 0x101b1bc0–0x101b1d4c subtracts dt and requires +0x238 ≤ 0 and trigger +0x218. 0x101b23c0–0x101b23e6 sets a one-shot world point at +0x22c, consumed at 0x101b1dd6–0x101b1e34. Otherwise +0x118 supplies the target. The null branch at 0x101b1e55–0x101b1e67 clears the trigger and exits. There is no free forward ground shot. +0xb0 supplies velocity at 0x101b1e7b. 0x101b1e92–0x101b1f36 freezes `p + (2 − lag) v` at launch, with zero local lag. [Wave 63](PARITY_AUDIT_WAVE63.md) covers the t21 script bindings.
- **Height and recharge.** 0x101b1f43–0x101b1f85 takes the higher of support and the plane at +0x1d4. 0x101b1fbb–0x101b2038 traces upward from +0.5 to +1000. 0x101b2051–0x101b20d3 copies damage into 0x1018a6f0. 0x101b220d–0x101b22f3 starts `1 / rate` and displays `trunc(max × (1 − remaining × rate))`. guplink.wdf supplies 5, 0.15 and 70,000. The timer becomes ready after 534 steps, independent of impact.
- **Warning and strike.** 0x1018a785 initializes state 1. 0x1018abea–0x1018ac6b accumulates dt for 1 s at width 0.5. 0x1018ac73–0x1018ad02 widens over 1 s as `0.5 + 7.5t` and starts the next cue. Both transitions reset elapsed to zero. 0x1018ad0a–0x1018ad60 dispatches 0x10079aa0 once at 1.5 s into the third state. The 4 s check at 0x1018ad70 governs the later visual transition. The stored clocks take 81 + 81 + 120 steps. 0x10079cca–0x10079dc1 checks Energy Shielding (0x40) before the 64 m banded effect. With e = 8, the factors are 1 below e, `1 − 0.975(d − e)/e` below 2e, then `0.025(1 − (d − 3e)/(3e))` through 8e. The last term is 1/30 at 16 m, zero at 48 m and signed beyond. A shielded vehicle takes neither damage nor impulse.
- **Laser charge.** 0x101a40e4–0x101a416b sets capacity to 40 × Max_Ammo. 0x101a46cd–0x101a474b subtracts 40dt before testing for positive charge. The elapsed-time comparison at 0x101a4755–0x101a47d9 gates a notification to 0x101ce530. Releasing immediately adds `40 × dt × Fire_Rate` up to +0x22c at 0x101a4816–0x101a48c4. 0x101a5321–0x101a5458 saves the float, displays the integer and clears input. Both glaser.wdf and glasert.wdf give 5 and 0.5. That yields 399 damaging samples per full hold, zero while held empty, and 800 idle steps to refill. A fresh 0.5 unit exactly covers one drain and produces no beam.
- **Laser hit.** 0x101a498e–0x101a4996 and 0x101a510b–0x101a525e manage separate damage and visual objects via 0x101b3560 / 0x101b2860. Both 0x101b2f89–0x101b3067 and 0x101b377f–0x101b38ce cast along the firing transform's +Z × 100. WDF range 500 and the 150 m target test at 0x101a54f0 are separate. 0x101b3919–0x101b397e tests VHCL +0x378 bit 0x40 and calls 0x101cb230 on deflection. The ray terminates there. 0x101b3989–0x101b39e8 excludes remote authority and calls 0x10079110 with 4800dt, or 60 per local step.

## Flame Thrower and strips

- **Jet.** gflthro.wdf and gflthrot.wdf specify speed 12, range 10, rate 1000, damage 1200 and 12 seconds of fuel. 0x101ab2c9 and 0x101ab989–0x101ab9c8 scale capacity to 480 and drain 40dt. 0x101aba91–0x101abacb and 0x101abc2b–0x101abc71 enable an existing effect via +0x230 / +0x198. The constructor at 0x10185140–0x1018535b installs 0x10231f38. Slots +0x38, +0x90 and +0x94 resolve to 0x101853d0, 0x10185cf0 and 0x10185a20. The damaging shape is a segment to a point on a curve. The apparent cone is particle width.
- **Reach.** 0x10185455–0x101859da averages the old tip with `origin + 14F − 0.3Y`. Hermite tangents are `3(F + 0.1U)` and `1.5(tip − origin − 5F)`. The call at 0x10185a01 precedes particle advancement at 0x10185a11. The curve parameter is the prior maximum surviving second endpoint (+0x194 at 0x10184af5–0x10184b1d). 0x10184b96–0x10184f34 emits at 0.025 s intervals, carrying the residual into 0x101837b0. For signed draw16 / 33000 = r > 0, endpoints start at (0, 0.1) with rates (1 + 0.3r, 1.1 + 0.4r). Otherwise swap both pairs. 0x101837b0–0x101838f6 rejects either endpoint above +0x190 or an expired animation. 0x101842fe–0x101843bc configures 16 frames at 0.04 s intervals, ending at 0.6 s. See 0x1012dc57–0x1012dca8 for the countdown and 0x1013b640 / 0x1013b6b0 for random draws.
- **Contact.** 0x10185a35–0x10185ab2 queries mode 2 and writes the clip fraction. 0x10185ac2–0x10185bea checks Flame Shielding bit 1 before the direct 1200dt and type 4 ignition. 0x10185bf4–0x10185ce2 handles other actors. 0x10079620–0x100796cb refreshes the existing 7 s burn at base 900/s. [Live emitters](../crates/i82-sim/src/weapons/streams.rs#L38) preserve the reach and tip per vehicle and mount. The replay sees its first unshielded 15-point hit on step 24 and 57 hits in 80 updates.
- **Droppers.** 0x101b3ca0 and 0x101b435f–0x101b439e give gdoil.wdf and gdfire.wdf 560 and 320 units, drained at 40/s. Their 0.25 rate controls a notification at 0x101b43a8–0x101b4422. Each held update reaches 0x101b444d–0x101b461d or 0x101b46a6–0x101b4912. Add 0.5 m along the drop axis to the mount. Releasing drops the writer reference at 0x101b499b–0x101b4ad5.
- **Geometry.** Oil and fire use parallel routines. 0x101a773b–0x101a7ff2 and 0x101b831b onward place rows 3.8, 1.9 and 0 m along that axis, edges ±1.9 m across, support + 0.09 m per vertex. 0x101a8165–0x101a83f4 averages each four-vertex cell into a contact center. Initial count 3 and life 15 s appear at 0x101a84cd–0x101a84da / 0x101b90b1–0x101b90be. Start another strip at 16 rows or less than 10 s remaining (0x101a88fa–0x101a891a / 0x101b93fa–0x101b941a). 0x101a89ec–0x101a8b46 / 0x101b94df–0x101b9639 reject squared 3D distance below 3.61 from the last edge midpoint. 0x101a8d1b–0x101a91e4 / 0x101b980e–0x101b9ce0 append one row. [Strip state](../crates/i82-sim/src/weapons/streams.rs#L87) shares the original clock. 0x101a725c–0x101a727c / 0x101b7e6c–0x101b7e8e expire strictly below zero.
- **Consequences.** 0x101a87b0–0x101a88c8 / 0x101b92b0–0x101b93c8 narrow to count − 1 centers and test squared distance strictly below 2.25, including height. Both affect the dropping vehicle. Oil sets 4.5 s of rear-wheel slip at 0x100616ce. Fire uses the captured driver and refreshes the shieldable burn at 0x10061880–0x100618e7. The WDF's 3000 is not an extra contact hit. PEDO's 0x100955b8–0x100955fa kills on fire-patch contact. No pedestrian oil-slip callback surfaced.

## Mortar and land mine

- **Launch.** 0x101c1baa passes the mount. The composed GMOP11GN / GMOP1_PF axis in gmortar.sbx has Y/Z = 0.510769 / 0.521551, a 44.402° bore. 0x101b7630 → 0x101bc3d0 initializes the projectile with terrain following off. 0x101bc8d4 copies full root velocity and 0x101b7707–0x101b775f adds the banked axis × 0.25 × 100 m/s. 0x101b7789–0x101b77b9 sets negative gravity and the WDF fuse. 0x101c8226 uses the unscaled 1500 / 100 = 15 s. [AI prediction](../crates/i82-sim/src/ai.rs#L168) uses the discrete position-first trajectory.
- **Impact.** 0x101bd36c–0x101bd3ae checks elapsed > fuse before advancing. Equality is live. 0x101bd3e6–0x101bd41f, 0x101bd55a–0x101bd578 and 0x101bd603–0x101bd61e advance position, then velocity. 0x101bd7bf–0x101bd989 extends the segment 1.7 m behind the old point and traces to the new point. Virtual +0x9c at 0x101bd9fd reaches 0x101b7850–0x101b78ba. A floor hit detonates immediately. A direct actor takes 7000 and is excluded from splash. Expiry uses +0xa4 → 0x101b7a50–0x101b7a8f at the previous position. 0x10083a40–0x10083a83 and 0x10079dc1–0x10079dd3 give radius = 0.0025 × damage (17.5 m) and factor `1 − d²/r²`.
- **Mine.** The drop path 0x101c04c3 / 0x101c053f / 0x101c05e3 / 0x101c1d90 reaches 0x101b66a0. Land_Mine_Object is at 0x1026ec08. 0x101b6721 selects mdmine.six and 0x101b67c0–0x101b6814 copies and projects the mount once. 0x101acac3 belongs to a different bouncing object. The owner (+0x164) and driver (+0x168) are recorded at 0x101b68f6–0x101b69c7. 0x101b6ab2–0x101b6afb passes WDF damage 7500, life 10 s and radius 3 m to the mine and sensor at 0x101b7430.
- **Trigger.** 0x100616bc → 0x101803dd and 0x10180233–0x10180277 compare 3D origins inclusively with zero added radius. 0x101b75be–0x101b75f9 requires VHCL and ignores the original owner pointer. The sensor is live immediately. Pedestrians and neighboring mines cannot trip it. 0x101b70eb–0x101b7116 detonates when remaining life becomes negative. Both paths reach the single-use guard at 0x101b71a0–0x101b71dc. Ordinary 18.75 m splash includes the owner. The adjacent mine in the replay survives the first blast and detonates on its own timer. [Wave 99](PARITY_AUDIT_WAVE99.md) covers the restored driver pointer case.

## Vehicle force and impact paths

- **Drag.** 0x10056a36–0x10056a66 zeroes all four +0x5a8 tiers. 0x1005e5da–0x1005e65b multiplies parsed coef_drag values by 0.1. The second-pass call at 0x10062e7a–0x10062e85 reaches 0x10064490–0x10064533. Index +0x550 selects the coefficient. Rigid-body speed and velocity via 0x10101b50 give `F = −c |v| v` at zero lever via 0x10102df0. [Pass two](../crates/i82-sim/src/vehicle.rs#L2789) already used this 3D quadratic law with and without wheel contact. The missing-tier fallback changed.
- **Gravity.** 0x100f0755–0x100f077a copies config.def (0x1026d3f8) to the global configuration path. The token at 0x1026e808 is referenced by 0x1026dae0. 0x10070028–0x10070057 multiplies Gravity_Scale by 9.8, storing g at 0x1026c860 and −g at 0x102babc4. Initial g is 19.6 (0x10054fa4–0x10054fbd). The division at 0x100726d4–0x10072705 is serialization via 0x1026d104. See also 0x100713bb. [World configuration](../crates/i82-sim/src/world.rs#L354) reads the global setting, with default scale 2. No per-MSA or per-engine multiplier surfaced. 0x10062d95–0x10062da1 / 0x100637e9–0x100637f2 apply the signed force. 0x100563ca–0x10056455, 0x10061573–0x100615d1 and 0x100cb019 consume positive g in the chassis and suspension. The replay uses 1.5 for a free-flight check and 1 for the mortar.
- **Wall.** Ordinary static records store restitution 0.2 at 0x101dcf0b, 0x101e120b, 0x101e51ac and 0x101e761d. 0x100a1d46–0x100a1d8a classifies contacts around ±0.001. For a single body 0x100a21d8–0x100a2487 flattens the arm in body space, normalizes to 1.48 m and solves a normal impulse with numerator `−(1 + e) × closing` for signed inward speed. The denominator includes the angular response. No independent tangential damping occurs there. A centered 18 m/s hit returns −3.6 m/s along that axis and preserves 7 m/s along the wall.
- **Damage.** 0x101cfeeb computes J via 0x100a1da0. On pass zero, 0x101cff0f–0x101cffa1 leaves the absent body's mass at 100,000. 0x101cffaa–0x101cfffb computes `s = J(m + 100000)/(m × 100000)`. Above 20, cap s at 60 and deal `5s(s − 20)`. 0x101d001e–0x101d0221 splits only paired damage. 0x101d037c–0x101d0398 scales a qualifying front bumper hit by 0.2 at dot > 0.832. The cue gate is > 5 at 0x101d069b. 0x101d1338–0x101d142d reaches 0x10079110. [Static damage](../crates/i82-sim/src/vehicle.rs#L2992) now uses this effective speed. 16 m/s in the fixture gives no damage, 18 m/s does.
- **Terrain.** 0x100648e0–0x10064a21 uses spring and damping forces. Above 2 m penetration, 0x10064a3a–0x10064b55 reflects inward motion and scales the whole velocity by 0.2. At 0x10064bc0–0x10064ee4, a wreck or inverted body scrapes when tangential speed squared exceeds 0.01. The opposing magnitude is `4N min(1, 0.05|vt|)` times 1 for a wreck or −up·normal for inversion. The first bottom-out path at 0x100630d8–0x10063288 keeps the > 30 m fall test, uncapped inward normal damage above 20 and the separate inverted speed term above 10. The existing Wave 61 and 62 landing tests remain in the focused run.

## Boundaries

- The retail actor list, polygon contacts and x87 evaluation order are not captured. Open82 uses vehicle boxes for rays, its existing chassis contact samples for walls, support meshes for driveable structures, and hardpoint fallbacks where firing transforms are unavailable. It uses the chassis rearward axis for droppers. Special sphere/edge paths at 0x101dd143–0x101dd1c5 and 0x101e5ce7–0x101e5d01 can overwrite restitution with 0.5. The port does not distinguish those contact classes or reproduce the near-rest contact bias at 0x100a1db8–0x100a1dda. Existing spring force and angular-speed safety limits remain.
- The jet uses the retail generator with a per-mount seed. A running game shares 0x10274e50 with unrelated effects. Exact jet phase under other random consumers, individual particle rendering, beam width, warning audio and fades remain unverified. The public one-sample weapon helper starts with empty stream history. Live sessions retain it. The warning duration is computed for the fixed simulation step.
- Local mine and strip placement uses authoritative state. Existing cosmetic peer limits, replication, client visuals and latency compensation are outside this change. Gravity handling here covers vehicle forces and mortar motion, with finite nonnegative custom scales. Other actors and effects retain their own paths.

## Verification

All builds, formatting, Clippy, tests and replays ran in 48-CPU `i82-builder:latest` containers on `dave@192.168.1.252`. Rust 1.97.1, rustfmt 1.9.0, Node 18.20.4 and Chromium 156.0.8078.159. Edition 2024 formatting passed for all nine modified Rust files. All-target Clippy passed with warnings denied. **37/37 focused tests** passed. The full suite passed **307/307** in 330.64 s with 24 test threads and zero ignored tests. Removed the disposable workspace and three private target directories and verified their absence.

[Four new replay tests](../crates/i82-sim/src/mission/wave78.rs#L5003) extend the Wave 107 selectors. Additional unit cases cover [charge and particle boundaries](../crates/i82-sim/src/weapons/streams.rs#L241), [impact thresholds](../crates/i82-sim/src/vehicle.rs#L3465) and [a grazing terrain ray](../crates/i82-sim/src/vehicle.rs#L4859). Both native profiles passed 51 selected tests. The instrumented copy exported 39 cases to WASM, with 170 warnings in that separate `--cfg test` build. All 18 ordered comparisons passed. The two WASM logs matched byte for byte. Removing just four new MISSION and 29 new DAMAGE lines recovered the [Wave 107](PARITY_AUDIT_WAVE107.md) full-log digest `1d46c81233890ea60f96494be43ac9a801f763f106f0f72fb68f7a29664292a0`.

| Artifact or ordered stream | Rows or entries | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| Retail DLL, local and builder | — | 4,042,752 | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| i82-sim file hash manifest, local and builder | 30 | 3,010 | `c09621862c1358c281a5ff8f3f4e08225f3737a7b24eb9c7638f96a6c9583d31` |
| Replay asset bundle | 201 | 7,783,970 | `97aa714a0fa76a985fbd7600972321df58130fbdeab872dd5489eda7eddb0ea3` |
| Instrumented WASM | 39 | 9,817,855 | `8b76f159a9a80c492bcb8971cbdc5767e31ee117a86fbb270c421c4174aab3dd` |
| Node / Chromium full log | 220,314 | 57,261,736 | `10ca3d0afda5e452475968fdc1bee9303d46c50dabb44301cc7c87e1085b3a94` |
| TRACE | 109,998 | 39,572,812 | `ea343c34e04fab3513cfed54ef9db26b014a1b4ee03ff9707b75394ababb63b4` |
| PAIR | 109,998 | 17,669,976 | `2c534a72c3b121c7f5c3fa243b0c3752d8d900fcb7c273c8654d802109d5cf8c` |
| MISSION | 102 | 5,759 | `2fe0622498bcd2f16f357aafc43f78a11fa42fb9c05537999b86905528a2d9ed` |
| PAIR\|MISSION | 110,100 | 17,675,735 | `ed2e7f25b8b2339d8ba2c1b549c7c30666651989bf584ec02eeb92c57542942f` |
| driver | 1 | 167 | `9449eb0aae4e007c719c4a967bf58ecf26f1fecb60921e533b3cedf94b1b5d74` |
| DAMAGE | 171 | 6,847 | `b8785ff7dac66c86f1ee3f6c8298556683a9c39cd91b6a4b9d653bc575a579fc` |

## Reproduction

Run from the checkout root. These local commands only read the retail evidence and hash the source tree.

```bash
dll=.game-data/re/i82sim.unpacked.dll
sha256sum "$dll"
find crates/i82-sim -type f -print0 | sort -z | xargs -0 sha256sum | sha256sum
for span in 10056a36-10056a70 1005e5da-1005e65d 10061573-100615d2 \
 10062d95-10062e8b 100630d8-10063289 10064490-10064534 100648e0-10064ee5 \
 10070028-1007005d 100726d4-10072706 10079620-100796cc 10079aa0-10079dd4 \
 10083a40-10083a84 100955b8-100955fb 100a1c00-100a2488 100e167a-100e18c9 \
 100e7d60-100e7e11 101837b0-101838f9 101842fe-101843bc 10184790-10184f35 \
 10185140-10185e10 1018a6f0-1018adb0 101a40e4-101a5540 101a725c-101a91e5 \
 101ab2c9-101abc72 101b18b0-101b24e0 101b2f89-101b3068 101b3560-101b39e9 \
 101b3ca0-101b4ad6 101b66a0-101b7a9f 101b7e6c-101b9ce1 101bc3d0-101bc8f4 \
 101bd36c-101bda1c 101c7aff-101c7bed 101cfee2-101d142e 101dcf0b-101dd1c6 \
 101e120b-101e1315 101e51ac-101e51b4 101e5ce7-101e5d08 101e761d-101e7625 \
 1020edd0-1020edf7
do
  objdump -d -Mintel --start-address=0x${span%-*} --stop-address=0x${span#*-} "$dll"
done
python3 - <<'PY'
import collections, re, struct
from pathlib import Path
b = Path('.game-data/re/i82sim.unpacked.dll').read_bytes()
for off in [0x275dd8,0x275e3c,0x275fcc,0x276030,0x276094,0x276224,0x276288,0x2762ec,0x276350,0x26ec08,0x26e808]:
    print(hex(0x10000000+off),b[off:off+100].split(b'\0')[0])
s=Path('.game-data/i82/mrm.zfs').read_bytes()
print(collections.Counter(struct.unpack_from('<I8xI',s,m.start()+56) for m in re.finditer(b'CLHM',s)))
b=Path('.game-data/i82/i82.zfs').read_bytes()
off=28
while off:
    for i in range(100):
        name,p,_,n=struct.unpack_from('<16sIII',b,off+4+36*i)
        if name.rstrip(b'\0').endswith(b'.wdf') and name.split(b'.')[0] in b'gdfire gdmine gdoil gflthro gflthrot glaser glasert gmortar guplink'.split():
            print(name, re.findall(rb'(?im)^\s*(?:Max_Ammo|Bullet_Velocity|Max_Range|Fire_Rate|Damages)\s*:\s*[.0-9]+',b[p:p+n]))
    off=struct.unpack_from('<I',b,off)[0]
PY
```

The [Wave 107](PARITY_AUDIT_WAVE107.md) builder uses the [Wave 100](PARITY_AUDIT_WAVE100.md) capture script. Only the disposable replay copy receives the VFS and export instrumentation. The following shell runs all Rust and WASM work inside remote Docker.

```bash
set -eo pipefail
server=dave@192.168.1.252
dest=/tmp/i82-codex-work/w108a
wave108_container() {
 ssh -F /dev/null "$server" "docker run -i --rm --cpus=48 -w /work/w108a -v $dest:/work/w108a -v /tmp/i82-codex-target:/tmp/i82-codex-target -v /tmp/i82-build/.game-data:/work/.game-data:ro -v /tmp/i82-cargo-cache:/usr/local/cargo/registry -v /tmp/i82-sccache:/root/.cache/sccache -e CARGO_TARGET_DIR=/tmp/i82-codex-target/w108a -e RUSTC_WRAPPER=sccache i82-builder:latest bash -e"
}
ssh -F /dev/null "$server" "! compgen -G '/tmp/i82-codex-target/w108a*' && mkdir $dest"
rsync -a -e 'ssh -F /dev/null' Cargo.toml Cargo.lock crates "$server:$dest/"
wave108_container <<'BUILD'
ln -s ../.game-data .game-data
sha256sum .game-data/re/i82sim.unpacked.dll
rustc -V
rustup component add rustfmt
rustfmt --version
rustfmt --edition 2024 --check crates/i82-sim/src/{ai,lib,mission,vehicle,weapons,world,mission/wave65,mission/wave78,weapons/streams}.rs
cargo clippy -p i82-sim --locked --all-targets -- -D warnings
cargo test -p i82-sim --locked -- wave108_ wave51_ wave52_ wave61_ wave62_ wave63_ wave65_ wave98_ wave99_mine --test-threads=24
cargo test -p i82-sim --locked -- --test-threads=24
find crates/i82-sim -type f -print0 | sort -z | xargs -0 sha256sum | sha256sum
BUILD
{
 echo "wave108_container <<'BUILD'"
 sed -n '/^export I82_TRACE_DRIVE=1 I82_TRACE_POST=1$/,$p' docs/PARITY_AUDIT_WAVE100.md | sed '/^\x60\x60\x60/,$d' | sed \
 -e 's/w100a/w108a/g' -e 's/wave100_container/wave108_container/g' \
 -e 's/wave100_result --nocapture/wave100_result wave101_restored wave102_match wave102_retail wave103_ wave104_ wave105_ wave106_ wave107_ wave108_ --nocapture/g' \
 -e "s/'wave100_result'))/'wave100_result','wave101_restored','wave102_match','wave102_retail','wave103_','wave104_','wave105_','wave106_','wave107_','wave108_'))/" \
 -e 's/cases.length!==11/cases.length!==39/' -e 's|cp /usr/bin/sccache .|rustc -V|' \
 -e 's/wave108_container rust:1.97-slim-bookworm/wave108_container/' \
 -e 's/slim-fresh/release/g' -e '/> release.log/s/cargo test/cargo test --release/' \
 -e 's/w108a-slim/w108a-final-release/' -e 's/wave108_container i82-builder:latest/wave108_container/' \
 -e 's/wave108_container --network=none design-harvester:chrome/wave108_container/' \
 -e '/^cat > replay.js/i apt-get update > apt.log 2>\&1 \&\& apt-get install -y --no-install-recommends nodejs chromium >>apt.log 2>\&1' \
 -e 's/google-chrome/chromium/g'
} | (export -f wave108_container; export server dest; bash -e)
wave108_container <<'BUILD'
wc -lc node.log chrome.log
sha256sum bundle sim.wasm node.log chrome.log
grep 'generated .* warnings' wasm.build
grep -v ' w108 ' node.log | sha256sum
BUILD
wave108_container <<'BUILD'
cd /work
rm -rf /tmp/i82-codex-target/w108a{,-replay,-final-release}
find /work/w108a -mindepth 1 -delete
BUILD
ssh -F /dev/null "$server" "rmdir $dest && test ! -e $dest && ! compgen -G '/tmp/i82-codex-target/w108a*'"
```
