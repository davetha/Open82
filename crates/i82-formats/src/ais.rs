use serde::{Deserialize, Serialize};

use crate::{FormatError, Result};

const FORMAT_NAME: &str = "ais.cfg";
const TAIL_LEN: usize = 20;
const MIN_RECORD_LEN: usize = 1 + 2 + TAIL_LEN;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiRosterEntry {
    pub id: u16,
    pub name: String,
    pub tactic: u32,
    pub vehicle_idx: u32,
    pub skill: u32,
    pub team_or_paint: u32,
    pub active: u32,
}

/// Parses an Interstate '82 binary AI roster file (`ais.cfg`, `ais00.cfg`..`ais06.cfg`).
///
/// Each record is framed as:
/// - `u8 payload_len`
/// - `id`: in retail files `id == 0` is stored as a single `0x00` byte while `id >= 1`
///   is stored as a little-endian `u16` (`[id_lo, 0x00]` for `1..=255`); a 2-byte
///   `0x00 0x00` `u16` encoding for `id == 0` is also accepted.
/// - `name`: NUL-terminated Latin-1/ASCII bot name followed by an extra `0x00` byte
/// - 5 little-endian `u32` fields: `tactic`, `vehicle_idx`, `skill`, `team_or_paint`, `active`
pub fn parse_ais_cfg(bytes: &[u8]) -> Result<Vec<AiRosterEntry>> {
    let mut entries = Vec::new();
    let mut offset = 0usize;

    while offset < bytes.len() {
        let record_start = offset;
        let payload_len = usize::from(bytes[offset]);
        offset += 1;

        let end = offset.checked_add(payload_len).ok_or(FormatError::Parse {
            format: FORMAT_NAME,
            message: format!("record length overflow at offset {record_start}"),
        })?;
        if end > bytes.len() {
            return Err(FormatError::UnexpectedEof {
                offset,
                needed: payload_len,
                len: bytes.len(),
            });
        }

        let record = &bytes[offset..end];
        offset = end;

        if record.len() < MIN_RECORD_LEN {
            return Err(FormatError::Parse {
                format: FORMAT_NAME,
                message: format!(
                    "record at offset {record_start} too short: {} bytes (minimum {MIN_RECORD_LEN})",
                    record.len()
                ),
            });
        }

        let (head, tail) = record.split_at(record.len() - TAIL_LEN);
        let (id, name_slice) = if head[0] == 0 {
            if head.len() >= 4 && head[1] == 0 && (head[2] != 0 || head.len() == 4) {
                (0u16, &head[2..])
            } else {
                (0u16, &head[1..])
            }
        } else {
            if head.len() < 4 {
                return Err(FormatError::Parse {
                    format: FORMAT_NAME,
                    message: format!(
                        "record at offset {record_start} has truncated header before tail"
                    ),
                });
            }
            (u16::from_le_bytes([head[0], head[1]]), &head[2..])
        };

        let nul_pos =
            name_slice
                .iter()
                .position(|&b| b == 0)
                .ok_or_else(|| FormatError::Parse {
                    format: FORMAT_NAME,
                    message: format!("record at offset {record_start} missing NUL-terminated name"),
                })?;

        if name_slice[nul_pos..] != [0, 0] {
            return Err(FormatError::Parse {
                format: FORMAT_NAME,
                message: format!(
                    "record at offset {record_start} expected double-NUL name terminator, found {:?}",
                    &name_slice[nul_pos..]
                ),
            });
        }

        let raw_name = &name_slice[..nul_pos];
        let name = std::str::from_utf8(raw_name)
            .map(str::to_owned)
            .unwrap_or_else(|_| raw_name.iter().map(|&b| b as char).collect());

        let tactic = read_u32_le(tail, 0);
        let vehicle_idx = read_u32_le(tail, 4);
        let skill = read_u32_le(tail, 8);
        let team_or_paint = read_u32_le(tail, 12);
        let active = read_u32_le(tail, 16);

        entries.push(AiRosterEntry {
            id,
            name,
            tactic,
            vehicle_idx,
            skill,
            team_or_paint,
            active,
        });
    }

    Ok(entries)
}

