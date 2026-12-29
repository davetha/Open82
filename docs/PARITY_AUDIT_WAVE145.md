# Wave 145A · Miles 3D, wreck particles and simulation text

Baseline `b96c86ca84bbcaa11ffc27322fed0f673dd8a81a`. Static analysis of the unpacked x86 image and the shipped providers and archives. Addresses and field offsets are hexadecimal. Time is in seconds. Distances, counts and simtext IDs are decimal. The **Wave 145B host hooks** section includes the emitter tables and the audio and HUD interfaces. This audit covers simulation and audio changes. It does not certify a particular host renderer or sound device.

## Evidence

For these PE files the inspected sections have equal raw offsets and RVAs. Subtract the indicated image base from each VA to obtain the file offset. For example, `101f5650`, `101f56da` and `101f5889` are at `001f5650`, `001f56da` and `001f5889`. The particle constructor `10185ea0` is at `00185ea0`, and `1006c89e/1006c934/1006c9b2` are at `0006c89e/0006c934/0006c9b2`.

| Image or archive | Image base | SHA-256 |
|---|---|---|
| re/i82sim.unpacked.dll | 10000000 | `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5` |
| mss32.dll | 21000000 | `c448378207983d6ff44198e04a8cdc02ab3915cc69955397e7e61894de66ee37` |
| MSSDS3DS.M3D | 28000000 | `9d258aa3c6b8292163023f35bcb6b89e33a202e8627d7936fa58f1a6ed2e92b9` |
| MSSDS3DH.M3D | 29000000 | `51211b538ff357601659f8bf85e8e79d46fefea01dc1385c8355ec1ace94f582` |
| MSSFAST.M3D | 2b000000 | `5bf178ace115be675feff32497e7a0765952ba100f8906b78e265d16026cc8c0` |
| i82.zfs | — | `9fb3cd5e133fcd357e19cc3790c7d95700730945da92101ea34750216aa3f9d1` |
| wav.zfs | — | `796b20bd3fca21b99888401e253da9edfd71d8044eebf50d3ed69fc65d0bd75c` |
| tga.zfs | — | `8554fe2bf28f852166bebad6c4d5f012e634021541ac78815695c84761fae891` |

ZFS3 payload offsets below are absolute within the archive. Hashes cover the raw payload, including any original line endings. Follow the directory chain from header +18 and read the offset and length at +10 and +18 of each 36-byte record.

| ZFS | Member | Offset | Bytes | SHA-256 |
|---|---|---|---:|---|
| i82 | entaudio.def | 0084ac10 | 622 | `2ef0e8bd70454f25d8d1167499a6e076b692adc8da694b9747608a254ce0b82e` |
| i82 | gspchaf1.wdf | 008c7d10 | 840 | `bd554fc490b5f23f4c08de1aa3bc1816d71ac49c32abd46b967eb0258aa99e91` |
| i82 | sfcaudio.def | 010b5048 | 858 | `85d1414d428654c511194e79bb7c31a5de998e205fb1d903c0637992401b64c6` |
| i82 | simtext.txt | 01132cd0 | 7975 | `7394bdac4c19c2e862740c1510571d8c3b9e5d59cfaccdf18e0985d4743dfdc3` |
| wav | h45chxxx.wav | 00f3b558 | 20764 | `81029b164c51494d5559feaa696933212158980c1a89997b1060d649289ea831` |
| wav | pintocar.wav | 01045b08 | 72236 | `e59807467937e62d7b3a3a4d928ed68c97cb5506375884d36761af6a02b2c016` |
| wav | poutocar.wav | 01081ee0 | 30636 | `c4d83132e1607b1f3293f956847b6d2b2efd8bb732679f73417823e3da0562d5` |
| wav | ricochet.wav | 0111b2c8 | 47032 | `a9bf36d16f8bc651400e205e438552692143038c047fd96801d5e1e413b2ffeb` |
| wav | siren.wav | 01146558 | 263228 | `d90c694d7639f97e6c2180896a5fb8f54f788d652af82cd1365d5b761f809e79` |
| wav | xplosion.wav | 0169d710 | 92458 | `9f13143081bdea1ef50267aa7d3931ec0c87fa61236d53173e0fd26a98bc6c31` |
| tga | pfx_oilfire.tga | 01bafb60 | 20678 | `80d55762a5fe524cb5f4e4b40076df743d6f8a75293c63ea806143ee419a5777` |
| tga | pfx_smk2.tga | 01bb5c58 | 6546 | `fba61b5d35c1f333732e14d75514ab6f6c31adbbd2370791a60aa06420685f6e` |

