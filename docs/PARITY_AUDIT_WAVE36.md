# Parity audit, Wave 36: pedestrian, weapons, arenas

2026-12-27. Read-only. Sources: `objdump` of `.game-data/re/i82sim.unpacked.dll`, `.wdf`/`.vdf`/`.msa`/`.stf` from `i82.zfs`, the manual, code reading. **Nothing was built, run or tested.** Wave 36 was editing the tree, so line numbers are approximate.

**C** = confirmed in binary, data or code. **I** = inferred. **NR** = not recovered.

## 0. Priority

| # | Gap | Sev | Label |
|---|---|---|---|
| A1 | `m12` CTF: both trout zones become team 2 | P1 | C |
| A2 | Player spawn ignores team in CTT (first spawn, manual respawn, ped death) | P1 | C code |
| P1 | No projectile or explosion can hurt a pedestrian | P1 | C |
| P2 | `.45` headshot curve and damage are far from retail | P1 | C formula, I field mapping |
| W1 | Light MGs play `wlmgun.wav`; retail plays `wmacfire.wav` | P2 | C |
| W2 | Cannon range 600 m; data gives 750 m | P2 | C data, I retail cap |
| P3 | Car entry and flip are looser than retail | P2 | C, speed field I |
| W3 | `Armor` listed under `Specials` becomes a dead special slot | P3 | C |

## 1. Arenas

**A1.** `world.rs` ~357 tests `ctfba2 || team == 2` first. In `m12.msa`, `a_ctfba1` has `Team: 2` and `a_ctfba2` has `Team: 1`, so both zones get team 2 and team 1 has no base and no trout. The nearby `a_spawn` teams agree with the `Team:` field (C). Fix: use `placement.team` when it is 1-4, else the number in the file name. The other 16 arenas resolve correctly either way.

**A2.** `lib.rs` ~240 spawns the player at `user_spawn`, else `spawn_points.first()`. `m01`, `m04`, `m09` and `m12` have no `User_Header`; on `m01` the first spawn is **team 2**, and the CTT player is team 1. `respawn_player_vehicle` (~1152), used by manual respawn and pedestrian death, picks any spawn by `sim_time`. Only the wreck-respawn path (~2070) filters by team. `set_local_team` does not move the car, so MP clients keep that first spawn (C code, I effect). Fix: one team-filtered spawn picker for all three paths.

Checked, no action: every `.msa` placement resolves to an `.stf`/`.vdf` (C). Arena object classes are Gate, Switch, Regen, CTF base, Aspen tree, Traffic light and structures. Spawns are `a_spawn.stf`, teams 0-4. `Music_Track` is 2-10 on `m01`-`m15` and 0 on `a01`/`a02` (port plays track 2; retail meaning of 0 NR). No map sets `Gravity_Scale`. Underground altitude bands (`m01/04/08/09`, and `m12` with flag 0) are read by `sky.rs`; the look was not viewed.

## 2. Pedestrian

**P1.** `weapons.rs` has no reference to the pedestrian, local or remote. `lib.rs` damages one only by car ram and proximity mine. On foot you are immune to guns, missiles, mortar, flame, fire patches and L.A.R.S.; `.45` rounds pass through other players on foot. The manual says the opposite ("extremely vulnerable"). Death also records no score. Retail pedestrian hit points and per-weapon damage: **NR**. Fix: include local and remote pedestrians in the direct-hit and splash loops; hit points stay 100 until recovered.

**P2. `.45` hit (`0x1019f570` / `0x1019f590`, vtable `0x10232f50`).** Both the on-foot (`0x1009b259`) and in-car (`0x1007b56e`) guns build it with the arguments `(100, 1.5, 10)`.

- The third argument is stored at `+0x1a8` and passed to `0x10079110`, the same field and call a cannon round uses for damage. So **damage = 10** (I). The port uses 250.
- Headshot roll, per hit, only on a vehicle with a driver (C):
  - armour left: `p = (1 - armor / internal_max) * 0.035 - 0.005`
  - armour gone: `p = (1 - internal / armor_max) * 0.15 + 0.10`
  - eject if `rand/32767 <= p`.
- The crossed maxima are what the code does (`+0x1cc/+0x1d4`, then `+0x1c8/+0x1d8`). That `+0x1cc` is armour is **I**.

So retail is at most about 3% per shot while armoured and 10-25% once stripped. The port (`weapons.rs` ~1449) gives 0 above 50% condition and rises to 100%.

**P3. Entry (`0x1009a4a0` -> `0x1009dd40`).**

