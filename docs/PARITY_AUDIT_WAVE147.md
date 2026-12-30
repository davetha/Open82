# Wave 147A — Headlights, custom solo drivers, water entry and hill braking

Wave 146 baseline `53542826c58c718d5fc9d01702e6cf45aafdcbe2`. Static x86 disassembly and archive inspection establish the retail behavior below. The tests exercise the port. No live retail rendering or photometric measurements were taken.

* A car has two headlight flares and one projector at the left lamp. Only the locally controlled car casts the pool. The texture has 25° horizontal and 15° vertical half-angles. The separate circular light fades between 25° and 37.5°.
* The custom solo roster selects the five existing tactic rows directly. The default roster loader and its aggression encoding stay intact.
* The powered player can select reverse with the rear wheels locked. The previous port prevented this. Water drag already follows the wheel code. No depth-driven engine cutoff or restart was found in the traced paths.

## Evidence and address convention

VAs, field offsets and file offsets are hexadecimal. For this unpacked PE32, subtract the image base `10000000` from a cited code or initialized-data VA to get its file offset. Runtime pointers describe memory. Archive offsets are absolute from the start of the named ZFS. Counts, row indices, script PCs and physical units are decimal.

| Input | SHA-256 |
|---|---|
| `.game-data/re/i82sim.unpacked.dll` | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| `.game-data/i82/i82.zfs` (1,547 entries) | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |
| `.game-data/i82/tga.zfs` (487 entries) | `8554fe2bf28f852166bebad6c4d5f012e634021541ac78815695c84761fae891` |

Read ZFS3's first directory pointer at +18, the next pointer at each block's +0 and 36-byte entries from +4. Each entry has a 16-byte name, absolute payload offset at +10 and size at +18. These hashes cover the stored payload only.

| Archive member | Directory entry | Payload | Bytes | SHA-256 |
|---|---|---|---:|---|
| i82 / colightn.sbx | 55f248 | 687e38 | 42,426 | `78ddd7fad19f171fe7dc872950a7b35f63496d99c0026f54f884112c00fd663d` |
| tga / litebeam.tga | afb4d8 | 169e0c8 | 12,332 | `52a9352e88aca4f9892f94cd0a8e4b40bbbfb59cef8685bb330effd627e4fca3` |
| i82 / editplyr.ldl | 782c10 | 847c78 | 7,633 | `88ac44d77a41d90f15da66ba5b12c8db44b00eb6c3050d0877232403534bacd2` |
| i82 / strings.ldl | 1132000 | 122fdc0 | 56,013 | `c57df871abdbef8deb4b9d03463ec9ada5497ee9d4f7cf393e6b14b1079c7b00` |
| i82 / t16.slc | 155a5d0 | 164e690 | 97,036 | `675d624e11cfb6bfbef5ab9520005b568247f8c4cf7410f946d81c643d50bf7a` |

## R4 — Projector and flare construction

| Operation | VA | DLL file offset | Evidence |
|---|---|---|---|
| Resolve left socket | 1005762b–10057642 | 05762b–057642 | Lookup `HLGTL` (1026ccec) via 1010e5a0. A null result skips to 100578df. |
| Allocate and construct | 10057648–10057687 | 057648–057687 | Allocate 90 hex bytes. Push −1, 30f, 50f, 60f, node, 3, 0 at 10057668–1005767f. Call 101136c0 with arguments in reverse push order. |
| Store and attach | 100576ba–100577d2 | 0576ba–0577d2 | CAR +81c receives the projector. +24 starts off, +50 is −1.0 as f64, +25 is one. Registration at 10057791 and attachment at 100577d2. |
| Flare objects | 10057819–10057973 | 057819–057973 | Left flare → CAR +840 at 1005784c. Resolve `HLGTR` (1026cce4) at 100578e1, right flare → +844 at 10057973. |
| Color and texture | 1011373d–101137d2 | 11373d–1137d2 | RGB +2c/+30/+34 = 255f each, coefficients +40/+44/+48 = 1f. Texture −1 resolves `litebeam.tga` (10274cf0) via 1017e350 into +38. |
| Range and geometry | 101137db–10113821 | 1137db–113821 | +20 = 60, +1c = node, +7c/+80 = 50/30 full degrees, +74/+78 = sines of half-angles. |
| Projector transform | 10116129–10116156 | 116129–116156 | 1011612f and 10116141 divide one by +74 and +78. The following −0.9 × range term supplies −54 to the transform. Range remains 60. |
| Circular attenuation | 10113b60–10113c0f | 113b60–113c0f | Normalize channels by 0.5 / (255 × range²). Store the inner and outer cosine thresholds at +84/+88. |
| Accumulate light | 10114903–10114aed | 114903–114aed | Transform the forward axis, reject points outside the sphere, test the forward dot product and scale the additive contribution. |

