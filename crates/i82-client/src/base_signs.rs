//! Lost Feature: the finished but never placed "Blue Base 1/2 MILE" motorway signs
//! (`sdcfrb01..03`, `sdcfrr01..03`), put beside the roads in Capture the Trout.

use std::sync::Arc;

use bevy::math::{Vec2, Vec3, Vec3Swizzles};
use i82_formats::ascii::{MsaLevel, RoadSegment, decode_i82_text, parse_msa};
use i82_formats::mrm::MrmTerrain;
use i82_render::scene::ctf_base_team;
use i82_vfs::{LayeredVfs, MemoryOverlayProvider, VfsProvider};

pub const FILES: [&str; 6] = [
    "sdcfrb01.stf",
    "sdcfrb02.stf",
    "sdcfrb03.stf",
    "sdcfrr01.stf",
    "sdcfrr02.stf",
    "sdcfrr03.stf",
];

/// A quarter, half and whole mile, as the signs say.
const DISTANCES: [f32; 3] = [402.0, 805.0, 1609.0];
/// How far from the right distance a sign may still stand.
const SLACK: f32 = 40.0;
/// Meters between two signs with the same text, and how many of them one level gets.
const APART: f32 = 150.0;
const MOST: usize = 4;

struct RoadPoint {
    at: Vec2,
    along: Vec2,
    half_width: f32,
    road: usize,
}

struct Sign {
    file: &'static str,
    at: Vec3,
    /// The way the traffic it is meant for drives.
    along: Vec2,
}

fn road_points(msa: &MsaLevel) -> Vec<RoadPoint> {
    let mut out = Vec::new();
    for (road, def) in msa.roads.iter().enumerate() {
        let half_width = def.lanes.max(1) as f32 * 2.5;
        for segment in &def.segments {
            let (first, last) = match segment {
                RoadSegment::Straight([a, b]) => (a, b),
                RoadSegment::Curved([a, _, _, d]) => (a, d),
            };
            let steps = (first.xz().distance(last.xz()) / 5.0)
                .ceil()
                .clamp(1.0, 400.0);
            let point = |i: f32| {
                let t = i / steps;
                match segment {
                    RoadSegment::Straight([a, b]) => a.xz().lerp(b.xz(), t),
                    RoadSegment::Curved([a, b, c, d]) => {
                        let u = 1.0 - t;
                        a.xz() * (u * u * u)
                            + b.xz() * (3.0 * u * u * t)
                            + c.xz() * (3.0 * u * t * t)
                            + d.xz() * (t * t * t)
                    }
                }
            };
            for i in 0..steps as u32 {
                let at = point(i as f32);
                if let Some(along) = (point(i as f32 + 1.0) - at).try_normalize() {
                    out.push(RoadPoint {
                        at,
                        along,
                        half_width,
                        road,
                    });
                }
            }
        }
    }
    out
}

fn signs(msa: &MsaLevel, height: impl Fn(Vec2) -> f32) -> Vec<Sign> {
    let roads = road_points(msa);
    let objects: Vec<Vec2> = msa
        .objects
        .iter()
        .map(|o| Vec3::from_array(o.position).xz())
        .collect();
    let mut out: Vec<Sign> = Vec::new();
    for object in &msa.objects {
        let file = object.file.trim().to_ascii_lowercase();
        if !file.contains("ctfba") {
            continue;
        }
        let first_file = match ctf_base_team(&file, object.team) {
            1 => 0,
            2 => 3,
            _ => continue,
        };
        let base = Vec3::from_array(object.position).xz();
        for (i, distance) in DISTANCES.into_iter().enumerate() {
            let file = FILES[first_file + i];
            let error = |p: &RoadPoint| (p.at.distance(base) - distance).abs();
            let mut near: Vec<&RoadPoint> = roads.iter().filter(|p| error(p) < SLACK).collect();
            near.sort_by(|a, b| error(a).total_cmp(&error(b)));
            for p in near {
                let same = || out.iter().filter(|s| s.file == file);
                if same().count() >= MOST {
                    break;
                }
                let towards = (base - p.at).normalize_or_zero();
                let along = p.along * p.along.dot(towards).signum();
                // Facing along +Z, the right hand side is -X.
                let at = p.at + Vec2::new(-along.y, along.x) * (p.half_width + 3.0);
                let ground = height(at);
                let clear = along.dot(towards) > 0.5
                    // False outside the map, where the height is NaN.
                    && (ground - height(p.at)).abs() < 1.5
                    && objects.iter().all(|o| o.distance(at) > 12.0)
                    && roads
                        .iter()
                        .all(|r| r.road == p.road || r.at.distance(at) > r.half_width + 4.0)
                    && same().all(|s| s.at.xz().distance(at) > APART)
                    && out.iter().all(|s| s.at.xz().distance(at) > 25.0);
                if clear {
                    let at = Vec3::new(at.x, ground, at.y);
                    out.push(Sign { file, at, along });
                }
            }
        }
    }
    out
}

