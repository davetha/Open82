# Parity audit, Wave 32: handling physics, beams, switches, reverse delay

2026-12-27. Read-only. Source: static `objdump` of `.game-data/re/i82sim.unpacked.dll`, `i82.zfs` directory and data, code reading. Nothing was run. Wave 32A/B were editing the tree, so port line numbers are approximate.

Labels: **C** = confirmed in binary or data. **I** = inferred. **NR** = not recovered.

## 0. Priority

| # | Gap | Sev | Label |
|---|---|---|---|
| K1 | Tyres never break loose from sideways slip (retail: lateral > 5 m/s) | P1 | C |
| K2 | Skid latch has extra entry conditions; retail's rear wheelspin test only *keeps* a skid | P2 | C |
| J1 | Landing damage uses vertical speed, not speed into the surface | P2 | C |
| J2 | Inverted-slide damage fires once at touchdown; retail applies it every frame | P2 | C code, I feel |
| V2 | Cutting laser is a short bolt; retail is a persistent beam while firing | P2 | C lifetime, I endpoints |
| V1 | Headlight beam geometry (`litebeam.tga`) is not drawn | P3 | C |
| J3 | No suspension damage roll on hard landings | P3 | C |
| S1 | Switches are on-foot only in retail: 2 m and facing | P3 | C |
| S2 | No proximity opening for gates found in retail | P3 | I |

**Correction to Wave 31 (T2): there is no reverse engagement delay. Do not implement it.**

## 1. Correction: `0x1007c670` is the siren, not reverse (C)

- `+0xf4`, which `0x1007c670` requires to be non-zero, is the `siren.wav` handle (`0x1007c593..0x1007c5a6`).
- That loader is called from a vehicle-definition parser case at `0x1005ea38` (**I**: the `.cdf` `siren` keyword).
- `0x1007c630` is called by the Horn binding (input struct `+0x38`, `0x10060632..0x100606a9`), which passes delay = 0.
- `+0x6b` = siren on, `+0x6a` = siren wanted. `0x1007cbb0` turns it off with the engine and restores it on restart.
- The delay flag is passed only by AI (`0x1009a06b`, `0x100be764`) and one other caller (`0x1000d4db`). The 0.5 / 1.0 s timer at `+0xf0` does stall drive, so it is an AI siren-switch pause, not a player mechanic.

## 2. Handling

### 2.1 K1: lateral slip (C)
`0x100cbeb0` runs for all four wheels each step (`0x10067cc0`). For a grounded wheel not already latched this step:

1. `|v_wheel_lateral| > 5.0` → set skid (`+0x199`, `+0x19a`).
2. Else, if not skidding, stay gripping.
3. Else, if the reference speed is 0 (front wheels always pass 0), release.
4. Else keep the skid if wheel speed opposes ground speed or `|wheel| - |ground| > 5`; otherwise release.

`vehicle.rs` has no rule 1. A car sliding sideways off the brakes keeps `tire_friction` instead of `tire_skid_friction`, and the four-wheel yaw stabiliser (`0x10064190`) cannot engage in a pure drift.

### 2.2 K2: extra skid entries (C)
The only retail entries are: handbrake (rear), drive force clamped, brake force clamped with wheel speed² > 1, and lateral > 5. The port also:
- latches on friction-circle overflow (`v_pt_wheel.length_squared() > 2.0`). Retail rescales the forces at `0x100cce99..0x100cced5` and writes no flag. With brakes on and any slight side slip, the port latches.
- lets the wheelspin test (~`vehicle.rs` 1442) *start* a skid. Retail reaches it only when `+0x19a` is already set. The formula itself matches: `+0x24[gear]` is the inverse total ratio.

Fix K1 and K2 together: the release condition becomes "not clamped this step, `|v_x| <= 5`, and no rear wheelspin".

### 2.3 Matches (C)
- Handbrake: rear only, skid latched, brake input forced to 1.0, no drive. No separate turn-in bonus found.
- Slope factor gates drive and brake, not lateral.
- Burnout torque: x10 in 1st above 0.8 throttle, otherwise **x1** (`0x1007d6a6..0x1007d6d1`); x4 reverse; x8 / x2 without burnout. The port is right. `PHYSICS_RE.md` wrongly says x2 for 2nd-4th with burnout.

## 3. Jumps and landing (`0x100630c3..0x10063558`)

Retail runs this once per update call whenever any wheel or chassis corner is in contact (`+0x28` local, cleared at `0x1006253a`), not only on the touchdown transition.

