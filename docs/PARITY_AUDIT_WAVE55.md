# Wave 55 Parity Audit — `.slc` Mission Bytecode, `.obx` Objectives & `i82.ldl` Trip/Training

Static & binary verification from `i82sim.unpacked.dll` (`/tmp/i82sim.dis`), `i82.zfs`, `Data/Shell/ui565.zfs`, and `/tmp/i82_ldl/{i82.ldl,strings.ldl}`.

## 1. Retail `.slc` Compiled FSM Format (21/21 Shipped Files Byte-Exact)

Loader disassembly (`0x10007660..0x100083bb`) and VM loop (`0x1000e290..0x1000e873`) establish the exact 7-section binary format with zero trailing bytes across all 21 `.slc` files in `i82.zfs` (`a01`, `a02`, `mbrawl`, `mpotat`, `t01`..`t25`):

1. **Command Table**: `u32 count` (`135` in `a01`/`a02`/`mbrawl`/`mpotat`, `136` in `t01`..`t25`) × `[u8; 40]` null-padded command names (`0x00`..`0x87`).
2. **Object/Actor Table**: `u32 count` × `[u8; 48]` script object labels (e.g. `a01.slc`: `USERcar`, `USER`, `Gate1`, `Racer1..3`, `racebanner`).
3. **String Table**: `u32 count` × `[u8; 40]` VO/resource strings (e.g. `antrav00.wav`..`antrav18.wav`).
4. **Waypoint Paths**: `u32 count` × `([u8; 40] name, u32 n_pts, n_pts * [f32; 3])`.
5. **Concurrent Threads**: `u32 count` × `(u32 initial_pc, u32 param_count, [i32; 40] initial_slots)`. Loader (`0x100082c1..0x100083b8`) resolves `initial_slots[0..param_count]` into global variable pointers, then pushes `[old_bp=0, ret_pc=initial_pc]` so `bp = param_count + 1` and negative `ArgVal(-k)` addresses bound thread globals.
6. **Globals**: `u32 count` × `i32` initial values.
7. **Instructions**: `u32 count` × `(i32 opcode, i32 arg)` executed at up to 1,000 steps/thread/tick (`cmp [ebp-0xff8], 0x3e8` at `0x1000e2ea`).

### Exact 14-Entry VM Jump Table (`0x1000e873`, opcodes `1..=14`)

| Opcode | Target VA | Semantics |
| --- | --- | --- |
| 1 | `0x1000e350` | `PushConst(v)` — `*sp++ = v` |
| 2 | `0x1000e3a2` | `PushLocalAddr(off)` — `*sp++ = &bp[off]` |
| 3 | `0x1000e400` | `PushLocalVal(off)` — `*sp++ = bp[off]` |
| 4 | `0x1000e45e` | `ArgAddr(off)` — `*arg_sp++ = &bp[off]` |
| 5 | `0x1000e4bc` | `ArgVal(off)` — `*arg_sp++ = bp[off]` |
| 6 | `0x1000e51a` | `AllocLocals(n)` — `sp += n` |
| 7 | `0x1000e561` | `FreeLocals(n)` — `sp -= n` |
| 8 | `0x1000e5aa` | `Jump(pc)` |
| 9 | `0x1000e5de` | `JumpIfFalse(pc)` — branch if `[thread+0x10a4] == 0` |
| 10 | `0x1000e702` | `YieldJump(pc)` — set `pc` and yield thread until next tick |
| 11 | `0x1000e667` | `Call(pc)` — push `old_bp`, set `bp = sp`, push `pc + 1`, jump |
| 12 | `0x1000e736` | `Return(argc)` — restore `pc`/`bp`, drop `argc + 1`; finish thread if `sp == 0` |
| 13 | `0x1000e7b2` | `CallBuiltin(cmd_id)` — invoke `0x1000a200`, clear `arg_sp` |
| 14 | `0x1000e635` | `NotCond` — invert `[thread+0x10a4]` |

## 2. Retail `.obx` Objective Files (23/23 Shipped Files Parsed)

- `a01.obx` (Tape 1: Driving Basics): 6 objectives (`Approach the vehicle (1)`, `Press 'X' to enter the vehicle`, `Line up with the orange cones`, `Drive through the pairs of cones`, `Find the Practice Racetrack`, `Complete 3 laps around the racetrack`; failure quip `"Speed Kills"`).
- `a02.obx` (Tape 2: Instruments, Weapons, and You): 5 objectives (`Listen to the tape...`, `Cycle through your weapons...`, `Destroy the barrels.`, `Drive to the AVG Practice Racetrack.`, `Destroy all 3 drone cars.`).
- `t01.obx`..`t25.obx`: all 17 Trip story chapters parsed cleanly.

## 3. Retail DynaDyne Shell (`i82.ldl` & `strings.ldl`)

- `trainingwindow` (`i82.ldl` line 183): background `stropbg1.rim`, buttons `TAPE 1` (`DRIVING BASICS` -> `a01.msa`) and `TAPE 2` (`INSTRUMENTS, WEAPONS, AND YOU` -> `a02.msa`).
- `loadtripwindow` / `savetripwindow` (`i82.ldl` lines 2345..2445): frames `sls2bx11.rim` / `sls1bx11.rim`, listbox `sls1lbbg.rim`, filename box `sls1eb11.rim`.

## 4. Five Concrete Priorities for Wave 56

1. **Mission Script AI & Actor Bindings (`behave`/`goto`/`attack`/`follow`/`guard`/`spawn`)**: wire `.slc` actor commands (`Racer1..3` in `a01.slc`, drone cars & barrels in `a02.slc`, boss/escort cars in `t01..t25`) to `SimSession` AI orders and `SimWorld` destructibles so full Training Tape 1 & 2 and Trip chapters play through dynamically.
2. **Scripted Nav Beacon Markers (`reveal(n)` -> `(1)` on Radar & `[M]` Map)**: extract objective marker positions from `.msa` / `.slc` paths (`ConeDetectPath`, `RaceDetect`, etc.) and project numbered mission beacons onto the 2D/3D radar and `[M]` wireframe map.
3. **Interactive Keybinding Remapper (`keyconfigwindow` in `i82.ldl`)**: persist user-customized key bindings in Options and feed them into the WASM/native input map (`bindings.def` parity).
4. **Native Desktop `MissionVo` Playback (`i82-audio`)**: play `SimEvent::MissionVo` clips from `Data/VO/` on the native desktop client in addition to WebAudio browser playback.
5. **Deep Suspension & Terrain Edge-Case Audit across Trip Maps (`t01`..`t25`)**: verify bridge decks (`t09`), mine tunnels (`t07`/`t08`), sewer pipes (`t23`), and Area 49 hangars (`t16`/`t17`) against `SimWorld` floor/wall/overhead colliders.
