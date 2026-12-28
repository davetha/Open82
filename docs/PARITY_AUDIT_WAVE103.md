# Wave 103A simulation audit

The worst moving clearance in the seven-chord crush rose **from 475.486 to 519.707 mm**. Both fixed walls stayed clear. Kill Fest now ranks signed net kills, Hot Potato records uncredited losses, and multiplayer Scored kills leave cash unchanged. A ruined transmission targets idle when gripped and follows the free-rev branch when skidding or airborne.

The retail evidence is static disassembly of the supplied `.game-data/re/i82sim.unpacked.dll`, SHA-256 `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5`. All addresses are virtual. Execution results are from the port.

## The −582 mm rear wall

[Wave 102](PARITY_AUDIT_WAVE102.md) and [the regression](../crates/i82-sim/src/mission/wave78.rs) use the same stored 200 mm tip, 520 mm face, seven poses, two signs and independent f32 polyline. The 1,040 mm opening cannot fit two radii of 550 mm. The [solver](../crates/i82-sim/src/pedestrian.rs) minimizes a common deficit on the moving planes while treating the fixed constraints as hard.

**Cause.** At 2,048 m one spacing is 0.244141 mm. The fixed sample includes 1.8 spacings of detection margin and the original correction adds another spacing. Dividing both by the chord fraction amplifies that padding near the start. On negative chord 4 the first moving solution was (239.990, −29.663) mm in local X,Z. The padded corner tangent with normal (−0.017304, −0.999850) drove it to (239.990, −32.104). The rear plane then required Z ≥ −31.348. The two padded constraints intersect at X ≈ 195.649, so the final rounded X was 195.557. A sub-mm conflict thus displaced the walker by 44.434 mm. The low endpoint also bounds the start of chord 5. Chord 2 showed the same sequence with a steeper normal (−0.307785, −0.951456).

**Change.** When the moving planes alone need slack, try one fixed tangent with the detection margin removed before dividing by the sample fraction. Reserve half the cell diagonal for rounding at the free end. Accept only within half a radius and after [continuous certification](../crates/i82-sim/src/world.rs) of the rounded chord. For each nearby fixed triangle, both chord ends must lie at least a radius beyond all three vertices on a common horizontal axis. Candidate axes are edge normals and vertex differences. Linearity protects the whole chord. A nearby solid box declines certification. A failed trial restores the padded tangent within the existing eight passes. A single shallow wedge keeps its original solve and fallback.

Distances are mm. Moving values are lower bounds from 1,025 samples minus (walker travel + maximum endpoint travel) / 2,048. The two fixed columns give the minimum over both signs on the revised path, using endpoints, closest approach to the tip and the tip/face switch. Passes are negative/positive.

| Chord | − before | − after | − witness | + before | + after | + witness | Corner | Rear | Passes |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 550.413 | 550.413 | 550.413 | 550.429 | 550.429 | 550.429 | 550.455 | 581.665 | 1/1 |
| 2 | 504.965 | 519.863 | 519.814 | 507.719 | 519.707 | 519.691 | 550.031 | 551.270 | 2/2 |
| 3 | 505.008 | 519.785 | 519.829 | 507.763 | 519.762 | 519.746 | 550.143 | 550.293 | 2/2 |
| 4 | 475.529 | 519.785 | 519.829 | 519.818 | 519.825 | 519.772 | 550.025 | 550.171 | 2/2 |
| 5 | 475.486 | 519.775 | 519.831 | 519.780 | 519.780 | 519.770 | 550.659 | 550.171 | 2/2 |
| 6 | 519.785 | 519.760 | 519.792 | 519.765 | 519.765 | 519.731 | 550.659 | 550.171 | 3/2 |
| 7 | 550.529 | 550.312 | 599.706 | 550.522 | 550.522 | 599.805 | 550.659 | 550.171 | 3/2 |

