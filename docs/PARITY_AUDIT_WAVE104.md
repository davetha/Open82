# Wave 104A simulation audit

**Solo Scored pays USER once per object.** In multiplayer, the simulation DLL skips the reward reader and accepts replacement score records. Engine health scales torque after boost. Player brake damage scales the pedal before a second cutoff. The suspension health table triggers a cue. Neither the tire grip penalty nor automatic flats had a matching consumer.

Evidence comes from static disassembly of the supplied `.game-data/re/i82sim.unpacked.dll`, SHA-256 `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5`. Addresses are virtual. All measured runs below are Open82.

## Scored cash

| Path | DLL evidence | Before → after |
| --- | --- | --- |
| Object construction | Base +0x200 starts at zero at 0x1007e25f / 0x1007e75f. Vehicle 0x100565d6 → 0x100bd120 writes 100.0 at 0x100bd1a5. | No placement rewards → vehicle 100, driver 0, authored zero honored |
| MSA overrides | 0x1026faf0 / 0x1026fafc map Driver_Cash / Cash to 0x48 / 0x49. Switch 0x100da00d..0x100da031 selects 0x100daaa4 / 0x100daa8a. 0x100dad8e..0x100dae03 writes a PEDO returned by virtual +0xf0 and the chassis separately. −1 preserves defaults. | T17 ALEXUFOcar 500 + ALEXUFO 500 → 1,000 on the first kill, still 1,000 after a repeat |
| Attribution | 0x10042208..0x10042226 requires victim and attacker. 0x10042099..0x100420c8 reads victim plus distinct driver. 0x1007eec0..0x1007eefe clears each value immediately. | No award → both values spent even if an enemy did the killing. A null attacker leaves them intact. |
| Sign and recipient | 0x100420cb..0x1004212a uses victim +0x194 or fallback +0x198, negates neutral value, then zeros equal teams, including 0/0. 0x10042138..0x10042192 selects primary row +0x4c for local car, USER or USER's team. | Ally pays USER, friendly pays zero, neutral deducts. No debit to a victim balance. |
| Arithmetic | 0x100415d5..0x10041610 adds an f32 at row +0x30 only for mode 0, bounded below by −[0x1027046c] (10,000 at 0x100f00bd). 0x10043e4d truncates for ranking. | 1,000 − 200.375 + 0.75 displays 799 then 800. A large deduction floors at −10,000. |
| Multiplayer | 0x10042079..0x10042094 exits for nonzero settings byte [0x102edd18]+0x198. 0x1004152f..0x1004153b and 0x10041599..0x100415a5 update +0x34/+0x38. | Unchanged cash, including when an MP kill precedes the same solo control |

The sole direct call to 0x100415c0 is 0x10042192. No absolute pointer to 0x100415c0, 0x10042070, 0x100417b0 or 0x10043200 occurs in the image. I found no independent MP cash adder for pickups, damage, objectives or salvage. Other +0x30 writes at 0x10041649, 0x10041699 and 0x10041759 belong to other modes. The 12-byte replacement at 0x100417b0 takes source +4 at 0x10043808 (only mode 1 converts elapsed time at 0x100437ba) or packet +7 at 0x10047908 / 0x10047a72. Solo startup 0x100f2257..0x100f228f → 0x10043200..0x1004325c passes zero in the cash argument. This audit does not establish how an external peer produced an imported balance.

**Instant Action boundary.** 0x100f0582 initializes the settings byte to zero. The MSA Instant_Action keyword (0x1026f7c0) does not determine that byte in the kill path. The retail shell was not executed. [SimSession](../crates/i82-sim/src/lib.rs) treats a session with neither local peer ID nor remote vehicles as solo, including offline Instant Action. [SoloCash](../crates/i82-sim/src/modes.rs) keeps the fractional balance and spent chassis/driver values outside the public serialized rows. It uses authored teams when the arena clears FFA teams, tracks named driver rewards separately, and excludes the on-foot death alias for the parked car. USER keeps row 1 across vehicle changes. Standalone ModeRuntime has no object placements and retains its multiplayer behavior.

## Internal damage

