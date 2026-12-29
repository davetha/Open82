# Wave 133A · Controller decisions and chassis contacts

Base `ec8ce4840b7e0fc5f4875d07c54db9cf58a2d29b`. Evidence is static x86 disassembly and direct archive reads. No retail executable was run. In the DLL's .text and .rdata sections, subtract 0x10000000 from each VA for its file offset. Archive offsets are absolute.

| Input | SHA-256 |
|---|---|
| .game-data/re/i82sim.unpacked.dll | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| .game-data/i82/i82.zfs | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |
| .game-data/i82/mrm.zfs | `804bb3006af00f976939c933c591429fb3fb95b411e0c05ac372383b1d12f114` |

## Special items have a separate input path

At 0x10024e83/0x10024ec8 the controller calls 0x10026690. After the vehicle, engine and class 1/2 checks (0x10026779/0x100267f8), 0x10026845–0x100268d2 walks the weapon array at vehicle +0x370 → inventory +0x20 + 4i. The +0xb4 decision at 0x100268b3 receives target, 0.2, skill and USER-team flag. Success calls +0xac(1) at 0x100268cc → 0x101a0d70, setting +0x218.

The five specials are separate 0x50-byte objects (0x101cac68–0x101cacc8, 0x101cc2af, inventory +0x58 + 4i). Their constructor at 0x101c4e00 sets a two-entry vtable at 0x10234b30. The two direct calls found to 0x101c4f70 are indexed activation at 0x101cb9f5 and replicated charge decrease at 0x101cd6ee. Following gun input, 0x10060504–0x1006062d handles selected-bank use via 0x101cb9e0 and five direct keys via 0x101cbaa0. Direct keys count fitted entries in inventory order, skipping negative charge fractions. See also 0x1004f876–0x1004f963.

| Index in table 0x101c5d43 | Handler VA | i82.zfs WDF start | Max_Ammo field (all 5) |
|---|---|---|---|
| 0 SuCCLeR | 0x101c50e7 | gspsccl1.wdf 0x8d6b58 | 0x8d6b7b |
| 1 Chaff | 0x101c57e5 | gspchaf1.wdf 0x8c7d10 | 0x8c7d31 |
| 2 Flare | 0x101c59bf | gspflar1.wdf 0x8cfab8 | 0x8cfad9 |
| 3 Fire-X | 0x101c5afc | gspfire1.wdf 0x8cc388 | 0x8cc3aa |
| 4 NO2 | 0x101c5cb0 | gspno2_1.wdf 0x8d64a8 | 0x8d64c7 |

0x101c4f47 initializes +0x4c to −1. The elapsed-time check at 0x101c4fed–0x101c5009 rejects intervals below 2.5 s (double 0x10234b20). 0x101c5072–0x101c50b7 stamps the slot before debiting and clamps underflow to zero on failure. NO2 adds five seconds. SuCCLeR applies a body-up jump (0x101c545c–0x101c57da).

**Bot behavior.** Radar/IR warnings at 0x101c29d3–0x101c2a32 target USER. No special check, priority or automatic response to incoming missiles, locks, burning, pursuit, escape, straight driving, overturning, obstruction or recovery appeared in the traced controller. Open82 removes the assumed Fire-X and NO2 inputs. The fixture fires a gun with a targeted radar or IR missile at the bot, then burns and flips the bot. All five charges stay full until explicit activation, which tests each slot's independent lockout. This does not exhaust indirect script calls. Open82's slot grouping and countdown clock remain approximations. Acid-X and Radar-X have no cases in this table.

## Ordnance and flame timing

