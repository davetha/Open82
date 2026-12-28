# Parity audit, Wave 31: arena objects, pedestrian, transmission, visuals

2026-12-27. Read-only. Sources: `objdump` of `.game-data/re/i82sim.unpacked.dll`; `m01..m15.msa`, `.stf`, `.wdf` (extracted copy); `Manual.PDF`; code reading. Nothing was run in the game. Wave 31A-C were editing the tree, so line numbers are approximate.

Labels: **C** = confirmed in binary, data, manual or code. **I** = inferred. **NR** = not recovered.

## 0. Priority

| # | Gap | Sev | Label |
|---|---|---|---|
| T1 | Damaged transmission keeps one gear more than retail; a dead one still drives | P2 | C |
| T2 | No pause when entering or leaving reverse (retail 0.5 s / 1.0 s) | P2 | C timer, I effect |
| W1 | Switches fire on proximity; retail uses the X key | P2 | C |
| W2 | The stale pedestrian position keeps triggering switches and gates after you re-enter the car | P2 | C code |
| W3 | Parked cars (`Driver: None`) spawn as attacking bots (adds evidence to W28 B1) | P2 | I |
| H1 | `.45` headshot is certain below 35% condition; retail is a rising chance | P3 | C |
| A1 | No `trnsdmg.wav` on shifts with a damaged transmission | P3 | C |
| V1 | `litebeam.tga` is fetched but never drawn | P3 | C port, I retail use |
| V2 | Cutting laser is a 4.5 m bolt at 600 m/s; `.wdf` says velocity 1500, range 500 | P3 | C data, NR look |

## 1. Arena objects, `m01..m15`

### 1.1 Inventory (C)
- Every placed `.stf` is one of: `Structure_Object` (almost all), `Gate_Object`, `Switch_Object`, `Regen_Object`, `CTF_Base_Object`, `Aspen_Tree_Object` (m02, m05), `Traffic_Light` (m05), `Pedestrian_Object` (`taurus`, `sss`).
- **No hazard, crusher, jump-pad, portal or powerup object is placed in any arena.** No `.msa` has a finite state machine entry.
- Collapsing props are the ones flagged `Destructible`/`Explodes` (`a_vctlr1` 5000 HP, `aaeptwr1` 10000 HP; m07, m15). Both flags are parsed.
- Gates: `a_mldpd1`, `a_mldpt3` (m03, m14), `a_swrbg1` (m04), `a_swtng1` (m09), `aa49tndr`, `aaedrjp1` (m01, m12).
- Switches: `aastsw00` x2 (m04), x1 (m08). m08 has no `Gate_Object`, so in the port its switch only plays a sound. What it does in retail is **NR**.
- The only ground hazard in the data is surface `Damage:`: `Rock` 12, `Light-Vegetation` 3, identical in all 15 maps. The port applies it (`world.rs` ~740, `vehicle.rs` ~1152: `Damage*4*0.25*dt` per wheel above 2 m/s). Retail's scale and whether it hurts pedestrians are **NR**.

### 1.2 Switches and gates
- **C** manual controls table: "Enter/Exit Vehicle & Use Switch: X". The port triggers any switch when an actor is within 6.5 m (`world.rs` `step_gates_and_switches`), including bots.
- **C** code: `lib.rs` ~1982 always adds `self.pedestrian.position` to the actor list, also while driving. After you exit near a switch or gate and drive off, that spot keeps it active.
- Fix: include the pedestrian only when on foot; fire switches from the X press (on foot before the vehicle-entry check). Whether retail allows it from the driver's seat is **NR**, so keep that working.
- **NR** How retail gates open without a switch. The gate `.stf` files carry no `Gate_Data`. Keep the port's proximity opening until the handler is read.

### 1.3 Placed vehicles
- **C** Parked types have `Driver: None`, `Team: 0` and a `Cash` field: m02 9 golf carts, m03/m14 5 civilians each, m07/m15 3, m11 3, m01 3, m12 1, m06 2. Only m06's 7 `roygen01` name a driver (`sss.stf`, `Team: 2`). Bunkers (`t14bnk01`) also say `None`.
- **C** code: the port spawns every non-bunker `.vdf` with `occupied = true` (`i82-sim/src/lib.rs` ~265-330); in free-for-all modes they are hostile.
- **I** `Driver: None` means an empty car you can commandeer (manual: "find another ride"). Fix: `occupied = obj.driver is a real .stf`, and add the roster bots when no placed car has a driver. This changes how m02/m03/m07/m11/m14/m15 play, so it needs the owner's decision.

## 2. Pedestrian

| Item | Retail | Port | Label |
|---|---|---|---|
| Jog / run / jump height | 4.62 / 6.84 / 2.0 (`taurus.stf`) | same | C |
| Walk 1.7 | in `.stf` | stored, no walk input | C data, NR binding |
| Roll keys | Numpad 7 / 9 | Q / E | C, fine |
| Flip a car on foot | X at the door, only if on its top | present | C |
| Exit while moving | refused "too fast" | refused at 9 m/s | threshold NR |
| Headshot | "the more damaged, the more likely" | certain when condition < 0.35 (`weapons.rs` ~1158) | C manual, curve NR |
| `.45` rate / damage | not in any `.wdf` | 0.35 s / 250 | NR |
| Roll distance, swim speed, drowning | - | 8.6 m/s for 0.36 s, x0.58, none | NR |

