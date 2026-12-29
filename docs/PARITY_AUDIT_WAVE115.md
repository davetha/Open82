# Wave 115A — weapon dispatch, Karpoons and wheel drag

Base `03f9b8fd`. All addresses are virtual addresses in the supplied unpacked i82sim.dll at image base 0x10000000. Static disassembly establishes the branches below. The 80 Hz replays compare Open82 builds with each other. No live retail trajectory or packet capture was used.

## Class 3 and the dormant acid object

**Class 3 is the Homekeeper cannon.** 0x101bf155 and 0x101bf2e5 compare `Cannon` and `Turreted_Cannon`. 0x101bf174 and 0x101bf304 store 3 at +0x228. Both load wcanfire.wav and select gccannon.wdf / gccannot.wdf at 0x101bf1e4 / 0x101bf374. Both call 0x1019ebc0 during initialization (0x101bf2ad / 0x101bf43d) and on firing (0x101c1049). The archive has 42 WDFs and 182 VDFs. None defines or equips acid or Pop-Up Mine. The archive contains a_can1.sbx.

| Object | Constructor and asset | Vtable | Update +0x38 | Impact +0x9c | Save tag |
| --- | --- | --- | --- | --- | --- |
| Cannon | 0x1019ebc0, a_can1.six at 0x1019ebea | 0x10232e78 | 0x1019ef30 | 0x1019efb0 | 0x10 at 0x1019f129 |
| Acid | 0x1019e760, pfx_acid.tga at 0x1019e7f2 | 0x10232db8 | 0x101a5dd0 | 0x1019e9f0 | 0x1f at 0x1019ea89 |

* **Cannon.** 0x101c0f97–0x101c10f9 passes mount, nominal speed, fuse and damage. 0x101bc8d4 and 0x1019eca2–0x1019ed99 give carrier velocity + bore × 100 + world X × (signed low word % 2), with zero acceleration. 0x1019ef80 calls 0x101bd210. Flight ends when elapsed time exceeds 7.5 s. The 0x19 effect at 0x1019efc6 and sound at 0x10083db0 → 0x101f22d0 / 0x101f00d0 accompany direct damage. 0x1019f017 calls 0x10079110 for non-null hits (VHCL 0x10079311, STRU 0x100794ed, PEDO 0x10079567). Only vehicles get the original-bore impulse capped at 15,000 at 0x1019f058–0x1019f0ea. No splash, acid test or burn call. The test still takes 6,000 armor through an acid shield.
* **Acid.** No direct call or stored pointer to 0x1019e760 was found. It calls the flame-particle base 0x101a5960 and installs its own vtable at 0x1019e7a2. 0x101a5ab0 / 0x101a5b15 / 0x101a5b21 store speed, lifetime and damage arguments at +0x188, +0x1a0 and +0x1a8. 0x101a5eb5–0x101a5efd expires before movement on elapsed > lifetime. 0x101a5f3a–0x101a60f8 rereads owner velocity through +0xb0 each update and adds the original transform's rotation of (0,0,speed). No gravity term. The random writes at 0x101a60fe–0x101a6172 to +0x17c and +0x184 do not feed the position update. 0x1019ea12–0x1019ea71 admits VHCL only and skips damage on shield mask +0x378 & 0x02 (`Acid_Shielding` at 0x1005d145–0x1005d160). It calls 0x10079110 with +0x1a8 and retires. Pedestrians, structures and terrain take zero damage.
* **Corrosion and cure.** 0x10079648–0x10079688 creates type 2 at 500/s for 7 s or refreshes time only. 0x10078f66–0x100790e8 scales types 2 and 4 by 0.2 for scripted self, 0.4 for two scripted controllers, otherwise 1. Damage precedes subtraction. At 80 Hz type 2 gives 561 full ticks and 3,506.25 raw damage. All three direct callers of 0x10079620 (0x100618e7, 0x10185bea, 0x10185ce2) pass type 4. The acid impact has no type-2 call. No Acid-X entry appeared in the special dispatch at 0x101c4fed–0x101c50e0 and 0x101c5d43.

**Lost Features decisions.** Only explicit `Acid_Thrower`, `Turreted_Acid_Thrower` and their existing gacthro/gacthrot aliases select acid. The [weapon code](../crates/i82-sim/src/weapons.rs) retains the reconstructed 18 charges, 3 Hz, 38 m/s, 36 m and 1,450 contact damage. Removed the 60 m/s floor. The unextended contact sweep, connection to type 2, shield flash and immediate acid-only Acid-X cure are Open82 choices. The inherited update itself has no cast. Peer and local hits retain the first source on refresh and honor the victim's shield. Stock cannon remains independent.

