//! Builds the detailed twin of every shipped car, building and pedestrian and reports which ones
//! pass. `remaster_check GAME_DIR [NAME_FILTER] [--dump DIR]`
use i82_formats::ascii::{decode_i82_text, parse_cdf};
use i82_formats::sbx::SbxModel;
use i82_remaster::Model;
use i82_render::model::resolve_sbx_bytes;
use i82_render::remaster;
use i82_vfs::{LocalDirProvider, VfsProvider};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

fn dump(dir: &str, model: &Model) {
    for t in &model.textures {
        let mut out = vec![0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        out.extend((t.width as u16).to_le_bytes());
        out.extend((t.height as u16).to_le_bytes());
        out.extend([32, 0x28]);
        out.extend(
            t.rgba8
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[2], p[1], p[0], p[3]]),
        );
        let name = t.name.replace(['#', '/'], "_");
        std::fs::write(format!("{dir}/{name}.tga"), out).expect("dump folder");
    }
}

fn draw_panes(dir: &str, name: &str, vfs: &dyn VfsProvider) {
    let Some((art, panes, _)) = remaster::wall_art(name, vfs) else {
        return;
    };
    let mut rgba8: Vec<u8> = art.px.iter().flatten().map(|v| (v * 255.0) as u8).collect();
    for p in &panes {
        let (x0, x1) = (
            (p.lo.x * art.w as f32) as usize,
            (p.hi.x * art.w as f32) as usize,
        );
        let (y0, y1) = (
            (p.lo.y * art.h as f32) as usize,
            (p.hi.y * art.h as f32) as usize,
        );
        for y in y0..y1 {
            for x in x0..x1 {
                if x == x0 || x + 1 == x1 || y == y0 || y + 1 == y1 {
                    rgba8[(y * art.w + x) * 4..][..3].copy_from_slice(&[255, 0, 255]);
                }
            }
        }
    }
    let (width, height) = (art.w as u32, art.h as u32);
    let t = i82_remaster::Texture {
        name: name.into(),
        width,
        height,
        srgb: true,
        rgba8,
    };
    dump(
        dir,
        &Model {
            parts: Vec::new(),
            textures: vec![t],
        },
    );
}

