# Wave 123A — SLC dispatch, missile locking, turret return and steering

Static x86 disassembly of `i82sim.unpacked.dll` at image base 0x10000000, file offset equal to RVA. All code and data addresses below are VAs. No live retail trace was captured.

- DLL SHA-256 `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5`
- `i82.zfs` SHA-256 `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1`

## Script coverage

I decoded each file's command dictionary and counted opcode 13 instructions, including shared and potentially unreachable routines. The 21 files contain 28,579 call sites for 100 distinct commands. All 100 names now have explicit dispatch arms. This measures dispatch coverage only. **None calls any of the ten names below.** The shipped scripts are a01, a02, mbrawl, mpotat, t01, t03, t04, t05, t06, t07, t08, t09, t11, t12, t14, t16, t17, t21, t23, t24 and t25.

0x10006a07 initializes 12-byte descriptors at 0x10240748. Each supplied address points to a string. The descriptor's +4 word supplies the internal ID for the jump at 0x1000a27b through 0x1000dffa + 4 × ID. Nine entries go directly to 0x1000dfcc–0x1000dff7, which advances the PC and resets arguments while preserving the condition and actor state. `setSkill` (ID 99, 115 sites) also takes this path.

| Name | String VA | ID | Table slot | Destination |
|---|---|---:|---|---|
| isWithinEnemy | 0x1024130c | 21 | 0x1000e04e | 0x1000dfcc |
| controlAll | 0x10240f84 | 104 | 0x1000e19a | 0x1000dfcc |
| controlDone | 0x10241260 | 36 | 0x1000e08a | 0x1000dfcc |
| driveControl | 0x102411c4 | 52 | 0x1000e0ca | 0x1000dfcc |
| isGroovesFault | 0x102412b8 | 30 | 0x1000e072 | 0x1000dfcc |
| whichVehicle | 0x10240e8c | 122 | 0x1000e1e2 | 0x1000da82 |
| startCar | 0x10240ee0 | 116 | 0x1000e1ca | 0x1000dfcc |
| toggleAvoid | 0x10240fc0 | 97 | 0x1000e17e | 0x1000dfcc |
| playScene | 0x10241054 | 83 | 0x1000e146 | 0x1000dfcc |
| playMovie | 0x10240fe8 | 93 | 0x1000e16e | 0x1000dfcc |

`whichVehicle` resolves the current body via 0x10008f10 and writes argument two at 0x1000da82–0x1000dadb. 0x10010f40–0x10010fb0 returns PEDO 0, CAR 1, BUNK 4 or other 5. The VM uses pedestrian, artillery and chassis classifications as proxies.

| Chapter | ZFS offset | All calls | camSetFOV | setAgg | musicPlay PC |
|---|---|---:|---:|---:|---:|
| t04 | 0x1327710 | 1,280 | 7 | 8 | 4189 |
| t07 | 0x14c8460 | 1,371 | 18 | 8 | 4244 |
| t12 | 0x15f29a0 | 1,410 | 2 | 5 | 4232 |
| t16 | 0x164e690 | 1,741 | 10 | 8 | 4230 |
| t24 | 0x1b43688 | 1,216 | 2 | 4 | 4137 |

### Trip VM changes

- `isWithin` (893 calls, 0x1000c79b–0x1000c90d and 0x1000e250) and `isWithinNav` (197, 0x1000cd83–0x1000cee5) use strict XYZ squared distance and a 32-bit integer radius product. `isWithinSqNav` tests both absolute XZ offsets strictly below the radius (0x1000cf15–0x1000d044). Its 24 t16 and two t23 sites start at PCs 6291 and 6896. `inc` and `dec` wrap at word boundaries (0x1000b4d1–0x1000b526). Vehicle `hpLesser` uses combined armor and internals (0x10010fc0–0x10011041, +0x1c8/+0x1cc over +0x1d4/+0x1d8). The sim uses its bounded condition fraction.
- `camSetFOV` scales the integer by 0.01 (149 calls, 0x1000ab7b–0x1000abad, constant 0x1022b558). `setAgg` stores argument two minus one in the controller profile (112, 0x1000baaa–0x1000bb25). `setNotify` checks a one-based index and clears on failure (t03 PC 4599, 0x1000a9d0–0x1000aa5c). The sim checks OBX bounds.
- Music play/stop/pause/resume have 17/0/65/129 sites (0x1000ba2b–0x1000baa5). Play checks a WAV marker from 0x10008e70–0x10008eef before device calls at 0x101f1f20–0x101f2106. `setAnimation` forwards two parameters and a constant 1 to 0x1010e180 (0x1000df0f–0x1000df95, zero sites). The sim records presentation requests and exposes the aggression index. Device playback, camera rendering and downstream AI profile consumption remain outside these changes.

### Six previously missing arena commands

- `mbrawl` (0xfd0e78) and `mpotat` (0xfea508) call `isNearestRegen` and `nearestRegen` twice and seven times each, respectively. First pairs are at PCs 3504/3508 and 3501/3505. 0x1000c24e–0x1000c2ea and 0x100095c0–0x100096f8 check availability and choose the first strictly nearest enabled slot by XYZ distance to point zero, starting at 1e10 squared and returning −1 on failure. 0x10007b05–0x10007efc builds five points per tube at base + axis × (−38 + 12i). The sim binds eight regen placeholders from aagyrpt2.stf placements and approximates the validity mask at 0x10008c38–0x10008d3a with available nav triangles.
- `respawn` (PCs 3602/3868) follows VHCL +0x338 and sets driver +0x19c bit 0x80000000 (0x1000b573–0x1000b624). The sim latches one request per occupied wreck.
- `isPotato`, `whoHasPotato` and `nearestPotatoTarget` occur twice each in mpotat, first at PCs 3404/3407/3410. 0x1000c18d–0x1000c249 uses 0x10009a50 and 0x10009720 for holder presence and handle (−1 if missing). 0x10009ad0–0x10009cf9 filters self, neutral, team, wreck and attachment eligibility before nearest selection. 0x10089030–0x100890c6 includes vacancy and giveback checks. The VM uses the multiplayer bound of 1e10 squared, registered occupied chassis and mode timers. It recognizes the user carrying on foot but does not scan pedestrian targets. Arena sessions retain native mode AI. These handlers were exercised directly in the VM.

