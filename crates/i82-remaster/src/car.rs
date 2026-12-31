//! Car bodies: smooth panels with crisp edges, split into paint, glass and trim.

use glam::{Mat4, Vec3};
use i82_formats::sbx::SbxModel;

use crate::mesh::{
    Corner, Smooth, SmoothCorner, SmoothOptions, Split, Tri, open_edge_length, refine_along,
    silhouette_error, smooth, split_by,
};
use crate::paint::{Arch, Field, PaintSheet, Painted, Rgba, read_sheet};
use crate::{Kind, Part, RemasterError, Result};

/// Triangle budget for one body.
pub const BODY_TRIS: usize = 9_000;
/// Limit after the glass, trim and arch outlines are cut in.
pub const CUT_TRIS: usize = 26_000;

/// Faces of one node with their corners moved by `at`.
pub fn node_tris(model: &SbxModel, node: usize, at: Mat4) -> Vec<Tri> {
    let Some(mesh) = &model.nodes[node].mesh else {
        return Vec::new();
    };
    let mirrored = at.determinant() < 0.0;
    mesh.faces
        .iter()
        .filter_map(|f| {
            let mut c = [Corner {
                pos: Vec3::ZERO,
                uv: glam::Vec2::ZERO,
            }; 3];
            for (k, c) in c.iter_mut().enumerate() {
                let p = *mesh.vertices.get(f.vertex_indices[k] as usize)?;
                let uv = mesh
                    .uvs
                    .get(f.uv_indices[k] as usize)
                    .copied()
                    .unwrap_or_default();
                c.pos = at.transform_point3(Vec3::from_array(p));
                c.uv = uv.into();
                if !c.pos.is_finite() || !c.uv.is_finite() {
                    return None;
                }
            }
            if mirrored {
                c.swap(1, 2);
            }
            Some(Tri {
                c,
                material: f.material_index,
            })
        })
        .collect()
}

pub struct Body {
    pub parts: Vec<Part>,
    pub sheet: Option<PaintSheet>,
}

/// Triangles of one kind as an indexed part. Corners that agree are shared.
pub fn part(
    name: &str,
    node: Option<u32>,
    kind: Kind,
    material: u16,
    tris: &[[SmoothCorner; 3]],
) -> Part {
    let mut out = Part {
        name: name.into(),
        node,
        kind,
        material,
        ..Part::default()
    };
    let mut seen = std::collections::HashMap::new();
    for c in tris.iter().flatten() {
        let key = (
            c.pos.to_array().map(f32::to_bits),
            c.normal.to_array().map(|v| (v * 512.0).round() as i32),
            c.uv.to_array().map(|v| (v * 65536.0).round() as i64),
        );
        let id = *seen.entry(key).or_insert_with(|| {
            out.positions.push(c.pos.to_array());
            out.normals.push(c.normal.to_array());
            out.uvs.push(c.uv.to_array());
            out.positions.len() as u32 - 1
        });
        out.indices.push(id);
    }
    out
}

fn options(size: f32, max_tris: usize) -> SmoothOptions {
    // Sizes follow the vehicle: 5 m is a normal car, the bus is 12 m, the golf cart 2 m.
    let k = (size / 5.0).clamp(0.4, 2.5);
    SmoothOptions {
        edge: 0.075 * k,
        max_tris,
        crease_deg: 44.0,
        corner_deg: 62.0,
        smooth_len: 0.24 * k,
        anchor_area: 0.03 * k * k,
        bevel: 0.013 * k.min(1.2),
        max_offset: 0.055 * k,
    }
}

