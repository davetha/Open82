use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use i82_formats::font::BitmapFontMetrics;
use i82_formats::image_fmt::{decode_bmp, decode_tga};
use i82_sim::modes::GameMode;
use i82_sim::pedestrian::ControlMode;
use i82_sim::weapons::WeaponClass;
use i82_sim::{CameraMode, HudSnapshot, RadarBlipKind};
use i82_vfs::VfsProvider;

const MAX_RADAR_BLIPS: usize = 64;
const MAP_OVERLAY_PX: f32 = 256.0;
const MAP_FRAME_PX: f32 = 24.0;
/// Side of the map panel at 640x480 (0x1014b1f7).
const MAP_PANEL_PX: f32 = MAP_OVERLAY_PX + MAP_FRAME_PX * 2.0;
const MAX_OBJECTIVE_ROWS: usize = 16;
const OBJECTIVE_TEXT_SCALE: f32 = 0.7;
const MAP_MARGIN_COMPRESSION_PX: f32 = 13.0;
const MAX_WEAPON_ROWS: usize = 8;
const MAX_SPECIAL_ROWS: usize = 5;
const MAX_SHIELD_SLOTS: usize = 6;
const MAX_WORLD_LABELS: usize = 16;
const LENS_FLARE_GHOST_COUNT: usize = 7;
/// Lamps that throw ghosts at the same time. The sun of Enhanced graphics takes one more set.
pub const MAX_LAMP_FLARES: usize = 4;

/// Retail DLL `0x1008b8dd..0x1008bf22` + `0x1008ca6a..0x1008cb65` (R6):
/// exact 7 lens-flare ghosts along the line from screen center through the sun/light flare:
/// `(axis_pos, size_mult, [r, g, b])`.
pub const RETAIL_LENS_FLARE_GHOSTS: [(f32, f32, [f32; 3]); LENS_FLARE_GHOST_COUNT] = [
    (2.0, 0.25, [0.75, 0.75, 1.0]),
    (1.5, 0.50, [0.75, 1.0, 0.75]),
    (0.75, 0.67, [1.0, 0.75, 0.75]),
    (0.25, 1.00, [0.75, 0.75, 1.0]),
    (-0.75, 0.50, [1.0, 0.75, 0.75]),
    (-1.0, 0.50, [0.75, 0.75, 1.0]),
    (-2.0, 0.25, [0.75, 1.0, 0.75]),
];

#[derive(Resource, Default, Clone)]
pub struct HudArtwork {
    pub loaded_level: String,
    pub radar_map: Option<Handle<Image>>,
    pub radar_ring: Option<Handle<Image>>,
    pub radar_sweep: Option<Handle<Image>>,
    pub user_blip: Option<Handle<Image>>,
    pub reticle: Option<Handle<Image>>,
    pub lock_graf: Option<Handle<Image>>,
    pub target_rect: Option<Handle<Image>>,
    pub target_arrow: Option<Handle<Image>>,
    pub target_shield: Option<Handle<Image>>,
    pub life_bar: Option<Handle<Image>>,
    pub gauge_dial: Option<Handle<Image>>,
    pub speed_gauge_dial: Option<Handle<Image>>,
    pub mph_caption: Option<Handle<Image>>,
    pub rpm_caption: Option<Handle<Image>>,
    pub x100_caption: Option<Handle<Image>>,
    pub paint_splat: Option<Handle<Image>>,
    pub trout_icon: Option<Handle<Image>>,
    pub bitmap_font_image: Option<Handle<Image>>,
    /// Decoded top-origin 256×256 RGBA bytes of retail `font.tga` for `font.met` HUD rasterization (H1/M1).
    pub bitmap_font_rgba: Option<Vec<u8>>,
    pub bitmap_font_metrics: Option<BitmapFontMetrics>,
    pub digits: [Option<Handle<Image>>; 10],
    pub internal_icons: [Option<Handle<Image>>; 4],
    pub threat_icons: [Option<Handle<Image>>; 4],
    pub weapon_icons: HashMap<u8, Handle<Image>>,
    pub special_icons: HashMap<u8, Handle<Image>>,
    /// Retail DLL 0x102757c4: glowing radial weapon/special selection indicator (`wpselect.tga`).
    pub weapon_select: Option<Handle<Image>>,
    /// Retail DLL 0x1027545c / 0x1027546c: mission objective checkboxes (`chckm_on.tga` / `chckmoff.tga`).
    pub obj_check_on: Option<Handle<Image>>,
    pub obj_check_off: Option<Handle<Image>>,
    /// Retail DLL 0x1014801d / 0x10149b4d: HUD scoreboard & [M] wireframe map translucent frame (`textbg.tga` / `textbg2.tga`).
    pub text_bg: Option<Handle<Image>>,
    pub text_bg2: Option<Handle<Image>>,
    /// `x_mirror.tga`, a mirror frame on the disc that the original never draws.
    pub mirror_frame: Option<Handle<Image>>,
    /// Retail DLL 0x10275788: 7 yellow shield icons from left columns of `shldicon.bmp` (32x32 inset 1px).
    pub shield_icons: HashMap<u8, Handle<Image>>,
    /// Retail DLL 0x1008ca6a (R6): `lffwhite.tga` soft halo texture for the 7 screen-space lens-flare ghosts.
    pub lens_flare_ghost: Option<Handle<Image>>,
}

