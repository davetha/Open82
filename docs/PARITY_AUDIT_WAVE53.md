# Wave 53 parity audit

Static evidence from the shipped archives and PE files. Addresses are virtual
addresses in `i82sim.unpacked.dll` unless marked otherwise. No retail capture
was used to infer timing.

## Water and mortar findings

**Water (W43 F4, W50 #4).** The object at `0x1005645f` is a vehicle.
The four receivers of `0x100caf00` at `0x100564e8..0x1005655a` can be traced
back to wheel dummies. The stores below identify them independently of the math.

| Vehicle offset | Dummy | Store |
| --- | --- | --- |
| +0x804 | WHLF | 0x1005f291 |
| +0x808 | WHRF | 0x1005f1d5 |
| +0x80c | WHLB | 0x1005f4f9 |
| +0x810 | WHRB | 0x1005f43d |

The two indices at +0x548/+0x54c start at zero (`0x100568b9/0x100568c9`).
Their arrays at +0x55c/+0x568/+0x574/+0x580 initially contain 1/2/1/1 in each
slot. This invalidates the four-wave interpretation in earlier physics notes.

The actual MSA switch (`0x100d392a`, tables `0x100d6ce4/0x100d6ccc`) sends
tokens 40–43 to level, alpha, tide and animation. Only level targets the
level object (+0x28 at `0x100d3b48`). Alpha goes to [ebp−0x444]. Both rates
target **the same scratch float** [ebp−0x548] at `0x100d3b85/0x100d3ba2`.
Neither local is read back in this function. No rate-driven retail UV or
height formula was established.

All 34 `i82.zfs` MSAs have alpha 128, zero tide and no explicit water texture.
The port falls back to the world's reflection image. Each row lists every
map using that image. Level is 0.50 except **m10 and m11** at 0.00 (dry).

| Reflection image | Rate 0.20 | Rate 0.30 | Rate 2.00 |
| --- | --- | --- | --- |
| envtest2.bmp | m08 t07 t08 t09 t21 t24 t25 | | a01 a02 m01 m04 m06 m09 t03 t04 t05 t06 t11 t23 |
| envtest1.tga | m02 | m13 t12 | m03 m10 m11 m14 |
| lvenv.bmp | m05 t01 | | |
| rainenv.bmp | | | m07 m15 t14 |
| a49agenv.bmp | | | m12 t16 t17 |

Classic holds the authored level. Enhanced lighting interprets animation as
U drift in m/s (96 repeats per 4096 m) and tide as radians/s with a 6 cm peak.
These are visual choices. All shipped shorelines remain stationary.

**Mortar (W46 V5).** Among 42 WDFs only `gmortar.wdf` defines Mortar.
There is no `grmortar.wdf`. Four flare/chaff files merely name `mortar.wav`.
The weapon lists `gmortar.six`, rate 1.5, 25 rounds, velocity 100, range
1500 and damage 7000. All three equipped VDFs (`mcreep2`, `t03card2`,
`valon998`) use Top. The roof chain runs from a GNT dummy through H_TOP,
GMOP11MT and GMOP11GN to GMOP1_PF. The separate v8 `anim-gmortar.sbx`
has 70 tube position keys over 2.333 s and a resting muzzle near (0,.66,.49).
The v9 `gmortar.sbx` has 35 keys over .567 s on each tube and includes the
internal GMOI11GN → GMOI1_PF branch. The port fits one clip to each slot's
recharge. Retail selection of the separate v8 asset and playback speed remain
unverified.

## Five priorities for Wave 54

1. **Gameplay — execute the first scripted objective.** `a01.msa` selects
   `a01.slc` (48,352 bytes, one of 21 scripts). The dispatcher at `0x1000a27b`
   indexes `0x1000dffa` by command ID through 0x88. The port parses
   `fsm_script` without a mission interpreter. Trace A01 from spawn through
   its first objective change and replay the trigger in a deterministic test.

2. **Visuals — restore the in-car .45 arms (W46 V4 correction).** Vehicle
   construction calls `0x1007b700` at `0x10058a86` and stores the controller
   at vehicle+0x888. It resolves `frm-H_POV` and loads `l_vshtta.sbx` and
   `r_vshtta.sbx` at controller+0x164/+0x168. Both have camera, arm, hand, gun
   and POF nodes. The arm loads `h45chxxx.wav` at `0x1007ae42` and constructs
   the shot at `0x1007b56e`. The controller checks the input axis against
   −0.5 and +0.5 and gates it on the local vehicle (`0x1007bd00..0x1007bda1`).
   The draw switch at `0x1007bc55` selects left
   for states 1–4 and right for 5–8. These are vehicle POV handgun rigs.
   The port fires forward with K and uses `fptaurus.sbx` on foot. Verify
   side selection, POF and visibility in cockpit and chase before binding.

3. **Multiplayer — add host-managed AI slots.** `launch.ldl` lines 204–257
   define the host AI list and add/change/delete actions. Line 462 defines
   the joining list. `ui565.zfs` supplies `smphnaip.rim` and `smpjnaip.rim`
   (80,924 bytes each). `set_local_peer_id` strips solo bots and the room
   protocol lacks AI slots. Test a late join and host departure with one bot.

4. **UI — wire Trip and Training.** `I82ShellDll.dll` exports ShellMain
   at RVA 0x33210 and ShellWindowProc at 0x2290. Screen evidence comes from
   `i82.ldl` (trainingwindow, loadtripwindow, savetripwindow) and `strings.ldl`
   (Driving Basics and Instruments, Weapons, and You). The web menu lacks
   these flows. Verify a training return and A01 save/resume round trip.

5. **Audio — localize native one-shots.** `0x101f55f3/0x101f56da` call Miles
   3D position and sample distance imports. Web Audio already pans events.
   Native `play_sim_events_audio` reduces location to distance gain. Rotate
   the listener between two equidistant shots and check that channels swap
   while announcements stay centered.
