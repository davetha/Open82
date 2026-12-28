# Wave 105A — damage, specials and pedestrian interactions

The vehicle damage routine has **one armor pool**. The direction of an incoming shot changes contact geometry and impulse, but never selects an armor face. IR missiles can damage the same vehicle twice. The other three explosive contact handlers below explicitly exclude their direct victim.

Evidence comes from local `.game-data/re/i82sim.unpacked.dll`, SHA-256 `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5`. Addresses are image VAs. The regression tests compare Open82 runtimes. They do not run the retail executable.

## Damage order

| Path | Before | Evidence and result |
| --- | --- | --- |
| VHCL | One pool, retained | 0x10079219..0x1007927a gates difficulty. 0x10079348 calls 0x1006dae0 for +0x1c8. Amount ≤ armor takes 0x1007936c → 0x1006dab0 only. Larger hits spend armor and pass the excess to internal +0x1cc and the bucket logic at 0x10079376..0x100794b2. The six axis probes each spend 100 armor before the next point reaches internal. |
| Contact | Single splash loop, forced full damage and push on the direct victim | Mortar 0x101b788e/7893/78ba, rocket 0x101c4132/4137/415b and radar 0x101c39c2/39c7/39eb dispatch contact first, then exclude the victim. IR 0x101b04b2/04b7/04d6 passes NULL. At 5 m in a 10 m, 1,000-point blast the IR victim takes 1,000 then 750. Only the radial hit pushes. |
| Radius and center | Minimum 6 m, raised vehicle sample, generic 110-point pedestrian splash | 0x10083a5b..0x10083a83 uses damage × .0025. 0x10079bee..0x10079c8f skips the excluded actor and compares 3D actor distance squared with radius squared. 0x10079dc1..0x10079dd3 gives (r² − d²)/r². Two script-controlled actors multiply radial damage by .4 at 0x10079af9 and 0x10079e1e..0x10079e77. Wrecks use 2,500 at 7.5 m (0x1006846f..0x10068489). An internal list keyed by explosion event index preserves source and damage for on-foot USER without changing serialized explosion fields. |
| L.A.R.S. | Flat 2.5% shoulder and clamped tail | 0x1018ad2c..0x1018ad58 selects radius 64 and the alternate curve. With e = r/8, 0x10079d25..0x10079dbc gives 1 below e, 1 − .975(d − e)/e below 2e, then .025(1 − (d − 3e)/(3e)) through r inclusive. A 12,000-point probe at 16, 24, 48, 60 and 64 m gives 400, 300, 0, −150 and −200. 0x1006dac0 subtracts signed damage, so the last two increase armor. Only the local radial L.A.R.S. path allows that result. |
| Impulse | Tuned scalar, no spin, fixed pedestrian push | 0x10079e8d..0x10079f56 uses the unscaled falloff product capped at 15,000 along normalized actor − origin + 1.3Y. VHCL +0x184 → 0x10069880..0x10069b4b adds 2F/m, doubles Z and applies up × F weighted by incidence cosine and 2/m. PEDO 0x10079fb5..0x1007a0b9 adds direction × min(raw + 5,000, 15,000)/600 + 2Y. 0x10095b40..0x10095bbc raises the body .2 m. |

## Shields and specials

