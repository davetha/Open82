//! Smoke, glow and paint left behind by shots. The original makes each trail from single
//! camera-facing puffs (`0x1018eaf0`, one case per kind); only the rocket has a ribbon
//! (`0x101987a0`). All puffs of a kind share one mesh, so a full screen costs few draws.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::ecs::system::SystemParam;
use bevy::image::TextureFormatPixelInfo;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use i82_render::{I82RenderConfig, VehicleShockSkin, headlight};
use i82_sim::weapons::WeaponClass;
use i82_sim::world::WheelThrows;
use std::collections::{HashMap, VecDeque};
use std::f32::consts::{PI, TAU};

use crate::{ActiveSim, FlyCamera, SimVehicleVisual, VfxAssets};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PuffKind {
    /// Type 0x0d, `pfx_flame.tga`.
    Missile,
    /// Type 0x07, `pfx_smk2.tga`.
    Shell,
    /// Types 0x24..0x26, `tfx_chip/havk/mgma.bmp`.
    Chip,
    Havik,
    Magma,
    /// Type 0x1b, `pfxpaint.tga`.
    Paint,
    /// Type 0x17, `a_chaf1.tga`.
    Chaff,
    /// Type 0x06, the white smoke a flare leaves.
    Steam,
    /// Type 0x05, black smoke above a fire.
    Soot,
    /// `pfx_oilfire.tga` (0x10185ea0).
    Fire,
    /// Type 0x1c, the flare itself, drawn where the decoy is.
    Flare,
    /// Type 0x16, `pfx_dust.tga`: gas from a chip karpoon.
    Gas,
    /// Type 0x0e, `pfx_flame.tga`: a L.A.R.S. strike throws these about.
    Blaze,
    /// Type 0x14, `pfx_flame.tga`: from a car a HaVIK dart sticks in.
    Spark,
    /// Type 0x1a, `grdfir01..16.bmp` (0x1019192a): small flames that stick to a burning car.
    CarFlame,
    /// Type 0x27, `pfx_flame.tga`: streaks off a cutter blade.
    Steel,
    /// Type 0x02, `pfx_dust.tga`: where a bullet hits the ground.
    Dust,
    /// Type 0x0b, `pfx_smk2.tga` in grey 128: at the muzzle of a gun or launcher.
    Muzzle,
    /// Type 0x0a, the same in white, for karpoons.
    DartSmoke,
    /// Type 0x0c, `pfx_flame.tga`: short flames at the wheels of a jumping car.
    Jet,
    /// Type 0x18, `pfx_flare.tga`: a burning piece that leaves smoke. The 1999 program describes
    /// it but never makes one, so only Lost Features does.
    Ember,
    /// Type 0x03, `pfx_dust.tga` in grey 128: dark dust behind a wheel.
    DarkDust,
    /// Type 0x04, `pfx_tsmk.tga`: tyre smoke.
    TireSmoke,
    /// Types 0x1d..0x22, `tfx_*.tga`: what a wheel throws up.
    Water,
    DarkDirt,
    LightDirt,
    Snow,
    Spray,
    Grass,
    /// Type 0x23, `pfx_leaf.tga`.
    Leaf,
    /// Type 0x15, `pfx_firx.tga`: what Fire-X sprays over the car.
    Mist,
}

pub const KINDS: usize = 31;
/// Metres of way per puff of a wheel; the browser gets half as many.
const WHEEL_STEP: f32 = if cfg!(target_arch = "wasm32") {
    3.0
} else {
    1.5
};
/// 0x10083f98
const JET_SECONDS: f32 = 0.5;
/// How long a cutter's spark glows, and how much of its way the streak covers, in seconds.
const STEEL_LIFE: f32 = 0.6;
const STEEL_STREAK: f32 = 0.07;
/// 0x1018d552: sixteen pictures, sixteen a second, side by side in one texture.
pub const CAR_FLAME_FRAMES: usize = 16;
const CAR_FLAME_RATE: f32 = 16.0;
/// 0x10186c60: how long Fire-X sprays, and how many puffs a second.
const MIST_SECONDS: f32 = 0.5;
const MIST_RATE: f32 = 100.0;
/// Mesh slot of the rocket ribbon, after one slot per puff kind.
const RIBBON: usize = KINDS;
/// Mesh slot of every puff on the shared sheet.
pub const SHARED: usize = KINDS + 1;
pub const SLOTS: usize = KINDS + 2;
/// Marks trail entries that belong to a flare's slot instead of a projectile.
const FLARE_ID: u64 = 1 << 63;
const MAX_PUFFS: usize = 6000;
/// A chip karpoon gasses for this long (0x10233414).
const GAS_SECONDS: f32 = 8.0;
/// Inside it clears as soon as the driver has been driven out or stayed (0x101a3870).
const HAZE_SECONDS: f32 = 2.5;
/// A burning car smokes 40 times a second; each puff grows to six metres.
const SMOKE_SHARE: f32 = if cfg!(target_arch = "wasm32") {
    0.3
} else {
    1.0
};
/// Fire and its smoke are metres wide, so a browser gets fewer.
const MAX_FIRE: usize = if cfg!(target_arch = "wasm32") {
    300
} else {
    1200
};
/// 0x10198a68..0x10198c5b.
const RIBBON_SECONDS: f32 = 1.0;
const RIBBON_V: f32 = 0.125;
const RIBBON_U_PER_METRE: f32 = 0.2;
const RIBBON_STEP: f32 = 0.5;

fn trail_of(class: WeaponClass) -> Option<(PuffKind, f32)> {
    Some(match class {
        WeaponClass::IrMissile | WeaponClass::RadarMissile | WeaponClass::BouncingMissile => {
            (PuffKind::Missile, 0.5)
        }
        WeaponClass::Mortar => (PuffKind::Shell, 1.0),
        // 0x1019edd8
        WeaponClass::Cannon => (PuffKind::Shell, 1.5),
        WeaponClass::KarpoonChip => (PuffKind::Chip, 0.5),
        WeaponClass::KarpoonHavik => (PuffKind::Havik, 0.5),
        WeaponClass::KarpoonMagma => (PuffKind::Magma, 0.5),
        _ => return None,
    })
}

#[derive(Clone, Debug)]
struct Puff {
    kind: PuffKind,
    pos: Vec3,
    vel: Vec3,
    accel: Vec3,
    age: f32,
    life: f32,
    turn: f32,
    spin: f32,
    smoked: bool,
    /// The car this flame sticks to, and where on it.
    stuck: Option<(u32, Vec3)>,
    width: f32,
    /// Speed of the car a spark came from, which the streak does not point along.
    drift: Vec3,
    /// Smoke with a grey of its own.
    shade: Option<f32>,
    /// Which quarter of all particles it belongs to, see `in_reach`.
    class: u8,
}

impl Puff {
    fn new(kind: PuffKind, pos: Vec3, vel: Vec3, rng: &mut u32) -> Self {
        let r = unit(rng);
        let life = match kind {
            PuffKind::Missile => 0.85 + 0.3 * r,
            PuffKind::Shell => 2.0 + 2.0 * r,
            PuffKind::Chip | PuffKind::Havik | PuffKind::Magma => 1.0 + 2.0 * r,
            PuffKind::Paint => 3.0 + 4.0 * r,
            PuffKind::Chaff | PuffKind::Flare => 5.0,
            PuffKind::Steam | PuffKind::Mist => 1.0 + r,
            PuffKind::Soot => 5.0 + 2.0 * r,
            PuffKind::Gas => 2.5 + r,
            PuffKind::Fire | PuffKind::Blaze => 1.5 + r,
            PuffKind::Spark => 3.0,
            PuffKind::CarFlame => 0.5 + 0.5 * r,
            PuffKind::Steel => STEEL_LIFE,
            PuffKind::Dust | PuffKind::DarkDust => 1.0 + 4.0 * r,
            PuffKind::TireSmoke => 2.5 + r,
            PuffKind::Leaf => (4.0 * r).max(0.05),
            // `ShotPuffs::wheel` sets it by speed.
            _ if kind.is_roost() => 1.0,
            PuffKind::Muzzle | PuffKind::DartSmoke => 1.0,
            PuffKind::Jet => 0.15 + 0.3 * r,
            _ => 1.0 + 2.0 * r,
        };
        let (vel, accel) = match kind {
            PuffKind::Paint => {
                let vel = vel + Vec3::Y * (4.0 / life);
                (vel, -vel / life)
            }
            PuffKind::Chaff => (vel, -vel / 5.0 - Vec3::Y * 0.5),
            PuffKind::Gas => (vel, (-vel / 3.0).with_y(-1.0)),
            PuffKind::Mist => (vel, (vel * (-2.0 / 3.0)).with_y(-1.0)),
            PuffKind::Blaze => (vel, -vel / life),
            PuffKind::Steel => (vel, Vec3::Y * -9.81),
            PuffKind::Spark | PuffKind::Ember => (vel, Vec3::Y * -19.6),
            PuffKind::Soot => (vel, Vec3::Y * -0.1),
            PuffKind::Dust => (Vec3::Y * (0.65 / life), Vec3::ZERO),
            PuffKind::Leaf => (vel, vel * -0.5),
            _ => (vel, Vec3::ZERO),
        };
        let spins = !matches!(
            kind,
            PuffKind::Missile
                | PuffKind::Flare
                | PuffKind::Spark
                | PuffKind::CarFlame
                | PuffKind::Steel
                | PuffKind::Ember
        );
        Self {
            kind,
            pos,
            vel,
            accel,
            age: 0.0,
            life,
            turn: if spins { unit(rng) * TAU } else { 0.0 },
            spin: if spins { unit(rng) * 4.0 - 2.0 } else { 0.0 },
            smoked: false,
            stuck: None,
            width: if kind == PuffKind::Dust { 2.6 } else { 0.0 },
            drift: Vec3::ZERO,
            shade: None,
            class: 0,
        }
    }

