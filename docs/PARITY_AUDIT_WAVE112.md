# Wave 112A — contacts, sprayers, Scored cash, weather and tactical AI

The unpacked retail i82sim.dll matches the requested digest. All addresses below are virtual addresses at image base 0x10000000. The DLL evidence is static. The four-runtime tests compare Open82 against itself at 80 Hz. A captured retail run would be needed to establish full trajectory and random-state parity.

## Collision response

| Evidence | Before and after in [vehicle.rs](../crates/i82-sim/src/vehicle.rs) and [lib.rs](../crates/i82-sim/src/lib.rs) |
| --- | --- |
| 0x100a1c00–0x100a1d91 → 0x10080480–0x100805bc, 0x10102240 | Replaced the shortened arm in both point velocities with r = point − world CG and v + ω × r. The normal component sets closing speed. The classifier compares against ±0.001. At 0x100a1da0–0x100a1dda separation strictly above −0.001 is biased by −0.001. The port applies it to admitted closing contacts only. |
| 0x100a1ded–0x100a21d0, 0x100a1eee | For two dynamic bodies use 1.6 × closing speed divided by the sum of 1/m + (r × n)·I⁻¹(r × n) for each, with full r and rotated collision inertia. Previously both denominator terms used shortened arms. No independent tangential impulse was found. |
| 0x100a21d8–0x100a2487, 0x100a22a3–0x100a2330, 0x100a233c, 0x101dcf0b, 0x101e120b, 0x101e51ac, 0x101e761d | Keep the one-body denominator's flattened 1.48 m arm and 1 + e with e = 0.2 for ordinary walls. The 0.5 cases at 0x101dd1b8 and 0x101e5d01 are outside this wall model. |
| 0x101d11c4, 0x101d1947 → 0x10102860–0x10102da1, especially 0x10102941–0x10102a35 | For the applied angular kick, transform r into body space, zero Y, normalize to 1.48 m and transform back. Retain this for both paths. CAR vtable 0x1022d4b0 + 0x184 = 0x1022d634 points to 0x10069880–0x10069b4b, a separate weapon kick. [weapons.rs](../crates/i82-sim/src/weapons.rs) already applies 2F/m with Z doubled and an incidence-weighted up × F term. |
| 0x101cfee2–0x101cfffb, 0x101d0203–0x101d0221, 0x101d0698–0x101d0813 | Pass zero uses effective speed s = J(m₁+m₂)/(m₁m₂), missing mass 100,000. The pair cue changed from raw speed > 3.5 to s > 5. Damage requires s > 20, caps s at 60 and uses 5s(s−20), apportioned by opposite mass. Obliquity enters through normal speed and lever arm. No extra wall angle threshold found. |
| 0x101d0221–0x101d0539, 0x101d129b–0x101d129f, 0x101d1404–0x101d1509 → 0x10079110, 0x1007925b–0x10079277 | Each front bumper tests normalized contact direction from actor position against forward, strictly > 0.832. The split gets ×0.2 self and ×3 other, stackable. The two-actor branch passes the adjusted local at −0x0c. A missing counterpart passes the original at −0x20 and flag zero. Removed bumper and difficulty discounts on world hits. |
| 0x101d0d2f–0x101d0f63, 0x1027a580, 0x101d5846, 0x101d604e → 0x101d1f00–0x101d1f84 | Keep impulse multiplier 0.2(pass + 5) and positive-pass separation kicks 1.6, 2.9, 4.7. No extra bumper cooldown. Open82 limits the solver to four impulse passes and eight position sweeps, with projected SAT contacts and a 5 rad/s spin limit. |
| 0x1005c700–0x1005c81a, 0x101a0fa2–0x101a133c, 0x101a13a6–0x101a13ea | Cutter blades now trace independently before pair resolution. From mount − 0.2 forward, try 1.2 forward + 0.7 up and only on a miss 1.2 forward ± 0.75 side. Nearest obstruction wins. Each blade delivers gcarbide.wdf 10,400 × dt with the actor scaling flag, once per update. A ray alone cannot pass a potato. Model-free fallback uses one synthetic blade. The standalone pair helper has no world and still requires overlap. |