| Path | Before | Evidence and result |
| --- | --- | --- |
| Passive equipment | Repeated sound events and zero-point hits | Equipped mask +0x378 at 0x1005d112..0x1005d264 and 0x101cb230. No charge decrement in these branches. 0x101cb0d4..0x101cb113 restarts the cue only when the prior timer ≤ 2 s and always sets 2.5 s. 0x101cb343..0x101cb366 counts down. Blocked contacts skip damage and status. |
| Thermal, radar, Reflect-o, flame | Guidance and reflection retained, flame also splashed | Heat 0x04 and radar 0x08 drop the matching seeker (0x100bf5bc, 0x100bf51c, 0x101ad54c..0x101ad571). They offer no physical impact protection. MaGMA overrides tracking at 0x100bf830 within its 300 m field (0x101b5d8b). Reflect-o 0x40 skips laser and L.A.R.S. at 0x101b3931..0x101b397e and 0x10079cca..0x10079d10. Flame shield 0x01 skips contact and ignition at 0x10185ae2..0x10185bea and blocks patch ignition at 0x10061897. Flame contact has no radial pass. |
| Karpoons | HaVIK 4.5 s, MaGMA 15 s, possible WDF damage | Air freshener 0x10 blocks CHIP (0x101a3c13), surge 0x20 blocks HaVIK (0x101af303). MaGMA bypasses surge (0x101b5c40). These callbacks attach effects without ordinary contact damage. HaVIK and MaGMA share the 8 s limit at 0x101b092a and expire when elapsed exceeds it at 0x101b0bf6..0x101b0c29. HaVIK stops a running engine through 0x100bf6ab → 0x1007d7e0, subject to the ignition delay. On release 0x1005f550..0x1005f5a3 attempts a restart only with controller +0x138 set and no remaining attachment. |
| Fire-X, nitrous, SuCCLeR | Fire-X cleared at zero | 0x10186cd0 starts .5 s. 0x10186f77..0x10186fb2 calls 0x10079a30 only below zero to clear type 4, without immunity. The strict countdown represents exact zero as a pending positive minimum. Existing 2.5 s special lockout (0x101c4fed..0x101c5009), additive 5 s NO2 (0x101c5cd5 → 0x1007d900) and body up × 14 plus signed forward × .25 (0x101c54e8..0x101c5645) retained. |
| Decoys | Existing paired fields | Flare and chaff register 150 m fields at 0x1019224a and 0x101a215f. 0x101ac4f1 and 0x101a2901 discriminate IR and radar. Chaff launches at world +38Y (0x101a20ef). No separate EMP or generic Decoy item was identified in the weapon names at 0x10275ea0..0x10276a48. |
| Paint Sprayer | 10 Hz, 22 m/s + quarter carrier velocity, 5.5 m splash | 0x101bb493 names Paint_Sprayer. 0x101bb874..0x101bb8d6 scales the emitter axis by 8 and adds the entire carrier velocity. 0x101bb955 drains 40 units/s and 0x101bb9b2..0x101bb9f6 emits type 0x1b every .05 s. A 14 s tank gives 280 emissions. The simulation uses the rear axis, contact only and zero damage. |

## Pedestrians and vehicle events

