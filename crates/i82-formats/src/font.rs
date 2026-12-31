//! Retail Interstate '82 `font.met` binary bitmap-font metrics parser.
//!
//! Format verified from `.game-data/i82/font.met` (7,172 bytes) and
//! `i82sim.unpacked.dll` (`0x10142e9a..0x10143059`):
//! - `u32` little-endian `count` (= 256 for Latin-1 `0x00..=0xFF`)
//! - `count` records of 7 little-endian `f32` values (28 bytes each):
//!   `[x_offset, height, width, u0, v0, u1, v1]` over the 256×256 `font.tga` atlas.
//! - Retail loader fix-ups applied verbatim:
//!   1. Half-texel inset (`d = 1.0 / 512.0`): `v0 += d`, `u1 -= d`
//!   2. Clamp `width = width.min(15.0)`
//!   3. For `'W'` (`0x57`), subtract `2.0` from `width`

use crate::error::{FormatError, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FontGlyph {
    pub x_offset: f32,
    pub height: f32,
    pub width: f32,
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
}

impl FontGlyph {
    /// Convert bottom-origin `font.met` V coordinates into top-origin UV rect
    /// `[u0, v_top, u1, v_bot]` for standard GPU / Bevy textures.
    pub fn uv_top_origin(&self) -> [f32; 4] {
        [self.u0, 1.0 - self.v1, self.u1, 1.0 - self.v0]
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BitmapFontMetrics {
    pub glyphs: Vec<FontGlyph>,
}

impl BitmapFontMetrics {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        const FORMAT: &str = "font.met";
        if bytes.len() < 4 {
            return Err(FormatError::UnexpectedEof {
                offset: 0,
                needed: 4,
                len: bytes.len(),
            });
        }
        let count = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
        if count == 0 || count > 4096 {
            return Err(FormatError::Parse {
                format: FORMAT,
                message: format!("invalid glyph count {count}"),
            });
        }
        let expected_len = 4 + count * 28;
        if bytes.len() < expected_len {
            return Err(FormatError::UnexpectedEof {
                offset: 4,
                needed: expected_len,
                len: bytes.len(),
            });
        }
        if bytes.len() > expected_len {
            return Err(FormatError::Parse {
                format: FORMAT,
                message: format!("trailing data ({} bytes)", bytes.len() - expected_len),
            });
        }

        const HALF_TEXEL: f32 = 1.0 / 512.0;
        let mut glyphs = Vec::with_capacity(count);
        for i in 0..count {
            let base = 4 + i * 28;
            let f = |slot: usize| -> f32 {
                let o = base + slot * 4;
                f32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]])
            };
            let x_offset = f(0);
            let height = f(1);
            let mut width = f(2);
            let u0 = f(3);
            let v0 = f(4) + HALF_TEXEL;
            let u1 = f(5) - HALF_TEXEL;
            let v1 = f(6);

            if width > 15.0 {
                width = 15.0;
            }
            if i == b'W' as usize {
                width = (width - 2.0).max(1.0);
            }

            glyphs.push(FontGlyph {
                x_offset,
                height,
                width,
                u0,
                v0,
                u1,
                v1,
            });
        }

        Ok(Self { glyphs })
    }

    pub fn glyph(&self, ch: u8) -> Option<&FontGlyph> {
        self.glyphs.get(ch as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn parses_retail_font_met_with_dll_fixups() {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        assert!(std::path::Path::new(data).exists(), "needs the game files");
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82/font.met");
        if !path.is_file() {
            return;
        }
        let bytes = std::fs::read(&path).expect("read font.met");
        assert_eq!(bytes.len(), 7172);
        let font = BitmapFontMetrics::parse(&bytes).expect("parse retail font.met");
        assert_eq!(font.glyphs.len(), 256);

        let g_space = font.glyph(b' ').expect("space glyph");
        assert_eq!(g_space.width, 5.0);
        assert_eq!(g_space.height, 18.0);

        let g_a = font.glyph(b'A').expect("A glyph");
        assert_eq!(g_a.x_offset, -1.0);
        assert_eq!(g_a.width, 13.0);

        let g_w = font.glyph(b'W').expect("W glyph");
        assert_eq!(g_w.width, 13.0);
        let [u0, v_top, u1, v_bot] = g_w.uv_top_origin();
        assert!(u0 >= 0.0 && u1 > u0 && u1 <= 1.0);
        assert!(v_top >= 0.0 && v_bot > v_top && v_bot <= 1.0);
    }
}
