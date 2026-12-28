# Wave 22 Parity Audit

Method: static disassembly (`objdump`) of `.game-data/re/i82sim.unpacked.dll` (base `0x10000000`) and reads of `i82.zfs` / `tga.zfs`. Nothing was run in retail and no source file was changed. Line numbers for our code are as of this audit; Wave 22A/22B were editing in parallel, so re-check them before editing.

Labels: **C** = read directly from the binary or data; **I** = inferred; **NR** = not recovered.

## Priority

| P | Gap | Retail | Ours | Lane |
|---|---|---|---|---|
| 1 | Target lock | 2.0 s, no decay, per-type cone, 300 m | 1.1 s, decays, single cone, ≥450 m | B |
| 1 | Targeting keys and selection | E/F, nearest first | T/Y, list order | B |
| 1 | L.A.R.S. | needs a target; lead 2.0 s; strike at 3.5 s; 64 m banded blast | fires blind at 95 m; lead 1.4 s; 26 m | E |
| 1 | Missile flight | 1 m/s → Bullet_Velocity; turn = speed/10 rad/s | constant speed, lerp 6·dt | E |
| 2 | Airborne damping | none | `1-1.35·dt` on pitch/roll | A |
| 2 | Contact springs, friction, impact damage | section 1 | differs | A |
| 2 | SuCCLeR | impulse on body up axis, no flip | flips upright, +12 world Y | A/E |
| 2 | Lock/target HUD sprites | section 5 | differs | C |
| 2 | Camera | 90° FOV, 90/180° look snap, F3 = Target view | 65°, back only, F3 = hood | D |
| 3 | Lobby options and result text | section 6 | partly missing | F |

## 1. Physics

### Confirmed
- **Substeps** (`0x10062380`): `floor(dt·rate)+1`, 80 Hz player, 40 Hz others, dt capped at 0.1.
- **No self-righting and no angular damping.** Angular integration `0x10101170` only clamps |ω| > 5 rad/s. `0x10064370` looks like an uprighting torque but has no references (dead code).
- **Yaw assist** `0x10064190` (player, all four wheels skidding, > 8.1 m/s) is already ported.
- **Contact points:** 8 per vehicle at `veh+0x5c8`, fixed k = 40000, c = 5000 (`0x10056600`). Points 4–7 are always active; 0–3 only when wrecked (`0x100607f0`).
  - F = k·x + c·(x − x_prev)/dt, skipped if negative (`0x100648e0`). No clamp on penetration speed or force.
  - Depth > 2.0 m while moving inward: v = (v − 2(v·n)n)·0.2.
- **Roof slide / body friction** (same function): only when up·n < 0 or wrecked. f = 4·F; if tangential speed |t| < 20, f ×= 0.05·|t|; if not wrecked, f ×= −(up·n). No damage is applied here.
- **Impact damage** (`0x10063144..0x10063558`), once per contact episode, closing = −v·n:
  - closing > 20: `(closing−20)·closing·5`
  - roof landing (n·up < 0, speed > 10): add `(speed−10)·speed·5`
  - > 3000 on a wheel: `(dmg−3000)·0.015` % chance of suspension damage.
  - `Impact` sound if closing > 8, volume `min(100, 50+50·dmg/3000)`.
- **Fatal fall:** peak − y > 30 m (`0x100630a0`). Already ported.
- **Water:** flag at `wheel+0x1d0` (`0x100cb4ef`) has three readers: drag (×20 rolling, `0x100ccf6c`), surface effect (`0x100cb9de`), skid reset (`0x100cc0dd`). **No drowning, buoyancy or engine damage.** Whether water puts out fire is NR; ours does (`vehicle.rs` ~1090).

### Ours (`crates/i82-sim/src/vehicle.rs`)
- ~1383: the airborne ω damping is not retail. Remove.
- ~1176–1246: k/c are mass-scaled; v_pen clamped ±15 and F to 6 mg; friction lacks the −(up·n) factor; `apply_damage(v_pen*35)` is not retail.
- The bottom-out damage `(drop−4)·180` is a heuristic. Replace with the closing-speed formula; terrain and roof-landing terms are missing.

