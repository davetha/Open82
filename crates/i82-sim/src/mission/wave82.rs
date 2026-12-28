use super::{
    wave66::triangle,
    wave79::{BASE, x_radius},
    wave80::two_anchors,
    *,
};
use crate::{FIXED_DT, vehicle::resolve_vehicle_pair, world::make_mesh_collider};
use glam::DVec3;

fn faces(v: &VehicleState, axis: DVec3) -> (f64, f64) {
    let project = |p: Vec3| (v.rotation * p).as_dvec3().dot(axis);
    let center = project(v.spec.bbox_center);
    let radius = project(Vec3::X).abs() * f64::from(v.spec.half_width - 0.06)
        + project(Vec3::Y).abs() * f64::from(v.spec.bbox_max.y - v.spec.bbox_min.y) * 0.5
        + project(Vec3::Z).abs() * f64::from(v.spec.half_length - 0.12);
    (center - radius, center + radius)
}

#[derive(Debug, Clone, Copy)]
enum Tilt {
    Single,
    Neighbors,
    Symmetric,
    Asymmetric,
    Triple,
    Quad,
    BankedEnds,
    PitchedEnds,
    LongQuad,
}

#[derive(Debug, Clone, Copy)]
enum Compression {
    Single,
    FixedOrder,
    Alternating,
    Changing,
    Irregular,
    Wide { seed: u32, tilt: Tilt },
}

#[test]
fn wave82_oblique_anchors() {
    for coord in [2024., 2038., 2049.] {
        oblique_anchors(
            Vec3::new(coord, 12., coord),
            Quat::from_rotation_y(-0.125),
            Compression::Single,
        );
    }
}

#[test]
fn wave83_z_dominant_anchors() {
    for x in [0.099_f32, 0.0999999, 0.1000001, 0.101] {
        let yaw = Quat::from_rotation_y(-x.acos());
        let n = (yaw * Vec3::X).normalize();
        assert_eq!(n.x < 0.1, x < 0.1);
        for (bx, bz) in [(2024., 2049.), (2049., 2024.), (2049., 2049.)] {
            oblique_anchors(Vec3::new(bx, 12., bz), yaw, Compression::Single);
        }
    }
}

#[test]
fn wave84_negative_minor_anchors() {
    negative_minor_anchors(false, Compression::Single);
}

#[test]
fn wave85_reversed_anchors_at_boundary() {
    negative_minor_anchors(true, Compression::Single);
}

#[test]
fn wave86_rolled_pivot_recompression() {
    negative_minor_anchors(true, Compression::FixedOrder);
}

#[test]
fn wave87_alternating_rolled_pivot() {
    negative_minor_anchors(true, Compression::Alternating);
}

#[test]
fn wave88_multi_axis_rolled_pivot() {
    negative_minor_anchors(true, Compression::Changing);
}

#[test]
fn wave89_irregular_rolled_pivot() {
    negative_minor_anchors(true, Compression::Irregular);
}

#[test]
fn wave90_wide_ratio_pivot() {
    wide_ratios(Tilt::Single);
}

#[test]
fn wave91_rolled_neighbors() {
    wide_ratios(Tilt::Neighbors);
}

#[test]
fn wave92_angled_neighbors() {
    wide_ratios(Tilt::Symmetric);
}

#[test]
fn wave93_asymmetric_neighbors() {
    wide_ratios(Tilt::Asymmetric);
}

#[test]
fn wave94_three_rolled_neighbors() {
    wide_ratios(Tilt::Triple);
}

#[test]
fn wave95_skew_bunkers_four_rolled_neighbors() {
    wide_ratios(Tilt::Quad);
}

#[test]
fn wave96_skew_bunkers_banked_ends() {
    wide_ratios(Tilt::BankedEnds);
}

#[test]
fn wave97_pitched_ends() {
    wide_ratios(Tilt::PitchedEnds);
}

#[test]
fn wave96_long_skew_bunkers() {
    wide_ratios(Tilt::LongQuad);
}

fn wide_ratios(tilt: Tilt) {
    let angled = matches!(
        tilt,
        Tilt::Symmetric
            | Tilt::Asymmetric
            | Tilt::Triple
            | Tilt::Quad
            | Tilt::BankedEnds
            | Tilt::PitchedEnds
            | Tilt::LongQuad
    );
    std::thread::scope(|scope| {
        for seed in [90, 0x1234_5678, 0xdead_beef] {
            for ratio in if matches!(
                tilt,
                Tilt::Quad | Tilt::BankedEnds | Tilt::PitchedEnds | Tilt::LongQuad
            ) {
                [25.3, 27.7, 29.4, 30.1]
            } else if matches!(tilt, Tilt::Triple) {
                [30.7, 31.9, 32.1, 33.3]
            } else if angled {
                [19.3, 20.7, 49.3, 50.7]
            } else {
                [2., 4., 20., 50.]
            } {
                if matches!(tilt, Tilt::LongQuad | Tilt::PitchedEnds) && ratio != 27.7 {
                    continue;
                }
                let run = move || {
                    let minor = -1. / f32::hypot(ratio, 1.);
                    println!("wide {seed} {ratio}");
                    run_minor(true, Compression::Wide { seed, tilt }, minor);
                };
                if angled {
                    scope.spawn(run);
                } else {
                    run();
                }
            }
        }
    });
}

