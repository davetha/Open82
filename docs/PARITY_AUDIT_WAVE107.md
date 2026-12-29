# Wave 107A — Paint steering, Regen Areas, water and decoys

**Paint biases AI steering only. Regen Areas replace the multiplayer vehicle. Water changes tire resistance. Flares and chaff have different integrators.** Evidence is static disassembly of the unpacked retail image. Addresses below are VAs at image base 0x10000000. The four-runtime comparison measures Open82 determinism. It does not establish bit equality with a running retail game.

| Area | Before | After |
| --- | --- | --- |
| Paint Sprayer | The 8 s control timer had no consumer | Hold a signed steering offset while painted, bypassing ordinary axis smoothing. Local USER still gets the independent 512-unit windshield splat. |
| Regen Area | In-place repairs, including on remote pose receipt. On foot, cap HP at 100 | Local multiplayer activation, separate actor cues, timed spawn reservation, replacement with fresh equipment and the driver's own HP cap |
| Water | Water cleared a live burn. The pedestrian floated 1.1 m below the surface at 58% speed | Per-wheel wet test and drag, ongoing fire, ordinary pedestrian ground support and motion |
| Flare | Rear offset, 35% inherited velocity, gravity, floor bounce and 3 s life | Owner translation, full velocity plus world Y kick, sampled lifetime, fixed deceleration and wind |
| Chaff | Roof offset, first live step under gravity, instantaneous floor removal | Owner translation, world vertical launch, zero-lag update, delayed floor removal and strict elapsed-time expiry |

## Paint controller

- **Dispatch.** 0x10025cb0 / 0x10025d41 installs vtable 0x1022c658. Slot +0x14 at 0x1022c66c points to 0x10026cb0. ACTR +0x2dc receives the controller at 0x10049218–0x10049239 and 0x1004990c–0x1004992d. In CAR input 0x1005f6e0 the comparison with [0x102edd1c] at 0x1005f71c selects USER. Both local routes, +0x138 set at 0x1005f895 and direct input at 0x1005f8a6, bypass the virtual update. The other route calls +0x14 at 0x1005f8f1, then checks +0x138, driver +0x338 and wreck state before consuming the bank at 0x1005f900–0x1005f963. See also 0x1004ecaf. The transition check at 0x10026cb9–0x10026cd4 can disable the controller. The VHCL test at 0x10026cf4–0x10026d0d gates the paint read.
- **State.** 0x100260d4–0x1002610a sets up the +0x10c spring with 0.2 s response. 0x10026113–0x10026145 sets +0x110 to zero and +0x118 to +1 for a strictly positive signed 16-bit draw or −1 otherwise. Both 0x1013b640 and 0x1013b6b0 shift [0x10274e50] left 16 times, inserting old bit 30 XOR old bit 29 per shift. The former returns AX, the latter masks with 0x7fff at 0x1013b71f. Image seed 0xacdc3494 yields eac8, bb7a, 7eb3, 9b1d, 07a9.
- **Sample and hold.** The hit sets CAR +0x388 to 8 s through 0x1018cc7c → 0x100bf960. It counts down at 0x100bdf83. At 0x10026d26–0x10026d97 only a positive timer subtracts dt from +0x110. A strictly negative result replaces the clock with 0.4 and writes `sign * draw15 / 40000` to +0x114 (0x1022c630–0x1022c63c). Overshoot is discarded. Off-paint time leaves the held value and clock alone. At 80 Hz the first two samples are ticks 1 and 34.
- **Output.** 0x10026ced updates the spring via 0x10103910. 0x10026d9d–0x10026e09 adds the held offset to the **target** at [controller+0x10c]+4, clamps to [−1, 1] and writes bank +0x120 → +0x10 via setter +0xc. The normal path at 0x10026e0e–0x10026e3a uses the smoothed value. The wreck override at 0x10026e3d–0x10026ea0 and throttle channel +0xc at 0x10026f10–0x10026f4c are separate. There is no paint write to throttle, brakes or weapon buttons.

