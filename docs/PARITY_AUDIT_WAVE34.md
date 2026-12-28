# Parity audit, Wave 34: specials, shields, modes, arenas, shell

2026-12-27. Read-only. Sources: `objdump` of `.game-data/re/i82sim.unpacked.dll`, `.msa`/`.wdf`/`.ldl`/`.txt` extracted from `.game-data/i82` to `/tmp`, code reading. The game was not run. Wave 34 was editing the tree, so line numbers are approximate.

**C** = confirmed in binary, data or code. **I** = inferred. **NR** = not recovered.

## 0. Priority

| # | Gap | Sev | Label |
|---|---|---|---|
| S1 | Surge Shield does not block MaGMA in retail; the port blocks it | P1 | C (one reader of the bit) |
| M1 | No team Kill Fest: no team score, no team win | P1 | C retail has teams, I scoring rule |
| A1 | `Light_Object_Header` lights are parsed and never used (m04 102, m09 102, t23 103, t08 9) | P1 | C |
| S2 | Flare/chaff: retail decoy pulls the missile in and detonates it within 8 m | P2 | C, selection rule I |
| S3 | Fire-X takes 0.5 s to put the fire out; port is instant | P3 | C |
| U1 | Possibly unused shell `.rim` art | P3 | I |

## 1. Specials and shields

### 1.1 Specials
Type index (name table `0x1027a060`, jump table `0x101c5d43`): 0 SuCCLeR, 1 Chaff, 2 Flare, 3 Fire-X, 4 NO2. All ship `Max_Ammo: 5`, with a 2.5 s lockout (`0x101c4ffc`) (C). Port charges and lockout match.

- **SuCCLeR** is a jump jet: four wheel effects plus an up impulse (`0x101c50e7..0x101c57e0`). It strips no status, Karpoon, fire, oil or mine. The WDF description agrees. Port matches (C). No radius.
- **Fire-X** (object ctor `0x10186c60`, timer `0x3f000000` = 0.5 s): when the timer expires it removes the victim's burn status (`0x10079a30`) and clears the car's flame effect. No immunity afterwards (C).
- **NO2** adds 5.0 s (`0x101c5cd5`). Port matches.
- **Decoys** (S2). The decoy update at `0x101b62b0` takes a guided missile, compares it against the decoy and its current target, retargets with `0x101aeba0`, and when the target is this decoy and distance^2 < 64 calls the missile's `+0xa4` (detonate) (C). The exact comparison, the decoy-to-type mapping (IR vs radar) and any count limit per decoy are **NR**.
  Port (`lib.rs` ~2172): every matching missile within 110 m is steered at the decoy, whoever it was aimed at, and is never detonated by it.
- There is no `sdecoy` item (C, five types only).

### 1.2 Shields
Bits at vehicle `+0x378`, set by name at `0x1005d112..0x1005d264` (C):

| Bit | WDF name | Readers | Port |
|---|---|---|---|
| 0x01 | Flame | flame jet `0x10185ae2`, fire patch `0x10061897` | ok |
| 0x02 | Acid | `0x1019ea37`; no acid WDF ships | n/a |
| 0x04 | Heat missile | `0x100bf5bc` | ok |
| 0x08 | Radar missile | `0x100bf51c` | ok |
| 0x10 | CHIP (Smell-So-Swell) | CHIP Karpoon `0x101a3c13` | ok |
| 0x20 | Electro (Surge) | **only** `0x101af303`, in the class using `wkarhav2.wav` (HaVIK) | S1 |
| 0x40 | Energy (Reflect-o) | damage `0x10079cca`, laser `0x101b3931` | ok |

**S1.** `weapons.rs` ~1305 gates `KarpoonMagma` on `surge_shield`. Remove that gate and keep it on HaVIK.

Loadout cap (readme: at most 1 shield, 2 specials): specials are capped in `garage.js`. The shield cap was not checked.

## 2. Modes