## One-based dispatch at 0x101c20db

0x101c0c20–0x101c0cef rejects empty ammo at +0x174, debits a round and indexes by +0x228 minus one. The registration column gives the first class store. Values are WDF speed in m/s, range in m, damage, Hz and capacity. Special cases indicate how the values are consumed.

| Class | Target | Registration | Path | WDF values or behavior |
| ---: | --- | --- | --- | --- |
| 1 | 0x101c0cf6 | 0x101beb18 | Light MG 0x101a0290 | 150 / 300 / 400 / 6 / 500 |
| 2 | 0x101c0e46 | 0x101bee46 | Heavy MG 0x1019f9b0 | 300 / 300 / 400 / 15 / 600 |
| 3 | 0x101c0f97 | 0x101bf174 | Cannon 0x1019ebc0 | 100 / 750 / 6000 / 1 / 100 |
| 4 | 0x101c10fa | 0x101bf494 | Rocket 0x101c3b50 | 125 / 500 / 2600 / 2 / 25, replaces carrier velocity |
| 5 | 0x101c1252 | 0x101bf7d9 | IR 0x101b0270 | 100 / 1000 / 7500 / 0.5 / 10, starts at 1 m/s |
| 6 | 0x101c140c | 0x101bfb23 | Radar 0x101c3780 | 100 / 1200 / 10000 / 0.5 / 8, starts at 1 m/s |
| 7 | 0x101c15c5 | 0x101bfe6f | CHIP 0x101a2e80 | 60 / 150 / 0 / 0.08 / 5 |
| 8 | 0x101c1779 | 0x101c0007 | HaVIK 0x101aef70 | 60 / 140 / 500 / 0.08 / 5, attachment only |
| 9 | 0x101c1930 | 0x101c01a6 | MaGMA 0x101b5320 | 60 / 150 / 500 / 0.1 / 5, attachment only |
| 10 | 0x101c1b00 | — | Jump to 0x101c20c9 | No constructor |
| 11 | 0x101c1b05 | 0x101c0345 | Mortar 0x101b7610 | 100 / 1500 / 7000 / 1.5 / 25, quarter speed + carrier, gravity |
| 12 | 0x101c1d0e | 0x101c04e2 | Mine 0x101c1d90 → 0x101b66a0 | 0 / 0 / 7500 / 0.5 / 20, projected mount, 3 m sensor, 10 s |
| 13 | 0x101c1eeb | — | Common tail | No constructor |
| 14 | 0x101c1dc8 | 0x101c0640 | Smoke | Particle 6, no shipped WDF |
| 15 | 0x101c1dfe | 0x101c06f1 | Flame 0x101c1eb1 → 0x101a5960 | 12 / 10 / 1200 / 1000 / 12, dedicated stream |
| 16 | 0x101c1ee6 | — | Jump to 0x101c20c9 | No constructor |

The mine sensor and lifetime at 0x101b6ab2–0x101b6afb give no basis for assigning Pop-Up to a vacant class. Retained the [Wave 114 extension](PARITY_AUDIT_WAVE114.md). Verified the dedicated flame drain at 0x101ab989–0x101ab9c8 and 1,200 × dt ray at 0x10185a35–0x10185bea, laser charge at 0x101a46cd–0x101a48c4 and 100 m, 4,800 × dt ray at 0x101b377f–0x101b39e8, LARS recharge at 0x101b1bc0–0x101b22f3, paint fractional drain at 0x101bb827–0x101bba67 and oil/fire at 0x101b435f–0x101b439e. Kept their specialized paths.

## Simulation changes