fn negative_minor_anchors(reversed: bool, mode: Compression) {
    for minor in [-0.099_f32, -0.0999998, -0.1000002, -0.101] {
        run_minor(reversed, mode, minor);
    }
}

fn run_minor(reversed: bool, mode: Compression, minor: f32) {
    for x_major in [false, true] {
        let yaw = orientation(minor, x_major, reversed);
        let n = (yaw * Vec3::X).normalize();
        let component = if x_major { n.z } else { n.x };
        assert_eq!(component < -0.1, minor < -0.1);
        assert!(component < 0.);
        assert_eq!((if x_major { n.x } else { n.z }) < 0., reversed);
        let scale = if matches!(mode, Compression::Wide { .. }) {
            -10. * minor
        } else {
            1.
        };
        for offset in [2024., 2048. + 0.75 * scale, 2048. + 1.5 * scale] {
            let base = if x_major {
                Vec3::new(2040., 12., offset)
            } else {
                Vec3::new(offset, 12., 2040.)
            };
            if matches!(
                mode,
                Compression::Changing | Compression::Irregular | Compression::Wide { .. }
            ) {
                let other = Vec3::new(base.z, base.y, base.x);
                let turned = orientation(minor, !x_major, reversed);
                if matches!(mode, Compression::Irregular | Compression::Wide { .. }) {
                    compress(&wide_frames(base, yaw, other, turned), mode);
                    continue;
                }
                compress(
                    &[
                        (base, yaw, 0.08),
                        (base, yaw, -0.04),
                        (other, turned, -0.08),
                        (other, turned, 0.06),
                    ],
                    mode,
                );
            } else {
                oblique_anchors(base, yaw, mode);
            }
        }
    }
}

fn wide_frames(base: Vec3, yaw: Quat, other: Vec3, turned: Quat) -> [(Vec3, Quat, f32); 8] {
    [
        (base, yaw, 0.08),
        (base, yaw, -0.04),
        (base, yaw, -0.08),
        (base, yaw, 0.06),
        (other, turned, 0.035),
        (other, turned, -0.065),
        (other, turned, 0.075),
        (other, turned, -0.055),
    ]
}

#[test]
fn wave99_mirrored_compressions() {
    mirrored_compressions(4., Schedule::Original);
}

#[test]
fn wave100_wide_roof() {
    mirrored_compressions(6., Schedule::Original);
}

#[test]
fn wave101_equal_count_pairs() {
    for width in [4., 6.] {
        mirrored_compressions(width, Schedule::Balanced);
    }
}

#[derive(Clone, Copy, Debug)]
enum Schedule {
    Original,
    Balanced,
    Adjacent,
    FirstSeen,
}

#[test]
fn wave102_clipped_ordering() {
    for order in [Schedule::Adjacent, Schedule::FirstSeen] {
        mirrored_compressions(4., order);
    }
}

fn mirrored_compressions(half_width: f32, order: Schedule) {
    // Wave 98 peak car 8 in each tilt, at the first slack. Reflect the
    // sequence of row axes in x=z, keeping the RNG and local tilts fixed.
    let minor = -1. / f32::hypot(27.7, 1.);
    for (tilt, seed, offset, reverse) in [
        (Tilt::BankedEnds, 90, 2024., false),
        (Tilt::PitchedEnds, 0x1234_5678, 2048. - 7.5 * minor, true),
    ] {
        for mirrored in [false, true] {
            let base = Vec3::new(2040., 12., offset);
            let other = Vec3::new(offset, 12., 2040.);
            let yaw = orientation(minor, true, true);
            let turned = orientation(minor, false, true);
            let frames = if mirrored {
                wide_frames(other, turned, base, yaw)
            } else {
                wide_frames(base, yaw, other, turned)
            };
            compress_cases(
                &frames,
                Compression::Wide { seed, tilt },
                Some((reverse, half_width, order)),
            );
        }
    }
}

fn orientation(minor: f32, x_major: bool, reversed: bool) -> Quat {
    let yaw = Quat::from_rotation_y(if x_major {
        -minor.asin()
    } else {
        -minor.acos()
    });
    // Reflect without rounding an angle near pi across the threshold.
    match (reversed, x_major) {
        (true, true) => Quat::from_xyzw(0., yaw.w, 0., yaw.y),
        (true, false) => yaw.conjugate(),
        _ => yaw,
    }
}

fn oblique_anchors(base: Vec3, yaw: Quat, mode: Compression) {
    compress(&[(base, yaw, 0.08)], mode);
}

struct Row {
    initial: crate::SimSession,
    base: Vec3,
    yaw: Quat,
    axis: DVec3,
    length: f32,
    spare: f64,
    half_width: f32,
}