* **Rocket and seekers.** Class dispatch at 0x101c3510–0x101c35e5 sends class 4 through 0x101c355f → 0x101c2970 → 0x101c2d80 for the gun trial and predicted closest approach. Only the USER team gets the additional raised ray at 0x101c345c–0x101c34c7. Classes 5/6 require completed lock at 0x101c29a0–0x101c2a46. A seeded rocket now fires at 8 m.
* **Mortar and L.A.R.S.** Class 11 at 0x101c2a50–0x101c2d74 uses inherited velocity plus a quarter of WDF speed along the bore. At `t = 2vy / 9.8` flatten only shell displacement, advance the target in 3D and require miss distance squared <64 (0x101c2d5e). L.A.R.S. at 0x10233ea8 +0xb4 → 0x101b24d0–0x101b25e1 checks cooldown, squared range in [10000,40000] and target delta dot shooter velocity ≤0. gmortar.wdf at 0x8a9560 has speed 100 and damage 7000 (0x8a9587/0x8a95c1). grlfirit.wdf at 0x8acb28 has 125 and 2600 (0x8acb58/0x8acb8f).
* **Mine.** 0x101c255e/0x101c2580 require shooter/target speeds ≥8/4 m/s before the ammo draw. 0x101c26d4 rejects negative forward motion, allowing zero projection. 0x101c27d4–0x101c2962 checks the two 80 m spheres, distance draw and pursuit lane, then accepts directly. gdmine.wdf at 0x877090 has 20 charges and 7500 damage (0x8770ae/0x8770f1). Open82 removes the extra 0.75 s escape prediction, shared 6 m blast margin, future ally positions and sampled flight vetoes. None appeared in these handlers. Shooter and ally damage remain possible. Seeker scheduling, global random draw order and muzzle transforms remain approximate.
* **Flame callback.** Vtable 0x102337f8 has update +0x38 → 0x101ab5d0 and decision +0xb4 → 0x101abe10. 0x101ab927 checks trigger and 0x101aba91–0x101abafb lazily creates effect +0x230. Both live and idle paths set/clear +0x198 (0x101abc2b/0x101abc4c) then call effect +0x38 at 0x101abc71 → 0x101853d0 via 0x10231f38. 0x10185544–0x101856d0 blends history and goal into +0x1a8. 0x10185813–0x10185838 (file 0x185813) copies it to +0x1e4 **before** the +0x94 test at 0x10185a01 and hit processing at 0x10185a20. See ray 0x10185a80, shield 0x10185ae2 and damage × dt at 0x10185b8c/0x10185ba1 → type 4 at 0x10185bea, also 0x10185c6c/0x10185c84/0x10185ce2. There is no separate damage timer here. gflthro.wdf at 0x882e40 gives speed 12 and damage 1200 (0x882e6e/0x882ea8).
* **Decision.** Between completed callbacks the tip difference at 0x101abe55–0x101abf6f is zero. Relative velocity reduces to negative target velocity. Either 5 m sphere crossing in [0,1] arms 0.9 s and defers fire (0x101abfad–0x101ac149). Open82 now reads the last completed tip and shares the next filtered endpoint between idle tracking and live emission. Moving only the shooter no longer arms the latch. Initial samples, gaps, 80 Hz hit processing and global controller/effect ordering remain approximations.

## Drive-through and solid contacts

**Archive checks.** m03.msa (i82.zfs 0xa5e000) references a_mlgwl1.stf at 0xa6912a. Its payload at 0x403d80 has Destructible, BSP_Collision, Window and Breakaway at 0x403e6e/0x403e7d/0x403e8d/0x403e96, SHA-256 `3bea43716577eda5238f5d05bb31089f469f3472cda5ed69a5eccb31f17300cf`. a_49fnc1.stf at 0x1f3f50 has Breakaway and BSP_Collision at 0x1f403e/0x1f404a. a_sgcact.stf at 0x49c198 has Breakaway at 0x49c28b without BSP_Collision. The terrain entry m03.mrm in mrm.zfs starts at 0xb753a8, 2,989,540 bytes, SHA-256 `a612862e43bb173f095730975f2ed01a1ff0365c6f6681ea1468121bb5d13464`.

**Collider choice.** 0x100b199e/0x100b19d7/0x100b19ea set Window +0x252, BSP +0x249 and Breakaway +0x24b. 0x100b07a9–0x100b0806 builds BSP via 0x101d3bf0. 0x100b0ac7/0x100b0ba7 use boxes via 0x101d6d20. 0x100b0bfd–0x100b0ce5 calls 0x100b0d40 to propagate +0x22 (0x100b0de4). The trimmed chassis at 0x10058c34–0x10058cc1 feeds 0x10058d68 → 0x101d7280. Vtable 0x10234fd8 at 0x101d738c selects BSP 0x101e7b90 and box 0x101da040 via 0x10234ffc/0x10235000. 0x101d91c0 supplies eight corners at +0xb4.

