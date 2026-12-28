# Parity audit, Wave 23

Method: static disassembly of `.game-data/re/i82sim.unpacked.dll` (base `0x10000000`) plus data from `i82.zfs`, the manual and readme. Nothing was run in retail and no source changed. Line numbers are as of this audit; Wave 23B is editing concurrently, so re-check them.

Labels: **C** Confirmed (read directly), **I** Inferred, **NR** Not Recovered.

## 0. Priority table

| # | Gap | Impact | Label |
|---|---|---|---|
| 1 | Heat and radar shields never stop an in-flight missile in ours | High | C |
| 2 | CTF scoring, drop and return rules differ | High (MP) | C |
| 3 | Respawn is fire-button driven; ours is a 4.5 s timer with no occupancy check | High (MP) | C |
| 4 | Hot Potato: 60 s default, quadratic spin, no blast, no instant re-pass | High (MP) | C |
| 5 | Shields give full immunity; ours has partial or missing cases | Medium | C |
| 6 | Kill Fest / Scored / Hot Potato score values | Medium | C |
| 7 | HUD ignores the retail `font.tga`/`font.met`; cockpit gauges unused | High (visual) | C |
| 8 | Missile lifetime is `range/speed` | Low | C |

## 1. Multiplayer modes, scoring, respawn

Settings struct `[[0x102edd18]+0x1b0]` (**C**): `+4` game type (0 scored, 1 kills, 2 hotpotato, 3 ctf), `+0xc` max players, `+0x10` goal, `+0x18` time limit in seconds (`0x1004398c`), `+0x1c` team count (CTF 2..4). `+0x14` potato timer and `+0x39` auto-respawn are **I**.

### 1.1 Win rules

- **C** Score value `0x10043e30`: Scored = cash; Kill Fest = kills; Hot Potato = wins − losses; CTF = catches.
- **C** Goal `0x10041fe0`: Scored `settings+0x10 × 800`; others `settings+0x10`. Ours hard-codes 5 for CTF.
- **C** Win check `0x10044220`: team modes sum per team; ends on goal or time-out (highest wins, tie = "It's a tie!!"). Packet `0x3949` follows 5.0 s later (`0x10043d67`).
- **C** Lobby text: Hot Potato has no teams, potato time 15..300 s; CTF needs ≥4 spawns per team, team 0 ≥6 (`0x100344d0`).

### 1.2 Per-kill scoring (`0x100421a0`, jump table `0x100428ee`)

| Event | Retail (**C**) | Ours |
|---|---|---|
| Kill Fest / Scored enemy kill | killer kills +1, victim deaths +1 | KillFest matches |
| Team kill | killer kills −1 | Scored: also cash −2500, score −2500 (not retail) |
| Suicide / no killer | deaths +1, kills −1 | verify |
| Potato explosion | victim losses +1; every other **living** player wins +1 | all other rows incl. wrecked, plus score |
| Ordinary kill in Hot Potato | nothing | verify |
| CTF catch | catches +1 (team total = sum) | +5 player score |
| CTF kill enemy carrying your team's trout | saves +1 instead of a kill | none |
| CTF teamkill a carrier | saves −1 | none |
| CTF die with trout, no killer | saves −1 | none |

- **C** Scored salvage (`0x10042070` → `0x100415c0`, floor 0): victim value `[obj+0x200]` (`0x1007eec0`), negated for team 0 ("BAD FORM", SimText 138), 0 for a same-team killer. The function returns early in multiplayer, so it is campaign-only.
- **NR** How multiplayer "Scored" accrues cash. Do not copy the campaign rule into MP without evidence.

### 1.3 Capture the Trout

- **C** Flag vtable `0x1022e138` (`FLAG`), collision `0x10078100`. Capture needs the target base and your own trout at home (`base+0x2f4`).
- **C** An enemy base's trout can be taken. Your own at home is ignored. A carried trout cannot be stolen.
- **C** No dropped state, no return timer, no touch-save. A holderless trout is re-attached to its base by the 5.0 s manager tick (`0x10030c78`), so it returns within 5 s.
- **C** Ejection/bail-out moves the flag between vehicle and pedestrian (`0x100783c0`, `0x10078480`).
- **NR** Numeric pickup radius (it is the collision mesh of `a_cptflb.six`, `Max_Radius 42`).
- Ours (`modes.rs` `step_ctt`): radius 8.5 m, 12 s / 30 s drop timers, touch-save +1, capture +5, win at 5.

### 1.4 Hot Potato

- **C** Default 60.0 s (`0x10087ce1`), overridden by the lobby value. Ours 25 s.
- **C** Spin `ω = (1−x²)·2π/5 + x²·4π`, `x = 1 − t/T`, clamp 4π (`0x10088a50`). Ours linear.
- **C** Number over the potato: green > T/2, yellow > T/4, red ≤ 10 s flashing at 0.5 s (`0x100888ab`..`0x10088a35`).
- **C** At zero the carrier is destroyed. No special blast on bystanders. Ours emits a 12 m explosion.
- **C** 5 s no-give-back (`0x100861a0`) matches ours. No 0.45 s handoff cooldown found.
- **C** After the explosion the potato is reassigned on the 5 s tick, timer reset to T, to the next player id after the last owner (`0x10044eb0`), needing ≥2 eligible. Ours: immediate, seeded random.