## A1 · Per-handle attenuation

`101f0820` combines registration flags at `101f0956`. The `0x8` test at `101f1007` selects the 3D constructor at `101f1032 → 101f54b0`. It initializes +5c to 100 (maximum, `101f5502`) and +60 to 15 (minimum, `101f550c`). The other paths at `101f105e/101f10b1` do not get this pair.

The 47 direct calls to `101f0720(handle, min, max)` reach a virtual setter through the handle's +44 sample, slot +10 at `101f0746`. Vtable `10235160` points at `101f5650` via `10235170`. The setter stores the two integers at `101f565f/101f5668`, converts them to floats and calls IAT `1022b220` at `101f56da`. Playback reissues this call at `101f5854–101f5889` when the stored maximum is nonzero. The argument order at Miles is **(sample, max, min, max, min)**. The exported `_AIL_set_3D_sample_float_distances@20` in mss32 follows `2100ce00 → 2100ce8f → 2102a190 → 2102a1bf` to provider slot +60.

| Min / max | Handle or class | Calls to 101f0720 |
|---|---|---|
| 100 / 300 | Car, bunker and object death handles, including `cardeath.wav` and replacement recordings | 1004c396, 1004e997, 10056e84, 1005ece4, 100b04dd, 100b1aab |
| 100 / 300 | `regencar.wav`, `xplosion.wav`, `wlarfira.wav`, `wlarfirc.wav` | 10056d39, 10083a15, 101b19b8, 101b1a00 |
| 40 / 150 | Cannon `wcanfire`, rocket `wrockfire` | 101bf1df, 101bf36f, 101bf4ff, 101bf6b4 |
| 40 / 150 | Missile `wmisfire` | 101bf844, 101bf9e8, 101bfb8e, 101bfd34 |
| 40 / 150 | Three Karpoons `wkarfire`, mortar `wmortarx` | 101bfeda, 101c0072, 101c0211, 101c03b0 |
| 50 / 50 | Handgun projectile's `ricochet.wav` | 1019f3b8 |
| 5 / 50 | Skid and RoadNoise placeholders and reassignment from SfcAudio.def, car +78c and +788 | 10056dbf, 10056e03, 1006538c, 10065493 |
| 5 / 50 | `brakdmg`, `suspdmg`, `engndmg`, `trnsdmg` | 10056edb, 10056f22, 1007c90f, 1007c950 |
| 5 / 50 | `h45chxxx` twice, `regenped`, `chiphiss`, `cough` | 1007ae6f, 10091b88, 10091c4e, 101a2f28, 101a2f66 |
| 5 / 50 | `wgrdbnc`, `wpaidrop`, `wminedrp`, `wsmodrop` | 101acaf0, 101bb57c, 101c053a, 101c0698 |
| 3 / 10 | `pintocar`, `poutocar`, `ppushcar`, `wpnclick` | 10056d7b, 10091bca, 10091c0c, 101c4e56 |
| 0 / 64 | `siren.wav` | 1007c5c0 |
| 0 / variable | World sound settings, third parsed float truncated to an integer at 100d0447–100d0452 after 100d03d9 | 100d0462, 100dab66 |

**Constructor defaults.** Machine guns `wmacfire` and `whacfire` register at `101beb58/101becef/101bee86/101bf01d`. Their `ricochet.wav` registrations at `1019fb81/101a0461` retain 15 / 100. So do engine handles at `1007c744/1007c781/1007c7df/1007c830`, `vfirblaz` at `10083f46/101878be`, `wcarbcut` at `101a0b6c`, `shield` at `101cad2d` and `wpaispla` at `101b3d7e`. The transient path `101f0290` passes flag 8 at `101f0467`, constructs at `101f0479`, positions at `101f0498` and adjusts pitch at `101f04cd`. Calls include `10063611/100b219b`, weapon collision `101be395` and actor collisions `101d07d3/101d080e`. EntAudio.def selects `wmgr1`, `ricochet`, `rockhit` and `phitvehi`. Open82 uses the transient default for generic hits, gates and broken props. There is no evidence for assigning the variable world setting to every gate. A replacement on the dedicated object death handle retains 100 / 300.