For H1, a probability such as `p = ((0.5 - condition) / 0.5).clamp(0, 1)` matches the manual's shape; the numbers would be ours, so comment them as such. In multiplayer the roll must be made once, by the victim.

## 3. Transmission and vehicle feel

### 3.1 Matches (C)
Ratio table `0x1022dd28` = R 2.6, N 0, 2.52, 1.88, 1.46, 1.0. Auto selection `0x1007ded0`: threshold 6000 RPM when throttle > 0.8 (`0x1022ddac`), else 3200; pick the lowest gear under it; no hysteresis. The port is the same. RPM targets (1050, 3950, 5450, 550, `4*dt`) and the engine damage table also match. Do not add shift hysteresis.

### 3.2 T1: gear cap under damage
`0x1007ce30..0x1007ce6f` reads the TRANSMIS component's **health** (4 = intact) and caps the gear *index*, where 1 = neutral and 2 = first:

| Health | Damage tier | Retail max | Port max (`GEAR_TABLE`) |
|---|---|---|---|
| 4, 3 | 0, 1 | 4th | 4th |
| 2 | 2 | **2nd** | 3rd |
| 1 | 3 | **1st** | 2nd |
| 0 | 4 | **neutral** | 1st |

Waves 7, 8 and 12 read the index as a gear number. Fix: `[4, 4, 2, 1, 0]`, and make sure gear 0 gives neutral RPM and no drive (the current selector loop and `clamp(1, 4)` assume at least 1). Reverse: the clamp is on the forward path; do not cap reverse without reading it. Note that neutral at tier 4 can strand a player, which is retail behaviour.

### 3.3 T2: reverse engagement delay
`0x1007c670` sets a timer at `+0xf0`: 0.5 s going into reverse, 1.0 s coming out (when the caller passes the delay flag). While it runs, `0x1007cbb0` skips the gear and torque update, and the sibling `0x1007d2b0` zeroes throttle. **I** the player sees no drive for that time; which callers pass the flag for keyboard input is not traced. The port flips instantly (`vehicle.rs` ~950). Check in a capture before shipping; it is very noticeable.

### 3.4 A1: transmission grind
`0x1007d140` plays `trnsdmg.wav` (`0x1026d750`) on a gear change while TRANSMIS health < 4. The port never references it.

### 3.5 Not re-examined
Handbrake turn-in, slip angles, burnout and landing: I did not disassemble beyond what `PHYSICS_RE.md` already records, so I make no finding. The landing formula in `vehicle.rs` ~1240 cites `0x10063144..0x10063558`; I did not re-verify it.

## 4. Visuals

- **Car ground shadow:** present (`model.rs` ~1872, `shadowmp.tga`). Not a gap. Retail also builds `Shadow_l`/`Shadow_h` 32/64 px targets (`0x1012a36d`); whether those are a projected silhouette is **NR**.
- **V1:** `litebeam.tga` appears only in the prefetch list (`i82-client/src/lib.rs` ~5800). Retail references it at `0x1010c58d`, `0x10110bc4`, `0x10110e74`, `0x101137b4`, `0x101139a4`. **I** light cones for headlights or lamps. Read one call site before drawing anything.
- **V2:** `weapons.rs` ~776 and `laser_beam_mesh` (`lib.rs` ~266). Damage matches (`4800/s`). Retail loads `tfx_lasr.tga` (`0x101b28e5`) and `lfhlaser.tga` (`0x101b296d`); I did not recover whether it draws a continuous beam. Get a retail capture first.
- **Water:** all maps set level 0.5 or 0.0, alpha 128; m08 animates at 0.2 instead of 2.0. The port draws one tinted, metallic plane using the reflection map (`scene.rs` ~487). The tint and material are port inventions; how much water is visible on m02/m04/m09 and what retail looks like there are **NR** without a capture.
- **Fog, underground, sky:** `UndergroundLightingConfig` covers the altitude band. The port scales fog distances by 2.5 (surface) and 1.6 (underground); a deliberate choice, not re-audited.

## 5. Wave 32 lanes

| Lane | Work | Files | Check |
|---|---|---|---|
| A. Transmission | T1, T2 (after a capture or caller trace), A1 | `vehicle.rs`, `i82-client` | unit: tier 3 never passes 1st; tier 4 gives no drive; tier 0 unchanged |
| B. Switches | W2 first (one line), then W1 | `world.rs`, `i82-sim/lib.rs` | unit: parked-car exit spot no longer holds a gate; switch needs X on foot |
| C. Parked cars | W3, after the owner's decision | `i82-sim/lib.rs` | m02 spawns 9 unoccupied carts plus roster bots |
| D. Headshot | H1 | `weapons.rs` | no ejection at full condition; rate rises with damage |
| E. RE only | laser beam, `litebeam` use, m08 switch, gate handler | docs | a C or NR verdict per item |

A, B and C all touch `i82-sim`; B and C share `lib.rs`, so run them in order. D and E are independent.