## 2. Specials (`0x101c4f70`, switch table `0x101c5d43`)

- **SuCCLeR** (`0x101c5479..0x101c57da`), C: cars only. `v += up·14 + fwd·0.25` if v·fwd ≥ 0, else `v += up·14 − fwd·0.25`. `up` is the body axis, so an inverted car is pushed into the ground. No flip. Ours (`i82-sim/src/lib.rs` ~1260) flips and adds 12 to world Y.
- **Chaff** (`0x101c57e5`, object `0x101a1f80`, update `0x101a2260`), C: a mortar flare (`mflare1.six`), local velocity (0,38,0), gravity −9.8, life 10 s, one burst of 59 particles (type 0x17) at apex, removed on ground hit. Ours is a backward toss with a 3 s ttl.
- **Flare** (`0x101c59bf`): spawns effect `0x1c` (`pfx_flare.tga`) at the vehicle transform (C). Duration and radius NR.
- **Fire-X** (`0x101c5afc`, object `'FIRX'` `0x10186c60`): effect on fire not decoded (NR).
- **Seeker decoy rule** for chaff/flare: NR. Keep ours, labelled as ours.

## 3. Lock-on, missiles, L.A.R.S.

### Lock-on (C)
- Component ctor `0x100b5b00`, update `0x100b6760`: progress += dt·0.5, so **2.0 s**. It resets to 0 instantly on leaving the cone or changing lock type. No decay.
- Cone (`0x100b6440`), with f/u/r = target offset on body axes, d = its length:
  - IR: `f ≥ 0.7071d`, `|u| < f`, `7.5r² < f²` (±20.1° sideways).
  - Radar: `f ≥ 0.832d`, `3u² < f²`, `3r² < f²`.
  - Rear-mounted weapon (`+0x21c == 3`): f is negated.
- Range (`0x100b6140`): horizontal distance ≤ **300 m**, not the weapon's Max_Range.
- Valid target (`0x100b61a0`): not self, not wreck, engine running (one special-slot case overrides this for other teams).
- **Shields do not block the lock** (`0x100b6940`). At progress 1 a shield shows `targshld.tga`.
- A missile homes only if progress == 1 and the lock type matches (`0x100b6a30`, called at launch in `0x101b0270`).

Ours (`lib.rs` `update_target_lock` ~1884): 3D dot > 0.88, range `max(Max_Range, 450)`, +0.9/s, −1.4/s, shield blocks the lock.

### Targeting keys (C)
`0x100b6bc0`, handlers `0x1009486c` (Enemy, **E**) and `0x1009493f` (Friendly, **F**): with no target, or one on the wrong side, pick the **nearest** valid one (3D). Otherwise take the next valid one in entity-list order, wrapping. Keys confirmed in `bindings.def`. Ours `cycle_target` (~1828) starts at list index 0 and is bound to T/Y. `KeyE` and `KeyF` are already used in the client, so those bindings need moving.

### Missile flight (`0x101ad080` ctor, `0x101ad2a0` update)
- IR uses `0x101b0270`, radar `0x101c3780`; both derive from this base with `missile1.six`. (C)
- Initial speed 1.0; acceleration = 0.5·max speed (so 2 s to full). (C) Max speed is weapon `+0x168`, taken to be Bullet_Velocity = 100 (I).
- Steering (`0x101ad901`): per-step rotation toward the target = `speed·dt/10` rad, so 10 rad/s at 100 m/s. No proportional lerp and no seeker cone was found in the update. (C)
- Lifetime comes from weapon `+0x16c`; its derivation is NR.
- Inherited shooter velocity: NR.
- Fire-Rite rockets may share the acceleration: NR.

### Explosion damage (`0x10079aa0`, C)
- Missile hit (`0x101b0460`): full damage to the struck car, plus a blast (`0x10083a40`) of radius `0.0025·damage` (IR 18.75 m, radar 25 m).
- Default falloff: `(r² − d²)/r²`.
- Banded falloff (L.A.R.S.), with e = r/8: full for d < e; `1 − 0.975(d−e)/e` for e ≤ d < 2e; `0.025·(1 − (d−3e)/(3e))` beyond (zero at 6e).
- A ×0.4 modifier exists for one object condition (`0x10079e39`); its meaning is NR.