/// `painted[m]` marks SBX materials that show the paint sheet. Every part keeps the original
/// texture coordinates, so other paint jobs and dents still land where they should.
pub fn build_body(
    model: &SbxModel,
    nodes: &[usize],
    painted: &[bool],
    paint: Option<(&str, &Rgba)>,
) -> Result<Body> {
    let is_paint = |m: u16| painted.get(m as usize).copied().unwrap_or(false);
    let mut bodies = Vec::new();
    let (mut lo, mut hi) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    let mut faces = 0;
    for &n in nodes {
        let tris = node_tris(model, n, Mat4::IDENTITY);
        let world = model.world_transform(n);
        for p in tris.iter().flat_map(|t| t.c) {
            let p = world.transform_point3(p.pos);
            lo = lo.min(p);
            hi = hi.max(p);
        }
        faces += tris.len();
        if !tris.is_empty() {
            bodies.push((n, world, tris));
        }
    }
    if bodies.is_empty() {
        return Err(RemasterError::Unsuitable("body has no faces".into()));
    }
    let size = (hi - lo).max_element();
    if !(0.3..80.0).contains(&size) {
        return Err(RemasterError::Unsuitable(format!(
            "body is {size:.1} m long"
        )));
    }
    let wheels: Vec<Vec3> = model
        .find_node("H_WHEELS")
        .map(|group| model.children(group))
        .unwrap_or_default()
        .into_iter()
        .map(|i| model.world_transform(i).w_axis.truncate())
        .filter(|p| p.is_finite() && (0.1..2.5).contains(&p.y))
        .collect();
    let sheet = paint.map(|(name, art)| {
        let shown: Vec<Painted> = bodies
            .iter()
            .flat_map(|(_, world, tris)| {
                tris.iter()
                    .filter(|t| is_paint(t.material))
                    .map(|t| Painted {
                        pos: t.c.map(|c| world.transform_point3(c.pos)),
                        uv: t.c.map(|c| c.uv),
                    })
            })
            .collect();
        read_sheet(name, art, &shown, &wheels)
    });
    let mut smoothed = Vec::new();
    for (n, world, tris) in &bodies {
        let name = &model.nodes[*n].name;
        let share = BODY_TRIS * tris.len() / faces;
        let out = smooth(tris, &options(size, share.max(400)), |_| {})?;
        check(name, tris, &out, size, 0.09)?;
        let mut by_material = std::collections::BTreeMap::<u16, Vec<_>>::new();
        for (t, m) in out.tris.iter().zip(&out.material) {
            by_material.entry(*m).or_default().push(*t);
        }
        smoothed.extend(
            by_material
                .into_iter()
                .map(|(m, tris)| (*n, *world, m, tris)),
        );
    }
    // Busy artwork has long outlines. Follow them less closely until the body fits its budget.
    let budget = (CUT_TRIS as f32 * (size / 6.0).clamp(1.0, 1.8)) as usize;
    let mut fine = 2.5;
    loop {
        let parts = cut_parts(model, &smoothed, sheet.as_ref(), &is_paint, fine);
        if parts.iter().map(|p| p.indices.len() / 3).sum::<usize>() <= budget || fine > 30.0 {
            return Ok(Body { parts, sheet });
        }
        fine *= 1.8;
    }
}

type Tris = Vec<[SmoothCorner; 3]>;