fn load_radar_sweep_centered(
    name: &str,
    vfs: &dyn VfsProvider,
    images: &mut Assets<Image>,
) -> Option<Handle<Image>> {
    let bytes = vfs.read_bytes(name).ok()?;
    let decoded = decode_tga(&bytes).ok()?;
    let sw = decoded.width as usize;
    let sh = decoded.height as usize;
    if sw == 0 || sh == 0 {
        return None;
    }
    let cw = sw * 2;
    let ch = sh * 2;
    let max_r = (sw.min(sh) as f32) * 0.94;
    let mut canvas = vec![0u8; cw * ch * 4];
    for y in 0..sh {
        for x in 0..sw {
            // The picture turns about its top left corner. Its bright edge is the top row, and
            // flipping it into the upper right quarter makes that edge lead clockwise.
            let dx = x as f32 + 0.5;
            let dy = y as f32 + 0.5;
            if dx * dx + dy * dy > max_r * max_r {
                continue;
            }
            let src = (y * sw + x) * 4;
            let r = decoded.rgba8[src];
            let g = decoded.rgba8[src + 1];
            let b = decoded.rgba8[src + 2];
            let luma = r.max(g).max(b);
            if luma < 12 {
                continue;
            }
            let dst = ((sh - 1 - y) * cw + sw + x) * 4;
            // The original adds the picture to the screen: brightness is coverage.
            // 0x1014e50c gives it the green 0xFF00FF40.
            canvas[dst..dst + 4].copy_from_slice(&[0, 255, 64, luma]);
        }
    }
    let img = Image::new(
        Extent3d {
            width: cw as u32,
            height: ch as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        canvas,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    Some(images.add(img))
}

fn slice_bmp_icon(
    rgba: &[u8],
    sheet_dims: (usize, usize),
    rect: [usize; 4],
    images: &mut Assets<Image>,
) -> Option<Handle<Image>> {
    let (sheet_w, sheet_h) = sheet_dims;
    let [x0, y0, w, h] = rect;
    if x0 + w > sheet_w || y0 + h > sheet_h {
        return None;
    }
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let s = ((y0 + y) * sheet_w + (x0 + x)) * 4;
            let d = (y * w + x) * 4;
            let r = rgba[s];
            let g = rgba[s + 1];
            let b = rgba[s + 2];
            let luma = r.max(g).max(b);
            out[d] = r;
            out[d + 1] = g;
            out[d + 2] = b;
            out[d + 3] = if luma < 14 { 0 } else { 255 };
        }
    }
    let img = Image::new(
        Extent3d {
            width: w as u32,
            height: h as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        out,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    Some(images.add(img))
}

/// Retail HUD numeric ammo formatter.
/// Wave 108A aligned Cutting Laser (`0x101a40e4` / `0x101a5321..0x101a5458`), Flame Thrower
/// (`0x101ab2c9`), Oil/Fire Droppers (`0x101b3ca0`), and L.A.R.S. (`0x101b228a`) directly to
/// retail's integer display gauges (`200`, `480`, `560`, `320`, `0..=5`), so every weapon displays
/// its exact simulation integer `ammo` verbatim.
pub fn hud_display_ammo(_class: WeaponClass, ammo: u32, _max_ammo: u32) -> u32 {
    ammo
}

/// Exact 27-slot weapon HUD icon index matching retail `i82sim.unpacked.dll`
/// (`0x1027a2e0` cockpit-name table -> `0x10275718` sheet cell table):
/// - `0..=15`  -> `wpnicon1.bmp` (`col = slot / 8`, `row = slot % 8`, 64×16 px)
/// - `16..=26` -> `wpnicon2.bmp` (`col = (slot - 16) / 8`, `row = (slot - 16) % 8`, 64×16 px)
pub fn retail_weapon_icon_slot(slot: &i82_sim::weapons::WeaponSlot) -> u8 {
    let id = slot.id.to_ascii_lowercase();
    let name = slot.display_name.to_ascii_lowercase();
    let tur = slot.turreted || id.starts_with("turreted_") || name.starts_with("turreted");
    match slot.class {
        WeaponClass::Slug => {
            let is_heavy = id.contains("heavy") || name.contains("heavy");
            match (is_heavy, tur) {
                (false, false) => 0, // gmlight1  -> wpnicon1 (0, 0)
                (false, true) => 1,  // gmlightt  -> wpnicon1 (0, 16)
                (true, false) => 2,  // gmheavy1  -> wpnicon1 (0, 32)
                (true, true) => 3,   // gmheavyt  -> wpnicon1 (0, 48)
            }
        }
        WeaponClass::Cannon => {
            if tur {
                5
            } else {
                4
            }
        } // gccannon / gccannot -> wpnicon1 (0, 64/80)
        WeaponClass::Rocket | WeaponClass::BouncingMissile => {
            if tur {
                7
            } else {
                6
            }
        } // grlfirit / grlfirtt -> wpnicon1 (0, 96/112)
        WeaponClass::IrMissile => {
            if tur {
                9
            } else {
                8
            }
        } // grlirmis / grlirmit -> wpnicon1 (64, 0/16)
        WeaponClass::RadarMissile => {
            if tur {
                11
            } else {
                10
            }
        } // grradmis / grradmit -> wpnicon1 (64, 32/48)
        WeaponClass::Laser => {
            if tur {
                13
            } else {
                12
            }
        } // gculaser / gclasert -> wpnicon1 (64, 64/80)
        WeaponClass::ContactCutters => 14, // gcarbide  -> wpnicon1 (64, 96)
        WeaponClass::ContactBumper => 15,  // gbumper1  -> wpnicon1 (64, 112)
        WeaponClass::Flame | WeaponClass::AcidThrower => {
            if tur {
                17
            } else {
                16
            }
        } // gflthro1 / gflthrot -> wpnicon2 (0, 0/16)
        WeaponClass::Mortar => 18,         // gmortar1  -> wpnicon2 (0, 32)
        WeaponClass::KarpoonMagma => 19,   // gmakarpo  -> wpnicon2 (0, 48)
        WeaponClass::KarpoonChip => 20,    // gchipkpo  -> wpnicon2 (0, 64)
        WeaponClass::KarpoonHavik => 21,   // ghakarpo  -> wpnicon2 (0, 80)
        WeaponClass::DropperFire => 22,    // gdfirdrp  -> wpnicon2 (0, 96)
        WeaponClass::DropperMine | WeaponClass::DropperPopUpMine => 23, // gdmindrp  -> wpnicon2 (0, 112)
        WeaponClass::DropperOil => 24, // gdoildrp  -> wpnicon2 (64, 0)
        WeaponClass::DropperPaint | WeaponClass::DropperSmoke => 25, // gdpspray  -> wpnicon2 (64, 16)
        WeaponClass::OrbitalUplink => 26, // guplink1  -> wpnicon2 (64, 32)
        _ => 0,
    }
}

fn special_icon_key(class: WeaponClass) -> u8 {
    // Exact shldicon.bmp right-column row order (top to bottom): SuCCLeR, Chaff, Flare, Fire-X, N2O
    match class {
        WeaponClass::SpecialSuccler => 0,
        WeaponClass::SpecialChaff => 1,
        WeaponClass::SpecialFlare => 2,
        WeaponClass::SpecialExtinguisher => 3,
        WeaponClass::SpecialNo2 => 4,
        _ => 4,
    }
}

pub fn flip_rgba_horizontal(rgba: &mut [u8], width: usize, height: usize) {
    if width <= 1 || height == 0 || rgba.len() < width * height * 4 {
        return;
    }
    for y in 0..height {
        let row_start = y * width * 4;
        for x in 0..(width / 2) {
            let left = row_start + x * 4;
            let right = row_start + (width - 1 - x) * 4;
            for c in 0..4 {
                rgba.swap(left + c, right + c);
            }
        }
    }
}

fn load_ui_image(
    name: &str,
    vfs: &dyn VfsProvider,
    images: &mut Assets<Image>,
    force_opaque: bool,
) -> Option<Handle<Image>> {
    let bytes = vfs.read_bytes(name).ok()?;
    let low = name.to_ascii_lowercase();
    let decoded = if low.ends_with(".tga") {
        decode_tga(&bytes).ok()?
    } else if low.ends_with(".bmp") {
        decode_bmp(&bytes).ok()?
    } else {
        return None;
    };
    let mut rgba = decoded.rgba8;
    if force_opaque {
        for px in rgba.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
    }
    let img = Image::new(
        Extent3d {
            width: decoded.width,
            height: decoded.height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    Some(images.add(img))
}

impl HudArtwork {
    pub fn load_for_level(
        level_name: &str,
        vfs: &dyn VfsProvider,
        images: &mut Assets<Image>,
    ) -> Self {
        let stem = level_name
            .trim_end_matches(".msa")
            .trim_end_matches(".MSA")
            .to_ascii_lowercase();
        let radar_map = load_ui_image(&format!("{stem}.tga"), vfs, images, true)
            .or_else(|| load_ui_image("no_map.tga", vfs, images, true));

        let digits =
            std::array::from_fn(|d| load_ui_image(&format!("zlogtfn{d}.tga"), vfs, images, false));

        let mut weapon_icons = HashMap::new();
        if let Ok(b1) = vfs.read_bytes("wpnicon1.bmp")
            && let Ok(d1) = decode_bmp(&b1)
        {
            let sw = d1.width as usize;
            let sh = d1.height as usize;
            // Exact DLL 0x10275718 layout: 16 cells (2 cols x 8 rows, 64x16 px)
            for slot in 0..16u8 {
                let x0 = ((slot / 8) as usize) * 64;
                let y0 = ((slot % 8) as usize) * 16;
                if let Some(h) = slice_bmp_icon(&d1.rgba8, (sw, sh), [x0 + 1, y0, 62, 15], images) {
                    weapon_icons.insert(slot, h);
                }
            }
        }
        let mut mph_caption = None;
        let mut rpm_caption = None;
        let mut x100_caption = None;
        if let Ok(b2) = vfs.read_bytes("wpnicon2.bmp")
            && let Ok(d2) = decode_bmp(&b2)
        {
            let sw = d2.width as usize;
            let sh = d2.height as usize;
            // Exact DLL 0x10275718 layout: slots 16..=26 (8 left col + 3 right col, 64x16 px)
            for slot in 16..=26u8 {
                let local = slot - 16;
                let x0 = ((local / 8) as usize) * 64;
                let y0 = ((local % 8) as usize) * 16;
                if let Some(h) = slice_bmp_icon(&d2.rgba8, (sw, sh), [x0 + 1, y0, 62, 15], images) {
                    weapon_icons.insert(slot, h);
                }
            }
            // Audit-verified 0x10152e70 retail gauge caption rects in 128x128 wpnicon2.bmp
            mph_caption = slice_bmp_icon(&d2.rgba8, (sw, sh), [65, 101, 28, 11], images);
            rpm_caption = slice_bmp_icon(&d2.rgba8, (sw, sh), [65, 116, 23, 10], images);
            x100_caption = slice_bmp_icon(&d2.rgba8, (sw, sh), [91, 116, 25, 10], images);
        }
        let mut special_icons = HashMap::new();
        let mut shield_icons = HashMap::new();
        if let Ok(bs) = vfs.read_bytes("shldicon.bmp")
            && let Ok(ds) = decode_bmp(&bs)
        {
            let sw = ds.width as usize;
            let sh = ds.height as usize;
            // Right column of shldicon.bmp holds the 5 orange special icons, inside a black edge.
            for idx in 0..5u8 {
                let y0 = (idx as usize) * 25;
                if let Some(h) = slice_bmp_icon(&ds.rgba8, (sw, sh), [65, y0 + 1, 49, 25], images) {
                    special_icons.insert(idx, h);
                }
            }
            // S1 (DLL 0x10157138 / 0x10275788): left two 32x32 columns (inset 1px -> 30x30) hold 7 yellow shield icons
            for idx in 0..7u8 {
                let col = (idx & 1) as usize;
                let row = (idx >> 1) as usize;
                let x0 = col * 32 + 1;
                let y0 = row * 32 + 1;
                if let Some(h) = slice_bmp_icon(&ds.rgba8, (sw, sh), [x0, y0, 30, 30], images) {
                    shield_icons.insert(idx, h);
                }
            }
        }

        let gauge_dial = load_ui_image("zlogtmtr.tga", vfs, images, false);

        let bitmap_font_rgba = vfs
            .read_bytes("font.tga")
            .ok()
            .and_then(|b| decode_tga(&b).ok())
            .filter(|img| img.width == 256 && img.height == 256 && img.rgba8.len() == 256 * 256 * 4)
            .map(|img| img.rgba8);

        Self {
            loaded_level: stem,
            radar_map,
            radar_ring: load_ui_image("zr8dt001.tga", vfs, images, false),
            radar_sweep: load_radar_sweep_centered("zr8dt002.tga", vfs, images),
            user_blip: load_ui_image("userblip.tga", vfs, images, false),
            reticle: load_ui_image("reticle.tga", vfs, images, false),
            lock_graf: load_ui_image("lockgraf.tga", vfs, images, false),
            // 4-corner lock bracket sprite (t_rect3.tga is the L-bracket; target_t.tga is a full square)
            target_rect: load_ui_image("t_rect3.tga", vfs, images, false)
                .or_else(|| load_ui_image("target_t.tga", vfs, images, false)),
            target_arrow: load_ui_image("t_arrow.tga", vfs, images, false),
            target_shield: load_ui_image("targshld.tga", vfs, images, false),
            life_bar: load_ui_image("life_bar.bmp", vfs, images, true),
            speed_gauge_dial: gauge_dial.clone(),
            gauge_dial,
            mph_caption,
            rpm_caption,
            x100_caption,
            // Retail DLL 0x1018cc1e..0x1018cc72: Paint Sprayer blits `splat1.tga` onto the
            // local windshield (`paintdmg.tga` is chassis damage decals, kept only as fallback).
            paint_splat: load_ui_image("splat1.tga", vfs, images, false)
                .or_else(|| load_ui_image("paintdmg.tga", vfs, images, false)),
            trout_icon: load_ui_image("trout.tga", vfs, images, false),
            bitmap_font_image: load_ui_image("font.tga", vfs, images, false),
            bitmap_font_rgba,
            bitmap_font_metrics: vfs
                .read_bytes("font.met")
                .ok()
                .and_then(|b| BitmapFontMetrics::parse(&b).ok()),
            digits,
            internal_icons: [
                load_ui_image("pvpgdtrs.bmp", vfs, images, true),
                load_ui_image("pvpgdngn.bmp", vfs, images, true),
                load_ui_image("pvpgdsps.bmp", vfs, images, true),
                load_ui_image("pvpgdbrk.bmp", vfs, images, true),
            ],
            // H5 (DLL PHYSICS_RE.md §11.2): retail right-side threat lamp order left-to-right is
            // acid (501), fire (535), radar (569), heat (603)
            threat_icons: [
                load_ui_image("pvpgacid.bmp", vfs, images, true),
                load_ui_image("pvpgafir.bmp", vfs, images, true),
                load_ui_image("pvpgrdr.bmp", vfs, images, true),
                load_ui_image("pvpgheat.bmp", vfs, images, true),
            ],
            weapon_icons,
            special_icons,
            weapon_select: load_ui_image("wpselect.tga", vfs, images, false),
            obj_check_on: load_ui_image("chckm_on.tga", vfs, images, false),
            obj_check_off: load_ui_image("chckmoff.tga", vfs, images, false),
            text_bg: load_ui_image("textbg.tga", vfs, images, false),
            text_bg2: load_ui_image("textbg2.tga", vfs, images, false),
            mirror_frame: load_ui_image("x_mirror.tga", vfs, images, false),
            shield_icons,
            lens_flare_ghost: load_lens_flare_ghost_image(vfs, images),
        }
    }
}

fn load_lens_flare_ghost_image(
    vfs: &dyn VfsProvider,
    images: &mut Assets<Image>,
) -> Option<Handle<Image>> {
    let bytes = vfs.read_bytes("lffwhite.tga").ok()?;
    let decoded = decode_tga(&bytes).ok()?;
    let w = decoded.width;
    let h = decoded.height;
    if w == 0 || h == 0 || decoded.rgba8.len() < (w * h * 4) as usize {
        return None;
    }
    let mut out = vec![0u8; (w * h * 4) as usize];
    for px in 0..(w * h) as usize {
        let o = px * 4;
        let luma = decoded.rgba8[o]
            .max(decoded.rgba8[o + 1])
            .max(decoded.rgba8[o + 2]);
        // `lffwhite.tga` is a dark additive disc (center RGB 64, alpha 64); normalize its radial
        // falloff so UI alpha-blending preserves the smooth translucent retail ghost glow.
        let glow = ((luma as u16) * 4).min(255) as u8;
        out[o] = 255;
        out[o + 1] = 255;
        out[o + 2] = 255;
        out[o + 3] = glow;
    }
    Some(images.add(Image::new(
        Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        out,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )))
}

/// Retail DLL `0x1008ca6a..0x1008cb65` (R6): screen-space sun/light lens-flare ghost state.
#[derive(Resource, Clone, Debug)]
pub struct LensFlareOverlayState {
    pub enabled: bool,
    /// Normalized screen position `[0..1, 0..1]` of the unoccluded sun/light source.
    pub sun_screen_norm: Option<[f32; 2]>,
    /// Overall intensity `[0..1]` (modulated by camera look angle, occlusion, and daylight).
    pub intensity: f32,
    /// `(screen_norm, strength)` of the lamps near the camera, strongest first.
    pub lamps: Vec<([f32; 2], f32)>,
}

impl Default for LensFlareOverlayState {
    fn default() -> Self {
        Self {
            enabled: true,
            sun_screen_norm: None,
            intensity: 0.0,
            lamps: Vec::new(),
        }
    }
}

/// Retail HUD overlays fed by `i82-sim` / `i82-client` (`H4` score ticker, `H5` SALVAGE cash).
#[derive(Resource, Default, Clone, Debug)]
pub struct RetailHudOverlays {
    /// Periodic retail `simtext.txt` #1/#2/#3 score ticker string (`H4`).
    pub score_ticker: Option<String>,
    /// Large Scored-mode `SALVAGE $XX.XX` / `BAD FORM` / `TOTAL` banner (`H5`, `0x101402c0`).
    pub salvage_banner: Option<(String, Color)>,
    /// Separate `H5` SALVAGE top label line (`SALVAGE`, `BAD FORM`, `TOTAL`).
    pub salvage_label: Option<String>,
    /// Separate `H5` SALVAGE bottom amount line (`$2,500`, `-$500`, etc.).
    pub salvage_amount: Option<String>,
    /// Color tint for `H5` separate SALVAGE lines.
    pub salvage_color: Color,
}

/// Shared projected target geometry written by `i82-client` and read by `i82-ui` (`NH5`, `M1`).
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct RetailTargetOverlay {
    pub projected_radius_px: f32,
    pub label_y_offset_px: f32,
}

/// Computes the normalized screen position `(x, y)` and pixel size of retail ghost `idx` (`0..7`).
pub fn retail_lens_flare_ghost_rect(
    idx: usize,
    sun_screen_norm: [f32; 2],
    viewport_min_dim: f32,
) -> Option<([f32; 2], f32, [f32; 3])> {
    let &(axis_pos, size_mult, rgb) = RETAIL_LENS_FLARE_GHOSTS.get(idx)?;
    let dx = sun_screen_norm[0] - 0.5;
    let dy = sun_screen_norm[1] - 0.5;
    let gx = 0.5 + axis_pos * dx;
    let gy = 0.5 + axis_pos * dy;
    // 32 pixels on the original's 480 lines (`0x1008b973`).
    let size_px = viewport_min_dim * (32.0 / 480.0) * size_mult;
    Some(([gx, gy], size_px, rgb))
}

/// A single projected world-space floating label for multiplayer/melee cars, pedestrians,
/// and Capture the Trout bases (retail DLL `0x100c08d0`, `0x10096330`, `0x10075f30`).
#[derive(Clone, Debug)]
pub struct WorldNameLabel {
    pub text: String,
    pub screen_norm: [f32; 2],
    pub color: Color,
    pub font_size: f32,
    pub y_offset_px: f32,
}

#[derive(Resource, Default, Clone)]
pub struct WorldNameLabels {
    pub labels: Vec<WorldNameLabel>,
}

#[derive(Resource, Default)]
struct BitmapFontLineCache {
    entries: HashMap<String, (Handle<Image>, f32, f32)>,
}

/// Retail distance-scaled floating label height (approximating DLL `0x100c0b5d..0x100c0b73` clamp).
pub fn world_label_font_size(distance_m: f32) -> f32 {
    let d = distance_m.clamp(12.0, 220.0);
    let t = (d - 12.0) / (220.0 - 12.0);
    (17.0 - t * 6.5).clamp(10.5, 17.0)
}

/// Retail `simtext.txt` #64–#67 Capture the Trout base label & `0x1026d798` ARGB palette (`0x10075f30`).
pub fn ctt_base_label(team: i32) -> Option<(&'static str, Color)> {
    match team {
        1 => Some(("Blue Base", world_label_team_color(1))),
        2 => Some(("Red Base", world_label_team_color(2))),
        3 => Some(("Gold Base", world_label_team_color(3))),
        4 => Some(("Grey Base", world_label_team_color(4))),
        _ => None,
    }
}

/// Retail DLL `0x1026d798` stable ARGB palette for floating world name labels (`0x100c08d0`):
/// 0 = green `0xFF00BF00`, 1 = blue `0xFF2F2FFF`, 2 = red `0xFFEF0000`,
/// 3 = gold `0xFFEFD700`, 4 = grey `0xFFAFAFAF`.
pub fn world_label_team_color(palette_index: i32) -> Color {
    match palette_index {
        1 => Color::srgb_u8(0x2F, 0x2F, 0xFF),
        2 => Color::srgb_u8(0xEF, 0x00, 0x00),
        3 => Color::srgb_u8(0xEF, 0xD7, 0x00),
        4 => Color::srgb_u8(0xAF, 0xAF, 0xAF),
        _ => Color::srgb_u8(0x00, 0xBF, 0x00),
    }
}

fn measure_retail_font_run(text: &str, metrics: &BitmapFontMetrics) -> f32 {
    let mut w = 0.0_f32;
    for &b in text.as_bytes() {
        w += metrics.glyph(b).map(|g| g.width.max(3.0)).unwrap_or(6.0);
    }
    w
}

#[allow(clippy::too_many_arguments)]
fn blit_retail_font_run(
    text: &str,
    mut cursor_x: f32,
    out_w: usize,
    out_h: usize,
    buf: &mut [u8],
    metrics: &BitmapFontMetrics,
    atlas_rgba: &[u8],
) {
    for &b in text.as_bytes() {
        let Some(g) = metrics.glyph(b) else {
            cursor_x += 6.0;
            continue;
        };
        let adv = g.width.max(3.0);
        if b != b' ' {
            // Verified empirically against retail `font.tga`: `font.met` v0..v1 map directly to
            // top-origin RGBA rows (`'A'` is at v=[0.6875, 0.75] -> rows 176..191, upright).
            let sx0 = ((g.u0 * 256.0).floor() as i32).clamp(0, 255) as usize;
            let sy0 = ((g.v0 * 256.0).floor() as i32).clamp(0, 255) as usize;
            let sx1 = ((g.u1 * 256.0).ceil() as i32).clamp(0, 256) as usize;
            let sy1 = ((g.v1 * 256.0).ceil() as i32).clamp(0, 256) as usize;
            let gw = sx1.saturating_sub(sx0).min(16);
            let gh = sy1.saturating_sub(sy0).min(16);
            let base_x = (cursor_x + g.x_offset.clamp(-2.0, 2.0)).round() as i32;
            let base_y = (g.height - 16.0).round() as i32 - 2;
            for py in 0..gh {
                let dy_i = base_y + py as i32;
                if dy_i < 0 || (dy_i as usize) >= out_h {
                    continue;
                }
                let dy = dy_i as usize;
                for px in 0..gw {
                    let dx = base_x + px as i32;
                    if dx < 0 || (dx as usize) >= out_w {
                        continue;
                    }
                    let src_off = ((sy0 + py) * 256 + (sx0 + px)) * 4;
                    let r = atlas_rgba[src_off];
                    let gr = atlas_rgba[src_off + 1];
                    let bl = atlas_rgba[src_off + 2];
                    let a = atlas_rgba[src_off + 3];
                    let lum = r.max(gr).max(bl);
                    let alpha = a.min(lum);
                    if alpha < 16 {
                        continue;
                    }
                    let sh_x = (dx as usize) + 1;
                    let sh_y = dy + 1;
                    if sh_x < out_w && sh_y < out_h {
                        let sh_off = (sh_y * out_w + sh_x) * 4;
                        let sh_a = ((alpha as u16 * 210) / 255) as u8;
                        if buf[sh_off + 3] < sh_a {
                            buf[sh_off] = 0;
                            buf[sh_off + 1] = 0;
                            buf[sh_off + 2] = 0;
                            buf[sh_off + 3] = sh_a;
                        }
                    }
                    let dst_off = (dy * out_w + dx as usize) * 4;
                    buf[dst_off] = 255;
                    buf[dst_off + 1] = 255;
                    buf[dst_off + 2] = 255;
                    buf[dst_off + 3] = buf[dst_off + 3].max(alpha);
                }
            }
        }
        cursor_x += adv;
    }
}

fn split_tabular_tail(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i] == b' ' {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let start = i;
        while i < bytes.len() {
            if bytes[i] == b' ' && i + 1 < bytes.len() && bytes[i + 1] == b' ' {
                break;
            }
            i += 1;
        }
        let tok = s[start..i].trim();
        if !tok.is_empty() {
            out.push(tok);
        }
    }
    out
}

fn tabular_stops(columns: usize) -> &'static [f32] {
    match columns {
        5 => &[492.0, 578.0, 652.0, 724.0, 804.0],
        4 => &[512.0, 608.0, 706.0, 804.0],
        3 => &[544.0, 678.0, 804.0],
        _ => &[520.0, 616.0, 712.0, 804.0],
    }
}

/// Where the lone "(5)" of a score sheet ends: as many blanks follow it as the sheet has columns,
/// and only Capture the Trout, the one where it ends at 57, has it under the second.
fn limit_line_stop(line: &str) -> Option<f32> {
    let shown = line.trim_end();
    if !shown.trim_start().starts_with('(') || !shown.ends_with(')') {
        return None;
    }
    let column = usize::from(shown.len() == 57);
    tabular_stops(line.len() - shown.len()).get(column).copied()
}

/// Driver, car and numbers of a row. The lone limit is one text, however long.
fn tabular_cells(clean: &str, limit: bool) -> (&str, &str, Vec<&str>) {
    if limit {
        return ("", "", vec![clean.trim()]);
    }
    // A driver can be without a car name; the numbers still belong in their columns.
    (
        clean[..18].trim(),
        clean[18..43].trim(),
        split_tabular_tail(&clean[43..]),
    )
}

/// Rasterizes a scoreboard table row using retail proportional `font.met` glyphs snapped to
/// fixed pixel column stops so headers and numeric stats align vertically across every mode.
pub fn rasterize_retail_font_tabular_line(
    text: &str,
    metrics: &BitmapFontMetrics,
    atlas_rgba: &[u8],
) -> Option<(Image, f32, f32)> {
    if atlas_rgba.len() != 256 * 256 * 4 {
        return None;
    }
    let clean = sanitize_hud_ascii(text);
    if clean.len() < 44 {
        return rasterize_retail_font_line(&clean, metrics, atlas_rgba);
    }
    let limit = limit_line_stop(text);
    let indented = clean.starts_with("  ");
    let (col0, col1, tail_cols) = tabular_cells(&clean, limit.is_some());
    if (limit.is_none() && col0.is_empty() && col1.is_empty()) || tail_cols.is_empty() {
        return rasterize_retail_font_line(&clean, metrics, atlas_rgba);
    }

    let out_w: usize = 816;
    let out_h: usize = 22;
    let mut buf = vec![0u8; out_w * out_h * 4];

    let x0 = if indented { 16.0 } else { 2.0 };
    blit_retail_font_run(col0, x0, out_w, out_h, &mut buf, metrics, atlas_rgba);
    blit_retail_font_run(col1, 186.0, out_w, out_h, &mut buf, metrics, atlas_rgba);

    let stops = limit
        .as_ref()
        .map_or_else(|| tabular_stops(tail_cols.len()), std::slice::from_ref);
    let mut min_x = 420.0_f32;
    for (idx, tok) in tail_cols.iter().enumerate() {
        let w = measure_retail_font_run(tok, metrics);
        let right = stops.get(idx).copied().unwrap_or(min_x + w + 12.0);
        let x = (right - w).max(min_x);
        blit_retail_font_run(tok, x, out_w, out_h, &mut buf, metrics, atlas_rgba);
        min_x = x + w + 8.0;
    }

    let mut image = Image::new(
        Extent3d {
            width: out_w as u32,
            height: out_h as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        buf,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = bevy::image::ImageSampler::nearest();
    Some((image, out_w as f32, out_h as f32))
}

/// Breaks a text at its own line ends and where a line gets wider than `max_w` font pixels.
fn wrap_retail_font(text: &str, max_w: f32, metrics: &BitmapFontMetrics) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut cur = String::new();
        for word in line.split_whitespace() {
            let joined = if cur.is_empty() {
                word.to_string()
            } else {
                format!("{cur} {word}")
            };
            if !cur.is_empty() && measure_retail_font_run(&joined, metrics) > max_w {
                out.push(std::mem::replace(&mut cur, word.to_string()));
            } else {
                cur = joined;
            }
        }
        if !cur.is_empty() {
            out.push(cur);
        }
    }
    out
}

const SCORE_TICKER_ROWS: usize = 6;
/// Whole pixels: any smaller and the letters lose their shadow.
const SCORE_TICKER_SCALE: f32 = 1.0;

/// Breaks the "Current scores" line between two drivers. What does not fit in the rows is left out with "...".
fn score_ticker_rows(text: &str, max_w: f32, metrics: &BitmapFontMetrics) -> Vec<String> {
    const GAP: &str = "  /  ";
    let mut rows: Vec<String> = Vec::new();
    for part in text.split(GAP) {
        if let Some(row) = rows.last_mut() {
            let joined = format!("{row}{GAP}{part}");
            if measure_retail_font_run(&joined, metrics) <= max_w {
                *row = joined;
                continue;
            }
        }
        rows.push(part.to_string());
    }
    if rows.len() > SCORE_TICKER_ROWS {
        rows.truncate(SCORE_TICKER_ROWS);
        rows[SCORE_TICKER_ROWS - 1].push_str(" ...");
    }
    rows
}

/// One line of the list beside the map: several lines of text, 1.5 glyph heights apart.
fn rasterize_objective(
    text: &str,
    max_w: f32,
    centred: bool,
    metrics: &BitmapFontMetrics,
    atlas_rgba: &[u8],
) -> Option<(Image, f32, f32)> {
    if atlas_rgba.len() != 256 * 256 * 4 {
        return None;
    }
    const LINE_H: usize = 22;
    const PITCH: usize = 24;
    let lines = wrap_retail_font(text, max_w, metrics);
    let widest = lines
        .iter()
        .map(|l| measure_retail_font_run(l, metrics))
        .fold(0.0_f32, f32::max);
    if widest <= 0.0 {
        return None;
    }
    let out_w = (widest.ceil() as usize + 2).min(1024);
    let out_h = PITCH * lines.len();
    let mut buf = vec![0u8; out_w * out_h * 4];
    for (row, line) in lines.iter().enumerate() {
        let start = row * PITCH * out_w * 4;
        let spare = widest - measure_retail_font_run(line, metrics);
        blit_retail_font_run(
            line,
            if centred {
                1.0 + (spare * 0.5).round()
            } else {
                1.0
            },
            out_w,
            LINE_H,
            &mut buf[start..start + LINE_H * out_w * 4],
            metrics,
            atlas_rgba,
        );
    }
    let image = Image::new(
        Extent3d {
            width: out_w as u32,
            height: out_h as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        buf,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    Some((image, out_w as f32, out_h as f32))
}

/// How far the map screen is open `t` seconds after the key (0x1014a4b0).
pub fn map_screen_open(t: f32) -> f32 {
    if t >= 0.5 {
        return 1.0;
    }
    let k = 1.0 - ((t + 0.15) / 0.5) / 1.3;
    (1.2 * (1.0 - k * k)).clamp(0.0, 1.0)
}

/// Opens the map screen and fills the list of objectives beside the map (0x1014d620).
#[allow(clippy::type_complexity)]
fn sync_map_screen(
    state: Option<Res<HudState>>,
    art: Res<HudArtwork>,
    time: Res<Time>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    ui_scale: Option<Res<UiScale>>,
    images: Option<ResMut<Assets<Image>>>,
    mut open_for: Local<f32>,
    mut texts: Local<HashMap<(String, u32), (Handle<Image>, f32, f32)>>,
    mut parts: Query<(&MapScreenPart, &mut Node, Option<&mut ImageNode>)>,
) {
    let (Some(state), Some(mut images)) = (state, images) else {
        return;
    };
    if !state.show_wireframe_map {
        *open_for = 0.0;
        texts.clear();
        return;
    }
    let t = *open_for;
    *open_for += time.delta_secs();
    let ui = ui_scale.as_deref().map_or(1.0, |s| s.0);
    let (win_w, win_h) = windows
        .single()
        .map_or((640.0, 480.0), |w| (w.width() / ui, w.height() / ui));
    // A 4:3 box in the middle, so that the map stays square on any screen.
    let box_w = win_w.min(win_h * 4.0 / 3.0);
    let box_h = box_w * 0.75;
    let text_scale = OBJECTIVE_TEXT_SCALE * (box_h / 480.0).max(0.8);
    let max_w = (0.29225 * box_w / text_scale).floor();
    let open = map_screen_open(t);
    let show = |on: bool| if on { Display::Flex } else { Display::None };
    let rows = &state.snapshot.objective_rows;
    let [r, g, b] = state.snapshot.objective_rgb;
    let widen = |node: &mut Mut<'_, Node>, left: f32, right: f32| {
        let w = (right - left) * (0.0625 + 0.9375 * open);
        set_left(node, Val::Percent((left + right - w) * 0.5));
        set_width(node, Val::Percent(w));
    };
    for (part, mut node, img) in &mut parts {
        match *part {
            MapScreenPart::Screen => {
                set_left(&mut node, quantise_px((win_w - box_w) * 0.5));
                set_top(&mut node, quantise_px((win_h - box_h) * 0.5));
                set_width(&mut node, quantise_px(box_w));
                set_height(&mut node, quantise_px(box_h));
            }
            MapScreenPart::MapPanel => widen(&mut node, 6.25, 53.75),
            MapScreenPart::MapContent => set_display(&mut node, show(t >= 0.425)),
            MapScreenPart::ListPanel => {
                set_display(&mut node, show(state.is_scripted_mission));
                widen(&mut node, 62.8, 95.16);
            }
            MapScreenPart::Rows => {
                set_display(&mut node, show(t >= 0.5));
                let gap = quantise_px(0.0375 * box_h);
                if node.row_gap != gap {
                    node.row_gap = gap;
                }
            }
            MapScreenPart::Row(idx) => {
                let (Some((text, done)), Some(mut img)) = (rows.get(idx), img) else {
                    set_display(&mut node, Display::None);
                    continue;
                };
                let key = (text.clone(), max_w as u32);
                if !texts.contains_key(&key)
                    && let Some(metrics) = art.bitmap_font_metrics.as_ref()
                    && let Some(atlas) = art.bitmap_font_rgba.as_deref()
                    && let Some((image, w, h)) =
                        rasterize_objective(text, max_w, false, metrics, atlas)
                {
                    texts.insert(key.clone(), (images.add(image), w, h));
                }
                let Some((handle, w, h)) = texts.get(&key) else {
                    set_display(&mut node, Display::None);
                    continue;
                };
                set_image_handle(&mut img, handle);
                let alpha = if *done { 0.4 } else { 1.0 };
                set_image_color(&mut img, Color::srgb_u8(r, g, b).with_alpha(alpha));
                set_width(&mut node, quantise_px(w * text_scale));
                set_height(&mut node, quantise_px(h * text_scale));
                set_display(&mut node, Display::Flex);
            }
        }
    }
}

/// Rasterize one line of ASCII text using the retail 1999 `font.tga` (256×256 top-origin RGBA)
/// and `font.met` metrics (`0x10142e9a`), adding a crisp 1px dark drop shadow.
/// Returns `(Image, width_px, height_px)`.
pub fn rasterize_retail_font_line(
    text: &str,
    metrics: &BitmapFontMetrics,
    atlas_rgba: &[u8],
) -> Option<(Image, f32, f32)> {
    if atlas_rgba.len() != 256 * 256 * 4 {
        return None;
    }
    let clean = sanitize_hud_ascii(text);
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        return None;
    }

    let total_w = 2.0 + measure_retail_font_run(trimmed, metrics);
    let out_w = (total_w.ceil() as usize).clamp(4, 1024);
    let out_h: usize = 22;
    let mut buf = vec![0u8; out_w * out_h * 4];
    blit_retail_font_run(trimmed, 1.0, out_w, out_h, &mut buf, metrics, atlas_rgba);

    let mut image = Image::new(
        Extent3d {
            width: out_w as u32,
            height: out_h as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        buf,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = bevy::image::ImageSampler::nearest();
    Some((image, out_w as f32, out_h as f32))
}

/// Optional HUD presentation settings (H3/H8/H9/H11).
/// `show_helper_banners` defaults `false` for authentic 1999 Classic parity:
/// suppresses non-retail standing arena/mode banners, extra tach gear digit, and
/// "LOCKED"/"LOCKING %" helper captions while preserving retail kill-feed, score ticker,
/// SALVAGE cash, 4-corner lock box, mission objectives, and respawn prompts.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct HudDisplayOptions {
    pub show_helper_banners: bool,
}

/// Retail DLL `0x10152758..0x101527a3` (NH4): tracks engine on/off HUD power fade (`exp(-16*t)`).
#[derive(Resource, Clone, Copy, Debug)]
pub struct HudCameraFadeState {
    last_cam: Option<CameraMode>,
    last_engine_on: Option<bool>,
    elapsed: f32,
    engine_on: bool,
}

impl Default for HudCameraFadeState {
    fn default() -> Self {
        Self {
            last_cam: None,
            last_engine_on: None,
            elapsed: 1.0,
            engine_on: true,
        }
    }
}

impl HudCameraFadeState {
    pub fn alpha(&self) -> f32 {
        let ramp = (1.0 - (-16.0 * self.elapsed.max(0.0)).exp()).clamp(0.0, 1.0);
        if self.engine_on {
            ramp
        } else {
            (1.0 - ramp).clamp(0.0, 1.0)
        }
    }

    /// Weapon panel power fade, slower than the gauges (`0x101552c0`).
    fn panel_alpha(&self) -> f32 {
        let off = (-10.0 * self.elapsed.max(0.0)).exp();
        if self.engine_on { 1.0 - off } else { off }
    }

    pub fn advance(&mut self, cam: CameraMode, dt: f32) -> f32 {
        if self.last_cam.is_some_and(|prev| prev != cam) {
            self.elapsed = 0.0;
        }
        self.last_cam = Some(cam);
        self.engine_on = true;
        self.elapsed = (self.elapsed + dt.max(0.0)).min(2.0);
        self.alpha()
    }

    /// Retail DLL `0x10152758` (NH4): drives gauge/radar power fade from engine on/off state.
    pub fn advance_engine(&mut self, engine_running: bool, dt: f32) -> f32 {
        if self
            .last_engine_on
            .is_some_and(|prev| prev != engine_running)
        {
            self.elapsed = 0.0;
        }
        self.last_engine_on = Some(engine_running);
        self.engine_on = engine_running;
        self.elapsed = (self.elapsed + dt.max(0.0)).min(2.0);
        self.alpha()
    }
}

/// `zlogtmtr.tga` carries its own colors, so only the engine power fade changes it.
pub fn retail_gauge_arc_color(fade_alpha: f32) -> Color {
    hud_blend(Color::WHITE, BLEND_ARC, fade_alpha.clamp(0.0, 1.0))
}

/// Bevy keeps an image's own shape unless told to fill its node.
fn stretched_image() -> ImageNode {
    ImageNode {
        image_mode: NodeImageMode::Stretch,
        ..default()
    }
}

/// Grey for the part of a condition bar that has been shot away (`0x90707070`).
fn condition_lost() -> impl Bundle {
    (
        BackgroundColor(hud_blend(Color::srgb(0.439, 0.439, 0.439), BLEND_90, 1.0)),
        Node {
            flex_grow: 1.0,
            height: Val::Percent(100.0),
            ..default()
        },
    )
}

fn is_non_retail_helper_feed(line: &str) -> bool {
    (line.starts_with("Entered ") && line.ends_with(']'))
        || line.starts_with("Mode switched to ")
        || line.starts_with("Switched vehicle to ")
        || line == "Respawned on foot!"
        || line == "Vehicle respawned!"
        || line.starts_with("Exited vehicle")
        || line == "Switch activated!"
        || line == "Slow down before exiting vehicle!"
}

#[derive(Resource, Clone)]
pub struct HudState {
    pub snapshot: HudSnapshot,
    pub cam_mode: CameraMode,
    pub look_yaw_offset: f32,
    pub fog_1999: bool,
    pub muted: bool,
    pub visible: bool,
    pub show_scoreboard: bool,
    pub show_wireframe_map: bool,
    /// The browser's touch buttons lie along the top edge.
    pub touch_buttons: bool,
    pub mp_status: String,
    pub target_screen_norm: Option<[f32; 2]>,
    pub target_offscreen_dir: Option<[f32; 2]>,
    pub target_internal_frac: f32,
    pub target_armor_frac: f32,
    pub mission_beacon_dist_m: Option<f32>,
    pub mission_notification: Option<String>,
    pub is_scripted_mission: bool,
    /// A scripted scene is playing: only messages stay on screen (0x10141e07).
    pub scene: bool,
    /// Lost Features: the numbers of both life bars and the target's name.
    pub lost_features: bool,
}

pub struct DrivingHudPlugin;

impl Plugin for DrivingHudPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<HudArtwork>()
            .init_resource::<HudDisplayOptions>()
            .init_resource::<UiScaleOverride>()
            .init_resource::<HudCameraFadeState>()
            .init_resource::<WorldNameLabels>()
            .init_resource::<LensFlareOverlayState>()
            .init_resource::<RetailHudOverlays>()
            .init_resource::<RetailTargetOverlay>()
            .init_resource::<BitmapFontLineCache>()
            .add_systems(Startup, setup_driving_hud_system)
            .add_systems(
                PostUpdate,
                (
                    update_driving_hud_panels_and_bars,
                    sync_lost_hud_texts_system,
                    update_driving_hud_images_and_radar,
                    sync_retail_bitmap_hud_system
                        .after(update_driving_hud_panels_and_bars)
                        .after(update_driving_hud_images_and_radar),
                    sync_lens_flare_ghosts_system,
                    sync_cockpit_duplicate_visibility,
                    show_messages_in_scenes,
                    sync_shield_hud_icons_system,
                    sync_map_screen,
                    sync_compact_hud_scale_system,
                    sync_mirror_hud
                        .after(sync_compact_hud_scale_system)
                        .after(bevy::camera::CameraUpdateSystems)
                        .before(bevy::ui::UiSystems::Prepare),
                ),
            );
    }
}

/// Optional UI scale override (used by the unified Rust shell on phone viewports so menus stay
/// readable at 1:1 CSS pixels instead of shrinking a 960x720 desktop console to ~40%).
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct UiScaleOverride(pub Option<f32>);

/// Retail NH1 (`0x10144df0`, `0x10144e30`): scale the 2D HUD linearly with viewport dimensions
/// (authored against a 960×720 reference so 720p = 1.0x, 1080p = 1.5x, 4K = 3.0x, phone = 0.38x..1.0x).
pub fn retail_hud_ui_scale(width: f32, height: f32) -> f32 {
    let sx = width / 960.0;
    let sy = height / 720.0;
    // Upright the width alone would make the letters five pixels high.
    let least = if height > width { 0.9 } else { 0.38 };
    sx.min(sy).clamp(least, 3.0)
}

/// Four icons in a corner: in a row, or two by two where that would cover the car.
#[derive(Component)]
struct CornerIcons;

/// A rev or speed gauge and its place from the left on a wide screen, in per cent.
#[derive(Component)]
struct GaugeBox(f32);

const GAUGE_BOTTOM: f32 = 6.04;

/// Upright the gauges stand above the two rows of icons, out at the sides of the car.
fn gauge_place(wide_left: f32, upright: bool) -> (f32, f32) {
    match (upright, wide_left < 50.0) {
        (false, _) => (wide_left, GAUGE_BOTTOM),
        (true, true) => (1.2, 19.5),
        (true, false) => (67.7, 19.5),
    }
}

fn sync_compact_hud_scale_system(
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut gauges: Query<(&GaugeBox, &mut Node)>,
    mut corners: Query<&mut Node, (With<CornerIcons>, Without<GaugeBox>)>,
    scale_override: Option<Res<UiScaleOverride>>,
    ui_scale: Option<ResMut<UiScale>>,
) {
    let Some(mut ui_scale) = ui_scale else {
        return;
    };
    let Ok(win) = windows.single() else {
        return;
    };
    // Four in a row as in 1999, or two by two on an upright screen.
    let (width, wrap) = if win.height() > win.width() {
        (Val::Px(100.0), FlexWrap::Wrap)
    } else {
        (Val::Auto, FlexWrap::NoWrap)
    };
    for mut node in &mut corners {
        if node.width != width || node.flex_wrap != wrap {
            node.width = width;
            node.flex_wrap = wrap;
        }
    }
    for (gauge, mut node) in &mut gauges {
        let (left, bottom) = gauge_place(gauge.0, win.height() > win.width());
        set_left(&mut node, Val::Percent(left));
        if node.bottom != Val::Percent(bottom) {
            node.bottom = Val::Percent(bottom);
        }
    }
    let target = scale_override
        .as_deref()
        .and_then(|o| o.0)
        .unwrap_or_else(|| retail_hud_ui_scale(win.width(), win.height()));
    if (ui_scale.0 - target).abs() > 0.01 {
        ui_scale.0 = target;
    }
}

/// The HUD reads the actual viewport after Bevy applies window and DPI changes.
#[derive(Component)]
pub struct RearViewMirrorCamera;

#[derive(Component)]
enum MirrorHud {
    Bezel,
    Feed,
    Shields,
    Loadout,
    Scoreboard,
}

type MirrorHudLayoutKey = (Option<[i32; 4]>, bool, bool, u32, bool, bool);

fn sync_mirror_hud(
    cameras: Query<&Camera, With<RearViewMirrorCamera>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    ui_scale: Option<Res<UiScale>>,
    state: Option<Res<HudState>>,
    mut last_key: Local<Option<MirrorHudLayoutKey>>,
    mut panels: Query<(&MirrorHud, &mut Node)>,
) {
    let scale = ui_scale.as_deref().map_or(1.0, |s| s.0);
    let show_map = state.as_deref().is_some_and(|s| s.show_wireframe_map);
    let in_interior_cockpit = state.as_deref().is_some_and(|s| {
        s.cam_mode == CameraMode::Interior && s.snapshot.control_mode != ControlMode::OnFoot
    });
    let rect = cameras
        .single()
        .ok()
        .filter(|cam| cam.is_active && cam.viewport.is_some())
        .and_then(Camera::logical_viewport_rect)
        .map(|r| Rect {
            min: r.min / scale,
            max: r.max / scale,
        });
    let upright = windows.single().is_ok_and(|w| w.height() > w.width());
    let aspect = windows
        .single()
        .map_or(1.5, |w| w.width() / w.height().max(1.0));
    let widen = cockpit_widening(aspect);
    let touch = state.as_deref().is_some_and(|s| s.touch_buttons);
    let key: MirrorHudLayoutKey = (
        rect.map(|r| {
            [
                r.min.x.round() as i32,
                r.min.y.round() as i32,
                r.max.x.round() as i32,
                r.max.y.round() as i32,
            ]
        }),
        show_map,
        in_interior_cockpit,
        (widen * 100.0) as u32,
        upright,
        touch,
    );
    if *last_key == Some(key) {
        return;
    }
    *last_key = Some(key);
    let below = rect.map_or(0.0, |r| r.max.y + 10.0);
    for (part, mut node) in &mut panels {
        match part {
            MirrorHud::Bezel => {
                let Some(r) = rect else {
                    if node.display != Display::None {
                        node.display = Display::None;
                    }
                    continue;
                };
                // The later camera blits over the dark backing, leaving a rubber
                // lip inside the bevel even when UI layout rounds to whole pixels.
                let rim = r.min.y.min(5.0);
                node.display = Display::Flex;
                node.left = Val::Px(r.min.x - rim);
                node.top = Val::Px(r.min.y - rim);
                node.width = Val::Px(r.width() + 2.0 * rim);
                node.height = Val::Px(r.height() + 2.0 * rim);
            }
            MirrorHud::Feed => {
                // 0x1014a4b0: the open map pushes the messages below itself.
                node.top = if show_map {
                    Val::Percent(82.0)
                } else if in_interior_cockpit {
                    // Just below the top of the dashboard, which an upright phone has in the middle.
                    Val::Percent(50.0 - 16.0 / widen)
                } else if upright {
                    // Below the weapons, which fill the width of a phone.
                    Val::Px(below.max(215.0))
                } else {
                    // The buttons are measured in screen pixels, whatever the HUD's scale.
                    Val::Px(below.max(if touch { 48.0 / scale } else { 10.0 }))
                };
                node.left = Val::Percent(26.0);
                node.right = Val::Percent(26.0);
            }
            MirrorHud::Scoreboard => {
                // Upright it starts below the messages.
                let top: f32 = if upright { 245.0 } else { 154.0 };
                node.top = Val::Px((below + 54.0).max(top));
            }
            MirrorHud::Shields => {
                // Upright the radar reaches into the original's place.
                (node.left, node.top) = if upright {
                    (Val::Px(12.0), Val::Px(126.0))
                } else {
                    (Val::Percent(18.0), Val::Percent(4.0))
                };
                node.max_width = rect.map_or(Val::Auto, |_| Val::Percent(14.0));
                node.flex_wrap = if rect.is_some() {
                    FlexWrap::Wrap
                } else {
                    FlexWrap::NoWrap
                };
            }
            MirrorHud::Loadout => {
                // On narrow portrait windows the two weapon columns reach into the inset.
                node.top = Val::Px(if rect.is_some_and(|r| r.min.x < 280.0) {
                    below
                } else {
                    18.75
                });
            }
        }
    }
}

#[derive(Component)]
struct HudCockpitDuplicate;

#[derive(Component)]
struct HudVehicleOnly;

#[derive(Component)]
struct ShieldHudSlot(usize);

#[derive(Component)]
struct ShieldHudIcon(usize);

// Quantise continuous bar/position percentages to 1/32% (< 1 physical px even at 4K) so float noise does not dirty Node layout.
fn quantise_pct(pct: f32) -> Val {
    let q = if pct.is_finite() {
        (pct * 32.0).round() * (1.0 / 32.0)
    } else {
        0.0
    };
    Val::Percent(q)
}

// Quantise continuous pixel positions/sizes to 0.25 logical px (< 1 physical px up to 3x UI scale) while keeping integers exact.
fn quantise_px(px: f32) -> Val {
    let q = if px.is_finite() {
        (px * 4.0).round() * 0.25
    } else {
        0.0
    };
    Val::Px(q)
}

/// A length on the map panel in percent of its side.
fn map_percent(px: f32) -> Val {
    Val::Percent((px / MAP_PANEL_PX * 1000.0).round() * 0.1)
}

fn set_display(node: &mut Mut<'_, Node>, display: Display) {
    if node.display != display {
        node.display = display;
    }
}

fn set_width(node: &mut Mut<'_, Node>, width: Val) {
    if node.width != width {
        node.width = width;
    }
}

fn set_height(node: &mut Mut<'_, Node>, height: Val) {
    if node.height != height {
        node.height = height;
    }
}

fn set_left(node: &mut Mut<'_, Node>, left: Val) {
    if node.left != left {
        node.left = left;
    }
}

fn set_top(node: &mut Mut<'_, Node>, top: Val) {
    if node.top != top {
        node.top = top;
    }
}

fn set_right(node: &mut Mut<'_, Node>, right: Val) {
    if node.right != right {
        node.right = right;
    }
}

fn set_margin(node: &mut Mut<'_, Node>, margin: UiRect) {
    if node.margin != margin {
        node.margin = margin;
    }
}

fn set_text(text: &mut Mut<'_, Text>, value: &str) {
    if text.0 != value {
        text.0.clear();
        text.0.push_str(value);
    }
}

fn set_image_handle(img: &mut Mut<'_, ImageNode>, handle: &Handle<Image>) {
    if img.image != *handle {
        img.image = handle.clone();
    }
}

fn set_image_color(img: &mut Mut<'_, ImageNode>, color: Color) {
    if img.color != color {
        img.color = color;
    }
}

fn set_ui_rotation(tf: &mut Mut<'_, UiTransform>, rotation: Rot2) {
    if tf.rotation != rotation {
        tf.rotation = rotation;
    }
}

fn sync_shield_hud_icons_system(
    state: Option<Res<HudState>>,
    art: Res<HudArtwork>,
    mut slot_q: Query<(&ShieldHudSlot, &mut Node, &mut BorderColor), Without<ShieldHudIcon>>,
    mut icon_q: Query<(&ShieldHudIcon, &mut ImageNode), Without<ShieldHudSlot>>,
) {
    let Some(state) = state else {
        return;
    };
    let snap = &state.snapshot;
    let show_shields =
        snap.control_mode != ControlMode::OnFoot && !snap.equipped_shields.is_empty();
    for (slot, mut node, mut border) in &mut slot_q {
        if show_shields && let Some(&(_, flash_h)) = snap.equipped_shields.get(slot.0) {
            set_display(&mut node, Display::Flex);
            let h = flash_h.clamp(0.0, 1.0);
            let frame_a = (0x20 as f32 + (0x90 - 0x20) as f32 * h) / 255.0;
            border.set_if_neq(BorderColor::all(Color::srgba(0.0, 0.0, 0.0, frame_a)));
        } else {
            set_display(&mut node, Display::None);
        }
    }
    for (icon, mut img_node) in &mut icon_q {
        if show_shields && let Some(&(sidx, flash_h)) = snap.equipped_shields.get(icon.0) {
            if let Some(h_img) = art.shield_icons.get(&sidx) {
                set_image_handle(&mut img_node, h_img);
            }
            let h = flash_h.clamp(0.0, 1.0);
            let a = 0.25 + 0.75 * h;
            set_image_color(&mut img_node, Color::srgba(1.0, 1.0, 1.0, a));
        }
    }
}

fn sync_cockpit_duplicate_visibility(
    state: Option<Res<HudState>>,
    mut dup_q: Query<(&mut Node, Option<&HudVehicleOnly>), With<HudCockpitDuplicate>>,
) {
    let on_foot = state
        .as_ref()
        .is_some_and(|s| s.snapshot.control_mode == ControlMode::OnFoot);
    let hide_all_cockpit = state.as_ref().is_some_and(|s| match s.cam_mode {
        CameraMode::Interior => !on_foot && !s.snapshot.no_cockpit,
        CameraMode::Cinematic => true,
        _ => false,
    });
    for (mut node, vehicle_only) in &mut dup_q {
        let hide = hide_all_cockpit || (on_foot && vehicle_only.is_some());
        let target = if hide { Display::None } else { Display::Flex };
        if node.display != target {
            node.display = target;
        }
    }
}

fn setup_driving_hud_system(mut commands: Commands) {
    spawn_driving_hud(&mut commands);
}

#[derive(Component)]
pub struct I82HudRoot;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum HudTextRole {
    FeedTop,
    ModeSub,
    TimerBadge,
    PotatoFuse,
    RpmCaption,
    GearGlyph,
    SpeedCaption,
    ReticleStatus,
    PromptBanner,
    ScoreboardBody,
    WeaponLabel(usize),
    WeaponAmmoCount(usize),
    SpecialLabel(usize),
    SpecialAmmoCount(usize),
}

/// Texts the original prepares each frame but never shows: the life bars' points behind a switch
/// nothing sets (0x10142933), and the target's name in green (0x10154140).
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum LostHudText {
    OwnPoints,
    TargetPoints,
    TargetName,
}

fn lost_hud_text(role: LostHudText, size: f32, color: Color) -> impl Bundle {
    (
        role,
        Text::new(""),
        TextLayout::no_wrap(),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
        TextShadow {
            offset: Vec2::splat(1.0),
            color: Color::srgba(0.0, 0.0, 0.0, 0.9),
        },
    )
}

fn sync_lost_hud_texts_system(
    state: Option<Res<HudState>>,
    mut texts: Query<(&LostHudText, &mut Text)>,
) {
    let Some(state) = state else { return };
    let snap = &state.snapshot;
    let points = |internal: f32, armor: f32| format!("Internal:{internal:.0} Armor:{armor:.0}");
    for (role, mut text) in &mut texts {
        let new = match role {
            _ if !state.lost_features => String::new(),
            LostHudText::OwnPoints => points(
                snap.internal_frac * snap.max_internal,
                snap.armor_frac * snap.max_armor,
            ),
            LostHudText::TargetPoints => points(
                state.target_internal_frac * snap.target_max_internal,
                state.target_armor_frac * snap.target_max_armor,
            ),
            // Online the red name over the car is there already.
            LostHudText::TargetName if !state.is_scripted_mission => String::new(),
            LostHudText::TargetName => snap.target_name.clone().unwrap_or_default(),
        };
        set_text(&mut text, &sanitize_hud_ascii(&new));
    }
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum HudBarRole {
    TachArcClip,
    SpeedArcClip,
    RedStubCondFill,
    InternalCondFill,
    ArmorCondFill,
    WeaponDivider(usize),
    WeaponAmmo(usize),
    WeaponReload(usize),
    WeaponChargeClip(usize),
    SpecialAmmo(usize),
    SpecialChargeClip(usize),
    TargetRedStub,
    TargetInternalBar,
    TargetArmorBar,
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum HudImageRole {
    RadarRing,
    RadarSweep,
    RadarPlayerBlip,
    MapOverlayBg,
    MapPlayerSpot,
    MapPlayerBlip,
    Reticle,
    LockCorner(usize),
    LockPiece(usize),
    TachDial,
    SpeedDial,
    RpmCaptionSprite,
    X100CaptionSprite,
    MphCaptionSprite,
    PaintSplatter,
    TroutBadge,
    TargetBracket,
    TargetShield,
    TargetEdgeArrow,
    LifeBarInternal,
    LifeBarArmor,
    TachDigit(usize),
    SpeedDigit(usize),
    InternalIcon(usize),
    ThreatIcon(usize),
    WeaponIcon(usize),
    WeaponIconLit(usize),
    SpecialIcon(usize),
    SpecialIconLit(usize),
    ObjectiveCheck,
    MapFrameBg,
    MirrorFrame,
    ScoreboardBg,
}

#[derive(Component)]
struct WeaponDot(usize);

#[derive(Component)]
struct WeaponRowContainer(usize);

#[derive(Component)]
struct SpecialDot(usize);

#[derive(Component)]
struct SpecialRowContainer(usize);

#[derive(Component)]
struct RadarBlipNode(usize);

#[derive(Component)]
struct MapBlipNode(usize);

#[derive(Component)]
struct ScoreboardPanel;

#[derive(Component)]
struct MapOverlayPanel;

/// Parts of the map screen that `sync_map_screen` lays out.
#[derive(Component, Clone, Copy, PartialEq)]
enum MapScreenPart {
    Screen,
    MapPanel,
    MapContent,
    ListPanel,
    Rows,
    Row(usize),
}

#[derive(Component)]
struct TargetOverheadBox;

#[derive(Component)]
struct LockOnContainer;

const MAX_SCOREBOARD_BITMAP_LINES: usize = 16;

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
enum HudBitmapBanner {
    FeedTop,
    ModeSub,
    TimerBadge,
    PotatoFuse,
    PromptBanner,
    ScoreTicker(usize),
    SalvageLabel,
    Salvage,
    ScoreboardLine(usize),
}

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
struct LensFlareGhostSprite(usize);

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
struct HudWorldLabelRoot(usize);

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
struct HudWorldLabelImage(usize);

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
struct HudWorldLabelText(usize);

#[derive(Component)]
struct TimerBadgePanel;

#[derive(Component)]
struct RpmCaptionContainer;

/// Retail `i82sim.dll` (`0x10154088` & `0x10154105`, `ds:0x10231990 = 0.05` rad):
/// - On foot: only in First-Person (`0x10011c20` turns it off for Chase).
/// - In a vehicle: show `reticle.tga` ONLY in First-Person (`Interior` / `Hood`) when looking
///   straight ahead (`|look_yaw_offset| < 0.05` rad). Looking left/right/back or using Chase
///   camera hides `reticle.tga` (Chase still draws the 4-corner `t_rect3.tga` target bracket).
pub fn should_show_reticle(cam_mode: CameraMode, look_yaw_offset: f32, snap: &HudSnapshot) -> bool {
    if snap.control_mode == ControlMode::OnFoot {
        return !snap.destroyed && matches!(cam_mode, CameraMode::Interior | CameraMode::Hood);
    }
    matches!(cam_mode, CameraMode::Interior | CameraMode::Hood) && look_yaw_offset.abs() < 0.05
}

/// H7 (DLL `PHYSICS_RE.md` §11.3): project `[M]` map UV `(u, v)` into the framed 304x304
/// map panel (`MAP_FRAME_PX` border around the `256x256` map). Inside `[0, 1]` maps linearly;
/// outside `[0, 1]` compresses distance `d` asymptotically into the 13 px margin band via
/// `m * d / (d + m)` while shrinking blip scale from `7.0` down to `4.0` px.
/// 0x1014accd: off the map the player's arrow is squeezed on each axis by itself.
fn map_arrow_squeeze(uv: [f32; 2]) -> Vec2 {
    Vec2::from(uv.map(|t| {
        let over = (-t).max(t - 1.0).max(0.0) * MAP_OVERLAY_PX;
        MAP_MARGIN_COMPRESSION_PX / (over + MAP_MARGIN_COMPRESSION_PX)
    }))
}

pub fn map_overlay_blip_pos(u: f32, v: f32) -> (f32, f32, f32) {
    let compress = |raw_px: f32| -> (f32, f32) {
        if raw_px < 0.0 {
            let d = -raw_px;
            let c = MAP_MARGIN_COMPRESSION_PX * d / (d + MAP_MARGIN_COMPRESSION_PX);
            (MAP_FRAME_PX - c, d)
        } else if raw_px > MAP_OVERLAY_PX {
            let d = raw_px - MAP_OVERLAY_PX;
            let c = MAP_MARGIN_COMPRESSION_PX * d / (d + MAP_MARGIN_COMPRESSION_PX);
            (MAP_FRAME_PX + MAP_OVERLAY_PX + c, d)
        } else {
            (MAP_FRAME_PX + raw_px, 0.0)
        }
    };
    let (cx, dx) = compress(u * MAP_OVERLAY_PX);
    let (cy, dy) = compress(v * MAP_OVERLAY_PX);
    let excess = dx.hypot(dy);
    let scale = if excess > 0.0 {
        MAP_MARGIN_COMPRESSION_PX / (excess + MAP_MARGIN_COMPRESSION_PX)
    } else {
        1.0
    };
    let size = (4.0 + 3.0 * scale).clamp(4.0, 7.0);
    (cx, cy, size)
}

/// Replace Unicode symbols absent from Bevy's embedded subset font and retail
/// `font.tga`/`font.met` with crisp ASCII equivalents so HUD banners never show
/// missing-glyph boxes (e.g. `Race | Lap 1/∞` -> `Race | Lap 1/INF`).
pub fn sanitize_hud_ascii(input: &str) -> String {
    if input.is_ascii() {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len() + 4);
    for ch in input.chars() {
        match ch {
            '∞' => out.push_str("INF"),
            '—' | '–' | '−' => out.push('-'),
            '·' | '•' => out.push('.'),
            '×' => out.push('x'),
            '’' | '‘' => out.push('\''),
            '“' | '”' => out.push('"'),
            c if c.is_ascii() => out.push(c),
            _ => out.push(' '),
        }
    }
    out
}

pub fn format_gear_glyph(gear: i8) -> &'static str {
    match gear {
        ..=-1 => "R",
        0 => "N",
        1 => "1",
        2 => "2",
        3 => "3",
        4 => "4",
        _ => "5",
    }
}

/// Retail's 90 degree view across a 4:3 screen, as half the height at unit distance.
pub const RETAIL_TAN_HALF_FOV: f32 = 0.75;

/// How much wider the dashboard view gets. It is made for a 4:3 picture, and an upright phone
/// must still see its ends.
pub fn cockpit_widening(aspect: f32) -> f32 {
    (4.0 / 3.0 / aspect.max(0.4)).max(1.0)
}

/// Target box in HUD px: 1.2r x 0.8r (`0x10153c40..0x10153ed8`).
fn target_box_px(overlay: Option<&RetailTargetOverlay>) -> Vec2 {
    let r = overlay
        .map(|o| o.projected_radius_px)
        .filter(|r| *r > 0.0)
        .unwrap_or(53.0)
        .clamp(23.0, 150.0);
    Vec2::new(r * 1.2, r * 0.8)
}

/// Offset of lock-on piece `idx`, in percent of the target box. The four pieces, up, down, left
/// and right, meet when the lock completes (`0x101542a0..0x101544fc`).
pub fn lock_piece_offset_pct(idx: usize, lock_progress: f32) -> Vec2 {
    let slide = 75.0 * (1.0 - lock_progress.clamp(0.0, 1.0));
    match idx {
        0 => Vec2::new(0.0, -slide),
        1 => Vec2::new(0.0, slide),
        2 => Vec2::new(-slide, 0.0),
        _ => Vec2::new(slide, 0.0),
    }
}

/// Retail blends HUD art on the finished screen colors, while Bevy blends in linear light. These
/// (alpha, brightness) pairs were fitted to give the same look for each retail alpha.
const BLEND_40: (f32, f32) = (0.34, 0.50);
const BLEND_44: (f32, f32) = (0.32, 0.53);
const BLEND_66: (f32, f32) = (0.54, 0.59);
const BLEND_88: (f32, f32) = (0.74, 0.64);
const BLEND_90: (f32, f32) = (0.78, 0.65);
const BLEND_AA: (f32, f32) = (0.88, 0.71);
/// Lays over a `BLEND_40` icon to give `BLEND_90`.
const BLEND_40_TO_90: (f32, f32) = (0.64, 0.75);

/// Gauge arcs: the art added on at 0x58/0xff brightness (`0x101527a8`).
const BLEND_ARC: (f32, f32) = (0.30, 1.0);

fn hud_blend(color: Color, (alpha, light): (f32, f32), fade: f32) -> Color {
    let c = color.to_linear();
    Color::linear_rgba(c.red * light, c.green * light, c.blue * light, alpha * fade)
}

/// The potato's number (0x100888ab): green above half of the fuse, yellow above a quarter, then
/// red. In the last ten seconds red comes and goes twice a second.
pub fn hot_potato_timer_color(secs: f32, full: f32) -> Color {
    if secs > full * 0.5 {
        Color::srgb(0.0, 1.0, 0.0)
    } else if secs > full * 0.25 {
        Color::srgb(1.0, 1.0, 0.0)
    } else if secs > 10.0 || (secs * 2.0) as i32 % 2 == 1 {
        Color::srgb(1.0, 0.0, 0.0)
    } else {
        Color::NONE
    }
}

pub fn extract_timer_badge(mode_banner: &str) -> Option<String> {
    fn trim_token(raw: &str) -> &str {
        raw.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != ':' && c != '.')
    }
    for raw in mode_banner.split_whitespace() {
        let tok = trim_token(raw);
        let parts: Vec<&str> = tok.split(':').collect();
        if (parts.len() == 2 || parts.len() == 3)
            && parts
                .iter()
                .all(|p| !p.is_empty() && p.len() <= 2 && p.bytes().all(|b| b.is_ascii_digit()))
            && parts.last().is_some_and(|s| s.len() == 2)
        {
            return Some(tok.to_string());
        }
    }
    for raw in mode_banner.split_whitespace() {
        let tok = trim_token(raw);
        if let Some(num) = tok.strip_suffix('s')
            && !num.is_empty()
            && num.contains('.')
            && num.bytes().any(|b| b.is_ascii_digit())
            && num.bytes().all(|b| b.is_ascii_digit() || b == b'.')
            && num.matches('.').count() == 1
        {
            return Some(format!("{num}s"));
        }
    }
    None
}

pub fn spawn_driving_hud(commands: &mut Commands) -> Entity {
    let cream_text = Color::srgb(0.95, 0.95, 0.90);
    let label_silver = Color::srgba(0.84, 0.88, 0.84, 0.82);

    let root = commands
        .spawn((
            I82HudRoot,
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                position_type: PositionType::Absolute,
                ..default()
            },
        ))
        .id();

    commands.spawn((
        ChildOf(root),
        HudImageRole::PaintSplatter,
        ImageNode {
            color: Color::srgba(1.0, 1.0, 1.0, 0.85),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            display: Display::None,
            ..default()
        },
    ));

    let radar_panel = commands
        .spawn((
            ChildOf(root),
            HudCockpitDuplicate,
            // Retail NH9 (`0x1014e34d`): circular radar draws radarring.tga directly with no dark disc backing.
            BackgroundColor(Color::NONE),
            Node {
                position_type: PositionType::Absolute,
                // H1 (DLL PHYSICS_RE.md §11.2): retail radar rect (5, 3, 104x104) @ 640x480
                // = (0.78%W, 0.625%H, 21.67%H x 21.67%H) scaled proportionally to viewport
                top: Val::Percent(0.625),
                left: Val::Percent(0.78),
                width: Val::VMin(21.67),
                height: Val::VMin(21.67),
                border_radius: BorderRadius::MAX,
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .id();

    commands.spawn((
        ChildOf(radar_panel),
        HudImageRole::RadarRing,
        ImageNode {
            color: Color::srgba(0.42, 0.96, 0.52, 0.72),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
    ));

    commands.spawn((
        ChildOf(radar_panel),
        HudImageRole::RadarSweep,
        ImageNode {
            color: Color::srgba(0.35, 1.0, 0.45, 0.95),
            ..default()
        },
        UiTransform::default(),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
    ));

    for idx in 0..MAX_RADAR_BLIPS {
        commands.spawn((
            ChildOf(radar_panel),
            RadarBlipNode(idx),
            BackgroundColor(Color::srgb(0.95, 0.18, 0.14)),
            BorderColor::all(Color::NONE),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(-100.0),
                top: Val::Px(-100.0),
                width: Val::Px(7.0),
                height: Val::Px(7.0),
                border: UiRect::all(Val::Px(1.5)),
                display: Display::None,
                ..default()
            },
        ));
    }

    commands.spawn((
        ChildOf(radar_panel),
        HudImageRole::RadarPlayerBlip,
        ImageNode {
            color: Color::srgba(0.85, 1.0, 0.85, 0.85),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(47.0),
            top: Val::Percent(47.0),
            width: Val::Percent(6.0),
            height: Val::Percent(6.0),
            ..default()
        },
    ));

    let full = || Node {
        position_type: PositionType::Absolute,
        width: Val::Percent(100.0),
        height: Val::Percent(100.0),
        ..default()
    };
    let map_screen = commands
        .spawn((
            ChildOf(root),
            MapOverlayPanel,
            MapScreenPart::Screen,
            Node {
                position_type: PositionType::Absolute,
                display: Display::None,
                ..default()
            },
        ))
        .id();
    let panel = || Node {
        position_type: PositionType::Absolute,
        top: Val::Percent(18.333),
        height: Val::Percent(63.333),
        overflow: Overflow::clip(),
        ..default()
    };
    let map_panel = commands
        .spawn((ChildOf(map_screen), MapScreenPart::MapPanel, panel()))
        .id();
    let map_content = commands
        .spawn((ChildOf(map_panel), MapScreenPart::MapContent, full()))
        .id();
    let stretched = || ImageNode {
        image_mode: NodeImageMode::Stretch,
        ..default()
    };
    let map_picture = Node {
        position_type: PositionType::Absolute,
        left: map_percent(MAP_FRAME_PX),
        top: map_percent(MAP_FRAME_PX),
        width: map_percent(MAP_OVERLAY_PX),
        height: map_percent(MAP_OVERLAY_PX),
        ..default()
    };
    // The shade lies over the map once by itself and once as part of the panel.
    commands.spawn((
        ChildOf(map_content),
        HudImageRole::MapOverlayBg,
        stretched(),
        map_picture.clone(),
    ));
    commands.spawn((
        ChildOf(map_content),
        HudImageRole::MapFrameBg,
        stretched(),
        map_picture,
    ));
    commands.spawn((
        ChildOf(map_panel),
        HudImageRole::MapFrameBg,
        stretched(),
        full(),
    ));
    let map_marks = commands
        .spawn((ChildOf(map_panel), MapScreenPart::MapContent, full()))
        .id();

    for idx in 0..MAX_RADAR_BLIPS {
        commands.spawn((
            ChildOf(map_marks),
            MapBlipNode(idx),
            BackgroundColor(Color::srgb(0.95, 0.25, 0.2)),
            Node {
                position_type: PositionType::Absolute,
                display: Display::None,
                ..default()
            },
        ));
    }

    let spot = commands
        .spawn((
            ChildOf(map_marks),
            HudImageRole::MapPlayerSpot,
            stretched(),
            Node {
                position_type: PositionType::Absolute,
                width: map_percent(16.0),
                height: map_percent(16.0),
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(spot),
        HudImageRole::MapPlayerBlip,
        stretched(),
        Node {
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
    ));

    let list_panel = commands
        .spawn((
            ChildOf(map_screen),
            MapScreenPart::ListPanel,
            HudImageRole::ScoreboardBg,
            stretched(),
            panel(),
        ))
        .id();
    let rows = commands
        .spawn((
            ChildOf(list_panel),
            MapScreenPart::Rows,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(5.79),
                top: Val::Percent(5.263),
                width: Val::Percent(90.3),
                height: Val::Percent(89.47),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::FlexStart,
                // A long list goes on below the panel, as in the original (0x1014d390).
                ..default()
            },
        ))
        .id();
    for idx in 0..MAX_OBJECTIVE_ROWS {
        commands.spawn((
            ChildOf(rows),
            MapScreenPart::Row(idx),
            ImageNode::default(),
            Node {
                display: Display::None,
                flex_shrink: 0.0,
                ..default()
            },
        ));
    }

    commands.spawn((
        ChildOf(root),
        MirrorHud::Bezel,
        HudImageRole::MirrorFrame,
        BackgroundColor(Color::srgb(0.045, 0.05, 0.055)),
        // The frame is 4 of its 64 pixels wide.
        ImageNode::default().with_mode(NodeImageMode::Sliced(TextureSlicer {
            border: BorderRect::all(4.0),
            max_corner_scale: 1.5,
            ..default()
        })),
        Node {
            position_type: PositionType::Absolute,
            display: Display::None,
            ..default()
        },
    ));

    let top_center = commands
        .spawn((
            ChildOf(root),
            MirrorHud::Feed,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(10.0),
                left: Val::Percent(26.0),
                right: Val::Percent(26.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(3.0),
                ..default()
            },
            children![
                (
                    HudBitmapBanner::FeedTop,
                    ImageNode::default(),
                    Node {
                        display: Display::None,
                        ..default()
                    },
                ),
                (
                    HudTextRole::FeedTop,
                    Text::new(""),
                    TextFont {
                        font_size: FontSize::Px(15.0),
                        ..default()
                    },
                    TextLayout {
                        justify: Justify::Center,
                        ..default()
                    },
                    TextColor(Color::WHITE),
                    TextShadow {
                        offset: Vec2::new(1.5, 1.5),
                        color: Color::srgba(0.0, 0.0, 0.0, 0.92),
                    },
                ),
                (
                    Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        column_gap: Val::Px(5.0),
                        ..default()
                    },
                    children![
                        (
                            HudImageRole::ObjectiveCheck,
                            ImageNode::default(),
                            Node {
                                width: Val::Px(13.0),
                                height: Val::Px(13.0),
                                display: Display::None,
                                ..default()
                            },
                        ),
                        (
                            HudBitmapBanner::ModeSub,
                            ImageNode::default(),
                            Node {
                                display: Display::None,
                                ..default()
                            },
                        ),
                        (
                            HudTextRole::ModeSub,
                            Text::new(""),
                            TextFont {
                                font_size: FontSize::Px(11.5),
                                ..default()
                            },
                            TextLayout {
                                justify: Justify::Center,
                                ..default()
                            },
                            TextColor(Color::srgba(0.75, 0.98, 0.80, 0.88)),
                            TextShadow {
                                offset: Vec2::new(1.0, 1.0),
                                color: Color::srgba(0.0, 0.0, 0.0, 0.88),
                            },
                        ),
                    ],
                ),
            ],
        ))
        .id();
    for row in 0..SCORE_TICKER_ROWS {
        commands.spawn((
            ChildOf(top_center),
            HudBitmapBanner::ScoreTicker(row),
            ImageNode::default(),
            Node {
                display: Display::None,
                ..default()
            },
        ));
    }

    // Retail DLL 0x101402c0 (H5): two-line bottom-centered Scored-mode SALVAGE display
    // (amount centered at y = 0.9*(H - h), label directly above it).
    commands.spawn((
        ChildOf(root),
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Percent(10.0),
            left: Val::Percent(10.0),
            right: Val::Percent(10.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::Px(6.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        children![
            (
                HudBitmapBanner::SalvageLabel,
                ImageNode::default(),
                Node {
                    display: Display::None,
                    ..default()
                },
            ),
            (
                HudBitmapBanner::Salvage,
                ImageNode::default(),
                Node {
                    display: Display::None,
                    ..default()
                },
            ),
        ],
    ));

    // Retail DLL 0x1008ca6a..0x1008cb65 (R6): 7 screen-space lens-flare ghosts along the sun axis.
    for idx in 0..LENS_FLARE_GHOST_COUNT * (MAX_LAMP_FLARES + 1) {
        commands.spawn((
            ChildOf(root),
            LensFlareGhostSprite(idx),
            ImageNode::default(),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(50.0),
                top: Val::Percent(50.0),
                width: Val::Px(32.0),
                height: Val::Px(32.0),
                display: Display::None,
                ..default()
            },
            ZIndex(-5),
        ));
    }

    commands.spawn((
        ChildOf(top_center),
        TimerBadgePanel,
        BackgroundColor(Color::srgba(0.06, 0.05, 0.02, 0.78)),
        BorderColor::all(Color::srgba(0.98, 0.74, 0.20, 0.88)),
        Node {
            padding: UiRect::axes(Val::Px(8.0), Val::Px(2.0)),
            border: UiRect::all(Val::Px(1.0)),
            display: Display::None,
            ..default()
        },
        children![
            (
                HudBitmapBanner::TimerBadge,
                ImageNode::default(),
                Node {
                    display: Display::None,
                    ..default()
                },
            ),
            (
                HudTextRole::TimerBadge,
                Text::new(""),
                TextFont {
                    font_size: FontSize::Px(12.0),
                    ..default()
                },
                TextLayout::no_wrap(),
                TextColor(Color::srgb(1.0, 0.90, 0.36)),
                TextShadow {
                    offset: Vec2::new(1.0, 1.0),
                    color: Color::srgba(0.0, 0.0, 0.0, 0.90),
                },
            ),
        ],
    ));

    commands.spawn((
        ChildOf(top_center),
        HudBitmapBanner::PotatoFuse,
        ImageNode::default(),
        Node {
            display: Display::None,
            ..default()
        },
    ));
    commands.spawn((
        ChildOf(top_center),
        HudTextRole::PotatoFuse,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(26.0),
            ..default()
        },
        TextColor(Color::NONE),
    ));

    let top_right = commands
        .spawn((
            ChildOf(root),
            MirrorHud::Loadout,
            HudCockpitDuplicate,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(18.75),
                right: Val::Px(24.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::FlexStart,
                column_gap: Val::Px(12.0),
                ..default()
            },
        ))
        .id();

    // S1 (DLL 0x10157138): horizontal row of equipped yellow shield icons at (115/640=18%, 19/480=4%)
    let shield_row = commands
        .spawn((
            ChildOf(root),
            MirrorHud::Shields,
            HudCockpitDuplicate,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(18.0),
                top: Val::Percent(4.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(14.0),
                ..default()
            },
        ))
        .id();
    for idx in 0..MAX_SHIELD_SLOTS {
        let frame = commands
            .spawn((
                ChildOf(shield_row),
                ShieldHudSlot(idx),
                BorderColor::all(Color::srgba(0.0, 0.0, 0.0, 0.125)),
                Node {
                    width: Val::Px(36.0),
                    height: Val::Px(36.0),
                    border: UiRect::all(Val::Px(2.0)),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    display: Display::None,
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(frame),
            ShieldHudIcon(idx),
            ImageNode {
                color: Color::srgba(1.0, 1.0, 1.0, 0.25),
                ..default()
            },
            Node {
                width: Val::Px(32.0),
                height: Val::Px(32.0),
                ..default()
            },
        ));
    }

    let wpn_col = commands
        .spawn((
            ChildOf(top_right),
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(4.0),
                ..default()
            },
        ))
        .id();

    for idx in 0..MAX_WEAPON_ROWS {
        let row = commands
            .spawn((
                ChildOf(wpn_col),
                WeaponRowContainer(idx),
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(2.0),
                    display: Display::None,
                    ..default()
                },
            ))
            .id();

        // Amber bar over the first rear weapon, as wide as the icon (`0x10155900..0x10155dc0`).
        commands.spawn((
            ChildOf(row),
            HudBarRole::WeaponDivider(idx),
            BackgroundColor(Color::NONE),
            Node {
                margin: UiRect::new(Val::Px(30.0), Val::Px(0.0), Val::Px(-3.0), Val::Px(4.0)),
                width: Val::Px(108.0),
                height: Val::Px(6.0),
                display: Display::None,
                ..default()
            },
        ));
        let top_line = commands
            .spawn((
                ChildOf(row),
                Node {
                    height: Val::Px(22.5),
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(6.0),
                    ..default()
                },
            ))
            .id();

        commands.spawn((
            ChildOf(top_line),
            WeaponDot(idx),
            ImageNode {
                color: Color::srgba(0.10, 0.96, 1.0, 0.95),
                ..default()
            },
            BackgroundColor(Color::NONE),
            Node {
                width: Val::Px(24.0),
                height: Val::Px(24.0),
                border_radius: BorderRadius::MAX,
                ..default()
            },
        ));

        let bar_box = commands
            .spawn((
                ChildOf(top_line),
                BackgroundColor(Color::NONE),
                Node {
                    width: Val::Px(108.0),
                    height: Val::Px(22.0),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    overflow: Overflow::clip(),
                    ..default()
                },
            ))
            .id();
        let wpn_icon_wrap = commands
            .spawn((
                ChildOf(bar_box),
                Node {
                    width: Val::Px(108.0),
                    height: Val::Px(22.0),
                    flex_shrink: 0.0,
                    overflow: Overflow::clip(),
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(wpn_icon_wrap),
            HudImageRole::WeaponIcon(idx),
            stretched_image(),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Px(108.0),
                height: Val::Px(22.0),
                ..default()
            },
        ));
        // Retail NH3 (`0x10155fd9..0x101561ee`): bright left-to-right recharge wipe over dim base icon.
        let wpn_lit_clip = commands
            .spawn((
                ChildOf(wpn_icon_wrap),
                HudBarRole::WeaponChargeClip(idx),
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Px(0.0),
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    overflow: Overflow::clip(),
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(wpn_lit_clip),
            HudImageRole::WeaponIconLit(idx),
            stretched_image(),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Px(108.0),
                height: Val::Px(22.0),
                ..default()
            },
        ));
        commands.spawn((
            ChildOf(bar_box),
            HudTextRole::WeaponLabel(idx),
            Text::new(""),
            TextFont {
                font_size: FontSize::Px(10.0),
                ..default()
            },
            TextLayout::no_wrap(),
            TextColor(Color::srgba(1.0, 0.78, 0.70, 0.95)),
            TextShadow {
                offset: Vec2::new(1.0, 1.0),
                color: Color::srgba(0.0, 0.0, 0.0, 0.85),
            },
            Node {
                min_width: Val::Px(0.0),
                flex_shrink: 1.0,
                overflow: Overflow::clip(),
                ..default()
            },
        ));

        let ammo_track = commands
            .spawn((
                ChildOf(top_line),
                Node {
                    width: Val::Px(30.0),
                    height: Val::Px(22.5),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    overflow: Overflow::clip(),
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(ammo_track),
            HudBarRole::WeaponAmmo(idx),
            BackgroundColor(Color::NONE),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                bottom: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
        ));
        commands.spawn((
            ChildOf(ammo_track),
            HudTextRole::WeaponAmmoCount(idx),
            Text::new(""),
            TextFont {
                font_size: FontSize::Px(10.0),
                ..default()
            },
            TextLayout::no_wrap(),
            TextColor(Color::srgba(0.95, 1.0, 0.94, 0.96)),
            TextShadow {
                offset: Vec2::new(1.0, 1.0),
                color: Color::srgba(0.0, 0.0, 0.0, 0.92),
            },
        ));

        let reload_track = commands
            .spawn((
                ChildOf(row),
                BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.0)),
                Node {
                    margin: UiRect::left(Val::Px(30.0)),
                    width: Val::Px(144.0),
                    height: Val::Px(3.0),
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(reload_track),
            HudBarRole::WeaponReload(idx),
            BackgroundColor(Color::srgba(0.98, 0.86, 0.25, 0.85)),
            Node {
                width: Val::Percent(0.0),
                height: Val::Percent(100.0),
                ..default()
            },
        ));
    }

    let spec_col = commands
        .spawn((
            ChildOf(top_right),
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(9.0),
                ..default()
            },
        ))
        .id();

    for idx in 0..MAX_SPECIAL_ROWS {
        let row = commands
            .spawn((
                ChildOf(spec_col),
                SpecialRowContainer(idx),
                Node {
                    height: Val::Px(22.5),
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(6.0),
                    display: Display::None,
                    ..default()
                },
            ))
            .id();

        commands.spawn((
            ChildOf(row),
            SpecialDot(idx),
            ImageNode {
                color: Color::srgba(1.0, 0.90, 0.14, 0.95),
                ..default()
            },
            BackgroundColor(Color::NONE),
            Node {
                width: Val::Px(24.0),
                height: Val::Px(24.0),
                border_radius: BorderRadius::MAX,
                ..default()
            },
        ));

        let sbox = commands
            .spawn((
                ChildOf(row),
                Node {
                    width: Val::Px(45.0),
                    height: Val::Px(22.5),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    overflow: Overflow::clip(),
                    ..default()
                },
            ))
            .id();
        let spc_icon_wrap = commands
            .spawn((
                ChildOf(sbox),
                Node {
                    width: Val::Px(45.0),
                    height: Val::Px(22.5),
                    flex_shrink: 0.0,
                    overflow: Overflow::clip(),
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(spc_icon_wrap),
            HudImageRole::SpecialIcon(idx),
            stretched_image(),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Px(45.0),
                height: Val::Px(22.5),
                ..default()
            },
        ));
        let spc_lit_clip = commands
            .spawn((
                ChildOf(spc_icon_wrap),
                HudBarRole::SpecialChargeClip(idx),
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Px(0.0),
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    overflow: Overflow::clip(),
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(spc_lit_clip),
            HudImageRole::SpecialIconLit(idx),
            stretched_image(),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Px(45.0),
                height: Val::Px(22.5),
                ..default()
            },
        ));
        commands.spawn((
            ChildOf(sbox),
            HudTextRole::SpecialLabel(idx),
            Text::new(""),
            TextFont {
                font_size: FontSize::Px(10.0),
                ..default()
            },
            TextLayout::no_wrap(),
            TextColor(Color::srgba(1.0, 0.92, 0.58, 0.96)),
            TextShadow {
                offset: Vec2::new(1.0, 1.0),
                color: Color::srgba(0.0, 0.0, 0.0, 0.85),
            },
            Node {
                min_width: Val::Px(0.0),
                flex_shrink: 1.0,
                overflow: Overflow::clip(),
                ..default()
            },
        ));

        let sammo = commands
            .spawn((
                ChildOf(row),
                Node {
                    width: Val::Px(30.0),
                    height: Val::Px(22.5),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    overflow: Overflow::clip(),
                    ..default()
                },
            ))
            .id();
        commands.spawn((
            ChildOf(sammo),
            HudBarRole::SpecialAmmo(idx),
            BackgroundColor(Color::NONE),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                bottom: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
        ));
        commands.spawn((
            ChildOf(sammo),
            HudTextRole::SpecialAmmoCount(idx),
            Text::new(""),
            TextFont {
                font_size: FontSize::Px(10.0),
                ..default()
            },
            TextLayout::no_wrap(),
            TextColor(Color::srgba(1.0, 0.96, 0.82, 0.96)),
            TextShadow {
                offset: Vec2::new(1.0, 1.0),
                color: Color::srgba(0.0, 0.0, 0.0, 0.92),
            },
        ));
    }

    commands.spawn((
        ChildOf(root),
        HudImageRole::TroutBadge,
        ImageNode::default(),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(184.0),
            right: Val::Px(16.0),
            width: Val::Px(64.0),
            height: Val::Px(64.0),
            display: Display::None,
            ..default()
        },
    ));

    let overhead = commands
        .spawn((
            ChildOf(root),
            TargetOverheadBox,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(50.0),
                top: Val::Percent(40.0),
                margin: UiRect::left(Val::Px(-50.0)),
                width: Val::Px(100.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(4.0),
                display: Display::None,
                ..default()
            },
        ))
        .id();

    let green = Color::srgb(0.0, 1.0, 0.0);
    commands.spawn((
        ChildOf(overhead),
        lost_hud_text(LostHudText::TargetName, 13.0, green),
        // Above the box, which stays where it is.
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Percent(100.0),
            margin: UiRect::bottom(Val::Px(3.0)),
            ..default()
        },
    ));
    commands.spawn((
        ChildOf(overhead),
        lost_hud_text(LostHudText::TargetPoints, 10.0, Color::WHITE),
        // Above the box, which stays where it is.
        Node {
            position_type: PositionType::Absolute,
            bottom: Val::Percent(100.0),
            margin: UiRect::bottom(Val::Px(20.0)),
            ..default()
        },
    ));
    let oh_row = commands
        .spawn((
            ChildOf(overhead),
            Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(4.0),
                ..default()
            },
        ))
        .id();

    let oh_bar = commands
        .spawn((
            ChildOf(oh_row),
            // Same bar as the player's: red stub, yellow, green, grey for what is gone (0x10142880).
            Node {
                width: Val::Px(76.0),
                height: Val::Px(9.0),
                flex_direction: FlexDirection::Row,
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(oh_bar),
        HudBarRole::TargetRedStub,
        BackgroundColor(hud_blend(Color::srgb(1.0, 0.0, 0.0), BLEND_90, 1.0)),
        Node {
            width: Val::Percent(5.0),
            height: Val::Percent(100.0),
            ..default()
        },
    ));
    commands.spawn((
        ChildOf(oh_bar),
        HudBarRole::TargetInternalBar,
        HudImageRole::LifeBarInternal,
        ImageNode {
            color: hud_blend(Color::srgb(1.0, 1.0, 0.0), BLEND_90, 1.0),
            image_mode: NodeImageMode::Stretch,
            ..default()
        },
        Node {
            width: Val::Percent(30.0),
            height: Val::Percent(100.0),
            ..default()
        },
    ));
    commands.spawn((
        ChildOf(oh_bar),
        HudBarRole::TargetArmorBar,
        HudImageRole::LifeBarArmor,
        ImageNode {
            color: hud_blend(Color::srgb(0.0, 1.0, 0.0), BLEND_90, 1.0),
            image_mode: NodeImageMode::Stretch,
            ..default()
        },
        Node {
            width: Val::Percent(70.0),
            height: Val::Percent(100.0),
            ..default()
        },
    ));
    commands.spawn((ChildOf(oh_bar), condition_lost()));

    commands.spawn((
        ChildOf(overhead),
        HudImageRole::TargetBracket,
        ImageNode {
            color: Color::srgba(1.0, 0.25, 0.18, 0.85),
            ..default()
        },
        Node {
            width: Val::Px(42.0),
            height: Val::Px(32.0),
            display: Display::None,
            ..default()
        },
    ));

    commands.spawn((
        ChildOf(root),
        HudImageRole::TargetEdgeArrow,
        ImageNode {
            // Retail DLL 0x10154207 draws `t_arrow.tga` untinted (`0xffffffff`); the blue tint is in the TGA.
            color: Color::WHITE,
            ..default()
        },
        UiTransform::default(),
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(7.0),
            top: Val::Percent(48.0),
            width: Val::Px(20.0),
            height: Val::Px(20.0),
            display: Display::None,
            ..default()
        },
    ));

    let reticle_wrap = commands
        .spawn((
            ChildOf(root),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .id();

    commands.spawn((
        ChildOf(reticle_wrap),
        HudImageRole::Reticle,
        ImageNode {
            color: Color::srgba(1.0, 1.0, 0.72, 0.72),
            ..default()
        },
        Node {
            // Retail 640x480 reticle (40x40 px = 8.333% height), locked 1:1 square so 16:9 widescreen never stretches it
            height: Val::Percent(8.333),
            aspect_ratio: Some(1.0),
            ..default()
        },
    ));

    let lock_container = commands
        .spawn((
            ChildOf(root),
            LockOnContainer,
            Node {
                position_type: PositionType::Absolute,
                display: Display::None,
                ..default()
            },
        ))
        .id();
    // Four red brackets hug the target box, each a quarter of its size (0x10154060).
    for (corner_idx, (right, bottom)) in
        [(false, false), (true, false), (true, true), (false, true)]
            .into_iter()
            .enumerate()
    {
        let side = |far: bool| {
            if far {
                Val::Percent(75.0)
            } else {
                Val::Px(0.0)
            }
        };
        commands.spawn((
            ChildOf(lock_container),
            HudImageRole::LockCorner(corner_idx),
            ImageNode {
                flip_x: right,
                flip_y: bottom,
                rect: Some(Rect::new(0.0, 0.0, 6.0, 6.0)),
                image_mode: NodeImageMode::Stretch,
                ..default()
            },
            Node {
                position_type: PositionType::Absolute,
                left: side(right),
                top: side(bottom),
                width: Val::Percent(25.0),
                height: Val::Percent(25.0),
                ..default()
            },
        ));
    }
    for piece in 0..4usize {
        commands.spawn((
            ChildOf(lock_container),
            HudImageRole::LockPiece(piece),
            ImageNode {
                image_mode: NodeImageMode::Stretch,
                ..default()
            },
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(150.0),
                height: Val::Percent(150.0),
                display: Display::None,
                ..default()
            },
        ));
    }
    commands.spawn((
        ChildOf(lock_container),
        HudImageRole::TargetShield,
        ImageNode {
            color: Color::srgb(1.0, 1.0, 0.0),
            image_mode: NodeImageMode::Stretch,
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            display: Display::None,
            ..default()
        },
    ));

    commands.spawn((
        ChildOf(root),
        HudTextRole::ReticleStatus,
        Text::new(""),
        TextFont {
            font_size: FontSize::Px(14.0),
            ..default()
        },
        TextColor(Color::srgb(1.0, 0.30, 0.18)),
        TextShadow {
            offset: Vec2::new(1.5, 1.5),
            color: Color::srgba(0.0, 0.0, 0.0, 0.9),
        },
        Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(50.0),
            top: Val::Percent(54.5),
            margin: UiRect::left(Val::Px(-75.0)),
            ..default()
        },
    ));

    commands.spawn((
        ChildOf(root),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(10.0),
            right: Val::Percent(10.0),
            bottom: Val::Percent(18.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        children![
            (
                HudBitmapBanner::PromptBanner,
                ImageNode::default(),
                Node {
                    display: Display::None,
                    ..default()
                },
            ),
            (
                HudTextRole::PromptBanner,
                Text::new(""),
                TextFont {
                    font_size: FontSize::Px(15.0),
                    ..default()
                },
                TextColor(Color::srgb(1.0, 0.94, 0.48)),
                TextShadow {
                    offset: Vec2::new(1.5, 1.5),
                    color: Color::srgba(0.0, 0.0, 0.0, 0.9),
                },
            ),
        ],
    ));

    let internal_row = commands
        .spawn((
            CornerIcons,
            ChildOf(root),
            HudCockpitDuplicate,
            HudVehicleOnly,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(1.2),
                bottom: Val::Percent(8.1),
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                row_gap: Val::Px(6.0),
                column_gap: Val::Px(6.0),
                ..default()
            },
        ))
        .id();

    for idx in 0..4 {
        commands.spawn((
            ChildOf(internal_row),
            HudImageRole::InternalIcon(idx),
            ImageNode {
                color: Color::srgba(0.45, 0.22, 0.18, 0.44),
                ..default()
            },
            Node {
                width: Val::Px(45.0),
                height: Val::Px(45.0),
                ..default()
            },
        ));
    }

    // Gauge boxes and everything in them sit where 0x101524d6 and 0x101526d0 put them.
    let gauge_box = |commands: &mut Commands, left_pct: f32| {
        commands
            .spawn((
                ChildOf(root),
                HudCockpitDuplicate,
                HudVehicleOnly,
                GaugeBox(left_pct),
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Percent(left_pct),
                    bottom: Val::Percent(GAUGE_BOTTOM),
                    width: Val::Px(135.0),
                    height: Val::Px(66.0),
                    ..default()
                },
            ))
            .id()
    };
    let gauge_part = |left: f32, top: f32, width: f32, height: f32| Node {
        position_type: PositionType::Absolute,
        left: Val::Px(left),
        top: Val::Px(top),
        width: Val::Px(width),
        height: Val::Px(height),
        ..default()
    };
    let gauge_arc = |commands: &mut Commands, parent, clip, dial| {
        let clip = commands
            .spawn((
                ChildOf(parent),
                clip,
                Node {
                    width: Val::Percent(0.0),
                    overflow: Overflow::clip(),
                    ..gauge_part(0.0, 0.0, 0.0, 66.0)
                },
            ))
            .id();
        commands.spawn((
            ChildOf(clip),
            dial,
            stretched_image(),
            gauge_part(0.0, 0.0, 135.0, 66.0),
        ));
    };
    let caption_text = |label: &str| {
        (
            Text::new(label),
            TextFont {
                font_size: FontSize::Px(10.5),
                ..default()
            },
            TextColor(label_silver),
            TextShadow {
                offset: Vec2::new(1.0, 1.0),
                color: Color::srgba(0.0, 0.0, 0.0, 0.85),
            },
        )
    };

    let tach_box = gauge_box(commands, 22.97);
    gauge_arc(
        commands,
        tach_box,
        HudBarRole::TachArcClip,
        HudImageRole::TachDial,
    );
    commands.spawn((
        ChildOf(tach_box),
        HudTextRole::RpmCaption,
        caption_text("RPM\nx100"),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(19.2),
            top: Val::Px(8.0),
            ..default()
        },
    ));
    let rpm_caption_box = commands
        .spawn((
            ChildOf(tach_box),
            RpmCaptionContainer,
            Node {
                display: Display::None,
                ..gauge_part(0.0, 0.0, 135.0, 66.0)
            },
        ))
        .id();
    for (role, at) in [
        (
            HudImageRole::RpmCaptionSprite,
            gauge_part(19.2, 10.8, 28.8, 14.4),
        ),
        (
            HudImageRole::X100CaptionSprite,
            gauge_part(22.8, 27.6, 24.0, 12.0),
        ),
    ] {
        commands.spawn((
            ChildOf(rpm_caption_box),
            role,
            stretched_image(),
            Node {
                display: Display::None,
                ..at
            },
        ));
    }
    // Our own gear readout, shown only with the helper overlays.
    commands.spawn((
        ChildOf(tach_box),
        HudTextRole::GearGlyph,
        Text::new("1"),
        TextFont {
            font_size: FontSize::Px(15.0),
            ..default()
        },
        TextColor(Color::srgb(1.0, 0.86, 0.24)),
        TextShadow {
            offset: Vec2::new(1.0, 1.0),
            color: Color::srgba(0.0, 0.0, 0.0, 0.92),
        },
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(2.0),
            top: Val::Px(10.0),
            ..default()
        },
    ));
    for i in 0..2 {
        commands.spawn((
            ChildOf(tach_box),
            HudImageRole::TachDigit(i),
            stretched_image(),
            gauge_part(50.9 + 24.0 * i as f32, 7.2, 24.0, 24.0),
        ));
    }

    let speed_box = gauge_box(commands, 62.97);
    gauge_arc(
        commands,
        speed_box,
        HudBarRole::SpeedArcClip,
        HudImageRole::SpeedDial,
    );
    // Retail has room for four digits. Ours never needs the first.
    for i in 0..3 {
        commands.spawn((
            ChildOf(speed_box),
            HudImageRole::SpeedDigit(i),
            stretched_image(),
            gauge_part(26.9 + 24.0 * i as f32, 7.2, 24.0, 24.0),
        ));
    }
    commands.spawn((
        ChildOf(speed_box),
        HudTextRole::SpeedCaption,
        caption_text("MPH"),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(103.2),
            top: Val::Px(10.8),
            ..default()
        },
    ));
    commands.spawn((
        ChildOf(speed_box),
        HudImageRole::MphCaptionSprite,
        stretched_image(),
        Node {
            display: Display::None,
            ..gauge_part(103.2, 10.8, 28.8, 14.4)
        },
    ));

    let threat_row = commands
        .spawn((
            CornerIcons,
            ChildOf(root),
            HudCockpitDuplicate,
            HudVehicleOnly,
            Node {
                position_type: PositionType::Absolute,
                right: Val::Percent(1.1),
                bottom: Val::Percent(8.1),
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                row_gap: Val::Px(6.0),
                column_gap: Val::Px(6.0),
                ..default()
            },
        ))
        .id();

    for idx in 0..4 {
        commands.spawn((
            ChildOf(threat_row),
            HudImageRole::ThreatIcon(idx),
            ImageNode {
                color: Color::srgba(0.45, 0.45, 0.25, 0.44),
                ..default()
            },
            Node {
                width: Val::Px(45.0),
                height: Val::Px(45.0),
                ..default()
            },
        ));
    }

    let cond_frame = commands
        .spawn((
            ChildOf(root),
            HudCockpitDuplicate,
            // 0x101408f0: the original draws no life bar on foot.
            HudVehicleOnly,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(11.56),
                bottom: Val::Percent(1.1),
                width: Val::Percent(76.88),
                height: Val::Percent(4.0),
                flex_direction: FlexDirection::Row,
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .id();

    // Retail NH10: 20-unit red critical stub at the left end of the condition bar.
    commands.spawn((
        ChildOf(cond_frame),
        HudBarRole::RedStubCondFill,
        BackgroundColor(hud_blend(Color::srgb(1.0, 0.0, 0.0), BLEND_90, 1.0)),
        Node {
            width: Val::Percent(5.0),
            height: Val::Percent(100.0),
            ..default()
        },
    ));

    commands.spawn((
        ChildOf(cond_frame),
        HudBarRole::InternalCondFill,
        HudImageRole::LifeBarInternal,
        ImageNode {
            color: hud_blend(Color::srgb(1.0, 1.0, 0.0), BLEND_90, 1.0),
            image_mode: NodeImageMode::Stretch,
            ..default()
        },
        Node {
            width: Val::Percent(30.0),
            height: Val::Percent(100.0),
            ..default()
        },
    ));

    commands.spawn((
        ChildOf(cond_frame),
        HudBarRole::ArmorCondFill,
        HudImageRole::LifeBarArmor,
        ImageNode {
            color: hud_blend(Color::srgb(0.0, 1.0, 0.0), BLEND_90, 1.0),
            image_mode: NodeImageMode::Stretch,
            ..default()
        },
        Node {
            width: Val::Percent(65.0),
            height: Val::Percent(100.0),
            ..default()
        },
    ));
    commands.spawn((ChildOf(cond_frame), condition_lost()));
    let own_points = commands
        .spawn((
            ChildOf(cond_frame),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(own_points),
        lost_hud_text(LostHudText::OwnPoints, 14.0, Color::WHITE),
    ));

    let scoreboard_panel = commands
        .spawn((
            ChildOf(root),
            MirrorHud::Scoreboard,
            ScoreboardPanel,
            HudImageRole::ScoreboardBg,
            ImageNode {
                color: Color::srgba(1.0, 1.0, 1.0, 0.94),
                image_mode: NodeImageMode::Stretch,
                visual_box: VisualBox::BorderBox,
                ..default()
            },
            BackgroundColor(Color::srgba(0.03, 0.04, 0.06, 0.90)),
            BorderColor::all(Color::srgba(0.98, 0.72, 0.22, 0.92)),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(14.0),
                right: Val::Percent(14.0),
                top: Val::Px(154.0),
                padding: UiRect::all(Val::Px(14.0)),
                border: UiRect::all(Val::Px(2.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(3.0),
                display: Display::None,
                ..default()
            },
        ))
        .id();
    commands.spawn((
        ChildOf(scoreboard_panel),
        HudTextRole::ScoreboardBody,
        Text::new("SCOREBOARD"),
        TextFont {
            font_size: FontSize::Px(13.0),
            ..default()
        },
        TextColor(cream_text),
    ));
    // Retail H10: pooled bitmap-font scoreboard rows rendered onto `textbg.tga`.
    for row_idx in 0..MAX_SCOREBOARD_BITMAP_LINES {
        commands.spawn((
            ChildOf(scoreboard_panel),
            HudBitmapBanner::ScoreboardLine(row_idx),
            // Rows differ by a pixel in height; keeping the aspect would shift their columns.
            ImageNode {
                image_mode: NodeImageMode::Stretch,
                ..default()
            },
            Node {
                display: Display::None,
                ..default()
            },
        ));
    }

    // Retail DLL 0x100c08d0 / 0x10096330 / 0x10075f30 (M1): pooled floating 3D world name labels
    // over multiplayer/melee cars, pedestrians, and Capture the Trout bases.
    for idx in 0..MAX_WORLD_LABELS {
        commands.spawn((
            ChildOf(root),
            HudWorldLabelRoot(idx),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(50.0),
                top: Val::Percent(50.0),
                display: Display::None,
                align_items: AlignItems::FlexStart,
                justify_content: JustifyContent::Center,
                ..default()
            },
            children![
                (
                    HudWorldLabelImage(idx),
                    ImageNode::default(),
                    Node {
                        display: Display::None,
                        ..default()
                    },
                ),
                (
                    HudWorldLabelText(idx),
                    Text::new(""),
                    TextFont {
                        font_size: FontSize::Px(13.0),
                        ..default()
                    },
                    TextLayout::no_wrap(),
                    TextColor(Color::WHITE),
                    TextShadow {
                        offset: Vec2::new(1.0, 1.0),
                        color: Color::srgba(0.0, 0.0, 0.0, 0.92),
                    },
                    Node {
                        display: Display::None,
                        ..default()
                    },
                ),
            ],
        ));
    }

    root
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn sync_retail_bitmap_hud_system(
    state: Option<Res<HudState>>,
    art: Res<HudArtwork>,
    world_labels: Res<WorldNameLabels>,
    overlays: Res<RetailHudOverlays>,
    (ui_scale, windows, mut board_q): (
        Option<Res<UiScale>>,
        Query<&Window, With<bevy::window::PrimaryWindow>>,
        Query<
            &mut Node,
            (
                With<ScoreboardPanel>,
                Without<HudTextRole>,
                Without<HudBitmapBanner>,
                Without<HudWorldLabelRoot>,
                Without<HudWorldLabelImage>,
                Without<HudWorldLabelText>,
            ),
        >,
    ),
    mut cache: ResMut<BitmapFontLineCache>,
    mut images: Option<ResMut<Assets<Image>>>,
    mut banner_text_q: Query<
        (&HudTextRole, &Text, &TextColor, &mut Node),
        (
            Without<HudBitmapBanner>,
            Without<HudWorldLabelRoot>,
            Without<HudWorldLabelImage>,
            Without<HudWorldLabelText>,
            Without<LensFlareGhostSprite>,
        ),
    >,
    mut banner_img_q: Query<
        (&HudBitmapBanner, &mut ImageNode, &mut Node),
        (
            Without<HudTextRole>,
            Without<HudWorldLabelRoot>,
            Without<HudWorldLabelImage>,
            Without<HudWorldLabelText>,
            Without<LensFlareGhostSprite>,
        ),
    >,
    mut wl_root_q: Query<
        (&HudWorldLabelRoot, &mut Node),
        (
            Without<HudTextRole>,
            Without<HudBitmapBanner>,
            Without<HudWorldLabelImage>,
            Without<HudWorldLabelText>,
            Without<LensFlareGhostSprite>,
        ),
    >,
    mut wl_img_q: Query<
        (&HudWorldLabelImage, &mut ImageNode, &mut Node),
        (
            Without<HudTextRole>,
            Without<HudBitmapBanner>,
            Without<HudWorldLabelRoot>,
            Without<HudWorldLabelText>,
            Without<LensFlareGhostSprite>,
        ),
    >,
    mut wl_txt_q: Query<
        (
            &HudWorldLabelText,
            &mut Text,
            &mut TextColor,
            &mut TextFont,
            &mut Node,
        ),
        (
            Without<HudTextRole>,
            Without<HudBitmapBanner>,
            Without<HudWorldLabelRoot>,
            Without<HudWorldLabelImage>,
            Without<LensFlareGhostSprite>,
        ),
    >,
) {
    let Some(state) = state else {
        return;
    };
    let font_ready =
        images.is_some() && art.bitmap_font_rgba.is_some() && art.bitmap_font_metrics.is_some();

    let mut get_or_rasterize = |line: &str, tabular: bool| -> Option<(Handle<Image>, f32, f32)> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return None;
        }
        let key = if tabular {
            format!("TAB:{line}")
        } else {
            trimmed.to_string()
        };
        if let Some(hit) = cache.entries.get(&key) {
            return Some(hit.clone());
        }
        let images = images.as_deref_mut()?;
        let metrics = art.bitmap_font_metrics.as_ref()?;
        let atlas = art.bitmap_font_rgba.as_deref()?;
        let (img, w, h) = if trimmed.contains('\n') {
            let (mut img, w, h) = rasterize_objective(trimmed, f32::MAX, true, metrics, atlas)?;
            img.sampler = bevy::image::ImageSampler::nearest();
            (img, w, h)
        } else if tabular {
            rasterize_retail_font_tabular_line(line, metrics, atlas)?
        } else {
            rasterize_retail_font_line(trimmed, metrics, atlas)?
        };
        if cache.entries.len() >= 160 {
            cache.entries.clear();
        }
        let handle = images.add(img);
        cache.entries.insert(key, (handle.clone(), w, h));
        Some((handle, w, h))
    };

    // H1 / H10: render FeedTop, ModeSub, TimerBadge, PromptBanner, and ScoreboardBody with the
    // real 1999 font.tga + font.met bitmap font whenever loaded, keeping fallback Text only when absent.
    let mut feed_top_val: Option<(String, Color)> = None;
    let mut mode_sub_val: Option<(String, Color)> = None;
    let mut timer_badge_val: Option<(String, Color)> = None;
    let mut potato_val: Option<(String, Color)> = None;
    let mut prompt_banner_val: Option<(String, Color)> = None;
    let mut scoreboard_lines: Vec<String> = Vec::new();
    let fallback_display = if font_ready {
        Display::None
    } else {
        Display::Flex
    };
    for (role, text, color, mut node) in &mut banner_text_q {
        match role {
            HudTextRole::FeedTop => {
                feed_top_val = Some((text.0.clone(), color.0));
                set_display(&mut node, fallback_display);
            }
            HudTextRole::ModeSub => {
                mode_sub_val = Some((text.0.clone(), color.0));
                set_display(&mut node, fallback_display);
            }
            HudTextRole::TimerBadge => {
                timer_badge_val = Some((text.0.clone(), color.0));
                set_display(&mut node, fallback_display);
            }
            HudTextRole::PotatoFuse => {
                potato_val = Some((text.0.clone(), color.0));
                set_display(&mut node, fallback_display);
            }
            HudTextRole::PromptBanner => {
                prompt_banner_val = Some((text.0.clone(), color.0));
                set_display(&mut node, fallback_display);
            }
            HudTextRole::ScoreboardBody => {
                if state.show_scoreboard {
                    scoreboard_lines = text
                        .0
                        .lines()
                        .filter(|l| !l.trim().is_empty())
                        .take(MAX_SCOREBOARD_BITMAP_LINES)
                        .map(|l| l.to_string())
                        .collect();
                }
                set_display(&mut node, fallback_display);
            }
            _ => {}
        }
    }
    let ui = ui_scale.as_deref().map_or(1.0, |s| s.0);
    let boost = small_screen_boost(ui);
    let board = windows.single().map_or(boost, |win| {
        let (w, h) = (win.width() / ui, win.height() / ui);
        scoreboard_boost(boost, w, h, scoreboard_lines.len())
    });
    let narrow = windows.single().is_ok_and(|w| w.height() > w.width());
    // What the frame leaves for a line on an upright phone.
    let line_room = (windows.single().ok().filter(|_| narrow))
        .map_or(f32::INFINITY, |win| win.width() / ui * 0.94 - 32.0);
    for mut node in &mut board_q {
        let side = Val::Percent(if board > 1.05 || narrow { 3.0 } else { 14.0 });
        set_left(&mut node, side);
        if node.right != side {
            node.right = side;
        }
    }
    // The strip between the radar and the weapon list, 26 to 74 % of the screen.
    let strip = windows
        .single()
        .map_or(600.0, |win| win.width() / ui * 0.48);
    let ticker = match (&overlays.score_ticker, &art.bitmap_font_metrics) {
        (Some(text), Some(metrics)) => score_ticker_rows(text, strip / SCORE_TICKER_SCALE, metrics),
        _ => Vec::new(),
    };
    // A long line would run into the weapon list.
    if let (Some((text, _)), Some(metrics)) = (&mut feed_top_val, &art.bitmap_font_metrics)
        && measure_retail_font_run(text, metrics) > strip
    {
        *text = wrap_retail_font(text, strip, metrics).join("\n");
    }
    // Upright the score sheet starts right below its first line.
    if narrow && state.show_scoreboard {
        feed_top_val = None;
    }
    for (kind, mut img_node, mut node) in &mut banner_img_q {
        let (raw, tint, scale) = match kind {
            HudBitmapBanner::FeedTop => (
                feed_top_val.as_ref().map(|v| v.0.as_str()).unwrap_or(""),
                feed_top_val.as_ref().map(|v| v.1).unwrap_or(Color::WHITE),
                1.0_f32,
            ),
            HudBitmapBanner::ModeSub => (
                mode_sub_val.as_ref().map(|v| v.0.as_str()).unwrap_or(""),
                mode_sub_val
                    .as_ref()
                    .map(|v| v.1)
                    .unwrap_or(Color::srgba(0.75, 0.98, 0.80, 0.88)),
                0.84 * boost,
            ),
            HudBitmapBanner::TimerBadge => (
                timer_badge_val.as_ref().map(|v| v.0.as_str()).unwrap_or(""),
                timer_badge_val
                    .as_ref()
                    .map(|v| v.1)
                    .unwrap_or(Color::srgb(1.0, 0.90, 0.36)),
                0.80_f32,
            ),
            HudBitmapBanner::PotatoFuse => (
                potato_val.as_ref().map_or("", |v| v.0.as_str()),
                potato_val.as_ref().map_or(Color::NONE, |v| v.1),
                2.0,
            ),
            HudBitmapBanner::PromptBanner => (
                prompt_banner_val
                    .as_ref()
                    .map(|v| v.0.as_str())
                    .unwrap_or(""),
                prompt_banner_val
                    .as_ref()
                    .map(|v| v.1)
                    .unwrap_or(Color::srgb(1.0, 0.94, 0.48)),
                0.92_f32,
            ),
            HudBitmapBanner::ScoreTicker(row) => (
                ticker.get(*row).map_or("", String::as_str),
                Color::srgba(0.95, 0.96, 0.65, 0.94),
                SCORE_TICKER_SCALE,
            ),
            HudBitmapBanner::SalvageLabel => (
                overlays.salvage_label.as_deref().unwrap_or(""),
                if overlays.salvage_label.is_some() {
                    overlays.salvage_color
                } else {
                    Color::srgb(0.28, 1.0, 0.36)
                },
                1.45_f32,
            ),
            HudBitmapBanner::Salvage => (
                overlays
                    .salvage_amount
                    .as_deref()
                    .or_else(|| overlays.salvage_banner.as_ref().map(|(s, _)| s.as_str()))
                    .unwrap_or(""),
                if overlays.salvage_amount.is_some() {
                    overlays.salvage_color
                } else {
                    overlays
                        .salvage_banner
                        .as_ref()
                        .map(|(_, c)| *c)
                        .unwrap_or(Color::srgb(0.28, 1.0, 0.36))
                },
                1.75_f32,
            ),
            HudBitmapBanner::ScoreboardLine(row_idx) => {
                let line = if state.show_scoreboard {
                    scoreboard_lines
                        .get(*row_idx)
                        .map(String::as_str)
                        // The key list is too wide for enlarged text.
                        .filter(|l| board <= 1.05 || !l.starts_with('['))
                        .unwrap_or("")
                } else {
                    ""
                };
                // Retail H10: `0xff9f9f9f` body tint, warm highlight for mode header.
                let color = if *row_idx == 0 {
                    Color::srgba(0.95, 0.84, 0.56, 1.0)
                } else if *row_idx == 1 {
                    Color::srgba(0.84, 0.84, 0.84, 1.0)
                } else {
                    Color::srgba(0.624, 0.624, 0.624, 1.0)
                };
                (line, color, 0.78 * board)
            }
        };
        let is_tabular =
            matches!(kind, HudBitmapBanner::ScoreboardLine(r) if *r >= 1) && !raw.starts_with('[');
        if font_ready && let Some((handle, w, h)) = get_or_rasterize(raw, is_tabular) {
            set_image_handle(&mut img_node, &handle);
            set_image_color(&mut img_node, tint);
            let scale = if matches!(kind, HudBitmapBanner::ScoreboardLine(_)) {
                scale.min(line_room / w)
            } else {
                scale
            };
            set_width(&mut node, Val::Px(w * scale));
            set_height(&mut node, Val::Px(h * scale));
            set_display(&mut node, Display::Flex);
        } else {
            set_display(&mut node, Display::None);
        }
    }

    // M1: update pooled floating world-space name labels for cars, pedestrians, and CTT bases.
    let show_world = state.visible && !state.show_scoreboard && !state.show_wireframe_map;
    for (HudWorldLabelRoot(idx), mut node) in &mut wl_root_q {
        if show_world && let Some(lbl) = world_labels.labels.get(*idx) {
            set_left(
                &mut node,
                quantise_pct((lbl.screen_norm[0] * 100.0).clamp(2.0, 96.0)),
            );
            set_top(
                &mut node,
                quantise_pct((lbl.screen_norm[1] * 100.0).clamp(2.0, 94.0)),
            );
            set_display(&mut node, Display::Flex);
        } else {
            set_display(&mut node, Display::None);
        }
    }
    for (HudWorldLabelImage(idx), mut img_node, mut node) in &mut wl_img_q {
        if show_world
            && font_ready
            && let Some(lbl) = world_labels.labels.get(*idx)
            && let Some((handle, w, h)) = get_or_rasterize(&lbl.text, false)
        {
            // Retail M1 (`0x100c08d0`): fixed retail bitmap font size; only vertical offset changes.
            let sw = w;
            let sh = h;
            set_image_handle(&mut img_node, &handle);
            set_image_color(&mut img_node, lbl.color);
            set_width(&mut node, Val::Px(sw));
            set_height(&mut node, Val::Px(sh));
            set_margin(
                &mut node,
                UiRect {
                    left: Val::Px(-sw * 0.5),
                    // An offset is where the text stands, not where it hangs.
                    top: quantise_px(if lbl.y_offset_px < 0.0 {
                        lbl.y_offset_px - sh
                    } else {
                        0.0
                    }),
                    ..default()
                },
            );
            set_display(&mut node, Display::Flex);
        } else {
            set_display(&mut node, Display::None);
        }
    }
    for (HudWorldLabelText(idx), mut text, mut color, mut font, mut node) in &mut wl_txt_q {
        if show_world
            && !font_ready
            && let Some(lbl) = world_labels.labels.get(*idx)
        {
            let sanitized = sanitize_hud_ascii(&lbl.text);
            set_text(&mut text, &sanitized);
            color.set_if_neq(TextColor(lbl.color));
            let fs = FontSize::Px(lbl.font_size);
            if font.font_size != fs {
                font.font_size = fs;
            }
            set_display(&mut node, Display::Flex);
        } else {
            set_display(&mut node, Display::None);
        }
    }
}

