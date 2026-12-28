# Wave 106A — Karpoons, paint, dismounts and contact weapons

**CHIP makes one forced-exit attempt per attachment after 2.5 s. Paint lasts 8 s in the controller and 10 s on the local windshield.** A wreck or a successful .45 headshot kills the seated driver. Only the gas path here sends a living driver through a door.

Evidence comes from the flat unpacked `.game-data/re/i82sim.unpacked.dll`, SHA-256 `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5`. All addresses are image VAs. The replay checks compare Open82 builds. They do not run the retail executable.

## Karpoon overlap

The 100-byte launch records and their registrations identify three weapons. The image has Acid_Shielding at 0x1026ce0c, pfx_acid.tga at 0x10279944 and Fire_Dropper at 0x10276030. I found no Acid_Karpoon or Fire_Karpoon launcher, attachment counter or separate stacking rule.

| Record and WDF | Registration → constructor | Attach / release calls | CAR counter and handlers |
| --- | --- | --- | --- |
| HaVIK_Launcher 0x10275ea0 ghakarpo | 0x101be843 → 0x101bffaa → 0x101a2e80 | 0x101af400 / 0x101af57c | +0x37c at 0x100bf640 / 0x1005f550 → 0x100bf730 |
| MaGMA_Launcher 0x10275f04 gmakarpo | 0x101be8a3 → 0x101c0149 → 0x101aef70 | 0x101b5d09 / 0x101b5ee5 | +0x380 at 0x100bf760 / 0x100bf830 |
| CHIP_Launcher 0x10275f68 gchipkpo | 0x101be903 → 0x101c02e8 → 0x101b5320 | 0x101a3cfb / 0x101a3e0c | +0x384 at 0x100bf860 / 0x100bf930 |

CAR vtable 0x1022d4b0 slots +0x194 through +0x1a8 increment independently and floor releases at zero. These handlers impose no shared cap. The common lifetime is 8 s at 0x101b092a, with strict greater-than expiry at 0x101b0bf6..0x101b0c29. Only the final HaVIK release can restart the engine with controller +0x138 present.

| Before | After and evidence |
| --- | --- |
| HaVIK and MaGMA each tracked the latest deadline | Retained for the active/inactive effect of equal-duration attachments. Repeated hits at ticks 80 and 160 leave both active at 641, restart the engine at 721 and release the beacon at 801. The port does not expose retail attachment counts for these two classes. |
| CHIP ejected immediately and ignored empty cars | 0x101a3c13 checks Air Freshener bit 0x10. 0x101a3c7c..0x101a3cdf accepts a local target and resets elapsed time. Each attached dart now ages independently, including on empty cars. 0x101a3350..0x101a3446 tests +0x1c8, then +0x1e4 clear and elapsed + dt > 2.5 (0x10233414) before the base step at 0x101a3b96. It sets the latch **before** checking driver +0x338, wreck bit +0x19c & 0x20000000 and carjack flag +0x4e0 (0x100bd4e7, 0x1000bc84). A failed attempt stays spent. Two simultaneous darts remove one driver. A later dart can eject a replacement. Exactly 2.5 s does nothing. At 80 Hz accumulated f32 crosses on tick 200 (`40200015`). |

## Paint Sprayer

| Before | After and evidence |
| --- | --- |
| A single 5 s timer on all cars | AFXP vtable 0x102326b0 +0x90 → 0x1018cbd0. Every vehicle hit passes 8.0 at 0x1018cc7c..0x1018cc89 to +0x1ac → 0x100bf960. +0x388 counts down at 0x100bdf83..0x100bdfab. 0x10026d26..0x10026e09 reads it for random controller perturbation. The simulation tracks this timer separately. |
| No separate windshield lifetime | The local target check against [0x102edd1c] at 0x1018cbf6 gates a successful vp_wndsh.tga lookup. 0x1018cc1e..0x1018cc72 blits splat1.tga in mode 6 at two offsets modulo 48 and resets [0x103a6b18] to 512. 0x100bf976 copies it to +0x508. A fresh hit restores 512 and retains fractional carry. |
| Linear seconds | The flagged local pass at 0x100bdfb1..0x100be0c3 accumulates dt × 51.2 (0x1022fa80) at +0x3ac, truncates through 0x1020edd0, retains the remainder and subtracts whole units down to zero. When the **prior** count is below 256, 0x1017ecf0 → 0x1017ce60 also subtracts alpha with saturation. 0x10056314..0x10056382 draws while nonzero through 0x1018cca0. At 80 Hz counts are 256, 255, 1 and 0 on ticks 400, 402, 799 and 800. Splats fade and expire automatically after 10 s of local updates. |

