# Vehicle physics, arena collision and handling audit

**Fix surface selection and zero-grip clipping first.** Both change acceleration on real terrain. Then fix which polygons can support the car, separate impact detection from wheel contact, and restore the DLL’s within-step collision retries. Tuning the spring constants first would compensate for errors elsewhere.

This is a static comparison of the unpacked x86 DLL and the current source, with independent in-memory decoding of the shipped archives. **DLL** denotes a traced branch or constant. **Probe** denotes an asset measurement or calculation using the port’s rules. **Risk** denotes a predicted driving symptom. No retail replay, compiled Rust test, or live driving session was run. File references below are relative to `crates/i82-sim/src/` unless qualified. All addresses are VAs.

| Priority | Finding | First change |
|---|---|---|
| P0 | Terrain texture slots select unrelated grip, drag and damage | Resolve texture IDs through `terr_sq.def` and preserve the material through a deck hit |
| P0 | Zero traction allows uncapped drive and brake requests | Saturate against the current tire limit, including zero, before setting skid flags |
| P0 | Overhead surfaces can lift or reverse a jumping car | Use the actual probe Y, separate support from solids, and guard the recovery snap |
| P1 | Wheel load, jump attitude and impact damage use different inputs | Restore local spring direction, test the two passes, and detect bottom-out and roof impact independently |
| P1 | Wedges, side impacts and stacked cars resolve incorrectly | Repeat contacts within the step and replace the cross-tick retry index |
| P1 | Gate timing and vertical proximity fail on specific geometry | Test the two m09 end gates separately and preserve moving-leaf collision |
| P1/P2 | Reverse, drift release, steering and small-car inertia diverge | Port the signed pedal branch, latch order and per-wheel geometry |

## P0 · Surface selection changes the entire handling baseline

**DLL.** At `0x100ce297` the terrain lookup offset is set to **1**. `0x100ce349–359` installs the table at `0x102ee148` and loads `terr_sq.def` (string `0x1026ff70`). The parser packs two ID bytes at `0x100b3fa0–4009`. The MRM loader reads a 128-byte texture name, calls `0x100b43f0` at `0x100e9c0e`, and stores the returned pointer at texture +0x38. The lookup reads name bytes **[1] and [2]**, folds case, compares the word at record +0x24 and falls back to table +4 on a miss (`0x100b4401–44b4`). The ground query tries local overlays first (`0x100e0e69–0ed2`, call `0x100a8250`), then reads the quadrant texture’s +0x38. The later structure-hit branch at `0x100e188e–18bb` replaces height and normal only. Wheels read friction +0x28 and resistance +0x2c at `0x100ccc95` and `0x100ccf2f`. Resistance below 1e−5 becomes 1, then the normal multiplier is 20, with another ×20 on the flagged path (`0x100ccf4d–d027`).

**Port.** `crates/i82-formats/src/mrm.rs:511–515` returns the texture slot. `world.rs:824,844–870` uses that slot as one of six MSA surface indices or defaults to 1.9/0.03. It clamps resistance to 0.005–0.5 and multiplies MSA damage by four. `world.rs:912–918` then assigns every mesh 2.05/0.015 and zero damage while leaving the old index for other consumers. `vehicle.rs:1256,1390` publishes the last probe even if airborne.

**Probe.** Across 17 × 128 × 128 × 4 = **1,114,112** MRM quadrant entries, **97,128** reference slots ≥6. Comparing the base lookup for known IDs, **896,285 (80.45% of all entries)** disagree in friction or resistance. Another 6,151 lacked a matching ID and are excluded from the disagreement count. These are raw map entries, including inaccessible terrain, before road overlays and props. They do not measure time spent driving on each surface.

| Map, slot, texture | Count | Rust friction / resistance | DLL table ID and values |
|---|---:|---|---|
| m02 1 `trf_rf00.bmp` | 60,381 | 2.1 / .01 | RF 1.9 / .20 |
| m13 1 `tsm_sm00.bmp` | 62,455 | 2.1 / .01 | SM 1.0 / .20 |
| m13 0 `tsw_sw00.bmp` | 2,327 | 1.5 / .10 | SW 1.0 / **6.0** |
| a01 0 `TDY_DY00.bmp` | 51,792 | 1.5 / .10 | DY 1.7 / .50 |
| m01 12 `la_tnfl1.bmp` | 702 | 1.9 / .03 | A_ 2.1 / .01 |
| m09 0 `lvz0lnrd.bmp` | approach at (1518,944) | 1.5 / .10 | VZ 2.1 / .01 |

