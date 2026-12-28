use crate::provider::{VfsError, VfsResult};

pub const DEFAULT_MAX_LZB_OUTPUT: usize = 256 * 1024 * 1024;

const BLOCK_STORED: u8 = 0x00;
const BLOCK_COMPRESSED: u8 = 0x01;
const BLOCK_END: u8 = 0x80;
const BLOCK_HEADER_LEN: usize = 3;

pub fn decompress_lzb(input: &[u8]) -> VfsResult<Vec<u8>> {
    decompress_lzb_with_limit(input, DEFAULT_MAX_LZB_OUTPUT)
}

pub fn decompress_lzb_with_limit(input: &[u8], max_output: usize) -> VfsResult<Vec<u8>> {
    let mut out = Vec::new();
    let mut pos = 0usize;

    while pos < input.len() {
        let block_type = input[pos];
        if block_type == BLOCK_END {
            return Ok(out);
        }

        if pos + BLOCK_HEADER_LEN > input.len() {
            return Err(VfsError::InvalidLzb(format!(
                "truncated LZB block header at offset {pos}"
            )));
        }

        let block_size = i16::from_le_bytes([input[pos + 1], input[pos + 2]]);
        if block_size < BLOCK_HEADER_LEN as i16 {
            return Err(VfsError::InvalidLzb(format!(
                "invalid LZB block size {block_size} at offset {pos}"
            )));
        }

        let payload_len = (block_size as usize) - BLOCK_HEADER_LEN;
        let payload_start = pos + BLOCK_HEADER_LEN;
        let payload_end = payload_start + payload_len;
        if payload_end > input.len() {
            return Err(VfsError::InvalidLzb(format!(
                "truncated LZB block payload at offset {pos}: need {payload_len} bytes, have {}",
                input.len() - payload_start
            )));
        }

        let payload = &input[payload_start..payload_end];
        match block_type {
            BLOCK_STORED => {
                ensure_output_capacity(&out, payload.len(), max_output)?;
                out.extend_from_slice(payload);
            }
            BLOCK_COMPRESSED => {
                decompress_block(payload, &mut out, max_output)?;
            }
            _ => {
                return Err(VfsError::InvalidLzb(format!(
                    "unknown LZB block type 0x{block_type:02x} at offset {pos}"
                )));
            }
        }

        pos = payload_end;
    }

    Err(VfsError::InvalidLzb(
        "unexpected EOF before LZB end-of-stream block (0x80)".into(),
    ))
}

fn decompress_block(payload: &[u8], out: &mut Vec<u8>, max_output: usize) -> VfsResult<()> {
    let mut p = 0usize;

    while p < payload.len() {
        let b = payload[p];
        p += 1;

        if b & 0x80 != 0 {
            let n1 = take_byte(payload, &mut p, "short backreference")?;
            let len = ((b >> 3) as usize) - 13;
            let dist = ((((b as usize) << 8) | (n1 as usize)) & 0x07ff) + 1;
            copy_backref(out, dist, len, max_output)?;
        } else if b < 0x40 {
            let len = (b as usize) + 1;
            let lit = take_slice(payload, &mut p, len, "short literal")?;
            ensure_output_capacity(out, len, max_output)?;
            out.extend_from_slice(lit);
        } else if b <= 0x4f {
            let n1 = take_byte(payload, &mut p, "short run")?;
            let len = (b as usize) - 0x3d;
            ensure_output_capacity(out, len, max_output)?;
            out.resize(out.len() + len, n1);
        } else if b <= 0x57 {
            let n1 = take_byte(payload, &mut p, "long literal length")?;
            let len = ((((b as usize) << 8) | (n1 as usize)) + 0xb041) & 0xffff;
            let lit = take_slice(payload, &mut p, len, "long literal")?;
            ensure_output_capacity(out, len, max_output)?;
            out.extend_from_slice(lit);
        } else if b <= 0x5f {
            let n1 = take_byte(payload, &mut p, "long run length")?;
            let n2 = take_byte(payload, &mut p, "long run value")?;
            let len = ((((b as usize) << 8) | (n1 as usize)) + 0xa813) & 0xffff;
            ensure_output_capacity(out, len, max_output)?;
            out.resize(out.len() + len, n2);
        } else {
            let n1 = take_byte(payload, &mut p, "long backreference offset")?;
            let n2 = take_byte(payload, &mut p, "long backreference length")?;
            let len = (n2 as usize) + 4;
            let dist = ((((b as usize) << 8) | (n1 as usize)) & 0x1fff) + 1;
            copy_backref(out, dist, len, max_output)?;
        }
    }

    Ok(())
}

