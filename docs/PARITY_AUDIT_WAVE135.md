# Wave 135A · Weapon selection, seekers and shields

Base `7a486de4d6d19a0b6cbf9c656e8c07117237ca95`. Static x86 analysis of the supplied DLL and direct ZFS3 directory and payload reads. No retail executable was run. DLL file offsets equal VA − 0x10000000 in the mapped sections below. Archive offsets are absolute.

| Input | SHA-256 |
|---|---|
| i82sim.unpacked.dll | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| i82.zfs | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |
| mrm.zfs | `804bb3006af00f976939c933c591429fb3fb95b411e0c05ac372383b1d12f114` |

## Inventory

* **Construction.** Vehicle +0x370 points to the inventory. 0x101caa69/70 initializes link +0x6c to **on** and selection +0x70 to zero. 0x1005c0b6–0x1005c219 maps Front, Top, Top_Turret and back/dropper to 0, 1, 2, 3. Bumper code 4 takes the two side attachments at 0x1005c6cb–0x1005c81c and skips 0x1005c877. Structo and cutters consume no fire key. Shields and specials use separate tables at +0x94 and +0x58 (0x101cc2d3/0x101cc2af).
* **Order.** 0x101cbd00–0x101cbe04 (file 0x1cbd00) scans all prior slots for the last matching nonnegative +0x220, shifts pointers and metadata together (+0x20 and +0x38), inserts immediately after it or appends, then increments +0x14. Rear weapons participate in ordering. In i82.zfs, a02car.vdf at 0x6e9b0, 924 bytes, SHA-256 `e827714b759f8b1d1812c4e35d59661382ce39dd8c873502c85ffd64c1ab480e`, lists light guns at 0x6eafc/0x6eb3d, rocket at 0x6eb7c, light gun at 0x6ebb9, mine at 0x6ebfd and rear flame at 0x6ec39. The rocket becomes key 4. In egg3.vdf at 0x84a1c8, cutters at 0x84a314 precede the key 1 rocket at 0x84a353.
* **Link.** 0x100600e1–0x100601b9 cycles before toggling the one link byte. 0x101cad50–0x101cae51 always includes the selected slot. Other slots require linking, both mount codes in 0–2 and equal groups other than −1. The group assignments below come from constructor stores. The common default is −1 at 0x101c6c5f. The dedicated flame factory 0x101ac2a6 calls 0x101ab1f0, distinct from the generic class-15 branches at 0x101c0701/0x101c0881 with group 5.

| Group | Weapons | Example stores |
|---|---|---|
| 0 | Light and heavy machine guns, cannon, including turret versions | 0x101beb28, 0x101bee56, 0x101bf184, 0x101bf314 |
| 1, 2, 3 | Rocket, IR, radar respectively | 0x101bf4a4, 0x101bf7e9, 0x101bfb33 |
| 4 | CHIP, HaVIK, MaGMA | 0x101bfe7f, 0x101c0017, 0x101c01b6 |
| 6, 7, 8 | Mortar, dedicated flame, laser respectively | 0x101c0355, 0x101ab37d, 0x101a4174 |

* **Fire.** 0x100602ee–0x100604ff passes −1 for primary and independently passes 0–5 for keys 1–6. 0x101cb940–0x101cb9d6 expands only −1 through the link predicate. +0xac → 0x101a0d70 writes a trigger latch at +0x218. Overlapping requests coalesce and direct keys leave selection alone.
* **Cycle.** 0x101cb4c0–0x101cb604 scans six slots cyclically, skipping linked members and holes, preferring a positive +0xa0 fraction. Manual Enter remembers the first empty alternative. 0x101cb290–0x101cb300 checks the entire current group. USER only, 0x101cb36f–0x101cb3d2 accumulates inventory +0 while empty and tries automatic selection strictly after 0.8 s (0x10234d48, f32 0x3f4ccccd), without empty fallback. A loaded member or a completed attempt resets time. Specials have an independent +4 clock. The common gauge divides current by maximum at 0x101a0c60, with the flame float override at 0x101ab3e0.

## Targeting and guidance