    fn step(&mut self, dt: f32) -> bool {
        self.age += dt;
        // 0x10194b78
        self.pos += (self.vel + self.drift) * dt + self.accel * (0.5 * dt * dt);
        self.vel += self.accel * dt;
        if self.kind == PuffKind::Leaf {
            self.vel.y = self.vel.y.max(-0.5);
            if self.turn.abs() > 0.785 {
                self.turn = self.turn.clamp(-0.785, 0.785);
                self.spin = -self.spin;
            }
        }
        let slowing = matches!(
            self.kind,
            PuffKind::Steam
                | PuffKind::Soot
                | PuffKind::Fire
                | PuffKind::Dust
                | PuffKind::Muzzle
                | PuffKind::DartSmoke
                | PuffKind::DarkDust
                | PuffKind::TireSmoke
                | PuffKind::Leaf
        ) || self.kind.is_roost();
        let left = if slowing {
            (1.0 - self.age / self.life).max(0.0)
        } else {
            1.0
        };
        self.turn += self.spin * left * dt;
        self.age < self.life
    }

    /// Full width in metres.
    fn size(&self) -> f32 {
        let k = self.age / self.life;
        match self.kind {
            PuffKind::Missile | PuffKind::Jet => 0.4 + 1.2 * k,
            PuffKind::Shell => 1.25 + 0.75 * k,
            PuffKind::Chip | PuffKind::Havik | PuffKind::Magma => 1.5 * (k * 0.5 * PI).sin(),
            PuffKind::Mist => 1.2 + 0.8 * k,
            PuffKind::Paint => 0.5 + 7.5 * (k - 0.5 * k * k),
            PuffKind::Chaff => 0.5 + 1.1 * k,
            PuffKind::Steam => 2.5 + 1.5 * k,
            PuffKind::Soot => 2.0 + 4.0 * k,
            PuffKind::Fire => 1.2 + 1.2 * k,
            PuffKind::Flare => 2.0,
            PuffKind::Gas => 0.2 + 4.3 * k,
            PuffKind::Blaze => 10.0,
            PuffKind::Spark => 0.2,
            PuffKind::Steel => 0.06,
            PuffKind::Dust | PuffKind::DarkDust | PuffKind::TireSmoke => {
                0.2 + self.width * (k - 0.5 * k * k)
            }
            PuffKind::Leaf => 0.4,
            PuffKind::Muzzle | PuffKind::DartSmoke => 0.4 + 0.6 * k,
            PuffKind::Ember => 2.0,
            // 0x101813df
            PuffKind::CarFlame => self.width * k,
            // 0x1018d43f, 0x10195897
            _ => self.width * (k * 0.5 * PI).sin(),
        }
    }

    /// 0x101958ce: fade in over the first part, then fade with the remaining life.
    fn alpha(&self) -> f32 {
        let (fade_in, fade_out) = match self.kind {
            PuffKind::Chip | PuffKind::Havik | PuffKind::Magma => (0.2, 0.2),
            PuffKind::Paint => (0.0, 1.0),
            PuffKind::Chaff => (0.0, 0.25),
            PuffKind::Steam | PuffKind::Shell | PuffKind::CarFlame | PuffKind::Mist => (0.5, 0.5),
            PuffKind::Missile
            | PuffKind::Soot
            | PuffKind::Fire
            | PuffKind::Blaze
            | PuffKind::Jet => (0.2, 0.8),
            PuffKind::Spark => return 1.0,
            PuffKind::Flare | PuffKind::Ember => (0.2, 0.3),
            PuffKind::Steel => (0.0, 0.3),
            PuffKind::Gas | PuffKind::Dust | PuffKind::DarkDust | PuffKind::TireSmoke => (0.0, 1.0),
            PuffKind::Leaf => (0.0, 0.1),
            _ if self.kind.is_roost() => (0.2, 0.5),
            _ => (0.0, 0.5),
        };
        let k = self.age / self.life;
        if k < fade_in {
            k / fade_in
        } else {
            ((1.0 - k) / fade_out).clamp(0.0, 1.0)
        }
    }
}

impl PuffKind {
    /// Smoke, dust and the like take the light of the place; flames do not (flag 0x18000).
    fn takes_light(self) -> bool {
        use PuffKind::*;
        !matches!(
            self,
            Missile
                | Chip
                | Havik
                | Magma
                | Fire
                | Flare
                | Blaze
                | Spark
                | CarFlame
                | Steel
                | Jet
                | Ember
        )
    }

    /// Carried by the wind (0x10195111).
    fn drifts(self) -> bool {
        use PuffKind::*;
        matches!(
            self,
            Soot | Steam | Shell | Jet | Fire | Ember | Dust | DarkDust | TireSmoke
        )
    }

    /// Thrown up by a wheel and left standing where it was made.
    fn is_roost(self) -> bool {
        use PuffKind::{DarkDirt, Grass, LightDirt, Snow, Spray, Water};
        matches!(self, Water | DarkDirt | LightDirt | Snow | Spray | Grass)
    }
}

/// 0x100cba41: what a wheel throws up, and whether leaves come along.
fn thrown_up(ground: WheelThrows, rain: bool, skids: bool) -> (Option<PuffKind>, bool) {
    let kind = match ground {
        WheelThrows::Nothing => return (None, false),
        WheelThrows::LightDust if !rain => PuffKind::Dust,
        WheelThrows::DarkDust if !rain => PuffKind::DarkDust,
        WheelThrows::TireSmoke if rain => PuffKind::Spray,
        WheelThrows::TireSmoke => return (skids.then_some(PuffKind::TireSmoke), false),
        WheelThrows::LightDust | WheelThrows::LightDirt => PuffKind::LightDirt,
        WheelThrows::DarkDust | WheelThrows::DarkDirt | WheelThrows::Leaves => PuffKind::DarkDirt,
        WheelThrows::Grass => PuffKind::Grass,
        WheelThrows::Snow => PuffKind::Snow,
    };
    (Some(kind), ground == WheelThrows::Leaves)
}

pub(crate) fn unit(rng: &mut u32) -> f32 {
    *rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    ((*rng >> 16) as f32) / 65_536.0
}

/// A random place on a triangle that faces up, sunk a little into the body.
fn upward_spot(faces: &[[Vec3; 3]], at: &Transform, rng: &mut u32) -> Option<Vec3> {
    let down = at.rotation.inverse() * (Vec3::Y * -0.25);
    for attempt in 0..200 {
        let pick = (unit(rng) * faces.len() as f32) as usize;
        let [a, b, c] = *faces.get(pick)?;
        let normal = (b - a).cross(c - a).normalize_or_zero();
        if (at.rotation * normal).y > 0.7 - 0.005 * attempt as f32 {
            let (mut u, mut v) = (unit(rng), unit(rng));
            if u + v > 1.0 {
                (u, v) = (1.0 - u, 1.0 - v);
            }
            return Some(a + (b - a) * u + (c - a) * v + down);
        }
    }
    None
}

/// Same-sized pictures side by side.
pub fn side_by_side(frames: &[Image]) -> Option<Image> {
    let first = frames.first()?;
    let (w, h) = (first.width() as usize, first.height() as usize);
    // Only the full-size picture; the smaller copies behind it are left out.
    let row = w * first.texture_descriptor.format.pixel_size().ok()?;
    let mut data = Vec::with_capacity(row * h * frames.len());
    for y in 0..h {
        for f in frames {
            data.extend_from_slice(f.data.as_ref()?.get(y * row..(y + 1) * row)?);
        }
    }
    let size = bevy::render::render_resource::Extent3d {
        width: (w * frames.len()) as u32,
        height: h as u32,
        depth_or_array_layers: 1,
    };
    let mut sheet = first.clone();
    sheet.texture_descriptor.mip_level_count = 1;
    sheet.texture_descriptor.size = size;
    sheet.data = Some(data);
    Some(sheet)
}

#[derive(Default)]
struct Ribbon {
    points: VecDeque<(Vec3, f32, f32)>,
    live: bool,
}

impl Ribbon {
    fn extend(&mut self, to: Vec3) {
        let u = match self.points.back() {
            Some(&(last, _, _)) if last.distance_squared(to) < RIBBON_STEP * RIBBON_STEP => return,
            Some(&(last, _, u)) => u + last.distance(to) * RIBBON_U_PER_METRE,
            None => 0.0,
        };
        self.points.push_back((to, 0.0, u));
    }

    fn step(&mut self, dt: f32) -> bool {
        for p in &mut self.points {
            p.1 += dt;
        }
        while self.points.front().is_some_and(|p| p.1 >= RIBBON_SECONDS) {
            self.points.pop_front();
        }
        self.live || self.points.len() > 1
    }
}

fn ribbon_alpha(t: f32) -> f32 {
    if t < 0.05 {
        t * 20.0
    } else if t > 0.5 {
        1.0 - (t - 0.5) * 2.0
    } else {
        1.0
    }
}

#[derive(Default)]
pub(crate) struct Batch {
    pos: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    color: Vec<[f32; 4]>,
    index: Vec<u32>,
}