**Patch.** Precompute a material array per MRM texture at world load. Keep texture, physical material and audio identity distinct. Preserve the resolved material when geometry changes height. Remove the .5 ceiling on authenticated values. Implement the road override separately, tracing `0x100a8250` and the distinct road lookup `0x100a858e → 0x100b44c0`. Log unmatched IDs and verify the fallback before changing them. Test coasting and stopping on RF, SM, SW and DY, then an asphalt road across DY. At 20 m/s with four straight grounded wheels, SW alone gives 4 × 20 × 6 × 20 = **9,600 N** rolling force before aero, versus 160 N at .10.

## P0 · Longitudinal traction reverses at the cutoff

`vehicle.rs:1300–1322,1341–1351,1575–1599` requires `f_active_long > 1.0` to clip. At zero grip the else branch delivers the entire requested drive or brake. The brake may subsequently hit the **lateral** circle. Drive bypasses that circle. Near-zero loads can therefore produce more acceleration than a loaded tire. A separate prop-only floor of **.55** gives powered climbing where the same terrain grade has none.

**DLL.** `0x100ccbc6` loads immediate `54 ce ee 40` = 7.4626865. `0x100ccbd0–cc07` computes `max(0, 1 + 7.4626865 × (normal.y − 1)) × N_eff`. `0x100ccc0f–cc58` selects grip or skid from +0x19a, clips the signed request even at zero, then `0x100ccb10–cb85` sets +0x199/+0x19a **after** clipping if the request changed and either this is drive or wheel speed² > 1. The already clipped value is returned. Rust substitutes skid grip immediately on first saturation and computes the brake’s lateral limit before updating the latch. The DLL reads the latch again at `0x100cce0e` after braking.

**Patch.** Share one drive/brake saturator. Compute `limit = max(0, active_mu × N_eff × slope)`, return `request.clamp(-limit, limit)`, update flags on a changed request and re-read the latch for lateral force. Remove the prop floor together with the spring-direction fix below. Keep drive in pass 1. Keep the pass-2 circle limited to lateral and brake.

**Tests.** m10 at XZ (1796,1812) has terrain Y 62.425, normal Y .8360 and no covering mesh floor. Request ±4,000 N there and expect zero longitudinal tire force. At .9 expect a factor of .25373. On a level wheel with 5,000 N grip and 4,500 N skid, a 6,000 N request returns 5,000 on first clip and 4,500 while latched. A steep ramp can still launch a car using entry momentum.

## P0 · Separate a support query from a solid contact

**DLL.** `0x100cc491–cc4e5` passes the full-droop probe XYZ, including the same Y later subtracted at `0x100cc52a–533`. `0x1006085e–887` passes the transformed corner XYZ. Both request structures. `0x100de4c0 → 0x100e7d60` forwards coordinates. At `0x100e1697–16be` the ray runs from query Y +1.50 to terrain Y −1.50 (`0x1023029c`). Active objects must pass STRU +0x248 or CTFB (`0x100e1730–1811`). Gate objects also report STRU at `0x10086c96`. AABB and polygon tests are called at `0x100e1840/187d`. Only a **strictly higher** hit replaces the current height. No six-metre drop limit appears in this path.

**Port and minimal changes**

1. `vehicle.rs:1248–1259,1464–1467` passes hub Y +.35 and corner Y +.50. Call `sample_ground(full_droop_probe)` and `sample_ground(cworld)`. On a level Lightning, the wheel currently admits decks **2.284 m** above vehicle origin versus **1.308 m** at nominal ride height. The +1.50 constant itself is correct.
2. `world.rs:337–404,589–625,881–918` promotes all eligible mesh faces with |ny| ≥ .60 to support and flips negative normals. Carry a separate support flag from Driveable/CTFB. Keep BSP solids even when ineligible for support. The two STFs `a_49ntst1` and `a_49tnst1` use the **same** SBX but only the former is Driveable. Cache eligibility per instance. Require `h > best` with best initialized to terrain, dropping the −.15 allowance. Keep signed faces for overhead collisions. Avoid a blanket negative-winding deletion until the polygon sidedness is verified.
3. `world.rs:888–889` drops entire colliders when query Y > max Y +6. This primarily affects high probes, spawn, egress and discontinuous motion. A normally falling wheel still sees the deck before compression. Cull by segment overlap with the collider’s Y interval. Check `lib.rs:321–322,381–382,884,1577` separately from wheel probes.
4. `vehicle.rs:1698–1705` raises the origin when the chosen floor is 1.15–2.00 m above it, even while rising. `world.rs:938–1002` tests walls only and discards vertical response. Require a previous above-deck position and downward crossing for deck recovery. Sweep roof corners upward against solid undersides and cancel inward normal velocity. Keep terrain recovery separate. The ceiling safeguard is a proposal. The DLL ceiling algorithm remains unverified.

**Reproducible layers** measured at world XZ in metres. Heights are rounded. The probes measure geometry only.

