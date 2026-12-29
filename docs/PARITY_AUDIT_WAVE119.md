# Wave 119A • Laser aim, strip ownership and impact surfaces

Static x86 disassembly of `.game-data/re/i82sim.unpacked.dll`, image base `0x10000000`, SHA-256 `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5`. Addresses below are virtual. File values come from `i82.zfs` SHA-256 `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1`. Tick counts use 80 Hz.

## Cutting lasers and turret physics

**The fixed laser assists aim. The turret skips that search.** 0x101a406c–0x101a40df selects `glaser.wdf` or `glasert.wdf` and shares the WDF reader. Both define range 500, velocity 1500, damage 4800, capacity 5 and rate 0.5. Only the turret supplies yaw and pitch rates of 2 rad/s. Three distances govern separate decisions.

| Decision | Evidence and implementation |
|---|---|
| Fixed aim up to 150 m | Subtype 2 jumps from 0x101a49a2–0x101a49a9 to 0x101a5105. The other path obtains the transform at 0x101a49de and walks the list at 0x102e1708 in 0x101a4a0d–0x101a4aa3. It skips the owner, wreck bit 0x20000000 and mode-3 CTFB at 0x101a4aa9–0x101a4b35. Center +0x5c or the PEDO transform supplies the offset at 0x101a4b3a–0x101a4c9a. The sim now scans active cars and on-foot players independently of lock. |
| Beam reach 100 m | 0x101a5170 calls 0x101b3560. The damage ray uses local +Z × 100 at 0x101b377f–0x101b3802 (0x10233f78), then one mode-2 segment through 0x100ea910 at 0x101b38b1–0x101b38ce. The visual cast at 0x101b2f89–0x101b3067 uses the same length. |
| WDF range 500 m | The load at 0x101a40df retains the definition value. The two casts above use their own constant. |

In mount coordinates, 0x101a4c9a–0x101a4d36 accepts `0.001 ≤ d² ≤ 22500`, `z ≥ 0` and `z² ≥ 0.5d²`. Starting at 1 (0x101a49b6), 0x101a4d3b–0x101a4dd0 takes the last equally good or better score `q = (57.7x² + 3y²) / z²`. 0x101a4ddf–0x101a4f58 blends `(1−q) offset + q d bore` and adds 0.6 world Y for VHCL/PEDO. 0x101a4f6f and 0x101a5007 transform and normalize. Without a match 0x101a5030–0x101a5074 retains local +Z. Obstruction is tested on the resulting ray.

**Turret solver.** 0x101a457f–0x101a46c7 supplies the target at +0x118 or requests rest. 0x101c830b–0x101c8437 sets yaw limits ±π and pitch limits with float bits `be860a90` and `3f490fd9`. 0x100898c9–0x100899bf resolves the current target center in the rotating frame, normalizes and skips `1−forward ≤ 10⁻⁵`. 0x100899ee–0x10089ac9 caps angular yaw and the normalized vertical component by their respective rates × dt. 0x10089b06–0x10089d5e adds, wraps and clamps. The shared solver now uses these residuals, with no velocity lead or fixed height correction.

**Contact.** The visual strip stores 0.05 at +0x1c in 20 entries (0x101b2a8e–0x101b2aa7). 0x10199a82–0x10199abb reads opposite edge offsets. The segment call at 0x101b38b1–0x101b38ce has no width argument. 0x100eb295–0x100eb2d1 and 0x100eba20 narrow candidates. 0x100ebf44 and 0x100ec050–0x100ec085 keep a strictly earlier fraction, with the root actor at 0x100ec6ff. No vehicle-over-building or player-over-peer preference appeared. The sim now compares pedestrian entry distances on the clipped segment and damages only the selected placement, closing a 0.35 m bleed into adjacent props.

