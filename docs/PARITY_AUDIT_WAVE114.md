# Wave 114A — regeneration, vehicle contacts and combat

This follows [Wave 112](PARITY_AUDIT_WAVE112.md) and the Wave 113 changes at `cb32df69411b533df3d28431cef5e6c7e1c05a60`. Addresses below are virtual addresses in `.game-data/re/i82sim.unpacked.dll`, image base 0x10000000. The evidence combines static x86 disassembly with Open82 tests at 80 Hz. No live retail trajectory or multiplayer packet capture was available.

## Regen_Object and the two mode flags

**Keep the Wave 113E gate.** A local vehicle or pedestrian can activate the pad in both Instant Action and network play. The structure checks Melee at [0x102edd18]+0x198. Its entry path never reads +0x1ac. Open82 uses `mission_runtime.is_none()` for the former. The presence of a local peer ID does not decide pad eligibility.

| Launch path | +0x198 | +0x1ac | Pad |
| --- | --- | --- | --- |
| Story | 0 | Unused by this gate | Off |
| Instant Action | 1 | 1 | On |
| Online MP | 1 | 0 | On for locally owned actors |

* 0x100f0582 and 0x100f058f initialize the bytes to zero. The command switch at 0x1007288f–0x10072a32 uppercases the option and dispatches N via 0x10072bda and 0x10072bc6 to 0x10072a2f. The store at 0x10072a32 sets +0x198. At 0x100f01f2–0x100f024f the input path with nonzero [object+0x1d0]+0x2c derives +0x1ac from a nonzero +0x1c4.
* 0x100f00d1 initializes [0x10270474] to zero. 0x100f0d7e–0x100f0ddd branches to 0x100f135d outside Melee, otherwise writes +0x1ac = ([0x10270474] != 0). The checks at 0x100f0de8–0x100f0e32 and 0x100f10a6–0x100f10f5 select the two network startup paths when +0x198 is set and +0x1ac is clear. The first references the connect.cfg launch and failure messages at 0x100f0e40 and 0x100f0eae. This identifies the network branch independently of the name given to the flags. The external launcher was not traced.
* 0x1009f3c0–0x1009f61a builds the marker. 0x101ea9ac dispatches +0x104 to 0x100a0620–0x100a06b1. The caller rejects wreck and pending bits 0x20000000 and 0x80000000 at actor +0x19c and nonzero +0x16c. 0x100a05a0–0x100a0610 rechecks Melee and pending, calls actor +0xfc and plays regen.wav. 0x100a06a9 calls the structure notification at 0x100a0450.
* CAR +0xfc → 0x10067640–0x100676ef calls 0x10080ee0, sets local +0x1a4, advances idle stage +0x754 to 1 and zeros float age +0x750. Damage returns early at 0x1007918a–0x100791c0. Open82 was already dropping ordinary damage while pending, but incoming peer hits could still attach effects and emit hit events. The receiver now checks active state before either side effect.

### Two independent clocks

Tick zero is the car's entry. This table assumes one continuously free, eligible spawn. The 0.8 s threshold removes the outgoing actor. Replacement follows the reservation clock.

| Tick | Observation | Retail evidence |
| ---: | --- | --- |
| 0 | Entry sound, inactive car, first reservation | 0x100a060b, 0x10030432–0x100304b6 |
| 1 | First update unregisters collision if registered | 0x100610a0–0x10061172 → 0x101d4de0 |
| 33 | regencar.wav once | 0x10061185–0x100611e2, +0x758, 0x10056d04 → 0x1026cd54 |
| 41 | Second reservation | 0x100308c0–0x10030a01 |
| 65 | Scene removal, retail stage and age reset | 0x100611f2–0x10061239 → 0x100e8480 |
| 82 | Third reservation after occupancy recheck | 0x10030918–0x10030949 |
| 123 | Replacement on support, zero linear and angular velocity | 0x100308ee → 0x10034c30, 0x10035cd0, 0x10034f0b → 0x10060ae0 |

The three stage thresholds at 0x1022d258/25c/260 are 0, 0.4 and 0.8. Repeated binary32 additions leave ticks 32 and 64 just below their thresholds. The [glow](../crates/i82-sim/src/vehicle.rs) already matches 0x10055ff3–0x10056098, rising as age/0.4 then falling as (0.8−age)/0.4, limited to [0,1]. At ticks 16, 32, 48, 64 and 80 both modes yielded bits 3f000001, 3f7ffffb, 3f00000c, 35a00000 and 00000000. Open82 keeps the request after hiding the car. A pedestrian has no car glow. PEDO +0xfc at 0x1009c2e0 removes the pedestrian immediately, with the vehicle-load branch at 0x100303ca–0x100303f3 → 0x10034c30 → 0x10034d78 → 0x10035820.