**Measurements.** For a 1 m offset with 25 m/s longitudinal speed, 7 m/s tangent and 2 rad/s yaw, the replay measures 24 m/s closing speed, unchanged tangent, 18.367815 m/s target speed and 2.9850159 rad/s source yaw. A 24 m/s frontal wall hit costs 1,354.3877 armor with and without a bumper. At 5.5 m center separation one blade takes 130 twice, then zero behind a wall.

**T09.** Three old regressions failed with the new paired arms. Reverting the wall change, the near-rest bias, or both in disposable diagnostic copies left all three failing. Restoring only the former pair velocity and denominator restored all three. These new pins measure Open82, with no retail tick oracle.

* [Wave 72](../crates/i82-sim/src/mission/wave72.rs) front-first delay-five peak 0.508416 → 0.758713. T11 pins are unchanged.
* [Wave 73](../crates/i82-sim/src/mission/wave73.rs) at lead 1.1 and delay 5 now requires Creep3 airborne at tick 1600 and first grounded at 1604 or 1607 by order. Lead 1.1 delay 10 flips at 530 (formerly 611), recovers at 605. Lead 1.4 delay 5 flips at 591 and recovers at 658.
* [Wave 75](../crates/i82-sim/src/mission/wave75.rs) pins all six depths again, keeping the 1.15 threshold across substeps. [Wave 77](../crates/i82-sim/src/mission/wave77.rs) pins both load windows at 94–114 and 240–263, retaining the independent force checks.

## Sprayers, specials and Scored

* 0x101bea23 registers 0x10279e38. At 0x101c0621–0x101c06cd Smoke_Sprayer gets class 14, gdsmoke.wdf (0x10279e48) and Wsmodrop.wav (0x10279e54). 0x101c0c46–0x101c0cbb rejects zero and debits one. 0x101c0ccd–0x101c0cef indexes 0x101c20db[13] → 0x101c1dc8–0x101c1df9. This calls 0x1018e4a0 with particle 6 at the mount. The former broad “spray” match gave smoke a paint projectile. The new smoke class emits a firing event only and obeys the no-droppers restriction.
* 0x101c3510–0x101c35e5 selects 0x101c35ad → 0x101c2130–0x101c2519 for smoke. Paint has its own handler at 0x102345d0 + 0xb4 → 0x101bbbe0–0x101bbfc9. Both read full 3D speed via +0xbc (0x101c2178, 0x101c219a, 0x101bbc28, 0x101bbc4a). Replaced horizontal speed with vector magnitude, including a vertical-only boundary test. Both check shooter ≥ 3, pursuer ≥ 4, ammo versus draw × capacity / 33,000, both 80 m distances, squared distance versus draw × 6,400 / 33,000, nonnegative pursuit projection and 6 m lane width. Neither uses the oil forward-speed veto.
* 0x101bb493, 0x101bb5b4–0x101bb667, 0x101bb827–0x101bba67 and 0x101bbb0a–0x101bbb52 give paint a floating 40-unit/s tank and a truncated display. gdpspray.wdf supplies 14 seconds, zero damage and Fire_Rate 0.25. Replaced 280 individual rounds with 560 units. A positive initial charge permits the update. Drain 40 × min(dt,1), reset phase on a fresh press and add 0.05 while phase is negative. 0x101bb874–0x101bb8d6 and 0x101bb9f6 give particle 0x1b carrier velocity + 8 × spray axis. [Live streams](../crates/i82-sim/src/weapons/streams.rs) retain phase by owner and mount. The stateless one-shot helper cannot model a held input. The 80-tick replay emits 20 shots with 520 units left.
* The 42 WDFs include paint, with four VDF references among 182 (egg3, t06dick1, t07a2, t14opp2). No installed smoke or acid weapon was found. Acid_Shielding at 0x1026ce0c is read at 0x1005d146 and pfx_acid.tga at 0x10279944 is loaded at 0x1019e7f2. The special dispatch 0x101c4fed–0x101c50e0 and 0x101c5d43 resolves to 0x101c50e7, 0x101c57e5, 0x101c59bf, 0x101c5afc and 0x101c5cb0. No smoke or acid trigger found. Smoke tests supply a synthetic definition.
* All 21 SLC dictionaries contain salvage, with zero opcode-13 calls. 0x1000e7b2 → 0x1000a200, lookup 0x10008d50–0x10008da6, string 0x10240f24 and row 0x10240c7c select id 111. The entry at 0x1000dffa + 4 × 111 goes straight to 0x1000dfcc, advancing the PC by eight. No pickup creation was found.
* [Scored](../crates/i82-sim/src/modes.rs) now resolves both actors before consuming cash (0x10042208–0x10042226). Previously a stale killer ID spent the wreck. Multiplayer skips at 0x10042079–0x10042094. 0x10042099–0x100420c8 → 0x1007eec0–0x1007eefe consumes victim and distinct associated actor +0x200 once, before beneficiary selection. 0x100420cb–0x10042192 negates neutral, zeroes same-team and pays only the local record for USER or an ally. The sole direct call to 0x100415c0–0x10041610 has floor −10,000 (0x1027046c, 0x100f00bd). The replay gives 0, 0, 100, 100 for unresolved, multiplayer, valid and repeated kills. No armor-derived salvage or physical drop was added.