| Location | Terrain and mesh Y | Failure to test |
|---|---|---|
| m04 (2224,1984), `a_swrbb1` | 40.75, underside 58.75, deck 60.75 | Rising origin Y 57.0 queries through 59.0 and can snap to 58.50. A query at Y 69 misses the whole bridge because max Y is 62.75. |
| m01 (1031,2000), `aaebdmo4` | 130.90, 146.55, 149.75, 165.75, 167.25 | Test lower route, landing and roof crossing independently |
| m03 (449.5,656), `a_mlrfcp1` + sign | 10, downward face 15, sign 20 | A rising roof can receive upward spring force from the ceiling |
| m08 (1680,1296), `a_micrf1` | 1, downward face 46.75 | BSP-only ceiling becomes ground at altitude |
| m01 (1519.67,1868.44), `a_49hngr` | 130, 152.22, 152.66 | Keep the interior open and the roof solid |
| m12 (2224,2368), `a_49tncp` + `aa49tndr` | 130, leaf 134.00/134.006, cap 145/162 | Disable the moving leaf alone and check tall trucks |

## P1 · Suspension, takeoff and impact

**Verified parameters.** `0x1005644a–5655a` passes a quarter of mass × gravity, .34 × tier spring, 1,000 × brake tier and 20 drag to all four initializers. Constants at `0x1022d27c/280/284` are .25/.34/1000. `0x100caf7f–cb030` uses each mount’s Y as radius R. With positive droop magnitude D = .34 × springs × R, stored offset = −D, up travel = .20R, k = .25mg/D, c = 1.5√(.25mk). Gravity is 19.6 at `0x1026c860`. The main formulas at `vehicle.rs:1207–1212` agree. A stock Lightning using mean R .43446 has D .19203, k ≈40,595 N/m and c ≈6,027 N·s/m.

- **Force direction.** `0x100cca0c–cca5b` constructs local (0, spring, clipped drive), multiplies by the steer basis +0x1dc and passes through `0x100645b0–646f5`. There is no .985 switch or .35/.65 blend here. `vehicle.rs:1353–1364` produces an abrupt backward component when the front wheels reach a slope before the chassis pitches. Use body Y. On a 30° uphill with a level body the current blend pushes backward by about .335 times spring load.
- **Compression.** At `0x100cc536–5fa` compression is nonnegative and visual motion is limited. `0x100cc682–716` differentiates actual compression for dt > .0001, stores history, and zeros nonpositive force. `0x100cc731–786` doubles force for **strictly greater** than max travel (x87 test AH,41h skips equality), returning excess travel. `vehicle.rs:1258–1282` adds .35 m excess cap, prop-entry history rewrite, ±12 m/s and 4.5mg per-wheel caps. A .20 m increase over 12.5 ms is 16 m/s before the cap. A prop landing at D can instead see zero rate. Restore continuous history after correcting support selection. Compare uncapped traces before relaxing protective limits. Align spawn/reset at lines 683–704 and 809–822, including stale `prev_wheel_on_prop`.
- **Bumpers.** `0x10058c34–8cc1` verifies .06/.06/.16/.08 margins. `0x100594e5–5987c` builds and copies eight corners. **`0x100598a2` writes zero to local Y for indices 0–3**. `0x1006081c–841` skips those four unless bit 0x20000000 is set. Keep the intact roof-only mask. Set wreck underside Y to zero instead of bbox minimum (`vehicle.rs:1441–1465`). `0x100563ca–56448` writes k = 1.22mg, c = 3√(mk) to all eight records. `0x10064977–64b50` skips negative force, reflects an inward velocity as .2(v − 2n(v·n)) for **pen > 2**, and lacks Rust’s ±15 and 6mg caps. Scrape constants .01 squared speed, 4, 20 and .05 at `0x10064e57–ea2` and the 2 m/s, .8 speed guard at `0x100651db–65208` broadly agree with lines 1484–1501 and 1676–1679.
- **Landing.** `0x10062f97–63094` tracks airborne state separately. `0x10062958–62ab8` chooses the largest **positive excess travel** returned by the wheels. `0x10062ad3–b2c` takes that wheel’s normal. A positive corner penetration overrides it at `0x10062c74–ccf`. Either flag reaches `0x100630a5–c3`. The local once-only guard is initialized at `0x1006253a`, checked at `0x10063134` and set at `0x10063616`. Rust lines 1389–1439 check only the first grounded frame and average normals before testing corners. A soft first touch followed by bottom-out can miss damage. A flat inverted roof strike cannot enter this branch because line 1261 requires up.y > .15. Evaluate the deepest contact after both loops, once per outer update. Keep the 30 m fall, closing >20, inverted speed >10 and ×5 terms (`0x100630d8–6322c`). At 25 m/s inverted, the extra term alone is 1,875.