CAR +818 is cleared at `1005705c`. The initialization path supplies no second projector there. The later calls at `10057a7e/10057e12` belong to the blue/red `CLGT` lights. In 608 SBX entries, 34 contain each headlight suffix. For example, `colightn.sbx` contains `COL1HLGTL` and `COL1HLGTR` with the suffixes at archive offsets `68f640/68f69e`. Read past the terminated name and three i16 indices. The local bases are identity and the translations are approximately `(+0.679148, 0.773745, 2.734842)` and `(−0.701812, 0.773745, 2.734842)`. These are model-specific. The suffixed LOD occurrences at `68b3f6/68b455` do not imply extra lamps.

### Two angle calculations

1. **Texture projection.** `101137de–10113803` multiplies each full angle by f64 `10230cf0` (0.008726646502812704) and calls `1020ec70` (`FSIN` at `1020eca2`). The stored f32 values are 0.42261827 and 0.25881904. The reciprocal scales at `10116129–10116144` are 2.36620164 and 3.86370325. `10114b54–10114baa` checks +25, receiver +38 and [102edd18]+16e before dispatch through vtable `10230d98` slot +30 to `10115d50`. The node transform comes from `1010e6e0` at `10115f82`. UV construction uses 0.5 at `10116775/10116864–1011687f`. The 64×64 type-2 BGR24 image has grayscale RGB, no alpha, 142 distinct levels, a white center and black corners. Of 4,096 texels, 1,375 are white and 1,432 are black.
2. **Circular light.** `10113bba–10113c0f` takes the larger full angle, scales by `10230cf8` (0.008726646) and applies cosine via `1020ed20` (`FCOS` at `1020ed52`). The second cosine uses a further ×1.5 from `10230d00`. `10114a2c–10114aa4` interpolates in cosine space. See also `10115219–10115288`. With full white channels, distance d and forward angle θ, the contribution per channel is

```text
0.5 × max(0, 1 − d²/3600) × clamp((cos θ − cos 37.5°)/(cos 25° − cos 37.5°), 0, 1)
```

### Switch, power and damage

| Operation | VA | DLL file offset | Result |
|---|---|---|---|
| Initialize and toggle | 10056837/10056844, 10060047, 1006a3e0–1006a40e | 056837/056844, 060047, 06a3e0–06a40e | CAR +51c requested and +51d effective both start false. Input toggles the request via slot +190. |
| VM and wire | 1000d697, 1000cce3, 100587b0/100587f0, 10067308/100665c0 | 00d697, 00cce3, 0587b0/0587f0, 067308/0665c0 | `setLights` and `isLit` use +188/+18c for the request. Packet mask 2 carries the same switch. |
| Power test | 1006a4a0–1006a559, 1006a632 | 06a4a0–06a559, 06a632 | Require +51c, engine at CAR +3b4 with +64 nonzero, +61 clear and +68 set, and CAR +19c bit 20000000 clear. Store +51d. |
| Local ownership | 1006a63e–1006a767, 100d8612 | 06a63e–06a767, 0d8612 | Compare the car with [102edd1c]. Enable local +81c via +24 and reset timer +50 to −1. Nonlocal projector is disabled. |
| Both flares | 1006a7b2–1006a81e | 06a7b2–06a81e | Each existing flare receives the effective state at +178, including remote vehicles. |
| Local switch-off | 1006a6a5–1006a6c2, 101101c0, 10110018–101101ab | 06a6a5–06a6c2, 1101c0, 110018–1101ab | Zero delay, channel rates 8/10/12 at +40/+48/+44. Decay each x to max(0, x × (1 − rate × dt)), stepping at most 0.05 s. Disable when the maximum channel drops below 2. |

There is no front-armor threshold in this state computation. Engine failure, a stall or destruction can extinguish both lights. The request survives a temporary power loss. `VehicleState::headlights_lit()` evaluates the gate using the existing engine predicate and wreck flag. This query is instantaneous. The optical decay above belongs to presentation.

### Map and script evidence