The [request](../crates/i82-sim/src/lib.rs) models 0x1003035f–0x10030a20 and 0x100312d0–0x100315e3. Start one past the random cursor, wrap, use neutral spawns outside Capture the Trout and match a nonzero team in that mode. A 3D distance squared below 16 blocks a spawn. Initialize last send to now − 1 and require elapsed **strictly greater than 0.5 s** (doubles 0x1022c850 and 0x1022c860). A conflict before the third 0x3549 restarts selection through 0x100393c0. Open82 reserves host destinations locally, uses simulated milliseconds and reuses the car ID and loadout. The peer test exercises local MP simulation and incoming damage. It does not exercise a live server or reproduce retail packet arbitration.

## Vehicle dynamics

* **Angular speed.** The calls at 0x10062e7a/0x10062ea4 and 0x10063850/0x10063871 lead to the two caps at 0x10100dee–0x10100e9a and 0x1010128e–0x1010133a. Both compare |ω|² strictly above 25 and apply (ω × (0.9999998807907104 / |ω|)) × 5. The three floats at 0x10230890/894/898 include the scale bits 0x3f7ffffe. The [integrator](../crates/i82-sim/src/vehicle.rs) now uses this order in both passes. Free flight preserves (3,4,0) and takes (6,8,0) to (2.9999995,3.9999995,0). No separate sublimit spin decay was established.
* **Collision.** 0x100645b0–0x10067600 includes CAR support and contact handling. The two-body normal impulse is at 0x100a1c00–0x100a21d0. Retained Wave 112's full point velocities and paired denominator, restitution 0.6 for dynamic pairs, 0.2 for ordinary static walls (0x100a21d8–0x100a2487), and no extra tangential pair impulse. 0x10100497–0x10100593 uses m/3 times the sum of the other two squared half-extents, scaled by (6,2,6) for collision. 0x10102941–0x10102a35 flattens the applied arm to 1.48 m. 0x10102bce → 0x10102290 stores the resulting angular velocity directly. Removed the extra immediate wall and pair clamps. The offset test retains 7 m/s tangent, produces 5.745926 rad/s yaw and limits the spin on the following pass.
* **Deep corners.** 0x10064974–0x10064b5a updates penetration history, uses zero derivative for dt ≤ 0.0001 (0x1022d2d0) and skips negative load. Only depth > 2 m (0x1022d28c) **and** inward normal velocity take the reflected velocity × 0.2 (0x1022d2a0) branch. A separating corner now receives normal spring force. Inverted and wreck scrape terms use tangent speed squared > 0.01, scale 4 and a ramp to 20 m/s (0x1022d2e0, 0x1022d350, 0x1022d2f4, 0x1022d354).
* **Slip and water.** The existing [water lookup](../crates/i82-sim/src/world.rs) agrees with 0x100e4f30–0x100e4f4c and 0x100cb455–0x100cb4ef. A below-plane vertex enables tile bit 0x800, then the uncompressed tire base must be strictly below water. The four calls at 0x100564c0–0x1005655a supply 20 (0x41a00000) to wheel +0x238 via 0x100cafea. 0x100ccf50–0x100cd006 substitutes 1 below 1e−5 (0x1023004c) and multiplies supported wet drag by a further 20 (0x10230054). 0x100cbefa–0x100cc01c uses ±5 m/s (0x10230028/2c) and checks spin direction and excess for an existing skid. 0x100cc0dd → 0x100cc010 clears the wet latch. The brake/lateral circle at 0x100cce99–0x100cced5 does not independently latch a skid. These checks warranted no new water or tire tuning.

**Regression measurements.** With the new spin and support branches the T09 front-first five-tick peak depth changed from 0.758713 to 0.007143736 m. At six ticks the origin contacts are 567 and 436. With 1.1 m lead and five ticks between breaks both cars are grounded by the 1600-tick endpoint in both orders. The first 40-frame upright runs complete at [305,395] and [315,429]. The ten-tick forward flip stays at 530 with recovery at 608. The second roof peak is 636033.75 N. The independent force checks, both load windows, six depth checks and T11 pins still pass. These are regression values for Open82. The [Wave 110](PARITY_AUDIT_WAVE110.md) force and derivative limits, solver pass budget, contact point approximation, imported flat-tire drag and bot righting policy remain.