/// The HUD shrinks with the window; small text stops being readable on a phone.
fn small_screen_boost(ui_scale: f32) -> f32 {
    (0.8 / ui_scale).clamp(1.0, 1.7)
}

/// The score sheet grows for phones only as far as it fits, and shrinks when it has too many rows.
fn scoreboard_boost(wanted: f32, width: f32, height: f32, rows: usize) -> f32 {
    let wide = (width * 0.94 - 32.0) / (816.0 * 0.78);
    let tall = (height - 154.0 - 40.0) / (rows.max(1) as f32 * (22.0 * 0.78 + 3.0));
    wanted.min(wide).min(tall).max(0.5)
}

fn show_messages_in_scenes(
    state: Option<Res<HudState>>,
    mut texts: Query<(&HudTextRole, &mut Visibility), Without<HudBitmapBanner>>,
    mut banners: Query<(&HudBitmapBanner, &mut Visibility)>,
) {
    let scene = state.as_deref().filter(|s| s.scene);
    // Visible children show although the rest of the HUD is hidden.
    let show = |feed: bool, notice: bool| match scene {
        Some(s) if feed || (notice && s.mission_notification.is_some()) => Visibility::Visible,
        _ => Visibility::Inherited,
    };
    for (role, mut vis) in &mut texts {
        let (feed, notice) = (
            *role == HudTextRole::FeedTop,
            *role == HudTextRole::PromptBanner,
        );
        if feed || notice {
            vis.set_if_neq(show(feed, notice));
        }
    }
    for (role, mut vis) in &mut banners {
        let (feed, notice) = (
            *role == HudBitmapBanner::FeedTop,
            *role == HudBitmapBanner::PromptBanner,
        );
        if feed || notice {
            vis.set_if_neq(show(feed, notice));
        }
    }
}