**Time integration.** `lib.rs:31,2296` advances every vehicle once per supplied step, nominally 1/80 s. `0x10054fe3–550aa` initializes 1/40 and caps from .1 s. `0x100625ae–62634` computes min(cap, trunc(dt × rate)+1) with 80 player, 40 others. `0x1020eddf–edec` selects truncation. For an input dt of .025 that means **three player and two other substeps**, conditional on those initialized caps. This does not establish the live distribution of incoming dt. Instrument before changing the global clock.

`0x10100435` selects mode 1, `0x101057fc/5806` installs `0x10105890/5970`. The two evaluations use a full-step predictor then a derivative-only predictor in pass 2 (`0x101058e7–594c, 0x101059c1–5a20`). Position derivative is velocity at `0x10100a74–a94`. For constant accelerations the position increment is h·v₀ + h²(a₁+a₂), versus Rust’s half acceleration contribution at `vehicle.rs:1681–1693`. Lines 1526–1539 also use a midpoint orientation. Compare one-step vectors before changing the substep schedule. Both DLL paths cap angular speed near 5 rad/s (`0x10100e04–e87, 0x101012a4–1327`). No blanket airborne pitch/roll decay appeared. Keep the cap and investigate launch torque first.

## P1 · Collision retries and contact geometry

**Correction to `docs/PARITY_AUDIT_WAVE40.md:63–67`, `docs/PHYSICS_RE.md:255` and `vehicle.rs:1755–1771`.** The counter increments through a register. A search for an in-memory INC misses it. The DLL can reach **passes 1, 2 and 3**. The table’s 1.0 entry is skipped on pass zero.

| VA | Byte evidence and control flow |
|---|---|
| `0x101d5846–5853` | Push 0, call sweep `0x101d1f00`, initialize [ebp−8] = 0 |
| `0x101d585a–5868` | Exit if the current contact count at `0x103bced8[slot]` is ≤0 |
| `0x101d586e` | `8b 45 f8 8b 4d f8 83 c1 01 89 4d f8 83 f8 03 0f 8d d5 07 00 00` loads old count to EAX and ECX, adds 1 to ECX, stores it, exits if **old** EAX ≥3 |
| `0x101d6044–6053` | `8b 45 f8 50 8b 0d 20 d5 3b 10 e8 ad be ff ff e9 02 f8 ff ff` pushes the incremented count, calls sweep and loops to `0x101d585a`. Sweep forwards it at `0x101d1f29–1f36` |
| `0x101d0d38–0d5e` | Impulse ×(pass+5)×.2. `83 7d 08 00 0f 8e ff 01 00 00` skips the kick for pass ≤0. Object, virtual-state and +0x21 checks can also skip it through `0x101d0e25` |
| `0x101d0e2b–0f5f` | Normalize the 3D position difference. `0x1027a580` contains `0000803f cdcccc3f 9a993940 66669640` in byte order. Eligible per-body kicks for passes 0–3 are **0, 1.6, 2.9, 4.7 m/s** |
| `0x101d11c9–1270, 0x101d194c–1a56` | Add vector to A and its negative to B, without an inverse-mass split. For a kick alone relative speed changes by twice its magnitude |

**Patch.** `lib.rs:2440–2479` currently sweeps once and carries overlap streaks across ticks. `vehicle.rs:1755–1771,1851–1865,1904–1915` scales no impulse and applies a mass-split 1 m/s on later ticks. Use a local 0..=3 loop, rebuild residual contacts each pass, break when empty, and apply factors 1/1.2/1.4/1.6. Preserve damage on pass zero (`0x101cff05, 0x101cffc1–fff5`, threshold 20, cap 60, factor 5). Deduplicate game events per pair. Apply kicks only to eligible unresolved pairs after verifying the object flags. Do not apply the ladder over four frames. Replace constant-kick assertions at `lib.rs:6052–6084,6540–6578`. Test a free pair that separates on pass zero and a constrained three-car wedge. Isolated eligible pass 2 gives 5.8 m/s relative change before other impulses.

**Geometry and walls**