## Missile target and progress

0x101a457f–0x101a46ca selects turret tracking or return in mode 2, writing +0x1a0 and flag masks 1 or 4. Seeker acquisition runs separately.

- 0x100b5ba4 initializes 300. 0x100b61a0–0x100b62fb checks identity, body, life and engine state. 0x100b6140–0x100b6190 requires XZ distance squared < 300². Selection at 0x100b6cca and maintenance now share this test. Failed actor validation releases the target and progress via 0x100b6883–0x100b68c3 and 0x100b5c70–0x100b5ce5. Losing the cone or running out of ammo clears progress while retaining a valid target.
- 0x100b6440–0x100b6556 checks shooter power and the selected slot via 0x101cc2f0–0x101cc363, including positive ammo. For full distance D, forward F (negated in rear mode 3), up U and right R, 0x100b6556–0x100b66f0 requires IR F ≥ 0.7071D, F² > U² and F² > 7.5R². Radar requires F ≥ 0.832D, F² > 3U² and F² > 3R² (0x1022f698–0x1022f6a8). A class change resets progress, then valid acquisition adds 0.5 × dt capped at 1 (0x100b68c5–0x100b692d).
- No geometry visibility test appeared in this acquisition path. Flare/IRMS and chaff/RDMS scans at 0x101ac4f1 and 0x101a2901 act on launched missiles in 150 m fields (0x1019224a and 0x101a215f). They compare squared distances with 64 and gate calls to 0x101aeba0 at a dot product ≥ −0.3 (0x101ac8e9–0x101ac902 and 0x101a2cf9–0x101a2d12). Missile reference checks include 0x101ad347–0x101ad37e and 0x101ad54c–0x101ad571. Radar-X suppression remains a simulation extension. The separate multiplayer validator at 0x100b6310–0x100b6432 can range-check unseated PEDOs in mode 2 and CTFB in mode 3. Selection and progress above call 0x100b61a0 directly. The sim's vehicle lock omits those special targets and the early success at 0x100b6212–0x100b62a3 for a shooter on a different team from the local user with a matching non-null slot.

## Turret return

Invalid references exit the update at 0x100897b2–0x100898b8. Tracking transforms target center +0x5c with alignment tolerance 1e−5 (0x100898c9–0x10089a7b). With no target, 0x10089eb5–0x1008a03e transforms the neutral bore from 0x100893a4 and uses 1e−4 (0x1022e560). In the sim's +Z frame the local vector is (−sin yaw, −cos yaw sin pitch, cos yaw cos pitch), derived from 0x1008a26c–0x1008a380. Return now uses local yaw and the vertical component for pitch with existing rate and travel limits (0x10089b96–0x10089d5e, 0x1008a0a4–0x1008a26c). Hull center and mount dummy approximate the sphere center and pivot. Callers that already discarded an invalid reference supply no target.

## Steering and chassis

- 0x100fd44c–0x100fd697 bypasses keyboard shaping for analog input. Digital steering starts at 0.3, ramps at 2/s and returns at 4/s. 0x1005f8f4–0x1005f990 clears inactive output. 0x1005fadc–0x1005fbdb applies signed square and reduces assist to 0.2 on power loss. The sim now clears vacant and wrecked input immediately and retains powered steering while banked. Front lock remains π/4 × shaped input × max(0.1, 1 − 0.0217 × |forward speed|) at 0x10067e80–0x10067f72.
- 0x100ccd18–0x100ccde3 substitutes 1 for handbrake input, with a 1e−5 threshold and 0.3 gain. Wet contact clears +0x19a at 0x100cc005–0x100cc01c. 0x10067e40 tests at least two skids. 0x10064490–0x10064533 applies quadratic drag with zero torque. Both angular passes bound spin magnitude at 5 (0x10100dee–0x10100e9a and 0x1010128e–0x1010133a). Player all-skid yaw handling is separate at 0x10064190–0x10064367. No further handbrake, drag or damping change was established. Suspension solving, grade hold and bot steering remain approximations.

## Verification

The remote disposable `i82-builder:latest` on `dave@192.168.1.252` used `/tmp/w123a-work`, `/tmp/w123a-target` and the read-only W17 game mount. The local and remote sim source trees matched by content. `cargo fmt --check -p i82-sim` and `cargo clippy -p i82-sim --all-targets -- -D warnings` passed. `cargo test --locked -p i82-sim` passed all 378 tests in 308.05 seconds with zero failures, ignored tests or warnings. There were no doctests.

Existing T11 radius, T17 selection and engine-off retarget tests now exercise the corrected boundaries. Two T09 bridge recordings changed under powered steering while banked. Independent wheel and roof load checks stayed within 0.04 N, with unchanged tolerances.

The eight new `wave123_*` tests and 32 previous fixtures ran serially on native debug and release and as fresh wasm32 instances in Node 18.20.4 and headless Chromium 156.0.8078.159. All four ordered streams matched byte for byte across 108 MISSION and 60 DAMAGE rows, 10,713 bytes, SHA-256 `583e1a45458ddaf74446ab5b40350eb66c8effcdd1ff4f8cec36586b7faa7632`. This comparison covers those 40 fixtures.
