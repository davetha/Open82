use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::{FormatError, Result};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EntityData {
    pub max_radius: f32,
    pub geometry_files: Vec<String>,
    pub surface_audio_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Node {
    Line {
        line_no: usize,
        text: String,
    },
    Block {
        line_no: usize,
        header: String,
        children: Vec<Node>,
    },
}

pub fn decode_i82_text(bytes: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_owned();
    }
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        let ch = match b {
            0x00..=0x7F => b as char,
            0x80 => '\u{20AC}',
            0x82 => '\u{201A}',
            0x83 => '\u{0192}',
            0x84 => '\u{201E}',
            0x85 => '\u{2026}',
            0x86 => '\u{2020}',
            0x87 => '\u{2021}',
            0x88 => '\u{02C6}',
            0x89 => '\u{2030}',
            0x8A => '\u{0160}',
            0x8B => '\u{2039}',
            0x8C => '\u{0152}',
            0x8E => '\u{017D}',
            0x91 => '\u{2018}',
            0x92 => '\u{2019}',
            0x93 => '\u{201C}',
            0x94 => '\u{201D}',
            0x95 => '\u{2022}',
            0x96 => '\u{2013}',
            0x97 => '\u{2014}',
            0x98 => '\u{02DC}',
            0x99 => '\u{2122}',
            0x9A => '\u{0161}',
            0x9B => '\u{203A}',
            0x9C => '\u{0153}',
            0x9E => '\u{017E}',
            0x9F => '\u{0178}',
            other => other as char,
        };
        out.push(ch);
    }
    out
}

pub(crate) fn parse_err(format: &'static str, msg: impl Into<String>) -> FormatError {
    FormatError::Parse {
        format,
        message: msg.into(),
    }
}

pub(crate) fn strip_line_comment(line: &str, allow_hash: bool) -> &str {
    let bytes = line.as_bytes();
    let mut in_quotes = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            in_quotes = !in_quotes;
        } else if !in_quotes {
            if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                return &line[..i];
            }
            if allow_hash && b == b'#' {
                return &line[..i];
            }
        }
        i += 1;
    }
    line
}

#[derive(Debug)]
struct LogicalLine {
    line_no: usize,
    text: String,
}

fn tokenize_lines(input: &str, allow_hash: bool) -> Vec<LogicalLine> {
    let mut out = Vec::new();
    for (idx, raw_line) in input.lines().enumerate() {
        let line_no = idx + 1;
        let stripped = strip_line_comment(raw_line, allow_hash).trim();
        if stripped.is_empty() {
            continue;
        }
        split_braces_into_lines(stripped, line_no, &mut out);
    }
    out
}

fn split_braces_into_lines(s: &str, line_no: usize, out: &mut Vec<LogicalLine>) {
    let mut in_quotes = false;
    let mut seg_start = 0;
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'"' {
            in_quotes = !in_quotes;
        } else if !in_quotes && (b == b'{' || b == b'}') {
            let before = s[seg_start..i].trim();
            if !before.is_empty() {
                out.push(LogicalLine {
                    line_no,
                    text: before.to_owned(),
                });
            }
            if b == b'}' && i + 1 < bytes.len() && bytes[i + 1] == b';' {
                out.push(LogicalLine {
                    line_no,
                    text: "}".to_owned(),
                });
                i += 2;
                seg_start = i;
                continue;
            }
            out.push(LogicalLine {
                line_no,
                text: (b as char).to_string(),
            });
            i += 1;
            seg_start = i;
            continue;
        }
        i += 1;
    }
    let tail = s[seg_start..].trim();
    if !tail.is_empty() {
        out.push(LogicalLine {
            line_no,
            text: tail.to_owned(),
        });
    }
}

const MAX_BLOCK_DEPTH: usize = 64;

pub(crate) fn parse_tree(
    input: &str,
    format: &'static str,
    allow_hash_comments: bool,
) -> Result<Vec<Node>> {
    let lines = tokenize_lines(input, allow_hash_comments);
    let mut pos = 0;
    let nodes = parse_nodes(&lines, &mut pos, 0, format)?;
    Ok(nodes)
}