- `vehicle.rs:1772–1808` flattens chassis axes, ignores bbox center Y and allows another 1.2 m of vertical separation. Two level Lightnings 2 m apart vertically have a .735 m body gap yet pass the 2.465 m broad check and can ram each other. Local +X is also reversed in pair centers (`right()` at lines 748–750 versus line 898). Use `position + rotation * bbox_center` and projected vertical intervals first, then oriented 3D contact axes for tilted vehicles.
- `vehicle.rs:890–937,1712–1728,1820–1862` chooses the deepest sphere push but sums unrelated normals, uses old CG and only linear closing speed for walls, and clamps horizontal arms to 1.48. `0x100a1eee` loads −1.6 for pairs. Static examples `0x101dcf0b/101e120b` write .2. `0x10102941–29b7` subtracts CG, transforms to local coordinates and clears local Y, then `0x101029ea–2a35` normalizes and scales to 1.48 (`0x102308a8`). Use the same winning contact for normal, push and point, compute v + ω×r at current CG, and test the normalized nonzero arm with rotated collision inertia. Keep a zero-arm guard. Preserve restitution while isolating these changes.
- `world.rs:934–986` suppresses a low wall based on expanded **rectangular** floor bounds and extrema, even when the triangle misses the closest XZ. Restrict suppression to a verified shared lip or barycentric deck height at the edge within tolerance, approached from above. Preserve the vertical back face from below. `world.rs:1004–1052` resolves boxes in XZ only. A landing inside a large box takes the nearest side exit. Use swept support/underside contacts for solid boxes before side correction. The 14 `aagyrpt1` bases are distinct from the pads and each has a roughly 12.19 × 4.44 × 12.19 m box.
- `pedestrian.rs:145–151` passes feet +.9 to a function that adds another .85 to the center. Wall checks begin 1.25 m above feet and end at 2.60 m. Pass feet directly or make the API explicitly center-based. Exercise a one-metre rail while walking and a jump underneath a deck.

## P1 · Arena inventory and gate behavior

**Coverage.** Parsed 5,210 file-bearing Object_Header records, including 5,144 STFs, across 17 MSAs. All 237 placed STF names resolved to 233 distinct first-geometry SBXs. Counted transformed faces after the port’s ancestor filters, animation split, degeneracy and height rules. **569 Driveable placements across 32 definitions, 47 Gate_Object placements, 41 moving gate instances.** No missing geometry or mesh-to-box fallback was found among these targets. A further 1,498 non-Driveable mesh placements supplied 67,901 candidate floor faces in the reconstruction. These are potential support errors. Actual snag frequency is unknown.

D includes CTF bases (one each of `a_ctfba1/2` in every m-map, plus 3/4 on m02). G counts all gate declarations, including six static stores. M counts placements using triangles, before splitting leaves. B counts individual STF boxes, excluding nine extra `t14bnk01.vdf` boxes on each of m01/m12. The last column lists **all other Driveable and Gate_Object** stems, dropping only the common `a_` prefix where present. No multiplier means one.

| Arena | D | G | M | B | Stems |
|---|---:|---:|---:|---:|---|
| m01 | 53 | 3 | 214 | 3 | 49bnkr×2, 49hlp1, 49ntst1×42, aa49tndr×2, aaebdmo4×3, aaedrjp1, aagyrpt2×2 |
| m02 | 6 | 0 | 6 | 335 | aagyrpt2×2 |
| m03 | 48 | 15 | 459 | 18 | mldpd1×12, mldpt3×3, mlrfcp1×30, aagyrpt2×4 |
| m04 | 228 | 2 | 405 | 19 | swpip1×12, swrbb1×8, swrbg1×2, swrm02, swrm03, swrmp1×2, swtcc1×4, swtcp1×3, swtnc1×10, swtnd1×58, swtnl1×39, swtns1×67, swtnx1×4, swtny1×15, aagyrpt2×2 |
| m05 | 3 | 0 | 38 | 98 | aagyrpt2 |
| m06 | 7 | 0 | 16 | 74 | 7472, eramp1×2, aagyrpt2×2 |
| m07 | 48 | 0 | 55 | 9 | eramp5×4, vctlr1×3, aaebdmo3×36, aaeptwr1×2, aagyrpt2 |
| m08 | 2 | 0 | 192 | 40 | CTF only |
| m09 | 19 | 2 | 29 | 1 | swtnc1×2, swtng1×2, swtns1×14, aagyrpt2 |
| m10 | 10 | 0 | 10 | 1 | eramp1, eramp5×2, aaebdmo4×4, aagyrpt2 |
| m11 | 16 | 0 | 16 | 45 | eramp1×2, eramp3×2, eramp5×2, aaebdmo4×6, aagyrpt2×2 |
| m12 | 15 | 6 | 86 | 3 | 49bnkr×2, 49hlp1, aa49tndr×4, aaebdmo4×6, aaedrjp1×2, aagyrpt2×2 |
| m13 | 12 | 0 | 12 | 1 | aaebdmo4×9, aagyrpt2 |
| m14 | 48 | 15 | 430 | 17 | mldpd1×12, mldpt3×3, mlrfcp1×30, aagyrpt2×4 |
| m15 | 48 | 0 | 55 | 9 | eramp5×4, vctlr1×3, aaebdmo3×36, aaeptwr1×2, aagyrpt2 |
| a01 | 3 | 2 | 8 | 439 | eramp3, eramp5, strge1, aaedrjp1 |
| a02 | 3 | 2 | 37 | 402 | eramp3, eramp5, strge1, aaedrjp1 |