impl Row {
    fn gap(&self, a: &VehicleState, b: &VehicleState) -> f64 {
        let axis = self.axis;
        (b.position.as_dvec3() - a.position.as_dvec3()).dot(axis) + faces(b, axis).0
            - faces(a, axis).1
    }
    fn check_clearance(&self, v: &VehicleState, clipped: bool) -> f32 {
        let mut gap = f32::INFINITY;
        let (base, yaw, length) = (self.base, self.yaw, self.length);
        let local = yaw.inverse() * (v.position - base);
        assert!(
            local.z.abs()
                < if clipped {
                    self.half_width
                } else {
                    length * 0.5
                },
            "{local:?}"
        );
        let (lo, hi) = (v.spec.bbox_min, v.spec.bbox_max);
        for x in [lo.x, hi.x] {
            for z in [lo.z, hi.z] {
                let point = |y| local + yaw.inverse() * (v.rotation * Vec3::new(x, y, z));
                let top = point(hi.y);
                if self.half_width > 4. {
                    assert!(top.z.abs() <= self.half_width);
                }
                gap = gap.min(hi.y + 0.02 - 0.006 * top.x - top.y);
                assert!(
                    point(lo.y).y >= 0.
                        && (clipped && top.z.abs() > self.half_width
                            || top.y <= hi.y + 0.02 - 0.006 * top.x),
                    "car {} low {} roof {} local {local:?}",
                    v.id,
                    point(lo.y).y,
                    hi.y + 0.02 - 0.006 * top.x - top.y
                );
            }
        }
        gap
    }
    // Once a corner overhangs the finite taper (wave79::bunker_chain_at),
    // the worst covered point can be the intersection of two edges. Keep
    // checking the unbounded plane for penetration at every corner too.
    fn covered_gap(&self, v: &VehicleState) -> f32 {
        let inverse = self.yaw.inverse();
        let origin = inverse * (v.position - self.base);
        let (lo, hi) = (v.spec.bbox_min, v.spec.bbox_max);
        let points = [(lo.x, lo.z), (lo.x, hi.z), (hi.x, hi.z), (hi.x, lo.z)]
            .map(|(x, z)| origin + inverse * (v.rotation * Vec3::new(x, hi.y, z)));
        let mut gap = f32::INFINITY;
        let mut check = |p: Vec3| {
            assert!((-2. ..=24.).contains(&p.x));
            gap = gap.min(hi.y + 0.02 - 0.006 * p.x - p.y);
        };
        let mut a = points[3];
        for b in points {
            if b.z.abs() <= self.half_width {
                check(b);
            }
            for z in [-self.half_width, self.half_width] {
                if (a.z < z) != (b.z < z) {
                    check(a.lerp(b, (z - a.z) / (b.z - a.z)));
                }
            }
            a = b;
        }
        assert!(gap.is_finite());
        gap
    }