Both paths now have a 519.6 mm crush/release guard and the same 550 mm open-wall guard. The solver takes the shorter adequate correction after release. It does not maximize clearance once feasible. The older −591 mm sweep, oblique crush, eight-pass exhaustion, oversized step, obstructed start and 16 crossing wedges passed. A rotated tip with two clear endpoints rejects a crossing chord, accepts a 10 mm offset, then rejects that slide with a blocking box.

## Multiplayer records and results

The constructor zeroes three words at +0x30..+0x38 (0x10041132..0x1004113f). Copy-out at 0x10041819..0x1004182f substitutes elapsed time in word one only for Kill Fest (0x1004183e..0x100418d5). The kill switch at 0x10042326 uses table 0x100428ee. Its seven direct callers are 0x10052723, 0x100528a1, 0x100679f3, 0x100680b1, 0x1009ab00, 0x1009dac1 and 0x100b2296. For example, 0x1009aae7..0x1009ab00 passes victim, return of 0x10082300 (validated +0x208 reference), zero and the carried object. The record predicate at 0x100411e0..0x10041230 gates local writes. [ModeRuntime](../crates/i82-sim/src/modes.rs) uses the port's existing local/authoritative event routing.

| Mode | Kill/event handler | Scoring selector at 0x10043eaa |
| --- | --- | --- |
| Scored | 0x1004232d | 0x10043e4d, signed truncated cash |
| Kill Fest | 0x1004232d | 0x10043e59, signed second word |
| Hot Potato | 0x100424a3 | 0x10043e83, first minus second wrapping at 32 bits |
| Capture the Trout | 0x10042672 | 0x10043e95, first word only |

**Kills.** 0x100421fb disables teams below two. Null or self adds one death and subtracts one kill (0x1004232d..0x10042361). A known attacker with a victim record gets −1 on the same team with teams enabled and +1 otherwise (0x10042414..0x1004243f). Victim death is separate at 0x1004247d..0x10042499. Distinct unresolved attackers do not trigger the null penalty. The vehicle-specific branch at 0x10042377..0x100423dd, where arguments two and three match, can notify without a kill increment. The port has no separate third actor argument. It requires a victim row and retains mission firing-team overrides. In the replay an environmental death, suicide, enemy and same-color kill left the first player with 2 gross kills and 0 points in FFA versus 1 gross kill and −2 points on a team. Neither reached the two-point goal.

**Scored.** The sole direct call to cash adder 0x100415c0 is 0x10042192. Multiplayer flag +0x198 jumps over it at 0x10042092. The other path consumes victim and distinct associated-object +0x200 values (0x10042099..0x100420c8, 0x1007eec0), negates a neutral value and zeroes a team match (0x100420cb..0x1004212a). The lower cash bound at 0x100415ec..0x10041610 is minus [0x1027046c], initialized to 10,000 at 0x100f00bd. This corrects Wave 23's zero-floor assumption. Multiplayer kills change counts only. Removed the armor-based salvage award, −2,500 penalty and unsupported award message.

The 12-byte setter 0x100417b0 accepts replacement records at 0x10043808, 0x10047908 and 0x10047a72. The separate setter at 0x10043200..0x1004325c excludes multiplayer. No independent multiplayer cash accrual source was established. A fresh Scored match therefore needs supplied cash for a cash goal. `ScoreRow::set_retail_cash` converts a supplied f32 at import using the low 32 bits of the x87 truncating i64 conversion at 0x1020edd0..0x1020edec. Existing integer snapshots stay integer. 1,599.875 stayed 1,599 through four kill events, −1.875 became −1, and 1,600.125 tied 1,600.875 with different kill counts.

**Hot Potato.** The third-argument recipient at 0x10042c58..0x10042cb2 gains one carry via 0x100416f0. A null/self death with no fourth argument adds one loss at 0x100424ae..0x100424e0. A distinct ordinary attacker changes neither wins nor losses. With the object present, 0x10042550..0x100425f4 adds a loss to the victim via 0x100416b0 and a win via 0x10041670 to other eligible records with a live actor (bit 0x20000000 clear). The port uses living occupied vehicles as its proxy. Expiry occurs after ordinary death processing. The four replay balances after transfer, two uncredited losses for player 3, a wreck and detonation were +1, −1, −1 and 0.