### 1.5 Respawn and spawn choice

- **C** There is no fixed respawn delay constant. Loop `0x100d7fea`..`0x100d813e`: once the dead actor is hidden (`0x20000000`), **Weapon Fire** (or auto-respawn, **I**) sets `0x80000000`; manager `0x10030360`..`0x100304f2` spawns at once.
- **NR** Time from death to hidden (the wreck phase).
- **C** Spawn `0x100312d0`: random start index, walk the list circularly, first spawn of the right team with no actor within 4 m (`0x100313a0`); if none, retry next frame. CTF uses `spawn+0x34 == team`, other modes team-0 spawns.
- **NR** Spawn invulnerability: none found.
- Ours: `vehicle.rs:609` 4.5 s; `lib.rs` ~1485 deterministic index, no occupancy check.

## 2. Specials, missiles, lifetimes

### 2.1 Missile guidance

- **C** Each frame the missile asks the target whether it is still trackable (vtbl `+0xac`: IR `0x101b0550`, radar `0x101c3a60`), which calls vehicle IR `0x100bf5a0` / radar `0x100bf500`. On false the target is cleared for good (`0x101ad569`).
- **C** IR is refused by heat shield (flag `0x4`), radar by radar shield (flag `0x8`). Ours only draws the shielded icon (`lib.rs` ~1993); `weapons.rs` homing never checks, so **both shields are useless against missiles**.
- **C** Engine-off (`vehicle+0x41c == 0`) is not re-checked in flight; it applies only with the other argument value, which in-flight calls do not pass.
- **C** A vehicle timer `+0x380` overrides both shields (`0x100bf830` sets `max`). **I** It is the MaGMA beacon: its one caller is the `magping.wav` projectile class (`0x101b5ee5`).
- **I** Ours redirects every missile to the nearest beaconed car (`weapons.rs` ~892). I found no such retarget in the missile update, but did not search exhaustively. Verify before changing.
- **C** Homing has a 1.0 s countdown (`+0x1d8`), cleared early for one actor class (`MXFA`, `0x101ad514`). **NR** what that wobble/no-wobble phase does.

### 2.2 Lifetimes and speeds

- **C** Weapon `+0x16c = Max_Range / Bullet_Velocity` (`0x101c8226`), passed to the projectile as lifetime `+0x1a0`. IR 10 s, radar 12 s, Fire-Rite 4 s.
- Ours: `(range/speed + 2).clamp(4, 12)` for missiles (`weapons.rs` ~825). Keep in mind that starting at 1 m/s and accelerating at `speed/2` gives about 900 m of IR reach in 10 s.
- **C** Fire-Rite flies at constant velocity (projectile update `0x101bd210`; rocket vtable `0x10234a60`). No acceleration. An optional terrain-following flag `+0x1ac` holds height near ground + 0.85.
- **NR** Whether rockets inherit shooter velocity (ours adds 0.35×).

### 2.3 Countermeasures

- **C** Fire-X (`FIRX`, ctor `0x10186c60`, update `0x10186ed0`): 0.5 s emitter that follows the car, then removes the burn entry (`0x10079a30`). No lasting immunity. Ours clears `fire_timer` at once, which is close. Ammo 5, rate 2.
- **C** IR flare use (`0x101c59bf`..`0x101c5af7`) spawns effect type `0x1c` with car velocity and nothing else at that site.
- **NR** Any seeker reading flares. No flare test exists in the missile code read. Ours 3 s decoy with 110 m retarget is unverified; keep it, marked as ours.
- **NR** Chaff effect on seekers.

## 3. Binoculars, Target View, look keys

- **C** "Toggle Binoculars" (`0x102ee9b0`, bound at `0x100f7ce3`) sets view-flag bit 6 (`0x100c6bbf`). The word goes to the active view's input method (`0x100c6c56`), and FOV is then read from vtbl `+0x20` (default returns `view+0x18`).
- **NR** The bit-6 reader and binocular FOV. The view input handlers read only bits 0..5. The bit-6 tests at `0x100c19cf` are on the vehicle input word, a different struct. This corrects any earlier reading of them as binoculars. Do not guess a zoom as "retail".
- **C** F3 update `0x100c3750`: eye `E = A.pos + (0, −2.5·k, 0)`, direction `B.pos − E`, output yaw = atan2, pitch = asin, distance `max(1, 7/k)`, pivot offsets `+0x10 = −2.5`, `+0x14 = 0.8` (both ×1.5 when `k < 1.1`), `k = A+0x40`. View flag `+0x88` swaps A and B.
- **I** A is your car and B the target, so F3 is an orbit camera on your car whose aim line passes to the target; `+0x88` gives the reverse view. `k` is probably a model scale. **NR** its value.
- **C** Look keys snap ±90° / 180° (`0x100c2d40`). FOV 90° (`0x100c2948`, see W22); ours 65° vertical (`i82-client/src/lib.rs` ~1189). **NR** whether retail's 90° is horizontal.
- Ours F3 (`i82-client/src/lib.rs` ~1404): 5.5..9 m behind, +3.1 m, looks at target. Same idea; retail distance scales with `k`.