`bindings.def` at `56d2c8` binds `Headlights On/Off` at `56d414` to L. None of 34 MSA files contains a case-insensitive `night`, `headlight` or `auto_light` token. For example, `m05.msa` at `c65d10` has `light_ambiant` 0.30 at `c65eec`. The CAR initialization and update paths above contain no ambient threshold.

Decoding the eight-byte instructions in 21 SLCs gives 47 static `setLights` sites (opcode 13, command 103) across 17 Trip scripts, including shared code at PC 182. Runtime execution depends on script branches. `t07.slc` has PCs 182, 4776, 4859, 5004, 6025 and 6245, with PC 4776 at `14d67b0`. In `t16.slc`, PCs 7459 and 7486 at `166491c/16649f4` pass 1 then 0 for the same actor. Both training scripts and both arena scripts have zero such calls. `mbrawl.slc` at `fd0e78` has 3,804 instructions from `fd378c` and `mpotat.slc` at `fea508` has 4,070 from `fece1c`. The evidence supports explicit switches and scripted choices. No generic night-map auto-on rule was found.

## Wave 147B host hooks

| Hook | Host behavior |
|---|---|
| Attachment | Spawn one `SpotLight` at the resolved `HLGTL` transform. Aim down the node's local +Z in car space, converting to the renderer's light axis. Inherit chassis pitch, yaw and roll. Retail skips a missing left node. Any recentering, downward aim or missing-node fallback is a host choice. |
| Light | `color = Color::WHITE`, `range = 60.0`, `inner_angle = 25.0_f32.to_radians()`, `outer_angle = 37.5_f32.to_radians()`. Host settings are `shadow_maps_enabled = false`, `intensity = 2_800_000.0` on and `0.0` off. The DLL specifies additive color. It supplies no lumen conversion. |
| Surface and flares | Remove the crossed-quad beam. Keep the two separate headlight flares. A circular spot approximates the angular falloff. Exact surface projection would also require the grayscale `litebeam.tga` mask, the two reciprocal sine scales and the retail attenuation above. |
| State | Gate the pool on the locally controlled vehicle and `v.headlights_lit()`. Gate both flares on each vehicle's effective state. Keep `v.headlights_on` for scripts and packet bit 1. A host using instantaneous intensity omits the local off fade. |
| Custom solo opponents | Pass an ordered slice of `i82_sim::CustomBotConfig { name, vdf_file, team, aggression }` to `SimSession::set_custom_ai_roster(&bots, vfs)`. Submit rows 0–4 directly. Use the existing `set_solo_ai_config` client path for the standard lineup. |

## M4 — Five per-driver profiles

In `editplyr.ldl`, `playeraggslider` is at `848e1c`, with minimum 1 at `848e7d`, maximum 5 at `848e8d` and five LEDs at `848eae`. The localization offsets below are in `strings.ldl` within `i82.zfs`. Wave 146 documents how the shell stores a zero-based CFG value. The VM's one-based `setAgg` subtracts one at `1000baaa–1000bb25` (file `00baaa–00bb25`) through actor +2dc → +1c → word 0. The initial value at `100256ea` is row 4. The +0c gun-skill field at `100256fd` is separate.

`100250c0–1002519b` (file `0250c0–02519b`) totals each weight row. `100253e0–10025436` selects a profile and `10025486` reduces the random draw modulo its total. The terrain and mesh tables are at `10242b1c/10246074` (file `242b1c/246074`). Read the tactic IDs at +1c and each weight row at +5c + 40 hex × row. The table omits trailing zeroes.

| API row | Caption | String offset | Terrain IDs 9, 4, 7, 8, 13 | Mesh IDs 10, 4, 7, 8, 13 |
|---:|---|---|---|---|
| 0 | Very Easy | 1238acf | 9, 4, 9, 1, 1 | 59, 0, 0, 1, 0 |
| 1 | Easy | 1238b01 | 8, 2, 5, 2, 1 | 49, 0, 0, 1, 0 |
| 2 | Medium | 1238b2e | 7, 1, 3, 3, 1 | 39, 0, 0, 1, 0 |
| 3 | Hard | 1238b5d | 6, 0, 2, 4, 2 | 29, 0, 0, 1, 0 |
| 4 | Very Hard | 1238b8a | 5, 0, 1, 5, 2 | 19, 0, 0, 1, 0 |

