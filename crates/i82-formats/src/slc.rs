//! Retail Interstate '82 compiled mission FSM bytecode (`.slc`) and objective text (`.obx`) parsers.
//!
//! Binary `.slc` layout verified against `i82sim.unpacked.dll` (`0x10007660..0x100083bb` loader,
//! `0x1000e290..0x1000e873` 14-opcode VM loop, `0x1000a27b` builtin command dispatcher) and
//! byte-exact across all 21 shipped `.slc` files in `i82.zfs`:
//! 1. `u32` command count + `count * [u8; 40]` null-padded ASCII command names (`0..0x88`)
//! 2. `u32` actor/object count + `count * [u8; 48]` null-padded ASCII script object names
//! 3. `u32` string count + `count * [u8; 40]` null-padded ASCII VO/resource strings
//! 4. `u32` path count + `count * ([u8; 40] name, u32 pt_count, pt_count * [f32; 3])`
//! 5. `u32` thread count + `count * (u32 initial_pc, u32 param_count, [i32; 40] initial_slots)`
//! 6. `u32` global count + `count * i32` initial global values
//! 7. `u32` instruction count + `count * (i32 opcode, i32 arg)`

use crate::error::{FormatError, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlcInstruction {
    pub opcode: i32,
    pub arg: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlcOpcode {
    PushConst = 1,
    PushLocalAddr = 2,
    PushLocalVal = 3,
    ArgAddr = 4,
    ArgVal = 5,
    AllocLocals = 6,
    FreeLocals = 7,
    Jump = 8,
    JumpIfFalse = 9,
    YieldJump = 10,
    Call = 11,
    Return = 12,
    CallBuiltin = 13,
    NotCond = 14,
}

impl SlcOpcode {
    pub fn from_raw(raw: i32) -> Option<Self> {
        match raw {
            1 => Some(Self::PushConst),
            2 => Some(Self::PushLocalAddr),
            3 => Some(Self::PushLocalVal),
            4 => Some(Self::ArgAddr),
            5 => Some(Self::ArgVal),
            6 => Some(Self::AllocLocals),
            7 => Some(Self::FreeLocals),
            8 => Some(Self::Jump),
            9 => Some(Self::JumpIfFalse),
            10 => Some(Self::YieldJump),
            11 => Some(Self::Call),
            12 => Some(Self::Return),
            13 => Some(Self::CallBuiltin),
            14 => Some(Self::NotCond),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SlcPath {
    pub name: String,
    pub points: Vec<[f32; 3]>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlcThreadInit {
    pub initial_pc: u32,
    pub param_count: u32,
    pub initial_slots: Vec<i32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SlcScript {
    pub commands: Vec<String>,
    pub objects: Vec<String>,
    pub strings: Vec<String>,
    pub paths: Vec<SlcPath>,
    pub threads: Vec<SlcThreadInit>,
    pub globals: Vec<i32>,
    pub instructions: Vec<SlcInstruction>,
}

fn read_u32(bytes: &[u8], off: &mut usize) -> Result<u32> {
    if *off + 4 > bytes.len() {
        return Err(FormatError::UnexpectedEof {
            offset: *off,
            needed: 4,
            len: bytes.len(),
        });
    }
    let val = u32::from_le_bytes([
        bytes[*off],
        bytes[*off + 1],
        bytes[*off + 2],
        bytes[*off + 3],
    ]);
    *off += 4;
    Ok(val)
}

fn read_i32(bytes: &[u8], off: &mut usize) -> Result<i32> {
    Ok(read_u32(bytes, off)? as i32)
}

fn read_f32(bytes: &[u8], off: &mut usize) -> Result<f32> {
    Ok(f32::from_bits(read_u32(bytes, off)?))
}

fn read_fixed_cstr(bytes: &[u8], off: &mut usize, width: usize) -> Result<String> {
    if *off + width > bytes.len() {
        return Err(FormatError::UnexpectedEof {
            offset: *off,
            needed: width,
            len: bytes.len(),
        });
    }
    let slice = &bytes[*off..*off + width];
    *off += width;
    let end = slice.iter().position(|&b| b == 0).unwrap_or(width);
    Ok(slice[..end].iter().map(|&b| b as char).collect())
}

fn slc_err(message: String) -> FormatError {
    FormatError::Parse {
        format: "SLC",
        message,
    }
}

impl SlcScript {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut off = 0usize;

        let n_cmds = read_u32(bytes, &mut off)? as usize;
        if n_cmds > 1024 {
            return Err(slc_err(format!("slc command count {n_cmds} exceeds limit")));
        }
        let mut commands = Vec::with_capacity(n_cmds);
        for _ in 0..n_cmds {
            commands.push(read_fixed_cstr(bytes, &mut off, 40)?);
        }

        let n_objs = read_u32(bytes, &mut off)? as usize;
        if n_objs > 4096 {
            return Err(slc_err(format!("slc object count {n_objs} exceeds limit")));
        }
        let mut objects = Vec::with_capacity(n_objs);
        for _ in 0..n_objs {
            objects.push(read_fixed_cstr(bytes, &mut off, 48)?);
        }

        let n_strs = read_u32(bytes, &mut off)? as usize;
        if n_strs > 8192 {
            return Err(slc_err(format!("slc string count {n_strs} exceeds limit")));
        }
        let mut strings = Vec::with_capacity(n_strs);
        for _ in 0..n_strs {
            strings.push(read_fixed_cstr(bytes, &mut off, 40)?);
        }

        let n_paths = read_u32(bytes, &mut off)? as usize;
        if n_paths > 2048 {
            return Err(slc_err(format!("slc path count {n_paths} exceeds limit")));
        }
        let mut paths = Vec::with_capacity(n_paths);
        for _ in 0..n_paths {
            let name = read_fixed_cstr(bytes, &mut off, 40)?;
            let n_pts = read_u32(bytes, &mut off)? as usize;
            if n_pts > 16384 {
                return Err(slc_err(format!(
                    "slc path '{name}' point count {n_pts} exceeds limit"
                )));
            }
            let mut points = Vec::with_capacity(n_pts);
            for _ in 0..n_pts {
                let x = read_f32(bytes, &mut off)?;
                let y = read_f32(bytes, &mut off)?;
                let z = read_f32(bytes, &mut off)?;
                points.push([x, y, z]);
            }
            paths.push(SlcPath { name, points });
        }

        let n_threads = read_u32(bytes, &mut off)? as usize;
        if n_threads > 2048 {
            return Err(slc_err(format!(
                "slc thread count {n_threads} exceeds limit"
            )));
        }
        let mut threads = Vec::with_capacity(n_threads);
        for _ in 0..n_threads {
            let initial_pc = read_u32(bytes, &mut off)?;
            let param_count = read_u32(bytes, &mut off)?;
            let mut initial_slots = Vec::with_capacity(40);
            for _ in 0..40 {
                initial_slots.push(read_i32(bytes, &mut off)?);
            }
            threads.push(SlcThreadInit {
                initial_pc,
                param_count,
                initial_slots,
            });
        }

        let n_globals = read_u32(bytes, &mut off)? as usize;
        if n_globals > 16384 {
            return Err(slc_err(format!(
                "slc global count {n_globals} exceeds limit"
            )));
        }
        let mut globals = Vec::with_capacity(n_globals);
        for _ in 0..n_globals {
            globals.push(read_i32(bytes, &mut off)?);
        }

        let n_insts = read_u32(bytes, &mut off)? as usize;
        if n_insts > 262_144 {
            return Err(slc_err(format!(
                "slc instruction count {n_insts} exceeds limit"
            )));
        }
        let mut instructions = Vec::with_capacity(n_insts);
        for _ in 0..n_insts {
            let opcode = read_i32(bytes, &mut off)?;
            let arg = read_i32(bytes, &mut off)?;
            instructions.push(SlcInstruction { opcode, arg });
        }

        Ok(Self {
            commands,
            objects,
            strings,
            paths,
            threads,
            globals,
            instructions,
        })
    }

    pub fn command_name(&self, id: i32) -> Option<&str> {
        usize::try_from(id)
            .ok()
            .and_then(|i| self.commands.get(i))
            .map(String::as_str)
    }

    pub fn string_at(&self, id: i32) -> Option<&str> {
        usize::try_from(id)
            .ok()
            .and_then(|i| self.strings.get(i))
            .map(String::as_str)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObxObjectives {
    pub color: String,
    pub objectives: Vec<String>,
    pub failure_quip: Option<String>,
}

impl ObxObjectives {
    pub fn parse(text: &str) -> Self {
        let mut cleaned = String::with_capacity(text.len());
        for line in text.lines() {
            if let Some(pos) = line.find("//") {
                cleaned.push_str(&line[..pos]);
            } else {
                cleaned.push_str(line);
            }
            cleaned.push('\n');
        }

        let mut color = String::new();
        for line in cleaned.lines() {
            if let Some((key, rest)) = line.split_once(':')
                && key.trim().eq_ignore_ascii_case("Objective_Color")
            {
                color = rest.trim().to_string();
            }
        }

        let mut objectives = Vec::new();
        let mut failure_quip = None;
        let bytes = cleaned.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            let rem = &cleaned[i..];
            let Some(rel) = rem.find("Objective:") else {
                break;
            };
            i += rel + "Objective:".len();
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && bytes[i] == b'"' {
                i += 1;
                let start = i;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += 1;
                }
                let first = normalize_obx_text(&cleaned[start..i]);
                if i < bytes.len() {
                    i += 1;
                }
                if first.is_empty() {
                    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                        i += 1;
                    }
                    if i < bytes.len() && bytes[i] == b'"' {
                        i += 1;
                        let qstart = i;
                        while i < bytes.len() && bytes[i] != b'"' {
                            i += 1;
                        }
                        let quip = normalize_obx_text(&cleaned[qstart..i]);
                        if !quip.is_empty() {
                            failure_quip = Some(quip);
                        }
                        if i < bytes.len() {
                            i += 1;
                        }
                    }
                } else {
                    objectives.push(first);
                }
            }
        }

        Self {
            color,
            objectives,
            failure_quip,
        }
    }

    /// 0x10149d90: RED and GREEN by name, or three numbers. Anything else is white.
    pub fn rgb(&self) -> [u8; 3] {
        match self.color.to_ascii_uppercase().as_str() {
            "RED" => [255, 0, 0],
            "GREEN" => [0, 255, 0],
            other => {
                let mut parts = other.split(',').map(|p| p.trim().parse().ok());
                match (parts.next(), parts.next(), parts.next()) {
                    (Some(Some(r)), Some(Some(g)), Some(Some(b))) => [r, g, b],
                    _ => [255, 255, 255],
                }
            }
        }
    }

    pub fn get_one_based(&self, idx: usize) -> Option<&str> {
        idx.checked_sub(1)
            .and_then(|i| self.objectives.get(i))
            .map(String::as_str)
    }
}

fn normalize_obx_text(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_obx_handles_multiline_and_failure_quip() {
        let sample = r#"
// comment
Objective_Data {
    Objective_Color: Green
    Objective: "Approach the vehicle (1)"
    Objective: "Listen to the tape. Do what
it says."
    Objective: "" "Speed Kills"
}
"#;
        let obx = ObxObjectives::parse(sample);
        assert_eq!(obx.color, "Green");
        assert_eq!(obx.objectives.len(), 2);
        assert_eq!(obx.get_one_based(1), Some("Approach the vehicle (1)"));
        assert_eq!(
            obx.get_one_based(2),
            Some("Listen to the tape. Do what it says.")
        );
        assert_eq!(obx.failure_quip.as_deref(), Some("Speed Kills"));
    }

    #[test]
    fn parse_slc_binary_sections() {
        let mut buf = Vec::new();
        let push_str = |b: &mut Vec<u8>, s: &str, width: usize| {
            let mut fixed = vec![0u8; width];
            let sb = s.as_bytes();
            let n = sb.len().min(width);
            fixed[..n].copy_from_slice(&sb[..n]);
            b.extend_from_slice(&fixed);
        };
        buf.extend_from_slice(&2u32.to_le_bytes());
        push_str(&mut buf, "null", 40);
        push_str(&mut buf, "reveal", 40);
        buf.extend_from_slice(&1u32.to_le_bytes());
        push_str(&mut buf, "USER", 48);
        buf.extend_from_slice(&1u32.to_le_bytes());
        push_str(&mut buf, "antrav00.wav", 40);
        buf.extend_from_slice(&1u32.to_le_bytes());
        push_str(&mut buf, "ConeDetectPath", 40);
        buf.extend_from_slice(&1u32.to_le_bytes());
        for f in [10.0f32, 20.0, 30.0] {
            buf.extend_from_slice(&f.to_le_bytes());
        }
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&1u32.to_le_bytes());
        for i in 0..40i32 {
            buf.extend_from_slice(&i.to_le_bytes());
        }
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&7i32.to_le_bytes());
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&13i32.to_le_bytes());
        buf.extend_from_slice(&1i32.to_le_bytes());

        let parsed = SlcScript::parse(&buf).expect("parse synthetic slc");
        assert_eq!(parsed.commands, vec!["null", "reveal"]);
        assert_eq!(parsed.objects, vec!["USER"]);
        assert_eq!(parsed.strings, vec!["antrav00.wav"]);
        assert_eq!(parsed.paths[0].points, vec![[10.0, 20.0, 30.0]]);
        assert_eq!(parsed.threads.len(), 1);
        assert_eq!(parsed.globals, vec![7]);
        assert_eq!(parsed.instructions[0].opcode, 13);
    }
}