    fn new(
        base: Vec3,
        yaw: Quat,
        banks: [f32; 6],
        pitches: [f32; 2],
        angles: [(f32, f32); 2],
        rolled: bool,
        (i, half_width): (usize, f32),
    ) -> Self {
        let pivot_index = if rolled { 5 } else { 4 };
        let axis = (yaw * Vec3::X).as_dvec3().normalize();
        let (major, minor) = if axis.x.abs() > axis.z.abs() {
            (0, 2)
        } else {
            (2, 0)
        };
        let (mut initial, _, _, length) = two_anchors(BASE, i as f32 * 0.00025);
        // Keep the same nominal slack even when the projected width changes.
        let [roll, neighbor_roll, third, fourth, left_end, right_end] = banks;
        let pivot_car = &mut initial.vehicles[5];
        let old = x_radius(pivot_car);
        // Trade a quarter of the bank for pitch to fit all four corners
        // between the deck and the tapered roof at the witness height.
        let tilt = |(heading, pitch), bank| {
            Quat::from_rotation_y(heading)
                * Quat::from_rotation_x(pitch)
                * Quat::from_rotation_z(if pitch == 0. { bank } else { bank * 0.75 })
        };
        pivot_car.rotation = tilt(angles[0], roll);
        let mut shift = 2. * (x_radius(pivot_car) - old);
        if neighbor_roll != 0. {
            let neighbor = &mut initial.vehicles[4];
            let old = x_radius(neighbor);
            neighbor.rotation = tilt(angles[1], neighbor_roll);
            shift += 2. * (x_radius(neighbor) - old);
        }
        if third != 0. {
            let sign = angles[0].0.signum();
            let left = if fourth == 0. {
                Quat::from_rotation_y(sign * 0.003)
            } else {
                tilt((sign * 0.010, -angles[1].1), fourth)
            };
            for (j, rotation) in [
                (3, left),
                (6, tilt((-sign * 0.012, -angles[0].1), third)),
                (7, Quat::from_rotation_y(-sign * 0.005)),
            ] {
                let v = &mut initial.vehicles[j];
                let old = x_radius(v);
                v.rotation = rotation;
                shift += 2. * (x_radius(v) - old);
            }
        }
        if fourth != 0. {
            // Fixed, unequal headings in the row frame. Only the inner
            // face of each bunker contributes to the required span.
            for (j, heading) in [(0, 0.003), (9, -0.005)] {
                let bunker = &mut initial.vehicles[j];
                let inner = |v: &VehicleState| {
                    let (lo, hi) = faces(v, DVec3::X);
                    if j == 0 { hi } else { -lo }
                };
                let old = inner(bunker);
                bunker.rotation = Quat::from_rotation_y(heading);
                shift += (inner(bunker) - old) as f32;
            }
        }
        for ((j, bank), pitch) in [(1, left_end), (8, right_end)].into_iter().zip(pitches) {
            if bank != 0. {
                let v = &mut initial.vehicles[j];
                let old = x_radius(v);
                v.rotation = tilt((0., pitch), bank);
                shift += 2. * (x_radius(v) - old);
            }
        }
        // Yaw adds the projection of the longitudinal half-axis.
        for v in &initial.vehicles[3..=7] {
            shift += 2. * v.forward().x.abs() * (v.spec.half_length - 0.12);
        }
        for v in &mut initial.vehicles[8..=9] {
            v.position.x += shift;
        }
        let reversed = axis[major] < 0.;
        // Transform around the moving car to avoid rounding a translated
        // anchor first and missing the grid boundary by one spacing.
        let pivot = if reversed {
            initial.vehicles[pivot_index].position
        } else {
            BASE
        };
        let mut origin = base + yaw * (pivot - BASE);
        if reversed {
            origin[major] = 2048.;
        }
        let world = |p: Vec3| origin + yaw * (p - pivot);
        let base = world(BASE);
        for mesh in &mut initial.world.mesh_colliders {
            // Widen the physical panel before the same pivot transform
            // and world-coordinate rounding as the original fixture.
            let vertex = |mut p: Vec3| {
                if mesh.name == "taper" {
                    p.z = BASE.z + half_width.copysign(p.z - BASE.z);
                }
                world(p)
            };
            let tris = mesh
                .floor_tris
                .iter()
                .map(|t| triangle(vertex(t.a), vertex(t.b), vertex(t.c)))
                .collect();
            *mesh =
                make_mesh_collider(None, mesh.name.clone(), mesh.is_support, tris, vec![]).unwrap();
        }
        for v in &mut initial.vehicles {
            let velocity = yaw * v.velocity;
            v.reset_at(world(v.position), yaw * v.rotation);
            v.velocity = velocity;
        }
        if reversed {
            let car = &initial.vehicles[pivot_index];
            if rolled {
                assert!(car.up().y < 1.);
            }
            let x = car.position[major];
            assert_eq!(x, 2048.);
            assert_ne!(car.velocity[major], 0.);
            assert_eq!(x.next_up() - x, 2. * (x - x.next_down()));
        }
        let mut row = Self {
            initial,
            base,
            yaw,
            axis,
            length,
            spare: 0.,
            half_width,
        };
        // Construct a witness in projected coordinates. Search the neighbouring
        // minor coordinates and round outward along the signed dominant axis.
        let mut witness = row.initial.vehicles[..10].to_vec();
        for j in 1..9 {
            let prev = &witness[j - 1];
            let bound = prev.position.as_dvec3().dot(axis) + faces(prev, axis).1
                - faces(&witness[j], axis).0;
            let center = base.as_dvec3() + axis * (bound - base.as_dvec3().dot(axis));
            let start = center[minor] as f32;
            let reach = if reversed { 64 } else { 8 };
            let point = (-reach..=reach)
                .map(|k| {
                    let mut point = base.with_y(base.y - 0.15);
                    point[minor] = f32::from_bits(start.to_bits().wrapping_add_signed(k));
                    let required = (bound - f64::from(point[minor]) * axis[minor]) / axis[major];
                    let rounded = required as f32;
                    point[major] = if reversed && f64::from(rounded) > required {
                        rounded.next_down()
                    } else if !reversed && f64::from(rounded) < required {
                        rounded.next_up()
                    } else {
                        rounded
                    };
                    point
                })
                .min_by(|a, b| a.as_dvec3().dot(axis).total_cmp(&b.as_dvec3().dot(axis)))
                .unwrap();
            witness[j].position = point;
        }
        if axis[minor] < 0. {
            // Require the grid change inside the moving row, away from
            // either bunker. The negative component runs down the grid.
            let (lo, hi) = if rolled {
                (6, 4)
            } else if reversed {
                (5, 3)
            } else {
                (3, 5)
            };
            assert!(witness[lo].position[major] < 2048. && witness[hi].position[major] > 2048.);
            if base[minor] > 2048. {
                assert!(witness[1].position[minor] > 2048. && witness[8].position[minor] < 2048.);
            }
        }
        for v in &witness[1..9] {
            row.check_clearance(v, false);
        }
        let spare = witness
            .windows(2)
            .map(|p| row.gap(&p[0], &p[1]))
            .fold(f64::INFINITY, f64::min);

        assert!(spare >= 0., "{base:?} {axis:?} {i} {spare}");
        row.spare = spare;
        row
    }
}

#[derive(Clone, Copy, Default)]
struct Travel {
    net: f64,
    path: f64,
    peak: f64,
}

impl Travel {
    fn add(&mut self, delta: f64) {
        self.net += delta;
        self.path += delta.abs();
        self.peak = self.peak.max(self.net.abs());
    }
}

// Independent SAT witness for a skew pair. Two projected row intervals
// may intersect even though a tilted face or edge separates the boxes.
fn separating_gap(a: &VehicleState, b: &VehicleState) -> f64 {
    let axes = |v: &VehicleState| [Vec3::X, Vec3::Y, Vec3::Z].map(|d| (v.rotation * d).as_dvec3());
    let (aa, bb) = (axes(a), axes(b));
    let edges = aa.into_iter().flat_map(|x| bb.map(|y| x.cross(y)));
    aa.into_iter()
        .chain(bb)
        .chain(edges)
        .filter(|n| n.length_squared() > 1e-20)
        .map(|n| {
            let n = n.normalize();
            let d = (b.position.as_dvec3() - a.position.as_dvec3()).dot(n);
            let (al, ah) = faces(a, n);
            let (bl, bh) = faces(b, n);
            (d + bl - ah).max(al - d - bh)
        })
        .fold(f64::NEG_INFINITY, f64::max)
}

fn compress(frames: &[(Vec3, Quat, f32)], mode: Compression) {
    compress_cases(frames, mode, None);
}

