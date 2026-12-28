# Wave 81A simulation audit

Two precision fixes cleared **all 34 feasible chain runs** and kept **all 45 gate configurations** outside the 0.55 m pedestrian radius. The t17 and ramp tests found no further defect. All four replay hashes match [Wave 80](PARITY_AUDIT_WAVE80.md).

## Two fixed ends near the map boundary

The [sweep](../crates/i82-sim/src/mission/wave81.rs#L14) moves the [mixed-mass row](../crates/i82-sim/src/mission/wave79.rs#L17) to (4044, 12, 4053) m. It keeps the [second bunker and two-car branch](../crates/i82-sim/src/mission/wave80.rs#L11), 0.08 rad roll on car five, 0.42 rad branch yaw and 6 mm/m roof taper. Both traversal orders ran at each quarter millimetre from 0.25 through 5.00 mm.

One X spacing is 0.244140625 mm. Starting at the left bunker, the [independent calculation](../crates/i82-sim/src/mission/wave81.rs#L21) adds the preceding right face and subtracts the next left face in f64, including rotated centre offsets. It rounds each origin upward to the first legal f32 and verifies that its predecessor would overlap. Each lower bound increases with the preceding origin, so this gives the tightest packing while abreast. The minimum right bunker X is **4063.178955078125 m**. Positive nominal slack alone cannot establish feasibility.

Pairs of measurements below give forward / reverse traversal. Overlap uses the worst negative projected gap, in mm.

| Nominal slack (mm) | Spacings beyond minimum | Before | After |
| ---: | ---: | ---: | ---: |
| 0.25 | −3 | 2.751484 / 4.277468 | 0.371218 / 0.615358 |
| 0.50 | −2 | 2.507343 / 4.033327 | 0.127077 / 0.371218 |
| 0.75 | −1 | 2.263202 / 3.789186 | 0.127077 / 0.127077 |
| 1.00 | 0 | 2.263202 / 3.545046 | 0 / 0 |
| 2.00 | 4 | 1.530780 / 2.568483 | 0 / 0 |
| 4.50 | 14 | 0 / 0.127077 | 0 / 0 |
| 5.00 | 16 | 0 / 0 | 0 / 0 |

Previously 29 feasible runs retained contacts. [Axis-aligned SAT](../crates/i82-sim/src/vehicle.rs#L2601) now subtracts the origins before adding the difference of local offsets. This avoids rounding away the 0.048400 mm gap beside the rolled car. [Supported projection](../crates/i82-sim/src/vehicle.rs#L2647) reserves half a spacing along the single moving coordinate. Oblique corrections retain two spacings. The [four impulse and eight projection passes](../crates/i82-sim/src/lib.rs#L286) are unchanged.

All 66 pairs cleared in each feasible run. A second solve preserved positions and both velocities exactly. The bunkers stayed fixed and all eight cars cleared floor and roof. The six infeasible runs retained contacts only between adjacent members of the main row.

## Last return one tick before closure

The [gate sweep](../crates/i82-sim/src/mission/wave78.rs#L155) uses offsets of −½, −¼, 0, +¼ and +½ spacing in X with opposite Z offsets. One 5 × 5 grid varies left and right endpoints independently on both leaves. A second varies the two whole leaves independently. Five configurations coincide. Endpoints round once after translation.

At left +¼ and right −½, the old minimum distance to the ideal segment was **0.549964487 m** even though the stored edge cleared at 0.550081546 m. A rounded endpoint and a rounded triangle witness can each shift half a spacing in both coordinates. [Detection](../crates/i82-sim/src/pedestrian.rs#L620) now reserves √2 spacings and leaves the rest of the existing two-spacing allowance for the push. The four-iteration limit stays fixed. The older [Wave 79 boundary test](../crates/i82-sim/src/mission/wave78.rs#L143) used 174,892 expansions, down from 174,905, with the same 88 searches, crossings and tick 1091 arrival.

Both motors released at tick 292. The last of 16 returns crossed the alternate passage on **341** and both leaves became solid on **342**. The [return check](../crates/i82-sim/src/mission/wave78.rs#L360) verifies the side change against both the ideal and stored segments. Third closures occurred at 535 and 707.

| Across 45 runs | Measured |
| --- | ---: |
| Minimum closed distance, ideal / stored edge in f64 | 0.550107017 / 0.550212642 m |
| Open crossings / closed crossings / failed contact rechecks | 2,520 / 0 / 0 |
| Searches / expanded nodes per run | 124–127 / 264,017–268,680 |
| Peak searches / expansions per tick | 1 / 4,279 of 16,770 |
| All 24 grounded and within 1.6 m of goals | tick 1291–1292 |
| Maximum X or Z | 4063.918 m |

## Bronco and driver deaths on t17

The [seven trials](../crates/i82-sim/src/mission/wave81.rs#L90) use the [live t17 takeover](../crates/i82-sim/src/mission/wave72.rs#L340) and supplied SLC. ALEXUFO hits USER on foot. Groove hits the indicated chassis. Each two-shot case ran in both orders. The final case uses one lethal shot with USER driving. The [VM queries](../crates/i82-sim/src/mission/wave74.rs#L198) run on the impact tick before any manual reset.

Each four-value column follows **USER, USERcar, Bronco1, Bronco**. Handles are 26 for USERcar and 30 for Bronco. Attacker 1 is ALEXUFO and 3 is Groove. Death IDs are simulation vehicle IDs. Score columns follow Groove / ALEXUFO and team 1 / team 2.

| Impact | Death IDs | Kills | Team points | getVehicle | whoAttacked and whoShot |
| --- | --- | --- | --- | --- | --- |
| [Held control](../crates/i82-sim/src/mission/wave80.rs#L107), Bronco1 keeps USERcar at 700 armor | 1 | 0 / 1 | 0 / 1 | −1, 26, 26, −1 | 1, 3, 3, −1 |
| Bronco empty, Bronco1 holds USERcar | 3, 1 | 1 / 1 | 1 / 1 | −1, 26, 26, −1 | 1, −1, −1, 3 |
| Bronco1 driving Bronco | 3, 1 | 1 / 1 | 1 / 1 | 26, 26, −1, −1 | 1, −1, 3, 3 |
| USER driving Bronco | 3 | 0 / 0 | −1 / 0 | −1, −1, −1, −1 | 3, −1, −1, 3 |

[Respawn](../crates/i82-sim/src/lib.rs#L1658) restored 100 HP at XZ (2014.5897, 1999.4648). When Bronco1 held USERcar, USER stayed on foot at Y 130.1 m. With Bronco1 dead aboard the Bronco, USER boarded USERcar at Y 130.18001 m. Each distinct victim row gained one death. The VM reported both occupant and wreck dead, with no usable vehicle handle.

When USER died aboard the Bronco, Groove's friendly hit cost team 1 a point. USER remained in the wreck at XZ (1945.6704, 1992.178) until [explicit respawn](../crates/i82-sim/src/mission/wave81.rs#L257) restored the Bronco at Y 130.18001 m. t17 has no arena spawn points. USER and Bronco then returned handle 30. All seven trials verified [20 further ticks](../crates/i82-sim/src/mission/wave81.rs#L283) with stable scores, occupancy queries and death flags, and cleared attackers. These are staged Open82 results. Retail executable behavior remains unverified.

## SBX seam over SL and AS

The [35-step trace](../crates/i82-sim/src/vehicle.rs#L2838) keeps m10's ten ramp triangles, removes roads and assigns SL below Z 2176 m and AS at or above it. The supplied map has no SL quadrants. Starting XZ was (1771.8, 2173.6), yaw −0.8 rad on the deck, speed 22 m/s along initial chassis X. Tick indices are zero-based. Heights come from the pre-step probe and speeds from the end of that step.

| Wheel | First AS tick | Height before → at AS (m) | Speed before → after (m/s) | SBX slope change tick | Height at slope change (m) |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | 5 | 28.585905 → 28.484537 | 20.826885 → 20.708202 | 19 | 27.094840 |
| 1 | 10 | 28.615574 → 28.514124 | 20.094755 → 19.834259 | 26 | 27.044682 |
| 2 | 18 | 26.457941 → 26.383015 | 17.741905 → 17.541948 | 9 | 27.052855 |
| 3 | 25 | 26.359436 → 26.294239 | 15.376180 → 15.049294 | 14 | 27.070130 |

All four normals changed from approximately (0.514091, 0.856993, 0.035677) to (0.395444, 0.918080, 0.027443) at the shared SBX edge. Across 140 probes the largest error against the [two plane equations](../crates/i82-sim/src/vehicle.rs#L2866) was 3.815 µm. The largest step in height was 0.10480881 m. Support stayed continuous and surface damage stayed zero.

[Underlying material](../crates/i82-sim/src/world.rs#L1162) changed friction / raw rolling resistance / audio index from 1.0 / 0 / 10 to 2.1 / 0.01 / 1. [Tire forces](../crates/i82-sim/src/vehicle.rs#L2304) use the existing 1.0 fallback for zero resistance. [Vehicle audio](../crates/i82-sim/src/vehicle.rs#L1957) switched once at tick 25. Lateral speed declined monotonically to 11.599204 m/s, with a maximum single-step loss of 0.882061 m/s.

## Verification

Host Rust 1.100.1 and Docker `rust:1.97-slim-bookworm` (1.97.1) each passed `cargo test -p i82-sim -- --test-threads=4` with **185 passed, zero failed, zero ignored**, `cargo clippy -p i82-sim --all-targets -- -D warnings` and `rustfmt --edition 2024 --check` on all eight touched Rust files.

The [Wave 74 procedure](PARITY_AUDIT_WAVE74.md) captured 199 distinct VFS names and 7,783,183 framed bytes. Node 26.13.0 and headless Chromium 159.0.8154.6 each ran four fresh wasm32 instances with only `env.emit` imported. Native rows matched byte for byte. All four environments used the same x86-64 host.

| Stream | Rows | Bytes | SHA-256 in all four environments |
| --- | ---: | ---: | --- |
| [TRACE](../crates/i82-sim/src/mission/wave72.rs#L12) | 109,960 | 39,559,132 | `38b9e8a9838a97eab4ff09eecb1bb4657f6eee4b488667ef259005390fd1d68d` |
| [PAIR](../crates/i82-sim/src/mission/wave75.rs#L8) | 109,960 | 17,663,858 | `c6372118867392d6ca846aaef109782ec44628f811e4ca2112c32278a6762f2d` |
| [MISSION](../crates/i82-sim/src/mission/wave75.rs#L31) | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR + MISSION in emission order | 109,981 | 17,665,641 | `6a02900d5c8bd1eda3bfdfb9af80f36e04f2a80fefa843a47b49faacd8a7d237` |

Run the four new tests and extract the combined native stream with the local game files installed.

```sh
cargo test -p i82-sim --lib wave81_ -- --nocapture --test-threads=1
I82_TRACE_DRIVE=1 I82_TRACE_POST=1 cargo test -p i82-sim --lib -- \
  wave72_t09 wave72_t11 wave73_t09 wave74_t09 --nocapture --test-threads=1 |
  LC_ALL=C grep -oE '(PAIR|MISSION) .*' | sha256sum
```

## Wave 82 priorities

1. Rotate the two-anchor row slightly off axis and test both sides of the 2048 m spacing change. Establish feasible placements independently before measuring residuals.
2. Vary X and Z rounding independently for all four gate ends and stagger the two closures by one tick.
3. Capture the same occupied Bronco deaths in the retail executable, including manual reset, friendly fire and the first subsequent VM tick.
4. Reverse the ramp crossing and align a material boundary with the SBX slope change under a braking wheel. Compare the audio switch with the loaded wheels.
5. Repeat all four hashes on ARM64.