Registration at 0x1005cb33..0x1005cbf5 and 0x1004dc6f..0x1004dd1f gives ENGINE, TRANSMIS, SUSPENSI and BRAKES five states apiece (initial health 4 at 0x1006d740..0x1006d74f). The state transfers at 0x1006639f..0x100665bc and 0x100670dd..0x100672fc carry four components. No fifth WHEEL health tier appeared. In [vehicle.rs](../crates/i82-sim/src/vehicle.rs) damage boundaries 0.125, 0.375, 0.625 and 0.875 descend from health 4 to 0. Tables below use that same order.

| Consumer | Before | After and evidence |
| --- | --- | --- |
| Power | Health before NO2, dead engine forced neutral and zero RPM | 0x100627bc..0x100628a9 → 0x1007cbb0. After NO2, multiply by **1, .85, .60, .20, 0** (0x1026d5d0, 0x1007d05d..0x1007d079), then apply gear gain at 0x1007d098. Health 0 gives zero drive while ignition stays on. |
| Gear and RPM | Gripped target capped at 6,500 | 0x1007cdb3..0x1007cfb8 preserves the grip versus skid/air split and smoothing. 0x1007d450..0x1007d47d has no such cap. 0x1007d745..0x1007d758 exits below 128,450,736 (0x1022ddb8), bypassing the 6,500 write at 0x1007d7c4. The 80 Hz full-pedal fixture yields 1,050 gripped, 1,247.5 skidding or airborne at every health. |
| Assist | Zero health retained powered handling | Health +0x64, disable +0x61 and ignition +0x68 gate 20% steering (0x1005fb80..0x1005fbdb), 0 versus 4 m/s changeover, .75 pedal assist factor (0x1005fe06..0x1005fe85, 0x100ff727..0x100ff7bf) and 0.1 × mass hold drag (0x1006473c..0x1006479b). |
| Restart | Immediate toggle | 0x1005fd6b → 0x1007d7e0..0x1007d8c0 tests rand % 4 < health. Success locks for 1 s, failure for 3 s. Ignore repeat toggles and hold gear/RPM through expiry (0x1007ccba..0x1007cd08). A driverless engine switches off at 0x1007cbcd..0x1007cc02. |
| Bunker | Constant yaw gain, idle RPM | 0x10050b3c..0x10050c23 → 0x1007d2c3..0x1007d361 holds RPM and blocks slew while starting, otherwise measures 1,050 + 5,000 × raw magnitude before capping slew by ENGINE. The port models yaw only. |
| Player service | Scaled maximum wheel torque, including handbrake | 0x1005fe90..0x1005fff2 requires pedal > .4 before and after multiplying by **1, .75, .5, .25, 0** (0x1026d618). Powered full pedal yields **1, .75, .5, 0, 0**. Unpowered yields **.75, .5625, 0, 0, 0**. AI writes signed controls directly at 0x100c19a8 / 0x100c2307. Rear handbrake overrides to 1 before torque clipping at 0x100ccd20..0x100ccde6. |
| Damage cues | No simulation events | Brake latch, speed > .2 and health < 4 select **0, 40, 60, 80, 100** (0x100624dd..0x10062533, 0x10065528, 0x1026c870). First wheel +0x804 absolute change in normalized stroke must exceed **.30, .15, .10, .05, .02** with health < 4 (0x100628c3, 0x10062bf3..0x10062c32, 0x100ccac0, 0x1026c880, 0x100654b4). Events only, no audio changes. |
| Grip and wheels | Up to 35% grip loss, automatic flat above .72 damage, ±.14 steering pull | Removed all three. 0x10067ed0..0x10067f10 uses π/4 × axis × max(.1, 1 − .0217 × absolute speed). Wheel +0x1d0 comes from water checks at 0x100cb455..0x100cb4ef and raises rolling drag at 0x100ccf6c..0x100ccf92. Explicit imported flat flags retain the port's extra drag for compatibility. |

0x100793a2..0x100794b2 quantizes internal HP in hundredths of a percent, then divides by 250. Each crossed bucket gets a 25% roll. The port now uses a wider intermediate before truncating. Landing damage > 3,000 with a bottomed wheel tests round-to-even((damage − 3,000) × .015) percent at 0x1006328d..0x100632f8. Named damage at 0x1006da9b also wraps past exhausted slots via 0x1006d920..0x1006d9ce. The port keeps deterministic damage hashes. Restart uses the CRT step at 0x1020ec40 seeded per vehicle, so global random draw order can differ. A remote JSON probe loaded a legacy vehicle and a legacy Scored mode, then round-tripped a 2.25 s ignition delay and RNG state 123.