fn parse_nodes(
    lines: &[LogicalLine],
    pos: &mut usize,
    depth: usize,
    format: &'static str,
) -> Result<Vec<Node>> {
    let mut nodes = Vec::new();
    while *pos < lines.len() {
        let cur = &lines[*pos];
        if cur.text == "}" {
            if depth == 0 {
                *pos += 1;
                continue;
            }
            *pos += 1;
            return Ok(nodes);
        }
        if cur.text == "{" {
            let line_no = cur.line_no;
            if depth >= MAX_BLOCK_DEPTH {
                return Err(parse_err(
                    format,
                    format!(
                        "line {line_no}: maximum block nesting depth ({MAX_BLOCK_DEPTH}) exceeded"
                    ),
                ));
            }
            *pos += 1;
            let children = parse_nodes(lines, pos, depth + 1, format)?;
            nodes.push(Node::Block {
                line_no,
                header: String::new(),
                children,
            });
            continue;
        }
        if *pos + 1 < lines.len() && lines[*pos + 1].text == "{" {
            let line_no = cur.line_no;
            let brace_line_no = lines[*pos + 1].line_no;
            if depth >= MAX_BLOCK_DEPTH {
                return Err(parse_err(
                    format,
                    format!(
                        "line {brace_line_no}: maximum block nesting depth ({MAX_BLOCK_DEPTH}) exceeded"
                    ),
                ));
            }
            let header = cur.text.clone();
            *pos += 2;
            let children = parse_nodes(lines, pos, depth + 1, format)?;
            nodes.push(Node::Block {
                line_no,
                header,
                children,
            });
            continue;
        }
        nodes.push(Node::Line {
            line_no: cur.line_no,
            text: cur.text.clone(),
        });
        *pos += 1;
    }

    if depth > 0 {
        return Err(parse_err(
            format,
            format!("unclosed block (remaining brace depth {depth})"),
        ));
    }
    Ok(nodes)
}

pub(crate) fn split_kv_eq(line: &str) -> Option<(&str, &str)> {
    let (k, v) = line.split_once('=')?;
    Some((k.trim(), v.trim()))
}

pub(crate) fn split_kv_colon(line: &str) -> Option<(&str, &str)> {
    let (k, v) = line.split_once(':')?;
    Some((k.trim(), v.trim()))
}

pub(crate) fn split_kv_any(line: &str) -> Option<(&str, &str)> {
    if let Some((k, v)) = line.split_once('=') {
        return Some((k.trim(), v.trim()));
    }
    if let Some((k, v)) = line.split_once(':') {
        return Some((k.trim(), v.trim()));
    }
    let mut parts = line.splitn(2, char::is_whitespace);
    let k = parts.next()?.trim();
    let v = parts.next()?.trim();
    if k.is_empty() { None } else { Some((k, v)) }
}

pub(crate) fn unquote(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        &t[1..t.len() - 1]
    } else {
        t
    }
}

pub(crate) fn parse_f32(s: &str, format: &'static str, field: &str) -> Result<f32> {
    s.trim().parse::<f32>().map_err(|e| {
        parse_err(
            format,
            format!("invalid f32 for {field}: {:?} ({e})", s.trim()),
        )
    })
}

pub(crate) fn parse_i32(s: &str, format: &'static str, field: &str) -> Result<i32> {
    s.trim().parse::<i32>().map_err(|e| {
        parse_err(
            format,
            format!("invalid i32 for {field}: {:?} ({e})", s.trim()),
        )
    })
}

pub(crate) fn parse_u32(s: &str, format: &'static str, field: &str) -> Result<u32> {
    s.trim().parse::<u32>().map_err(|e| {
        parse_err(
            format,
            format!("invalid u32 for {field}: {:?} ({e})", s.trim()),
        )
    })
}

pub(crate) fn parse_u64(s: &str, format: &'static str, field: &str) -> Result<u64> {
    s.trim().parse::<u64>().map_err(|e| {
        parse_err(
            format,
            format!("invalid u64 for {field}: {:?} ({e})", s.trim()),
        )
    })
}

pub(crate) fn parse_u8(s: &str, format: &'static str, field: &str) -> Result<u8> {
    s.trim().parse::<u8>().map_err(|e| {
        parse_err(
            format,
            format!("invalid u8 for {field}: {:?} ({e})", s.trim()),
        )
    })
}

pub(crate) fn parse_bool_int(s: &str, format: &'static str, field: &str) -> Result<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "0" | "false" | "no" => Ok(false),
        "1" | "true" | "yes" => Ok(true),
        other => other
            .parse::<i32>()
            .map(|v| v != 0)
            .map_err(|_| parse_err(format, format!("invalid bool for {field}: {other:?}"))),
    }
}

pub(crate) fn parse_f32_list(s: &str, format: &'static str, field: &str) -> Result<Vec<f32>> {
    let mut out = Vec::new();
    for part in s.split(',') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        out.push(parse_f32(p, format, field)?);
    }
    Ok(out)
}