fn take_byte(payload: &[u8], pos: &mut usize, context: &str) -> VfsResult<u8> {
    if *pos >= payload.len() {
        return Err(VfsError::InvalidLzb(format!(
            "truncated LZB stream while reading {context}"
        )));
    }
    let byte = payload[*pos];
    *pos += 1;
    Ok(byte)
}

fn take_slice<'a>(
    payload: &'a [u8],
    pos: &mut usize,
    len: usize,
    context: &str,
) -> VfsResult<&'a [u8]> {
    let end = pos
        .checked_add(len)
        .ok_or_else(|| VfsError::InvalidLzb(format!("length overflow in {context}")))?;
    if end > payload.len() {
        return Err(VfsError::InvalidLzb(format!(
            "truncated LZB stream in {context}: need {len} bytes, have {}",
            payload.len() - *pos
        )));
    }
    let slice = &payload[*pos..end];
    *pos = end;
    Ok(slice)
}

fn ensure_output_capacity(out: &[u8], add: usize, max_output: usize) -> VfsResult<()> {
    let new_len = out
        .len()
        .checked_add(add)
        .ok_or_else(|| VfsError::InvalidLzb("LZB output size overflow".into()))?;
    if new_len > max_output {
        return Err(VfsError::InvalidLzb(format!(
            "LZB output size {new_len} exceeds limit {max_output}"
        )));
    }
    Ok(())
}

fn copy_backref(out: &mut Vec<u8>, dist: usize, len: usize, max_output: usize) -> VfsResult<()> {
    ensure_output_capacity(out, len, max_output)?;
    let src = out.len().checked_sub(dist).ok_or_else(|| {
        VfsError::InvalidLzb(format!(
            "LZB backreference distance {dist} exceeds output length {}",
            out.len()
        ))
    })?;
    out.reserve(len);
    for i in 0..len {
        let byte = out[src + i];
        out.push(byte);
    }
    Ok(())
}

