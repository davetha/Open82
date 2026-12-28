# Parity audit, Wave 35: shell art, arenas, multiplayer sync

2026-12-27. Read-only. Sources: `.ldl`/`.stf`/`.msa`/`.sbx` from `i82.zfs` and `.rim` from `ui565.zfs` (extracted to `/tmp`), code reading. **Nothing was run, built or tested**, and no screen or arena was viewed in the game. Wave 35 was editing the tree (`lib.rs`, `modes.rs`, `web/app.js`), so line numbers are approximate.

**C** = confirmed in data or code. **I** = inferred. **NR** = not recovered.

## 0. Priority

| # | Gap | Sev | Label |
|---|---|---|---|
| N1 | A dying MP player records its own death twice | P1 | C code path |
| N2 | Team Kill Fest team count never leaves the local client | P1 | C at 19:29, Wave 35 may still be adding it |
| N3 | Peers keep oil/fire trails 28 s (owner: 15 s), radius 2.5 m (owner: 1.5 m) | P1 | C |
| N4 | Every `peer_state` re-sends the full custom VDF text | P2 | C, byte cost I |
| N5 | Late joiners get no live hazards | P2 | C |
| U1 | Shell dialogs, scrollbars, sliders, small buttons and results frame are CSS | P3 | C unused, I visual impact |
| W1 | `Explosion` flag on `a_swpwr2/3` is not parsed | P3 | C data, NR effect |
| W2 | Water bobs vertically though every map ships `Water_Tidal_Rate 0.00` | P3 | C data, I meaning |

## 1. Multiplayer

**N1. Double-counted death.** The victim's own `step` turns `VehicleDestroyed` into `record_kill` (`i82-sim/lib.rs` ~2384). It also sends `killed`; the server broadcasts `peer_killed` to everyone including the sender (`mp.rs`, `ClientPacket::Killed`), and `app.js` ~1547 calls `apply_remote_kill` with no self filter. `from_wire_vid(own id)` is 1, so `record_kill` runs again. When the victim is the host, the doubled deaths, score and team score are authoritative.
Related (**I**): local projectiles also damage a remote player's shadow car (`weapons.rs` ~1620). If the shadow dies, the local `VehicleDestroyed` is recorded, then `peer_killed` records it again. The existing test covers `record_remote_kill` alone.
Fix: make `peer_killed` the only record for remote victims (skip `remote_vehicle_ids` in the `VehicleDestroyed` loop), and ignore `peer_killed` for yourself.

**N2. Team Kill Fest.** `set_team_count` is called only from the Instant Action launch (`app.js` ~2237, fixed at 2). `mp.rs` has no `team_count`: not in room creation, `Welcome`, restart or `ModeSync`, and teams are auto-assigned only for `ctt` (`mp.rs` Join and SetMatch). Also, `set_local_team` clamps 0 to 1 (`lib.rs` ~1146), so in an FFA room each client sees itself as Blue while peers see it as team 0 (**C**; effect on scoring **I**). **Check this against Wave 35 lane B before acting.** Retail allows 2-4 teams.

**N3. Hazard replication.** `spawn_remote_hazard` (`lib.rs` ~773) sets `remaining_life: 28.0`, `radius.max(2.5)`, `damage.max(1500)` for all kinds. Owner trails are 15 s and 1.5 m (`weapons.rs` ~747). Oil and fire are applied by each client's own hazard list, so victims are hit by trails the owner no longer has. Remote pushes also skip the 120-node trail cap. Fix: derive life and radius from kind, share the cap.

**N4. VDF in pose traffic.** The client sends `custom_vdf` once, but the server stores it and broadcasts `peer.clone()` on every `State` (20 Hz). The field is capped at 8192 bytes. With 8 players that is 1280 deliveries a second carrying the loadout. Fix: strip it from `PeerState` unless it changed.

**N5. Late join.** `Welcome` carries `broken_props` and the server then sends the last `ModeSync` (scores, team scores, trouts, potato), but no hazards or decoys. Mines persist 28 s, so a joiner can see a victim explode on nothing. The first `ModeSync` may arrive before peer score rows exist (**I**; the next one repairs it).

**Minor.** Each trail node is its own `drop_hazard` message (one per 1.35 m, about 30/s per dropper at 40 m/s) on a 256-slot broadcast channel that also carries poses. A lagged receiver drops messages with no log (`r.recv().await.ok()`). Loss under load is **I**, not measured. Log `Lagged` first, and batch nodes only if it fires.

**Respawn:** remote respawn resets hulk and shadow HP and has tests (**C**). No gap found.

## 2. Arenas and vehicles

Already present in code (**C**), so not Wave 36 work: sky and horizon ring, node-animated props (`AmbientPropAnimNode`), UV-scrolling materials, water plane, traffic light cycle, gates, switches, regen pads, breakaway and window props, destructible HP, `Explodes` blast, `H_DAMAGE` shards, `H_DEAD` ruins, vehicle `Hulk` LOD with flying chunks. Visual correctness of these was not checked.