## Weapons, status and blast ownership

* **Attachment and re-hit.** The [hit handlers](../crates/i82-sim/src/weapons.rs) now share contact-damage and shield rules for local and incoming hits. CHIP checks Air Freshener 0x10 at 0x101a3c13, HaVIK checks Surge 0x20 at 0x101af303, and MaGMA bypasses Surge at 0x101b5c40. The callbacks attach without ordinary damage. A positive peer amount can no longer turn a dart or paint into a damaging round. A shielded peer hit flashes the shield and suppresses the successful hit. 0x101cb0c0 only replays the cue if the previous timer is ≤ 2 s. Two unshielded CHIP hits still age separately, with a strict > 2.5 s check at 0x101a3350–0x101a3446. HaVIK and MaGMA retain the [Wave 106](PARITY_AUDIT_WAVE106.md) 8 s lifetime and latest active deadline (0x101b092a, 0x101b0bf6–0x101b0c29).
* **MaGMA.** 0x101b5d8b registers a 300 m field. 0x101b641e–0x101b642b distinguishes an AFXM from its host. 0x101b6592 requires a strictly closer field to replace it. The previous target pointer must equal the field before the < 64 m² proximity check at 0x101b65c2–0x101b65e2 (0x102341cc). [Missile state](../crates/i82-sim/src/weapons/flight.rs) now keeps this distinction. A prior ordinary lock on the host cannot detonate the missile on the first field update. Equal distances retain the current field, and expiry clears the field lock instead of silently tracking the host. Both seekers exercise the 8 m boundary, shield bypass, closer field and expiry. 0x101ad347–0x101ad37e and 0x101ad4f9–0x101ad576 cover stale targets and shields. Overlapping fields on the same chassis are still represented by one timer.
* **Flame.** 0x10185b32–0x10185bea delivers the direct hit before type 4. 0x100796cb refreshes duration while keeping the original owner. 0x100790ba–0x100790e8 passes the stored source into 0x10079110 before subtracting elapsed time. 0x100795c4–0x10079607 dispatches the lethal result. Incoming flame now records that source. A lethal tick carries the owner through the vehicle destruction event and subsequent 7.5 m, 2500-damage wreck blasts (0x1006846f–0x10068489), including on expiry. The test refreshes attacker 77 with attacker 88 and verifies two kills credited to 77. Event IDs identify vehicles. The port still uses separate mission driver metadata for scripted damage scaling.
* **Mine and cut weapons.** The BM21 keeps the projected mount at 0x101b67c0–0x101b6814, 3D inclusive sensor at 0x10180233–0x10180277, actor exclusion at 0x101b75cd and quadratic blast via 0x101b71dc → 0x10083a83. Smoke class 14 at 0x101c0621–0x101c06cd and 0x101c1dc8–0x101c1df9 still consumes a charge without contact damage. Paint retains the fractional tank and controller at 0x101bb827–0x101bba67 and 0x101bbbe0–0x101bbfc9. The shipped evidence for Acid_Shielding at 0x1005d146 and pfx_acid.tga at 0x1019e7f2 does not establish a retail Acid or Pop-Up projectile model.
* **Compatibility decisions.** Kept the Wave 113C cut definitions and all nine cheats. Acid now records its damage source and respects the liquid restriction. Pop-Up follows the dropper restriction and mine pursuit check. Its existing 4.2 m sensor identifies it on the shared mine wire kind, including for a custom damage value. Its 14 s lifetime survives peer TTL handling. Vehicle falloff, knockback, class and explosion now agree on the existing 2.2 m elevated burst. Cosmetic peers never apply the blast again. These are Open82 extensions. There is no new wire type.

## AI target and firing decisions