Ours: splash radius 6 for all missiles and rockets, linear falloff (`weapons.rs` ~1165).

### L.A.R.S. (`0x101b18b0` ctor, `0x101b1bc0` update, beam `0x1018a6f0` / `0x1018abb0`)
`guplink.wdf`: ammo 5, Fire_Rate .15 (6.67 s reload), damage 70000, Max_Range 1600.
- **No target → nothing fires** and the trigger is cleared (C). The target is the owner's vtbl `+0x118`, read as "current target" (I). No lock-progress or range check was found on the player fire path.
- Aim point = target position + velocity·(2.0 − second update argument, taken to be ≈0) (I for the argument), dropped to ground height. It is fixed at fire time. (C)
- Beam: width 0.5 for 1 s; widens to 8 over 1 s; **damage 1.5 s later (3.5 s after firing)**; state ends at 4 s, then 1 s fade. (C)
- **Blast radius 64 m**, banded: full within 8 m, 2.5 % at 16 m, zero at 48 m. (C)
- Sounds `wlarfira.wav` (fire) and `wlarfirc.wav` (beam); texture `tfx_lars.tga`.
- `0x101b24d0` (timer ≤ 0, 100–200 m, in front) looks like the AI fire test (I).

Ours (`weapons.rs` ~754): no-target shot 95 m ahead, lead 1.4 s, falling projectile (~2 s), radius 26, linear.

## 4. Camera and views

- Bindings registered at `0x100f7cb0`; view handler `0x100c6750`. F1 interior, F2 chase, **F3 Target**, F4 cinematic. (C)
- **F3:** if there is no target, auto-acquire the nearest enemy; switch only if one is found. Mode update `0x100c3750` uses constants −2.5 and 0.8, ×1.5 when `[view+0x40] < 1.1`, and distance `max(1, 7/[view+0x40])`. Mapping these to offsets is I.
- **FOV 90°** (`0x100c2948`), applied through `0x10169cb0` as `cot(fov·π/360)`, horizontal (C). At 4:3 that is about 73.7° vertical (I, depends on aspect handling). Ours is 65° vertical (`i82-client/src/lib.rs` ~1189, ~6156).
- **Look** (`0x100c2d40`, chase): left +90°, right −90°, back 180°, instant snap, axis threshold 0.5. Default keys: Left, Right, Down arrows. Ours: `V` for back only.
- **Near clip:** 0.1 interior, 0.5 otherwise.
- **Chase:** pitch 10°, distance `max(1.5, 5.5/[view+0x40])`.
- **Binoculars:** held input sets view flag bit 6 (`0x100c6bbf`). The consumer and zoom FOV are **NR**. Do not invent a value as "retail".
- **Rear-view mirror:** only the config key (`0x10071bde`) was found. Rendering NR.

## 5. HUD target sprites (C)

| File (`tga.zfs`) | Content |
|---|---|
| `lockgraf.tga` 32×32 | 1 px white hollow square |
| `t_rect3.tga` 8×8 | red L: top row and left column |
| `target_t.tga` 8×8 | 4×4 centred yellow square; loaded at `0x1014dd0b` into the radar widget, so a **radar blip**, not a HUD box |
| `targshld.tga` 32×32 | red struck-through shield |

- **Box** (`0x10153650`, called `0x10154249`): four corner quads, each 0.25·w × 0.25·h, of `t_rect3` using UV 0..0.75, rotated per corner (UV tables `0x10275618/638/658/678` = TL, TR, BR, BL). Minimum size 20 px. Label is the target name or "Target".
- **Lock** (`0x10154251..0x101544d9`), only while p > 0:
  - Box expanded by 0.25·w and 0.25·h on each side (call it E).
  - Four **full-size** `lockgraf` frames of size E, offset up, down, left and right by `(1−p)·E/2`, merging at p = 1.
  - Yellow while p < 1, green at p = 1.
  - At p = 1 with a matching shield: draw `targshld` (yellow tint) instead of the frames.
  - `clockon2.wav` loops while 0 < p < 1; `clockon3.wav` at 1.