[Steering](../crates/i82-sim/src/vehicle.rs#L1256) runs after local AI planning, including host bots. The replay checks opposite signs, both clamps, exact-zero hold, paused clocks, unchanged buttons and USER bypass. With one host bot its target moves from 0 to −32435/40000.

## Regen Area

| Stage | Retail evidence and simulation behavior |
| --- | --- |
| Detection | The image names Regen_Object (0x1026f174 via 0x1009eff4) and Regen_Data (0x1026f168 via 0x1026f150). 0x1009f3f7–0x1009f5be substitutes radius 1 if +0x29c < 0.001 (double at 0x1022edc8). The Regen object must resolve frm-H_REGEN (0x1026f190 via 0x1009f467). 0x10105420 transforms the marker, 0x101d4210 sets sphere center +0x10 and radius +0x30. |
| Actor geometry | CAR at 0x10058ada–0x10058d68 starts the lower Y face at 0.5, applies chassis offsets and trims 0.06 on either side, 0.16 rear and 0.08 front. PEDO at 0x10092d90–0x10092fc4 calls 0x1010d080 with the identity from 0x100911e0, trims mesh X/Z by 0.1 per side and uses Y = 0.65…1.4. 0x101d7280 and 0x101d73e3–0x101d751e compute midpoint and half-diagonal. 0x101d7b9f transforms the center. Vtable 0x10234fd8 +0x20 → 0x101ea980 → 0x101d24e0–0x101d2583 accepts squared 3D distance ≤ squared sum of radii. |
| Eligibility | 0x101ea9ac dispatches +0x104 through 0x1022edd0 to 0x100a0620. 0x100a0629–0x100a0694 requires multiplayer ([0x102edd18]+0x198), clear wreck and pending bits (+0x19c masks 0x20000000 and 0x80000000) and zero remote field +0x16c. No speed threshold, missing-health check or dwell time. |
| Entry | 0x100a069d → 0x100a05a0 calls actor +0xfc and plays regen.wav at 0x100a060b (0x1026f184 via 0x1009f1e5). 0x100a06a9 → 0x100a0450 sends 0x2a49, with receive path 0x100a0590. 0x10080ee0 sets pending. |
| Outgoing car | Vtable 0x1022d4b0 +0xfc → 0x10067640 starts stage +0x754 at 1 and age +0x750 at 0. 0x100610a0–0x10061239 compares against 0, 0.4 and 0.8 (0x1022d258–0x1022d260). Remove collision via 0x101d4de0, play +0x758 via 0x101f00d0, then remove from scene via 0x100e8480. regencar.wav is at 0x1026cd54, referenced by 0x10056d04. At 80 Hz the latter two thresholds cross on ticks 33 and 65 after entry. |
| On foot | 0x1022e9c8 +0xfc → 0x1009c2e0 sets the outgoing PEDO wreck bit. 0x1009c3a6 / 0x1009c3bd / 0x1009c3ce remove collision, play +0x75c and remove the pedestrian immediately. regenped.wav is at 0x1026f08c via 0x10091c1c. 0x100303ca–0x100303f3 → 0x10034c30 → 0x10034d78 → 0x10035820 loads a vehicle and tests VHCL at 0x10035920–0x10035942. |
| Spawn | 0x1003035f–0x100304f2 starts with send count 0 and last time now − 1 (0x1022c850). 0x100312d0–0x10031399 starts from CRT rand (0x10048079 → 0x1020ec40) modulo count, advances via 0x10048230 and wraps via 0x100481d0. CTF matches team unless zero, other modes use neutral spawns. 0x100313a0–0x100315e3 blocks squared distance < 16 (0x1022c870). |
| Reservation | 0x100308c0–0x10030a01 requires elapsed **> 0.5 s** (0x1022c860), sends 0x3549 three times and rechecks before send three at 0x10030918. A conflict restarts selection via 0x100393c0–0x10039445. The next eligible pass calls 0x10034c30 at 0x100308ee. At 80 Hz with a free spawn, send on entry and ticks 41 and 82, replace on tick 123. |
| Replacement | 0x10034da3 → 0x10035cd0 consumes the reservation. 0x10034e3e / 0x10034ec9 create and position the car. 0x10034f0b–0x10034f19 passes zero speed to +0x14c → 0x10060ae0. At 0x10060b3d–0x10060c2f start at ground + 1 and project the heading onto the surface for normal Y > 1e−5 (0x1022d244 / 0x1022d2cc). 0x10060c51–0x10060d4d samples wheels via 0x100cc610. 0x10060ddb–0x10060f25 subtracts the minimum tire-base Y (0x100cbe70) minus support height +0x174 and applies the corrected pose via 0x10082100. |
| Driver | 0x10034fea invokes driver +0x100 → 0x1009ab90. 0x1009ac08–0x1009ac22 clears wreck and copies max +0xf4 to current +0xf8 before 0x10035003 sets state 0x20. |

There is **no periodic healing rate or repair order** in this path. [Reservation](../crates/i82-sim/src/lib.rs#L230) keeps the outgoing state inactive. [Replacement](../crates/i82-sim/src/vehicle.rs#L1447) restores armor, internal HP, ENGINE, TRANSMIS, BRAKES, SUSPENSI, tires, ammo and specials together. Fire, paint, oil, Karpoon attachments, boosts, turret offsets and cooldowns clear. The 137 HP fixture stays at 21 until boarding. Coverage includes all 26 retail placements in 15 arenas at 15, 35 and 60 mph, tangent contact, a blocked third send, two simultaneous host reservations, remote pose exclusion, flat ground and a banked deck.

## Water

- There are 39 direct image references to [0x102ee4c8], including stores at 0x100de278 and 0x100ea554. 0x100e4f30–0x100e4f4c sets tile bit 0x800 when **any** vertex is below the plane. 0x100cc382–0x100cc431 stores the uncompressed hub minus wheel radius along body up at +0x218, before the separate support probe at 0x100cc449–0x100cc4f3. 0x100cb45b clears +0x1d0. 0x100cb4c4–0x100cb4ef tests the bit and strict tire-base Y < plane. The +0x188 detail gate at 0x100cb50e–0x100cb6b8 controls wakes. It imposes no 0.01 m water threshold.
- Surface handling at 0x100cb9de and skid clearing at 0x100cc01c / 0x100cc0dd consume the wet state. 0x100ccf50–0x100cd006 substitutes 1 for resistance < 1e−5 (0x1023004c) and multiplies resistance × wheel +0x238 by 20 (0x10230054) when wet. Only supported tires apply this force. No deeper threshold, proportional buoyancy, stall, restart or HP loss surfaced in the CAR path. Driver and starter gates at 0x1007cbcd–0x1007cc02 and 0x1007ccba–0x1007cd08 are unchanged. The extinguish call at 0x10186f77–0x10186fb2 belongs to Fire-X. This corrects the water extinguish assumption in [Wave 59](PARITY_AUDIT_WAVE59.md).
- PEDO probes at 0x10093341, 0x100957a2, 0x10095a0f, 0x10096d1c and 0x100989a8 use 0x100de4c0 → 0x100e7d60. 0x10097258–0x10097261 reads surface friction +0x28. No separate swimming, wading penalty, drowning timer or support plane was found. [Pedestrian motion](../crates/i82-sim/src/pedestrian.rs#L733), route probes and dismounts now use the bed. The legacy swimming field clears on update.
- The replay compares 0.5 m and 40 m water against dry motion. It checks wet drag, burning, manual engine-off on exit, exact water-height equality, a 5 mm plane and 160 identical dry/submerged pedestrian steps through falling, running and jumping.

## Countermeasures

The WDF table at 0x1027a0f0 (0x101c4e6a) maps index 1 to gspchaf1.wdf (0x1027a134) and 2 to gspflar1.wdf (0x1027a124). Jump table 0x101c5d43 selects 0x101c57e5 and 0x101c59bf. Both use the owner's translation without a body offset. [Deployment](../crates/i82-sim/src/lib.rs#L1570) shares the [integrators](../crates/i82-sim/src/lib.rs#L165) with received decoys. Received velocities already contain the launch impulse.

| Effect | Evidence |
| --- | --- |
| Flare launch | 0x101c59d4–0x101c5af2 gets CAR world velocity through +0xb0 → 0x10080710 → 0x10101b50 (otherwise zero) and translation via 0x1010e6e0. Type 0x1c goes through 0x1018e4a0 → 0x1018e68b → 0x1018eaf0, position +0x44 and velocity +0x50. Table 0x10193fce selects 0x10191ffb, flags 0x041a3227. |
| Lifetime and acceleration | 0x10192008–0x1019203e samples `T = 5 + ((draw15 % 1000) − 500) × 0.002` (0x10232818, 0x10232840, 0x10232844), spanning 4 to 5.998 s. 0x10192089 adds 15 m/s to world Y. At 0x101920a1–0x10192159 fix `a = v × (−1 / T)`, then multiply a.y by 1.5 (0x1023286c, 0x10232850). 0x1019224a passes 150 to the field constructor 0x101ac390. 0x10195aab uses 2 × 75. |
| Flare update | 0x10193a07 copies T. 0x10193fb2 and 0x1018e412 reach 0x10194980. Subtract dt and expire strictly below zero (0x101949a7–0x101949cc). 0x10194b70–0x10194e4c advances position by old velocity × dt, velocity by a × dt, then position by a × ½dt². Bit 0x20 adds wind × dt at 0x1019510c–0x101951ae. Bit 0x40 is clear at the floor paths 0x101955cf / 0x1019563c. |
| Wind | 0x1018d213 clears the field. 0x100c9500 / 0x100c956b initialize heading to zero. 0x100c97cf–0x100c9916 skips the first weather pass. 0x100c9c8b–0x100c9d78 increments heading by dt × (draw15 % 1000 − 500) × 0.002 × 0.5 (0x1022ff58–0x1022ff60). 0x103a6c38 receives 1.5 × (sin θ, 0, cos θ). |
| Chaff launch | 0x101c580e–0x101c582a and 0x101a20d8 copy the owner transform. 0x101a20e8–0x101a2142 write world velocity (0, 38, 0) and initial acceleration (0, −9.8, 0). 0x101a20a9–0x101a20b6 set +0x180 = 10 and elapsed +0x184 = 0. 0x101a215f creates the +0x188 field via 0x101a27a0. |
| Zero lag | 0x101cb9e9–0x101cb9f5 passes zero to 0x101c4f70. 0x101c5869 still invokes +0x38 through 0x102332c8 → 0x101a2260. This zero-duration pass replaces −9.8 with −121.3 before the first live tick. |
| Chaff update | 0x101a2288–0x101a22bb expires only when elapsed > 10 s. Advance position first. Negative incoming vertical velocity can start the 59-particle visual burst at 0x101a2359–0x101a244e. A floor strictly above the new Y marks elapsed 10.1 for removal next pass at 0x101a2453–0x101a249e (0x102332ac). 0x101a24a4–0x101a254d updates velocity from stored acceleration and computes next a.y = −7.3 − 3 × new v.y (0x102332b0 / 0x102332b4). 0x101a259a updates the field. |

The tilted, moving launch fixture samples T = 4.452 s. It records 356 surviving flare updates and 800 chaff updates. Separate cases exercise expiry at equality, floor contact and wind without velocity drift.

## Boundaries

- The effects stream reproduces the register and shares controller, flare and weather draws in session order. Controller signs initialize in roster order on first update. Other retail consumers, including graphical effects, are not replayed. Handgun and starter streams remain independent. The normal AI planner, script transition behavior, and x87 rounding across the whole engine remain outside this audit.
- Open82 maps multiplayer to a local peer ID. It reuses the vehicle ID, current loadout and first local slot for pedestrian replacement. It models the reservation clock with simulation milliseconds, uses a dedicated CRT stream seeded at 1 and reserves local host destinations. This does not reproduce packet arbitration, real latency, retail object allocation, or nonzero chaff lag at 0x101cd6ce–0x101cd6ee. No wire changes were made.
- The pedestrian trigger uses the transformed taurus mesh. Missing geometry falls back to center Y 1.025 and radius 0.5. The client-only position query retains its proxy. Renderer fades, particle bursts, optional sound asset availability, and exact custom driver meshes were not verified. Water conclusions cover wheeled CAR and PEDO. Existing special aircraft and imported blown-tire policies remain separate.

## Verification

All Rust work ran in disposable `i82-builder:latest` Docker containers on `dave@192.168.1.252` with `--cpus=48`. Rust 1.97.1, rustfmt 1.9.0, Node 18.20.4 and Chromium 156.0.8078.159. Edition 2024 formatting and all-target Clippy with warnings denied passed. The focused suite passed **25/25**. The full suite passed **300/300** with 24 test threads in 316.58 s, with zero failures or ignored tests. The disposable workspace and all three private target directories were removed and their absence verified.

[Four new replay cases](../crates/i82-sim/src/mission/wave78.rs#L4566) extend Wave 106. Both native profiles passed 44 selected tests. Each WASM runtime executed 35 exports. The nine additional native selections include unit tests outside the exported modules. All **18/18** ordered stream comparisons passed. Node and Chromium produced byte-identical complete logs. Removing the 21 new MISSION and 19 new DAMAGE rows reproduces both Wave 106 hashes. The disposable WASM export build emitted 168 warnings with `--cfg test`.

| Artifact or ordered stream | Rows or entries | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| .game-data/re/i82sim.unpacked.dll | — | 4,042,752 | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| i82-sim file hash manifest, local and remote | 29 | 2,906 | `c85acddda218e19c513a19837e5f529aa990c4fe10d8d4b3ebfd332024f7917e` |
| Replay asset bundle | 200 | 7,783,370 | `a7f51b508c544553fdc47fd966901a06695a515cf4c97986b7aeb0f5c8fd32d2` |
| Instrumented WASM | 35 | 9,770,654 | `679442e5575ad2c3c738ab3019d4f086acb8772a951f11ba0b9546b5c5e89f86` |
| Node / Chromium full output | 220,281 | 57,259,983 | `1d46c81233890ea60f96494be43ac9a801f763f106f0f72fb68f7a29664292a0` |
| TRACE | 109,998 | 39,572,812 | `ea343c34e04fab3513cfed54ef9db26b014a1b4ee03ff9707b75394ababb63b4` |
| PAIR | 109,998 | 17,669,976 | `2c534a72c3b121c7f5c3fa243b0c3752d8d900fcb7c273c8654d802109d5cf8c` |
| MISSION | 98 | 5,429 | `8d52c5ecd254e9ab11c8b3694c9e60a6c81825cbebc80455d59a88666ab3f2a7` |
| PAIR\|MISSION | 110,096 | 17,675,405 | `2dc1c10254d15cd42606fee7715bdde890cc161b240774d8c7916272d7a6ef9f` |
| driver | 1 | 167 | `9449eb0aae4e007c719c4a967bf58ecf26f1fecb60921e533b3cedf94b1b5d74` |
| DAMAGE | 142 | 5,424 | `70aa6f5dd43a0268fe819324f0c1aa95282638b720107d07d5e72f2f6d444e42` |

## Reproduction

Inspect the flat image locally. The Python offsets below are relative to the image base.

```bash
dll=.game-data/re/i82sim.unpacked.dll
sha256sum "$dll"
for span in 10025cb0-10026146 10026cb0-10026f4d 1003035f-100304f8 100308c0-10030a05 100312d0-100315e9 10034c30-10035127 10035820-10035d00 100393c0-10039446 10048050-1004829f 10049218-10049240 1004990c-10049930 1004ec90-1004ecc0 10056d04-10056d30 10058ada-10058d69 1005f6e0-1005f980 10060ae0-10061240 10067640-100676f0 1007cbcd-1007cd09 10080710-10080750 10080ee0-10080f40 100911e0-10091261 10091c1c-10091c50 10092d90-10093350 100957a2-10095a30 10096d1c-10097270 100989a8-100989c0 1009ab90-1009ac30 1009c2e0-1009c3da 1009eff4-1009f5bf 100a0450-100a06b4 100bdf83-100bdfb2 100bf960-100bf980 100c9500-100c9d88 100cb439-100cb9fc 100cbe70-100cbeaf 100cc005-100cc100 100cc382-100cc690 100ccf50-100cd063 100de270-100de290 100de4c0-100de510 100e4f30-100e4f50 100e7d60-100e7e18 100ea554-100ea566 10101b50-10101ba0 1010d080-1010d120 1013b640-1013b728 10186f77-10186fb3 1018cc7c-1018cc90 1018d213-1018d248 1018e412-1018eb70 10191ffb-10192270 10193a07-10193fe0 10194980-10195650 10195aab-10195afa 101a1f80-101a25b0 101c4e6a-101c4e90 101c57e5-101c5b00 101cb9e0-101cba10 101cd6ce-101cd6f0 101d24e0-101d2584 101d4210-101d4290 101d7280-101d7520 101d7b9f-101d7bf0 101ea980-101ea9c0 1020ec40-1020ec70; do
  objdump -d -Mintel --start-address=0x${span%-*} --stop-address=0x${span#*-} "$dll"
done
python3 - <<'PY'
import re, struct
b = open('.game-data/re/i82sim.unpacked.dll','rb').read()
a = struct.pack('<I', 0x102ee4c8)
print(b.count(a), [hex(0x10000000+m.start()) for m in re.finditer(re.escape(a), b)])
for offset, fmt in [(0x274e50,'I'),(0x22c630,'4f'),(0x22c850,'d'),(0x22c860,'d'),(0x22c870,'f'),(0x22d258,'3f'),(0x22edc8,'d'),(0x22ff58,'3f'),(0x23004c,'3f'),(0x232818,'f'),(0x232840,'2f'),(0x232850,'f'),(0x23286c,'f'),(0x2332ac,'3f')]:
    print(hex(offset), struct.unpack_from('<'+fmt,b,offset))
PY
```

From the checkout root, use the [Wave 106](PARITY_AUDIT_WAVE106.md) builder pattern and extend the [Wave 100](PARITY_AUDIT_WAVE100.md) capture harness. Only the disposable replay copy receives test exports.

```bash
set -eo pipefail
server=dave@192.168.1.252
dest=/tmp/i82-codex-work/w107a
wave107_container() {
 ssh -F /dev/null "$server" "docker run -i --rm --cpus=48 -w /work/w107a -v $dest:/work/w107a -v /tmp/i82-codex-target:/tmp/i82-codex-target -v /tmp/i82-build/.game-data:/work/.game-data:ro -v /tmp/i82-cargo-cache:/usr/local/cargo/registry -v /tmp/i82-sccache:/root/.cache/sccache -e CARGO_TARGET_DIR=/tmp/i82-codex-target/w107a -e RUSTC_WRAPPER=sccache i82-builder:latest bash -e"
}
ssh -F /dev/null "$server" "! compgen -G '/tmp/i82-codex-target/w107a*' && mkdir $dest"
rsync -a -e 'ssh -F /dev/null' Cargo.toml Cargo.lock crates "$server:$dest/"
wave107_container <<'BUILD'
ln -s ../.game-data .game-data
rustc -V
rustup component add rustfmt
rustfmt --edition 2024 --check crates/i82-sim/src/{ai,lib,modes,pedestrian,vehicle,weapons,world,mission/wave78}.rs
cargo clippy -p i82-sim --locked --all-targets -- -D warnings
cargo test -p i82-sim --locked -- regen wave107_ water wave52_ --test-threads=24
cargo test -p i82-sim --locked -- --test-threads=24
find crates/i82-sim -type f -print0 | sort -z | xargs -0 sha256sum | sha256sum
BUILD
{
 echo "wave107_container <<'BUILD'"
 sed -n '/^export I82_TRACE_DRIVE=1 I82_TRACE_POST=1$/,$p' docs/PARITY_AUDIT_WAVE100.md | sed '/^\x60\x60\x60/,$d' | sed \
 -e 's/w100a/w107a/g' -e 's/wave100_container/wave107_container/g' \
 -e 's/wave100_result --nocapture/wave100_result wave101_restored wave102_match wave102_retail wave103_ wave104_ wave105_ wave106_ wave107_ --nocapture/g' \
 -e "s/'wave100_result'))/'wave100_result','wave101_restored','wave102_match','wave102_retail','wave103_','wave104_','wave105_','wave106_','wave107_'))/" \
 -e 's/cases.length!==11/cases.length!==35/' -e 's|cp /usr/bin/sccache .|rustc -V|' \
 -e 's/wave107_container rust:1.97-slim-bookworm/wave107_container/' \
 -e 's/slim-fresh/release/g' -e '/> release.log/s/cargo test/cargo test --release/' \
 -e 's/w107a-slim/w107a-final-release/' -e 's/wave107_container i82-builder:latest/wave107_container/' \
 -e 's/wave107_container --network=none design-harvester:chrome/wave107_container/' \
 -e '/^cat > replay.js/i apt-get update > apt.log 2>\&1 \&\& apt-get install -y --no-install-recommends nodejs chromium >>apt.log 2>\&1' \
 -e 's/google-chrome/chromium/g'
} | (export -f wave107_container; export server dest; bash -e)
wave107_container <<'BUILD'
wc -lc node.log chrome.log
sha256sum bundle sim.wasm node.log chrome.log
grep 'generated .* warnings' wasm.build
for stream in MISSION DAMAGE; do
  grep -E "^$stream " node.log | grep -v ' w107 ' | sha256sum
done
BUILD
wave107_container <<'BUILD'
cd /work
rm -rf /tmp/i82-codex-target/w107a{,-replay,-final-release}
find /work/w107a -mindepth 1 -delete
BUILD
ssh -F /dev/null "$server" "rmdir $dest && test ! -e $dest && ! compgen -G '/tmp/i82-codex-target/w107a*'"
```