* **Story targeting.** 0x1000c138 → 0x10009d00–0x10009edc initializes best distance squared to 0x48742400 (250000) in story or 0x501502f9 (10¹⁰) in Melee. It rejects a neutral observer, self, neutral targets and matching teams, then replaces the result only for a strictly smaller 3D squared distance. 0x10009720 returns −1 for no object. The [mission builtin](../crates/i82-sim/src/mission.rs) now enforces these story checks, including exclusion at exactly 500 m. The replay observed [−1,3,1,3,−1]. Selection uses script order for ties among mapped occupied cars. Retail walks the actor list. Arena free-for-all team mapping and objective priorities are separate.
* **Scheduling.** 0x10026747–0x10026845 caches whether a class 1/2 gun exists, then selects the first such slot with positive ammo. 0x101cb610–0x101cb636 writes a valid slot below six to inventory +0x70. The following loop at 0x10026845–0x100268d7 visits the inventory in order, invokes +0xb4 for each present weapon and +0xac on acceptance. A selected gun does not exclude other slots. The sim retains this ordered per-slot decision loop. It has no independent bot HUD selection. Frame-stamp consumers 0x10026c00 and 0x10026c60 accept the current or previous frame and reset to −10. Their presence alone does not establish a periodic fire interval.
* **Mortar.** Class 11 at 0x101c0345 routes through 0x101c35e5 to the call at 0x101c358c. 0x101c2a50–0x101c2d74 reads the mount through +0x208 → 0x1010e6e0 and the two velocities via +0xb0. Floats at 0x10234824, 0x10234828, 0x1023482c and 0x10234830 are 0.25, 2, 9.8, 64. For launch velocity **v** = shooter velocity + bore × (0.25 × bullet velocity), set t = 2vᵧ / 9.8. Compare muzzle + (v.x, 0, v.z)t with target + target velocity × t in all three dimensions. Fire for squared miss < 64. The [AI](../crates/i82-sim/src/ai.rs) now shares the banked launch bore and removes the fixed 22–55 m window and common facing cone for this class. The fixture predicts t = 3.5698109 s and 67.36887 m forward from the car. A 7.99 m lateral miss passes, 8 m fails. Actual shell flight and the trajectory safety pass continue using world gravity.
* **Obstacles.** Rechecked 0x100205a0–0x10020888, including speed ≤ 0.8 m/s, absolute pedal ≥ 0.2, the 5 m cast from position + Y, and up.y < 0.8 fallback. The existing recovery probe remains. Inactive cars no longer block explosive paths or the projected friendly blast check. Long-range route probes, reversal durations, outer skill range, safety checks, global RNG interleaving, frame scheduling and exact model hardpoints remain approximations.

## Verification

All Rust, formatting, testing and WASM commands ran inside a disposable 48-CPU Docker container on dave@192.168.1.252 using `i82-builder:latest` (image `sha256:0e1eb2b5f3e44d663f47fd5b3963e86f6cc422192045ed72292f92fbeac0dcf1`). Rust 1.97.1 (8bab26f4f), rustfmt 1.9.0, Node 18.20.4 and Chromium 156.0.8078.159. The local and remote sorted crate manifests and ZFS hashes agreed. The unpacked DLL was read locally.

The full sim suite passed **340 tests** in 317.31 s with 24 test threads, zero failures and zero ignored. The eight new [wave114 tests](../crates/i82-sim/src/mission/wave78.rs) passed. Clippy passed for all sim targets with warnings denied. The sim formatting check passed. Workspace `cargo fmt --check` produced byte-identical failures before and after this work in `i82-formats/src/ascii/{def,mod,msa}.rs`, `i82-server/src/lib.rs` and `i82-ui/src/lib.rs`. Those files were left alone.

Native test and release selectors each passed 82 tests. The same 201-file VFS bundle drove 59 test exports in each WASM runtime. The test-only cdylib build emitted 172 warnings, mainly unused imports and dead code from the harness. All six Wave 112 streams, all eleven Wave 114 rows and the combined ordered rows matched byte for byte across four runs. Raw Node and Chromium logs also matched. The combined stream includes each marker once. Native test runner text and timing are excluded.