**Nonpositional sounds.** Clock cues `101533b8/101533d8`, `ckalarm1` at `10049439` and speech registration `101ec3f2` have zero 3D flags. Script playback can also request positional audio (`1000b76c`). No global speech radius was found. Missing stock files remain subject to the existing Lost Features controls. A WAV name alone cannot identify the handle.

### Gain and provider boundaries

`101f4262 → 101f4d30` enumerates six provider names at `101f4d81–101f4e30`. The four open attempts at `101f4e35/101f4e74/101f4eb3/101f4eef` try EAX, A3D, DirectSound hardware and DirectSound software in order, requiring at least eight supported samples. Failure returns zero at `101f4f2b`. This path skips the enumerated Miles Fast 2D and RSX providers.

MSSDS3DS registers the distance function at `28002dae` (name `28009328`). `28001db0` copies four floats to +6c/+70/+74/+78. `28001df6/28001e09` send the first two to DirectSound3D SetMaxDistance and SetMinDistance, then `28001e14` commits them. The hardware provider has the corresponding calls at `29001df6/29001e09/29001e14`. Buffer flags `380b8` at `2800254e` and `380b0` at `2900254e` both include `DSBCAPS_MUTE3DATMAXDISTANCE` (`20000`). [Microsoft's DirectSound distance documentation](https://learn.microsoft.com/en-us/previous-versions/windows/desktop/ee418662%28v%3Dvs.85%29) describes the near plateau, halving per doubling and maximum-distance mute option.

Open82 uses 3D Euclidean distance `d`, `near = max(min_dist, 0.0001)`, and linear amplitude `near / max(near, d)` through the maximum. It returns zero for `d > max_dist` or a nonfinite distance. Thus a blast is full at 100, half at 200, one third at 300 and silent beyond. A handgun ricochet stays full through 50. Unpositioned cues bypass distance and pan. The native path culls before consuming a cooldown. Existing directional panning and loop mixing are unchanged.

The strict boundary and zero-minimum floor are explicit port choices informed by MSSFAST, whose setter is at `2b001b40`. Its distance calculation at `2b001546–2b001579` rejects `d > max` at `2b001585–2b0015bd` and floors the minimum at `2b0015fb–2b00160d` (constant `2b00a170`). It computes 6 × log2(d/min) dB at `2b00162c–2b00167d`, with integer volume and additional directional processing. The Open82 formula models DirectSound's default gain. No device capture establishes exact boundary behavior, a zero-minimum siren's effective driver gain, or EAX/A3D quantization.

## Wave 145B host hooks

### Audio and HUD

* **Exit uses `pintocar.wav`. Boarding uses `poutocar.wav`.** Both baseline client mappings were reversed. CAR loads the string at `1026cd44` via `10056d48–10056d5e` into +75c. After releasing the occupant at `10069be6` and changing animation at `10069c18`, it positions and plays +75c at `10069c1d–10069c44`. PEDO loads `1026f0ac` at `10091b97–10091bad` into +754, calls vehicle slot +174 at `1009a006` and positions and plays +754 at `1009a012–1009a042`. These four anchor offsets are `00056d48/00069c1d/00091b97/0009a012`. Both have 3 / 10 distance settings. The audio crate also uses the exit cue for `DriverEjected`.
* Use `i82_audio::event_stereo_mix_for(ev, &wav, ev_pos, listener_pos, listener_right)` on the browser path after resolving the WAV and before checking the cooldown. Native audio already calls it. Use the returned gain once. The old `event_stereo_mix` represents only an unclassified handle. `SampleDistances::for_wav` exposes loop metadata. Neither a local loop nor an event without a position acquires a fabricated world position.
* Preserve `SimEvent::BulletRicochet.from_handgun` where events are forwarded. The field defaults to false when absent in a named-field format. Material impacts and machine guns share the standard pair. An actual handgun projectile owns the 50 / 50 override. Exhaustive Rust matches must also handle `SimEvent::HelperMessage`, a silent HUD hint.
* Request `session.hud_snapshot_with_helpers(false)` for a classic presentation, including snapshots created on match entry. Use `push_helper` for host instructions and `push_feed` for shared captions and game messages. Keep scoreboard data and ticker rendering independent of the optional standing banner.

### R8 · Sources, intervals and lifetimes

| Source | Lifetime or cutoff | Emissions | Setup VAs |
|---|---|---|---|
| CAR radial explosion | 0.5 per parent | 16 type 0x10, evenly spaced at 22.5° in XZ, speed 8, each with type 0x0f every 0.1 | 10068594–10068636, also BUNK 10052d0e |
| Four thrown CAR pieces | 5 each | Type 0x0f, distance interval 1.5, zero jitter | 10068a21–10068ae5 |
| Additional `H_CHUNK` mesh pieces | 10 each | Same type and interval | 1006923b–100692e3 |
| Explicit type 5 chunk | Caller-supplied | Smoke only, distance interval 1.5, zero jitter | 1006c97d–1006c9b2 |
| `frm-H_HULK` CAR mesh | 15 | Chunk type 0 has no trail. A separate mode 0 fire emitter follows it | 10068640–1006869b, 100687aa |
| CAR or BUNK mode 0 column | 20 nominal, ends on loss of owner or root, so normally limited by the 15-second CAR hulk | One burst every 0.3 with depth-dependent count. Each fire puff can produce one dark smoke puff | 100687aa, 10052b9b, 10083f7a, 100841d0 |
| Living damaged car | While enabled below half health and above zero | Separate 0.2 time interval, type 5 with a grayscale override | 10057219, 10061980–10061a66, 10198300 |

**Chunk tick.** `1006c880` identifies the object as Chunk at `1006c89e`. Type 0x0f selects callback `1006d320` at `1006c91f` and calls `10185ea0` at `1006c934`. Type 5 selects `1006d340` at `1006c99d` and calls the constructor at `1006c9b2`. The second constructor `1006ca50` has corresponding calls at `1006caef/1006cb6d`. Chunk +16c owns the emitter. Positive lifetime expires when +164 elapsed exceeds +168 lifetime (`1006cd17–1006cd53`, increment `1006d157–1006d166`).

The moving piece integrates gravity −19.6 with a half-acceleration position term (`1006ce3f–1006cef5`). At or below the floor an upward-moving piece reverses X and Z. Otherwise it clamps Y and multiplies vertical velocity by −0.5 (`1006cf29–1006cfb6`). If the rebound is below 5, it zeroes velocity, clears chunk motion +170 and writes **the smoke callback** to emitter +188 at `1006d02e`. `1006d03e–1006d08d` still copies the world position at +40 and ticks slot +38. Residual distance can make smoke until the anchor converges.

**Emitter tick.** `10185ea0–10185f4f` stores owner +164, anchor +168, enabled and first-update bytes +174/+175, interval +178, budget +17c, jitter percentage +180, mode +184 and callback +188. Both interval and budget start at the supplied interval. `10186010–1018607a` saves the initial position and returns. `10186141–1018616f` rejects dt ≤ 0.001 and caps it at 1. For the zero-jitter sources above, the subsequent loop is equivalent to the following.

```text
delta = current_position - anchor
if mode == 1 and length(delta) < 0.01: return
budget += length(delta) if mode == 1 else dt
step = delta * (interval / budget)
while budget >= interval:
    anchor += step
    callback(anchor, delta / dt, owner)
    budget -= interval
```

The distance path `1018623e–101862f2` adds the full distance from the retained anchor. The time path `10186182–10186239` uses the same interpolation. The loop at `10186328–10186550` draws even for zero jitter. With jitter enabled, `j = (0.002*r - 1) * percent * 0.01`, the sample position is `anchor + j*step` and the debit is `interval*(1+j)`. The chunk callbacks at `1006d32d–1006d335/1006d34d–1006d355` pass only the position and particle type, so individual puffs start with their own velocity.

### R8 · Particle constants and evolution

`1018e4a0 → 1018e68b → 1018eaf0` dispatches at `1018eb82` through table `10193fce`. Entries `1019400a/10193fe2/1019400e` select fire, smoke and radial parents respectively. Each `r` below is a fresh `(draw_1013b6b0() & 0xffff) % 1000`. Sizes are the raw +b4/+b8 fields. Both axes get +bc growth and +c0 is zero.

| Parameter | Fire 0x0f at 10191290 | Smoke 0x05 at 1018f552 |
|---|---|---|
| Flags +34 | 0x643af | 0x2c3af |
| Texture and tint | `pfx_oilfire.tga`, RGB 255 | `pfx_smk2.tga`, RGB 32 |
| Lifetime T | 2 + (r − 500) × 0.001, range 1.500–2.499 | 5 + r × 0.002, range 5.000–6.998 |
| Size, growth per second | 1.2 → 2.4, 1.2/T | 2 → 6, 4/T |
| Initial velocity | (0, 2, 0) | (0, 2, 0) |
| Initial acceleration | (0, 0, 0) | (0, −0.1, 0) |
| Bounds for changes in acceleration | (−1, 0, −1) to (1, 0, 1) | (−0.3, −0.2, −0.3) to (0.3, 0, 0.3) |
| Initial angle | r × 0.0062832 | r × 0.0062832 |
| Angular velocity ω | (r + 1000) × 0.0025, negate on odd next draw | (r − 500) × 0.004 |
| Angular acceleration | −ω₀/T | −ω₀/T |
| Alpha over lifetime | Rise from 0 to 255 in 0.2T, then fall to 0 in 0.8T | Same |
| Child | Once when remaining < 0.5T, emit type 5 at current position | None |

The oil-fire string `1027977c` loads into `103a6bbc` at `1018d973–1018d983`, aliased into `103a6bc0` at `1018d988–1018d98d`. Smoke string `1027975c` loads into `103a6b94` at `1018d8e5–1018d8f5`. Particle setup reads these at `101912b0/1019160a/1018f730`. Fire lifetime, velocity, drift, size, alpha, tint and spin are at `101912bc–101912f2`, `101912f5–10191374`, `10191377–101913f6`, `101913ff–1019143a`, `1019144a–1019147a`, `10191486–101914ad` and `101914b4–10191562`. The smoke counterparts are `1018f56c–1018f59c`, `1018f59f–1018f61e`, `1018f621–1018f6a0`, `1018f6a9–1018f6e4`, `1018f6f4–1018f724`, `1018f742–1018f75c` and `1018f763–1018f7e6`.

* `10194980` updates remaining time. `10194b73–10194fca` integrates position by velocity × dt, velocity by acceleration × dt, then adds `dt * (lo + 0.001*r*(hi-lo))` to acceleration independently for each axis. Flag 8 skips the half-acceleration position term for fire and smoke. No multiplicative velocity drag was found. Wind adds `wind*dt` at `1019510c–101951ae` from `103a6c38/103a6c3c/103a6c40`.
* The fire callback installed at `101915a5` uses vtable `10232928`, slot +8. `101951f2–10195232` calls `10198260`, which creates one smoke particle at `10198295` after the midpoint and clears bit 0x40000 at `101982a0`. Spin, scale and alpha update at `1019566c`, `101957da–10195850` and `101958ce–1019598b`. Each child lives independently after the parent expires.
* The radial parent at `101915ea` has flags 0x253a7 and uses the aliased oil-fire texture. Its initial horizontal velocity comes from the caller, with acceleration −v₀/T, lifetime 0.5, size 1.2 → 2.4 and the same spin and alpha as fire. `1019185e–10191874` installs the mode 0, 0.1 interval, zero-jitter emitter at +e4. `10195a36–10195a85` ticks it and `101982c0–101982d5` spawns type 0x0f.

### R8 · Hulk burst count

`10083de0` holds the owner at +168 and root at +164, initializes +174 to zero and registers `vfirblaz.wav` at `10083f46`. Mode 0 sets +178 to 20 at `10083f7a`. `10084206–1008425c` stops the column if either object's +4 virtual check fails. `10084267–10084372` follows the source and positions the sound. `10084377–10084432` subtracts at most one second from both timers and corrects the last interval for overshoot. While +174 is negative, `10084438–1008444f/100847b0` repeats the burst, adding 0.3 at `100844ed–10084505`. The first positive tick is eligible immediately.

At `10084469`, `1016c9a0` transforms the source to view space. Use the resulting Z component at [ebp−28]. For `q = 0.5 * (1 + float[[102edd18]+188])`, the x87 sequence at `10084480–100844b0` gives `f = 1 - ((z - 100*q) / 200) * q`. The loop at `1008451d–10084534` emits `max(0, trunc(4*f + 0.5))` fire particles. At q = 1 and z = 100 this is four per burst, about 13.33 per second. The count changes with depth. Three independent CRT draws at `1008453a–100845ca` offset the world position by `(rand() % 1000 - 500)` divided by 500, 2000 and 500 for X, Y and Z. `100845df` creates type 0x0f. Black smoke follows each fire's midpoint callback, so its cadence tracks the fires with a delay and a 5–6.998 second tail. There is no additional periodic black-smoke source on this path.

## H3 and H6 · Message routing

The simtext resolver at `1013bee0` has 141 direct callers. Of these, 128 pass literal IDs. None supplies the unused entries in the following table. The remaining 13 use registers. Six are trout paths (`100427c5/10042888/10042a3f/10042aba/10042b74/10042bef`), two select team results (`10043b7a/10046fb9`), four select team or base labels (`10045f5f/10075f50/100f3984/1014f61e`), and `100d984f` computes #19 or #84. The death branches confirm the absence of a formatter for these cases. The offsets below point to the first character after the separator in i82.zfs.

| Entries | Text offsets | Retail branch and disposition |
|---|---|---|
| #21, #23, #125 | 01133032, 011330d8, 0113469a | Unnamed pedestrian killed, died or killed by viewer. PEDO checks at 1009ad03–1009ad1e skip to 1009adde. |
| #26, #27, #128 | 01133180, 011331da, 01134774 | Unoccupied car destroyed with attacker, without attacker or by viewer. CAR 10067b2b–10067b46 skips to 10067c00. |
| #30, #31, #130 | 011332a6, 01133306, 01134822 | Corresponding unoccupied bunker variants. BUNK 1005355b–10053576 skips to 10053633. |
| #42, #44 | 011334fe, 011335e3 | The unused nonplayer potato subject and pedestrian predicate. A named player on foot still has a ledger identity and receives the player fuse text. |

The existing `messages::death` matches the verified paths. No wording change was warranted. Mode 1 checks at `1009ab0b/10068014/10052804` gate named Kill Fest lines. The join formats at `1026c33c/1026c854/1026c848` use single spaces, including the empty English #136. Text is sent via `100fad50`.

| Victim | Local attacker | Local victim | Other viewer | Suicide, local / other |
|---|---|---|---|---|
| PEDO 1009ac40 | #124 name #136 | attacker #131 | attacker #20 name #136 | #126 / name #22 at 1009ae06/1009ae28 |
| CAR 10067a40 | #127 name #25 | attacker #132 | attacker #24 name #25 | #126 / name #22 at 10067c27/10067c49 |
| BUNK 10053470 | #129 name #29 | attacker #133 | attacker #28 name #29 | #126 / name #22 at 1005365a/1005367c |

Burn damage uses the same victim and attacker selection. The generic `VehicleDestroyed.message` ending in “burned up!” is a fallback. A localized session suppresses that duplicate and displays the credited wreck line once. Hot Potato transfer uses name + #62 at `10042cc2`, ordinary self or environment deaths use #126 / name + #22 at `100424f0/1004251b`, and fuse expiry uses #134 / name + #41 at `10042617/10042645`. A pedestrian fuse victim is charged once. The result branches `10043b00–10043bee/10046f45–10047018` select #11 for a tie, #12 for the viewer's team, #13 + team for other teams, #19 for the viewer or winner + #18.

### HUD provenance

| Field or source | Classic view | With Open82 helpers |
|---|---|---|
| `HudSnapshot.feed` | Separate six-line history for shared text, including localized kills, objectives, results, script captions and explicit host messages | Full six-line history, including hints |
| `mode_banner` from `ModeRuntime.status_banner` | Empty during play. Final result when `match_over` is set | Also shows the initial Fight prompt, Kill Fest leader, race standings, scored leader, trout totals, holder countdown and clock prefix |
| `nearby_car_prompt` | Absent | Open82 X-key push and enter instructions |
| `mission_objective`, `scores`, `carrying_trout`, `has_hot_potato`, `potato_timer`, radar and vehicle state | Preserved gameplay data. Presentation is a host choice | Same |
| `SimSession.score_ticker` | Separate periodic localized ledger from 100451e0, independent of the banner | Same |

Open82-only lines include level and car entry, exit, mode and loadout changes, respawn and regen notices, headlights, grouping, specials, cheats, switch and push confirmations, control hints, the extra OBJECTIVE prefix, headshot and run-over alerts, acid and beacon notices, lap completion and trout drop or automatic return housekeeping. The origin determines visibility, so a player name beginning with “Entered” is safe. Helpers cannot evict older captions from the classic history.

The default `hud_snapshot()` still includes helpers. The standalone `ModeRuntime::step` API preserves its historical `FeedMessage` output for unlocalized callers. Sessions use the separate event type. Both views retain unlocalized fallbacks, host-supplied `push_feed` text and the Open82 gameplay warning “L.A.R.S. Orbital Strike incoming!”

## Verification

All Rust commands ran inside `i82-builder:latest` on the disk-backed mirror `/var/tmp/i82-builder/work/w145a`, with read-only game data, the requested registry, target and sccache volumes, Rust 1.97.1 and Node v18.20.4. Isolated target subdirectories prevented stale artifacts from earlier waves. A checksum comparison verified the tested sim and audio sources against the working tree.

* `cargo fmt -p i82-sim -p i82-audio --check` passed.
* `cargo clippy -p i82-sim -p i82-audio --all-targets -- -D warnings` passed.
* `cargo test -p i82-sim` passed 496, failed 0, ignored 0.
* `cargo test -p i82-audio` passed 25, failed 0, ignored 0. The prior linear-fade expectations were updated to test the new curve and the same cooldown behavior. Added tests cover registrations, shared WAVs, handgun range, vertical distance, speech bypass and the exit cue.

The Wave 144 replay adapter was extended in a disposable source copy for `wave145_handgun` and `wave145_messages` immediately after the Wave 144 fixtures. The first exercises a real projectile. The second loads the archive, checks unused translations, a pedestrian fuse loss, a burn kill, helper history and the localized result. Native debug and release used ordered filters, one test thread and captured output. The two `wasm32-unknown-unknown` profiles used `cargo rustc` with the fixture exports and a fresh WebAssembly instance per fixture. Both ordered fixture lists were checked. The main list SHA-256 is `48c33d564b86e3599b5b780285d4591b7797384fc5b3718cd0c3d228eca165f7`, supplemental `96d5259f112acd81abe2e8def5c630b6d367a2e41dae541b3f09e10be7186080`.

All four main captures compare byte for byte. Removing only lines containing ` w145 ` reproduces Wave 144's main capture in every profile. Every supplemental capture also compares byte for byte to Wave 144.

| Capture | Fixtures | Rows | Bytes | SHA-256 in all four profiles |
|---|---:|---:|---:|---|
| Wave 145 main | 165 | 419 | 28,883 | `4ae8ebce32ff73cedfa6e6d9ba85e2a3d9897031dcf52d3b853bd8e827f50901` |
| Inherited main | 163 | 417 | 28,717 | `ae11cefb5f14e33fc4f3c90708a71ec6e75de914d4c62c46ea97189c119627ab` |
| New rows | 2 | 2 | 166 | `b42de395cedeef629a7fb4344a25af8ebe04ddbf882106b312c746de3c6079e6` |
| Inherited supplemental | 6 | 13 | 389 | `f810477a86d5af73225782f512d3a3f5c15e4cfb4fed8e75ce3b41b7a5cb35f1` |