## Oblique fixed wall and opposing leaves

[Eight mirrored cases](../crates/i82-sim/src/pedestrian.rs) start at 2,048 m with 550 mm radius, a fixed face normal (±.6, .8) at 570 mm and a 1,200 mm opening translating ±120 mm as it closes. A rear box at −690 mm has 50 mm half-depth. Signed separation on each fixed axis is affine over these linear chords, so the endpoints bound continuous clearance. Minimum distances are in mm across both signs.

| Final opening | Box | Fixed | Moving | Passes of 8 |
| ---: | --- | ---: | ---: | ---: |
| 1,120 | absent / present | 550.641 | 550.293 | 2 |
| 980 | absent | 550.122 | 489.868 | 2 |
| 980 | present | 550.610 | 489.868 | 3 |

The wider case clears every surface. At 980 mm the best possible moving clearance is 490 mm, leaving at least 60 mm overlap per side when centered. The box rejects tight certification and the padded retry stays within 0.132 mm of that optimum. No fixed penetration or exhaustion occurred. No solver change was needed.

## Verification

All Rust, WASM and replay work ran on dave@192.168.1.252 in `i82-builder:latest` with 48 CPUs and Rust 1.97.1. The ten changed source files matched between the checkout, full test workspace and replay inputs. Edition 2024 rustfmt, all-target Clippy with warnings denied, and 12 focused tests passed. The final full run passed **283 tests, 0 failed, 0 ignored** in 320.63 s with 24 test threads. The doc-test target had zero cases.

The old reverse stop fixtures now use health 2, the weakest service tier that passes the cutoff. All five tiers have separate pedal and handbrake tests. The T09 recordings pass unchanged after separating AI inputs. In T11, SSS7 shot USER on foot at tick 3,702 during the replacement walk. The fixture now excludes that attacker after ejection, preserving the original shot, boarding, distance and attack checks. SSS1 boarded at tick 3,813 after 31.7 m.

The [replay tests](../crates/i82-sim/src/mission/wave78.rs) add 12 MISSION and 35 DAMAGE rows. Native test and release each passed 26 cases. The two WASM engines ran 22 cases using the Wave 100 memory overlay (200 files, 7,783,370 bytes). The disposable test export build produced 171 warnings and 9,658,895 bytes of WASM, SHA-256 `e5188488709cea2beb4448563894c4cc3dcef654b8d69188a8967af9055313ca`.

**18/18 comparisons passed** on the frozen sources. Each native test stream matched native release, Node 18.20.4 WASM and Chromium 156.0.8078.159 WASM in order. The JS logs match in full at 220,189 lines and 57,256,291 bytes, SHA-256 `8f12bd4d4e959f3acd0c72ac5af3788c88ae6a5e936d9f7eb267b864c22ea74e`. Removing the new rows restores the [Wave 103](PARITY_AUDIT_WAVE103.md) MISSION and DAMAGE hashes. An earlier run spanned the bunker edit and differed only in the updated zero-health RPM and new starter row.

| Stream | Rows | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| TRACE | 109,998 | 39,572,812 | `ea343c34e04fab3513cfed54ef9db26b014a1b4ee03ff9707b75394ababb63b4` |
| PAIR | 109,998 | 17,669,976 | `2c534a72c3b121c7f5c3fa243b0c3752d8d900fcb7c273c8654d802109d5cf8c` |
| MISSION | 70 | 4,188 | `c7c183131835f154073ba7121cab02c66f458157c7b04de78951cefd89cce6da` |
| PAIR\|MISSION | 110,068 | 17,674,164 | `2fac4ada7264fc9d096594b9e1b2ff57cf44b16e3c393fabf8a454eae61667da` |
| driver | 1 | 167 | `9449eb0aae4e007c719c4a967bf58ecf26f1fecb60921e533b3cedf94b1b5d74` |
| DAMAGE | 78 | 2,973 | `b9189a25f7854b2842d76fce57aec677284ddb078151df67cb41146baeb5060c` |

## Reproduction

Run from the repository root in Bash. This adapts the [Wave 100 capture block](PARITY_AUDIT_WAVE100.md) for two native profiles and two WASM engines in the same image. Use a fresh remote directory.