fn compress_cases(
    frames: &[(Vec3, Quat, f32)],
    mode: Compression,
    extended_order: Option<(bool, f32, Schedule)>,
) {
    let axis = (frames[0].1 * Vec3::X).abs();
    let ratio = axis.x.max(axis.z) / axis.x.min(axis.z);
    let (cycles, alternate) = match mode {
        Compression::Single => (1, false),
        Compression::FixedOrder => (8, false),
        Compression::Alternating | Compression::Changing => (32, true),
        Compression::Irregular => (160, true),
        Compression::Wide {
            tilt: Tilt::BankedEnds | Tilt::PitchedEnds,
            ..
        } if (ratio - 27.7).abs() < 0.01 => (
            if extended_order.is_some() {
                10240
            } else {
                5120
            },
            true,
        ),
        Compression::Wide {
            tilt: Tilt::LongQuad | Tilt::BankedEnds,
            ..
        } => (1280, true),
        Compression::Wide {
            tilt: Tilt::Quad, ..
        } => (640, true),
        Compression::Wide {
            tilt: Tilt::Asymmetric,
            ..
        } => (768, true),
        Compression::Wide {
            tilt: Tilt::Symmetric | Tilt::Triple,
            ..
        } => (512, true),
        Compression::Wide { .. } => (256, true),
    };
    // Use the same irregular sequence for both traversal orders and all slacks.
    let irregular = matches!(mode, Compression::Irregular | Compression::Wide { .. });
    let mut seed = match mode {
        Compression::Wide { seed, .. } => seed,
        _ => 89,
    };
    let mut sequence = (0..cycles)
        .map(|cycle| {
            if irregular && cycle != 0 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 29) as usize
            } else {
                cycle % frames.len()
            }
        })
        .collect::<Vec<_>>();
    if matches!(extended_order, Some((_, _, Schedule::Balanced))) {
        // Match the seeded history as closely as possible. Pair each
        // surplus occurrence with a missing frame, spreading the changes
        // evenly over the source frame's occurrences. Keep frame zero.
        let mut totals = [0usize; 8];
        for &frame in &sequence {
            totals[frame] += 1;
        }
        let mut missing = (0..8).flat_map(|f| (totals[f]..1280).map(move |_| f));
        let mut counts = [0; 8];
        let mut error = [0; 8];
        for frame in &mut sequence {
            let n = totals[*frame];
            error[*frame] += n.saturating_sub(1280);
            if error[*frame] >= n {
                error[*frame] -= n;
                *frame = missing.next().unwrap();
            }
            counts[*frame] += 1;
        }
        assert_eq!(missing.next(), None);
        assert_eq!(sequence[0], 0);
        assert_eq!(counts, [1280; 8]);
    }
    let clipped = matches!(
        extended_order,
        Some((_, _, Schedule::Adjacent | Schedule::FirstSeen))
    );
    if clipped {
        // First occurrence fixes the order, with absent indices appended
        // in ascending order. Adjacent also consumes the opposite yaw.
        let adjacent = matches!(extended_order, Some((_, _, Schedule::Adjacent)));
        for block in sequence.chunks_exact_mut(8) {
            let input: [usize; 8] = (*block).try_into().unwrap();
            let mut seen = [false; 8];
            let mut out = block.iter_mut();
            for f in input.into_iter().chain(0..8) {
                if !seen[f] {
                    *out.next().unwrap() = f;
                    seen[f] = true;
                    if adjacent {
                        *out.next().unwrap() = f ^ 1;
                        seen[f ^ 1] = true;
                    }
                }
            }
            assert_eq!(out.next(), None);
        }
        assert_eq!(sequence[0], 0);
    }
    // At 2:1 and 4:1 the last placement has no grid witness at
    // 0.25 mm. Start one increment higher and keep 20 feasible slacks.
    let (base, yaw, _) = frames[0];
    let axis = (yaw * Vec3::X).abs();
    let tilt = match mode {
        Compression::Wide { tilt, .. } => Some(tilt),
        _ => None,
    };
    let ends = matches!(tilt, Some(Tilt::BankedEnds | Tilt::PitchedEnds));
    let long = ends || matches!(tilt, Some(Tilt::LongQuad));
    let quad = long || matches!(tilt, Some(Tilt::Quad));
    let triple = quad || matches!(tilt, Some(Tilt::Triple));
    let asymmetric = triple || matches!(tilt, Some(Tilt::Asymmetric));
    let angled = asymmetric || matches!(tilt, Some(Tilt::Symmetric));
    let wide = tilt.is_some();
    let neighbors = wide && !matches!(tilt, Some(Tilt::Single));
    let first = if wide
        && axis.x.min(axis.z) > 0.2
        && base.x.max(base.z) > 2048. + 10. * axis.x.min(axis.z)
    {
        2
    } else {
        1
    };
    for i in first..first + if extended_order.is_some() { 1 } else { 20 } {
        let setups = frames
            .iter()
            .enumerate()
            .map(|(frame, &(base, yaw, roll))| {
                // Offset the second roll by three frames to exercise
                // both matching and opposing tilt on each major axis.
                let neighbor = if neighbors {
                    frames[(frame + 3) % frames.len()].2
                } else {
                    0.
                };
                let angles = if angled {
                    let yaw_sign = [-1., 1.][frame % 2];
                    let pitch_sign = [-1., 1.][frame / 2 % 2];
                    if asymmetric {
                        // Swap the larger yaw on each bank pair. Vary pitch
                        // independently so the two noses also tilt together.
                        let a = 0.012 + 0.004 * pitch_sign;
                        let b = 0.012 - 0.004 * pitch_sign;
                        [
                            (yaw_sign * a, pitch_sign * 0.006),
                            (-yaw_sign * b, yaw_sign * 0.004),
                        ]
                    } else {
                        let (y, p) = (yaw_sign * 0.012, pitch_sign * 0.006);
                        [(y, p), (-y, -p)]
                    }
                } else {
                    [(0., 0.); 2]
                };
                let third = if triple {
                    frames[(frame + 5) % frames.len()].2
                } else {
                    0.
                };
                let fourth = if quad {
                    frames[(frame + 6) % frames.len()].2
                } else {
                    0.
                };
                // Limit the roll to 0.05 rad at the low end of the
                // tapered roof. The witness must fit before solving.
                let [left, right] = if ends {
                    [1, 7].map(|k| frames[(frame + k) % frames.len()].2 * 0.625)
                } else {
                    [0.; 2]
                };
                Row::new(
                    base,
                    yaw,
                    [roll, neighbor, third, fourth, left, right],
                    if matches!(tilt, Some(Tilt::PitchedEnds)) {
                        angles.map(|(_, pitch)| pitch)
                    } else {
                        [0.; 2]
                    },
                    angles,
                    cycles > 1,
                    (i, extended_order.map_or(4., |(_, width, _)| width)),
                )
            })
            .collect::<Vec<_>>();
        for reverse_first in [false, true] {
            if extended_order.is_some_and(|(order, _, _)| order != reverse_first) {
                continue;
            }
            let origin = setups[0].base;
            let mut contributions = std::collections::BTreeMap::new();
            let mut signed_grid = [[0_f64; 2]; 2];
            let mut sim = setups[0].initial.clone();
            let mut drift = [0_f64; 8];
            let mut settled = [0.; 8];
            let mut rounding = [Travel::default(); 8];
            let mut steering = [Travel::default(); 8];
            let mut grid = [Travel::default(); 8];
            let mut solver = [Travel::default(); 8];
            let mut combined = [Travel::default(); 8];
            let mut roof = f32::INFINITY;
            let mut roofs = [f32::INFINITY; 8];
            let mut plane = f32::INFINITY;
            let mut overhangs = 0;
            let mut low = (0, 0);
            let mut min_gap = f64::INFINITY;
            for (cycle, &frame) in sequence.iter().enumerate() {
                let row = &setups[frame];
                let initial = &row.initial;
                let (base, axis, spare) = (row.base, row.axis, row.spare);
                let end = initial.vehicles[9].position;
                let lateral = DVec3::new(-axis.z, 0., axis.x);
                if cycle > 0 && setups.len() > 1 {
                    let previous = &setups[sequence[cycle - 1]];
                    // Carry the already separated side branch in row coordinates.
                    if row.yaw != previous.yaw {
                        let rotate = row.yaw * previous.yaw.inverse();
                        for v in &mut sim.vehicles[10..] {
                            v.position = base + rotate * (v.position - previous.base);
                            v.rotation = rotate * v.rotation;
                            v.velocity = rotate * v.velocity;
                            v.angular_velocity = rotate * v.angular_velocity;
                        }
                    }
                    sim.vehicles[..10].clone_from_slice(&initial.vehicles[..10]);
                    sim.world.clone_from(&initial.world);
                }
                let rev = reverse_first ^ (alternate && cycle % 2 == 1);
                if cycle > 0 {
                    // Reapply the original axial compression, retaining the
                    // transverse displacement from every preceding solve.
                    for (j, offset) in drift.iter().enumerate() {
                        let original = &initial.vehicles[j + 1];
                        let car = &mut sim.vehicles[j + 1];
                        car.position = (original.position.as_dvec3() + lateral * *offset).as_vec3();
                        car.velocity = original.velocity;
                        car.angular_velocity = Vec3::ZERO;
                    }
                }
                // Measure the actual stored input before the solver moves it.
                let lateral_offset = |j: usize, v: &VehicleState| {
                    (v.position.as_dvec3() - initial.vehicles[j + 1].position.as_dvec3())
                        .dot(lateral)
                };
                let input =
                    std::array::from_fn::<_, 8, _>(|j| lateral_offset(j, &sim.vehicles[j + 1]));
                if extended_order.is_some() && cycle > 0 {
                    sim.vehicles[7].pair_steps = Some(Vec::new());
                }
                let before = sim.vehicles[7].position.as_dvec3();
                if rev {
                    sim.vehicles.reverse();
                }
                sim.resolve_vehicle_collisions(FIXED_DT);
                if rev {
                    sim.vehicles.reverse();
                }
                for j in [0, 9] {
                    assert_eq!(sim.vehicles[j].position, initial.vehicles[j].position);
                    assert_eq!(sim.vehicles[j].velocity, Vec3::ZERO);
                    assert_eq!(sim.vehicles[j].rotation, initial.vehicles[j].rotation);
                    assert_eq!(sim.vehicles[j].angular_velocity, Vec3::ZERO);
                }
                for (min, v) in roofs.iter_mut().zip(&sim.vehicles[1..9]) {
                    let gap = row.check_clearance(v, clipped);
                    if gap < plane {
                        plane = gap;
                        low = (cycle + 1, v.id);
                    }
                    if gap < 0. && overhangs == 0 {
                        println!(
                            "first negative {} {} {gap} {}",
                            cycle + 1,
                            v.id,
                            row.covered_gap(v)
                        );
                    }
                    overhangs += usize::from(gap < 0.);
                    *min = min.min(if extended_order.is_some() {
                        row.covered_gap(v)
                    } else {
                        gap
                    });
                    roof = roof.min(*min);
                }
                let mut contacts = vec![];
                for (k, a) in sim.vehicles.iter().enumerate() {
                    for b in &sim.vehicles[k + 1..] {
                        if resolve_vehicle_pair(&mut a.clone(), &mut b.clone()).is_some() {
                            contacts.push((a.id, b.id));
                        }
                    }
                }
                let worst = sim.vehicles[..10]
                    .windows(2)
                    .enumerate()
                    .map(|(j, p)| {
                        if quad
                            || (triple && (2..=7).contains(&j))
                            || (angled && (3..=5).contains(&j))
                        {
                            separating_gap(&p[0], &p[1])
                        } else {
                            row.gap(&p[0], &p[1])
                        }
                    })
                    .fold(f64::INFINITY, f64::min);
                for (j, offset) in drift.iter_mut().enumerate() {
                    let previous = *offset;
                    *offset = lateral_offset(j, &sim.vehicles[j + 1]);
                    if cycle > 0 {
                        rounding[j].add(input[j] - previous);
                        let intent = sim.vehicles[j + 1]
                            .contact_sample
                            .pair_translation
                            .dot(lateral);
                        steering[j].add(intent);
                        grid[j].add(*offset - input[j] - intent);
                        if j == 6 && extended_order.is_some() {
                            // Project each coordinate of stored minus requested
                            // movement separately before splitting by sign.
                            let car = &sim.vehicles[j + 1];
                            // Separate ordinary f32 multiply/add error from the
                            // extra movement selected by project_supported.
                            let mut measured = [0.; 3];
                            for step in car.pair_steps.as_ref().unwrap() {
                                assert_eq!(step.other, 7);
                                let key = (step.supported, frame % 2);
                                let sums = contributions.entry(key).or_insert([0.; 4]);
                                sums[0] += 1.;
                                for (k, d) in [
                                    step.requested,
                                    step.nearest - step.requested,
                                    step.stored - step.nearest,
                                ]
                                .into_iter()
                                .enumerate()
                                {
                                    let v = d.dot(lateral);
                                    sums[k + 1] += v * 1000.;
                                    measured[k] += v;
                                }
                            }
                            assert!((measured[0] - intent).abs() < 1e-12);
                            assert!(
                                (measured.iter().sum::<f64>() - (*offset - input[j])).abs() < 1e-12
                            );
                            let residual = car.position.as_dvec3()
                                - before
                                - car.contact_sample.pair_translation;
                            let components = residual * lateral;
                            for (bins, value) in
                                signed_grid.iter_mut().zip([components.x, components.z])
                            {
                                bins[usize::from(value < 0.)] += value;
                            }
                            assert!(
                                (signed_grid.iter().flatten().sum::<f64>() - grid[j].net).abs()
                                    < 1e-12
                            );
                        }
                        solver[j].add(*offset - input[j]);
                        assert!((steering[j].net + grid[j].net - solver[j].net).abs() < 1e-12);
                        combined[j].add(*offset - previous);
                        assert!(
                            (rounding[j].net + solver[j].net - (*offset - settled[j])).abs()
                                < 1e-12
                        );
                        // Half a grid spacing on each horizontal coordinate.
                        assert!(
                            (input[j] - previous).abs() <= std::f64::consts::FRAC_1_SQRT_2 / 4096.
                        );
                    }
                }
                if cycle == 0 {
                    settled = drift;
                }
                let delta = std::array::from_fn::<_, 8, _>(|j| (drift[j] - settled[j]).abs());
                let peak = delta.into_iter().fold(0_f64, f64::max);
                let distance = combined.map(|v| v.path).into_iter().fold(0_f64, f64::max);
                min_gap = min_gap.min(worst);
                if !irregular {
                    println!(
                        "coord {base:?} {axis:?} i {i} rev {rev} cycle {cycle} end {end:?} witness {:.10} gap {:.10} drift {peak:.10} rolled {:.10} path {distance:.10} contacts {contacts:?}",
                        spare * 1000.,
                        worst * 1000.,
                        delta[4]
                    );
                }
                assert!(
                    worst >= 0. && contacts.is_empty(),
                    "{base:?} {axis:?} {i} {rev} {cycle} {frame} {worst} {contacts:?}"
                );
                // Exclude the initial physical shove from the side branch.
                if irregular {
                    if cycle == 127
                        || (long && matches!(cycle, 639 | 1279 | 2559 | 5119))
                        || cycle + 1 == cycles
                    {
                        let peaks = [rounding, solver, combined, steering, grid].map(|travel| {
                            [
                                travel.map(|v| v.peak).into_iter().fold(0., f64::max) * 1000.,
                                travel.map(|v| v.path).into_iter().fold(0., f64::max) * 1000.,
                            ]
                        });
                        if angled {
                            println!(
                                "angled {} {min_gap} {peaks:?} {mode:?} {} roof {roof}",
                                cycle + 1,
                                axis.x.abs().max(axis.z.abs()) / axis.x.abs().min(axis.z.abs())
                            );
                        } else {
                            println!("irregular {} {min_gap} {peaks:?}", cycle + 1);
                        }
                        let [frame, solve, total, _, _] = peaks;
                        if cycles >= 5120 {
                            if extended_order.is_some() {
                                println!(
                                    "grid8 {mode:?} {origin:?} {} {:?} plane {plane}",
                                    cycle + 1,
                                    signed_grid.map(|bins| bins.map(|v| v * 1000.))
                                );
                            }
                            if cycle + 1 == 10240 {
                                println!(
                                    "pair8 {mode:?} {origin:?} width {} {contributions:?}",
                                    row.half_width
                                );
                                if row.half_width > 4. {
                                    assert_eq!(roof, plane);
                                }
                            }
                            // Key by the initial placement, not the current
                            // rotated frame. Keep the same car at every cut.
                            for j in 0..8 {
                                println!(
                                    "trajectory {mode:?} {origin:?} {i} {reverse_first} {} {} {} {} {} {} {} {}",
                                    j + 2,
                                    cycle + 1,
                                    steering[j].net * 1000.,
                                    grid[j].net * 1000.,
                                    rounding[j].net * 1000.,
                                    combined[j].net * 1000.,
                                    combined[j].peak * 1000.,
                                    roofs[j] * 1e6
                                );
                            }
                            let (input_peak, input_path, bound, path) = match cycle + 1 {
                                128 => (115., 205., 250., 24500.),
                                640 => (115., 205., 750., 24500.),
                                1280 => (115., 205., 1000., 24500.),
                                2560 => (115., 205., 1250., 24500.),
                                5120 => (230., 410., 1550., 49000.),
                                10240 => (460., 820., 3100., 98000.),
                                _ => unreachable!(),
                            };
                            assert!(frame[0] < input_peak && frame[1] < input_path);
                            for travel in [solve, total] {
                                // Adjacency correlates heading with traversal. Only the
                                // two late cuts in this new control need more travel.
                                let peak_limit = match (extended_order, cycle + 1) {
                                    (Some((_, _, Schedule::Adjacent)), 5120) => 1900.,
                                    (Some((_, _, Schedule::Adjacent)), 10240) => 4050.,
                                    _ => bound,
                                };
                                assert!(travel[0] < peak_limit && travel[1] < path, "{travel:?}");
                            }
                            // Keep the original infinite-plane margin through
                            // every earlier checkpoint, even for overhangs.
                            if clipped {
                                println!(
                                    "clipped {extended_order:?} {mode:?} {origin:?} {} {low:?} {overhangs} {plane} {roof} {min_gap}",
                                    cycle + 1
                                );
                            } else if cycle < 5120 {
                                assert!(plane > 0.00049);
                            }
                            assert!(roof > 0.00049);
                        } else if long {
                            assert!(frame[0] < 70. && frame[1] < 101.);
                            let bound = match cycle + 1 {
                                128 => 250.,
                                640 => 750.,
                                _ => 1250.,
                            };
                            for travel in [solve, total] {
                                assert!(travel[0] < bound && travel[1] < 12400., "{travel:?}");
                            }
                        } else if quad {
                            assert!(frame[0] < 36. && frame[1] < 72.);
                            for travel in [solve, total] {
                                assert!(travel[0] < 600. && travel[1] < 6100., "{travel:?}");
                            }
                        } else if triple {
                            assert!(frame[0] < 32. && frame[1] < 62.);
                            for travel in [solve, total] {
                                assert!(travel[0] < 400. && travel[1] < 4800., "{travel:?}");
                            }
                        } else if asymmetric {
                            assert!(frame[0] < 45. && frame[1] < 92.);
                            for travel in [solve, total] {
                                assert!(travel[0] < 325. && travel[1] < 3200., "{travel:?}");
                            }
                        } else if angled {
                            assert!(frame[0] < 21. && frame[1] < 61.);
                            let bound = if axis.x.abs().min(axis.z.abs()) > 0.03 {
                                125.
                            } else {
                                325.
                            };
                            for travel in [solve, total] {
                                assert!(travel[0] < bound && travel[1] < 1700., "{travel:?}");
                            }
                        } else if wide {
                            let minor = axis.x.abs().min(axis.z.abs());
                            assert!(frame[0] < if neighbors { 13. } else { 17. } && frame[1] < 31.);
                            let (single, double) = if minor > 0.2 {
                                ((40., 121.), (37., 103.))
                            } else if minor > 0.03 {
                                ((117., 305.), (55., 301.))
                            } else {
                                ((72., 700.), (89., 705.))
                            };
                            let (peak, path) = if neighbors { double } else { single };
                            for travel in [solve, total] {
                                assert!(travel[0] < peak && travel[1] < path, "{travel:?}");
                            }
                        } else {
                            assert!(frame[0] < 10. && frame[1] < 21.);
                            assert!(solve[0] < 24. && solve[1] < 105.);
                            assert!(total[0] < 26. && total[1] < 97.);
                        }
                    }
                } else if frames.len() > 1 {
                    // Changing the projected width can restart lateral motion.
                    assert!(peak < 0.022 && distance < 0.039);
                } else {
                    assert!(peak < 0.012);
                    if alternate {
                        assert!(distance < 0.012);
                    }
                }
                let solved = sim.vehicles.clone();
                sim.resolve_vehicle_collisions(FIXED_DT);
                for (a, b) in sim.vehicles.iter().zip(solved) {
                    assert_eq!(a.position, b.position);
                    assert_eq!(a.velocity, b.velocity);
                    assert_eq!(a.angular_velocity, b.angular_velocity);
                }
            }
        }
    }
}