| Item | Retail | Port (~`vehicle.rs` 1250-1290) |
|---|---|---|
| Fatal drop | peak - y > 30 | same |
| Impact term | `c = -dot(v, contact_normal)`; if `c > 20`, `(c-20)*c*5` | `c = -v.y` |
| Inverted term | `dot(up, normal) < 0` and speed > 10: `(s-10)*s*5`, every frame | `up.y < 0`, once at touchdown |
| Suspension | grounded and dmg > 3000: chance `(dmg-3000)*0.015` % of one `SUSPENSI` level | none |
| Sound | "Impact" event when `c > 8` | not checked |

- **J1** matters on slopes: landing on a matching downslope is soft in retail but can hurt in the port.
- **J2** is severe: a 20 m/s roof slide is 1000 damage per retail frame. It is frame-rate dependent in retail. Applying it per port tick needs a chosen reference rate (about 30 Hz is our assumption). Get the owner's OK first.
- The port's extra `vy < -18` damage in the ground-clamp fallback (~1470) has no counterpart in this routine.

## 4. Visuals

### 4.1 V1: `litebeam.tga` (C)
- It is the texture of the light-object class built at `0x101136c0` (default when no texture is passed, `0x101137b4`). Vehicle init creates these (`0x10057a7e`, `0x10057e12`; parameters 3, 40, 40, 90), so it is the **headlight beam**.
- A second path (`0x1010c527..0x1010c5b0`) attaches one to `H_LGTC` / `H_LGTS` mesh nodes. No literal `H_LGT` string occurs in `i82.zfs` or `mrm.zfs`, so shipped streetlights do not appear to use it (**I**). The port's `model.rs` already hides `H_LGTC`.
- Not the laser.
- **NR** exact cone mesh, size in metres and blend mode. Any beam geometry would be an approximation; say so in a comment.

### 4.2 V2: Cutting laser
- `tfx_lasr.tga` and `lfhlaser.tga` are the two materials of one renderable (ctor `0x101b2860`, globals `0x103bb440..448`).
- **C** The weapon (vtable `0x10233528`) creates it once at `+0x234` when firing (`0x101a51b2..0x101a5227`), keeps it while firing, and destroys it on stop (`0x101a48ca..0x101a4981`), with a looping sound. An impact object lives at `+0x230`. It is not a bolt.
- **I** It spans muzzle to hit point (or `Max_Range: 500`). The endpoint code was not traced.
- Data (C): `Damages: 4800` per second, `Max_Ammo: 5` = seconds of charge.

## 5. Switches and gates

- **S1 (C)** The only local caller of the switch flip `0x100b5480` is the pedestrian use routine (`0x1009a4a0`, call at `0x1009a79e`): squared distance `< 4.0` (**2 m**, `0x1009a712`) and facing dot `< -0.5`, with ped animation `0x1a` / `0x1b`. The other caller is network replay. So drivers cannot flip switches. This settles Wave 31's NR.
- **C** A flip itself only plays switch animation 0 or 8 and its sound.
- **S2 (I)** The gate toggle `0x10087770` has one direct caller, the same network replay (`0x10011480`). I found no proximity test and `Gate_Data` is empty. Campaign scripts have `triggerGate`; how it dispatches is NR. `i82.zfs` holds no FSM file for any arena, so arena gates and switches probably have no linked effect in retail.
- **m08 Rank's Pit:** `m08.msa` has `switch1a` and paths `explodeTeleport`, `teleportCamPath`, `nowhere`. The same names occur in `t07` / `t08`. No consumer of those path names is in the unpacked sim DLL. **I** leftovers from the campaign mine level. **NR** any in-arena effect.
- Removing the port's gate proximity opening would block routes. Keep it unless the owner has a retail capture showing closed gates.

## 6. Wave 33 lanes

| Lane | Work | Files | Check |
|---|---|---|---|
| A. Skid latch | K1, K2 | `i82-sim/vehicle.rs` | unit: 6 m/s lateral latches all wheels; 4 m/s does not; braking with slight slip does not latch; handbrake release recovers |
| B. Landing | J1, J3, then J2 after owner OK. After A (same file) | `i82-sim/vehicle.rs` | unit: velocity parallel to a slope does no damage; flat hit unchanged |
| C. Laser beam | V2 | `i82-sim/weapons.rs`, `i82-client` | unit: damage rate unchanged; beam ends at hit point |
| D. Headlight beams | V1 | `i82-render`, `i82-client` | screenshot; toggles with H |
| E. Switch range | S1: on foot, 2 m, facing. After Wave 32B | `i82-sim/world.rs` | unit: car or ped facing away does not flip |

A, C and D are independent. Also fix the burnout line in `PHYSICS_RE.md` §2.