| | Retail | Port |
|---|---|---|
| Speed limit to enter | value from vtable `+0xbc` <= 5 (I: m/s) | none if empty, 2.5 if team 1 |
| Where | within 1.8 m of a door point, facing it (dot > 0.3) | 5.5 m from car centre, any side |
| Flip range | 5.5 m (`30.25`) | 5.5 m, matches |
| "Overturned" | up.y < 0 (manual: on its top) | up.y < 0.25 |

Switch use (2 m, facing) already matches. **Max exit speed is NR**; the port's 9 m/s has no source I found, and the `0x1009a4a0` comment covers entry and switches only.

**NR:** `.45` fire rate and range (port 0.35 s, about 104 m), dodge-roll distance and cooldown (port 3.1 m, none), swim speed (port x0.58), jump gravity (port height 2.0 matches data), use of `Walk_speed` 1.7. `dickie.stf` and `sheriff.stf` ship `Run_speed 5.056`; the port hard-codes 6.84 (C), which matters only if a player can be those characters.

## 3. Weapons and shields

All 42 `.wdf` files (25 weapons, 6 shields, `garmor`, 10 special files) classify correctly (C, by replaying `classify` in Python). Every `Name =` in every `.vdf` resolves to a `.wdf` (C). Turret flags follow `Yaw_Rate`; LARS has none and needs none. All six shield names set the right flag.

**W1.** The DLL weapon table (`0x101beaf9..0x101bf339`) assigns `wmacfire.wav` to Light and Turreted Light MG, `whacfire.wav` to both Heavy, `wcanfire.wav` to both Cannon. The DLL never references `wlmgun.wav`, the `.wdf` placeholder that `weapons.rs` ~262 falls back to. The rest of the table matches the port's choices.

**W2.** `gccannon` has `Max_Range 750`, `Bullet_Velocity 100`, so 7.5 s of flight. `weapons.rs` ~941 clamps to 6 s. Retail computes life as range / speed with no clamp seen (`0x101c81f0..0x101c82b1`); that the cannon takes this path is **I**. Raise the upper clamp to 8.

**W3.** 29 campaign and `egg` `.vdf` files put `Armor` (294 entries) under `Specials`. `build_loadout` pushes every special, so it shows as a selectable `Shield`-class slot. None is in `carlist.def`, so only a driver of a placed car sees it. Skip non-special classes in that loop. Whether retail adds the 1500 armour points there is **NR**.

**Mortar (NR).** With `Bullet_Velocity 100` the port's lob lands at about 170 m on flat ground; the data says `Max_Range 1500`. Retail's launch angle was not recovered. No change without it.

## 4. Wave 35 carry-overs

- **`Explosion` on `a_swpwr2/3`: closed, no work.** The `.stf` keyword table at `0x1026f390..0x1026f418` has `Explodes` and no `Explosion`; the string is absent from the DLL (C). The port is right to ignore it.
- **`Water_Anim_Rate` / `Water_Tidal_Rate`:** both parsed by retail (tables at `0x1026df68`, `0x1026f97c`); their consumer is **NR**. All maps have tidal 0.00, so the port's bob driven by anim rate is probably wrong (I).

## 5. Vehicle handling

Static-wall restitution is 0.2 in both (`j = -1.20 * into`). Reverse engage threshold matches `0x100ff7b0` as documented. Player flip is by ped push, matching the manual. Bot self-right after 4.5 s is **NR** in retail. No new work beyond the up.y threshold in P3.

## 6. Wave 37 lanes

| Lane | Work | Files | Check |
|---|---|---|---|
| A. Team arenas | A1, A2 | `i82-sim/world.rs`, `lib.rs` | unit: `m12` has one zone per team 1 and 2; all three spawn paths return a team spawn in CTT |
| B. Pedestrian damage | P1 | `i82-sim/weapons.rs`, `lib.rs`, `i82-server/mp.rs` if damage crosses the wire | unit: bullet and splash reduce ped health; remote ped takes a hit |
| C. `.45` | P2, after B | `i82-sim/weapons.rs`, `lib.rs` | unit: `p` at full armour 0, at zero armour in 0.10-0.25; damage 10 |
| D. Weapon data | W1, W2, W3 | `i82-sim/weapons.rs`, sound preload in `i82-client` | unit: LMG sound, cannon life 7.5 s, no Armor special |
| E. Entry and flip | P3 | `i82-sim/lib.rs`, `vehicle.rs` | unit: no entry from the nose at 4 m; car on its side is not flippable |

A, B, C and E all edit `lib.rs`: run them in that order or merge by hand. D is independent. Order by value: A, B, C, D, E. Door points for E need the `.sbx` or `.cdf` door position; if not found, use the car's two side midpoints and say so.