0x101b38e7–0x101b397e stops at a VHCL with +0x378 mask 0x40 (`Energy_Shielding` at 0x1005d207–0x1005d222), calling 0x101cb230. Otherwise 0x101b3983–0x101b39e8 checks authority at +0x16c and sends one hit to 0x10079110 for 4800dt, or 60 per step. The visual timer seeds one step at 0x101b2bf5–0x101b2c25, extends via 0x101a525e → 0x101b3410 and retires at ≤ −0.001 at 0x101b33ac–0x101b33f0. The sim keeps one idle step and allows concurrent beams per owner.

**Charge retained.** 0x101a40e4–0x101a416b scales capacity by 40 to 200. 0x101a46cd–0x101a474b requires positive charge after subtracting 40dt. 0x101a4755–0x101a47d9 times notifications. Release adds `40 × rate × dt` up to capacity at 0x101a4816–0x101a48c4. A full hold gives 399 damaging steps, then stays empty until release. Refill takes 800 steps.

## L.A.R.S.

- 0x101b18b0–0x101b194c loads `guplink.wdf` (5 divisions, rate 0.15, damage 70000). 0x101b1c42–0x101b1d4c decrements cooldown and tests readiness. The sim now requests a local empty cue on attempted fire strictly within `0 < remaining < 1/rate − 0.5` (0x101b1c63–0x101b1d0d, constant 0x10233e8c). 0x101cb71f–0x101cb7bf further gates playback. 0x101b220d–0x101b22f3 starts the reciprocal timer and truncates the gauge.
- 0x101b1dd6–0x101b1e67 requires a fixed point or target. 0x101b1e7b–0x101b1f36 freezes `p + (2−lag)v` for a moving target. 0x101b1f43–0x101b2038 chooses the higher support/water plane and checks upward from +0.5 to +1000. 0x101b20d3 calls 0x1018a6f0. The reset timers at 0x1018abea–0x1018ad60 take 81 + 81 + 120 steps. 0x10079cca–0x10079dc1 excludes energy-shielded vehicles before the 64 m banded damage and impulse.

## Oil and fire

- 0x101b3bfc–0x101b3ca6 selects `gdoil.wdf` or `gdfire.wdf` (14 or 8 × 40 units). 0x101b435f–0x101b439e requires positive fuel after subtracting 40dt (0x102340c8). The 0.25 rate gates notification at 0x101b43a8–0x101b4422. Each fueled step updates the strip 0.5 m along the drop axis at 0x101b4513–0x101b461d or 0x101b474e–0x101b4912. Release clears the writer at 0x101b499b–0x101b4ad5.
- Fire 0x101a773b–0x101a84da and oil 0x101b831b–0x101b90be start three rows at longitudinal offsets 3.8, 1.9 and 0, sampling ±1.9 across at support +0.09. Adjacent rows yield two contact centers. Each strip lasts 15 s and expires strictly below zero (0x101a725c–0x101a727c, 0x101b7e6c–0x101b7e8e). 0x101a88fa–0x101a8b46 and 0x101b93fa–0x101b9639 start another at 16 rows or under 10 s remaining. Otherwise they append at most once per step when squared 3D separation reaches 3.61.
- Independent lists at 0x103a7e0c and 0x103bb594 test strict 3D distance < 1.5 m at 0x101a7370 → 0x101a87b0–0x101a88c8 and 0x101b7f80 → 0x101b92b0–0x101b93c8. No cross-ignition appeared in either path. 0x101a8526–0x101a8535 → 0x101aafe8–0x101ab012 prepends fire strips. 0x101a7396–0x101a73c0 returns the first contacting strip's driver, stored at 0x101a84ea and copied at 0x101a893d–0x101a894f. The sim now preserves that driver through extension and rollover. Optional `fire_strip` records creation order. Legacy ties keep input order.
- 0x100616ce–0x10061719 applies 4.5 s rear-wheel slip. 0x10061880–0x100618e7 tests Flame Shield mask 0x01 (0x1005d11c–0x1005d137) before type-4 burn, 900/s for 7 s with refresh at 0x10079691–0x100796cb. 0x100955b8–0x100955fa takes the PEDO death path on fire contact. No pedestrian oil response appeared there.