pub(crate) fn parse_vec3_line(s: &str, format: &'static str, field: &str) -> Result<Vec3> {
    let mut vals = [0.0f32; 3];
    let mut count = 0;
    let iter: Box<dyn Iterator<Item = &str>> = if s.contains(';') {
        Box::new(s.split(';').map(str::trim).filter(|p| !p.is_empty()))
    } else if s.contains(',') {
        Box::new(s.split(',').map(str::trim).filter(|p| !p.is_empty()))
    } else {
        Box::new(s.split_whitespace())
    };
    for part in iter {
        if count >= 3 {
            return Err(parse_err(
                format,
                format!("expected 3 floats for {field}, got extra token {part:?} in {s:?}"),
            ));
        }
        vals[count] = parse_f32(part, format, field)?;
        count += 1;
    }
    if count != 3 {
        return Err(parse_err(
            format,
            format!("expected 3 floats for {field}, got {count} in {s:?}"),
        ));
    }
    Ok(Vec3::from_array(vals))
}

pub(crate) fn parse_rgb_u8(s: &str, format: &'static str, field: &str) -> Result<[u8; 3]> {
    let parts: Vec<&str> = if s.contains(',') {
        s.split(',')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .collect()
    } else {
        s.split_whitespace().collect()
    };
    if parts.len() != 3 {
        return Err(parse_err(
            format,
            format!("expected 3 RGB components for {field}, got {s:?}"),
        ));
    }
    Ok([
        parse_u8(parts[0], format, field)?,
        parse_u8(parts[1], format, field)?,
        parse_u8(parts[2], format, field)?,
    ])
}

pub(crate) fn parse_entity_data(children: &[Node], format: &'static str) -> Result<EntityData> {
    let mut max_radius = 0.0f32;
    let mut geometry_files = Vec::new();
    let mut surface_audio_type = None;

    for node in children {
        match node {
            Node::Block {
                header,
                children: sub,
                ..
            } if header.eq_ignore_ascii_case("Geometry_Files") => {
                for item in sub {
                    if let Node::Line { text, .. } = item {
                        if let Some((k, v)) = split_kv_eq(text).or_else(|| split_kv_colon(text))
                            && k.eq_ignore_ascii_case("Max_Radius")
                        {
                            max_radius = parse_f32(v, format, "Max_Radius")?;
                            continue;
                        }
                        let file = text.trim();
                        if !file.is_empty() {
                            geometry_files.push(file.to_owned());
                        }
                    }
                }
            }
            Node::Line { text, .. } => {
                if let Some((k, v)) = split_kv_any(text) {
                    if k.eq_ignore_ascii_case("Surface_Audio_Type") {
                        surface_audio_type = Some(v.to_owned());
                    } else if k.eq_ignore_ascii_case("Max_Radius") {
                        max_radius = parse_f32(v, format, "Max_Radius")?;
                    }
                }
            }
            Node::Block { .. } => {}
        }
    }

    Ok(EntityData {
        max_radius,
        geometry_files,
        surface_audio_type,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_tree_rejects_200k_opening_braces_without_stack_overflow() {
        let input = "{".repeat(200_000);
        let err = parse_tree(&input, "vdf", false).expect_err("deeply nested braces must fail");
        match err {
            FormatError::Parse { format, message } => {
                assert_eq!(format, "vdf");
                assert!(
                    message.contains("line 1"),
                    "error should include line number, got: {message}"
                );
            }
            other => panic!("expected FormatError::Parse, got {other:?}"),
        }
    }

    #[test]
    fn parse_tree_allows_10_levels_and_enforces_depth_64_limit() {
        let mut nested_10 = String::new();
        for i in 0..10 {
            nested_10.push_str(&format!("Block{i} {{\n"));
        }
        nested_10.push_str("Key = Value\n");
        for _ in 0..10 {
            nested_10.push_str("}\n");
        }
        let nodes = parse_tree(&nested_10, "test", false).expect("10 nested levels should parse");
        assert_eq!(nodes.len(), 1);

        let mut nested_64 = String::new();
        for _ in 0..64 {
            nested_64.push_str("{\n");
        }
        for _ in 0..64 {
            nested_64.push_str("}\n");
        }
        parse_tree(&nested_64, "test", false).expect("64 nested levels should parse");

        let mut nested_65 = String::new();
        for _ in 0..65 {
            nested_65.push_str("{\n");
        }
        for _ in 0..65 {
            nested_65.push_str("}\n");
        }
        let err = parse_tree(&nested_65, "test", false).expect_err("65 nested levels must fail");
        match err {
            FormatError::Parse { format, message } => {
                assert_eq!(format, "test");
                assert!(
                    message.contains("line 65"),
                    "error should report line 65, got: {message}"
                );
            }
            other => panic!("expected FormatError::Parse, got {other:?}"),
        }
    }
}
