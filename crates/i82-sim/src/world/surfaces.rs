//! Object texture quality and entity impact sounds are independent tables.
use super::*;
use std::sync::Arc;

#[derive(Debug)]
pub struct SurfaceQuality {
    pub id: [u8; 2],
    pub friction: f32,
    pub resistance: f32,
    pub damage: f32,
    pub roughness: f32,
    pub visual_quality: i32,
    pub particle: String,
    pub audio: String,
    /// Number of the `ns_dbsNN` plant model of this ground (`Scrounge`, read but never used in 1999).
    pub plant: u8,
}

fn blocks(text: &str) -> impl Iterator<Item = &str> {
    text.split('}')
        .filter_map(|b| b.split_once('{').map(|(_, body)| body))
}

fn fields(block: &str) -> impl Iterator<Item = (&str, &str)> {
    block.lines().filter_map(|line| {
        let line = line.split("//").next()?.trim();
        let (k, v) = line.split_once(|c: char| c == ':' || c.is_whitespace())?;
        Some((k, v.trim().trim_start_matches(':').trim().trim_matches('"')))
    })
}

fn plant_number(file: &str) -> u8 {
    let digits = file.trim_matches(|c: char| !c.is_ascii_digit());
    digits.parse().unwrap_or(0)
}

pub(super) fn qualities(text: &str) -> impl Iterator<Item = SurfaceQuality> + '_ {
    blocks(text).filter_map(|block| {
        let (mut id, mut friction, mut resistance) = (None, None, None);
        let mut damage = 0.;
        let mut roughness = 0.;
        let mut visual_quality = 0;
        let mut particle = "None";
        let mut audio = "Concrete";
        let mut plant = 0;
        for (key, value) in fields(block) {
            match key.to_ascii_lowercase().as_str() {
                "id" => id = value.as_bytes().first_chunk::<2>().copied(),
                "friction" => friction = value.parse().ok(),
                "rolling_resistance" => resistance = value.parse().ok(),
                "damage" => damage = value.parse().unwrap_or(0.),
                "roughness" => roughness = value.parse().unwrap_or(0.),
                "visual_quality" => visual_quality = value.parse().unwrap_or(0),
                "particle" => particle = value,
                "surface_audio_type" => audio = value,
                "scrounge" => plant = plant_number(value),
                _ => {}
            }
        }
        let mut id = id?;
        id.make_ascii_uppercase();
        Some(SurfaceQuality {
            id,
            friction: friction?,
            resistance: resistance?,
            damage,
            roughness,
            visual_quality,
            particle: particle.into(),
            audio: audio.into(),
            plant,
        })
    })
}

// 0x100ce1a5 chooses offset 3 for LDM, versus 1 for terrain.
// An unresolved texture keeps the neutral sentinel (+4), represented
// by None. 0x100b37d1..0x100b37df prepends records, so last ID wins.
pub(super) fn object_quality(
    records: &[Arc<SurfaceQuality>],
    texture: Option<&str>,
) -> Option<Arc<SurfaceQuality>> {
    let key = texture.and_then(|s| s.as_bytes().get(3..5));
    key.and_then(|id| records.iter().rev().find(|m| m.id.eq_ignore_ascii_case(id)))
        .cloned()
}

#[derive(Clone, Default)]
pub(super) struct EntityAudio {
    weapon: HashMap<String, String>,
    collision: HashMap<String, String>,
}

impl EntityAudio {
    pub(super) fn parse(text: &str) -> Self {
        let mut audio = Self::default();
        // 0x101f89cf..0x101f8a57 transposes each named sound block
        // into events on the entity's Surface_Audio_Type.
        for block in blocks(text) {
            let mut entries = fields(block);
            let Some((_, name)) = entries.find(|(k, _)| k.eq_ignore_ascii_case("Name")) else {
                continue;
            };
            let table = match name.to_ascii_lowercase().as_str() {
                "weapon_collision" => &mut audio.weapon,
                "collision" => &mut audio.collision,
                _ => continue,
            };
            for (surface, wave) in entries {
                table.insert(surface.to_ascii_lowercase(), wave.to_ascii_lowercase());
            }
        }
        audio
    }
}