The new API uses the existing tactic selector and arena loadout rules. The first seven entries fill occupied non-player slots in order. Team is clamped to 0–4, with explicit zero preserved. Aggression above 4 selects 4. Trips, sessions with a local peer ID and sessions with remote vehicles ignore the custom call. An empty slice removes the solo drivers. Ordinary count changes still load `ais*.cfg` for added slots in their original order.

Reapplying an unchanged lineup leaves active tactics intact. An edit to the driver resets cached decisions and preserves vehicle damage and ammunition. Swapping the VDF rebuilds the chassis, weapons, specials and contact bonus while retaining slot ID, pose and score. Team changes and removals release objectives. Removals clear a matching target lock. `wave147_roster` checks names, VDFs, teams, the five actual controller profiles after a step, replacement, shrinking, the cap, disabling and the session guards.

## Water entry and recovery

| Stage | VA | DLL file offset | Evidence |
|---|---|---|---|
| Tile and probe | 100e4f30–100e4f4c, 100cc382–100cc431 | 0e4f30–0e4f4c, 0cc382–0cc431 | Tile +4c bit 800 marks terrain below water. Sample the uncompressed tire base. |
| Wet flag | 100cb439–100cb45b, 100cb4c1–100cb4ef | 0cb439–0cb45b, 0cb4c1–0cb4ef | Read wheel +218 xyz and clear +1d0. On a flagged tile, 100cb4d8 compares base Y with [102ee4c8]. Strictly below sets +1d0. |
| Wake and slip | 100cb50e, 100cb5c1, 100cc0dd–100cc0ea, 100cc010–100cc01c | 0cb50e, 0cb5c1, 0cc0dd–0cc0ea, 0cc010–0cc01c | Detail above 0.01 and squared 3D travel above 4 gate wakes after wet detection. A wet wheel clears the skid latch. |
| Resistance | 100564c0, 100cafea, 100cced8–100ccf5d | 0564c0, 0cafea, 0cced8–0ccf5d | Wheel +238 = 20. Wheel velocity +224 has its Y component zeroed. Material +2c supplies resistance, with 1 for missing or below 1e−5 (1023004c). |
| Drag and hold | 100ccf6c–100cd0fd, 1006473c–1006479b | 0ccf6c–0cd0fd, 06473c–06479b | Wet multiplies rolling drag by 20 (10230054). The extra unpowered hold term is added separately. |
| Engine | 1007cbcd–1007cd08 | 07cbcd–07cd08 | The engine path uses power and drive state. It has no water-plane comparison or depth timer. |

For each supporting wheel, subtract `(20 × resistance × wet_factor + hold) × (vx, 0, vz)` in wheel coordinates. The wet factor is 20 or 1. Hold is 0 while powered and 0.1 × mass otherwise. An unsupported submerged wheel can start a wake before it develops tire force. Exiting water clears the multiplier at the next probe. No additional deep-water drag, engine stall or timed restart was evidenced, so the solver stays unchanged. `wave147_water` enters at 12 m/s, compares dry, 0.5 and 40 m water planes and checks dry exit against a copy with the previous wet flag cleared.

## Steep slopes and reverse under handbrake

| Stage | VA | DLL file offset | Evidence |
|---|---|---|---|
| Direction | 1005fe7f–1005fe85, 100ff70c, 100ff7bf–100ff864 | 05fe7f–05fe85, 0ff70c, 0ff7bf–0ff864 | CAR +524 mode 1. Speed outside ±4 m/s (±0 unpowered) selects direction. Inside the inclusive band the signed pedal must cross ±0.4 (10230818/1023081c) to change +52c. |
| Centered pedal | 100ff864–100ff8c0, 100ffa87–100ffaf9 | 0ff864–0ff8c0, 0ffa87–0ffaf9 | Retain direction. Return −1 through 1 m/s, then (abs(speed) − 4) / 3 using 10230820/24/28. Split into drive and service channels. |
| Independent lock | 1005fe90–1005fff2, 10060019, 1006280c–100628a9 | 05fe90–05fff2, 060019, 06280c–0628a9 | Service brake passes the power and damage thresholds. +514 carries the handbrake independently. Negative +52c selects reverse at the engine before wheel updates (1007cd73–1007cd82). |
| Wheel routing | 1006297e/100629cb, 10062a1f/10062a78, 100cc63d–100cc65f | 06297e/0629cb, 062a1f/062a78, 0cc63d–0cc65f | Front calls receive lock zero. Both rears receive +514. Wheel +198 is the lock flag. |
| Drive and braking | 100cca1d–100cca25, 100ccd20–100ccdde | 0cca1d–0cca25, 0ccd20–0ccdde | Locked wheels skip drive. Override pedal to one and clamp −0.3 × pedal × limit × local Z speed to ±limit, where limit is brake torque / radius. |
| Grade | 100ccbc6–100ccc58 | 0ccbc6–0ccc58 | Multiply active longitudinal grip by max(0, k × normal.y + 1 − k), k = f32 bits 40eece54 (7.4626865). Grip reaches zero near 30.003°. |