## Weather

The keyword records at 0x1026f9f0 contain ids 0x37–0x3b. The five calls to 0x100c9500 map as follows.

| MSA flag | String | Push | Kind | Shipped maps |
| --- | --- | --- | ---: | --- |
| Weather_Raining | 0x1026fd08 | 0x100d20da | 1 | — |
| Weather_Thunderstorm | 0x1026fcf0 | 0x100d2212 | 2 | m07, m15, t14 |
| Weather_Snowing | 0x1026fce0 | 0x100d234a | 3 | m13, t12 |
| Weather_Windy | 0x1026fcd0 | 0x100d2482 | 4 | — |
| Weather_Bugs | 0x1026fcc0 | 0x100d25ba | 5 | — |

[WeatherState](../crates/i82-sim/src/world.rs) replaces the session-time check and one unconditional heading draw per active frame. 0x100c9547–0x100c956b initializes a first-update flag, a 13 s storm clock and zero phase. 0x1018d213–0x1018d226 clears wind. The first update at 0x100c97cf–0x100c9916 seeds visual particles only (snow 350, rain 300, storm 650 before detail scaling). The port resets on a kind change and skips the first wind draw.

1. 0x100c991b–0x100c9a7d advances the storm clock by min(dt,1). At ≤ 0 reset to 3 + (draw % 1000) × 0.01 seconds. In the last second use a low-bit flash trial only when the preceding tick was dark.
2. 0x100c9a83–0x100c9c86 skips snow. Otherwise subtract min(dt,1) from the particle clock. With a player, while negative spend two type-40 screen-coordinate draws and add (rain ? 0.7 : 1) / max(1, speed). Reverse motion counts as speed 1. The port caps this scheduling speed at 1,000 m/s as a loop guard.
3. 0x100c9c8b–0x100c9d78 uses one further draw from 0x1013b6b0–0x1013b723. Add dt × (draw % 1000 − 500) × 0.002 × 0.5 to heading. Write 1.5 × (sin θ, 0, cos θ) to 0x103a6c38–0x103a6c40. The x87 instructions at 0x1020eca2 and 0x1020ed52 confirm sine and cosine respectively.

Direct readers 0x1019510c–0x1019513a and 0x10196bb7–0x10196bdd are particle paths. The flare at 0x101949a7–0x101949cc has flag 0x20 in 0x041a3227. Chaff at 0x101a2288–0x101a22c1 integrates separately. The replay checks flare displacement, zero horizontal chaff drift and identical chassis position and velocity across all five flags and a clear control. No weather-driven grip or wetness write was found in the water/material paths 0x100cb455–0x100cb4ef and 0x100ccf6c. Rendering and downstream particle-manager random consumption remain outside the simulation.

## Tactical control and fire