Ours (`i82-ui/src/lib.rs` ~2425): rotated red `lockgraf` corners, shield shown on lock, `t_rect3` stretched whole.

## 6. Multiplayer and shell

- `I82ShellDll.dll` (at `.game-data/i82/`) is **packed**; static strings show only the stub and imports. Shell cues and screen behaviour cannot be recovered this way.
- **There is no `options.ldl`.**
- `editgame.ldl` options: name, password, description, game type, map, max players, AI players, Potato, Team(s), Time Limit, **Auto-Respawn**, **Synchronize Launch**, Max $ Value, max weight, weapon/vehicle/component restrictions.
  - Restrictions, max value and weight, time limit and potato timer exist in ours.
  - No Auto-Respawn or Synchronize Launch control was found in `web/`.
- `result.ldl` / `strings.ldl`: columns Name, Make/Model, Score, Kills, Skill (and Rank); `"<game>'s Game Results"`, `"Winner:"`, `"The condition to win was based on number of" … "won with" …`, `"It's a tie game!!"`. Ours says `"<name> WINS!"` / `"DRAW MATCH!"`.
- Skill/Rank and the Standings dialog imply persistent online ranking (I).
- **Retail score values and respawn delay: NR** (not traced). Ours uses 4.5 s (`vehicle.rs:609`).

## 7. Wave 23 lanes

Lanes own separate files or functions. B and E both touch `lib.rs`, and A/E share the SuCCLeR block; give each block one owner.

**A — physics** (`vehicle.rs`, SuCCLeR block in `lib.rs`)
1. Delete airborne ω damping.
2. Contact springs k 40000, c 5000, no clamps; add the −(up·n) factor; remove `v_pen*35`. Check that ride and settle stay stable at our substep; if not, report it rather than re-adding clamps silently.
3. Replace the bottom-out heuristic with the section 1 impact formula.
4. SuCCLeR per section 2.
- Tests: an inverted car stays inverted in the air and after SuCCLeR; closing 20 m/s does 0 damage, 30 m/s does 1500.

**B — lock and targeting** (`lib.rs` `cycle_target`, `update_target_lock`; client bindings)
- 2 s ramp, instant reset, per-type cones, rear mirroring, 300 m horizontal, shields do not block; nearest-first E/F.
- Tests: locked at 2.0 s and not 1.9 s; one step outside the cone gives 0.

**C — HUD** (`i82-ui`)
- Section 5 box and lock animation. Drive the shield icon from "locked and shielded"; B must keep progress running on shielded targets.
- Tests: frame offsets at p = 0, 0.5, 1.

**D — camera** (`i82-client`)
- Horizontal 90° FOV, look 90/180 on arrows, F3 Target view with auto-acquire. Check for existing arrow-key uses first. Leave binoculars and mirror alone until recovered, or mark them as our own design.

**E — weapons** (`weapons.rs`, chaff block in `lib.rs`)
1. L.A.R.S.: target required (no ammo use otherwise), lead 2.0 s, 3.5 s delay, 64 m banded blast.
2. Missiles: start at 1 m/s, accelerate at 50 m/s², rotate by `speed·dt/10`. Revisit projectile lifetime so the slower start does not cut range.
3. Splash radius `0.0025·damage`, `(r²−d²)/r²`.
4. Chaff as an upward mortar with apex burst.
- Tests: falloff values at 8, 16 and 48 m; L.A.R.S. with no target spawns nothing.

**F — lobby and results** (`web/`, `mp.rs`)
- Auto-Respawn and Synchronize Launch options; retail result wording. Semantics of "off" (elimination) and of synchronized launch are I; confirm the design before coding.

## Still open
Binocular FOV, mirror rendering, flare lifetime/radius, Fire-X effect, decoy/seeker rule, missile lifetime, retail scoring and respawn delay, packed shell behaviour.