- **W1.** `a_swpwr2.stf`/`a_swpwr3.stf` use `Destructible` + `Explosion` + `Hit_Points 10000`. The parser matches `Explodes` only. Placed 3 times on `t05` and 12 on `t23`. Whether `Explosion` means the same blast is **NR**; check the DLL first.
- **W2.** Every map has tidal rate 0.00 and anim rate 0.2-2.0. The port uses anim rate as a ±0.06 m bob (`client/lib.rs` ~4210) and does not move the water texture. `Anim_Rate` driving the texture is **I**.
- **Aspen trees** (`a_pplmt2/3`, 300 on `m02`): class is parsed. Retail behaviour (sway, fall, fixed) is **NR**.
- **Blown tyre:** port squashes and wobbles the wheel. Retail's flat-tyre visual is **NR**.
- **`H_CHASSIS`:** no `.sbx` contains such a node (**C**). Nothing to do.

## 3. Shell inventory

Method: every `.tga`/`.bmp` name in each `.ldl` window, including templates, mapped to `ui565.zfs` and searched as a literal in `web/`. Runtime-built names (snaps, part icons, grid plates) are excluded. "Unused" is a text match, and the sprites were spot-checked from a decoded contact sheet.

**Do not add:** `bbut0*`, `box0*`, `hsw*`, `tile0/1` are flat placeholder colours, not art.

| Screen (retail window) | Used now | Unused retail art |
|---|---|---|
| Main (`backgroundwindow`) | `smannbg`, `smanstu2`, `smannwn`, 12 `sgbn*` keys, `smannn1x` | `smanstu3/4` |
| Instant Action (`igameselectwindow`, `igameeditwindow`) | `siawbg01` | `sialbbg1`, `siawbggs`, `siagsg*`, `siagskil`, `sge*bx*`, `sstitls*` |
| MP lobby (`lobbywindow`) | `smplbybg/gm/ic/in` | `smplbych`, `smplbypl`, `siagskil` |
| Host game (`gameeditwindow`) | `smpgscbg` | `sge*bx*`, `smpgsb*`, `sgslbh*` arrows |
| Join game (`gamejoinwindow`) | `launched`, `locked`, `open` | `ssbnm*` |
| Staging (`launchcreate/joinwindow`) | `smphngbg`, `smpjngbg`, `smpjnply`, `smplby*` | `smannn2x`, `smphnaip`, `smpjnaip` |
| Chassis (`purchasechassiswindow`) | `svcwbg01`, `svc_bn*` | `spc1bx*`, `svcwlb01`, `ssbtl*`, `sstitll*` |
| Customizer (`customcarwindow`, `vehicleboxwindow`) | `svcwbg01`, `svc_bn*`, grid plates | `svcwcr01`, `svcwlb01`, `svcwbg02`, `slidebkv`, `slidept1` |
| Repaint (`repaintwindow`, `custompaintwindow`) | `sgvcrp01` | `sgvcrp02`, `sgvclb01/02` |
| Options (`optionswindow`, `keyconfigwindow`, `graphicoptionswindow`) | `sopwnbg1`, checkbox `sschek*` | `sopled00-10`, `ssbnm*`, `sokeys*`, `sopgrwn1` |
| Match results (`gameresultwindow`, `standingswindow`) | `smpstsbg` (standings frame only) | `smpgrsbg`, `smpgrpls`, `smpstgst`, `smpstpst` |
| Shared dialogs, lists | none | `sms2bx11`, `sls1*`, `sls2bx11`, `pbar0/1`, `sgslver1`, `sgthumb1`, `sgslbv*` |

Retail windows with no port screen (**C**, no matching code found): key rebinding, graphic options, credits (`socredit`), custom paint editor. Trip save/load and GameSpy account or server screens are campaign or dead-service UI and can stay out.

Retail positions widgets absolutely inside fixed windows; the port lays CSS grids over the backgrounds, so printed panel boxes will not line up (**I**, not viewed).

## 4. Wave 36 lanes

| Lane | Work | Files | Check |
|---|---|---|---|
| A. Kill accounting | N1 | `i82-sim/lib.rs`, `web/app.js` | unit: die, then apply own `peer_killed`: deaths == 1; shadow death plus `peer_killed`: one kill |
| B. Hazard sync | N3, N5 | `i82-sim/lib.rs`, `i82-server/mp.rs` | unit: remote fire gone at 15 s, radius 1.5; join reply carries live hazards with remaining life |
| C. MP team setup | N2 (only what Wave 35 left), N4 | `mp.rs`, `web/app.js` | unit: room keeps team count across join and restart; unchanged VDF absent from `PeerState` |
| D. Shell widgets | U1: dialogs, scroll/slider/LED, small buttons, results frame | `web/index.html`, `web/app.js` | screenshot per screen |
| E. Arena details | W1, W2, after a DLL check | `i82-formats/ascii/stf.rs`, `i82-render`, `i82-client` | parser test; view `t23` |

A and B both edit `i82-sim/lib.rs`: run A first or merge by hand. B and C both edit `mp.rs`. D and E are independent. Order by value: A, B, C, then D.