**Solid interiors.** m01 and m12 each have six `a_49hngr`, one `a_uhng01` and four `a_49tncp`. m01 also has 23 `a_49tnl1`, 35 `a_49tnst1`, 20 `a_49tnds1` and four `a_mitds1`. m08’s BSP-only mine pieces include `a_mitnl1/mitns1/mitds1/mitnx1/mitny1/miten1` ×12/10/9/8/3/1 and 66 `a_micrf1`. All 54 floor candidates in the local `a_mitnl1` geometry point down. m06’s two `a_stnnl9` also use mesh collision. Keep their walls when removing implicit support. Race boxes include 136/135 `a_efncm2` placements with two boxes each. Test their seams at oblique angles.

**Thin props.** The 2,068 mesh placements produce 101,429 floor candidates (67,427 negative Y before flipping) and 167,364 wall candidates. A further 1,072 placements produce 1,514 boxes. Of the remaining STFs, 1,425 follow the separate window/breakaway path and 177 have no qualifying solid. Among the latter, all 50 `a_ptpole` on m07/m15 have a .710 × 12.965 × .580 m mesh, and 31 `aastplt1` on m05/a01/a02 have a .634 × 14.84 × .584 m pole. Both fail the .9 m fallback width at `world.rs:337–349,764–775`. Test a direct strike before assigning a narrow solid or breakaway response. Avoid globally lowering the threshold, which would include decorative geometry.

**Ramp and pad probes.** Local SBX floor/wall counts below use the current .60 / .45 m rules. Slopes describe faces, including side or canopy faces, and need not represent continuous drivable paths.

| Asset | Copies | Floor / wall | What matters |
|---|---:|---:|---|
| `a_eramp1` | 5 | 10 / 12 | 7.7°, 15.2°, 23.4°, 31.0°, 38.2°. Last two bands lose drive. m10 lip Y 35.77 near X 1761 |
| `a_eramp3` | 4 | 4 / 8 | 7.6°, two negative-winding faces |
| `a_eramp5` | 14 | 4 / 24 | 15.6° deck rises 7 over 25 m. Mesh reaches 16 m. Avoid using overall top as deck |
| `aaedrjp1` | 5 | 64 / 140 | 20.7°, 31.9°, 45°. Moving subset 12 / 24, permanent 52 / 116 |
| `a_swrmp1` | 2 | 8 / 8 | 8.4°, 2.1°, 6.2° and a 45.4° end. m04 Y .75–6.55 |
| `aagyrpt2` | 26 | 14 / 71 | At local H_REGEN (0,10.028,9.535) the deck is Y 6.82 and overhead faces 14.63/15.07. Deck slope 15.8° |

`world.rs:506–521,1268–1273` expands `aagyrpt2.stf` Trigger_Radius 3 to 6.5 and permits |ΔY| <5. `vehicle.rs:1744–1746` adds speed <9. A 3 m spherical substitution would miss the deck at the marker (ΔY ≈3.21 m). Verify the retail reference point before tightening it. Test off-edge repair and the canopy separately.

**Gates.** `0x10011574–115ab` toggles gate +0x298, and `0x10087770–77a9` dispatches animation with 0 or 8. The SBX track durations are .967 s for `a_mldpd1/a_strge1`, 1.933 for `a_swtng1`, 1.967 for `a_swrbg1/aa49tndr` and 2.0 for `aaedrjp1`. Gameplay timers may differ from those asset durations. `world.rs:589–603,646–652,681–699,1230–1262` uses the leaf AABB center, default radius 24, 4.5 s hold and .95/s progress. Leaves disappear at tick 34 of 80 (.425 s). Gates update **after** vehicle collision (`lib.rs:2296,2423–2438`). At 60 m/s a center covers 25.5 m before removal, enough to hit a closed gate even on a centered approach. Test the actual animated opening, limit proximity activation to gates with that behavior, and keep the six static `a_mldpt3` buildings solid.

**m09 exception.** The `a_swtng1` centers are (1536,54.25,944) and (1104,54.25,1376). Approaches along +X and +Z respectively are flat at 40.75. ΔY ≈13.50 fails the port’s <12 gate, and m09 has no `aastsw00`. At 8 m beyond the gates the centerlines rise to 71.25 and 63.75. These appear to be tunnel ends. Do not carve a route or force them open without script evidence. If activation is intended, compare actor height against the leaf interval at road level. m04 has two switches and two `a_swrbg1` gates, while m08 has one switch and zero Gate_Object entries. The nearest-gate fallback in `world.rs:1187–1210` cannot explain m08. Verify script targets before generalizing.