fn sync_lens_flare_ghosts_system(
    state: Option<Res<HudState>>,
    art: Res<HudArtwork>,
    flare: Res<LensFlareOverlayState>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut ghosts: Query<(&LensFlareGhostSprite, &mut ImageNode, &mut Node)>,
) {
    let show = flare.enabled
        && state
            .as_ref()
            .is_none_or(|s| s.visible && !s.show_scoreboard);
    let sun = flare.sun_screen_norm.map(|at| (at, flare.intensity * 1.7));
    let Some(ghost_img) = art.lens_flare_ghost.as_ref() else {
        for (_, _, mut node) in &mut ghosts {
            set_display(&mut node, Display::None);
        }
        return;
    };
    let min_dim = windows
        .single()
        .map(|w| w.width().min(w.height()))
        .unwrap_or(720.0);

    for (LensFlareGhostSprite(idx), mut img, mut node) in &mut ghosts {
        let source = match idx / LENS_FLARE_GHOST_COUNT {
            0 => sun,
            n => flare.lamps.get(n - 1).copied(),
        };
        let Some((at, strength)) = source.filter(|s| show && s.1 > 0.02) else {
            set_display(&mut node, Display::None);
            continue;
        };
        let Some(([gx, gy], size_px, [r, g, b])) =
            retail_lens_flare_ghost_rect(*idx % LENS_FLARE_GHOST_COUNT, at, min_dim)
        else {
            set_display(&mut node, Display::None);
            continue;
        };
        if !(-0.15..=1.15).contains(&gx) || !(-0.15..=1.15).contains(&gy) {
            set_display(&mut node, Display::None);
            continue;
        }
        set_image_handle(&mut img, ghost_img);
        // The picture is a quarter as bright as full white.
        set_image_color(&mut img, Color::srgba(r, g, b, (strength * 0.25).min(0.55)));
        set_left(&mut node, quantise_pct(gx * 100.0));
        set_top(&mut node, quantise_pct(gy * 100.0));
        let sz = quantise_px(size_px);
        let half = quantise_px(-size_px * 0.5);
        set_width(&mut node, sz);
        set_height(&mut node, sz);
        set_margin(
            &mut node,
            UiRect {
                left: half,
                top: half,
                ..default()
            },
        );
        set_display(&mut node, Display::Flex);
    }
}

fn is_rear_or_dropper_weapon(slot: &i82_sim::weapons::WeaponSlot) -> bool {
    let m = slot.mount.trim().to_ascii_lowercase();
    m.contains("rear")
        || m.contains("drop")
        || matches!(
            slot.class,
            WeaponClass::DropperFire
                | WeaponClass::DropperOil
                | WeaponClass::DropperMine
                | WeaponClass::DropperPopUpMine
                | WeaponClass::DropperPaint
                | WeaponClass::DropperSmoke
        )
}

fn scoreboard_vehicle_label<'a>(snap: &HudSnapshot, row: &'a i82_sim::modes::ScoreRow) -> &'a str {
    // Retail simtext.txt #92: players running around on foot show "None" in the Vehicle column.
    if row.disconnected {
        "Disconnected"
    } else if snap.control_mode == ControlMode::OnFoot && row.vehicle_id == 1 {
        "None"
    } else {
        &row.vehicle_name
    }
}

fn retail_team_label(team: i32) -> &'static str {
    // Retail simtext.txt #37-#40
    match team {
        1 => "Blue team",
        2 => "Red team",
        3 => "Gold team",
        4 => "Grey team",
        _ => "Unassigned",
    }
}

#[cfg(test)]
fn format_scoreboard(snap: &HudSnapshot, mp_status: &str) -> String {
    format_scoreboard_with_helpers(snap, mp_status, false)
}

