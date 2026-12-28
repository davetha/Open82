# Parity audit, Wave 43: FSM `isFlipped` recovery, water consumer closure, MP architecture, 42-weapon WDF audit

2026-12-28. Read-only audit; nothing was built, run, or modified except this file. Sources: **fresh byte-level disassembly of `.game-data/re/i82sim.unpacked.dll`** (PE base `0x10000000`; every VA file-offset-verified, `objdump -M intel` at every cited address), raw byte scans of `i82.zfs` (42 `Weapon_Name` blocks extracted and parsed; 34 live `Water_File` blocks; 21 `isFlipped` token-table copies), full read of `crates/i82-server/src/mp.rs` (3,029 lines), targeted full-function reads of `web/app.js` (MP message/send loops), `crates/i82-client/src/lib.rs` (mode_sync emission, remote-apply bridge), `crates/i82-sim/src/lib.rs` (mode sync, remote peers), `crates/i82-sim/src/weapons.rs` (1,698 lines), `crates/i82-formats/src/ascii/{wdf,common}.rs`, and prior waves 7–42. Labels: **C** = byte/file/code-verified this session, **I** = inferred, **NR** = not recovered.

## Executive summary

| ID | Finding | Severity | Status |
|----|---------|----------|--------|
| F1 | **P6 CLOSED — the retail `isFlipped` FSM condition is recovered in full**: the FSM command system is a 137-token dispatch (token table `0x10240748..0x10240db4`, hash bucket table `0x102a7300`, jump table `0x1000dffa`, evaluator `0x1000a200`), and `isFlipped` (id `0x1c`) resolves to predicate `0x100111c0`: **`[obj+0x2c] <= 0.0f`** (the m11 / up.y element of the entity orientation matrix) **AND** `dot(vfunc_b0(), vfunc_b0()) <= 1.0` (a normalization sanity check that is tautological for a pure rotation). **There is no speed term** — the port's `overturned = up_world.y < 0.0 && v.speed_mps < 4.0` (`vehicle.rs:1003`, carried since Wave 38) has no retail backing for the `4.0 m/s` gate, and retail uses `<=` (exactly-horizontal counts as flipped) | High (corrects an 8-wave-old guess) | C (bytes) / I (m11=up.y identification) |
| F2 | **Wave 40's "AI recovery-action logger" lead is dead — it is libjpeg.** The string `At marker 0x%02x, recovery action %d` (`0x1027aef8`) is entry #~119 of the **IJG JPEG library message table** at `0x10235600..0x10235788` (surrounded by `RST%d`, `Start Of Frame 0x%02x`, `Corrupt JPEG data: …`, `Copyright (C) 1998, Thomas G. Lane`). It is emitted by libjpeg's marker-resync recovery, not by any bot self-righting system. Retail bot flip-recovery evidence via that string is void | Corrects Wave 40 O2 | C |
| F3 | `isFlipped` is a **capability retail never shipped content for**: all 21 occurrences of the token in `i82.zfs` are NUL-padded symbol-table entries inside `.stf` mission FSM sections; **zero live uses** in any shipped script. Retail AI flip handling = the `isVehicleUsable`/`isVehicleDrivable` → `exitVehicle` → `nearestUsableVehicle` → `enterVehicle` token chain, which shipped scripts *can* use | Research closure | C |
| F4 | **Water consumer closure (Lane F)**: the retail water surface is a **4-component sine-wave field** (wave nodes at `water+0x804..0x814`, parameters from map arrays `+0x55c/+0x568/+0x574/+0x580` seeded by `sin(1.22·19.6·r)·3.0`, amplitude cap `0.2·λ`, per-node phase integrators and a countdown timer `+0x24c`), sampled through a 128×128 cell grid (controller `0x100e7d60` → cell `vfunc+0x24`). The env object pointer (`ds:0x102e0e68`) has **exactly 5 `.text` readers**: four in the `.env`/level parser and one storing it into `wave-node+0x170` — gated on the countdown timer. **No runtime reader of `Water_Tidal_Rate` (`env+0x30`) or `Water_Anim_Rate` (`env+0x38`) was found** by chained-pointer scan (239 `[x+0x170]` load sites scanned). Mounting evidence: the two rates are **parsed but unused by the sim DLL** | Closes Wave 36/39 water question | C (absence) / I (conclusion) |
| F5 | **Host migration is seamless by design and works** (C): server re-elects the lowest remaining `peer_id`, broadcasts `HostChanged`, hands the new host all host-gated powers (`ModeSync`, `SetMatch`, `RestartMatch`, `LaunchMatch`, `KickPeer` — all server-verified); every client simulates the mode locally and the wasm layer emits `mode_sync` every 15 frames (0.25 s), with only the host's packets forwarded by `app.js`. On migration the new host's state = last authoritative sync + ≤0.25 s of local divergence. Disconnect cleanup drops carried trout (5 s return) and reassigns the potato | Verification | C |
| F6 | **MP server hardening gaps** (C, code-verified): no per-socket packet rate limiting; `Fire`/`Damage`/`DropHazard`/`Decoy` values unvalidated (attacker-authoritative damage includes **negative amounts** = remote heal); `BreakProp` grows an unbounded `HashSet<u32>`; **double-`Join` leaves a ghost peer** in the old room forever (and if the ghost was host, that room's mode sync stalls); `KickPeer` is advisory only (server never closes the kicked socket); team chat is broadcast to all peers (client-filtered); `CorsLayer::permissive()` on the API | Medium (server robustness) | C |
| F7 | **All 42 shipped `.wdf` weapons classify correctly** under `WeaponClass::classify` (scripted re-verification of the exact predicate order — the order-sensitive cases `Fire_Dropper`, `Fire-X_Special`, all 6 Shieldings, `Turreted_LARS_Uplink`, LMG/HMG all land right); ammo/velocity/range/rate/damage map to retail values or DLL-cited conversions, and none mis-fires. Residual nits: mortar effective reach ~460 m vs retail `Max_Range 1500` (6 s life cap); defensive specials inherit the harmless `damage=400` fallback; flame `Fire_Rate 1000` in the wdf is overridden to the DLL-cited 10 ticks/s | Low | C |
| F8 | Wave 40's "450-pointer `.data` array at `0x10240004`" is the **MSVC CRT static-initializer list** (constructor thunks; registered for destruction at `0x1020e860..0x1021020e88f`), not an FSM handler table — the real FSM dispatch is the `.text` jump table at `0x1000dffa` | Corrects Wave 40 method note | C |

---

## 1. DLL: FSM command system + the retail `isFlipped` predicate (P6, Lanes B carry-over)

### 1.1 The full FSM token→dispatch chain (all C, byte-verified)

Wave 40 left the condition evaluator as "string/table-dispatched with no static xrefs". This session recovered the complete chain:

1. **Token table** `.data 0x10240748..0x10240db4`: 137 entries of `{char* name; u32 id; u32 hash_next}`, terminator `{0, 0x89, 0}` at `0x10240db4`. `isFlipped` @ `0x102408bc` = **id 0x1c**. The name blob lives at `0x10241198..0x10241418` (`isFlipped` string @ `0x10241288`); token names run `true/false/isEqual/…/isFlipped/isVehicleUsable/isVehicleDrivable/…/guard/hide/race/evade/driveControl/…/getDifficulty`, i.e. one enum space covering conditions *and* actions (`enterVehicle`=0x27, `exitVehicle`=0x79, `nearestUsableVehicle`=0x7b, `respawn`=0x57, `setLARS`=0x80, `fireLARS`=0x81, …).
2. **Static initializer** `0x10006a00` builds a 256-bucket hash table at `0x102a7300` over the names at DLL load (hash = per-char `shl 1; xor toupper(c)` with 0x80 fold; bucket lists threaded through entry `+8`). The terminator id is stashed at `ds:0x102a72f8`.
3. **Matcher** (function ending `0x10008bd5`, `ret 0x4`): hashes the input token, walks the bucket, `strcmp`s, returns the entry id — or prints `Error: sim does not recognize fsm command "%s"` (`0x102414e4` @ `0x10008ba2`) and returns **0x28 (`null`)** as a safe fallback.
4. **Command evaluator** `0x1000a200(this, process, entry)`: reads the compiled entry's id from `[this+0x100]` table (`0x54`-stride, id at `+0x50`), bounds-checks `id > 0x88`, then **`jmp [id*4 + 0x1000dffa]`** — a 137-entry jump table in `.text` (base unaligned, `ff 24 8d fa df 00 10` at `0x1000a27b`). The full table was extracted (see report data below); 30 of 137 ids (incl. `isGroovesFault`, `allEnemyDead`, `driveControl`, `playScene`, `setSkill`) point at the default no-op stub `0x1000dfcc` — unimplemented in retail.
5. **Operand resolver** `0x10008f10(handle, mode)`: `handle & 0xffff` indexes a `0x68`-stride entity-slot array (`this+0x110`); mode 0 returns the entity only if `IsA("VHCL")`, mode 1 (what `isFlipped`'s case pushes) accepts `IsA("ENTY")` and returns **`vfunc+0xf4(entity)`** — the ped→controlled-vehicle mapping. Class checks are `push fourcc; call [vtable+0x14]` with fourccs `0x5648434c` ("VHCL"), `0x454e5459` ("ENTY"), `0x43415200` ("CAR "), `0x42554e4b` ("BUNK").

The evaluator runs inside a bytecode VM (interpreter loop around `0x1000e2db..0x1000e868`; ip at `process+0x10ac`, operand stack at `+0x10b0/+0x10b4`; the `call` opcode at `0x1000e7b2` invokes `0x1000a200`; the `Kind sir, you have stumbled upon an infinite loop (process-%d)` guard at `0x1000e7e5` is the step-count watchdog).

### 1.2 The `isFlipped` predicate (C bytes / I field identification)

Case `0x1c` → `0x1000dc5d`: resolve operand 0 via `0x10008f10(handle, 1)` → `call 0x100111c0(obj)` → boolean to `process+0x10a4`. Predicate `0x100111c0` in full:

```asm
fld    [obj+0x2c]
fcomp  [0x1022b674]        ; 0.0f
test ah,0x41; jne body     ; continue iff [obj+0x2c] <= 0.0
xor al,al; ret             ; else NOT flipped
body:
; vtable+0xb0(Vector3* out) called twice (adjacent stack out-vectors)
; A = call1 return, B = call2 return
; dot = A.x*B.x + A.y*B.y + A.z*B.z
fcomp  [0x1022b678]        ; 1.0 (double)
test ah,0x41; jne true     ; flipped iff dot <= 1.0
xor al,al; ret
true: mov al,1
```

- Constants: float `0.0` @ `0x1022b674`, double `1.0` @ `0x1022b678` (bit pattern `0x3FF0000000000000`, C).
- Both calls use the **same** `this` and the same vfunc slot, so A and B have identical content and the dot is `|V|²` — the second check is a **normalization sanity guard** (true for any pure rotation matrix; it would only fail if the orientation became denormalized/scaled). The operative predicate is **`[obj+0x2c] <= 0.0f`**.
- Field identification: the entity layout (cross-referenced with `PHYSICS_RE.md`: visual 3×3 orientation at `this+0x1c`, position at `this+0x40` — independently confirmed this session by `0x10011650`-region code reading `[obj+0x40]`/`[obj+0x48]` as position x/z) puts `+0x2c` at **m11, the middle element of the 3×3 rotation** = the up-axis y component in world space under either row- or column-major basis convention. Retail `isFlipped` = **up.y ≤ 0**.
- Sibling predicates recovered for context (all C): `isVehicleUsable` `0x10011080` = VHCL class check && `[+0x19c] & 0x20000000 == 0` (not destroyed) && `vfunc+0xbc() > 0.0` && `isVehicleDrivable`; `isVehicleDrivable` `0x10011100` = class && not-destroyed && body `[+0x4d0] != 0` && wheel-geometry tilt expression `(Σy·100)/Σx >= 15.0` && `[+0x37c] == 0`; `isInVehicle` `0x10010eb0` = VHCL && `[+0x19c] & 0x400000 == 0`; `isAirborne` case `0x1000d567` = single virtual `vfunc+0x120()`.

**Port impact (P6 resolution for Wave 44):**
- `vehicle.rs:1003`: `v.overturned = up_world.y < 0.0 && v.speed_mps < 4.0` — retail predicate is `up.y <= 0.0` with **no speed term**. The speed gate is a port invention (Wave 38 P6 flagged it; now closed: retail has none). A fast-rolling inverted car *is* flipped in retail's condition semantics.
- Boundary: retail `<=` counts exactly-horizontal (on its side, up.y = 0) as flipped — the port's `<` does not. One-character parity fix.
- The bot 4.5 s self-right timer remains port-invented (unchanged); retail AI flip response is scriptable but unused (F3).

### 1.3 The "recovery action" string — libjpeg, not AI (C)

`0x1027aef8`'s only pointer is `0x10235724`, which is one cell of a descending-pointer table at `0x10235600..0x10235788` whose every entry resolves to a classic libjpeg diagnostic (`"Unsupported marker type 0x%02x"`, `"Not a JPEG file: starts with 0x%02x 0x%02x"`, `"Quantization table 0x%02x was not defined"`, `"Copyright (C) 1998, Thomas G. Lane"`, `"6b 27-Mar-1998"`). This is the IJG `jpeg_message_table`. **Wave 40's Lane B premise ("AI recovery-action logger … hunt the FSM condition evaluator via … `0x1027aef8`") is void** — that string can say nothing about bot self-righting. The correct entry point was the token table, which is what §1.1 used.

### 1.4 Shipped-script usage (C)

`i82.zfs` contains 21 copies of the token-name list as fixed-width (~35-byte) NUL-padded symbol-table records inside `.stf` mission FSM sections (context shows `File: a_efncm2.stf … Finite_State_Machine {`). Zero non-padded (live) uses of `isFlipped`, `isVehicleUsable`, `isVehicleDrivable`, `enterVehicle`, or `exitVehicle` appear anywhere in the shipped data (ais*.cfg: zero hits for all). The capability existed; no shipped mission exercised it.

---

## 2. DLL: water consumer research (Lane F)

### 2.1 What the retail water actually is (C)

- **Surface-query stack**: `0x100de4c0(x,y,z,&normal,&height,flag)` → if the controller at `ds:0x102ee554` is live, `0x100e7d60(ctrl,x,y,z,…)`; else normal=(0,1,0), height/return 0.0. `0x100e7d60` computes a cell index via `0x100e79e0(ctrl,x,z)`, bounds-checks against `ctrl+0x104` (count), fetches the cell from the array at `ctrl+0x1110`, and calls **`cell->vtable+0x24`**. 40 static callers of `0x100e7d60`, 24 of `0x100de4c0`.
- **Cell grid**: registration `0x100e82c0` inserts a cell into a **128×128** grid (`shl 7` row stride; index bound `0x4000` re-verified at `0x100cb485`) plus three type-lists at `+0x1120/+0x1124/+0x1128`.
- **Water class**: constructor `0x1018c5e0` sets vtable `0x10232610` (36 entries, extracted), registers its render cell (`0x100e82c0`/`0x100e85e0`), and a setup block at `0x1018c4a0..0x1018c5ab` writes cell fields `+0x2c=-1.0`, `+0x30=128.0`, `+0x34=192.0`, `+0x50=0`, `+0x54=-1.0` (note `128.0` — the shipped `Water_Alpha 128` number appearing again).
- **Wave field**: at map load, `0x100563b0` derives pseudo-random wave parameters (`[water+0x1e4]→+0x34` seed; `1.22·19.6·seed`, `sin(seed·base)·3.0`) and reads per-map wave arrays at `water+0x548/+0x54c` (indices) into `+0x55c/+0x568/+0x574/+0x580`, then calls the wave-node setup `0x100caf00` **four times** on nodes at `water+0x804/+0x808/+0x80c/+0x810`. Constants: `1.22`, `3.0`, `0.25`, `0.34`, `1000.0`, `19.6` (note `19.6 = 2g`, appearing again as the divisor at `0x1026c860`).
- **Wave node** (`0x100caf00` setup, `0x100cc2b0` per-frame update): wavelength `+0x230`, wavenumber `+0x234 = 1.0/λ`, amplitude cap `+0x178 = 0.2·λ`, phase integrators `+0x184/+0x188/+0x18c/+0x1d4` (each mutator `0x100cb140/0x100cb1f0/0x100cb280` accumulates and clamps), crest integration clamped at `+0x178`, a surface query per frame into `+0x174`, and a **countdown timer `+0x24c`** (decremented at `0x100cbd75`, writers enumerated).
- **Water level** rides at `water+0x544` (clamped ≤ 100.0 at map load; mesh built by `0x10100260` with the level).

### 2.2 The env-rate consumer — closed as "parsed but unused" (C absence / I conclusion)

- The env object pointer is parked at `ds:0x102e0e68` (by the `.env`/binary-environment reader at `0x100b3230`). **All `.text` xrefs** to that cell: `0x100b3257`, `0x100b3ff8`, `0x100b4399`, `0x100b43a8` (parser region) and `0x100cc51a` — inside the wave-node update, which does `wave_node+0x170 = env` **only while the countdown timer `[+0x24c] > 0.0`**, and never dereferences env further in that function.
- A chained-pointer scan (all 239 `[reg+0x170]` load sites in `.text`, each followed for an x87/`mov` read of `[same-reg+0x30]`/`[+0x38]` within 200 bytes, plus the `moffs` load of `ds:0x102e0e68`) produced **one** candidate (`0x1018c50b→0x1018c568`) which is a false positive — it loads a *newly created water render cell* from `this+0x170` (different class, same field offset) and *writes* cell fields, not env reads.
- The 34 shipped `Water_File` blocks (all Tidal 0.00; Anim 0.20/0.30/2.00; Level 0.50/0.00; Alpha 128) confirm the parameter space actually exercised by retail content. **Conclusion (I):** `Water_Tidal_Rate` and `Water_Anim_Rate` are parsed into the env object and the script-variable namespace (Wave 40 W1.1, unchanged) but have **no recovered runtime consumer** — dead configuration in the sim DLL. The water *does* animate (the 4-sine-wave field above), but its parameters come from the map wave arrays + the seeded generator, not from the env rates.

**Port impact:** Wave 35 W2 / Wave 36's "the port's anim-rate-driven bob is probably wrong" is now resolved with evidence: retail bob exists (wave nodes, amplitude `0.2·λ`), but neither the ±0.06 m anim-rate bob nor a UV-scroll from `Anim_Rate` is retail-backed. The retail-accurate model is a sum of 4 seeded sine components with map-defined wavelengths/directions. Recommend: keep the plane, replace the bob source with a 4-component wave sum (parameters from the map arrays once the loader exposes them — NR: exact semantic of each `+0x55c..` array entry), and mark env rates as inert.

### 2.3 Corrections to prior-wave notes (C)

- The 450-consecutive-pointer array at `.data 0x10240004..0x10240708` is the **CRT static-initializer list** (thunks like `0x10006860`, `0x10006910` = global-struct ctors initializing `1.0f/0.0f` triples; registered for destruction at `0x1020e860..0x1020e88f`). It is not a dispatch table. The real FSM dispatch is the `.text` jump table `0x1000dffa`.
- Wave 40 called `0x100cb0df` a caller of the water update — it is the tail of the wave-node setup function (`0x100caf00`, `ret 0x18` at `0x100cb139`), and `0x100cc61c` is the second in-object caller (start `0x100cc610`).

---

## 3. Multiplayer architecture audit (`mp.rs`, `app.js`, sim)

### 3.1 Host migration (C — works, with one server-side hole)

- **Server** (`remove_peer_from_room`, mp.rs ~1060): when the departing peer was host and peers remain, next host = **minimum remaining `peer_id`**; `r.host` display name updated; `HostChanged { host_peer_id }` broadcast. Empty room: persistent rooms reset `broken_props`/`active_hazards`/`latest_mode_sync`; user rooms are deleted. All host powers are enforced server-side: `ModeSync` (`r.host_peer_id == Some(peer_id)`), `SetMatch`, `RestartMatch`, `LaunchMatch`, `KickPeer` (also `target != self` and target must exist). Wave 7's "SetMatch unauthenticated" is fully closed.
- **Client** (`app.js:1654`): sets `shell.mpHostPeerId`, prints "You are now the authoritative room host.", re-renders roster. The **send gate** at `app.js:1472-1477` (`ev.type === "mode_sync" && shell.mpPeerId === shell.mpHostPeerId`) then starts forwarding the new host's syncs.
- **Sim**: every client runs the mode locally; `i82-client/src/lib.rs:6752..` emits a `mode_sync` packet **every 15 frames (0.25 s at 60 fps)** whenever remote peers exist, and `apply_mode_sync_json` → `apply_authoritative_mode_sync` (`lib.rs:1048`) overwrites `team_scores`, trout carriers/positions/at-home, potato carrier+timer, `match_time`, and every score row (with wire↔local vid remapping). On migration the new host's authoritative state is its last received sync plus ≤0.25 s of its own simulation — divergence window is one sync period. `remove_remote_vehicle` (`lib.rs:1497`) runs on every client at `PeerLeft`: removes the vehicle, its weapons and its score row, drops a carried trout (5 s home-return + feed message), and reassigns the Hot Potato to an occupied/alive vehicle.
- **Gap (C)**: the double-`Join` bug in §3.3 can leave a *ghost host* — if the migrating old host joins another room before disconnecting, the old room's `host_peer_id` keeps pointing at the ghost, and `ModeSync` in the old room is silently dropped for everyone (no error, no re-election) until the ghost's socket closes.

### 3.2 Late-join / reconnect state sync (C)

- **Welcome** (mp.rs Join handler) delivers: all peer poses (vehicle, **custom VDF ≤ 8192 B, paint**, team, position/rotation/velocity, on-foot ped state, ping, steer, flags, wheel bitmap), `broken_props`, pruned `active_hazards` with exact remaining TTL (mine 28 s / oil-fire 15 s lifetimes, cap 120), room mods, and a per-peer mod token. Immediately after, the server replays the room's `latest_mode_sync` verbatim → late joiners get **Trout positions/carriers, Hot Potato holder+timer, match score rows, team scores, banner, match_time**. Client then downloads mods before switching arenas (R3) and defers broken props during the async arena switch (M3) and custom VDFs until their CDF arrives (M8).
- **Reconnect** = new `peer_id` + fresh Join: own vehicle respawns fresh, own previous score row was already removed by `remove_remote_vehicle` (kills/score do not survive reconnect — minor, retail NR), in-flight projectiles are not replayed (transient by design). Room-level state survives while the room stays non-empty.
- **SetMatch** clears `broken_props`/`active_hazards`/`latest_mode_sync` on arena change and rebalances teams when team count changes (M4/N2, `PeerTeamChanged` per peer). **RestartMatch/LaunchMatch** additionally reset every peer's `destroyed/on_foot/ready` server-side; clients re-switch arena and mode (`app.js:1756/1783`).

### 3.3 Rate limiting / DoS resilience (C — gaps)

Verified present: 64-room cap (explicit and implicit join creation), `max_players` clamp 2–8, password rooms, VDF validation on **Join and every State** (value cap, weight class via retail carlist, 1 shield / 2 specials, all restrict flags), `custom_vdf` 8 KB cap, chat trimmed to 300 chars, mod uploads token-gated with 8 MB body / 32 MB room quota and sanitized basenames, `Killed` victim pinned to the sender, JSON parse failures dropped silently, binary frames ignored, hazards capped at 120 with TTL.

Gaps, in rough exploit-cost order:

1. **No per-socket rate limiting** on any packet class. `State` at 20 Hz is convention only; a modified client can push Fire/Damage/Chat/BreakProp at line rate, each broadcast to all peers (N× amplification from one socket, plus a `write` lock per packet).
2. **Unvalidated numeric payloads**: `Fire{damage,splash}`, `Damage{amount}`, `DropHazard{radius,damage}`, `Decoy{velocity}`, positions. Damage is attacker-authoritative (P1 design), but nothing clamps `amount` — a hacked client can heal a remote peer with **negative damage** or one-shot anyone; `radius`/`splash` feed VFX and (locally) hazard damage unclamped.
3. **`BreakProp` unbounded**: every packet inserts into `broken_props: HashSet<u32>` and re-broadcasts; a scripted sender grows server memory and every client's prop-broken set without bound (no count cap, unlike the 120-hazard cap).
4. **Double-`Join` ghost peer**: the Join handler never checks `joined_room.is_some()`; a second Join (same or different room) overwrites `joined_room`/`rx` while the old room's `peers` map keeps the entry until socket close — and `remove_peer_from_room` then only runs for the *last* room. Ghost counts against `max_players`, appears in every Welcome, and can be the stuck host (§3.1). Cheap client-side trigger, permanent server-side effect.
5. **`KickPeer` is advisory**: the server broadcasts `Kicked` but never closes the target's socket; a non-cooperating client simply stays (and the honest client's `leaveMultiplayer` is the only enforcement).
6. **Team chat privacy**: `Chat{channel:"team", team}` is broadcast to all peers and filtered client-side — any modified client reads enemy team chat.
7. **CORS `permissive()`** on the API (`lib.rs:636`): any origin can enumerate/create rooms (bounded by the 64-room cap and body limits).
8. WS message size: no explicit `max_message_size`/`max_frame_size` on the upgrade (`lib.rs:964-966`) — axum/tungstenite defaults apply (I, not re-verified this session); combined with (1) this is a CPU-spam vector.

### 3.4 Client-side trust notes (C)

- `peer_damaged` applies remote damage locally with the wire amount (`apply_remote_damage`) — consistent with shooter authority (N1/MP-4 tests confirm status effects apply with 0-damage packets). No local sanity clamp on remote amounts either (same heal exploit viewed from the victim side).
- `Kicked` handling closes cleanly (`app.js:1807`); `peer_left` tears down the remote vehicle and VDF cache; `host_changed` doesn't force a `set_match` — new-host `mode_changed` events flow through the host-gated path naturally.

---

## 4. Weapons audit — all 42 shipped `.wdf` files vs `weapons.rs` (C)

Method: extracted all 42 `Weapon_Name` blocks raw from `i82.zfs` (stored uncompressed; fields parsed with the same comment-stripping `tokenize_lines`/`strip_line_comment` performs — verified `strip_line_comment` handles the shipped `//` suffixes like `Max_Ammo: 14 //seconds`, so **no parse failures**), then re-ran `WeaponClass::classify` and `WeaponSlot::from_wdf`'s fallback ladder in script against every weapon.

### 4.1 Classification — 42/42 correct (C)

The order-sensitive cases all resolve correctly: the 6 Shieldings (`Heat_Missile_Shielding`, `Radar_Missile_Shielding`, `Flame_Shielding`, `Electro_Shielding`, `Energy_Shielding` = "Reflect-o-Shield", `CHIP_Shielding` = "Smell-So-Swell") hit the `shield|armor` arm *before* missile/flame/chip arms; `Fire-X_Special_1/2` hit the extinguisher arm *before* flame; `Fire_Dropper` ("Lava-Boy") hits `fire_drop` *before* paint; `Turreted_LARS_Uplink` hits uplink; LMG/HMG fall through everything to `Slug`; `Homekeeper`/`Turreted Cannon` → `Cannon`. Karpoons: `CHIP_Launcher`→KarpoonChip, `HaVIK_Launcher`→KarpoonHavik, `MaGMA_Launcher`→KarpoonMagma. Turret flag = `Yaw_Rate` present — exactly the 6 `-t` variants ship `Yaw_Rate: 2.0`.

### 4.2 Stat mapping table (retail wdf → port effective; C)

| Weapon (file) | class | ammo | vel | range | rate | dmg | Port notes |
|---|---|---|---|---|---|---|---|
| garmor (Armor Mount) | Shield | 0 | 0 | 0 | 0 | 0 (+Armor_Points 1500) | slot skipped; only `Armor_Points` consumer matters |
| gbumper (Structo Bumper) | Bumper | 0 | 0 | 0 | 0 | 2000 | contact bonus 500 ✓ |
| gcarbide (Karbide Kutters) | Cutters | 0 | 0 | 0 | 0 | 10400 | contact bonus 2600 ✓ |
| gccannon / gccannot (Homekeeper) | Cannon | 100 | 100 | 750 | 1 | 6000 | splash 0 (X2) ✓; life 7.5 s reaches 750 m (W2) ✓ |
| gchipkpo (CHIP Karpoon) | KarpoonChip | 5 | 60 | 150 | 0.08 | 0 | on-hit = driver ejection, blocked by Smell-So-Swell ✓ |
| ghakarpo (HaVIK) | KarpoonHavik | 5 | 60 | 140 | 0.08 | 500 | on-hit 4.5 s stall; Surge Shield blocks ✓ |
| gmakarpo (MaGMA) | KarpoonMagma | 5 | 60 | 150 | 0.1 | 500 | on-hit 15 s missile-attractor beacon; never shield-blocked ✓ |
| gmlight1/gmlightt | Slug | 500 | 150 | 300 | 6 | 400 | `wmacfire.wav` (W1) ✓ |
| gmheavy1/gmheavyt | Slug | 600 | 300 | 300 | 15 | 400 | `whacfire.wav` ✓ |
| grlfirit/grlfirtt (Fire-Rite) | Rocket | 25 | 125 | 500 | 2 | 2600 | splash 6.5 = 0.0025·dmg (X1) ✓ |
| grlirmis (AIM-nein) | IrMissile | 10 | 100 | 1000 | 0.5 | 7500 | 1 m/s launch + 50 m/s² accel (DLL 0x101ad080) ✓; life 10 s ✓ |
| grradmis (Dr. Radar) | RadarMissile | 8 | 100 | 1200 | 0.5 | 10000 | life 12 s ✓; guidance turn = speed·dt/10 rad ✓ |
| gmortar (82mm) | Mortar | 25 | 100 | 1500 | 1.5 | 7000 | see finding W-M1 |
| gflthro/gflthrot (FX-21) | Flame | 12 | 12 | 10 | 1000 | 1200 | fire path hard-codes 12 m/s & 0.85 s life = 10.2 m ✓ retail; rate 1000 → 10 ticks/s override (D1-style) ✓; 120 dmg/tick = 1200/s ✓ |
| glaser/glasert (L5000) | Laser | 5 | 1500 | 500 | 0.5 | 4800 | hitscan beam ≤ 500 m; 480 per 0.1 s tick ✓ (V2) |
| guplink (L.A.R.S.) | OrbitalUplink | 5 | 15000 | 1600 | 0.15 | 70000 | target-gated, 2 s lead, 64 m banded falloff, 70000 ✓ |
| gdpspray (Paint) | DropperPaint | 14 | 0 | 0 | 0.25 | 0 | 140-unit tank; blind 5 s; 22 m/s rear projectile ✓ |
| gdoil (Oil) | DropperOil | 14 | 0 | 0 | 0.25 | "000" | 140-unit tank (D1); trail 1.5 m/15 s ✓ |
| gdfire (Lava-Boy) | DropperFire | 8 | 0 | 0 | 0.25 | 3000 | 80-unit tank; damage floor 2500 → uses 3000 ✓ |
| gdmine (BM21) | DropperMine | 20 | 0 | 0 | 0.5 | 7500 | 3.6 m trigger / 28 s; expired-mine detonation 18.75 m ✓ |
| 6× gsh* shieldings | Shield | 0 | 0 | 0 | 0 | 0 | armor/flash/deflect handled via `spec.shields` ✓ |
| gspflar1/2, gspchaf1/2, gspfire1/2, gspno2_1/2, gspsccl1/2 | specials | 5 | 1 | 1 | 2 / 2 / 2 / 0.15 / 0.2 | 0 | cooldowns 5–6.7 s from retail rates ✓; `damage=400` fallback is inert (see W-M3) |

No weapon fires with 0 damage/velocity in practice: the `0 → 140/300/2.0/400` fallbacks only touch classes whose fire path ignores the slot value (shields are skipped, droppers spawn hazards, flame hard-codes 12 m/s, karpoons' CHIP 0 damage is by design) — with one cosmetic exception (W-M3).

### 4.3 Findings

- **W-M1 (I, medium):** mortar effective reach ≈ 460 m (`life 6.0 s`, launch `0.75·100 = 75 m/s` + `+22 m/s` vertical, gravity applied only to mortars) vs retail `Max_Range 1500`. The 0.0025·7000 = 17.5 m blast and 7000 damage are exact; the flight envelope is not. DLL mortar launch/arc constants: **NR** — worth one Wave 44 disassembly pass (search mortar-specific fields near the artillery cluster `0x1006a000..0x1006b000`).
- **W-M2 (C, note):** every shipped `.wdf` carries `Firing_Sound: wlmgun.wav` (the archive-less name from Wave 40 A1). The port's per-class remap (incl. `missile.wav` for the missile family — the Wave 43 lane) is the right retail-approximation and correctly ignores the raw value for the 4 dead names.
- **W-M3 (C, trivial):** defensive specials (flare/chaff/fire-x/NO2/SuCCLeR) inherit the `damage > 0 ? … : 400` fallback since their wdf damage is 0. Inert in the fire path (specials never deal projectile damage), but the 400 is misleading in any debug dump; zeroing the fallback for `is_special()` classes is a one-line cleanup.
- **W-M4 (C, verification):** `WeaponCatalog` registers each wdf by both id and file stem, so `Light_Machine_Gun` (starter kit) and `gmlight1` (retail VDF references) both resolve. 42/42 load.
- Comment handling (`Max_Ammo: 14 //seconds`, laser's three commented fields) parses cleanly through `strip_line_comment` — verified, no data loss.

---

## 5. Wave 44 parallel lanes

| Lane | Work | Files | Notes |
|---|---|---|---|
| **A (sim, small, high value)** | Land the P6 correction: `overturned = up.y <= 0.0` — **drop the `speed_mps < 4.0` term** and switch `<` → `<=` (retail `0x100111c0`: `[obj+0x2c] <= 0.0f`, no speed gate). Re-check the bot 4.5 s self-right + ped X-flip paths against the widened gate (a sideways car now counts) | `i82-sim/src/vehicle.rs` (+ the bot overturned timer consumer in `lib.rs`) | Byte evidence §1.2; keep the 4.5 s timer but document it as port-policy (retail ships no self-right behavior at all — F3) |
| **B (server, medium)** | MP hardening batch: (1) per-socket token-bucket (e.g. 40 pkt/s burst 80, drop over); (2) clamp `Damage::amount ≥ 0` and sanity-clamp Fire/hazard numbers server-side; (3) cap `broken_props` (mirror the 120-hazard cap); (4) reject `Join` when `joined_room.is_some()` (fixes ghost peer + stuck host); (5) on `KickPeer`, close the target socket server-side | `i82-server/src/mp.rs` | All C findings §3.3; (2) keeps the P1 shooter-authority model but removes the heal/negative exploit |
| **C (client water, medium)** | Replace the anim-rate bob with the retail 4-component sine-wave field: sum of 4 waves, per-wave amplitude `0.2·λ`, parameters from the map wave arrays (`water+0x55c/+0x568/+0x574/+0x580`, indices `+0x548/+0x54c`) once the loader exposes them; mark `Water_Tidal_Rate`/`Water_Anim_Rate` as inert in code comments | `i82-client` water plane, arena loader | §2 evidence; env rates have no runtime consumer (F4) — the port's current anim bob is unsourced |
| **D (sim, small)** | W-M3 cleanup (zero the 400-damage fallback for `is_special()` classes) + W-M1 mortar arc research (DLL pass over the artillery/mortar cluster) | `i82-sim/src/weapons.rs`, then `i82sim.dll` | §4.3 |
| **E (docs, quick)** | Correct the record: PHYSICS_RE/GAME_FEATURES_RE — note the retail `isFlipped` predicate, the libjpeg identity of the "recovery action" string, and the water-rate dead-config closure (Wave 36/39/40 caveats now resolved) | `docs/*.md` | §1.3, §2.2 |

---

### Method notes & caveats

- All DLL VAs were computed with the flat section mapping (file offset = VA − 0x10000000, verified against the section table); every cited address was disassembled or byte-dumped this session. The 137-entry jump table base `0x1000dffa` is unaligned (from the `ff 24 8d` encoding at `0x1000a27b`) and was extracted accordingly.
- The m11/up.y identification of `[obj+0x2c]` rests on the entity layout (3×3 at `+0x1c`, position at `+0x40`) cross-referenced from `PHYSICS_RE.md` and two independent code reads; no direct write to `+0x2c` from the orientation updater was isolated (111 generic `+0x2c` write sites exist). Confidence medium-high; the `<= 0` half of the predicate and the absence of a speed term are C regardless.
- The env-rate consumer absence claim is bounded by the scan method (chained `[x+0x170]`/`ds:0x102e0e68` loads within 200 bytes, all x87 disp8 forms); an indirect pass through a copied pointer with a longer live range or through the script-variable namespace would evade it. Given the complete enumeration of `ds:0x102e0e68` readers, the practical conclusion (inert rates) stands at I.
- Weapon extraction assumed the first `Weapon_Name` block per id in the raw archive is the shipped copy (42 found, matching the 42-file listing exactly; no duplicates).
- No builds or tests were run (read-only mandate); all code citations are from full-file reads of the current tree.