* The CAR virtuals at 0x1022d4b0 + 0x13c/140/144/148 resolve to 0x1006a150, 0x1006a180, 0x1006a1a0 and 0x1006a280. The speed getter +0xbc at 0x100821c0 reads rigid-body +0x3c, the 3D magnitude computed at 0x10100d45–0x10100d96 and 0x1010256d–0x101025af. 0x1006a1a0–0x1006a272, 0x10026f10–0x10026f4c and 0x100c22d0–0x100c231b yield zero within ±0.4, otherwise half the signed speed error limited to ±0.9999. [Wheeled arena AI](../crates/i82-sim/src/ai.rs) now splits that pedal into throttle and brake in place of fixed cruise and 0.85 braking.
* 0x1006a280–0x1006a357 uses the step at 0x1037e5b0 or fallback 0x1037e5a8. Below 0.01 the command is zero. Otherwise wrap heading via 0x1009eac0 and clamp 1.8 × angle / (π/4) to ±1. 0x10026f90–0x10027025 immediately writes old + 0.5 × (command − old), then sets the full target through 0x10103be0. 0x10027030–0x1002716b uses ±0.9999 for forced turns, 0x10027170–0x100271de centers. A fresh full tactical turn now gives 0.5. 0x10026ced → 0x10103910–0x101039b5 and 0x10026e0e–0x10026e3a are a separate 0.2 s smoother. Authored route pacing and the existing non-tactical smoother remain separate. Simultaneous bank and smoother scheduling is unresolved.
* 0x100205a0–0x10020888 tests speed ≤ 0.8 and absolute pedal ≥ 0.2. The mode-2 probe at 0x10020758 runs 5 m forward from position + Y. A hit suffices. With up.y < 0.8, even a second miss returns blocked using −forward. The port checks the Boolean against world and actor hulls. 0x100201c0–0x1002025c sets a turn and a 1.2 s deadline. 0x100203d0–0x100203ec, 0x10020474–0x10020563 and 0x10020580–0x1002058c show requests for 10 and alternate steering with a 1.1 s deadline. The port maps the first interval to existing grounded recovery. The full state transitions, obstacle normals, waypoint speed plan and open-ground stall policy remain approximate.
* 0x10026847–0x100268d7 calls each weapon +0xb4, then +0xac on acceptance. 0x101c3510–0x101c35e5 and 0x101c2970–0x101c298a route the audited guns to 0x101c2d80. Constructors at 0x101beb18, 0x101becaf, 0x101bee46, 0x101befdd, 0x101bf174, 0x101bf304, 0x101bf494, 0x101bf649, 0x101bfe6f, 0x101c0007 and 0x101c01a6 distinguish machine guns, cannon, rockets and Karpoons.
* Replaced the common facing cone for those classes. 0x101c2d97–0x101c2daa accepts an active burst before draws. 0x101c2e39–0x101c2e8c sums three CRT draws individually reduced modulo 1000 and requires ≤ 300 + 500 × 0.2 = 400. 0x1020ec40–0x1020ec6c advances 214013 × state + 2531011 and extracts bits 16–30. 0x10025d6d–0x10025d8e and 0x100256fd supply the default profile skill 1.
* 0x101c2e91–0x101c30eb and 0x101c8df0–0x101c8ee6 use displacement d from mount to target and relative velocity u = carrier + bore × projectile speed − target velocity. Reject |u|² < 0.01. At 0x101c30f3–0x101c315e add (fourth draw % 1000 − 500) × 1.1 × (1 − skill) × 0.0005 to d·u/|u|², floor at zero and reject ≥ 4 seconds. 0x101c3164–0x101c3358 requires |d − tu| strictly below 3, 6 or 10 m at horizontal distances < 12, < 25 or farther.
* 0x10026878–0x10026891 and 0x101c345c–0x101c34c7 require a clear ray on the USER team, raising both current endpoints by 1 m. 0x101c34c7–0x101c34f5 latches 1.3 s only for classes 1 and 2, counted down at 0x101c85b9–0x101c85db. The replay checks a crossing miss, an intervening wall, matched sideways motion and a latched shot after the target moves behind with no further draw. Existing mount and blast tests use seed 904946 for accepted trials.
* The session CRT stream starts at 1. Global call interleaving, skill overrides and the constructor argument +0x21c = 2 special radius at 0x101bead2–0x101bead5 and 0x101c3315–0x101c333e remain unbound. The port retains its outer fire-range, cooldown, lock and explosive-safety gates.

## Verification