* **Discrete fire.** 0x101c7b50–0x101c7bd6 reads the rate, reciprocal and capacity. 0x101c81a9–0x101c82b1 sets lifetime to range / speed for speed > 0.001, otherwise range. Removed invented WDF ammo, damage, velocity and range defaults, positive rate clamps and cooldown epsilon. 0x101c88a6–0x101c8919 ticks +0x1f4 only with positive ammo. A held empty trigger requests a local cue at 0x101cb710 without adding 0.35 s. 0x101c8a1c–0x101c8a40 writes the interval even on the last round. After one shot, classes 1–9, 11 and 12 next fire on frames 14, 6, 81, 41, 160, 160, 1001, 1001, 801, 54 and 160. The AI and artillery no longer treat zero capacity as infinite ammo. 0x10026820–0x100268cc still supports slot-by-slot checks. No additional global AI period was established.
* **Karpoons.** All three constructors call 0x101b06f0. 0x101b081f–0x101b08ce adds carrier and bore × speed. 0x101b099b–0x101b0aaf tests normalized combined velocity against the ground normal (dot ≤ 0.3) at launch height ≤ 6 m. Rockets use 0x101c3d88–0x101c3f1e. 0x101b0ce1 → 0x101bd210 routes darts through the [common round step](../crates/i82-sim/src/weapons/flight.rs). Replaced point sampling with strict fuse expiry, the 0.85 m terrain filter below 1.3 m clearance (0x101bd3e6–0x101bd578) and a 1.7 m backward ray extension (0x101bd7bf–0x101bd9fd).
* **Overlaps.** 0x101b5d8b–0x101b5dbe creates a 300 m AFXM per MaGMA dart. 0x101b0fa6–0x101b103b and 0x101b590e–0x101b5a7a place and move the attachment in body space. 0x101b0bf6–0x101b0c29 and 0x101b5ee5 release it after 8 s. 0x101b641e–0x101b65e2 requires a strictly closer replacement and checks the previous field's identity before detonating below 64 m². Each dart now has a separate local hit point and lock identity. Expiry forces a fresh lock even on the same car. Retail hull adjustment remains approximate. HaVIK's count at 0x100bf640 and last-release scripted restart at 0x1005f550 are covered by the existing latest deadline for equal durations.
* **Peers.** [Replay](../crates/i82-sim/src/lib.rs) now reuses launch mode and nominal fuse for identifiable rounds, preferring the peer loadout, then the stock definition. Received velocity already includes inheritance. No extra damage or gun RNG draw. The wire omits the exact mount transform and attachment point. The first matching slot and chassis axis approximate these inputs. Damage-only MaGMA packets and timer-only saves use a centered field. Unidentified slugs retain their fallback because the handgun shares the kind.
* **Wheels.** 0x100c9ffc / 0x100ca019 load whl_side.tga and whl_edge.bmp. WHEEL +0x1d0 initializes at 0x100c9f6a, clears at 0x100cb45b and sets only for tile bit 0x800 and an uncompressed tire base below water at 0x100cb4c4–0x100cb4ef. Wet suppresses skid at 0x100cc0dd → 0x100cc01c. +0x238 receives 20 via 0x100564c0–0x1005655a and 0x100cafea. 0x100ccf2f–0x100cd006 substitutes 1 for resistance below 1e−5 and multiplies resistance by 20, with another ×20 only when wet. [Vehicle physics](../crates/i82-sim/src/vehicle.rs) keeps imported wheel bits for compatibility and removes their dry drag. Each bit independently preserves travel, grip, steering, linear and angular velocity. Starting at 24 m/s, the dry and wet fixtures reach 23.997639 and 23.98904 m/s respectively after one step.
* **Damage and recovery.** 0x100cc610–0x100cc791 doubles load on bottoming. 0x10063293–0x100632f8 can take one SUSPENSI tier for a qualifying landing above 3,000 damage when the random roll modulo 100 is below round-to-even((damage − 3000) × 0.015). No persistent puncture, wheel detachment or steering pull appeared in 0x100c9f00–0x100cd200. 0x100ccc95 and 0x10097261 read friction. The 20 direct calls to 0x10079110 still give no path from the material's damage field at +0x38 to wheel or pedestrian health. 0x1009e0d0 → 0x1009dbf0 preserves the transform during an inverted-car push. Retained the existing separate bot recovery policy and contact solver limits.

## Verification and reproduction

All Rust commands and both WASM hosts ran in a disposable `i82-builder:latest` container (`--cpus=48`, image `sha256:0e1eb2b5f3e44d663f47fd5b3963e86f6cc422192045ed72292f92fbeac0dcf1`) on `dave@192.168.1.252`. Rust 1.97.1, rustfmt 1.9.0, Node 18.20.4, Chromium 156.0.8078.159. The sorted local and builder sim manifests agreed.