fn format_scoreboard_with_helpers(
    snap: &HudSnapshot,
    mp_status: &str,
    show_helpers: bool,
) -> String {
    // Retail simtext.txt #8, #68-#79, #87-#88, #95 (H10): clean retail mode/arena header without
    // invented title banners or dashed ASCII divider rules.
    let place = match snap.description.trim() {
        "" => snap.level_name.trim_end_matches(".msa"),
        name => name,
    };
    let mut out = format!("{} - {} [{}]\n\n", snap.game_mode.label(), place, mp_status);
    use i82_sim::modes::ScoreRow;
    let mode = snap.game_mode;
    let (header, limit_end) = match mode {
        GameMode::CaptureTheTrout => (
            "Player            Vehicle                  Score  Catches  Saves  Kills  Ping",
            57,
        ),
        GameMode::HotPotato => (
            "Player            Vehicle                  Score  Wins  Losses  Carries  Ping",
            48,
        ),
        GameMode::Scored => (
            "Player            Vehicle                      Cash  Kills  Deaths  Ping",
            51,
        ),
        GameMode::Race => (
            "Player            Vehicle                   Laps  Last Lap  Ping",
            48,
        ),
        GameMode::KillFest => (
            "Player            Vehicle                  Kills  Deaths    Time  Ping",
            48,
        ),
    };
    // 0x101509e4: what the match is played to, in brackets under its column.
    let limit = match (snap.score_limit, mode) {
        (..=0, _) => String::new(),
        (n, GameMode::Scored) => format!("({n}.00)"),
        (n, _) => format!("({n})"),
    };
    out.push_str(header);
    out.push('\n');
    if !limit.is_empty() {
        // See `limit_line_stop`.
        let columns = split_tabular_tail(&header[43..]).len();
        out.push_str(&format!("{limit:>limit_end$}{:columns$}", ""));
    }
    out.push('\n');

    let ping = |r: &ScoreRow| {
        if r.disconnected {
            "-".to_string()
        } else {
            r.ping_ms.to_string()
        }
    };
    let cells = |r: &ScoreRow| match mode {
        GameMode::CaptureTheTrout => format!(
            "{:>5}  {:>7}  {:>5}  {:>5}  {:>4}",
            r.score,
            r.catches,
            r.saves,
            r.kills,
            ping(r)
        ),
        GameMode::HotPotato => format!(
            "{:>5}  {:>4}  {:>6}  {:>7}  {:>4}",
            (r.wins as i32).wrapping_sub(r.losses as i32),
            r.wins,
            r.losses,
            r.carries,
            ping(r)
        ),
        // Retail simtext.txt #32: money formats as `$%.2f` (e.g. `$100.00`).
        GameMode::Scored => format!(
            "{:>8}  {:>5}  {:>6}  {:>4}",
            format!("${:.2}", r.cash as f64),
            r.kills,
            r.deaths,
            ping(r)
        ),
        GameMode::Race => format!("{:>5}  {:>7.1}s  {:>4}", r.laps, r.last_lap_secs, ping(r)),
        GameMode::KillFest => format!(
            "{:>5}  {:>6}  {:>6}  {:>4}",
            r.score,
            r.deaths,
            time_in_game(r.time_in_game),
            ping(r)
        ),
    };
    // Retail ranks by signed values: Hot Potato 0x10043e83, Race 0x10043e61, Kill Fest 0x10043e59.
    let rank = |r: &ScoreRow| match mode {
        GameMode::CaptureTheTrout => (r.catches as i32, r.score),
        GameMode::HotPotato => ((r.wins as i32).wrapping_sub(r.losses as i32), r.wins as i32),
        GameMode::Scored => (r.cash, r.score),
        GameMode::Race => (r.score, r.laps as i32 * 1000 + r.next_checkpoint as i32),
        GameMode::KillFest => (r.score, -(r.deaths as i32)),
    };

    let mut teams: Vec<(i32, Vec<&ScoreRow>, i32)> = (1..=4)
        .map(|team| {
            let members: Vec<_> = snap.scores.iter().filter(|r| r.team == team).collect();
            let sum = members.iter().map(|r| match mode {
                GameMode::Scored => r.cash,
                _ => r.score,
            });
            let sum = sum.fold(0i32, i32::wrapping_add);
            (team, members, sum)
        })
        .filter(|(_, members, _)| !members.is_empty())
        .collect();
    let team_sheet = match mode {
        GameMode::CaptureTheTrout => true,
        GameMode::KillFest | GameMode::Scored => teams.len() >= 2,
        GameMode::HotPotato | GameMode::Race => false,
    };
    if team_sheet {
        teams.sort_by_key(|t| (std::cmp::Reverse(t.2), t.0));
        for (team, members, sum) in teams {
            // Retail simtext.txt #89, #91, counted apart at 0x10044110.
            let connected = members.iter().filter(|r| !r.disconnected).count();
            let summary = format!("{} Players ({connected} Connected)", members.len());
            let total = |f: fn(&ScoreRow) -> u32| members.iter().map(|r| f(r)).sum::<u32>();
            let numbers = match mode {
                GameMode::CaptureTheTrout => format!(
                    "{sum:>5}  {:>7}  {:>5}  {:>5}     -",
                    total(|r| r.catches),
                    total(|r| r.saves),
                    total(|r| r.kills)
                ),
                GameMode::Scored => format!(
                    "{:>8}  {:>5}  {:>6}     -",
                    format!("${:.2}", sum as f64),
                    total(|r| r.kills),
                    total(|r| r.deaths)
                ),
                _ => format!("{sum:>5}  {:>6}       -     -", total(|r| r.deaths)),
            };
            out.push_str(&format!(
                "{:<17} {:<24} {numbers}\n",
                truncate(retail_team_label(team), 16),
                truncate(&summary, 24)
            ));
        }
        out.push('\n');
    }
    // One list for everybody below the teams, best first, ties by name, at most 16.
    let mut rows: Vec<_> = snap.scores.iter().collect();
    rows.sort_by(|a, b| {
        let best = if mode == GameMode::Race {
            b.race_progress(a)
        } else {
            rank(b).cmp(&rank(a))
        };
        best.then_with(|| a.player_name.cmp(&b.player_name))
    });
    for r in rows.into_iter().take(16) {
        out.push_str(&format!(
            "{:<17} {:<24} {}\n",
            truncate(&r.player_name, 16),
            truncate(scoreboard_vehicle_label(snap, r), 23),
            cells(r)
        ));
    }
    // Retail H3/H10: hide non-retail key-legend footer in Classic 1999 mode.
    if show_helpers {
        out.push_str(
            "\n[F1-F4/C] Cam  [F5/B/Del] Scores  [Z] E-Brake  [V] Look Back  [N] Mirror  [M] Map  [L] Lights  [P] Poetry  [X] Exit/Switch  [R] Respawn",
        );
    }
    out
}