## P1 · Reverse and drift release

**Reverse.** `vehicle.rs:1060–1078,1104–1116,1201–1205` admits brake >.05 as reverse below .8 m/s, raises the threshold to 4 only in reverse, and can select gear −1 from rollback alone while drive sign depends on a different boolean. The DLL caller at `0x1005fe85` uses `0x100ff6c0`, which dispatches modes 0/1/2 to `0x100ff750/7b0/8d0`. Confirm the selected mode and input axis for each control preset before applying mode 1 globally.

For **mode 1**, implement a small stateful function returning direction, throttle and brake together.

1. `0x100ff7bf–81f` chooses a speed threshold of 4 (immediate `00 00 80 40`) when enabled and zero otherwise. Above the positive threshold select forward and pass the signed pedal through. Below its negative select reverse and negate the pedal.
2. Within the band, `0x100ff824–862` selects reverse for pedal <−.4 and forward for >.4. Otherwise retain direction and produce −1 at |v| ≤1, then **(|v|−4)/3** (`0x100ff864–8b6`). The subtract-one, multiply-by-one and add-one cancel.
3. `0x100ffa87–af9` maps output >.4 to throttle, ≤−.4 to brake magnitude, otherwise both zero. Check the separate .75 brake scaling at `0x100ff73a` when disabled. With the 4 m/s band enabled at +2 m/s, full negative pedal commands reverse even from forward gear. Centered gives ⅔ brake at 2 m/s and neither pedal at 3. Test ±4 and ±.4 exactly.

**Cornering.** Keep `corner_k` = **12 player / 1 other** (`0x1006470f–720`, immediates `41400000/3f800000`). `0x100ccdf4–ce88` uses grip × lateral speed × k capped at the active limit without the grade penalty. The lateral/brake circle at `0x100cce88–ced5` does not set skid. Rear handbrake sets +0x198/199/19a (`0x100cc63d–65f`), skips drive (`0x100cca1d–a25`) and forces full brake with .30 speed coefficient (`0x100ccd20–d6d`). These broadly agree with `vehicle.rs:1328–1352,1557–1600` apart from the clipping order above.

**Release.** `vehicle.rs:1096–1100,1546–1550,1602–1624` uses positive rear speed, checks direction with a 2.5 m/s tolerance and requires throttle >.35 and no free rev. Thus two skidding rears themselves disable spin retention. The DLL calls `0x10067cc0` at `0x100630a0` after pass 2. It supplies zero for fronts and signed reference RPM for rears (`0x10067cf6–7d5d`, `0x1007d490–d53b`, reverse sign at `0x1007d4f2`, inverse ratio at `0x1007c9e8–ca0a`).

Port `0x100cbeb0–cc000` in order. Clear airborne wheels, preserve newly latched wheels, latch for |vx| >5, then only reconsider a previously skidding wheel. Clear at zero reference, otherwise keep if **s × vz < 0 or |s| − |vz| > 5**, with s = reference RPM × πR/30. For example, s = −2, vz = +1, vx = 0 retains a prior rear skid. Separately clear aggregate bit 2 below speed 1 and require at least two skidding wheels (`0x10067d74–d96, 0x10067e40`). Recheck the all-wheel yaw aid after this fix. The 8.1–13.4 m/s range, 5.3 divisor and π match, but the .005 small-error branch at `0x100641bb–64315` is absent at lines 1663–1674.

**Power and roll.** `vehicle.rs:871–887` caps power at 4.5× rated. `0x1007d5ac–d61a` uses −5e−10 (`0xb009705f`) doubled below 5,000 rpm with a zero lower bound. No such upper clamp appears in that branch. At 1,050 rpm the active burnout cubic gives 62.63× before downstream limits. Correct traction saturation before testing this change. Verify object +0x138 against `is_player` for parked, remote and AI vehicles. It controls the suppressed roll arm (`0x10064649–674, 0x1006483d`) and burnout path (`0x10062544–5a2`), while Rust uses player status directly at lines 1096, 1213 and 1296.

## P2 · Steering and chassis

**Steering.** `vehicle.rs:1012–1053` applies a .30 kick before adding 2dt when raw input exceeds .05. `0x100fd44c–461` bypasses ramping for devices 3 and 5. `0x100fd49b–536` tests >.75, adds 2dt, caps at 1, **then** floors at .30. Mirror for negative input at `0x100fd53b–5d6`, return at 4/s (`0x100fd610`). With dt = 1/80 from rest, first axis .325 versus .300 yields 4.753° versus 4.050° at zero speed. Keep signed square (`0x1005fb21 → 0x100f87b0–8809`), disabled ×.2 (`0x1005fbcf`) and both front angles scaled by π/4 × max(.1, 1−.0217|v_forward|) (`0x10067ead–7f72`). Preserve the analog source through stick center. `crates/i82-client/src/lib.rs:1989–1999` drops it at |gs| ≤.05 and invokes keyboard decay. Test analog .8 → 0 in one input sample and alternating left/right keys.