## 4. Shields and armor

**C** WDF `*_Shielding` names become bits on `vehicle+0x378` (parser `0x1005d11c`..`0x1005d264`). No shield has ammo, charge or damage values. `0x101cb230` only flashes the shield icon (2.5 s), so shields are never used up.

| Bit | Shield (file) | Retail readers (**C**) | Ours |
|---|---|---|---|
| `0x01` | Flame (`gshflame`) | fire hazard `0x10061897`, flame spray `0x10185ae2`, `0x101a6d31`: no damage | patch and burn blocked; **direct Flame damage still applies** |
| `0x02` | Acid (no WDF shipped, **I**) | `0x1019ea37` | n/a |
| `0x04` | Heat (`gsheatms`) | IR trackability, lock indicator `0x100b69e0` | **indicator only** |
| `0x08` | Radar (`gshradrm`) | radar trackability, lock indicator | **indicator only** |
| `0x10` | "Smell-So-Swell" (`gshpress`) | CHIP karpoon `0x101a3c13`: effect blocked | matches |
| `0x20` | Surge (`gshlctro`) | Havik karpoon `0x101af303`: effect blocked | matches for Havik |
| `0x40` | Reflect-o (`gshenrgy`) | L.A.R.S. blast skipped entirely (`0x10079cda`, caller `0x1018ad58`); beam projectile `0x101b3943` (**I** laser) | ×0.35; should be 0 |

- **C** A shield-blocked CHIP or Havik karpoon can ricochet (`0x101bdb50`, incidence limit 0.65, one call in four refuses), else it disappears.
- **NR** A surge-shield check for MaGMA. None of the `+0x378` readers sits in the MaGMA class; ours blocks it.
- **C** Armor (`garmor.wdf`): `Armor_Points 1500`, weight 750, price 195. **NR** any special damage multiplier for it.
- **C** Readme: MP and Instant Action allow at most 1 shield (armor excluded) and 2 specials.

## 5. Visual fidelity (code read only; nothing rendered or compared by screenshot)

1. **HUD font (C).** `i82-formats/src/font.rs` parses `font.met`, but no crate uses it; the HUD draws Bevy's default font. Highest value for the effort.
2. **Cockpit instruments (C).** `cvpitdef.sbx` has `G_speed`, `G_tachometer`, `G_Radar`, `G_weapons`, `G_mirror`, `G_ARROW`. No crate references them; dials are 2D overlays. Lamps (`G_al*`, `G_da*`) are already handled.
3. **Mirror (C** node exists, **NR** retail render parameters).
4. **FOV (C)** 65° vs retail 90°: see section 3; check the axis before changing.
5. **Potato countdown (C):** coloured number over the potato, section 1.4.
6. **Radar (C):** colours, carrier tint, target box and engine-off hiding already match the manual. No change needed.

Terrain, sky, water, props and vehicle materials were **not** audited against retail; no claim either way.

## 6. Wave 24 lanes

`i82-sim/src/lib.rs` is shared by A and B: run A first, or give one owner all `lib.rs` edits.

**A. Modes and respawn** (`modes.rs`, `vehicle.rs` respawn, `lib.rs` spawn functions)
- Retail scoring table, configurable goal and time limit, CTF without drop/save states, potato 60 s, quadratic spin, delayed round-robin reassignment.
- Fire-to-respawn plus an auto-respawn option; random-start spawn walk with 4 m occupancy.
- Tests: catch scores +1; killing a carrier of your trout adds a save and no kill; holderless trout is home within 5 s; spin at `t = T/2` is `0.75·2π/5 + 0.25·4π`; an occupied spawn is skipped; no respawn without fire or auto.

**B. Shields and missiles** (`weapons.rs`, `lib.rs` specials and lock)
- Drop homing permanently when heat/radar shield applies, unless beaconed; Flame shield blocks direct flame; Reflect blocks L.A.R.S. and laser fully; lifetime `range/speed`.
- Tests: IR at a heat-shielded car flies straight; same car beaconed is homed; radar equivalent; reflect takes 0 L.A.R.S. damage; flame shield takes 0 flame damage.

**C. HUD font** (`i82-ui`)
- Render HUD text from `font.tga`/`font.met`.
- Test: glyph UVs for a sample string match the metrics; missing files fail visibly, not silently.

**D. Cockpit and cameras** (`i82-render`, `i82-client`)
- Drive `G_speed`, `G_tachometer`, `G_Radar`; then F3 distance scaling. Leave binocular zoom and mirror until their parameters are recovered, or label them as ours.
- Test: needle angle against speed at two points; F3 keeps the target on screen.

## 7. Still open

Binocular reader and FOV; flare and chaff seeker effect; death-to-wreck delay; MP "Scored" cash; trout pickup radius; MaGMA shield rule and retargeting; missile 1.0 s homing phase; armor multiplier; retail FOV axis; mirror parameters.