pub fn encode_lzb_stored(data: &[u8]) -> Vec<u8> {
    const MAX_STORED_PAYLOAD: usize = (i16::MAX as usize) - BLOCK_HEADER_LEN;
    let mut out = Vec::with_capacity(data.len() + 16);
    for chunk in data.chunks(MAX_STORED_PAYLOAD) {
        let block_size = (chunk.len() + BLOCK_HEADER_LEN) as i16;
        out.push(BLOCK_STORED);
        out.extend_from_slice(&block_size.to_le_bytes());
        out.extend_from_slice(chunk);
    }
    out.push(BLOCK_END);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrap_compressed(payload: &[u8]) -> Vec<u8> {
        let mut stream = Vec::with_capacity(payload.len() + 4);
        let block_size = (payload.len() + BLOCK_HEADER_LEN) as i16;
        stream.push(BLOCK_COMPRESSED);
        stream.extend_from_slice(&block_size.to_le_bytes());
        stream.extend_from_slice(payload);
        stream.push(BLOCK_END);
        stream
    }

    #[test]
    fn stored_blocks_and_empty_stream() {
        assert_eq!(decompress_lzb(&[BLOCK_END]).unwrap(), Vec::<u8>::new());

        let data: Vec<u8> = (0..70_000).map(|i| (i % 251) as u8).collect();
        let encoded = encode_lzb_stored(&data);
        assert_eq!(decompress_lzb(&encoded).unwrap(), data);
    }

    #[test]
    fn opcode_short_literal_and_short_backref_including_overlap() {
        let mut payload = Vec::new();
        payload.push(0x02);
        payload.extend_from_slice(b"ABC");
        payload.push(0x98);
        payload.push(0x02);
        let out = decompress_lzb(&wrap_compressed(&payload)).unwrap();
        assert_eq!(out, b"ABCABCABC");
    }

    #[test]
    fn opcode_short_and_long_runs() {
        let payload = vec![0x40, b'X', 0x4f, b'Y', 0x58, 0x00, b'Z'];
        let out = decompress_lzb(&wrap_compressed(&payload)).unwrap();

        let mut expected = Vec::new();
        expected.extend_from_slice(&[b'X'; 3]);
        expected.extend_from_slice(&[b'Y'; 18]);
        expected.extend_from_slice(&[b'Z'; 19]);
        assert_eq!(out, expected);
    }

    #[test]
    fn opcode_long_literal_and_long_backref() {
        let lit: Vec<u8> = (0u8..70).collect();
        let mut payload = Vec::new();
        payload.push(0x50);
        payload.push(0x05);
        payload.extend_from_slice(&lit);
        let dist_minus_1 = 69usize;
        payload.push(0x60 | ((dist_minus_1 >> 8) as u8));
        payload.push((dist_minus_1 & 0xff) as u8);
        payload.push(6);
        let out = decompress_lzb(&wrap_compressed(&payload)).unwrap();

        let mut expected = lit.clone();
        expected.extend_from_slice(&lit[0..10]);
        assert_eq!(out, expected);
    }

    #[test]
    fn opcode_long_backref_overlap_and_high_distance() {
        let mut payload = vec![0x5f, 0xff, b'A', 0x03];
        payload.extend_from_slice(b"1234");
        let dist_minus_1 = 2069usize;
        payload.push(0x60 | ((dist_minus_1 >> 8) as u8));
        payload.push((dist_minus_1 & 0xff) as u8);
        payload.push(0);
        payload.push(0x60);
        payload.push(0x01);
        payload.push(4);

        let out = decompress_lzb(&wrap_compressed(&payload)).unwrap();
        let mut expected = vec![b'A'; 2066];
        expected.extend_from_slice(b"1234");
        expected.extend_from_slice(b"AAAA");
        expected.extend_from_slice(b"AAAAAAAA");
        assert_eq!(out, expected);
    }

    #[test]
    fn rejects_malformed_lzb_inputs_without_panicking() {
        assert!(matches!(decompress_lzb(&[]), Err(VfsError::InvalidLzb(_))));
        assert!(matches!(
            decompress_lzb(&[0x00, 0x02, 0x00, 0x80]),
            Err(VfsError::InvalidLzb(_))
        ));
        assert!(matches!(
            decompress_lzb(&[0x00, 0x10, 0x00, 0x01, 0x02]),
            Err(VfsError::InvalidLzb(_))
        ));
        assert!(matches!(
            decompress_lzb(&[0x7f, 0x03, 0x00, 0x80]),
            Err(VfsError::InvalidLzb(_))
        ));
        assert!(matches!(
            decompress_lzb(&wrap_compressed(&[0x80, 0x00])),
            Err(VfsError::InvalidLzb(_))
        ));
        assert!(matches!(
            decompress_lzb(&wrap_compressed(&[0x05, 0x01, 0x02])),
            Err(VfsError::InvalidLzb(_))
        ));
        assert!(matches!(
            decompress_lzb(&wrap_compressed(&[0x40])),
            Err(VfsError::InvalidLzb(_))
        ));
        assert!(matches!(
            decompress_lzb_with_limit(&wrap_compressed(&[0x4f, b'A']), 10),
            Err(VfsError::InvalidLzb(_))
        ));
    }
}