**Chassis.** 35 of 39 CDFs have four H_WHEELS children. The exceptions are `aaebnkr1`, `aaepbkr1`, `chelicop1` and `cheliufo`. No two-wheel motorcycle chassis was found in this archive. Even the 800 cc `celansel` has four mounts. Do not infer motorcycle handling from it. 113 of 182 VDFs specify Weight, so use the actual loadout for comparisons. These examples use the CDF alone, first tier, port geometry and units of kg, m and kg·m².

| CDF | Mass | Mean R | CG Y | Drag coefficient after ×.1 | Yaw inertia |
|---|---:|---:|---:|---:|---:|
| cifiarel | 1,250.0 | .34297 | .243 | .60 | 2,672 |
| colightn | 1,590.9 | .43446 | .334 | 1.00 | 4,700 |
| cmcargon | 13,583.6 | .65388 | .254 | 30.02 | 131,082 |
| cxbusn | 11,363.6 | .63810 | .338 | 30.02 | 101,607 |
| celansel | 795.5 | .29042 | .190 | .70 | 870 |
| cxgolfct | 681.8 | .20158 | 0 | 96.00 | 746 |

- `0x1005c918/0x1005e54f` convert VDF/CDF pounds with .45454499 (`0x1022d2a4`), then minimum 100 kg (`0x100591c4–1d7`). `vehicle.rs:281–282` uses .45454544 and adds a 1,200 lb minimum, inactive on the sampled wheeled fleet. CG = mean mount + suspension offset with Y ≥0 (`0x10059003–9095`) and −drag × |v| × v (`0x1005e645, 0x10064490–64533`) match lines 320–323, 408 and 1649–1651. Preserve the truck and bus drag differences.
- `0x10100497–0593` agrees with lines 325–335 on m/3 times the two perpendicular squared half-extents and collision multipliers 6/2/6. Rust’s minimum half-extents (.85,.55,1.6) enlarge **11/35** boxes. Relative to the same geometry after CDF offsets, yaw inertia rises **1.539×** on celansel and **3.187×** on cxgolfct. These ratios isolate the Rust clamp. Retail mesh bounds still need independent confirmation. Separate physics extents from fallback dimensions and verify the compact vehicles first.
- `vehicle.rs:97–127,1207–1212` averages R and floors droop at .10. Use mount-specific R for contact, travel, brake leverage and spring initialization. The spread is small (cmxmarxn .67847–.68399), but cxgolfct with spring tier 1.3 should have D ≈.0891. Share the exact droop calculation with initialization and reset.

## Verification and patch sequence

1. Lock the table lookups and zero-load force examples in unit tests. Record per-wheel material, normal, compression, rate, longitudinal request/limit/result and skid flags on both passes.
2. Add the stacked-layer probes, inverted drop, late bottom-out, gate timing and three-car wedge. Record impact source, pitch/roll rate at last contact, apex, touchdown and retry index. Compare equal entry speeds on terrain and props. Use the current integration schedule first.
3. Re-run the existing checks at `lib.rs:3366,6345–6535,6730–6809` with the archives loaded. Treat early returns for missing data as skipped coverage. Then isolate integration, controls and chassis changes in that order. A live reference trace is still needed for timestep distribution, control mode, object flags, polygon sidedness and gate scripts.

**Byte provenance.** PE image base `0x10000000`. In the inspected unpacked sections file offset = VA − base. For example, run `objdump -d -Mintel --start-address=0x101d5846 --stop-address=0x101d5883 .game-data/re/i82sim.unpacked.dll` and repeat at `0x101d6044` through `0x101d6058`. VA ranges abbreviate repeated leading hex digits. Archive checks followed ZFS3 linked directory blocks. Sample i82.zfs byte offsets are `terr_sq.def 0x1cf7c68`, `a_swtng1.sbx 0x51c350`, `a_swrbb1.sbx 0x4f10d8`, `a_eramp1.sbx 0x348018`. All 608 SBXs decoded to EOF (versions 3, 6–9). Geometry calculations used double precision and raw placement matrices. The largest measured orthogonality residual ‖MMᵀ−I‖F was .000093. Allow for small edge differences from the port’s float quaternion conversion.

| Input | SHA-256 |
|---|---|
| `.game-data/re/i82sim.unpacked.dll` | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| `.game-data/i82/i82.zfs` | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |
| `.game-data/i82/mrm.zfs` | `804bb3006af00f976939c933c591429fb3fb95b411e0c05ac372383b1d12f114` |