**348 tests passed** with 24 threads in 371.11 s, including all eight [Wave 115 tests](../crates/i82-sim/src/mission/wave78.rs#L6769). Zero failed or ignored. Formatting and all-target Clippy with warnings denied passed.

Native debug and release passed 90 selected tests each. Node and Chromium each ran the same 67 test exports. The instrumented test-only cdylib emitted 172 warnings, primarily unused code and imports. The four runs matched byte for byte on the six [Wave 112 streams](PARITY_AUDIT_WAVE112.md), all ordered markers and the Wave 115 subset. Raw WASM logs also matched. Native runner text and timings are excluded. Removing the 34 new rows reproduces the [Wave 114](PARITY_AUDIT_WAVE114.md) combined SHA-256 `f629ba3f0ae1e07d38d3d26e39894e1b8ccae2e93ed580f471560e940c87c661`.

| Artifact | Rows | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| Unpacked DLL | — | 4,042,752 | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| i82.zfs | — | 30,595,960 | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |
| Sim manifest | — | — | `ee174982a5d8aeb5cd078f81a9497c2fb8bba8d0e60a9f19a56a3ec79c2a53aa` |
| 201-file bundle | — | 7,783,970 | `97aa714a0fa76a985fbd7600972321df58130fbdeab872dd5489eda7eddb0ea3` |
| Test WASM | — | 9,979,532 | `e034ff769fcad52b028e0121027d5c9e6075c1735ca4bab2fbc197dcd4f67ed0` |
| WASM log | 219,358 | 56,987,625 | `3ac1d5c085ce43d29b68454b2f1de3c0322873c626a4baee9a31c14c65b47828` |
| All ordered markers | 219,313 | 56,981,404 | `40ab58755ca1d0f4217038fdda16d61dc21a6b5f2f447926db1fc01c115e1099` |
| Wave 115 only | 34 | 2,098 | `4ae739646c04cda0ce3f391655a1cf68bfbc10c5a4e38261ceb9295e7c762410` |

Inspect the local DLL without loading it. The jump table consists of 16 little-endian addresses at file offset 0x1c20db.

```bash
dll=.game-data/re/i82sim.unpacked.dll
sha256sum "$dll" .game-data/i82/i82.zfs
od -An -tx4 -j $((0x1c20db)) -N64 "$dll"
for table in 0x232db8 0x232e78
do
  od -An -tx4 -j $((table+0x38)) -N4 "$dll"
  od -An -tx4 -j $((table+0x9c)) -N4 "$dll"
done
objdump -d -Mintel --no-show-raw-insn "$dll" | grep -E 'call +0x10(079110|079620|19e760|19ebc0)'
for span in 101beaf9-101c0a00 101c0c20-101c20db 1019e700-1019f300 \
  101a5dd0-101a6173 1005d11c-1005d223 10078f66-100796f6 101c88a6-101c8a46 \
  101b06f0-101b103c 101bd210-101bd9fe 101b590e-101b65e9 100c9f00-100cd200
do
  objdump -d -Mintel --no-show-raw-insn --start-address="0x${span%-*}" \
    --stop-address="0x${span#*-}" "$dll"
done
```

Stage the base manifests, lockfile and crates with only the sim overlay in `/tmp/w115a-work`, mounted at `/work/w115a`. Mount `/tmp/w115a-target` at `/target`, its private registry at `/usr/local/cargo/registry` and the data copy read-only at `/work/.game-data`. Point the workspace's `.game-data` at `../.game-data`. Run inside the remote container.

```bash
export PATH=/usr/local/cargo/bin:/root/.cargo/bin:$PATH
export CARGO_TARGET_DIR=/target/debug-work RUSTC_WRAPPER=sccache SCCACHE_DIR=/target/sccache
export LC_ALL=C
cargo fmt --check -p i82-sim
cargo clippy -p i82-sim --all-targets -- -D warnings
cargo test --locked -p i82-sim --lib -- wave115_ --test-threads=1 --nocapture
cargo test --locked -p i82-sim -- --test-threads=24
find crates/i82-sim -type f -print0 | sort -z | xargs -0 sha256sum | sha256sum
```

Follow the [Wave 100 replay procedure](PARITY_AUDIT_WAVE100.md#L261) with [Wave 112 selectors](PARITY_AUDIT_WAVE112.md#L181). Append `wave114_` and `wave115_` to both native filters and the Python export tuple. Expect 67 exports. Use `/work/w115a`, `/target/w115a-replay` and `/target/w115a-slim` for the workspace, WASM and native release. Use `--release` for the second native run. Instrument only the disposable replay copy. Compare the original order with each marker counted once.

```bash
set -eo pipefail
export LC_ALL=C
cmp node.log chrome.log
for target in builder release node chrome
do
  grep -oE '(TRACE|PAIR|MISSION|DAMAGE|driver) .*' "$target.log" > "$target.combined"
  grep -oE '(MISSION|DAMAGE) w115 .*' "$target.log" > "$target.w115"
  cmp builder.combined "$target.combined"
  cmp builder.w115 "$target.w115"
done
wc -lc builder.combined builder.w115 node.log
sha256sum builder.combined builder.w115 node.log bundle sim.wasm
```
