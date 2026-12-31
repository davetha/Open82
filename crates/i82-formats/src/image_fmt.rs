use std::borrow::Cow;

use image::{ColorType, ImageFormat};
use serde::Serialize;

use crate::{FormatError, Result};

const RIMF_HEADER_LEN: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DecodedImage {
    pub width: u32,
    pub height: u32,
    pub rgba8: Vec<u8>,
    pub has_alpha: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum RimfPixelFormat {
    Auto,
    Rgb555,
    Rgb565,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RimfImage {
    pub version: u32,
    pub width: u16,
    pub height: u16,
    pub pitch: u16,
    pub flags: u16,
    pub pixel_format: RimfPixelFormat,
    pub image: DecodedImage,
}

fn magic_display(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| {
            if b.is_ascii_graphic() || b == b' ' {
                b as char
            } else {
                '.'
            }
        })
        .collect()
}

fn expand_5bit(v: u16) -> u8 {
    let v = (v & 0x1f) as u8;
    (v << 3) | (v >> 2)
}

fn expand_6bit(v: u16) -> u8 {
    let v = (v & 0x3f) as u8;
    (v << 2) | (v >> 4)
}

fn parse_rim_header(data: &[u8], expected_magic: &[u8; 4]) -> Result<(u32, u16, u16, u16, u16)> {
    if data.len() < RIMF_HEADER_LEN {
        return Err(FormatError::UnexpectedEof {
            offset: 0,
            needed: RIMF_HEADER_LEN,
            len: data.len(),
        });
    }
    if &data[0..4] != expected_magic {
        return Err(FormatError::InvalidMagic {
            expected: magic_display(expected_magic),
            actual: magic_display(&data[0..4]),
        });
    }
    let version = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
    if version != 1 {
        return Err(FormatError::UnsupportedVersion {
            format: if expected_magic == b"ALPH" {
                "alph"
            } else {
                "rimf"
            },
            version,
        });
    }
    let width = u16::from_le_bytes([data[8], data[9]]);
    let height = u16::from_le_bytes([data[10], data[11]]);
    let pitch = u16::from_le_bytes([data[12], data[13]]);
    let flags = u16::from_le_bytes([data[14], data[15]]);
    Ok((version, width, height, pitch, flags))
}

impl RimfImage {
    pub fn parse(data: &[u8], pixel_format: RimfPixelFormat) -> Result<Self> {
        let (version, width, height, pitch, flags) = parse_rim_header(data, b"RIMF")?;
        let resolved_format = match pixel_format {
            RimfPixelFormat::Auto => match flags {
                0 => RimfPixelFormat::Rgb555,
                1 => RimfPixelFormat::Rgb565,
                other => {
                    return Err(FormatError::Parse {
                        format: "rimf",
                        message: format!("unrecognized RIMF flags value {other} for auto format"),
                    });
                }
            },
            explicit => explicit,
        };

        let row_bytes = (width as usize).checked_mul(2).ok_or(FormatError::Parse {
            format: "rimf",
            message: "width overflow".to_string(),
        })?;
        let pitch_usize = pitch as usize;
        let height_usize = height as usize;
        if pitch_usize < row_bytes {
            return Err(FormatError::Parse {
                format: "rimf",
                message: format!("pitch {pitch_usize} smaller than row byte width {row_bytes}"),
            });
        }
        let needed = RIMF_HEADER_LEN
            .checked_add(
                pitch_usize
                    .checked_mul(height_usize)
                    .ok_or(FormatError::Parse {
                        format: "rimf",
                        message: "pixel buffer size overflow".to_string(),
                    })?,
            )
            .ok_or(FormatError::Parse {
                format: "rimf",
                message: "total size overflow".to_string(),
            })?;
        if data.len() < needed {
            return Err(FormatError::UnexpectedEof {
                offset: RIMF_HEADER_LEN,
                needed: needed - RIMF_HEADER_LEN,
                len: data.len(),
            });
        }

        let mut rgba8 = Vec::with_capacity((width as usize) * height_usize * 4);
        for y in 0..height_usize {
            let row_start = RIMF_HEADER_LEN + y * pitch_usize;
            let row = &data[row_start..row_start + row_bytes];
            for &px_bytes in row.as_chunks::<2>().0 {
                let px = u16::from_le_bytes(px_bytes);
                let (r, g, b) = match resolved_format {
                    RimfPixelFormat::Rgb555 | RimfPixelFormat::Auto => {
                        (expand_5bit(px >> 10), expand_5bit(px >> 5), expand_5bit(px))
                    }
                    RimfPixelFormat::Rgb565 => {
                        (expand_5bit(px >> 11), expand_6bit(px >> 5), expand_5bit(px))
                    }
                };
                rgba8.extend_from_slice(&[r, g, b, 255]);
            }
        }

        Ok(Self {
            version,
            width,
            height,
            pitch,
            flags,
            pixel_format: resolved_format,
            image: DecodedImage {
                width: width as u32,
                height: height as u32,
                rgba8,
                has_alpha: false,
            },
        })
    }
}

pub fn parse_rimf(data: &[u8], pixel_format: RimfPixelFormat) -> Result<DecodedImage> {
    if data.len() >= 4 && &data[0..4] == b"ALPH" {
        return parse_alph(data);
    }
    RimfImage::parse(data, pixel_format).map(|rim| rim.image)
}

pub fn parse_alph(data: &[u8]) -> Result<DecodedImage> {
    let (_version, width, height, pitch, _flags) = parse_rim_header(data, b"ALPH")?;
    let width_usize = width as usize;
    let height_usize = height as usize;
    let pitch_usize = pitch as usize;
    if pitch_usize < width_usize {
        return Err(FormatError::Parse {
            format: "alph",
            message: format!("pitch {pitch_usize} smaller than width {width_usize}"),
        });
    }
    let needed = RIMF_HEADER_LEN
        .checked_add(
            pitch_usize
                .checked_mul(height_usize)
                .ok_or(FormatError::Parse {
                    format: "alph",
                    message: "alpha buffer size overflow".to_string(),
                })?,
        )
        .ok_or(FormatError::Parse {
            format: "alph",
            message: "total size overflow".to_string(),
        })?;
    if data.len() < needed {
        return Err(FormatError::UnexpectedEof {
            offset: RIMF_HEADER_LEN,
            needed: needed - RIMF_HEADER_LEN,
            len: data.len(),
        });
    }

    let mut rgba8 = Vec::with_capacity(width_usize * height_usize * 4);
    for y in 0..height_usize {
        let row_start = RIMF_HEADER_LEN + y * pitch_usize;
        let row = &data[row_start..row_start + width_usize];
        for &alpha in row {
            rgba8.extend_from_slice(&[255, 255, 255, alpha]);
        }
    }

    Ok(DecodedImage {
        width: width as u32,
        height: height as u32,
        rgba8,
        has_alpha: true,
    })
}

fn color_type_has_alpha(ct: ColorType) -> bool {
    matches!(
        ct,
        ColorType::Rgba8
            | ColorType::La8
            | ColorType::Rgba16
            | ColorType::La16
            | ColorType::Rgba32F
    )
}

pub fn decode_bmp(data: &[u8]) -> Result<DecodedImage> {
    let img = image::load_from_memory_with_format(data, ImageFormat::Bmp)?;
    let has_alpha = color_type_has_alpha(img.color());
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(DecodedImage {
        width,
        height,
        rgba8: rgba.into_raw(),
        has_alpha,
    })
}

pub fn decode_tga(data: &[u8]) -> Result<DecodedImage> {
    if data.len() < 18 {
        return Err(FormatError::UnexpectedEof {
            offset: 0,
            needed: 18,
            len: data.len(),
        });
    }
    let bpp = data[16];
    let descriptor = data[17];
    let patched_alpha = bpp == 32 && (descriptor & 0x0f) == 0;
    let buf: Cow<'_, [u8]> = if patched_alpha {
        let mut owned = data.to_vec();
        owned[17] = (descriptor & 0xf0) | 8;
        Cow::Owned(owned)
    } else {
        Cow::Borrowed(data)
    };

    let img = image::load_from_memory_with_format(&buf, ImageFormat::Tga)?;
    let has_alpha = patched_alpha || color_type_has_alpha(img.color());
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(DecodedImage {
        width,
        height,
        rgba8: rgba.into_raw(),
        has_alpha,
    })
}

