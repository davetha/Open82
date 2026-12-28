# Wave 50 parity audit

## Rear-view mirror evidence

The Wave 46 S1 entry established a config token. The read path narrows that finding.
In `i82sim.unpacked.dll`, record `0x1026d8ac` maps `RearViewMirror` at
`0x1026ea6c` to ID 15. The switch at `0x1006ed94` sends it to `0x1006eea4`.
That case reads `%i` into a local and jumps straight back to the parser loop at
`0x10070cec`. The adjacent shadow-detail case stores its result at object offset
`+0x174`. The mirror's formatter at `0x10071bde` uses `0x1026d390` to re-emit
the parsed value. Neither path establishes a live retail camera.

Neither supplied `config.def` nor `i82.cfg` specifies a default. In `i82.zfs`,
`bindings.def` (offset `0x56d2c8`, 1,481 bytes) binds Look Back to Down Arrow
and has no mirror action. Retail visibility, aspect and dimensions remain unverified.
Wave 50 uses **N**, default on, in Interior and Chase while driving a live vehicle
with the map closed. The reflected 4:1 roof view occupies up to one third of the
window width and one seventh of its height. V remains the port's held Look Back.

## Wave 51 priorities

Ranked by player impact. Addresses below are sim virtual addresses unless marked
as archive offsets or shell RVAs. These are static findings, without a retail playthrough.

1. **Run scripted mission objectives.** Of 1,547 entries in `i82.zfs`, 21 are
   `.slc` scripts. `a01.msa` names `a01.SLC` (48,352 bytes at archive offset
   `0x30f30`). The sim dispatches commands through `0x1000a27b` and table
   `0x1000dffa`. The port parses `MsaLevel.fsm_script` in `ascii/msa.rs` but
   has no runtime reader. Start with a trace of the first A01 objective and its
   completion trigger. Compare resulting events against the original mission.

2. **Match mortar launch and fuse physics.** `gmortar.wdf` at archive offset
   `0x8a9560` gives velocity 100 and range 1500. The constructor multiplies by
   0.25 at `0x101b7707` and transforms the vector at `0x101b771b`. The weapon
   builder divides range by speed at `0x101c822c`, giving a 15 s fuse.
   The Mortar branch in `i82-sim/src/weapons.rs` still uses 75 m/s, a 22 m/s
   vertical boost, 40% shooter velocity and a 6 s fuse. Capture stationary and
   moving shots at known mount angles before changing the playable trajectory.

3. **Restore directional combat audio.** Calls at `0x101f55f3` and `0x101f56da`
   use the Miles imports for 3D position and sample distances. The WASM bridge
   reduces event positions to a linear 140 m volume fade. `playWebAudioOneShot`
   sends gain directly to the output. Native `play_sim_events_audio` drops
   position entirely. Test identical left and right shots at equal distance,
   then rotate the listener. Keep radio and interface sounds centered.

4. **Recover map-specific water motion.** At `0x1005645f..0x100564a7` the sim
   reads fields `+0x548/+0x54c`, followed by four calls to `0x100caf00` at
   `0x100564e8..0x1005655a`. The port translates one plane with the same four
   fixed sine terms on every map in `animate_world_props_and_uvs_system`.
   Trace each input on two water maps and compare crest timing at fixed points.
   The exact mapping from the fields to render parameters remains unresolved.

5. **Bring back the Trip and Training screens.** `I82ShellDll.dll` exports
   `ShellMain` at RVA `0x33210` and `ShellWindowProc` at `0x2290`. The screen
   evidence comes from `i82.ldl` at archive offset `0x8dd120`, which defines
   `newtripbutton`, `loadtripwindow`, `savetripwindow` and two training tape
   buttons. `strings.ldl` also contains Continue Trip. DynaDyne's main menu
   lacks these flows. Pair the first scripted mission with a save, reload and
   resume check. The export table alone gives no save format.