/// Splits smoothed panels into paint, glass, trim and wheel wells. `fine` is in paint texels.
fn cut_parts(
    model: &SbxModel,
    smoothed: &[(usize, Mat4, u16, Tris)],
    sheet: Option<&PaintSheet>,
    is_paint: &impl Fn(u16) -> bool,
    fine: f32,
) -> Vec<Part> {
    let mut parts = Vec::new();
    for (n, world, m, tris) in smoothed {
        let (m, tris) = (*m, tris.clone());
        let name = &model.nodes[*n].name;
        let mut add = |kind, tris: &[_]| {
            if !tris.is_empty() {
                parts.push(part(name, Some(*n as u32), kind, m, tris));
            }
        };
        match sheet {
            Some(sheet) if is_paint(m) => {
                let texels =
                    |a: &SmoothCorner, b: &SmoothCorner| ((a.uv - b.uv) * sheet.texels).length();
                let cut = |tris: Vec<[SmoothCorner; 3]>, field: &Field| {
                    let f = |c: &SmoothCorner| field.sample(c.uv) - 0.5;
                    split_by(&refine_along(tris, f, texels, fine), f)
                };
                let glass = cut(tris, &sheet.glass);
                let arches = |c: &SmoothCorner| {
                    let p = world.transform_point3(c.pos);
                    let inside = |a: &Arch| a.depth(p);
                    sheet.arches.iter().map(inside).fold(-1.0, f32::max)
                };
                let hole = split_by(&refine_along(glass.outside, arches, texels, fine), arches);
                add(Kind::Liner, &wheel_well(&hole, *world, &sheet.arches));
                let trim = cut(hole.outside, &sheet.trim);
                add(Kind::Paint, &trim.outside);
                add(Kind::Glass, &glass.inside);
                add(Kind::Trim, &trim.inside);
            }
            _ => add(Kind::Original, &tris),
        }
    }
    parts
}

/// The originals paint wheel arches black on a flat side. Push that area in behind the wheel and
/// close the gap with a wall along the drawn arch.
fn wheel_well(hole: &Split, world: Mat4, arches: &[Arch]) -> Vec<[SmoothCorner; 3]> {
    let back = world.inverse();
    let push = |c: SmoothCorner| {
        let p = world.transform_point3(c.pos);
        let Some(arch) = arches
            .iter()
            .max_by(|a, b| a.depth(p).total_cmp(&b.depth(p)))
        else {
            return c;
        };
        let w = arch.center;
        let deep = (w.x.abs() - 0.62 * w.y).max(0.1).min(p.x.abs());
        SmoothCorner {
            pos: back.transform_point3(Vec3::new(deep * p.x.signum(), p.y, p.z)),
            ..c
        }
    };
    let mut out: Vec<_> = hole.inside.iter().map(|t| t.map(push)).collect();
    for [a, b] in &hole.border {
        let (c, d) = (push(*a), push(*b));
        let normal = (b.pos - a.pos).cross(c.pos - a.pos).normalize_or_zero();
        let [a, b, c, d] = [*a, *b, c, d].map(|c| SmoothCorner { normal, ..c });
        out.push([a, b, c]);
        out.push([b, d, c]);
    }
    out
}

/// Compares the result with its source (`outline` is the allowed share of change) and refuses anything torn or out of shape.
pub fn check(name: &str, before: &[Tri], after: &Smooth, size: f32, outline: f32) -> Result<()> {
    let fail = |why: String| Err(RemasterError::Unsuitable(format!("{name}: {why}")));
    let old: Vec<[Vec3; 3]> = before.iter().map(|t| t.c.map(|c| c.pos)).collect();
    let new: Vec<[Vec3; 3]> = after.tris.iter().map(|t| t.map(|c| c.pos)).collect();
    if !new.iter().flatten().all(|p| p.is_finite()) {
        return fail("a point is not finite".into());
    }
    let bounds = |t: &[[Vec3; 3]]| {
        t.iter()
            .flatten()
            .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), p| {
                (lo.min(*p), hi.max(*p))
            })
    };
    let ((a0, a1), (b0, b1)) = (bounds(&old), bounds(&new));
    let grown = (a0 - b0).abs().max((a1 - b1).abs()).max_element();
    if grown > size * 0.02 + 0.03 {
        return fail(format!("bounds moved by {grown:.3} m"));
    }
    let silhouette = silhouette_error(&old, &new);
    if silhouette > outline {
        return fail(format!("outline differs by {:.0}%", silhouette * 100.0));
    }
    let (was, is) = (
        open_edge_length(old.iter().copied()),
        open_edge_length(new.iter().copied()),
    );
    if is > was * 1.15 + size * 0.08 {
        return fail(format!("open edges grew from {was:.2} m to {is:.2} m"));
    }
    Ok(())
}