pub fn decode_texture_by_ext(name: &str, data: &[u8]) -> Result<DecodedImage> {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "bmp" => decode_bmp(data),
        "tga" => decode_tga(data),
        "rim" => parse_rimf(data, RimfPixelFormat::Auto),
        "alp" | "alf" => parse_alph(data),
        "png" => {
            let img = image::load_from_memory_with_format(data, ImageFormat::Png)?;
            let has_alpha = color_type_has_alpha(img.color());
            let rgba = img.to_rgba8();
            let (width, height) = rgba.dimensions();
            Ok(DecodedImage {
                width,
                height,
                rgba8: rgba.into_raw(),
                has_alpha,
            })
        }
        other => Err(FormatError::Parse {
            format: "image",
            message: format!("unsupported image extension {other:?} for {name:?}"),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};

    fn game_data_path(rel: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.game-data/i82")
            .join(rel)
    }

    fn read_zfs3(path: &Path) -> HashMap<String, Vec<u8>> {
        let data = std::fs::read(path).expect("failed to read ZFS3 archive");
        assert!(data.len() >= 28 && &data[0..4] == b"ZFS3");
        let files_per_block = u32::from_le_bytes(data[12..16].try_into().unwrap()) as usize;
        let first_block = u32::from_le_bytes(data[24..28].try_into().unwrap()) as usize;

        let mut entries = HashMap::new();
        let mut block_off = first_block;
        while block_off != 0 && block_off < data.len() {
            let next_block =
                u32::from_le_bytes(data[block_off..block_off + 4].try_into().unwrap()) as usize;
            let mut off = block_off + 4;
            for _ in 0..files_per_block {
                if off + 36 > data.len() {
                    break;
                }
                let raw_name = &data[off..off + 16];
                let nul = raw_name.iter().position(|&b| b == 0).unwrap_or(16);
                let name: String = raw_name[..nul].iter().map(|&b| b as char).collect();
                let file_off =
                    u32::from_le_bytes(data[off + 16..off + 20].try_into().unwrap()) as usize;
                let file_size =
                    u32::from_le_bytes(data[off + 24..off + 28].try_into().unwrap()) as usize;
                off += 36;
                if !name.is_empty() && file_size > 0 && file_off > 0 {
                    entries.insert(name, data[file_off..file_off + file_size].to_vec());
                }
            }
            block_off = next_block;
        }
        entries
    }

    #[test]
    fn parse_synthetic_rimf_and_alph() {
        let mut rim555 = Vec::new();
        rim555.extend_from_slice(b"RIMF");
        rim555.extend_from_slice(&1u32.to_le_bytes());
        rim555.extend_from_slice(&2u16.to_le_bytes());
        rim555.extend_from_slice(&1u16.to_le_bytes());
        rim555.extend_from_slice(&4u16.to_le_bytes());
        rim555.extend_from_slice(&0u16.to_le_bytes());
        rim555.extend_from_slice(&(0x1fu16 << 10).to_le_bytes());
        rim555.extend_from_slice(&0x1fu16.to_le_bytes());

        let parsed = RimfImage::parse(&rim555, RimfPixelFormat::Auto).unwrap();
        assert_eq!(parsed.pixel_format, RimfPixelFormat::Rgb555);
        assert_eq!(parsed.image.width, 2);
        assert_eq!(parsed.image.height, 1);
        assert!(!parsed.image.has_alpha);
        assert_eq!(parsed.image.rgba8, vec![255, 0, 0, 255, 0, 0, 255, 255]);

        let mut rim565 = Vec::new();
        rim565.extend_from_slice(b"RIMF");
        rim565.extend_from_slice(&1u32.to_le_bytes());
        rim565.extend_from_slice(&1u16.to_le_bytes());
        rim565.extend_from_slice(&1u16.to_le_bytes());
        rim565.extend_from_slice(&2u16.to_le_bytes());
        rim565.extend_from_slice(&1u16.to_le_bytes());
        rim565.extend_from_slice(&(0x3fu16 << 5).to_le_bytes());

        let img565 = parse_rimf(&rim565, RimfPixelFormat::Auto).unwrap();
        assert_eq!(img565.rgba8, vec![0, 255, 0, 255]);

        let mut alph = Vec::new();
        alph.extend_from_slice(b"ALPH");
        alph.extend_from_slice(&1u32.to_le_bytes());
        alph.extend_from_slice(&2u16.to_le_bytes());
        alph.extend_from_slice(&1u16.to_le_bytes());
        alph.extend_from_slice(&4u16.to_le_bytes());
        alph.extend_from_slice(&0u16.to_le_bytes());
        alph.extend_from_slice(&[0u8, 128u8, 0, 0]);

        let mask = parse_rimf(&alph, RimfPixelFormat::Auto).unwrap();
        assert!(mask.has_alpha);
        assert_eq!(mask.width, 2);
        assert_eq!(mask.height, 1);
        assert_eq!(mask.rgba8, vec![255, 255, 255, 0, 255, 255, 255, 128]);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn decode_all_shipped_ui555_and_ui565_rims() {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        assert!(std::path::Path::new(data).exists(), "needs the game files");
        let p555 = game_data_path("Data/Shell/ui555.zfs");
        let p565 = game_data_path("Data/Shell/ui565.zfs");
        if !p555.exists() || !p565.exists() {
            return;
        }
        let ui555 = read_zfs3(&p555);
        let ui565 = read_zfs3(&p565);
        assert_eq!(ui555.len(), 374);
        assert_eq!(ui565.len(), 374);

        for (name, bytes) in &ui555 {
            let rim = RimfImage::parse(bytes, RimfPixelFormat::Auto)
                .unwrap_or_else(|e| panic!("ui555/{name} failed: {e}"));
            assert_eq!(rim.flags, 0);
            assert_eq!(rim.pixel_format, RimfPixelFormat::Rgb555);
            assert_eq!(
                rim.image.rgba8.len(),
                (rim.image.width as usize) * (rim.image.height as usize) * 4
            );
            let explicit = parse_rimf(bytes, RimfPixelFormat::Rgb555).unwrap();
            assert_eq!(explicit, rim.image);
        }

        for (name, bytes) in &ui565 {
            let rim = RimfImage::parse(bytes, RimfPixelFormat::Auto)
                .unwrap_or_else(|e| panic!("ui565/{name} failed: {e}"));
            assert_eq!(rim.flags, 1);
            assert_eq!(rim.pixel_format, RimfPixelFormat::Rgb565);
            assert_eq!(
                rim.image.rgba8.len(),
                (rim.image.width as usize) * (rim.image.height as usize) * 4
            );
            let explicit = parse_rimf(bytes, RimfPixelFormat::Rgb565).unwrap();
            assert_eq!(explicit, rim.image);
        }

        let a = parse_rimf(&ui555["bbut0.rim"], RimfPixelFormat::Auto).unwrap();
        let b = parse_rimf(&ui565["bbut0.rim"], RimfPixelFormat::Auto).unwrap();
        assert_eq!((a.width, a.height), (b.width, b.height));
        for (pa, pb) in a
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .zip(b.rgba8.as_chunks::<4>().0)
        {
            assert_eq!(pa[0], pb[0]);
            assert!(pa[1].abs_diff(pb[1]) <= 4);
            assert_eq!(pa[2], pb[2]);
            assert_eq!(pa[3], 255);
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn decode_all_shipped_bmps_tgas_and_paintjobs() {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        assert!(std::path::Path::new(data).exists(), "needs the game files");
        let bmp_zfs = game_data_path("bmp.zfs");
        let tga_zfs = game_data_path("tga.zfs");
        let paint_dir = game_data_path("paint");
        if !bmp_zfs.exists() || !tga_zfs.exists() || !paint_dir.exists() {
            return;
        }

        let bmps = read_zfs3(&bmp_zfs);
        assert_eq!(bmps.len(), 795);
        for (name, bytes) in &bmps {
            let img = decode_texture_by_ext(name, bytes)
                .unwrap_or_else(|e| panic!("bmp.zfs/{name} failed: {e}"));
            assert!(img.width > 0 && img.height > 0);
            assert_eq!(
                img.rgba8.len(),
                (img.width as usize) * (img.height as usize) * 4
            );
        }

        let tgas = read_zfs3(&tga_zfs);
        assert_eq!(tgas.len(), 487);
        for (name, bytes) in &tgas {
            let img = decode_texture_by_ext(name, bytes)
                .unwrap_or_else(|e| panic!("tga.zfs/{name} failed: {e}"));
            assert!(img.width > 0 && img.height > 0);
            assert_eq!(
                img.rgba8.len(),
                (img.width as usize) * (img.height as usize) * 4
            );
        }

        let fence = decode_tga(&tgas["atclfnc1.tga"]).unwrap();
        assert!(fence.has_alpha);
        let min_a = fence
            .rgba8
            .iter()
            .skip(3)
            .step_by(4)
            .copied()
            .min()
            .unwrap();
        let max_a = fence
            .rgba8
            .iter()
            .skip(3)
            .step_by(4)
            .copied()
            .max()
            .unwrap();
        assert_eq!(min_a, 0);
        assert_eq!(max_a, 255);

        let mut paint_count = 0usize;
        for entry in std::fs::read_dir(&paint_dir).unwrap() {
            let path = entry.unwrap().path();
            if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("tga"))
            {
                let name = path.file_name().unwrap().to_string_lossy();
                let bytes = std::fs::read(&path).unwrap();
                let img = decode_texture_by_ext(&name, &bytes)
                    .unwrap_or_else(|e| panic!("paint/{name} failed: {e}"));
                assert!(img.width > 0 && img.height > 0);
                assert_eq!(
                    img.rgba8.len(),
                    (img.width as usize) * (img.height as usize) * 4
                );
                paint_count += 1;
            }
        }
        assert!(
            paint_count >= 32,
            "expected at least 32 paint/*.tga, got {paint_count}"
        );
    }
}