* **Cycling.** 0x1009486c/0x1009493f → 0x100b6f30 passes enemy 1 then friendly 0. At 0x100b6f50–0x100b6ffe team zero is friendly. Equal nonzero teams count as enemies when the melee flag is set and team count ≤1. 0x100b6bc0–0x100b6dff skips the current pointer. First acquisition or a side change chooses strict minimum 3D distance squared, first on ties. On the same side prefer the next recent driver, then nearest stale driver, then first recent driver before wrap. Without a candidate the pointer and progress survive. PEDO +0x39c starts at 3 (0x100918b6), recent means ≤3 (0x100984cc, 0x1022e970). 0x1014e0a4 → 0x100b709d–0x100b70ca → 0x10098500 keeps selected or valid recent entries at zero, aging the rest. 0x100b5d61 skips unchanged pointers. 0x100b5fac → 0x100916ba resets age on selection and 0x100b5fb5 clears lock.
* **Automatic search.** 0x100b5ba4/0x100b5bb8 initializes 300 m and a null pointer. 0x100b6760–0x100b68a3 searches for an enemy before dropping invalid pointers, so loss leaves a gap. Equal-team targets set the idle clock to −30, others to zero. With no pointer normal view searches immediately. View 2 waits >1.8 s and requests a camera change after a failed search at >3 s (0x1022f6ac/0x1022f6a8). F3 also has the explicit search at 0x100c6810.
* **Eligibility.** 0x100b61a0 rejects self, non-PEDO, missing car and wreck bit 0x20000000. 0x100b62a3–0x100b62f6 requires engine +0x64 nonzero, +0x61 clear and +0x68 set, then 0x100b6140 requires horizontal distance squared <90000. The earlier branch 0x100b6212–0x100b62a1 can bypass engine and range for a shooter on a different team from USER with a nonzero inventory metadata entry. The sim retains its mount-presence approximation here. Hidden and regenerating cars are excluded as absent actors. No independent hidden flag check was identified in this validator.
* **Progress.** 0x100b6440–0x100b66f6 checks shooter power and the selected weapon (0x101cc2f0, positive ammo and +0x1f8 kind 1 or 2). Reverse forward projection f for mount 3. With 3D distance d, up u and lateral r, IR needs f ≥ 0.7071d, f² > u² and f² > 7.5r². Radar needs f ≥ 0.832d and f² > each of 3u² and 3r². Constants at 0x1022f69c–0x1022f6a8. 0x100b68ab–0x100b692d clears on failure or kind change, adds 0.5dt for a passing test and caps at 1. Same-kind changes can retain progress. The complete-lock HUD reads raw shield bits at 0x1015426c–0x10154299 → 0x100b69e0–0x100b6a19, including during MaGMA.
* **Bots.** 0x10026789/0x10026808 reads +0x1f8, **seeker kind**, as confirmed by 0x101bf87d/0x101bfbc9. This corrects the older gun interpretation. 0x10026820–0x10026841 selects the first loaded seeker before cone testing. All class 5/6 mounts use 0x101c35e5 → 0x101c3542 → 0x101c29a0. At exactly 1 they can all trigger. Only the matching kind can launch guided.
* **Ignition.** grradmis.wdf at 0x8b3ab8, SHA-256 `17b5982d767082262797836dc3e459406d6db4d8a97595f30fbc0ea66baec9fb`, mentions ignition-off evasion at 0x8b3d8f. IR and radar launch at 0x101b0307/0x101c3817 → 0x100b6a30 require full matching lock and pass flags 0/1 to +0x98/+0x9c, testing ignition +0x41c and wreck state. In flight 0x101b05b4/0x101c3ac4 pass 1/0, bypassing both checks. The shield and object-validity checks still apply. 0x101ad54c–0x101ad571 drops a failed pointer. A nonzero MaGMA count +0x380 takes precedence in the callbacks (0x100bf50c/0x100bf5ac).
* **L.A.R.S.** No IR/radar ramp. 0x101b1dd6–0x101b1f36 uses a fixed point or +0x118 target (PEDO 0x100949f0), leading by (2 − lag) × velocity. 0x101b24d0–0x101b25dc checks cooldown, squared distance in [10000,40000] and nonpositive shooter velocity projection for AI. guplink.wdf at 0x8dc800 supplies a five-division gauge.

## Shield interception

0x1005d11c–0x1005d264 registers masks on vehicle +0x378. The six stock WDF offsets below are in i82.zfs. No percentage reduction or charge debit appeared. The seventh mask 0x02 at 0x1005d160 and corrosion check at 0x1019ea37 remain available for Lost Features Acid Shield.