Previously the port suppressed the player's reverse command with the handbrake down, leaving the front axle on service braking. The new test reproduced first gear at +2 m/s before the fix. The powered handbrake path now requests reverse and applies the centered-pedal rule independently of rear lock. Under normal traction the engine stores the selected gear at `1007ce87`. During free revs a reverse request at `1007cec3` skips that store, so the displayed gear can lag the command. AI retains its own signed controls. This change leaves ordinary driving, the existing near-rest parking stabilizer and the tire solver intact.

`wave147_hill` covers 15.8° and 30.1° decks, front/rear force, skid latches, reverse gear after release, 0.4 and 4.0 and their next larger f32 values. Wave 66 now checks a stationary car held in reverse. Waves 67–68 compare healthy and failed service brakes to isolate rear grip on split surfaces. Waves 69–70 release the signed pedal at the changeover when a stop in first gear is intended.

## Verification

All Rust commands ran in `i82-builder:latest` on the disk-backed remote mirror `/var/tmp/i82-builder/work/w147a` with read-only game data, Rust 1.97.1 and Node v18.20.4. The local and remote `crates/i82-sim` trees had the same SHA-256 over sorted per-file `sha256sum` lines from the workspace root, `613c6dd12254c24171324f144c31ea972d9f4717456140e34420ff4c0d43f263`. Both included the pre-existing `weapons.rs` correction accepting a Vec3 tracking origin, needed by the Wave 146 callers.

* `cargo fmt -p i82-sim --check` passed.
* `cargo clippy -p i82-sim --all-targets -- -D warnings` passed.
* `cargo test -p i82-sim` passed 504, failed 0, ignored 0 and filtered 0.

The disposable replay adapter appended `wave147_hill`, `wave147_lights`, `wave147_roster` and `wave147_water` to the Wave 146 list (SHA-256 `50fbb5cb04ba57f1a0663c9993dc233e90ff0688b809187a100affdafbf54060`). The new ordered list hashes to `c3194b70ea48ad8ecb49dcf63c6b027fbac87bc6f6878644cb833b0bb3d38bb7` and the supplemental list to `96d5259f112acd81abe2e8def5c630b6d367a2e41dae541b3f09e10be7186080`. Native debug and release used ordered test filters with `--test-threads=1 --nocapture`. Wasm debug and release used `cargo rustc -p i82-sim --target wasm32-unknown-unknown` with `--cfg test` in a separate adapter copy and a fresh instance per fixture. Only LF-terminated replay lines beginning with `MISSION `, `DAMAGE `, `Trip ` or `t06 ` enter the captures.

All four main and supplemental captures compared byte for byte. Removing only lines containing ` w147 ` reproduced the Wave 146 main hash in each runtime.

| Capture | Fixtures | Rows | Bytes | SHA-256 in all four profiles |
|---|---:|---:|---:|---|
| Wave 147 main | 173 | 427 | 29,351 | `d4e20556b7cb1c07a0dfd42220b41ae4e175edceb901e4f0fb73b10e48acbd49` |
| Inherited main | 169 | 423 | 29,165 | `14a57e2390df3ef2588353c74fc8d5513c0ee387092baa047c15070c9afdd6b8` |
| New rows | 4 | 4 | 186 | `0947137f89000b76552e74a8c403577233c4f588bab49a11c79af68aaf892a6a` |
| Inherited supplemental | 6 | 13 | 389 | `f810477a86d5af73225782f512d3a3f5c15e4cfb4fed8e75ce3b41b7a5cb35f1` |

```text
DAMAGE w147 hill [3fe5c36c, 40064f30]
MISSION w147 lights [true, false, false, false, false, true]
MISSION w147 roster [0, 1, 2, 3, 4] 2
DAMAGE w147 water [413ffd38, 413feb9c, 413feb9c]
```