The requested `paintdmg.tga` xrefs (0x1026d068) lead to a different mode-4 surface blit through 0x1017ee80. 0x1006b827 is inside 0x1006b6b0, called at 0x10063340, 0x101d15b2 and 0x101d1c64. In 0x101a0130, 0x101a01d3 calls a float conversion and **0x101a01f9** pushes the texture address. See also 0x1019f671 and preload 0x1018739f. Neither xref sets the blindness duration.

## Exit and driver death

| Path | Before | After and evidence |
| --- | --- | --- |
| Door clearance | Ground, body and headroom checks | 0x100beaf0 uses H_PED +0x350 and 0x100bed30 mirrors local X at 0x100bee0f. 0x100bef70..0x100bf1fe and 0x100bf200..0x100bf48e sample ground (0x100de4c0) at center + 1.5 × door offset. Raise the endpoint only when 0 < rise < .8 × original 3D offset length (0x1022fa84). A steeper rise leaves the ray unchanged. Lift both ends .25 m (0x1022fa88) and veto a hit at 0x100ea910, mask 2. The port tests solid boxes and both faces of active mesh triangles. |
| Both doors blocked | All exits failed | 0x10069b80..0x10069c52 tries state 14 then 15. Player below 10 m/s (0x10060767..0x1006078a) and script (0x10010f28..0x10010f32) pass zero. CHIP pushes one to +0x178 at 0x101a342a..0x101a3446. Forced exits fall back to state 14 even when both probes fail. |
| Placement | Snapped walker | 0x100be7e0..0x100bea11 clears +0x338 and restores actor and controller state. 0x100990e0 dispatches through 0x1009a2d9 to 0x10099916 / 0x10099b91. +0x180 / +0x17c provide the **unextended** door matrix. 0x100999f5..0x10099a15 and 0x10099c70..0x10099c90 zero +0x364..0x36c. The walker starts at that door with zero velocity. Parked starts keep their standing-space checks. |
| .45 side window and foot | 130 m/s, half carrier velocity in car, .8 s | 0x1007b549..0x1007b56e and 0x1009b231..0x1009b259 call 0x1019f230. 0x1019f303..0x1019f347 overwrites inherited +0x170 from 0x101bc8da with transformed (0,0,100), sets +0x1a0 to 1.5 s and +0x1a8 to 10 damage. Both paths now use one constructor. |
| Headshot | Crossed maxima, position hash, live ejection | 0x1019f639 applies damage before 0x1019f6b8..0x1019f701 checks a local occupied vehicle. 0x1006db00 and 0x1006dbd0 pair armor +0x1c8/+0x1d4 and internal +0x1cc/+0x1d8. 0x1019f731..0x1019f7da compares roll ≤ (1 − armor/maxArmor) × .035 − .005 while armored, otherwise (1 − internal/maxInternal) × .15 + .10. 0x1013b6b0 shifts 16 times with bits 30 XOR 29 from seed 0xacdc3494 at 0x10274e50 and uses the low 15 bits divided by 32767. |
| Fatal outcome | Headshot shared the gas event | Wreck 0x10068271..0x100682b1 and headshot 0x1019f7dc..0x1019f81a dispatch PEDO +0x88 (0x1022e9c8) → 0x1009a7f0 / 0x1009a850, death bit at 0x1009a89d and score path at 0x1009ab00. The port credits the hit once, leaves the mission driver dead and the chassis intact, and suppresses duplicate credit on a simultaneous wreck. USER uses the existing respawn path. |

## Ramming and cutters