/// Simple picture of one building (day left, night right) for a contact sheet: `size` pixels
/// high, aimed at a middle window, or at the whole model if it has none.
fn picture(dir: &str, name: &str, source: &SbxModel, model: &Model, vfs: &dyn VfsProvider) {
    use bevy::math::Vec3;
    use i82_remaster::{Kind, building};
    const SIZE: usize = 300;
    let walls: Vec<Option<i82_remaster::Texture>> = source
        .materials
        .iter()
        .map(|m| {
            let made = remaster::generate_wall_maps(m.texture_name.as_deref()?, vfs).ok()?;
            made.textures.into_iter().next()
        })
        .collect();
    let rooms = building::room_maps();
    let at = |t: &i82_remaster::Texture, uv: [f32; 2]| {
        let x = (uv[0].rem_euclid(1.0) * t.width as f32) as usize % t.width as usize;
        let y = (uv[1].rem_euclid(1.0) * t.height as f32) as usize % t.height as usize;
        let i = (y * t.width as usize + x) * 4;
        Vec3::new(
            t.rgba8[i] as f32,
            t.rgba8[i + 1] as f32,
            t.rgba8[i + 2] as f32,
        )
    };
    let corner = |p: &i82_remaster::Part, i: u32| Vec3::from_array(p.positions[i as usize]);
    let (mut lo, mut hi) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    let mut panes = Vec::new();
    for p in &model.parts {
        for t in p.indices.as_chunks::<3>().0 {
            let c = t.map(|i| corner(p, i));
            c.iter().for_each(|c| (lo, hi) = (lo.min(*c), hi.max(*c)));
            if p.kind == Kind::Glass {
                let n = (c[1] - c[0]).cross(c[2] - c[0]);
                panes.push((
                    (c[0] + c[1] + c[2]) / 3.0,
                    n.normalize_or_zero(),
                    n.length(),
                ));
            }
        }
    }
    panes.sort_by(|a, b| b.2.total_cmp(&a.2));
    let (target, back, reach) = match panes.get(panes.len() / 4) {
        Some((spot, n, _)) => (*spot, *n + n.cross(Vec3::Y) * 0.35 + Vec3::Y * 0.1, 11.0),
        None => (
            (lo + hi) * 0.5,
            Vec3::new(1.0, 0.35, 0.8),
            (hi - lo).length() * 1.05,
        ),
    };
    let back = back.normalize_or(Vec3::Z);
    let right = Vec3::Y.cross(back).normalize_or(Vec3::X);
    let up = back.cross(right);
    let mut out = vec![90u8; SIZE * SIZE * 2 * 4];
    for (side, night) in [false, true].into_iter().enumerate() {
        let mut depth = vec![f32::NEG_INFINITY; SIZE * SIZE];
        for p in &model.parts {
            // Day shows the painted glass, night the lit rooms.
            if p.kind == if night { Kind::Glass } else { Kind::Pane } {
                continue;
            }
            for t in p.indices.as_chunks::<3>().0 {
                let v = t.map(|i| {
                    let d = corner(p, i) - target;
                    let s = SIZE as f32 / reach;
                    let half = SIZE as f32 / 2.0;
                    Vec3::new(half + d.dot(right) * s, half - d.dot(up) * s, d.dot(back))
                });
                let area = (v[1] - v[0]).cross(v[2] - v[0]).z;
                // Screen y points down, so front faces turn the other way. In front of the wall
                // stands nothing we want to see.
                if area >= -1e-3 || v.iter().all(|v| v.z > reach) {
                    continue;
                }
                let n = Vec3::from_array(p.normals[t[0] as usize]);
                let light = 0.55 + 0.45 * n.dot(Vec3::new(0.5, 0.7, 0.5)).max(0.0);
                let light = if night { light * 0.25 } else { light };
                let (x0, x1) = (
                    v[0].x.min(v[1].x).min(v[2].x),
                    v[0].x.max(v[1].x).max(v[2].x),
                );
                let (y0, y1) = (
                    v[0].y.min(v[1].y).min(v[2].y),
                    v[0].y.max(v[1].y).max(v[2].y),
                );
                let edge = |v: f32| v.clamp(0.0, SIZE as f32 - 1.0) as usize;
                for y in edge(y0)..=edge(y1) {
                    for x in edge(x0)..=edge(x1) {
                        let q = Vec3::new(x as f32 + 0.5, y as f32 + 0.5, 0.0);
                        let w = |a: usize, b: usize| {
                            let (a, b) = (v[a].with_z(0.0), v[b].with_z(0.0));
                            (b - a).cross(q - a).z / area
                        };
                        let w = [w(1, 2), w(2, 0), w(0, 1)];
                        let z = w[0] * v[0].z + w[1] * v[1].z + w[2] * v[2].z;
                        if w.iter().any(|w| *w < 0.0) || z <= depth[y * SIZE + x] || z > reach {
                            continue;
                        }
                        depth[y * SIZE + x] = z;
                        let uv =
                            [0, 1].map(|c| (0..3).map(|k| w[k] * p.uvs[t[k] as usize][c]).sum());
                        let [r, g, b] = p.tint.map(f32::from);
                        let color = match p.kind {
                            Kind::Frame => Vec3::new(r, g, b) * light,
                            Kind::Pane => at(&rooms[1], uv),
                            _ => match walls.get(p.material as usize).and_then(Option::as_ref) {
                                Some(t) => at(t, uv) * light,
                                None => Vec3::splat(120.0) * light,
                            },
                        };
                        let i = (y * SIZE * 2 + side * SIZE + x) * 4;
                        out[i..i + 3].copy_from_slice(&color.to_array().map(|v| v as u8));
                    }
                }
            }
        }
    }
    let t = i82_remaster::Texture {
        name: name.into(),
        width: SIZE as u32 * 2,
        height: SIZE as u32,
        srgb: true,
        rgba8: out,
    };
    dump(
        dir,
        &Model {
            parts: Vec::new(),
            textures: vec![t],
        },
    );
}

