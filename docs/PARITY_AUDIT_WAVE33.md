# Parity audit, Wave 33: fire, oil, droppers, explosions, death, chassis, audio

2026-12-27. Read-only. Sources: static `objdump` of `.game-data/re/i82sim.unpacked.dll`, data extracted from `.game-data/i82` to a temp folder, code reading. Nothing was run. Wave 33A/B were editing the tree, so port line numbers are approximate.

Labels: **C** = confirmed in binary or data. **I** = inferred. **NR** = not recovered.

## 0. Priority

| # | Gap | Sev | Label |
|---|---|---|---|
| F1 | Burn damage is 900/s for 7 s; port is 420/s for 4-5 s | P1 | C |
| O1 | Oil swaps the **rear** wheels to surface `OL` (friction 0.3) for 4.5 s; port cuts all four for 3.5 s | P1 | C |
| D1 | Oil and fire droppers lay a continuous trail from a seconds-of-charge tank; port drops discrete discs | P1 | C charge, I trail shape |
| X1 | Blast radius is `0.0025 x damage`; mortar is 17.5 m (port 9), mine likely 18.75 m (port 7.5) | P1 | C rule and mortar, I mine |
| X2 | Cannon has no splash; port gives 4.5 m | P2 | C |
| X3 | A dead vehicle explodes: 7.5 m, 2500 damage; port damages nothing | P2 | C values, NR delay |
| X4 | Explosions push vehicles; port does not | P2 | C code, I units |
| A1 | `ppushcar`, `regencar`, `regenped`, `wgrdbnc` are not wired | P3 | C refs, I triggers |

## 1. Fire (F1)

`0x10079620(victim, attacker, type)` adds or refreshes a status. Type 4: **900 damage/s, 7.0 s** (`0x100796ab..0x100796c1`). Type 2 (500/s, 7 s) exists, but none of the three callers passes it (C).

Only two things apply it (C):
- Flame jet hit (`0x10185bea`, `0x10185ce2`), unless the Flame shield bit (`+0x378 & 1`) is set.
- Standing in a fire patch (`0x10061880` -> `0x101a7370` -> `0x100618e7`), same shield test.

Tick (`0x10078f66..0x100790d7`): `rate x mult x dt` through the normal damage routine. `mult` = 0.2 if self-inflicted, 0.4 if attacker and victim both have byte `+0x2dc->+0x138`, else 1.0 (C code; **I** that the byte means human player). One status per victim and type, so it refreshes and does not stack (I).

Port: `vehicle.rs` ~875 uses 420/s. `weapons.rs` sets 5 s (flame) and 4 s (patch), and the patch also deals `damage x 0.25` per second directly (~750/s). No direct patch damage was found in retail (I).

**Flamethrower (`gflthro.wdf`)**
- One persistent jet object (class vtable `0x10231f38`), not separate bolts (C, ctor at `0x101abacb`, reused from weapon `+0x230`).
- Direct damage = `Damages` (1200) x dt while it touches (`0x10185b89`), plus the burn above (C). Port's 1200/s direct matches.
- Ammo: `Max_Ammo x 40` units, drained 40/s, so 12 = 12 s (C). Port matches.
- Jet initial speed 14 m/s (C). Exact reach: **NR** (`Max_Range: 10`; port reaches about 10 m).

**Water.** No drowning, stall or buoyancy (Wave 22, unchanged). The submerged byte `+0x1d0` still has only three readers, and no water-puts-out-fire code was found (I). The port clears `fire_timer` in water (`vehicle.rs` ~1200). Keeping that is an owner call.

## 2. Oil and droppers

### 2.1 O1: oil (C)
- `0x100616ce`: if the vehicle position is in an oil patch, set timer `+0x24c = 4.5` on wheels `+0x80c` / `+0x810` = `WHLB` / `WHRB` (the rear pair).
- `0x100cc4ff`: while the timer is positive, that wheel's surface pointer `+0x170` is replaced with surface id `OL` (`0x100b3fd6`).
- `terr_sq.def`: `Oil_Slick`, `Friction: 0.3`, `Rolling_Resistance: 0.0`. Road surfaces are 1.7-2.1, so grip falls to about 15%.

Port: `oil_mul = 0.15` on all four wheels, 3.5 s (`vehicle.rs` ~1111, `weapons.rs` ~1084). The factor is close. The axle is wrong: retail loses the rear, keeps front grip, and spins out.

### 2.2 D1: droppers
- Oil and fire share one weapon class. Charge = `Max_Ammo x 40` (`0x101b3ca0`), drained 40/s (`0x101b4362`): **oil 14 s, fire 8 s** of laying (C).
- A patch is a chain of points. Hit test: AABB, then squared distance to a point `< 2.25` (1.5 m) (`0x101a88b2`, `0x101b93b2`) (C).
- A patch takes new points while it has at least 10 s left and fewer than 16 points (`0x101a88fa..0x101a8909`). Life starts at 15.0 (`0x101a84da`, `0x101b90be`) (C constants, I meaning).
- Point spacing and emit interval: **NR**.

