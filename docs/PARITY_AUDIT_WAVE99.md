# Wave 99A simulation audit

The four 10,240-cycle runs cleared the finite roof by at least **499.010 µm**. Car 8 still drifted **2.412 m** in the worst run. A moving opening beside a static stop exposed a 1.198 mm penetration. The fix preserves 550.528 mm in that case. Retail mine detection uses the vehicle origin, and the fire and mine damage reductions depend on script control.

## Compression and clearance

[The Wave 99 test](../crates/i82-sim/src/mission/wave82.rs#L248) replays the two [Wave 98](PARITY_AUDIT_WAVE98.md#compression-trajectories) outliers at 27.7:1 and 0.25 mm slack. Banked starts forward with seed 90 at (2057.5938, 12, 2024). Pitched starts reversed with seed 305419896 at (2057.5938, 12, 2048.2705). The mirrors swap X and Z placements and row headings throughout the eight-frame sequence, retaining the local tilts, random indices and traversal order. Each run carries all eight offsets. The compression solver is unchanged.

The four runs add 40,960 compressions, 2,703,360 unordered pair probes and 368,640 independent f64 adjacent separating-axis checks. All passed, including repeat solves, immovable ends and floor checks. Motion below is car 8 in mm from the first settled state. Gap and roof minima span the row.

| Run | Net at 5,120 | Steering at 10,240 | Grid | Input | Net | Peak | Gap (µm) | Covered roof (µm) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Banked | 1440.833 | 1723.990 | 691.426 | −3.791 | 2411.625 | 2419.458 | 0.078770 | 499.010 |
| Banked mirror | 1334.893 | 1714.514 | 668.994 | −7.728 | 2375.781 | 2383.728 | 0.056215 | 499.129 |
| Pitched | −539.707 | −311.205 | −203.572 | 10.469 | −504.308 | 1166.585 | 0.057907 | 499.010 |
| Pitched mirror | −315.112 | −292.417 | −35.990 | −20.441 | −348.848 | 950.003 | 0.061963 | 499.010 |

Each grid bin sums one component of (stored motion − requested pair translation) times the corresponding transverse-axis component, grouped by the sign **after** projection. The four bins reconstruct signed grid error within 1e−12 m each cycle. Large opposing contributions cancel, especially on the pitched mirror.

| Run | X positive (mm) | X negative | Z positive | Z negative |
| --- | ---: | ---: | ---: | ---: |
| Banked | 2273.174 | −2622.024 | 2859.445 | −1819.169 |
| Banked mirror | 2291.695 | −2703.094 | 2863.154 | −1782.761 |
| Pitched | 2217.474 | −2643.374 | 2631.476 | −2409.148 |
| Pitched mirror | 1544.186 | −2848.635 | 2943.773 | −1675.315 |

**Roof qualification.** The earlier infinite-plane guard stays above 490 µm through 5,120. At 10,240 that extrapolation measures **468.731 / 469.089 µm** for the two banked runs. The limiting corners extend beyond the [panel](../crates/i82-sim/src/mission/wave79.rs#L23). The [additional oracle](../crates/i82-sim/src/mission/wave82.rs#L329) checks all covered top corners and every roof-edge crossing at local Z = ±4 m, verifying X stays within [−2, 24]. The plane is affine, so those vertices suffice. Every corner must still clear the infinite plane at every solve. The finite surface must retain 490 µm throughout. No roof or vehicle geometry changed.

All previous ratios and 128/640/1,280/2,560/5,120 limits remain. The additional endpoint doubles the previous test budgets to 460/820 mm input peak/path and 3,100/98,000 mm solver and combined peak/path. Observed maxima across the four rows were 329.480/725.411, 2,423.232/97,469.452 and 2,419.458/97,469.110 mm respectively. These are regression limits, with no claim of convergence.

## Moving opening, split edges and crush

[Two three-tick rolls](../crates/i82-sim/src/mission/wave78.rs#L2454) start at (2048, 12, 2048). Both 4 m jambs translate each tick. Each replacement mesh splits its edge at a new local Z (−0.25, +0.125, −0.125 m). The supplied start for the new vertex lies on the old segment. The fixed stop is the diagonal X + Z = 0.8 m in local coordinates before storage rounding. All closest points lie inside their segments, so signed distances are affine along each stored chord. The minimum over both handoffs was **550.528204 mm**.

| Final opening | Earlier solver (mm) | Corrected solver (mm) |
| --- | ---: | ---: |
| Nominal 1.20 m, minimum stop clearance | 548.801869 | 550.528204 |
| Stored 1.040161 m, left / right clearance at crush | 489.624023 / 550.537109 | 519.897461 / 520.263672 |

A moving correction could undo static resolution. [Pedestrian separation](../crates/i82-sim/src/pedestrian.rs#L972) now rechecks the stored candidate against [fixed geometry](../crates/i82-sim/src/world.rs#L1536), adds a violated tangent and solves the planes together. When the leaves cannot fit a 1.10 m diameter, it bisects the permitted deficit on moving constraints to one f32 spacing. Static constraints remain hard. The worse side was 0.183105 mm below the mathematical optimum of 520.080566 mm, within a 0.244141 mm spacing. Both cases kept the stop clear.

A separate sensitivity run in a disposable copy swept the feasible stop intercept from 0.800 to 0.950 m in 1 mm steps. With the prior single projection and static fallback, **11 of 151** runs failed clearance. The corrected solver had **0 of 151** failures, with minima of 550.292969 mm at handoff and 550.355571 mm at the stop. The permanent test keeps the worst earlier intercept and a crushed counterpart.

This is a numerical correction for explicitly supplied wall sweeps. It uses the existing wall iteration and radius limits. The fallback still returns the initial static resolution if it exhausts the cap or cannot find a bounded correction. Arbitrary crushes and curved static contacts have no general clearance guarantee. Ordinary sampled mission gates are unchanged.

## Retail sensor and damage evidence

All addresses are virtual addresses in the supplied i82sim.unpacked.dll, SHA-256 `c7a8aa1d3fa9a3b95ac1c67a9fd2456133b467bb8e83726eb071ab469957fea5`. This is static disassembly. I did not run the retail executable.

**Mine sensor.** 0x101b6ae9 pushes 3.0 and 0x101b6afb calls 0x101b7430 with mine +0x40. The sensor holds mask 0x40 at +0x164, radius at +0x168, XYZ at +0x40..48, mine pointer at +0x16c and vtable 0x102343c8. VHCL passes 0x4c to 0x10180290 at 0x100616b3..bc. The query takes the world transform translation (+0x10c + 0x24) at 0x1018031b..38, checks the mask and passes **zero extra radius** at 0x101803dd. The nonzero expansion branch in 0x101801e0 is bypassed. The three squared deltas at 0x10180233..6f and x87 test at 0x10180274..79 accept d² ≤ 9. Slot +0x90 at 0x10180406 points to 0x101b7590, which checks liveness, rejects the laying actor at 0x101b75d0 and requires VHCL before 0x101b75f9.

The [sensor](../crates/i82-sim/src/weapons.rs#L1712) dropped the extra chassis radius. In the [sensor regression](../crates/i82-sim/src/mission/wave78.rs#L2399), all three axial 3 m contacts and (1, 2, 2) detonate once and deal 7,308 before difficulty. (3, 0.125, 0), (2, 2, 2) and (3.125, 0, 0) stay armed. The 18.75 m splash radius and strict negative fuse remain independent.

**ACTR controller byte.** The constructor 0x10025cb0 clears +0x138 at 0x10025fb4. The object is installed at ACTR+0x2dc by 0x10049239 / 0x1004992d. The [mission dispatcher](../crates/i82-sim/src/mission.rs#L1455) follows the token records at 0x10240748 and jump table at 0x1000dffa. Direct writes establish a script-control flag. Both an ordered AI and a camera-controlled USER can have it. Ordinary local players, peers and unordered bots start clear.

| Path | Byte writes |
| --- | --- |
| attack, sit, hide, guard | 0x1000a2d6, 0x1000a47d, 0x1000a4d6, 0x1000a52f set |
| goto, exactPath, exactPathTarget, evade, race | 0x1000a6a3, 0x1000a76b, 0x1000a833, 0x1000a928, 0x1000ab0c set |
| follow, pathToTarget | 0x1000d2f5, 0x1000d9c8 set |
| pushCam, popCam | 0x100107d7 sets and 0x1001080a clears the current actor via 0x102edd1c, assigned at 0x100d8612 |
| Successful mission dismount | 0x100be937 checks the VM at +0x2e4, 0x100be95f clears the vacated chassis. The VM is installed at 0x100d6861 and ticked at 0x100d91a4. |

Team +0x194 and multiplayer settings +0x198 enter a separate difficulty check at 0x10079219..77. Controller serialization reads the byte at 0x10027461 and restores through 0x100276d0. A global +0x40 transition also clears it at 0x10026cd4. This audit covers live mission control. It does not infer a new save format or emulate an unverified end-state transition.

[Burn ticks](../crates/i82-sim/src/lib.rs#L3082) now retain the first source across a duration refresh (0x100796cb) and read controller state each step. Flagged self hits get ×0.2 at 0x10078fdc, distinct flagged actors ×0.4 at 0x1007908f, all others ×1. At 80 Hz these yield 2.25, 4.5 and 11.25. [Toggling the source](../crates/i82-sim/src/mission/wave78.rs#L2576) during a refreshed burn produced 4.5 → 11.25 → 4.5. Mine blast tests at 0x10079af9 and 0x10079e1e select ×0.4 at 0x10079e39 only when both are set. Center hits on vehicle and pedestrian gave 7,500 or 3,000. [Eight Cutting Laser hits](../crates/i82-sim/src/mission/wave78.rs#L2220) gave 480, then twelve idle steps gave zero further damage. Laser consumer changes are outside Wave 99A.

## Verification

All Rust work ran in Docker on dave@192.168.1.252. The eight edited Rust files matched the local checkout by SHA-256. Rustfmt and Clippy with warnings denied passed. The focused Wave 99 run passed 4/4 in 7.89 s. The final full suite passed **258 tests, 0 failed, 0 ignored** in 387.07 s.

Both x86-64 images used rustc 1.97.1. The slim build used a separate target directory. Each native replay passed 9/9 tests. Node 22.14.0 and headless Chrome 159.0.8154.107 ran the same module offline in design-harvester:chrome. Their raw logs matched over 220,090 lines and 57,251,754 bytes. All 18 byte comparisons against the native builder passed. The first five streams retain the Wave 98 hashes. DAMAGE records f32 bit patterns and counts from the simulation.

| Stream | Rows | Bytes | SHA-256 |
| --- | ---: | ---: | --- |
| TRACE | 109,998 | 39,572,812 | `ea343c34e04fab3513cfed54ef9db26b014a1b4ee03ff9707b75394ababb63b4` |
| PAIR | 109,998 | 17,669,976 | `2c534a72c3b121c7f5c3fa243b0c3752d8d900fcb7c273c8654d802109d5cf8c` |
| MISSION | 21 | 1,783 | `1c1b2a96afbde4e85ac9a0c1d0318b321dff2133c14af1b308d887ef684af0aa` |
| PAIR\|MISSION | 110,019 | 17,671,759 | `f197bbb31ca8fd9a9447b269ec0b4e53ce8f4a88c61073fccb1493edc88dc058` |
| driver | 1 | 167 | `9449eb0aae4e007c719c4a967bf58ecf26f1fecb60921e533b3cedf94b1b5d74` |
| DAMAGE | 28 | 841 | `20609103ad31512f016cf6133d27f89abb2759e22e218e5b68d81d718edfcce9` |

The 200-file replay bundle measured 7,783,370 bytes (`a7f51b508c544553fdc47fd966901a06695a515cf4c97986b7aeb0f5c8fd32d2`). The WASM measured 9,487,387 bytes (`d32869f273bcb0f8d7e3b3d1b567cebfbaa4751b11efbb36c7be0e9e10fcee82`). The disposable export build emits unused-item warnings. No manifest or lockfile changes are needed.

## Wave 100 priorities

1. Isolate why banked car 8 keeps accumulating positive steering and grid error. Recheck the 10,240-cycle cases against a wider physical roof and retain both clearance metrics.
2. Combine the translating jambs with rotation, a rounded static corner and several crushed ticks followed by release. Check intermediate static distances and the iteration cap.
3. Trace controller state across save/restore and end-of-mission transitions. Compare source identity after driver swaps with live retail captures. Repeat DAMAGE on physical ARM64 when available.

## Reproduction

Run the following Bash blocks in order from the workspace root. The first block uses local disassembly and a fresh remote directory. Use a dedicated slim target and remove the disposable workspaces and generated WASM after comparison. All compilation and test execution run inside remote containers.

```bash
set -e
dll=.game-data/re/i82sim.unpacked.dll
sha256sum "$dll"
objdump -d -Mintel --no-show-raw-insn "$dll" |
  grep -E 'BYTE PTR \[e..\+0x138\]|call +0x10180(1e0|290)'
for span in 101b6ae2-101b6b00 101b7430-101b7600 101801e0-10180416 \
            10078f66-100790a0 10079acb-10079b2e 10079dd3-10079e77 \
            100107b0-10010821 100be8f1-100be966; do
  objdump -d -Mintel --no-show-raw-insn --start-address=0x${span%-*} \
    --stop-address=0x${span#*-} "$dll"
done
objdump -s --start-address=0x10234458 --stop-address=0x1023445c "$dll"
python3 - <<'PY'
import struct
d=open('.game-data/re/i82sim.unpacked.dll','rb').read()
for a in range(0x240748,0x240db4,12):
    p,i,_=struct.unpack_from('<III',d,a)
    if i in [0x5e,0x5f] or 0x2a<=i<=0x35:
        print(hex(i),d[p-0x10000000:].split(b'\0')[0],hex(struct.unpack_from('<I',d,0xdffa+4*i)[0]))
PY

server=dave@192.168.1.252
ssh "$server" 'mkdir /tmp/i82-codex-work/w99a'
rsync -a Cargo.toml Cargo.lock crates "$server:/tmp/i82-codex-work/w99a/"
wave99_container() {
  ssh "$server" "docker run -i --rm -w /work/w99a \
    -v /tmp/i82-codex-work:/work -v /tmp/i82-codex-target:/tmp/i82-codex-target \
    -v /tmp/i82-build/.game-data:/work/.game-data:ro \
    -v /tmp/i82-cargo-cache:/usr/local/cargo/registry \
    -v /tmp/i82-sccache:/root/.cache/sccache \
    -e CARGO_TARGET_DIR=/tmp/i82-codex-target -e RUSTC_WRAPPER=sccache \
    $* bash -e"
}
wave99_container i82-builder:latest <<'BUILD'
ln -s ../.game-data .game-data
rustup component add rustfmt
rustfmt --edition 2024 --check crates/i82-sim/src/{lib,mission,vehicle,weapons,pedestrian,world,mission/wave{78,82}}.rs
cargo clippy -p i82-sim --locked --all-targets -- -D warnings
cargo test -p i82-sim --locked -- --test-threads=16
cargo test -p i82-sim --locked --lib -- wave99_ --nocapture --test-threads=1 > focused.log
grep -E 'grid8 .* 10240 |trajectory .* 8 10240 |angled 10240|split (false|true)' focused.log
BUILD
```

<details>
<summary>Rebuild the nine replay cases and repeat all 18 comparisons</summary>

The capture wrapper records successful reads from the native loader. The checks compare rows in emission order, excluding the native test runner’s timing and progress messages. Only the temporary replay copy receives the in-memory loader, print hook and test exports. Unused HTTP bindings throw if invoked. The Chrome container has no network. Preserve emission order when extracting PAIR and MISSION together.

```bash
wave99_container i82-builder:latest <<'BUILD'
export I82_TRACE_DRIVE=1 I82_TRACE_POST=1
cargo test --locked -p i82-sim --lib -- wave72_t09 wave72_t11 wave73_t09 wave74_t09 wave97_driver wave98_fire wave98_patch wave99_controller wave99_mine --nocapture --test-threads=1 > builder.log
cp /usr/bin/sccache .
mkdir replay
cp -a crates Cargo.* replay/
cd replay
ln -s ../../.game-data .game-data
python3 - <<'PY'
from pathlib import Path
p=Path("crates/i82-sim/src/lib.rs")
s=p.read_text().replace('        let vfs = LocalDirProvider::open(&dir).unwrap();\n        let msa_name = format!("{level}.msa");', r'''
        struct Capture(LocalDirProvider);
        impl VfsProvider for Capture {
            fn read_bytes(&self, name:&str)->i82_vfs::VfsResult<Vec<u8>>{
                use std::io::Write;
                let data=self.0.read_bytes(name)?;
                let mut f=std::fs::OpenOptions::new().create(true).append(true).open("/work/w99a/raw").unwrap();
                let name=name.replace('\\',"/").to_lowercase();
                f.write_all(&(name.len() as u32).to_le_bytes()).unwrap();
                f.write_all(&(data.len() as u32).to_le_bytes()).unwrap();
                f.write_all(name.as_bytes()).unwrap();
                f.write_all(&data).unwrap();
                Ok(data)
            }
            fn exists(&self,n:&str)->bool{self.0.exists(n)}
            fn list_files(&self)->Vec<String>{self.0.list_files()}
            fn list_by_ext(&self,e:&str)->Vec<String>{self.0.list_by_ext(e)}
            fn entry_info(&self,n:&str)->Option<i82_vfs::VfsEntryInfo>{self.0.entry_info(n)}
        }
        let vfs=Capture(LocalDirProvider::open(&dir).unwrap());
        let msa_name = format!("{level}.msa");''',1)
assert 'struct Capture' in s
p.write_text(s)
PY
cargo test --locked -p i82-sim --lib -- wave72_t09 wave72_t11 wave73_t09 wave74_t09 --test-threads=1 > ../capture.log
cd ..
python3 - <<'PY'
import struct
d={}
with open('raw','rb') as f:
 while h:=f.read(8):
  n,k=struct.unpack('<II',h)
  name=f.read(n)
  d[name]=f.read(k)
with open('bundle','wb') as f:
 for name,b in sorted(d.items()):f.write(struct.pack('<II',len(name),len(b))+name+b)
print(len(d))
PY
wc -c bundle; sha256sum bundle
tail -3 capture.log
cp -a crates/i82-sim/src/. replay/crates/i82-sim/src/
cd replay
python3 - <<'PY'
from pathlib import Path
import re
root=Path('crates/i82-sim/src')
p=root/'lib.rs'
s=p.read_text()
a=s.index('        let dir = Path::new',s.index('pub(super) fn load_test_session_mode'))
b=s.index('        let msa_name =',a)
s=s[:a]+'''
        let vfs=i82_vfs::MemoryOverlayProvider::new();
        let mut data=include_bytes!("/work/w99a/bundle").as_slice();
        while !data.is_empty(){
            let n=u32::from_le_bytes(data[..4].try_into().unwrap()) as usize;
            let k=u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
            vfs.insert(std::str::from_utf8(&data[8..8+n]).unwrap(),data[8+n..8+n+k].to_vec());
            data=&data[8+n+k..];
        }
''' +s[b:]
p.write_text(s)
for wave in [72,73,74,75,78]:
 p=root/f'mission/wave{wave}.rs'
 s=p.read_text()
 s=re.sub(r'std::env::var_os\("I82_TRACE_(DRIVE|POST)"\).is_some\(\)','true',s)
 s='''macro_rules! println {
    ($($t:tt)*) => {{
        let msg=format!($($t)*);
        #[link(wasm_import_module="env")] unsafe extern "C" { fn emit(p:*const u8,n:usize); }
        unsafe { emit(msg.as_ptr(),msg.len()) }
    }};
}
'''+s
 for name in re.findall(r'#\[test\]\s+fn (\w+)\(',s):
  if name.startswith(('wave72_t09','wave72_t11','wave73_t09','wave74_t09','wave97_driver','wave98_fire','wave98_patch','wave99_mine','wave99_controller')):
   s=re.sub(r'#\[test\]\s+fn '+name+r'\(', '#[unsafe(no_mangle)]\npub extern "C" fn '+name+'(',s)
   print(name)
 p.write_text(s)
PY
cargo rustc --locked --release --lib -p i82-sim --target wasm32-unknown-unknown --crate-type cdylib -- --cfg test >../wasm.build 2>&1 || { grep -E '^error|rust-lld: error:' ../wasm.build | cut -c1-220 | head -12; exit 1; }
cp /tmp/i82-codex-target/wasm32-unknown-unknown/release/i82_sim.wasm ../sim.wasm
wc -c ../sim.wasm; sha256sum ../sim.wasm
BUILD
wave99_container rust:1.97-slim-bookworm <<'BUILD'
export PATH=$PWD:$PATH CARGO_TARGET_DIR=/tmp/i82-codex-target/w99a-slim
export I82_TRACE_DRIVE=1 I82_TRACE_POST=1
cargo test --locked -p i82-sim --lib -- wave72_t09 wave72_t11 wave73_t09 wave74_t09 wave97_driver wave98_fire wave98_patch wave99_controller wave99_mine --nocapture --test-threads=1 > slim-fresh.log
BUILD
wave99_container --network=none design-harvester:chrome <<'BUILD'
cat > replay.js <<'JS'
async function replay(bytes) {
  const wasm=await WebAssembly.compile(bytes), decoder=new TextDecoder(), rows=[];
  const cases=WebAssembly.Module.exports(wasm).map(e=>e.name).filter(n=>n.startsWith('wave')).sort();
  if(cases.length!==9)throw Error('missing tests');
  for(const name of cases) {
    const imports={};
    for(const i of WebAssembly.Module.imports(wasm)) {
      (imports[i.module]??={})[i.name]=()=>{throw Error(i.name)};
    }
    imports.env.emit=(p,n)=>rows.push(decoder.decode(new Uint8Array(instance.exports.memory.buffer,p,n)));
    const instance=await WebAssembly.instantiate(wasm,imports);
    instance.exports[name]();
  }
  return rows.join('\n')+'\n';
}
if(typeof document==='undefined')replay(require("fs").readFileSync("sim.wasm")).then(s=>process.stdout.write(s));
JS
python3 - <<'PY'
import base64
b=base64.b64encode(open('sim.wasm','rb').read()).decode()
open('run.html','w').write('<!DOCTYPE html><body><script>'+open('replay.js').read()+'replay(Uint8Array.from(atob("'+b+'"),c=>c.charCodeAt(0))).then(t=>document.body.textContent=t).catch(e=>document.body.textContent=e.stack);</script></body>')
PY
node replay.js > node.log &
n=$!
google-chrome --headless --disable-gpu --disable-dev-shm-usage --no-sandbox --no-first-run --disable-background-networking --user-data-dir=/tmp/isolated --virtual-time-budget=120000 --dump-dom file:///work/w99a/run.html > chrome.html 2> chrome.err
wait "$n"
python3 - <<'PY'
from html import unescape
s=open('chrome.html').read().split('<body>',1)[1].rsplit('</body>',1)[0]
open('chrome.log','w').write(unescape(s))
PY
wc -lc node.log chrome.log
cmp node.log chrome.log
BUILD
wave99_container i82-builder:latest <<'BUILD'
set -eo pipefail
export LC_ALL=C
cmp node.log chrome.log
for stream in TRACE PAIR MISSION 'PAIR|MISSION' driver DAMAGE; do
    grep -oE "($stream) .*" builder.log > reference
    printf '%s ' "$stream"
    wc -lc < reference
    sha256sum reference
    for target in slim-fresh node chrome; do
        grep -oE "($stream) .*" "$target.log" > actual
        cmp reference actual
    done
done
BUILD
```

</details>