type Build<'a> = Box<dyn Fn() -> i82_remaster::Result<Model> + Send + Sync + 'a>;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dump_at = args.iter().position(|a| a == "--dump");
    let dump_dir = dump_at.map(|i| args[i + 1].clone());
    // `--panes DIR` draws the detected windows on every wall texture.
    let pane_dir = args
        .iter()
        .position(|a| a == "--panes")
        .map(|i| args[i + 1].clone());
    // `--pictures DIR` draws every building by day and night.
    let picture_dir = args
        .iter()
        .position(|a| a == "--pictures")
        .map(|i| args[i + 1].clone());
    let mut walls: Vec<String> = Vec::new();
    let vfs = &LocalDirProvider::open(&args[0]).expect("game folder");
    let filter = args
        .get(1)
        .filter(|a| !a.starts_with("--"))
        .cloned()
        .unwrap_or_default();
    let mut names: Vec<String> = vfs
        .list_files()
        .iter()
        .map(|n| n.to_ascii_lowercase())
        .collect();
    names.sort();
    names.dedup();
    let model = |name: &str| SbxModel::parse(&resolve_sbx_bytes(name, vfs).ok()?).ok();
    let mut neon = i82_render::night::NeonArtCache::default();
    let mut jobs: Vec<(String, Build)> = Vec::new();
    for cdf in names
        .iter()
        .filter(|n| n.ends_with(".cdf") && n.contains(&filter))
    {
        let text = vfs.read_bytes(cdf).ok().map(|b| decode_i82_text(&b));
        let Some(def) = text.and_then(|t| parse_cdf(&t).ok()) else {
            println!("SKIP {cdf}: not a chassis file");
            continue;
        };
        if let Some(body) = def.entity.geometry_files.first().and_then(|g| model(g)) {
            let paint = def.chassis.stock_paint.as_ref().map(|p| p.file.clone());
            jobs.push((
                format!("body {cdf}"),
                Box::new(move || remaster::generate_car(&body, paint.as_deref(), vfs)),
            ));
        } else {
            println!("SKIP {cdf}: no body model");
        }
        if let Some(wheel) = def.chassis.wheels.first().and_then(|g| model(g)) {
            jobs.push((
                format!("wheel {cdf}"),
                Box::new(move || {
                    remaster::generate_wheel(&wheel, true, vfs)?;
                    remaster::generate_wheel(&wheel, false, vfs)
                }),
            ));
        }
    }
    for sbx in names
        .iter()
        .filter(|n| n.ends_with(".sbx") && n.contains(&filter))
    {
        let Some(m) = model(sbx) else {
            println!("SKIP {sbx}: not readable");
            continue;
        };
        if remaster::is_person(&m) {
            jobs.push((
                format!("ped {sbx}"),
                Box::new(move || remaster::generate_person(&m, vfs)),
            ));
            continue;
        }
        let lit = remaster::sign_materials(&m, &mut neon, vfs);
        if remaster::is_building(&m, &lit) {
            let walls_of = m.materials.iter().zip(&lit).filter(|(_, sign)| !**sign);
            walls.extend(
                walls_of.filter_map(|(m, _)| Some(m.texture_name.as_ref()?.to_ascii_lowercase())),
            );
            let picture_dir = picture_dir.clone();
            jobs.push((
                format!("building {sbx}"),
                Box::new(move || {
                    let made = remaster::generate_building(&m, &lit, vfs);
                    let made = made.expect("checked to be a building")?;
                    if let Some(dir) = &picture_dir {
                        picture(dir, sbx, &m, &made, vfs);
                    }
                    Ok(made)
                }),
            ));
        }
    }
    println!("{} jobs", jobs.len());
    if args.iter().any(|a| a == "--where") {
        for msa in names.iter().filter(|n| n.ends_with(".msa")) {
            let text = vfs.read_bytes(msa).ok().map(|b| decode_i82_text(&b));
            let Some(level) = text.and_then(|t| i82_formats::ascii::parse_msa(&t).ok()) else {
                continue;
            };
            for o in &level.objects {
                println!(
                    "AT {msa} {} {:?} fwd {:?}",
                    o.file, o.position, o.transform[2]
                );
            }
        }
    }
    if let Some(dir) = &pane_dir {
        walls.sort();
        walls.dedup();
        for name in &walls {
            draw_panes(dir, name, vfs);
        }
    }

    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::new());
    // The test server is shared, so stay well below its core count.
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                while let Some((label, build)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let start = Instant::now();
                    let made = build().and_then(|m| m.validate().map(|()| m));
                    let took = start.elapsed().as_secs_f32();
                    if let (Ok(m), Some(dir)) = (&made, &dump_dir) {
                        dump(dir, m);
                    }
                    let made = made.map(|m| m.triangle_count());
                    results
                        .lock()
                        .expect("no panics")
                        .push((label.clone(), made, took));
                }
            });
        }
    });
    let mut results = results.into_inner().expect("no panics");
    results.sort_by(|a, b| a.0.cmp(&b.0));
    for (label, made, took) in &results {
        match made {
            Ok(n) => println!("ok   {label}: {n} triangles, {took:.2} s"),
            Err(e) => println!("KEEP {label}: {e}"),
        }
    }
    for kind in ["body", "wheel", "building", "ped"] {
        let of = || results.iter().filter(|r| r.0.starts_with(kind));
        let pass = of().filter(|r| r.1.is_ok()).count();
        println!(
            "{kind}: {pass} pass, {} keep the original",
            of().count() - pass
        );
    }
}