/// The same files with the signs added to the end of the level, so that every other object keeps
/// its number. `None` if nothing can be placed.
pub fn with_signs(level: &str, vfs: &Arc<dyn VfsProvider>) -> Option<Arc<dyn VfsProvider>> {
    let name = format!(
        "{}.msa",
        level.trim().to_ascii_lowercase().trim_end_matches(".msa")
    );
    let mut text = decode_i82_text(&vfs.read_bytes(&name).ok()?);
    let msa = parse_msa(&text).ok()?;
    let ground = MrmTerrain::parse(&vfs.read_bytes(&msa.terrain_file).ok()?).ok()?;
    let signs = signs(&msa, |p| ground.sample_height(p.x, p.y).unwrap_or(f32::NAN));
    if signs.is_empty() {
        return None;
    }
    for Sign { file, at, along } in signs {
        // The writing is on the model's back, -Z.
        text.push_str(&format!(
            "\r\nObject_Header {{\r\n\tTransform {{\r\n\t\t{:.6}; 0.000000; {:.6};\r\n\t\t0.000000; 1.000000; 0.000000;\r\n\t\t{:.6}; 0.000000; {:.6};\r\n\t\t{:.4}; {:.4}; {:.4};\r\n\t}}\r\n\tFile: {file}\r\n\tDriver: None\r\n\tDriver_ID: None\r\n\tName: untitled\r\n\tTeam: 0\r\n}}\r\n",
            -along.y, along.x, -along.x, -along.y, at.x, at.y, at.z
        ));
    }
    let overlay = MemoryOverlayProvider::new();
    overlay.insert(name, text.into_bytes());
    Some(Arc::new(LayeredVfs::new(vec![
        Arc::new(overlay),
        vfs.clone(),
    ])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave260_signs_stand_beside_the_roads_to_both_bases() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&dir) else {
            return;
        };
        let vfs: Arc<dyn VfsProvider> = Arc::new(vfs);
        let mut signposted = 0;
        for n in 1..=15 {
            let level = format!("m{n:02}");
            let plain = decode_i82_text(&vfs.read_bytes(&format!("{level}.msa")).unwrap());
            let plain = parse_msa(&plain).unwrap();
            let Some(with) = with_signs(&level, &vfs) else {
                println!("{level}: none");
                continue;
            };
            let text = decode_i82_text(&with.read_bytes(&format!("{level}.msa")).unwrap());
            let all = parse_msa(&text).unwrap().objects;
            assert_eq!(all[..plain.objects.len()], plain.objects[..]);
            let signs = &all[plain.objects.len()..];
            println!("{level}:");
            for s in signs {
                println!("  {} {:?} {:?}", s.file, s.position, s.transform[2]);
                let i = FILES.iter().position(|f| *f == s.file).unwrap();
                let team = if i < 3 { 1 } else { 2 };
                let at = Vec3::from_array(s.position).xz();
                assert!(plain.objects.iter().any(|o| {
                    let file = o.file.to_ascii_lowercase();
                    file.contains("ctfba")
                        && ctf_base_team(&file, o.team) == team
                        && (Vec3::from_array(o.position).xz().distance(at) - DISTANCES[i % 3]).abs()
                            < SLACK + 30.0
                }));
            }
            signposted += 1;
        }
        assert!(signposted >= 8, "{signposted}");
    }
}