| Input or stream | Rows | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| DLL | — | 4,042,752 | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| i82.zfs | — | 30,595,960 | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |
| Sorted sim manifest | — | — | `7735a02ad416216eb0077a90fca0aa172ba5345c9108d951e355736824298c0a` |
| VFS bundle | — | 7,783,970 | `97aa714a0fa76a985fbd7600972321df58130fbdeab872dd5489eda7eddb0ea3` |
| Test sim.wasm | — | 9,960,468 | `b31711040a46524eaebd852916f06896cccd26b91afd14aa5eba0e3e7c890201` |
| Node and Chromium log | 219,324 | 56,985,527 | `14d6072c127e42e73545d8aa2261c6d3a7c265fb0aa85f7bf28bf40d3a21a6f9` |
| All ordered markers | 219,279 | 56,979,306 | `f629ba3f0ae1e07d38d3d26e39894e1b8ccae2e93ed580f471560e940c87c661` |
| Wave 114 only | 11 | 743 | `3e5b112c1f183e304e6863bb38e9250c572ecc2e95fc70499a9f44236cb2ada8` |
| TRACE | 109,456 | 39,377,676 | `a647e9ee832ba51b640fe19776afb05358c912096a7ddf9d2ca4f86c44e98472` |
| PAIR | 109,456 | 17,582,690 | `3cf9b193d84d1537ef54c3e4f48120569e3ee71d8e9421dbc9d0c73b4b3f6a79` |
| MISSION | 175 | 10,975 | `f560fe8b28270e17ac18463313e4de4484d68946857dd5ad120e9b918ba79836` |
| PAIR\|MISSION | 109,631 | 17,593,665 | `f3ce5094e5f208356d7a7af89c514fcb4ee164fbaa03910157dcdf30b3d703ad` |
| driver | 1 | 167 | `9449eb0aae4e007c719c4a967bf58ecf26f1fecb60921e533b3cedf94b1b5d74` |
| DAMAGE | 191 | 7,798 | `c31992ae33b45e23da69c70704791f77834b0f1c26b6d7f05713a5b55dfc1709` |

## Reproduction notes

Read the local DLL without loading it. For example, this shows the requested mode, pad and support spans. Follow the calls and data addresses above to inspect the individual consumers.

```bash
dll=.game-data/re/i82sim.unpacked.dll
sha256sum "$dll" .game-data/i82/i82.zfs
for span in 1009f3c0-100a06b2 100a05a0-100a06b2 10067640-100676f0 \
  100610a0-1006123a 10055ff3-10056099 100f0230-100f0e31 100303c0-10030a21 \
  100645b0-10067601 100a1c00-100a2488 10100dee-10100e9f 1010128e-1010133b \
  101b62b0-101b65ee 101c2a50-101c2d77 10009d00-10009edc
do
  objdump -d -Mintel --no-show-raw-insn --start-address="0x${span%-*}" \
    --stop-address="0x${span#*-}" "$dll"
done
```

The disposable remote workspace used the baseline manifests, lockfile and crates with only the sim source overlaid. It mounted its own work and target directories at `/work/w114a` and `/target`, plus the read-only data at `/work/.game-data`, shared registry at `/usr/local/cargo/registry` and cache at `/sccache`. The workspace's `.game-data` pointed to `../.game-data`. Run the following **inside the remote builder**.

```bash
export PATH=/usr/local/cargo/bin:/root/.cargo/bin:$PATH
export CARGO_TARGET_DIR=/target/debug-work RUSTC_WRAPPER=sccache SCCACHE_DIR=/sccache
cargo fmt --check -p i82-sim
cargo clippy -p i82-sim --all-targets -- -D warnings
cargo test --locked -p i82-sim --lib -- wave114_ --test-threads=1
cargo test --locked -p i82-sim -- --test-threads=24
find crates/i82-sim -type f -print0 | sort -z | xargs -0 sha256sum | sha256sum
```

Use the [Wave 100 replay harness](PARITY_AUDIT_WAVE100.md#L261) with the [Wave 112 selector extensions](PARITY_AUDIT_WAVE112.md#L181). Append `wave114_` to both native command lines and the Python export tuple. Set the expected export count to 59. Use `/work/w114a`, `/target/w114a-replay` and `/target/w114a-slim` for the scratch paths. Run the second native profile with `--release` and the WASM runners with Node and Chromium inside the same builder. The capture and export changes apply only to the temporary replay copy. In addition to the per-stream comparisons, check the combined rows in original order.

```bash
set -eo pipefail
export LC_ALL=C
cmp node.log chrome.log
for target in builder release node chrome
do
  grep -oE '(TRACE|PAIR|MISSION|DAMAGE|driver) .*' "$target.log" > "$target.combined"
  grep -oE '(MISSION|DAMAGE) w114 .*' "$target.log" > "$target.w114"
  cmp builder.combined "$target.combined"
  cmp builder.w114 "$target.w114"
done
wc -lc builder.combined builder.w114 node.log
sha256sum builder.combined builder.w114 node.log bundle sim.wasm
```