impl SimWorld {
    pub(crate) fn bullet_impact(&self, prop: u32, position: Vec3) -> Option<crate::SimEvent> {
        let name = self.prop_audio.get(&prop)?;
        let wav = self.entity_audio.weapon.get(name)?;
        Some(if wav == "ricochet.wav" {
            crate::SimEvent::BulletRicochet {
                position,
                from_handgun: false,
            }
        } else {
            crate::SimEvent::GateSound {
                sound: wav.clone(),
                position,
            }
        })
    }

    /// 0x101d06b5..0x101d0788: the other object's material decides. A bare wall leaves the car's.
    pub(crate) fn collision_sound(&self, prop: Option<u32>) -> Option<String> {
        let material = match prop {
            Some(id) => self.prop_audio.get(&id)?,
            None => "vehicle",
        };
        self.entity_audio.collision.get(material).cloned()
    }

    /// `Impact` in SfcAudio.def: water sounds like snow, everything else like concrete.
    pub(crate) fn landing_sound(&self, surface: u8, in_water: bool) -> String {
        let water = |name: &str| name.to_ascii_lowercase().contains("water");
        let wet = in_water
            || self
                .surfaces
                .get(usize::from(surface))
                .is_some_and(|s| water(&s.name));
        if wet { "tsnoimpa.wav" } else { "tconimpa.wav" }.into()
    }

    pub(crate) fn pedestrian_impact(&self, position: Vec3, damage: f32) -> crate::SimEvent {
        match self.entity_audio.collision.get("pedestrian") {
            Some(wav) if wav != "phitvehi.wav" => crate::SimEvent::GateSound {
                sound: wav.clone(),
                position,
            },
            _ => crate::SimEvent::PedestrianRammed { position, damage },
        }
    }
}

#[test]
fn wave119_surface_tables() {
    use crate::SimEvent;
    let vfs = i82_vfs::MemoryOverlayProvider::new();
    vfs.insert("entaudio.def", b"Surface_Sound {Name: Weapon_Collision\nMetal wmgr1.wav\nGlass ricochet.wav\n}\nSurface_Sound {Name: Collision\nMetal rockhit.wav\nPedestrian test.wav\n}".to_vec());
    let mut w = SimWorld::from_arena(
        "test",
        &MsaLevel::default(),
        crate::tests::flat_terrain(),
        &vfs,
    );
    let records: Vec<_> = qualities("Surface_Quality_Info {Id: AD\nFriction: 2.0\nRolling_Resistance: 0\n}\nSurface_Quality_Info {Id: GL\nFriction: 2.0\nRolling_Resistance: 0\nSurface_Audio_Type: Dirt\nParticle: None\n}").map(Arc::new).collect();
    let glass = object_quality(&records, Some("aadgl123.bmp")).unwrap();
    assert_eq!(glass.id, *b"GL");
    assert_eq!(glass.audio, "Dirt");
    assert!(object_quality(&records, Some("agl.bmp")).is_none());
    let p = Vec3::new(50., 8., 50.);
    for (id, z, kind) in [(1, 10., "glass"), (2, 5., "metal")] {
        w.box_colliders.push(SolidBoxCollider {
            center: p + Vec3::Z * z,
            half_extents: Vec3::ONE,
            rotation: Quat::IDENTITY,
            inv_rotation: Quat::IDENTITY,
            bounding_radius_xz: 2.,
        });
        w.box_props.push(id);
        w.prop_audio.insert(id, kind.into());
    }
    let (t, prop) = w.weapon_contact(p, p + Vec3::Z * 20., 99).unwrap();
    assert_eq!((t, prop), (0.2, Some(2)));
    assert!(
        matches!(w.bullet_impact(prop.unwrap(),p).unwrap(),SimEvent::GateSound{sound,..} if sound=="wmgr1.wav")
    );
    assert!(matches!(
        w.bullet_impact(1, p).unwrap(),
        SimEvent::BulletRicochet { .. }
    ));
    assert!(
        matches!(w.pedestrian_impact(p, 0.),SimEvent::GateSound{sound,..} if sound=="test.wav")
    );
    assert_eq!(w.entity_audio.collision["metal"], "rockhit.wav");
    println!(
        "MISSION w119 surfaces {:08x} {:?} {}",
        t.to_bits(),
        glass.id,
        glass.audio
    );
}