```bash
set -eo pipefail
dll=.game-data/re/i82sim.unpacked.dll
sha256sum "$dll"
objdump -d -Mintel --no-show-raw-insn "$dll" | grep -E 'call +0x100(415c0|417b0|42070|43200|7eec0)'
for pair in 415c0-41840 42070-422ae 5fe06-5fff7 624dd-62c39 6473c-6479b 7cbb0-7d8f3 ccac0-ccf92 dad8e-dae09; do
  objdump -d -Mintel --start-address=0x100${pair%-*} --stop-address=0x100${pair#*-} "$dll"
done
python3 - "$dll" <<'PY'
import struct,sys
b=open(sys.argv[1],'rb').read()
for t in (0x48,0x49):
 i=b[0xdae87+t-0x41]
 print(hex(t),hex(struct.unpack_from('<I',b,0xdae5b+i*4)[0]))
for o,f in [(0x26d5d0,'5f'),(0x26d618,'5f'),(0x26c870,'5H'),(0x26c880,'5f'),(0x22ddac,'5f')]:
 print(hex(0x10000000+o),struct.unpack_from('<'+f,b,o))
PY
server=dave@192.168.1.252
dest=/tmp/i82-codex-work/w104a
wave104_container() {
 ssh -F /dev/null "$server" "docker run -i --rm --cpus=48 -w /work/w104a -v $dest:/work/w104a -v /tmp/i82-codex-target:/tmp/i82-codex-target -v /tmp/i82-build/.game-data:/work/.game-data:ro -v /tmp/i82-cargo-cache:/usr/local/cargo/registry -v /tmp/i82-sccache:/root/.cache/sccache -e CARGO_TARGET_DIR=/tmp/i82-codex-target/w104a -e RUSTC_WRAPPER=sccache i82-builder:latest bash -e"
}

ssh -F /dev/null "$server" "mkdir $dest"
rsync -a -e 'ssh -F /dev/null' Cargo.toml Cargo.lock crates "$server:$dest/"
wave104_container <<'BUILD'
ln -s ../.game-data .game-data
rustup component add rustfmt
rustfmt --edition 2024 --check crates/i82-sim/src/{lib,modes,pedestrian,vehicle,mission/wave{64,66,67,70,71,78}}.rs
cargo clippy -p i82-sim --locked --all-targets -- -D warnings
cargo test -p i82-sim --locked -- --test-threads=24
cargo test -p i82-sim --locked --lib -- wave67_t11_chip wave72_t09 wave73_t09 wave74_t09 wave72_t11 wave104_ --test-threads=12 --nocapture >stress.log
grep -E 'box crush|boarded at tick|test result' stress.log
BUILD
{
 echo "wave104_container <<'BUILD'"
 sed -n '/^export I82_TRACE_DRIVE=1 I82_TRACE_POST=1$/,$p' docs/PARITY_AUDIT_WAVE100.md | sed '/^\x60\x60\x60/,$d' | sed \
 -e 's/w100a/w104a/g' -e 's/wave100_container/wave104_container/g' \
 -e 's/wave100_result --nocapture/wave100_result wave101_restored wave102_match wave102_retail wave103_ wave104_ --nocapture/g' \
 -e "s/'wave100_result'))/'wave100_result','wave101_restored','wave102_match','wave102_retail','wave103_','wave104_'))/" \
 -e 's/cases.length!==11/cases.length!==22/' -e 's|cp /usr/bin/sccache .|rustc -V|' \
 -e 's/wave104_container rust:1.97-slim-bookworm/wave104_container/' \
 -e 's/slim-fresh/release/g' -e '/> release.log/s/cargo test/cargo test --release/' \
 -e 's/w104a-slim/w104a-final-release/' -e 's/wave104_container i82-builder:latest/wave104_container/' \
 -e 's/wave104_container --network=none design-harvester:chrome/wave104_container/' \
 -e '/^cat > replay.js/i apt-get update > apt.log 2>\&1 \&\& apt-get install -y --no-install-recommends nodejs chromium >>apt.log 2>\&1' \
 -e 's/google-chrome/chromium/g'
} | (export -f wave104_container; export server dest; bash -e)

wave104_container <<'BUILD'
cd /work
rm -rf /tmp/i82-codex-target/w104a{,-replay,-final-release}
find /work/w104a -mindepth 1 -delete
BUILD
ssh -F /dev/null "$server" "rmdir $dest && test ! -e $dest"
```