All Rust and WASM work ran on dave@192.168.1.252 in i82-builder:latest with 48 CPUs. Image ID `sha256:0e1eb2b5f3e44d663f47fd5b3963e86f6cc422192045ed72292f92fbeac0dcf1`. Rust 1.97.1 (8bab26f4f), rustfmt 1.9.0, Node v18.20.4 and Chromium 156.0.8078.159. The DLL, archive and sorted crate manifests match on both machines.

Rustfmt checked all 12 changed Rust files. Clippy passed for all sim targets with warnings denied. The focused selection passed 34 tests. The full suite passed 330 tests in 343.40 s with 24 test threads. The separate WASM export build with test configuration emitted 174 warnings about unused imports and code in the harness.

The [replay module](../crates/i82-sim/src/mission/wave78.rs) adds wave112_impulses, wave112_spray_cash, wave112_weather and wave112_tactics. The native test and release selectors each passed 74 tests. The 201-file bundle drove 51 WASM exports. All six Wave 110 streams and the four new rows matched byte for byte across both native profiles and both WASM runtimes. The two raw WASM logs also matched.

| Input, artifact or stream | Lines | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| Retail DLL | — | 4,042,752 | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| i82.zfs | — | 30,595,960 | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |
| Sorted sim manifest | — | — | `dabd330dd556733d1b909a3694364c5ecce160e706299653a3ece93d278fe32d` |
| Embedded VFS bundle | — | 7,783,970 | `97aa714a0fa76a985fbd7600972321df58130fbdeab872dd5489eda7eddb0ea3` |
| sim.wasm | — | 9,892,942 | `6611af2edc364c7f142f81282e4aafe4596e7f21643d19e418f0836d90c728e8` |
| Node and Chromium log | 220,661 | 57,335,938 | `0aabdfc1c13029ce1caf2d26c000547e02c081f4a36eb4e228152528465eccc8` |
| Wave 112 rows | 4 | 389 | `c32210bec6583a382a43aefd1edb702b8925e73e4c8f2a39383ef334d32b3274` |
| TRACE | 110,130 | 39,620,316 | `30cc770ff1ffff8abca8cee9883519eb420666b8789804d70887e16e12a1f461` |
| PAIR | 110,130 | 17,691,204 | `76e3d7605bda5a55dac618c14e4404bd6ecc504a0d1c44701e767ad4f7291798` |
| MISSION | 169 | 10,529 | `8defcdf91ae5a6a6af84f50355b6f5c1ec957e47bf4e102ef6a135efeaff81fe` |
| PAIR\|MISSION | 110,299 | 17,701,733 | `7ae1104de2c7e5a768a7b3317c21ef8023c14eac2175708276f99ced93e0fa48` |
| driver | 1 | 167 | `9449eb0aae4e007c719c4a967bf58ecf26f1fecb60921e533b3cedf94b1b5d74` |
| DAMAGE | 186 | 7,501 | `1eeeea057107a5e6ef5d6705c23f6a8f96f86ef7dc4e37e2d556c6f7f5a64c79` |

## Reproduction

Run these read-only inspections from the project root. The archive reader uses the installed ZFS directory and the seven SLC sections.