Port: oil 4.6 m and fire 4.2 m discs, 28 s, one per 4 s, 14 / 8 drops.

## 3. Explosions and damage

### 3.1 X1 / X2: radius and falloff
`0x10083a40` (the shared explosion) passes `radius = 0.0025 x damage` to `0x10079aa0` (`0x10083a5b..0x10083a83`) (C).

| Weapon | WDF damage | Retail radius | Port | Label |
|---|---|---|---|---|
| Fire-Rite / Hammer (`grlfirit`) | 2600 | 6.5 m | 6.0 | C |
| Mortar | 7000 | 17.5 m | 9.0 | C |
| IR / radar missile | 7500 / 10000 | 18.75 / 25 m | same | C |
| Cannon | 6000 | **none** (direct hit only) | 4.5 | C |
| MG | 400 | none | none | C |
| Proximity mine | 7500 | 18.75 m | 7.5 | I |

- Cannon: its projectile (ctor `0x1019ebc0`, hit `0x1019efb0`) calls only the damage routine, never the explosion (C).
- Mine: the class at vtable `0x10233998` (bounce sound `wgrdbnc.wav`) explodes through `0x10083a40`. That it is the mine is I. Trigger radius: **NR**.
- Default falloff is `(r^2 - d^2) / r^2`, centre to centre (`0x10079c14..0x10079dcd`) (C). The port adds the victim's `collision_radius` to `r` in `apply_projectile_hit`, so near misses reach further. The mine uses a linear falloff with a 0.30 floor.
- Projectiles deal full direct damage separately, then explode excluding the direct target (e.g. `0x101b788e` then `0x101b78ba`). Port matches.

### 3.2 X3: death blast
Vehicle virtual `+0x118` (`0x10067f80`) stops the `cardeath.wav` loop and calls the explosion at the car with radius **7.5**, damage **2500** (`0x1006846f..0x10068489`) (C). So `cardeath` is a burning phase that ends in a blast (I). Delay, and whether an overturned car triggers it: **NR**. Port: `VehicleDestroyed` is sound and VFX only.

### 3.3 X4: knockback
After damaging a vehicle, `0x10079e8d..0x10079f56` normalises the offset (with +1.3 on Y), scales it by the dealt damage capped at 15000, and calls victim vtable `+0x184` (C). That this is an impulse and not a force, and its units: **I**. Pedestrians get +5000. Tune by feel and say so in a comment.

## 4. Chassis parameters

39 `.cdf` files. Every `Chassis_Data` key in them is parsed (`cdf.rs` ~160), and no shipped weight, armor or power value hits a port clamp (C). `mass` appears in 4 files, always 1.0. **No new parsing defect found.** `Transmission` is `rear_differential`; there is no separate drag or tyre key being missed. Behaviour of these values was not re-derived (see Waves 29-32).

## 5. Camera, mirror, audio

- **Shake:** no camera shake found. The explosion effect at `0x10079f72..0x10079fab` is named `?EXPLOSIO` with magnitude 40-100, player only: force feedback (I). Do not add shake as a parity item.
- **`G_ARROW`:** still **NR**. No `G_*` string in the DLL (Wave 21).
- **Mirror / look back:** `RearViewMirror` is a retail option (C). Layout **NR**; the shipped cockpit has no mirror mesh (Wave 21). Already tracked from Wave 20.
- **Sounds:** of 58 DLL `.wav` literals, five are absent from the port: `ppushcar`, `regencar`, `regenped`, `wgrdbnc`, `preload` (not gameplay). Triggers (I): `ppushcar` = ped pushing a car (port `flip_upright`, silent); `wgrdbnc` = mine bounce (`0x101acac3`, speed gated); `regen*` = regeneration pickup or respawn. Arena ambience named in `.msa` (`bcrkshut`, `bdesertc`) goes through the parsed `env_sounds` list; playback was not checked.

## 6. Wave 34 lanes

Run after 33A/B land. A and B both touch `weapons.rs`; do B after A.

| Lane | Work | Files | Check |
|---|---|---|---|
| A. Fire and oil | F1, O1 | `i82-sim/vehicle.rs`, `weapons.rs` (status section), `mp.rs` if it carries the timers | unit: burn totals 6300 over 7 s; self burn x0.2; oil leaves front grip, rear 0.3, ends at 4.5 s |
| B. Droppers | D1 | `i82-sim/weapons.rs`, client patch VFX, MP hazard sync | unit: 14 s of oil empties the tank; point hit at 1.4 m, miss at 1.6 m |
| C. Blasts | X1, X2, X3, then X4 | `i82-sim/weapons.rs`, `lib.rs` | unit: mortar damages at 17 m; cannon near miss does nothing; death blast hurts a neighbour once |
| D. Sounds | A1 | `i82-audio`, `i82-client` | unit on event -> wav mapping |

D is independent. X3 can chain (one blast kills another car), so test that it terminates.

Owner calls before building: F1 roughly triples burn damage; D1 changes how droppers feel and needs MP traffic for trail points.