**Trout.** 0x100426bd..0x10042717 subtracts a save for a friendly carrier or a kill otherwise. An enemy carrying the attacker's trout gives a save instead of a kill. Uncredited carrier and non-carrier losses use 0x10042814 and 0x100428ca. A catch uses 0x10042a16 → 0x10041730. The replay's net saves were −1, 0, −1. Existing unsigned row fields and packet layouts remain intact. The Serde-defaulted `ModeRuntime.penalties` map retains negative kill/save balances in Scored and CTT for `net_kills_and_saves`. Old snapshots default to empty. A wire-only restore cannot reconstruct negative auxiliary balances. External ModeRuntime literals need the new field.

### Selection order

0x10043ef0..0x1004408d aggregates display records, including f32 cash. 0x10044110..0x10044210 counts connected and detached team members. The separate selector initializes signed best to −2,147,483,647, sums to zero and individual maxima to the same signed sentinel (0x10044236..0x100442ee). Its non-team scan skips detached records at 0x100443ad..0x100443c5. The port scans current score rows.

* Timeout uses each running team sum and retains the first strictly highest individual for that team (0x10044436..0x10044477). It skips lower totals, ties on equal totals across different teams or individuals and clears the tie on a new high or a repeat by the same team (0x100444c3..0x10044542).
* Ordinary condition uses the same sum and representative (0x10044580..0x100445bb). Every total ≥ limit qualifies, even below the previous best. Each qualifier replaces the winner and sets the tie bit according to the previous winner's identity (0x100445c3..0x10044642). 0x10044647..0x100446f4 belongs to Race. 0x10044760..0x100447b7 formats team, player ID and name.

| Input in record order | Previous selection | Revised selection |
| --- | --- | --- |
| FFA 3, 2 with goal 2 | First by gross kills | Draw |
| FFA −3, −2, −2, −4 at timeout | Single player by kills/order | Draw |
| Blue 1, Red 2, Blue 1, Red 0 with goal 2 | First team at goal | Draw |
| Blue 3, Red 2, Blue −3, Red 0 at timeout | Individual maximum | Blue on running high 3, despite final total 0 |
| Two equal Blue contributions reaching goal | Team only | Blue with first contributor as representative |

## Transmission under load

0x1007cbbc masks flags with 6. With grip, 0x1007cdb3..0x1007ce11 looks up TRANSMIS (0x1026c7c4). 0x1007ce30..0x1007ce6f caps indices to 3, 2 and 1 at health 2, 1 and 0 respectively. Index 1 is neutral. 0x1007ce8d..0x1007ce9a loads 0x44834000 (1,050 rpm). With skid or all-air, 0x1007cdc7 jumps to 0x1007ceb7, bypassing the cap and gear-change latch at 0x1007ce7d. Reverse keeps index 0. Forward calls the ordinary selector at 0x1007ded0. Throttle below 0.002 targets idle. Otherwise the gain is 3,950 below 550 wheel rpm or 5,450 at and above it (0x1007cefa..0x1007cf46, constants 0x1022dd50..0x1022dd60). Smoothing uses 4 × dt at 0x1007cf49..0x1007cfb8.

[One tick](../crates/i82-sim/src/mission/wave78.rs) from first gear and idle at full pedal, zero transmission health, dt = 1/80 s. Before values follow the old [vehicle](../crates/i82-sim/src/vehicle.rs) branches. After values are replayed.

| State | Gear before → after | RPM before → after | Grind after |
| --- | --- | --- | --- |
| Gripped, stationary | 0 → 0 | 1247.5 → 1050 | Yes |
| Skidding or airborne, stationary | 0 → 1 | 1247.5 → 1247.5 | No |
| Airborne reverse, −40 m/s | −1 → −1 | 1247.5 → 1322.5 | No |