| Before | After and evidence |
| --- | --- |
| Front-arc multipliers and ordinary pedestrian cue | 0x1005c6cb..0x1005c6f9 tests the Str prefix and +0x10c → 0x10058810 reads +0xa00. 0x101cffa1..0x101d0007 uses v = min(60, J × (1/m₁ + 1/m₂)), 5v(v − 20) above 20. 0x101d00fe..0x101d021e splits by inverse mass or assigns the full share to the pedestrian when car speed ≥ 1. The shared bumper test uses normalized contact direction dot forward > .832. 0x101d037c..0x101d03a1 and 0x101d0510..0x101d0535 independently multiply self by .2 and other by 3. Two bumpers give .6 of each share. The impulse is unchanged. Above the audio gate of 5 at 0x101d0698, the bumper flag selects structo.wav (0x1027a234 → 0x1027a238) at 0x101d07b9..0x101d07d3. Pedestrian hits reuse the positional sound event. |
| One cutter bonus within the bumper arc, no walker test | 0x1005c700..0x1005c81a mounts weapons 5 and 6 at BUMPL and BUMPR. 0x101a0afa..0x101a0b18 selects sign. 0x101a0fa2..0x101a133c starts .2 m behind each mount, probes 1.2 forward + .7 up and on a miss 1.2 forward + .75 outward. 0x101a13a6..0x101a13ea applies WDF damage × dt with difficulty scaling and no extra recoil. A stationary overlap at 80 Hz with 10,400/s gives 130 for one blade or 260 for both. The walker test uses the pedestrian sphere. |

**Remaining differences.** The port keeps map bounds, yaw-only walkers and static exit geometry. It lacks the complete mask-2 scene query, animated weapon transforms and nearest-hit arbitration. Vehicle cutters run on the initial chassis contact pass. Models missing both dummies use one synthetic contact weapon. The player pedestrian has the new cutter and ram handling. NPC walkers and the car-pair audio client's speed-based cue remain separate. The .45 preserves existing muzzle placement and aim and uses a deterministic per-car random stream instead of retail's shared sequence. Paint tracks local timing per car without copying global texture state across seats. Controller jitter, splat pixels and renderer alpha remain outside this change. No new SimEvent variants.

## Verification

