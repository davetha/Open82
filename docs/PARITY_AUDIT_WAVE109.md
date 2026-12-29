# Wave 109A — rounds, guidance, structures and handling

This is a static audit of the unpacked retail simulation DLL at image base `0x10000000`. Addresses below are virtual addresses. Tests exercise the resulting rules at 80 Hz. The replay comparison measures agreement between Open82 builds. We did not run a retail process or capture retail trajectories.

## Ballistic guns and Fire-Rite

The class registry spans 0x102759f0–0x10275d74. The factory branches at 0x101beafa, 0x101bec91, 0x101bee28, 0x101befbf, 0x101bf156, 0x101bf2e6, 0x101bf476, 0x101bf62b, 0x101bf7bb, 0x101bf95f, 0x101bfb05 and 0x101bfcab cover fixed and turreted classes. The projectile constructors below consume the firing transform after mount selection. Turreted missile names occur at 0x10279eec and 0x10279f2c. The installed archive supplies fixed IR and radar launchers only.

| Retail WDF stems | Constructor call → entry | Speed, range, damage | Fuse in seconds | First expired tick |
| --- | --- | --- | ---: | ---: |
| gmlight1, gmlightt | 0x101c0da0 → 0x101a0290 | 150, 300, 400 | 2 | 160 |
| gmheavy1, gmheavyt | 0x101c0ef1 → 0x1019f9b0 | 300, 300, 400 | 1 | 81 |
| gccannon, gccannot | 0x101c1049 → 0x1019ebc0 | 100, 750, 6000 | 7.5 | 601 |
| grlfirit, grlfirtt | 0x101c11ad → 0x101c3b50 | 125, 500, 2600 | 4 | 320 |
| grlirmis | 0x101c1309 → 0x101b0270 | 100, 1000, 7500 | 10 | 801 |
| grradmis | 0x101c14c2 → 0x101c3780 | 100, 1200, 10000 | 12 | 961 |