fn read_u32_le(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn encode_record(id_bytes: &[u8], name: &str, fields: [u32; 5]) -> Vec<u8> {
        let mut payload = Vec::new();
        payload.extend_from_slice(id_bytes);
        payload.extend_from_slice(name.as_bytes());
        payload.extend_from_slice(&[0, 0]);
        for f in fields {
            payload.extend_from_slice(&f.to_le_bytes());
        }
        let mut out = Vec::with_capacity(1 + payload.len());
        out.push(u8::try_from(payload.len()).expect("payload fits in u8"));
        out.extend_from_slice(&payload);
        out
    }

    #[test]
    fn parse_synthetic_records_and_errors() {
        assert_eq!(parse_ais_cfg(&[]).unwrap(), Vec::new());

        let mut buf = Vec::new();
        buf.extend_from_slice(&encode_record(&[0x00], "Stubbs", [0, 15, 0, 2, 1]));
        buf.extend_from_slice(&encode_record(&[0x00, 0x00], "ZeroU16", [1, 2, 3, 4, 0]));
        buf.extend_from_slice(&encode_record(&[0x0f, 0x00], "Sprocket", [1, 16, 4, 0, 1]));

        let parsed = parse_ais_cfg(&buf).expect("parse synthetic ais records");
        assert_eq!(
            parsed,
            vec![
                AiRosterEntry {
                    id: 0,
                    name: "Stubbs".to_string(),
                    tactic: 0,
                    vehicle_idx: 15,
                    skill: 0,
                    team_or_paint: 2,
                    active: 1,
                },
                AiRosterEntry {
                    id: 0,
                    name: "ZeroU16".to_string(),
                    tactic: 1,
                    vehicle_idx: 2,
                    skill: 3,
                    team_or_paint: 4,
                    active: 0,
                },
                AiRosterEntry {
                    id: 15,
                    name: "Sprocket".to_string(),
                    tactic: 1,
                    vehicle_idx: 16,
                    skill: 4,
                    team_or_paint: 0,
                    active: 1,
                },
            ]
        );

        let truncated = &buf[..buf.len() - 3];
        assert!(matches!(
            parse_ais_cfg(truncated),
            Err(FormatError::UnexpectedEof { .. })
        ));

        assert!(matches!(
            parse_ais_cfg(&[4, 0, 0, 0, 0]),
            Err(FormatError::Parse { .. })
        ));

        let mut bad_nul = Vec::new();
        bad_nul.push(28);
        bad_nul.extend_from_slice(&[0x01, 0x00]);
        bad_nul.extend_from_slice(b"Stubbs\0");
        bad_nul.extend_from_slice(&[0u8; 20]);
        bad_nul[0] = (bad_nul.len() - 1) as u8;
        assert!(matches!(
            parse_ais_cfg(&bad_nul),
            Err(FormatError::Parse { .. })
        ));
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn parse_retail_ais_cfg_and_all_ais0x_configs() {
        let game_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.is_dir() {
            return;
        }

        let ais_path = game_dir.join("ais.cfg");
        let ais_bytes = std::fs::read(&ais_path).expect("read retail ais.cfg");
        let entries = parse_ais_cfg(&ais_bytes).expect("parse retail ais.cfg");

        assert_eq!(
            entries.len(),
            16,
            "ais.cfg should contain 16 canonical bots"
        );

        let expected_names = [
            "Stubbs",
            "Radiator Mother",
            "Griffin Farquar",
            "The A Group",
            "The Chef",
            "Dr. Wrinkles",
            "Mr. Citrus",
            "Blue Llama",
            "Lillian Chill",
            "Them!",
            "Magram Private Dick",
            "Night Writer",
            "Romeo Dare",
            "Ice Trey",
            "BDJ & the Boar",
            "Sprocket",
        ];
        for (idx, expected_name) in expected_names.iter().enumerate() {
            assert_eq!(entries[idx].id, idx as u16);
            assert_eq!(entries[idx].name, *expected_name);
        }

        assert_eq!(
            entries[0],
            AiRosterEntry {
                id: 0,
                name: "Stubbs".to_string(),
                tactic: 0,
                vehicle_idx: 15,
                skill: 0,
                team_or_paint: 2,
                active: 1,
            }
        );
        assert_eq!(
            entries[15],
            AiRosterEntry {
                id: 15,
                name: "Sprocket".to_string(),
                tactic: 1,
                vehicle_idx: 16,
                skill: 4,
                team_or_paint: 0,
                active: 1,
            }
        );

        let expected_counts = [
            ("ais.cfg", 16usize),
            ("ais00.cfg", 7),
            ("ais01.cfg", 16),
            ("ais02.cfg", 16),
            ("ais03.cfg", 16),
            ("ais04.cfg", 7),
            ("ais05.cfg", 16),
            ("ais06.cfg", 16),
        ];

        for (file_name, expected_count) in expected_counts {
            let bytes = std::fs::read(game_dir.join(file_name))
                .unwrap_or_else(|e| panic!("failed to read {file_name}: {e}"));
            let parsed = parse_ais_cfg(&bytes)
                .unwrap_or_else(|e| panic!("failed to parse {file_name}: {e}"));
            assert_eq!(
                parsed.len(),
                expected_count,
                "{file_name} expected {expected_count} entries"
            );

            let mut cursor = 0usize;
            for (idx, entry) in parsed.iter().enumerate() {
                assert_eq!(entry.id, idx as u16, "{file_name}[{idx}] id mismatch");
                assert!(!entry.name.is_empty(), "{file_name}[{idx}] empty name");
                let plen = usize::from(bytes[cursor]);
                cursor += 1 + plen;
            }
            assert_eq!(
                cursor,
                bytes.len(),
                "{file_name} should have zero trailing bytes"
            );
        }
    }
}