impl Batch {
    /// One empty triangle, because Bevy warns about meshes without any.
    pub(crate) fn empty() -> Self {
        Self {
            pos: vec![[0.0; 3]; 3],
            uv: vec![[0.0; 2]; 3],
            color: vec![[0.0; 4]; 3],
            index: vec![0, 0, 0],
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    pub(crate) fn quad(&mut self, corners: [Vec3; 4], uv: [[f32; 2]; 4], colors: [[f32; 4]; 4]) {
        let base = self.pos.len() as u32;
        self.pos.extend(corners.map(|c| c.to_array()));
        self.uv.extend(uv);
        self.color.extend(colors);
        self.index.extend([0, 1, 2, 0, 2, 3].map(|i: u32| base + i));
    }
}

#[derive(Resource)]
pub struct ShotPuffs {
    puffs: Vec<Puff>,
    made: u8,
    ribbons: HashMap<u64, Ribbon>,
    /// Where each shot last dropped a puff.
    last: HashMap<u64, Vec3>,
    burst_chaff: HashMap<usize, f32>,
    /// Time left over from the last flame, per burning car.
    burning: HashMap<u32, f32>,
    /// The same for the smoke where flame throwers hit.
    scorch: f32,
    /// Cars with a fresh chip karpoon in them, and for how long.
    gas: Vec<(u32, f32)>,
    /// Cars whose jump jets burn, for how long, and where each wheel last dropped a flame.
    jets: Vec<(u32, f32, [Vec3; 4])>,
    /// Cars that spray Fire-X, and for how long.
    mists: Vec<(u32, f32)>,
    wind: Vec3,
    /// Where each wheel last threw something up, and time left over from a damaged car's smoke.
    wheels: HashMap<u32, [Option<Vec3>; 4]>,
    hurt: HashMap<u32, f32>,
    /// Time left over from the smoke where lasers hit.
    seared: f32,
    /// The player on foot is getting up from a fall.
    landing: bool,
    rng: u32,
    arena: Option<Entity>,
    slots: Vec<(Handle<Mesh>, Entity)>,
}

impl Default for ShotPuffs {
    fn default() -> Self {
        Self {
            made: 0,
            puffs: Vec::new(),
            ribbons: HashMap::new(),
            last: HashMap::new(),
            burst_chaff: HashMap::new(),
            burning: HashMap::new(),
            scorch: 0.0,
            gas: Vec::new(),
            jets: Vec::new(),
            mists: Vec::new(),
            wind: Vec3::ZERO,
            wheels: HashMap::new(),
            hurt: HashMap::new(),
            seared: 0.0,
            landing: false,
            rng: 0x1982_0d07,
            arena: None,
            slots: Vec::new(),
        }
    }
}

/// Colour of a mesh slot's material.
pub fn tint(slot: usize) -> Color {
    if slot == PuffKind::Flare as usize {
        Color::srgb_u8(200, 166, 128)
    } else if slot == PuffKind::Gas as usize {
        Color::srgb_u8(230, 255, 230)
    } else {
        Color::WHITE
    }
}

/// Where each kind's picture lies on the shared sheet: left, top, width and height.
pub type PuffRects = [Option<[f32; 4]>; KINDS];

/// Columns of the shared sheet.
const SHEET_COLUMNS: u32 = 8;

/// Puts the pictures of all puffs that cover each other on one sheet, so one mesh can draw them
/// far to near: smoke in front of a flame hides it (0x1017a0d5). Kinds without a picture here
/// keep a mesh of their own.
pub fn shared_sheet(pictures: &[Option<&Image>; KINDS]) -> Option<(Image, PuffRects)> {
    let mut rects = [None; KINDS];
    let plain =
        |p: &&Image| p.texture_descriptor.format.pixel_size().ok() == Some(4) && p.data.is_some();
    let used: Vec<(usize, &Image)> = (0..KINDS)
        .filter_map(|k| Some((k, pictures[k].filter(plain)?)))
        .collect();
    let widest = used.iter().map(|(_, p)| p.width().max(p.height())).max()?;
    let cell = widest.next_power_of_two().clamp(32, 256);
    let rows = (used.len() as u32).div_ceil(SHEET_COLUMNS);
    let (w, h) = (SHEET_COLUMNS * cell, rows * cell);
    let mut data = vec![0u8; (w * h * 4) as usize];
    for (at, (kind, picture)) in (0u32..).zip(used) {
        let (left, top) = (at % SHEET_COLUMNS * cell, at / SHEET_COLUMNS * cell);
        let source = picture.data.as_ref()?;
        let (pw, ph) = (picture.width() as usize, picture.height() as usize);
        for y in 0..cell {
            for x in 0..cell {
                let u = (x as f32 + 0.5) / cell as f32 * pw as f32 - 0.5;
                let v = (y as f32 + 0.5) / cell as f32 * ph as f32 - 0.5;
                let to = (((top + y) * w + left + x) * 4) as usize;
                data[to..to + 4].copy_from_slice(&texel(source, pw, ph, u, v));
            }
        }
        rects[kind] = Some([
            left as f32 / w as f32,
            top as f32 / h as f32,
            cell as f32 / w as f32,
            cell as f32 / h as f32,
        ]);
    }
    Some((
        i82_render::texture::short_mips(w, h, data, SHEET_MIPS),
        rects,
    ))
}

/// Smaller copies of the sheet. More would mix neighbouring pictures.
const SHEET_MIPS: u32 = 3;
/// Share of a picture left out at each edge: half a texel of the smallest copy, where its
/// neighbour would show.
const SHEET_EDGE: f32 = 1.0 / 32.0;

fn texel(data: &[u8], w: usize, h: usize, u: f32, v: f32) -> [u8; 4] {
    let at = |x: f32, y: f32| {
        let x = (x.max(0.0) as usize).min(w - 1);
        let y = (y.max(0.0) as usize).min(h - 1);
        let i = (y * w + x) * 4;
        [data[i], data[i + 1], data[i + 2], data[i + 3]].map(f32::from)
    };
    let (x, y) = (u.floor(), v.floor());
    let (fx, fy) = (u - x, v - y);
    let (a, b) = (at(x, y), at(x + 1.0, y));
    let (c, d) = (at(x, y + 1.0), at(x + 1.0, y + 1.0));
    std::array::from_fn(|i| {
        let top = a[i] + (b[i] - a[i]) * fx;
        let low = c[i] + (d[i] - c[i]) * fx;
        (top + (low - top) * fy).round() as u8
    })
}

/// The original blends in plain 8-bit colours, where the bright, nearly clear edge of the fire
/// picture vanishes. We blend in linear light, which would show it as a hard rim.
pub fn soften_edge(image: &mut Image) {
    use bevy::render::render_resource::TextureFormat::{Rgba8Unorm, Rgba8UnormSrgb};
    if !matches!(image.texture_descriptor.format, Rgba8Unorm | Rgba8UnormSrgb) {
        return;
    }
    for px in image.data.iter_mut().flatten().skip(3).step_by(4) {
        let a = f32::from(*px) / 255.0;
        *px = (a * a * 255.0) as u8;
    }
}

/// One burning puff. It turns into black smoke halfway through its life.
pub fn fire(commands: &mut Commands, pos: Vec3, vel: Vec3) {
    queue(commands, PuffKind::Fire, pos, vel);
}

/// The white puff of a flare's trail, and of the smoke sprayer that was cut (0x101c1dc8).
pub fn steam(commands: &mut Commands, pos: Vec3) {
    queue(commands, PuffKind::Steam, pos, Vec3::ZERO);
}

pub fn soot(commands: &mut Commands, pos: Vec3, vel: Vec3) {
    queue(commands, PuffKind::Soot, pos, vel);
}

/// Smoke at the muzzle (0x101c0e2f). Flames and lasers make none.
pub fn muzzle(commands: &mut Commands, class: WeaponClass, pos: Vec3) {
    let kind = match class {
        WeaponClass::Slug
        | WeaponClass::Cannon
        | WeaponClass::Rocket
        | WeaponClass::IrMissile
        | WeaponClass::RadarMissile
        | WeaponClass::Mortar => PuffKind::Muzzle,
        WeaponClass::KarpoonChip | WeaponClass::KarpoonHavik | WeaponClass::KarpoonMagma => {
            PuffKind::DartSmoke
        }
        _ => return,
    };
    queue(commands, kind, pos, Vec3::ZERO);
}

pub fn spark(commands: &mut Commands, pos: Vec3, vel: Vec3) {
    queue(commands, PuffKind::Spark, pos, vel);
}

pub fn bullet_dust(commands: &mut Commands, pos: Vec3) {
    queue(commands, PuffKind::Dust, pos + Vec3::Y * 0.2, Vec3::ZERO);
}

/// 0x101d0a12..0x101d0d2a: a crash strikes one spark per 200 points of damage and one more.
/// They fly along the touching faces and keep `drift`, what is left of the cars' speed.
pub fn crash_sparks(commands: &mut Commands, pos: Vec3, normal: Vec3, drift: Vec3, damage: f32) {
    let count = (damage * 0.005).round().min(40.0) as usize;
    let side = normal.cross(Vec3::Y);
    commands.queue(move |world: &mut World| {
        let Some(mut puffs) = world.get_resource_mut::<ShotPuffs>() else {
            return;
        };
        for _ in 0..=count {
            let along = unit(&mut puffs.rng) * 10.0 - 5.0;
            let up = unit(&mut puffs.rng) * 6.0;
            let back = unit(&mut puffs.rng) * 0.1;
            puffs.add(
                PuffKind::Steel,
                pos,
                side * along + Vec3::Y * up - drift * back,
            );
            if let Some(spark) = puffs.puffs.last_mut() {
                spark.drift = drift;
            }
        }
    });
}

/// Lost Feature: burning pieces out of a large explosion. Number and speed are ours.
pub fn embers(commands: &mut Commands, pos: Vec3) {
    let count = if cfg!(target_arch = "wasm32") { 4 } else { 7 };
    commands.queue(move |world: &mut World| {
        let Some(mut puffs) = world.get_resource_mut::<ShotPuffs>() else {
            return;
        };
        for _ in 0..count {
            let way = unit(&mut puffs.rng) * TAU;
            let out = 4.0 + unit(&mut puffs.rng) * 6.0;
            let up = 12.0 + unit(&mut puffs.rng) * 8.0;
            let vel = Vec3::new(way.cos() * out, up, way.sin() * out);
            puffs.add(PuffKind::Ember, pos, vel);
        }
    });
}

/// The SuCCLeR of this car fired.
pub fn jump_jets(commands: &mut Commands, car: u32) {
    commands.queue(move |world: &mut World| {
        if let Some(mut puffs) = world.get_resource_mut::<ShotPuffs>() {
            puffs.jets.retain(|(id, ..)| *id != car);
            puffs.jets.push((car, 0.0, [Vec3::INFINITY; 4]));
        }
    });
}

/// The Fire-X of this car went off.
pub fn fire_x(commands: &mut Commands, car: u32) {
    commands.queue(move |world: &mut World| {
        if let Some(mut puffs) = world.get_resource_mut::<ShotPuffs>() {
            puffs.mists.retain(|(id, _)| *id != car);
            puffs.mists.push((car, 0.0));
        }
    });
}

/// A chip karpoon hit this car.
pub fn chip_gas(commands: &mut Commands, vehicle_id: u32) {
    commands.queue(move |world: &mut World| {
        if let Some(mut puffs) = world.get_resource_mut::<ShotPuffs>() {
            puffs.gas.push((vehicle_id, 0.0));
        }
    });
}

fn queue(commands: &mut Commands, kind: PuffKind, pos: Vec3, vel: Vec3) {
    commands.queue(move |world: &mut World| {
        if let Some(mut puffs) = world.get_resource_mut::<ShotPuffs>() {
            puffs.add(kind, pos, vel);
        }
    });
}

/// 0x10195fb9..0x10196098: three of four particles only show at some distance from the eye, so
/// one does not look through a wall of them.
fn in_reach(p: &Puff, depth: f32, detail: f32) -> bool {
    use PuffKind::*;
    if matches!(
        p.kind,
        Chaff | Flare | Blaze | CarFlame | Muzzle | DartSmoke | Ember
    ) {
        return true;
    }
    let (near, far) = match p.class {
        0 => return true,
        1 => (6.0, 90.0),
        2 => (8.0, 130.0),
        _ => (4.0, 50.0),
    };
    (near..=far * (0.5 + 0.5 * detail)).contains(&depth)
}

impl ShotPuffs {
    pub(crate) fn add(&mut self, kind: PuffKind, pos: Vec3, vel: Vec3) {
        let burning = |k: PuffKind| matches!(k, PuffKind::Fire | PuffKind::Soot);
        // 0x1018e4b6: a full pool gives up its oldest particle for the new one.
        let full =
            burning(kind) && self.puffs.iter().filter(|p| burning(p.kind)).count() >= MAX_FIRE;
        let oldest = if full {
            self.puffs.iter().position(|p| burning(p.kind))
        } else {
            (self.puffs.len() >= MAX_PUFFS).then_some(0)
        };
        if let Some(i) = oldest {
            self.puffs.remove(i);
        }
        let mut puff = Puff::new(kind, pos, vel, &mut self.rng);
        self.made = self.made.wrapping_add(1);
        puff.class = self.made & 3;
        if kind.drifts() {
            puff.drift = self.wind;
        }
        self.puffs.push(puff);
    }

    /// One puff every `step` metres, however far the shot went since the last frame.
    fn lay(&mut self, id: u64, kind: PuffKind, step: f32, to: Vec3) {
        let mut at = *self.last.entry(id).or_insert(to);
        let way = to - at;
        let count = (way.length() / step) as usize;
        let hop = way.normalize_or_zero() * step;
        for _ in 0..count.min(400) {
            at += hop;
            self.add(kind, at, Vec3::ZERO);
        }
        self.last.insert(id, at);
    }

    fn feed(&mut self, sim: &i82_sim::SimSession) {
        for p in &sim.projectiles {
            if p.class == WeaponClass::DropperPaint {
                if self.last.insert(p.id, p.position).is_none() {
                    self.add(PuffKind::Paint, p.position, p.velocity);
                    // The same cloud the cars get painted by, one step on already.
                    if let Some(puff) = self.puffs.last_mut()
                        && p.remaining_life < p.max_speed
                    {
                        puff.life = p.max_speed;
                        puff.age = p.max_speed - p.remaining_life;
                        puff.vel = p.velocity;
                        puff.accel = -p.velocity / p.remaining_life.max(0.01);
                    }
                }
            } else if p.class == WeaponClass::Rocket {
                self.ribbons.entry(p.id).or_default().extend(p.position);
            } else if let Some((kind, step)) = trail_of(p.class) {
                self.lay(p.id, kind, step, p.position);
            }
        }
        let alive = |id: &u64| sim.projectiles.iter().any(|p| p.id == *id);
        self.last.retain(|id, _| {
            alive(id) || (id & FLARE_ID != 0 && sim.decoys.iter().any(|d| d.is_flare))
        });
        for (id, r) in &mut self.ribbons {
            r.live = alive(id);
        }
        // 0x10191ffb: a glow two metres wide, with white smoke about every metre.
        self.puffs.retain(|p| p.kind != PuffKind::Flare);
        for (slot, d) in sim.decoys.iter().enumerate().filter(|(_, d)| d.is_flare) {
            let id = FLARE_ID | slot as u64;
            if self
                .last
                .get(&id)
                .is_some_and(|at| at.distance_squared(d.position) > 30.0 * 30.0)
            {
                self.last.remove(&id);
            }
            self.lay(id, PuffKind::Steam, 1.0, d.position);
            self.add(PuffKind::Flare, d.position, Vec3::ZERO);
            if let Some(glow) = self.puffs.last_mut() {
                // The glow is made anew every frame, so only its place in the fade matters.
                glow.age = glow.life * (1.0 - d.ttl / d.life);
            }
        }
        // 0x101a2370: the canister bursts once, when it starts to fall.
        for (slot, d) in sim.decoys.iter().enumerate().filter(|(_, d)| !d.is_flare) {
            let fresh = self.burst_chaff.get(&slot).is_none_or(|ttl| d.ttl > *ttl);
            if d.velocity.y >= 0.0 || !fresh {
                continue;
            }
            self.burst_chaff.insert(slot, d.ttl);
            for _ in 0..59 {
                let (way, speed) = (unit(&mut self.rng) * TAU, unit(&mut self.rng) * 2.1);
                let up = unit(&mut self.rng);
                let vel = Vec3::new(way.cos() * speed, up, way.sin() * speed);
                self.add(PuffKind::Chaff, d.position, vel);
            }
        }
        self.burst_chaff.retain(|slot, ttl| {
            let same = sim
                .decoys
                .get(*slot)
                .filter(|d| !d.is_flare && d.ttl <= *ttl);
            same.inspect(|d| *ttl = d.ttl).is_some()
        });
    }

    /// 0x101a3350: 150 puffs a second off the car's roof, no more than 30 per picture.
    fn vent(&mut self, sim: &i82_sim::SimSession, dt: f32) {
        let mut gas = std::mem::take(&mut self.gas);
        gas.retain_mut(|(id, age)| {
            let on = |v: &&i82_sim::vehicle::VehicleState| v.id == *id && v.is_active();
            let Some(car) = sim.vehicles.iter().find(on) else {
                return false;
            };
            let (right, up, fwd) = (
                car.rotation * Vec3::X,
                car.rotation * Vec3::Y,
                car.rotation * Vec3::Z,
            );
            let at = car.position + up * 0.4 + Vec3::Y * 0.8;
            let due = ((*age + dt) * 150.0) as u32 - (*age * 150.0) as u32;
            for _ in 0..due.min(30) {
                let vel = car.velocity
                    + right * (unit(&mut self.rng) * 8.0 - 4.0)
                    + fwd * (unit(&mut self.rng) * 3.6 - 1.8)
                    + up * (unit(&mut self.rng) * 2.0);
                self.add(PuffKind::Gas, at, vel);
            }
            *age += dt;
            *age < GAS_SECONDS
        });
        self.gas = gas;
    }

    /// 0x101870b1: Fire-X sprays from above the roof while the car drives on.
    fn spray_mist(&mut self, sim: &i82_sim::SimSession, dt: f32) {
        let mut mists = std::mem::take(&mut self.mists);
        mists.retain_mut(|(id, age)| {
            let Some(car) = sim.vehicles.iter().find(|v| v.id == *id) else {
                return false;
            };
            let at = car.position + car.rotation * (Vec3::Y * 0.4) + Vec3::Y * 0.8;
            let until = (*age + dt).min(MIST_SECONDS);
            let due = (until * MIST_RATE) as u32 - (*age * MIST_RATE) as u32;
            for _ in 0..due {
                let way = Vec3::new(
                    unit(&mut self.rng) * 4.0 - 2.0,
                    unit(&mut self.rng),
                    unit(&mut self.rng) * 8.0 - 4.0,
                );
                self.add(PuffKind::Mist, at, car.velocity + car.rotation * way);
            }
            *age += dt;
            *age < MIST_SECONDS
        });
        self.mists = mists;
    }

    /// 0x10083fd7: a flame every 0.2 m of each wheel's way.
    fn jet(&mut self, sim: &i82_sim::SimSession, dt: f32) {
        let mut jets = std::mem::take(&mut self.jets);
        jets.retain_mut(|(id, age, last)| {
            let Some(car) = sim.vehicles.iter().find(|v| v.id == *id) else {
                return false;
            };
            for (from, offset) in last.iter_mut().zip(car.spec.wheel_offsets) {
                let to = car.position + car.rotation * offset;
                if !from.is_finite() {
                    *from = to;
                }
                let steps = ((from.distance(to) / 0.2) as u32).min(30);
                for k in 1..=steps {
                    let at = from.lerp(to, k as f32 / steps as f32);
                    self.add(PuffKind::Jet, at, Vec3::ZERO);
                }
                if steps > 0 {
                    *from = to;
                }
            }
            *age += dt;
            *age < JET_SECONDS
        });
        self.jets = jets;
    }

    /// 0x100cb6c7..0x100cbd1e: each wheel throws something up every metre and a half.
    fn roll(&mut self, sim: &i82_sim::SimSession, eye: Vec3) {
        let detail = sim.world.particle_detail;
        if detail <= 0.01 {
            self.wheels.clear();
            return;
        }
        let reach = 100.0 * detail + 50.0;
        let rain = sim.world.rain_effects();
        let mut wheels = std::mem::take(&mut self.wheels);
        wheels.retain(|id, _| sim.vehicles.iter().any(|v| v.id == *id));
        for car in &sim.vehicles {
            let last = wheels.entry(car.id).or_default();
            let rolls = !car.mission_hidden
                && !car.destroyed
                && car.grounded
                && car.spec.locomotion == i82_sim::vehicle::ChassisLocomotion::Wheeled
                && car.position.distance(eye) < reach + 50.0;
            for i in 0..4 {
                let single = crate::rides_on_one_track(car);
                // Either wheel of the motorcycle's borrowed axle will do.
                let pair = i..(i + 1 + usize::from(single)).min(4);
                let wheel = (pair.clone().find(|&w| crate::marks_ground(car, w)))
                    .or_else(|| pair.clone().find(|&w| car.prev_wheel_comp[w] > 0.0))
                    .unwrap_or(i);
                let skids = car.wheel_slides(wheel);
                // 0x10067e8f: only the speed along the car counts.
                let speed = car.velocity.dot(car.forward()).abs();
                let speed = if skids { speed.max(13.0) } else { speed };
                let free = car.prev_wheel_comp[wheel] <= 0.0;
                if !rolls || (single && i % 2 == 1) || speed <= 6.0 || free {
                    last[i] = None;
                    continue;
                }
                let mut hub = car.spec.wheel_offsets[wheel].with_y(car.wheel_travel[wheel]);
                if single {
                    hub.x = 0.0;
                }
                let hub = car.position + car.rotation * hub;
                let wet = car.in_water && hub.y - 0.5 < sim.world.water_level;
                let step = if wet { WHEEL_STEP / 3.0 } else { WHEEL_STEP };
                let from = *last[i].get_or_insert(hub);
                // A jump in the net position must not draw a line.
                if from.distance_squared(hub) > 400.0 {
                    last[i] = Some(hub);
                    continue;
                }
                let way = (hub - from).with_y(0.0);
                let count = (way.length() / step) as usize;
                if count == 0 {
                    continue;
                }
                let ground = sim.world.sample_ground(hub);
                let (kind, leaves) = if wet {
                    (Some(PuffKind::Water), false)
                } else {
                    thrown_up(ground.throws, rain, skids)
                };
                let floor = if wet {
                    sim.world.water_level
                } else {
                    ground.height
                };
                let hop = way.normalize_or_zero() * step;
                for n in 1..=count {
                    let jitter = (unit(&mut self.rng) - 0.5) * 0.25 * step;
                    let at = (from + hop * (n as f32 + jitter)).with_y(floor);
                    if at.distance(eye) >= reach {
                        continue;
                    }
                    if let Some(kind) = kind {
                        self.throw_up(kind, at, speed, i >= 2, sim.particle_wind());
                    }
                    if leaves && unit(&mut self.rng) < 0.25 {
                        let up = 0.1 * speed + unit(&mut self.rng);
                        self.add(PuffKind::Leaf, at + Vec3::Y * 0.4, Vec3::Y * up);
                        let (turn, way) = (unit(&mut self.rng), unit(&mut self.rng) < 0.5);
                        let spin = 3.0 + 3.0 * unit(&mut self.rng);
                        let shade = unit(&mut self.rng);
                        if let Some(leaf) = self.puffs.last_mut() {
                            leaf.turn = (turn - 0.5) * 1.57;
                            leaf.spin = if way { spin } else { -spin };
                            leaf.shade = Some(shade);
                        }
                    }
                }
                last[i] = Some(from + hop * count as f32);
            }
        }
        self.wheels = wheels;
    }

    /// 0x10098fbd: dust at the feet when a hard fall ends.
    fn land(&mut self, sim: &i82_sim::SimSession) {
        let walker = &sim.pedestrian;
        let landing = sim.player_control == i82_sim::pedestrian::ControlMode::OnFoot
            && walker.anim_state == i82_sim::pedestrian::PedAnimState::Landing;
        if landing && !self.landing {
            self.throw_up(PuffKind::Dust, walker.position, 1.0, false, Vec3::ZERO);
        }
        self.landing = landing;
    }

    fn throw_up(&mut self, kind: PuffKind, at: Vec3, speed: f32, rear: bool, wind: Vec3) {
        if kind.is_roost() {
            // 0x101923f0..0x10192c5b
            let life = (1.0 - speed / 60.0).max(0.0);
            if life <= 0.0 {
                return;
            }
            let height = if rear { 3.0 } else { 1.0 };
            self.add(kind, at, Vec3::ZERO);
            if let Some(puff) = self.puffs.last_mut() {
                puff.life = life;
                // 0x10192594..0x10192dff
                let (least, full) = match kind {
                    PuffKind::Water => (0.5, 50.0),
                    PuffKind::Spray => (1.0, 25.0),
                    _ => (1.0, 50.0),
                };
                puff.width = height * speed / full + least;
            }
            return;
        }
        // 0x1018f114, 0x1018f333
        self.add(kind, at + Vec3::Y * 0.2, Vec3::ZERO);
        if let Some(puff) = self.puffs.last_mut() {
            puff.width = 0.4 * speed + 0.2;
            puff.vel = Vec3::Y * (0.25 * puff.width / puff.life);
            puff.drift = wind;
        }
    }

    /// 0x10061980 (a car below half its condition) and 0x101b3067 (where a laser hits): a puff
    /// of black smoke every fifth of a second.
    fn smoulder(&mut self, sim: &i82_sim::SimSession, noses: &HashMap<u32, Vec3>, dt: f32) {
        let mut hurt = std::mem::take(&mut self.hurt);
        hurt.retain(|id, _| sim.vehicles.iter().any(|v| v.id == *id));
        for car in &sim.vehicles {
            let gray = car
                .damage_smoke_gray(sim.world.particle_detail)
                .filter(|_| car.threats.fire_timer <= 0.0);
            let Some(gray) = gray else {
                hurt.remove(&car.id);
                continue;
            };
            let due = hurt.entry(car.id).or_insert(0.2);
            *due += dt;
            if *due >= 0.2 {
                *due %= 0.2;
                // 0x10061d6e: midway between the headlights.
                let nose = noses.get(&car.id).copied().unwrap_or(Vec3::new(
                    0.0,
                    0.82,
                    car.spec.half_length * 0.85,
                ));
                let hood = car.position + car.rotation * nose;
                self.add(PuffKind::Soot, hood, Vec3::Y * 2.0);
                if let Some(puff) = self.puffs.last_mut() {
                    puff.shade = Some(Color::srgb_u8(gray, gray, gray).to_linear().red);
                }
            }
        }
        self.hurt = hurt;
        self.seared += dt;
        if self.seared >= 0.2 {
            self.seared %= 0.2;
            for beam in sim.active_laser_beams.iter().filter(|b| b.hit_something) {
                self.add(PuffKind::Soot, beam.end_point, Vec3::Y * 2.0);
            }
        }
    }

    /// 0x100bd3d3: 40 flames a second on whatever part of the body points up (0x10180ec0).
    fn burn_cars(
        &mut self,
        sim: &i82_sim::SimSession,
        bodies: &HashMap<u32, (Transform, &[[Vec3; 3]])>,
        dt: f32,
    ) {
        let on_fire = |v: &&i82_sim::vehicle::VehicleState| {
            !v.destroyed && !v.mission_hidden && v.threats.fire_timer > 0.0
        };
        self.burning
            .retain(|id, _| sim.vehicles.iter().filter(on_fire).any(|v| v.id == *id));
        let detail = sim.world.particle_detail.clamp(0.0, 1.0);
        for car in sim.vehicles.iter().filter(on_fire) {
            let Some((at, faces)) = bodies.get(&car.id) else {
                continue;
            };
            let due = self.burning.entry(car.id).or_insert(0.0);
            *due += dt * 40.0 * (0.25 + 0.75 * detail);
            let count = *due as u32;
            *due -= count as f32;
            for _ in 0..count {
                if let Some(local) = upward_spot(faces, at, &mut self.rng) {
                    self.add(PuffKind::CarFlame, at.transform_point(local), Vec3::ZERO);
                    if let Some(flame) = self.puffs.last_mut() {
                        flame.stuck = Some((car.id, local));
                        flame.width = 0.75 * (0.5 + 0.5 * unit(&mut self.rng));
                    }
                }
            }
        }
        for p in &mut self.puffs {
            if let Some((at, local)) = p
                .stuck
                .and_then(|(id, local)| Some((bodies.get(&id)?.0, local)))
            {
                p.pos = at.transform_point(local) + Vec3::Y * p.width * (p.age / p.life);
            }
        }
        // 0x10185a92: black smoke where a flame thrower's jet ends in something.
        self.scorch += dt * 30.0 * SMOKE_SHARE;
        if self.scorch >= 1.0 {
            self.scorch = self.scorch.fract();
            for hit in sim.flame_hits() {
                self.add(PuffKind::Soot, hit, Vec3::Y * 2.0);
            }
        }
    }

    /// 0x101a1402..0x101a1852: every picture, from the front edge of the blade to the side.
    fn grind(&mut self, sim: &i82_sim::SimSession, dt: f32) {
        for blade in sim.cutting_blades() {
            for _ in 0..=((dt * 60.0) as u32).min(30) {
                let tilt = unit(&mut self.rng) * 0.3;
                let out = (blade.forward + blade.axis * tilt).normalize_or_zero();
                let side = out.cross(blade.axis);
                let edge = blade.position + blade.axis.cross(side) * 0.3;
                let speed = blade.side * (6.0 + 4.0 * unit(&mut self.rng));
                self.add(PuffKind::Steel, edge, side * speed);
                if let Some(spark) = self.puffs.last_mut() {
                    spark.drift = blade.car_velocity * 0.9;
                }
            }
        }
    }

    fn step(&mut self, dt: f32) {
        let mut smoke = Vec::new();
        let mut trail = Vec::new();
        self.puffs.retain_mut(|p| {
            let alive = p.step(dt);
            if p.kind == PuffKind::Ember {
                // 0x101982e0: white smoke every metre of its way, which `width` counts.
                p.width += p.vel.length() * dt;
                if p.width >= 1.0 {
                    p.width = p.width.fract();
                    trail.push(p.pos);
                }
            }
            if !p.smoked && p.age > p.life * 0.5 {
                p.smoked = true;
                match p.kind {
                    PuffKind::Fire | PuffKind::CarFlame => {
                        smoke.push((p.pos, p.kind == PuffKind::CarFlame));
                    }
                    // 0x10198200
                    PuffKind::Missile | PuffKind::Jet => trail.push(p.pos),
                    _ => {}
                }
            }
            alive
        });
        for (pos, car) in smoke {
            if !car || unit(&mut self.rng) < SMOKE_SHARE {
                self.add(PuffKind::Soot, pos, Vec3::Y * 2.0);
            }
        }
        for pos in trail {
            self.add(PuffKind::Steam, pos, Vec3::ZERO);
        }
        self.ribbons.retain(|_, r| r.step(dt));
    }

    /// The list itself stays in order of age, or a full pool would give up the farthest puff.
    fn batches(
        &self,
        eye: Vec3,
        right: Vec3,
        up: Vec3,
        detail: f32,
        rects: &PuffRects,
        light: &dyn Fn(Vec3) -> Vec3,
    ) -> [Batch; SLOTS] {
        let ahead = up.cross(right);
        let mut out: [Batch; SLOTS] = std::array::from_fn(|_| Batch::default());
        let mut seen: Vec<(f32, &Puff)> = self
            .puffs
            .iter()
            .map(|p| (ahead.dot(p.pos - eye), p))
            .filter(|&(depth, p)| in_reach(p, depth, detail))
            .collect();
        seen.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, p) in seen {
            let half = p.size() * 0.5;
            if p.kind == PuffKind::Steel {
                // 0x101961ee: the streak lies along its own way and turns its flat side to us.
                let along = p.vel * STEEL_STREAK;
                let side = along.cross(p.pos - eye).normalize_or(Vec3::Y) * half;
                let (tail, head) = (p.pos - along * 0.5, p.pos + along * 0.5);
                out[p.kind as usize].quad(
                    [tail - side, tail + side, head + side, head - side],
                    [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
                    [[1.0, 1.0, 1.0, p.alpha()]; 4],
                );
                continue;
            }
            let (s, c) = p.turn.sin_cos();
            // 0x1019428d, 0x101813df: a car's flames only gain height.
            let flank = if p.kind == PuffKind::CarFlame {
                0.2
            } else {
                half
            };
            let (x, y) = ((right * c + up * s) * flank, (up * c - right * s) * half);
            // Linear values; the soot is the original's grey 32.
            let shade = p.shade.unwrap_or(match p.kind {
                PuffKind::Shell => 0.74,
                PuffKind::Soot => 0.0144,
                PuffKind::Muzzle | PuffKind::DarkDust => 0.216,
                _ => 1.0,
            });
            let mut color = [shade, shade, shade, p.alpha()];
            if p.kind == PuffKind::Leaf {
                // 0x10194072
                const LEAVES: [[u8; 3]; 4] =
                    [[5, 109, 110], [6, 41, 153], [45, 89, 3], [15, 123, 25]];
                let [b, g, r] = LEAVES[((shade * 4.0) as usize).min(3)];
                let leaf = Color::srgb_u8(r, g, b).to_linear();
                color = [leaf.red, leaf.green, leaf.blue, p.alpha()];
            }
            if p.kind.takes_light() {
                let lit = light(p.pos);
                color = [
                    color[0] * lit.x,
                    color[1] * lit.y,
                    color[2] * lit.z,
                    color[3],
                ];
            }
            let (u0, u1) = if p.kind == PuffKind::CarFlame {
                let wide = 1.0 / CAR_FLAME_FRAMES as f32;
                let frame = (p.age * CAR_FLAME_RATE) as usize % CAR_FLAME_FRAMES;
                // Half a pixel in, or the next picture shines through.
                let left = frame as f32 * wide;
                (left + wide / 64.0, left + wide * 63.0 / 64.0)
            } else {
                (0.0, 1.0)
            };
            let corners = [p.pos - x - y, p.pos + x - y, p.pos + x + y, p.pos - x + y];
            if let Some([left, top, wide, high]) = rects[p.kind as usize] {
                let across = |u: f32| left + wide * (SHEET_EDGE + u * (1.0 - 2.0 * SHEET_EDGE));
                let (v0, v1) = (top + high * SHEET_EDGE, top + high * (1.0 - SHEET_EDGE));
                let (u0, u1) = (across(u0), across(u1));
                let tint = tint(p.kind as usize).to_linear().to_f32_array();
                let color = std::array::from_fn(|i| color[i] * tint[i]);
                out[SHARED].quad(
                    corners,
                    [[u0, v1], [u1, v1], [u1, v0], [u0, v0]],
                    [color; 4],
                );
                continue;
            }
            out[p.kind as usize].quad(
                corners,
                [[u0, 1.0], [u1, 1.0], [u1, 0.0], [u0, 0.0]],
                [color; 4],
            );
        }
        for r in self.ribbons.values() {
            let pts = &r.points;
            let edge = |i: usize| {
                let (at, t, u) = pts[i];
                let run = pts[(i + 1).min(pts.len() - 1)].0 - pts[i.saturating_sub(1)].0;
                let side = run.cross(at - eye).normalize_or(Vec3::Y) * (0.2 + 0.25 * t);
                (at - side, at + side, u, ribbon_alpha(t))
            };
            for i in 1..pts.len() {
                let (a, b) = (edge(i - 1), edge(i));
                let (ca, cb) = ([1.0, 1.0, 1.0, a.3], [1.0, 1.0, 1.0, b.3]);
                out[RIBBON].quad(
                    [a.0, b.0, b.1, a.1],
                    [[a.2, RIBBON_V], [b.2, RIBBON_V], [b.2, 0.0], [a.2, 0.0]],
                    [ca, cb, cb, ca],
                );
            }
        }
        out
    }
}

/// The lights round the camera, for smoke and dust in Classic (0x101190c0).
#[derive(SystemParam)]
pub struct PuffLights<'w, 's> {
    config: Option<Res<'w, I82RenderConfig>>,
    ambient: Option<Res<'w, GlobalAmbientLight>>,
    sun: Query<'w, 's, &'static DirectionalLight>,
    lamps: Query<
        'w,
        's,
        (
            &'static PointLight,
            &'static GlobalTransform,
            &'static InheritedVisibility,
        ),
    >,
    beams: Query<
        'w,
        's,
        (
            &'static SpotLight,
            &'static GlobalTransform,
            &'static InheritedVisibility,
        ),
    >,
}

/// What [`PuffLights`] found, in screen values.
#[derive(Default)]
struct SeenLights {
    /// `None` outside Classic, where smoke keeps its own colour.
    base: Option<Vec3>,
    /// Place, colour and range.
    lamps: Vec<(Vec3, Vec3, f32)>,
    /// Place and direction of lit headlights, and their colour.
    beams: Vec<(Vec3, Vec3, Vec3)>,
}

fn on_screen(linear: Vec3) -> Vec3 {
    linear
        .clamp(Vec3::ZERO, Vec3::ONE)
        .powf(1.0 / headlight::SCREEN_GAMMA)
}

impl PuffLights<'_, '_> {
    fn seen(&self) -> SeenLights {
        let retail = |sun: &&DirectionalLight| sun.shadow_depth_bias == headlight::RETAIL_SUN_MARK;
        let classic = (self.config.as_deref())
            .is_some_and(|c| !c.enhanced_lighting && !c.hardware_raytracing);
        let (Some(ambient), Some(sun), true) = (
            self.ambient.as_deref(),
            self.sun.iter().find(retail),
            classic,
        ) else {
            return SeenLights::default();
        };
        let color = |c: Color| c.to_linear().to_vec3();
        let share = |v: f32, full: f32| v / full;
        // The direction does not matter to a puff, and nothing is squared.
        let base =
            on_screen(
                color(ambient.color) * share(ambient.brightness, headlight::RETAIL_FULL_AMBIENT),
            ) + on_screen(color(sun.color) * share(sun.illuminance, headlight::RETAIL_FULL_SUN));
        let lamps = (self.lamps.iter())
            .filter(|(lamp, _, shown)| lamp.radius < 0.0 && shown.get())
            .map(|(lamp, at, _)| {
                let level = share(lamp.intensity, headlight::RETAIL_LAMP_INTENSITY);
                (
                    at.translation(),
                    on_screen(color(lamp.color) * level),
                    lamp.range,
                )
            })
            .collect();
        let beams = (self.beams.iter())
            .filter(|(beam, _, shown)| beam.intensity > 0.0 && shown.get())
            .map(|(beam, at, _)| {
                (
                    at.translation(),
                    *at.forward(),
                    on_screen(color(beam.color)),
                )
            })
            .collect();
        SeenLights {
            base: Some(base),
            lamps,
            beams,
        }
    }
}

impl SeenLights {
    /// By how much a puff here dims, for linear colours.
    fn at(&self, place: Vec3) -> Vec3 {
        let Some(mut sum) = self.base else {
            return Vec3::ONE;
        };
        let reach = |from: Vec3, range: f32| {
            (1.0 - from.distance_squared(place) / (range * range)).max(0.0) * 0.5
        };
        for &(from, color, range) in &self.lamps {
            sum += color * reach(from, range);
        }
        let (inner, outer) = (25f32.to_radians().cos(), 37.5f32.to_radians().cos());
        for &(from, along, color) in &self.beams {
            let inside = ((place - from).normalize_or_zero().dot(along) - outer) / (inner - outer);
            sum += color * reach(from, headlight::BEAM_RANGE) * inside.clamp(0.0, 1.0);
        }
        sum.min(Vec3::ONE).powf(headlight::SCREEN_GAMMA)
    }
}

pub fn shot_puffs_system(
    mut commands: Commands,
    time: Res<Time>,
    sim: Option<Res<ActiveSim>>,
    vfx: Option<Res<VfxAssets>>,
    cam: Query<&GlobalTransform, With<FlyCamera>>,
    shell: Option<Res<crate::shell::state::ShellState>>,
    mut state: ResMut<ShotPuffs>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut shown: Query<&mut Visibility>,
    cars: Query<(&SimVehicleVisual, &Transform)>,
    skins: Query<(&ChildOf, &VehicleShockSkin)>,
    lamps: Query<(&ChildOf, &i82_render::VehicleLamp)>,
    lights: PuffLights,
) {
    let (Some(sim), Some(vfx)) = (sim, vfx) else {
        return;
    };
    if state.arena != Some(sim.arena_root) {
        *state = ShotPuffs {
            arena: Some(sim.arena_root),
            ..default()
        };
        for material in vfx.puff_mats.iter().cloned() {
            let mut mesh = Mesh::new(
                PrimitiveTopology::TriangleList,
                RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
            );
            fill(&mut mesh, Batch::empty());
            let mesh = meshes.add(mesh);
            let entity = commands
                .spawn((
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material),
                    Transform::IDENTITY,
                    Visibility::Hidden,
                    NoFrustumCulling,
                    NotShadowCaster,
                    NotShadowReceiver,
                    ChildOf(sim.arena_root),
                ))
                .id();
            state.slots.push((mesh, entity));
        }
    }
    let Ok(cam) = cam.single() else {
        return;
    };
    state.wind = sim.session.particle_wind();
    state.step(time.delta_secs().min(0.1));
    state.feed(&sim.session);
    state.vent(&sim.session, time.delta_secs().min(0.1));
    state.jet(&sim.session, time.delta_secs().min(0.1));
    state.spray_mist(&sim.session, time.delta_secs().min(0.1));
    state.roll(&sim.session, cam.translation());
    state.land(&sim.session);
    let held = sim.session.local_peer_id.is_none() && shell.is_some_and(|s| s.open);
    if !held {
        state.grind(&sim.session, time.delta_secs().min(0.1));
        let mut noses: HashMap<u32, (Vec3, f32)> = HashMap::new();
        for (parent, lamp) in &lamps {
            if lamp.kind == i82_render::LampKind::Headlight
                && let Ok((car, _)) = cars.get(parent.parent())
            {
                let (sum, count) = noses.entry(car.vehicle_id).or_default();
                *sum += lamp.anchor;
                *count += 1.0;
            }
        }
        let noses = noses
            .iter()
            .map(|(id, (sum, n))| (*id, *sum / *n))
            .collect();
        state.smoulder(&sim.session, &noses, time.delta_secs().min(0.1));
    }
    let bodies = skins
        .iter()
        .filter_map(|(parent, skin)| {
            let (car, at) = cars.get(parent.parent()).ok()?;
            Some((car.vehicle_id, (*at, skin.faces.as_slice())))
        })
        .collect();
    state.burn_cars(&sim.session, &bodies, time.delta_secs().min(0.1));
    let lights = lights.seen();
    let batches = state.batches(
        cam.translation(),
        cam.right().into(),
        cam.up().into(),
        sim.session.world.particle_detail.clamp(0.0, 1.0),
        &vfx.puff_rects,
        &|at| lights.at(at),
    );
    for (batch, (mesh, entity)) in batches.into_iter().zip(&state.slots) {
        let Ok(mut visible) = shown.get_mut(*entity) else {
            continue;
        };
        if batch.index.is_empty() {
            visible.set_if_neq(Visibility::Hidden);
        } else if let Some(mut mesh) = meshes.get_mut(mesh) {
            fill(&mut mesh, batch);
            visible.set_if_neq(Visibility::Inherited);
        }
    }
}

#[derive(Component)]
pub struct GasHaze;

/// 0x101a3833: from the driver's seat the gas thickens over the whole screen, then is gone.
pub fn gas_haze_system(
    mut commands: Commands,
    sim: Option<Res<ActiveSim>>,
    vfx: Option<Res<VfxAssets>>,
    puffs: Res<ShotPuffs>,
    mut haze: Query<(Entity, &mut ImageNode), With<GasHaze>>,
) {
    let strength = sim.and_then(|sim| {
        let id = sim.session.vehicles[sim.session.player_vehicle_index()?].id;
        let inside = sim.from_inside();
        // Every dart draws a veil of its own.
        let veils = puffs
            .gas
            .iter()
            .filter(|(car, age)| *car == id && *age < HAZE_SECONDS);
        let clear: f32 = veils.map(|(_, age)| 1.0 - age / HAZE_SECONDS).product();
        (inside && clear < 1.0).then_some(1.0 - clear)
    });
    let Some(strength) = strength else {
        for (entity, _) in &haze {
            commands.entity(entity).despawn();
        }
        return;
    };
    let color = Color::srgb_u8(0xc0, 0xff, 0).with_alpha(strength);
    if let Ok((_, mut image)) = haze.single_mut() {
        image.color = color;
    } else if let Some(texture) = vfx.and_then(|v| v.chip_gas_tex.clone()) {
        commands.spawn((
            GasHaze,
            ImageNode {
                color,
                image_mode: NodeImageMode::Stretch,
                ..ImageNode::new(texture)
            },
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            // Behind the HUD.
            GlobalZIndex(-10),
            Pickable::IGNORE,
        ));
    }
}

pub(crate) fn fill(mesh: &mut Mesh, batch: Batch) {
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_NORMAL,
        vec![[0.0f32, 1.0, 0.0]; batch.pos.len()],
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, batch.pos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, batch.uv);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, batch.color);
    mesh.insert_indices(Indices::U32(batch.index));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wave304_only_a_quarter_of_the_smoke_is_drawn_right_at_the_eye() {
        let mut puffs = ShotPuffs::default();
        for _ in 0..8 {
            puffs.add(PuffKind::Soot, Vec3::ZERO, Vec3::ZERO);
        }
        let seen = |depth, detail| {
            puffs
                .puffs
                .iter()
                .filter(|p| in_reach(p, depth, detail))
                .count()
        };
        assert_eq!([2.0, 5.0, 7.0, 20.0].map(|d| seen(d, 1.0)), [2, 4, 6, 8]);
        assert_eq!([60.0, 100.0, 200.0].map(|d| seen(d, 1.0)), [6, 4, 2]);
        assert_eq!(seen(40.0, 0.0), 6);
    }

    #[test]
    fn smoke_takes_the_light_of_the_place() {
        let lights = SeenLights {
            base: Some(Vec3::ZERO),
            lamps: vec![(Vec3::ZERO, Vec3::X, 20.0)],
            beams: vec![(Vec3::X * 100.0, Vec3::Z, Vec3::ONE)],
        };
        let near = |at: Vec3, want: Vec3| {
            let seen = on_screen(lights.at(at));
            assert!(seen.distance(want) < 1e-3, "{seen}");
        };
        near(Vec3::ZERO, Vec3::X * 0.5);
        near(Vec3::Z * -21.0, Vec3::ZERO);
        near(Vec3::new(100.0, 0.0, 30.0), Vec3::splat(0.375));
        assert_eq!(SeenLights::default().at(Vec3::ZERO), Vec3::ONE);
        assert!(PuffKind::Soot.takes_light() && !PuffKind::Fire.takes_light());
    }

    #[test]
    fn smoke_covers_the_flame_behind_it_and_age_order_stays() {
        let picture =
            |w: u32| i82_render::texture::short_mips(w, 32, vec![200; (w * 32 * 4) as usize], 1);
        let (soot, flame) = (picture(32), picture(64));
        let mut pictures = [None; KINDS];
        pictures[PuffKind::Soot as usize] = Some(&soot);
        pictures[PuffKind::Fire as usize] = Some(&flame);
        let (sheet, rects) = shared_sheet(&pictures).unwrap();
        assert_eq!((sheet.width(), sheet.height()), (512, 64));
        assert_eq!(
            sheet.data.unwrap().len(),
            (512 * 64 + 256 * 32 + 128 * 16) * 4
        );
        assert_eq!(
            rects[PuffKind::Fire as usize],
            Some([0.125, 0.0, 0.125, 1.0])
        );

        let mut puffs = ShotPuffs::default();
        for (kind, z) in [
            (PuffKind::Soot, 9.0),
            (PuffKind::Soot, 30.0),
            (PuffKind::Fire, 15.0),
        ] {
            puffs.add(kind, Vec3::Z * z, Vec3::ZERO);
            puffs.puffs.last_mut().unwrap().class = 0;
        }
        let out = puffs.batches(Vec3::ZERO, Vec3::NEG_X, Vec3::Y, 1.0, &rects, &|_| {
            Vec3::ONE
        });
        let depths: Vec<f32> = out[SHARED].pos.iter().step_by(4).map(|p| p[2]).collect();
        assert_eq!(depths, [30.0, 15.0, 9.0]);
        assert!(out[..SHARED].iter().all(Batch::is_empty));
        assert_eq!(puffs.puffs[0].pos.z, 9.0);
    }

    #[test]
    fn a_picture_strip_leaves_out_the_smaller_copies() {
        use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
        let frame = |shade: u8| {
            let size = Extent3d {
                width: 2,
                height: 2,
                depth_or_array_layers: 1,
            };
            let mut image = Image::new_fill(
                size,
                TextureDimension::D2,
                &[shade; 4],
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::default(),
            );
            image.texture_descriptor.mip_level_count = 2;
            image.data.as_mut().unwrap().extend([99; 4]);
            image
        };
        let sheet = side_by_side(&[frame(1), frame(2)]).expect("a strip");
        assert_eq!((sheet.width(), sheet.height()), (4, 2));
        let row = [[1u8; 8], [2; 8]].concat();
        assert_eq!(sheet.data, Some([row.clone(), row].concat()));
    }

    #[test]
    fn a_burning_piece_falls_and_leaves_smoke() {
        let mut puffs = ShotPuffs::default();
        puffs.add(PuffKind::Ember, Vec3::ZERO, Vec3::new(5.0, 15.0, 0.0));
        for _ in 0..50 {
            puffs.step(0.02);
        }
        let smoke = puffs.puffs.iter().filter(|p| p.kind == PuffKind::Steam);
        assert!(smoke.count() > 5);
        let ember = puffs.puffs.iter().find(|p| p.kind == PuffKind::Ember);
        assert!(ember.is_none_or(|e| e.vel.y < 0.0));
    }

    #[test]
    fn flames_sit_only_on_faces_that_look_up() {
        let roof = [Vec3::Y, Vec3::Y + Vec3::Z, Vec3::Y + Vec3::X];
        let floor = [Vec3::ZERO, Vec3::X, Vec3::Z];
        let mut rng = 7;
        for _ in 0..50 {
            let at = Transform::IDENTITY;
            let spot = upward_spot(&[roof, floor], &at, &mut rng).expect("a spot");
            assert!((spot.y - 0.75).abs() < 1e-5);
            // Upside down the floor burns.
            let over = Transform::from_rotation(Quat::from_rotation_x(PI));
            let spot = upward_spot(&[roof, floor], &over, &mut rng).expect("a spot");
            assert!((spot.y - 0.25).abs() < 1e-5);
        }
    }

    #[test]
    fn a_fast_missile_leaves_an_even_row_of_puffs() {
        let mut s = ShotPuffs::default();
        s.lay(1, PuffKind::Missile, 0.5, Vec3::ZERO);
        s.lay(1, PuffKind::Missile, 0.5, Vec3::X * 2.6);
        s.lay(1, PuffKind::Missile, 0.5, Vec3::X * 3.1);
        let xs: Vec<f32> = s.puffs.iter().map(|p| p.pos.x).collect();
        assert_eq!(xs, [0.5, 1.0, 1.5, 2.0, 2.5, 3.0]);
    }

    #[test]
    fn a_wheel_throws_up_what_its_ground_says() {
        use WheelThrows::{DarkDust, Grass, Leaves, LightDust, Nothing, TireSmoke};
        for (ground, rain, skids, kind, leaves) in [
            (Nothing, false, true, None, false),
            (TireSmoke, false, false, None, false),
            (TireSmoke, false, true, Some(PuffKind::TireSmoke), false),
            (TireSmoke, true, false, Some(PuffKind::Spray), false),
            (LightDust, false, false, Some(PuffKind::Dust), false),
            (LightDust, true, false, Some(PuffKind::LightDirt), false),
            (DarkDust, true, false, Some(PuffKind::DarkDirt), false),
            (Leaves, false, false, Some(PuffKind::DarkDirt), true),
            (Grass, false, false, Some(PuffKind::Grass), false),
        ] {
            assert_eq!(thrown_up(ground, rain, skids), (kind, leaves), "{ground:?}");
        }
    }

    #[test]
    fn faster_wheels_throw_higher_but_shorter() {
        let mut puffs = ShotPuffs::default();
        puffs.throw_up(PuffKind::Grass, Vec3::ZERO, 10.0, false, Vec3::ZERO);
        puffs.throw_up(PuffKind::Grass, Vec3::ZERO, 30.0, true, Vec3::ZERO);
        puffs.throw_up(PuffKind::Grass, Vec3::ZERO, 60.0, true, Vec3::ZERO);
        let [slow, fast] = puffs.puffs.as_slice() else {
            panic!("at 60 m/s nothing is left to see");
        };
        assert!(slow.life > fast.life && slow.width < fast.width);
        assert!((slow.width - 1.2).abs() < 1e-5 && (fast.width - 2.8).abs() < 1e-5);
    }

    #[test]
    fn gas_swells_while_it_thins_out() {
        let mut p = Puff::new(PuffKind::Gas, Vec3::ZERO, Vec3::ZERO, &mut 7);
        assert_eq!((p.size(), p.alpha()), (0.2, 1.0));
        p.step(p.life * 0.5);
        assert!((p.size() - 2.35).abs() < 0.01 && (p.alpha() - 0.5).abs() < 0.01);
    }

    #[test]
    fn chaff_gas_and_sparks_fly_as_in_1999() {
        let fly = |kind, vel, seconds: f32| {
            let mut p = Puff::new(kind, Vec3::ZERO, vel, &mut 7);
            for _ in 0..(seconds * 100.0).round() as u32 {
                p.step(0.01);
            }
            p
        };
        let near = |p: &Puff, want: Vec3| assert!(p.pos.distance(want) < 0.01, "{}", p.pos);
        let chaff = fly(PuffKind::Chaff, Vec3::X * 2.0, 2.0);
        near(&chaff, Vec3::new(3.2, -1.0, 0.0));
        assert!((chaff.size() - 0.94).abs() < 0.01);
        near(
            &fly(PuffKind::Gas, Vec3::new(12.0, 1.0, 0.0), 2.0),
            Vec3::new(16.0, 0.0, 0.0),
        );
        near(&fly(PuffKind::Spark, Vec3::ZERO, 0.5), Vec3::Y * -2.45);
    }

    #[test]
    fn a_missile_flame_leaves_one_white_puff_that_drifts() {
        let mut s = ShotPuffs {
            wind: Vec3::X * 2.0,
            ..default()
        };
        s.add(PuffKind::Missile, Vec3::ZERO, Vec3::ZERO);
        let half = s.puffs[0].life * 0.5;
        s.step(half);
        assert_eq!(s.puffs.len(), 1);
        for _ in 0..4 {
            s.step(0.01);
        }
        assert_eq!(s.puffs.len(), 2);
        assert_eq!(
            (s.puffs[1].kind, s.puffs[0].pos),
            (PuffKind::Steam, Vec3::ZERO)
        );
        assert!((s.puffs[1].pos.x - 0.06).abs() < 1e-4);
    }

    #[test]
    fn puffs_grow_fade_and_end() {
        let mut rng = 7;
        let mut p = Puff::new(PuffKind::Missile, Vec3::ZERO, Vec3::ZERO, &mut rng);
        assert!((0.85..=1.15).contains(&p.life) && p.alpha() == 0.0);
        let mut steps = 0;
        while p.step(0.05) {
            assert!(p.size() > 0.4 && (0.0..=1.0).contains(&p.alpha()));
            steps += 1;
        }
        assert!((16..=23).contains(&steps), "{steps}");
    }

    #[test]
    fn paint_slows_to_a_stop_without_turning_back() {
        let mut rng = 7;
        let mut p = Puff::new(PuffKind::Paint, Vec3::ZERO, Vec3::X * 8.0, &mut rng);
        let mut x = 0.0;
        while p.step(0.05) {
            assert!(p.pos.x >= x);
            x = p.pos.x;
        }
        assert!((p.size() - 4.25).abs() < 0.1, "{}", p.size());
    }

    #[test]
    fn a_fire_puff_turns_into_one_puff_of_soot() {
        let mut s = ShotPuffs::default();
        s.add(PuffKind::Fire, Vec3::ZERO, Vec3::Y * 2.0);
        for _ in 0..60 {
            s.step(0.05);
        }
        let kinds: Vec<_> = s.puffs.iter().map(|p| p.kind).collect();
        assert_eq!(kinds, [PuffKind::Soot]);
        assert!(s.puffs[0].pos.y > 2.0);
    }
}