* **BSP.** Bounds at 0x101d2440 precede tree traversal at 0x101e89d0. 0x101e8cd2–0x101ea7e9 tests 12 edges both ways via 0x10133ba0. Keep a return hit when squared separation exceeds 0.05 (0x101e8f26). 0x101e5e80–0x101e5fff groups by normal dot >0.99, keeps the first normal and accumulates points in up to 32 groups. If the squared sum of normals is below 0.05 (0x101e7c9e), use the combined centroid and direction toward the body origin (0x101e7d53–0x101e7e3d). Otherwise use each face centroid (0x101e85d6–0x101e8664). Restitution is 0.2 and speed bias is 0.15 (0x101e7eca/0x101e7f20, 0x101e8705/0x101e875b).
* **Box.** 0x101da040–0x101dcc94 tests transformed bounds including 0x101d6a40. 0x101dd146/0x101dd1b8 give bias 0.4 and restitution 0.5. The BSP flag selects these paths independently of the window effect.
* **Response.** Require `s = (v + ω × r) · n − bias < 0`. With structure +0x22 set and mover +0x21 clear (0x101e7f43/0x101e877e), compute a temporary contact. 0x100a1da0–0x100a2487 gives `J = (1 + e) × closing_speed / (1/m + q · I⁻¹q)` with `q = r′ × n`. For the denominator flatten the arm in body Y and scale its direction to 1.48. Closing speed is −s plus 0.001 when s >−0.001. Pass +0x28 × normal +0x3c, point +0x30 and inverse mass (+0x1e4 → +0x38 at 0x1010044b–0x10100491) to +0x108 at 0x101dd28e/0x101e8047/0x101e8884 (file 0x1e8884). The caller frees the contact without solving it against the car. No additional speed or mass cutoff, car damage, push or percentage slowdown appeared.
* **Break.** 0x1022f448 → 0x100b1b80 handles active structures. Window stores the vector at +0x260 (0x100b21f4) then calls +0x88 at 0x100b2240. Other breakaways scale the vector by 0.8 × inverse mass for debris (0x100b1f37–0x100b1f75), use |J| / 250 for sound (0x100b215f–0x100b219b) and deactivate at 0x100b21ed. Drive-through bypasses HP. To correct Wave 132, 0x1002e820 receives integer damage via +0x8c at 0x1007951e. Its caller stores the lethal vector at 0x10079549. Solid rams retain the separate damage path at 0x101d1386/0x101d142d/0x101d1509/0x101d1b43.

**Port limits.** Open82 uses the trimmed chassis against aggregate oriented prop bounds. BSP breakaways use edge tests against that proxy. Other props use a 15-axis separating-axis test and an estimated overlap midpoint. For tagged solid boxes and meshes, chassis intersections refine the point and normal only when the normal matches the existing winning pill contact (dot >0.99). Other contacts retain the old fallback. Exact SBX trees, box clipping, simultaneous contact order, inertia and x87 rounding remain unresolved. The demo proximity API stays separate. The 1500 kg fixture records Z impulses −270, −1170, −57150 and −45270 for BSP at 0 and 0.5 m/s, box at 25 m/s and BSP at 25 m/s. A second pass emits no duplicate. Car velocity, spin, armor and internals are unchanged.

## Recordings and Wave 133B

* The Wave 65/68 fixtures now put the chassis nose through a barrier or rail, preserving collider removal, idempotency and late-join assertions. T08 now records actor 6 killing actor 4 and itself at tick 1287. Timeout and loss remain at 21011/21251. T24 still wins, at 2050 instead of 2057. The T11 test driver starts its approach at 150 m and uses lateral gain 1.5. It fires once, ejects and boards at tick 6736 after 84.1 m. These are Open82 recordings.
* **Client hook.** Preserve authoritative `impact_velocity` and one `PropBroken` per placement through replication. For drive-through the field now holds raw Jn. The client's `debris_launch_velocity` currently passes large vectors through as m/s. Bound the cosmetic effect until source and inverse mass are available for the non-window conversion. Preserve projectile normals and zero splash vectors. Never feed visual scaling back into physics.
* **UI and web.** Keep player selection and alarms independent. Consume authoritative gun, special and break events without synthesizing bot inputs, blast vetoes or drive-through braking. No schema changes in this wave.

## Verification

All Rust and WASM work ran inside the 48-CPU `i82-builder:latest` Docker container on dave@192.168.1.252 with Rust 1.97.1. Checksum comparison matched the tested sim tree to the checkout.

* `cargo fmt -p i82-sim --check` and `cargo clippy -p i82-sim --all-targets -- -D warnings` passed. `cargo test -p i82-sim` passed **439 tests in 295.62 s** with zero failures, ignored or filtered tests and zero doctests. Clippy and tests used `--locked --offline`.
* Native debug and release each passed 109 fixtures with `--nocapture --test-threads=1`. The Wave 132 set gained `wave133_special_inventory`, `wave133_pursuit_mine`, `wave133_breakaway_contacts` and `wave133_solid_face_and_flame`.
* WASM debug and release used the disposable cdylib harness via `cargo rustc --target wasm32-unknown-unknown --lib -- --cfg test`. Only the temporary copy received the memory filesystem, output adapter and exports. Node 18.20.4 ran a fresh instance per fixture, reassembled in native order.
* All three comparisons against native debug were byte-identical. Each output contained **330 selected rows, 21,207 bytes** (209 MISSION, 101 DAMAGE, 19 Trip, one t06). SHA-256 `770ca27062edd88dd480db72a8bd8ff7a562556ac0ded514c6175c2c08267263`. This verifies the selected assertions and rows only.