| Path | Before | Evidence and result |
| --- | --- | --- |
| Boarding | Horizontal door-facing and vertical cutoff | Player 0x100951f2 passes flag 0. 0x1009dda9..0x1009ddfb gates speed ≤ 5 m/s and horizontal range ≤ 10 m. 0x100821c0 and 0x10102140 use 3D speed. Either mirrored door needs dx² + (.1dy)² + dz² < 1.8² and forward dot normalized chassis direction > .3 (0x1009e01b..0x1009e0cb, 0x1009e1d4..0x1009e2a2). Script 0x1001179d..0x100117af requires 3D range < 4.5 m and passes flag 1, inside the 5.5 m bypass at 0x1009ded0. |
| Push and exit | Instant righting, exit below 9 or when inverted, extra longitudinal probes | Only up.y < 0 pushes (0x1009e0d0, 0x1009e2aa). 0x1009dbf0..0x1009dcfc replaces velocity with signed side × 2 − up × 4.5 and angular Z with signed 3. The transform stays intact. +0x758 plays ppushcar.wav at 0x1009dd0c (registered 0x10091bd9). Player exit requires speed < 10 at 0x10060767..0x1006078a and tests two doors (0x10069b93, 0x10069bad). |
| Ramming | Speed > 6.5, speed × 4.5 damage, fixed kick | PEDO +0x21 and 100 kg at 0x10093148 and 0x100932c9. 0x101cffa1..0x101d0007 gives v = min(60, J(1/m₁ + 1/m₂)), damage 5v max(0,v − 20). 0x101d010c..0x101d0216 suppresses damage for car speed < 1 and gives the car zero share. Front bumper above .832 triples the pedestrian share at 0x101d037c. Raw damage bypasses difficulty (0x101d142d, 0x101d1b43) and rounds ties to even at 0x10079567. Centered contacts at 10, 15 and 50 m/s give 0, 480 and 12,000. |
| Ram cue | Tied to the old damage test | 0x101cffcc jumps to 0x101d0698 even below the damage threshold. The effective speed must exceed 5. With a vehicle first, 0x101d06d6..0x101d0735 selects the other actor's +0x1f4 table. 0x101d0780 → 0x101f8130 resolves Collision (0x1026ea00) in EntAudio.def (0x100ce12c, [Wave 7](PARITY_AUDIT_WAVE7.md) pedestrian entry phitvehi.wav). 0x101d080e plays the result. A bumper hit instead uses structo.wav at 0x101d07b9..0x101d07d3. The existing PedestrianRammed event now observes the > 5 gate. It carries neither volume nor the bumper override. |
| Damage sounds | VehicleStepEvents only | [Wave 104](PARITY_AUDIT_WAVE104.md) traced brake levels 0/40/60/80/100 to 0x1026c870 and suspension thresholds to 0x1026c880. [SimSession::step](../crates/i82-sim/src/lib.rs#L3228) emits BrakeDamageCue with vehicle ID and nonzero percentage, then SuspensionClunk with vehicle ID. The [enum](../crates/i82-sim/src/weapons.rs#L653) appends both variants. Existing fields and discriminant order are preserved. The client has wildcard arms. Audio required separate exhaustive match handling outside this wave. |

**Limits.** The car contact point uses an oriented chassis box, a pedestrian sphere and the port's restitution. It does not reproduce the full retail contact manifold. Grounded walkers overlapping chassis below 1 m/s skip the ram response to avoid false recoil at spawn, including the T11 CHIP dismount. Airborne walkers still recoil without damage. The player push sign uses the pedestrian's side. Dismount retains the port's ground, deck, headroom and wall checks, yaw and spawn velocity. Retail also probes a rise/path threshold of .8 and a ray raised .25 m at 0x100bf0f2..0x100bf1ef. The exit caller goes through 0x100be7e0 and 0x100990e0 (0x10069be6, 0x10069c18). Those calls alone do not establish a carried velocity. Forced exits, NPC pedestrian contacts, overlap counts for simultaneous Karpoons, the exact CHIP ejection delay, and paint blindness duration remain unverified. Scenery explosions without source metadata keep the 110-point pedestrian fallback.

## Verification

[Four new cases](../crates/i82-sim/src/mission/wave78.rs#L3835) exercise session events, damage order, protection and specials, and pedestrian interactions. The T17 controls use enough on-foot HP to observe the wreck before respawn. Tire carjack fixtures start 1 m inside the map so the real door points remain in bounds.

Remote `i82-builder:latest` with 48 CPUs and Rust 1.97.1 passed edition 2024 rustfmt on all 12 changed Rust files and all-target Clippy with warnings denied. The 11 focused cases passed. The final 24-thread run passed **287 tests, 0 failed, 0 ignored** in 254.03 s. There were no doc tests. The source checksum comparison found no differences between the local simulation crate and the test workspace.

**18/18 ordered comparisons passed.** Native test and release each passed 30 selected cases. Node 18.20.4 and Chromium 156.0.8078.159 each ran 26 WASM exports. The 200-file memory overlay contains 7,783,370 bytes. The disposable test-export build emitted 171 warnings and produced 9,692,450 bytes of WASM (SHA-256 `335424793cc60f25cc637fc58f2f642644ceba8db4188411f02e9b0d279f232b`). Filtering the two new MISSION and 27 new DAMAGE rows restores both Wave 104 stream hashes. Both complete JS logs are byte-identical at 220,218 rows and 57,257,194 bytes (SHA-256 `2f7239deca934868de2b39c4e346138e1544f6052770c4fa49d6d3ad6b1481ff`).

| Native test vs native release, Node and Chromium | Rows | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| TRACE | 109,998 | 39,572,812 | `ea343c34e04fab3513cfed54ef9db26b014a1b4ee03ff9707b75394ababb63b4` |
| PAIR | 109,998 | 17,669,976 | `2c534a72c3b121c7f5c3fa243b0c3752d8d900fcb7c273c8654d802109d5cf8c` |
| MISSION | 72 | 4,241 | `36aebb971b4108d4a13d9ed77ff6c3eb6dafacdde99d1fc696c1dacac07ca685` |
| PAIR\|MISSION | 110,070 | 17,674,217 | `2f4a28d25094abe5841e5152326a823ea229d965fddf2a10f8cce1e9fd1a94a4` |
| driver | 1 | 167 | `9449eb0aae4e007c719c4a967bf58ecf26f1fecb60921e533b3cedf94b1b5d74` |
| DAMAGE | 105 | 3,823 | `0f8a87ae5613e1a9b257627924162f9c598ccc391ee5c1ca0f4c994f38c3ad82` |

### Reproduce

Run the read-only disassembly from the checkout root. The intervals include the data users and virtual dispatch sites. Check the constants in the flat unpacked image separately.

```bash
dll=.game-data/re/i82sim.unpacked.dll
sha256sum "$dll"
for span in 10079000-1007b000 10069880-10069be0 1009dbf0-1009e2e0 10185000-1018b500 101b06f0-101b0cda 101bb490-101bbb70 101cb0c0-101cb370 101ce000-101d2000; do
  objdump -d -Mintel --start-address=0x${span%-*} --stop-address=0x${span#*-} "$dll"
done
python3 -c 'import struct,sys; b=open(sys.argv[1],"rb").read(); print(struct.unpack_from("<6f",b,0x22dadc),struct.unpack_from("<6f",b,0x2345a0))' "$dll"
```

Use a fresh disposable path. The replay command reuses the [Wave 100 harness](PARITY_AUDIT_WAVE100.md) with an expanded selector, two native profiles and both JS runtimes inside the same builder image. The temporary capture and WASM export edits apply only to a copy under `replay/`.

```bash
set -eo pipefail
server=dave@192.168.1.252
dest=/tmp/i82-codex-work/w105a
wave105_container() {
 ssh -F /dev/null "$server" "docker run -i --rm --cpus=48 -w /work/w105a -v $dest:/work/w105a -v /tmp/i82-codex-target:/tmp/i82-codex-target -v /tmp/i82-build/.game-data:/work/.game-data:ro -v /tmp/i82-cargo-cache:/usr/local/cargo/registry -v /tmp/i82-sccache:/root/.cache/sccache -e CARGO_TARGET_DIR=/tmp/i82-codex-target/w105a -e RUSTC_WRAPPER=sccache i82-builder:latest bash -e"
}
ssh -F /dev/null "$server" "mkdir $dest"
rsync -a -e 'ssh -F /dev/null' Cargo.toml Cargo.lock crates "$server:$dest/"
wave105_container <<'BUILD'
ln -s ../.game-data .game-data
rustup component add rustfmt
rustfmt --edition 2024 --check crates/i82-sim/src/{lib,mission,pedestrian,vehicle,weapons,mission/wave{65,73,75,76,77,78,79}}.rs
cargo clippy -p i82-sim --locked --all-targets -- -D warnings
cargo test -p i82-sim --locked -- --test-threads=24
BUILD
{
 echo "wave105_container <<'BUILD'"
 sed -n '/^export I82_TRACE_DRIVE=1 I82_TRACE_POST=1$/,$p' docs/PARITY_AUDIT_WAVE100.md | sed '/^\x60\x60\x60/,$d' | sed \
 -e 's/w100a/w105a/g' -e 's/wave100_container/wave105_container/g' \
 -e 's/wave100_result --nocapture/wave100_result wave101_restored wave102_match wave102_retail wave103_ wave104_ wave105_ --nocapture/g' \
 -e "s/'wave100_result'))/'wave100_result','wave101_restored','wave102_match','wave102_retail','wave103_','wave104_','wave105_'))/" \
 -e 's/cases.length!==11/cases.length!==26/' -e 's|cp /usr/bin/sccache .|rustc -V|' \
 -e 's/wave105_container rust:1.97-slim-bookworm/wave105_container/' \
 -e 's/slim-fresh/release/g' -e '/> release.log/s/cargo test/cargo test --release/' \
 -e 's/w105a-slim/w105a-final-release/' -e 's/wave105_container i82-builder:latest/wave105_container/' \
 -e 's/wave105_container --network=none design-harvester:chrome/wave105_container/' \
 -e '/^cat > replay.js/i apt-get update > apt.log 2>\&1 \&\& apt-get install -y --no-install-recommends nodejs chromium >>apt.log 2>\&1' \
 -e 's/google-chrome/chromium/g'
} | (export -f wave105_container; export server dest; bash -e)
wave105_container <<'BUILD'
cd /work
rm -rf /tmp/i82-codex-target/w105a{,-replay,-final-release}
find /work/w105a -mindepth 1 -delete
BUILD
ssh -F /dev/null "$server" "rmdir $dest && test ! -e $dest"
```