```bash
dll=.game-data/re/i82sim.unpacked.dll
sha256sum "$dll" .game-data/i82/i82.zfs
for range in 100a1c00-100a2488 10080480-100805bd 10102240-10102290 10102860-10102da2 \
 10069880-10069b4c 101cfee2-101d0814 101d0d2f-101d1950 10079110-10079278 \
 101d1f00-101d1f85 101d5840-101d5850 101d6048-101d6058 1005c700-1005c81b \
 101dcef0-101dd1d0 101e11f0-101e1220 101e5190-101e5d18 101e7600-101e7630 \
 101a0fa2-101a13eb 101bea20-101c06d2 101c0c30-101c0cf0 101c1dc8-101c1dfe \
 101c2130-101c251a 101bb490-101bbfca 101c4fed-101c5d43 1005d130-1005d170 \
 1019e7d0-1019e820 10008d50-10008da7 1000a200-1000a290 1000dfcc-1000dffa \
 1000e790-1000e7c0 100415c0-10041611 10042070-1004222c 1007eec0-1007eeff \
 100f00b0-100f00d0 100d20da-100d25c8 100c9500-100c9d80 1018d210-1018d230 \
 1013b6b0-1013b724 101949a7-101949cd 1019510c-10195150 10196ba0-10196bf0 \
 101a2288-101a22c2 100cb455-100cb4f0 100ccf6c-100ccfa0 1006a150-1006a358 \
 10100d45-10100d99 1010256d-101025b2 100821c0-100821f3 100c22d0-100c231c 1009eac0-1009eb25 10026ced-100271df \
 10103910-101039b6 10103be0-10103c00 100201c0-10020889 10026840-100268da \
 100256f0-10025710 10025d6d-10025d90 101c2970-101c2990 101c2d80-101c35e5 \
 101c8df0-101c8ee7 1020ec40-1020ed90 101c85b9-101c85dc; do
    objdump -d -Mintel --no-show-raw-insn --start-address=0x"${range%-*}" --stop-address=0x"${range#*-}" "$dll"
done
python3 - <<'PY'
import re, struct
b=open('.game-data/re/i82sim.unpacked.dll','rb').read()
def va(a): return struct.unpack_from('<I',b,a-0x10000000)[0]
for a in [0x1022d634,0x101c20db+4*13,0x1000dffa+4*va(0x10240c80),0x102345d0+0xb4]:
 print(hex(a),hex(va(a)))
for a,n in [(0x1022d4b0+0x13c,4),(0x101c35e5,11),(0x101c5d43,5)]:
 print(hex(a),[hex(va(a+4*i)) for i in range(n)])
for a in [0x103a6c38,0x103a6c3c,0x103a6c40,0x1026ce0c,0x10279944,0x10240f24]:
 print(hex(a),[hex(m.start()+0x10000000) for m in re.finditer(re.escape(struct.pack('<I',a)),b)])
f=open('.game-data/i82/i82.zfs','rb')
_,n,c,t,_,off=struct.unpack('<6I',f.read(28)[4:])
d={}
while t>0:
 f.seek(off);off,=struct.unpack('<I',f.read(4))
 for i in range(min(c,t)):
  name=f.read(n).split(b'\0')[0].decode('latin1').lower()
  x,_,z,_,w=struct.unpack('<5I',f.read(20));d[name]=(x,z,w)
 t-=c
def read(name):
 x,z,w=d[name];f.seek(x);return f.read(z)

import io
calls = []
for fn in sorted(k for k in d if k.endswith('.slc')):
 raw=io.BytesIO(read(fn))
 def u(): return struct.unpack('<I',raw.read(4))[0]
 def strings(n): return [raw.read(n).split(b'\0')[0].lower() for i in range(u())]
 cmd=strings(40); strings(48); strings(40)
 for i in range(u()): raw.read(40); raw.read(12*u())
 raw.read(u()*168); raw.read(u()*4)
 code=[(u(),u()) for _ in range(u())]
 assert not raw.read() and b'salvage' in cmd
 calls.extend((fn,i) for i,(op,a) in enumerate(code) if op==13 and cmd[a]==b'salvage')
print('SLC',sum(k.endswith('.slc') for k in d),'salvage calls',calls)
for ext,pat in [('.wdf',rb'Weapon_Name\s+[^\s]*(?:smoke|paint|acid|carbide)[^\s]*'),('.vdf',rb'(?:smoke_sprayer|gdsmoke|paint_sprayer|gdpspray|acid_shielding)'),('.msa',rb'weather_(?:windy|raining|snowing|thunderstorm|bugs)')]:
 files=[k for k in d if k.endswith(ext)]
 print(ext,len(files),[(k,m.group()) for k in files if (m:=re.search(pat,read(k),re.I))])
print('blades',[(s[:55]) for s in read('gcarbide.wdf').splitlines() if b'Damages' in s])
PY
```

Run the following block in Bash from the same root. It stages a fresh remote tree and extends the [Wave 100 harness](PARITY_AUDIT_WAVE100.md) using the [Wave 110 procedure](PARITY_AUDIT_WAVE110.md). All toolchain, replay and browser commands execute in the remote container. The VFS capture and WASM exports use a disposable copy of the crate.