- **Velocity.** The common constructor 0x101bc3d0 copies the root's velocity at +0xb0 to +0x170 at 0x101bc7e2–0x101bc8f6. At 0x101a0353–0x101a0442, 0x1019fa70–0x1019fb62 and 0x1019ec95–0x1019ed99 the signed low word from 0x1013b640 is reduced modulo 2 into translation X. The affine multiply at 0x10104950–0x10104a08 adds that offset to bore × speed. [Launch](../crates/i82-sim/src/weapons.rs#L1223) adds the full carrier velocity in place of 35%. The rocket overwrites the inherited vector at 0x101c3c0b–0x101c3cce. No gravity or drag term appears in either free-flight path. The speed clamp at 0x101bd5a6–0x101bd752 is conditional on acceleration, zero here.
- **Rocket height.** Previously all unguided rockets flew straight. 0x101c3d88–0x101c3f1e enables tracking at launch height ≤ 6 m and bore dot support normal ≤ 0.3. The filter at 0x101038d0–0x101039ba and 0x10103be0 starts at muzzle Y. 0x101bd3e6–0x101bd578 samples support at the new XZ via 0x100e7d60, caps it at old Y + 5, and filters only when old Y − support < 1.3. Approach support + 0.85 by fraction min(2dt/0.15, 1). Store vertical speed min(ΔY/dt, 5). Outside the band, integrate linearly and retain the filter.
- **Expiry and collision.** 0x101c81a9–0x101c8256 divides range by nominal speed. 0x101bd36c–0x101bd3b9 and 0x101ad4a6–0x101ad4e8 accumulate a stored float and test strict greater-than before moving. [Flight state](../crates/i82-sim/src/weapons/flight.rs) replaces lifetime clamps and truncated final steps. Vtables 0x102330f0, 0x10233038, 0x10232e78 and 0x10234a60 select 0x101bd210 or the cannon wrapper 0x1019ef30 at +0x38. The wrapper calls 0x101bd210 at 0x1019ef80. 0x101bd7bf–0x101bd9fd casts mode 2 via 0x100ea910. The start moves back 1.7 m along the step (normalization numerator 0x3f7ffffe at 0x10234730). The [shared sweep](../crates/i82-sim/src/weapons.rs#L1315) orders terrain, solids, vehicle boxes and pedestrian contacts and ignores the firing vehicle or bunker. It replaces sampled sphere hits for these weapons.
- **Damage.** The +0x9c callbacks 0x101a0600, 0x1019fd50, 0x1019efb0 and 0x101c40e0 reach 0x10079110. Guns deal contact damage only. 0x1019f058–0x1019f0ea pushes min(damage, 15000) along the original cannon bore. Previously the impulse followed combined velocity. 0x10069880–0x10069b4b adds 2F/m, doubles the Z increment and applies the up-axis cross product weighted by incidence. 0x1019e8b0 retires spent rounds. Fire-Rite excludes its direct victim at 0x101c4137–0x101c415b and bursts at its current position on timeout at 0x101c4170–0x101c41af.

## IR and radar

- **Acquisition.** 0x100b5ba4 sets 300 m. 0x100b5fd0–0x100b6140 resolves transforms via 0x10092b00. 0x100b6140–0x100b6196 requires XZ distance strictly below 300 m. 0x100b61a0–0x100b62fb validates the selected PEDO and its vehicle. 0x100b6310–0x100b6435 contains special mode branches. 0x100b6440–0x100b6556 checks shooter power and weapon selection via 0x101cc2f0. [Vehicle seekers](../crates/i82-sim/src/weapons.rs#L408) now require both endpoints active, occupied and powered. Exactly 300 m previously passed.
- **Cone.** 0x100b6556–0x100b66f6 uses forward F (negated for rear), up U, side R and 3D distance D. IR requires F ≥ 0.7071D, U² < F² and 7.5R² < F². The literal at 0x1022f69c is 0x3f350481. Horizontal half-angle is about 20.06°, vertical 45°. Radar requires F ≥ 0.832D, 3U² < F² and 3R² < F², giving 30° on each axis. Both retain the combined dot gate at diagonal offsets.
- **Lock.** 0x100b6883–0x100b6933 clears +0x1c on loss or class change and accumulates min(1, progress + 0.5dt). [Player and AI](../crates/i82-sim/src/lib.rs#L3929) share the rate. The former Easy rate was 0.30/s. The bot now remembers seeker class and target. 0x100b6a30–0x100b6afd requires a matching full lock and checks shielding. A blocked lock remains visible but cannot initialize ordinary tracking.
- **Trajectory.** 0x101b0307–0x101b031f and 0x101c3817–0x101c382f set the target. 0x101ad080–0x101ad176 initializes speed 1, acceleration half maximum, and a one-second launch clock. 0x101b044c and 0x101c395c enter 0x101ad2a0. Previously homing started immediately. 0x101ad576–0x101ad8e3 decrements first, rotates about local +X by −dt above 0.5 s, then coasts through the tick that takes the clock negative. At 80 Hz the first guided step is 82. 0x101ad901–0x101ad93e and 0x1020ec70 / 0x1020ed20 form a quaternion for θ = incoming speed × dt / 10. Aim at actor +0x40 (0x101ad953), removing a 0.9 m lift. At 0x101adab0–0x101adc08, snap only for dot > cos(θ/2). Otherwise rotate θ about the cross axis. At dot ≤ −0.99, 0x101adcf2–0x101ae1d7 uses local up with sign from local X. 0x101ae1d7–0x101ae60a probes 10 m ahead and 1 m down via 0x100de4c0 / 0x100e7d60. 0x101ae610–0x101ae728 accelerates, clamps and integrates.
- **Loss and blast.** 0x101ad347–0x101ad37e clears a stale target. 0x101ad4f9–0x101ad576 handles AFXM and the +0xac shield handlers at 0x101b0550–0x101b05d7 and 0x101c3a60–0x101c3ae3. [Guidance](../crates/i82-sim/src/weapons.rs#L1422) retains decoy and MaGMA handling. Losing a vehicle does not reacquire its ID when it reappears. 0x101ae816–0x101aea0d uses the new endpoint on a tracked mode-1 hit and a mode-2 contact otherwise, without the gun extension. IR pushes a null exclusion at 0x101b0494–0x101b052f. Radar excludes the direct victim at 0x101c39a4–0x101c3a3f. 0x10083a40–0x10083a83 sets radius = 0.0025 × damage (6.5, 18.75 and 25 m). 0x10079dc1–0x10079dd3 uses 1 − d²/r². 0x10079e8d–0x10079f56 pushes along normalized vehicle − blast + (0, 1.3, 0), capped at 15000 before +0x184. The direct-hit fixture observes two IR damage events and one radar event.

## Structures, gates and switches

- **Health.** 0x100b0401 initializes 100 HP at +0xf4. The flags at +0x250, +0x251 and +0x252 cover destructibility, explosion and window behavior. 0x100794ed–0x10079565 converts the damage with the double at 0x10274c88 (1.5 × 2⁵²) before dispatch through +0x8c to 0x1002e820. [Prop damage](../crates/i82-sim/src/world.rs#L2225) now rounds ties to even, with no 40-point contact minimum or 200-point HP floor. The previous structure default was 5000. In i82.zfs, aaeptwr1 and aaeptwr3 specify 10000, aaebdmo2 specifies 60000, and a_14twr1 specifies 55000. a_mlgwl1–4 declare Window, Breakaway and Destructible without HP. The hangars aauhng02–05 and barrel a_pbrrl2 also inherit 100. The wooden bridge aaebrdg1 has an empty Structure_Data block. Geometry or a bridge filename alone confers no damage flag.
- **Destruction.** 0x100b2370–0x100b2440 guards against duplicate destruction. 0x100b2440–0x100b24ea reads the +0x5c center and samples terrain through 0x100e7cf0. The aaeptwr1.stf comparison (0x100b03df–0x100b03f7, string 0x1026f4e4, flag +0x28c) selects effect 3 at ground + 10. 0x100b24f4–0x100b2546 selects effect 2 or 3 according to +0x58 > 4 for other exploding props. All three calls to 0x10083a40 pass zero damage. The zero check at 0x10079aa0–0x10079aca precludes a second damaging blast. [Breaking a prop](../crates/i82-sim/src/world.rs#L2053) emits one zero-radius effect and removes its colliders. Removed the 1800 damage / 18 m secondary blast and the script's 9 m blast.
- **Trigger sources.** Gate and switch vtables 0x1022e2a0 / 0x1022f578 lead to initialization at 0x10086bc0 / 0x100b48d0. Updates at 0x10087670 / 0x100b5380 use 0x100485c0 and 0x1007f530. Death slots 0x100876c0 / 0x100b53d0 set the dead flag. No damage-triggered toggle or generic approach timer appeared in those paths. On-foot interaction at 0x1009a4a0–0x1009a7a5 requires squared 3D distance < 4 and pedestrian forward dot switch forward < −0.5. 0x1009a781–0x1009a79e selects the cue and toggles one switch. Removed the horizontal-distance exception, displacement-based facing, three-second cooldown and nearest/120 m gate fan-out.
- **State and playback.** 0x1000d1dc → 0x10011570 toggles GATE or SWCH. 0x1000d215 → 0x100115e0 reads +0x298. 0x10087770 and 0x100b5480 call 0x1010e180 for clip 0 with flags 0 or 8. The save/load paths 0x100877c0–0x10087876 and 0x100b54d0–0x100b5565 also reference the byte. [Script dispatch](../crates/i82-sim/src/world.rs#L2277) now uses placement names and origins, including for T23 objFrom audio. isOpen reads the latched state immediately. T23 SLC tests the switch at PC 7533 and triggers the gate at 7536. PCs 7547 and 7552 call objFrom on the separate sources. PCs 7558 and 7568 recheck the switch and toggle the gate again. A01 PCs 3949–3975 include a script-level 30 s wait. Loaded gates have no automatic 4.5 or 6 s hold. Explicit timed test panels still accept a countdown. [Playback](../crates/i82-sim/src/world.rs#L2357) uses SBX clip duration instead of 0.95 progress/s. aaedrjp1 takes 2 s, aa49tndr and a_swrbg1 about 1.966667 s, a_mldpd1 about 0.966667 s.

## Steering, tires and roll

- **Steering.** 0x100fd44c–0x100fd68a gives digital input a strict ±0.75 threshold, attack 2dt with a 0.30 floor and release 4dt. Analog input bypasses the ramp. 0x1005fb3d–0x1005fbe1 applies power gating. 0x10067e80–0x10067f77 gives wheel angle π/4 × signed-square(axis) × max(0.1, 1 − 0.0217|forward speed|). [The existing curve](../crates/i82-sim/src/vehicle.rs#L2122) passed forward, reverse, zero and high-speed checks. Digital attack and release are independent of speed.
- **Tires.** 0x10056906–0x10056986 sets the three grip tiers at +0x568 to 2 and skid tiers at +0x574 to 1. Fixed missing grip data previously defaulting to 1.2. 0x100cc63d–0x100cc65f latches rear skid. 0x100cca1d skips rear drive. 0x100ccb00–0x100ccc5b applies the grade limit. 0x100ccd20–0x100cce88 forces full rear handbrake and gates brake requests at 10⁻⁵ (previously 10⁻⁴). Clamp −0.3 × input × maximum × hub longitudinal speed to ±maximum. Lateral gain uses grip, with the current latch selecting the limit. 0x100cce88–0x100cced5 rescales [lateral and brake together](../crates/i82-sim/src/vehicle.rs#L1975) onto a circle without writing the latch. Drive acts in the first pass. The rear-only fixture starts with brake bits `[0, 0, c61b7543, c61b7543]`.
- **Roll and yaw.** 0x100645b0–0x100646f5 and 0x10064700–0x100648d4 check +0x2dc and controller byte +0x138 before flattening the vertical arm in each force pass. Removed the additional 70% spring-moment cap on player roll. The ramp seam now finishes at 11.760683 m/s. 0x10064190–0x10064367 gates the player stabilizer on all four slip latches and speed > 8.1. It blends toward −π × curved steer, saturates at 13.4 and keeps a correction only if it reduces error. The denominator at 0x1022d334 is 5.29999924, reproduced with the difference of the stored endpoints.

## Coverage and boundaries

[Four replay cases](../crates/i82-sim/src/mission/wave78.rs#L5412) cover carrier velocity, turret aim, extended contact, impulse direction, terrain following and expiry, both locks and launch phases, lost IDs, direct-victim exclusion, switch and gate state, prop HP, steering and handbrake. Three unit tests pin all six WDF fuse ticks, half-step snapping and terrain clearance, and the combined tire limit. Existing volley fixtures now schedule shots against chassis faces. The same impact order gives 1309.9302 or 1310.3234 splash instead of 1525.44 or 1524.4714. The CHIP shot waits for 33 m to clear the dip. The driver fixture fires in through the open side.

These limits remain relevant when comparing with a running retail game.

- Gun draws use a deterministic per-session stream seeded from 0x10274e50. The DLL's global interleaving with unrelated effects and x87 intermediate rounding are unverified. Cosmetic network shots and legacy serialized shots lack a full launch transform. The public projectile structure gained defaultable flight state.
- Collision still uses Open82 box, terrain, triangle and pedestrian approximations. The blast iterator at 0x10079b68–0x10079c94 checks actor +0x40. Structure membership in this list remains unconfirmed. The existing irregular-prop splash test uses nearest geometry. Generic effect 2/3 visuals share an event. Tower XZ uses the placement origin. Gate collision retains the discrete 40% leaf threshold with static ramps. Exact animated triangle contact, mid-clip reversal and switch rendering remain unverified. Gate and switch state and the gate-step signature changed within the simulation crate.
- Lock checks model occupied vehicles. Special mode PEDO / CTFB branches, NPC exceptions and target enumeration order require retail traces. The simulator uses non-player status as the controller proxy. It retains damaged/overturned steering guards, low-speed parking hold and the explicit solver's contact damping bound. Removing that bound caused oscillating slip and broke handling and mission replays. Exact force integration remains open.

## Verification

All Rust, formatting and replay work ran in disposable 48-CPU `i82-builder:latest` containers on `dave@192.168.1.252`. Rust 1.97.1, rustfmt 1.9.0, Node 18.20.4 and Chromium 156.0.8078.159. Edition 2024 formatting passed for 22 modified Rust files. All-target Clippy passed with warnings denied. **46/46 focused tests** passed, including **7/7 new tests**. The final suite passed **314/314** in 439.95 s on 24 test threads with zero ignored tests. Removed the remote workspace and all three private target directories and verified their absence.

The [Wave 108 selectors](PARITY_AUDIT_WAVE108.md) plus `wave109_` passed **58/58** in each native profile. Four new cases bring the WASM export count to 43. The separate instrumentation build with `--cfg test` produced 171 warnings. **18/18 ordered comparisons** passed across native test, native release, Node WASM and Chromium WASM. The two WASM logs were byte-identical. Removing only the 40 new MISSION and 9 new DAMAGE lines recovered the Wave 108 full log SHA-256 `10ca3d0afda5e452475968fdc1bee9303d46c50dabb44301cc7c87e1085b3a94`.

| Artifact | Records | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| DLL, local and builder | — | 4,042,752 | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| i82-sim file manifest, local and builder | 31 | 3,113 | `cd94f822e3e2eb91d192ba71c7ed01ea643b54d62ef67a9ecf577eea75ab555e` |
| Replay bundle | 201 | 7,783,970 | `97aa714a0fa76a985fbd7600972321df58130fbdeab872dd5489eda7eddb0ea3` |
| Instrumented WASM | 43 | 9,850,735 | `46ff73557d649af612a05d33c8e71cd2a7b97435979126fb8773112d9b9a476c` |
| Full WASM log | 220,363 | 57,265,373 | `ca3dba96e9eac9ea8a2f1fc0e21f0128ecddcc68f0b0aa82dc30efdb66b85c88` |
| Wave 109 only | 49 | 3,637 | `23874113a53c4ac6b875574a12bb8bb1e04b1c8bc6c133cb50b03145135cc0a3` |
| TRACE | 109,998 | 39,572,812 | `ea343c34e04fab3513cfed54ef9db26b014a1b4ee03ff9707b75394ababb63b4` |
| PAIR | 109,998 | 17,669,976 | `2c534a72c3b121c7f5c3fa243b0c3752d8d900fcb7c273c8654d802109d5cf8c` |
| MISSION | 142 | 9,090 | `f122639290cd6dc1ff9849c1ec91bc62ff40e9526c72de1b3d99e5dd32ae0992` |
| PAIR\|MISSION | 110,140 | 17,679,066 | `787b2e0293bda4694607effd6ffc18d31ac8c4ba416d9d4415f16a272687c9e5` |
| driver | 1 | 167 | `9449eb0aae4e007c719c4a967bf58ecf26f1fecb60921e533b3cedf94b1b5d74` |
| DAMAGE | 180 | 7,153 | `1670e209729c0543c9fa95543793f6d2a1503374d1d8b76ca638a4002eec5e48` |

## Reproduction

Run from the repository root. The first block only inspects local inputs. The second reuses the [Wave 100 capture and comparison script](PARITY_AUDIT_WAVE100.md) inside remote Docker. Only the disposable replay copy receives VFS capture and WASM exports.

```bash
dll=.game-data/re/i82sim.unpacked.dll
sha256sum "$dll"
find crates/i82-sim -type f -print0 | sort -z | xargs -0 sha256sum | sha256sum
for span in \
 1000d1dc-1000d229 10011570-10011650 1002e820-1002e940 10056900-10056aad \
 1005fb3d-1005fbe2 10064190-100648d5 10067e80-10067f78 10069880-10069b4c \
 10079110-10079566 10079aa0-1007a11b 10083a40-10083a84 10086bc0-10087877 \
 1009a4a0-1009a7af 100b0390-100b04de 100b2370-100b2547 100b48d0-100b5570 \
 100b5ba4-100b6afe 100cc63d-100cced6 100de4c0-100de530 100e7cf0-100e7e30 100fd44c-100fd68b \
 101038d0-10103c00 10104950-10104a09 1010e180-1010e300 1013b640-1013b6ae \
 1019e8b0-1019f0f1 1019f9b0-1019fdf0 101a0290-101a06c0 101ad080-101aea0e \
 101b0270-101b05d8 101bc3d0-101bda1c 101beafa-101bfd00 101c0da0-101c14c7 \
 101c3780-101c41b0 101c81a9-101c8257 101cc2f0-101cc340 1020ec70-1020ed60; do
  objdump -Mintel -d --start-address="0x${span%-*}" --stop-address="0x${span#*-}" "$dll"
done
python3 - <<'PY'
from pathlib import Path
import struct
dll = Path('.game-data/re/i82sim.unpacked.dll').read_bytes()
def read(va, fmt='I'):
    return struct.unpack_from('<' + fmt, dll, va - 0x10000000)[0]
for table in (0x102330f0, 0x10233038, 0x10232e78, 0x10234a60, 0x1022e2a0, 0x1022f578):
    print(hex(table), [(hex(slot), hex(read(table + slot))) for slot in (0x38, 0x88, 0x9c, 0xa4)])
for va in (0x1022d334, 0x1022d3e0, 0x1022f69c, 0x1022f6a0, 0x1022f6a4, 0x1022f6a8, 0x10234730):
    print(hex(va), hex(read(va)), read(va, 'f'))
print(read(0x10274c88, 'd'))
PY
```

```bash
set -eo pipefail
server=dave@192.168.1.252
dest=/tmp/i82-codex-work/w109a
wave109_container() {
 ssh -F /dev/null "$server" "docker run -i --rm --cpus=48 -w /work/w109a -v $dest:/work/w109a -v /tmp/i82-codex-target:/tmp/i82-codex-target -v /tmp/i82-build/.game-data:/work/.game-data:ro -v /tmp/i82-cargo-cache:/usr/local/cargo/registry -v /tmp/i82-sccache:/root/.cache/sccache -e CARGO_TARGET_DIR=/tmp/i82-codex-target/w109a -e RUSTC_WRAPPER=sccache i82-builder:latest bash -e"
}
ssh -F /dev/null "$server" "! compgen -G '/tmp/i82-codex-target/w109a*' && mkdir $dest"
rsync -a -e 'ssh -F /dev/null' Cargo.toml Cargo.lock crates "$server:$dest/"
wave109_container <<'BUILD'
ln -s ../.game-data .game-data
sha256sum .game-data/re/i82sim.unpacked.dll
rustc -V
rustup component add rustfmt
rustfmt --version
rustfmt --edition 2024 --check crates/i82-sim/src/{ai,lib,mission,vehicle,weapons,world,mission/wave{64,65,66,67,69,70,71,72,73,74,75,76,77,78},weapons/{flight,streams}}.rs
cargo clippy -p i82-sim --locked --all-targets -- -D warnings
cargo test -p i82-sim --locked -- wave109_ wave108_ wave23_ wave32_ wave46_ wave52_ wave61_ wave64_ wave65_ wave66_ wave97_driver --test-threads=24
cargo test -p i82-sim --locked -- --test-threads=24
find crates/i82-sim -type f -print0 | sort -z | xargs -0 sha256sum | sha256sum
BUILD
{
 echo "wave109_container <<'BUILD'"
 sed -n '/^export I82_TRACE_DRIVE=1 I82_TRACE_POST=1$/,$p' docs/PARITY_AUDIT_WAVE100.md | sed '/^\x60\x60\x60/,$d' | sed \
 -e 's/w100a/w109a/g' -e 's/wave100_container/wave109_container/g' \
 -e 's/wave100_result --nocapture/wave100_result wave101_restored wave102_match wave102_retail wave103_ wave104_ wave105_ wave106_ wave107_ wave108_ wave109_ --nocapture/g' \
 -e "s/'wave100_result'))/'wave100_result','wave101_restored','wave102_match','wave102_retail','wave103_','wave104_','wave105_','wave106_','wave107_','wave108_','wave109_'))/" \
 -e 's/cases.length!==11/cases.length!==43/' -e 's|cp /usr/bin/sccache .|rustc -V|' \
 -e 's/wave109_container rust:1.97-slim-bookworm/wave109_container/' \
 -e 's/slim-fresh/release/g' -e '/> release.log/s/cargo test/cargo test --release/' \
 -e 's/w109a-slim/w109a-final-release/' -e 's/wave109_container i82-builder:latest/wave109_container/' \
 -e 's/wave109_container --network=none design-harvester:chrome/wave109_container/' \
 -e '/^cat > replay.js/i apt-get update > apt.log 2>\&1 \&\& apt-get install -y --no-install-recommends nodejs chromium >>apt.log 2>\&1' \
 -e 's/google-chrome/chromium/g'
} | (export -f wave109_container; export server dest; bash -e)
wave109_container <<'BUILD'
wc -lc node.log chrome.log
sha256sum bundle sim.wasm node.log chrome.log
grep 'generated .* warnings' wasm.build
grep ' w109 ' node.log | sha256sum
grep -v ' w109 ' node.log | sha256sum
BUILD
wave109_container <<'BUILD'
cd /work
rm -rf /tmp/i82-codex-target/w109a{,-replay,-final-release}
find /work/w109a -mindepth 1 -delete
BUILD
ssh -F /dev/null "$server" "rmdir $dest && test ! -e $dest && ! compgen -G '/tmp/i82-codex-target/w109a*'"
```