[Five replay cases](../crates/i82-sim/src/mission/wave78.rs#L4187) cover attachments, paint, door rays, .45 outcomes and bumper/cutter damage. T11 now follows SSS1 to the parked Courcheval van after the gas delay. SSS1 boarded and resumed attacking USER at tick 6432 after walking 71.1 m. The delayed splash test begins with a dart aged exactly 2.5 s to keep its rocket airborne at ejection.

Remote `i82-builder:latest` with 48 CPUs and Rust 1.97.1 passed edition 2024 rustfmt on all 12 modified Rust files, all-target Clippy with warnings denied, and 10 focused tests. The final 24-thread run passed **292 tests, 0 failed, 0 ignored** in 260.32 s. There were no doc tests. The local and remote simulation crate checksums matched.

**18/18 ordered comparisons passed.** Native test and release each passed 35 selected cases. Node 18.20.4 and Chromium 156.0.8078.159 ran 31 WASM exports each. Both full JS logs are byte-identical at 220,241 rows and 57,257,874 bytes (SHA-256 `1e8ea6a1056e426445f2d37e1c5fccdad9a5f6ff2f5552101fc7463cac1a204c`). Removing the five new MISSION rows and 18 new DAMAGE rows restores the respective Wave 105 hashes. The disposable test-export build emitted 170 warnings and produced 9,733,079 bytes of WASM (SHA-256 `e40cd7e1da93c2dcec82411b861b3d03b4c535021685f92696a413f6bc64471e`).

| Native test vs native release, Node and Chromium | Rows | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| TRACE | 109,998 | 39,572,812 | `ea343c34e04fab3513cfed54ef9db26b014a1b4ee03ff9707b75394ababb63b4` |
| PAIR | 109,998 | 17,669,976 | `2c534a72c3b121c7f5c3fa243b0c3752d8d900fcb7c273c8654d802109d5cf8c` |
| MISSION | 77 | 4,360 | `7a4ff96dd2ce116894b9df102860438194557487d255be8926b18844e2f358bc` |
| PAIR\|MISSION | 110,075 | 17,674,336 | `5d331c91a29474d4fbcf0109c8a8d53d8be254e58de6b1eca49211269839868f` |
| driver | 1 | 167 | `9449eb0aae4e007c719c4a967bf58ecf26f1fecb60921e533b3cedf94b1b5d74` |
| DAMAGE | 123 | 4,384 | `9405926c2813ab533e0f00fc6b6f5d7d1ec7d91706224e0f6b162439b829a2a5` |

### Reproduce

From the checkout root, inspect the unpacked image read-only.

```bash
dll=.game-data/re/i82sim.unpacked.dll
sha256sum "$dll"
for span in 1005c6cb-1005c820 10068271-100682b2 10069b80-10069c52 1006b6b0-1006b900 1006dae0-1006dc10 1007b549-1007b56f 100990e0-1009ab50 1009b231-1009b260 100bdf83-100be0ca 100be7e0-100bf987 1018cbd0-1018cd00 1019f230-101a0300 101a0afa-101a13ef 101a3350-101a3e10 101af303-101af590 101b092a-101b0c30 101b5c40-101b5ef0 101cffa1-101d0810; do
  objdump -d -Mintel --start-address=0x${span%-*} --stop-address=0x${span#*-} "$dll"
done
python3 -c 'import struct,sys; b=open(sys.argv[1],"rb").read(); print(struct.unpack_from("<3f",b,0x22fa80),struct.unpack_from("<f",b,0x233414),struct.unpack_from("<7f",b,0x232f30))' "$dll"
```

Use a fresh disposable workspace. This runs the [Wave 100 capture and export harness](PARITY_AUDIT_WAVE100.md) with the expanded selectors in the same remote builder. Only the disposable replay copy gets the WASM test exports.

```bash
set -eo pipefail
server=dave@192.168.1.252
dest=/tmp/i82-codex-work/w106a
wave106_container() {
 ssh -F /dev/null "$server" "docker run -i --rm --cpus=48 -w /work/w106a -v $dest:/work/w106a -v /tmp/i82-codex-target:/tmp/i82-codex-target -v /tmp/i82-build/.game-data:/work/.game-data:ro -v /tmp/i82-cargo-cache:/usr/local/cargo/registry -v /tmp/i82-sccache:/root/.cache/sccache -e CARGO_TARGET_DIR=/tmp/i82-codex-target/w106a -e RUSTC_WRAPPER=sccache i82-builder:latest bash -e"
}
ssh -F /dev/null "$server" "mkdir $dest"
rsync -a -e 'ssh -F /dev/null' Cargo.toml Cargo.lock crates "$server:$dest/"
wave106_container <<'BUILD'
ln -s ../.game-data .game-data
rustup component add rustfmt
rustfmt --edition 2024 --check crates/i82-sim/src/{lib,mission,pedestrian,vehicle,weapons,world,mission/wave{66,67,68,71,75,78}}.rs
cargo clippy -p i82-sim --locked --all-targets -- -D warnings
cargo test -p i82-sim --locked -- --test-threads=24
BUILD
{
 echo "wave106_container <<'BUILD'"
 sed -n '/^export I82_TRACE_DRIVE=1 I82_TRACE_POST=1$/,$p' docs/PARITY_AUDIT_WAVE100.md | sed '/^\x60\x60\x60/,$d' | sed \
 -e 's/w100a/w106a/g' -e 's/wave100_container/wave106_container/g' \
 -e 's/wave100_result --nocapture/wave100_result wave101_restored wave102_match wave102_retail wave103_ wave104_ wave105_ wave106_ --nocapture/g' \
 -e "s/'wave100_result'))/'wave100_result','wave101_restored','wave102_match','wave102_retail','wave103_','wave104_','wave105_','wave106_'))/" \
 -e 's/cases.length!==11/cases.length!==31/' -e 's|cp /usr/bin/sccache .|rustc -V|' \
 -e 's/wave106_container rust:1.97-slim-bookworm/wave106_container/' \
 -e 's/slim-fresh/release/g' -e '/> release.log/s/cargo test/cargo test --release/' \
 -e 's/w106a-slim/w106a-final-release/' -e 's/wave106_container i82-builder:latest/wave106_container/' \
 -e 's/wave106_container --network=none design-harvester:chrome/wave106_container/' \
 -e '/^cat > replay.js/i apt-get update > apt.log 2>\&1 \&\& apt-get install -y --no-install-recommends nodejs chromium >>apt.log 2>\&1' \
 -e 's/google-chrome/chromium/g'
} | (export -f wave106_container; export server dest; bash -e)
wave106_container <<'BUILD'
sha256sum node.log chrome.log sim.wasm
BUILD
wave106_container <<'BUILD'
cd /work
rm -rf /tmp/i82-codex-target/w106a{,-replay,-final-release}
find /work/w106a -mindepth 1 -delete
BUILD
ssh -F /dev/null "$server" "rmdir $dest && test ! -e $dest"
```