```bash
set -eo pipefail
server=dave@192.168.1.252
dest=/tmp/i82-codex-work/w112a
wave112_container() {
 ssh -F /dev/null "$server" "docker run -i --rm --cpus=48 -w /work/w112a -v $dest:/work/w112a -v /tmp/i82-codex-target:/tmp/i82-codex-target -v /tmp/i82-build/.game-data:/work/.game-data:ro -v /tmp/i82-cargo-cache:/usr/local/cargo/registry -v /tmp/i82-sccache:/root/.cache/sccache -e CARGO_TARGET_DIR=/tmp/i82-codex-target/w112a -e RUSTC_WRAPPER=sccache i82-builder:latest bash -e"
}
ssh -F /dev/null "$server" "! compgen -G '/tmp/i82-codex-target/w112a*' && mkdir $dest"
rsync -a -e 'ssh -F /dev/null' Cargo.toml Cargo.lock crates "$server:$dest/"
wave112_container <<'BUILD'
ln -s ../.game-data .game-data
sha256sum .game-data/re/i82sim.unpacked.dll .game-data/i82/i82.zfs
rustc -V
rustup component add rustfmt
rustfmt --version
rustfmt --edition 2024 --check crates/i82-sim/src/{ai,lib,modes,vehicle,weapons,weapons/streams,world,mission/wave{72,73,75,77,78}}.rs
cargo clippy -p i82-sim --locked --all-targets -- -D warnings
cargo test -p i82-sim --locked -- wave112_ wave53_ wave54_ wave110_ wave52_ wave105_ wave29_ wave91_peer --test-threads=24
cargo test -p i82-sim --locked -- --test-threads=24
find crates/i82-sim -type f -print0 | sort -z | xargs -0 sha256sum | sha256sum
BUILD
{
 echo "wave112_container <<'BUILD'"
 sed -n '/^export I82_TRACE_DRIVE=1 I82_TRACE_POST=1$/,$p' docs/PARITY_AUDIT_WAVE100.md | sed '/^\x60\x60\x60/,$d' | sed \
 -e 's/w100a/w112a/g' -e 's/wave100_container/wave112_container/g' \
 -e 's/wave100_result --nocapture/wave100_result wave101_restored wave102_match wave102_retail wave103_ wave104_ wave105_ wave106_ wave107_ wave108_ wave109_ wave110_ wave112_ --nocapture/g' \
 -e "s/'wave100_result'))/'wave100_result','wave101_restored','wave102_match','wave102_retail','wave103_','wave104_','wave105_','wave106_','wave107_','wave108_','wave109_','wave110_','wave112_'))/" \
 -e 's/cases.length!==11/cases.length!==51/' -e 's|cp /usr/bin/sccache .|rustc -V|' \
 -e 's/wave112_container rust:1.97-slim-bookworm/wave112_container/' \
 -e 's/slim-fresh/release/g' -e '/> release.log/s/cargo test/cargo test --release/' \
 -e 's/w112a-slim/w112a-final-release/' -e 's/wave112_container i82-builder:latest/wave112_container/' \
 -e 's/wave112_container --network=none design-harvester:chrome/wave112_container/' \
 -e '/^cat > replay.js/i apt-get update > apt.log 2>\&1 \&\& apt-get install -y --no-install-recommends nodejs chromium >>apt.log 2>\&1' \
 -e 's/google-chrome/chromium/g'
} | (export -f wave112_container; export server dest; bash -e)
wave112_container <<'BUILD'
set -eo pipefail
export LC_ALL=C
wc -lc node.log chrome.log
wc -c bundle sim.wasm
sha256sum bundle sim.wasm node.log chrome.log
grep 'generated .* warnings' wasm.build
for target in builder release node chrome; do
    grep -oE '(MISSION|DAMAGE) w112 .*' "$target.log" > "$target.w112"
    cmp builder.w112 "$target.w112"
done
wc -lc builder.w112
sha256sum builder.w112
cat builder.w112
BUILD
wave112_container <<'BUILD'
cd /work
rm -rf /tmp/i82-codex-target/w112a{,-probe,-replay,-final-release}
find /work/w112a -mindepth 1 -delete
BUILD
ssh -F /dev/null "$server" "rmdir $dest && test ! -e $dest && ! compgen -G '/tmp/i82-codex-target/w112a*'"
```