## Object quality and entity audio

**Texture quality.** 0x100ce1a5 sets offset 3. 0x100ce257–0x100ce268 loads `ldm_sq.def` (0x1026ff7c) via 0x100b3230 into the table at 0x102edd2c. Terrain uses offset 1 at 0x100ce297–0x100ce359. 0x100b375b–0x100b37df prepends 0x44-byte records. 0x100b4009–0x100b4131 fills ID, friction, rolling resistance, roughness, visual quality and damage at +0x24 through +0x38. 0x100b41cf–0x100b4310 and 0x100b435e–0x100b4375 supply particle and audio at +0x3c/+0x40.

0x1013dee9–0x1013df48 resolves material names via 0x100b43f0–0x100b44b4. The sim attaches shared records to SBX triangles using zero-based texture bytes 3 and 4, ASCII case folding and last definition wins. Unknown keys retain a neutral sentinel (0x100b45bf–0x100b4604), represented by `None`. Wheel sampling at 0x100cc4c6–0x100cc4f3 via 0x100de4ed → 0x100e7d60 keeps road/terrain material (0x100e0e69–0x100e0eff) when higher STRU support changes height and normal (0x100e187d–0x100e18bb).

**Impact sounds.** 0x100ce12c → 0x101f8390 loads `entaudio.def`. 0x101f89cf–0x101f8a57 transposes `Surface_Sound` by entity type. 0x10080411–0x1008042e resolves `Surface_Audio_Type` into +0x1f4. 0x101f81ab–0x101f823a looks up the event and sound at +0x20. Slug calls at 0x1019f6aa, 0x1019fe81 and 0x101a06bf reach `Weapon_Collision` at 0x101be350–0x101be395. 0x101d0698–0x101d080e handles `Collision` above 5 with a bumper override. The sim carries placement identity across mesh, box and breakaway hits for slug cues and reads the pedestrian collision entry for rams. Alternate clips use the existing positional sound event.

**Archive probe.** A disposable test loaded all five WDFs, 24 object records (friction 2, zero resistance and damage, Dirt audio), 13 weapon and 11 collision entries. Metal resolved to `wmgr1.wav`, glass to `ricochet.wav` and pedestrian contact to `phitvehi.wav`. Resolved triangle counts were 2,794/10,466 in t25, 10,413/15,970 in m12 and 56/6,382 in t09.

## Limits and verification

Vehicle boxes and their rotated centers, mount dummies and the 1.15 m pedestrian sphere remain proxies. Roster order, mission-only actors, CTFB filtering, turret return to rest and network authority can differ. The standalone firing API has only its supplied target. Rendering, mixer gating and general vehicle crash playback were outside this sim pass.

All Rust commands ran in disposable `i82-builder:latest` containers on `dave@192.168.1.252` with separate Wave 119A staging and target directories. The five deterministic tests cover laser assistance and turret residuals, first contact, uplink cue boundaries, overlapping strips and surface lookup.

- `cargo fmt --check -p i82-sim` and `cargo clippy -p i82-sim --all-targets -- -D warnings` passed.
- `cargo test --locked -p i82-sim` passed all 353 tests with zero failures or ignored tests. There were no doctests.
- Native debug, native release, Node 18.20.4 and Chromium 156.0.8078.159 produced identical ordered `MISSION` and `DAMAGE` rows. A disposable wasm32 test harness exported the same fixtures and forwarded their print calls. Each export ran in a fresh instance.
- `wave119_` alone produced 11 rows, 469 bytes, SHA-256 `ed4c3cc7fdfc204ef4c96969ad2185b31ddeb583fb1d215cc64989c458f13be2`. Adding `wave108_energy`, `wave108_flame_trails`, `wave98_fire_mine`, `wave98_patch` and `wave105_shields` produced 59 rows, 2,365 bytes, SHA-256 `389a77c7e4d8e933d17e27308c53d31a15187c530e4b62d35d541ae015ea7321`. These comparisons cover the fixture outputs only.