Retail modes are Scored, Kill Fest, Hot Potato, Capture the Trout and Race (`strings.ldl`). The DLL mode strings are `scored`, `kills`, `hotpotato`, `ctf`; there is no `race` among them (C).

- **Death Tag does not exist.** No string in the DLL, shell strings, `.ldl` or readme (C).
- **Kill Fest (M1).** `strings.ldl` `killfest_numteams`: "Kill Fest requires 2-4 teams." The readme covers "change teams in ... Team Killfest", and `simtext` 12-17 are team win lines (C). Port: `is_team_mode` is Capture the Trout only (`lib.rs` ~237), and Kill Fest victory reads individual kills only (`modes.rs` `step`). Summing kills per team against the condition limit is **I**. Whether a teams-off Kill Fest is legal is **NR**; keep FFA.
- **Hot Potato.** Teams must be 0, timer 15-300 s (`strings.ldl`) (C). The host UI has the timer field. Scoring, give-back and timer were covered earlier and were not re-derived.
- **Capture the Trout.** Shell text says 2 teams only, while the DLL and `simtext` handle four (C). Carry slowdown: **NR**, none found in strings; do not add one. Drop, return and scoring not re-disassembled.
- **Race.** Condition unit is "Lap" (`gamecond4`). The shell names 7 race locales (Sewer Speedway, Vegas Indy, Zion, MotoX, Redwoods, two Slick Tracks), but only `a01`/`a02` here have `CheckPoint` paths (C). Where those tracks live is **NR**. Wrong-way detection: **NR**. No change recommended.

## 3. Arenas

34 `.msa` files: `m01`-`m15`, `a01`, `a02`, 17 `t*`.

- **Objects:** placements are only `.stf` (11609) and `.vdf` (429), plus 335 lights (C). No separate hazard, boost, jump-pad or conveyor object type appears. Behaviour of each of the 382 `.stf` classes was **not** audited.
- **Hazards:** all maps give surface damage to Light-Vegetation (3) and Rock (12); water level is 0.5 (0 on m10, m11). No lava or acid map entry. The port applies surface damage (`vehicle.rs` ~1181); its scale was not re-verified.
- **Lights (A1):** fields are RGB, `Light_Radius`, `Light_Distance`, `Prelight`. `msa.rs` fills `MsaLevel::lights`; only `i82-inspect` reads it. m09 and t23 are sewer maps. Falloff curve and the meaning of `Prelight`: **NR**.
- **Fog/sky:** per-map values are parsed. The port defaults to fog x2.5 with a 1999 toggle, which looks deliberate.
- **`Finite_State_Machine`** (`t*.SLC`) is campaign scripting, out of scope here.

## 4. Shell (U1, I)

374 `.rim` files. About 74 are named literally in `web/`; about 177 are referenced by `.ldl` (prefix match) but not named there, mostly `siaa*`, `sgsl*`, `sopl*`, `sman*`, `smpg*`, `smpl*`. This is a text-match estimate: the port may build names at run time, and many belong to GameSpy-era screens. No screen was visually compared. Confirm per screen before doing any work.

## 5. Wave 35 lanes

| Lane | Work | Files | Check |
|---|---|---|---|
| A. MaGMA and Fire-X | S1, S3 | `i82-sim/weapons.rs`, `lib.rs` | unit: Surge car takes MaGMA beacon, resists HaVIK; burn ends at 0.5 s |
| B. Team Kill Fest | M1 | `i82-sim/modes.rs`, `lib.rs`, `i82-server/mp.rs`, `web/` setup | unit: team sum reaches limit; friendly kill -1; FFA unchanged |
| C. Arena lights | A1 | `i82-render` (+ client spawn) | build; view m09. Cap active lights for WebGL |
| D. Decoys | S2 | `i82-sim/lib.rs`, after A | unit: missile detonates within 8 m of decoy; car not damaged at range |
| E. Shell art inventory | U1, research only | report | per-screen list of missing sprites |

A, B, C and E are independent. D shares `lib.rs` with A.