| Shield, mask, WDF offset | Observed result |
|---|---|
| Flame 01 · 0x8bdb90 | Direct flame skips damage and ignition, flashes (0x10185ae2–0x10185b17). Fire strips flash instead of attaching type 4 (0x10061897–0x100618e7). Existing burn ticks skip damage without another flash (0x101a6d31–0x101a6d66). |
| Heat 04 · 0x8b7160 | IR launch and tracking reject the target at 0x100bf5bc. Lock progress and physical hits remain possible. |
| Radar 08 · 0x8c7a10 | Corresponding radar test at 0x100bf51c. Neither seeker callback calls the flash routine. |
| CHIP 10 · 0x8c45e0 | 0x101a3c13–0x101a3c74 flashes and bypasses the attachment, suppressing ejection. |
| Electro 20 · 0x8c1118 | 0x101af303–0x101af364 flashes and blocks HaVIK attachment and stall. MaGMA attaches through 0x101b5c40–0x101b5cba without this test. 0x101b5d09/0x101b5ee5 → 0x100bf760/0x100bf830 increment/decrement the override count. |
| Energy 40 · 0x8ba620 | Laser 0x101b3931–0x101b397e and L.A.R.S. 0x10079cca–0x10079d10 flash and skip the hit. The latter branch precedes radial falloff. |

**Warnings and cues.** 0x101c2a17/0x101c2a28 request level 1 during positive bot progress toward USER. Incoming missiles request 2 at 0x101b0440/0x101c3950. 0x101421d0 keeps the higher level. Only level 1 takes the mask table at 0x102751e8 (8, 4, 1, 0) and calls 0x101cb230 at 0x101418c0. That routine searches the fitted masks and flashes the first match. 0x101cb0c0–0x101cb113 restarts the cue only at previous time ≤2 s and always writes 2.5 s, decremented at 0x101cb33c–0x101cb36d. Open82 now separates seeker warning flashes from silent guidance loss.

## Wave 135B host work and limits

* In i82-client OR held 1–6 into `PlayerCommand.fire_hardpoints` bits 0–5. The old single `fire_hardpoint` still works. Forward `target_view` during F3, call `ensure_enemy_target()` on entry, and consume `SimSession.target_view_expired` each substep.
* For i82-client audio and both HUDs use `i82_sim::weapons::linked_weapon_mask(&snap.weapons, snap.selected_weapon, snap.weapons_grouped)` for active slots. Keep direct key labels in snapshot order. Web bindings should preserve held keys, with G, Enter, E and F edge-triggered. No host or wire changes in this work.
* Open82 uses vehicle order and per-car age for the PEDO list, sim ticks for the HUD pass, local peer/team settings for the melee test and an active, occupied, powered proxy for the engine fields. Driver swaps, remote warning replication, Lost Features aliases and cloaking, custom loadouts over six slots, exact x87 rounding, simultaneous input versus expiry timing and L.A.R.S. network lag remain approximations. The two HUD threat booleans collapse warning levels. Physical hidden hardpoint numbering remains a port convention.

## Verification

All Rust and WASM runs used 48-CPU remote Docker with i82-builder:latest, Rust 1.97.1 and Node 18.20.4. The local and remote sorted SHA-256 manifest of crates/i82-sim matched at `b0755360f3969ca0b405f5d7ce25f1c709bb614691ec66d97ec96e52b1229992`. Both mounted archive hashes matched. Direct mrm.zfs read of m03.mrm at 0xb753a8 gave 2,989,540 bytes, SHA-256 `a612862e43bb173f095730975f2ed01a1ff0365c6f6681ea1468121bb5d13464`.

* 117 selected fixtures passed in native debug/release and WASM debug/release. The disposable cdylib adapter used in-memory VFS, captured output and fresh Node WASM instances. All three byte comparisons to native debug passed. **338 rows, 21,934 bytes**, SHA-256 `4dfb9665a5c11ec90d153b3293f1daa62a129b7b892f390dbc190a4447dd27f1` (214 MISSION, 104 DAMAGE, 19 Trip, one t06). Removing wave135_empty_group, wave135_inventory, wave135_seekers and wave135_targets exactly reproduced Wave 134's 334 rows. These comparisons cover selected outputs only.
* Separately, Wave 56 arenas, Wave 61 bridge/demolition, Wave 67 finale, Wave 105 shields, Wave 115 acid and Wave 119 strips passed on all four runtimes. **13 rows, 389 bytes**, SHA-256 `f810477a86d5af73225782f512d3a3f5c15e4cfb4fed8e75ce3b41b7a5cb35f1`.
* T11's scripted rear CHIP aim threshold changed from 0.998 to 0.996. The later shot hit at tick 3390 but the target died before ejection. The earlier shot at tick 3383 preserves the ejection, walk, replacement and attack assertions. Native boarding occurred at tick 6785 after 86.4 m.
* `cargo fmt -p i82-sim --check` and `cargo clippy -p i82-sim --all-targets -- -D warnings` passed. `cargo test -p i82-sim` passed **447 tests** in 279.29 s with zero failed, ignored or filtered, and zero doctests. Builds and tests used `--locked --offline`. The disposable WASM adapter produced unused-code warnings for unexported tests.