// 0x1014f9c0: hours appear after the first one.
pub fn time_in_game(secs: f32) -> String {
    let secs = secs.max(0.) as u32;
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max).collect()
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update_driving_hud_panels_and_bars(
    (state, art, hud_opts, target_overlay, cam_fade, mut reload_peaks): (
        Option<Res<HudState>>,
        Res<HudArtwork>,
        Res<HudDisplayOptions>,
        Option<Res<RetailTargetOverlay>>,
        Res<HudCameraFadeState>,
        Local<[f32; 8]>,
    ),
    mut root_q: Query<&mut Visibility, With<I82HudRoot>>,
    mut text_q: Query<
        (&HudTextRole, &mut Text, &mut Node, &mut TextColor),
        (
            Without<HudBarRole>,
            Without<ScoreboardPanel>,
            Without<MapOverlayPanel>,
            Without<WeaponRowContainer>,
            Without<SpecialRowContainer>,
            Without<TargetOverheadBox>,
            Without<LockOnContainer>,
            Without<TimerBadgePanel>,
            Without<RpmCaptionContainer>,
        ),
    >,
    mut bar_q: Query<
        (&HudBarRole, &mut Node, Option<&mut BackgroundColor>),
        (
            Without<WeaponDot>,
            Without<SpecialDot>,
            Without<HudTextRole>,
            Without<ScoreboardPanel>,
            Without<MapOverlayPanel>,
            Without<WeaponRowContainer>,
            Without<SpecialRowContainer>,
            Without<TargetOverheadBox>,
            Without<LockOnContainer>,
            Without<TimerBadgePanel>,
            Without<RpmCaptionContainer>,
        ),
    >,
    mut wpn_row_q: Query<
        (&WeaponRowContainer, &mut Node),
        (
            Without<HudTextRole>,
            Without<HudBarRole>,
            Without<ScoreboardPanel>,
            Without<MapOverlayPanel>,
            Without<SpecialRowContainer>,
            Without<TargetOverheadBox>,
            Without<LockOnContainer>,
            Without<TimerBadgePanel>,
            Without<RpmCaptionContainer>,
        ),
    >,
    mut wpn_dot_q: Query<(&WeaponDot, &mut ImageNode, &mut BackgroundColor), Without<SpecialDot>>,
    mut spec_row_q: Query<
        (&SpecialRowContainer, &mut Node),
        (
            Without<HudTextRole>,
            Without<HudBarRole>,
            Without<ScoreboardPanel>,
            Without<MapOverlayPanel>,
            Without<WeaponRowContainer>,
            Without<TargetOverheadBox>,
            Without<LockOnContainer>,
            Without<TimerBadgePanel>,
            Without<RpmCaptionContainer>,
        ),
    >,
    mut spec_dot_q: Query<(&SpecialDot, &mut ImageNode, &mut BackgroundColor), Without<WeaponDot>>,
    mut score_panel_q: Query<
        &mut Node,
        (
            With<ScoreboardPanel>,
            Without<HudTextRole>,
            Without<HudBarRole>,
            Without<MapOverlayPanel>,
            Without<WeaponRowContainer>,
            Without<SpecialRowContainer>,
            Without<TargetOverheadBox>,
            Without<LockOnContainer>,
            Without<TimerBadgePanel>,
            Without<RpmCaptionContainer>,
        ),
    >,
    mut map_panel_q: Query<
        &mut Node,
        (
            With<MapOverlayPanel>,
            Without<HudTextRole>,
            Without<HudBarRole>,
            Without<ScoreboardPanel>,
            Without<WeaponRowContainer>,
            Without<SpecialRowContainer>,
            Without<TargetOverheadBox>,
            Without<LockOnContainer>,
            Without<TimerBadgePanel>,
            Without<RpmCaptionContainer>,
        ),
    >,
    mut overhead_q: Query<
        &mut Node,
        (
            With<TargetOverheadBox>,
            Without<HudTextRole>,
            Without<HudBarRole>,
            Without<ScoreboardPanel>,
            Without<MapOverlayPanel>,
            Without<WeaponRowContainer>,
            Without<SpecialRowContainer>,
            Without<LockOnContainer>,
            Without<TimerBadgePanel>,
            Without<RpmCaptionContainer>,
        ),
    >,
    mut lock_box_q: Query<
        &mut Node,
        (
            With<LockOnContainer>,
            Without<HudTextRole>,
            Without<HudBarRole>,
            Without<ScoreboardPanel>,
            Without<MapOverlayPanel>,
            Without<WeaponRowContainer>,
            Without<SpecialRowContainer>,
            Without<TargetOverheadBox>,
            Without<TimerBadgePanel>,
            Without<RpmCaptionContainer>,
        ),
    >,
    mut timer_badge_q: Query<
        &mut Node,
        (
            With<TimerBadgePanel>,
            Without<HudTextRole>,
            Without<HudBarRole>,
            Without<ScoreboardPanel>,
            Without<MapOverlayPanel>,
            Without<WeaponRowContainer>,
            Without<SpecialRowContainer>,
            Without<TargetOverheadBox>,
            Without<LockOnContainer>,
            Without<RpmCaptionContainer>,
        ),
    >,
    mut rpm_caption_box_q: Query<
        &mut Node,
        (
            With<RpmCaptionContainer>,
            Without<HudTextRole>,
            Without<HudBarRole>,
            Without<ScoreboardPanel>,
            Without<MapOverlayPanel>,
            Without<WeaponRowContainer>,
            Without<SpecialRowContainer>,
            Without<TargetOverheadBox>,
            Without<LockOnContainer>,
            Without<TimerBadgePanel>,
        ),
    >,
) {
    let Some(state) = state else {
        if let Ok(mut vis) = root_q.single_mut() {
            vis.set_if_neq(Visibility::Hidden);
        }
        return;
    };

    if let Ok(mut vis) = root_q.single_mut() {
        vis.set_if_neq(if state.visible {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }

    let snap = &state.snapshot;
    let timer_badge_text = if state.is_scripted_mission {
        None
    } else {
        extract_timer_badge(&snap.mode_banner)
    };
    let show_crank_status = hud_opts.show_helper_banners
        && snap.ignition_delay > 0.0
        && !snap.destroyed
        && !snap.respawn_pending
        && snap.control_mode != ControlMode::OnFoot;
    let show_rpm_bitmap = art.rpm_caption.is_some()
        && art.x100_caption.is_some()
        && snap.control_mode != ControlMode::OnFoot
        && !show_crank_status
        && (snap.engine_running || !hud_opts.show_helper_banners);
    let show_mph_bitmap = art.mph_caption.is_some()
        && snap.control_mode != ControlMode::OnFoot
        && (!snap.skidding || !hud_opts.show_helper_banners);

    if let Ok(mut snode) = score_panel_q.single_mut() {
        set_display(
            &mut snode,
            if state.show_scoreboard {
                Display::Flex
            } else {
                Display::None
            },
        );
    }
    if let Ok(mut mnode) = map_panel_q.single_mut() {
        set_display(
            &mut mnode,
            if state.show_wireframe_map {
                Display::Flex
            } else {
                Display::None
            },
        );
    }
    if let Ok(mut tnode) = timer_badge_q.single_mut() {
        set_display(
            &mut tnode,
            if timer_badge_text.is_some() {
                Display::Flex
            } else {
                Display::None
            },
        );
    }
    if let Ok(mut rnode) = rpm_caption_box_q.single_mut() {
        set_display(
            &mut rnode,
            if show_rpm_bitmap {
                Display::Flex
            } else {
                Display::None
            },
        );
    }
    if let Ok(mut onode) = overhead_q.single_mut() {
        if let Some([sx, sy]) = state.target_screen_norm {
            set_display(&mut onode, Display::Flex);
            // The bar is a good part of a phone's width.
            let edge = if state.touch_buttons { 14.0 } else { 4.0 };
            set_left(
                &mut onode,
                quantise_pct((sx * 100.0).clamp(edge, 100.0 - edge)),
            );
            set_top(
                &mut onode,
                quantise_pct(((sy * 100.0) - 5.0).clamp(4.0, 86.0)),
            );
        } else {
            set_display(&mut onode, Display::None);
        }
    }
    if let Ok(mut lnode) = lock_box_q.single_mut() {
        if let Some([sx, sy]) = state.target_screen_norm {
            let size = target_box_px(target_overlay.as_deref());
            set_display(&mut lnode, Display::Flex);
            set_left(&mut lnode, quantise_pct(sx * 100.0));
            set_top(&mut lnode, quantise_pct(sy * 100.0));
            set_width(&mut lnode, quantise_px(size.x));
            set_height(&mut lnode, quantise_px(size.y));
            set_margin(
                &mut lnode,
                UiRect {
                    left: quantise_px(-size.x * 0.5),
                    // Retail lifts the box by a third of its half height.
                    top: quantise_px(-size.y * (0.5 + 1.0 / 6.0)),
                    ..default()
                },
            );
        } else {
            set_display(&mut lnode, Display::None);
        }
    }

    for (row, mut node) in &mut wpn_row_q {
        let idx = row.0;
        // Retail NH6 (`0x101552ec`): hide vehicle weapon panel completely while on foot.
        set_display(
            &mut node,
            if snap.control_mode == ControlMode::OnFoot {
                Display::None
            } else if idx < snap.weapons.len() {
                Display::Flex
            } else {
                Display::None
            },
        );
    }

    // 0x1015669f..0x101568b7: the lamp (`wpselect.tga`) has its colour while the weapon can fire
    // and the power is on, and is grey otherwise.
    let lamp_power = cam_fade.panel_alpha();
    let lamp = |ready: bool, lit: Color| {
        let grey = Color::srgba_u8(0x80, 0x80, 0x80, 0x80).to_srgba();
        let fade = if ready { lamp_power } else { 0. };
        Color::from(grey.mix(&lit.to_srgba(), fade))
    };
    let linked_mask = i82_sim::weapons::linked_weapon_mask(
        &snap.weapons,
        snap.selected_weapon,
        snap.weapons_grouped,
    );
    for (dot, mut img, mut bg) in &mut wpn_dot_q {
        let active = snap.control_mode != ControlMode::OnFoot
            && (dot.0 == snap.selected_weapon
                || (dot.0 < 8 && (linked_mask & (1u8 << dot.0)) != 0));
        // Retail NH12: draw `wpselect.tga` lamp ONLY on selected or grouped weapons (no idle dot).
        let tint = if active {
            let ready = (snap.weapon_states.get(dot.0)).is_some_and(|s| s.charge_frac >= 1.);
            lamp(ready, Color::srgb(0., 1., 1.))
        } else {
            Color::NONE
        };
        if let Some(h) = &art.weapon_select {
            set_image_handle(&mut img, h);
            set_image_color(&mut img, tint);
            bg.set_if_neq(BackgroundColor(Color::NONE));
        } else {
            set_image_color(&mut img, Color::NONE);
            bg.set_if_neq(BackgroundColor(tint));
        }
    }

    for (row, mut node) in &mut spec_row_q {
        let idx = row.0;
        set_display(
            &mut node,
            if snap.control_mode != ControlMode::OnFoot && idx < snap.specials.len() {
                Display::Flex
            } else {
                Display::None
            },
        );
    }

    for (dot, mut img, mut bg) in &mut spec_dot_q {
        let active = dot.0 == snap.selected_special;
        let tint = if active {
            let ready = (snap.special_states.get(dot.0)).is_some_and(|s| s.usable);
            lamp(ready, Color::srgb_u8(0xff, 0xff, 0x60))
        } else {
            Color::NONE
        };
        if let Some(h) = &art.weapon_select {
            set_image_handle(&mut img, h);
            set_image_color(&mut img, tint);
            bg.set_if_neq(BackgroundColor(Color::NONE));
        } else {
            set_image_color(&mut img, Color::NONE);
            bg.set_if_neq(BackgroundColor(tint));
        }
    }

    for (role, mut text, mut text_node, mut text_color) in &mut text_q {
        match *role {
            HudTextRole::FeedTop => {
                let scripted = state.is_scripted_mission
                    || (snap.game_mode != GameMode::Race && snap.mission_objective.is_some());
                let keep_line = |line: &str| {
                    if scripted
                        && (line.starts_with("OBJECTIVE: ")
                            || line.starts_with("Mode switched to ")
                            || (snap.mission_objective.is_none()
                                && line.starts_with("Switched vehicle to "))
                            || (line.starts_with("Entered ") && line.ends_with(']')))
                    {
                        return false;
                    }
                    hud_opts.show_helper_banners || !is_non_retail_helper_feed(line)
                };
                // Retail NH7 (`0x100fad50`, `0x100fb798`): prefer timestamped entries (< 5.0 s expiry)
                // only: a line past its 5 seconds must not come back from the history.
                let top_feed = snap
                    .feed_entries
                    .iter()
                    .rev()
                    .find(|e| e.age_sec < 5.0 && keep_line(&e.text))
                    .map(|e| e.text.clone())
                    .unwrap_or_default();
                set_text(&mut text, &sanitize_hud_ascii(&top_feed));
            }
            HudTextRole::ModeSub => {
                // The clock has its own line below.
                let banner = match &timer_badge_text {
                    Some(time) => snap
                        .mode_banner
                        .strip_prefix(&format!("[{time}] "))
                        .unwrap_or(&snap.mode_banner),
                    None => &snap.mode_banner,
                };
                let mut line = if snap.game_mode == GameMode::Race {
                    banner.to_owned()
                } else if hud_opts.show_helper_banners
                    && let Some(obj) = &snap.mission_objective
                {
                    if let Some(dist_m) = state.mission_beacon_dist_m {
                        format!("OBJ: {obj} ({:.0}m)", dist_m.max(0.0))
                    } else {
                        format!("OBJ: {obj}")
                    }
                } else if hud_opts.show_helper_banners && state.is_scripted_mission {
                    let desc = snap.description.trim();
                    if desc.is_empty() {
                        "MISSION BRIEFING".to_string()
                    } else {
                        format!("MISSION: {desc}")
                    }
                } else if hud_opts.show_helper_banners
                    || snap.mode_banner.contains("won!")
                    || snap.mode_banner.contains("tie!!")
                    || snap.mode_banner.starts_with("VICTORY")
                    || snap.mode_banner.starts_with("DEFEAT")
                {
                    banner.to_owned()
                } else {
                    String::new()
                };
                if hud_opts.show_helper_banners {
                    if let Some((t, _)) = snap.potato_timer {
                        if !line.is_empty() {
                            line.push_str(" | ");
                        }
                        line.push_str(&format!("HOT POTATO ({t:.1}s)! RAM SOMEONE!"));
                    } else if snap.carrying_trout {
                        if !line.is_empty() {
                            line.push_str(" | ");
                        }
                        line.push_str("CARRYING TROUT - RETURN TO BASE!");
                    }
                    if state.muted {
                        if !line.is_empty() {
                            line.push_str(" | ");
                        }
                        line.push_str("[MUTED]");
                    }
                }
                set_text(&mut text, &sanitize_hud_ascii(&line));
            }
            HudTextRole::TimerBadge => {
                let badge = timer_badge_text
                    .as_deref()
                    .map(|t| format!("TIME {t}"))
                    .unwrap_or_default();
                set_text(&mut text, &badge);
            }
            HudTextRole::PotatoFuse => {
                let (number, color) = snap.potato_timer.map_or_else(
                    || (String::new(), Color::NONE),
                    |(t, full)| (format!("{t:.0}"), hot_potato_timer_color(t, full)),
                );
                set_text(&mut text, &number);
                text_color.set_if_neq(TextColor(color));
            }
            HudTextRole::RpmCaption => {
                set_display(
                    &mut text_node,
                    if show_rpm_bitmap || snap.control_mode == ControlMode::OnFoot {
                        Display::None
                    } else {
                        Display::Flex
                    },
                );
                // Retail H8: Classic mode shows only "RPM x100" (no ENG OFF / CRANK / START).
                let caption = if show_crank_status {
                    if snap.engine_running {
                        "START"
                    } else {
                        "CRANK"
                    }
                } else if hud_opts.show_helper_banners
                    && !snap.engine_running
                    && !snap.destroyed
                    && !snap.respawn_pending
                    && snap.control_mode != ControlMode::OnFoot
                {
                    "ENG\nOFF"
                } else {
                    "RPM\nx100"
                };
                set_text(&mut text, caption);
            }
            HudTextRole::GearGlyph => {
                // H8: retail 1999 tach shows only caption, arc, and two digits (0x10152410..0x10152e63).
                // Extra gear glyph is hidden in Classic 1999 mode unless HUD Helper Text is enabled.
                set_display(
                    &mut text_node,
                    if hud_opts.show_helper_banners && snap.control_mode != ControlMode::OnFoot {
                        Display::Flex
                    } else {
                        Display::None
                    },
                );
                set_text(&mut text, format_gear_glyph(snap.gear));
            }
            HudTextRole::SpeedCaption => {
                set_display(
                    &mut text_node,
                    if show_mph_bitmap || snap.control_mode == ControlMode::OnFoot {
                        Display::None
                    } else {
                        Display::Flex
                    },
                );
                // Retail H8: Classic mode shows only "MPH" (no "SKID" replacement).
                set_text(
                    &mut text,
                    if hud_opts.show_helper_banners && snap.skidding {
                        "SKID"
                    } else {
                        "MPH"
                    },
                );
            }
            HudTextRole::WeaponLabel(idx) => {
                if snap.control_mode == ControlMode::OnFoot {
                    set_display(&mut text_node, Display::None);
                    set_text(&mut text, "");
                } else if let Some(slot) = snap.weapons.get(idx) {
                    // H2: retail 2D weapon rows show icons only (no truncated prose names) when icons exist
                    if !art.weapon_icons.is_empty() {
                        set_display(&mut text_node, Display::None);
                        set_text(&mut text, "");
                    } else {
                        set_display(&mut text_node, Display::Flex);
                        let label = truncate(&slot.display_name, 10);
                        set_text(&mut text, &label);
                    }
                } else {
                    set_display(&mut text_node, Display::None);
                    set_text(&mut text, "");
                }
            }
            HudTextRole::WeaponAmmoCount(_idx) => {
                // Retail DLL 0x101552c0..0x10156aa7 (H2): weapon ammo is a plain shrinking green
                // bar box with no numeric digits printed over it (matching og_00/04/08/25.jpg).
                set_display(&mut text_node, Display::None);
                set_text(&mut text, "");
            }
            HudTextRole::SpecialLabel(idx) => {
                if let Some(slot) = snap.specials.get(idx) {
                    if !art.special_icons.is_empty() {
                        set_display(&mut text_node, Display::None);
                        set_text(&mut text, "");
                    } else {
                        set_display(&mut text_node, Display::Flex);
                        let label = truncate(&slot.display_name, 8);
                        set_text(&mut text, &label);
                    }
                } else {
                    set_display(&mut text_node, Display::None);
                    set_text(&mut text, "");
                }
            }
            HudTextRole::SpecialAmmoCount(_idx) => {
                // Retail DLL 0x101552c0..0x10156aa7 (H2): specials use shrinking green bars only.
                set_display(&mut text_node, Display::None);
                set_text(&mut text, "");
            }
            HudTextRole::ReticleStatus => {
                // Retail H3: suppress non-retail respawn/lock helper captions in Classic mode.
                let status = if !hud_opts.show_helper_banners {
                    String::new()
                } else if snap.respawn_pending {
                    "RESPAWNING...".to_string()
                } else if snap.destroyed {
                    if snap.control_mode == ControlMode::OnFoot {
                        "KILLED - PRESS FIRE TO RESPAWN".to_string()
                    } else {
                        "WRECKED - PRESS FIRE TO RESPAWN".to_string()
                    }
                } else if snap.lock_state.locked {
                    "LOCKED".to_string()
                } else if snap.lock_state.lock_progress > 0.05 {
                    format!("LOCKING {:>3.0}%", snap.lock_state.lock_progress * 100.0)
                } else {
                    String::new()
                };
                set_text(&mut text, &status);
            }
            HudTextRole::PromptBanner => {
                let prompt = if hud_opts.show_helper_banners {
                    snap.nearby_car_prompt
                        .as_deref()
                        .or(state.mission_notification.as_deref())
                } else {
                    state.mission_notification.as_deref()
                };
                let sanitized = prompt.map(sanitize_hud_ascii).unwrap_or_default();
                set_text(&mut text, &sanitized);
            }
            HudTextRole::ScoreboardBody => {
                if state.show_scoreboard {
                    let body = sanitize_hud_ascii(&format_scoreboard_with_helpers(
                        snap,
                        &state.mp_status,
                        hud_opts.show_helper_banners,
                    ));
                    set_text(&mut text, &body);
                }
            }
        }
    }

    // Retail NH10 (`0x101428ec..0x10142a80`): condition bar scales by 1 / (20 + max_armor + max_internal)
    // with a 20-unit red critical stub at the left edge.
    let (red_stub_pct, int_max_pct, arm_max_pct) =
        if snap.max_armor > 0.0 || snap.max_internal > 0.0 {
            let denom = (20.0 + snap.max_armor.max(0.0) + snap.max_internal.max(0.0)).max(1.0);
            (
                (20.0 / denom) * 100.0,
                (snap.max_internal.max(0.0) / denom) * 100.0,
                (snap.max_armor.max(0.0) / denom) * 100.0,
            )
        } else {
            (5.0, 28.0, 67.0)
        };

    let panel_fade = cam_fade.panel_alpha();
    let ammo_green = BackgroundColor(hud_blend(Color::srgb(0.0, 1.0, 0.0), BLEND_44, panel_fade));
    let target_units = (20.0 + snap.target_max_armor + snap.target_max_internal).max(1.0);
    for (role, mut node, mut bar_color) in &mut bar_q {
        if matches!(role, HudBarRole::WeaponAmmo(_) | HudBarRole::SpecialAmmo(_))
            && let Some(color) = &mut bar_color
        {
            color.set_if_neq(ammo_green);
        }
        match *role {
            HudBarRole::TachArcClip => {
                let frac = (snap.rpm / 6000.0).clamp(0.0, 1.0);
                set_width(&mut node, quantise_pct(frac * 100.0));
            }
            HudBarRole::SpeedArcClip => {
                let frac = (snap.speed_mph / 120.0).clamp(0.0, 1.0);
                set_width(&mut node, quantise_pct(frac * 100.0));
            }
            HudBarRole::RedStubCondFill => {
                set_width(
                    &mut node,
                    // 20 of a car's 20,000 units is far below a pixel; rounding must not show it.
                    quantise_pct(if snap.destroyed || red_stub_pct < 0.2 {
                        0.0
                    } else {
                        red_stub_pct
                    }),
                );
            }
            HudBarRole::InternalCondFill => {
                set_width(
                    &mut node,
                    quantise_pct(snap.internal_frac.clamp(0.0, 1.0) * int_max_pct),
                );
            }
            HudBarRole::ArmorCondFill => {
                set_width(
                    &mut node,
                    quantise_pct(snap.armor_frac.clamp(0.0, 1.0) * arm_max_pct),
                );
            }
            HudBarRole::WeaponDivider(idx) => {
                let first_rear = snap.control_mode != ControlMode::OnFoot
                    && idx > 0
                    && snap.weapons.get(idx).is_some_and(is_rear_or_dropper_weapon)
                    && !is_rear_or_dropper_weapon(&snap.weapons[idx - 1]);
                set_display(
                    &mut node,
                    if first_rear {
                        Display::Flex
                    } else {
                        Display::None
                    },
                );
                if let Some(mut color) = bar_color {
                    // Retail adds this amber to the picture. Fitted by eye to the same look.
                    color.set_if_neq(BackgroundColor(Color::linear_rgba(
                        1.0,
                        0.61,
                        0.13,
                        0.40 * panel_fade,
                    )));
                }
            }
            HudBarRole::WeaponAmmo(idx) => {
                // Retail NH2 (`0x10156a24..0x10156a44`): bottom-anchored vertical bar shrinking downward.
                let frac = if snap.control_mode == ControlMode::OnFoot {
                    0.0
                } else {
                    snap.weapons
                        .get(idx)
                        .map(|w| {
                            if w.max_ammo == 0 {
                                1.0
                            } else {
                                (w.ammo as f32 / w.max_ammo as f32).clamp(0.0, 1.0)
                            }
                        })
                        .unwrap_or(0.0)
                };
                set_width(&mut node, Val::Percent(100.0));
                set_height(&mut node, quantise_pct(frac * 100.0));
            }
            HudBarRole::WeaponReload(idx) => {
                // Retail NH3 (`0x10155fd9..0x101561ee`): Classic mode shows cooldown recharge directly
                // on the weapon icon tint rather than an invented yellow bar underneath.
                if !hud_opts.show_helper_banners {
                    set_width(&mut node, Val::Percent(0.0));
                    continue;
                }
                let frac = snap
                    .weapons
                    .get(idx)
                    .map(|w| {
                        if w.cooldown <= 0.02 {
                            if let Some(peak) = reload_peaks.get_mut(idx) {
                                *peak = 0.0;
                            }
                            0.0
                        } else {
                            let peak = reload_peaks
                                .get_mut(idx)
                                .map(|p| {
                                    if w.cooldown > *p {
                                        *p = w.cooldown;
                                    }
                                    (*p).max(0.15)
                                })
                                .unwrap_or(0.8);
                            (1.0 - w.cooldown / peak).clamp(0.05, 1.0)
                        }
                    })
                    .unwrap_or(0.0);
                set_width(&mut node, quantise_pct(frac * 100.0));
            }
            HudBarRole::WeaponChargeClip(idx) => {
                // Retail NH3 (`0x10155fd9..0x101561ee`): horizontal left-to-right charge wipe.
                let frac = snap
                    .weapon_states
                    .get(idx)
                    .map(|s| if s.usable { s.charge_frac } else { 0.0 })
                    .or_else(|| {
                        snap.weapons.get(idx).map(|w| {
                            if w.ammo == 0 && w.max_ammo > 0 {
                                0.0
                            } else if w.cooldown <= 0.02 {
                                1.0
                            } else {
                                0.35
                            }
                        })
                    })
                    .unwrap_or(0.0);
                set_width(&mut node, quantise_pct(frac.clamp(0.0, 1.0) * 100.0));
            }
            HudBarRole::SpecialChargeClip(idx) => {
                let frac = snap
                    .special_states
                    .get(idx)
                    .map(|s| if s.usable { s.charge_frac } else { 0.0 })
                    .or_else(|| {
                        snap.specials.get(idx).map(|s| {
                            if s.ammo == 0 && s.max_ammo > 0 {
                                0.0
                            } else if s.cooldown <= 0.02 {
                                1.0
                            } else {
                                0.35
                            }
                        })
                    })
                    .unwrap_or(0.0);
                set_width(&mut node, quantise_pct(frac.clamp(0.0, 1.0) * 100.0));
            }
            HudBarRole::SpecialAmmo(idx) => {
                // Retail NH2 (`0x10156a24..0x10156a44`): bottom-anchored vertical bar shrinking downward.
                let frac = if snap.control_mode == ControlMode::OnFoot {
                    0.0
                } else {
                    snap.specials
                        .get(idx)
                        .map(|s| {
                            if s.max_ammo == 0 {
                                1.0
                            } else {
                                (s.ammo as f32 / s.max_ammo as f32).clamp(0.0, 1.0)
                            }
                        })
                        .unwrap_or(0.0)
                };
                set_width(&mut node, Val::Percent(100.0));
                set_height(&mut node, quantise_pct(frac * 100.0));
            }
            HudBarRole::TargetRedStub => {
                set_width(&mut node, quantise_pct(20.0 / target_units * 100.0));
            }
            HudBarRole::TargetInternalBar => {
                set_width(
                    &mut node,
                    quantise_pct(
                        state.target_internal_frac.clamp(0.0, 1.0) * snap.target_max_internal
                            / target_units
                            * 100.0,
                    ),
                );
            }
            HudBarRole::TargetArmorBar => {
                set_width(
                    &mut node,
                    quantise_pct(
                        state.target_armor_frac.clamp(0.0, 1.0) * snap.target_max_armor
                            / target_units
                            * 100.0,
                    ),
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update_driving_hud_images_and_radar(
    time: Res<Time>,
    state: Option<Res<HudState>>,
    art: Res<HudArtwork>,
    hud_opts: Option<Res<HudDisplayOptions>>,
    mut cam_fade: ResMut<HudCameraFadeState>,
    mut img_q: Query<
        (
            &HudImageRole,
            &mut ImageNode,
            &mut Node,
            Option<&mut UiTransform>,
        ),
        (Without<RadarBlipNode>, Without<MapBlipNode>),
    >,
    mut blip_q: Query<
        (
            &RadarBlipNode,
            &mut Node,
            &mut BackgroundColor,
            &mut BorderColor,
        ),
        (Without<MapBlipNode>, Without<HudImageRole>),
    >,
    mut map_blip_q: Query<
        (&MapBlipNode, &mut Node, &mut BackgroundColor),
        (Without<RadarBlipNode>, Without<HudImageRole>),
    >,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
) {
    let Some(state) = state else {
        return;
    };
    let snap = &state.snapshot;
    let t_now = time.elapsed_secs();
    // Retail NH4 (`0x10152758`): gauge & radar power fade follows engine on/off state.
    let engine_on = snap.engine_running && snap.control_mode != ControlMode::OnFoot;
    let gauge_fade = if cam_fade.last_engine_on == Some(engine_on) && cam_fade.elapsed >= 2.0 {
        cam_fade.alpha()
    } else {
        cam_fade.advance_engine(engine_on, time.delta_secs())
    };
    let panel_fade = cam_fade.panel_alpha();
    let speed_int = (snap.speed_mph.round().clamp(0.0, 999.0)) as usize;
    let speed_digits = [
        (speed_int / 100) % 10,
        (speed_int / 10) % 10,
        speed_int % 10,
    ];
    // 0x1014174b: whole revolutions, of which the last two digits are dropped.
    let rpm_hundreds = snap.rpm.round().clamp(0.0, 9999.0) as usize / 100;
    let tach_digits = [(rpm_hundreds / 10) % 10, rpm_hundreds % 10];

    let hud_warnings_active = !snap.destroyed && !snap.respawn_pending;
    let helper_banners = hud_opts.as_deref().is_some_and(|h| h.show_helper_banners);
    let show_crank_status = helper_banners
        && snap.ignition_delay > 0.0
        && hud_warnings_active
        && snap.control_mode != ControlMode::OnFoot;
    let damage_lamps = if hud_warnings_active {
        snap.damage_lamps
    } else {
        [false; 4]
    };
    // H5: retail left-to-right threat order [acid, fire, radar, heat]
    let threats = if hud_warnings_active {
        [
            snap.threats.acid_timer > 0.0 || snap.threats.oil_slick_timer > 0.0,
            snap.threats.fire_timer > 0.0,
            snap.threats.radar_lock,
            snap.threats.ir_lock,
        ]
    } else {
        [false; 4]
    };
    // 0x1014184a: being locked on flashes yellow, or orange behind the matching shield.
    // A missile in the air is steady red.
    let seeker_lamp = |channel: usize| {
        let shielded = snap
            .equipped_shields
            .iter()
            .any(|s| usize::from(s.0) == channel);
        match snap.threats.warnings[channel] {
            2.. => Some((Color::srgb(1.0, 0.0, 0.0), BLEND_AA)),
            _ if !snap.seeker_lamps[channel] => None,
            _ if shielded => Some((Color::srgb(1.0, 0.251, 0.0), BLEND_88)),
            _ => Some((Color::srgb(1.0, 1.0, 0.0), BLEND_AA)),
        }
    };
    // Lamps go dark with the rest of the dashboard when the engine stops (0x10149570).
    let lamp_color = |lit: Option<(Color, (f32, f32))>, dim: Color| {
        let dim = hud_blend(dim, BLEND_66, 1.0).to_linear();
        match lit {
            None => dim.into(),
            Some((color, blend)) => {
                let lit = hud_blend(color, blend, 1.0).to_linear();
                Color::from(dim.mix(&lit, panel_fade))
            }
        }
    };

    for (role, mut img_node, mut node, maybe_tf) in &mut img_q {
        match *role {
            HudImageRole::RadarRing => {
                if let Some(h) = &art.radar_ring {
                    set_image_handle(&mut img_node, h);
                }
                // Retail NH6 (`0x1014e34d`) & NH4 (`0x1014e3d1`): hide radar on foot; grey when engine off.
                set_display(
                    &mut node,
                    if snap.control_mode == ControlMode::OnFoot {
                        Display::None
                    } else {
                        Display::Flex
                    },
                );
                set_image_color(
                    &mut img_node,
                    if snap.engine_running {
                        Color::WHITE
                    } else {
                        Color::srgba(0.502, 0.502, 0.502, 0.72)
                    },
                );
            }
            HudImageRole::RadarSweep => {
                if let Some(h) = &art.radar_sweep {
                    set_image_handle(&mut img_node, h);
                }
                // 0x1014ec48: the beam grows with the power and is gone half a second after it.
                let age = snap.engine_state_age_sec;
                let beam = if snap.engine_running {
                    (1.8 * age).min(1.0)
                } else {
                    1.0 - 2.0 * age
                };
                let sweep_display = if snap.control_mode == ControlMode::OnFoot || beam <= 0.0 {
                    Display::None
                } else {
                    Display::Flex
                };
                set_display(&mut node, sweep_display);
                set_image_color(&mut img_node, Color::WHITE.with_alpha(beam.max(0.0)));
                if sweep_display != Display::None
                    && let Some(mut tf) = maybe_tf
                {
                    // 5 seconds a turn, counted only with the power on (0x1014e157).
                    let rot = Rot2::radians(snap.scope_clock * (std::f32::consts::TAU / 5.0));
                    set_ui_rotation(&mut tf, rot);
                }
            }
            HudImageRole::RadarPlayerBlip => {
                // Retail NH9 (`0x10149b82`): player arrow belongs ONLY on the [M] full map, not circular radar.
                set_display(&mut node, Display::None);
            }
            HudImageRole::MapOverlayBg => {
                if let Some(h) = &art.radar_map {
                    set_image_handle(&mut img_node, h);
                }
            }
            HudImageRole::MapPlayerSpot => {
                if let Some([u, v]) = snap.player_radar_uv {
                    // 0x1014ab06: 16 px, smaller when the car is off the map.
                    let (cx, cy, _) = map_overlay_blip_pos(u, v);
                    set_left(&mut node, map_percent(cx - 8.0));
                    set_top(&mut node, map_percent(cy - 8.0));
                    let scale = map_arrow_squeeze([u, v]);
                    if let Some(mut tf) = maybe_tf
                        && tf.scale != scale
                    {
                        tf.scale = scale;
                    }
                }
            }
            HudImageRole::MapPlayerBlip => {
                if let Some(h) = &art.user_blip {
                    set_image_handle(&mut img_node, h);
                }
                // 0x1014ab06 turns the arrow with the car. Yaw 0 looks along +z, down the map.
                if let Some(mut tf) = maybe_tf {
                    let turn = std::f32::consts::PI - snap.player_yaw;
                    set_ui_rotation(&mut tf, Rot2::radians(turn));
                }
            }
            HudImageRole::Reticle => {
                if let Some(h) = &art.reticle {
                    set_image_handle(&mut img_node, h);
                }
                set_display(
                    &mut node,
                    if should_show_reticle(state.cam_mode, state.look_yaw_offset, snap) {
                        Display::Flex
                    } else {
                        Display::None
                    },
                );
                // The cockpit camera looks up, so the gunsight sits below the middle of the screen.
                let in_cockpit = state.cam_mode == CameraMode::Interior
                    && snap.control_mode != ControlMode::OnFoot;
                let look = i82_sim::vehicle::COCKPIT_LOOK;
                let wide = windows
                    .single()
                    .map_or(1.0, |w| cockpit_widening(w.width() / w.height().max(1.0)));
                set_top(
                    &mut node,
                    Val::Percent(if in_cockpit {
                        50.0 * look.y / look.z / RETAIL_TAN_HALF_FOV / wide
                    } else {
                        0.0
                    }),
                );
                // Retail NH13: plain white reticle (no cream tint or red lock pulse).
                set_image_color(&mut img_node, Color::srgba(1.0, 1.0, 1.0, 0.85));
            }
            HudImageRole::LockCorner(_) => {
                if let Some(h) = &art.target_rect {
                    set_image_handle(&mut img_node, h);
                }
            }
            HudImageRole::LockPiece(idx) => {
                let lock = &snap.lock_state;
                let progress = if lock.locked { 1.0 } else { lock.lock_progress };
                // 0x101542d4: at a finished lock the shield takes their place.
                if let Some(h) = &art.lock_graf
                    && progress > 0.0
                    && !(lock.locked && lock.shielded)
                {
                    set_image_handle(&mut img_node, h);
                    set_display(&mut node, Display::Flex);
                    let at = lock_piece_offset_pct(idx, progress) - Vec2::splat(25.0);
                    set_left(&mut node, quantise_pct(at.x));
                    set_top(&mut node, quantise_pct(at.y));
                    set_image_color(
                        &mut img_node,
                        if progress >= 1.0 {
                            Color::srgb(0.0, 1.0, 0.0)
                        } else {
                            Color::srgb(1.0, 1.0, 0.0)
                        },
                    );
                } else {
                    set_display(&mut node, Display::None);
                }
            }
            HudImageRole::TachDial => {
                if let Some(h) = &art.gauge_dial {
                    set_image_handle(&mut img_node, h);
                }
                set_image_color(&mut img_node, retail_gauge_arc_color(gauge_fade));
            }
            HudImageRole::SpeedDial => {
                if let Some(h) = &art.gauge_dial {
                    set_image_handle(&mut img_node, h);
                }
                set_image_color(&mut img_node, retail_gauge_arc_color(gauge_fade));
            }
            HudImageRole::RpmCaptionSprite => {
                if let Some(h) = &art.rpm_caption
                    && !show_crank_status
                    && (snap.engine_running
                        || !helper_banners
                        || snap.control_mode == ControlMode::OnFoot)
                {
                    set_image_handle(&mut img_node, h);
                    set_display(&mut node, Display::Flex);
                } else {
                    set_display(&mut node, Display::None);
                }
            }
            HudImageRole::X100CaptionSprite => {
                if let Some(h) = &art.x100_caption
                    && !show_crank_status
                    && (snap.engine_running
                        || !helper_banners
                        || snap.control_mode == ControlMode::OnFoot)
                {
                    set_image_handle(&mut img_node, h);
                    set_display(&mut node, Display::Flex);
                } else {
                    set_display(&mut node, Display::None);
                }
            }
            HudImageRole::MphCaptionSprite => {
                if let Some(h) = &art.mph_caption
                    && !(snap.skidding
                        && hud_opts.as_deref().is_some_and(|h| h.show_helper_banners))
                {
                    set_image_handle(&mut img_node, h);
                    set_display(&mut node, Display::Flex);
                } else {
                    set_display(&mut node, Display::None);
                }
            }
            HudImageRole::PaintSplatter => {
                let alpha = paint_splatter_alpha(snap.threats.paint_blind_timer);
                if alpha > 0.0 {
                    set_display(&mut node, Display::Flex);
                    if let Some(h) = &art.paint_splat {
                        set_image_handle(&mut img_node, h);
                        set_image_color(&mut img_node, Color::srgba(1.0, 1.0, 1.0, alpha));
                    } else {
                        set_image_color(
                            &mut img_node,
                            Color::srgba(0.95, 0.16, 0.62, alpha * 0.65),
                        );
                    }
                } else {
                    set_display(&mut node, Display::None);
                }
            }
            HudImageRole::LifeBarInternal | HudImageRole::LifeBarArmor => {
                if let Some(h) = &art.life_bar {
                    set_image_handle(&mut img_node, h);
                }
            }
            HudImageRole::TargetBracket => {
                if let Some(h) = &art.target_rect {
                    set_image_handle(&mut img_node, h);
                }
            }
            HudImageRole::TargetShield => {
                if let Some(h) = &art.target_shield {
                    set_image_handle(&mut img_node, h);
                    // Exact DLL 0x10154251: show struck-through targshld.tga only when locked onto a shielded target
                    set_display(
                        &mut node,
                        if snap.lock_state.locked && snap.lock_state.shielded {
                            Display::Flex
                        } else {
                            Display::None
                        },
                    );
                } else {
                    set_display(&mut node, Display::None);
                }
            }
            HudImageRole::TargetEdgeArrow => {
                if let Some(h) = &art.target_arrow {
                    set_image_handle(&mut img_node, h);
                }
                if let Some([x, y]) = state.target_offscreen_dir {
                    // 0x10153dbb: 20 px wide at the clamped place, pointing left at the left edge
                    // and right everywhere else; `t_arrow.tga` itself points up.
                    set_display(&mut node, Display::Flex);
                    set_image_color(&mut img_node, Color::WHITE);
                    let on_left = x <= -1.0;
                    set_right(&mut node, Val::Auto);
                    set_left(&mut node, quantise_pct(50.0 + x * 50.0));
                    set_top(&mut node, quantise_pct(50.0 + y * 50.0));
                    set_margin(
                        &mut node,
                        UiRect {
                            left: Val::Px(if on_left { 0.0 } else { -27.0 }),
                            top: Val::Px(-10.0),
                            ..default()
                        },
                    );
                    if let Some(mut tf) = maybe_tf {
                        set_ui_rotation(
                            &mut tf,
                            Rot2::radians(if on_left {
                                -std::f32::consts::FRAC_PI_2
                            } else {
                                std::f32::consts::FRAC_PI_2
                            }),
                        );
                    }
                } else {
                    set_display(&mut node, Display::None);
                }
            }
            HudImageRole::TachDigit(i) => {
                let d = tach_digits[i.min(1)];
                if let Some(h) = &art.digits[d] {
                    set_image_handle(&mut img_node, h);
                }
                set_display(
                    &mut node,
                    if i == 0 && rpm_hundreds < 10 {
                        Display::None
                    } else {
                        Display::Flex
                    },
                );
            }
            HudImageRole::SpeedDigit(i) => {
                let d = speed_digits[i.min(2)];
                if let Some(h) = &art.digits[d] {
                    set_image_handle(&mut img_node, h);
                }
                set_display(
                    &mut node,
                    if (i == 0 && speed_int < 100) || (i == 1 && speed_int < 10) {
                        Display::None
                    } else {
                        Display::Flex
                    },
                );
            }
            HudImageRole::TroutBadge => {
                if let Some(h) = &art.trout_icon {
                    set_image_handle(&mut img_node, h);
                }
                set_display(
                    &mut node,
                    // Retail has no such badge.
                    if snap.carrying_trout
                        && hud_opts.as_deref().is_some_and(|h| h.show_helper_banners)
                    {
                        Display::Flex
                    } else {
                        Display::None
                    },
                );
            }
            HudImageRole::InternalIcon(idx) => {
                if let Some(h) = art.internal_icons.get(idx).and_then(|o| o.as_ref()) {
                    set_image_handle(&mut img_node, h);
                }
                // Retail NH8 (`0x10140f09..0x101412d8`): two-state red damage lamps (idle 0x66550000, lit 0xaaff0000).
                set_image_color(
                    &mut img_node,
                    lamp_color(
                        damage_lamps[idx.min(3)].then_some((Color::srgb(1.0, 0.0, 0.0), BLEND_AA)),
                        Color::srgb(0.333, 0.0, 0.0),
                    ),
                );
            }
            HudImageRole::WeaponIcon(idx) => {
                if let Some(slot) = snap.weapons.get(idx)
                    && let Some(h) = art.weapon_icons.get(&retail_weapon_icon_slot(slot))
                {
                    set_image_handle(&mut img_node, h);
                    set_display(&mut node, Display::Flex);
                    let usable = snap
                        .weapon_states
                        .get(idx)
                        .map(|s| s.usable)
                        .unwrap_or(slot.ammo > 0 || slot.max_ammo == 0);
                    // Retail NH3 + NH11: dim base layer (`0x40ffffff`), grey when empty.
                    set_image_color(
                        &mut img_node,
                        if usable {
                            hud_blend(Color::WHITE, BLEND_40, 1.0)
                        } else {
                            Color::srgba(0.45, 0.45, 0.45, 0.42)
                        },
                    );
                } else {
                    set_display(&mut node, Display::None);
                }
            }
            HudImageRole::WeaponIconLit(idx) => {
                if let Some(slot) = snap.weapons.get(idx)
                    && let Some(h) = art.weapon_icons.get(&retail_weapon_icon_slot(slot))
                {
                    set_image_handle(&mut img_node, h);
                    set_display(&mut node, Display::Flex);
                    // Retail NH3: bright charged portion (`0x90ffffff`) clipped left-to-right.
                    set_image_color(
                        &mut img_node,
                        hud_blend(Color::WHITE, BLEND_40_TO_90, panel_fade),
                    );
                } else {
                    set_display(&mut node, Display::None);
                }
            }
            HudImageRole::SpecialIcon(idx) => {
                if let Some(slot) = snap.specials.get(idx)
                    && let Some(h) = art.special_icons.get(&special_icon_key(slot.class))
                {
                    set_image_handle(&mut img_node, h);
                    set_display(&mut node, Display::Flex);
                    let usable = snap
                        .special_states
                        .get(idx)
                        .map(|s| s.usable)
                        .unwrap_or(slot.ammo > 0 || slot.max_ammo == 0);
                    set_image_color(
                        &mut img_node,
                        if usable {
                            hud_blend(Color::WHITE, BLEND_40, 1.0)
                        } else {
                            Color::srgba(0.45, 0.45, 0.45, 0.42)
                        },
                    );
                } else {
                    set_display(&mut node, Display::None);
                }
            }
            HudImageRole::SpecialIconLit(idx) => {
                if let Some(slot) = snap.specials.get(idx)
                    && let Some(h) = art.special_icons.get(&special_icon_key(slot.class))
                {
                    set_image_handle(&mut img_node, h);
                    set_display(&mut node, Display::Flex);
                    set_image_color(
                        &mut img_node,
                        hud_blend(Color::WHITE, BLEND_40_TO_90, panel_fade),
                    );
                } else {
                    set_display(&mut node, Display::None);
                }
            }
            HudImageRole::ObjectiveCheck => {
                let show_helpers = hud_opts.as_deref().is_some_and(|h| h.show_helper_banners);
                let scripted = show_helpers
                    && (state.is_scripted_mission
                        || (snap.game_mode != GameMode::Race && snap.mission_objective.is_some()));
                let is_complete_banner = |text: &str| {
                    let upper = text.to_ascii_uppercase();
                    !upper.contains("INCOMPLETE")
                        && (upper.contains("COMPLETE") || upper.contains("VICTORY"))
                };
                let completed = snap
                    .mission_objective
                    .as_deref()
                    .is_some_and(is_complete_banner)
                    || is_complete_banner(&snap.mode_banner);
                let handle = if completed {
                    art.obj_check_on.as_ref()
                } else {
                    art.obj_check_off.as_ref()
                };
                if scripted && let Some(h) = handle {
                    set_image_handle(&mut img_node, h);
                    set_display(&mut node, Display::Flex);
                } else {
                    set_display(&mut node, Display::None);
                }
            }
            HudImageRole::MirrorFrame => {
                if let Some(h) = &art.mirror_frame {
                    set_image_handle(&mut img_node, h);
                }
            }
            HudImageRole::MapFrameBg => {
                // Retail DLL 0x10149b4d: textbg2.tga frames the [M] wireframe map panel.
                if let Some(h) = &art.text_bg2 {
                    set_image_handle(&mut img_node, h);
                }
            }
            HudImageRole::ScoreboardBg => {
                // Retail DLL 0x1014801d / 0x10149b68: textbg.tga backs HUD text/scoreboard overlays.
                if let Some(h) = &art.text_bg {
                    set_image_handle(&mut img_node, h);
                }
            }
            HudImageRole::ThreatIcon(idx) => {
                if let Some(h) = art.threat_icons.get(idx).and_then(|o| o.as_ref()) {
                    set_image_handle(&mut img_node, h);
                }
                let lit = match idx.min(3) {
                    i if !threats[i] => None,
                    i @ 2.. => seeker_lamp(i - 2),
                    // Fire and acid ask for level 2: steady full red (0x101418df).
                    _ => Some((Color::srgb(1.0, 0.0, 0.0), BLEND_AA)),
                };
                set_image_color(
                    &mut img_node,
                    lamp_color(lit, Color::srgb(0.333, 0.333, 0.0)),
                );
            }
        }
    }

    // 0x1014e1d0: contacts on the scope, its rim at 0.89 * 0.95 / 2 of the panel.
    const SCOPE_RIM_PCT: f32 = 42.275;
    let fade = radar_fade(snap);
    let blink = ((t_now * 4.0) as u32).is_multiple_of(2);
    let powered = snap.control_mode != ControlMode::OnFoot && fade > 0.02;
    // Far contacts must not use up the dots of near ones.
    let scope: Vec<_> = (snap.radar_blips.iter())
        .filter(|b| b.on_scope && powered)
        .collect();
    for (blip_node, mut node, mut bg, mut border) in &mut blip_q {
        let blip = scope.get(blip_node.0);
        let Some(blip) = blip else {
            set_display(&mut node, Display::None);
            continue;
        };
        set_display(&mut node, Display::Flex);
        // 0x1014ea1b, 0x1014eaf4: a dot of 4 pixels, with a frame of 8 for the target or a flag.
        let flag = (blip.flagged && blink).then(|| blip_color(blip.cargo.unwrap_or(blip.kind)).0);
        let frame = flag
            .or(blip.targeted.then_some(Color::srgb(1.0, 1.0, 0.0)))
            .filter(|_| radar_frames(snap));
        let sz_px = if frame.is_some() { 8.0 } else { 4.0 };
        set_width(&mut node, Val::Px(sz_px));
        set_height(&mut node, Val::Px(sz_px));
        let edge = UiRect::all(Val::Px(if frame.is_some() { 1.5 } else { 0.0 }));
        if node.border != edge {
            node.border = edge;
        }
        let half_pct = if frame.is_some() { 2.8 } else { 1.6 };
        set_left(
            &mut node,
            quantise_pct(50.0 + blip.rel_x * SCOPE_RIM_PCT - half_pct),
        );
        set_top(
            &mut node,
            quantise_pct(50.0 - blip.rel_z * SCOPE_RIM_PCT - half_pct),
        );
        bg.set_if_neq(BackgroundColor(blip_color(blip.kind).0.with_alpha(fade)));
        border.set_if_neq(BorderColor::all(frame.unwrap_or(Color::NONE)));
    }

    let mapped: Vec<_> = (snap.radar_blips.iter())
        .filter_map(|b| Some((b, b.map_uv?)))
        .collect();
    for (blip_node, mut node, mut bg) in &mut map_blip_q {
        if let Some(&(blip, [u, v])) = mapped.get(blip_node.0) {
            let (cx, cy, sz) = map_overlay_blip_pos(u, v);
            set_display(&mut node, Display::Flex);
            set_width(&mut node, map_percent(sz));
            set_height(&mut node, map_percent(sz));
            set_left(&mut node, map_percent(cx - sz * 0.5));
            set_top(&mut node, map_percent(cy - sz * 0.5));
            bg.set_if_neq(blip_color(blip.cargo.unwrap_or(blip.kind)));
        } else {
            set_display(&mut node, Display::None);
        }
    }
}

/// 0x1014e3c8: how bright the contacts are after the power came on or went.
pub fn radar_fade(snap: &HudSnapshot) -> f32 {
    let dying = (-10.0 * snap.engine_state_age_sec).exp();
    if snap.engine_running {
        1.0 - dying
    } else {
        dying
    }
}

/// 0x1014ea1b: the frames are there at once and go as soon as the power does.
pub fn radar_frames(snap: &HudSnapshot) -> bool {
    snap.engine_running || radar_fade(snap) > 0.9
}

fn blip_color(kind: RadarBlipKind) -> BackgroundColor {
    let [r, g, b] = kind.rgb();
    BackgroundColor(Color::srgb_u8(r, g, b))
}

/// Retail DLL 0x100bdfb1..0x100be0c3 + 0x1017ecf0 -> 0x1017ce60:
/// Windshield `splat1.tga` starts at 512 units (`10.0 s` at `51.2 units/s`), stays at full
/// opacity while remaining units >= 256 (`5.0..=10.0 s`), then fades linearly from 256 down to 0
/// (`0.0..5.0 s`) before hiding at 0.
pub(crate) fn paint_splatter_alpha(paint_blind_timer: f32) -> f32 {
    if !paint_blind_timer.is_finite() || paint_blind_timer <= 0.0 {
        0.0
    } else if paint_blind_timer >= 5.0 {
        1.0
    } else {
        (paint_blind_timer / 5.0).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn mirror_bezel_tracks_dpi_and_hud_scale_and_hides_with_camera() {
        let mut app = App::new();
        app.insert_resource(UiScale(0.75))
            .add_systems(Update, sync_mirror_hud);
        let mut camera = Camera {
            viewport: Some(bevy::camera::Viewport {
                physical_position: UVec2::new(600, 30),
                physical_size: UVec2::new(600, 150),
                ..default()
            }),
            ..default()
        };
        camera.computed.target_info = Some(bevy::camera::RenderTargetInfo {
            physical_size: UVec2::new(1800, 1200),
            scale_factor: 2.0,
        });
        let cam = app.world_mut().spawn((RearViewMirrorCamera, camera)).id();
        let bezel = app
            .world_mut()
            .spawn((MirrorHud::Bezel, Node::default()))
            .id();
        let feed = app
            .world_mut()
            .spawn((MirrorHud::Feed, Node::default()))
            .id();
        let scoreboard = app
            .world_mut()
            .spawn((MirrorHud::Scoreboard, Node::default()))
            .id();
        app.update();
        let node = app.world().get::<Node>(bezel).unwrap();
        assert_eq!(node.left, Val::Px(395.0));
        assert_eq!(node.top, Val::Px(15.0));
        assert_eq!(node.width, Val::Px(410.0));
        assert_eq!(node.height, Val::Px(110.0));
        let feed_top = match app.world().get::<Node>(feed).unwrap().top {
            Val::Px(px) => px,
            other => panic!("expected Px feed top, got {other:?}"),
        };
        let sb_top = match app.world().get::<Node>(scoreboard).unwrap().top {
            Val::Px(px) => px,
            other => panic!("expected Px scoreboard top, got {other:?}"),
        };
        assert!(
            sb_top >= feed_top + 50.0,
            "Wave 77: Scoreboard ({sb_top}px) must sit cleanly below Feed ({feed_top}px)"
        );

        app.world_mut().get_mut::<Camera>(cam).unwrap().is_active = false;
        app.update();
        assert_eq!(
            app.world().get::<Node>(bezel).unwrap().display,
            Display::None
        );
    }

    #[test]
    fn hud_slot_caps_match_keybindings() {
        assert_eq!(MAX_WEAPON_ROWS, 8);
        assert_eq!(MAX_SPECIAL_ROWS, 5);
    }

    #[test]
    fn wave41_map_asymptotic_blip_compression_and_numeric_ammo() {
        // H7: interior UV maps linearly inside 24..280 with full 7px size
        let (cx, cy, sz) = map_overlay_blip_pos(0.5, 0.25);
        assert!((cx - (24.0 + 128.0)).abs() < 0.01);
        assert!((cy - (24.0 + 64.0)).abs() < 0.01);
        assert!((sz - 7.0).abs() < 0.01);

        // H7: off-map UV compresses asymptotically into the 13px margin and shrinks blip size
        let (ox_near, _, sz_near) = map_overlay_blip_pos(1.1, 0.5);
        let (ox_far, _, sz_far) = map_overlay_blip_pos(4.0, 0.5);
        assert!(ox_near > 280.0 && ox_near < 293.0);
        assert!(ox_far > ox_near && ox_far < 293.0);
        assert!(sz_far < sz_near && sz_far >= 4.0);

        // Beside the map the arrow keeps its full height.
        assert_eq!(map_arrow_squeeze([0.5, 0.5]), Vec2::ONE);
        let beside = map_arrow_squeeze([-44.315 / 256.0, 0.6]);
        assert!((beside.x - 0.227).abs() < 0.001 && beside.y == 1.0);
    }

    #[test]
    fn flip_rgba_horizontal_mirrors_each_row() {
        // 3x2 RGBA image
        let mut px: Vec<u8> = vec![
            1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, // row 0: A, B, C
            13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, // row 1: D, E, F
        ];
        flip_rgba_horizontal(&mut px, 3, 2);
        assert_eq!(
            px,
            vec![
                9, 10, 11, 12, 5, 6, 7, 8, 1, 2, 3, 4, // row 0: C, B, A
                21, 22, 23, 24, 17, 18, 19, 20, 13, 14, 15, 16, // row 1: F, E, D
            ]
        );
    }

    #[test]
    fn extract_timer_badge_detects_mmss_and_countdowns() {
        assert_eq!(
            extract_timer_badge("Capture the Trout | Blue 1 - Red 0 | 04:32").as_deref(),
            Some("04:32")
        );
        assert_eq!(
            extract_timer_badge("Match Time [12:05]").as_deref(),
            Some("12:05")
        );
        assert_eq!(
            extract_timer_badge("Hot Potato | Holder: Taurus | BOOM in 18.4s").as_deref(),
            Some("18.4s")
        );
        assert_eq!(
            extract_timer_badge("Capture the Trout | Blue 1 - Red 0"),
            None
        );
        assert_eq!(
            extract_timer_badge("Kill Fest | Leader: Taurus (3 kills)"),
            None
        );
        assert_eq!(
            extract_timer_badge("Kill Fest | Leader: '82 VMW 813s (0 kills)"),
            None
        );
    }

    #[test]
    fn lock_pieces_slide_in_and_meet_on_the_target_box() {
        for idx in 0..4 {
            assert_eq!(lock_piece_offset_pct(idx, 1.0), Vec2::ZERO);
            assert_eq!(lock_piece_offset_pct(idx, 0.0).length(), 75.0);
            assert_eq!(
                lock_piece_offset_pct(idx, -0.2),
                lock_piece_offset_pct(idx, 0.0)
            );
        }
        assert_eq!(lock_piece_offset_pct(0, 0.5), Vec2::new(0.0, -37.5));
        let overlay = |r| RetailTargetOverlay {
            projected_radius_px: r,
            ..default()
        };
        let near = |r, w, h| target_box_px(Some(&overlay(r))).abs_diff_eq(Vec2::new(w, h), 0.01);
        assert!(near(100.0, 120.0, 80.0) && near(900.0, 180.0, 120.0));
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn hud_artwork_loads_unflipped_dial_lockgraf_paint_splat_and_target_shield_from_vfs() {
        let game_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.is_dir() {
            return;
        }
        let vfs = i82_vfs::LocalDirProvider::open(&game_dir).expect("open game data VFS");
        let mut images = Assets::<Image>::default();
        let art = HudArtwork::load_for_level("m01.msa", &vfs, &mut images);

        let tach_handle = art.gauge_dial.as_ref().expect("zlogtmtr.tga loaded");
        let speed_handle = art
            .speed_gauge_dial
            .as_ref()
            .expect("unflipped zlogtmtr.tga loaded");
        assert_eq!(
            tach_handle, speed_handle,
            "right MPH dial must use the unflipped zlogtmtr.tga matching og_05.jpg"
        );
        let tach_img = images.get(tach_handle).expect("tach image");
        let speed_img = images.get(speed_handle).expect("speed image");
        assert_eq!(tach_img.data, speed_img.data);

        assert!(art.lock_graf.is_some(), "lockgraf.tga loaded");
        assert!(art.target_rect.is_some(), "t_rect3.tga loaded");
        assert!(
            art.paint_splat.is_some(),
            "paintdmg.tga / splat1.tga loaded"
        );
        assert!(art.target_shield.is_some(), "targshld.tga loaded");

        let mph_img = images
            .get(art.mph_caption.as_ref().expect("wpnicon2.bmp MPH caption"))
            .expect("mph caption image");
        assert_eq!(mph_img.width(), 28);
        assert_eq!(mph_img.height(), 11);
        let mph_bytes = mph_img.data.as_ref().expect("mph pixels");
        assert!(
            mph_bytes.as_chunks::<4>().0.iter().any(|px| px[3] == 255),
            "MPH caption should contain opaque glyph pixels"
        );
        assert!(
            mph_bytes.as_chunks::<4>().0.iter().any(|px| px[3] == 0),
            "MPH caption should use black-key alpha transparency"
        );

        let rpm_img = images
            .get(art.rpm_caption.as_ref().expect("wpnicon2.bmp RPM caption"))
            .expect("rpm caption image");
        assert_eq!(rpm_img.width(), 23);
        assert_eq!(rpm_img.height(), 10);

        let x100_img = images
            .get(
                art.x100_caption
                    .as_ref()
                    .expect("wpnicon2.bmp x100 caption"),
            )
            .expect("x100 caption image");
        assert_eq!(x100_img.width(), 25);
        assert_eq!(x100_img.height(), 10);
        assert_eq!(
            art.shield_icons.len(),
            7,
            "S1: all 7 left-column yellow shield icons must load from shldicon.bmp"
        );
        assert!(
            art.weapon_select.is_some(),
            "retail DLL 0x102757c4 wpselect.tga active weapon/special indicator must load"
        );
        assert!(
            art.obj_check_on.is_some() && art.obj_check_off.is_some(),
            "retail DLL 0x1027545c/6c chckm_on.tga and chckmoff.tga must load"
        );
    }

    /// Shows every line in `feed` as just arrived.
    fn fresh_feed(snap: &mut HudSnapshot) {
        let entry = |text: &String| i82_sim::HudFeedEntry {
            text: text.clone(),
            ..Default::default()
        };
        snap.feed_entries = snap.feed.iter().map(entry).collect();
    }

    fn test_hud_snapshot() -> HudSnapshot {
        HudSnapshot {
            level_name: "m01".to_string(),
            description: "Area 49 Brawl".to_string(),
            control_mode: ControlMode::InVehicle(0),
            vehicle_name: "Lightning".to_string(),
            speed_mph: 71.0,
            rpm: 5400.0,
            gear: 3,
            engine_running: true,
            engine_state_age_sec: 10.0,
            scope_clock: 0.0,
            ignition_delay: 0.0,
            skidding: false,
            armor_frac: 1.0,
            internal_frac: 1.0,
            condition_frac: 1.0,
            max_armor: 100.0,
            max_internal: 100.0,
            destroyed: false,
            respawn_pending: false,
            no_cockpit: false,
            internal_damage: Default::default(),
            damage_lamps: Default::default(),
            seeker_lamps: [false; 2],
            threats: Default::default(),
            weapons: Vec::new(),
            weapon_states: Vec::new(),
            selected_weapon: 0,
            weapons_grouped: false,
            specials: Vec::new(),
            special_states: Vec::new(),
            selected_special: 0,
            equipped_shields: Vec::new(),
            lock_state: i82_sim::weapons::TargetLockState::default(),
            target_name: None,
            target_distance: None,
            target_max_armor: 0.0,
            target_max_internal: 0.0,
            target_radius_m: 2.5,
            target_shielded: false,
            nearby_car_prompt: None,
            player_radar_uv: None,
            player_yaw: 0.0,
            radar_blips: Vec::new(),
            feed: Vec::new(),
            feed_entries: Vec::new(),
            game_mode: GameMode::KillFest,
            mode_banner: String::new(),
            mission_objective: None,
            objective_rows: Vec::new(),
            objective_rgb: [255; 3],
            carrying_trout: false,
            has_hot_potato: false,
            potato_timer: None,
            scores: Vec::new(),
            score_limit: 0,
        }
    }

    #[test]
    fn chase_camera_suppresses_reticle() {
        let mut snap = test_hud_snapshot();
        snap.weapons.push(i82_sim::weapons::WeaponSlot {
            barrel: None,
            pivot: [0.0; 3],
            shots: 0,
            id: "glmg".to_string(),
            display_name: "Light MG".to_string(),
            mount: "Front".to_string(),
            turreted: false,
            yaw_rate: 1.0,
            pitch_rate: 1.0,
            turret_yaw: 0.0,
            turret_pitch: 0.0,
            class: WeaponClass::Slug,
            ammo: 200,
            max_ammo: 200,
            bullet_velocity: 400.0,
            max_range: 300.0,
            fire_rate: 10.0,
            damage: 50.0,
            deviation: 0.01,
            cooldown: 0.0,
            recharge_accum: 0.0,
            firing_sound: "wlmgun.wav".to_string(),
        });
        snap.weapons.push(i82_sim::weapons::WeaponSlot {
            barrel: None,
            pivot: [0.0; 3],
            shots: 0,
            id: "gmgtr".to_string(),
            display_name: "Turret MG".to_string(),
            mount: "Top".to_string(),
            turreted: true,
            yaw_rate: 2.0,
            pitch_rate: 2.0,
            turret_yaw: 0.0,
            turret_pitch: 0.0,
            class: WeaponClass::Slug,
            ammo: 200,
            max_ammo: 200,
            bullet_velocity: 400.0,
            max_range: 300.0,
            fire_rate: 10.0,
            damage: 50.0,
            deviation: 0.01,
            cooldown: 0.0,
            recharge_accum: 0.0,
            firing_sound: "wlmgun.wav".to_string(),
        });

        // Retail DLL 0x10154088: Chase camera hides reticle.tga for vehicles even with turrets/lock
        assert!(!should_show_reticle(CameraMode::Chase, 0.0, &snap));

        // Hood / Interior looking straight ahead -> shown
        assert!(should_show_reticle(CameraMode::Hood, 0.0, &snap));
        assert!(should_show_reticle(CameraMode::Interior, 0.0, &snap));

        // Retail DLL 0x10154105 (ds:0x10231990 = 0.05 rad): looking left/right/back hides reticle
        assert!(!should_show_reticle(
            CameraMode::Interior,
            std::f32::consts::FRAC_PI_2,
            &snap
        ));
        assert!(!should_show_reticle(
            CameraMode::Interior,
            -std::f32::consts::FRAC_PI_2,
            &snap
        ));
        assert!(!should_show_reticle(
            CameraMode::Interior,
            std::f32::consts::PI,
            &snap
        ));
        assert!(!should_show_reticle(CameraMode::Hood, 0.06, &snap));

        // Chase + turreted / locking in vehicle still suppressed (4-corner target bracket handles lock)
        snap.selected_weapon = 1;
        assert!(!should_show_reticle(CameraMode::Chase, 0.0, &snap));
        snap.selected_weapon = 0;
        snap.lock_state.lock_progress = 0.25;
        assert!(!should_show_reticle(CameraMode::Chase, 0.0, &snap));

        // On foot: through the eyes only.
        snap.lock_state.lock_progress = 0.0;
        snap.control_mode = ControlMode::OnFoot;
        assert!(!should_show_reticle(CameraMode::Chase, 0.0, &snap));
        assert!(should_show_reticle(CameraMode::Interior, 0.0, &snap));
        snap.destroyed = true;
        assert!(!should_show_reticle(CameraMode::Interior, 0.0, &snap));
    }

    #[test]
    fn hud_renders_bitmap_captions_when_loaded_and_falls_back_to_text() {
        let mut app = App::new();
        app.insert_resource(Time::<()>::default());
        app.insert_resource(Assets::<Image>::default());
        app.add_plugins(DrivingHudPlugin);
        app.insert_resource(HudState {
            snapshot: test_hud_snapshot(),
            cam_mode: CameraMode::Chase,
            look_yaw_offset: 0.0,
            fog_1999: false,
            muted: false,
            visible: true,
            show_scoreboard: false,
            show_wireframe_map: false,
            touch_buttons: false,
            mp_status: String::new(),
            target_screen_norm: None,
            target_offscreen_dir: None,
            target_internal_frac: 1.0,
            target_armor_frac: 1.0,
            mission_beacon_dist_m: None,
            mission_notification: None,
            scene: false,
            lost_features: false,
            is_scripted_mission: false,
        });

        // Without artwork: fallback text shown, bitmap captions hidden, chase reticle hidden
        app.update();
        {
            let world = app.world_mut();
            let mut img_q = world.query::<(&HudImageRole, &Node)>();
            for (role, node) in img_q.iter(world) {
                match role {
                    HudImageRole::Reticle
                    | HudImageRole::MphCaptionSprite
                    | HudImageRole::RpmCaptionSprite
                    | HudImageRole::X100CaptionSprite => {
                        assert_eq!(node.display, Display::None);
                    }
                    _ => {}
                }
            }
            let mut txt_q = world.query::<(&HudTextRole, &Node)>();
            for (role, node) in txt_q.iter(world) {
                if matches!(role, HudTextRole::RpmCaption | HudTextRole::SpeedCaption) {
                    assert_eq!(node.display, Display::Flex);
                }
            }
        }

        // Load artwork handles: bitmap captions shown, fallback text hidden
        {
            let world = app.world_mut();
            let dummy = world.resource_mut::<Assets<Image>>().add(Image::default());
            let mut art = world.resource_mut::<HudArtwork>();
            art.mph_caption = Some(dummy.clone());
            art.rpm_caption = Some(dummy.clone());
            art.x100_caption = Some(dummy);
        }
        app.update();
        {
            let world = app.world_mut();
            let mut img_q = world.query::<(&HudImageRole, &Node)>();
            for (role, node) in img_q.iter(world) {
                match role {
                    HudImageRole::MphCaptionSprite
                    | HudImageRole::RpmCaptionSprite
                    | HudImageRole::X100CaptionSprite => {
                        assert_eq!(node.display, Display::Flex);
                    }
                    _ => {}
                }
            }
            let mut txt_q = world.query::<(&HudTextRole, &Node)>();
            for (role, node) in txt_q.iter(world) {
                if matches!(role, HudTextRole::RpmCaption | HudTextRole::SpeedCaption) {
                    assert_eq!(node.display, Display::None);
                }
            }
        }
    }

    #[test]
    fn driving_hud_spawns_4_lock_corners_without_query_conflict() {
        let mut app = App::new();
        app.insert_resource(Time::<()>::default());
        app.add_plugins(DrivingHudPlugin);
        let snap = HudSnapshot {
            level_name: "m01".to_string(),
            description: "Area 49 Brawl".to_string(),
            control_mode: ControlMode::InVehicle(0),
            vehicle_name: "Lightning".to_string(),
            speed_mph: 71.0,
            rpm: 5400.0,
            gear: 3,
            engine_running: true,
            engine_state_age_sec: 10.0,
            scope_clock: 0.0,
            ignition_delay: 0.0,
            skidding: false,
            armor_frac: 1.0,
            internal_frac: 1.0,
            condition_frac: 1.0,
            max_armor: 100.0,
            max_internal: 100.0,
            destroyed: false,
            respawn_pending: false,
            no_cockpit: false,
            internal_damage: Default::default(),
            damage_lamps: Default::default(),
            seeker_lamps: [false; 2],
            threats: Default::default(),
            weapons: Vec::new(),
            weapon_states: Vec::new(),
            selected_weapon: 0,
            weapons_grouped: false,
            specials: Vec::new(),
            special_states: Vec::new(),
            selected_special: 0,
            equipped_shields: vec![(4, 1.0)],
            lock_state: i82_sim::weapons::TargetLockState {
                targeted_vehicle_id: Some(1),
                lock_progress: 0.5,
                locked: false,
                shielded: false,
            },
            target_name: None,
            target_distance: None,
            target_max_armor: 0.0,
            target_max_internal: 0.0,
            target_radius_m: 2.5,
            target_shielded: false,
            nearby_car_prompt: None,
            player_radar_uv: None,
            player_yaw: 0.0,
            radar_blips: Vec::new(),
            feed: Vec::new(),
            feed_entries: Vec::new(),
            game_mode: GameMode::KillFest,
            mode_banner: String::new(),
            mission_objective: None,
            objective_rows: Vec::new(),
            objective_rgb: [255; 3],
            carrying_trout: false,
            has_hot_potato: false,
            potato_timer: None,
            scores: Vec::new(),
            score_limit: 0,
        };
        app.insert_resource(HudState {
            snapshot: snap,
            cam_mode: CameraMode::Chase,
            look_yaw_offset: 0.0,
            fog_1999: false,
            muted: false,
            visible: true,
            show_scoreboard: false,
            show_wireframe_map: false,
            touch_buttons: false,
            mp_status: String::new(),
            target_screen_norm: Some([0.5, 0.5]),
            target_offscreen_dir: None,
            target_internal_frac: 1.0,
            target_armor_frac: 1.0,
            mission_beacon_dist_m: None,
            mission_notification: None,
            scene: false,
            lost_features: false,
            is_scripted_mission: false,
        });
        app.update();

        let world = app.world_mut();
        let mut corner_count = 0usize;
        let mut role_q = world.query::<&HudImageRole>();
        for role in role_q.iter(world) {
            if matches!(role, HudImageRole::LockCorner(_)) {
                corner_count += 1;
            }
        }
        assert_eq!(corner_count, 4);

        let mut lock_q = world.query_filtered::<&Node, With<LockOnContainer>>();
        let lock_node = lock_q.single(world).expect("LockOnContainer present");
        assert_eq!(lock_node.display, Display::Flex);
        assert_eq!(lock_node.width, quantise_px(53.0 * 1.2));
        assert_eq!(lock_node.height, quantise_px(53.0 * 0.8));

        // Wave 33A: Interior 3D cockpit view hides every HudCockpitDuplicate 2D bar (radar, weapons, tach, speed, armor/internal, threats)
        app.world_mut().resource_mut::<HudState>().cam_mode = CameraMode::Interior;
        app.update();
        let world = app.world_mut();
        let mut dup_q = world.query_filtered::<&Node, With<HudCockpitDuplicate>>();
        let mut dup_count = 0usize;
        for node in dup_q.iter(world) {
            dup_count += 1;
            assert_eq!(
                node.display,
                Display::None,
                "Wave 33A: HudCockpitDuplicate element must hide in 3D Interior cockpit view"
            );
        }
        assert!(
            dup_count >= 7,
            "Wave 33A: expected >= 7 HudCockpitDuplicate 2D HUD panels (radar/weapons/internal/tach/speed/threats/cond), got {dup_count}"
        );

        // Wave 76: OnFoot hides the 5 vehicle-only gauges (internal/tach/speed/threats/life bar)
        // while keeping radar and .45 weapon readout visible.
        {
            let mut hud = app.world_mut().resource_mut::<HudState>();
            hud.cam_mode = CameraMode::Chase;
            hud.snapshot.control_mode = ControlMode::OnFoot;
        }
        app.update();
        let world = app.world_mut();
        let mut veh_hidden = 0usize;
        let mut ped_visible = 0usize;
        let mut onfoot_q =
            world.query_filtered::<(&Node, Option<&HudVehicleOnly>), With<HudCockpitDuplicate>>();
        for (node, veh_only) in onfoot_q.iter(world) {
            if veh_only.is_some() {
                assert_eq!(
                    node.display,
                    Display::None,
                    "Wave 76: vehicle-only gauge must hide while OnFoot"
                );
                veh_hidden += 1;
            } else {
                assert_eq!(
                    node.display,
                    Display::Flex,
                    "Wave 76: radar and weapon must remain visible while OnFoot"
                );
                ped_visible += 1;
            }
        }
        assert_eq!(veh_hidden, 5);
        assert!(ped_visible >= 3);
    }

    #[test]
    fn wave39_gear_glyph_and_killfest_time_scoreboard() {
        assert_eq!(format_gear_glyph(-1), "R");
        assert_eq!(format_gear_glyph(0), "N");
        assert_eq!(format_gear_glyph(1), "1");
        assert_eq!(format_gear_glyph(4), "4");

        let mut app = App::new();
        app.insert_resource(Time::<()>::default());
        app.add_plugins(DrivingHudPlugin);
        app.insert_resource(HudState {
            snapshot: HudSnapshot {
                level_name: "m10.msa".to_string(),
                description: "Circle of Death".to_string(),
                control_mode: ControlMode::InVehicle(0),
                vehicle_name: "Lightning".to_string(),
                speed_mph: 64.0,
                rpm: 4100.0,
                gear: 3,
                engine_running: true,
                engine_state_age_sec: 10.0,
                scope_clock: 0.0,
                ignition_delay: 0.0,
                skidding: false,
                armor_frac: 1.0,
                internal_frac: 1.0,
                condition_frac: 1.0,
                max_armor: 100.0,
                max_internal: 100.0,
                destroyed: false,
                respawn_pending: false,
                no_cockpit: false,
                internal_damage: Default::default(),
                damage_lamps: Default::default(),
                seeker_lamps: [false; 2],
                threats: Default::default(),
                weapons: Vec::new(),
                weapon_states: Vec::new(),
                selected_weapon: 0,
                weapons_grouped: false,
                specials: Vec::new(),
                special_states: Vec::new(),
                selected_special: 0,
                equipped_shields: Vec::new(),
                lock_state: Default::default(),
                target_name: None,
                target_distance: None,
                target_max_armor: 0.0,
                target_max_internal: 0.0,
                target_radius_m: 2.5,
                target_shielded: false,
                nearby_car_prompt: None,
                player_radar_uv: None,
                player_yaw: 0.0,
                radar_blips: Vec::new(),
                feed: Vec::new(),
                feed_entries: Vec::new(),
                game_mode: GameMode::KillFest,
                mode_banner: "Kill Fest".to_string(),
                mission_objective: None,
                objective_rows: Vec::new(),
                objective_rgb: [255; 3],
                carrying_trout: false,
                has_hot_potato: false,
                potato_timer: None,
                score_limit: 0,
                scores: vec![i82_sim::modes::ScoreRow {
                    vehicle_id: 1,
                    player_name: "Taurus".to_string(),
                    vehicle_name: "Lightning".to_string(),
                    team: 0,
                    score: 3,
                    kills: 3,
                    deaths: 1,
                    catches: 0,
                    saves: 0,
                    cash: 0,
                    wins: 0,
                    losses: 0,
                    carries: 0,
                    laps: 0,
                    next_checkpoint: 0,
                    last_lap_secs: 0.0,
                    lap_start_time: 0.0,
                    to_checkpoint: 0.0,
                    time_in_game: 125.0,
                    ping_ms: 12,
                    disconnected: false,
                }],
            },
            cam_mode: CameraMode::Chase,
            look_yaw_offset: 0.0,
            fog_1999: true,
            muted: false,
            visible: true,
            show_scoreboard: true,
            show_wireframe_map: false,
            touch_buttons: false,
            mp_status: "OFFLINE".to_string(),
            target_screen_norm: None,
            target_offscreen_dir: None,
            target_internal_frac: 1.0,
            target_armor_frac: 1.0,
            mission_beacon_dist_m: None,
            mission_notification: None,
            scene: false,
            lost_features: false,
            is_scripted_mission: false,
        });

        app.update();
        let world = app.world_mut();
        let mut gear_text = None;
        let mut board_text = None;
        let mut q = world.query::<(&HudTextRole, &Text)>();
        for (role, txt) in q.iter(world) {
            match *role {
                HudTextRole::GearGlyph => gear_text = Some(txt.0.clone()),
                HudTextRole::ScoreboardBody => board_text = Some(txt.0.clone()),
                _ => {}
            }
        }
        assert_eq!(gear_text.as_deref(), Some("3"));
        let board = board_text.expect("Kill Fest scoreboard rendered");
        assert!(
            board.contains("Time"),
            "H3: Kill Fest board must include Time header: {board}"
        );
        assert!(
            board.contains("2:05"),
            "H3: Kill Fest board must render formatted time_in_game (2:05): {board}"
        );
        assert!(board.contains("Lightning"));

        // Retail simtext.txt #92: when running around on foot, local player's Vehicle column reads "None".
        app.world_mut()
            .resource_mut::<HudState>()
            .snapshot
            .control_mode = ControlMode::OnFoot;
        app.update();
        let world = app.world_mut();
        let mut onfoot_board = None;
        let mut q2 = world.query::<(&HudTextRole, &Text)>();
        for (role, txt) in q2.iter(world) {
            if *role == HudTextRole::ScoreboardBody {
                onfoot_board = Some(txt.0.clone());
            }
        }
        let onfoot = onfoot_board.expect("OnFoot scoreboard rendered");
        assert!(
            onfoot.contains("None") && !onfoot.contains("Lightning"),
            "simtext.txt #92: OnFoot player row must display Vehicle = None: {onfoot}"
        );
    }

    #[test]
    fn wave59_hud_mission_beacon_distance_readout() {
        let mut app = App::new();
        app.insert_resource(Time::<()>::default());
        app.add_plugins(DrivingHudPlugin);
        let mut snap = test_hud_snapshot();
        snap.mission_objective = Some("Destroy the Bridge at (1)".to_string());
        snap.feed
            .push("OBJECTIVE: Listen to the tape. Do what it says.".to_string());
        snap.feed.push("Mode switched to Kill Fest".to_string());
        snap.feed
            .push("OBJECTIVE: Destroy the Bridge at (1)".to_string());
        fresh_feed(&mut snap);
        app.insert_resource(HudState {
            snapshot: snap,
            cam_mode: CameraMode::Chase,
            look_yaw_offset: 0.0,
            fog_1999: false,
            muted: false,
            visible: true,
            show_scoreboard: false,
            show_wireframe_map: false,
            touch_buttons: false,
            mp_status: String::new(),
            target_screen_norm: None,
            target_offscreen_dir: None,
            target_internal_frac: 1.0,
            target_armor_frac: 1.0,
            mission_beacon_dist_m: Some(214.6),
            mission_notification: Some("Proceed to Checkpoint 1 — stay alert".to_string()),
            scene: false,
            lost_features: false,
            is_scripted_mission: true,
        });
        app.update();
        {
            let world = app.world_mut();
            let mut q = world.query::<(&HudTextRole, &Text)>();
            for (role, txt) in q.iter(world) {
                if *role == HudTextRole::ModeSub {
                    assert_eq!(
                        txt.0, "",
                        "Classic HUD (show_helper_banners=false) hides invented OBJ: helper banner"
                    );
                }
            }
        }
        app.insert_resource(HudDisplayOptions {
            show_helper_banners: true,
        });
        app.update();
        let world = app.world_mut();
        let mut mode_sub = None;
        let mut feed_top = None;
        let mut prompt_banner = None;
        let mut q = world.query::<(&HudTextRole, &Text)>();
        for (role, txt) in q.iter(world) {
            if *role == HudTextRole::ModeSub {
                mode_sub = Some(txt.0.clone());
            } else if *role == HudTextRole::FeedTop {
                feed_top = Some(txt.0.clone());
            } else if *role == HudTextRole::PromptBanner {
                prompt_banner = Some(txt.0.clone());
            }
        }
        assert_eq!(
            mode_sub.as_deref(),
            Some("OBJ: Destroy the Bridge at (1) (215m)")
        );
        assert_eq!(
            feed_top.as_deref(),
            Some(""),
            "Wave 61B: FeedTop must not duplicate active mission_objective"
        );
        assert_eq!(
            prompt_banner.as_deref(),
            Some("Proceed to Checkpoint 1 - stay alert"),
            "Wave 124B: PromptBanner must display sanitized mission_notification when no car prompt is active"
        );
    }

    #[test]
    fn wave71_scripted_mission_intro_hides_killfest_banner_and_toast() {
        let mut app = App::new();
        app.insert_resource(Time::<()>::default());
        app.add_plugins(DrivingHudPlugin);
        let mut snap = test_hud_snapshot();
        snap.description = "Tape 2: Target Practice".to_string();
        snap.mode_banner = "Kill Fest | Leader: Racer3car (0 kills)".to_string();
        snap.mission_objective = None;
        snap.feed
            .push("Entered a02.msa - \"Tape 2: Target Practice\" [Kill Fest]".to_string());
        snap.feed.push("Mode switched to Kill Fest".to_string());
        snap.feed
            .push("Switched vehicle to '69 Dover Lightning V/X".to_string());
        fresh_feed(&mut snap);
        app.insert_resource(HudState {
            snapshot: snap,
            cam_mode: CameraMode::Chase,
            look_yaw_offset: 0.0,
            fog_1999: false,
            muted: false,
            visible: true,
            show_scoreboard: false,
            show_wireframe_map: false,
            touch_buttons: false,
            mp_status: String::new(),
            target_screen_norm: None,
            target_offscreen_dir: None,
            target_internal_frac: 1.0,
            target_armor_frac: 1.0,
            mission_beacon_dist_m: None,
            mission_notification: None,
            scene: false,
            lost_features: false,
            is_scripted_mission: true,
        });
        app.insert_resource(HudDisplayOptions {
            show_helper_banners: true,
        });
        app.update();
        let world = app.world_mut();
        let mut mode_sub = None;
        let mut feed_top = None;
        let mut q = world.query::<(&HudTextRole, &Text)>();
        for (role, txt) in q.iter(world) {
            if *role == HudTextRole::ModeSub {
                mode_sub = Some(txt.0.clone());
            } else if *role == HudTextRole::FeedTop {
                feed_top = Some(txt.0.clone());
            }
        }
        assert_eq!(
            mode_sub.as_deref(),
            Some("MISSION: Tape 2: Target Practice"),
            "Wave 71B: scripted intro must show mission title, never Kill Fest Leader banner"
        );
        assert_eq!(
            feed_top.as_deref(),
            Some(""),
            "Wave 71B: scripted intro must suppress Mode switched / Entered [Kill Fest] feed lines"
        );

        let mut feed_q = world.query::<(&MirrorHud, &Node)>();
        let feed_node = feed_q
            .iter(world)
            .find_map(|(part, node)| matches!(part, MirrorHud::Feed).then_some(node))
            .expect("MirrorHud::Feed panel present");
        assert_eq!(
            feed_node.left, feed_node.right,
            "Wave 72B: MirrorHud::Feed must use symmetric left/right insets to stay centered under the mirror"
        );

        // Messages move below the open map, as in the original.
        app.world_mut()
            .resource_mut::<HudState>()
            .show_wireframe_map = true;
        app.update();
        let world = app.world_mut();
        let mut feed_q2 = world.query::<(&MirrorHud, &Node)>();
        let feed_top_with_map = feed_q2
            .iter(world)
            .find_map(|(part, node)| matches!(part, MirrorHud::Feed).then_some(node.top))
            .expect("MirrorHud::Feed panel present with map");
        assert_eq!(
            feed_top_with_map,
            Val::Percent(82.0),
            "messages must clear the open map"
        );
    }

    #[test]
    fn the_map_screen_opens_within_half_a_second() {
        assert!(map_screen_open(0.0) < 0.6);
        assert!(map_screen_open(0.1) < map_screen_open(0.2));
        assert_eq!(map_screen_open(0.5), 1.0);
    }

    #[test]
    fn wave94_scoreboard_matches_retail_simtext_team_summary_and_cash_format() {
        let mut snap = test_hud_snapshot();
        snap.game_mode = GameMode::CaptureTheTrout;
        snap.scores = vec![
            i82_sim::modes::ScoreRow {
                vehicle_id: 1,
                player_name: "Taurus".to_string(),
                vehicle_name: "'69 Dover Lightning".to_string(),
                team: 1,
                score: 2,
                kills: 3,
                deaths: 1,
                catches: 2,
                saves: 1,
                cash: 0,
                wins: 0,
                losses: 0,
                carries: 0,
                laps: 0,
                next_checkpoint: 0,
                last_lap_secs: 0.0,
                lap_start_time: 0.0,
                to_checkpoint: 0.0,
                time_in_game: 90.0,
                ping_ms: 12,
                disconnected: false,
            },
            i82_sim::modes::ScoreRow {
                vehicle_id: 2,
                player_name: "Stubbs".to_string(),
                vehicle_name: "'82 Moth Dudehauler".to_string(),
                team: 2,
                score: 1,
                kills: 1,
                deaths: 2,
                catches: 1,
                saves: 0,
                cash: 0,
                wins: 0,
                losses: 0,
                carries: 0,
                laps: 0,
                next_checkpoint: 0,
                last_lap_secs: 0.0,
                lap_start_time: 0.0,
                to_checkpoint: 0.0,
                time_in_game: 90.0,
                ping_ms: 28,
                disconnected: false,
            },
        ];
        let ctt_text = format_scoreboard(&snap, "MP");
        assert!(ctt_text.contains("Blue team"));
        assert!(ctt_text.contains("Red team"));
        assert!(ctt_text.contains("1 Players (1 Connected)"));

        // Retail simtext.txt #32: Scored cash uses `$%.2f` format.
        snap.game_mode = GameMode::Scored;
        snap.scores[0].cash = 1250;
        let scored_text = format_scoreboard(&snap, "SOLO");
        assert!(
            scored_text.contains("$1250.00"),
            "Scored scoreboard must format cash as $%.2f, got:\n{scored_text}"
        );
    }

    #[test]
    fn wave98_target_edge_arrow_clamps_to_screen_borders_and_objective_check_switches() {
        let mut app = App::new();
        app.insert_resource(Time::<()>::default());
        app.init_resource::<Assets<Image>>();
        app.add_plugins(DrivingHudPlugin);
        let mut art = HudArtwork::default();
        let on_h = app
            .world_mut()
            .resource_mut::<Assets<Image>>()
            .add(Image::default());
        let off_h = app
            .world_mut()
            .resource_mut::<Assets<Image>>()
            .add(Image::default());
        art.obj_check_on = Some(on_h.clone());
        art.obj_check_off = Some(off_h.clone());
        app.insert_resource(art);

        let mut snap = test_hud_snapshot();
        snap.mission_objective = Some("Destroy the Bridge".to_string());
        app.insert_resource(HudState {
            snapshot: snap,
            cam_mode: CameraMode::Chase,
            look_yaw_offset: 0.0,
            fog_1999: true,
            muted: false,
            visible: true,
            show_scoreboard: false,
            show_wireframe_map: false,
            touch_buttons: false,
            mp_status: String::new(),
            target_screen_norm: None,
            target_offscreen_dir: Some([-1.0, 0.57]),
            target_internal_frac: 1.0,
            target_armor_frac: 1.0,
            mission_beacon_dist_m: None,
            mission_notification: None,
            scene: false,
            lost_features: false,
            is_scripted_mission: true,
        });
        app.update();
        {
            let mut q = app.world_mut().query::<(&HudImageRole, &Node)>();
            for (role, node) in q.iter(app.world()) {
                if *role == HudImageRole::ObjectiveCheck {
                    assert_eq!(
                        node.display,
                        Display::None,
                        "Classic HUD (show_helper_banners=false) must hide ObjectiveCheck icon"
                    );
                }
            }
        }
        app.insert_resource(HudDisplayOptions {
            show_helper_banners: true,
        });
        app.update();

        let mut q = app
            .world_mut()
            .query::<(&HudImageRole, &Node, &ImageNode, Option<&UiTransform>)>();
        let mut saw_left = false;
        let mut saw_obj_off = false;
        for (role, node, img, tf) in q.iter(app.world()) {
            if *role == HudImageRole::TargetEdgeArrow {
                saw_left = true;
                assert_eq!(node.display, Display::Flex);
                assert_eq!(
                    (node.left, node.margin.left),
                    (Val::Percent(0.0), Val::Px(0.0))
                );
                assert_eq!(node.right, Val::Auto);
                assert_eq!(img.color, Color::WHITE);
                let rot = tf.expect("UiTransform").rotation.as_radians();
                assert!((rot + std::f32::consts::FRAC_PI_2).abs() < 1e-4);
            } else if *role == HudImageRole::ObjectiveCheck {
                saw_obj_off = true;
                assert_eq!(node.display, Display::Flex);
                assert_eq!(img.image, off_h);
            }
        }
        assert!(saw_left && saw_obj_off);

        // Now flip to right offscreen target + completed mission objective.
        {
            let mut st = app.world_mut().resource_mut::<HudState>();
            st.target_offscreen_dir = Some([0.75, -1.0]);
            st.snapshot.mission_objective = Some("MISSION COMPLETE!".to_string());
        }
        app.update();
        let mut saw_right = false;
        let mut saw_obj_on = false;
        for (role, node, img, tf) in q.iter(app.world()) {
            if *role == HudImageRole::TargetEdgeArrow {
                saw_right = true;
                assert_eq!(node.left, Val::Percent(87.5));
                assert_eq!(
                    (node.top, node.margin.left),
                    (Val::Percent(0.0), Val::Px(-27.0))
                );
                let rot = tf.expect("UiTransform").rotation.as_radians();
                assert!((rot - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
            } else if *role == HudImageRole::ObjectiveCheck {
                saw_obj_on = true;
                assert_eq!(node.display, Display::Flex);
                assert_eq!(img.image, on_h);
            }
        }
        assert!(saw_right && saw_obj_on);

        // Retail simtext.txt #81 ("Mission Incomplete") must NOT trip the completed checkmark.
        {
            let mut st = app.world_mut().resource_mut::<HudState>();
            st.snapshot.mission_objective = Some("Mission Incomplete".to_string());
            st.snapshot.mode_banner.clear();
        }
        app.update();
        let mut saw_incomplete_off = false;
        for (role, node, img, _) in q.iter(app.world()) {
            if *role == HudImageRole::ObjectiveCheck {
                saw_incomplete_off = true;
                assert_eq!(node.display, Display::Flex);
                assert_eq!(img.image, off_h);
            }
        }
        assert!(saw_incomplete_off);
    }

    #[test]
    fn wave109_hud_display_ammo_matches_dll_integer_gauges() {
        // Retail DLL 0x101a40e4..0x101a5458: Cutting Laser displays 40 * Max_Ammo = 200 -> 0 verbatim.
        assert_eq!(hud_display_ammo(WeaponClass::Laser, 200, 200), 200);
        assert_eq!(hud_display_ammo(WeaponClass::Laser, 199, 200), 199);
        assert_eq!(hud_display_ammo(WeaponClass::Laser, 1, 200), 1);
        assert_eq!(hud_display_ammo(WeaponClass::Laser, 0, 200), 0);
        assert_eq!(hud_display_ammo(WeaponClass::Flame, 480, 480), 480);
        assert_eq!(hud_display_ammo(WeaponClass::DropperOil, 560, 560), 560);
        assert_eq!(hud_display_ammo(WeaponClass::DropperFire, 320, 320), 320);
        assert_eq!(hud_display_ammo(WeaponClass::OrbitalUplink, 5, 5), 5);
        assert_eq!(hud_display_ammo(WeaponClass::Slug, 500, 500), 500);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave100_retail_textbg_and_textbg2_load_from_vfs_and_attach_to_hud_panels() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.exists() {
            return;
        }
        let vfs = i82_vfs::LocalDirProvider::open(&dir).expect("retail VFS");
        let mut app = App::new();
        app.init_resource::<Time>();
        app.init_resource::<Assets<Image>>();
        app.add_plugins(DrivingHudPlugin);

        let art = {
            let mut images = app.world_mut().resource_mut::<Assets<Image>>();
            HudArtwork::load_for_level("m10.msa", &vfs, &mut images)
        };
        let bg1 = art
            .text_bg
            .clone()
            .expect("textbg.tga must load from retail tga.zfs");
        let bg2 = art
            .text_bg2
            .clone()
            .expect("textbg2.tga must load from retail tga.zfs");
        app.insert_resource(art);
        app.insert_resource(HudState {
            snapshot: test_hud_snapshot(),
            cam_mode: CameraMode::Chase,
            look_yaw_offset: 0.0,
            fog_1999: true,
            muted: false,
            visible: true,
            show_scoreboard: true,
            show_wireframe_map: true,
            touch_buttons: false,
            mp_status: String::new(),
            target_screen_norm: None,
            target_offscreen_dir: None,
            target_internal_frac: 1.0,
            target_armor_frac: 1.0,
            mission_beacon_dist_m: None,
            mission_notification: None,
            scene: false,
            lost_features: false,
            is_scripted_mission: false,
        });
        app.update();

        let mut q = app.world_mut().query::<(&HudImageRole, &ImageNode)>();
        let mut saw_map_bg = false;
        let mut saw_score_bg = false;
        for (role, img) in q.iter(app.world()) {
            if *role == HudImageRole::MapFrameBg {
                assert_eq!(img.image, bg2);
                saw_map_bg = true;
            } else if *role == HudImageRole::ScoreboardBg {
                assert_eq!(img.image, bg1);
                saw_score_bg = true;
            }
        }
        assert!(saw_map_bg && saw_score_bg);
    }

    #[test]
    fn wave104_scoreboard_ranks_signed_killfest_hot_potato_and_packed_race_scores() {
        let mk_row = |id: u32,
                      name: &str,
                      team: i32,
                      score: i32,
                      kills: u32,
                      wins: u32,
                      losses: u32,
                      laps: u32| {
            i82_sim::modes::ScoreRow {
                vehicle_id: id,
                player_name: name.to_string(),
                vehicle_name: "Lightning".to_string(),
                team,
                score,
                kills,
                deaths: 1,
                catches: 0,
                saves: 0,
                cash: score * 100,
                wins,
                losses,
                carries: 0,
                laps,
                next_checkpoint: 0,
                last_lap_secs: 12.0,
                lap_start_time: 0.0,
                to_checkpoint: 0.0,
                time_in_game: 65.0,
                ping_ms: 20,
                disconnected: false,
            }
        };

        // Kill Fest: signed net kills (-2) must rank below (+1) even with higher gross kills,
        // and display signed -2 instead of unsigned 3.
        let mut snap = test_hud_snapshot();
        snap.game_mode = GameMode::KillFest;
        snap.scores = vec![
            mk_row(1, "SelfKill", 0, -2, 3, 0, 0, 0),
            mk_row(2, "CleanAce", 0, 1, 1, 0, 0, 0),
        ];
        let kf = format_scoreboard(&snap, "SOLO");
        let idx_clean = kf.find("CleanAce").expect("CleanAce row");
        let idx_self = kf.find("SelfKill").expect("SelfKill row");
        assert!(idx_clean < idx_self, "signed +1 must sort above -2:\n{kf}");
        assert!(
            kf.contains("   -2"),
            "signed net kills -2 must display:\n{kf}"
        );
        // 0x101509e4: the limit under its column. 0x10151bac: players who left stay listed.
        snap.score_limit = 5;
        snap.scores[0].disconnected = true;
        let sheet = format_scoreboard(&snap, "MP");
        let lines: Vec<&str> = sheet.lines().collect();
        assert_eq!(lines[3].trim(), "(5)", "{sheet}");
        let shown = lines[3].trim_end().len();
        assert_eq!(lines[2].find("Kills").unwrap() + 5, shown);
        assert!(sheet.contains("Disconnected"), "{sheet}");
        snap.score_limit = 0;
        snap.scores[0].disconnected = false;
        // Retail H3/H10: Classic mode omits the key-legend footer; helper mode includes it.
        assert!(!kf.contains("[X] Exit/Switch"));
        let kf_help = format_scoreboard_with_helpers(&snap, "SOLO", true);
        assert!(kf_help.contains("[X] Exit/Switch"));

        // Hot Potato: wins - losses (+1 vs -1) ranks Winner above Loser and displays net score.
        snap.game_mode = GameMode::HotPotato;
        snap.scores = vec![
            mk_row(1, "Burnt", 0, 0, 0, 1, 2, 0),
            mk_row(2, "Survivor", 0, 0, 0, 2, 1, 0),
        ];
        let hp = format_scoreboard(&snap, "SOLO");
        assert!(
            hp.find("Survivor").unwrap() < hp.find("Burnt").unwrap(),
            "{hp}"
        );
        assert!(
            hp.contains("   -1"),
            "Hot Potato net -1 must display:\n{hp}"
        );

        // Race: higher packed Mode-5 score ranks faster finisher first despite equal laps.
        snap.game_mode = GameMode::Race;
        snap.scores = vec![
            mk_row(1, "Slower", 0, 12_582_562, 0, 0, 0, 2),
            mk_row(2, "Faster", 0, 12_582_800, 0, 0, 0, 2),
        ];
        let race = format_scoreboard(&snap, "SOLO");
        assert!(
            race.find("Faster").unwrap() < race.find("Slower").unwrap(),
            "{race}"
        );
    }

    #[test]
    fn wave107_paint_splatter_follows_dll_512_to_256_to_0_fade_curve() {
        assert_eq!(paint_splatter_alpha(10.0), 1.0);
        assert_eq!(paint_splatter_alpha(7.5), 1.0);
        assert_eq!(paint_splatter_alpha(5.0), 1.0);
        assert!((paint_splatter_alpha(2.5) - 0.5).abs() < 1e-6);
        let one_unit_sec = 1.0 / 51.2;
        assert!((paint_splatter_alpha(one_unit_sec) - (1.0 / 256.0)).abs() < 1e-6);
        assert_eq!(paint_splatter_alpha(0.0), 0.0);
        assert_eq!(paint_splatter_alpha(-1.0), 0.0);
        assert_eq!(paint_splatter_alpha(f32::NAN), 0.0);

        let mut app = App::new();
        app.init_resource::<Time>();
        app.init_resource::<Assets<Image>>();
        app.add_plugins(DrivingHudPlugin);

        let mut snap = test_hud_snapshot();
        snap.threats.paint_blind_timer = 10.0;
        app.insert_resource(HudState {
            snapshot: snap,
            cam_mode: CameraMode::Chase,
            look_yaw_offset: 0.0,
            fog_1999: true,
            muted: false,
            visible: true,
            show_scoreboard: false,
            show_wireframe_map: false,
            touch_buttons: false,
            mp_status: String::new(),
            target_screen_norm: None,
            target_offscreen_dir: None,
            target_internal_frac: 1.0,
            target_armor_frac: 1.0,
            mission_beacon_dist_m: None,
            mission_notification: None,
            scene: false,
            lost_features: false,
            is_scripted_mission: false,
        });
        app.update();
        let read_paint = |world: &mut World| {
            let mut q = world.query::<(&HudImageRole, &Node, &ImageNode)>();
            q.iter(world)
                .find(|(r, _, _)| **r == HudImageRole::PaintSplatter)
                .map(|(_, n, img)| (n.display, img.color.alpha()))
                .expect("PaintSplatter node")
        };
        assert_eq!(read_paint(app.world_mut()).0, Display::Flex);
        assert!((read_paint(app.world_mut()).1 - 0.65).abs() < 1e-4);

        app.world_mut()
            .resource_mut::<HudState>()
            .snapshot
            .threats
            .paint_blind_timer = one_unit_sec;
        app.update();
        let (disp_last, alpha_last) = read_paint(app.world_mut());
        assert_eq!(disp_last, Display::Flex);
        assert!(alpha_last > 0.0 && alpha_last < 0.01);

        app.world_mut()
            .resource_mut::<HudState>()
            .snapshot
            .threats
            .paint_blind_timer = 0.0;
        app.update();
        assert_eq!(read_paint(app.world_mut()).0, Display::None);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave119_weapon_hud_icon_slots_match_retail_dll_table() {
        use i82_formats::ascii::{decode_i82_text, parse_wdf};
        use i82_sim::weapons::WeaponSlot;
        use i82_vfs::{LocalDirProvider, VfsProvider};
        use std::path::Path;

        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).expect("open game dir");
        // Exact retail i82sim.unpacked.dll 0x1027a2e0 -> 0x10275718 sheet slot mapping
        let expected: &[(&str, u8)] = &[
            ("gmlight1.wdf", 0),
            ("gmlightt.wdf", 1),
            ("gmheavy1.wdf", 2),
            ("gmheavyt.wdf", 3),
            ("gccannon.wdf", 4),
            ("gccannot.wdf", 5),
            ("grlfirit.wdf", 6),
            ("grlfirtt.wdf", 7),
            ("grlirmis.wdf", 8),
            ("grradmis.wdf", 10),
            ("glaser.wdf", 12),
            ("glasert.wdf", 13),
            ("gcarbide.wdf", 14),
            ("gbumper.wdf", 15),
            ("gflthro.wdf", 16),
            ("gflthrot.wdf", 17),
            ("gmortar.wdf", 18),
            ("gmakarpo.wdf", 19),
            ("gchipkpo.wdf", 20),
            ("ghakarpo.wdf", 21),
            ("gdfire.wdf", 22),
            ("gdmine.wdf", 23),
            ("gdoil.wdf", 24),
            ("gdpspray.wdf", 25),
            ("guplink.wdf", 26),
        ];
        let mut images = Assets::<Image>::default();
        let art = HudArtwork::load_for_level("m10", &vfs, &mut images);
        assert_eq!(
            art.weapon_icons.len(),
            27,
            "expected all 27 retail weapon icons"
        );
        for &(file, want_slot) in expected {
            let bytes = vfs.read_bytes(file).expect(file);
            let wdf = parse_wdf(&decode_i82_text(&bytes)).expect(file);
            let mount = if wdf.yaw_rate.is_some() {
                "Top_Turret"
            } else {
                "Front1"
            };
            let slot = WeaponSlot::from_wdf(&wdf, mount);
            assert_eq!(
                retail_weapon_icon_slot(&slot),
                want_slot,
                "wrong DLL 0x10275718 HUD icon slot for {file} ({} / turreted={})",
                slot.id,
                slot.turreted
            );
            assert!(
                art.weapon_icons.contains_key(&want_slot),
                "missing loaded icon handle for slot {want_slot} ({file})"
            );
        }
    }

    #[test]
    fn wave123_sanitize_hud_ascii_replaces_missing_font_glyphs() {
        assert_eq!(
            sanitize_hud_ascii("Race | Lap 1/∞ | CP 1/5"),
            "Race | Lap 1/INF | CP 1/5"
        );
        assert_eq!(
            sanitize_hud_ascii("Interstate ’82 — 2×2 · “Ready”"),
            "Interstate '82 - 2x2 . \"Ready\""
        );
        assert!(sanitize_hud_ascii("Race | Lap 1/∞").is_ascii());
    }

    #[test]
    fn wave136_hud_respawn_prompts_and_warning_suppression() {
        let mut app = App::new();
        app.insert_resource(Time::<()>::default());
        app.add_plugins(DrivingHudPlugin);

        let mut snap = test_hud_snapshot();
        snap.destroyed = true;
        snap.threats.fire_timer = 5.0;
        app.insert_resource(HudState {
            snapshot: snap.clone(),
            cam_mode: CameraMode::Chase,
            look_yaw_offset: 0.0,
            fog_1999: true,
            muted: false,
            visible: true,
            show_scoreboard: false,
            show_wireframe_map: false,
            touch_buttons: false,
            mp_status: "OFFLINE".to_string(),
            target_screen_norm: None,
            target_offscreen_dir: None,
            target_internal_frac: 1.0,
            target_armor_frac: 1.0,
            mission_beacon_dist_m: None,
            mission_notification: None,
            scene: false,
            lost_features: false,
            is_scripted_mission: false,
        });
        app.update();

        let status_text = |app: &mut App| -> String {
            let mut q = app.world_mut().query::<(&HudTextRole, &Text)>();
            q.iter(app.world())
                .find_map(|(r, t)| (*r == HudTextRole::ReticleStatus).then(|| t.0.clone()))
                .unwrap_or_default()
        };
        // Retail H3: Classic default suppresses non-retail respawn prompt text.
        assert_eq!(status_text(&mut app), "");

        app.world_mut()
            .resource_mut::<HudDisplayOptions>()
            .show_helper_banners = true;
        app.update();
        assert_eq!(status_text(&mut app), "WRECKED - PRESS FIRE TO RESPAWN");

        app.world_mut()
            .resource_mut::<HudState>()
            .snapshot
            .control_mode = ControlMode::OnFoot;
        app.update();
        assert_eq!(status_text(&mut app), "KILLED - PRESS FIRE TO RESPAWN");

        {
            let mut st = app.world_mut().resource_mut::<HudState>();
            st.snapshot.control_mode = ControlMode::InVehicle(0);
            st.snapshot.respawn_pending = true;
        }
        app.update();
        assert_eq!(status_text(&mut app), "RESPAWNING...");

        let mut threat_q = app.world_mut().query::<(&HudImageRole, &ImageNode)>();
        for (role, img) in threat_q.iter(app.world()) {
            if matches!(role, HudImageRole::ThreatIcon(1)) {
                assert!(
                    img.color == hud_blend(Color::srgb(0.333, 0.333, 0.0), BLEND_66, 1.0),
                    "fire threat warning must stay suppressed while pending respawn, got alpha {}",
                    img.color.alpha()
                );
            }
        }
    }

    #[test]
    fn wave137_hud_cranking_caption_distinguishes_start_crank_and_off() {
        let mut app = App::new();
        app.insert_resource(Time::<()>::default());
        app.add_plugins(DrivingHudPlugin);

        let mut snap = test_hud_snapshot();
        snap.gear = 0;
        snap.engine_running = true;
        snap.ignition_delay = 0.85;
        app.insert_resource(HudState {
            snapshot: snap,
            cam_mode: CameraMode::Chase,
            look_yaw_offset: 0.0,
            fog_1999: true,
            muted: false,
            visible: true,
            show_scoreboard: false,
            show_wireframe_map: false,
            touch_buttons: false,
            mp_status: "OFFLINE".to_string(),
            target_screen_norm: None,
            target_offscreen_dir: None,
            target_internal_frac: 1.0,
            target_armor_frac: 1.0,
            mission_beacon_dist_m: None,
            mission_notification: None,
            scene: false,
            lost_features: false,
            is_scripted_mission: false,
        });
        app.update();

        let caption = |app: &mut App| -> (String, String) {
            let mut q = app.world_mut().query::<(&HudTextRole, &Text)>();
            let mut rpm = String::new();
            let mut gear = String::new();
            for (r, t) in q.iter(app.world()) {
                match *r {
                    HudTextRole::RpmCaption => rpm = t.0.clone(),
                    HudTextRole::GearGlyph => gear = t.0.clone(),
                    _ => {}
                }
            }
            (rpm, gear)
        };
        // Retail H8: Classic default shows only "RPM\nx100" (no START/CRANK/ENG OFF).
        assert_eq!(
            caption(&mut app),
            ("RPM\nx100".to_string(), "N".to_string())
        );

        app.world_mut()
            .resource_mut::<HudDisplayOptions>()
            .show_helper_banners = true;
        app.update();
        assert_eq!(caption(&mut app), ("START".to_string(), "N".to_string()));

        // Failed 3 s crank on damaged engine.
        app.world_mut()
            .resource_mut::<HudState>()
            .snapshot
            .engine_running = false;
        app.update();
        assert_eq!(caption(&mut app).0, "CRANK");

        // Ignition fully off after delay expires.
        app.world_mut()
            .resource_mut::<HudState>()
            .snapshot
            .ignition_delay = 0.0;
        app.update();
        assert_eq!(caption(&mut app).0, "ENG\nOFF");
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave141_retail_font_rasterizer_and_world_name_labels() {
        assert_eq!(ctt_base_label(1).map(|(s, _)| s), Some("Blue Base"));
        assert_eq!(ctt_base_label(2).map(|(s, _)| s), Some("Red Base"));
        assert_eq!(ctt_base_label(3).map(|(s, _)| s), Some("Gold Base"));
        assert_eq!(ctt_base_label(4).map(|(s, _)| s), Some("Grey Base"));
        assert!(ctt_base_label(0).is_none());
        assert!(world_label_font_size(20.0) > world_label_font_size(180.0));

        let game_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.is_dir() {
            return;
        }
        let vfs = i82_vfs::LocalDirProvider::open(&game_dir).unwrap();
        let metrics = BitmapFontMetrics::parse(&vfs.read_bytes("font.met").unwrap()).unwrap();
        let font_tga = decode_tga(&vfs.read_bytes("font.tga").unwrap()).unwrap();
        let (_img, w, h) =
            rasterize_retail_font_line("A", &metrics, &font_tga.rgba8).expect("rasterize 'A'");
        assert!(w >= 10.0 && h == 22.0);
        let white_y_bounds = |s: &str| -> (usize, usize) {
            let (im, rw, rh) =
                rasterize_retail_font_line(s, &metrics, &font_tga.rgba8).expect("rasterize");
            let d = im.data.as_ref().expect("rgba bytes");
            let iw = rw as usize;
            let ih = rh as usize;
            let mut ymin = ih;
            let mut ymax = 0usize;
            for y in 0..ih {
                for x in 0..iw {
                    let o = (y * iw + x) * 4;
                    if d[o] == 255 && d[o + 3] > 128 {
                        ymin = ymin.min(y);
                        ymax = ymax.max(y);
                    }
                }
            }
            (ymin, ymax)
        };
        let (a_min, a_max) = white_y_bounds("A");
        let (q_min, q_max) = white_y_bounds("\"");
        let (d_min, d_max) = white_y_bounds("-");
        let (g_min, g_max) = white_y_bounds("g");
        assert!(
            a_min <= 3 && a_max >= 14,
            "expected upright 'A' spanning cap..baseline, got {a_min}..{a_max}"
        );
        assert!(
            q_min <= a_min + 1 && q_max < d_min,
            "expected quote '\"' ({q_min}..{q_max}) near cap-top above hyphen '-' ({d_min}..{d_max})"
        );
        assert!(
            d_min > a_min + 4 && d_max < a_max - 1,
            "expected hyphen '-' ({d_min}..{d_max}) vertically centered within 'A' ({a_min}..{a_max})"
        );
        assert!(
            g_min > a_min + 2 && g_max > a_max + 2,
            "expected descender 'g' ({g_min}..{g_max}) below 'A' baseline ({a_max})"
        );

        // Verify R6 7-ghost retail lens-flare axis layout.
        let (g0_pos, g0_sz, _) =
            retail_lens_flare_ghost_rect(0, [0.7, 0.3], 720.0).expect("ghost 0");
        let (_g3_pos, g3_sz, _) =
            retail_lens_flare_ghost_rect(3, [0.7, 0.3], 720.0).expect("ghost 3");
        let (g6_pos, _, _) = retail_lens_flare_ghost_rect(6, [0.7, 0.3], 720.0).expect("ghost 6");
        assert!(g0_pos[0] > 0.7 && g6_pos[0] < 0.3);
        assert!(g3_sz > g0_sz);
    }

    #[test]
    fn wave145_classic_hud_hides_helper_banners_and_fades_on_camera_switch() {
        let mut fade = HudCameraFadeState::default();
        assert!(fade.advance_engine(true, 0.016) > 0.99);
        let turning_off = fade.advance_engine(false, 0.016);
        assert!(
            turning_off < 0.85 && turning_off > 0.10,
            "NH4 engine-off fade should decay smoothly as exp(-16t), got {turning_off}"
        );
        let off_settled = fade.advance_engine(false, 0.5);
        assert!(off_settled < 0.01);
        let turning_on = fade.advance_engine(true, 0.016);
        assert!(turning_on < 0.35);
        let on_settled = fade.advance_engine(true, 0.5);
        assert!(on_settled > 0.99);

        // The arc keeps the art's own colors and vanishes with the engine.
        let arc = retail_gauge_arc_color(1.0).to_linear();
        assert!(arc.red == arc.green && arc.green == arc.blue);
        assert_eq!(retail_gauge_arc_color(0.0).alpha(), 0.0);

        // Retail NH1: HUD scales proportionally above 1.0 at 1080p and 4K.
        assert!((retail_hud_ui_scale(1280.0, 720.0) - 1.0).abs() < 0.01);
        assert!((retail_hud_ui_scale(1920.0, 1080.0) - 1.5).abs() < 0.01);
        assert!(retail_hud_ui_scale(3840.0, 2160.0) >= 2.9);
        assert!((retail_hud_ui_scale(390.0, 844.0) - 0.9).abs() < 0.01);
        assert!((retail_hud_ui_scale(844.0, 390.0) - 0.54).abs() < 0.01);

        let mut app = App::new();
        app.insert_resource(Time::<()>::default());
        app.add_plugins(DrivingHudPlugin);
        let mut snap = test_hud_snapshot();
        snap.mode_banner = "Kill Fest | Leader: Night Writer (0 kills)".to_string();
        snap.feed
            .push("Entered m05.msa - \"Vegas, Baby\" [Kill Fest]".to_string());
        fresh_feed(&mut snap);
        snap.lock_state.locked = true;
        app.insert_resource(HudState {
            snapshot: snap,
            cam_mode: CameraMode::Chase,
            look_yaw_offset: 0.0,
            fog_1999: true,
            muted: false,
            visible: true,
            show_scoreboard: false,
            show_wireframe_map: false,
            touch_buttons: false,
            mp_status: "OFFLINE".to_string(),
            target_screen_norm: None,
            target_offscreen_dir: None,
            target_internal_frac: 1.0,
            target_armor_frac: 1.0,
            mission_beacon_dist_m: None,
            mission_notification: None,
            scene: false,
            lost_features: false,
            is_scripted_mission: false,
        });
        app.update();

        let read_hud = |app: &mut App| -> (String, String, String, Display) {
            let mut feed = String::new();
            let mut mode = String::new();
            let mut reticle = String::new();
            let mut gear_disp = Display::Flex;
            let mut q = app.world_mut().query::<(&HudTextRole, &Text, &Node)>();
            for (r, t, n) in q.iter(app.world()) {
                match *r {
                    HudTextRole::FeedTop => feed = t.0.clone(),
                    HudTextRole::ModeSub => mode = t.0.clone(),
                    HudTextRole::ReticleStatus => reticle = t.0.clone(),
                    HudTextRole::GearGlyph => gear_disp = n.display,
                    _ => {}
                }
            }
            (feed, mode, reticle, gear_disp)
        };

        // Classic 1999 default: invented standing banners, LOCKED text, and extra gear digit hidden.
        let (feed, mode, reticle, gear_disp) = read_hud(&mut app);
        assert_eq!(feed, "");
        assert_eq!(mode, "");
        assert_eq!(reticle, "");
        assert_eq!(gear_disp, Display::None);

        // Retail kill-feed events still appear in Classic 1999 mode!
        let snap = &mut app.world_mut().resource_mut::<HudState>().snapshot;
        snap.feed
            .push("You roasted Night Writer in a burning wreck".to_string());
        fresh_feed(snap);
        app.update();
        assert_eq!(
            read_hud(&mut app).0,
            "You roasted Night Writer in a burning wreck"
        );

        // Retail H3: Hot Potato & Trout carry shout strings stay hidden in Classic 1999 mode.
        {
            let mut hs = app.world_mut().resource_mut::<HudState>();
            hs.snapshot.has_hot_potato = true;
            hs.snapshot.potato_timer = Some((24.5, 60.0));
        }
        app.update();
        assert_eq!(read_hud(&mut app).1, "");

        // Opt-in HUD Helper Overlays restore ModeSub, Hot Potato prompt, LOCKED, and GearGlyph.
        app.world_mut()
            .resource_mut::<HudDisplayOptions>()
            .show_helper_banners = true;
        app.update();
        let (_, mode_on, reticle_on, gear_on) = read_hud(&mut app);
        assert!(mode_on.contains("Leader: Night Writer"));
        assert!(mode_on.contains("RAM SOMEONE!"));
        assert_eq!(reticle_on, "LOCKED");
        assert_eq!(gear_on, Display::Flex);
    }

    /// 0x100888f4, with a fuse of a minute and one of 25 seconds.
    #[test]
    fn wave344_the_fuse_colour_follows_the_room_setting() {
        let green = Color::srgb(0.0, 1.0, 0.0);
        let yellow = Color::srgb(1.0, 1.0, 0.0);
        let red = Color::srgb(1.0, 0.0, 0.0);
        for (secs, full, want) in [
            (30.1, 60.0, green),
            (30.0, 60.0, yellow),
            (15.0, 60.0, red),
            (9.75, 60.0, red),
            (9.25, 60.0, Color::NONE),
            (9.0, 25.0, yellow),
        ] {
            assert_eq!(hot_potato_timer_color(secs, full), want, "{secs} of {full}");
        }
    }

    #[test]
    fn wave186_tabular_scoreboard_columns_parse_and_align() {
        assert_eq!(
            split_tabular_tail("Score  Catches  Saves  Kills  Ping"),
            vec!["Score", "Catches", "Saves", "Kills", "Ping"]
        );
        assert_eq!(
            split_tabular_tail("Laps  Last Lap  Ping"),
            vec!["Laps", "Last Lap", "Ping"]
        );
        assert_eq!(
            split_tabular_tail("   12        3      1      4    18"),
            vec!["12", "3", "1", "4", "18"]
        );
    }

    #[test]
    fn the_limit_stands_under_its_column() {
        let line = |end: usize, columns: usize| format!("{:>end$}{:columns$}", "(5)", "");
        // Trout: catches. Kill Fest: kills. Race: laps.
        assert_eq!(limit_line_stop(&line(57, 5)), Some(578.0));
        assert_eq!(limit_line_stop(&line(48, 4)), Some(512.0));
        assert_eq!(limit_line_stop(&line(48, 3)), Some(544.0));
        assert_eq!(limit_line_stop("Player            Vehicle"), None);
        // A long sum of money reaches into the column before it.
        let sum = format!("{:>51}{:4}", "(1600.00)", "");
        assert!(limit_line_stop(&sum).is_some());
        assert_eq!(tabular_cells(&sum, true), ("", "", vec!["(1600.00)"]));
    }

    #[test]
    fn driving_hud_skips_redundant_writes_when_snapshot_unchanged() {
        #[derive(Resource, Default)]
        struct HudDirtyCounts {
            nodes: usize,
            texts: usize,
            text_colors: usize,
            bg_colors: usize,
            border_colors: usize,
            image_nodes: usize,
            visibilities: usize,
        }

        fn count_dirty_hud_components(
            mut counts: ResMut<HudDirtyCounts>,
            nodes: Query<(), Changed<Node>>,
            texts: Query<(), Changed<Text>>,
            text_colors: Query<(), Changed<TextColor>>,
            bg_colors: Query<(), Changed<BackgroundColor>>,
            border_colors: Query<(), Changed<BorderColor>>,
            (image_nodes, visibilities): (
                Query<(), Changed<ImageNode>>,
                Query<(), Changed<Visibility>>,
            ),
        ) {
            counts.nodes = nodes.iter().count();
            counts.texts = texts.iter().count();
            counts.text_colors = text_colors.iter().count();
            counts.bg_colors = bg_colors.iter().count();
            counts.border_colors = border_colors.iter().count();
            counts.image_nodes = image_nodes.iter().count();
            counts.visibilities = visibilities.iter().count();
        }

        let mut app = App::new();
        app.insert_resource(Time::<()>::default());
        app.add_plugins(DrivingHudPlugin);
        app.init_resource::<HudDirtyCounts>();
        app.add_systems(
            PostUpdate,
            count_dirty_hud_components
                .after(update_driving_hud_panels_and_bars)
                .after(update_driving_hud_images_and_radar)
                .after(sync_retail_bitmap_hud_system)
                .after(sync_lens_flare_ghosts_system)
                .after(sync_cockpit_duplicate_visibility)
                .after(sync_shield_hud_icons_system)
                .after(sync_mirror_hud),
        );

        let mut snap = test_hud_snapshot();
        snap.speed_mph = 72.0;
        snap.rpm = 5400.0;
        snap.armor_frac = 0.8;
        snap.internal_frac = 0.9;
        snap.max_armor = 100.0;
        snap.max_internal = 80.0;
        snap.equipped_shields = vec![(0, 0.5)];
        snap.weapons.push(i82_sim::weapons::WeaponSlot {
            barrel: None,
            pivot: [0.0; 3],
            shots: 0,
            id: "glmg".to_string(),
            display_name: "Light MG".to_string(),
            mount: "Front".to_string(),
            turreted: false,
            yaw_rate: 1.0,
            pitch_rate: 1.0,
            turret_yaw: 0.0,
            turret_pitch: 0.0,
            class: WeaponClass::Slug,
            ammo: 120,
            max_ammo: 200,
            bullet_velocity: 400.0,
            max_range: 300.0,
            fire_rate: 10.0,
            damage: 50.0,
            deviation: 0.01,
            cooldown: 0.0,
            recharge_accum: 0.0,
            firing_sound: "wlmgun.wav".to_string(),
        });
        snap.weapons.push(i82_sim::weapons::WeaponSlot {
            barrel: None,
            pivot: [0.0; 3],
            shots: 0,
            id: "dmines".to_string(),
            display_name: "Mines".to_string(),
            mount: "Rear".to_string(),
            turreted: false,
            yaw_rate: 0.0,
            pitch_rate: 0.0,
            turret_yaw: 0.0,
            turret_pitch: 0.0,
            class: WeaponClass::DropperMine,
            ammo: 4,
            max_ammo: 5,
            bullet_velocity: 0.0,
            max_range: 0.0,
            fire_rate: 1.0,
            damage: 200.0,
            deviation: 0.0,
            cooldown: 0.0,
            recharge_accum: 0.0,
            firing_sound: "wmine.wav".to_string(),
        });
        snap.radar_blips.push(i82_sim::RadarBlip {
            vehicle_id: 2,
            rel_x: 0.35,
            rel_z: -0.25,
            on_scope: true,
            map_uv: Some([0.4, 0.6]),
            kind: RadarBlipKind::Enemy,
            cargo: None,
            flagged: false,
            team: 2,
            occupied: true,
            targeted: true,
        });
        snap.feed.push("You tagged Groove Champion".to_string());
        fresh_feed(&mut snap);

        app.insert_resource(HudState {
            snapshot: snap,
            cam_mode: CameraMode::Chase,
            look_yaw_offset: 0.0,
            fog_1999: true,
            muted: false,
            visible: true,
            show_scoreboard: false,
            show_wireframe_map: false,
            touch_buttons: false,
            mp_status: "OFFLINE".to_string(),
            target_screen_norm: Some([0.5, 0.4]),
            target_offscreen_dir: None,
            target_internal_frac: 0.75,
            target_armor_frac: 0.5,
            mission_beacon_dist_m: None,
            mission_notification: None,
            scene: false,
            lost_features: false,
            is_scripted_mission: false,
        });

        // First run spawns and populates the HUD.
        app.update();
        let initial = app.world().resource::<HudDirtyCounts>();
        assert!(initial.nodes > 0 && initial.texts > 0);

        // Second run with an unchanged snapshot must not dirty any HUD component.
        app.update();
        let steady = app.world().resource::<HudDirtyCounts>();
        assert_eq!(steady.nodes, 0, "steady HUD frame dirtied Node components");
        assert_eq!(steady.texts, 0, "steady HUD frame dirtied Text components");
        assert_eq!(
            steady.text_colors, 0,
            "steady HUD frame dirtied TextColor components"
        );
        assert_eq!(
            steady.bg_colors, 0,
            "steady HUD frame dirtied BackgroundColor components"
        );
        assert_eq!(
            steady.border_colors, 0,
            "steady HUD frame dirtied BorderColor components"
        );
        assert_eq!(
            steady.image_nodes, 0,
            "steady HUD frame dirtied ImageNode components"
        );
        assert_eq!(
            steady.visibilities, 0,
            "steady HUD frame dirtied Visibility components"
        );

        // Sub-pixel float noise on continuous bars must stay quantised with zero Node churn.
        {
            let mut hs = app.world_mut().resource_mut::<HudState>();
            hs.snapshot.speed_mph += 0.001;
            hs.snapshot.rpm += 0.05;
            hs.snapshot.armor_frac -= 1e-4;
        }
        app.update();
        assert_eq!(
            app.world().resource::<HudDirtyCounts>().nodes,
            0,
            "sub-pixel float noise should be absorbed by bar quantisation"
        );

        // Meaningful changes to speed, armour, and feed must update their Node/Text components.
        {
            let mut hs = app.world_mut().resource_mut::<HudState>();
            hs.snapshot.speed_mph = 96.0;
            hs.snapshot.armor_frac = 0.5;
            hs.snapshot
                .feed
                .push("You wrecked Groove Champion".to_string());
            fresh_feed(&mut hs.snapshot);
        }
        app.update();
        let updated = app.world().resource::<HudDirtyCounts>();
        assert!(
            updated.nodes > 0,
            "speed/armour update must dirty bar Nodes"
        );
        assert!(updated.texts > 0, "feed update must dirty FeedTop Text");

        let mut speed_w = None;
        let mut armor_w = None;
        let mut bar_q = app.world_mut().query::<(&HudBarRole, &Node)>();
        for (role, node) in bar_q.iter(app.world()) {
            match *role {
                HudBarRole::SpeedArcClip => speed_w = Some(node.width),
                HudBarRole::ArmorCondFill => armor_w = Some(node.width),
                _ => {}
            }
        }
        assert_eq!(speed_w, Some(Val::Percent(80.0)));
        assert_eq!(armor_w, Some(Val::Percent(25.0)));

        let mut feed_top = None;
        let mut text_q = app.world_mut().query::<(&HudTextRole, &Text)>();
        for (role, text) in text_q.iter(app.world()) {
            if matches!(*role, HudTextRole::FeedTop) {
                feed_top = Some(text.0.clone());
            }
        }
        assert_eq!(feed_top.as_deref(), Some("You wrecked Groove Champion"));

        // Following unchanged frame settles back to zero dirty writes.
        app.update();
        let resettled = app.world().resource::<HudDirtyCounts>();
        assert_eq!(resettled.nodes, 0);
        assert_eq!(resettled.texts, 0);
    }
}