The first full run exposed [Wave 64](../crates/i82-sim/src/mission/wave64.rs) starting its cap test just after boarding with no grip. It observed fourth instead of second at damage 0.375. The fixture now explicitly checks both paths at all five original damage boundaries, including unchanged drivable checks. The older synthetic limit fixtures now seed signed points, wins and catches alongside the displayed counts.

## Verification

Rust 1.97.1, `i82-builder:latest`, 48 CPUs on dave@192.168.1.252. Edition 2024 rustfmt and all-target Clippy with warnings denied passed. All 11 focused controls passed. The final full suite passed **276 tests, 0 failed, 0 ignored** in 400.40 s with 24 test threads. The doc-test target had zero cases. A legacy JSON ModeRuntime with no penalties loaded an empty map and two nonempty balances survived round-trip. The seven Rust file hashes matched locally, in the test workspace and in the frozen replay source.

Native test and release profiles ran 19 cases each, including the native-only chord certificate. The other 18 cases ran as WASM with the Wave 100 memory overlay. Four capture tests produced 200 files in 7,783,370 bytes, SHA-256 `a7f51b508c544553fdc47fd966901a06695a515cf4c97986b7aeb0f5c8fd32d2`. The disposable test-only WASM build emitted 172 warnings and produced 9,612,178 bytes, SHA-256 `f5c6a78ea5febf11f73d1c24e61519b9d20196d60f77661ae7192395e8061033`.

**18/18 byte comparisons passed.** For each stream, native test output matched a separately built native release, Node 18.20.4 WASM and headless Chromium 156.0.8078.159 WASM, in emitted order. The complete JS logs also matched at 220,142 lines, 57,254,241 bytes, SHA-256 `bfc9cc349c116da3a925819020252d867330faa628b0c7a41cff716dbbb2f842`. Both native profiles used the same builder toolchain.

| Stream | Rows | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| TRACE | 109,998 | 39,572,812 | `ea343c34e04fab3513cfed54ef9db26b014a1b4ee03ff9707b75394ababb63b4` |
| PAIR | 109,998 | 17,669,976 | `2c534a72c3b121c7f5c3fa243b0c3752d8d900fcb7c273c8654d802109d5cf8c` |
| MISSION | 58 | 3,684 | `80a1db56683d387347fa2e7761c889ce7caf95478920788ea5ede3659d08a29c` |
| PAIR\|MISSION | 110,056 | 17,673,660 | `d2b29a1b305c6dc2ca1070a7b9de7ac4c57bff3724b93ab313d66327ad4050de` |
| driver | 1 | 167 | `9449eb0aae4e007c719c4a967bf58ecf26f1fecb60921e533b3cedf94b1b5d74` |
| DAMAGE | 43 | 1,427 | `616869b6ea6018714cc7f2190b89058230cc8890a07df7f2fa58c0efbe69f7e8` |

Removing the 26 new MISSION rows and four DAMAGE rows yields Wave 102's respective hashes. The long geometry sweeps ran natively.

## Reproduction

Use Bash at the workspace root with a fresh remote directory. This reuses the [Wave 100 capture and comparison block](PARITY_AUDIT_WAVE100.md) with two native profiles and both JS engines inside the required builder image.

```bash
set -eo pipefail
dll=.game-data/re/i82sim.unpacked.dll
sha256sum "$dll"
for span in 10040fa0-10041231 10041500-100418e0 10042070-100428ee \
  10042910-10042d07 10043200-10043265 100437b4-1004381c \
  10043e00-10043eaa 10043ed0-100440f5 10044110-10044810 \
  100478fe-10047919 10047a68-10047a77 1007cbb0-1007d1db \
  1007d450-1007d483 1007ded0-1007df4b 1007eec0-1007ef05 \
  10082300-1008239f 1009aad5-1009ab05 1020edd0-1020edf7; do
  objdump -d -Mintel --no-show-raw-insn --start-address=0x${span%-*} \
    --stop-address=0x${span#*-} "$dll"
done
objdump -d -Mintel --no-show-raw-insn "$dll" | grep -E \
 '0x1027046c|call +0x100(41500|41570|415c0|41670|416b0|416f0|41730|41770|417b0|42070|421a0|42910)'
python3 - <<'PY'
import struct
b=open('.game-data/re/i82sim.unpacked.dll','rb').read()
for p in (0x428ee,0x42d07,0x43eaa,0x440f5):
 print(hex(p),[hex(x) for x in struct.unpack_from('<6I',b,p)])
print(struct.unpack_from('<6f',b,0x22dd50))
PY

server=dave@192.168.1.252
dest=/tmp/i82-codex-work/w103a
wave103_container() {
  ssh -F /dev/null "$server" "docker run -i --rm --cpus=48 -w /work/w103a \
    -v $dest:/work/w103a -v /tmp/i82-codex-target:/tmp/i82-codex-target \
    -v /tmp/i82-build/.game-data:/work/.game-data:ro \
    -v /tmp/i82-cargo-cache:/usr/local/cargo/registry \
    -v /tmp/i82-sccache:/root/.cache/sccache \
    -e CARGO_TARGET_DIR=/tmp/i82-codex-target/w103a -e RUSTC_WRAPPER=sccache \
    i82-builder:latest bash -e"
}
ssh -F /dev/null "$server" "mkdir $dest"
rsync -a Cargo.toml Cargo.lock crates "$server:$dest/"
wave103_container <<'BUILD'
ln -s ../.game-data .game-data
rustup component add rustfmt
rustfmt --edition 2024 --check crates/i82-sim/src/{lib,modes,vehicle,world,pedestrian,mission/wave{64,78}}.rs
cargo clippy -p i82-sim --locked --all-targets -- -D warnings
cargo test -p i82-sim --locked -- --test-threads=24
cargo test -p i82-sim --locked -- wave103_ wave64_on_foot_starts wave102_tight wave101_dual \
 wave101_swept wave102_moving wave100_crush --test-threads=1 --nocapture > focus.log
grep -E 'tight |dual 200 |wedge |MISSION |DAMAGE |test result' focus.log
BUILD
{
 echo "wave103_container <<'BUILD'"
 sed -n '/^export I82_TRACE_DRIVE=1 I82_TRACE_POST=1$/,$p' docs/PARITY_AUDIT_WAVE100.md | sed '/^\x60\x60\x60/,$d' | sed \
 -e 's/w100a/w103a/g' -e 's/wave100_container/wave103_container/g' \
 -e 's/wave100_result --nocapture/wave100_result wave101_restored wave102_match wave102_retail wave103_ --nocapture/g' \
 -e "s/'wave100_result'))/'wave100_result','wave101_restored','wave102_match','wave102_retail','wave103_'))/" \
 -e 's/cases.length!==11/cases.length!==18/' -e 's|cp /usr/bin/sccache .|rustc -V|' \
 -e 's/wave103_container rust:1.97-slim-bookworm/wave103_container/' \
 -e 's/slim-fresh/release/g' -e '/> release.log/s/cargo test/cargo test --release/' \
 -e 's/w103a-slim/w103a-final-release/' -e 's/wave103_container i82-builder:latest/wave103_container/' \
 -e 's/wave103_container --network=none design-harvester:chrome/wave103_container/' \
 -e '/^cat > replay.js/i apt-get update > apt.log 2>\&1 \&\& apt-get install -y --no-install-recommends nodejs chromium >>apt.log 2>\&1' \
 -e 's/google-chrome/chromium/g'
} | (export -f wave103_container; export server dest; bash -e)
wave103_container <<'BUILD'
cd /work
rm -rf /tmp/i82-codex-target/w103a{,-replay,-final-release}
find /work/w103a -mindepth 1 -delete
BUILD
ssh -F /dev/null "$server" "rmdir $dest"
```
