use super::{
    wave64::parked_session,
    wave66::{deck, triangle},
    wave67::actor,
    wave73::{command, dual_gate},
    wave74::{query, rocket},
    wave75::{assert_clean, score, stage, transfer},
    *,
};
use crate::{FIXED_DT, PlayerCommand, world::make_mesh_collider};

#[test]
fn wave78_chain_under_leaf() {
    const BASE: Vec3 = Vec3::new(180., 12., 180.);
    for reverse in [false, true] {
        let mut sim = parked_session();
        deck(&mut sim.world, BASE, Quat::IDENTITY);
        let panel = |corners: [Vec3; 4], support| {
            let [a, b, c, d] = corners.map(|p| BASE + p);
            make_mesh_collider(
                None,
                "panel".into(),
                support,
                vec![triangle(a, b, c), triangle(c, d, a)],
                vec![],
            )
            .unwrap()
        };
        let step = 0.10;
        let ends = [(0., -4.), (0., 4.), (1., 4.), (1., -4.)];
        sim.world
            .mesh_colliders
            .push(panel(ends.map(|(u, z)| Vec3::new(1.21 + u, step, z)), true));
        let mut gate = dual_gate().0.world.gates.remove(0);
        gate.collider_idx = Some(2);
        gate.position = BASE + Vec3::X * 1.5;
        gate.hold_timer = Some(0.);
        gate.open_progress = 0.42;
        sim.world.gates.push(gate);
        sim.vehicles[0].reset_at(BASE, Quat::IDENTITY);
        let edge = |z| 1.25 + 0.03 * z;
        let height = |x, z, open| 1.46 + 0.18 * open - 0.04 * (x - 1.25) - 0.01 * z;
        let leaf = |open| {
            let mut m = panel(
                ends.map(|(u, z)| {
                    let x = edge(z) + u;
                    Vec3::new(x, height(x, z, open), z)
                }),
                false,
            );
            m.active = false;
            m
        };
        sim.world.mesh_colliders.push(leaf(0.42));
        sim.step(FIXED_DT, &PlayerCommand::default());
        let open = sim.world.gates[0].open_progress;
        assert!(open > 0.4 && open < 0.42 && !sim.world.mesh_colliders[2].active);
        sim.world.mesh_colliders[2] = leaf(open);
        let mut control = sim.clone();
        control.step(FIXED_DT, &PlayerCommand::default());
        let before = &control.vehicles[0];
        let width = 2. * (before.spec.half_width - 0.06);
        for i in 1..=2 {
            let mut car = sim.vehicles[0].clone();
            car.id += i;
            car.position.x -= i as f32 * (width - 0.35);
            car.velocity.x = 5. * i as f32;
            sim.vehicles.push(car);
            sim.vehicle_weapons.push(vec![]);
            sim.vehicle_specials.push(vec![]);
        }
        if reverse {
            sim.vehicles.reverse();
        }
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert!(sim.world.mesh_colliders[2].active);
        if reverse {
            sim.vehicles.reverse();
        }
        let lead = &sim.vehicles[0];
        let push = lead.position.x - before.position.x;
        let drop = before.position.y - lead.position.y;
        let mut floor = f32::INFINITY;
        let mut raised = f32::INFINITY;
        let mut roof = f32::INFINITY;
        // Pure pitch leaves each end face level across its width. The
        // roof gap is smallest on the right edge and affine along it.
        for (i, v) in sim.vehicles.iter().enumerate() {
            if i == 0 {
                assert_eq!(v.rotation * Vec3::X, Vec3::X);
            }
            let (lo, hi) = (v.spec.bbox_min, v.spec.bbox_max);
            for z in [lo.z, hi.z] {
                let corner = |x, y| v.position - BASE + v.rotation * Vec3::new(x, y, z);
                let bottom = corner(lo.x, lo.y);
                assert!(bottom.x < 1.21);
                floor = floor.min(bottom.y).min(corner(hi.x, lo.y).y);
                if i == 0 {
                    assert!(corner(hi.x, lo.y).x > 1.21);
                    raised = raised.min(bottom.y - step);
                    let p = corner(hi.x, hi.y);
                    assert!(p.x - push < edge(p.z) && p.x > edge(p.z) && p.x < edge(p.z) + 1.);
                    roof = roof.min(height(p.x, p.z, open) - p.y);
                }
            }
        }
        // Independently project both inset collision hulls onto world X.
        let interval = |v: &VehicleState| {
            let center = (v.position - BASE + v.rotation * v.spec.bbox_center).x;
            let r = (v.rotation * Vec3::X).x.abs() * width * 0.5
                + v.up().x.abs() * (v.spec.bbox_max.y - v.spec.bbox_min.y) * 0.5
                + v.forward().x.abs() * (v.spec.half_length - 0.12);
            (center - r, center + r)
        };
        let gaps = [0, 1].map(|i| interval(&sim.vehicles[i]).0 - interval(&sim.vehicles[i + 1]).1);
        println!(
            "reverse {reverse} push {push} drop {drop} floor {floor} step {raised} roof {roof} gaps {gaps:?}"
        );
        assert!(
            push > 0.3
                && drop > 0.02
                && floor >= 0.
                && raised >= 0.
                && (0.00045..0.00055).contains(&roof)
        );
        assert!(gaps.iter().all(|&g| g >= 0.));
        for pair in sim.vehicles.windows(2) {
            assert!(
                crate::vehicle::resolve_vehicle_pair(&mut pair[0].clone(), &mut pair[1].clone())
                    .is_none()
            );
        }
    }
}

#[test]
fn wave78_diversion() {
    diversion(false, None, false);
}

#[test]
fn wave79_boundary_diversion() {
    diversion(true, None, false);
}

#[test]
fn wave80_boundary_recross() {
    for phase in -2..=2 {
        diversion(true, Some([[phase; 2]; 2]), false);
    }
}

#[test]
fn wave81_independent_endpoints() {
    for left in -2..=2 {
        for right in -2..=2 {
            // First vary the two ends of each leaf independently, then
            // translate whole leaves independently. The diagonal is shared.
            diversion(true, Some([[left, right]; 2]), true);
            if left != right {
                diversion(true, Some([[left; 2], [right; 2]]), true);
            }
        }
    }
}

fn diversion(boundary: bool, phase: Option<[[i32; 2]; 2]>, tight: bool) {
    run_diversion(
        boundary,
        phase.map(|p| p.map(|ends| ends.map(|x| [x, -x]))),
        tight.then_some([342; 2]),
    );
}

#[test]
fn wave82_staggered_endpoints() {
    // Each bit independently selects the low or high half-spacing for
    // one coordinate. The alternate passage carries the final return.
    for mask in 0..256 {
        let phase = [0, 1].map(|g| {
            [0, 1].map(|i| {
                [0, 1].map(|axis| {
                    if mask & (1 << (4 * g + 2 * i + axis)) == 0 {
                        -2
                    } else {
                        2
                    }
                })
            })
        });
        for closures in [[341, 342], [342, 341], [343, 342]] {
            println!("mask {mask} closures {closures:?}");
            run_diversion(true, Some(phase), Some(closures));
        }
    }
}

// One base-five digit per independently varied coordinate.
fn quarter_phases<const N: usize>(mut code: i32) -> [[[i32; N]; 2]; 2] {
    std::array::from_fn(|_| {
        std::array::from_fn(|_| {
            std::array::from_fn(|_| {
                let phase = code % 5 - 2;
                code /= 5;
                phase
            })
        })
    })
}

#[test]
fn wave83_quarter_recross() {
    // Keep the jambs and full crowd. Vary each end independently along
    // the same X / -Z diagonal as the Wave 81 endpoint trials.
    for code in 0..5_i32.pow(4) {
        let phase = quarter_phases(code).map(|leaf| leaf.map(|[p]| [p, -p]));
        for closures in [[341, 342], [342, 341]] {
            run_diversion(true, Some(phase), Some(closures));
        }
    }
}

#[test]
fn wave83_closing_tips() {
    closing_tips(false);
}

#[test]
fn wave84_jamb_and_tip() {
    closing_tips(true);
}

fn stagger_closure(world: &mut crate::world::SimWorld, first: usize) {
    for (g, leaf) in world.gates.iter_mut().enumerate() {
        leaf.open_progress = 0.4 + (if first == g { 0.5 } else { 1.5 }) * 0.95 * FIXED_DT;
        leaf.hold_timer = Some(0.);
        world.mesh_colliders[g + 1].active = false;
    }
}

fn set_jambs(world: &mut crate::world::SimWorld, gate: Vec3, right: Vec3, gap: f32) {
    world.box_colliders.clear();
    let yaw = Quat::from_rotation_y(0.54);
    for (x, half) in [(-1.5 - gap, 0.5), (2.9, 1.9 - gap), (7.7 + gap, 0.5)] {
        let mut jamb = super::wave66::wall(gate + right * x, half, 0.15);
        jamb.rotation = yaw;
        jamb.inv_rotation = yaw.inverse();
        world.box_colliders.push(jamb);
    }
}

#[test]
fn wave85_narrow_jamb_strides() {
    use crate::pedestrian::PedestrianInput;
    let (mut sim, gate, right, forward, uphill) =
        super::wave73::dual_gate_at(Vec3::new(4057., 12., 4062.5));
    let world = &mut sim.world;
    const STRIDES: usize = 8;
    for gap in [1.0_f32, 1.05, 1.08, 1.09, 1.095, 1.099] {
        set_jambs(world, gate, right, gap);
        // Start inside both radii, halfway along the chord from the
        // centre plane to the tip's contact circle at mid-gap.
        let x = gap * 0.5;
        let z = 0.5 * (0.55 * 0.55 - x * x).sqrt();
        let mut minima = [f64::INFINITY; 3];
        let mut rechecks = 0;
        let mut failures = 0;
        let mut crossings = 0;
        for g in 0..2 {
            // Vary all four ideal coordinates of the approached leaf. The
            // other leaf enters this walk only as stored f32 geometry. Its
            // two extreme phases cover every rounding of each coordinate.
            for code in 0..5_i32.pow(4) * 16 {
                let mut phases = quarter_phases(code / 16);
                for (bit, phase) in phases[1].iter_mut().flatten().enumerate() {
                    *phase = if code & (1 << bit) == 0 { -2 } else { 2 };
                }
                phases.swap(0, g);
                let ideal = place_leaves(world, gate, right, Some(phases))[g];
                let wall = &world.mesh_colliders[g + 1].wall_tris[1];
                let stored = [wall.a.as_dvec3(), wall.c.as_dvec3()];
                for first in 0..2 {
                    stagger_closure(world, first);
                    if first != g {
                        world.step_gates_and_switches(FIXED_DT);
                        assert!(world.mesh_colliders[first + 1].active);
                        assert!(!world.mesh_colliders[g + 1].active);
                    }
                    let mut walkers = [0, 1, 2, 3].map(|k| {
                        let i = k / 2;
                        let sign = if k % 2 == 0 { -1. } else { 1. };
                        let dir = forward * sign;
                        let outward = if i == 0 { -x } else { x };
                        let position = (stored[i]
                            + (right * outward - uphill * (sign * z)).as_dvec3())
                        .as_vec3();
                        PedestrianState {
                            position,
                            velocity: dir,
                            yaw: dir.x.atan2(dir.z),
                            detour_revision: world.gate_revision,
                            ..Default::default()
                        }
                    });
                    for tick in 0..STRIDES {
                        world.step_gates_and_switches(FIXED_DT);
                        assert!(world.mesh_colliders[g + 1].active);
                        assert_eq!(world.mesh_colliders[2 - g].active, first != g || tick > 0);
                        for (k, p) in walkers.iter_mut().enumerate() {
                            let i = k / 2;
                            let dir = if k % 2 == 0 { -forward } else { forward };
                            let jamb = &world.box_colliders[g + i];
                            let half = jamb.half_extents.as_dvec3();
                            let distances = |pos: Vec3| {
                                let d = pos.as_dvec3() - jamb.center.as_dvec3();
                                let dx = (d.dot(right.as_dvec3()).abs() - half.x).max(0.);
                                let dz = (d.dot(forward.as_dvec3()).abs() - half.z).max(0.);
                                let tip = |ends: [glam::DVec3; 2]| {
                                    let offset = (pos.as_dvec3() - ends[i]).with_y(0.);
                                    assert!(offset.dot(ends[1 - i] - ends[i]) < 0.);
                                    offset.length()
                                };
                                [tip(ideal), tip(stored), dx.hypot(dz)]
                            };
                            if tick == 0 {
                                assert!(
                                    distances(p.position).into_iter().all(|d| d < 0.55),
                                    "{gap} {g} {k} {:?}",
                                    distances(p.position)
                                );
                                assert!((p.position - gate).dot(dir) < 0.);
                            }
                            let before = (p.position - gate).dot(dir);
                            p.step(
                                PedestrianInput {
                                    move_forward: 1. / p.jog_speed,
                                    ..Default::default()
                                },
                                world,
                                FIXED_DT,
                            );
                            assert!(p.grounded);
                            crossings +=
                                usize::from(before < 0. && (p.position - gate).dot(dir) >= 0.);
                            failures += usize::from(
                                world
                                    .resolve_horizontal_collision(p.position, 0.55, 0.85)
                                    .is_some(),
                            );
                            for (min, d) in minima.iter_mut().zip(distances(p.position)) {
                                *min = min.min(d);
                            }
                            rechecks += 1;
                        }
                    }
                }
            }
        }
        println!(
            "gap {gap} minima {minima:?} rechecks {rechecks} failures {failures} crossings {crossings}"
        );
        assert_eq!(rechecks, 5_usize.pow(4) * 16 * 16 * STRIDES);
        assert_eq!((crossings, failures), (0, 0));
        assert!(minima.into_iter().all(|d| d >= 0.55));
    }
}

#[test]
fn wave86_oblique_diameter_passage() {
    passage(
        Vec3::new(4056.55, 12., 4062.0),
        &[1.095, 1.099, 1.10, 1.105, 1.11, 1.12, 1.15],
        Gait::Jog,
        None,
    );
}

#[test]
fn wave87_sprint_diameter_passage() {
    // Move the coarser X/Z spacing transition onto the approach, then
    // through the throat at each end of the first leaf.
    for gate in [
        Vec3::new(2046.8, 12., 2049.),
        Vec3::new(2046.67, 12., 2048.8),
        Vec3::new(2049.33, 12., 2047.2),
    ] {
        passage(
            gate,
            &[1.099, 1.100, 1.101, 1.102, 1.103, 1.104],
            Gait::Sprint,
            None,
        );
    }
}

#[test]
fn wave88_sprint_phase_clearance() {
    for gate in [
        Vec3::new(2046.8, 12., 2049.),
        Vec3::new(2046.67, 12., 2048.8),
        Vec3::new(2049.33, 12., 2047.2),
    ] {
        for phase in 0..16 {
            passage(
                gate,
                &[1.099, 1.100, 1.101, 1.102, 1.103, 1.104],
                Gait::Sprint,
                Some(phase),
            );
        }
    }
}

#[test]
fn wave89_asymmetric_dodge_roll() {
    roll_phases(0..25, Gait::Roll { independent: false });
}

#[test]
fn wave90_independent_dodge_roll() {
    // Cross the full pair matrix with each approach phase. Split the
    // 162 million strides into independent groups of five phases.
    std::thread::scope(|scope| {
        for group in 0..5 {
            scope.spawn(move || {
                roll_phases((group..25).step_by(5), Gait::Roll { independent: true })
            });
        }
    });
}

#[test]
fn wave91_moving_dodge_roll() {
    roll_phases(0..25, Gait::Closing);
}

#[test]
fn wave92_reversing_dodge_roll() {
    // Cross each independent approach phase with all 625 tip pairs.
    std::thread::scope(|scope| {
        for phase in [0, 6, 12, 18, 24] {
            scope.spawn(move || roll_phases([phase], Gait::Reversing));
        }
    });
}

#[test]
fn wave93_reversal_at_crossing() {
    // Wave 92 crossed on strides 8–11. Turn at both boundaries
    // of each candidate stride, independently of the approach phase.
    std::thread::scope(|scope| {
        for group in 0..10 {
            scope.spawn(move || {
                for case in (group..25 * 5).step_by(10) {
                    let turn = 7 + case % 5;
                    roll_phases([case / 5], Gait::Resizing { turn });
                }
            });
        }
    });
}

fn roll_phases(phases: impl IntoIterator<Item = usize> + Clone, gait: Gait) {
    for gate in [
        Vec3::new(2046.8, 12., 2049.),
        Vec3::new(2046.67, 12., 2048.8),
        Vec3::new(2049.33, 12., 2047.2),
    ] {
        for phase in phases.clone() {
            passage(
                gate,
                if matches!(gait, Gait::Resizing { .. }) {
                    &[1.100, 1.104]
                } else {
                    &[1.099, 1.100, 1.101, 1.102, 1.103, 1.104]
                },
                gait,
                Some(phase),
            );
        }
    }
}

#[derive(Clone, Copy)]
enum Gait {
    Closing,
    Reversing,
    Resizing { turn: usize },
    Jog,
    Sprint,
    Roll { independent: bool },
}

// Both endpoints stay beyond the leaf tip and outside the near jamb face.
// For two disjoint segments the closest pair includes at least one endpoint.
// Project the stride endpoints onto the face and both corners onto the stride.
fn segment_clearance(a: glam::DVec2, b: glam::DVec2, tip: glam::DVec2) -> f64 {
    let d = b - a;
    if d == glam::DVec2::ZERO {
        return a.distance(tip);
    }
    let t = ((tip - a).dot(d) / d.length_squared()).clamp(0., 1.);
    (a + d * t).distance(tip)
}

// Keep the original high-speed clearance matrix, including its
// fractional crossing phases, independent of the Taurus clip data.
fn stress_stride(
    p: &mut PedestrianState,
    input: crate::pedestrian::PedestrianInput,
    world: &crate::SimWorld,
    dt: f32,
) {
    p.step_with_roll(input, world, dt, 0.36, [8.6; 2]);
}

fn passage(gate: Vec3, gaps: &[f32], gait: Gait, phase: Option<usize>) {
    use crate::pedestrian::PedestrianInput;
    let (mut sim, gate, right, forward, uphill) = super::wave73::dual_gate_at(gate);
    let world = &mut sim.world;
    let (speed, strides, phases_per_stride) = match gait {
        Gait::Jog => (4., 36, 1.),
        Gait::Sprint => (PedestrianState::default().run_speed, 22, 16.),
        Gait::Roll { .. } => (8.6, 18, 25.),
        Gait::Closing | Gait::Reversing | Gait::Resizing { .. } => (8.6, 30, 25.),
    };
    let resizing = matches!(gait, Gait::Resizing { .. });
    let reversing = resizing || matches!(gait, Gait::Reversing);
    let turn = if let Gait::Resizing { turn } = gait {
        turn
    } else {
        14
    };
    let moving = reversing || matches!(gait, Gait::Closing);
    let roll = moving || matches!(gait, Gait::Roll { .. });
    let pairs = if reversing || phase.is_none() || matches!(gait, Gait::Roll { independent: true })
    {
        625
    } else {
        25
    };
    for &gap in gaps {
        let mut rechecked = 0;
        let mut transitions = [0; 2];
        set_jambs(world, gate, right, gap);
        let mut crossing_ticks = vec![0; strides];
        let mut crossings = 0;
        let mut cleared = 0;
        let mut misses = 0;
        let mut minima = [f64::INFINITY; 3];
        let mut peak = 0_f32;
        for g in 0..2 {
            for index in 0..pairs {
                let code = match (phase, gait) {
                    // Wave 89 rotates the second tip across start phases.
                    (Some(phase), Gait::Roll { independent: false } | Gait::Closing) => {
                        index + 25 * ((index + phase as i32) % 25)
                    }
                    (Some(_), Gait::Sprint) => index * 26,
                    _ => index,
                };
                let mut phases = quarter_phases(code);
                phases.swap(0, g);
                let ideal = place_leaves(world, gate, right, Some(phases))[g];
                let wall = &world.mesh_colliders[g + 1].wall_tris[1];
                let stored = [wall.a.as_dvec3(), wall.c.as_dvec3()];
                for first in 0..2 {
                    stagger_closure(world, first);
                    for _ in 0..2 {
                        world.step_gates_and_switches(FIXED_DT);
                    }
                    assert!(world.mesh_colliders[1..3].iter().all(|m| m.active));
                    for (i, outward) in [-1., 1.].into_iter().enumerate() {
                        let jamb = world.box_colliders[g + i].clone();
                        let half = jamb.half_extents.as_dvec3();
                        for sign in [-1., 1.] {
                            let along = forward * sign;
                            for slope in [-0.20, 0.20] {
                                let dir = (along + right * slope).normalize();
                                let approach = 0.75
                                    + phase.unwrap_or(0) as f32 / phases_per_stride
                                        * speed
                                        * FIXED_DT
                                        * dir.dot(along);
                                let mut p = PedestrianState {
                                    position: stored[i].as_vec3()
                                        + right * (outward * gap * 0.5 - slope * approach)
                                        - uphill * (sign * approach),
                                    checked_samples: moving.then_some(0),
                                    velocity: dir * speed,
                                    yaw: if roll {
                                        // Turn the camera so its lateral roll follows dir.
                                        (sign * dir.z).atan2(-sign * dir.x)
                                    } else {
                                        dir.x.atan2(dir.z)
                                    },
                                    ..Default::default()
                                };
                                let mut progress = (p.position - gate).dot(along);
                                assert!(progress < -0.74);
                                let mut passed = false;
                                // After activation, extend the leaf to its final
                                // width or translate it perpendicular to the face.
                                // Translation keeps the same nominal jamb gap.
                                let move_tips =
                                    |world: &mut crate::world::SimWorld, tick: usize| {
                                        if reversing {
                                            let delta = forward.as_dvec3()
                                                * (0.0005 * (7. - tick.abs_diff(turn) as f64));
                                            // Jambs stay at their final width. Retract or
                                            // extend both ends by 4 mm over eight strides.
                                            let mut ends = ideal.map(|tip| tip + delta);
                                            if resizing {
                                                let shift = if gap > 1.10 {
                                                    -(11_usize.saturating_sub(tick).min(8) as f64)
                                                } else {
                                                    8_usize.saturating_sub(tick) as f64
                                                };
                                                let inset = right.as_dvec3() * (shift * 0.0005);
                                                ends[0] += inset;
                                                ends[1] -= inset;
                                            }
                                            extend_leaf(world, g, ends, right, 0)
                                        } else {
                                            extend_leaf(world, g, ideal, right, 6 - tick)
                                        }
                                    };
                                let mut tips = (ideal, stored);
                                if moving {
                                    stagger_closure(world, first);
                                    for leaf in &mut world.gates {
                                        leaf.open_progress += 2. * 0.95 * FIXED_DT;
                                    }
                                    p.detour_revision = world.gate_revision;
                                    tips = move_tips(world, 0);
                                }
                                for (tick, tick_crossings) in crossing_ticks.iter_mut().enumerate()
                                {
                                    let prior = tips;
                                    if moving && (reversing || tick < 6) {
                                        world.step_gates_and_switches(FIXED_DT);
                                        let revision = world.gate_revision;
                                        tips = move_tips(world, tick + 1);
                                        assert_ne!(prior.1[i], tips.1[i]);
                                        if reversing {
                                            let motion =
                                                (tips.1[i] - prior.1[i]).dot(forward.as_dvec3());
                                            if resizing
                                                && (if gap > 1.10 {
                                                    (3..11).contains(&tick)
                                                } else {
                                                    tick < 8
                                                })
                                            {
                                                let change = (prior.1[i] - tips.1[i])
                                                    .dot(right.as_dvec3())
                                                    * f64::from(outward);
                                                assert_eq!(
                                                    change.signum(),
                                                    if gap > 1.10 { 1. } else { -1. }
                                                );
                                            }
                                            assert_eq!(
                                                motion.signum(),
                                                if tick < turn { 1. } else { -1. }
                                            );
                                        }
                                        assert_eq!(world.gate_revision, revision);
                                        assert_eq!(
                                            world.mesh_colliders[g + 1].active,
                                            tick >= 2 + usize::from(first != g)
                                        );
                                    }
                                    let (ideal, stored) = tips;
                                    let before = p.position;
                                    let jog_speed = p.jog_speed;
                                    stress_stride(
                                        &mut p,
                                        PedestrianInput {
                                            move_forward: match gait {
                                                Gait::Jog => speed / jog_speed,
                                                Gait::Sprint => 1.,
                                                Gait::Roll { .. }
                                                | Gait::Closing
                                                | Gait::Reversing
                                                | Gait::Resizing { .. } => 0.,
                                            },
                                            sprint: matches!(gait, Gait::Sprint),
                                            roll_right: roll && sign > 0.,
                                            roll_left: roll && sign < 0.,
                                            ..Default::default()
                                        },
                                        world,
                                        FIXED_DT,
                                    );
                                    assert!(p.grounded);
                                    if roll {
                                        assert_eq!(p.roll_timer > 0., tick < 29);
                                    }
                                    let coarse = |p: Vec3| p.x.max(p.z) >= 2048.;
                                    if coarse(before) != coarse(p.position) {
                                        transitions[usize::from(coarse(before))] += 1;
                                    }
                                    let next = (p.position - gate).dot(along);
                                    let (from, to) = if reversing {
                                        (
                                            (before.as_dvec3() - prior.1[i]).dot(along.as_dvec3()),
                                            (p.position.as_dvec3() - stored[i])
                                                .dot(along.as_dvec3()),
                                        )
                                    } else {
                                        (f64::from(progress), f64::from(next))
                                    };
                                    if from < 0. && to >= 0. {
                                        if reversing {
                                            assert_ne!(prior.1[i], stored[i]);
                                            assert!(world.mesh_colliders[g + 1].active);
                                            *tick_crossings += 1;
                                        }
                                        assert!(gap > 1.10 && !passed);
                                        // Check the interpolated crossing, so going around
                                        // the jamb cannot count as a successful passage.
                                        let t = -from / (to - from);
                                        let at = before.as_dvec3().lerp(p.position.as_dvec3(), t);
                                        let tip_at = prior.1[i].lerp(stored[i], t);
                                        let across = (at - tip_at).dot(right.as_dvec3())
                                            * f64::from(outward);
                                        let jamb_d = (at - jamb.center.as_dvec3())
                                            .dot(right.as_dvec3())
                                            .abs()
                                            - half.x;
                                        // The two stored surfaces round independently.
                                        // Bound moving passages by the actual near face.
                                        let width = if moving {
                                            (jamb.center.as_dvec3() - tip_at).dot(right.as_dvec3())
                                                * f64::from(outward)
                                                - half.x
                                        } else {
                                            f64::from(gap)
                                        };
                                        assert!(
                                            (0.55..=width - 0.55).contains(&across),
                                            "{gap} {across} {width}"
                                        );
                                        assert!(jamb_d >= 0.55, "{gap} {jamb_d}");
                                        passed = true;
                                        crossings += 1;
                                    }
                                    progress = next;
                                    peak = peak.max(p.position.x).max(p.position.z);
                                    misses += usize::from(
                                        world
                                            .resolve_horizontal_collision(p.position, 0.55, 0.85)
                                            .is_some(),
                                    );
                                    let pos = p.position.as_dvec3();
                                    let start = if phase.is_some() {
                                        before.as_dvec3()
                                    } else {
                                        pos
                                    };
                                    let local = |p: glam::DVec3| {
                                        let d = p - jamb.center.as_dvec3();
                                        glam::DVec2::new(
                                            -f64::from(outward) * d.dot(right.as_dvec3()) - half.x,
                                            d.dot(forward.as_dvec3()),
                                        )
                                    };
                                    let (a, b) = (local(start), local(pos));
                                    assert!(a.x > 0. && b.x > 0.);
                                    let face =
                                        |p: glam::DVec2| p.x.hypot((p.y.abs() - half.z).max(0.));
                                    let jamb_min = face(a)
                                        .min(face(b))
                                        .min(segment_clearance(a, b, glam::DVec2::Y * half.z))
                                        .min(segment_clearance(a, b, -glam::DVec2::Y * half.z));
                                    let tip = |old: [glam::DVec3; 2], ends: [glam::DVec3; 2]| {
                                        let offset = |p: glam::DVec3| {
                                            let d = (p - ends[i]).with_y(0.);
                                            assert!(d.dot(ends[1 - i] - ends[i]) < 0.);
                                            glam::DVec2::new(d.x, d.z)
                                        };
                                        segment_clearance(
                                            offset(start + (ends[i] - old[i])),
                                            offset(pos),
                                            glam::DVec2::ZERO,
                                        )
                                    };
                                    for (min, dist) in minima.iter_mut().zip([
                                        tip(prior.0, ideal),
                                        tip(prior.1, stored),
                                        jamb_min,
                                    ]) {
                                        assert!(
                                            dist >= 0.55,
                                            "{dist} {gate:?} {gap} {phase:?} {code} {g} {first} {i} {sign} {slope} tick {tick} turn {turn} {before:?} {:?} {prior:?} {tips:?}",
                                            p.position
                                        );
                                        *min = min.min(dist);
                                    }
                                }

                                assert_eq!(
                                    passed,
                                    gap > 1.10,
                                    "{gate:?} {gap} {phase:?} {code} {g} {first} {i} {sign} {slope} progress {progress}"
                                );
                                rechecked += p.checked_samples.unwrap_or_default();
                                cleared += usize::from(progress > 0.70);
                            }
                        }
                    }
                }
            }
        }
        if reversing {
            println!("ticks {turn} {gap} {crossing_ticks:?}");
        }
        println!(
            "phase {phase:?} rechecked {rechecked} gap {gap} crossings {crossings} cleared {cleared} misses {misses} minima {minima:?} peak {peak} transitions {transitions:?}"
        );
        let expected = if gap > 1.10 {
            pairs as usize * 2 * 2 * 2 * 2 * 2
        } else {
            0
        };

        assert_eq!((crossings, cleared, misses), (expected, expected, 0));
        assert!(minima.into_iter().all(|d| d >= 0.55));
        if matches!(gait, Gait::Jog) {
            assert!((4063.5..4064.).contains(&peak));
        } else if moving {
            assert!(rechecked > 0);
        } else if expected > 0 {
            assert_eq!(transitions, [expected / 8; 2]);
        }
    }
}

// Replace the mesh but preserve activation. The gate system owns its
// revision counter. Mesh motion alone must never require a cache flush.
fn extend_leaf(
    world: &mut crate::world::SimWorld,
    g: usize,
    closed: [glam::DVec3; 2],
    right: Vec3,
    remaining: usize,
) -> ([glam::DVec3; 2], [glam::DVec3; 2]) {
    let inset = right.as_dvec3() * (remaining as f64 * 0.002);
    let ideal = [closed[0] + inset, closed[1] - inset];
    let [a, b] = ideal.map(|p| p.as_vec3());
    let leaf = &mut world.mesh_colliders[g + 1];
    let active = leaf.active;
    *leaf = make_mesh_collider(
        Some(7 + g as u32),
        "leaf".into(),
        false,
        vec![],
        super::wave66::panel(a, b - a).into(),
    )
    .unwrap();
    leaf.active = active;
    let wall = &leaf.wall_tris[1];
    (ideal, [wall.a.as_dvec3(), wall.c.as_dvec3()])
}

fn closing_tips(jambs: bool) {
    use crate::pedestrian::PedestrianInput;
    let (mut sim, gate, right, forward, uphill) =
        super::wave73::dual_gate_at(Vec3::new(4057., 12., 4062.5));
    // The diversion fixture buries the tips inside the jambs. Expose
    // them and optionally put the boxes 0.96 m beyond each tip.
    let world = &mut sim.world;
    world.box_colliders.clear();
    let mut box_min = f64::INFINITY;
    if jambs {
        set_jambs(world, gate, right, 0.96);
    }
    // At activation, either overlap both the tip and the box corner,
    // or approach the isolated tip nearly tangent to its contact circle.
    let (x, z, upper) = if jambs {
        (0.443, 0.31, 0.56)
    } else {
        (0.5492, 0.012, 0.551)
    };
    let mut min = [f64::INFINITY; 2];
    let mut rechecks = 0;
    let mut max_coord = 0_f32;
    // Split X and Z at each end for all eight independent phases.
    for code in 0..5_i32.pow(8) {
        let phases = quarter_phases(code);
        let segments = place_leaves(world, gate, right, Some(phases));
        for first in 0..2 {
            stagger_closure(world, first);
            for g in [first, 1 - first] {
                let revision = world.gate_revision;
                world.step_gates_and_switches(FIXED_DT);
                assert_eq!(world.gate_revision, revision.wrapping_add(1));
                assert!(world.mesh_colliders[g + 1].active);
                assert_eq!(world.mesh_colliders[2 - g].active, first != g);
                let wall = &world.mesh_colliders[g + 1].wall_tris[1];
                let stored = [wall.a.as_dvec3(), wall.c.as_dvec3()];
                for (i, outward) in [-1., 1.].into_iter().enumerate() {
                    for sign in [-1., 1.] {
                        let start =
                            segments[g][i].as_vec3() + right * (outward * x) - uphill * (sign * z);
                        let dir = forward * sign;
                        let mut p = PedestrianState {
                            position: start,
                            velocity: dir,
                            yaw: dir.x.atan2(dir.z),
                            detour_revision: revision,
                            ..Default::default()
                        };
                        let input = PedestrianInput {
                            move_forward: 1. / p.jog_speed,
                            ..Default::default()
                        };
                        assert!(
                            world
                                .resolve_horizontal_collision(start, 0.55, 0.85)
                                .is_some()
                        );
                        p.step(input, world, FIXED_DT);
                        assert!(p.grounded);
                        if jambs {
                            let jamb = &world.box_colliders[g + i];
                            let half = jamb.half_extents.as_dvec3();
                            let distance = |pos: Vec3| {
                                let d = pos.as_dvec3() - jamb.center.as_dvec3();
                                let dx = (d.dot(right.as_dvec3()).abs() - half.x).max(0.);
                                let dz = (d.dot(forward.as_dvec3()).abs() - half.z).max(0.);
                                dx.hypot(dz)
                            };
                            assert!(distance(start) < 0.55);
                            assert!(
                                (start - gate).dot(dir) < 0. && (p.position - gate).dot(dir) < 0.
                            );
                            let d = distance(p.position);
                            assert!(
                                d >= 0.55,
                                "box {phases:?} {g} {i} {sign} {d} {:?}",
                                p.position
                            );
                            box_min = box_min.min(d);
                        } else {
                            assert!((p.position - start).dot(dir) > 0.012);
                        }
                        max_coord = max_coord.max(p.position.x).max(p.position.z);
                        for (k, ends) in [segments[g], stored].into_iter().enumerate() {
                            let edge = ends[1 - i] - ends[i];
                            let offset = |pos: Vec3| (pos.as_dvec3() - ends[i]).with_y(0.);
                            // Both ends of the stride project beyond this tip,
                            // ruling out a crossing of the finite segment.
                            assert!(
                                offset(start).dot(edge) < 0. && offset(p.position).dot(edge) < 0.
                            );
                            assert!(offset(start).length() < 0.55);
                            let d = offset(p.position).length();
                            assert!(
                                (0.55..upper).contains(&d),
                                "{phases:?} {g} {i} {sign} {k} {d}"
                            );
                            min[k] = min[k].min(d);
                        }
                        assert!(
                            world
                                .resolve_horizontal_collision(p.position, 0.55, 0.85)
                                .is_none()
                        );
                        rechecks += 1;
                    }
                }
            }
        }
    }
    if jambs {
        println!("minimum box clearance {box_min}");
    }
    println!("tips min {min:?} rechecks {rechecks} max {max_coord}");
    assert_eq!(rechecks, 5_i32.pow(8) * 16);
    assert!((4063.0..4064.).contains(&max_coord));
}

fn place_leaves(
    world: &mut crate::world::SimWorld,
    gate: Vec3,
    right: Vec3,
    phase: Option<[[[i32; 2]; 2]; 2]>,
) -> [[glam::DVec3; 2]; 2] {
    let phases = phase.unwrap_or_default();
    let spacing = gate.x.next_up() - gate.x;

    let segments = [0, 1].map(|g| {
        let ends = [[-1., 1.], [4.8, 7.2]][g];
        [0, 1].map(|i| {
            let [dx, dz] = phases[g][i].map(|x| f64::from(spacing) * f64::from(x) / 4.);
            let offset = glam::DVec3::new(dx, 0., dz);
            gate.as_dvec3() + right.as_dvec3() * ends[i] + offset
        })
    });
    if phase.is_some() {
        for (g, ends) in segments.into_iter().enumerate() {
            let [a, b] = ends.map(|p| p.as_vec3());
            let leaf = &mut world.mesh_colliders[g + 1];
            *leaf = make_mesh_collider(
                Some(7 + g as u32),
                "leaf".into(),
                false,
                vec![],
                super::wave66::panel(a, b - a).into(),
            )
            .unwrap();
        }
    }
    segments
}

fn run_diversion(boundary: bool, phase: Option<[[[i32; 2]; 2]; 2]>, closures: Option<[usize; 2]>) {
    let tight = closures.is_some();
    // Keep both goals inside the playable region on the rotated deck.
    let coord = if boundary { 4053. } else { 180. };
    let gate = Vec3::new(coord, 12., coord);
    const N: usize = 16;
    let (mut sim, gate, right, forward, uphill) = super::wave73::dual_gate_at(gate);
    let segments = place_leaves(&mut sim.world, gate, right, phase);
    let delay = if phase.is_some() { 200 } else { 0 };
    for (i, leaf) in sim.world.gates.iter_mut().enumerate() {
        leaf.open_progress = 0.8 + i as f32 * 2. * 0.95 * FIXED_DT;
        leaf.hold_timer = Some(0.);
    }
    let add_walker = |rt: &mut MissionRuntime, x: f32, sign: f32, distance: f32, speed: f32| {
        let id = rt.script.objects.len() as i32;
        let name = format!("walker{id}");
        let lane = gate + right * x;
        rt.script.objects.push(name.clone());
        rt.actor_orders
            .insert(name, ActorOrder::Goto(lane + uphill * (sign * 9.)));
        rt.pedestrians.insert(
            id,
            PedestrianState {
                // The gates in this test are timed for this pace.
                jog_speed: 6.84,
                position: lane - uphill * (sign * distance),
                velocity: forward * (sign * speed),
                ..Default::default()
            },
        );
        (id, lane, sign)
    };
    let rt = sim.mission_runtime.as_mut().unwrap();
    let mut walkers = Vec::with_capacity(N + 8);
    for j in 0..N {
        let sign = if j % 2 == 0 { 1. } else { -1. };
        let x = if j % 4 < 2 { 0.02 } else { 5.8 };
        let lag = if x > 4. { 2. * 6.84 * FIXED_DT } else { 0. };
        walkers.push(add_walker(
            rt,
            x,
            sign,
            2.5 + lag - 0.04 * (j / 4) as f32,
            6.84,
        ));
    }
    let mut work = 0;
    let mut peak = 0;
    let mut searches = 0;
    let mut changes = [vec![], vec![]];
    let mut closed = [false; 2];
    let mut crossings = [0; N + 8];
    let mut turns = [0; N];
    let mut reversed_at = [None; N];
    let mut diverted = vec![];
    let mut queued = [0; 2];
    let third = [335 + delay, 507 + delay];
    let mut last_return = 0;
    let mut last_gate = 0;
    let mut previous = [Vec3::ZERO; N + 8];
    let mut min_distance = f64::INFINITY;
    let mut rechecks = 0;
    let mut stored_min = f64::INFINITY;
    let mut high_water = 0_f32;
    for tick in 0..1200 + delay {
        // One new walker on each approach to each end, eight ticks
        // before the respective leaf becomes solid for the third time.
        for (g, closure) in third.into_iter().enumerate() {
            if tick + 8 == closure {
                let rt = sim.mission_runtime.as_mut().unwrap();
                for x in [[-0.45, 0.45], [5.38, 6.62]][g] {
                    for sign in [-1., 1.] {
                        walkers.push(add_walker(rt, x, sign, 0.95, 0.));
                    }
                }
            }
        }
        for (g, leaf) in sim.world.gates.iter_mut().enumerate() {
            if [150 + g, [295, 320][g] + delay, [810, 625][g] + delay].contains(&tick) {
                leaf.hold_timer = Some(10.);
            }
            // The motor needs 50 ticks from release to solid.
            let release = if let Some(times) = closures {
                times[g] - 50
            } else if phase.is_some() {
                352 + g
            } else {
                193 + g
            };
            if [release, [332, 457][g] + delay].contains(&tick) {
                if !tight && phase.is_some() && tick == release {
                    assert_eq!(crossings[..N], [2; N], "phase {phase:?} last {last_return}");
                }
                leaf.hold_timer = Some(0.);
            }
            let first = tick == 33 + 2 * g;
            if first || tick == 202 + g + delay {
                let rt = sim.mission_runtime.as_mut().unwrap();
                for (j, (id, lane, sign)) in walkers.iter().copied().enumerate() {
                    let p = &rt.pedestrians[&id];
                    // A walker can choose the other doorway after a search.
                    let x = (p.position - gate).dot(right);
                    if usize::from(x > 4.) != g {
                        continue;
                    }

                    let d = (p.position - lane).dot(forward) * sign;
                    let dir = if first { -1. } else { 1. };
                    // At the boundary some walkers are still queued on
                    // their first side when the second reversal arrives.
                    if first || !boundary {
                        assert_eq!(crossings[j], if first { 1 } else { 2 });
                        assert!((0.01..0.61).contains(&(-d * dir)));
                        assert!(p.velocity.dot(forward) * sign * dir < -6.);
                    }
                    if !first {
                        reversed_at[j] = Some(g);
                    }

                    turns[j] += 1;
                    rt.actor_orders.insert(
                        rt.script.objects[id as usize].clone(),
                        ActorOrder::Goto(lane + uphill * (dir * sign * 9.)),
                    );
                }
            }
        }
        for (j, (id, _, _)) in walkers.iter().enumerate() {
            previous[j] = sim.mission_runtime.as_ref().unwrap().pedestrians[id].position;
        }
        sim.step(FIXED_DT, &PlayerCommand::default());
        let rt = sim.mission_runtime.as_ref().unwrap();
        for g in 0..2 {
            let active = sim.world.mesh_colliders[g + 1].active;
            if closed[g] != active {
                changes[g].push((tick, active));
                closed[g] = active;
            }
        }
        let mut expanded = 0;
        let mut n = 0;
        let mut arrived = 0;
        for (j, (id, lane, sign)) in walkers.iter().copied().enumerate() {
            let p = &rt.pedestrians[&id];
            let d = p.position - gate;
            let z = d.dot(forward);
            let x = d.dot(right);
            if j >= N {
                let g = (j - N) / 4;
                if tick == third[g] {
                    let side = (x - 6. * g as f32) * if j % 4 < 2 { -1. } else { 1. };
                    assert!(closed[g] && side > 0.15 && (-1.0..-0.55).contains(&(z * sign)));
                    queued[g] += 1;
                }
            }
            high_water = high_water.max(p.position.x).max(p.position.z);
            let crossed = z * sign > 0.;
            if crossed != (crossings[j] % 2 == 1) {
                assert!(x.abs() <= 0.6 || (4.8..7.2).contains(&x));
                let passage = usize::from(x > 4.);
                assert!(!closed[passage]);
                if j < N
                    && crossings[j] == 2
                    && reversed_at[j] == Some(0)
                    && (phase.is_none() || closed[0])
                {
                    assert_eq!(passage, 1);
                    assert!(closed[0] && (tick < third[1] || (tight && changes[1].len() == 6)));
                    diverted.push((j, tick));
                }
                crossings[j] += 1;
                if crossings[j] == 2 {
                    last_return = tick;
                    last_gate = passage;
                    if tight {
                        // The nominal plane and both versions of the leaf
                        // must agree on which tick the return occurred.
                        let wall = &sim.world.mesh_colliders[passage + 1].wall_tris[1];
                        for [a, b] in [segments[passage], [wall.a.as_dvec3(), wall.c.as_dvec3()]] {
                            let side = |p: Vec3| (b - a).cross(p.as_dvec3() - a).y;
                            assert!(side(previous[j]) * side(p.position) < 0.);
                        }
                    }
                }
            }
            for (g, [a, b]) in segments.into_iter().enumerate() {
                if closed[g] {
                    // The rotated analytic segment and the stored mesh
                    // can differ by one world-coordinate rounding step.
                    let distance_to = |a: glam::DVec3, b: glam::DVec3| {
                        let ab = (b - a).with_y(0.);
                        let ap = (p.position.as_dvec3() - a).with_y(0.);
                        (ap - ab * (ap.dot(ab) / ab.length_squared()).clamp(0., 1.)).length()
                    };
                    let distance = distance_to(a, b);
                    min_distance = min_distance.min(distance);
                    let wall = &sim.world.mesh_colliders[g + 1].wall_tris[1];
                    let stored = distance_to(wall.a.as_dvec3(), wall.c.as_dvec3());
                    stored_min = stored_min.min(stored);
                    // A side change outside the finite segment is legal.
                    for [u, v] in [[a, b], [wall.a.as_dvec3(), wall.c.as_dvec3()]] {
                        let side = |p: Vec3| (v - u).cross(p.as_dvec3() - u).y;
                        let before = side(previous[j]);
                        let after = side(p.position);
                        if before * after < 0. {
                            let hit = previous[j]
                                .as_dvec3()
                                .lerp(p.position.as_dvec3(), before / (before - after));
                            let edge = (v - u).with_y(0.);
                            assert!(!(0.0..=edge.length_squared()).contains(&(hit - u).dot(edge)));
                        }
                    }
                    if stored < 0.551 || distance < 0.551 {
                        rechecks += 1;
                        assert!(
                            sim.world
                                .resolve_horizontal_collision(p.position, 0.55, 0.85)
                                .is_none(),
                            "tick {tick} walker {j} gate {g} analytic {distance} mesh {stored}"
                        );
                    }
                }
            }
            assert!(p.grounded && (d.y - z * uphill.y).abs() < 0.002);
            n += p.searches;
            expanded += p.expanded;
            if p.position.distance(lane + uphill * (sign * 9.)) < 1.6 {
                arrived += 1;
            }
        }
        peak = peak.max(expanded - work);
        assert!(n - searches <= 1 && peak <= 16770);
        searches = n;
        work = expanded;
        if tick > third[1] && arrived == N + 8 {
            println!(
                "arrived {tick} {changes:?} work {work} peak {peak} searches {searches} minimum {min_distance}"
            );
            println!(
                "diverted {diverted:?} stored {stored_min} max coordinate {high_water} rechecks {rechecks}"
            );
            for leaf in &sim.world.mesh_colliders[1..] {
                let w = &leaf.wall_tris[1];
                println!("leaf {:?} {:?}", w.a, w.c);
            }
            assert_eq!(turns, [2; N]);
            assert_eq!(crossings[N..], [1; 8]);
            assert_eq!(queued, [4, 4]);
            if boundary {
                assert!((4062.0..=4064.0).contains(&high_water));
                assert!(min_distance >= 0.55 && stored_min >= 0.55);
                if let Some(phase) = phase {
                    let mut expected = [3; N];
                    if closures == Some([342, 341]) {
                        // Closing the alternate leaf on the attempted return
                        // keeps walker 4 on the goal side through reversal.
                        expected[4] = 1;
                        assert!(last_return < 341);
                    } else if tight {
                        assert_eq!(changes[last_gate][2], (last_return + 1, true));
                        assert_eq!((last_gate, last_return), (1, 341));
                    }
                    println!("phase {phase:?} last recross {last_return} gate {last_gate}");
                    assert_eq!(crossings[..N], expected);
                } else {
                    assert_eq!(crossings[..4], [3; 4]);
                    assert_eq!(crossings[4..N], [1; N - 4]);
                    assert_eq!((tick, work, peak, searches), (1091, 174892, 4189, 88));
                }
            } else {
                let ulp = gate.x.next_up() - gate.x;
                assert!(
                    min_distance + f64::from(ulp) >= 0.55 && stored_min + f64::from(ulp) >= 0.55
                );
                assert_eq!(crossings[..N], [3; N]);
                assert_eq!(diverted.len(), 6);
                assert_eq!((tick, work, peak, searches), (1091, 370416, 4230, 159));
            }
            for (g, times) in changes.iter().enumerate() {
                let expected = [[33, 183, 202, 328, 335, 843], [35, 184, 203, 353, 507, 658]][g];
                assert_eq!(times.len(), expected.len());
                for (i, &time) in expected.iter().enumerate() {
                    let expected_tick = match i {
                        0 | 1 => time,
                        2 if tight => closures.unwrap()[g],
                        _ => time + delay,
                    };
                    assert_eq!(times[i], (expected_tick, i % 2 == 0));
                }
            }
            return;
        }
    }
    panic!("stalled {changes:?}");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave78_t17_blast_transfer() {
    let Some(base) = super::wave72::t17_takeover() else {
        return;
    };
    for (driver, aboard) in [(true, true), (true, false), (false, true), (false, false)] {
        let mut sim = base.clone();
        let (victim, launcher) = stage(&mut sim, 4.);
        let other = actor(&sim, "Bronco3");
        let rt = sim.mission_runtime.as_ref().unwrap();
        let [user, old, groove, guard, third] =
            ["USER", "USERcar", "Groove", "Bronco1", "Bronco3"].map(|s| rt.object_id(s).unwrap());
        let bronco = rt.vehicle_handle(&sim.vehicles[victim]).unwrap();
        // Outside the rocket splash, inside USERcar's death blast.
        let pos = sim.vehicles[0].position + Vec3::X * 6.7;
        sim.vehicles[other].reset_at(pos, Quat::IDENTITY);
        let first = rocket(&mut sim, launcher, victim);
        transfer(&mut sim, launcher);
        let second = rocket(&mut sim, launcher, 0);
        let shot = sim.projectiles.last_mut().unwrap();
        // Compensate for the two ticks of driver transfer. Process
        // Bronco1's shot first so the death blast precedes Groove's hit.
        shot.velocity *= 1.08;
        shot.max_speed *= 1.08;
        sim.projectiles.reverse();
        let (from, to) = if driver {
            (bronco, user)
        } else {
            (user, bronco)
        };
        for tick in 3..=27 {
            if tick == 20 {
                // Keep the unprotected pedestrian inside the last rocket's
                // radius but clear of the wreck. A lethal on-foot respawn
                // would replace USERcar before we can inspect the wreck.
                if !driver && !aboard {
                    sim.pedestrian.position = sim.vehicles[victim].position - Vec3::X * 5.;
                    sim.pedestrian.health = 3000.;
                }
                for (i, hp) in [(0, 100.), (victim, 4000.), (other, 100.)] {
                    sim.vehicles[i].armor = hp;
                    sim.vehicles[i].internal = 100.;
                }
            }
            if tick == 27 && driver && !aboard {
                // A surviving copy exposes the full armor debit independently
                // of component rolls and nominal events.
                let mut survivor = sim.clone();
                survivor.vehicles[victim].armor = 6000.;
                survivor.step(FIXED_DT, &PlayerCommand::default());
                let v = &survivor.vehicles[victim];
                assert_eq!(v.armor, 6000.0_f32 - 1310.3235 - 1788.8889 - 2600.);
                assert_eq!(v.internal, 100.);
                assert!(!v.destroyed);
                assert_eq!(score(&survivor, launcher), (0, 1, 2));
            }
            match tick {
                3 => command(&mut sim, "setInvincibility", &[from, 1]),
                6 => {
                    command(&mut sim, "exitVehicle", &[user]);
                    // The blast below is measured from the door.
                    sim.pedestrian.roll_timer = 0.;
                }
                9 => command(&mut sim, "setInvincibility", &[to, 1]),
                12 => command(&mut sim, "setInvincibility", &[from, 0]),
                15 if aboard => {
                    let d = sim.vehicles[victim].position - sim.pedestrian.position;
                    sim.pedestrian.yaw = d.x.atan2(d.z);
                    command(&mut sim, "enterVehicle", &[user, bronco]);
                }
                _ => {
                    sim.step(FIXED_DT, &PlayerCommand::default());
                }
            }
            let rt = sim.mission_runtime.as_ref().unwrap();

            for (id, actor, team) in [(first, groove, 1), (second, guard, 2)] {
                assert_eq!(
                    sim.projectiles.iter().any(|p| p.id == id),
                    tick < 27,
                    "tick {tick}"
                );
                assert_eq!(
                    rt.projectile_sources.get(&id).map(|r| (r.actor, r.team)),
                    (tick < 27).then_some((actor, team))
                );
            }
            if tick < 27 {
                let v = &sim.vehicles[victim];
                assert_eq!(v.is_player, tick < 6 || (aboard && tick >= 15));
                assert_eq!(
                    v.mission_invincible,
                    v.is_player || if driver { tick < 12 } else { tick >= 9 },
                    "tick {tick}"
                );
            }
        }
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert!(rt.projectile_sources.is_empty());
        let [wreck, car, nearby, source] = [0, victim, other, launcher].map(|i| sim.vehicles[i].id);
        let fatal = driver && !aboard;
        let mut hits = vec![];
        let mut deaths = vec![];
        let mut blasts = vec![];
        for (i, event) in sim.events.iter().enumerate() {
            match *event {
                SimEvent::VehicleHit {
                    target_id,
                    attacker_id,
                    damage,
                    ..
                } => {
                    assert_eq!(attacker_id, source);
                    hits.push((target_id, damage, rt.hit_actor(i), rt.firing_team(i)));
                }
                SimEvent::VehicleDestroyed {
                    target_id,
                    attacker_id,
                    ..
                } => {
                    assert_eq!(attacker_id, Some(source));
                    deaths.push((target_id, rt.hit_actor(i), rt.firing_team(i)));
                }
                SimEvent::Explosion {
                    radius: 7.5,
                    position,
                    ..
                } => blasts.push(position),
                _ => {}
            }
        }
        let guard_hit = |id, dmg| (id, dmg, Some("Bronco1"), Some(2));
        assert_eq!(
            hits,
            [
                guard_hit(wreck, 2600.),
                guard_hit(car, 1310.3235),
                guard_hit(car, 1788.8889),
                guard_hit(nearby, 201.29538),
                (car, 2600., Some("Groove"), Some(1)),
            ]
        );
        let expected = [
            (wreck, Some("Bronco1"), Some(2)),
            (nearby, Some("Bronco1"), Some(2)),
            (car, Some("Groove"), Some(1)),
        ];
        let count = if fatal { 3 } else { 2 };
        assert_eq!(deaths, expected[..count]);
        assert_eq!(
            blasts,
            [0, other, victim].map(|i| sim.vehicles[i].position)[..count]
        );
        for i in [0, other, victim] {
            let v = &sim.vehicles[i];
            let dead = i != victim || fatal;
            assert_eq!(v.destroyed, dead);
            assert_eq!(
                (v.armor, v.internal),
                if i == 0 {
                    (0., -2400.)
                } else if i == other {
                    (0., 100. - (201.29538 - 100.))
                } else if fatal {
                    (0., 100. - (2600. - (4000. - 1310.3235 - 1788.8889)))
                } else {
                    (4000., 100.)
                }
            );
            let row = sim
                .mode_runtime
                .scores
                .iter()
                .find(|r| r.vehicle_id == v.id)
                .unwrap();
            assert_eq!(row.deaths, u32::from(dead));
        }
        // Neutral USERcar earns a kill, friendly Bronco3 costs one point.
        // Only Groove can score for team 1 against the abandoned Bronco.
        let points = i32::from(fatal);
        assert_eq!(score(&sim, launcher), (points, 1 + u32::from(fatal), 2));
        assert_eq!(sim.mode_runtime.team_scores, [0, points, 0, 0, 0]);
        assert_eq!(sim.player_vehicle_index(), aboard.then_some(victim));
        assert_eq!(
            sim.pedestrian.health,
            if !driver && !aboard { 2472. } else { 100. }
        );
        println!(
            "driver {driver} aboard {aboard} health {} hits {hits:?} deaths {deaths:?}",
            sim.pedestrian.health
        );
        for id in [user, bronco, old, third] {
            let expected = if id == user && !aboard {
                -1
            } else if id == bronco || id == user {
                groove
            } else {
                guard
            };
            for builtin in ["whoShot", "whoAttacked"] {
                assert_eq!(query(&mut sim, builtin, id), expected);
            }
        }
        if !aboard {
            let mut remote = sim.clone();
            remote.apply_remote_damage(source, 10., None);
            assert_eq!(
                remote.pedestrian.health,
                sim.pedestrian.health - if driver { 0. } else { 10. }
            );
        }
        assert_clean(&mut sim, &[first, second], [user, bronco, old]);
    }
}

#[test]
fn wave94_opposing_tips() {
    opposing_tips(&[[7.25; 2], [8.5; 2], [9.75; 2]], None);
}

const STAGGERED: &[[f64; 2]] = &[
    [7.25, 8.5],
    [7.25, 9.75],
    [8.5, 7.25],
    [8.5, 9.75],
    [9.75, 7.25],
    [9.75, 8.5],
];

#[test]
fn wave95_staggered_tips() {
    opposing_tips(STAGGERED, None);
}

#[test]
fn wave96_moving_handoff() {
    opposing_tips(STAGGERED, Some(0.));
}

#[test]
fn wave96_rotating_handoff() {
    opposing_tips(STAGGERED, Some(0.0003));
}

fn opposing_tips(turns: &[[f64; 2]], angular_speed: Option<f64>) {
    let handoff = angular_speed.is_some();
    let omega = angular_speed.unwrap_or_default();
    use crate::pedestrian::PedestrianInput;
    use glam::{DVec2, DVec3};

    let mut minima = [f64::INFINITY; 2];
    let mut switches = [0; 2];
    let mut reversing_switches = 0;
    let mut reordered_switches = 0;
    let mut compared = 0;
    let mut crossings = 0;
    let mut samples = 0;
    let mut segments = 0;
    for base in [
        Vec3::new(2046.8, 12., 2049.),
        Vec3::new(2046.67, 12., 2048.8),
        Vec3::new(2049.33, 12., 2047.2),
    ] {
        let (mut sim, gate, right, forward, uphill) = super::wave73::dual_gate_at(base);
        let world = &mut sim.world;
        world.box_colliders.clear();
        for mesh in &mut world.mesh_colliders[1..3] {
            mesh.active = true;
        }
        let mut reference = world.clone();
        if handoff {
            world.mesh_colliders.push(world.mesh_colliders[1].clone());
        }
        let r = right.as_dvec3();
        let f = forward.as_dvec3();
        for gap in [1.098, 1.104] {
            for code in 0..625 {
                let phases = quarter_phases::<2>(code)[0];
                for &turn in turns {
                    let dynamic = turn[0] != turn[1];
                    let changing = (code % 2) as usize;
                    let [left, right_turn] = turn;
                    let cuts = [left.min(right_turn), left.max(right_turn)];
                    // Independent translation along and across the opening.
                    // Split the physics tick at the reversal so each sweep
                    // sees one linear leg, including the extremum itself.
                    let place = |world: &mut crate::world::SimWorld, time: f64| {
                        let mut tips = [[DVec3::ZERO; 2]; 2];
                        for (i, side) in [-1., 1.].into_iter().enumerate() {
                            let [dx, dz] = phases[i].map(|x| f64::from(x) / 16384.);
                            let stroke = (time.clamp(3., 13.) - turn[i]).abs();
                            let mut tip = gate.as_dvec3()
                                + DVec3::new(dx, 0., dz)
                                + r * (side * gap * 0.5 + [0.00045, -0.00025][i] * stroke)
                                + f * [-0.0006, 0.0004][i] * stroke;
                            // Rotate about the translating outer hinge. The
                            // deviation from its chord is bounded below.
                            let angle = omega * stroke;
                            let hinge = tip + r * (side * 2.);
                            tip += (r * (1. - angle.cos()) + f * angle.sin()) * (side * 2.);
                            let mut ends = [tip; 2];
                            // Replace the active panel at tick 6. Its tip
                            // continues on the same path, but the far end
                            // moves 25 cm and the old slots become invalid.
                            let longer = dynamic && i == changing && time >= 6.;
                            if handoff {
                                ends[i] = hinge;
                            } else {
                                ends[i] += r * (side * if longer { 2.25 } else { 2. });
                            }
                            let (_, stored) = extend_leaf(world, i, ends, right, 0);
                            if handoff {
                                world.mesh_colliders[i + 1].active = true;
                            } else if dynamic && i == changing {
                                let mesh = &mut world.mesh_colliders[i + 1];
                                // One inactive stride on approach. Replace the
                                // panel at the throat, keeping the same slot,
                                // prop and tip but changing triangle order.
                                let active = time != 4.;
                                if mesh.active != active {
                                    world.gate_revision = world.gate_revision.wrapping_add(1);
                                    mesh.active = active;
                                }
                                if time >= 8. {
                                    mesh.wall_tris.reverse();
                                }
                            }
                            tips[0][i] = tip;
                            tips[1][i] = stored[1 - i];
                        }
                        tips
                    };
                    for sign in [-1., 1.] {
                        for slope in [-0.20, 0.20] {
                            let mut old = place(world, 0.);
                            let dir = (forward * sign + right * slope).normalize();
                            let approach = 0.75
                                + (code % 25) as f32 / 25.
                                    * 8.6
                                    * FIXED_DT
                                    * dir.dot(forward).abs();
                            let mut p = PedestrianState {
                                position: gate
                                    - right * (slope * approach)
                                    - uphill * (sign * approach),
                                yaw: (sign * dir.z).atan2(-sign * dir.x),
                                checked_samples: Some(0),
                                ..Default::default()
                            };
                            let mut continuous = p.clone();
                            let mut passed = false;
                            let mut time = 0.;
                            for tick in 1..=18 {
                                let end = f64::from(tick);
                                for until in [cuts[0], cuts[1], end] {
                                    if until > end || until <= time {
                                        continue;
                                    }
                                    let tips = place(world, until);
                                    let before = p.position.as_dvec3();
                                    let input = PedestrianInput {
                                        roll_right: sign > 0.,
                                        roll_left: sign < 0.,
                                        ..Default::default()
                                    };
                                    let dt = FIXED_DT * (until - time) as f32;
                                    let reordered = dynamic && until == 8.;
                                    // Fresh history for a discontinuity, continuous
                                    // movement in the original order for a remesh.
                                    let deviation = 2. * (omega * (until - time)).powi(2) / 8.;
                                    let control = if handoff {
                                        // Reference keeps both original bindings, two
                                        // triangles and ordinary sampled history.
                                        place(&mut reference, until);
                                        stress_stride(&mut continuous, input, &reference, dt);
                                        let leaf = changing + 1;
                                        world.wall_sweeps.clear();
                                        world.mesh_colliders[3].set_active(false);
                                        if until == 6. {
                                            let mut guard = world.mesh_colliders[leaf].clone();
                                            guard.prop_id = Some(42);
                                            world.mesh_colliders[3] = guard;
                                            world.mesh_colliders[leaf].set_active(false);
                                        }
                                        if until >= 7. {
                                            // Split the far vertical edge without changing
                                            // the contact edge or moving either tip.
                                            let tris = &mut world.mesh_colliders[leaf].wall_tris;
                                            let t = tris.remove(changing);
                                            let [a, b, c] = if changing == 0 {
                                                [t.a, t.b, t.c]
                                            } else {
                                                [t.b, t.c, t.a]
                                            };
                                            let m = a.midpoint(b);
                                            tris.push(super::wave66::triangle(a, m, c));
                                            tris.push(super::wave66::triangle(m, b, c));
                                            if until >= 8. {
                                                tris.reverse();
                                            }
                                        }
                                        if until == 8. {
                                            let mesh = &mut world.mesh_colliders[leaf];
                                            mesh.set_active(false);
                                            mesh.set_active(true);
                                        }
                                        for i in 0..2 {
                                            let index = if i == changing && until == 6. {
                                                3
                                            } else {
                                                i + 1
                                            };
                                            let slot = world.mesh_colliders[index]
                                                .wall_tris
                                                .iter()
                                                .flat_map(|t| [t.a, t.b, t.c])
                                                .position(|p| p == tips[1][i].as_vec3())
                                                .unwrap();
                                            world.set_wall_sweep(
                                                index,
                                                &[(slot, old[1][i].as_vec3())],
                                                deviation,
                                            );
                                        }
                                        Some(continuous.clone())
                                    } else {
                                        (dynamic && matches!(until, 4. | 5. | 6. | 8.)).then(|| {
                                            let mut clean = p.clone();
                                            if reordered {
                                                world.mesh_colliders[changing + 1]
                                                    .wall_tris
                                                    .reverse();
                                            } else {
                                                clean
                                                    .gate_tips
                                                    .retain(|t| t.collider != changing + 1);
                                            }
                                            stress_stride(&mut clean, input, world, dt);
                                            if reordered {
                                                world.mesh_colliders[changing + 1]
                                                    .wall_tris
                                                    .reverse();
                                            }
                                            clean
                                        })
                                    };
                                    stress_stride(&mut p, input, world, dt);
                                    if let Some(clean) = control {
                                        compared += 1;
                                        assert_eq!(
                                            p.position, clean.position,
                                            "{base:?} {gap} {code} {turn:?} {sign} {slope} {time} {until}"
                                        );
                                        assert_eq!(p.velocity, clean.velocity);
                                    }
                                    let after = p.position.as_dvec3();
                                    assert!(
                                        p.grounded
                                            && world
                                                .resolve_horizontal_collision(
                                                    p.position, 0.55, 0.85
                                                )
                                                .is_none()
                                    );
                                    let nearest = |a: DVec3, tips: [DVec3; 2]| {
                                        let [l, r] =
                                            tips.map(|t| (a - t).with_y(0.).length_squared());
                                        l - r
                                    };
                                    let a = nearest(before, old[1]);
                                    let b = nearest(after, tips[1]);
                                    if a * b < 0.
                                        && before != after
                                        && time >= 3.
                                        && until <= 13.
                                        && !(dynamic && (until == 4. || time == 4.))
                                    {
                                        reordered_switches += usize::from(reordered);
                                        reversing_switches += usize::from(
                                            turn.iter().any(|t| tick == t.ceil() as i32),
                                        );
                                        switches[usize::from(a > 0.)] += 1;
                                    }
                                    for k in 0..2 {
                                        for i in 0..2 {
                                            let offset = |p: DVec3| DVec2::new(p.x, p.z);
                                            let a = before - old[k][i];
                                            let b = after - tips[k][i];
                                            let side = [1., -1.][i];
                                            assert!(a.dot(r) * side > 0. && b.dot(r) * side > 0.);
                                            let d = segment_clearance(
                                                offset(a),
                                                offset(b),
                                                DVec2::ZERO,
                                            ) - deviation;
                                            assert!(
                                                d >= 0.55,
                                                "{d} {base:?} {gap} {code} {turn:?} {sign} {slope} {time} {until} {k} {i} {before:?} {after:?} {old:?} {tips:?}"
                                            );
                                            minima[k] = minima[k].min(d);
                                        }
                                    }
                                    // Signed area against the two independently moving tips.
                                    // Both relative endpoints remain inside the lateral span.
                                    let side = |p: DVec3, [l, r]: [DVec3; 2]| {
                                        (p - l).cross(r - l).y * f64::from(sign)
                                    };
                                    let from = side(before, old[1]);
                                    let to = side(after, tips[1]);
                                    // Signed area is quadratic. For equal endpoint signs,
                                    // bound the whole leg by its three Bezier coefficients
                                    // to exclude a hidden crossing and immediate return.
                                    let mid = side(
                                        before.midpoint(after),
                                        [
                                            old[1][0].midpoint(tips[1][0]),
                                            old[1][1].midpoint(tips[1][1]),
                                        ],
                                    );
                                    let control = 2. * mid - 0.5 * (from + to);
                                    if from < 0. && to < 0. {
                                        assert!(control < 0.);
                                    } else if from >= 0. {
                                        assert!(control >= 0. && to >= 0.);
                                    }
                                    if from < 0. && to >= 0. {
                                        assert!(gap > 1.1 && !passed);
                                        passed = true;
                                        crossings += 1;
                                    }
                                    time = until;
                                    old = tips;
                                    segments += 1;
                                }
                            }
                            samples += p.checked_samples.unwrap();
                            assert_eq!(
                                passed,
                                gap > 1.1,
                                "{base:?} {gap} {code} {turn:?} {sign} {slope} {:?}",
                                p.position
                            );
                        }
                    }
                }
            }
        }
    }
    assert!(samples > 0 && reversing_switches > 0 && switches.into_iter().all(|n| n > 0));
    if turns.iter().any(|[a, b]| a != b) {
        assert!(reordered_switches > 0);
        assert_eq!(compared, if handoff { 1_800_000 } else { 360_000 });
        println!("reordered switches {reordered_switches} controls {compared}");
    }
    println!(
        "opposing {minima:?} switches {switches:?} reversing {reversing_switches} segments {segments} crossings {crossings} samples {samples}"
    );
}

#[test]
fn wave97_tick_six_guard() {
    pivot_stride(1., 0., 1.104);
}

#[test]
fn wave97_fast_pivot_substeps() {
    for angle in [-0.04, 0.04] {
        pivot_stride(1., angle, 1.14);
    }
    for ticks in [3., 6.] {
        for angle in [-0.04, 0.04] {
            for gap in [1.08, 1.14, 1.18] {
                pivot_stride(ticks, angle, gap);
            }
        }
    }
}

fn pivot_stride(ticks: f32, angle: f64, gap: f64) {
    use crate::pedestrian::PedestrianInput;
    use glam::{DVec2, DVec3};
    let (mut sim, gate, right, forward, _) =
        super::wave73::dual_gate_at(Vec3::new(2046.8, 12., 2049.));
    let world = &mut sim.world;
    world.box_colliders.clear();
    let (r, f) = (right.as_dvec3(), forward.as_dvec3());
    let phases = quarter_phases::<2>(32)[0];
    let pose = |i: usize, t: f64| {
        let side = [-1., 1.][i];
        let [dx, dz] = phases[i].map(|x| f64::from(x) / 16384.);
        let stroke = [8.50, 7.25][i] - (6. + t);
        let hinge = gate.as_dvec3()
            + DVec3::new(dx, 0., dz)
            + r * (side * (gap * 0.5 + 2.) + [0.00045, -0.00025][i] * stroke)
            + f * [-0.0006, 0.0004][i] * stroke;
        let a = angle * t;
        (hinge, hinge + (f * a.sin() - r * a.cos()) * (side * 2.))
    };
    let mut stored = [[DVec3::ZERO; 2]; 2];
    for (k, tips) in stored.iter_mut().enumerate() {
        for (i, tip) in tips.iter_mut().enumerate() {
            let (hinge, end) = pose(i, k as f64);
            let mut ends = [end; 2];
            ends[i] = hinge;
            *tip = extend_leaf(world, i, ends, right, 0).1[1 - i];
            world.mesh_colliders[i + 1].set_active(true);
        }
        if k == 0 {
            let mut guard = world.mesh_colliders[1].clone();
            guard.prop_id = Some(42);
            world.mesh_colliders.push(guard);
            world.mesh_colliders[1].set_active(false);
        }
    }
    world.mesh_colliders[3].set_active(false);
    // The returning leaf splits its vertical hinge edge.
    let tris = &mut world.mesh_colliders[1].wall_tris;
    let t = tris.remove(0);
    let m = t.a.midpoint(t.b);
    tris.push(triangle(t.a, m, t.c));
    tris.push(triangle(m, t.b, t.c));
    let deviation = 2. * angle.powi(2) / 8.;
    for (i, tip) in stored[1].iter().enumerate() {
        let slot = world.mesh_colliders[i + 1]
            .wall_tris
            .iter()
            .flat_map(|t| [t.a, t.b, t.c])
            .position(|v| v == tip.as_vec3())
            .unwrap();
        world.set_wall_sweep(i + 1, &[(slot, stored[0][i].as_vec3())], deviation);
    }
    let dir = (forward + right * 0.20).normalize();
    let start = if angle == 0. {
        DVec3::new(2046.6986083984375, 11.980584144592285, 2048.873046875).as_vec3()
    } else {
        gate - forward * (ticks * FIXED_DT * 4.3) - Vec3::Y * 0.02
    };
    let mut p = PedestrianState {
        position: start,
        yaw: dir.z.atan2(-dir.x),
        checked_samples: Some(0),
        stride_points: Some(vec![start]),
        ..Default::default()
    };
    stress_stride(
        &mut p,
        PedestrianInput {
            roll_right: true,
            ..Default::default()
        },
        world,
        ticks * FIXED_DT,
    );
    let path = p.stride_points.unwrap();
    let n = path.len() - 1;
    assert_eq!(n, (ticks * 8.6 * FIXED_DT / 0.275).ceil() as usize);
    let mut minima = [f64::INFINITY; 2];
    let mut crossings = 0;
    for (j, pair) in path.windows(2).enumerate() {
        let endpoints = [j, j + 1].map(|k| k as f64 / n as f64);
        let [a, b] = [pair[0], pair[1]].map(|v| v.as_dvec3());
        for (k, min) in minima.iter_mut().enumerate() {
            let [old, new] = endpoints.map(|t| {
                [0, 1].map(|i| {
                    if k == 0 {
                        pose(i, t).1
                    } else {
                        stored[0][i].lerp(stored[1][i], t)
                    }
                })
            });
            for i in 0..2 {
                let [u, v] = [a - old[i], b - new[i]].map(|d| DVec2::new(d.x, d.z));
                let bound = if k == 0 {
                    deviation / (n * n) as f64
                } else {
                    0.
                };
                *min = min.min(segment_clearance(u, v, DVec2::ZERO) - bound);
            }
            if k == 1 {
                let area = |p: DVec3, [l, r]: [DVec3; 2]| (p - l).cross(r - l).y;
                let from = area(a, old);
                let to = area(b, new);
                let mid = area(a.midpoint(b), [0, 1].map(|i| old[i].midpoint(new[i])));
                let control = 2. * mid - 0.5 * (from + to);
                if from < 0. && to >= 0. {
                    crossings += 1;
                } else if from < 0. {
                    assert!(control < 0.);
                } else {
                    assert!(control >= 0. && to >= 0.);
                }
            }
        }
    }
    println!(
        "pivot {ticks} {angle} {gap} {minima:?} crossings {crossings} samples {:?} path {path:?}",
        p.checked_samples
    );
    assert!(minima.into_iter().all(|m| m >= 0.55));
    assert!(crossings <= 1);
    // With oblique approach the intermediate gaps admit only
    // some rolls before the end of this single stride.
    let passes = (ticks == 1. && angle != 0.)
        || (gap == 1.18 && (ticks == 3. || angle < 0.))
        || (gap == 1.14 && ticks == 6. && angle < 0.);
    assert_eq!(crossings, usize::from(passes));
    assert!(p.checked_samples.unwrap() > 0);
}

#[test]
fn wave97_driver_damage_stream() {
    use super::wave67::shot;
    let mut sim = parked_session();
    sim.mission_runtime.as_mut().unwrap().user_team = Some(1);
    sim.vehicles[0].team = 2;
    sim.set_ai_skill(crate::AiSkill::Medium);
    let mut stream = vec![];
    for (peer, toggle, hits) in [
        (None, false, 2),
        (None, true, 0),
        (Some(101), false, 0),
        (Some(101), true, 1),
        (None, false, 1),
        (None, true, 0),
        (None, true, 1),
    ] {
        sim.set_local_peer_id(peer);
        // Each sample stages a fresh shot at the door after handoff.
        sim.advance_interaction_delay(0.5);
        if toggle && sim.player_control == ControlMode::OnFoot {
            let car = &sim.vehicles[0];
            sim.pedestrian.position = car.position - Vec3::X * 2.5;
            sim.pedestrian.yaw = std::f32::consts::FRAC_PI_2;
            assert_eq!(sim.entry_target(), Some(0));
        }
        let feet = if toggle && hits != 0 {
            PedestrianState::exit_car(&sim.vehicles[0], &sim.world, false)
                .unwrap()
                .position
        } else {
            sim.pedestrian.position
        };
        for k in 0..hits {
            // Fire in from outside the door so the extended ray meets the driver first.
            let mut projectile = shot(
                feet + Vec3::Y * 0.95,
                -Vec3::X,
                crate::WeaponClass::Slug,
                9.,
            );
            projectile.id += k;
            projectile.owner_vehicle_id = 99;
            sim.projectiles.push(projectile);
        }
        sim.step(
            FIXED_DT,
            &PlayerCommand {
                toggle_exit_enter: toggle,
                ..Default::default()
            },
        );
        let car = &mut sim.vehicles[0];
        let armor = car.armor;
        car.apply_actor_damage(8., 1);
        stream.push((
            car.occupied,
            car.team,
            armor - car.armor,
            sim.pedestrian.health,
        ));
    }
    println!("driver {stream:?}");
    assert_eq!(
        stream,
        [
            (false, 2, 14., 92.),
            (true, 1, 4., 92.),
            (true, 1, 8., 92.),
            (false, 0, 8., 83.),
            (false, 0, 8., 79.),
            (true, 1, 4., 79.),
            (false, 0, 8., 75.),
        ]
    );
}

#[test]
fn wave98_rotating_wall_handoffs() {
    use crate::pedestrian::PedestrianInput;
    use glam::DVec3;
    // Split two six-tick strides at their reversals. Keep the same walker
    // and roll across all four samples, alternating the active binding.
    for (interior, gap) in [(true, 1.13), (false, 1.13), (false, 1.08)] {
        let mut minima = [f64::INFINITY; 2];
        let mut checked = 0;
        let mut passes = 0;
        for sign in [-1., 1.] {
            for direction in [-1., 1.] {
                let (mut sim, gate, right, forward, uphill) =
                    super::wave73::dual_gate_at(Vec3::new(2046.8, 12., 2049.));
                let world = &mut sim.world;
                world.box_colliders.clear();
                let (r, f) = (right.as_dvec3(), forward.as_dvec3());
                let pose = |i: usize, angle: f64| {
                    let side = [-1., 1.][i];
                    let hinge = gate.as_dvec3() + r * (side * (2. + gap * 0.5));
                    [
                        hinge,
                        hinge + (f * angle.sin() - r * angle.cos()) * (side * 2.),
                    ]
                };
                let (start, dir) = if interior {
                    (
                        gate + right * (1.565 - direction * 0.645) + uphill * 0.551,
                        (right * direction - forward * 0.15).normalize(),
                    )
                } else {
                    (gate - uphill * (direction * 0.645), forward * direction)
                };
                let mut p = PedestrianState {
                    position: start,
                    yaw: dir.z.atan2(-dir.x),
                    checked_samples: Some(0),
                    stride_points: Some(vec![start]),
                    ..Default::default()
                };
                let mut old = [0, 1].map(|i| pose(i, 0.).map(|v| v.as_vec3().as_dvec3()));
                world.mesh_colliders.extend_from_within(1..3);
                let mut last_angle = 0.;
                for (leg, angle) in [sign * 0.04, 0., -sign * 0.04, 0.].into_iter().enumerate() {
                    world.wall_sweeps.clear();
                    let new = [0, 1].map(|i| {
                        let ends = pose(i, angle);
                        let active = i + 1 + 2 * (leg % 2);
                        let other = i + 1 + 2 * (1 - leg % 2);
                        world.mesh_colliders[other].set_active(false);
                        let [a, b] = ends.map(|v| v.as_vec3());
                        let mut tris = super::wave66::panel(a, b - a);
                        if leg % 2 == 1 {
                            tris.reverse();
                        }
                        world.mesh_colliders[active] = make_mesh_collider(
                            Some(40 + active as u32),
                            "pivot".into(),
                            false,
                            vec![],
                            tris.into(),
                        )
                        .unwrap();
                        let slot = 3 * (1 - leg % 2);
                        world.set_wall_sweep(
                            active,
                            &[(slot, old[i][0].as_vec3()), (slot + 2, old[i][1].as_vec3())],
                            0.0004,
                        );
                        [a.as_dvec3(), (a + (b - a)).as_dvec3()]
                    });
                    let first = p.stride_points.as_ref().unwrap().len() - 1;
                    stress_stride(
                        &mut p,
                        PedestrianInput {
                            roll_right: true,
                            ..Default::default()
                        },
                        world,
                        3. * FIXED_DT,
                    );
                    let path = &p.stride_points.as_ref().unwrap()[first..];
                    assert_eq!(path.len(), 3);
                    for (j, pair) in path.windows(2).enumerate() {
                        let [a, b] = [pair[0], pair[1]].map(|v| v.as_dvec3());
                        if !interior {
                            // Check the moving throat, including a possible
                            // crossing and return between stored endpoints.
                            let side = |u: f64| {
                                let t = (j as f64 + u) * 0.5;
                                let [l, r] = [0, 1].map(|i| old[i][1].lerp(new[i][1], t));
                                (a.lerp(b, u) - l).cross(r - l).y * f64::from(direction)
                            };
                            let (from, to) = (side(0.), side(1.));
                            let control = 2. * side(0.5) - 0.5 * (from + to);
                            if from < 0. && to >= 0. {
                                assert!(gap > 1.1);
                                passes += 1;
                            } else if from < 0. {
                                assert!(control < 0.);
                            } else {
                                assert!(control >= 0. && to >= 0.);
                            }
                        }
                        // Distance is Lipschitz with speed bounded by walker
                        // speed plus the fastest point on either 2 m leaf.
                        const N: usize = 2048;
                        let error = ((b - a).length() + 0.041) / (2. * N as f64);
                        for k in 0..=N {
                            let u = k as f64 / N as f64;
                            let t = (j as f64 + u) * 0.5;
                            let at = a.lerp(b, u);
                            for i in 0..2 {
                                let ideal = pose(i, last_angle + (angle - last_angle) * t);
                                let stored = [0, 1].map(|e| old[i][e].lerp(new[i][e], t));
                                for (min, [h, tip]) in minima.iter_mut().zip([ideal, stored]) {
                                    let edge = (tip - h).with_y(0.);
                                    let d = (at - h).with_y(0.);
                                    let s = d.dot(edge) / edge.length_squared();
                                    if interior && i == 1 {
                                        assert!((0.1..0.9).contains(&s));
                                        assert!(edge.cross(d).dot(DVec3::Y) > 0.);
                                    }
                                    *min = min.min((d - edge * s.clamp(0., 1.)).length() - error);
                                }
                            }
                        }
                    }
                    last_angle = angle;
                    old = new;
                }
                if !interior {
                    let path = p.stride_points.as_ref().unwrap();
                    for pair in path.windows(2) {
                        let [a, b] =
                            [pair[0], pair[1]].map(|v| (v - gate).dot(forward) * direction);
                        if gap < 1.1 {
                            assert!(a < 0. && b < 0.);
                        } else {
                            assert!(b >= a);
                        }
                    }
                } else {
                    assert!((p.position - start).dot(right) * direction > 1.);
                }
                checked += p.checked_samples.unwrap();
            }
        }
        println!(
            "handoffs interior {interior} gap {gap} {minima:?} passes {passes} checked {checked}"
        );
        assert!(minima.into_iter().all(|v| v >= 0.55));
        if !interior {
            assert_eq!(passes, if gap < 1.1 { 0 } else { 4 });
            assert!(checked > 0);
        }
    }
}

#[test]
fn wave98_fire_mine_and_laser() {
    use crate::{Hazard, HazardKind, WeaponClass};
    let mut sim = parked_session();
    sim.set_ai_skill(crate::AiSkill::Hard);
    sim.vehicles[0].position = sim.pedestrian.position - Vec3::X * 30.;
    let feet = sim.pedestrian.position;
    let mut hazard = Hazard {
        fire_strip: None,
        mine_sensor_is_driver: false,
        source_driver: None,
        id: 600,
        kind: HazardKind::ProximityMine,
        owner_vehicle_id: 99,
        position: feet,
        radius: 3.,
        damage: 7500.,
        remaining_life: 10.,
        arm_delay: 0.,
        cosmetic: false,
    };
    // A PEDO at the exact centre does not trigger the VHCL sensor.
    sim.hazards.push(hazard.clone());
    sim.step(FIXED_DT, &Default::default());
    assert_eq!(sim.pedestrian.health, 100.);
    assert_eq!(sim.hazards.len(), 1);
    sim.hazards[0].remaining_life = FIXED_DT;
    sim.hazards[0].position = feet + Vec3::X * 9.375;
    sim.pedestrian.health = 6000.;

    sim.step(FIXED_DT, &Default::default());
    assert_eq!(sim.hazards.len(), 1);
    sim.step(FIXED_DT, &Default::default());
    println!(
        "DAMAGE fuse {:08x} {}",
        sim.pedestrian.health.to_bits(),
        sim.hazards.len()
    );
    assert_eq!(sim.pedestrian.health, 375.);
    assert!(sim.hazards.is_empty());
    let mut sim = parked_session();
    hazard.kind = HazardKind::FirePatch;
    hazard.radius = 1.5;
    hazard.position = sim.pedestrian.position;
    // A patch another player dropped: only the victim's own game can apply it.
    hazard.cosmetic = true;
    sim.hazards.push(hazard);
    let deaths = sim.step(FIXED_DT, &Default::default());
    assert!(deaths.iter().any(|event| matches!(
        event,
        crate::SimEvent::VehicleDestroyed {
            attacker_id: Some(99),
            ..
        }
    )));
    let mut sim = parked_session();
    sim.set_ai_skill(crate::AiSkill::Hard);
    sim.vehicles[0].position = sim.pedestrian.position - Vec3::X * 30.;
    let mut laser = super::wave67::shot(
        sim.pedestrian.position + Vec3::Y * 0.95 - Vec3::Z * 20.,
        Vec3::Z * 500.,
        WeaponClass::Laser,
        4800.,
    );
    laser.owner_vehicle_id = 99;
    sim.pedestrian.health = 1000.;
    for tick in 1..=8 {
        sim.projectiles.push(laser.clone());
        sim.step(FIXED_DT, &Default::default());
        println!(
            "DAMAGE laser {tick} {:08x} {}",
            sim.pedestrian.health.to_bits(),
            sim.active_laser_beams.len()
        );
        assert_eq!(sim.pedestrian.health, 1000. - 60. * tick as f32);
    }
    for _ in 0..12 {
        sim.step(FIXED_DT, &Default::default());
        assert_eq!(sim.pedestrian.health, 520.);
    }
    println!(
        "DAMAGE idle {:08x} {}",
        sim.pedestrian.health.to_bits(),
        sim.active_laser_beams.len()
    );
    assert!(sim.active_laser_beams.is_empty());
}

#[test]
fn wave98_vehicle_mine_trigger() {
    use crate::{Hazard, HazardKind};
    let mut sim = parked_session();
    let car = &mut sim.vehicles[0];
    car.armor = 10000.;
    car.is_player = false;
    let mut mines = vec![Hazard {
        fire_strip: None,
        mine_sensor_is_driver: false,
        source_driver: None,
        id: 600,
        kind: HazardKind::ProximityMine,
        owner_vehicle_id: car.id,
        position: car.position,
        radius: 3.,
        damage: 7500.,
        remaining_life: 10.,
        arm_delay: 0.,
        cosmetic: false,
    }];
    let mut events = vec![];
    for owner in [car.id, 99] {
        mines[0].owner_vehicle_id = owner;
        crate::weapons::step_projectiles_and_hazards(
            FIXED_DT,
            &sim.world,
            &mut sim.vehicles,
            &mut vec![],
            &mut mines,
            &mut vec![],
            &mut events,
        );
        if owner != 99 {
            assert_eq!(mines.len(), 1);
        }
    }
    assert!(mines.is_empty());
    assert_eq!(sim.vehicles[0].armor, 2500.);
    assert_eq!(
        events
            .iter()
            .filter(|ev| matches!(ev, crate::SimEvent::Explosion { radius: 18.75, .. }))
            .count(),
        1
    );
}

#[test]
fn wave98_patch_refreshes_one_vehicle_burn() {
    use crate::{Hazard, HazardKind};
    for (owner, player, scripted, mult) in [
        (99, true, false, 1.),
        (1, true, false, 1.),
        (1, false, false, 1.),
        (1, false, true, 0.2),
    ] {
        let mut sim = parked_session();
        sim.set_ai_skill(crate::AiSkill::Hard);
        let car = &mut sim.vehicles[0];
        car.id = 1;
        car.is_player = player;
        car.script_controlled = scripted;
        car.spec.shields.fire_shield = false;
        car.position = sim.pedestrian.position - Vec3::X * 30.;
        let armor = car.armor;
        for id in 1..=2 {
            sim.hazards.push(Hazard {
                fire_strip: None,
                mine_sensor_is_driver: false,
                source_driver: None,
                id,
                kind: HazardKind::FirePatch,
                owner_vehicle_id: if id == 1 { owner } else { 99 },
                position: car.position,
                radius: 1.5,
                damage: 3000.,
                remaining_life: 15.,
                arm_delay: 0.,
                cosmetic: false,
            });
        }
        sim.step(FIXED_DT, &Default::default());
        assert_eq!(sim.vehicles[0].armor, armor - 900. * mult * FIXED_DT);
        assert_eq!(sim.vehicles[0].threats.fire_timer, 7. - FIXED_DT);
        sim.step(FIXED_DT, &Default::default());
        let v = &sim.vehicles[0];
        println!(
            "DAMAGE fire {owner} {player} {scripted} {:08x} {:08x} {:08x}",
            (armor - v.armor).to_bits(),
            v.threats.fire_rate_mult.to_bits(),
            v.threats.fire_timer.to_bits()
        );
        assert_eq!(sim.vehicles[0].armor, armor - 1800. * mult * FIXED_DT);
        assert_eq!(sim.vehicles[0].threats.fire_timer, 7. - FIXED_DT);
    }
}

#[test]
fn wave99_mine_sensor_stream() {
    use crate::{Hazard, HazardKind, SimEvent};
    for (i, offset) in [
        Vec3::X * 3.,
        Vec3::Y * 3.,
        Vec3::Z * 3.,
        Vec3::new(1., 2., 2.),
        Vec3::new(3., 0.125, 0.),
        Vec3::splat(2.),
        Vec3::X * 3.125,
    ]
    .into_iter()
    .enumerate()
    {
        let mut sim = parked_session();
        let car = &mut sim.vehicles[0];
        car.armor = 10000.;
        let mut mines = vec![Hazard {
            fire_strip: None,
            mine_sensor_is_driver: false,
            source_driver: None,
            id: 600,
            kind: HazardKind::ProximityMine,
            owner_vehicle_id: 99,
            position: car.position + offset,
            radius: 3.,
            damage: 7500.,
            remaining_life: 10.,
            arm_delay: 0.,
            cosmetic: false,
        }];
        let mut events = vec![];
        crate::weapons::step_projectiles_and_hazards(
            FIXED_DT,
            &sim.world,
            &mut sim.vehicles,
            &mut vec![],
            &mut mines,
            &mut vec![],
            &mut events,
        );
        let blasts = events
            .iter()
            .filter(|e| matches!(e, SimEvent::Explosion { .. }))
            .count();
        let armor = sim.vehicles[0].armor;
        println!(
            "DAMAGE mine {i} {blasts} {} {:08x}",
            mines.len(),
            armor.to_bits()
        );
        assert_eq!(blasts, usize::from(i < 4));
        assert_eq!(mines.len(), 1 - blasts);
        assert_eq!(armor, if i < 4 { 2692. } else { 10000. });
    }
}

#[test]
fn wave99_split_opening() {
    use super::wave66::panel;
    use crate::pedestrian::PedestrianInput;
    // Both jambs translate on every sample. The oblique stop removes
    // forward space as the left leaf forces the walker to the right.
    for crushed in [false, true] {
        let mut sim = parked_session();
        let world = &mut sim.world;
        let base = Vec3::new(2048., 12., 2048.);
        deck(world, base, Quat::IDENTITY);
        let stop = base + Vec3::Z * 0.8;
        let span = Vec3::X - Vec3::Z;
        world.mesh_colliders.push(
            make_mesh_collider(
                Some(50),
                "stop".into(),
                false,
                vec![],
                panel(stop - span, 2. * span).into(),
            )
            .unwrap(),
        );
        let mut p = PedestrianState {
            position: base,
            yaw: std::f32::consts::FRAC_PI_2,
            stride_points: Some(vec![base]),
            ..Default::default()
        };
        let mut previous = [-0.6, 0.6].map(|x| base + Vec3::X * x);
        let mut minima = [f64::INFINITY; 3];
        let mut handoff = f64::INFINITY;
        for (leg, offsets) in [
            [-0.53, 0.67],
            [-0.47, 0.73],
            if crushed {
                [-0.42, 0.62]
            } else {
                [-0.41, 0.79]
            },
        ]
        .into_iter()
        .enumerate()
        {
            world.wall_sweeps.clear();
            let current = offsets.map(|x| base + Vec3::X * x);
            for i in 0..2 {
                if leg > 0 {
                    let n = world.mesh_colliders.len();
                    world.mesh_colliders[n - 2].set_active(false);
                }
                let at = current[i];
                let split = [-0.25, 0.125, -0.125][leg];
                let [a, m, b] = [-2., split, 2.].map(|z| at + Vec3::Z * z);
                let mut tris = panel(a, m - a).to_vec();
                tris.extend(panel(m, b - m));
                let idx = world.mesh_colliders.len();
                world.mesh_colliders.push(
                    make_mesh_collider(Some(idx as u32), "jamb".into(), false, vec![], tris)
                        .unwrap(),
                );
                // The new split has no matching old vertex. Its start
                // lies on the old edge at the same material coordinate.
                world.set_wall_sweep(
                    idx,
                    &[
                        (8, previous[i] + Vec3::Z * 2.),
                        (0, previous[i] - Vec3::Z * 2.),
                        (2, previous[i] + Vec3::Z * split),
                    ],
                    0.,
                );
            }
            let a = p.position.as_dvec3();
            stress_stride(
                &mut p,
                PedestrianInput {
                    roll_right: true,
                    ..Default::default()
                },
                world,
                FIXED_DT,
            );
            let b = p.position.as_dvec3();
            assert_eq!(p.stride_points.as_ref().unwrap().len(), leg + 2);
            assert!((b - a).length() < 0.275);
            // All projections land inside the three segments. Signed
            // distances are affine over each chord, so endpoints suffice.
            for (at, walls) in [(a, previous), (b, current)] {
                let d = stop.as_dvec3() - at;
                assert!((at.z - f64::from(base.z)).abs() < 1.);
                assert!((d.x - d.z).abs() < 2.);
                let gaps = [
                    at.x - f64::from(walls[0].x),
                    f64::from(walls[1].x) - at.x,
                    (d.x + d.z) * std::f64::consts::FRAC_1_SQRT_2,
                ];
                if leg > 0 && at == a {
                    handoff = handoff.min(gaps.into_iter().fold(f64::INFINITY, f64::min));
                }
                for (min, gap) in minima.iter_mut().zip(gaps) {
                    *min = min.min(gap);
                }
            }
            println!(
                "split {crushed} {leg} {minima:?} {handoff} {:?}",
                b - base.as_dvec3()
            );
            previous = current;
        }
        assert!(handoff >= 0.55);
        if crushed {
            let best = f64::from(previous[1].x - previous[0].x) * 0.5;
            let spacing = f64::from(base.x.next_up() - base.x);
            assert!((minima[0].min(minima[1]) - best).abs() <= spacing);
            assert!(minima[2] >= 0.55);
        } else {
            assert!(minima.into_iter().all(|gap| gap >= 0.55));
            assert!(p.position.x > base.x + 0.13);
        }
    }
}

#[test]
fn wave99_controller_damage_stream() {
    use crate::{Hazard, HazardKind};
    let mut sim = parked_session();
    sim.set_ai_skill(crate::AiSkill::Hard);
    let rt = sim.mission_runtime.as_mut().unwrap();
    rt.script
        .commands
        .extend(["sit", "pushCam", "popCam"].map(String::from));
    let van = rt.vehicle_handle(&sim.vehicles[0]).unwrap();
    assert!(!sim.vehicles[0].script_controlled);
    command(&mut sim, "sit", &[van]);
    assert!(sim.vehicles[0].script_controlled);
    assert!(!sim.pedestrian.script_controlled);
    command(&mut sim, "pushCam", &[]);
    assert!(sim.pedestrian.script_controlled);
    command(&mut sim, "popCam", &[]);
    assert!(!sim.pedestrian.script_controlled);

    for (controlled, expected) in [(false, 2500.), (true, 7000.)] {
        let mut run = sim.clone();
        run.pedestrian.script_controlled = controlled;
        run.pedestrian.health = 10000.;
        run.vehicles[0].position.x -= 40.;
        run.hazards.push(Hazard {
            fire_strip: None,
            mine_sensor_is_driver: false,
            source_driver: None,
            id: 601,
            kind: HazardKind::ProximityMine,
            owner_vehicle_id: run.vehicles[0].id,
            position: run.pedestrian.position,
            radius: 3.,
            damage: 7500.,
            remaining_life: 0.,
            arm_delay: 0.,
            cosmetic: false,
        });
        run.step(FIXED_DT, &Default::default());
        assert_eq!(run.pedestrian.health, expected);
        println!(
            "DAMAGE ped {controlled} {:08x}",
            run.pedestrian.health.to_bits()
        );
    }
    let mut exit = sim.clone();
    exit.player_control = ControlMode::InVehicle(exit.vehicles[0].id);
    exit.vehicles[0].seat_driver(true, None);
    assert!(exit.force_exit_to_pedestrian());
    assert!(!exit.vehicles[0].script_controlled);

    // The original attacker remains attached across refresh. Change
    // its controller mid-burn while the target stays under orders.
    sim.vehicles[0].spec.shields.fire_shield = false;
    sim.vehicles[0].armor = 10000.;
    let mut source = sim.vehicles[0].clone();
    source.id = 99;
    source.team = 2;
    source.position.x += 40.;
    sim.vehicles.push(source);
    sim.vehicle_weapons.push(vec![]);
    sim.vehicle_specials.push(vec![]);
    sim.hazards.push(Hazard {
        fire_strip: None,
        mine_sensor_is_driver: false,
        source_driver: None,
        id: 600,
        kind: HazardKind::FirePatch,
        owner_vehicle_id: 99,
        position: sim.vehicles[0].position,
        radius: 1.5,
        damage: 3000.,
        remaining_life: 15.,
        arm_delay: 0.,
        cosmetic: false,
    });
    sim.step(FIXED_DT, &Default::default());
    sim.hazards[0].owner_vehicle_id = sim.vehicles[0].id;
    for (controlled, expected) in [(true, 4.5), (false, 11.25), (true, 4.5)] {
        sim.vehicles[1].script_controlled = controlled;
        let armor = sim.vehicles[0].armor;
        sim.step(FIXED_DT, &Default::default());
        let v = &sim.vehicles[0];
        assert_eq!(v.threats.fire_owner, Some(99));
        assert_eq!(armor - v.armor, expected);
        println!("DAMAGE order {controlled} {:08x}", v.armor.to_bits());
    }
    for (flag, expected) in [(false, 7500.), (true, 3000.)] {
        let mut cars = sim.vehicles.clone();
        cars[1].script_controlled = flag;
        let mut mine = sim.hazards[0].clone();
        mine.kind = HazardKind::ProximityMine;
        mine.damage = 7500.;
        mine.radius = 3.;
        mine.owner_vehicle_id = 99;
        mine.position = cars[0].position;
        let before = cars[0].armor;
        crate::weapons::step_projectiles_and_hazards(
            FIXED_DT,
            &sim.world,
            &mut cars,
            &mut vec![],
            &mut vec![mine],
            &mut vec![],
            &mut vec![],
        );
        assert_eq!(before - cars[0].armor, expected);
        println!("DAMAGE blast {flag} {:08x}", cars[0].armor.to_bits());
    }
}

#[test]
fn wave100_crush_release() {
    crush_release(380..=430, None);
}

#[test]
fn wave101_dual_static_crush() {
    crush_release(180..=206, Some(0.591));
}

#[test]
fn wave102_tight_dual_static() {
    crush_release(200..=200, Some(0.582));
}

fn crush_release(offsets: std::ops::RangeInclusive<i32>, rear_offset: Option<f32>) {
    let dual = rear_offset.is_some();
    let tight = rear_offset == Some(0.582);
    use super::wave66::panel;
    use crate::pedestrian::PedestrianInput;
    use glam::DVec3;
    let base = Vec3::new(2048., 12., 2048.);
    let distance = |p: DVec3, [a, b]: [DVec3; 2]| {
        let edge = (b - a).with_y(0.);
        let d = (p - a).with_y(0.);
        (d - edge * (d.dot(edge) / edge.length_squared()).clamp(0., 1.)).length()
    };
    for mm in offsets {
        for sign in [-1., 1.] {
            let mut sim = parked_session();
            let world = &mut sim.world;
            deck(world, base, Quat::IDENTITY);
            let tip = base + Vec3::new(mm as f32 / 1000., 0., if dual { 0.52 } else { 0.40 });
            let stops = if dual {
                [Vec3::X, Vec3::Z]
            } else {
                [Vec3::new(1., 0., 0.25), Vec3::new(-0.25, 0., 1.)]
            };
            let back = base - Vec3::Z * rear_offset.unwrap_or_default();
            if dual {
                world.mesh_colliders.push(
                    make_mesh_collider(
                        Some(51),
                        "back".into(),
                        false,
                        vec![],
                        panel(back - Vec3::X, Vec3::X * 2.).into(),
                    )
                    .unwrap(),
                );
            }
            let first_leaf = world.mesh_colliders.len() + 1;
            world.mesh_colliders.push(
                make_mesh_collider(
                    Some(50),
                    "corner".into(),
                    false,
                    vec![],
                    stops
                        .into_iter()
                        .flat_map(|span| panel(tip, span))
                        .collect(),
                )
                .unwrap(),
            );
            let mut p = PedestrianState {
                position: base,
                yaw: std::f32::consts::FRAC_PI_2,
                stride_points: Some(vec![base]),
                ..Default::default()
            };
            let pose = |x: f32, gap: f32, angle: f32| {
                let rot = Quat::from_rotation_y(angle * sign);
                [-0.5, 0.5].map(|s| {
                    [-2., 2.].map(|z| base + Vec3::X * x + rot * Vec3::new(s * gap, 0., z))
                })
            };
            let mut old = pose(0., 1.2, 0.);
            let mut touch = [false; 2];
            let mut witness = base.as_dvec3();
            for (leg, (x, gap, angle)) in [
                (0.07, 1.2, 0.02),
                (0.12, 1.04, 0.04),
                (0.18, 1.04, 0.02),
                (0.24, 1.04, 0.),
                (0.30, 1.04, -0.02),
                (0.36, 1.2, -0.04),
                (0.42, 1.2, -0.02),
            ]
            .into_iter()
            .enumerate()
            {
                world.wall_sweeps.clear();
                let new = pose(x, gap, angle);
                for (i, [a, b]) in new.into_iter().enumerate() {
                    let idx = first_leaf + i;
                    let mesh = make_mesh_collider(
                        Some(idx as u32),
                        "jamb".into(),
                        false,
                        vec![],
                        panel(a, b - a).into(),
                    )
                    .unwrap();
                    if leg == 0 {
                        world.mesh_colliders.push(mesh);
                    } else {
                        world.mesh_colliders[idx] = mesh;
                    }
                    world.set_wall_sweep(idx, &[(0, old[i][0]), (2, old[i][1])], 0.00012);
                }
                let a = p.position.as_dvec3();
                stress_stride(
                    &mut p,
                    PedestrianInput {
                        roll_right: true,
                        ..Default::default()
                    },
                    world,
                    FIXED_DT,
                );
                let b = p.position.as_dvec3();
                assert_eq!(p.stride_points.as_ref().unwrap().len(), leg + 2);
                let static_gap = |v| {
                    stops
                        .map(|span| distance(v, [tip, tip + span].map(|q| q.as_dvec3())))
                        .into_iter()
                        .fold(f64::INFINITY, f64::min)
                };
                let mut check = |a: DVec3, b: DVec3, oracle: bool| {
                    let d = (b - a).with_y(0.);
                    let t =
                        ((tip.as_dvec3() - a).dot(d) / d.length_squared().max(1e-20)).clamp(0., 1.);
                    // Below the horizontal face the closest point is either
                    // its tip or its perpendicular foot. Along the chord a
                    // face minimum occurs at an end or at the switch.
                    let mut fixed = static_gap(a + t * d);
                    if dual {
                        for at in [a, b] {
                            assert!(at.z < f64::from(tip.z) && at.x < f64::from(tip.x) + 1.);
                            assert!((at.x - f64::from(back.x)).abs() < 1.);
                            if !oracle && static_gap(at) < 0.552 {
                                if at.x <= f64::from(tip.x) {
                                    touch[0] = true;
                                } else if touch[0] {
                                    touch[1] = true;
                                }
                            }
                            fixed = fixed.min(static_gap(at));
                        }
                        if d.x != 0. {
                            let switch = ((f64::from(tip.x) - a.x) / d.x).clamp(0., 1.);
                            fixed = fixed.min(static_gap(a + switch * d));
                        }
                        let rear = a.z.min(b.z) - f64::from(back.z);
                        println!("dual {mm} {sign} {leg} {rear} {fixed} {touch:?}");
                        assert!(rear >= 0.55);
                    } else {
                        for span in stops {
                            for at in [a, b] {
                                assert!((at - tip.as_dvec3()).dot(span.as_dvec3()) <= 0.);
                            }
                        }
                    }
                    assert!(fixed >= 0.55 && d.length() < 0.275);
                    assert!((1..8).contains(&p.swept_passes));
                    let mut swept = f64::INFINITY;
                    let mut end = [0.; 2];
                    for k in 0..=1024 {
                        let u = k as f64 / 1024.;
                        end = [0, 1].map(|i| {
                            distance(
                                a.lerp(b, u),
                                [0, 1].map(|j| old[i][j].as_dvec3().lerp(new[i][j].as_dvec3(), u)),
                            )
                        });
                        swept = swept.min(end[0].min(end[1]));
                    }
                    // Bound unsampled relative motion by half an interval at
                    // the combined walker and fastest endpoint speed.
                    let speed = (0..2)
                        .flat_map(|i| {
                            (0..2).map(move |j| (new[i][j] - old[i][j]).as_dvec3().length())
                        })
                        .fold(0., f64::max);
                    swept -= (speed + d.length()) / 2048.;
                    // Require the same continuous bound on both paths.
                    let floor = if tight { 0.5196 } else { 0.5185 };
                    let limit = if gap < 1.1 { floor } else { 0.55 };
                    if tight {
                        assert!(p.swept_passes <= 3);
                        println!(
                            "tight {sign} {leg} {oracle} {:?} {fixed} {swept} {} {}",
                            b - base.as_dvec3(),
                            end[0].min(end[1]),
                            p.swept_passes
                        );
                    }
                    assert!(end.into_iter().all(|v| v >= limit));
                    assert!(swept >= if leg == 5 { floor } else { limit });
                    println!(
                        "jamb {mm} {sign} {leg} {} {fixed} {} {swept} {} {}",
                        p.swept_passes,
                        static_gap(b),
                        end[0].min(end[1]),
                        d.length()
                    );
                };
                check(a, b, false);
                if tight {
                    // Independent continuous polyline on the stored grid.
                    // Keep Wave 101's second endpoint and track the opening
                    // center at constant Z for the rest of the crush.
                    let next = if leg == 0 {
                        (base + Vec3::new(0.0205, 0., -0.00037)).as_dvec3()
                    } else {
                        let center = if leg == 1 && sign < 0. {
                            0.12125
                        } else {
                            x - (angle * sign).tan() * 0.03198
                        };
                        (base + Vec3::new(center, 0., -0.03198)).as_dvec3()
                    };
                    check(witness, next, true);
                    witness = next;
                }
                old = new;
            }
            if dual {
                assert_eq!(touch, [true; 2]);
            }
        }
    }
}

#[test]
fn wave101_restored_mine() {
    use crate::{Hazard, HazardKind, weapons::step_projectiles_and_hazards};
    for (case, seated, source, expected_source) in [
        ("empty", None, None, None),
        ("occupied", Some("Driver"), None, Some("Driver")),
        ("swapped", Some("USER"), Some("Driver"), Some("Driver")),
        ("dismounted", None, Some("Driver"), Some("Driver")),
    ] {
        let mut sim = parked_session();
        let car = &mut sim.vehicles[0];
        car.armor = 10000.;
        car.occupied = seated.is_some();
        car.is_player = seated == Some("USER");
        car.mission_driver = seated.filter(|_| !car.is_player).map(str::to_owned);
        let mut mine = Hazard {
            id: 650,
            owner_vehicle_id: car.id,
            fire_strip: None,
            mine_sensor_is_driver: false,
            source_driver: source.map(str::to_owned),
            kind: HazardKind::ProximityMine,
            position: car.position,
            radius: 3.,
            damage: 7500.,
            remaining_life: 10.,
            arm_delay: 0.,
            cosmetic: false,
        };
        let live = mine.clone();
        mine.restore_retail_mine_references(&sim.vehicles);
        assert_eq!(mine.source_driver.as_deref(), expected_source);
        assert_eq!(mine.mine_sensor_is_driver, seated.is_some());
        // A later occupancy change cannot retarget either retained slot.
        sim.vehicles[0].occupied = seated.is_none();
        sim.vehicles[0].is_player = false;
        sim.vehicles[0].mission_driver = None;
        let mut mines = vec![live, mine];
        step_projectiles_and_hazards(
            FIXED_DT,
            &sim.world,
            &mut sim.vehicles,
            &mut vec![],
            &mut mines,
            &mut vec![],
            &mut vec![],
        );
        assert!(!mines[0].mine_sensor_is_driver);
        assert_eq!(mines.len(), if seated.is_some() { 1 } else { 2 });
        let armor = sim.vehicles[0].armor;
        assert_eq!(armor, if seated.is_some() { 2500. } else { 10000. });
        println!(
            "DAMAGE restored {case} {} {:08x}",
            mines.len(),
            armor.to_bits()
        );
    }
}

#[test]
fn wave100_driver_sources() {
    use crate::{HazardKind, WeaponClass, weapons::fire_weapon_slot};
    // Give a scripted walker an empty chassis. A USER carjack clears
    // the chassis, leaving the displaced actor's controller intact.
    let mut sim = parked_session();
    sim.set_ai_skill(crate::AiSkill::Hard);
    let rt = sim.mission_runtime.as_mut().unwrap();
    rt.script
        .commands
        .extend(["enterVehicle", "sit", "pushCam", "popCam"].map(String::from));
    let van = rt.vehicle_handle(&sim.vehicles[0]).unwrap();
    let actor = rt.script.objects.len() as i32;
    rt.script.objects.push("Driver".into());
    let door = PedestrianState::start_at_parked_car(&sim.vehicles[0], &sim.world).unwrap();
    rt.pedestrians.insert(actor, door.clone());
    command(&mut sim, "sit", &[actor]);
    command(&mut sim, "enterVehicle", &[actor, van]);
    assert!(!sim.vehicles[0].script_controlled);
    assert!(
        sim.mission_runtime
            .as_ref()
            .unwrap()
            .driver_scripted("Driver")
    );
    command(&mut sim, "sit", &[van]);
    assert!(sim.vehicles[0].script_controlled);
    for class in [WeaponClass::DropperMine, WeaponClass::DropperFire] {
        let mut slot = weapon108("Mine_Dropper", 20, 0.5, 7500., "Dropper1");
        slot.class = class;
        slot.damage = 7500.;
        assert!(fire_weapon_slot(
            &mut slot,
            &sim.vehicles[0],
            None,
            false,
            &sim.world,
            &mut sim.next_id,
            &mut sim.projectiles,
            &mut sim.hazards,
            &mut sim.events
        ));
    }
    let [mut mine, mut patch, second] = std::mem::take(&mut sim.hazards)
        .try_into()
        .expect("one mine and two initial fire strip centers");
    assert_eq!(patch.source_driver, second.source_driver);
    assert_eq!(mine.source_driver.as_deref(), Some("Driver"));
    assert_eq!(patch.source_driver, mine.source_driver);
    sim.pedestrian = door;
    sim.step(
        FIXED_DT,
        &PlayerCommand {
            toggle_exit_enter: true,
            ..Default::default()
        },
    );
    assert!(sim.vehicles[0].is_player && !sim.vehicles[0].script_controlled);
    assert!(sim.mission_runtime.as_ref().unwrap().pedestrians[&actor].script_controlled);
    // The same chassis cannot trigger its mine after a driver change.
    mine.position = sim.vehicles[0].position;
    sim.hazards.push(mine);
    command(&mut sim, "pushCam", &[]);
    assert_eq!(sim.hazards.len(), 1);
    assert!(sim.vehicles[0].script_controlled);
    sim.vehicles[0].spec.shields.fire_shield = false;
    sim.vehicles[0].armor = 20000.;
    patch.position = sim.vehicles[0].position;
    sim.hazards.push(patch);
    sim.step(FIXED_DT, &Default::default());
    assert_eq!(sim.vehicles[0].fire_driver.as_deref(), Some("Driver"));
    // A refresh from the current chassis must not replace the driver.
    sim.hazards
        .iter_mut()
        .find(|h| h.kind == HazardKind::FirePatch)
        .unwrap()
        .source_driver = None;
    for (flag, fire, blast) in [(true, 4.5, 3000.), (false, 11.25, 7500.)] {
        let mut run = sim.clone();
        run.mission_runtime
            .as_mut()
            .unwrap()
            .pedestrians
            .get_mut(&actor)
            .unwrap()
            .script_controlled = flag;
        let armor = run.vehicles[0].armor;
        run.step(FIXED_DT, &Default::default());
        assert_eq!(run.vehicles[0].fire_driver.as_deref(), Some("Driver"));
        assert_eq!(armor - run.vehicles[0].armor, fire);
        let mine = run
            .hazards
            .iter_mut()
            .find(|h| h.kind == HazardKind::ProximityMine)
            .unwrap();
        mine.position = run.vehicles[0].position;
        mine.remaining_life = 0.;
        run.step(FIXED_DT, &Default::default());
        let delta = armor - run.vehicles[0].armor;
        assert!((delta - 2. * fire - blast).abs() < 0.01, "{delta}");
        println!(
            "DAMAGE swap {flag} {:08x} {:08x}",
            fire.to_bits(),
            delta.to_bits()
        );
    }
    // A driver's controller remains independent while aboard.
    sim.hazards.clear();
    sim.pedestrian.script_controlled = true;
    assert!(sim.force_exit_to_pedestrian());
    assert!(sim.pedestrian.script_controlled && !sim.vehicles[0].script_controlled);
    command(&mut sim, "popCam", &[]);
    assert!(!sim.pedestrian.script_controlled);
}

#[test]
fn wave100_result_during_burn() {
    use i82_formats::slc::SlcInstruction;
    for result in ["successAll", "failAll", "failAllObj"] {
        let mut sim = parked_session();
        sim.set_ai_skill(crate::AiSkill::Hard);
        let rt = sim.mission_runtime.as_mut().unwrap();
        let cmd = rt.script.commands.len() as i32;
        rt.script.commands.push(result.into());
        rt.threads.push(VmThread {
            pc: rt.script.instructions.len(),
            bp: 0,
            stack: vec![],
            cond: false,
            args: vec![],
            finished: false,
        });
        rt.script.instructions.push(SlcInstruction {
            opcode: SlcOpcode::CallBuiltin as i32,
            arg: cmd,
        });
        let car = &mut sim.vehicles[0];
        car.script_controlled = true;
        car.spec.shields.fire_shield = false;
        crate::weapons::ignite_vehicle(car, true, true, &mut sim.events);
        let before = car.armor;
        let events = sim.step(FIXED_DT, &Default::default());
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, SimEvent::MissionResult { .. }))
        );
        // VM result -> global +0x2e0 (0x100f017e). The separate
        // controller clear at 0x10026cd4 tests global +0x40.
        let events = delayed_result(&mut sim, 0);
        assert!(events.iter().any(|e| matches!(e, SimEvent::MissionResult { succeeded, .. } if *succeeded == (result == "successAll"))));
        assert!(sim.vehicles[0].script_controlled);
        let loss = before - sim.vehicles[0].armor;
        assert_eq!(loss, 4.5);
        println!("DAMAGE result {result} {:08x}", loss.to_bits());
    }
}

#[test]
fn wave102_match_conditions() {
    use crate::modes::{GameMode, ModeRuntime};
    use crate::world::TroutZone;
    let mut sim = parked_session();
    let cars = &mut sim.vehicles;
    cars[0].occupied = true;
    cars[0].team = 1;
    let pos = cars[0].position;
    let world = &mut sim.world;
    let mut events = Vec::new();
    let mut race = ModeRuntime::new(GameMode::Race, world, cars);
    race.race.as_mut().unwrap().checkpoints = vec![pos];
    race.condition_limit = 2;
    race.race.as_mut().unwrap().total_laps = 2;
    race.step(1.125, world, cars, &mut events);
    assert!(!race.match_over);
    assert_eq!(race.scores[0].score, (2 << 22) - 112);
    race.step(2.375, world, cars, &mut events);
    assert_eq!(race.scores[0].score, (3 << 22) - 350);
    assert!(race.match_over && !race.match_exit_due());
    let deadline = race.match_exit_deadline.unwrap();
    assert_eq!(deadline, 23.5);
    let count = events.len();
    race.step(20., world, cars, &mut events);
    assert!(!race.match_exit_due());
    race.step(FIXED_DT, world, cars, &mut events);
    assert!(race.match_exit_due());
    assert_eq!(race.match_exit_deadline, Some(deadline));
    assert_eq!(events.len(), count);
    println!(
        "MISSION limits race {} {} {}",
        race.scores[0].score,
        deadline.to_bits(),
        race.match_exit_due()
    );

    // Use signed ranking before stripping bit 31. A trailing record
    // with more high bits after masking must not end the race.
    let mut race = ModeRuntime::new(GameMode::Race, world, cars);
    race.race.as_mut().unwrap().checkpoints = vec![pos + Vec3::X * 100.];
    race.condition_limit = 3;
    race.scores[0].score = (3 << 22) - 1;
    let mut other = race.scores[0].clone();
    other.vehicle_id += 1;
    other.score = i32::MIN | (4 << 22);
    race.scores.push(other);
    race.step(FIXED_DT, world, cars, &mut events);
    assert!(!race.match_over);
    race.scores[0].score += 1;
    for (reverse, timed, tied) in [
        (false, false, true),
        (true, false, false),
        (false, true, false),
    ] {
        let mut order = race.clone();
        order.scores[1].score = (3 << 22) + 1;
        order.scores[1].player_name = "Faster".into();
        if reverse {
            order.scores.reverse();
        }
        if timed {
            order.time_limit_sec = FIXED_DT;
        }
        order.step(FIXED_DT, world, cars, &mut events);
        assert!(order.match_over);
        assert_eq!(order.status_banner.starts_with("DRAW"), tied);
        assert_eq!(order.status_banner.contains("Faster"), !tied);
        println!(
            "MISSION limits order {reverse} {timed} {}",
            order.status_banner
        );
    }
    race.scores[1].score = 3 << 22;
    race.step(FIXED_DT, world, cars, &mut events);
    assert!(race.match_over && race.status_banner.starts_with("DRAW"));

    let mut scored = ModeRuntime::new(GameMode::Scored, world, cars);
    scored.condition_limit = 2;
    scored.scores[0].cash = 1599;
    scored.step(FIXED_DT, world, cars, &mut events);
    assert!(!scored.match_over);
    scored.scores[0].cash += 1;
    scored.step(FIXED_DT, world, cars, &mut events);
    assert!(scored.match_over);

    let mut potato = ModeRuntime::new(GameMode::HotPotato, world, cars);
    potato.condition_limit = 2;
    potato.scores[0].wins = 2;
    potato.scores[0].score = 2;
    potato.step(FIXED_DT, world, cars, &mut events);
    assert!(potato.match_over);
    let mut timed = ModeRuntime::new(GameMode::KillFest, world, cars);
    timed.time_limit_sec = 1.;
    timed.step(1., world, cars, &mut events);
    assert!(!timed.match_over);
    timed.step(FIXED_DT, world, cars, &mut events);
    assert!(timed.match_over);
    println!(
        "MISSION limits ordinary {} {} {}",
        scored.scores[0].cash,
        potato.scores[0].score,
        timed.match_exit_deadline.unwrap().to_bits()
    );

    world.trout_zones = [1, 2]
        .map(|team| TroutZone {
            team,
            position: pos,
            radius: 2.,
        })
        .into();
    for limit in [0, 6, 7] {
        let mut ctt = ModeRuntime::new(GameMode::CaptureTheTrout, world, cars);
        ctt.condition_limit = limit;
        ctt.team_scores[1] = 5;
        ctt.scores[0].catches = 5;
        ctt.scores[0].score = 5;
        ctt.trouts[1].carrier_vehicle_id = Some(cars[0].id);
        ctt.step(FIXED_DT, world, cars, &mut events);
        assert_eq!(ctt.team_scores[1], 6);
        assert_eq!(ctt.match_over, limit == 6);
        println!("MISSION limits ctt {limit} {}", ctt.match_over);
    }
}

#[test]
fn wave102_retail_burn_reload() {
    use crate::{Hazard, HazardKind};
    for patch in [false, true] {
        let mut sim = parked_session();
        sim.set_ai_skill(crate::AiSkill::Hard);
        let car = &mut sim.vehicles[0];
        car.spec.shields.fire_shield = false;
        car.position = sim.pedestrian.position - Vec3::X * 30.;
        car.threats.fire_timer = 3.25;
        car.threats.fire_rate_mult = 0.4;
        car.threats.fire_owner = Some(9);
        car.fire_driver = Some("Driver".into());
        let armor = car.armor;
        car.reset_retail_burn_status();
        assert_eq!(car.threats.fire_timer, 0.);
        assert_eq!(car.threats.fire_rate_mult, 0.);
        assert_eq!(car.threats.fire_owner, None);
        assert!(car.fire_driver.is_none());
        if patch {
            sim.hazards.push(Hazard {
                id: 1,
                kind: HazardKind::FirePatch,
                fire_strip: None,
                mine_sensor_is_driver: false,
                owner_vehicle_id: 99,
                source_driver: None,
                position: car.position,
                radius: 1.5,
                damage: 3000.,
                remaining_life: 15.,
                arm_delay: 0.,
                cosmetic: false,
            });
        }
        sim.step(FIXED_DT, &Default::default());
        let damage = if patch { 900. * FIXED_DT } else { 0. };
        assert_eq!(sim.vehicles[0].armor, armor - damage);
        assert_eq!(
            sim.vehicles[0].threats.fire_timer,
            if patch { 7. - FIXED_DT } else { 0. }
        );
        sim.step(FIXED_DT, &Default::default());
        let car = &sim.vehicles[0];
        assert_eq!(car.threats.fire_owner, patch.then_some(99));
        assert_eq!(armor - car.armor, 2. * damage);
        println!(
            "DAMAGE reload {patch} {:?} {:08x}",
            car.threats.fire_owner,
            (armor - car.armor).to_bits()
        );
    }
}

pub(super) fn wave103_roster() -> Vec<VehicleState> {
    use crate::vehicle::VehiclePhysicsSpec;
    [(1, 1, "Blue"), (2, 2, "Red"), (3, 1, "Sky"), (4, 2, "Rose")]
        .map(|(id, team, name)| {
            VehicleState::spawn(
                id,
                team,
                name,
                true,
                id == 1,
                VehiclePhysicsSpec::fallback_muscle(),
                Vec3::new(100., 12., 100.),
                Quat::IDENTITY,
            )
        })
        .into()
}

#[test]
fn wave103_kill_ledger() {
    use crate::modes::{GameMode, ModeRuntime};
    let world = parked_session().world;
    let mut cars = wave103_roster();
    let mut events = Vec::new();
    for teams in [0, 2] {
        let mut mode = ModeRuntime::new(GameMode::KillFest, &world, &cars);
        mode.team_count = teams;
        mode.condition_limit = 2;
        // Equal vehicle team values are incidental in FFA.
        for (victim, attacker) in [
            (1, None),
            (1, Some(1)),
            (2, Some(1)),
            (3, Some(1)),
            (2, Some(99)),
            (99, Some(1)),
        ] {
            mode.record_kill(victim, attacker, &cars, None, &mut events);
        }
        let r = &mode.scores[0];
        assert_eq!(
            (r.score, r.kills, r.deaths),
            if teams == 0 { (0, 2, 2) } else { (-2, 1, 2) }
        );
        assert_eq!(mode.scores[1].deaths, 2);
        assert_eq!(mode.scores[1].score, 0);
        assert_eq!(mode.team_scores[1], if teams == 0 { 0 } else { -2 });
        println!(
            "MISSION ledger {teams} {} {} {} {:?}",
            r.score, r.kills, r.deaths, mode.team_scores
        );
        mode.step(FIXED_DT, &world, &mut cars, &mut events);
        assert!(!mode.match_over);
    }
    let mut mode = ModeRuntime::new(GameMode::Scored, &world, &cars);
    mode.team_count = 2;
    mode.scores[0].set_retail_cash(1599.875);
    for (victim, attacker, net) in [
        (2, Some(1), 1),
        (3, Some(1), 0),
        (1, None, -1),
        (1, Some(1), -2),
    ] {
        mode.record_kill(victim, attacker, &cars, None, &mut events);
        let row = &mode.scores[0];
        assert_eq!(mode.net_kills_and_saves(row), (net, 0));
        assert_eq!((row.score, row.cash), (1599, 1599));
        println!(
            "MISSION ledger scored {victim} {net} {} {}",
            row.cash, row.deaths
        );
    }
    for (cash, expected) in [
        (-1.875, -1),
        (-0.75, 0),
        (2147483648., i32::MIN),
        (4294967296., 0),
    ] {
        mode.scores[0].set_retail_cash(cash);
        assert_eq!(mode.scores[0].cash, expected);
    }
    let mut mode = ModeRuntime::new(GameMode::CaptureTheTrout, &world, &cars);
    for (victim, attacker, team, expected) in
        [(3, Some(1), 2, -1), (2, Some(1), 1, 0), (1, None, 2, -1)]
    {
        mode.trouts = vec![crate::modes::TroutState {
            team,
            home_pos: Vec3::ZERO,
            position: Vec3::ZERO,
            carrier_vehicle_id: Some(victim),
            at_home: false,
            dropped_timer: 0.,
        }];
        mode.record_kill(victim, attacker, &cars, None, &mut events);
        assert_eq!(mode.net_kills_and_saves(&mode.scores[0]), (0, expected));
        assert_eq!(mode.trouts[0].carrier_vehicle_id, None);
        println!("MISSION ledger trout {victim} {expected}");
    }
}

#[test]
fn wave103_ranking() {
    use crate::modes::{GameMode, ModeRuntime};
    let world = parked_session().world;
    let mut cars = wave103_roster();
    // Condition compares every qualifier, timeout only running leaders.
    // A later row of the same team can clear the previous tie.
    for (teams, timed, values, expected) in [
        (0, false, [3, 2, 0, 0], "DRAW"),
        (0, true, [3, 2, 0, 0], "Blue"),
        (0, true, [-3, -2, -2, -4], "DRAW"),
        (2, false, [1, 1, 1, 0], "Blue team has won! (Blue leads)"),
        (2, false, [1, 2, 1, 0], "DRAW"),
        (2, false, [2, 2, 0, 0], "DRAW"),
        (2, false, [2, 1, 3, 0], "Blue team has won! (Sky leads)"),
        (2, true, [3, 2, -3, 0], "Blue team has won! (Blue leads)"),
        (2, true, [1, 2, 1, -1], "DRAW"),
        (2, true, [2, 2, -1, 0], "Red team has won! (Red leads)"),
    ] {
        let mut mode = ModeRuntime::new(GameMode::KillFest, &world, &cars);
        mode.team_count = teams;
        mode.condition_limit = 2;
        if timed {
            mode.time_limit_sec = FIXED_DT;
        }
        for (row, value) in mode.scores.iter_mut().zip(values) {
            row.score = value;
        }
        let mut events = Vec::new();
        mode.step(2. * FIXED_DT, &world, &mut cars, &mut events);
        assert!(
            mode.match_over && mode.status_banner.contains(expected),
            "{}",
            mode.status_banner
        );
        assert_eq!(events.len(), 1);
        println!(
            "MISSION rank {teams} {timed} {values:?} {}",
            mode.status_banner
        );
    }
    for mode in [
        GameMode::Scored,
        GameMode::HotPotato,
        GameMode::CaptureTheTrout,
    ] {
        for timed in [true, false] {
            let mut run = ModeRuntime::new(mode, &world, &cars[..2]);
            run.condition_limit = 2;
            if timed {
                run.time_limit_sec = FIXED_DT;
            }
            for (i, row) in run.scores.iter_mut().enumerate() {
                row.set_retail_cash(1600.125 + i as f32 * 0.75);
                row.kills = i as u32;
                row.wins = 3 + i as u32;
                row.losses = 1 + i as u32;
                row.catches = 2;
                row.score = 10 + i as i32;
            }
            run.step(2. * FIXED_DT, &world, &mut cars[..2], &mut vec![]);
            assert!(run.match_over && run.status_banner.starts_with("DRAW"));
            println!("MISSION rank {mode:?} {timed} {}", run.status_banner);
        }
    }
}

#[test]
fn wave103_potato() {
    use crate::modes::{GameMode, ModeRuntime};
    let world = parked_session().world;
    let mut cars = wave103_roster();
    let mut mode = ModeRuntime::new(GameMode::HotPotato, &world, &cars);
    let mut events = Vec::new();
    mode.handle_vehicle_collision(1, 2, &cars, &mut events);
    let stats = |m: &ModeRuntime| {
        m.scores
            .iter()
            .map(|r| (r.carries, r.wins, r.losses, r.score))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        stats(&mode),
        [(1, 0, 0, 0), (1, 0, 0, 0), (0, 0, 0, 0), (0, 0, 0, 0)]
    );
    mode.record_kill(3, Some(1), &cars, None, &mut events);
    assert_eq!(mode.scores[2].losses, 0);
    mode.record_kill(3, Some(3), &cars, None, &mut events);
    mode.record_kill(3, None, &cars, None, &mut events);
    assert_eq!(mode.scores[2].score, -2);
    cars[3].destroyed = true;
    mode.potato.as_mut().unwrap().timer = FIXED_DT;
    mode.step(FIXED_DT, &world, &mut cars, &mut events);
    assert!(cars[1].destroyed);
    assert_eq!(
        stats(&mode),
        [(1, 1, 0, 1), (1, 0, 1, -1), (0, 1, 2, -1), (0, 0, 0, 0)]
    );
    assert_eq!(mode.potato.as_ref().unwrap().carrier_vehicle_id, None);
    println!("MISSION potato {:?}", stats(&mode));
}

#[test]
fn wave103_transmission() {
    use crate::vehicle::{VehicleInput, step_vehicle};
    let world = parked_session().world;
    for (grounded, skid, speed, gear, rpm, grind) in [
        (true, false, 0., 0, 1050., true),
        (true, true, 0., 1, 1247.5, false),
        (false, false, 0., 1, 1247.5, false),
        // 0x1007cec3 leaves the incoming first gear in place.
        (false, false, -40., 1, 1322.5, false),
    ] {
        let mut car = wave103_roster().remove(0);
        car.internal_damage.transmission = 1.;
        car.gear = 1;
        car.grounded = grounded;
        car.skidding = skid;
        car.velocity = Vec3::Z * speed;
        let input = VehicleInput {
            throttle: if speed < 0. { 0. } else { 1. },
            brake: if speed < 0. { 1. } else { 0. },
            ..Default::default()
        };
        let ev = step_vehicle(&mut car, input, &world, FIXED_DT);
        assert_eq!((car.gear, car.rpm, ev.trans_grind), (gear, rpm, grind));
        println!(
            "DAMAGE transmission {grounded} {skid} {speed} {} {:08x} {}",
            car.gear,
            car.rpm.to_bits(),
            ev.trans_grind
        );
    }
}

#[test]
fn wave104_solo_cash() {
    use crate::{SimSession, modes::GameMode};
    use i82_formats::ascii::{MsaLevel, ObjectPlacement};
    use i82_vfs::MemoryOverlayProvider;
    let placement = |id, team, cash: &str, driver: &str| ObjectPlacement {
        file: "test.vdf".into(),
        transform: glam::Mat3::IDENTITY.to_cols_array_2d(),
        position: [100. + 10. * id as f32, 0., 100.],
        driver: Some("driver.stf".into()),
        driver_id: Some(format!("D{id}")),
        name: format!("car{id}"),
        team,
        extra_fields: vec![
            ("Cash".into(), cash.into()),
            ("driver_cash".into(), driver.into()),
        ],
    };
    let mut msa = MsaLevel {
        user: Some(placement(1, 1, "0", "0")),
        objects: vec![
            placement(2, 2, "500", "500"),
            placement(3, 1, "50", "0"),
            placement(4, 0, "200.375", "0"),
            placement(5, 2, "0.75", "0"),
            placement(6, 2, "-1", "0"),
            placement(7, 0, "12000", "0"),
            placement(8, 2, "100", "0"),
            placement(9, 2, "0", "0"),
        ],
        ..Default::default()
    };
    msa.world.instant_action = true;
    let mut sim = SimSession::from_arena_with_mode(
        "arena.msa",
        &msa,
        crate::tests::flat_terrain(),
        &MemoryOverlayProvider::new(),
        None,
        GameMode::Scored,
        true,
    );
    for (victim, killer, peer, expected) in [
        (2, Some(1), true, 0), // network kills cannot consume either value
        (2, None, false, 0),
        (2, Some(3), false, 1000), // ally pays USER
        (2, Some(1), false, 1000),
        (3, Some(1), false, 1000),
        (4, Some(1), false, 799),
        (5, Some(1), false, 800), // fraction retained in the accumulator
        (6, Some(1), false, 900),
        (8, Some(2), false, 900), // consumed before beneficiary check
        (8, Some(1), false, 900),
        (9, Some(1), false, 900),
        (7, Some(1), false, -10000),
    ] {
        sim.local_peer_id = peer.then_some(42);
        sim.record_kill(victim, killer);
        let row = &sim.mode_runtime.scores[0];
        assert_eq!((row.cash, row.score), (expected, expected));
        assert!(sim.mode_runtime.scores[1..].iter().all(|r| r.cash == 0));
        println!(
            "MISSION solo-cash {victim} {killer:?} {peer} {} {}",
            row.cash, row.score
        );
    }
}

#[test]
fn wave104_damage_controls() {
    use crate::vehicle::{VehicleInput, step_vehicle};
    let mut world = parked_session().world;
    let mut base = wave103_roster().remove(0);
    deck(&mut world, base.position, Quat::IDENTITY);
    base.reset_at(base.position, Quat::IDENTITY);
    let mut ai = base.clone();
    ai.is_player = false;
    ai.velocity.z = 8.;
    ai.internal_damage.brakes = 1.;
    step_vehicle(
        &mut ai,
        VehicleInput {
            brake: 0.3,
            ..Default::default()
        },
        &world,
        FIXED_DT,
    );
    assert!(ai.contact_sample.brakes[0] < 0.);
    let mut stalled = base.clone();
    stalled.threats.stall_timer = 1.;
    stalled.velocity.z = -8.;
    step_vehicle(
        &mut stalled,
        VehicleInput {
            brake: 1.,
            ..Default::default()
        },
        &world,
        FIXED_DT,
    );
    assert_eq!(stalled.contact_sample.axle_drive, 0.);
    let mut rev = base.clone();
    rev.grounded = true;
    rev.velocity.z = 60.;
    rev.internal_damage.transmission = 0.75;
    rev.rpm = 6500.;
    step_vehicle(&mut rev, VehicleInput::default(), &world, FIXED_DT);
    assert!(rev.rpm > 6500.);
    rev.occupied = false;
    step_vehicle(&mut rev, VehicleInput::default(), &world, FIXED_DT);
    assert!(!rev.engine_running);
    println!(
        "DAMAGE bypass {:08x} {:08x} {:08x}",
        ai.contact_sample.brakes[0].to_bits(),
        stalled.contact_sample.axle_drive.to_bits(),
        rev.rpm.to_bits()
    );
    for (tier, damage) in [0., 0.125, 0.375, 0.625, 0.875].into_iter().enumerate() {
        let mut car = base.clone();
        car.velocity.z = 8.;
        car.internal_damage.brakes = damage;
        let input = VehicleInput {
            brake: 1.,
            handbrake: true,
            ..Default::default()
        };
        let events = step_vehicle(&mut car, input, &world, FIXED_DT);
        let [front, _, rear, _] = car.contact_sample.brakes;
        assert_eq!(front < 0., tier < 3);
        assert!(rear < 0.);
        assert_eq!(events.brake_noise, [0, 40, 60, 0, 0][tier]);
        println!(
            "DAMAGE service {tier} {:08x} {:08x} {}",
            front.to_bits(),
            rear.to_bits(),
            events.brake_noise
        );
        for (ground, skid) in [(true, false), (true, true), (false, false)] {
            let mut car = base.clone();
            car.grounded = ground;
            car.skidding = skid;
            car.internal_damage.engine = damage;
            let input = VehicleInput {
                throttle: 1.,
                steer: 1.,
                steer_is_analog: true,
                ..Default::default()
            };
            step_vehicle(&mut car, input, &world, FIXED_DT);
            assert_eq!(car.rpm, if ground && !skid { 1050. } else { 1247.5 });
            assert_eq!(car.gear, 1);
            assert_eq!(
                car.steer_angle,
                std::f32::consts::FRAC_PI_4 * if tier == 4 { 0.2 } else { 1. }
            );
            assert_eq!(car.contact_sample.axle_drive > 0., tier != 4);
            println!(
                "DAMAGE engine {tier} {ground} {skid} {:08x} {:08x} {:08x}",
                car.rpm.to_bits(),
                car.steer_angle.to_bits(),
                car.contact_sample.axle_drive.to_bits()
            );
        }
        let mut car = base.clone();
        car.internal_damage.suspension = damage;
        car.apply_damage(1., 0);
        assert_eq!(car.wheel_blown, [false; 4]);
        car.velocity = Vec3::new(3., 0., 10.);
        car.prev_wheel_comp[0] = 0.;
        let mut control = car.clone();
        control.internal_damage.suspension = 0.;
        let ev = step_vehicle(&mut car, VehicleInput::default(), &world, FIXED_DT);
        step_vehicle(&mut control, VehicleInput::default(), &world, FIXED_DT);
        assert_eq!(
            (car.velocity, car.angular_velocity),
            (control.velocity, control.angular_velocity)
        );
        assert_eq!(ev.suspension_clunk, tier != 0);
        println!(
            "DAMAGE spring {tier} {} {:08x} {:08x}",
            ev.suspension_clunk,
            car.velocity.x.to_bits(),
            car.velocity.z.to_bits()
        );
    }
}

#[test]
fn wave104_starter() {
    use crate::vehicle::{VehicleInput, step_vehicle};
    let world = parked_session().world;
    let toggle = VehicleInput {
        toggle_engine: true,
        throttle: 1.,
        ..Default::default()
    };
    // CRT seed 1 starts with 41, so health 1 fails and health 2 succeeds.
    for (damage, starts, ticks) in [(0.5, true, 80), (0.75, false, 240), (1., false, 240)] {
        let mut car = wave103_roster().remove(0);
        car.internal_damage.engine = damage;
        car.engine_running = false;
        car.rpm = 0.;
        for t in 0..ticks {
            step_vehicle(
                &mut car,
                VehicleInput {
                    toggle_engine: t < 2,
                    ..toggle
                },
                &world,
                FIXED_DT,
            );
            assert_eq!(car.engine_running, starts);
            assert_eq!((car.rpm, car.contact_sample.axle_drive), (0., 0.));
        }
        for _ in 0..2 {
            step_vehicle(
                &mut car,
                VehicleInput {
                    toggle_engine: false,
                    ..toggle
                },
                &world,
                FIXED_DT,
            );
        }
        assert_eq!(car.rpm > 0., starts);
        println!(
            "DAMAGE crank {damage} {starts} {ticks} {:08x}",
            car.rpm.to_bits()
        );
    }
}

#[test]
fn wave104_bunker_and_flat() {
    use crate::vehicle::{ChassisLocomotion, VehicleInput, step_vehicle};
    let world = parked_session().world;
    let mut car = wave103_roster().remove(0);
    car.velocity.z = 20.;
    car.wheel_blown[0] = true;
    step_vehicle(&mut car, VehicleInput::default(), &world, FIXED_DT);
    assert_eq!(car.steer_angle, 0.);
    car.spec.locomotion = ChassisLocomotion::TurretBunker;
    car.steer_axis = 1.;
    for (damage, cap) in [(0., 1.), (0.25, 0.85), (0.5, 0.6), (0.75, 0.2), (1., 0.)] {
        car.internal_damage.engine = damage;
        step_vehicle(
            &mut car,
            VehicleInput {
                steer: 1.,
                ..Default::default()
            },
            &world,
            FIXED_DT,
        );
        assert_eq!(car.angular_velocity.y, -1.8 * cap);
        assert_eq!(car.rpm, 6050.);
        println!(
            "DAMAGE bunker {damage} {:08x} {:08x}",
            car.angular_velocity.y.to_bits(),
            car.rpm.to_bits()
        );
    }
    car.internal_damage.engine = 0.;
    car.engine_running = false;
    car.rpm = 0.;
    step_vehicle(
        &mut car,
        VehicleInput {
            steer: 1.,
            toggle_engine: true,
            ..Default::default()
        },
        &world,
        FIXED_DT,
    );
    assert!(car.engine_running);
    assert_eq!((car.rpm, car.angular_velocity.y), (0., 0.));
    println!(
        "DAMAGE bunker-start {:?} {:?}",
        car.rpm, car.angular_velocity.y
    );
}

#[test]
fn wave105_step_cues() {
    for (damage, volume) in [(0., 0), (0.25, 40), (0.5, 60), (1., 0)] {
        let mut sim = parked_session();
        let mut car = wave103_roster().remove(0);
        deck(&mut sim.world, car.position, Quat::IDENTITY);
        car.reset_at(car.position, Quat::IDENTITY);
        car.velocity.z = 8.;
        car.internal_damage.brakes = damage;
        car.internal_damage.suspension = damage;
        car.prev_wheel_comp[0] = 0.;
        sim.vehicles[0] = car;
        sim.player_control = ControlMode::InVehicle(1);
        sim.mission_runtime = None;
        let cmd = PlayerCommand {
            vehicle: crate::VehicleInput {
                brake: 1.,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut cues = Vec::new();
        for event in sim.step(FIXED_DT, &cmd) {
            match event {
                SimEvent::BrakeDamageCue {
                    vehicle_id,
                    volume_pct,
                } => cues.push((vehicle_id, volume_pct)),
                SimEvent::SuspensionClunk { vehicle_id } => cues.push((vehicle_id, 0)),
                _ => {}
            }
        }
        let mut expected = Vec::new();
        if volume > 0 {
            expected.push((1, volume));
        }
        if damage > 0. {
            expected.push((1, 0));
        }
        assert_eq!(cues, expected);
        println!("DAMAGE cues {damage} {cues:?}");
        assert!(
            !sim.step(FIXED_DT, &Default::default())
                .iter()
                .any(|ev| matches!(ev, SimEvent::BrakeDamageCue { .. }))
        );
    }
}

#[test]
fn wave105_damage_order() {
    use super::wave67::shot;
    use crate::{WeaponClass::*, weapons};
    let mut cars = wave103_roster();
    let origin = cars[0].position;
    let mut events = Vec::new();
    let mut blasts = Vec::new();
    for axis in [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z] {
        cars[0].armor = 100.;
        cars[0].internal = 1000.;
        for damage in [100., 1.] {
            let hit = origin + axis;
            let proj = shot(hit, -axis, Slug, damage);
            weapons::apply_projectile_hit(&proj, hit, Some(0), &mut cars, &mut events, &mut blasts);
            assert_eq!(cars[0].armor, 0.);
            assert_eq!(cars[0].internal, if damage == 100. { 1000. } else { 999. });
        }
    }
    for class in [Mortar, Rocket, RadarMissile, IrMissile] {
        cars = wave103_roster();
        cars[0].position.x += 50.;
        cars[0].script_controlled = true;
        cars[1].position.z += 5.;
        cars[1].script_controlled = true;
        cars[2].position.y += 5.;
        cars[3].position.x += 11.;
        events.clear();
        let mut proj = shot(origin, -Vec3::Y, class, 1000.);
        proj.splash_radius = 10.;
        weapons::apply_projectile_hit(&proj, origin, Some(2), &mut cars, &mut events, &mut blasts);
        let hits: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                SimEvent::VehicleHit {
                    target_id, damage, ..
                } => Some((*target_id, *damage)),
                _ => None,
            })
            .collect();
        let mut expected = vec![(3, 1000.), (2, 300.)];
        if class == IrMissile {
            expected.push((3, 750.));
        }
        assert_eq!(hits, expected);
        let dv = cars[1].velocity;
        let dz = 4. * 750. * 5. / (5.0_f32.hypot(1.3) * cars[1].spec.mass_kg);
        assert!((dv.z - dz).abs() < 1e-5);
        assert_eq!(cars[2].velocity != Vec3::ZERO, class == IrMissile);
        println!("DAMAGE blast {class:?} {hits:?} {:08x}", dv.z.to_bits());
    }
    let mut beam = shot(origin, -Vec3::Y, OrbitalUplink, 12000.);
    beam.splash_radius = 64.;
    for (distance, expected) in [
        (8., 12000.),
        (16., 400.),
        (24., 300.),
        (48., 0.),
        (60., -150.),
        (64., -200.),
        (65., 0.),
    ] {
        let mut car = wave103_roster().remove(1);
        car.position.x += distance;
        let armor = car.armor;
        weapons::apply_projectile_hit(
            &beam,
            origin,
            None,
            std::slice::from_mut(&mut car),
            &mut events,
            &mut blasts,
        );
        assert!((armor - car.armor - expected).abs() < 0.01);
        println!("DAMAGE lars {distance} {:08x}", car.armor.to_bits());
    }
}

#[test]
fn wave105_shields() {
    use super::wave67::shot;
    use crate::{WeaponClass::*, weapons};
    let mut car = wave103_roster().remove(1);
    car.spec.shields.fire_shield = true;
    car.spec.shields.reflect_shield = true;
    car.spec.shields.surge_shield = true;
    car.spec.shields.air_freshener = true;
    let armor = car.armor;
    let pos = car.position;
    let mut events = Vec::new();
    for (class, index) in [
        (Laser, 6),
        (OrbitalUplink, 6),
        (KarpoonChip, 2),
        (KarpoonHavik, 5),
        (Flame, 4),
    ] {
        let mut proj = shot(pos, Vec3::Z, class, 500.);
        let direct = (class != OrbitalUplink).then_some(0);
        if direct.is_none() {
            proj.splash_radius = 64.;
        }
        for (timer, audible) in [
            (0., true),
            (2.5, false),
            (2.0_f32.next_up(), false),
            (2., true),
        ] {
            events.clear();
            car.shield_flash_timers[index] = timer;
            weapons::apply_projectile_hit(
                &proj,
                pos,
                direct,
                std::slice::from_mut(&mut car),
                &mut events,
                &mut Vec::new(),
            );
            assert_eq!(events.len(), usize::from(audible));
            if audible {
                assert!(matches!(
                    events[0],
                    SimEvent::ShieldDeflect { vehicle_id: 2, .. }
                ));
            }
            assert_eq!(car.shield_flash_timers[index], 2.5);
            assert_eq!(car.armor, armor);
        }
        println!("DAMAGE shield {class:?} {index} {}", car.armor);
    }
    assert_eq!(car.threats.fire_timer, 0.);
    assert_eq!(car.threats.stall_timer, 0.);
    car.spec.shields.heat_shield = true;
    car.spec.shields.radar_shield = true;
    for (class, index) in [(RadarMissile, 0), (IrMissile, 1)] {
        let mut missile = shot(pos - 20. * Vec3::Z, Vec3::Z, class, 500.);
        missile.target_vehicle_id = Some(car.id);
        car.threats.magma_beacon_timer = 0.;
        weapons::guide_missile(&mut missile, FIXED_DT, std::slice::from_mut(&mut car), &[]);
        assert_eq!(missile.target_vehicle_id, None);
        assert_eq!(car.shield_flash_timers[index], 0.);
        let mut levels = [0; 2];
        levels[index] = 1;
        weapons::seeker_warnings(&mut car, levels, &mut events);
        assert_eq!(car.shield_flash_timers[index], 2.5);
        weapons::apply_weapon_status_effect(KarpoonMagma, false, &mut car, &mut events);
        assert_eq!(car.threats.magma_beacon_timer, 8.);
        weapons::guide_missile(&mut missile, FIXED_DT, std::slice::from_mut(&mut car), &[]);
        assert_eq!(missile.target_vehicle_id, Some(car.id));
    }
    car.spec.shields.surge_shield = false;
    car.engine_running = true;
    weapons::apply_weapon_status_effect(KarpoonHavik, false, &mut car, &mut events);
    assert_eq!(car.threats.stall_timer, 8.);
    assert!(!car.engine_running);
    for scripted in [false, true] {
        let mut victim = car.clone();
        victim.is_player = true;
        victim.occupied = true;
        victim.script_controlled = scripted;
        victim.threats.stall_timer = FIXED_DT;
        victim.threats.magma_beacon_timer = FIXED_DT;
        let world = parked_session().world;
        crate::step_vehicle(&mut victim, Default::default(), &world, FIXED_DT);
        assert!(!victim.engine_running && victim.threats.magma_beacon_timer > 0.);
        crate::step_vehicle(&mut victim, Default::default(), &world, FIXED_DT);
        assert_eq!(victim.threats.magma_beacon_timer, 0.);
        assert_eq!(victim.engine_running, scripted);
        println!("DAMAGE havik {scripted} {}", victim.engine_running);
    }
    {
        let mut bot = car.clone();
        bot.is_player = false;
        bot.occupied = true;
        bot.script_controlled = false;
        bot.threats.stall_timer = FIXED_DT;
        let world = parked_session().world;
        crate::step_vehicle(&mut bot, Default::default(), &world, FIXED_DT);
        assert!(!bot.engine_running);
        crate::step_vehicle(&mut bot, Default::default(), &world, FIXED_DT);
        assert!(
            bot.engine_running,
            "occupied AI bot must auto-restart after HaVIK stall"
        );
    }
    car.spec.shields.fire_shield = false;
    weapons::ignite_vehicle(&mut car, false, false, &mut events);
    car.threats.fire_x_timer = FIXED_DT;
    let world = parked_session().world;
    crate::step_vehicle(&mut car, Default::default(), &world, FIXED_DT);
    assert!(car.threats.fire_timer > 0.);
    crate::step_vehicle(&mut car, Default::default(), &world, FIXED_DT);
    assert_eq!(car.threats.fire_timer, 0.);
    println!("DAMAGE fire-x {:08x}", car.armor.to_bits());

    let mut paint = crate::WeaponSlot::from_wdf(
        &i82_formats::ascii::WeaponDef {
            id: "gdpspray".into(),
            max_ammo: 14,
            ..Default::default()
        },
        "Dropper1",
    );
    assert_eq!(paint.class, DropperPaint);
    assert_eq!(paint.max_ammo, 560);
    car.velocity = Vec3::new(4., 2., 10.);
    let mut shots = Vec::new();
    let mut next = 1;
    let mut emitters = weapons::Emitters::default();
    for step in 0..80 {
        emitters.begin_tick(FIXED_DT);
        let fired = emitters.fire(
            &mut paint,
            &car,
            None,
            false,
            &world,
            &mut next,
            &mut shots,
            &mut Vec::new(),
            &mut events,
        );
        assert_eq!(fired, step % 4 == 0);
        paint.step_cooldown(FIXED_DT);
    }
    assert_eq!(shots.len(), 20);
    assert_eq!(paint.ammo, 520);
    assert_eq!(shots[0].velocity, car.velocity - car.forward() * 8.);
    assert_eq!((shots[0].damage, shots[0].splash_radius), (0., 0.));
    println!("DAMAGE paint {} {}", shots.len(), paint.ammo);
}

#[test]
fn wave105_pedestrian() {
    let mut sim = parked_session();
    let car = &mut sim.vehicles[0];
    let ped = &mut sim.pedestrian;
    let door = car.position + car.rotation * car.spec.ped_door_local;
    ped.position = door + Vec3::X * 1.7;
    ped.yaw = -std::f32::consts::FRAC_PI_2;
    assert!(ped.entry_door(car, &sim.world).is_some());
    ped.position.y += 6.;
    assert!(ped.entry_door(car, &sim.world).is_none());
    ped.position = door + Vec3::Z;
    ped.yaw = std::f32::consts::PI;
    assert!(ped.entry_door(car, &sim.world).is_some());
    ped.yaw = 0.;
    assert!(ped.entry_door(car, &sim.world).is_none());
    assert!(ped.scripted_entry(car));
    for side in [-1., 1.] {
        car.rotation = Quat::from_xyzw(0., 0., 1., 0.);
        ped.position = car.position + Vec3::X * side;
        let before = car.position;
        ped.push_car(car);
        assert_eq!(car.position, before);
        assert_eq!(car.velocity, Vec3::new(2. * side, 4.5, 0.));
        assert_eq!(car.angular_velocity, Vec3::Z * (-3. * side));
    }
    // Light contact still transfers momentum below the sound threshold.
    // A walker thrown into a parked car makes a sound but takes no damage.
    for (speed, walk, cue) in [(3., 0., None), (3.25, 0., Some(0.)), (0., -20., Some(0.))] {
        let mut car = wave103_roster().remove(1);
        car.velocity.z = speed;
        ped.position = car.position + Vec3::Z * 3.;
        ped.velocity = Vec3::Z * walk;
        ped.grounded = walk == 0.;
        assert_eq!(ped.car_impact(&mut car), cue.map(|d| (d, false)));
        assert!(ped.velocity.z > walk);
    }
    for (speed, damage) in [(10., 0.), (15., 480.), (50., 12000.)] {
        let mut car = wave103_roster().remove(1);
        car.speed_mps = speed;
        car.velocity.z = speed;
        // Align the walker center with the CG for a zero-torque hit.
        ped.position = car.position + Vec3::new(0., car.spec.cg_local.y - 0.85, 3.);
        ped.velocity = Vec3::ZERO;
        assert_eq!(ped.car_impact(&mut car), Some((damage, false)));
        assert_eq!(ped.car_impact(&mut car), None);
        assert!(ped.velocity.z > speed);
        println!(
            "DAMAGE ram {speed} {damage} {:08x}",
            ped.velocity.z.to_bits()
        );
    }
    let mut inverted = parked_session();
    inverted.vehicles[0].rotation = Quat::from_xyzw(0., 0., 1., 0.);
    let cmd = PlayerCommand {
        toggle_exit_enter: true,
        ..Default::default()
    };
    assert_eq!(inverted.push_target().map(|(i, _)| i), Some(0));
    assert!(
        inverted
            .step(FIXED_DT, &cmd)
            .iter()
            .any(|ev| matches!(ev, SimEvent::VehiclePushed { .. }))
    );
    assert_eq!(inverted.player_control, ControlMode::OnFoot);
    assert!(inverted.vehicles[0].up().y < 0.);
    for (speed, exits) in [(9.99, true), (10., false)] {
        let mut sim = parked_session();
        let cmd = PlayerCommand {
            toggle_exit_enter: true,
            ..Default::default()
        };
        sim.step(FIXED_DT, &cmd);
        assert_eq!(sim.player_vehicle_index(), Some(0));
        for _ in 1..40 {
            sim.step(FIXED_DT, &cmd);
            assert_eq!(sim.player_vehicle_index(), Some(0));
        }
        sim.vehicles[0].velocity = Vec3::Y * speed;
        sim.step(FIXED_DT, &cmd);
        assert_eq!(sim.player_control == ControlMode::OnFoot, exits);
        println!("MISSION dismount {speed} {exits}");
    }
}

#[test]
fn wave106_attachments() {
    use crate::{WeaponClass::*, weapons::apply_weapon_status_effect as attach};
    let mut car = wave103_roster().remove(1);
    let mut events = Vec::new();
    for kind in [KarpoonChip, KarpoonChip, KarpoonHavik, KarpoonMagma] {
        attach(kind, false, &mut car, &mut events);
    }
    assert_eq!(car.chip_ages.len(), 2);
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, SimEvent::DriverEjected { .. }))
    );
    assert_eq!(
        (car.threats.stall_timer, car.threats.magma_beacon_timer),
        (8., 8.)
    );
    assert!(!car.tick_chip(1.));
    attach(KarpoonChip, false, &mut car, &mut events);
    assert!(!car.tick_chip(1.5));
    assert!(car.tick_chip(FIXED_DT));
    car.occupied = false;
    assert!(!car.tick_chip(0.5));
    car.occupied = true;
    assert!(car.tick_chip(0.5));
    assert!(!car.tick_chip(4.5 - FIXED_DT));
    assert_eq!(car.chip_ages.len(), 3);
    assert!(!car.tick_chip(FIXED_DT));
    assert_eq!(car.chip_ages.len(), 1);
    assert!(!car.tick_chip(1.));
    assert!(car.chip_ages.is_empty());

    // The latest equal-duration HaVIK and MaGMA deadlines implement
    // count > 0 even after the first two attachments have expired.
    let world = parked_session().world;
    car.script_controlled = true;
    for tick in 1..=801 {
        crate::step_vehicle(&mut car, Default::default(), &world, FIXED_DT);
        if tick == 80 {
            attach(KarpoonHavik, false, &mut car, &mut events);
        }
        if tick == 160 {
            attach(KarpoonMagma, false, &mut car, &mut events);
        }
        if [641, 721, 801].contains(&tick) {
            assert_eq!(car.engine_running, tick >= 721);
            assert_eq!(car.threats.magma_beacon_timer > 0., tick < 801);
            println!(
                "DAMAGE overlap {tick} {} {:08x}",
                car.engine_running,
                car.threats.magma_beacon_timer.to_bits()
            );
        }
    }

    for (occupied, allowed, destroyed) in [
        (false, true, false),
        (true, false, false),
        (true, true, true),
    ] {
        let mut target = wave103_roster().remove(1);
        target.occupied = occupied;
        attach(KarpoonChip, false, &mut target, &mut events);
        target.carjack_allowed = allowed;
        target.destroyed = destroyed;
        assert!(!target.tick_chip(2.5));
        assert!(!target.tick_chip(FIXED_DT));
        target.occupied = true;
        target.carjack_allowed = true;
        target.destroyed = false;
        assert!(!target.tick_chip(FIXED_DT));
        println!(
            "DAMAGE chip {occupied} {allowed} {destroyed} {:08x}",
            target.chip_ages[0].to_bits()
        );
    }
    let mut sim = parked_session();
    sim.step(
        FIXED_DT,
        &PlayerCommand {
            toggle_exit_enter: true,
            ..Default::default()
        },
    );
    let car = &mut sim.vehicles[0];
    car.velocity = Vec3::Z * 12.;
    for _ in 0..2 {
        attach(KarpoonChip, false, car, &mut events);
    }
    for tick in 1..=200 {
        let events = sim.step(FIXED_DT, &PlayerCommand::default());
        let exits = events
            .iter()
            .filter(|event| matches!(event, SimEvent::DriverEjected { .. }))
            .count();
        assert_eq!(exits, usize::from(tick == 200));
    }
    assert_eq!(sim.player_control, ControlMode::OnFoot);
    assert_eq!(sim.pedestrian.velocity, Vec3::ZERO);
    println!(
        "MISSION chip {} {:08x}",
        sim.vehicles[0].occupied,
        sim.vehicles[0].chip_ages[0].to_bits()
    );
}

#[test]
fn wave106_paint() {
    let mut car = wave103_roster().remove(0);
    let hit = |car: &mut VehicleState| {
        crate::weapons::apply_weapon_status_effect(
            crate::WeaponClass::DropperPaint,
            false,
            car,
            &mut Vec::new(),
        )
    };
    hit(&mut car);
    assert_eq!(
        (
            car.threats.paint_blind_timer,
            car.threats.paint_control_timer
        ),
        (10., 8.)
    );
    for n in 1..=800 {
        car.tick_paint(FIXED_DT);
        if [1, 400, 402, 641, 799, 800].contains(&n) {
            let units = (car.threats.paint_blind_timer * 51.2).round() as i32;
            assert_eq!(units, 512 - n * 16 / 25);
            println!(
                "DAMAGE splat {n} {units} {:08x}",
                car.threats.paint_control_timer.to_bits()
            );
        }
    }
    assert_eq!(car.threats.paint_blind_timer, 0.);
    hit(&mut car);
    car.tick_paint(FIXED_DT);
    hit(&mut car);
    car.tick_paint(FIXED_DT);
    assert_eq!(car.threats.paint_blind_timer, 511. / 51.2);
    car.is_player = false;
    car.tick_paint(9.);
    assert_eq!(
        (
            car.threats.paint_blind_timer,
            car.threats.paint_control_timer
        ),
        (511. / 51.2, 0.)
    );
    car.reset_at(car.position, car.rotation);
    hit(&mut car);
    assert_eq!(
        (
            car.threats.paint_blind_timer,
            car.threats.paint_control_timer
        ),
        (0., 8.)
    );
}

#[test]
fn wave106_exit() {
    use super::wave66::wall;
    let mut sim = parked_session();
    let car = &mut sim.vehicles[0];
    let center = car.position.with_y(0.);
    car.position = center;
    car.spec.ped_door_local = Vec3::X * 2.;
    let world = &mut sim.world;
    // A thin barrier beyond the actual door intersects the extended ray.
    let mut barrier = wall(center + Vec3::X * 2.9, 0.01, 0.5);
    barrier.center.y = 0.1;
    barrier.half_extents.y = 0.1;
    world.box_colliders.push(barrier);
    let exit = |world: &SimWorld, forced| {
        PedestrianState::exit_car(car, world, forced).map(|ped| ped.position)
    };
    assert_eq!(exit(world, false), Some(center + Vec3::X * 2.));
    world.box_colliders[0].half_extents.y = 0.16;
    assert_eq!(exit(world, false), Some(center - Vec3::X * 2.));
    world.box_colliders.push(wall(center - Vec3::X, 0.1, 1.));
    assert_eq!(exit(world, false), None);
    assert_eq!(exit(world, true), Some(center + Vec3::X * 2.));
    println!("MISSION forced-door {}", exit(world, true).unwrap().x);
    world.box_colliders.clear();
    car.spec.ped_door_local = Vec3::X;
    let exit = |world: &SimWorld| {
        PedestrianState::exit_car(car, world, false)
            .unwrap()
            .position
    };
    for (rise, first) in [(0.75, true), (0.8, false)] {
        let a = center + Vec3::new(1.25, rise, -1.);
        let b = a + Vec3::Z * 2.;
        let c = a + Vec3::X;
        world.mesh_colliders.clear();
        world.mesh_colliders.push(
            make_mesh_collider(None, "rise".into(), true, vec![triangle(a, b, c)], vec![]).unwrap(),
        );
        world
            .box_colliders
            .push(wall(center + Vec3::X * 1.2, 0.01, 1.));
        world.box_colliders[0].center.y = 0.25;
        world.box_colliders[0].half_extents.y = 0.1;
        let pos = exit(world);
        assert_eq!(pos.x > center.x, first);
        println!("MISSION rise {rise} {}", pos.x);
        world.box_colliders.clear();
    }
}

#[test]
fn wave106_handgun() {
    use crate::{Projectile, weapons};
    let mut sim = parked_session();
    let ped = &mut sim.pedestrian;
    ped.yaw = 0.;
    let mut cmd = PlayerCommand::default();
    cmd.pedestrian.fire_handgun = true;
    sim.step(FIXED_DT, &cmd);
    let bullet = sim.projectiles.iter().find(|p| p.from_handgun).unwrap();
    assert_eq!(bullet.velocity, Vec3::Z * 100.);
    assert_eq!(bullet.remaining_life, 1.5 - FIXED_DT);
    let mut sim = parked_session();
    sim.step(
        FIXED_DT,
        &PlayerCommand {
            toggle_exit_enter: true,
            ..Default::default()
        },
    );
    sim.vehicles[0].velocity = Vec3::Z * 14.;
    sim.vehicles[0].rotation = Quat::IDENTITY;
    sim.window_arm = (1., crate::pedestrian::ARM_OUT);
    sim.step(
        FIXED_DT,
        &PlayerCommand {
            fire_in_car_handgun: true,
            in_car_handgun_yaw: std::f32::consts::FRAC_PI_2,
            ..Default::default()
        },
    );
    let bullet = sim.projectiles.iter().find(|p| p.from_handgun).unwrap();
    assert!(bullet.velocity.distance(Vec3::X * 100.) < 0.001);
    assert_eq!(bullet.damage, 10.);
    println!(
        "DAMAGE handgun {} {:08x}",
        bullet.max_speed,
        bullet.remaining_life.to_bits()
    );

    let mut car = wave103_roster().remove(1);
    car.spec.max_armor = 10000.;
    car.spec.max_internal = 2000.;
    car.armor = 5000.;
    assert!((weapons::handgun_headshot_chance(&car) - 0.0125).abs() < 1e-6);
    car.armor = 40.;
    car.internal = 200.;
    let mut events = vec![];
    for id in 1..=4 {
        let shot = Projectile::handgun(id, 1, car.position, Vec3::Z);
        weapons::apply_projectile_hit(
            &shot,
            car.position,
            Some(0),
            std::slice::from_mut(&mut car),
            &mut events,
            &mut vec![],
        );
        assert_eq!(car.headshot_hit.is_some(), id == 4);
    }
    assert_eq!(car.armor, 0.);
    assert!(
        !car.destroyed
            && !events
                .iter()
                .any(|e| matches!(e, SimEvent::DriverEjected { .. }))
    );
    println!(
        "DAMAGE headshot {:?} {:08x}",
        car.headshot_hit,
        weapons::handgun_headshot_chance(&car).to_bits()
    );

    let mut sim = parked_session();
    let rt = sim.mission_runtime.as_mut().unwrap();
    let guard = rt.script.objects.len() as i32;
    rt.script.objects.push("Guard".into());
    let car = &mut sim.vehicles[0];
    car.seat_driver(false, Some("Guard".into()));
    car.armor = 0.;
    car.internal = car.spec.max_internal * 0.1;
    for id in 1..=5 {
        sim.projectiles.push(Projectile::handgun(
            id,
            99,
            car.position + Vec3::Y * 0.9 - Vec3::Z,
            Vec3::Z,
        ));
    }
    sim.step(FIXED_DT, &PlayerCommand::default());
    let rt = sim.mission_runtime.as_ref().unwrap();
    assert!(!sim.vehicles[0].occupied && !sim.vehicles[0].destroyed);
    assert_eq!(rt.pedestrians[&guard].health, 0.);
    assert!(!sim.events.iter().any(|e| matches!(
        e,
        SimEvent::DriverEjected { .. } | SimEvent::VehicleDestroyed { .. }
    )));
    println!(
        "MISSION headshot {} {}",
        sim.vehicles[0].occupied, rt.pedestrians[&guard].health
    );
}

#[test]
fn wave106_ram() {
    let mut car = wave103_roster().remove(1);
    let mut ped = PedestrianState {
        position: car.position + Vec3::new(0., car.spec.cg_local.y - 0.85, 3.),
        ..Default::default()
    };
    car.velocity.z = 15.;
    let mut plain = car.clone();
    let mut walker = ped.clone();
    assert_eq!(walker.car_impact(&mut plain), Some((480., false)));
    car.spec.has_front_bumper = true;
    assert_eq!(ped.car_impact(&mut car), Some((1440., true)));
    assert_eq!(
        (car.velocity, ped.velocity),
        (plain.velocity, walker.velocity)
    );
    println!(
        "DAMAGE structo {:08x} {:08x}",
        car.velocity.z.to_bits(),
        ped.velocity.z.to_bits()
    );
    let mut other = car.clone();
    other.id = 3;
    other.rotation = Quat::from_xyzw(0., 1., 0., 0.);
    other.position.z += 5.;
    other.velocity = Vec3::ZERO;
    car.velocity.z = 25.;
    let (_, a, b) = crate::vehicle::resolve_vehicle_pair(&mut car, &mut other).unwrap();
    // 25 m/s and the 0.4 by which touching cars push apart (0x101e16bc).
    assert!((a - 1258.214).abs() < 0.01 && (b - 1258.214).abs() < 0.01);
    println!("DAMAGE dual-bumper {a} {b}");
    car.spec.has_carbide_cutters = true;
    car.contact_damage_bonus = 10400.;
    car.velocity = Vec3::ZERO;
    ped.position = car.position + Vec3::new(0.56, 0., 3.);
    assert_eq!(
        car.cutter_hits(|p, d| ped.cutter_entry(p, d).is_some())
            .len(),
        1
    );
    assert_eq!(ped.car_impact(&mut car), None);
    ped.position.z -= 6.;
    assert_eq!(
        car.cutter_hits(|p, d| ped.cutter_entry(p, d).is_some())
            .len(),
        0
    );

    for (mount, x, expected) in [("h_bumpl", 0.56, 130.), ("h_bumpr", -0.56, 260.)] {
        car.spec
            .weapon_hardpoints
            .push((mount.into(), Vec3::new(x, 0.6, 2.5)));
        let mut target = wave103_roster().remove(2);
        target.position = car.position + Vec3::Z * 5.;
        let result = crate::vehicle::resolve_vehicle_pair(&mut car, &mut target).unwrap();
        assert_eq!(result, (0., 0., expected));
        // The blades do not kick; the cars only push apart.
        let push = Vec3::Z * 0.32;
        assert!(car.velocity.abs_diff_eq(-push, 1e-4) && target.velocity.abs_diff_eq(push, 1e-4));
        car.velocity = Vec3::ZERO;
        println!("DAMAGE blades {mount} {}", result.2);
    }
}

fn wave107_session() -> crate::SimSession {
    let mut sim = parked_session();
    sim.mission_runtime = None;
    sim.vehicles[0] = wave103_roster().remove(0);
    sim.player_control = ControlMode::InVehicle(1);
    sim.vehicle_weapons[0] = vec![weapon108("Light_Machine_Gun", 50, 6., 400., "Top1")];
    sim.vehicle_specials[0] = vec![weapon108("NO2_Special_1", 5, 0.15, 0., "Special1")];
    sim
}

#[test]
fn wave107_controller() {
    use crate::vehicle::{RETAIL_SEED, VehicleInput};
    let mut cars = wave103_roster();
    let mut rng = RETAIL_SEED;
    for car in &mut cars[..3] {
        car.init_controller(&mut rng);
        car.threats.paint_control_timer = 8.;
    }
    assert_eq!(rng, 0xbb7a_7eb3);
    let bank = VehicleInput {
        throttle: 0.75,
        brake: 0.25,
        fire: true,
        use_special: true,
        handbrake: true,
        ..Default::default()
    };
    for (index, offset) in [(0, 0.), (1, -6941. / 40000.), (2, 1961. / 40000.)] {
        let mut input = bank;
        cars[index].steer_painted(&mut input, FIXED_DT, &mut rng);
        assert_eq!(input.steer, offset);
        assert_eq!(input.steer_is_analog, index != 0);
        assert_eq!((input.throttle, input.brake), (0.75, 0.25));
        assert!(input.handbrake && input.fire && input.use_special);
        println!(
            "DAMAGE w107 steer {index} {:08x} {rng:08x}",
            input.steer.to_bits()
        );
    }
    let hold_rng = rng;
    for (i, sign) in [(1, -1.), (2, 1.)] {
        let mut input = VehicleInput {
            steer: sign,
            ..bank
        };
        cars[i].steer_painted(&mut input, 0.4, &mut rng);
        assert_eq!(input.steer, sign);
        cars[i].threats.paint_control_timer = 0.;
        cars[i].steer_painted(&mut input, 1., &mut rng);
        assert_eq!(rng, hold_rng);
    }
    cars[1].threats.paint_control_timer = 8.;
    for tick in 1..=34 {
        let mut input = bank;
        cars[1].steer_painted(&mut input, FIXED_DT, &mut rng);
        assert_eq!(
            input.steer,
            if tick < 34 {
                -23118. / 40000.
            } else {
                -4599. / 40000.
            }
        );
        if [1, 33, 34].contains(&tick) {
            println!(
                "DAMAGE w107 hold {tick} {:08x} {rng:08x}",
                input.steer.to_bits()
            );
        }
    }

    // Run identical host bot plans with and without paint.
    let mut axes = [0.; 2];
    for (i, painted) in [false, true].into_iter().enumerate() {
        let mut sim = wave107_session();
        sim.set_local_peer_id(Some(42));
        sim.set_mp_ai_config(1, 1, true, &i82_vfs::MemoryOverlayProvider::new());
        sim.vehicles[1].position = sim.vehicles[0].position - Vec3::Z * 40.;
        if painted {
            for car in &mut sim.vehicles {
                car.threats.paint_control_timer = 8.;
            }
        }
        let cmd = PlayerCommand {
            vehicle: VehicleInput {
                steer: 0.75,
                ..Default::default()
            },
            ..Default::default()
        };
        sim.step(FIXED_DT, &cmd);
        assert_eq!(sim.vehicles[0].contact_sample.input.steer, 0.75);
        axes[i] = sim.vehicles[1].contact_sample.input.steer;
    }
    assert_eq!(axes[1], (axes[0] - 32435. / 40000.).clamp(-1., 1.));
    assert_ne!(axes[0], axes[1]);
    println!("MISSION w107 bot {:08x?}", axes.map(f32::to_bits));
}

#[test]
fn wave107_regeneration() {
    use crate::world::{RegenPad, SpawnPoint};
    let spawn = Vec3::new(150., 0., 170.);
    for pedestrian in [false, true] {
        let mut sim = wave107_session();
        sim.set_local_peer_id(Some(42));
        if pedestrian {
            deck(&mut sim.world, spawn + Vec3::Y, Quat::from_rotation_x(0.1));
        }
        sim.world.spawn_points = vec![SpawnPoint {
            position: spawn,
            rotation: Quat::IDENTITY,
            team: 0,
        }];
        let car = &mut sim.vehicles[0];
        car.armor = 50.;
        car.internal = 100.;
        car.internal_damage = crate::vehicle::InternalDamage {
            engine: 0.25,
            transmission: 0.5,
            suspension: 0.75,
            brakes: 1.,
        };
        car.wheel_blown = [true; 4];
        car.threats.fire_timer = 4.;
        car.threats.paint_control_timer = 8.;
        car.threats.paint_blind_timer = 10.;
        car.threats.magma_beacon_timer = 7.;
        car.threats.stall_timer = 7.;
        car.chip_ages.push(0.);
        sim.vehicle_weapons[0][0].ammo = 0;
        sim.vehicle_specials[0][0].ammo = 0;
        sim.pedestrian.max_health = 137.;
        sim.pedestrian.health = 21.;
        if pedestrian {
            sim.player_control = ControlMode::OnFoot;
            car.occupied = false;
            car.is_player = false;
        }
        let position = sim.player_position() + Vec3::Y;
        sim.world.regen_pads.push(RegenPad {
            position,
            radius: 2.,
        });
        let cmd = PlayerCommand::default();
        let events = sim.step(FIXED_DT, &cmd);
        assert!(
            events
                .iter()
                .any(|e| matches!(e, SimEvent::GateSound { sound, .. } if sound == "regen.wav"))
        );
        assert_eq!(
            events
                .iter()
                .any(|e| matches!(e, SimEvent::RegenPed { .. })),
            pedestrian
        );
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, SimEvent::RegenCar { .. }))
        );
        let before = sim.vehicles[0].armor;
        for tick in 1..=123 {
            let events = sim.step(FIXED_DT, &cmd);
            let car = &sim.vehicles[0];
            let cue = events
                .iter()
                .any(|e| matches!(e, SimEvent::RegenCar { .. }));
            assert_eq!(cue, !pedestrian && tick == 33);
            if tick < 123 {
                assert!(!car.is_active());
                assert_eq!(car.mission_hidden, pedestrian || tick >= 65);
                assert_eq!(
                    (car.armor, car.internal, sim.pedestrian.health),
                    (before, 100., 21.)
                );
                assert!(car.wheel_blown[0] && car.threats.fire_timer > 0.);
                assert_eq!(sim.vehicle_weapons[0][0].ammo, 0);
            }
            if [1, 33, 41, 65, 82, 122, 123].contains(&tick) {
                println!(
                    "MISSION w107 pad {pedestrian} {tick} {cue} {} {:08x} {:08x}",
                    car.regen.as_ref().map_or(0, |r| r.sends),
                    car.armor.to_bits(),
                    sim.pedestrian.health.to_bits()
                );
            }
        }
        let car = &sim.vehicles[0];
        assert!(car.is_active() && car.occupied && car.is_player);
        let support = sim.world.sample_ground(spawn);
        assert!(car.up().distance(support.normal) < 1e-5);
        // Probing at full droop shifts X/Z uphill on the banked deck.
        // Check the minimum clearance independently against the deck plane.
        let mut min_gap = f32::INFINITY;
        for hub in car.spec.wheel_offsets {
            let base = car.position + car.rotation * hub - car.up() * hub.y;
            let probe = base - car.up() * (0.34 * car.spec.springs * hub.y);
            let slope = (probe - spawn).with_y(0.).dot(support.normal) / support.normal.y;
            min_gap = min_gap.min(base.y - (support.height - slope));
        }
        assert!(min_gap.abs() < 1e-5, "{min_gap} at {:?}", car.position);
        assert_eq!(car.position.with_y(0.), spawn);
        assert_eq!(
            (car.velocity, car.angular_velocity),
            (Vec3::ZERO, Vec3::ZERO)
        );
        println!(
            "MISSION w107 land {pedestrian} {:08x} {:08x}",
            car.position.y.to_bits(),
            car.up().z.to_bits()
        );
        assert_eq!(
            (car.armor, car.internal),
            (car.spec.max_armor, car.spec.max_internal)
        );
        let d = &car.internal_damage;
        assert_eq!([d.engine, d.transmission, d.brakes, d.suspension], [0.; 4]);
        assert_eq!(car.wheel_blown, [false; 4]);
        let t = &car.threats;
        assert_eq!(
            [
                t.fire_timer,
                t.paint_control_timer,
                t.paint_blind_timer,
                t.magma_beacon_timer,
                t.stall_timer
            ],
            [0.; 5]
        );
        assert!(car.chip_ages.is_empty());
        assert_eq!(sim.pedestrian.health, 137.);
        for slot in [&sim.vehicle_weapons[0][0], &sim.vehicle_specials[0][0]] {
            assert_eq!(slot.ammo, slot.max_ammo);
        }
    }
}

#[test]
fn wave107_water() {
    use crate::{pedestrian::PedestrianInput, vehicle::step_vehicle};
    let (mut world, mut car) = super::wave68::crest(0., 0., 0);
    world.mesh_colliders.clear();
    let bed = Vec3::new(160., 0., 160.);
    world.water_level = 0.005;
    assert!(world.wheel_in_water(bed));
    assert!(!world.wheel_in_water(bed.with_y(0.005)));
    world.water_level = 0.;
    assert!(!world.wheel_in_water(bed.with_y(-1.)));
    car.reset_at(bed, Quat::IDENTITY);
    car.velocity = Vec3::Z * 12.;
    let mut shallow = car.clone();
    let mut dry = car.clone();
    for tick in 1..=32 {
        for (v, level) in [(&mut dry, 0.), (&mut shallow, 0.5), (&mut car, 40.)] {
            world.water_level = level;
            step_vehicle(v, Default::default(), &world, FIXED_DT);
            assert_eq!(v.in_water, level > 0.);
            assert!(v.engine_running && v.threats.stall_timer == 0.);
            assert_eq!(
                (v.armor, v.internal),
                (v.spec.max_armor, v.spec.max_internal)
            );
        }
        assert_eq!(
            (shallow.position, shallow.velocity),
            (car.position, car.velocity)
        );
        if [1, 32].contains(&tick) {
            println!(
                "DAMAGE w107 drag {tick} {:08x} {:08x}",
                dry.velocity.z.to_bits(),
                car.velocity.z.to_bits()
            );
        }
    }
    assert!(car.velocity.z < dry.velocity.z);
    car.engine_running = false;
    car.threats.fire_timer = 1.;
    step_vehicle(&mut car, Default::default(), &world, FIXED_DT);
    assert_eq!(car.threats.fire_timer, 1. - FIXED_DT);
    world.water_level = 0.;
    step_vehicle(&mut car, Default::default(), &world, FIXED_DT);
    assert!(!car.in_water && !car.engine_running);
    let mut ped = PedestrianState {
        position: bed + Vec3::Y * 3.,
        grounded: false,
        ..Default::default()
    };
    let mut reference = ped.clone();
    for tick in 1..=160 {
        let input = PedestrianInput {
            move_forward: 1.,
            sprint: true,
            jump: tick == 82,
            ..Default::default()
        };
        world.water_level = 0.;
        reference.step(input, &world, FIXED_DT);
        world.water_level = 40.;
        ped.step(input, &world, FIXED_DT);
        assert_eq!(
            (ped.position, ped.velocity),
            (reference.position, reference.velocity)
        );
        assert!(!ped.swimming && ped.health == ped.max_health);
        if [1, 80, 82, 160].contains(&tick) {
            println!(
                "MISSION w107 bed {tick} {} {:08x?}",
                ped.grounded,
                ped.position.to_array().map(f32::to_bits)
            );
        }
    }
}

#[test]
fn wave107_countermeasures() {
    use crate::WeaponClass;
    for flare in [false, true] {
        let mut sim = wave107_session();
        let pos = sim.vehicles[0].position;
        let velocity = Vec3::new(8., -2., 14.);
        sim.vehicles[0].rotation = Quat::from_rotation_x(0.85);
        sim.vehicles[0].velocity = velocity;
        sim.sim_time = 1.5;
        sim.vehicle_specials[0][0].class = if flare {
            WeaponClass::SpecialFlare
        } else {
            WeaponClass::SpecialChaff
        };
        let launch = if flare {
            velocity + Vec3::Y * 15.
        } else {
            Vec3::Y * 38.
        };
        let events = sim.step(
            FIXED_DT,
            &PlayerCommand {
                use_special_slot: Some(0),
                ..Default::default()
            },
        );
        assert!(events.iter().any(|e| matches!(e,
            SimEvent::CountermeasureDeployed { position, velocity, is_flare, .. }
                if (*position, *velocity, *is_flare) == (pos, launch, flare)
        )));
        let d = &mut sim.decoys[0];
        let ttl = if flare { 5. - 274. * 0.002 } else { 10. };
        let mut a = if flare {
            launch * (-1. / ttl)
        } else {
            Vec3::NEG_Y * 121.3
        };
        if flare {
            a.y *= 1.5;
        }
        let dt = FIXED_DT;
        assert_eq!(
            d.position,
            pos + launch * dt
                + if flare {
                    a * (0.5 * dt * dt)
                } else {
                    Vec3::ZERO
                }
        );
        assert_eq!(d.velocity, launch + a * dt);
        assert_eq!(d.ttl, ttl - dt);
        let mut tick = 1;
        loop {
            if [1, 2, 80, 320, 800].contains(&tick) {
                println!(
                    "DAMAGE w107 decoy {flare} {tick} {:08x?} {:08x} {:08x}",
                    d.position.to_array().map(f32::to_bits),
                    d.velocity.y.to_bits(),
                    d.ttl.to_bits()
                );
            }
            if !d.step(dt, &sim.world, Vec3::ZERO) {
                break;
            }
            tick += 1;
        }
        assert_eq!(tick, if flare { 356 } else { 800 });
        println!("DAMAGE w107 expired {flare} {tick}");
    }
}

fn weapon108(id: &str, max_ammo: i32, fire_rate: f32, damages: f32, mount: &str) -> WeaponSlot {
    WeaponSlot::from_wdf(
        &i82_formats::ascii::WeaponDef {
            id: id.into(),
            max_ammo,
            fire_rate,
            damages,
            bullet_velocity: match id {
                "Mortar" => 100.,
                "Flame_Thrower" => 12.,
                _ => 1500.,
            },
            max_range: match id {
                "Mortar" => 1500.,
                "Flame_Thrower" => 10.,
                _ => 500.,
            },
            ..Default::default()
        },
        mount,
    )
}

fn fire108(
    sim: &mut crate::SimSession,
    slot: &mut WeaponSlot,
    target: Option<&VehicleState>,
) -> bool {
    sim.emitters.begin_tick(FIXED_DT);
    slot.step_cooldown(FIXED_DT);
    sim.emitters.fire(
        slot,
        &sim.vehicles[0],
        target,
        false,
        &sim.world,
        &mut sim.next_id,
        &mut sim.projectiles,
        &mut sim.hazards,
        &mut sim.events,
    )
}

fn step108(sim: &mut crate::SimSession) {
    sim.events.clear();
    crate::weapons::step_projectiles_and_hazards(
        FIXED_DT,
        &sim.world,
        &mut sim.vehicles,
        &mut sim.projectiles,
        &mut sim.hazards,
        &mut sim.active_laser_beams,
        &mut sim.events,
    );
}

#[test]
fn wave108_energy() {
    use super::wave66::wall;
    let mut sim = wave107_session();
    let mut target = wave103_roster().remove(1);
    target.position.x += 120.;
    target.velocity = Vec3::new(4., -2., 3.);
    let point = (target.position + 2. * target.velocity).with_y(8.);
    sim.world.water_level = 3.;
    // The lower obstruction lies below the top driveable deck.
    deck(&mut sim.world, point.with_y(7.), Quat::IDENTITY);
    for h in [14., 8., 4., 1.] {
        sim.world.box_colliders.push(wall(point.with_y(h), 2., 2.));
    }
    let mut uplink = weapon108("Turreted_LARS_Uplink", 5, 0.15, 70000., "Top1");
    assert!(!fire108(&mut sim, &mut uplink, None));
    assert_eq!((uplink.ammo, uplink.cooldown), (5, 0.));
    assert!(fire108(&mut sim, &mut uplink, Some(&target)));
    assert_eq!(uplink.ammo, 0);
    assert_eq!(sim.projectiles[0].splash_radius, 64.);
    target.position = point;
    target.velocity = Vec3::ZERO;
    target.spec.shields.reflect_shield = true;
    let armor = target.armor;
    sim.vehicles.push(target.clone());
    let mut outer = wave103_roster().remove(2);
    outer.position = point + Vec3::X * 16.;
    sim.vehicles.push(outer);
    for tick in 1..=534 {
        uplink.step_cooldown(FIXED_DT);
        step108(&mut sim);
        assert_eq!(
            sim.events
                .iter()
                .any(|e| matches!(e, SimEvent::LarsImpact { .. })),
            tick == 282
        );
        if tick == 282 {
            assert_eq!(sim.vehicles[1].armor, armor);
            assert_eq!(sim.vehicles[1].velocity, Vec3::ZERO);
            assert!(sim.events.iter().any(
                |e| matches!(e, SimEvent::LarsImpact {position} if position.distance(point)<0.001)
            ));
            let damage = sim
                .events
                .iter()
                .find_map(|e| match e {
                    SimEvent::VehicleHit {
                        target_id: 3,
                        damage,
                        ..
                    } => Some(*damage),
                    _ => None,
                })
                .unwrap();
            assert!((damage - 70000. / 30.).abs() < 0.01);
            println!(
                "DAMAGE w108 orbital {tick} {:08x?} {:08x}",
                point.to_array().map(f32::to_bits),
                damage.to_bits()
            );
        }
        if tick == 240 {
            assert_eq!(uplink.ammo, 2);
        }
        if tick == 533 {
            assert!(uplink.cooldown > 0.);
        }
    }
    assert_eq!((uplink.ammo, uplink.cooldown), (5, 0.));
    sim.vehicles.truncate(1);
    sim.world.box_colliders.clear();
    let mut laser = weapon108("Cutting_Laser", 5, 0.5, 4800., "Front1");
    assert!(fire108(&mut sim, &mut laser, None));
    let origin = sim.projectiles[0].position;
    step108(&mut sim);
    assert_eq!(sim.active_laser_beams[0].end_point, origin + Vec3::Z * 100.);
    target.position = origin + Vec3::Z * 60. - target.spec.bbox_center;
    sim.vehicles.push(target);
    sim.world
        .box_colliders
        .push(wall(origin + Vec3::Z * 10.75 - Vec3::Y, 1., 0.01));
    for tick in 2..=401 {
        let fired = fire108(&mut sim, &mut laser, None);
        assert_eq!(fired, tick < 400);
        laser.finish_trigger(FIXED_DT);
        step108(&mut sim);
        if tick == 2 {
            assert!((sim.active_laser_beams[0].end_point.z - origin.z - 10.74).abs() < 0.001);
            assert_eq!(sim.vehicles[1].armor, armor);
            sim.world.box_colliders.clear();
        } else if tick == 3 {
            assert!(
                sim.events
                    .iter()
                    .any(|e| matches!(e, SimEvent::ShieldDeflect { vehicle_id: 2, .. }))
            );
            assert_eq!(sim.vehicles[1].armor, armor);
            sim.vehicles[1].spec.shields.reflect_shield = false;
        } else if tick == 4 || tick == 5 {
            assert!(
                sim.events
                    .iter()
                    .any(|e| matches!(e, SimEvent::VehicleHit { damage: 60., .. }))
            );
            if tick == 5 {
                sim.vehicles.truncate(1);
            }
        }
        assert_eq!(sim.active_laser_beams.is_empty(), tick == 401);
        if [2, 3, 5, 399, 400, 401].contains(&tick) {
            println!(
                "DAMAGE w108 laser {tick} {} {:08x} {:08x}",
                laser.ammo,
                laser.recharge_accum.to_bits(),
                sim.active_laser_beams
                    .first()
                    .map_or(0, |beam| beam.end_point.z.to_bits())
            );
        }
    }
    assert_eq!((laser.ammo, laser.recharge_accum), (0, 0.));
    for tick in 1..=800 {
        laser.step_cooldown(FIXED_DT);
        laser.finish_trigger(FIXED_DT);
        assert_eq!(laser.ammo as f32 + laser.recharge_accum, tick as f32 * 0.25);
    }
    assert_eq!(laser.ammo, 200);
}

#[test]
fn wave108_flame_trails() {
    for shield in [false, true] {
        let mut sim = wave107_session();
        sim.vehicle_weapons[0] = vec![weapon108("Flame_Thrower", 12, 1000., 1200., "Front1")];
        let mut target = wave103_roster().remove(1);
        target.spec.shields.fire_shield = shield;
        let start = sim.vehicles[0].position;
        let muzzle =
            start + sim.vehicles[0].spec.muzzle_local_for_mount("Front1", false) + Vec3::Z * 0.85;
        let end = muzzle + Vec3::Z * 7. - target.spec.bbox_center;
        sim.vehicles.push(target);
        sim.vehicle_weapons.push(vec![]);
        sim.vehicle_specials.push(vec![]);
        sim.bots_enabled = false;
        let mut hits = 0;
        let mut flash = false;
        for tick in 1..=80 {
            for (car, p) in sim.vehicles.iter_mut().zip([start, end]) {
                car.position = p;
                car.velocity = Vec3::ZERO;
            }
            let events = sim.step(
                FIXED_DT,
                &PlayerCommand {
                    fire_hardpoint: Some(0),
                    ..Default::default()
                },
            );
            assert!(sim.projectiles.is_empty());
            for e in events {
                match e {
                    SimEvent::VehicleHit {
                        target_id: 2,
                        weapon_class: crate::WeaponClass::Flame,
                        damage,
                        ..
                    } => {
                        assert!(tick > 10);
                        assert_eq!(damage, 15.);
                        hits += 1;
                    }
                    SimEvent::ShieldDeflect { vehicle_id: 2, .. } => flash = true,
                    _ => {}
                }
            }
            if tick % 10 == 0 {
                println!(
                    "DAMAGE w108 flame {shield} {tick} {hits} {flash} {:08x}",
                    sim.vehicles[1].threats.fire_timer.to_bits()
                );
            }
        }
        assert_eq!(flash, shield);
        assert_eq!(hits > 0, !shield);
        assert_eq!(sim.vehicles[1].threats.fire_timer > 0., !shield);
        assert_eq!(sim.vehicle_weapons[0][0].ammo, 440);
    }

    for (id, seconds) in [("Oil_Dropper", 14), ("Fire_Dropper", 8)] {
        let mut sim = wave107_session();
        let mut slot = weapon108(
            id,
            seconds,
            0.25,
            if seconds == 8 { 3000. } else { 0. },
            "Dropper1",
        );
        let base = sim.vehicles[0].position.with_y(0.1);
        for row in 0..=14 {
            sim.vehicles[0].position = base + Vec3::Z * (row as f32 * 2.);
            assert!(fire108(&mut sim, &mut slot, None));
            assert_eq!(sim.hazards.len(), if row == 14 { 17 } else { row + 2 });
            if row == 0 {
                assert!(fire108(&mut sim, &mut slot, None));
                assert_eq!(sim.hazards.len(), 2);
            }
        }
        sim.hazards[15].remaining_life = 10.;
        assert!(fire108(&mut sim, &mut slot, None));
        assert_eq!(sim.hazards.len(), 17);
        sim.hazards[15].remaining_life = 9.99;
        assert!(fire108(&mut sim, &mut slot, None));
        assert_eq!(sim.hazards.len(), 19);
        let p = sim.hazards[0].position;
        assert_eq!(sim.hazards[0].arm_delay, 0.);
        assert!((p.y - 0.09).abs() < 1e-5);
        sim.hazards.truncate(1);
        sim.vehicles[0].position = p;
        sim.hazards[0].remaining_life = FIXED_DT;
        step108(&mut sim);
        let t = &sim.vehicles[0].threats;
        assert_eq!(t.oil_slick_timer, if seconds == 14 { 4.5 } else { 0. });
        assert_eq!(t.fire_timer, if seconds == 8 { 7. } else { 0. });
        println!(
            "MISSION w108 trail {id} {:08x?} {} {:08x} {:08x}",
            p.to_array().map(f32::to_bits),
            slot.ammo,
            t.oil_slick_timer.to_bits(),
            t.fire_timer.to_bits()
        );
        step108(&mut sim);
        assert!(sim.hazards.is_empty());
    }
}

#[test]
fn wave108_ordnance() {
    let mut sim = wave107_session();
    let mut mortar = weapon108("Mortar", 25, 1.5, 7000., "Top1");
    sim.vehicles[0].rotation = Quat::from_rotation_z(0.45);
    sim.vehicles[0].velocity = Vec3::new(8., 3., 15.);
    assert!(fire108(&mut sim, &mut mortar, None));
    let shooter = &sim.vehicles[0];
    let shell = &mut sim.projectiles[0];
    let relative = shell.velocity - shooter.velocity;
    assert!((relative.length() - 25.).abs() < 1e-5);
    assert!((relative.dot(shooter.up()) - 25. * 0.699_682_95).abs() < 1e-5);
    assert_eq!((shell.remaining_life, shell.splash_radius), (15., 17.5));
    println!(
        "MISSION w108 mortar {:08x?} {:08x?}",
        shell.position.to_array().map(f32::to_bits),
        shell.velocity.to_array().map(f32::to_bits)
    );
    let original = shell.clone();
    shell.remaining_life = FIXED_DT;
    let last = shell.position + shell.velocity * FIXED_DT;
    sim.world.gravity = 9.8;
    sim.vehicles[0].position.x += 100.;
    step108(&mut sim);
    let shell = &sim.projectiles[0];
    assert_eq!(shell.position, last);
    assert_eq!(shell.velocity.y, original.velocity.y - 9.8 * FIXED_DT);
    assert_eq!(shell.remaining_life, 0.);
    step108(&mut sim);
    assert!(sim.projectiles.is_empty());
    assert!(
        sim.events
            .iter()
            .any(|e| matches!(e,SimEvent::Explosion {position,radius:17.5,..} if *position==last))
    );
    let mut falling = original;
    falling.position.y = 0.05;
    falling.velocity = Vec3::NEG_Y * 20.;
    sim.projectiles.push(falling);
    step108(&mut sim);
    assert!(sim.projectiles.is_empty());
    assert!(
        sim.events
            .iter()
            .any(|e| matches!(e,SimEvent::Explosion {position,..} if position.y.abs()<0.001))
    );

    let mut mine = weapon108("Mine_Dropper", 20, 0.5, 7500., "Dropper1");
    sim.vehicles[0].rotation = Quat::IDENTITY;
    let mount = crate::weapons::drop_mount(&sim.vehicles[0], &mine);
    // Use an integer height so adding 3 m gives exact sensor equality.
    let support = mount.with_y(mount.y.floor() + 1.);
    deck(&mut sim.world, support, Quat::IDENTITY);
    deck(&mut sim.world, mount.with_y(mount.y + 2.), Quat::IDENTITY);
    assert!(fire108(&mut sim, &mut mine, None));
    assert!(
        !sim.events
            .iter()
            .any(|e| matches!(e, SimEvent::MineBounce { .. }))
    );
    let first = &sim.hazards[0];
    assert_eq!(
        (first.remaining_life, first.arm_delay, first.radius),
        (10., 0., 3.)
    );
    let center = first.position;
    assert_eq!(center, support);
    let mut other = first.clone();
    other.id += 1;
    other.position.x += 6.;
    sim.hazards.push(other);
    sim.vehicles[0].position = center;
    let mut bystander = wave103_roster().remove(1);
    bystander.position = center + Vec3::Y * 3.001;
    sim.vehicles.push(bystander);
    step108(&mut sim);
    assert_eq!(sim.hazards.len(), 2);
    sim.vehicles[1].position.y = center.y + 3.;
    step108(&mut sim);
    assert!(sim.events.iter().any(|e| matches!(
        e,
        SimEvent::VehicleHit {
            target_id: 1,
            damage: 7500.,
            ..
        }
    )));
    assert_eq!(sim.hazards.len(), 1);
    println!(
        "DAMAGE w108 mine {:08x?} {:08x?}",
        center.to_array().map(f32::to_bits),
        sim.vehicles
            .iter()
            .map(|v| v.armor.to_bits())
            .collect::<Vec<_>>()
    );
    sim.hazards[0].remaining_life = FIXED_DT;
    step108(&mut sim);
    assert_eq!(sim.hazards.len(), 1);
    step108(&mut sim);
    assert!(sim.hazards.is_empty());
    assert!(
        sim.events
            .iter()
            .any(|e| matches!(e, SimEvent::Explosion { radius: 18.75, .. }))
    );
}

// 0x101acbc0: the unreachable retail missile ricochets off terrain at half
// speed, comes to rest, then bursts on its fuse. A car sets it off at once.
#[test]
fn lost_bouncing_missile_ricochets_rests_and_bursts() {
    let mut sim = wave107_session();
    let mut target = wave103_roster().remove(1);
    target.position = Vec3::new(500., 0., 500.);
    sim.vehicles.truncate(1);
    sim.vehicles.push(target);
    let mut slot = crate::WeaponCatalog::lost_feature_slot("Bouncing_Missile", "Front").unwrap();
    assert!(fire108(&mut sim, &mut slot, None));
    let shot = sim.projectiles[0].clone();
    assert_eq!(shot.class, crate::WeaponClass::BouncingMissile);
    let (mut bounces, mut sounds) = (0, 0);
    let mut burst = None;
    for tick in 0..400 {
        let before = sim.projectiles[0].velocity;
        step108(&mut sim);
        sounds += sim
            .events
            .iter()
            .filter(|e| matches!(e, SimEvent::MineBounce { .. }))
            .count();
        let Some(p) = sim.projectiles.first() else {
            burst = Some(tick);
            break;
        };
        assert!(p.position.y > -0.01, "sank to {} at {tick}", p.position.y);
        if before.y < 0. && p.velocity.y > 0. {
            bounces += 1;
            assert!(
                (p.velocity.length() / before.length() - 0.5).abs() < 0.02 || before.length() < 5.
            );
        }
    }
    assert!(
        bounces >= 4 && sounds >= 4,
        "{bounces} bounces, {sounds} sounds"
    );
    // 240 m at 60 m/s is a 4 s fuse.
    assert!(burst.is_some_and(|t| (318..=322).contains(&t)), "{burst:?}");
    let blast = |sim: &crate::SimSession| {
        sim.events
            .iter()
            .any(|e| matches!(e, SimEvent::Explosion { radius: 12.5, .. }))
    };
    assert!(blast(&sim));

    let mut direct = shot;
    sim.vehicles[1].position = direct.position + direct.velocity.with_y(0.) * 0.2 - Vec3::Y * 0.8;
    direct.velocity.y = 0.;
    sim.projectiles.push(direct);
    let armor = sim.vehicles[1].armor;
    for _ in 0..40 {
        step108(&mut sim);
        if sim.projectiles.is_empty() {
            break;
        }
    }
    assert!(
        blast(&sim),
        "{:?}",
        sim.projectiles.first().map(|p| p.position)
    );
    assert!(sim.vehicles[1].armor < armor);
}

#[test]
fn lost_low_gravity_halves_arena_gravity_only() {
    let mut sim = wave107_session();
    let stock = sim.world.gravity;
    sim.set_low_gravity(true);
    if sim.mission_runtime.is_some() {
        assert_eq!(sim.world.gravity, stock);
        sim.mission_runtime = None;
        sim.set_low_gravity(true);
    }
    assert_eq!((stock, sim.world.gravity), (19.6, 9.8));
    sim.set_low_gravity(false);
    assert_eq!(sim.world.gravity, stock);
}

#[test]
fn wave108_chassis() {
    use crate::vehicle::step_vehicle;
    let vfs = i82_vfs::MemoryOverlayProvider::new();
    vfs.insert("config.def", b"Gravity_Scale: 1.5 // global\n".to_vec());
    let mut world = crate::world::SimWorld::from_arena(
        "test.msa",
        &Default::default(),
        crate::tests::flat_terrain(),
        &vfs,
    );
    assert_eq!(world.gravity, 1.5 * 9.8);
    let mut car = wave103_roster().remove(0);
    let mut zero = car.clone();
    car.spec.coef_drag = 8.;
    zero.spec.coef_drag = 0.;
    car.velocity = Vec3::new(3., -12., 4.);
    zero.velocity = car.velocity;
    step_vehicle(&mut zero, Default::default(), &world, FIXED_DT);
    step_vehicle(&mut car, Default::default(), &world, FIXED_DT);
    assert!(!car.grounded);
    assert!((zero.velocity.y + 12. + world.gravity * FIXED_DT).abs() < 1e-5);
    let expected = zero.velocity * (1. - 8. * zero.velocity.length() / car.spec.mass_kg * FIXED_DT);
    assert!(car.velocity.distance(expected) < 2e-6);
    println!(
        "MISSION w108 air {:08x?} {:08x?}",
        zero.velocity.to_array().map(f32::to_bits),
        car.velocity.to_array().map(f32::to_bits)
    );
    let mut base = wave103_roster().remove(0);
    base.spec.coef_drag = 0.;
    base.spec.bbox_center.z = base.spec.cg_local.z;
    base.spec.bbox_center.x = 0.;
    base.damage_scale = 1.;
    world.box_colliders.push(super::wave66::wall(
        base.position + Vec3::X * (base.spec.half_width + 0.25) - Vec3::Y,
        0.25,
        5.,
    ));
    for speed in [4., 6., 16., 18., 24.] {
        let mut car = base.clone();
        car.velocity = Vec3::new(speed, 0., 7.);
        let ev = step_vehicle(&mut car, Default::default(), &world, FIXED_DT);
        // 0x101e8705 takes every hit 0.15 m/s harder than it was.
        let speed = speed + 0.15;
        assert!((car.velocity.x + 0.2 * speed + 0.15).abs() < 0.001);
        assert!((car.velocity.z - 7.).abs() < 0.001);
        let effective = 1.2 * speed * (1. + car.spec.mass_kg / 100000.);
        let damage = 5. * effective * (effective - 20.).max(0.);
        assert!(
            (base.armor - car.armor - damage).abs() < 0.01,
            "{} {} {}",
            base.armor,
            car.armor,
            damage
        );
        assert_eq!(ev.wall_impact_speed > 0., effective > 5.);
        println!(
            "DAMAGE w108 wall {speed} {:08x?} {:08x} {:08x}",
            car.velocity.to_array().map(f32::to_bits),
            car.armor.to_bits(),
            ev.wall_impact_speed.to_bits()
        );
    }
}

#[test]
fn wave109_ballistics() {
    let mut sim = wave107_session();
    let carrier = Vec3::new(24., -3., 11.);
    sim.vehicles[0].velocity = carrier;
    for (name, speed, range, dmg) in [
        ("Light_Machine_Gun", 150., 300., 400.),
        ("Turreted_Heavy_Machine_Gun", 300., 300., 400.),
        ("Cannon", 100., 750., 6000.),
        ("Turreted_Rocket_Launcher", 125., 500., 2600.),
    ] {
        let mut slot = weapon108(name, 5, 1., dmg, "Front1");
        slot.bullet_velocity = speed;
        slot.max_range = range;
        slot.turreted = name.starts_with("Turreted");
        if slot.turreted {
            slot.turret_yaw = 0.4;
        }
        assert!(fire108(&mut sim, &mut slot, None));
        let p = &sim.projectiles[0];
        let axis = Vec3::new(slot.turret_yaw.sin(), 0., slot.turret_yaw.cos()).normalize();
        let launch = p.velocity;
        let muzzle = p.position;
        if p.class == crate::WeaponClass::Rocket {
            assert_eq!(launch, axis * speed);
            assert_eq!(p.splash_radius, 6.5);
        } else {
            let diff = launch - carrier - axis * speed;
            assert!(diff.x.abs() <= 1.00001 && diff.y.abs() < 1e-5 && diff.z.abs() < 1e-4);
            assert_eq!(p.splash_radius, 0.);
        }
        assert_eq!(p.remaining_life, range / speed);
        step108(&mut sim);
        let p = &sim.projectiles[0];
        assert_eq!(
            (p.position, p.velocity),
            (muzzle + launch * FIXED_DT, launch)
        );
        println!(
            "MISSION w109 {name} {:08x?} {:08x?}",
            launch.to_array().map(f32::to_bits),
            p.position.to_array().map(f32::to_bits)
        );
        if p.class == crate::WeaponClass::Cannon {
            // The car is already behind the next step, within its 1.7 m extension.
            let mut victim = wave103_roster().remove(1);
            victim.position = p.position - Vec3::Y * 0.5 - Vec3::Z * (victim.spec.bbox_max.z + 0.4);
            victim.armor = 20000.;
            sim.vehicles.push(victim);
            step108(&mut sim);
            let v = &sim.vehicles[1];
            assert!(sim.projectiles.is_empty());
            assert_eq!(v.velocity, Vec3::Z * (6000. * (2. / v.spec.mass_kg) * 2.));
            println!(
                "DAMAGE w109 bore {:08x} {:08x}",
                v.armor.to_bits(),
                v.velocity.z.to_bits()
            );
            sim.vehicles.pop();
        }
        sim.projectiles.clear();
    }
    let mut slot = weapon108("Rocket_Launcher", 5, 1., 2600., "Front1");
    slot.bullet_velocity = 40.;
    slot.max_range = 0.5;
    sim.vehicles[0].position.y = 0.;
    assert!(fire108(&mut sim, &mut slot, None));
    let y = sim.projectiles[0].position.y;
    assert!(y < 1.3);
    step108(&mut sim);
    let p = &sim.projectiles[0];
    assert_eq!(p.position.y, y + (0.85 - y) * (2. * FIXED_DT / 0.15));
    let at = p.position;
    assert_eq!(p.remaining_life, 0.);
    step108(&mut sim);
    assert!(sim.projectiles.is_empty());
    assert!(sim.events.iter().any(
        |e| matches!(e,SimEvent::Explosion{position,radius,..} if *position==at && *radius==6.5)
    ));
    println!("MISSION w109 fuse {:08x?}", at.to_array().map(f32::to_bits));
}

#[test]
fn wave109_seekers() {
    for (name, radius) in [
        ("IR_Missile_Launcher", 18.75),
        ("Radar_Missile_Launcher", 25.),
    ] {
        let mut sim = wave107_session();
        let mut slot = weapon108(name, 5, 1., radius / 0.0025, "Front1");
        slot.bullet_velocity = 100.;
        slot.max_range = if radius == 25. { 1200. } else { 1000. };
        let mut target = wave103_roster().remove(1);
        let origin = sim.vehicles[0].position;
        for (delta, ok) in [
            (Vec3::Z * 300., false),
            (Vec3::new(0., 20., 299.), true),
            (Vec3::new(40., 0., 100.), radius == 25.),
            (Vec3::new(0., 60., 100.), radius != 25.),
            (Vec3::new(55., 55., 100.), false),
        ] {
            target.position = origin + delta;
            assert_eq!(
                slot.can_lock(&sim.vehicles[0], &target),
                ok,
                "{name} {delta}"
            );
        }
        target.position = origin + Vec3::new(20., 0., 160.);
        sim.vehicles.push(target.clone());
        sim.target_lock.targeted_vehicle_id = Some(target.id);
        sim.vehicle_weapons[0] = vec![slot.clone()];
        sim.update_target_lock(1.);
        assert_eq!(sim.target_lock.lock_progress, 0.5);
        sim.vehicles[1].engine_running = false;
        sim.update_target_lock(FIXED_DT);
        assert_eq!(sim.target_lock.lock_progress, 0.);
        assert_eq!(sim.target_lock.targeted_vehicle_id, None);
        sim.vehicles[1].engine_running = true;
        sim.target_lock.targeted_vehicle_id = Some(target.id);
        sim.update_target_lock(2.);
        assert!(sim.target_lock.locked);
        sim.vehicles[0].velocity = Vec3::X * 25.;
        assert!(sim.emitters.fire(
            &mut slot,
            &sim.vehicles[0],
            Some(&target),
            true,
            &sim.world,
            &mut sim.next_id,
            &mut sim.projectiles,
            &mut sim.hazards,
            &mut sim.events
        ));
        let p = &sim.projectiles[0];
        assert_eq!((p.velocity, p.target_vehicle_id), (Vec3::Z, Some(2)));
        assert_eq!(p.splash_radius, radius);
        assert_eq!(p.remaining_life, slot.max_range / 100.);
        // IRMS supplies no direct-victim exclusion to the blast.
        let mut victims = [target.clone()];
        victims[0].armor = 50_000.;
        let mut events = vec![];
        crate::weapons::apply_projectile_hit(
            p,
            target.position,
            Some(0),
            &mut victims,
            &mut events,
            &mut vec![],
        );
        let ir = radius == 18.75;
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, SimEvent::VehicleHit { .. }))
                .count(),
            if ir { 2 } else { 1 }
        );
        assert_eq!(victims[0].velocity.y > 0., ir);
        println!(
            "DAMAGE w109 {name} {:08x} {:08x}",
            victims[0].armor.to_bits(),
            victims[0].velocity.y.to_bits()
        );
        let mut last = Vec3::Z;
        for tick in 1..=160 {
            // Remove the object for two ticks. A wreck alone still
            // passes the in-flight +4 validity check (Wave 127).
            if tick == 100 {
                sim.vehicles[1].mission_hidden = true;
            }
            if tick == 102 {
                sim.vehicles[1].mission_hidden = false;
            }
            step108(&mut sim);
            let p = &sim.projectiles[0];
            assert_eq!(p.target_vehicle_id, (tick < 100).then_some(2));
            let dir = p.velocity.normalize();
            assert!((p.velocity.length() - (1. + tick as f32 * 0.625).min(100.)).abs() < 2e-5);
            match tick {
                1 => assert!((dir.y - FIXED_DT.sin()).abs() < 1e-6),
                50..=80 | 100.. => assert!(dir.distance(last) < 2e-6),
                85 => assert!(dir.x > 0. && dir.y < last.y),
                _ => {}
            }
            if [1, 40, 80, 85, 99, 100, 160].contains(&tick) {
                println!(
                    "MISSION w109 {name} {tick} {:08x?} {:08x?}",
                    p.position.to_array().map(f32::to_bits),
                    p.velocity.to_array().map(f32::to_bits)
                );
            }
            last = dir;
        }
    }
}

#[test]
fn wave109_structures() {
    use crate::world::{BreakableProp, GateInstance, SwitchInstance};
    let mut sim = wave107_session();
    let w = &mut sim.world;
    let center = sim.vehicles[0].position;
    w.breakables.push(BreakableProp {
        prop_id: 1,
        team: 0,
        name: "tower".into(),
        center,
        half_extents: Vec3::ONE,
        rotation: Quat::IDENTITY,
        inv_rotation: Quat::IDENTITY,
        bounding_radius_xz: 2.,
        is_window: false,
        weapon_only: true,
        explodes: true,
        hp: 100.,
        max_hp: 100.,
        sound: String::new(),
        broken: false,
        impact_velocity: Vec3::ZERO,
        rammed: false,
    });
    w.gates.push(GateInstance {
        prop_id: 2,
        name: "Gate1".into(),
        model_file: "door.stf".into(),
        position: center,
        animation_duration: 2.,
        open_progress: 0.,
        hold_timer: None,
        open_sound: String::new(),
        close_sound: String::new(),
        collider_idx: None,
        is_open_state: false,
    });
    w.switches.push(SwitchInstance {
        prop_id: 3,
        name: "Switch1".into(),
        forward: Vec3::Z,
        position: center,
        is_open_state: false,
        sound: "click".into(),
    });
    for (damage, hp) in [
        (0., 100.),
        (2.5, 98.),
        (3.5, 94.),
        (93., 1.),
        (1., 0.),
        (100., 0.),
    ] {
        w.damage_props(center, damage, 0., Vec3::Z, &mut sim.events);
        assert_eq!(w.breakables[0].hp, hp);
        assert!(!w.is_open("Switch1") && !w.is_open("Gate1"));
        println!("DAMAGE w109 prop {:08x} {}", hp.to_bits(), sim.events.len());
    }
    assert_eq!(
        sim.events
            .iter()
            .filter(|e| matches!(e, SimEvent::Explosion { radius: 0., .. }))
            .count(),
        1
    );
    assert_eq!(sim.events.len(), 2);
    assert!(
        w.activate_switch_near(center + Vec3::Y * 2., -Vec3::Z)
            .is_none()
    );
    assert!(
        w.activate_switch_near(center, Vec3::new(0., 0., -0.5))
            .is_none()
    );
    assert!(w.activate_switch_near(center + Vec3::X, -Vec3::Z).is_some());
    assert!(w.is_open("switch1") && !w.is_open("Gate1"));
    assert!(!w.trigger_gate("door.stf"));
    assert!(w.trigger_gate("gate1"));
    for dt in [0.25, 0.75, 1., 20.] {
        w.step_gates_and_switches(dt);
        println!(
            "MISSION w109 gate {:08x} {}",
            w.gates[0].open_progress.to_bits(),
            w.is_open("Gate1")
        );
    }
    assert_eq!(w.gates[0].open_progress, 1.);
    w.trigger_gate("Gate1");
    assert!(!w.is_open("Gate1"));
    w.step_gates_and_switches(0.5);
    assert_eq!(w.gates[0].open_progress, 0.75);
    w.trigger_gate("Switch1");
    assert!(!w.is_open("Switch1"));
}

#[test]
fn wave109_handling() {
    use crate::vehicle::{VehicleInput, step_vehicle};
    let mut sim = wave107_session();
    let car = &mut sim.vehicles[0];
    for speed in [-60., -10., 0., 10., 60.] {
        let mut v = car.clone();
        v.velocity = Vec3::Z * speed;
        step_vehicle(
            &mut v,
            VehicleInput {
                steer: -0.5,
                steer_is_analog: true,
                ..Default::default()
            },
            &sim.world,
            FIXED_DT,
        );
        assert_eq!(
            v.steer_angle,
            -std::f32::consts::FRAC_PI_4 * 0.25 * (1. - speed.abs() * 0.0217).max(0.1)
        );
        println!("MISSION w109 steer {speed} {:08x}", v.steer_angle.to_bits());
    }
    deck(&mut sim.world, car.position, Quat::IDENTITY);
    car.velocity = Vec3::new(2., 0., 16.);
    for tick in 0..12 {
        let input = VehicleInput {
            steer: if tick < 6 { 1. } else { 0. },
            handbrake: tick < 8,
            ..Default::default()
        };
        step_vehicle(car, input, &sim.world, FIXED_DT);
        if tick == 0 {
            assert_eq!(car.steer_axis, 0.3);
            assert_eq!(&car.wheel_skidding[2..], &[true, true]);
            let brakes = car.contact_sample.brakes;
            assert!(brakes[0] == 0. && brakes[1] == 0. && brakes[2] < 0. && brakes[3] < 0.);
        }
        if tick == 6 {
            assert!((car.steer_axis - 0.375).abs() < 1e-5);
        }
        println!(
            "MISSION w109 slide {tick} {:08x} {:08x?} {:08x?}",
            car.steer_axis.to_bits(),
            car.contact_sample.brakes.map(f32::to_bits),
            car.angular_velocity.to_array().map(f32::to_bits)
        );
    }
}

#[test]
fn wave110_suspension() {
    use crate::vehicle::{VehicleInput, step_vehicle};
    let mut sim = wave107_session();
    sim.vehicles[0].position.y = 0.;
    let car = &sim.vehicles[0];
    let mut previous = None;
    for gravity in [19.6, 9.8] {
        sim.world.gravity = gravity;
        let mut v = car.clone();
        let mut loads = Vec::new();
        for y in [0., 0.005, 0., 0.3] {
            v.position = car.position - Vec3::Y * y;
            v.velocity = Vec3::ZERO;
            v.rotation = Quat::IDENTITY;
            v.angular_velocity = Vec3::ZERO;
            step_vehicle(&mut v, VehicleInput::default(), &sim.world, FIXED_DT);
            loads.push(v.contact_sample.wheel_n);
        }
        assert!(loads[1] > loads[0] && loads[0] > loads[2] && loads[3] > loads[1]);
        if let Some(normal) = previous {
            assert_eq!(loads, normal);
        }
        println!(
            "MISSION w110 support {gravity} {:08x?}",
            loads.iter().map(|f| f.to_bits()).collect::<Vec<_>>()
        );
        previous = Some(loads);
    }
    for speed in [20., 21., 56.] {
        let mut v = car.clone();
        v.grounded = false;
        v.position.y -= 0.125;
        v.velocity = -Vec3::Y * speed;
        step_vehicle(&mut v, VehicleInput::default(), &sim.world, FIXED_DT);
        let damage = car.armor - v.armor;
        assert_eq!(damage, 5. * speed * (speed - 20.));
        assert_eq!(
            v.internal_damage.suspension,
            if speed == 56. { 0.25 } else { 0. }
        );
        println!(
            "DAMAGE w110 landing {speed} {damage} {} {:08x?}",
            v.internal_damage.suspension,
            v.wheel_travel.map(f32::to_bits)
        );
    }
}

#[test]
fn wave110_drivetrain() {
    use crate::vehicle::{VehicleInput, step_vehicle};
    let mut sim = wave107_session();
    deck(&mut sim.world, sim.vehicles[0].position, Quat::IDENTITY);
    for (speed, throttle, brake, transmission, gear) in [
        (4., 0., 0.4, 0., 1),
        (4., 0., 0.41, 0., -1),
        (4.01, 0., 1., 0., 1),
        (-4.01, 1., 0., 0., -1),
        (0., 1., 0., 1., 0),
        (15., 0.8, 0., 0., 2),
        (15., 0.81, 0., 0., 1),
    ] {
        let mut v = sim.vehicles[0].clone();
        v.spec.rear_differential = 3.538;
        v.spec.wheel_offsets[2].y = 0.5;
        v.velocity = Vec3::Z * speed;
        v.internal_damage.transmission = transmission;
        step_vehicle(
            &mut v,
            VehicleInput {
                throttle,
                brake,
                ..Default::default()
            },
            &sim.world,
            FIXED_DT,
        );
        assert_eq!(v.gear, gear, "speed {speed}, pedal {throttle} {brake}");
        println!(
            "MISSION w110 gear {speed} {throttle} {brake} {gear} {:08x} {:08x}",
            v.rpm.to_bits(),
            v.contact_sample.axle_drive.to_bits()
        );
    }
    sim.vehicle_specials[0] = vec![
        weapon108("NO2_Special_1", 10, 0.15, 0., "Special1"),
        weapon108("SuCCLeR_Special_1", 10, 0.2, 0., "Special3"),
    ];
    for time in [1.5, 1.5, 4.] {
        sim.sim_time = time;
        sim.activate_special(0, 0, false);
    }
    assert_eq!(sim.vehicles[0].no2_timer, 10.);
    assert_eq!(sim.vehicle_specials[0][0].recharge_fraction(), 0.);
    let mut base = 0.;
    for (timer, multiplier) in [(0., 1.), (1. + FIXED_DT, 3.75), (10., 5.)] {
        let mut v = sim.vehicles[0].clone();
        v.no2_timer = timer;
        step_vehicle(
            &mut v,
            VehicleInput {
                throttle: 1.,
                ..Default::default()
            },
            &sim.world,
            FIXED_DT,
        );
        let drive = v.contact_sample.axle_drive;
        if timer == 0. {
            base = drive;
        }
        assert!((drive / base - multiplier).abs() < 1e-5);
        println!("MISSION w110 boost {timer} {:08x}", drive.to_bits());
    }
    sim.vehicles[0].rotation = Quat::from_xyzw(0., 0., 1., 0.);
    sim.activate_special(0, 1, false);
    assert_eq!(sim.vehicles[0].velocity, Vec3::new(0., -14., 0.25));
    assert!(!sim.vehicles[0].grounded);
    sim.vehicles[0].velocity.z = -1.;
    sim.sim_time += 2.5;
    sim.activate_special(0, 1, false);
    assert_eq!(sim.vehicles[0].velocity, Vec3::new(0., -28., -1.25));
    assert!(sim.vehicle_specials[0].iter().all(|s| s.ammo == 8));
    sim.sim_time += 199. * FIXED_DT;
    sim.activate_special(0, 1, false);
    assert_eq!(sim.vehicle_specials[0][1].ammo, 8);
    sim.sim_time = 9.;
    sim.activate_special(0, 1, false);
    assert_eq!(sim.vehicle_specials[0][1].ammo, 7);
    assert_eq!(sim.vehicles[0].velocity, Vec3::new(0., -42., -1.5));
    println!(
        "MISSION w110 jets {:?} {}",
        sim.vehicles[0].velocity,
        sim.events.len()
    );
}

#[test]
fn wave110_pedestrian() {
    for (foot, yaw, repeat) in [(true, 0., 37), (false, 1., 29), (false, -1., 26)] {
        let mut sim = if foot {
            parked_session()
        } else {
            wave107_session()
        };
        if !foot {
            deck(&mut sim.world, sim.vehicles[0].position, Quat::IDENTITY);
        }
        let mut cmd = PlayerCommand {
            fire_in_car_handgun: !foot,
            in_car_handgun_yaw: yaw,
            ..Default::default()
        };
        cmd.pedestrian.fire_handgun = foot;
        let mut shots = Vec::new();
        for tick in 0..=repeat * 3 {
            if sim.step(FIXED_DT, &cmd).iter().any(|e| {
                matches!(
                    e,
                    SimEvent::WeaponFired {
                        class: crate::WeaponClass::Slug,
                        ..
                    }
                )
            }) {
                shots.push(tick);
            }
        }
        assert_eq!(shots, [0, repeat, 2 * repeat, 3 * repeat]);
        println!("MISSION w110 pistol {foot} {yaw} {shots:?}");
    }
    let mut sim = parked_session();
    let car = &mut sim.vehicles[0];
    let ped = &mut sim.pedestrian;
    ped.position = car.position + car.rotation * car.spec.ped_door_local + Vec3::Z;
    ped.yaw = std::f32::consts::PI;
    for (speed, enter) in [(5., true), (5.001, false)] {
        car.velocity = Vec3::Y * speed;
        assert_eq!(ped.entry_door(car, &sim.world).is_some(), enter);
        assert_eq!(ped.scripted_entry(car), enter);
        println!("MISSION w110 board {speed} {enter}");
    }
    car.velocity = Vec3::ZERO;
    car.occupied = true;
    car.carjack_allowed = false;
    assert_eq!(sim.entry_target(), None);
    sim.vehicles[0].carjack_allowed = true;
    assert_eq!(sim.entry_target(), Some(0));
    sim.pedestrian.handgun_cooldown = 0.45;
    let events = sim.step(
        FIXED_DT,
        &PlayerCommand {
            toggle_exit_enter: true,
            fire_in_car_handgun: true,
            ..Default::default()
        },
    );
    assert_eq!(sim.player_vehicle_index(), Some(0));
    assert!(events.iter().any(|e| matches!(
        e,
        SimEvent::WeaponFired {
            class: crate::WeaponClass::Slug,
            ..
        }
    )));
    for (height, fatal) in [(2., false), (7., true)] {
        let mut sim = parked_session();
        sim.pedestrian.position.y = height;
        sim.pedestrian.grounded = false;
        let mut death = None;
        for tick in 0..120 {
            let events = sim.step(FIXED_DT, &PlayerCommand::default());
            if events.iter().any(|e| {
                matches!(
                    e,
                    SimEvent::VehicleDestroyed {
                        attacker_id: None,
                        ..
                    }
                )
            }) {
                death = Some(tick);
                break;
            }
            if sim.pedestrian.grounded {
                break;
            }
        }
        assert_eq!(death.is_some(), fatal);
        println!("DAMAGE w110 fall {height} {death:?}");
    }
}

#[test]
fn wave110_ai() {
    use crate::ai;
    use crate::modes::{GameMode, ModeRuntime};
    use crate::vehicle::VehicleInput;
    let mut sim = wave107_session();
    let mut cars = wave103_roster();
    let base = cars[0].position;
    cars[1].position += Vec3::Z * 12.;
    cars[2].position += Vec3::Z * 2.;
    cars[2].occupied = false;
    cars[3].position += Vec3::Z * 32.;
    sim.world.trout_zones.push(crate::world::TroutZone {
        team: 1,
        position: base,
        radius: 5.,
    });
    sim.world.race_checkpoints = vec![
        base + Vec3::X * 10.,
        base + Vec3::X * 30.,
        base + Vec3::Z * 15.,
    ];
    for (mode, target, goal) in [
        (GameMode::KillFest, 2, cars[1].position),
        (GameMode::CaptureTheTrout, 4, cars[3].position),
        (GameMode::HotPotato, 4, cars[3].position),
        (GameMode::Race, 2, sim.world.race_checkpoints[0]),
    ] {
        let mut runtime = ModeRuntime::new(mode, &sim.world, &cars);
        if let Some(t) = runtime.trouts.first_mut() {
            t.carrier_vehicle_id = Some(4);
        }
        if let Some(p) = &mut runtime.potato {
            p.carrier_vehicle_id = Some(1);
            p.giveback_timers.insert(2, 5.);
        }
        let enemy = ai::combat_target(&cars[0], &cars, &runtime).unwrap();
        assert_eq!(enemy.id, target);
        let objective = ai::compute_bot_goal(&cars[0], &cars, &runtime, &sim.world, true);
        assert_eq!(objective.0, Some(goal));
        println!("MISSION w110 goal {mode:?} {target} {objective:?}");
    }
    let mut input = VehicleInput {
        steer: 1.,
        fire: true,
        ..Default::default()
    };
    ai::smooth_steering(&cars[0], &mut input, FIXED_DT);
    assert!(input.steer_is_analog && input.steer == 0.0625);
    sim.vehicles[0].is_player = false;
    sim.vehicle_weapons[0] = ["Front1", "Back1", "Front2"]
        .map(|mount| weapon108("Machine_Gun", 5, 5., 100., mount))
        .into();
    // Three passing CRT trials isolate the bore check on every mount.
    sim.ai_gun_rng = 904946;
    sim.fire_bot_weapons(0, &cars[1], input, false);
    assert_eq!(sim.projectiles.len(), 2);
    cars[1].position = base - Vec3::Z * 20.;
    sim.ai_gun_rng = 904946;
    sim.fire_bot_weapons(0, &cars[1], input, false);
    assert_eq!(sim.projectiles.len(), 3);
    assert!(sim.vehicle_weapons[0].iter().all(|s| s.ammo == 4));
    sim.vehicle_specials[0] = ["Flare", "Chaff", "NO2", "Fire_X"]
        .map(|id| weapon108(id, 5, 0.15, 0., "Special1"))
        .into();
    sim.sim_time = 1.5;
    for index in [2, 3] {
        sim.activate_special(0, index, false);
        sim.activate_special(0, index, false);
        assert_eq!(sim.vehicle_specials[0][index].ammo, 4);
    }
    // The initial trigger spends both draws. A latched oil stream keeps
    // emitting even after the pursuing car slows below the entry gate.
    sim.vehicles[0].speed_mps = 7.;
    sim.vehicles[0].velocity = Vec3::Z * 7.;
    sim.vehicles[0].position.y = 0.1;
    cars[1].position.y = 0.1;
    cars[1].speed_mps = 4.;
    cars[1].velocity = Vec3::Z * 4.;
    sim.vehicle_weapons[0] = vec![weapon108("Oil_Dropper", 14, 0.25, 0., "Dropper1")];
    sim.vehicles[0].bot_weapon_bursts.clear();
    sim.emitters.begin_tick(FIXED_DT);
    sim.fire_bot_weapons(0, &cars[1], input, false);
    assert_eq!(sim.vehicles[0].bot_weapon_bursts, [0.8]);
    assert_eq!(sim.hazards.len(), 2);
    let rng = sim.effects_rng;
    cars[1].speed_mps = 0.;
    cars[1].velocity = Vec3::ZERO;
    sim.emitters.begin_tick(FIXED_DT);
    sim.vehicle_weapons[0][0].step_cooldown(FIXED_DT);
    sim.vehicles[0].position.z += 2.;
    sim.fire_bot_weapons(0, &cars[1], input, false);
    assert_eq!(sim.effects_rng, rng);
    assert_eq!(sim.hazards.len(), 3);
    println!("MISSION w110 pursuit {rng:08x} {}", sim.hazards.len());
    println!(
        "MISSION w110 mounts {} {} {}",
        input.steer,
        sim.projectiles.len(),
        sim.events.len()
    );
}

#[test]
fn wave112_impulses() {
    use super::wave66::wall;
    use crate::vehicle::{resolve_vehicle_pair, step_vehicle};
    let mut sim = wave107_session();
    let mut a = sim.vehicles[0].clone();
    let mut b = wave103_roster().remove(1);
    b.position += Vec3::new(1., 0., 5.);
    a.velocity = Vec3::new(7., 0., 25.);
    a.angular_velocity.y = 2.;
    let (speed, da, db) = resolve_vehicle_pair(&mut a, &mut b).unwrap();
    let inertia = a.spec.inertia_col.y;
    let j = 1.6 * 24.4 / (2. / a.spec.mass_kg + 0.5 / inertia);
    let arm = 1.48 * 0.5 / (0.25 + (2.53025_f32 - 0.08).powi(2)).sqrt();
    assert_eq!((speed, a.velocity.x, b.velocity.x), (24., 7., 0.));
    assert!((b.velocity.z - j / b.spec.mass_kg).abs() < 1e-5);
    assert!((a.angular_velocity.y - 2. - arm * j / inertia).abs() < 1e-5);
    assert_eq!(da, db);

    let base = sim.vehicles[0].position;
    sim.world
        .box_colliders
        .push(wall(base + Vec3::Z * 2.9 - Vec3::Y, 5., 0.25));
    let walls = [false, true].map(|bumper| {
        let mut car = sim.vehicles[0].clone();
        car.spec.coef_drag = 0.;
        car.spec.has_front_bumper = bumper;
        car.damage_scale = if bumper { 0.33 } else { 1. };
        car.velocity = Vec3::new(7., 0., 24.);
        let ev = step_vehicle(&mut car, Default::default(), &sim.world, FIXED_DT);
        assert_eq!(ev.wall_impact_speed, 24.15);
        assert!((car.velocity.x - 7.).abs() < 1e-5);
        let effective = 1.2 * 24.15 * (1. + car.spec.mass_kg / 100000.);
        let loss = sim.vehicles[0].armor - car.armor;
        assert!((loss - 5. * effective * (effective - 20.)).abs() < 0.01);
        loss
    });
    assert_eq!(walls[0], walls[1]);
    sim.world.box_colliders.clear();
    sim.vehicles[0].spec.has_carbide_cutters = true;
    sim.vehicles[0]
        .spec
        .weapon_hardpoints
        .push(("bumpl".into(), Vec3::new(0., 0.6, 2.5)));
    sim.vehicles[0].contact_damage_bonus = 10400.;
    let mut victim = wave103_roster().remove(1);
    victim.position.z += 5.5;
    let armor = victim.armor;
    sim.vehicles.push(victim);
    for (blocked, expected) in [(false, 130.), (false, 260.), (true, 260.)] {
        if blocked {
            sim.world
                .box_colliders
                .push(wall(base + Vec3::Z * 2.7, 2., 0.05));
        }
        sim.resolve_vehicle_collisions(FIXED_DT);
        assert_eq!(armor - sim.vehicles[1].armor, expected);
    }
    assert_eq!(sim.events.len(), 2);
    println!(
        "DAMAGE w112 impulses {speed} {da} {} {} {walls:?} {}",
        b.velocity.z, a.angular_velocity.y, sim.vehicles[1].armor
    );
}

#[test]
fn wave112_spray_cash() {
    use crate::WeaponClass;
    use crate::modes::{GameMode, ModeRuntime};
    let mut sim = wave107_session();
    let mut paint = weapon108("Paint_Sprayer", 14, 0.25, 0., "Dropper1");
    assert_eq!(paint.max_ammo, 560);
    assert!(fire108(&mut sim, &mut paint, None));
    assert_eq!((paint.ammo, paint.recharge_accum), (559, 0.5));
    assert!(!fire108(&mut sim, &mut paint, None));
    assert_eq!((paint.ammo, paint.recharge_accum), (559, 0.));
    sim.emitters.begin_tick(FIXED_DT);
    assert!(fire108(&mut sim, &mut paint, None));
    assert_eq!((paint.ammo, paint.recharge_accum), (558, 0.5));
    let mut smoke = weapon108("Smoke_Sprayer", 2, 0.25, 999., "Dropper1");
    assert!(fire108(&mut sim, &mut smoke, None));
    assert_eq!((smoke.ammo, smoke.damage), (1, 0.));
    assert_eq!(smoke.firing_sound, "wsmodrop.wav");
    let mut empty = weapon108("Smoke_Sprayer", 0, 0., 0., "Dropper1");
    assert!(!fire108(&mut sim, &mut empty, None));
    assert_eq!(sim.projectiles.len(), 2);
    assert!(
        sim.projectiles
            .iter()
            .all(|p| p.class == WeaponClass::DropperPaint)
    );
    assert!(sim.hazards.is_empty());

    sim.vehicles = wave103_roster();
    sim.mode_runtime = ModeRuntime::new(GameMode::Scored, &sim.world, &sim.vehicles);
    let balances = [(None, 99), (Some(1), 1), (None, 1), (None, 1)].map(|(peer, killer)| {
        sim.local_peer_id = peer;
        sim.record_kill(2, Some(killer));
        sim.mode_runtime
            .scores
            .iter()
            .find(|row| row.vehicle_id == 1)
            .unwrap()
            .cash
    });
    assert_eq!(balances, [0, 0, 100, 100]);
    println!(
        "MISSION w112 spray {} {} {} {} {balances:?}",
        paint.ammo,
        paint.recharge_accum,
        smoke.ammo,
        sim.projectiles.len()
    );
}

#[test]
fn wave112_weather() {
    use i82_formats::ascii::WeatherKind::*;
    let mut control = Option::None;
    let winds = [None, Windy, Raining, Snowing, Thunderstorm, Bugs].map(|kind| {
        let mut sim = wave107_session();
        sim.world.weather = kind;
        let p = sim.vehicles[0].position + Vec3::Y * 10.;
        sim.vehicles[0].position.y = 0.01;
        sim.vehicles[0].velocity = Vec3::Z * 4.;
        sim.spawn_remote_decoy(1, true, p, Vec3::ZERO);
        sim.spawn_remote_decoy(1, false, p, Vec3::ZERO);
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert_eq!(sim.wind, Vec3::ZERO);
        let mut flare = p;
        for _ in 0..18 {
            sim.step(FIXED_DT, &PlayerCommand::default());
            assert!((sim.wind.length() - if kind == None { 0. } else { 1.5 }).abs() < 1e-6);
            flare += sim.wind * FIXED_DT;
            assert_eq!(sim.decoys[0].position, flare);
            assert_eq!(sim.decoys[1].position.with_y(p.y), p);
        }
        let state = (sim.vehicles[0].position, sim.vehicles[0].velocity);
        assert_eq!(state, *control.get_or_insert(state));
        (sim.wind.x.to_bits(), sim.wind.z.to_bits(), sim.effects_rng)
    });
    assert_eq!(winds[1], winds[5]);
    assert_eq!(winds[1], winds[4]);
    assert_ne!(winds[1], winds[3]);
    assert_ne!(winds[1], winds[2]);
    println!("MISSION w112 wind {winds:08x?}");
}

#[test]
fn wave112_tactics() {
    use crate::ai;
    use crate::vehicle::VehicleInput;
    let mut sim = wave107_session();
    sim.vehicles[0].is_player = false;
    let base = sim.vehicles[0].position;
    let mut enemy = wave103_roster().remove(1);
    enemy.position += Vec3::Z * 50.;
    let drive = |sim: &crate::SimSession, offset| {
        ai::plan_drive(
            &sim.vehicles[0],
            (Some(base + offset), false),
            Some(&enemy),
            &[],
            &sim.world,
            sim.ai_skill,
            Some(FIXED_DT),
        )
    };
    let right = drive(&sim, -Vec3::X * 25.);
    assert!(right.steer_is_analog);
    assert_eq!((right.throttle, right.steer), (0.9999, 0.5));
    sim.vehicles[0].velocity.z = 32.;
    let straight = drive(&sim, Vec3::Z * 50.);
    assert_eq!((straight.brake, straight.throttle), (0.5, 0.));
    sim.vehicles[0].velocity = Vec3::ZERO;
    sim.world
        .box_colliders
        .push(super::wave66::wall(base + Vec3::Z * 4., 2., 0.1));
    assert!(ai::blocked_at_rest(
        &sim.vehicles[0],
        right,
        &sim.world,
        &[]
    ));
    sim.world.box_colliders.clear();
    assert!(!ai::blocked_at_rest(
        &sim.vehicles[0],
        right,
        &sim.world,
        &[]
    ));
    let mut obstacle = enemy.clone();
    obstacle.position = base + Vec3::Z * 6.;
    assert!(ai::blocked_at_rest(
        &sim.vehicles[0],
        right,
        &sim.world,
        &[obstacle]
    ));
    let mut tipped = sim.vehicles[0].clone();
    tipped.rotation = Quat::from_rotation_z(0.7);
    assert!(ai::blocked_at_rest(&tipped, straight, &sim.world, &[]));
    tipped.velocity.z = 0.801;
    assert!(!ai::blocked_at_rest(&tipped, straight, &sim.world, &[]));
    let mut gun = weapon108("Light_Machine_Gun", 40, 5., 100., "Front1");
    gun.bullet_velocity = 150.;
    sim.vehicle_weapons[0] = vec![gun];
    let trigger = VehicleInput {
        fire: true,
        ..Default::default()
    };
    sim.fire_bot_weapons(0, &enemy, trigger, false);
    assert!(sim.projectiles.is_empty());
    sim.ai_gun_rng = 904946;
    enemy.velocity.x = 50.;
    sim.fire_bot_weapons(0, &enemy, trigger, false);
    assert!(sim.projectiles.is_empty());
    sim.vehicles[0].velocity = enemy.velocity;
    sim.world
        .box_colliders
        .push(super::wave66::wall(base + Vec3::Z * 25., 2., 0.1));
    sim.fire_bot_weapons(0, &enemy, trigger, false);
    assert!(sim.projectiles.is_empty());
    assert_eq!(sim.vehicles[0].bot_weapon_bursts, [0.]);
    sim.world.box_colliders.clear();
    sim.fire_bot_weapons(0, &enemy, trigger, false);
    assert_eq!(sim.vehicles[0].bot_weapon_bursts, [1.3]);
    let rng = sim.ai_gun_rng;
    enemy.position = base - Vec3::Z * 50.;
    sim.vehicle_weapons[0][0].step_cooldown(0.2);
    sim.fire_bot_weapons(0, &enemy, Default::default(), false);
    assert_eq!(rng, sim.ai_gun_rng);
    assert_eq!(sim.projectiles.len(), 2);
    println!(
        "MISSION w112 tactics {} {} {rng:08x} {} {:?}",
        right.steer,
        straight.brake,
        sim.vehicle_weapons[0][0].ammo,
        sim.vehicles[0].bot_weapon_bursts
    );
}

#[test]
fn wave114_regen_clocks() {
    use crate::world::{RegenPad, SpawnPoint};
    let spawn = Vec3::new(150., 0., 170.);
    for peer in [None, Some(42)] {
        let mut sim = wave107_session();
        sim.set_local_peer_id(peer);
        sim.world.spawn_points = vec![SpawnPoint {
            position: spawn,
            rotation: Quat::IDENTITY,
            team: 0,
        }];
        sim.world.regen_pads.push(RegenPad {
            position: sim.player_position() + Vec3::Y,
            radius: 2.,
        });
        let cmd = PlayerCommand::default();
        let entry = sim.step(FIXED_DT, &cmd);
        assert_eq!(
            entry
                .iter()
                .filter(|e| matches!(e,
            SimEvent::GateSound { sound, .. } if sound == "regen.wav"))
                .count(),
            1
        );
        let mut probe = sim.vehicles[0].clone();
        for (age, glow) in [(0., 0.), (0.2, 0.5), (0.4, 1.), (0.6, 0.5), (0.8, 0.)] {
            probe.regen.as_mut().unwrap().age = age;
            assert!((probe.regen_glow_fraction() - glow).abs() < 1e-6);
        }
        let mut samples = vec![];
        for tick in 0..=123 {
            if tick != 0 {
                let events = sim.step(FIXED_DT, &cmd);
                assert_eq!(
                    events
                        .iter()
                        .any(|e| matches!(e, SimEvent::RegenCar { .. })),
                    tick == 33
                );
                assert!(!events.iter().any(
                    |e| matches!(e, SimEvent::GateSound { sound, .. } if sound == "regen.wav")
                ));
            }
            if tick < 123 {
                let n = sim.events.len();
                sim.apply_remote_damage(99, 500., Some("karpoon_havik"));
                assert_eq!(sim.events.len(), n);
                let car = &sim.vehicles[0];
                assert_eq!(car.threats.stall_timer, 0.);
                assert_eq!(car.mission_hidden, tick >= 65);
                assert!(!car.is_active());
                let r = car.regen.as_ref().unwrap();
                assert_eq!((r.spawn, r.sends), (Some(0), 1 + tick / 41));
                if tick % 16 == 0 {
                    samples.push(car.regen_glow_fraction().to_bits());
                }
            }
        }
        let car = &sim.vehicles[0];
        assert!(car.is_active() && car.is_player && car.occupied);
        assert_eq!(car.position.with_y(0.), spawn);
        assert_eq!(
            (car.velocity, car.angular_velocity),
            (Vec3::ZERO, Vec3::ZERO)
        );
        println!(
            "MISSION w114 regen {peer:?} {samples:x?} {:?}",
            car.position
        );
    }
    let mut sim = parked_session();
    sim.player_control = ControlMode::InVehicle(sim.vehicles[0].id);
    sim.vehicles[0].occupied = true;
    sim.world.regen_pads.push(RegenPad {
        position: sim.player_position() + Vec3::Y,
        radius: 2.,
    });
    sim.step(FIXED_DT, &Default::default());
    assert!(sim.vehicles[0].is_active());
}

#[test]
fn wave114_spin_and_bump() {
    use crate::vehicle::{resolve_vehicle_pair, step_vehicle};
    let sim = wave107_session();
    let free = |mut v: VehicleState| {
        step_vehicle(&mut v, Default::default(), &sim.world, FIXED_DT);
        v
    };
    let mut a = sim.vehicles[0].clone();
    a.angular_velocity = Vec3::new(3., 4., 0.);
    assert_eq!(free(a.clone()).angular_velocity, a.angular_velocity);
    a.angular_velocity *= 2.;
    let capped = free(a.clone()).angular_velocity;
    assert_eq!(
        capped,
        (a.angular_velocity * (f32::from_bits(0x3f7f_fffe) / 10.)) * 5.
    );
    a.angular_velocity = Vec3::ZERO;
    let mut b = wave103_roster().remove(1);
    b.position += Vec3::new(1., 0., 5.);
    a.velocity = Vec3::new(7., 0., 140.);
    resolve_vehicle_pair(&mut a, &mut b).unwrap();
    let kick = a.angular_velocity.y;
    assert!(kick > 5., "{kick}");
    assert_eq!((a.velocity.x, b.velocity.x), (7., 0.));
    assert!(free(a).angular_velocity.length() < 5.);

    let mut inverted = sim.vehicles[0].clone();
    inverted.rotation = Quat::from_xyzw(0., 0., 1., 0.);
    inverted.position.y = inverted.spec.bbox_max.y - 2.1;
    inverted.velocity.y = 1.;
    let rising = free(inverted);
    assert!(rising.prev_bumper_pen.iter().any(|&pen| pen > 2.));
    assert!(rising.contact_sample.roof_n > 0.);
    println!(
        "DAMAGE w114 spin {capped:?} {kick} {}",
        rising.contact_sample.roof_n
    );
}

#[test]
fn wave114_remote_attachments() {
    let mut sim = wave107_session();
    let armor = sim.vehicles[0].armor;
    let shields = &mut sim.vehicles[0].spec.shields;
    shields.air_freshener = true;
    shields.surge_shield = true;
    shields.fire_shield = true;
    shields.acid_shield = true;
    shields.reflect_shield = true;
    for class in [
        "karpoon_chip",
        "karpoon_havik",
        "flame",
        "acid_thrower",
        "laser",
        "orbital_uplink",
        "dropper_smoke",
    ] {
        for _ in 0..2 {
            sim.apply_remote_damage(2, 1000., Some(class));
        }
    }
    assert_eq!(
        sim.events
            .iter()
            .filter(|e| matches!(e, SimEvent::ShieldDeflect { .. }))
            .count(),
        5
    );
    assert!(
        !sim.events
            .iter()
            .any(|e| matches!(e, SimEvent::VehicleHit { .. }))
    );
    let v = &sim.vehicles[0];
    assert!(v.chip_ages.is_empty());
    assert_eq!(
        (
            v.threats.stall_timer,
            v.threats.fire_timer,
            v.threats.acid_timer
        ),
        (0., 0., 0.)
    );
    sim.vehicles[0].spec.shields = Default::default();
    for class in [
        "karpoon_chip",
        "karpoon_chip",
        "karpoon_havik",
        "karpoon_magma",
        "dropper_paint",
    ] {
        sim.apply_remote_damage(2, 1000., Some(class));
    }
    let v = &sim.vehicles[0];
    assert_eq!(v.armor, armor);
    assert_eq!(v.chip_ages.len(), 2);
    assert!(v.threats.paint_blind_timer > 0. && v.threats.stall_timer > 0.);
    assert_eq!(v.threats.magma_beacon_timer, 8.);
    println!(
        "DAMAGE w114 attachments {} {:?} {} {}",
        v.armor, v.chip_ages, v.threats.stall_timer, v.threats.paint_blind_timer
    );
}

#[test]
fn wave114_status_attribution() {
    for class in ["flame", "acid_thrower"] {
        let mut sim = wave107_session();
        sim.apply_remote_damage(77, 1., Some(class));
        if class == "flame" {
            sim.apply_remote_damage(88, 1., Some(class));
            assert_eq!(sim.vehicles[0].threats.fire_owner, Some(77));
            sim.vehicles[0].threats.fire_timer = FIXED_DT;
        } else {
            assert_eq!(sim.vehicles[0].threats.acid_owner, Some(77));
            sim.vehicles[0].threats.acid_timer = FIXED_DT;
        }
        let mut other = wave103_roster().remove(1);
        other.position += Vec3::X * 5.;
        other.occupied = false;
        sim.vehicles.push(other);
        sim.vehicle_weapons.push(vec![]);
        sim.vehicle_specials.push(vec![]);
        for car in &mut sim.vehicles {
            car.armor = 0.;
            car.internal = 1.;
        }
        let events = sim.step(FIXED_DT, &Default::default());
        let kills: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                SimEvent::VehicleDestroyed {
                    target_id,
                    attacker_id,
                    ..
                } => Some((*target_id, *attacker_id)),
                _ => None,
            })
            .collect();
        assert_eq!(kills, [(1, Some(77)), (2, Some(77))]);
        println!("DAMAGE w114 {class} {kills:?}");
    }
}

#[test]
fn wave114_magma_identity() {
    use crate::weapons::guide_missile;
    for name in ["IR_Missile_Launcher", "Radar_Missile_Launcher"] {
        let mut sim = wave107_session();
        let mut slot = weapon108(name, 5, 1., 7500., "Front1");
        let mut cars = wave103_roster();
        let center = cars[0].position;
        cars[1].position.z += 100.;
        assert!(sim.emitters.fire(
            &mut slot,
            &cars[0],
            Some(&cars[1]),
            true,
            &sim.world,
            &mut sim.next_id,
            &mut sim.projectiles,
            &mut sim.hazards,
            &mut sim.events
        ));
        let p = &mut sim.projectiles[0];
        let guide = |p: &mut crate::weapons::Projectile, cars: &mut [VehicleState]| {
            guide_missile(p, FIXED_DT, cars, &[])
        };
        p.position = center;
        cars[1].position = center + Vec3::Z * 7.;
        cars[1].threats.magma_beacon_timer = 8.;
        assert_eq!(p.target_vehicle_id, Some(2));
        assert!(!guide(p, &mut cars));
        assert!(guide(p, &mut cars));
        cars[1].position = center + Vec3::Z * 8.;
        cars[1].spec.shields.radar_shield = true;
        cars[1].spec.shields.heat_shield = true;
        assert!(!guide(p, &mut cars));
        assert_eq!(p.target_vehicle_id, Some(2));
        cars[2].position = center - Vec3::Z * 8.;
        cars[2].threats.magma_beacon_timer = 8.;
        cars.swap(1, 2);
        assert!(!guide(p, &mut cars));
        assert_eq!(p.target_vehicle_id, Some(2));
        cars[1].position.z += 1.;
        assert!(!guide(p, &mut cars));
        assert_eq!(p.target_vehicle_id, Some(3));
        cars[1].threats.magma_beacon_timer = 0.;
        cars[2].threats.magma_beacon_timer = 0.;
        assert!(!guide(p, &mut cars));
        assert_eq!(p.target_vehicle_id, None);
        println!(
            "MISSION w114 field {name} {:?}",
            p.velocity.to_array().map(f32::to_bits)
        );
    }
}

#[test]
fn wave114_cut_weapons() {
    use crate::weapons::{WeaponCatalog, WeaponClass};
    let mut sim = wave107_session();
    let mut mine = WeaponCatalog::lost_feature_slot("PopUp_Mine_Dropper", "Dropper1").unwrap();
    let acid = WeaponCatalog::lost_feature_slot("Acid_Thrower", "Front1").unwrap();
    let mut slots = vec![
        mine.clone(),
        acid,
        weapon108("Machine_Gun", 5, 1., 100., "Front1"),
    ];
    crate::apply_map_restrictions(
        &i82_formats::ascii::MapWeaponRestrictions {
            no_liquid_throwers: true,
            no_droppers: true,
            ..Default::default()
        },
        &mut sim.vehicles[0].spec,
        &mut slots,
        &mut vec![],
        &mut 0.,
    );
    assert_eq!(slots.len(), 1);
    assert_eq!(slots[0].class, WeaponClass::Slug);

    mine.damage = 8000.;
    assert!(fire108(&mut sim, &mut mine, None));
    let h = sim.hazards[0].clone();
    assert_eq!((h.radius, h.remaining_life), (4.2, 14.));
    let center = h.position + Vec3::Y * 2.2;
    sim.vehicles[0].position.x += 50.;
    let mut victim = wave103_roster().remove(1);
    victim.position = center + Vec3::X;
    let armor = victim.armor;
    sim.vehicles.push(victim);
    step108(&mut sim);
    assert!(sim.hazards.is_empty());
    let hit = &sim.vehicles[1];
    assert_eq!(armor - hit.armor, 7980.);
    assert!(hit.velocity.x > 0. && (hit.velocity.y / hit.velocity.x - 1.3).abs() < 1e-6);
    assert!(
        sim.events
            .iter()
            .any(|e| matches!(e,SimEvent::Explosion {position,..} if *position == center))
    );
    assert!(sim.events.iter().any(|e| matches!(
        e,
        SimEvent::VehicleHit {
            attacker_id: 1,
            target_id: 2,
            weapon_class: WeaponClass::DropperPopUpMine,
            ..
        }
    )));
    println!(
        "DAMAGE w114 popup {center:?} {} {:?}",
        hit.armor, hit.velocity
    );
    sim.spawn_remote_hazard_with_ttl(1, h.kind, h.position, h.radius, h.damage, Some(13.));
    assert_eq!(sim.hazards[0].remaining_life, 13.);
    step108(&mut sim);
    assert_eq!(armor - sim.vehicles[1].armor, 7980.);
}

#[test]
fn wave114_mortar_sight() {
    use crate::vehicle::VehicleInput;
    let mut sim = wave107_session();
    let mut mortar = weapon108("Mortar", 10, 1., 7000., "Top1");
    assert!(fire108(&mut sim, &mut mortar, None));
    let sample = sim.projectiles.pop().unwrap();
    let flight = 2. * sample.velocity.y / 9.8;
    let aim = sample.position + sample.velocity.with_y(0.) * flight;
    let shoot = |sim: &mut crate::SimSession, position, velocity| {
        let mut enemy = wave103_roster().remove(1);
        enemy.position = position;
        enemy.velocity = velocity;
        sim.vehicle_weapons[0] = vec![weapon108("Mortar", 10, 1., 7000., "Top1")];
        sim.fire_bot_weapons(
            0,
            &enemy,
            VehicleInput {
                fire: true,
                ..Default::default()
            },
            false,
        );
        sim.projectiles.pop().is_some()
    };
    assert!(shoot(&mut sim, aim + Vec3::X * 7.99, Vec3::ZERO));
    assert!(!shoot(&mut sim, aim + Vec3::X * 8., Vec3::ZERO));
    assert!(!shoot(&mut sim, aim, Vec3::Y * 3.));
    let velocity = Vec3::X * 16.;
    assert!(shoot(&mut sim, aim - velocity * flight, velocity));
    sim.world.gravity = 9.8;
    let mut ally = wave103_roster().remove(2);
    ally.position = aim;
    sim.vehicles.push(ally);
    // 0x101c2d6b accepts the landing point without scanning allies.
    assert!(shoot(&mut sim, aim, Vec3::ZERO));
    sim.vehicles[1].regen = Some(Default::default());
    assert!(shoot(&mut sim, aim, Vec3::ZERO));
    println!("MISSION w114 mortar {flight} {aim:?}");
}

#[test]
fn wave114_nearest_enemy() {
    let mut sim = parked_session();
    sim.vehicles = wave103_roster();
    sim.player_control = ControlMode::InVehicle(1);
    let rt = sim.mission_runtime.as_mut().unwrap();
    rt.script.objects = sim.vehicles.iter().map(|v| v.driver_name.clone()).collect();
    rt.script.commands.push("nearestEnemy".into());
    rt.threads.push(VmThread {
        pc: 0,
        bp: 0,
        stack: vec![],
        args: vec![],
        cond: false,
        finished: false,
    });
    let mut ids = vec![];
    let mut check = |sim: &mut crate::SimSession, wanted| {
        let id = query(sim, "nearestEnemy", 0);
        assert_eq!(id, wanted);
        ids.push(id);
    };
    sim.vehicles[1].team = 0;
    sim.vehicles[3].position.z += 500.;
    check(&mut sim, -1);
    sim.vehicles[3].position.z -= 1.;
    check(&mut sim, 3);
    sim.vehicles[1].team = 2;
    sim.vehicles[1].position.y += 499.;
    check(&mut sim, 1);
    sim.vehicles[1].position.x += 40.;
    check(&mut sim, 3);
    sim.vehicles[0].team = 0;
    check(&mut sim, -1);
    // Somebody on foot asks with the team they were placed with.
    let guard = crate::pedestrian::PedestrianState {
        position: sim.vehicles[0].position,
        driver_team: Some(1),
        ..Default::default()
    };
    let rt = sim.mission_runtime.as_mut().unwrap();
    rt.script.objects.push("pedC1".into());
    let id = rt.script.objects.len() as i32 - 1;
    rt.pedestrians.insert(id, guard);
    assert_eq!(query(&mut sim, "nearestEnemy", id), 3);
    println!("MISSION w114 nearest {ids:?}");
}

#[test]
fn wave115_cannon_and_acid_flight() {
    use crate::weapons::{WeaponCatalog, WeaponClass};
    let mut sim = wave107_session();
    let mut catalog = WeaponCatalog::default();
    catalog.by_id.insert(
        "turreted_cannon".into(),
        i82_formats::ascii::WeaponDef {
            id: "Turreted_Cannon".into(),
            max_ammo: 100,
            fire_rate: 1.,
            damages: 6000.,
            bullet_velocity: 100.,
            max_range: 750.,
            yaw_rate: Some(1.),
            ..Default::default()
        },
    );
    let load = |name, mount| {
        let vdf = i82_formats::ascii::parse_vdf(&format!(
            "Vehicle_Object\nVehicle_Data {{\nChassis = test.cdf\nWeapons {{\n{mount} {{\nName = {name}\n}}\n}}\n}}"
        )).unwrap();
        let (mut guns, _, _) = catalog.build_loadout(&vdf, false);
        assert_eq!(guns.len(), 1);
        guns.remove(0)
    };
    assert!(WeaponCatalog::lost_feature_slot("Acid_Shielding", "Front1").is_none());
    assert!(WeaponCatalog::lost_feature_slot("Acid_Cannon", "Front1").is_none());
    assert_eq!(
        WeaponClass::classify("Cannon", "Acid Canister"),
        WeaponClass::Cannon
    );
    let mut cannon = load("Turreted_Cannon", "Top_Turret");
    let carrier = Vec3::new(2., 3., 4.);
    sim.vehicles[0].velocity = carrier;
    assert!(fire108(&mut sim, &mut cannon, None));
    let shell = sim.projectiles[0].clone();
    assert_eq!(shell.class, WeaponClass::Cannon);
    assert_eq!(
        (shell.remaining_life, shell.damage, shell.splash_radius),
        (7.5, 6000., 0.)
    );
    sim.vehicles[0].velocity = -carrier;
    step108(&mut sim);
    assert_eq!(sim.projectiles[0].velocity, shell.velocity);
    assert_eq!(
        sim.projectiles[0].position,
        shell.position + shell.velocity * FIXED_DT
    );
    let mut victim = wave103_roster().remove(1);
    victim.spec.shields.acid_shield = true;
    victim.armor = 20000.;
    victim.position = sim.projectiles[0].position + Vec3::Z * 2. - victim.spec.bbox_center;
    sim.vehicles.push(victim);
    step108(&mut sim);
    assert_eq!(sim.vehicles[1].armor, 14000.);
    assert_eq!(sim.vehicles[1].threats.acid_timer, 0.);
    assert!(sim.vehicles[1].velocity.z > 0.);
    assert!(sim.projectiles.is_empty());
    sim.vehicles.pop();
    println!(
        "DAMAGE w115 cannon {:?} {}",
        shell.velocity, shell.remaining_life
    );
    for (id, mount, turret) in [
        ("Acid_Thrower", "Front1", false),
        ("Turreted_Acid_Thrower", "Top1", true),
    ] {
        let mut slot = load(id, mount);
        assert_eq!(slot.turreted, turret);
        slot.turret_yaw = if turret { 0.5 } else { 0. };
        let axis = slot.bore(&sim.vehicles[0]);
        sim.vehicles[0].velocity = carrier;
        assert!(fire108(&mut sim, &mut slot, None));
        let p = &sim.projectiles[0];
        assert_eq!(
            (p.velocity, p.remaining_life),
            (carrier + axis * 38., 36. / 38.)
        );
        assert_eq!((slot.ammo, p.damage, p.splash_radius), (17, 1450., 0.));
        let start = p.position;
        sim.vehicles[0].velocity = -carrier;
        sim.vehicles[0].rotation = Quat::from_rotation_y(1.);
        step108(&mut sim);
        let p = &sim.projectiles[0];
        assert_eq!(p.velocity, axis * 38. - carrier);
        assert_eq!(p.position, start + p.velocity * FIXED_DT);
        println!("MISSION w115 {id} {:?} {:?}", p.position, p.velocity);
        for _ in 1..75 {
            step108(&mut sim);
        }
        assert_eq!(sim.projectiles.len(), 1);
        step108(&mut sim);
        assert!(sim.projectiles.is_empty());
        sim.vehicles[0].rotation = Quat::IDENTITY;
    }
}

#[test]
fn wave115_acid_contacts_and_cure() {
    use crate::weapons::WeaponCatalog;
    for shield in [false, true] {
        let mut sim = wave107_session();
        let mut slot = WeaponCatalog::lost_feature_slot("Acid_Thrower", "Front1").unwrap();
        assert!(fire108(&mut sim, &mut slot, None));
        let mut victim = wave103_roster().remove(1);
        victim.spec.shields.acid_shield = shield;
        victim.position = sim.projectiles[0].position + Vec3::Z - victim.spec.bbox_center;
        victim.armor = 20000.;
        sim.vehicles.push(victim);
        step108(&mut sim);
        let v = &sim.vehicles[1];
        assert!(sim.projectiles.is_empty());
        assert_eq!(v.armor, if shield { 20000. } else { 18550. });
        assert_eq!(v.threats.acid_timer, if shield { 0. } else { 7. });
        assert_eq!(v.threats.acid_owner, (!shield).then_some(1));
        assert_eq!(v.velocity, Vec3::ZERO);
        println!(
            "DAMAGE w115 VHCL {shield} {} {:?}",
            v.armor, v.threats.acid_owner
        );
    }
    let mut sim = wave107_session();
    sim.apply_remote_damage(77, 10., Some("acid_thrower"));
    sim.vehicles[0].threats.acid_timer = 0.1;
    sim.apply_remote_damage(88, 20., Some("acid_thrower"));
    assert_eq!(sim.vehicles[0].threats.acid_owner, Some(77));
    assert_eq!(sim.vehicles[0].threats.acid_timer, 7.);
    let mut victim = sim.vehicles[0].clone();
    victim.armor = 20000.;
    let mut ticks = 0;
    while victim.threats.acid_timer > 0. {
        // Keep the chassis airborne to isolate status damage.
        victim.position.y = 30.;
        victim.velocity = Vec3::ZERO;
        crate::step_vehicle(&mut victim, Default::default(), &sim.world, FIXED_DT);
        ticks += 1;
        assert!(ticks < 600);
    }
    assert_eq!(ticks, 561);
    assert_eq!(victim.armor, 20000. - 561. * 6.25);
    assert_eq!(victim.threats.acid_owner, Some(77));
    crate::step_vehicle(&mut victim, Default::default(), &sim.world, FIXED_DT);
    assert_eq!(victim.threats.acid_owner, None);
    sim.vehicles[0].threats.fire_timer = 4.;
    sim.vehicle_specials[0] =
        vec![WeaponCatalog::lost_feature_slot("Acid-X_Special_1", "Internal").unwrap()];
    sim.activate_special(0, 0, false);
    let t = sim.vehicles[0].threats;
    assert_eq!((t.acid_timer, t.acid_owner, t.fire_timer), (0., None, 4.));
    assert_eq!(sim.vehicle_specials[0][0].ammo, 4);
    sim.apply_remote_damage(88, 20., Some("acid_thrower"));
    sim.activate_special(0, 0, false);
    assert_eq!(sim.vehicles[0].threats.acid_owner, Some(88));
    println!(
        "DAMAGE w115 type2 {ticks} {} {}",
        victim.armor, sim.vehicle_specials[0][0].cooldown
    );
}

#[test]
fn wave115_acid_non_vehicle() {
    use crate::weapons::WeaponCatalog;
    let mut sim = wave107_session();
    let mut slot = WeaponCatalog::lost_feature_slot("Acid_Thrower", "Front1").unwrap();
    assert!(fire108(&mut sim, &mut slot, None));
    let start = sim.projectiles[0].position;
    sim.projectiles[0].owner_vehicle_id = 77;
    sim.player_control = ControlMode::OnFoot;
    sim.pedestrian.position = start + Vec3::Z - Vec3::Y * 0.95;
    let hp = sim.pedestrian.health;
    sim.apply_remote_damage(77, 5000., Some("acid_thrower"));
    sim.step(FIXED_DT, &Default::default());
    assert_eq!(sim.pedestrian.health, hp);
    assert!(sim.projectiles.is_empty());
    slot.cooldown = 0.;
    assert!(fire108(&mut sim, &mut slot, None));
    let p = sim.projectiles[0].position;
    sim.world
        .box_colliders
        .push(super::wave66::wall(p + Vec3::Z * 0.3 - Vec3::Y, 1., 0.01));
    step108(&mut sim);
    assert!(sim.projectiles.is_empty() && sim.events.is_empty());
    println!("DAMAGE w115 PEDO {hp} {}", sim.events.len());
}

#[test]
fn wave115_discrete_triggers() {
    for speed in [0., 0.001, 0.5] {
        let mut sim = wave107_session();
        let mut round = WeaponSlot::from_wdf(
            &i82_formats::ascii::WeaponDef {
                id: "Cannon".into(),
                max_ammo: 1,
                fire_rate: 32.,
                bullet_velocity: speed,
                max_range: 2.,
                ..Default::default()
            },
            "Front1",
        );
        assert!(fire108(&mut sim, &mut round, None));
        assert_eq!(round.cooldown, 1. / 32.);
        let p = &sim.projectiles[0];
        assert_eq!(p.velocity.z, speed);
        assert_eq!(p.remaining_life, if speed == 0.5 { 4. } else { 2. });
    }
    for (name, rate, delay) in [
        ("Light_Machine_Gun", 6., 14),
        ("Heavy_Machine_Gun", 15., 6),
        ("Cannon", 1., 81),
        ("Rocket_Launcher", 2., 41),
        ("IR_Missile_Launcher", 0.5, 160),
        ("Radar_Missile_Launcher", 0.5, 160),
        ("CHIP_Launcher", 0.08, 1001),
        ("HaVIK_Launcher", 0.08, 1001),
        ("MaGMA_Launcher", 0.1, 801),
        ("Mortar", 1.5, 54),
        ("Mine_Dropper", 0.5, 160),
        ("Smoke_Sprayer", 0.25, 320),
    ] {
        let mut sim = wave107_session();
        let mut empty = weapon108(name, 0, rate, 0., "Front1");
        assert!(!fire108(&mut sim, &mut empty, None));
        assert_eq!((empty.ammo, empty.cooldown), (0, 0.));
        let mut gun = weapon108(name, 2, rate, 0., "Front1");
        assert!(fire108(&mut sim, &mut gun, None));
        assert_eq!((gun.ammo, gun.cooldown), (1, 1. / rate));
        for tick in 1..=delay {
            assert_eq!(
                fire108(&mut sim, &mut gun, None),
                tick == delay,
                "{name} {tick}"
            );
        }
        assert!(!fire108(&mut sim, &mut gun, None));
        assert_eq!((gun.ammo, gun.cooldown), (0, 1. / rate));
        assert!(sim.projectiles.iter().all(|p| p.damage == 0.));
        println!("MISSION w115 trigger {name} {delay} {}", gun.cooldown);
    }
}

#[test]
fn wave115_peer_flight() {
    use crate::weapons::WeaponCatalog;
    for (id, speed, range) in [
        ("Cannon", 100., 750.),
        ("Rocket_Launcher", 125., 500.),
        ("IR_Missile_Launcher", 100., 1000.),
        ("Radar_Missile_Launcher", 100., 1200.),
        ("CHIP_Launcher", 60., 150.),
        ("HaVIK_Launcher", 60., 140.),
        ("MaGMA_Launcher", 60., 150.),
        ("Acid_Thrower", 38., 36.),
    ] {
        let mut sim = wave107_session();
        sim.vehicles[0].position.y = 0.;
        sim.vehicles[0].velocity = Vec3::X * 3.;
        let mut slot = WeaponCatalog::lost_feature_slot(id, "Front1")
            .unwrap_or_else(|| weapon108(id, 5, 1., 1000., "Front1"));
        slot.bullet_velocity = speed;
        slot.max_range = range;
        sim.vehicle_weapons[0] = vec![slot.clone()];
        assert!(fire108(&mut sim, &mut slot, None));
        let p = sim.projectiles[0].clone();
        sim.spawn_remote_projectile(
            1,
            p.position,
            p.velocity,
            p.damage,
            p.splash_radius,
            String::new(),
            Some(p.class.slug()),
            None,
        );
        sim.vehicles[0].velocity = Vec3::NEG_X;
        for _ in 0..6 {
            step108(&mut sim);
            let [local, peer] = sim.projectiles.as_slice() else {
                panic!("{id}")
            };
            assert!(peer.cosmetic);
            assert_eq!(peer.remaining_life, local.remaining_life);
            assert_eq!(peer.velocity, local.velocity);
            assert_eq!(peer.position, local.position);
        }
        println!("MISSION w115 peer {id} {:?}", sim.projectiles[1].position);
    }
}

#[test]
fn wave115_karpoon_flight() {
    for name in ["CHIP_Launcher", "HaVIK_Launcher", "MaGMA_Launcher"] {
        let mut sim = wave107_session();
        sim.vehicles[0].position.y = 0.;
        let mut slot = weapon108(name, 5, 0.08, 500., "Front1");
        slot.bullet_velocity = 60.;
        slot.max_range = 0.75;
        sim.vehicles[0].velocity = Vec3::new(5., 1., 3.);
        assert!(fire108(&mut sim, &mut slot, None));
        let p = &sim.projectiles[0];
        let start = p.position;
        assert!(start.y < 1.3);
        assert_eq!(p.velocity, Vec3::new(5., 1., 63.));
        assert_eq!((p.damage, p.remaining_life), (0., FIXED_DT));
        step108(&mut sim);
        let p = &sim.projectiles[0];
        assert_eq!(
            p.position.y,
            start.y + (0.85 - start.y) * (2. * FIXED_DT / 0.15)
        );
        assert_eq!(p.remaining_life, 0.);
        println!("MISSION w115 dart {name} {:?} {:?}", p.position, p.velocity);
        step108(&mut sim);
        assert!(sim.projectiles.is_empty());
        slot.cooldown = 0.;
        sim.vehicles[0].velocity.y = 30.;
        assert!(fire108(&mut sim, &mut slot, None));
        step108(&mut sim);
        assert_eq!(sim.projectiles[0].position.y, start.y + 30. * FIXED_DT);
    }
}

#[test]
fn wave115_same_car_fields() {
    use crate::weapons::guide_missile;
    for name in ["IR_Missile_Launcher", "Radar_Missile_Launcher"] {
        let mut sim = wave107_session();
        let mut gun = weapon108(name, 5, 1., 1000., "Front1");
        assert!(fire108(&mut sim, &mut gun, None));
        let p = &mut sim.projectiles[0];
        let car = &mut sim.vehicles[0];
        p.owner_vehicle_id = 77;
        p.position = car.position - Vec3::Z * 9.;
        car.attach_magma(car.position - Vec3::Z * 2.);
        car.tick_magma(4.);
        car.attach_magma(car.position - Vec3::Z * 1.5);
        car.tick_magma(4.);
        assert_eq!(car.beacons().count(), 2);
        let guide = |p: &mut crate::weapons::Projectile, car: &mut VehicleState| {
            guide_missile(p, FIXED_DT, std::slice::from_mut(car), &[])
        };
        assert!(!guide(p, car));
        assert!(guide(&mut p.clone(), car));
        car.tick_magma(FIXED_DT);
        assert_eq!(car.beacons().count(), 1);
        // The other field on the same host first needs a new lock.
        assert!(!guide(p, car));
        assert!(guide(&mut p.clone(), car));
        car.rotation = Quat::from_xyzw(0., 1., 0., 0.);
        assert!(!guide(p, car));
        assert_eq!(p.target_vehicle_id, Some(1));
        println!(
            "MISSION w115 overlap {name} {:?} {:?}",
            car.beacons().next(),
            p.velocity
        );
        car.tick_magma(4.);
        assert!(!guide(p, car));
        assert_eq!(p.target_vehicle_id, None);
    }
}

#[test]
fn wave115_wet_and_blown_wheels() {
    let (mut world, mut base) = super::wave68::crest(0., 0., 0);
    world.mesh_colliders.clear();
    base.reset_at(Vec3::new(160., 0., 160.), Quat::IDENTITY);
    base.velocity = Vec3::new(8., 0., 24.);
    let mut speeds = vec![];
    for wet in [false, true] {
        world.water_level = if wet { 0.5 } else { 0. };
        let mut reference = base.clone();
        crate::step_vehicle(&mut reference, Default::default(), &world, FIXED_DT);
        assert!(reference.grounded && reference.in_water == wet);
        assert_eq!(reference.wheel_skidding, [!wet; 4]);
        for wheel in 0..4 {
            let mut imported = base.clone();
            imported.wheel_blown[wheel] = true;
            crate::step_vehicle(&mut imported, Default::default(), &world, FIXED_DT);
            assert_eq!(imported.velocity, reference.velocity);
            assert_eq!(imported.angular_velocity, reference.angular_velocity);
            assert_eq!(imported.wheel_travel, reference.wheel_travel);
            assert_eq!(imported.steer_angle, reference.steer_angle);
            assert_eq!(
                imported.contact_sample.friction,
                reference.contact_sample.friction
            );
        }
        speeds.push(reference.velocity.z);
        println!(
            "DAMAGE w115 wheel {wet} {:?} {:?}",
            reference.velocity, reference.wheel_skidding
        );
    }
    assert!(speeds[1] < speeds[0]);
}

#[test]
fn wave119_laser_turret() {
    let mut sim = wave107_session();
    let mut fixed = weapon108("Cutting_Laser", 5, 0.5, 4800., "Top1");
    let mut turret = WeaponSlot::from_wdf(
        &i82_formats::ascii::WeaponDef {
            id: "Turreted_Cutting_Laser".into(),
            max_ammo: 5,
            fire_rate: 0.5,
            damages: 4800.,
            max_range: 500.,
            yaw_rate: Some(2.),
            pitch_rate: Some(2.),
            ..Default::default()
        },
        "Top_Turret",
    );
    let car = &sim.vehicles[0];
    let mut target = wave103_roster().remove(1);
    let pivot = car.position + car.spec.mount_local("Top1", true);
    target.position = pivot + Vec3::new(0., 3., 4.) - target.spec.bbox_center;
    target.velocity = Vec3::X * 50.;
    crate::weapons::step_turret_slew(&mut fixed, car, Some(&target), 0.5);
    crate::weapons::step_turret_slew(&mut turret, car, Some(&target), 0.5);
    assert_eq!(fixed.bore(car), Vec3::Z);
    assert!((turret.turret_pitch - 0.6).abs() < 1e-5);
    assert_eq!(turret.turret_yaw, 0.);
    target.position = pivot + Vec3::new(10., 0., 0.) - target.spec.bbox_center;
    crate::weapons::step_turret_slew(&mut turret, car, Some(&target), FIXED_DT);
    assert_eq!(turret.turret_yaw, 0.025);
    let axis = turret.bore(car);
    assert!(fire108(&mut sim, &mut turret, None));
    let ray = &sim.projectiles[0];
    assert!((ray.velocity - axis * 100.).length() < 1e-5);
    assert_eq!((turret.ammo, turret.recharge_accum), (199, 0.5));
    println!(
        "DAMAGE w119 laser {:08x?} {}",
        ray.velocity.to_array().map(f32::to_bits),
        turret.ammo
    );
    // Fixed mounts scan the roster, even with no selected target.
    let car = &sim.vehicles[0];
    let from = car.position + car.spec.muzzle_local_for_mount("Top1", false) + Vec3::Z * 0.85;
    // The aim point of a car is its origin.
    for (offset, assisted) in [
        (Vec3::Z * 150., true),
        (Vec3::Z * 150.01, false),
        (Vec3::new(7., 0., 50.), false),
        (Vec3::new(3., 0., 50.), true),
        (Vec3::NEG_Z * 20., false),
    ] {
        target.position = from + offset;
        assert!(fire108(&mut sim, &mut fixed, Some(&target)));
        let ray = sim.projectiles.pop().unwrap();
        assert!((ray.velocity.length() - 100.).abs() < 2e-5);
        assert_eq!(ray.velocity.y > 0., assisted);
        if offset.x == 3. {
            let score = 57.7 * 9. / 2500.;
            let expected =
                (offset * (1. - score) + Vec3::Z * (offset.length() * score) + Vec3::Y * 0.6)
                    .normalize();
            assert!(ray.velocity.distance(expected * 100.) < 1e-4);
        }
        println!(
            "DAMAGE w119 fixed {:08x?}",
            ray.velocity.to_array().map(f32::to_bits)
        );
    }
    sim.projectiles.clear();
    sim.vehicle_weapons[0] = vec![fixed];
    target.position = from + Vec3::new(3., 0., 50.);
    target.velocity = Vec3::ZERO;
    sim.vehicles.push(target);
    sim.vehicle_weapons.push(vec![]);
    sim.vehicle_specials.push(vec![]);
    sim.step(
        FIXED_DT,
        &PlayerCommand {
            vehicle: crate::VehicleInput {
                fire: true,
                ..Default::default()
            },
            ..Default::default()
        },
    );
    assert!(sim.active_laser_beams[0].end_point.x > from.x + 1.);
    step108(&mut sim);
    assert_eq!(sim.active_laser_beams.len(), 1);
    step108(&mut sim);
    assert!(sim.active_laser_beams.is_empty());
}

fn wave120_glass(id: u32, center: Vec3) -> crate::world::BreakableProp {
    crate::world::BreakableProp {
        prop_id: id,
        team: 0,
        name: "glass".into(),
        center,
        half_extents: Vec3::new(1., 1., 0.01),
        rotation: Quat::IDENTITY,
        inv_rotation: Quat::IDENTITY,
        bounding_radius_xz: 2.,
        is_window: true,
        weapon_only: false,
        explodes: false,
        hp: 100.,
        max_hp: 100.,
        sound: String::new(),
        broken: false,
        impact_velocity: Vec3::ZERO,
        rammed: false,
    }
}

#[test]
fn wave119_first_contact() {
    let mut sim = wave107_session();
    let mut laser = weapon108("Cutting_Laser", 5, 0.5, 4800., "Front1");
    assert!(fire108(&mut sim, &mut laser, None));
    let from = sim.projectiles[0].position;
    for (id, z) in [(2, 10.2), (1, 10.)] {
        sim.world
            .breakables
            .push(wave120_glass(id, from + Vec3::Z * z));
    }
    sim.step(FIXED_DT, &Default::default());
    assert_eq!(sim.world.breakables[0].hp, 100.);
    assert_eq!(sim.world.breakables[1].hp, 40.);
    let to = sim.active_laser_beams[0].end_point;
    let feet = from - Vec3::Y * 0.95;
    let targets = [
        (None, feet + Vec3::Z * 8.),
        (Some(7), feet + Vec3::Z * 4.),
        (Some(8), feet + Vec3::Z * 6.),
    ];
    for order in [targets, [targets[2], targets[1], targets[0]]] {
        let (point, id) = crate::weapons::beam_pedestrian(from, to, order.into_iter()).unwrap();
        assert_eq!(id, Some(7));
        assert!((point.z - from.z - 3.7).abs() < 1e-4);
    }
    // Behind the glass, and half a metre to the side.
    for miss in [Vec3::Z * 12., Vec3::new(0.5, 0., 4.)] {
        let target = [(None, feet + miss)];
        assert!(crate::weapons::beam_pedestrian(from, to, target.into_iter()).is_none());
    }
    // A shot can come from above.
    let down = crate::weapons::body_entry(feet + Vec3::Y * 5., Vec3::NEG_Y, 9., feet).unwrap();
    assert!((down - 3.25).abs() < 1e-4, "{down}");
    let chest = feet + Vec3::Y * 0.95;
    assert!(crate::weapons::body_entry(chest, Vec3::NEG_Y, 0., feet).is_some());
    println!(
        "DAMAGE w119 contact {:08x} {}",
        to.z.to_bits(),
        sim.world.breakables[1].hp
    );
}

#[test]
fn wave119_uplink_cue() {
    let mut sim = wave107_session();
    let target = wave103_roster().remove(1);
    let mut slot = weapon108("Turreted_LARS_Uplink", 5, 0.15, 70000., "Top1");
    assert!(fire108(&mut sim, &mut slot, Some(&target)));
    for elapsed in [0.5, 0.5 + FIXED_DT] {
        sim.events.clear();
        slot.cooldown = 1. / slot.fire_rate - elapsed;
        let before = slot.cooldown;
        assert!(!sim.emitters.fire(
            &mut slot,
            &sim.vehicles[0],
            Some(&target),
            false,
            &sim.world,
            &mut sim.next_id,
            &mut sim.projectiles,
            &mut sim.hazards,
            &mut sim.events
        ));
        assert_eq!(slot.cooldown, before);
        assert_eq!(
            sim.events
                .iter()
                .any(|e| matches!(e, SimEvent::WeaponEmptyClick { .. })),
            elapsed > 0.5
        );
        assert_eq!(sim.projectiles.len(), 1);
        println!(
            "MISSION w119 uplink {:08x} {}",
            before.to_bits(),
            sim.events.len()
        );
    }
}

#[test]
fn wave119_strip_priority() {
    let mut sim = wave107_session();
    sim.vehicles[0].position.y = 0.1;
    sim.vehicles[0].occupied = true;
    let mut fire = weapon108("Fire_Dropper", 8, 0.25, 3000., "Dropper1");
    let mut oil = weapon108("Oil_Dropper", 14, 0.25, 0., "Dropper1");
    assert!(fire108(&mut sim, &mut fire, None));
    let first = sim.hazards[0].id;
    let p = sim.hazards[0].position;
    sim.vehicles[0].occupied = false;
    sim.vehicles[0].position.z += 3.;
    assert!(fire108(&mut sim, &mut fire, None));
    assert_eq!(sim.hazards[2].fire_strip, Some(first));
    assert_eq!(sim.hazards[2].source_driver.as_deref(), Some("USER"));
    sim.hazards[0].remaining_life = 9.;
    sim.vehicles[0].position.z -= 3.;
    assert!(fire108(&mut sim, &mut fire, None));
    assert_eq!(sim.hazards[3].source_driver.as_deref(), Some("USER"));
    assert_eq!(sim.hazards[3].remaining_life, 15.);
    assert_eq!(sim.hazards[3].fire_strip, Some(sim.hazards[3].id));
    sim.hazards[3].owner_vehicle_id = 9;
    sim.hazards[3].source_driver = Some("Red".into());
    assert!(fire108(&mut sim, &mut oil, None));
    sim.vehicles[0].position = p;
    sim.vehicles[0].spec.shields.fire_shield = true;
    step108(&mut sim);
    assert_eq!(sim.vehicles[0].threats.oil_slick_timer, 4.5);
    assert_eq!(sim.vehicles[0].threats.fire_timer, 0.);
    sim.vehicles[0].spec.shields.fire_shield = false;
    step108(&mut sim);
    assert_eq!(sim.vehicles[0].threats.fire_owner, Some(9));
    assert_eq!(sim.vehicles[0].threats.fire_timer, 7.);
    assert_eq!(sim.hazards.len(), 7);
    assert!(crate::weapons::fire_contact(&sim.hazards, p + Vec3::X * 1.5).is_none());
    println!(
        "DAMAGE w119 strip {} {:?} {}",
        sim.hazards.len(),
        sim.vehicles[0].threats.fire_owner,
        oil.ammo
    );
}

#[test]
fn wave120_flame_trigger_and_slew() {
    let mut sim = wave107_session();
    let mut fixed = weapon108("Flame_Thrower", 12, 1000., 1200., "Front1");
    let mut turret = WeaponSlot::from_wdf(
        &i82_formats::ascii::WeaponDef {
            id: "Turreted_Flame_Thrower".into(),
            max_ammo: 12,
            fire_rate: 1000.,
            bullet_velocity: 12.,
            max_range: 10.,
            damages: 1200.,
            yaw_rate: Some(2.),
            pitch_rate: Some(2.),
            ..Default::default()
        },
        "Top_Turret",
    );
    let mut target = wave103_roster().remove(1);
    target.position += Vec3::new(8., 8., 8.);
    sim.vehicles[0].engine_running = true;
    for slot in [&mut fixed, &mut turret] {
        let car = &sim.vehicles[0];
        crate::weapons::step_turret_slew(slot, car, Some(&target), FIXED_DT);
        let turn = if slot.turreted { 0.025 } else { 0. };
        assert_eq!((slot.turret_yaw, slot.turret_pitch), (turn, turn));
        assert_eq!(slot.ammo, 480);
        for tick in 1..=960 {
            sim.events.clear();
            assert_eq!(fire108(&mut sim, slot, None), tick < 960);
            if tick == 960 {
                assert!(sim.events.is_empty());
            }
            sim.projectiles.clear();
        }
        assert_eq!((slot.ammo, slot.recharge_accum), (0, 0.));
        assert!(!fire108(&mut sim, slot, None));
        assert!(matches!(
            sim.events.as_slice(),
            [SimEvent::WeaponEmptyClick { vehicle_id: 1 }]
        ));
        slot.step_cooldown(FIXED_DT);
        slot.finish_trigger(FIXED_DT);
        assert_eq!((slot.ammo, slot.recharge_accum), (0, 0.));
        println!(
            "DAMAGE w120 fuel {} {} {}",
            slot.turreted, slot.turret_pitch, slot.ammo
        );
    }
    sim.events.clear();
    sim.vehicles[0].engine_running = false;
    assert!(!fire108(&mut sim, &mut fixed, None));
    assert!(sim.events.is_empty());
}

#[test]
fn wave120_flame_first_actor() {
    let mut sim = wave107_session();
    let mut slot = weapon108("Flame_Thrower", 12, 1000., 1200., "Front1");
    assert!(fire108(&mut sim, &mut slot, None));
    let ray = &mut sim.projectiles[0];
    let origin = ray.position;
    // Isolate the clip callback from the evolving particle reach.
    ray.velocity = Vec3::Z * 8.;
    for (id, z) in [(1, 5.), (2, 5.2)] {
        sim.world
            .breakables
            .push(wave120_glass(id, origin + Vec3::Z * z));
    }
    sim.step(FIXED_DT, &Default::default());
    let panes = &sim.world.breakables;
    assert_eq!((panes[0].hp, panes[1].hp), (85., 100.));
    println!("DAMAGE w120 flame {} {}", panes[0].hp, panes[1].hp);

    // A pane at the origin leaves no earlier point for a walker to win.
    assert!(fire108(&mut sim, &mut slot, None));
    let ray = &mut sim.projectiles[0];
    ray.velocity = Vec3::Z * 8.;
    sim.world.breakables.push(wave120_glass(3, ray.position));
    sim.remote_pedestrians.push(crate::RemotePedestrian {
        peer_id: 7,
        name: "walker".into(),
        team: 2,
        position: ray.position - Vec3::Y * 0.95,
        velocity: Vec3::ZERO,
        yaw: 0.,
        grounded: true,
        anim: 0,
        model: None,
    });
    let events = sim.step(FIXED_DT, &Default::default());
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, SimEvent::VehicleHit { target_id: 7, .. }))
    );
    assert_eq!(sim.world.breakables[2].hp, 85.);
}

#[test]
fn wave120_mortar_cap_and_blast() {
    let mut sim = wave107_session();
    let mut slot = weapon108("Mortar", 25, 1.5, 7000., "Top1");
    assert!(fire108(&mut sim, &mut slot, None));
    let shell = sim.projectiles[0].clone();
    assert_eq!((shell.remaining_life, shell.splash_radius), (15., 17.5));
    assert_eq!((slot.ammo, slot.cooldown), (24, 1. / 1.5));
    for gravity in [0., 19.6] {
        sim.world.gravity = gravity;
        let shot = &mut sim.projectiles[0];
        shot.velocity = Vec3::new(1200., 0., 900.);
        let end = shot.position + shot.velocity * FIXED_DT;
        step108(&mut sim);
        let shot = &sim.projectiles[0];
        assert_eq!(shot.position, end);
        let limit = if gravity == 0. { 1500. } else { 1000. };
        assert!((shot.velocity.length() - limit).abs() < 0.001);
        assert!((shot.velocity.y + gravity * FIXED_DT * limit / 1500.).abs() < 1e-5);
        println!(
            "MISSION w120 mortar {gravity} {:08x?}",
            shot.velocity.to_array().map(f32::to_bits)
        );
    }
    // First live segment hits a car. Its neighbor at half radius takes
    // 75%, while the direct victim receives no second radial hit.
    let mut shot = shell;
    shot.position = Vec3::new(100., 20., 100.);
    shot.velocity = Vec3::Z * 25.;
    sim.vehicles = wave103_roster();
    let impact = shot.position + Vec3::Z * 0.125;
    for (car, offset) in sim.vehicles.iter_mut().zip([
        Vec3::X * 25.,
        Vec3::new(0., -0.9, 2.65),
        Vec3::X * 8.75,
        Vec3::X * 17.5,
    ]) {
        car.position = impact + offset;
    }
    sim.projectiles[0] = shot;
    step108(&mut sim);
    assert!(sim.projectiles.is_empty());
    let losses = sim
        .vehicles
        .iter()
        .map(|v| v.spec.max_armor - v.armor)
        .collect::<Vec<_>>();
    assert_eq!(losses, [0., 7000., 5250., 0.]);
    println!("DAMAGE w120 blast {losses:?}");
}

#[test]
fn wave120_cutter_occlusion() {
    let mut sim = wave107_session();
    sim.player_control = ControlMode::OnFoot;
    let car = &mut sim.vehicles[0];
    let base = car.position;
    car.spec.has_carbide_cutters = true;
    car.spec
        .weapon_hardpoints
        .push(("bumpl".into(), Vec3::new(0., 0.6, 2.5)));
    car.contact_damage_bonus = 10400.;
    sim.pedestrian.position = base + Vec3::Z * 3.1;
    let mut victim = wave103_roster().remove(1);
    victim.position.z += 5.5;
    let armor = victim.armor;
    sim.vehicles.push(victim);
    sim.world
        .breakables
        .push(wave120_glass(1, base + Vec3::new(0., 0.8, 2.4)));
    assert!(sim.resolve_vehicle_collisions(FIXED_DT).is_empty());
    assert!(sim.world.breakables[0].broken);
    assert_eq!(sim.resolve_vehicle_collisions(FIXED_DT), [0]);
    assert_eq!(sim.vehicles[1].armor, armor);
    sim.pedestrian.position.z += 0.6;
    for tick in 1..=2 {
        assert!(sim.resolve_vehicle_collisions(FIXED_DT).is_empty());
        assert_eq!(armor - sim.vehicles[1].armor, 130. * tick as f32);
    }
    println!("DAMAGE w120 blade {}", armor - sim.vehicles[1].armor);
}

#[test]
fn wave120_rollover_and_ram() {
    let mut sim = parked_session();
    let car = &mut sim.vehicles[0];
    car.rotation = Quat::from_xyzw(0.5, 0.5, 0.5, 0.5);
    assert_eq!(car.up().y, 0.);
    for speed in [1., 1.001, 5.] {
        car.velocity = Vec3::Y * speed;
        assert_eq!(MissionRuntime::flipped(car), speed <= 1.);
    }
    car.rotation = Quat::IDENTITY;
    car.velocity = Vec3::ZERO;
    assert!(!MissionRuntime::flipped(car));
    for speed in [5., 5.001] {
        car.velocity = Vec3::Y * speed;
        assert_eq!(
            sim.pedestrian.entry_door(car, &sim.world).is_some(),
            speed <= 5.
        );
    }

    car.rotation = Quat::from_xyzw(0., 0., 1., 0.);
    car.velocity = Vec3::ZERO;
    for (side, sign) in [(1., -1.), (-1., 1.)] {
        let mut pushed = car.clone();
        let ped = &mut sim.pedestrian;
        ped.position = car.position - Vec3::X * (side * 2.);
        ped.yaw = side * std::f32::consts::FRAC_PI_2;
        let (_, door_sign) = ped.entry_door(car, &sim.world).unwrap();
        assert_eq!(door_sign, sign);
        PedestrianState::push_from_door(&mut pushed, door_sign);
        assert_eq!(pushed.velocity, Vec3::new(-2. * sign, 4.5, 0.));
        assert_eq!(pushed.angular_velocity.z, 3. * sign);
    }

    let mut car = wave103_roster().remove(1);
    car.velocity.z = 16.;
    car.angular_velocity.y = 2.;
    car.spec.cg_local.y = 0.25;
    let mut ped = PedestrianState {
        position: car.position + Vec3::new(0.5, -0.1, 3.),
        ..Default::default()
    };
    let inverse_mass = 1. / car.spec.mass_kg + 0.01;
    let inertia = car.spec.inertia_col;
    let impulse = 1.6 * 15. / (inverse_mass + 0.25 / inertia.x + 0.25 / inertia.y);
    let speed = impulse * inverse_mass;
    let damage = (5. * speed * (speed - 20.)).round_ties_even();
    assert_eq!(ped.car_impact(&mut car), Some((damage, false)));
    // 0x10095bc0 replaces the walker's share of the impulse by a throw at what the car keeps.
    assert!(car.velocity.z < 15.);
    assert!((ped.velocity.z - (1.3 * car.velocity.z + 2.)).abs() < 1e-4);
    assert!(ped.velocity.y > 2. && ped.fall_origin.unwrap() > 1000.);
    assert_eq!(car.angular_velocity.x, 0.);
    assert!(car.angular_velocity.y > 2.);
    println!("DAMAGE w120 ram {damage} {:08x}", ped.velocity.z.to_bits());
}

#[test]
fn wave121_trout_contacts_and_scan() {
    use crate::modes::{GameMode, ModeRuntime};
    use crate::world::TroutZone;
    let mut world = parked_session().world;
    let mut cars = wave103_roster();
    let home = cars[0].hull_center();
    let away = home + Vec3::X * 50.;
    world.trout_zones = [(1, home), (2, away)]
        .map(|(team, position)| TroutZone {
            team,
            position,
            radius: 1.,
        })
        .into();
    for car in &mut cars {
        car.position += Vec3::Z * 20.;
    }
    let mut mode = ModeRuntime::new(GameMode::CaptureTheTrout, &world, &cars);
    let mut events = vec![];
    let center = cars[0].spec.bbox_center;
    let edge = 1. + cars[0].spec.half_width;
    cars[0].position = away - center + Vec3::Y * 4.;
    mode.step(1., &world, &mut cars, &mut events);
    cars[0].position = away - center + Vec3::X * (edge + 0.01);
    mode.step(1., &world, &mut cars, &mut events);
    assert!(mode.trouts[1].at_home);
    cars[0].position -= Vec3::X * 0.02;
    mode.step(1., &world, &mut cars, &mut events);
    assert_eq!(mode.trouts[1].carrier_vehicle_id, Some(1));
    cars[0].position = home - center;
    cars[1].position = home - center;
    mode.step(1., &world, &mut cars, &mut events);
    assert_eq!(mode.trouts[0].carrier_vehicle_id, Some(2));
    assert_eq!(mode.scores[0].catches, 0);
    mode.record_kill(2, Some(1), &cars, None, &mut events);
    cars[1].destroyed = true;
    assert_eq!(mode.trouts[0].dropped_timer, 1.);
    assert_eq!(
        mode.trouts[0].position,
        cars[1].position + (cars[1].spec.pov_local + Vec3::Y)
    );
    mode.step(0.5, &world, &mut cars, &mut events);
    assert!(!mode.trouts[0].at_home);
    assert_eq!((mode.scores[0].saves, mode.scores[0].catches), (1, 0));
    mode.step(0.5, &world, &mut cars, &mut events);
    assert_eq!((mode.scores[0].saves, mode.scores[0].catches), (1, 1));
    assert_eq!(mode.team_scores[1], 1);
    assert!(!mode.trouts[1].at_home && mode.trouts[1].carrier_vehicle_id.is_none());
    cars[0].position = away - center;
    mode.step(4., &world, &mut cars, &mut events);
    assert_eq!(mode.trouts[1].carrier_vehicle_id, None);
    mode.step(1., &world, &mut cars, &mut events);
    assert_eq!(mode.trouts[1].carrier_vehicle_id, Some(1));
    cars[0].occupied = false;
    mode.step(1., &world, &mut cars, &mut events);
    assert_eq!(mode.trouts[1].carrier_vehicle_id, None);
    assert_eq!(mode.trouts[1].dropped_timer, 4.);
    assert_eq!(mode.trouts[1].position, cars[0].objective_position());
    println!("MISSION w121 trout {:?} {:?}", mode.team_scores, events);
}

#[test]
fn wave121_potato_chain_and_killer() {
    use crate::modes::{GameMode, ModeRuntime};
    let world = parked_session().world;
    let mut cars = wave103_roster();
    let mut mode = ModeRuntime::new(GameMode::HotPotato, &world, &cars);
    let mut events = vec![];
    mode.step(1., &world, &mut cars, &mut events);
    for (a, b) in [(1, 2), (2, 3), (3, 1), (2, 3)] {
        mode.handle_vehicle_collision(a, b, &cars, &mut events);
    }
    let hp = mode.potato.as_ref().unwrap();
    assert_eq!((hp.carrier_vehicle_id, hp.timer), (Some(3), 59.));
    assert_eq!(hp.giveback_timers.len(), 2);
    assert_eq!(hp.position, cars[2].objective_position());
    assert_eq!(hp.recipient(&cars[2], &cars).unwrap().id, 4);
    mode.record_kill(3, Some(1), &cars, None, &mut events);
    let hp = mode.potato.as_ref().unwrap();
    assert_eq!((hp.carrier_vehicle_id, hp.timer), (Some(1), 59.));
    assert_eq!(hp.giveback_timers.len(), 1);
    assert_eq!(mode.scores[0].carries, 2);
    assert_eq!((mode.scores[2].losses, mode.scores[2].deaths), (0, 0));
    mode.step(4.99, &world, &mut cars, &mut events);
    mode.handle_vehicle_collision(1, 2, &cars, &mut events);
    assert_eq!(mode.potato.as_ref().unwrap().carrier_vehicle_id, Some(1));
    mode.step(0.02, &world, &mut cars, &mut events);
    mode.handle_vehicle_collision(1, 2, &cars, &mut events);
    assert_eq!(mode.potato.as_ref().unwrap().carrier_vehicle_id, Some(2));
    println!("MISSION w121 chain {:?}", events);
}

#[test]
fn wave121_potato_expiry_and_reassignment() {
    use crate::modes::{GameMode, ModeRuntime};
    let world = parked_session().world;
    let mut cars = wave103_roster();
    let mut mode = ModeRuntime::new(GameMode::HotPotato, &world, &cars);
    let mut events = vec![];
    let hp = mode.potato.as_mut().unwrap();
    hp.timer = FIXED_DT;
    hp.max_timer = 45.;
    cars[0].mission_invincible = true;
    cars[1].occupied = false;
    cars[2].destroyed = true;
    let armor = cars[0].armor;
    mode.step(FIXED_DT, &world, &mut cars, &mut events);
    assert!(cars[0].destroyed && !cars[3].destroyed);
    assert_eq!(cars[0].armor, armor);
    assert_eq!((mode.scores[0].losses, mode.scores[0].deaths), (1, 0));
    assert_eq!(
        mode.scores.iter().map(|s| s.wins).collect::<Vec<_>>(),
        [0, 0, 0, 1]
    );
    mode.step(5., &world, &mut cars, &mut events);
    assert_eq!(mode.potato.as_ref().unwrap().carrier_vehicle_id, None);
    cars[2].destroyed = false;
    cars.reverse();
    mode.step(5., &world, &mut cars, &mut events);
    let hp = mode.potato.as_ref().unwrap();
    assert_eq!(
        (hp.carrier_vehicle_id, hp.timer, hp.spin_rate),
        (Some(3), 45., std::f32::consts::TAU / 5.)
    );
    assert_eq!(mode.scores[2].carries, 1);
    mode.remove_objective_holder(3, None);
    assert_eq!(mode.potato.as_ref().unwrap().carrier_vehicle_id, None);
    mode.step(5., &world, &mut cars, &mut events);
    assert_eq!(mode.potato.as_ref().unwrap().carrier_vehicle_id, Some(4));
    println!("MISSION w121 expiry {:?}", events);
}

#[test]
fn wave121_scalar_armor_and_components() {
    let mut car = wave103_roster().remove(0);
    car.armor = 50.;
    car.internal = 10000.;
    car.spec.max_internal = 10000.;
    assert!(!car.apply_damage(50., 0));
    assert_eq!((car.armor, car.internal), (0., 10000.));
    let mut split = car.clone();
    car.armor = 10.;
    assert!(!car.apply_damage(1510., 1));
    for seed in 0..6 {
        assert!(!split.apply_damage(250., seed));
    }
    // First three rolls miss. 6941 hits engine (1961), 23118 misses,
    // then 4599 hits brakes (23972). Next roll is 25648.
    for v in [&mut car, &mut split] {
        let d = v.internal_damage;
        assert_eq!((v.armor, v.internal), (0., 8500.));
        assert_eq!(
            (d.engine, d.transmission, d.suspension, d.brakes),
            (0.25, 0., 0., 0.25)
        );
        assert_eq!(v.wheel_blown, [false; 4]);
        assert_eq!(v.handgun_roll(), 25648. / 32767.);
        println!("DAMAGE w121 components {} {} {:?}", v.armor, v.internal, d);
    }
    let mut d = crate::vehicle::InternalDamage::default();
    d.degrade_bucket(4);
    assert_eq!(d.transmission, 0.25);
    d.transmission = 1.;
    d.suspension = 1.;
    d.brakes = 1.;
    d.degrade_bucket(4);
    assert_eq!(d.engine, 0.);
    assert!(car.apply_damage(8500., 42));
    assert!(car.destroyed);
    println!(
        "DAMAGE w121 wreck {} {:?}",
        car.internal, car.internal_damage
    );
}

#[test]
fn wave122_ordered_race() {
    use crate::modes::{GameMode, ModeRuntime};
    let mut sim = wave107_session();
    let world = &mut sim.world;
    let cars = &mut sim.vehicles;
    let start = cars[0].position;
    world.race_checkpoints = (0..4)
        .map(|i| start + Vec3::Z * (100. * i as f32))
        .collect();
    world.race_finish = Some(start + Vec3::X * 3.);
    let mut mode = ModeRuntime::new(GameMode::Race, world, cars);
    mode.condition_limit = 1;
    let mut events = vec![];
    let mut visit = |p, expected| {
        cars[0].position = p;
        mode.step(0.25, world, cars, &mut events);
        assert_eq!(mode.scores[0].next_checkpoint, expected);
        assert_eq!(mode.match_over, mode.scores[0].laps == 1);
    };
    visit(world.race_checkpoints[2], 0);
    visit(start + Vec3::Y * 30., 0);
    visit(start + Vec3::X * 29.99, 1);
    visit(world.race_finish.unwrap(), 1);
    for i in 1..4 {
        visit(world.race_checkpoints[i], i + 1);
    }
    visit(world.race_finish.unwrap() + Vec3::Y * 10., 4);
    visit(world.race_finish.unwrap() + Vec3::Y * 9.99, 0);
    assert!(mode.match_over);
    assert_eq!(mode.scores[0].score, (2 << 22) - 225);
    println!("MISSION w122 race {} {events:?}", mode.scores[0].score);
}

#[test]
fn wave122_team_race() {
    use crate::modes::GameMode;
    let mut sim = wave107_session();
    sim.vehicles = wave103_roster();
    sim.set_game_mode(GameMode::Race);
    sim.set_team_count(2);
    assert_eq!(sim.mode_runtime.team_count, 2);
    for (timed, values, expected) in [
        (false, [3, 2, 3, 2], "Blue team has won! (Blue leads)"),
        (false, [3, 4, 0, 0], "Red team has won! (Red leads)"),
        (false, [3, 2, 1, 4], "DRAW"),
        (true, [3, 2, 1, 4], "Red team has won! (Rose leads)"),
        (true, [3, 2, 3, 4], "Red team has won! (Rose leads)"),
    ] {
        let mut mode = sim.mode_runtime.clone();
        mode.condition_limit = 3;
        if timed {
            mode.time_limit_sec = FIXED_DT;
        }
        for (row, value) in mode.scores.iter_mut().zip(values) {
            row.score = value << 22;
        }
        mode.step(2. * FIXED_DT, &sim.world, &mut sim.vehicles, &mut vec![]);
        assert!(
            mode.match_over && mode.status_banner.contains(expected),
            "{}",
            mode.status_banner
        );
        println!(
            "MISSION w122 team {timed} {values:?} {}",
            mode.status_banner
        );
    }
}

#[test]
fn wave122_foot_trout() {
    use crate::modes::{GameMode, ModeRuntime};
    use crate::world::TroutZone;
    let mut sim = wave107_session();
    let home = Vec3::new(150., 2.5, 100.);
    let enemy = home + Vec3::Z * 50.;
    sim.world.trout_zones = [(1, home), (2, enemy)]
        .map(|(team, position)| TroutZone {
            team,
            position,
            radius: 1.,
        })
        .into();
    sim.upsert_remote_vehicle(
        2,
        "Red".into(),
        2,
        String::new(),
        home + Vec3::X * 100.,
        Quat::IDENTITY,
        Vec3::ZERO,
        false,
    );
    sim.mode_runtime = ModeRuntime::new(GameMode::CaptureTheTrout, &sim.world, &sim.vehicles);
    sim.vehicles[0].position = enemy - sim.vehicles[0].spec.bbox_center;
    sim.mode_runtime
        .step(FIXED_DT, &sim.world, &mut sim.vehicles, &mut sim.events);
    assert_eq!(sim.mode_runtime.trouts[1].carrier_vehicle_id, Some(1));
    assert!(sim.force_exit_to_pedestrian());
    assert_eq!(
        sim.mode_runtime.trouts[1].position,
        sim.pedestrian.position + Vec3::Y * 3.55
    );
    sim.pedestrian.position = home.with_y(0.);
    sim.step(FIXED_DT, &Default::default());
    assert_eq!(sim.mode_runtime.team_scores[1], 1);
    assert_eq!(sim.mode_runtime.scores[0].catches, 1);
    // Restore the enemy flag, then take it on foot away from the shell.
    sim.mode_runtime.trouts[1].at_home = true;
    sim.vehicles[0].position += Vec3::X * 50.;
    sim.step(FIXED_DT, &Default::default());
    assert_eq!(sim.mode_runtime.trouts[1].carrier_vehicle_id, None);
    sim.pedestrian.position = enemy.with_y(0.);
    sim.step(FIXED_DT, &Default::default());
    assert_eq!(sim.mode_runtime.trouts[1].carrier_vehicle_id, Some(1));
    let mount = sim.pedestrian.position + Vec3::Y * 3.55;
    sim.events.clear();
    sim.apply_remote_damage(2, 100000., None);
    let red = &sim.mode_runtime.scores[1];
    assert_eq!((red.kills, red.saves), (1, 0));
    assert!(
        matches!(&sim.events[..], [SimEvent::PedestrianShot {..}, SimEvent::VehicleDestroyed {..}, SimEvent::FeedMessage(drop), SimEvent::FeedMessage(kill), ..] if drop.contains("dropped") && kill.contains("Red"))
    );
    let flag = &sim.mode_runtime.trouts[1];
    assert_eq!(
        (flag.carrier_vehicle_id, flag.at_home, flag.position),
        (None, false, mount)
    );
    assert!(flag.dropped_timer > 0.);
    println!(
        "DAMAGE w122 trout {:?} {:?} {}",
        sim.mode_runtime.team_scores,
        flag.position,
        flag.dropped_timer.to_bits()
    );
}

#[test]
fn wave122_foot_potato() {
    use crate::modes::{GameMode, ModeRuntime};
    let mut sim = wave107_session();
    sim.vehicles[0].position.y = 0.;
    let p = Vec3::new(150., 0., 100.);
    sim.upsert_remote_vehicle(
        2,
        "Red".into(),
        2,
        String::new(),
        p,
        Quat::IDENTITY,
        Vec3::ZERO,
        false,
    );
    sim.mode_runtime = ModeRuntime::new(GameMode::HotPotato, &sim.world, &sim.vehicles);
    sim.mode_runtime.potato.as_mut().unwrap().timer = 8.;
    assert!(sim.force_exit_to_pedestrian());
    let holder = |s: &crate::SimSession| s.mode_runtime.potato.as_ref().unwrap().carrier_vehicle_id;
    sim.step(FIXED_DT, &Default::default());
    assert_eq!(holder(&sim), Some(1));
    assert_eq!(sim.mode_runtime.scores[0].carries, 1);
    sim.pedestrian.position = p;
    sim.step(FIXED_DT, &Default::default());
    assert_eq!(holder(&sim), Some(2));
    sim.step(FIXED_DT, &Default::default());
    assert_eq!(holder(&sim), Some(2));
    sim.mode_runtime
        .potato
        .as_mut()
        .unwrap()
        .giveback_timers
        .clear();
    sim.step(FIXED_DT, &Default::default());
    assert_eq!(holder(&sim), Some(1));
    assert_eq!(sim.mode_runtime.scores[0].carries, 2);
    let fuse = sim.mode_runtime.potato.as_ref().unwrap().timer;
    assert!(fuse < 8. && fuse > 7.);
    let mut killed = sim.clone();
    killed.apply_remote_damage(2, 100000., None);
    assert_eq!(holder(&killed), Some(2));
    assert_eq!(killed.mode_runtime.potato.as_ref().unwrap().timer, fuse);
    sim.mode_runtime.potato.as_mut().unwrap().timer = FIXED_DT;
    let events = sim.step(FIXED_DT, &Default::default());
    assert_eq!(holder(&sim), None);
    assert_eq!(
        (
            sim.mode_runtime.scores[0].losses,
            sim.mode_runtime.scores[1].wins
        ),
        (1, 1)
    );
    assert!(matches!(sim.player_control, ControlMode::InVehicle(1)));
    assert!(events.iter().any(|e| matches!(e, SimEvent::VehicleDestroyed {target_id: 1, position, ..} if position.distance(p)<1.)));
    println!(
        "MISSION w122 potato {} {:?} {:?}",
        fuse.to_bits(),
        holder(&killed),
        sim.player_control
    );
}

#[test]
fn wave122_potato_boarding() {
    use crate::modes::{GameMode, ModeRuntime};
    let mut sim = wave107_session();
    sim.vehicles[0].position.y = 0.;
    let p = sim.vehicles[0].position;
    let shell = p + Vec3::X * 60.;
    sim.upsert_remote_peer_state(
        2,
        "Red".into(),
        2,
        String::new(),
        None,
        shell,
        Quat::IDENTITY,
        Vec3::ZERO,
        false,
        true,
        shell,
        0.,
        Vec3::ZERO,
        true,
    );
    sim.mode_runtime = ModeRuntime::new(GameMode::HotPotato, &sim.world, &sim.vehicles);
    // The remote peer is already on foot. The next scan counts both
    // pedestrians even though neither shell has a driver.
    assert!(sim.force_exit_to_pedestrian());
    let feet = sim.objective_pedestrians(false);
    sim.mode_runtime.step_with_pedestrians(
        6.,
        &sim.world,
        &mut sim.vehicles,
        &feet,
        sim.simtext.as_ref(),
        &mut sim.events,
    );
    let car = &sim.vehicles[0];
    let door = car.position + car.rotation * car.spec.ped_door_local;
    let facing = car.position - door;
    sim.pedestrian.position = door;
    sim.pedestrian.yaw = facing.x.atan2(facing.z);
    let fuse = sim.mode_runtime.potato.as_ref().unwrap().timer;
    sim.step(
        FIXED_DT,
        &PlayerCommand {
            toggle_exit_enter: true,
            ..Default::default()
        },
    );
    assert_eq!(sim.player_control, ControlMode::InVehicle(1));
    let potato = sim.mode_runtime.potato.as_ref().unwrap();
    assert_eq!(potato.carrier_vehicle_id, Some(1));
    assert_eq!(potato.timer, fuse - FIXED_DT);
    assert_eq!(sim.mode_runtime.scores[0].carries, 1);
    assert!(sim.force_exit_to_pedestrian());
    sim.remote_pedestrians[0].position = sim.pedestrian.position;
    sim.step(FIXED_DT, &Default::default());
    let potato = sim.mode_runtime.potato.as_ref().unwrap();
    assert_eq!(potato.carrier_vehicle_id, Some(2));
    assert_eq!(
        potato.position,
        sim.remote_pedestrians[0].position + Vec3::Y * 3.55
    );
    assert_eq!(sim.mode_runtime.scores[1].carries, 1);
    println!(
        "MISSION w122 boarding {:?} {}",
        potato.position,
        potato.timer.to_bits()
    );
}

#[test]
fn wave122_wreck_requests() {
    use crate::world::SpawnPoint;
    for automatic in [false, true] {
        let mut sim = wave107_session();
        sim.set_local_peer_id(Some(42));
        let spawn = Vec3::new(150., 0., 170.);
        sim.world.spawn_points = vec![SpawnPoint {
            position: spawn,
            rotation: Quat::IDENTITY,
            team: 0,
        }];
        sim.vehicles[0].destroy();
        sim.mp_auto_respawn = automatic;
        let mut cmd = PlayerCommand::default();
        if !automatic {
            let mut waiting = sim.clone();
            for _ in 0..400 {
                waiting.step(FIXED_DT, &cmd);
            }
            assert!(waiting.vehicles[0].destroyed && waiting.vehicles[0].regen.is_none());
            cmd.vehicle.fire = true;
        }
        for tick in 0..=123 {
            let events = sim.step(FIXED_DT, &cmd);
            cmd.vehicle.fire = false;
            assert!(
                !events
                    .iter()
                    .any(|e| matches!(e, SimEvent::RegenCar { .. }))
            );
            let v = &sim.vehicles[0];
            assert_eq!(v.destroyed, tick < 123);
            assert_eq!(v.regen_glow_fraction(), 0.);
            if tick < 123 {
                assert_eq!(v.regen.as_ref().unwrap().sends, 1 + tick / 41);
            }
        }
        assert_eq!(sim.vehicles[0].position.with_y(0.), spawn);
        println!(
            "MISSION w122 respawn {automatic} {:?}",
            sim.vehicles[0].position
        );
    }
}

#[test]
fn wave122_laser_and_flame() {
    use crate::vehicle::VehicleInput;
    let mut sim = wave107_session();
    let mut enemy = wave103_roster().remove(1);
    let car = &sim.vehicles[0];
    sim.vehicle_weapons[0] = vec![weapon108("Cutting_Laser", 5, 0.5, 4800., "Front1")];
    let origin = sim.vehicle_weapons[0][0].muzzle(car, Vec3::Z, &sim.world);
    let mut shoot = |s: &mut crate::SimSession, pos| {
        enemy.position = pos;
        s.vehicle_weapons[0][0].step_cooldown(FIXED_DT);
        s.effects_rng = 1;
        s.fire_bot_weapons(0, &enemy, VehicleInput::default(), false);
    };
    let aim = origin - Vec3::Y * 0.6;
    let mut rejected = sim.clone();
    let mut aligned = wave103_roster().remove(1);
    aligned.position = aim + Vec3::Z * 100.;
    rejected.effects_rng = 0x1555_0000;
    rejected.fire_bot_weapons(0, &aligned, VehicleInput::default(), false);
    assert_eq!(rejected.effects_rng, 0x7ffe);
    assert!(rejected.projectiles.is_empty());
    for delta in [-Vec3::Z, Vec3::Z * 150.01, Vec3::X * 2.76 + Vec3::Z * 100.] {
        shoot(&mut sim, aim + delta);
        assert!(sim.projectiles.is_empty());
    }
    shoot(&mut sim, aim + Vec3::Z * 150.);
    let burst = sim.vehicles[0].bot_weapon_bursts[0];
    assert_eq!(burst.to_bits(), 0x3f00_0393);
    shoot(&mut sim, aim - Vec3::Z * 20.);
    assert_eq!(sim.projectiles.len(), 2);
    assert_eq!(sim.effects_rng, 1);
    // An empty laser stays held, dark and uncharged until the burst is over.
    let slot = &mut sim.vehicle_weapons[0][0];
    (slot.ammo, slot.recharge_accum) = (0, 0.);
    for _ in 0..12 {
        shoot(&mut sim, aim + Vec3::Z * 100.);
        sim.vehicle_weapons[0][0].finish_trigger(FIXED_DT);
        let slot = &sim.vehicle_weapons[0][0];
        assert!(slot.ammo == 0 && slot.recharge_accum <= 0.);
        assert_eq!(sim.projectiles.len(), 2);
    }
    let mut sim = wave107_session();
    sim.vehicle_weapons[0] = vec![weapon108("Flame_Thrower", 12, 1000., 1200., "Front1")];
    let car = &sim.vehicles[0];
    let tip = car.position + car.spec.muzzle_local_for_mount("Front1", false) + Vec3::Z * 14.85
        - Vec3::Y * 0.3;
    enemy.position = tip + Vec3::Z * 10.;
    for speed in [0., 4., 5.] {
        enemy.velocity = -Vec3::Z * speed;
        sim.fire_bot_weapons(0, &enemy, Default::default(), false);
        assert!(sim.projectiles.is_empty());
        assert_eq!(
            sim.vehicles[0].bot_weapon_bursts[0],
            if speed == 5. { 0.9 } else { 0. }
        );
    }
    sim.fire_bot_weapons(0, &enemy, Default::default(), false);
    assert_eq!(sim.projectiles.len(), 1);
    println!(
        "MISSION w122 streams {:08x} {:?}",
        burst.to_bits(),
        sim.vehicles[0].bot_weapon_bursts
    );
}

#[test]
fn wave122_missile_lock() {
    for name in ["IR_Missile", "Radar_Missile"] {
        let mut sim = wave107_session();
        let mut enemy = wave103_roster().remove(1);
        let mut slot = weapon108(name, 10, 0.5, 7500., "Front1");
        slot.bullet_velocity = 100.;
        let class = slot.class;
        sim.vehicle_weapons[0] = vec![slot];
        sim.vehicles[0].bot_seeker = Some(class);
        enemy.position.z += 160.;
        sim.fire_bot_weapons(0, &enemy, Default::default(), false);
        assert!(sim.projectiles.is_empty());
        sim.fire_bot_weapons(0, &enemy, Default::default(), true);
        assert_eq!(sim.projectiles.len(), 1);
        assert_eq!(sim.projectiles[0].target_vehicle_id, Some(2));
        println!("MISSION w122 {class:?} {}", sim.vehicle_weapons[0][0].ammo);
    }
}

pub(super) fn script123() -> crate::SimSession {
    let mut sim = parked_session();
    sim.vehicles = wave103_roster();
    sim.player_control = ControlMode::InVehicle(1);
    let rt = sim.mission_runtime.as_mut().unwrap();
    rt.script.objects = ["Blue", "Red", "Sky", "Rose", "USER"]
        .map(String::from)
        .into();
    rt.bind_vehicles(&mut sim.vehicles, "Blue");
    rt.globals.push(-1);
    rt.threads.push(VmThread {
        pc: 0,
        bp: 0,
        stack: vec![],
        cond: true,
        args: vec![],
        finished: false,
    });
    sim
}

pub(super) fn builtin123(
    sim: &mut crate::SimSession,
    name: &str,
    args: &[StackCell],
) -> (bool, i32) {
    let rt = sim.mission_runtime.as_mut().unwrap();
    let mut view = MissionWorldView {
        vehicles: &mut sim.vehicles,
        world: &sim.world,
        pedestrian: &mut sim.pedestrian,
        control: &mut sim.player_control,
        sim_time: 0.,
        difficulty: sim.ai_skill,
        any_keypress: false,
        potato: sim.mode_runtime.potato.as_ref(),
        recent_attacks: &[],
    };
    rt.script.commands = vec![name.into()];
    rt.exec_builtin(0, 0, args, &mut view, &mut vec![]);
    (rt.threads[0].cond, rt.globals[0])
}

#[test]
fn wave123_dispatch() {
    use StackCell::{GlobalRef, Int};
    let mut sim = script123();
    sim.vehicles[0].engine_running = false;
    for cond in [false, true] {
        sim.mission_runtime.as_mut().unwrap().threads[0].cond = cond;
        for name in [
            "isWithinEnemy",
            "controlAll",
            "controlDone",
            "driveControl",
            "isGroovesFault",
            "startCar",
            "toggleAvoid",
            "playScene",
            "playMovie",
            "setSkill",
        ] {
            assert_eq!(
                builtin123(&mut sim, name, &[Int(0), GlobalRef(0)]),
                (cond, -1)
            );
        }
    }
    assert!(!sim.vehicles[0].engine_running);
    let kind = |s: &mut crate::SimSession, actor| {
        builtin123(s, "whichVehicle", &[Int(actor), GlobalRef(0)]).1
    };
    assert_eq!(kind(&mut sim, 4), 1);
    sim.player_control = ControlMode::OnFoot;
    assert_eq!(kind(&mut sim, 4), 0);
    sim.vehicles[1].spec.locomotion = crate::ChassisLocomotion::TurretBunker;
    assert_eq!(kind(&mut sim, 1), 4);
    sim.vehicles[1].spec.locomotion = crate::ChassisLocomotion::HoverAircraft;
    assert_eq!(kind(&mut sim, 1), 5);
    sim.mission_runtime.as_mut().unwrap().globals[0] = i32::MAX;
    assert_eq!(builtin123(&mut sim, "inc", &[GlobalRef(0)]).1, i32::MIN);
    assert_eq!(builtin123(&mut sim, "dec", &[GlobalRef(0)]).1, i32::MAX);
    println!("MISSION w123 dispatch {:?}", kind(&mut sim, 4));
}

#[test]
fn wave123_trip_controls() {
    use StackCell::Int;
    let mut sim = script123();
    let rt = sim.mission_runtime.as_mut().unwrap();
    rt.script.strings = vec!["".into(), "voice.WAV".into(), "invalid".into()];
    rt.notifications.push("first".into());
    builtin123(&mut sim, "camSetFOV", &[Int(4500)]);
    builtin123(&mut sim, "setAgg", &[Int(1), Int(3)]);
    builtin123(&mut sim, "setAnimation", &[Int(1), Int(2), Int(7)]);
    builtin123(&mut sim, "setNotify", &[Int(1)]);
    builtin123(&mut sim, "musicPlay", &[Int(1)]);
    builtin123(&mut sim, "musicPause", &[]);
    builtin123(&mut sim, "musicPlay", &[Int(2)]);
    let rt = sim.mission_runtime.as_ref().unwrap();
    assert_eq!(rt.actor_aggression("red"), Some(2));
    let p = &rt.presentation;
    assert_eq!(p.animations[&1], (2, 7));
    assert_eq!(p.camera_fov_degrees, Some(45.));
    assert_eq!(p.notification, Some(1));
    assert_eq!((p.music_track, p.music_paused), (Some(1), true));
    println!("MISSION w123 controls {p:?}");
    builtin123(&mut sim, "setNotify", &[Int(2)]);
    builtin123(&mut sim, "musicResume", &[]);
    let p = &sim.mission_runtime.as_ref().unwrap().presentation;
    assert!(!p.music_paused && p.notification.is_none());
    builtin123(&mut sim, "musicStop", &[]);
    assert_eq!(
        sim.mission_runtime
            .as_ref()
            .unwrap()
            .presentation
            .music_track,
        None
    );
}

#[test]
fn wave123_volumes() {
    use StackCell::Int;
    let mut sim = script123();
    let origin = sim.vehicles[0].position;
    sim.mission_runtime
        .as_mut()
        .unwrap()
        .script
        .paths
        .push(i82_formats::slc::SlcPath {
            name: "gate".into(),
            points: vec![origin.to_array()],
        });
    let args = [Int(0), Int(1), Int(5)];
    for (delta, sphere, square) in [
        (Vec3::new(3., 4., 0.), false, true),
        (Vec3::new(3., 3., 0.), true, true),
        (Vec3::new(4., 20., 4.), false, true),
        (Vec3::new(-5., 0., 0.), false, false),
        (Vec3::new(0., 0., 5.), false, false),
    ] {
        sim.vehicles[1].position = origin + delta;
        for name in ["isWithin", "isWithinNav"] {
            assert_eq!(builtin123(&mut sim, name, &args).0, sphere);
        }
        assert_eq!(builtin123(&mut sim, "isWithinSqNav", &args).0, square);
    }
    let car = &mut sim.vehicles[1];
    car.spec.max_internal = 100.;
    car.spec.max_armor = 100.;
    car.internal = 100.;
    car.armor = 0.;
    for (threshold, expected) in [(50, false), (51, true)] {
        assert_eq!(
            builtin123(&mut sim, "hpLesser", &[Int(1), Int(1), Int(threshold)]).0,
            expected
        );
    }
    println!(
        "MISSION w123 volumes {:?}",
        sim.vehicles[1].position.to_array()
    );
}

#[test]
fn wave123_arena_commands() {
    use crate::modes::{GameMode, ModeRuntime};
    use StackCell::{GlobalRef, Int};
    let mut sim = script123();
    let args = [Int(0), GlobalRef(0)];
    assert!(!builtin123(&mut sim, "isNearestRegen", &[]).0);
    assert_eq!(builtin123(&mut sim, "nearestRegen", &args).1, -1);
    let rt = sim.mission_runtime.as_mut().unwrap();
    let origin = sim.vehicles[0].position;
    rt.script.paths = [Vec3::Y * 10., Vec3::X * 4., Vec3::Z * 4.]
        .into_iter()
        .enumerate()
        .map(|(i, offset)| i82_formats::slc::SlcPath {
            name: format!("regen{}", i + 1),
            points: vec![(origin + offset).to_array()],
        })
        .collect();
    sim.mission_runtime
        .as_mut()
        .unwrap()
        .refresh_regen_slots(&sim.world);
    assert!(builtin123(&mut sim, "isNearestRegen", &[]).0);
    assert_eq!(builtin123(&mut sim, "nearestRegen", &args).1, 1);
    sim.mode_runtime = ModeRuntime::new(GameMode::HotPotato, &sim.world, &sim.vehicles);
    sim.mode_runtime.potato.as_mut().unwrap().carrier_vehicle_id = None;
    assert!(!builtin123(&mut sim, "isPotato", &[]).0);
    assert_eq!(builtin123(&mut sim, "whoHasPotato", &args[1..]).1, -1);
    let potato = sim.mode_runtime.potato.as_mut().unwrap();
    potato.carrier_vehicle_id = Some(1);
    potato.giveback_timers.insert(2, 1.);
    sim.vehicles[3].position.x += 12.;
    assert!(builtin123(&mut sim, "isPotato", &[]).0);
    assert_eq!(builtin123(&mut sim, "whoHasPotato", &args[1..]).1, 0);
    assert_eq!(builtin123(&mut sim, "nearestPotatoTarget", &args).1, 3);
    sim.vehicles[3].occupied = false;
    assert_eq!(builtin123(&mut sim, "nearestPotatoTarget", &args).1, -1);
    sim.vehicles[0].destroyed = true;
    assert!(!builtin123(&mut sim, "isPotato", &[]).0);
    builtin123(&mut sim, "respawn", &args[..1]);
    let request = sim.vehicles[0].regen.as_mut().unwrap();
    assert!(request.from_wreck);
    request.age = 1.;
    builtin123(&mut sim, "respawn", &args[..1]);
    assert_eq!(sim.vehicles[0].regen.as_ref().unwrap().age, 1.);
    println!("MISSION w123 arena {:?}", sim.vehicles[0].regen);
}

#[test]
fn wave123_drop_lock() {
    for name in ["IR_Missile", "Radar_Missile"] {
        let mut sim = wave107_session();
        let mut target = wave103_roster().remove(1);
        let start = sim.vehicles[0].position;
        target.position = start + Vec3::Z * 100.;
        sim.vehicles.push(target);
        sim.target_lock.targeted_vehicle_id = Some(2);
        sim.vehicle_weapons[0] = vec![weapon108(name, 4, 1., 7500., "Front1")];
        for _ in 0..159 {
            sim.update_target_lock(FIXED_DT);
        }
        assert!(!sim.target_lock.locked);
        sim.update_target_lock(FIXED_DT);
        assert!(sim.target_lock.locked);
        sim.vehicle_weapons[0][0].ammo = 0;
        sim.update_target_lock(FIXED_DT);
        assert_eq!(
            (
                sim.target_lock.targeted_vehicle_id,
                sim.target_lock.lock_progress
            ),
            (Some(2), 0.)
        );
        sim.vehicle_weapons[0][0].ammo = 1;
        sim.update_target_lock(2.);
        assert!(sim.target_lock.locked);
        sim.vehicles[1].position = start + Vec3::X * 100.;
        sim.update_target_lock(FIXED_DT);
        assert!(!sim.target_lock.locked && sim.target_lock.targeted_vehicle_id == Some(2));
        sim.vehicles[1].position = start + Vec3::Z * 300.;
        sim.update_target_lock(FIXED_DT);
        assert_eq!(sim.target_lock.targeted_vehicle_id, None);
        sim.events.clear();
        assert!(!sim.find_target_for_view());
        assert!(matches!(
            sim.events[..],
            [crate::SimEvent::TargetKey { found: false }]
        ));
        sim.vehicles[1].position.z -= 1.;
        assert!(sim.ensure_enemy_target());
        sim.update_target_lock(2.);
        assert!(sim.target_lock.locked);
        sim.vehicles[1].destroyed = true;
        sim.update_target_lock(FIXED_DT);
        assert_eq!(sim.target_lock.targeted_vehicle_id, None);
        println!("DAMAGE w123 {name} {:?}", sim.target_lock);
    }
}

#[test]
fn wave123_return_to_rest() {
    let car = wave103_roster().remove(0);
    let mut turret = weapon108("Turreted_Cutting_Laser", 5, 0.5, 4800., "Top1");
    turret.turreted = true;
    turret.yaw_rate = 2.;
    turret.pitch_rate = 1.;
    turret.turret_yaw = 0.01;
    crate::weapons::step_turret_slew(&mut turret, &car, None, 0.1);
    assert_eq!(turret.turret_yaw, 0.01);
    turret.turret_yaw = 2.;
    turret.turret_pitch = 0.3;
    let mut invalid = car.clone();
    invalid.destroyed = true;
    crate::weapons::step_turret_slew(&mut turret, &car, Some(&invalid), 0.1);
    assert_eq!((turret.turret_yaw, turret.turret_pitch), (2., 0.3));
    crate::weapons::step_turret_slew(&mut turret, &car, None, 0.1);
    assert_eq!((turret.turret_yaw, turret.turret_pitch), (1.8, 0.4));
    turret.turret_yaw = 0.;
    turret.turret_pitch = 0.5;
    crate::weapons::step_turret_slew(&mut turret, &car, None, 1.);
    assert!((turret.turret_pitch - (0.5 - 0.5_f32.sin())).abs() < 1e-6);
    println!("DAMAGE w123 rest {:08x}", turret.turret_pitch.to_bits());
}

#[test]
fn wave123_steering() {
    use crate::vehicle::{VehicleInput, step_vehicle};
    let sim = wave107_session();
    for (speed, scale) in [(0., 1.), (-20., 0.566), (20., 0.566), (60., 0.1)] {
        let mut car = sim.vehicles[0].clone();
        car.rotation = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        car.velocity = Vec3::new(40., 0., speed);
        let input = VehicleInput {
            steer: 1.,
            steer_is_analog: true,
            ..Default::default()
        };
        step_vehicle(&mut car, input, &sim.world, FIXED_DT);
        assert!((car.steer_angle - std::f32::consts::FRAC_PI_4 * scale).abs() < 1e-6);
        println!(
            "MISSION w123 steer {speed} {:08x}",
            car.steer_angle.to_bits()
        );
    }
    let mut car = sim.vehicles[0].clone();
    car.engine_running = false;
    step_vehicle(
        &mut car,
        VehicleInput {
            steer: -1.,
            ..Default::default()
        },
        &sim.world,
        FIXED_DT,
    );
    assert_eq!(car.steer_axis, -0.3);
    assert!((car.steer_angle + std::f32::consts::FRAC_PI_4 * 0.09 * 0.2).abs() < 1e-6);
    step_vehicle(&mut car, Default::default(), &sim.world, FIXED_DT);
    assert_eq!(car.steer_axis, -0.25);
    car.occupied = false;
    step_vehicle(&mut car, Default::default(), &sim.world, FIXED_DT);
    assert_eq!(car.steer_axis, 0.);
}

#[test]
fn wave123_regen_slots() {
    use i82_formats::ascii::{MsaLevel, ObjectPlacement};
    let mut sim = script123();
    let rt = sim.mission_runtime.as_mut().unwrap();
    rt.script.paths = REGEN_NAMES
        .into_iter()
        .map(|name| i82_formats::slc::SlcPath {
            name: name.into(),
            points: vec![[1.; 3]; 2],
        })
        .collect();
    let msa = MsaLevel {
        objects: vec![ObjectPlacement {
            transform: glam::Mat3::IDENTITY.to_cols_array_2d(),
            position: [100., 10., 100.],
            file: "aagyrpt2.stf".into(),
            driver: None,
            driver_id: None,
            name: "tube".into(),
            team: 0,
            extra_fields: vec![],
        }],
        ..Default::default()
    };
    rt.bind_regen_paths(&msa, &sim.world);
    assert_eq!(rt.regen_paths().count(), 1);
    let points = &rt.script.paths[0].points;
    assert_eq!(points.len(), 5);
    assert_eq!(points[0], [100., 10., 62.]);
    assert_eq!(points[4], [100., 10., 110.]);
    println!("MISSION w123 tube {points:?}");
}

#[test]
fn wave124_countermeasure_references() {
    use crate::{WeaponClass, weapons::guide_missile};
    for flare in [false, true] {
        let mut sim = wave107_session();
        let origin = Vec3::new(100., 100., 100.);
        let mut shot = Projectile::handgun(1, 2, origin, Vec3::Z);
        shot.class = if flare {
            WeaponClass::IrMissile
        } else {
            WeaponClass::RadarMissile
        };
        shot.velocity = Vec3::Z;
        shot.remaining_life = 5.;
        let guide = |sim: &mut crate::SimSession, p: &mut Projectile| {
            guide_missile(p, 0., &mut sim.vehicles, &sim.decoys)
        };
        sim.spawn_remote_decoy(1, !flare, origin + Vec3::Z, Vec3::ZERO);
        sim.spawn_remote_decoy(1, flare, origin + Vec3::Z * 151., Vec3::ZERO);
        sim.vehicles[0].position = origin + Vec3::Z * 195.;
        shot.target_vehicle_id = Some(1);
        assert!(!guide(&mut sim, &mut shot));
        assert_eq!(shot.target_vehicle_id, Some(1));
        sim.decoys[1].position = origin + Vec3::Z * 150.;
        sim.vehicles[0].position.z += 0.01;
        assert!(!guide(&mut sim, &mut shot));
        assert_eq!(shot.target_vehicle_id, Some(1));
        sim.vehicles[0].position.z -= 0.01;
        assert!(!guide(&mut sim, &mut shot));
        let id = sim.decoys[1].id;
        assert_eq!(
            (shot.target_vehicle_id, shot.flight.decoy),
            (None, Some(id))
        );
        sim.decoys.remove(0);
        sim.decoys[0].position = origin + Vec3::X * 160.;
        assert!(!guide(&mut sim, &mut shot));
        assert_eq!(shot.flight.decoy, Some(id));
        sim.decoys[0].position = origin + Vec3::Z * 8.;
        assert!(!guide(&mut sim, &mut shot));
        sim.decoys[0].position.z -= 0.01;
        assert!(guide(&mut sim, &mut shot));
        sim.decoys.clear();
        assert!(!guide(&mut sim, &mut shot));
        assert_eq!((shot.target_vehicle_id, shot.flight.decoy), (None, None));
        // Untargeted missiles bypass the proximity branch for one scan.
        sim.spawn_remote_decoy(1, flare, origin - Vec3::Z * 2., Vec3::ZERO);
        assert!(!guide(&mut sim, &mut shot));
        assert_eq!(shot.flight.decoy, None);
        sim.decoys[0].position = origin - Vec3::Z * 4.;
        assert!(!guide(&mut sim, &mut shot));
        assert_eq!(shot.flight.decoy, Some(sim.decoys[0].id));
        assert!(guide(&mut sim, &mut shot));
        // The second eligible callback can replace a nearer reference.
        sim.decoys[0].position = origin + Vec3::Z * 10.;
        sim.spawn_remote_decoy(1, flare, origin + Vec3::X * 15. + Vec3::Z * 20., Vec3::ZERO);
        let last = sim.decoys[1].id;
        shot.flight.decoy = None;
        let mut other = shot.clone();
        other.id = 2;
        other.target_vehicle_id = Some(1);
        sim.vehicles[0].position = origin + Vec3::Z * 10.;
        sim.projectiles = vec![shot, other];
        sim.step(FIXED_DT, &Default::default());
        assert_eq!(sim.projectiles.len(), 2);
        for p in &sim.projectiles {
            assert_eq!((p.flight.decoy, p.target_vehicle_id), (Some(last), None));
            assert!(p.velocity.x > 0.);
            println!(
                "DAMAGE w124 redirect {flare} {} {last} {:08x?}",
                p.id,
                p.velocity.to_array().map(f32::to_bits)
            );
        }
        sim.decoys.clear();
        sim.step(FIXED_DT, &Default::default());
        assert_eq!(sim.projectiles.len(), 2);
        assert!(
            sim.projectiles
                .iter()
                .all(|p| p.flight.decoy.is_none() && p.target_vehicle_id.is_none())
        );
    }
}

#[test]
fn wave124_tracking_actors() {
    use crate::{
        TrackingTarget::{Driver, TroutBase},
        modes::{GameMode, TroutState},
    };
    let mut sim = wave107_session();
    sim.vehicles = wave103_roster();
    let pos = sim.vehicles[0].position;
    let far = pos + Vec3::Z * 300.;
    let near = far - Vec3::Z + Vec3::Y * 400.;
    sim.vehicles[1].position = far;
    sim.vehicle_weapons
        .push(vec![weapon108("IR_Missile", 4, 1., 7500., "Front")]);
    assert_eq!(sim.tracking_target_position(1, Driver(1)), None);
    assert_eq!(sim.tracking_target_position(1, Driver(2)), None);
    sim.vehicles[0].engine_running = false;
    assert_eq!(sim.tracking_target_position(2, Driver(1)), Some(pos));
    let slot = &sim.vehicle_weapons[1][0];
    sim.vehicles[1].rotation = Quat::from_rotation_y(std::f32::consts::PI);
    assert!(sim.bot_can_lock(1, slot, &sim.vehicles[0]));
    sim.vehicles[0].destroyed = true;
    assert_eq!(sim.tracking_target_position(2, Driver(1)), None);
    sim.vehicles[0].destroyed = false;
    sim.vehicle_weapons[1].clear();
    assert_eq!(sim.tracking_target_position(2, Driver(1)), None);
    sim.vehicles[0].engine_running = true;
    sim.mode_runtime.mode = GameMode::HotPotato;
    sim.vehicles[1].occupied = false;
    sim.remote_pedestrians
        .push(crate::pedestrian::RemotePedestrian {
            peer_id: 2,
            name: "Red".into(),
            team: 2,
            position: near,
            velocity: Vec3::ZERO,
            yaw: 0.,
            grounded: true,
            anim: 0,
            model: None,
        });
    assert_eq!(sim.tracking_target_position(1, Driver(2)), None);
    sim.local_peer_id = Some(101);
    assert_eq!(sim.tracking_target_position(1, Driver(2)), Some(near));
    sim.remote_pedestrians[0].position = far;
    assert_eq!(sim.tracking_target_position(1, Driver(2)), None);
    sim.remote_pedestrians[0].position = near;
    sim.mode_runtime.trouts.push(TroutState {
        team: 2,
        home_pos: near,
        position: far,
        carrier_vehicle_id: Some(3),
        at_home: false,
        dropped_timer: 0.,
    });
    assert_eq!(sim.tracking_target_position(1, TroutBase(2)), None);
    sim.mode_runtime.mode = GameMode::CaptureTheTrout;
    assert_eq!(sim.tracking_target_position(1, Driver(2)), None);
    let base = sim.tracking_target_position(1, TroutBase(2));
    assert_eq!(base, Some(near));
    sim.mode_runtime.trouts[0].home_pos = far;
    assert_eq!(sim.tracking_target_position(1, TroutBase(2)), None);
    println!(
        "MISSION w124 base {:08x?}",
        base.unwrap().to_array().map(f32::to_bits)
    );
}

#[test]
fn wave124_skid_and_wheel_torque() {
    use crate::vehicle::{saturate_longitudinal, skid_yaw, step_vehicle};
    assert_eq!(skid_yaw(8.1, -1., 0., 1., 1.), None);
    assert_eq!(skid_yaw(13.4, -1., 0., 1., 1.), Some(std::f32::consts::PI));
    assert_eq!(skid_yaw(13.4, 0., 0.004, 1., 0.), Some(0.));
    assert_eq!(skid_yaw(13.4, 0., 0.006, 1., 0.), Some(0.006));
    assert_eq!(skid_yaw(13.4, 0., 1., 1., 0.), None);
    assert_eq!(skid_yaw(13.4, 0., 1., 0.1, 0.5), None);
    assert_eq!(skid_yaw(13.4, 0., 1., 1., -0.01), Some(0.));
    assert_eq!(skid_yaw(13.4, 0., 1., 1., 0.951), Some(0.));
    let yaw = skid_yaw(10.75, 1., 0., 1., 0.95).unwrap();
    assert!((yaw - 0.95 * (1. - std::f32::consts::PI) * 0.5).abs() < 1e-6);
    let mut latch = false;
    assert_eq!(
        saturate_longitudinal(1., 100., 50., 0.8, &mut latch, true),
        (0., true)
    );
    assert_eq!(
        saturate_longitudinal(-100., 100., 50., 1., &mut latch, true),
        (-50., true)
    );
    let mut sim = wave107_session();
    let mut car = sim.vehicles.remove(0);
    car.position.y = 0.;
    car.velocity = Vec3::X * 18.;
    let mut scripted = car.clone();
    scripted.script_controlled = true;
    let mut rolling = scripted.clone();
    rolling.velocity = Vec3::Z * 8.;
    let mut yawing = rolling.clone();
    rolling.angular_velocity = Vec3::Z;
    step_vehicle(&mut rolling, Default::default(), &sim.world, FIXED_DT);
    // Slip turns about the vehicle origin at road level, so roll alone gives none.
    assert!(rolling.velocity.x.abs() < 0.001, "{:?}", rolling.velocity);
    yawing.angular_velocity = Vec3::Y;
    step_vehicle(&mut yawing, Default::default(), &sim.world, FIXED_DT);
    let spin = yawing.angular_velocity;
    assert!(spin.y < 0.99, "{spin}");
    step_vehicle(&mut car, Default::default(), &sim.world, FIXED_DT);
    step_vehicle(&mut scripted, Default::default(), &sim.world, FIXED_DT);
    assert!(car.angular_velocity.z.abs() > scripted.angular_velocity.z.abs());
    assert_eq!(car.wheel_skidding, [true; 4]);
    let (mut wet, _) = super::wave68::crest(0., 0., 0);
    wet.mesh_colliders.clear();
    wet.water_level = 2.;
    car.position = Vec3::new(160., 0., 160.);
    step_vehicle(&mut car, Default::default(), &wet, FIXED_DT);
    assert!(car.in_water && !car.skidding);
    println!(
        "MISSION w124 skid {:08x} {:08x} {:08x?}",
        yaw.to_bits(),
        rolling.velocity.x.to_bits(),
        scripted.angular_velocity.to_array().map(f32::to_bits)
    );
}

#[test]
fn wave124_tactic_rows() {
    use crate::ai::{Tactic::*, attack_tactic};
    let cars = wave103_roster();
    for (profile, seed, expected) in [
        (0, 13, Ram),
        (0, 10, Flee),
        (1, 1, MinMax),
        (2, 1, Gunner),
        (3, 1, Flee),
        (4, 2, Gunner),
        (4, 4, Flee),
        (0, 1, Brave),
    ] {
        let mut bot = cars[1].clone();
        let mut rng = seed;
        let tactic = attack_tactic(&bot, &cars[0], profile, 1., &mut rng).unwrap();
        assert_eq!(tactic.kind, expected);
        bot.bot_tactic = Some(tactic);
        let saved = rng;
        attack_tactic(&bot, &cars[0], profile, 1.5, &mut rng).unwrap();
        assert_eq!(saved, rng);
        let next = attack_tactic(&bot, &cars[0], profile, 30., &mut rng).unwrap();
        assert_ne!(saved, rng);
        println!(
            "MISSION w124 row {profile} {seed} {expected:?} {:?} {rng}",
            next.kind
        );
    }
    let mut bot = cars[1].clone();
    bot.bot_nav_triangle = Some(0);
    assert_eq!(
        attack_tactic(&bot, &cars[0], 0, 1., &mut 1).unwrap().kind,
        Mesh
    );
    assert!(attack_tactic(&bot, &cars[0], 5, 1., &mut 1).is_none());
}

#[test]
fn wave124_objective_rows() {
    use StackCell::Int;
    let mut sim = script123();
    let rt = sim.mission_runtime.as_mut().unwrap();
    rt.load_objective_rows(
        r#"Objective_Data {
        Objective: "one" "failed one"
        Objective: "" "failed two"
        Objective: "three"
    }
    Notify_Data { Objective: "alert" }"#,
    );
    builtin123(&mut sim, "reveal", &[Int(3)]);
    builtin123(&mut sim, "setNotify", &[Int(1)]);
    let rt = sim.mission_runtime.as_ref().unwrap();
    assert_eq!(rt.notification_text(), Some("alert"));
    assert_eq!(rt.active_objective_text().as_deref(), Some("three"));
    builtin123(&mut sim, "setNotify", &[Int(3)]);
    let rt = sim.mission_runtime.as_ref().unwrap();
    assert_eq!(rt.notification_text(), None);
    println!(
        "MISSION w124 rows {:?} {:?}",
        rt.active_objectives, rt.failure_text
    );
}

#[test]
fn wave125_attack_orders() {
    use crate::ai::{Tactic::*, attack_order, attack_tactic};
    use StackCell::Int;
    let mut sim = script123();
    builtin123(&mut sim, "attack", &[Int(1), Int(0), Int(2)]);
    assert!(
        matches!(sim.mission_runtime.as_ref().unwrap().drive_order("Red"),
        Some((ActorOrder::Attack(t),Some(Route::Ram))) if t=="Blue")
    );
    builtin123(&mut sim, "attack", &[Int(1), Int(0), Int(1)]);
    assert!(matches!(
        sim.mission_runtime.as_ref().unwrap().drive_order("Red"),
        Some((ActorOrder::Attack(_), None))
    ));
    let mut bot = sim.vehicles[1].clone();
    let enemy = &sim.vehicles[0];
    let mut rng = 1;
    let forced = attack_order(&bot, enemy, None, true, 1., &mut rng).unwrap();
    assert_eq!((forced.kind, forced.until, rng), (Ram, f32::INFINITY, 1));
    bot.bot_tactic = Some(forced);
    let normal = attack_order(&bot, enemy, None, false, 2., &mut rng).unwrap();
    // Profile 4. The discarded draw is 41 % 13 = 2 (MinMax), the
    // selected draw is 18467 % 13 = 7 (Gunner), then the duration.
    assert_eq!((normal.kind, normal.until, rng), (Gunner, 24., 415139642));
    bot.bot_tactic = Some(normal);
    let same = attack_order(&bot, enemy, Some(4), false, 24., &mut rng).unwrap();
    assert_eq!((same.kind, rng), (Gunner, 415139642));
    let flee = attack_tactic(&bot, enemy, 0, 1., &mut 10).unwrap();
    assert_eq!((flee.kind, flee.until), (Flee, 11.));
    println!(
        "MISSION w125 orders {:?} {rng} {} {}",
        normal.kind, normal.until, flee.until
    );
}

#[test]
fn wave125_driving() {
    use crate::ai::{Tactic::*, attack_tactic, plan_drive};
    let mut cars = wave103_roster();
    let mut enemy = cars.remove(0);
    let mut bot = cars.remove(0);
    let world = parked_session().world;
    let origin = bot.position;
    bot.velocity = Vec3::Z * 10.;
    for (profile, mut seed, kind) in [
        (0, 13, Ram),
        (0, 1, Brave),
        (2, 1, Gunner),
        (0, 10, Flee),
        (1, 1, MinMax),
        (0, 1, Mesh),
    ] {
        bot.bot_tactic = None;
        bot.bot_nav_triangle = (kind == Mesh).then_some(0);
        let mut tactic = attack_tactic(&bot, &enemy, profile, 1., &mut seed).unwrap();
        assert_eq!(tactic.kind, kind);
        bot.bot_tactic = Some(tactic);
        let mut samples = Vec::new();
        for distance in [8., 9., 23., 24., 25., 60., 61., 200.] {
            enemy.position = origin + Vec3::Z * distance;
            let (_, speed) = tactic.drive(&bot, &enemy);
            let input = plan_drive(
                &bot,
                (Some(enemy.position), true),
                Some(&enemy),
                &[],
                &world,
                crate::AiSkill::Medium,
                Some(FIXED_DT),
            );
            if distance == 8. {
                match kind {
                    Ram | Mesh => assert_eq!(input.throttle, 0.9999),
                    Brave | Gunner => assert_eq!((speed, input.brake), (3., 0.9999)),
                    Flee => assert_ne!(input.steer, 0.),
                    MinMax => assert!(speed < 1000.),
                }
            }
            if kind == MinMax {
                assert_eq!(speed == 1000., (25.0..=60.).contains(&distance));
            }
            samples.push((speed.to_bits(), input.steer.to_bits()));
        }
        println!("MISSION w125 drive {kind:?} {samples:x?}");
        if kind == Ram {
            enemy.position = origin + Vec3::Z * 25.;
            enemy.velocity = Vec3::X * 10.;
            let (point, _) = tactic.drive(&bot, &enemy);
            assert!((point.x - origin.x - 13.4).abs() < 0.001);
            enemy.angular_velocity = Vec3::Y * 0.05;
            let (arc, _) = tactic.drive(&bot, &enemy);
            assert!(arc.z > point.z && arc.x < origin.x);
            println!(
                "MISSION w125 lead {:08x?}",
                arc.to_array().map(f32::to_bits)
            );
            enemy.angular_velocity = Vec3::ZERO;
            enemy.velocity = Vec3::ZERO;
        }
        if matches!(kind, MinMax | Mesh) {
            let radius = if kind == Mesh { 18. } else { 15. };
            enemy.position = origin + Vec3::Z * radius;
            tactic.advance(&bot, &enemy);
            assert!(tactic.drive(&bot, &enemy).0.z > origin.z);
            enemy.position.z -= 0.01;
            tactic.advance(&bot, &enemy);
            enemy.position.z = origin.z + 70.;
            tactic.advance(&bot, &enemy);
            assert!(tactic.drive(&bot, &enemy).0.z < origin.z);
            enemy.position.z += 0.01;
            tactic.advance(&bot, &enemy);
            assert!(tactic.drive(&bot, &enemy).0.z > origin.z);
        }
    }
}

#[test]
fn wave125_field_order() {
    use crate::{
        WeaponClass,
        weapons::{FlightState, guide_missile},
    };
    for flare in [true, false] {
        for magnet_first in [true, false] {
            let mut sim = wave107_session();
            let origin = Vec3::splat(100.);
            let mut p = Projectile::handgun(1, 1, origin, Vec3::Z);
            p.class = if flare {
                WeaponClass::IrMissile
            } else {
                WeaponClass::RadarMissile
            };
            p.velocity = Vec3::Z;
            p.flight =
                FlightState::launch(p.class, origin, Vec3::Z, Vec3::X, p.velocity, &sim.world);
            let guide = |sim: &mut crate::SimSession, p: &mut Projectile| {
                guide_missile(p, FIXED_DT, &mut sim.vehicles, &sim.decoys)
            };
            let magnet = origin - Vec3::Z * 300.;
            sim.vehicles[0].position = magnet;
            if magnet_first {
                sim.vehicles[0].attach_magma(magnet);
            }
            sim.spawn_remote_decoy(1, flare, origin + Vec3::X * 150., Vec3::ZERO);
            if !magnet_first {
                sim.vehicles[0].attach_magma(magnet);
            }
            assert!(!guide(&mut sim, &mut p));
            assert_eq!(p.flight.decoy.is_some(), magnet_first);
            assert_eq!(p.target_vehicle_id, (!magnet_first).then_some(1));
            assert_eq!(p.velocity.y > 0., magnet_first);
            println!(
                "DAMAGE w125 fields {flare} {magnet_first} {:?} {:08x?}",
                p.target_vehicle_id,
                p.velocity.to_array().map(f32::to_bits)
            );
            // The magnet has no rear-cone or owner exclusion. Move it
            // outside scan range, then test the retained target.
            sim.vehicles[0].position.z -= 0.01;
            sim.decoys[0].position.x += 0.01;
            assert!(!guide(&mut sim, &mut p));
            assert_eq!(p.flight.decoy.is_some(), magnet_first);
            sim.decoys.clear();
            sim.vehicles[0].position = origin + Vec3::Z * 30.;
            assert!(!guide(&mut sim, &mut p));
            assert_eq!(p.target_vehicle_id, Some(1));
            // Decoy behind the retained AFXM fails the directional test.
            sim.spawn_remote_decoy(1, flare, origin + Vec3::Z * 10., Vec3::ZERO);
            assert!(!guide(&mut sim, &mut p));
            assert_eq!(p.target_vehicle_id, Some(1));
            sim.decoys[0].position = origin + Vec3::Z * 31.;
            assert!(!guide(&mut sim, &mut p));
            assert!(p.flight.decoy.is_some());
            // This new AFXM sees a decoy so does not compare distance
            // with the earlier, nearer AFXM.
            sim.vehicles[0].attach_magma(origin + Vec3::Z * 40.);
            assert!(!guide(&mut sim, &mut p));
            assert_eq!(p.target_vehicle_id, Some(1));
            assert_eq!(p.flight.decoy, None);
        }
    }
}

#[test]
fn wave125_result_deadline() {
    use StackCell::Int;
    let mut sim = parked_session();
    let rt = sim.mission_runtime.as_mut().unwrap();
    rt.globals.push(0);
    rt.threads.push(VmThread {
        pc: 0,
        bp: 0,
        stack: vec![],
        cond: false,
        args: vec![],
        finished: false,
    });
    rt.load_objective_rows(r#"Objective_Data { Objective: "protect" "lost" }"#);
    builtin123(&mut sim, "successAll", &[Int(3)]);
    builtin123(&mut sim, "failAllObj", &[Int(2), Int(1)]);
    sim.sim_time = 2.0_f32.next_down();
    sim.step_mission_runtime(FIXED_DT, false);
    let rt = sim.mission_runtime.as_ref().unwrap();
    assert!(rt.is_failed() && !rt.is_succeeded() && !rt.result_locked());
    assert!(sim.events.is_empty());
    sim.sim_time = 2.;
    sim.step_mission_runtime(FIXED_DT, false);
    assert!(sim.mission_runtime.as_ref().unwrap().result_locked());
    assert!(
        matches!(sim.events.as_slice(),[SimEvent::MissionResult{succeeded:false,quip:Some(q)}] if q=="lost")
    );
    sim.sim_time = 3.;
    sim.step_mission_runtime(FIXED_DT, false);
    assert_eq!(sim.events.len(), 1);
    println!("MISSION w125 lock {:?}", sim.events);
}

#[test]
fn wave126_tactic_events() {
    use crate::ai::{Tactic::*, attack_tactic};
    let mut cars = wave103_roster();
    let mut enemy = cars.remove(0);
    let mut bot = cars.remove(0);
    // Each terrain event list contains timeUp alone. Neither damage nor a
    // close target should spend a draw before the deadline.
    for (profile, mut seed, kind) in [
        (0, 13, Ram),
        (0, 1, Brave),
        (2, 1, Gunner),
        (0, 10, Flee),
        (1, 1, MinMax),
    ] {
        bot.bot_tactic = None;
        let tactic = attack_tactic(&bot, &enemy, profile, 1., &mut seed).unwrap();
        assert_eq!(tactic.kind, kind);
        bot.bot_tactic = Some(tactic);
        let saved = seed;
        bot.armor = 0.;
        enemy.position = bot.position + Vec3::Z;
        let held = attack_tactic(&bot, &enemy, profile, tactic.until, &mut seed).unwrap();
        assert_eq!((held.kind, seed), (kind, saved));
        let next = attack_tactic(&bot, &enemy, profile, tactic.until.next_up(), &mut seed).unwrap();
        assert_ne!(seed, saved);
        println!("MISSION w126 timeout {kind:?} {:?} {seed}", next.kind);
    }
    // Gunner, 24..60 m, own sector zero. Reciprocal 1 => action 1,
    // skid override 4 => action 6. Changing the shooter's skid has no effect.
    bot.bot_tactic = None;
    let gunner = attack_tactic(&bot, &enemy, 2, 0., &mut 1).unwrap();
    enemy.position = bot.position + Vec3::Z * 30.;
    enemy.yaw = 3. * std::f32::consts::FRAC_PI_4;
    let normal = gunner.drive(&bot, &enemy);
    assert_eq!(normal.1, 1000.);
    bot.skidding = true;
    assert_eq!(gunner.drive(&bot, &enemy), normal);
    enemy.skidding = true;
    let skid = gunner.drive(&bot, &enemy);
    assert_eq!(skid.1, 3.);
    enemy.skidding = false;
    enemy.yaw = 0.;
    assert_eq!(gunner.drive(&bot, &enemy), skid);
    println!(
        "MISSION w126 skid {:?} {:?}",
        normal.0.to_array().map(f32::to_bits),
        skid.0.to_array().map(f32::to_bits)
    );
}

#[test]
fn wave126_direction() {
    use crate::{VehicleInput, ai::attack_tactic, step_vehicle};
    let mut cars = wave103_roster();
    let mut enemy = cars.remove(0);
    let bot = cars.remove(0);
    let world = parked_session().world;
    let ram = attack_tactic(&bot, &enemy, 0, 0., &mut 13).unwrap();
    enemy.engine_running = false;
    enemy.velocity = -Vec3::Z * 5.;
    step_vehicle(&mut enemy, VehicleInput::default(), &world, FIXED_DT);
    assert_eq!(enemy.gear, 0);
    assert!(enemy.reverse_direction);
    enemy.position = bot.position + Vec3::Z * 25.;
    enemy.rotation = Quat::IDENTITY;
    enemy.angular_velocity = Vec3::Y * 0.5;
    enemy.velocity = Vec3::X * 10.;
    let reverse = ram.drive(&bot, &enemy).0;
    enemy.reverse_direction = false;
    let forward = ram.drive(&bot, &enemy).0;
    assert!(reverse.x > enemy.position.x && forward.x < enemy.position.x);
    println!(
        "MISSION w126 neutral {:08x} {:08x}",
        reverse.x.to_bits(),
        forward.x.to_bits()
    );
}

#[test]
fn wave126_mesh_visibility() {
    use crate::ai::{attack_tactic, plan_drive};
    let mut world = parked_session().world;
    let mut cars = wave103_roster();
    let mut enemy = cars.remove(0);
    let mut bot = cars.remove(0);
    enemy.position = bot.position + Vec3::Z * 60.;
    bot.bot_nav_triangle = Some(0);
    bot.bot_path = vec![bot.position + Vec3::X * 20., enemy.position];
    bot.velocity = Vec3::Z * 20.;
    bot.steer_axis = 0.4;
    let mut tactic = attack_tactic(&bot, &enemy, 0, 0., &mut 1).unwrap();
    for stage in 0..4 {
        if stage == 1 {
            world
                .box_colliders
                .push(super::wave66::wall(bot.position + Vec3::Z * 35., 2., 0.05));
        } else if stage == 3 {
            world.box_colliders.pop();
        }
        tactic.check_mesh(&bot, &enemy, &world, &[]);
        bot.bot_tactic = Some(tactic);
        let input = plan_drive(
            &bot,
            (Some(enemy.position), true),
            Some(&enemy),
            &[],
            &world,
            crate::AiSkill::Medium,
            Some(FIXED_DT),
        );
        match stage {
            0 | 3 => assert_eq!((input.steer, input.throttle), (0.2, 0.9999)),
            1 => assert_eq!((input.steer, input.throttle), (bot.steer_axis, 0.9999)),
            // At 60 m the written turn is -0.3, below the 0.6
            // threshold. The mesh follower requests 50 m/s.
            _ => assert_eq!(
                (input.steer.to_bits(), input.throttle),
                (0xbe99_9999, 0.9999)
            ),
        }
        tactic.remember_pedal(input);
        println!(
            "MISSION w126 mesh {stage} {:08x} {:08x}",
            input.steer.to_bits(),
            (input.throttle - input.brake).to_bits()
        );
    }
}

#[test]
fn wave126_special_overlap() {
    use crate::{WeaponClass::*, step_vehicle, weapons::apply_weapon_status_effect};
    let mut sim = parked_session();
    sim.vehicles[0] = wave103_roster().remove(0);
    sim.vehicle_specials[0] = [
        "NO2", "SuCCLeR", "Fire-X", "Fire-X", "Flare", "Chaff", "Acid-X", "Radar-X",
    ]
    .map(|id| weapon108(id, 2, 1., 0., "Internal"))
    .into();
    let car = &mut sim.vehicles[0];
    car.spec.shields.surge_shield = true;
    for status in [KarpoonHavik, KarpoonMagma, DropperPaint, Flame, AcidThrower] {
        apply_weapon_status_effect(status, false, car, &mut sim.events);
    }
    assert!(car.engine_running && car.threats.stall_timer == 0.);
    car.spec.shields.surge_shield = false;
    apply_weapon_status_effect(KarpoonHavik, false, car, &mut sim.events);
    assert!(!car.engine_running && car.threats.fire_timer > 0. && car.threats.acid_timer > 0.);
    sim.sim_time = 1.5;
    for i in [0, 1, 2, 4, 5, 6, 7, 0, 4] {
        sim.activate_special(0, i, false);
    }
    let car = &mut sim.vehicles[0];
    assert_eq!(
        (car.no2_timer, car.velocity.y, sim.decoys.len()),
        (5., 14., 2)
    );
    assert_eq!(car.threats.acid_timer, 0.);
    assert!(
        car.threats.fire_timer > 0.
            && car.threats.stall_timer > 0.
            && car.threats.magma_beacon_timer > 0.
            && car.threats.paint_blind_timer > 0.
            && car.threats.radar_cloak_timer > 0.
    );
    // Duplicate Fire-X inputs share a lockout. Inject the second
    // replicated effect separately to exercise overlap ordering.
    let tick = |car: &mut VehicleState, world: &crate::SimWorld| {
        step_vehicle(car, Default::default(), world, 0.125);
    };
    tick(car, &sim.world);
    sim.activate_special(0, 3, false);
    assert_eq!(sim.vehicle_specials[0][3].ammo, 2);
    sim.vehicles[0].deploy_fire_x();
    assert!(
        sim.vehicle_specials[0]
            .iter()
            .enumerate()
            .all(|(i, s)| i == 3 || (s.ammo == 1 && s.cooldown == 2.5))
    );
    let car = &mut sim.vehicles[0];
    for _ in 0..3 {
        tick(car, &sim.world);
    }
    assert!(car.threats.fire_timer > 0.);
    tick(car, &sim.world);
    assert_eq!(car.threats.fire_timer, 0.);
    assert!(car.threats.fire_x_timer > 0.);
    apply_weapon_status_effect(Flame, false, car, &mut sim.events);
    assert!(car.threats.fire_timer > 0.);
    tick(car, &sim.world);
    assert_eq!((car.threats.fire_timer, car.threats.fire_x_timer), (0., 0.));
    assert_eq!(car.no2_timer, 4.25);
    assert!(car.threats.stall_timer > 0. && car.threats.magma_beacon_timer > 0.);
    println!(
        "DAMAGE w126 overlap {:08x} {:08x} {}",
        car.armor.to_bits(),
        car.no2_timer.to_bits(),
        sim.decoys.len()
    );
}

#[test]
fn wave126_empty_special() {
    let mut sim = parked_session();
    sim.vehicle_specials[0] = vec![weapon108("Flare", 1, 0.1, 0., "Internal")];
    sim.vehicle_specials[0][0].ammo = 0;
    sim.sim_time = 1.5;
    sim.activate_special(0, 0, true);
    let slot = &mut sim.vehicle_specials[0][0];
    assert_eq!((slot.ammo, slot.cooldown), (0, 2.5));
    slot.ammo = 1;
    sim.sim_time += 2.;
    sim.activate_special(0, 0, true);
    assert!(sim.decoys.is_empty() && sim.events.is_empty());
    sim.sim_time += 0.5;
    sim.activate_special(0, 0, true);
    assert_eq!(sim.decoys.len(), 1);
    let slot = &mut sim.vehicle_specials[0][0];
    sim.sim_time += 2.5;
    sim.vehicles[0]
        .special_banks
        .update(std::slice::from_mut(slot), f64::from(sim.sim_time), 0.);
    slot.ammo = 1;
    sim.vehicles[0].destroy();
    sim.activate_special(0, 0, true);
    let slot = &sim.vehicle_specials[0][0];
    assert_eq!((slot.ammo, slot.cooldown), (1, 0.));
    println!(
        "MISSION w126 empty {} {} {}",
        slot.ammo,
        slot.cooldown,
        sim.decoys.len()
    );
}

#[test]
fn wave126_result_walk() {
    use SlcOpcode::*;
    use i82_formats::slc::{SlcInstruction, SlcThreadInit};
    for reverse in [false, true] {
        let mut sim = parked_session();
        let mut script = sim.mission_runtime.take().unwrap().script;
        script.commands = ["successAll", "failAllObj", "set"].map(String::from).into();
        script.globals = vec![0, 1, 0];
        // Thread A announces twice. B wins the pass, then A competes
        // again on the lock pass and writes a global on the next pass.
        let win = i32::from(reverse);
        script.instructions = [
            (ArgVal, -4),
            (ArgVal, -3),
            (CallBuiltin, 1 - win),
            (ArgVal, -4),
            (ArgVal, -3),
            (CallBuiltin, win),
            (YieldJump, 7),
            (ArgVal, -4),
            (ArgVal, -3),
            (CallBuiltin, win),
            (YieldJump, 11),
            (ArgVal, -2),
            (ArgVal, -3),
            (CallBuiltin, 2),
            (Return, 3),
            (ArgVal, -4),
            (ArgVal, -3),
            (CallBuiltin, 1 - win),
            (Return, 3),
        ]
        .map(|(op, arg)| SlcInstruction {
            opcode: op as i32,
            arg,
        })
        .into();
        script.threads = [0, 15]
            .map(|initial_pc| SlcThreadInit {
                initial_pc,
                param_count: 3,
                initial_slots: vec![0, 1, 2],
            })
            .into();
        let mut rt = MissionRuntime::new(script, ObxObjectives::default());
        rt.load_objective_rows(r#"Objective_Data { Objective: "protect" "lost" }"#);
        sim.mission_runtime = Some(rt);
        for pass in 0..3 {
            sim.step_mission_runtime(FIXED_DT, false);
            let rt = sim.mission_runtime.as_ref().unwrap();
            assert_eq!(
                (rt.is_succeeded(), rt.result_locked(), rt.globals[2]),
                (reverse, pass != 0, i32::from(pass == 2))
            );
            assert_eq!(sim.events.len(), [3, 2, 0][pass]);
            if pass == 1 {
                assert!(
                    matches!(&sim.events[0],SimEvent::MissionResult{succeeded,quip} if *succeeded==reverse && quip.as_deref()==(!reverse).then_some("lost"))
                );
            }
            println!("MISSION w126 walk {reverse} {pass} {:?}", sim.events);
            sim.events.clear();
        }
    }
}

#[test]
fn wave127_wreck_status() {
    let world = parked_session().world;
    let mut car = wave103_roster().remove(0);
    car.script_controlled = true;
    car.paint_hit();
    car.threats.oil_slick_timer = 4.5;
    car.threats.fire_timer = 3.;
    car.threats.fire_owner = Some(77);
    car.no2_timer = 5.;
    car.attach_magma(car.position);
    car.attach_havik();
    car.deploy_fire_x();
    let tick = |car: &mut VehicleState| {
        crate::step_vehicle(car, Default::default(), &world, 0.125);
    };
    tick(&mut car);
    car.attach_magma(car.position);
    car.attach_havik();
    car.deploy_fire_x();
    // Exactly lethal damage retains engine health for the release test.
    // Extreme overkill now consumes enough bands to exhaust every part.
    let mut overkill = car.clone();
    assert!(overkill.apply_damage(1_000_000., 1));
    assert_eq!(overkill.internal_damage.engine, 1.);
    assert!(car.apply_damage(car.armor + car.internal, 1));
    assert_eq!((car.no2_timer, car.threats.fire_x_timer), (0., 0.));
    for i in 1..=65 {
        tick(&mut car);
        assert_eq!(car.engine_running, i == 65);
        assert!(car.destroyed && car.gear == 0 && car.rpm == 0.);
        if i == 5 {
            let t = car.threats;
            assert_eq!((t.fire_timer, t.fire_owner), (2.25, Some(77)));
            assert_eq!((t.oil_slick_timer, t.paint_control_timer), (3.75, 7.25));
            assert!(t.paint_blind_timer > 9.);
            println!(
                "DAMAGE w127 wreck {} {} {} {}",
                t.fire_timer, t.oil_slick_timer, t.paint_control_timer, t.paint_blind_timer
            );
        }
        if i >= 63 {
            assert_eq!((car.havik_count(), car.beacons().count()), (65 - i, 65 - i));
            println!(
                "DAMAGE w127 release {i} {} {}",
                car.havik_count(),
                car.beacons().count()
            );
        }
    }
    assert_eq!(car.threats.fire_owner, None);
    car.reset_at(car.position, Quat::IDENTITY);
    car.destroy();
    assert_eq!(car.threats.fire_timer, 0.);
}

#[test]
fn wave127_wreck_seekers() {
    use crate::{WeaponClass::*, weapons::guide_missile};
    for class in [IrMissile, RadarMissile] {
        let mut car = wave103_roster().remove(1);
        let mut p = super::wave67::shot(car.position - Vec3::Z * 30., Vec3::Z, class, 100.);
        p.target_vehicle_id = Some(car.id);
        let guide = |p: &mut crate::weapons::Projectile, car: &mut VehicleState| {
            guide_missile(p, FIXED_DT, std::slice::from_mut(car), &[])
        };
        car.destroy();
        assert!(!guide(&mut p, &mut car));
        assert_eq!(p.target_vehicle_id, Some(car.id));
        let mut field = car.clone();
        field.reset_at(car.position, Quat::IDENTITY);
        field.attach_magma(field.position);
        field.destroy();
        p.target_vehicle_id = None;
        p.position = field.position - Vec3::Z * 300.;
        assert!(!guide(&mut p, &mut field));
        assert_eq!(p.target_vehicle_id, Some(field.id));
        p.position = field.position - Vec3::Z * 7.;
        assert!(guide(&mut p, &mut field));
        field.tick_magma(8.125);
        assert!(!guide(&mut p, &mut field));
        assert_eq!(p.target_vehicle_id, None);
        println!(
            "MISSION w127 wreck {class:?} {} {:?}",
            field.beacons().count(),
            p.target_vehicle_id
        );
    }
}

#[test]
fn wave127_interrupts() {
    use crate::{
        VehicleInput,
        ai::{Handler, Tactic, attack_order, attack_tactic},
    };
    let mut cars = wave103_roster();
    let mut enemy = cars.remove(0);
    let mut bot = cars.remove(0);
    let mut world = parked_session().world;
    let origin = bot.position;
    bot.velocity = Vec3::Z * 10.;
    enemy.position = origin + Vec3::Z * 181.;
    world
        .box_colliders
        .push(super::wave66::wall(origin + Vec3::Z * 6., 3., 0.1));
    for (profile, seed, kind) in [
        (0, 13, Tactic::Ram),
        (0, 1, Tactic::Brave),
        (1, 1, Tactic::MinMax),
        (2, 1, Tactic::Gunner),
        (0, 10, Tactic::Flee),
    ] {
        let mut rng = seed;
        let mut tactic = attack_tactic(&bot, &enemy, profile, 0., &mut rng).unwrap();
        assert_eq!(tactic.kind, kind);
        let mut input = VehicleInput::default();
        tactic.interrupt(&bot, &enemy, &world, &[], 0., &mut input);
        let avoid = matches!(tactic.handler, Handler::Avoid { .. });
        assert_eq!(avoid, matches!(kind, Tactic::Gunner | Tactic::Flee));
        assert!(input.brake > 0.);
        println!(
            "MISSION w127 priority {kind:?} {avoid} {:08x}",
            input.steer.to_bits()
        );
    }

    // Reverse suspends avoidance. Crossing the root deadline underneath
    // both handlers must not draw until the last one pops.
    let mut rng = 1;
    let mut tactic = attack_tactic(&bot, &enemy, 2, 0., &mut rng).unwrap();
    let saved = rng;
    let mut input = VehicleInput {
        throttle: 1.,
        ..Default::default()
    };
    let start = tactic.until - 0.5;
    tactic.interrupt(&bot, &enemy, &world, &[], start, &mut input);
    bot.velocity = Vec3::ZERO;
    world
        .box_colliders
        .push(super::wave66::wall(origin + Vec3::Z * 4., 2., 0.1));
    tactic.pop_interrupts(&bot, &enemy, &world, &[], start);
    tactic.interrupt(&bot, &enemy, &world, &[], start, &mut input);
    assert!(tactic.reversing() && input.brake > 0.);
    world.box_colliders.clear();
    let end = start + 1.2;
    tactic.pop_interrupts(&bot, &enemy, &world, &[], end);
    assert!(tactic.reversing());
    bot.bot_tactic = Some(tactic);
    let held = attack_tactic(&bot, &enemy, 2, end, &mut rng).unwrap();
    assert!(held.reversing() && matches!(held.handler, Handler::Avoid { .. }));
    assert_eq!(rng, saved);
    tactic.pop_interrupts(&bot, &enemy, &world, &[], end.next_up());
    assert!(!tactic.reversing() && tactic.handler == Handler::Base);
    bot.bot_tactic = Some(tactic);
    let next = attack_tactic(&bot, &enemy, 2, end.next_up(), &mut rng).unwrap();
    assert_ne!(rng, saved);
    println!("MISSION w127 pop {:?} {rng}", next.kind);
    let mut forced = attack_order(&bot, &enemy, None, true, 0., &mut rng).unwrap();
    forced.interrupt(&bot, &enemy, &world, &[], 0., &mut input);
    bot.bot_tactic = Some(forced);
    let held = attack_order(&bot, &enemy, None, true, 100., &mut rng).unwrap();
    assert!(matches!(held.handler, Handler::Search { .. }));
}

#[test]
fn wave127_range() {
    use crate::{
        VehicleInput,
        ai::{Handler, attack_order},
    };
    let mut cars = wave103_roster();
    let mut enemy = cars.remove(0);
    let mut bot = cars.remove(0);
    let world = parked_session().world;
    bot.position = Vec3::ZERO;
    bot.velocity = Vec3::Z * 10.;
    for (mesh, radius) in [(false, 180_f32), (true, 90.)] {
        bot.bot_nav_triangle = mesh.then_some(0);
        let mut tactic = attack_order(&bot, &enemy, None, true, 0., &mut 1).unwrap();
        let mut input = VehicleInput::default();
        enemy.position = Vec3::Z * radius + Vec3::Y * 30.;
        tactic.interrupt(&bot, &enemy, &world, &[], 0., &mut input);
        assert_eq!(tactic.handler, Handler::Base);
        enemy.position.y = 30_f32.next_up();
        tactic.interrupt(&bot, &enemy, &world, &[], 0., &mut input);
        assert_eq!(tactic.handler == Handler::Base, mesh);
        tactic.pop_interrupts(&bot, &enemy, &world, &[], 0.);
        assert_eq!(tactic.handler, Handler::Base);
        enemy.position.z = radius.next_up();
        bot.bot_path = vec![enemy.position];
        tactic.interrupt(&bot, &enemy, &world, &[], 0., &mut input);
        assert_eq!(tactic.handler, Handler::Search { following: true });
        let follow = input.throttle;
        bot.bot_path.clear();
        tactic.pop_interrupts(&bot, &enemy, &world, &[], 1.);
        assert_eq!(tactic.handler, Handler::Search { following: false });
        enemy.position.z = radius;
        tactic.pop_interrupts(&bot, &enemy, &world, &[], 2.);
        assert_eq!(tactic.handler, Handler::Base);
        println!("MISSION w127 range {mesh} {radius} {follow}");
    }
}

pub(super) fn triangle_nav() -> i82_formats::aim::AimNavMesh {
    let mut data = b"version:2\0".to_vec();
    data.extend(3u32.to_le_bytes());
    for point in [Vec3::ZERO, Vec3::X * 300., Vec3::Z * 300.] {
        for value in point.to_array() {
            data.extend(value.to_le_bytes());
        }
    }
    data.extend(1u32.to_le_bytes());
    let mut tri = [0u32; 25];
    tri[0] = 3;
    tri[10] = 1;
    tri[11] = 2;
    for v in tri {
        data.extend(v.to_le_bytes());
    }
    i82_formats::aim::AimNavMesh::parse(&data).unwrap()
}

#[test]
fn wave127_mesh() {
    use crate::{
        VehicleInput,
        ai::{Tactic, attack_tactic, mesh_speed, nav_triangle},
    };
    let mut world = parked_session().world;
    world.nav_mesh = Some(triangle_nav());
    let mut cars = wave103_roster();
    let mut enemy = cars.remove(0);
    let mut bot = cars.remove(0);
    bot.bot_nav_triangle = nav_triangle(&world, bot.position, None);
    assert_eq!(bot.bot_nav_triangle, Some(0));
    assert_eq!(
        nav_triangle(&world, bot.position + Vec3::Z * 101., Some(0)),
        None
    );
    let mut rng = 1;
    let mut tactic = attack_tactic(&bot, &enemy, 0, 0., &mut rng).unwrap();
    assert_eq!(tactic.kind, Tactic::Mesh);
    bot.bot_tactic = Some(tactic);
    let saved = rng;
    assert_eq!(
        attack_tactic(&bot, &enemy, 0, 100., &mut rng).unwrap().kind,
        Tactic::Mesh
    );
    assert_eq!(rng, saved);
    for (distance, threshold) in [(90_f32.next_down(), 0.6_f32), (90., 0.4)] {
        enemy.position = bot.position + Vec3::Y * distance;
        assert_eq!(mesh_speed(&bot, &enemy, -threshold, 50.), 50.);
        assert!(mesh_speed(&bot, &enemy, threshold.next_up(), 50.) < 50.);
    }
    // Outside the AIM triangle, the parent writes neutral steering
    // and 15% cruise even with clear line of sight.
    enemy.position = bot.position + Vec3::Z * 101.;
    bot.velocity = Vec3::Z * 8.;
    tactic.check_mesh(&bot, &enemy, &world, &[]);
    bot.bot_tactic = Some(tactic);
    let search = crate::ai::plan_drive(
        &bot,
        (Some(enemy.position), true),
        Some(&enemy),
        &[],
        &world,
        crate::AiSkill::Medium,
        Some(FIXED_DT),
    );
    assert!(search.brake > 0. && search.steer == 0.);
    enemy.position = bot.position + Vec3::Z * 12.;
    tactic.check_mesh(&bot, &enemy, &world, &[]);
    world
        .box_colliders
        .push(super::wave66::wall(bot.position + Vec3::Z * 4., 2., 0.1));
    let mut input = VehicleInput {
        throttle: 0.2,
        ..Default::default()
    };
    bot.velocity = Vec3::Z * 0.8;
    assert!(!crate::ai::blocked_at_rest(&bot, input, &world, &[]));
    bot.velocity.z = 0.8_f32.next_down();
    tactic.interrupt(&bot, &enemy, &world, &[], 1., &mut input);
    assert!(tactic.reversing());
    tactic.pop_interrupts(&bot, &enemy, &world, &[], 2.1);
    assert!(tactic.reversing());
    tactic.pop_interrupts(&bot, &enemy, &world, &[], 2.1_f32.next_up());
    assert!(!tactic.reversing());
    println!("MISSION w127 mesh {saved} {:08x}", input.brake.to_bits());
}

#[test]
fn wave127_avoidance() {
    use crate::{
        VehicleInput,
        ai::{Handler, attack_order},
    };
    let mut world = parked_session().world;
    let mut cars = wave103_roster();
    let mut enemy = cars.remove(0);
    let mut bot = cars.remove(0);
    bot.position.y = 0.;
    bot.velocity = Vec3::Z * 10.;
    let nose = bot.position + Vec3::Z * 6.;
    enemy.position = bot.position + Vec3::Z * 20.;
    let mut tactic = attack_order(&bot, &enemy, None, true, 0., &mut 1).unwrap();
    let mut input = VehicleInput::default();
    // A ray grazing the road must not engage the avoid handler.
    tactic.interrupt(&bot, &enemy, &world, &[], 0., &mut input);
    assert_eq!(tactic.handler, Handler::Base);
    for (i, side) in [1., -1.].into_iter().enumerate() {
        world.box_colliders.clear();
        world
            .box_colliders
            .push(super::wave66::wall(nose + bot.right() * side, 0.4, 0.1));
        tactic.pop_interrupts(&bot, &enemy, &world, &[], 1.);
        tactic.interrupt(&bot, &enemy, &world, &[], 1., &mut input);
        assert!(matches!(tactic.handler, Handler::Avoid { .. }));
        assert!(input.steer * side < 0.);
        println!("MISSION w127 avoid {i} {:08x}", input.steer.to_bits());
    }
    world.box_colliders.clear();
    let mut blocker = cars.remove(0);
    // Isolate one ray per actor. Default inflated spheres span both
    // rays, and the reciprocal-root test favors the grazing hit.
    blocker.spec.bounding_radius = 1.;
    enemy.spec.bounding_radius = 1.;
    blocker.position = nose + bot.right() * 1.1 - blocker.spec.bbox_center;
    tactic.pop_interrupts(&bot, &enemy, &world, std::slice::from_ref(&blocker), 2.);
    assert!(matches!(tactic.handler, Handler::Avoid { .. }));
    // A target hit on the second ray overrides the first ray's obstacle.
    enemy.position = nose - bot.right() * 1.1 - enemy.spec.bbox_center;
    tactic.pop_interrupts(&bot, &enemy, &world, &[blocker, enemy.clone()], 3.);
    assert_eq!(tactic.handler, Handler::Base);
}

#[test]
fn wave127_peer_wreck() {
    let mut sim = parked_session();
    let pose = |sim: &mut crate::SimSession, dead| {
        sim.upsert_remote_vehicle(
            77,
            "Peer".into(),
            1,
            String::new(),
            Vec3::Y,
            Quat::IDENTITY,
            Vec3::ZERO,
            dead,
        );
        sim.set_remote_vehicle_visuals(77, 0., 4, 0, 0);
    };
    pose(&mut sim, false);
    let peer = sim.vehicles.last_mut().unwrap();
    assert_eq!(peer.no2_timer, 5.);
    peer.deploy_fire_x();
    peer.attach_havik();
    peer.attach_havik();
    peer.attach_magma(peer.position);
    pose(&mut sim, true);
    let peer = sim.vehicles.last().unwrap();
    assert!(peer.destroyed && !peer.engine_running);
    assert_eq!((peer.no2_timer, peer.threats.fire_x_timer), (0., 0.));
    assert_eq!((peer.havik_count(), peer.beacons().count()), (2, 1));
    pose(&mut sim, false);
    let peer = sim.vehicles.last().unwrap();
    assert!(!peer.destroyed && peer.engine_running);
    assert_eq!((peer.havik_count(), peer.beacons().count()), (0, 0));
    println!(
        "DAMAGE w127 peer {} {}",
        peer.engine_running, peer.no2_timer
    );
}

#[test]
fn wave128_reverse() {
    use crate::{VehicleInput, ai::attack_tactic};
    let mut cars = wave103_roster();
    let mut bot = cars.remove(1);
    let mut enemy = cars.remove(0);
    enemy.position = bot.position + Vec3::Z * 45.;
    let mut world = parked_session().world;
    for sign in [-1., 1.] {
        let mut wall = super::wave66::wall(bot.position + Vec3::Z * 4., 3., 0.1);
        wall.rotation = Quat::from_rotation_y(sign * 0.45);
        wall.inv_rotation = wall.rotation.inverse();
        world.box_colliders = vec![wall];
        let mut tactic = attack_tactic(&bot, &enemy, 0, 0., &mut 13).unwrap();
        let mut input = VehicleInput {
            throttle: 1.,
            steer: sign,
            ..Default::default()
        };
        tactic.interrupt(&bot, &enemy, &world, &[], 0., &mut input);
        assert_eq!(input.steer, sign * 0.49995);
        assert!(tactic.reversing() && input.brake > 0.);
        println!("MISSION w128 normal {sign} {:08x}", input.steer.to_bits());
    }
    bot.bot_nav_triangle = Some(0);
    let mesh = attack_tactic(&bot, &enemy, 0, 0., &mut 1).unwrap();
    bot.bot_path = vec![
        bot.position + Vec3::Z * 6.,
        bot.position + Vec3::Z * 6. + Vec3::X * 30.,
    ];
    assert_eq!(
        crate::ai::path_aim(&bot, 11.),
        Some(bot.position + Vec3::Z * 6. + Vec3::X * 5.)
    );
    for triangle in [Some(0), None] {
        let mut tactic = mesh;
        bot.bot_nav_triangle = triangle;
        let mut input = VehicleInput {
            throttle: 1.,
            steer: -1.,
            ..Default::default()
        };
        tactic.interrupt(&bot, &enemy, &world, &[], 0., &mut input);
        assert_eq!(
            input.steer,
            if triangle.is_some() {
                0.49995
            } else {
                -0.49995
            }
        );
        tactic.pop_interrupts(&bot, &enemy, &world, &[], 1.1);
        assert!(tactic.reversing());
        tactic.pop_interrupts(&bot, &enemy, &world, &[], 1.1_f32.next_up());
        assert!(!tactic.reversing());
        println!(
            "MISSION w128 mesh {triangle:?} {:08x}",
            input.steer.to_bits()
        );
    }
}

#[test]
fn wave128_cursor() {
    use crate::ai::attack_tactic;
    let mut cars = wave103_roster();
    let mut bot = cars.remove(1);
    let mut enemy = cars.remove(0);
    let world = parked_session().world;
    bot.bot_nav_triangle = Some(0);
    enemy.position = bot.position - Vec3::Z * 15.;
    let mut tactic = attack_tactic(&bot, &enemy, 0, 0., &mut 1).unwrap();
    tactic.advance(&bot, &enemy);
    let goal = tactic.path_goal(&bot, &enemy);
    assert_eq!(goal, bot.position + Vec3::Z * 70.);
    bot.bot_path = vec![goal];
    tactic.check_mesh(&bot, &enemy, &world, &[]);
    bot.position = goal - Vec3::Z * 30.;
    tactic.advance(&bot, &enemy);
    assert_eq!(tactic.path_goal(&bot, &enemy), goal);
    bot.position = goal - Vec3::Z * 9. + Vec3::Y * 50.;
    // Both range and arrival now pass. Past 70 m the escape is over (ours, see `advance`).
    tactic.advance(&bot, &enemy);
    assert_eq!(tactic.path_goal(&bot, &enemy), enemy.position);
}

#[test]
fn wave128_probe() {
    use crate::{
        VehicleInput,
        ai::{Handler, attack_order, probe_distance},
    };
    let ray = |center, limit| probe_distance(Vec3::ZERO, Vec3::Z, center, 1., limit);
    let hit = ray(Vec3::Z * 5., 6.).unwrap();
    assert!((hit - 4.5).abs() < 0.00001);
    assert!(ray(Vec3::Z * 5., hit).is_none());
    assert!(ray(Vec3::new(2., 0., 5.), 6.).is_none());
    assert!(ray(Vec3::new(0., 1.2, 5.), 6.).is_none());
    assert!(ray(-Vec3::Z, 6.).is_none());
    let mut cars = wave103_roster();
    let mut bot = cars.remove(1);
    let mut enemy = cars.remove(0);
    bot.velocity = Vec3::Z * 10.;
    enemy.position = bot.position + Vec3::Z * 40.;
    let mut world = parked_session().world;
    let mut tactic = attack_order(&bot, &enemy, None, true, 0., &mut 1).unwrap();
    let mut input = VehicleInput::default();
    for (diff, expected) in [(0., -1.), (0.29, -1.), (0.31, 1.), (0., 1.)] {
        let center = bot.position + Vec3::Z * 6.;
        world.box_colliders = vec![
            super::wave66::wall(center + bot.right() * 1.1, 0.5, 0.1),
            super::wave66::wall(center - bot.right() * 1.1 - Vec3::Z * diff, 0.5, 0.1),
        ];
        tactic.pop_interrupts(&bot, &enemy, &world, &[], 1.);
        tactic.interrupt(&bot, &enemy, &world, &[], 1., &mut input);
        let Handler::Avoid { side, .. } = tactic.handler else {
            panic!()
        };
        assert_eq!(side, expected);
        println!("MISSION w128 probe {:08x} {diff} {side}", hit.to_bits());
    }
}

#[test]
fn wave128_object_order() {
    use crate::{Hazard, HazardKind, WeaponClass};
    let mut sim = wave107_session();
    let car = &mut sim.vehicles[0];
    let armor = car.armor;
    car.spec.shields.fire_shield = false;
    car.threats.fire_x_timer = FIXED_DT / 2.;
    sim.hazards.push(Hazard {
        id: 1,
        kind: HazardKind::FirePatch,
        fire_strip: None,
        mine_sensor_is_driver: false,
        owner_vehicle_id: 77,
        source_driver: None,
        position: car.position,
        radius: 1.5,
        damage: 3000.,
        remaining_life: 15.,
        arm_delay: 0.,
        cosmetic: false,
    });
    // The oil pool expires later this frame, after CAR has sampled it.
    sim.hazards.push(Hazard {
        id: 2,
        kind: HazardKind::OilSlick,
        remaining_life: FIXED_DT * 0.5,
        ..sim.hazards[0].clone()
    });
    sim.step(FIXED_DT, &Default::default());
    let car = &sim.vehicles[0];
    assert_eq!(sim.hazards.len(), 1);
    assert_eq!(car.threats.oil_slick_timer, 4.5);
    assert_eq!(
        (car.armor, car.threats.fire_timer, car.threats.fire_x_timer),
        (armor, 0., 0.)
    );
    sim.step(FIXED_DT, &Default::default());
    let car = &mut sim.vehicles[0];
    assert!(car.armor < armor);
    assert_eq!(car.threats.fire_owner, Some(77));
    car.armor = 0.;
    car.internal = 1.;
    let mut shot = super::wave67::shot(car.hull_center(), Vec3::Z * 10., WeaponClass::Slug, 1000.);
    shot.owner_vehicle_id = 2;
    sim.projectiles.push(shot);
    let kills = sim
        .step(FIXED_DT, &Default::default())
        .into_iter()
        .filter_map(|ev| match ev {
            SimEvent::VehicleDestroyed {
                attacker_id,
                target_id: 1,
                ..
            } => Some(attacker_id),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(kills, [Some(2)]);
    println!(
        "DAMAGE w128 burn {kills:?} {}",
        sim.vehicles[0].threats.fire_timer
    );
}

#[test]
fn wave128_story_wreck() {
    let mut sim = parked_session();
    let car = &mut wave103_roster().remove(0);
    car.occupied = true;
    car.script_controlled = false;
    car.attach_havik();
    car.threats.stall_timer = FIXED_DT * 0.5;
    let toggle = crate::VehicleInput {
        toggle_engine: true,
        ..Default::default()
    };
    crate::step_vehicle(car, toggle, &sim.world, FIXED_DT);
    assert_eq!(car.havik_count(), 0);
    assert!(!car.engine_running);
    crate::step_vehicle(car, toggle, &sim.world, FIXED_DT);
    assert!(car.engine_running);

    let car = &mut sim.vehicles[0];
    car.occupied = true;
    car.destroy();
    car.engine_running = false;
    car.respawn_timer = FIXED_DT;
    sim.world.spawn_points.push(crate::world::SpawnPoint {
        position: car.position + Vec3::X * 30.,
        rotation: Quat::IDENTITY,
        team: 0,
    });
    let mut input = crate::PlayerCommand::default();
    input.vehicle.toggle_engine = true;
    for _ in 0..3 {
        sim.step(FIXED_DT, &input);
        let car = &sim.vehicles[0];
        assert!(car.destroyed && !car.engine_running);
    }
    println!("DAMAGE w128 story {}", sim.vehicles[0].respawn_timer);
}

#[test]
fn wave129_status_order() {
    for reverse in [false, true] {
        let mut sim = wave107_session();
        let mut hits = [("flame", 77), ("acid_thrower", 88)];
        if reverse {
            hits.reverse();
        }
        for (class, id) in hits {
            sim.apply_remote_damage(id, 1., Some(class));
        }
        // Refreshing the older effect must not promote it.
        sim.apply_remote_damage(99, 1., Some(hits[0].0));
        let v = &mut sim.vehicles[0];
        assert_eq!(
            (v.threats.fire_owner, v.threats.acid_owner),
            (Some(77), Some(88))
        );
        v.armor = 0.;
        v.internal = 1.;
        let kills = sim
            .step(FIXED_DT, &Default::default())
            .into_iter()
            .filter_map(|ev| match ev {
                SimEvent::VehicleDestroyed { attacker_id, .. } => attacker_id,
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(kills, [hits[1].1]);
        println!("DAMAGE w129 newest {reverse} {kills:?}");
    }
    // Add the second car's effect last: its blast must beat the
    // player's own pending lethal burn despite the reverse roster order.
    let mut sim = wave107_session();
    sim.apply_remote_damage(77, 1., Some("flame"));
    let mut other = wave103_roster().remove(1);
    other.position += Vec3::X * 5.;
    other.occupied = false;
    other.threats.acid_timer = FIXED_DT;
    other.threats.acid_owner = Some(88);
    sim.vehicles.push(other);
    sim.vehicle_weapons.push(vec![]);
    sim.vehicle_specials.push(vec![]);
    for v in &mut sim.vehicles {
        v.armor = 0.;
        v.internal = 1.;
    }
    let deaths = sim
        .step(FIXED_DT, &Default::default())
        .into_iter()
        .filter_map(|e| match e {
            SimEvent::VehicleDestroyed {
                target_id,
                attacker_id,
                ..
            } => Some((target_id, attacker_id)),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(deaths, [(2, Some(88)), (1, Some(88))]);
    println!("DAMAGE w129 wreck {deaths:?}");

    let mut sim = wave107_session();
    sim.apply_remote_damage(77, 1., Some("flame"));
    sim.vehicles[0].threats.fire_timer = FIXED_DT * 0.5;
    let hp = sim.vehicles[0].armor;
    sim.step(FIXED_DT, &Default::default());
    assert_eq!(
        sim.vehicles[0].armor,
        hp - 900. * FIXED_DT * sim.vehicles[0].damage_scale
    );
    sim.apply_remote_damage(88, 1., Some("flame"));
    assert_eq!(sim.vehicles[0].threats.fire_owner, Some(77));
    sim.vehicles[0].threats.fire_timer = FIXED_DT;
    sim.step(FIXED_DT, &Default::default());
    sim.step(FIXED_DT, &Default::default());
    assert_eq!(sim.vehicles[0].threats.fire_owner, None);
    sim.apply_remote_damage(88, 1., Some("flame"));
    assert_eq!(sim.vehicles[0].threats.fire_owner, Some(88));
}

#[test]
fn wave129_mine_order() {
    use crate::{Hazard, HazardKind, WeaponClass};
    // A CAR sensor precedes a live slug. Without contact, the mine's
    // position in the object list decides whether its fuse beats the slug.
    for (id, offset, expected) in [(601, 0., 77), (599, 4., 77), (601, 4., 2)] {
        let mut sim = wave107_session();
        sim.apply_remote_damage(88, 1., Some("flame"));
        sim.apply_remote_damage(99, 1., Some("acid_thrower"));
        let v = &mut sim.vehicles[0];
        v.armor = 0.;
        v.internal = 1.;
        let mut shot =
            super::wave67::shot(v.hull_center(), Vec3::Z * 10., WeaponClass::Slug, 1000.);
        shot.owner_vehicle_id = 2;
        sim.projectiles.push(shot);
        sim.hazards.push(Hazard {
            id,
            kind: HazardKind::ProximityMine,
            fire_strip: None,
            mine_sensor_is_driver: false,
            owner_vehicle_id: 77,
            source_driver: None,
            position: v.position + Vec3::X * offset,
            radius: 3.,
            damage: 7500.,
            remaining_life: 0.,
            arm_delay: 0.,
            cosmetic: false,
        });
        let kills = sim
            .step(FIXED_DT, &Default::default())
            .into_iter()
            .filter_map(|ev| match ev {
                SimEvent::VehicleDestroyed { attacker_id, .. } => attacker_id,
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(kills, [expected]);
        assert!(sim.hazards.is_empty());
        println!("DAMAGE w129 mine {id} {offset} {kills:?}");
    }
}

#[test]
fn wave129_ped_contact() {
    use crate::{Hazard, HazardKind, WeaponClass};
    let mut sim = parked_session();
    let pos = sim.pedestrian.position;
    sim.hazards.push(Hazard {
        id: 1,
        kind: HazardKind::FirePatch,
        fire_strip: None,
        mine_sensor_is_driver: false,
        owner_vehicle_id: 77,
        source_driver: None,
        position: pos,
        radius: 2.,
        damage: 3000.,
        remaining_life: 0.,
        arm_delay: 0.,
        cosmetic: false,
    });
    let mut shot = super::wave67::shot(pos + Vec3::Y, Vec3::Z * 10., WeaponClass::Slug, 1000.);
    shot.owner_vehicle_id = 88;
    sim.projectiles.push(shot);
    let events = sim.step(FIXED_DT, &Default::default());
    let kills = events
        .iter()
        .filter_map(|ev| match ev {
            SimEvent::VehicleDestroyed { attacker_id, .. } => *attacker_id,
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(kills, [77]);
    assert!(sim.hazards.is_empty());
    println!("DAMAGE w129 pedestrian {kills:?}");
}

#[test]
fn wave131_uplink_and_mortar() {
    // At exactly 100 and 200 m, sideways and retreating shots qualify
    // even when the drive controller hasn't requested conventional fire.
    let mut sim = wave107_session();
    let mut enemy = wave103_roster().remove(1);
    let origin = sim.vehicles[0].position;
    enemy.velocity = Vec3::Z * 3.;
    for (offset, velocity, cooldown, accept) in [
        (Vec3::X * 99.99, Vec3::ZERO, 0., false),
        (Vec3::X * 100., Vec3::Z, 0., true),
        (Vec3::X * 100., Vec3::X * 0.001, 0., false),
        (-Vec3::Z * 200., Vec3::Z, 0., true),
        (Vec3::X * 200. + Vec3::Y, Vec3::ZERO, 0., false),
        (Vec3::new(80., 60., 0.), Vec3::Y, 0., false),
        (Vec3::new(80., 60., 0.), -Vec3::Y, 0., true),
        (Vec3::X * 120., Vec3::ZERO, 0.001, false),
    ] {
        let mut slot = weapon108("Turreted_LARS_Uplink", 5, 0.15, 70000., "Top1");
        slot.cooldown = cooldown;
        sim.vehicle_weapons[0] = vec![slot];
        enemy.position = origin + offset;
        sim.vehicles[0].velocity = velocity;
        let id = sim.next_id;
        sim.events.clear();
        sim.fire_bot_weapons(0, &enemy, Default::default(), false);
        let shot = sim.projectiles.pop();
        assert_eq!(shot.is_some(), accept, "{offset:?} {velocity:?}");
        if let Some(p) = shot {
            assert_eq!(
                p.position.with_y(0.),
                (enemy.position + enemy.velocity * 2.).with_y(0.)
            );
            assert_eq!(sim.vehicle_weapons[0][0].cooldown, 1. / 0.15);
            sim.fire_bot_weapons(0, &enemy, Default::default(), false);
            assert!(sim.projectiles.is_empty());
            println!("MISSION w131 uplink {id} {:?}", p.position);
        } else {
            assert!(sim.events.is_empty());
            assert_eq!(sim.next_id, id);
            assert_eq!(sim.vehicle_weapons[0][0].ammo, 5);
        }
    }
    sim.vehicles[0].velocity = Vec3::ZERO;
    sim.vehicle_weapons[0] = vec![weapon108("Mortar", 10, 1., 7000., "Top1")];
    enemy.position = origin + Vec3::Z * 67.;
    enemy.velocity = Vec3::ZERO;
    sim.fire_bot_weapons(0, &enemy, Default::default(), false);
    assert_eq!(
        sim.projectiles.pop().unwrap().class,
        crate::WeaponClass::Mortar
    );
}

#[test]
fn wave131_direct_structure_hit() {
    for name in ["Cannon", "Light_Machine_Gun"] {
        let mut sim = wave107_session();
        let mut slot = weapon108(name, 10, 1., 100., "Front1");
        assert!(fire108(&mut sim, &mut slot, None));
        let shot = &mut sim.projectiles[0];
        shot.velocity = Vec3::Z * 800.;
        for (id, z) in [(2, 5.2), (1, 5.)] {
            let mut panel = wave120_glass(id, shot.position + Vec3::Z * z);
            panel.explodes = true;
            sim.world.breakables.push(panel);
        }
        let events = sim.step(FIXED_DT, &Default::default());
        assert_eq!(sim.world.breakables[0].hp, 100.);
        assert!(sim.world.breakables[1].broken);
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, SimEvent::Explosion { radius: 0., .. }))
                .count(),
            1
        );
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, SimEvent::Explosion { radius, .. } if *radius > 0.))
        );
        println!(
            "DAMAGE w131 {name} {:?}",
            sim.world.breakables[1].impact_velocity
        );
    }
}

#[test]
fn wave131_wreck_chain() {
    let origin = Vec3::new(100., 12., 100.);
    let base = wave103_roster().remove(0);
    let mut cars: Vec<_> = (1..=20)
        .map(|i| {
            let mut v = base.clone();
            v.id = i;
            v.position = origin + Vec3::X * (i as f32 * 6.);
            v.armor = 0.;
            v.internal = 1.;
            v
        })
        .collect();
    let mut events = Vec::new();
    crate::weapons::trigger_vehicle_death_blast(origin, Some(99), &mut cars, &mut events);
    let kills: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            SimEvent::VehicleDestroyed {
                target_id,
                attacker_id: Some(99),
                ..
            } => Some(*target_id),
            _ => None,
        })
        .collect();
    assert_eq!(kills, (1..=20).collect::<Vec<_>>());
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, SimEvent::Explosion { radius: 7.5, .. }))
            .count(),
        21
    );
    println!("DAMAGE w131 chain {kills:?}");
}

#[test]
fn wave132_controller_fire_and_tip_history() {
    let mut sim = wave107_session();
    let mut cars = wave103_roster();
    let origin = cars[0].position;
    cars[1].position += Vec3::Z * 30.;
    cars[3].position += Vec3::X * 30.;
    let mut bot = cars[0].clone();
    bot.bot_lock_target = Some(cars[3].id);
    let selected = |cars: &[VehicleState]| {
        crate::ai::combat_target(&bot, cars, &sim.mode_runtime).map(|v| v.id)
    };
    assert_eq!(selected(&cars), Some(4));
    cars[1].position.z -= 1.;
    assert_eq!(selected(&cars), Some(2));
    cars[1].mission_hidden = true;
    assert_eq!(selected(&cars), Some(4));
    cars[3].destroyed = true;
    assert_eq!(selected(&cars), None);

    let enemy = &mut cars[1];
    sim.vehicle_weapons[0] = vec![weapon108("Light_Machine_Gun", 40, 5., 400., "Front1")];
    sim.ai_gun_rng = 904946;
    sim.fire_bot_weapons(0, enemy, Default::default(), false);
    enemy.mission_hidden = false;
    sim.vehicles[0].engine_running = false;
    sim.fire_bot_weapons(0, enemy, Default::default(), false);
    assert_eq!(sim.ai_gun_rng, 904946);
    assert!(sim.projectiles.is_empty());
    sim.vehicles[0].engine_running = true;
    sim.fire_bot_weapons(0, enemy, Default::default(), false);
    assert_eq!(sim.projectiles.len(), 1);
    assert_eq!(sim.vehicles[0].bot_weapon_bursts, [1.3]);

    let mut flame = wave107_session();
    flame.vehicle_weapons[0] = vec![weapon108("Flame_Thrower", 12, 1000., 1200., "Front1")];
    let muzzle = flame.vehicles[0]
        .spec
        .muzzle_local_for_mount("Front1", false);
    enemy.position = origin + muzzle + Vec3::Z * 24.85 - Vec3::Y * 0.3;
    flame.fire_bot_weapons(0, enemy, Default::default(), false);
    assert_eq!(flame.vehicles[0].bot_weapon_bursts, [0.]);
    // A 25 cm move shifts the filtered tip 12.5 cm in 1/80 s.
    // The callback also copied it to history. Shooter motion alone cannot arm.
    flame.vehicles[0].position.z += 0.25;
    flame.emitters.begin_tick(FIXED_DT);
    flame.fire_bot_weapons(0, enemy, Default::default(), false);
    assert_eq!(flame.vehicles[0].bot_weapon_bursts, [0.]);
    enemy.velocity = -Vec3::Z * 5.;
    flame.emitters.begin_tick(FIXED_DT);
    flame.fire_bot_weapons(0, enemy, Default::default(), false);
    assert_eq!(flame.vehicles[0].bot_weapon_bursts, [0.9]);
    assert!(flame.projectiles.is_empty());
    flame.emitters.begin_tick(FIXED_DT);
    flame.fire_bot_weapons(0, enemy, Default::default(), false);
    assert_eq!(flame.projectiles.len(), 1);
    println!(
        "MISSION w132 trigger {:08x} {:?}",
        sim.ai_gun_rng, flame.vehicles[0].bot_weapon_bursts
    );
}

#[test]
fn wave132_blast_and_solid_ram() {
    let mut car = wave103_roster().remove(0);
    car.spec.mass_kg = 1500.;
    let source = car.position - Vec3::new(0., 1.7, 4.);
    crate::weapons::apply_explosion_knockback(&mut car, source, 20000.);
    assert!((car.velocity - Vec3::new(0., 12., 32.)).length() < 0.00002);
    assert!((car.angular_velocity - Vec3::X * 9.6).length() < 0.00002);
    let impulse = (car.velocity, car.angular_velocity);
    crate::weapons::apply_explosion_knockback(&mut car, source, 0.);
    assert_eq!((car.velocity, car.angular_velocity), impulse);
    let mut losses = vec![];
    for (speed, bumper) in [(10., false), (25., false), (25., true), (90., false)] {
        let mut sim = wave107_session();
        let v = &mut sim.vehicles[0];
        v.spec.has_front_bumper = bumper;
        v.velocity = Vec3::Z * speed;
        let point = v.position + Vec3::Z * (v.spec.half_length + speed * FIXED_DT);
        let mut prop = wave120_glass(132, point);
        prop.is_window = false;
        prop.weapon_only = true;
        prop.hp = 12000.;
        prop.max_hp = prop.hp;
        sim.world.breakables.push(prop);
        sim.world
            .breakable_boxes
            .insert(132, vec![super::wave66::wall(point, 4., 0.1)]);
        sim.step(FIXED_DT, &PlayerCommand::default());
        let hit = &sim.world.breakables[0];
        losses.push(hit.max_hp - hit.hp);
        if speed == 90. {
            assert!(hit.broken);
            assert_eq!(hit.impact_velocity, Vec3::Z);
        }
    }
    assert_eq!(losses[0], 0.);
    assert!(losses[1] > 0. && (losses[2] - losses[1] * 3.).abs() <= 1.);
    assert_eq!(losses[3], 12000.);
    println!("DAMAGE w132 blast {impulse:?} ram {losses:?}");
}

#[test]
fn wave133_special_inventory() {
    use crate::{WeaponClass::*, weapons::Projectile};
    let mut snapshots = Vec::new();
    for incoming in [RadarMissile, IrMissile] {
        let mut sim = wave107_session();
        sim.bots_enabled = true;
        sim.sim_time = 1.5;
        sim.vehicles[0].position.z += 100.;
        let mut bot = wave103_roster().remove(1);
        bot.threats.radar_lock = incoming == RadarMissile;
        bot.threats.ir_lock = incoming == IrMissile;
        let mut shot = Projectile::handgun(88, 1, bot.position + Vec3::Z * 50., -Vec3::Z);
        shot.class = incoming;
        shot.target_vehicle_id = Some(bot.id);
        sim.projectiles.push(shot);
        sim.vehicles.push(bot);
        sim.vehicle_weapons
            .push(vec![weapon108("Machine_Gun", 5, 5., 400., "Front1")]);
        sim.vehicle_specials.push(
            ["NO2", "Flare", "Fire-X", "Chaff", "SuCCLeR"]
                .map(|name| weapon108(name, 5, 1., 0., "Internal"))
                .into(),
        );
        sim.ai_gun_rng = 904946;
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert_eq!(sim.vehicle_weapons[1][0].ammo, 4);
        assert_eq!(sim.vehicles[1].no2_timer, 0.);
        sim.vehicles[1].threats.fire_timer = 3.;
        sim.vehicles[1].rotation = Quat::from_rotation_x(std::f32::consts::PI);
        sim.vehicles[1].overturned = true;
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert!(
            sim.vehicle_specials[1]
                .iter()
                .all(|s| s.ammo == 5 && s.cooldown == 0.)
        );
        assert!(sim.decoys.is_empty());
        // The independent input path can still activate all five classes.
        for i in 0..5 {
            sim.activate_special(1, i, false);
            sim.activate_special(1, i, false);
        }
        assert!(
            sim.vehicle_specials[1]
                .iter()
                .all(|s| s.ammo == 4 && s.cooldown == 2.5)
        );
        assert_eq!(sim.vehicles[1].no2_timer, 5.);
        assert!(sim.vehicles[1].threats.fire_x_timer > 0.);
        assert!(sim.vehicles[1].velocity.y < -13.);
        assert_eq!(
            sim.decoys.iter().map(|d| d.is_flare).collect::<Vec<_>>(),
            [true, false]
        );
        snapshots.push((
            incoming,
            sim.vehicles[1].velocity.y.to_bits(),
            sim.decoys.len(),
        ));
    }
    println!("MISSION w133 specials {snapshots:?}");
}

#[test]
fn wave133_pursuit_mine() {
    let mut outcomes = Vec::new();
    for velocity in [Vec3::Z * 7.99, -Vec3::Z * 8., Vec3::X * 8., Vec3::Z * 8.] {
        let mut sim = wave107_session();
        sim.vehicle_weapons[0] = vec![weapon108("Mine_Dropper", 20, 1., 7500., "Dropper1")];
        sim.vehicle_weapons[0][0].class = crate::WeaponClass::DropperMine;
        sim.vehicles[0].velocity = velocity;
        let mut enemy = wave103_roster().remove(1);
        enemy.position.z -= 20.;
        enemy.velocity = Vec3::Z * 4.;
        sim.effects_rng = crate::vehicle::RETAIL_SEED;
        sim.fire_bot_weapons(0, &enemy, Default::default(), false);
        outcomes.push((sim.hazards.len(), sim.vehicle_weapons[0][0].ammo));
    }
    assert_eq!(outcomes, [(0, 20), (0, 20), (1, 19), (1, 19)]);
    println!("MISSION w133 mines {outcomes:?}");
}

#[test]
fn wave133_breakaway_contacts() {
    let mut impulses = Vec::new();
    for (window, speed) in [(true, 0.), (true, 0.5), (false, 25.), (true, 25.)] {
        let mut sim = wave107_session();
        let car = &mut sim.vehicles[0];
        car.spec.mass_kg = 1500.;
        car.spec.cg_local.x = 0.;
        car.velocity = Vec3::Z * speed;
        let mut pane = wave120_glass(
            133,
            car.position + Vec3::Y + Vec3::Z * (car.spec.bbox_max.z - 0.15),
        );
        pane.is_window = window;
        pane.half_extents = Vec3::new(4., 2., 0.2);
        pane.hp = 100_000.;
        sim.world.breakables.push(pane);
        let before = (car.velocity, car.angular_velocity, car.armor, car.internal);
        sim.world.drive_through(car, &mut sim.events);
        sim.world.drive_through(car, &mut sim.events);
        assert_eq!(
            before,
            (car.velocity, car.angular_velocity, car.armor, car.internal)
        );
        assert_eq!(sim.events.len(), 1);
        assert!(sim.world.breakables[0].broken);
        let j = sim.world.breakables[0].impact_velocity;
        let expected = if window {
            1.2 * (speed + 0.15)
        } else {
            1.5 * (speed + 0.4)
        };
        assert!((j + Vec3::Z * (expected * 1500.)).length() < 0.1, "{j:?}");
        impulses.push(j.z.to_bits());
    }
    let mut sim = wave107_session();
    let car = &mut sim.vehicles[0];
    let mut pane = wave120_glass(
        134,
        car.position + Vec3::Y + Vec3::Z * (car.spec.bbox_max.z - 0.15),
    );
    pane.half_extents = Vec3::new(4., 2., 0.2);
    sim.world.breakables.push(pane);
    car.velocity = -Vec3::Z * 0.15;
    sim.world.drive_through(car, &mut sim.events);
    car.velocity = Vec3::Z * 25.;
    car.position.y += 5.;
    sim.world.drive_through(car, &mut sim.events);
    assert!(!sim.world.breakables[0].broken && sim.events.is_empty());
    println!("DAMAGE w133 breakaway {impulses:?}");
}

#[test]
fn wave133_solid_face_and_flame() {
    let mut sim = wave107_session();
    let car = &sim.vehicles[0];
    let corners = car.chassis_corners();
    let front = corners[2].z;
    let face = Vec3::new(car.position.x, car.position.y, front);
    sim.world
        .breakable_boxes
        .insert(133, vec![super::wave66::wall(face, 4., 0.25)]);
    let (n, p) = sim
        .world
        .structure_contact(133, car.position, &corners, -Vec3::Z)
        .unwrap();
    assert_eq!(n, -Vec3::Z);
    let center = (corners[2] + corners[7]) * 0.5;
    assert!((p - center.with_z(front - 0.25)).length() < 1e-4);
    assert!(
        sim.world
            .structure_contact(134, car.position, &corners, n)
            .is_none()
    );
    let slot = weapon108("Flame_Thrower", 12, 1000., 1200., "Front1");
    let tip = slot.muzzle(car, Vec3::Z, &sim.world) + Vec3::Z * 14. - Vec3::Y * 0.3;
    assert_eq!(sim.emitters.flame_tip(&slot, car, &sim.world), None);
    let car = &mut sim.vehicles[0];
    car.position.x += 2.;
    sim.emitters.begin_tick(FIXED_DT);
    assert_eq!(sim.emitters.flame_tip(&slot, car, &sim.world), Some(tip));
    sim.emitters.begin_tick(FIXED_DT);
    assert_eq!(
        sim.emitters.flame_tip(&slot, car, &sim.world),
        Some(tip + Vec3::X)
    );
    println!("DAMAGE w133 solid {n:?} {p:?} flame {tip:?}");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave134_banks() {
    use crate::WeaponClass::*;
    let Some(retail) = crate::tests::load_test_session_mode("t03", crate::GameMode::Scored, false)
    else {
        return;
    };
    // valon998.vdf order, plus one cut item and a passive armor entry.
    let mut text =
        String::from("Vehicle_Object\nVehicle_Data {\nChassis = cfwagonn.cdf\nSpecials {\n");
    for (i, name) in [
        "Acid-X_Special_1",
        "NO2_Special_1",
        "NO2_Special_1",
        "NO2_Special_1",
        "Chaff_Special_1",
        "Flare_Special_1",
        "Armor",
    ]
    .iter()
    .enumerate()
    {
        text.push_str(&format!("Special{i} {{\nName = {name}\n}}\n"));
    }
    text.push_str("}\n}");
    let vdf = i82_formats::ascii::parse_vdf(&text).unwrap();
    let (_, slots, _) = retail.catalog.build_loadout(&vdf, false);
    let banks: Vec<_> = slots.iter().map(|s| (s.class, s.max_ammo)).collect();
    assert_eq!(
        banks,
        [
            (SpecialChaff, 5),
            (SpecialFlare, 5),
            (SpecialNo2, 15),
            (SpecialAcidX, 5)
        ]
    );
    let mut sim = wave107_session();
    sim.vehicle_specials[0] = slots;
    let mut cmd = PlayerCommand {
        use_special_slot: Some(2),
        ..Default::default()
    };
    for _ in 0..119 {
        sim.step(FIXED_DT, &cmd);
    }
    assert_eq!(sim.vehicle_specials[0][2].ammo, 15);
    cmd.vehicle.use_special = true;
    sim.step(FIXED_DT, &cmd);
    assert_eq!(sim.selected_special, 0);
    assert_eq!(
        sim.vehicle_specials[0]
            .iter()
            .map(|s| s.ammo)
            .collect::<Vec<_>>(),
        [4, 5, 14, 5]
    );
    for _ in 0..199 {
        sim.step(FIXED_DT, &cmd);
    }
    assert_eq!(sim.vehicle_specials[0][2].ammo, 14);
    sim.step(FIXED_DT, &cmd);
    assert_eq!(sim.vehicle_specials[0][2].ammo, 13);
    // Empty Flare retains key 8. A manual cycle skips it for NO2.
    sim.vehicle_specials[0][1].ammo = 0;
    cmd.vehicle.use_special = false;
    cmd.use_special_slot = Some(1);
    cmd.cycle_special = true;
    sim.step(FIXED_DT, &cmd);
    assert_eq!(sim.selected_special, 2);
    assert_eq!(sim.vehicle_specials[0][1].cooldown, 2.5);
    let slots = &mut sim.vehicle_specials[0];
    for slot in &mut *slots {
        slot.ammo = 0;
    }
    let selection = &mut sim.vehicles[0].special_banks;
    assert_eq!(selection.select(slots, 2, true, 0.), 3);
    slots[0].ammo = 1;
    assert_eq!(selection.select(slots, 3, false, 0.8), 3);
    assert_eq!(selection.select(slots, 3, false, FIXED_DT), 0);
    println!(
        "MISSION w134 banks {banks:?} {} {:?}",
        sim.selected_special,
        slots
            .iter()
            .map(|s| s.cooldown.to_bits())
            .collect::<Vec<_>>()
    );
}

#[test]
fn wave134_roll_and_impact() {
    use crate::pedestrian::PedestrianInput;
    let mut world = parked_session().world;
    world.water_level = 10.;
    let mut rows = Vec::new();
    for (left, expected) in [(true, 2.48465), (false, -3.02867)] {
        let mut ped = PedestrianState {
            position: Vec3::new(100., 0., 100.),
            ..Default::default()
        };
        let input = PedestrianInput {
            roll_left: left,
            roll_right: true,
            ..Default::default()
        };
        ped.step(input, &world, FIXED_DT);
        assert!((ped.velocity.x - expected).abs() < 0.0001);
        let mut hit = ped.clone();
        let mut car = wave103_roster().remove(1);
        hit.position = car.position + Vec3::new(0., car.spec.cg_local.y - 0.85, 3.);
        car.velocity.z = 12.5;
        assert_eq!(hit.car_impact(&mut car), Some((0., false)));
        car.velocity.z = 15.;
        car.angular_velocity = Vec3::ZERO;
        hit.velocity.z = 0.;
        assert_eq!(hit.car_impact(&mut car), Some((480., false)));
        let mut ticks = 1;
        while ped.roll_timer > 0. {
            ped.step(input, &world, FIXED_DT);
            ticks += 1;
            assert!(ticks < 130);
        }
        assert_eq!(ticks, 124);
        assert!(!ped.swimming && ped.grounded && ped.health == 100.);
        rows.push((ticks, ped.position.x.to_bits()));
        ped.step(input, &world, FIXED_DT);
        assert!(ped.roll_timer > 0.);
    }
    println!("MISSION w134 rolls {rows:?}");
}

#[test]
fn wave134_damage_routes() {
    use crate::weapons::{Projectile, apply_projectile_hit};
    let mut results = Vec::new();
    for dir in [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z] {
        let mut car = wave103_roster().remove(1);
        car.armor = 6.;
        car.spec.max_internal = 10000.;
        car.internal = 10000.;
        let at = car.position + dir;
        let shot = Projectile::handgun(1, 1, at, -dir);
        assert_eq!(shot.remaining_life * shot.velocity.length(), 150.);
        apply_projectile_hit(
            &shot,
            at,
            Some(0),
            std::slice::from_mut(&mut car),
            &mut vec![],
            &mut vec![],
        );
        assert_eq!(
            (car.armor, car.internal, car.wheel_blown),
            (0., 9996., [false; 4])
        );
        assert!(car.apply_damage(10246., 0));
        assert_eq!(car.internal, -250.);
        results.push(car.handgun_roll().to_bits());
    }
    assert!(results.iter().all(|r| *r == results[0]));
    println!("DAMAGE w134 six directions {results:?}");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave135_inventory() {
    use crate::{WeaponClass::*, weapons::linked_weapon_mask};
    let Some(retail) = crate::tests::load_test_session_mode("t03", crate::GameMode::Scored, false)
    else {
        return;
    };
    // a02car.vdf with passive and out-of-group entries interleaved.
    let mut text =
        String::from("Vehicle_Object\nVehicle_Data {\nChassis = cfwagonn.cdf\nWeapons {\n");
    for (mount, name) in [
        ("Bumper", "Carbide_Cutters"),
        ("Front", "Light_Machine_Gun"),
        ("Front", "Light_Machine_Gun"),
        ("Top", "Rocket_Launcher"),
        ("Top_Turret", "Turreted_Cannon"),
        ("Dropper1", "Mine_Dropper"),
        ("Back2", "Heavy_Machine_Gun"),
        ("Bumper", "Structo_Bumper"),
    ] {
        text.push_str(&format!("{mount} {{\nName = {name}\n}}\n"));
    }
    text.push_str("}\nShields {\nIntSpace1 {\nName = Energy_Shielding\n}\n}\n}");
    let def = i82_formats::ascii::parse_vdf(&text).unwrap();
    let (slots, _, damage) = retail.catalog.build_loadout(&def, false);
    assert!(damage > 0.);
    let order: Vec<_> = slots.iter().map(|w| w.class).collect();
    assert_eq!(order, [Slug, Slug, Cannon, Slug, Rocket, DropperMine]);
    assert_eq!(linked_weapon_mask(&slots, 2, true), 7);
    assert_eq!(linked_weapon_mask(&slots, 3, true), 8);
    assert_eq!(linked_weapon_mask(&slots, 1, false), 2);
    let mut sim = wave107_session();
    sim.vehicle_weapons[0] = slots;
    let before: Vec<_> = sim.vehicle_weapons[0].iter().map(|w| w.ammo).collect();
    let mut cmd = PlayerCommand {
        fire_hardpoint: Some(4),
        fire_hardpoints: 0b1110_0001,
        ..Default::default()
    };
    cmd.vehicle.fire = true;
    sim.step(FIXED_DT, &cmd);
    let spent: Vec<_> = sim.vehicle_weapons[0]
        .iter()
        .zip(before)
        .map(|(w, n)| n - w.ammo)
        .collect();
    assert_eq!(spent, [1, 1, 1, 0, 1, 1]);
    assert_eq!(sim.selected_weapon, 0);
    sim.step(
        FIXED_DT,
        &PlayerCommand {
            cycle_weapon: true,
            toggle_group_weapons: true,
            ..Default::default()
        },
    );
    assert_eq!(sim.selected_weapon, 3);
    assert!(!sim.weapons_grouped);
    println!(
        "MISSION w135 inventory {order:?} {spent:?} {}",
        sim.selected_weapon
    );
}

#[test]
fn wave135_empty_group() {
    use crate::weapons::{WeaponSelection, linked_weapon_mask};
    let mut slots = vec![
        weapon108("CHIP_Launcher", 2, 1., 0., "Front"),
        weapon108("HaVIK_Launcher", 2, 1., 0., "Top"),
        weapon108("MaGMA_Launcher", 2, 1., 0., "Top"),
        weapon108("Rocket_Launcher", 2, 1., 0., "Front"),
        weapon108("Mortar", 2, 1., 0., "Top"),
    ];
    let mut state = WeaponSelection::default();
    assert_eq!(linked_weapon_mask(&slots, 0, true), 7);
    for i in [0, 1, 3] {
        slots[i].ammo = 0;
    }
    state.update(&slots, false, false, 1.);
    assert_eq!(state.selected, 0);
    slots[2].ammo = 0;
    state.update(&slots, false, false, 0.8);
    assert_eq!(state.selected, 0);
    state.update(&slots, false, false, FIXED_DT);
    assert_eq!(state.selected, 4);
    state.update(&slots, true, false, 0.);
    assert_eq!(state.selected, 0);
    slots[4].ammo = 0;
    state.update(&slots, false, false, 1.);
    assert_eq!(state.selected, 0);
    state.update(&slots, true, false, 0.);
    assert_eq!(state.selected, 3);
    state.update(&slots, true, true, 0.);
    assert_eq!(state.selected, 4);
    state.update(&slots, true, false, 0.);
    state.update(&slots, true, false, 0.);
    assert_eq!(state.selected, 1);
    println!("MISSION w135 empty {} {}", state.selected, state.linked);
}

#[test]
fn wave135_targets() {
    let mut sim = wave107_session();
    sim.vehicles = wave103_roster();
    sim.vehicles[1].position.z += 150.;
    sim.vehicles[2].position.z += 10.;
    sim.vehicles[3].position.z += 60.;
    sim.vehicle_weapons[0] = vec![weapon108("Radar_Missile", 5, 1., 500., "Front")];
    sim.auto_target(FIXED_DT, false);
    assert_eq!(sim.target_lock.targeted_vehicle_id, Some(4));
    sim.update_target_lock(1.);
    sim.cycle_target(Some(false));
    assert_eq!(sim.target_lock.targeted_vehicle_id, Some(2));
    assert_eq!(sim.target_lock.lock_progress, 0.);
    sim.update_target_lock(1.);
    sim.vehicles[3].mission_hidden = true;
    sim.cycle_target(Some(false));
    assert_eq!(sim.target_lock.lock_progress, 0.5);
    sim.cycle_target(Some(true));
    assert_eq!(sim.target_lock.targeted_vehicle_id, Some(3));
    sim.vehicles[1].engine_running = false;
    sim.cycle_target(Some(false));
    assert_eq!(sim.target_lock.targeted_vehicle_id, Some(3));
    sim.vehicles[2].destroyed = true;
    sim.update_target_lock(FIXED_DT);
    assert_eq!(sim.target_lock.targeted_vehicle_id, None);
    sim.target_idle = 0.;
    sim.auto_target(1.8, true);
    assert!(!sim.target_view_expired);
    sim.auto_target(1.2, true);
    assert!(!sim.target_view_expired);
    sim.auto_target(FIXED_DT, true);
    assert!(sim.target_view_expired);
    sim.vehicles[1].engine_running = true;
    sim.vehicles[1].team = 1;
    sim.local_peer_id = Some(10);
    sim.match_team_count = 0;
    sim.auto_target(1.8, true);
    assert_eq!(sim.target_lock.targeted_vehicle_id, None);
    sim.auto_target(FIXED_DT, true);
    assert_eq!(sim.target_lock.targeted_vehicle_id, Some(2));
    sim.update_target_lock(1.);
    sim.vehicle_weapons[0][0].mount = "Top".into();
    sim.update_target_lock(1.);
    assert!(sim.target_lock.locked);
    sim.vehicle_weapons[0][0] = weapon108("Turreted_LARS_Uplink", 5, 1., 500., "Top_Turret");
    sim.update_target_lock(2.);
    assert!(!sim.target_lock.locked);
    assert_eq!(sim.target_lock.targeted_vehicle_id, Some(2));
    println!("MISSION w135 targets {:?}", sim.target_lock);
}

#[test]
fn wave135_seekers() {
    use crate::{
        WeaponClass::*,
        weapons::{guide_missile, seeker_warnings},
    };
    let mut sim = wave107_session();
    let mut target = wave103_roster().remove(1);
    target.position += Vec3::new(40., 0., 100.);
    sim.vehicle_weapons[0] = vec![
        weapon108("IR_Missile", 3, 1., 500., "Front"),
        weapon108("Radar_Missile", 3, 1., 500., "Top"),
    ];
    assert!(!sim.update_bot_lock(0, Some(&target), 2.));
    assert_eq!(sim.vehicles[0].bot_lock_progress, 0.);
    target.position.x -= 40.;
    assert!(sim.update_bot_lock(0, Some(&target), 2.));
    sim.fire_bot_weapons(0, &target, Default::default(), true);
    assert_eq!(sim.projectiles.len(), 2);
    assert_eq!(sim.projectiles[0].target_vehicle_id, Some(2));
    assert_eq!(sim.projectiles[1].target_vehicle_id, None);
    sim.vehicle_weapons[0][0].ammo = 0;
    assert!(!sim.update_bot_lock(0, Some(&target), 0.5));
    assert_eq!(sim.vehicles[0].bot_lock_progress, 0.25);
    assert_eq!(sim.vehicles[0].bot_seeker, Some(RadarMissile));
    target.engine_running = false;
    let mut p = super::wave67::shot(target.position - Vec3::Z * 30., Vec3::Z, RadarMissile, 200.);
    p.target_vehicle_id = Some(2);
    guide_missile(&mut p, FIXED_DT, std::slice::from_mut(&mut target), &[]);
    assert_eq!(p.target_vehicle_id, Some(2));
    target.spec.shields.radar_shield = true;
    target.spec.shields.heat_shield = true;
    guide_missile(&mut p, FIXED_DT, std::slice::from_mut(&mut target), &[]);
    assert_eq!(p.target_vehicle_id, None);
    assert_eq!(target.shield_flash_timers, [0.; 7]);
    let mut events = Vec::new();
    seeker_warnings(&mut target, [1, 2], &mut events);
    assert_eq!(&target.shield_flash_timers[..2], &[2.5, 0.]);
    assert_eq!(events.len(), 1);
    target.engine_running = true;
    target.threats.magma_beacon_timer = 8.;
    sim.vehicles.push(target);
    sim.target_lock.targeted_vehicle_id = Some(2);
    sim.selected_weapon = 1;
    sim.update_target_lock(2.);
    assert!(sim.target_lock.shielded && sim.target_lock.locked);
    let mut radar = sim.vehicle_weapons[0][1].clone();
    radar.cooldown = 0.;
    assert!(sim.emitters.fire(
        &mut radar,
        &sim.vehicles[0],
        Some(&sim.vehicles[1]),
        true,
        &sim.world,
        &mut sim.next_id,
        &mut sim.projectiles,
        &mut sim.hazards,
        &mut sim.events
    ));
    assert_eq!(sim.projectiles.last().unwrap().target_vehicle_id, Some(2));
    println!(
        "DAMAGE w135 seekers {:?} {:?}",
        sim.target_lock, sim.vehicles[1].shield_flash_timers
    );
}

#[test]
fn wave136_melee_replacement() {
    use crate::world::SpawnPoint;
    for (on_foot, automatic) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut sim = wave107_session();
        sim.bots_enabled = true;
        sim.mp_auto_respawn = automatic;
        sim.sim_time = 10.;
        let spawn = Vec3::new(130., 0., 120.);
        sim.world.spawn_points = vec![
            SpawnPoint {
                position: spawn + Vec3::X * 20.,
                rotation: Quat::IDENTITY,
                team: 1,
            },
            SpawnPoint {
                position: spawn,
                rotation: Quat::IDENTITY,
                team: 0,
            },
        ];
        sim.vehicle_weapons[0].push(weapon108("Rocket_Launcher", 4, 1., 100., "Top2"));
        sim.vehicle_specials[0].push(weapon108("Flare_Special_1", 5, 1., 0., "Special2"));
        sim.weapons_grouped = false;
        sim.selected_special = 1;
        sim.selected_weapon = 1;
        sim.pedestrian.max_health = 137.;
        let car = &mut sim.vehicles[0];
        car.weapon_selection.selected = 1;
        car.weapon_selection.linked = false;
        car.special_banks.selected = 1;
        car.shield_flash_timers.fill(8.);
        car.attach_havik();
        car.attach_havik();
        car.attach_magma(car.position);
        car.threats.paint_control_timer = 10.;
        car.wheel_blown.fill(true);
        car.internal_damage.brakes = 1.;
        if on_foot {
            car.is_player = false;
            car.occupied = false;
            sim.player_control = ControlMode::OnFoot;
            sim.apply_remote_damage(2, 500., None);
            assert_eq!(sim.pedestrian.health, 0.);
            assert_eq!(sim.player_control, ControlMode::OnFoot);
        } else {
            car.destroy();
        }
        let mut cmd = PlayerCommand::default();
        if !automatic {
            for tick in 0..400 {
                let events = sim.step(FIXED_DT, &cmd);
                let died = events
                    .iter()
                    .any(|e| matches!(e, SimEvent::VehicleDestroyed { .. }));
                // A death between ticks is delivered by the next one, and only once.
                assert_eq!(died, on_foot && tick == 0);
                assert!(sim.vehicles[0].regen.is_none());
            }
            assert_eq!(sim.player_control == ControlMode::OnFoot, on_foot);
            cmd.vehicle.fire = !on_foot;
            cmd.pedestrian.fire_handgun = on_foot;
        }
        let now = f64::from(sim.sim_time) + sim.special_time_residual;
        assert!(
            sim.vehicles[0]
                .special_banks
                .try_use(&mut sim.vehicle_specials[0][0], now)
                .is_some_and(|used| used)
        );
        for w in sim.vehicle_weapons[0]
            .iter_mut()
            .chain(&mut sim.vehicle_specials[0])
        {
            w.ammo = 0;
            w.cooldown = 8.;
            w.recharge_accum = 0.4;
            w.turret_yaw = 0.5;
            w.turret_pitch = -0.3;
        }
        for tick in 0..=123 {
            sim.step(FIXED_DT, &cmd);
            cmd = PlayerCommand::default();
            let car = &sim.vehicles[0];
            if tick < 123 {
                let request = car.regen.as_ref().unwrap();
                assert_eq!((request.spawn, request.sends), (Some(1), 1 + tick / 41));
                assert_eq!(car.mission_hidden, on_foot);
                assert!(!car.is_active());
                if on_foot {
                    assert_eq!(sim.pedestrian.health, 0.);
                }
            }
        }
        let car = &sim.vehicles[0];
        assert_eq!(car.position.with_y(0.), spawn);
        assert!(car.is_active() && car.engine_running && car.is_player);
        assert_eq!((car.gear, car.ignition_delay()), (0, 1.));
        assert_eq!(
            (car.armor, car.internal),
            (car.spec.max_armor, car.spec.max_internal)
        );
        assert_eq!((car.havik_count(), car.internal_damage.brakes), (0, 0.));
        assert_eq!(car.threats.paint_control_timer, 0.);
        assert_eq!(car.threats.magma_beacon_timer, 0.);
        assert_eq!(car.shield_flash_timers, [0.; 7]);
        assert_eq!(car.wheel_blown, [false; 4]);
        assert_eq!(sim.pedestrian.health, 137.);
        assert_eq!(
            (
                sim.selected_weapon,
                sim.selected_special,
                sim.weapons_grouped
            ),
            (0, 0, true)
        );
        assert_eq!(sim.target_lock.targeted_vehicle_id, None);
        for slot in sim.vehicle_weapons[0]
            .iter()
            .chain(&sim.vehicle_specials[0])
        {
            assert_eq!(slot.ammo, slot.max_ammo);
            assert_eq!(
                (
                    slot.cooldown,
                    slot.recharge_accum,
                    slot.turret_yaw,
                    slot.turret_pitch
                ),
                (0., 0., 0., 0.)
            );
        }
        sim.activate_special(0, 0, false);
        assert_eq!(sim.vehicle_specials[0][0].ammo, 4);
        let armor = sim.vehicles[0].armor;
        sim.vehicles[0].apply_damage(1., 0);
        assert_eq!(sim.vehicles[0].armor, armor - 1.);
        println!(
            "MISSION w136 replacement {on_foot} {automatic} {:?} {} {}",
            sim.vehicles[0].position, sim.vehicles[0].armor, sim.vehicle_specials[0][0].ammo
        );
    }
}

#[test]
fn wave136_manual_inventory() {
    let mut sim = wave107_session();
    sim.target_lock.targeted_vehicle_id = Some(99);
    sim.target_lock.locked = true;
    sim.target_idle = 7.;
    sim.lock_seeker = Some(crate::WeaponClass::IrMissile);
    sim.vehicle_weapons[0][0].ammo = 0;
    sim.vehicle_specials[0][0].ammo = 0;
    sim.respawn_player_vehicle();
    assert_eq!(sim.target_lock.targeted_vehicle_id, None);
    assert!(!sim.target_lock.locked && sim.lock_seeker.is_none());
    assert_eq!(sim.target_idle, 0.);
    assert_eq!(sim.vehicle_weapons[0][0].ammo, 50);
    let slot = &mut sim.vehicle_specials[0][0];
    assert_eq!((slot.ammo, slot.cooldown), (5, 1.5));
    let banks = &mut sim.vehicles[0].special_banks;
    assert_eq!(banks.try_use(slot, 1.5_f64.next_down()), None);
    assert_eq!(banks.try_use(slot, 1.5), Some(true));
    println!("MISSION w136 stamps {} {}", slot.ammo, slot.cooldown);
}

#[test]
fn wave136_contact_routes() {
    use crate::vehicle::{resolve_vehicle_pair, step_vehicle};
    let mut sim = wave107_session();
    let base = sim.vehicles[0].position;
    let mut panel = wave120_glass(136, base + Vec3::Z * 2.96);
    panel.is_window = false;
    panel.hp = 10000.;
    panel.max_hp = panel.hp;
    sim.world
        .breakable_boxes
        .insert(136, vec![super::wave66::wall(panel.center, 4., 0.1)]);
    sim.world.breakables.push(panel);
    let [plain, armored] = [false, true].map(|bumper| {
        let mut car = sim.vehicles[0].clone();
        car.spec.has_front_bumper = bumper;
        car.velocity.z = 25.;
        let before = car.armor;
        let hit = step_vehicle(&mut car, Default::default(), &sim.world, FIXED_DT);
        (
            before - car.armor,
            hit.structure_hit.unwrap().1,
            car.velocity.z,
        )
    });
    assert!(plain.0 > 0. && (armored.0 - 0.2 * plain.0).abs() < 0.002);
    assert_eq!((armored.1, armored.2), (3. * plain.1, plain.2));
    let mut car = sim.vehicles[0].clone();
    car.spec.has_carbide_cutters = true;
    car.contact_damage_bonus = 10400.;
    for (name, x) in [("bumpl", 0.55), ("bumpr", -0.55)] {
        car.spec
            .weapon_hardpoints
            .push((name.into(), Vec3::new(x, 0.6, 2.5)));
    }
    let mut target = wave103_roster().remove(1);
    target.position.z += 5.5;
    for _ in 0..2 {
        assert_eq!(
            resolve_vehicle_pair(&mut car, &mut target),
            Some((0., 0., 260.))
        );
    }
    assert_eq!(target.spec.max_armor - target.armor, 520.);
    sim.vehicles[0] = car;
    sim.resolve_vehicle_collisions(FIXED_DT);
    let panel = &sim.world.breakables[0];
    assert_eq!(panel.max_hp - panel.hp, 260.);
    assert_eq!(sim.vehicles[0].dart_sounds().last(), Some("wcarbcut.wav"));
    println!(
        "DAMAGE w136 ram {plain:?} {armored:?} cuts {} {}",
        target.armor, panel.hp
    );
}

#[test]
fn wave137_boarding_starter() {
    use crate::{VehicleInput, step_vehicle};
    let world = parked_session().world;
    let idle = VehicleInput::default();
    let toggle = VehicleInput {
        toggle_engine: true,
        ..idle
    };
    for (damage, ticks) in [(0., 81), (1., 240)] {
        let mut car = wave103_roster().remove(0);
        assert!(car.engine_running && car.ignition_delay() == 0.);
        car.occupied = false;
        step_vehicle(&mut car, idle, &world, FIXED_DT);
        assert!(!car.engine_running);
        car.internal_damage.engine = damage;
        car.no2_timer = 5.;
        car.seat_driver(true, None);
        let running = damage == 0.;
        assert_eq!(car.engine_running, running);
        assert_eq!(car.ignition_delay(), if running { 1. } else { 3. });
        let rpm = car.rpm;
        for tick in 1..=ticks {
            step_vehicle(&mut car, toggle, &world, FIXED_DT);
            assert_eq!(car.ignition_delay() > 0., tick < ticks);
            assert_eq!(
                (car.engine_running, car.rpm, car.no2_timer),
                (running, rpm, 5.)
            );
            assert_eq!(car.contact_sample.axle_drive, 0.);
        }
        step_vehicle(&mut car, toggle, &world, FIXED_DT);
        assert!(!car.engine_running);
        assert_eq!(
            car.ignition_delay(),
            if running { 0. } else { 3. - FIXED_DT }
        );
        println!(
            "MISSION w137 starter {running} {ticks} {} {}",
            car.ignition_delay(),
            car.no2_timer
        );
    }
    let mut live = wave103_roster().remove(0);
    assert_eq!(live.gear, 0);
    live.gear = 3;
    live.seat_driver(true, None);
    assert!(live.engine_running && live.ignition_delay() == 0.);
    step_vehicle(&mut live, toggle, &world, FIXED_DT);
    assert!(!live.engine_running);
    assert_eq!(
        (live.gear, live.rpm, live.contact_sample.axle_drive),
        (3, 997.5, 0.)
    );
    step_vehicle(&mut live, toggle, &world, FIXED_DT);
    assert!(live.engine_running && live.ignition_delay() == 1. - FIXED_DT);
    assert_eq!((live.gear, live.rpm), (3, 997.5));
    let mut live = wave103_roster().remove(0);
    live.attach_havik();
    live.seat_driver(true, None);
    assert!(!live.engine_running && live.ignition_delay() == 0.);
}

#[test]
fn wave137_replacement_target() {
    use crate::world::SpawnPoint;
    for offset in [40., 300.] {
        let mut sim = wave107_session();
        let mut target = wave103_roster().remove(1);
        target.position.z += 40.;
        sim.vehicles.push(target);
        // Freeze the target horizontally so suspension settling cannot
        // move the strict 300 m boundary during the reservation.
        sim.remote_vehicle_ids.push(2);
        sim.vehicle_weapons.push(vec![]);
        sim.vehicle_specials.push(vec![]);
        sim.world.spawn_points = vec![SpawnPoint {
            team: 0,
            position: sim.vehicles[1].position + Vec3::Z * offset,
            rotation: Quat::IDENTITY,
        }];
        sim.mp_auto_respawn = true;
        sim.target_lock.targeted_vehicle_id = Some(2);
        sim.target_lock.locked = true;
        sim.vehicles[0].destroy();
        for _ in 0..=123 {
            sim.step(FIXED_DT, &PlayerCommand::default());
        }
        let car = &sim.vehicles[0];
        assert!(car.is_active() && car.engine_running);
        assert_eq!((car.gear, car.ignition_delay()), (0, 1.));
        assert_eq!(
            sim.target_lock.targeted_vehicle_id,
            (offset < 300.).then_some(2)
        );
        assert!(!sim.target_lock.locked && sim.target_lock.lock_progress == 0.);
        println!(
            "MISSION w137 placed {offset} {:?} {}",
            sim.target_lock.targeted_vehicle_id,
            car.ignition_delay()
        );
    }
}

#[test]
fn wave137_free_reverse() {
    use crate::{VehicleInput, step_vehicle};
    let mut sim = wave107_session();
    let base = sim.vehicles[0].position;
    deck(&mut sim.world, base, Quat::IDENTITY);
    let reverse = VehicleInput {
        brake: 1.,
        ..Default::default()
    };
    for gear in [-1, 0, 1, 3] {
        let mut car = sim.vehicles[0].clone();
        car.gear = gear;
        car.grounded = false;
        step_vehicle(&mut car, reverse, &sim.world, FIXED_DT);
        assert_eq!(
            (car.gear, car.rpm, car.reverse_direction),
            (gear, 1247.5, true)
        );
        let drive = car.contact_sample.axle_drive;
        assert_eq!(drive < 0., gear != 0);
        car.grounded = true;
        car.skidding = false;
        step_vehicle(&mut car, VehicleInput::default(), &sim.world, FIXED_DT);
        assert_eq!(car.gear, -1);
        println!(
            "DAMAGE w137 reverse {gear} {:08x} {:08x}",
            drive.to_bits(),
            car.rpm.to_bits()
        );
    }
}

#[test]
fn wave137_mount_launch() {
    let mut sim = wave107_session();
    // t14bnk02.vdf repeats Left. Also exercise the mirrored allocation,
    // including the two-sockets-per-side limit.
    let vdf = i82_formats::ascii::parse_vdf(
        "Bunker_Object\nVehicle_Data {\nChassis = aaebnkr1.cdf\nWeapons {\n\
         Left {\nName = Flame_Thrower\n}\nLeft {\nName = Cutting_Laser\n}\n\
         Right {\nName = Flame_Thrower\n}\nRight {\nName = Cutting_Laser\n}\n\
         Left {\nName = Flame_Thrower\n}\n}\n}",
    )
    .unwrap();
    let mut catalog = crate::weapons::WeaponCatalog::default();
    for id in ["Flame_Thrower", "Cutting_Laser"] {
        catalog.by_id.insert(
            id.to_ascii_lowercase(),
            i82_formats::ascii::WeaponDef {
                id: id.into(),
                ..Default::default()
            },
        );
    }
    let (slots, _, _) = catalog.build_loadout(&vdf, false);
    assert_eq!(slots.len(), 4);
    let mut bunker = sim.vehicles[0].spec.clone();
    bunker.locomotion = crate::vehicle::ChassisLocomotion::TurretBunker;
    bunker.weapon_hardpoints = vec![
        ("aae_gnf1".into(), -Vec3::X),
        ("aae_gnf2".into(), Vec3::X),
        ("aae_gnt1".into(), Vec3::Y - Vec3::X),
        ("aae_gnt2".into(), Vec3::Y + Vec3::X),
    ];
    for (side, x) in [("Left", -1.), ("Right", 1.)] {
        for (id, y) in [("Flame_Thrower", 0.), ("Cutting_Laser", 1.)] {
            let slot = slots
                .iter()
                .find(|s| s.id == id && crate::mount_group(&s.mount) == side)
                .unwrap();
            assert!(!slot.turreted);
            assert_eq!(bunker.mount_local(&slot.mount, false), Vec3::new(x, y, 0.));
        }
    }
    let mut target = wave103_roster().remove(1);
    target.position += Vec3::new(10., 20., 30.);
    target.velocity = Vec3::new(60., -50., 100.);
    let carrier = Vec3::new(11., 7., -9.);
    sim.vehicles[0].velocity = carrier;
    let def = i82_formats::ascii::WeaponDef {
        id: "Turreted_Rocket_Launcher".into(),
        yaw_rate: Some(2.),
        pitch_rate: Some(2.),
        max_ammo: 3,
        fire_rate: 2.,
        bullet_velocity: 125.,
        max_range: 500.,
        ..Default::default()
    };
    for mount in ["Front", "Top", "Back2", "Top_Turret#1"] {
        let mut slot = WeaponSlot::from_wdf(&def, mount);
        let turret = mount == "Top_Turret#1";
        assert_eq!(slot.turreted, turret);
        crate::weapons::step_turret_slew(&mut slot, &sim.vehicles[0], Some(&target), FIXED_DT);
        let step = if turret { 0.025 } else { 0. };
        assert_eq!((slot.turret_yaw, slot.turret_pitch), (step, step));
        assert!(fire108(&mut sim, &mut slot, Some(&target)));
        let v = sim.projectiles.pop().unwrap().velocity;
        if !turret {
            assert_eq!(v, Vec3::Z * if mount == "Back2" { -125. } else { 125. });
        } else {
            assert!((v.length() - 125.).abs() < 0.001 && v.y > 3.);
        }
        println!(
            "MISSION w137 mount {mount} {:08x?}",
            v.to_array().map(f32::to_bits)
        );
    }
    let mut mortar = weapon108("Mortar", 5, 1., 3000., "Top");
    assert!(fire108(&mut sim, &mut mortar, Some(&target)));
    let shell = sim.projectiles.pop().unwrap();
    assert_eq!(
        shell.velocity,
        carrier + Vec3::new(0., 0.699_682_95, 0.714_453_46) * 25.
    );
    let mut mine = weapon108("Mine_Dropper", 5, 1., 3000., "Dropper1");
    assert!(fire108(&mut sim, &mut mine, None));
    assert!(sim.projectiles.is_empty());
    let p = sim.hazards[0].position;
    assert_eq!(p.y, sim.world.sample_ground(p).height);
    println!("MISSION w137 mortar {:?} mine {:?}", shell.velocity, p);
}

#[test]
fn wave137_shift_and_immersion() {
    use crate::{VehicleInput, step_vehicle};
    let (mut world, mut car) = super::wave68::crest(0., 0., 0);
    world.mesh_colliders.clear();
    car.spec.wheel_offsets[2].y = 0.5;
    car.reset_at(Vec3::new(160., 0., 160.), Quat::IDENTITY);
    for (differential, throttle, speed) in [(3.538, 0.8, 0x414a_05a3), (3., 1., 0x4209_220d)] {
        car.spec.rear_differential = differential;
        let input = VehicleInput {
            throttle,
            ..Default::default()
        };
        // At the lower speed the rounded RPM is exactly the threshold,
        // but ST(0) is still below it. Check both sides from both gears.
        for (bits, expected) in [(speed, 1), (speed + 1, 2)] {
            let mut samples = vec![];
            for (depth, previous) in [(0.5, 1), (40., 2)] {
                world.water_level = depth;
                let mut v = car.clone();
                v.gear = previous;
                v.velocity.z = f32::from_bits(bits);
                step_vehicle(&mut v, input, &world, FIXED_DT);
                assert_eq!(v.gear, expected);
                assert!(v.in_water && v.engine_running && v.grounded && !v.skidding);
                samples.push((v.velocity, v.rpm, v.contact_sample.axle_drive));
            }
            assert_eq!(samples[0], samples[1]);
            println!("DAMAGE w137 wet {bits:08x} {expected} {:?}", samples[0]);
        }
    }
}

fn police138() -> VehicleState {
    let mut spec = crate::vehicle::VehiclePhysicsSpec::fallback_muscle();
    spec.has_siren = true;
    VehicleState::spawn(
        1,
        1,
        "Patrol",
        true,
        true,
        spec,
        Vec3::new(100., 0., 100.),
        Quat::IDENTITY,
    )
}

#[test]
fn wave138_siren_edges() {
    let mut sim = wave107_session();
    assert_eq!(sim.player_siren(), crate::SirenState::default());
    sim.vehicles[0] = police138();
    let mut horn = PlayerCommand::default();
    horn.vehicle.horn = true;
    let mut key = PlayerCommand::default();
    key.vehicle.toggle_engine = true;
    let siren = sim.player_siren();
    assert!(siren.requested && siren.active && siren.switch);
    for _ in 0..3 {
        sim.step(FIXED_DT, &horn);
        let siren = sim.player_siren();
        assert!(!siren.requested && !siren.active && !siren.switch);
        assert_eq!(sim.hud_snapshot().ignition_delay, 0.);
    }
    // setSiren writes the engine, leaving the driver's switch alone.
    let car = &mut sim.vehicles[0];
    car.request_siren(true, true);
    assert!(car.siren_active() && !car.siren_switch());
    assert_eq!(car.ignition_delay(), 0.5);
    sim.step(FIXED_DT, &key);
    let car = &mut sim.vehicles[0];
    car.request_siren(true, true);
    assert!(car.engine_running);
    assert_eq!(car.ignition_delay(), 0.5 - FIXED_DT);
    // Toggle back to on while already sounding. Immediate still clears +0xf0.
    sim.step(FIXED_DT, &horn);
    assert!(sim.vehicles[0].siren_switch());
    assert_eq!(sim.vehicles[0].ignition_delay(), 0.);
    sim.step(FIXED_DT, &key);
    for i in 1..=81 {
        let car = &sim.vehicles[0];
        assert!(car.siren_on && !car.siren_active() && !car.engine_running);
        assert_eq!(car.ignition_delay() > 0., i < 81);
        sim.step(FIXED_DT, &key);
    }
    let car = &sim.vehicles[0];
    assert!(car.engine_running && car.siren_active());
    assert_eq!(car.ignition_delay(), 0.5 - FIXED_DT);
    println!(
        "MISSION w138 restart {:08x}",
        car.ignition_delay().to_bits()
    );
    sim.step(FIXED_DT, &horn);
    assert!(!sim.vehicles[0].siren_active());
    assert_eq!(sim.vehicles[0].ignition_delay(), 0.);
    sim.step(FIXED_DT, &key);
    let car = &mut sim.vehicles[0];
    car.internal_damage.engine = 1.;
    sim.step(FIXED_DT, &key);
    sim.step(FIXED_DT, &horn);
    let car = &sim.vehicles[0];
    assert!(car.siren_on && !car.siren_active() && !car.engine_running);
    assert_eq!(car.ignition_delay(), 3. - FIXED_DT - FIXED_DT);
    println!("MISSION w138 failed {:08x}", car.ignition_delay().to_bits());
    let mut civilian = wave103_roster().remove(0);
    civilian.request_siren(true, true);
    assert!(civilian.siren_on && !civilian.siren_active());
    assert_eq!(civilian.ignition_delay(), 0.);
}

#[test]
fn wave138_siren_reboard() {
    let world = parked_session().world;
    let mut car = police138();
    car.occupied = false;
    for i in 1..=81 {
        crate::step_vehicle(&mut car, Default::default(), &world, FIXED_DT);
        assert!(!car.engine_running && car.siren_on && !car.siren_active());
        if i == 40 {
            let mut early = car.clone();
            early.seat_driver(true, None);
            assert!(!early.engine_running && early.ignition_delay() == car.ignition_delay());
            println!(
                "MISSION w138 early {:08x}",
                early.ignition_delay().to_bits()
            );
        }
    }
    car.request_siren(false, true);
    car.seat_driver(true, None);
    assert!(car.engine_running && car.siren_on && !car.siren_active());
    assert_eq!(car.ignition_delay(), 1.);
    for i in 1..=41 {
        crate::step_vehicle(&mut car, Default::default(), &world, FIXED_DT);
        assert!(car.siren_active());
        assert_eq!(car.ignition_delay() > 0., i < 41);
    }
    car.request_siren(false, true);
    assert!(!car.siren_active());
    assert_eq!(car.ignition_delay(), 1.);
    println!(
        "MISSION w138 delayed {} {}",
        car.siren_switch(),
        car.ignition_delay()
    );
}

#[test]
fn wave138_switch_retry() {
    use crate::world::SwitchInstance;
    let mut sim = parked_session();
    let origin = sim.pedestrian.position;
    sim.world.switches.push(SwitchInstance {
        prop_id: 42,
        name: "Lever".into(),
        position: origin,
        forward: Vec3::Z,
        is_open_state: false,
        sound: "click".into(),
    });
    let mut pressed = PlayerCommand::default();
    pressed.pedestrian.interact_vehicle = true;
    let mut flips = vec![];
    for i in 0..=32 {
        sim.pedestrian.position = origin;
        sim.pedestrian.yaw = if i == 0 { 0. } else { std::f32::consts::PI };
        if sim
            .step(FIXED_DT, &pressed)
            .iter()
            .any(|e| matches!(e, crate::SimEvent::GateSound{sound,..} if sound == "click"))
        {
            flips.push(i);
        }
    }
    assert_eq!(flips, [16, 32]);
    assert!(!sim.world.is_open("Lever"));
    assert!(sim.world.trigger_gate("lever") && sim.world.is_open("Lever"));
    println!(
        "MISSION w138 switch {flips:?} {}",
        sim.world.is_open("Lever")
    );
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave138_gate_retrigger() {
    let Some(mut sim) = crate::tests::load_test_session_mode("a01", crate::GameMode::Race, false)
    else {
        return;
    };
    let world = &mut sim.world;
    let index = world
        .gates
        .iter()
        .position(|g| g.name.eq_ignore_ascii_case("Gate1"))
        .unwrap();
    let gate = &world.gates[index];
    let leaf = gate.collider_idx.unwrap();
    let id = gate.prop_id;
    assert_eq!(gate.animation_duration, 2.);
    assert!(!world.breakables.iter().any(|p| p.prop_id == id));
    world.damage_direct_prop(id, 1e6, Vec3::ZERO, &mut sim.events);
    assert!(sim.events.is_empty());
    for (dt, open, progress) in [
        (0.5, true, 0.25),
        (0.25, false, 0.875),
        (0.25, true, 0.125),
        (60., true, 1.),
        (2., false, 0.),
    ] {
        if world.is_open("gate1") != open {
            assert!(world.trigger_gate("gate1"));
            assert_eq!(world.gates[index].open_progress, if open { 0. } else { 1. });
        }
        assert!(world.step_gates_and_switches(dt).is_empty());
        assert_eq!(world.gates[index].open_progress, progress);
        assert_eq!(world.is_open("gate1"), open);
        assert_eq!(world.mesh_colliders[leaf].active, progress <= 0.4);
        assert!(
            world
                .mesh_colliders
                .iter()
                .enumerate()
                .any(|(i, m)| i != leaf && m.prop_id == Some(id) && m.active)
        );
        println!(
            "MISSION w138 gate {open} {progress} {}",
            world.mesh_colliders[leaf].active
        );
    }
    let mut mall =
        crate::tests::load_test_session_mode("m03", crate::GameMode::KillFest, false).unwrap();
    assert_eq!(mall.world.gates.len(), 12);
    let solids = |w: &crate::world::SimWorld| {
        w.mesh_colliders
            .iter()
            .filter(|m| m.name == "a_mldpt3.stf" && m.active)
            .count()
    };
    assert_eq!(solids(&mall.world), 3);
    assert!(mall.world.trigger_gate("jumpshop"));
    mall.world.step_gates_and_switches(10.);
    assert!(mall.world.is_open("jumpshop"));
    assert_eq!(solids(&mall.world), 3);
}

#[test]
fn wave138_weather_flight() {
    use i82_formats::ascii::WeatherKind::*;
    let mut control = Option::None;
    for kind in [None, Windy, Raining, Snowing, Thunderstorm, Bugs] {
        let mut sim = wave107_session();
        sim.world.weather = kind;
        assert_eq!(
            sim.world.rain_effects(),
            matches!(kind, Raining | Thunderstorm)
        );
        sim.step(FIXED_DT, &Default::default());
        let mut target = wave103_roster().remove(1);
        target.position.z += 250.;
        for (id, mount) in [
            ("Paint_Sprayer", "Dropper1"),
            ("Mortar", "Top"),
            ("Rocket_Launcher", "Front"),
            ("Acid_Thrower", "Front"),
            ("Smoke_Sprayer", "Dropper1"),
        ] {
            let mut slot = weapon108(id, 10, 1., 0., mount);
            assert!(fire108(&mut sim, &mut slot, Option::None));
        }
        let flame = weapon108("Flame_Thrower", 10, 1., 0., "Front");
        let tip =
            |s: &mut crate::SimSession| s.emitters.flame_tip(&flame, &s.vehicles[0], &s.world);
        assert!(tip(&mut sim).is_none());
        for _ in 0..4 {
            sim.step(FIXED_DT, &Default::default());
            assert!(tip(&mut sim).is_some());
        }
        let shots: Vec<_> = sim
            .projectiles
            .iter()
            .map(|p| (p.class, p.position, p.velocity))
            .collect();
        assert_eq!(shots.len(), 4);
        let sight = tip(&mut sim).unwrap();
        let enemy = crate::ai::combat_target(
            &sim.vehicles[0],
            std::slice::from_ref(&target),
            &sim.mode_runtime,
        )
        .unwrap();
        let state = (shots, sight, enemy.id);
        assert_eq!(&state, control.get_or_insert_with(|| state.clone()));
        let wind = sim.particle_wind();
        assert_eq!(wind == Vec3::ZERO, kind == None);
        println!(
            "MISSION w138 flight {kind:?} {:08x?} {:08x?}",
            wind.to_array().map(f32::to_bits),
            state.0.iter().map(|s| s.1.z.to_bits()).collect::<Vec<_>>()
        );
    }
}

#[test]
fn wave139_wreck() {
    use crate::vehicle::{resolve_vehicle_pair, step_vehicle};
    let world = parked_session().world;
    let mut cars = wave103_roster();
    let mut car = cars.remove(0);
    car.velocity = Vec3::new(3., 1., -4.);
    car.prev_wheel_comp = [0.1; 4];
    car.wheel_spin = 1.;
    car.destroy();
    let kick = car.velocity;
    let spin = car.angular_velocity;
    assert_eq!(kick.with_y(0.), Vec3::new(3., 0., -4.));
    assert!((7.0..10.0).contains(&kick.y));
    assert_eq!(spin.x.abs(), spin.z.abs() * 2.);
    assert_eq!(spin.y, 0.);
    car.destroy();
    assert!(resolve_vehicle_pair(&mut car, &mut cars[0]).is_none());
    assert_eq!((car.velocity, car.angular_velocity), (kick, spin));
    step_vehicle(&mut car, Default::default(), &world, FIXED_DT);
    assert_eq!(car.wheel_spin, 1.);
    assert_eq!(car.prev_wheel_comp, [0.; 4]);
    assert!(!car.braking && !car.skidding);
    let other = &mut cars[0];
    other.velocity.y = 19.;
    other.destroy();
    assert_eq!(other.velocity.y, 20.);
    assert!(!car.wreck_expired(31., false));
    car.occupied = false;
    assert!(!car.wreck_expired(31., true));
    assert!(!car.wreck_expired(FIXED_DT, false));
    for _ in 0..2400 {
        assert!(!car.wreck_expired(FIXED_DT, false));
    }
    assert!(!car.wreck_expired(FIXED_DT, true));
    let mut sim = wave107_session();
    sim.player_control = ControlMode::OnFoot;
    sim.vehicles[0] = car.clone();
    sim.step(FIXED_DT, &PlayerCommand::default());
    assert!(sim.vehicles[0].mission_hidden);
    assert!(car.wreck_expired(FIXED_DT, false));
    println!(
        "DAMAGE w139 launch {:08x} {:08x?} {:08x?}",
        kick.y.to_bits(),
        spin.to_array().map(f32::to_bits),
        car.position.to_array().map(f32::to_bits)
    );
}

#[test]
fn wave139_destroy() {
    use SlcOpcode::{ArgVal, CallBuiltin, Return};
    use i82_formats::slc::{SlcInstruction, SlcThreadInit};
    let mut sim = script123();
    sim.vehicles.truncate(2);
    sim.vehicles[0].position.x += 4.;
    sim.vehicles[0].armor = 10000.;
    let mut script = sim.mission_runtime.take().unwrap().script;
    script.commands = vec!["destroy".into()];
    script.globals = vec![1];
    script.instructions = [
        (ArgVal, -2),
        (CallBuiltin, 0),
        (ArgVal, -2),
        (CallBuiltin, 0),
        (Return, 1),
    ]
    .map(|(op, arg)| SlcInstruction {
        opcode: op as i32,
        arg,
    })
    .into();
    script.threads = vec![SlcThreadInit {
        initial_pc: 0,
        param_count: 1,
        initial_slots: vec![0],
    }];
    sim.mission_runtime = Some(MissionRuntime::new(script, ObxObjectives::default()));
    let blasts = sim.step_mission_runtime(FIXED_DT, false);
    assert_eq!(blasts.len(), 1);
    assert!(sim.vehicles[1].destroyed && sim.vehicles[1].velocity.y >= 6.);
    assert!(sim.vehicles[0].armor < 10000.);
    println!(
        "DAMAGE w139 destroy {} {:08x}",
        blasts.len(),
        sim.vehicles[0].armor.to_bits()
    );
}

#[test]
fn wave139_window() {
    use std::f32::consts::{FRAC_PI_2, PI};
    for (yaw, direct, side) in [
        (0., false, 0),
        (PI, false, 0),
        (FRAC_PI_2, false, 1),
        (-FRAC_PI_2, true, -1),
    ] {
        let mut sim = wave107_session();
        let mut cmd = PlayerCommand {
            in_car_handgun_yaw: yaw,
            fire_hardpoint: direct.then_some(0),
            ..Default::default()
        };
        cmd.vehicle.fire = true;
        sim.step(FIXED_DT, &cmd);
        let ammo = sim.vehicle_weapons[0][0].ammo;
        assert_eq!(ammo, if direct || side == 0 { 49 } else { 50 });
        let count =
            |sim: &crate::SimSession| sim.projectiles.iter().filter(|p| p.from_handgun).count();
        // 0x1007afa0: the arm comes out first, for two thirds of a second.
        for _ in 1..53 {
            assert_eq!(count(&sim), 0);
            sim.step(FIXED_DT, &cmd);
        }
        for _ in 0..3 {
            sim.step(FIXED_DT, &cmd);
        }
        let shots: Vec<_> = sim.projectiles.iter().filter(|p| p.from_handgun).collect();
        assert_eq!(shots.len(), usize::from(side != 0));
        if let Some(p) = shots.first() {
            assert!(p.velocity.x * side as f32 > 99.);
        }
        println!(
            "MISSION w139 window {side} {direct} {ammo} {:08x}",
            sim.pedestrian.handgun_cooldown.to_bits()
        );
    }
}

#[test]
fn wave139_tactics() {
    use crate::ai::{Tactic, attack_order};
    let mut cars = wave103_roster();
    let mut bot = cars.remove(0);
    let mut enemy = cars.remove(0);
    bot.bot_nav_triangle = Some(0);
    let mut rng = 1;
    let ram = attack_order(&bot, &enemy, None, true, 0., &mut rng).unwrap();
    assert!(ram.kind == Tactic::Ram && ram.until.is_infinite());
    assert_eq!(rng, 1);
    let mut mesh = attack_order(&bot, &enemy, Some(0), false, 0., &mut rng).unwrap();
    assert!(mesh.kind == Tactic::Mesh);
    assert!((14.0..18.0).contains(&mesh.until));
    for (offset, evade) in [
        (Vec3::Y * 18., false),
        (Vec3::Z * 17., true),
        (Vec3::Z * 70., true),
        (Vec3::Z * 71., false),
    ] {
        enemy.position = bot.position + offset;
        mesh.advance(&bot, &enemy);
        let goal = mesh.path_goal(&bot, &enemy);
        assert_eq!(goal != enemy.position, evade);
        println!(
            "MISSION w139 tactics {} {evade} {:08x?}",
            mesh.until,
            goal.to_array().map(f32::to_bits)
        );
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave139_controls() {
    use StackCell::{GlobalRef, Int};
    let mut sim = script123();
    builtin123(&mut sim, "setAgg", &[Int(1), Int(5)]);
    builtin123(&mut sim, "setSkill", &[Int(1), Int(0)]);
    assert_eq!(
        sim.mission_runtime
            .as_ref()
            .unwrap()
            .actor_aggression("red"),
        Some(4)
    );
    let difficulty = builtin123(&mut sim, "getDifficulty", &[GlobalRef(0)]).1;
    assert_eq!(difficulty, sim.ai_skill as i32);
    builtin123(&mut sim, "camSetFOV", &[Int(-1250)]);
    assert_eq!(
        sim.mission_runtime
            .as_ref()
            .unwrap()
            .presentation
            .camera_fov_degrees,
        Some(-12.5)
    );
    let Some(trip) =
        crate::tests::load_test_session_mode("t14", crate::modes::GameMode::KillFest, true)
    else {
        return;
    };
    let gun = trip
        .mission_runtime
        .as_ref()
        .unwrap()
        .artillery("t01")
        .unwrap();
    for level in [0, 5] {
        sim.mission_runtime
            .as_mut()
            .unwrap()
            .artillery
            .insert(1, gun.clone());
        builtin123(&mut sim, "setArtillerySkill", &[Int(1), Int(level)]);
        let gun = sim
            .mission_runtime
            .as_mut()
            .unwrap()
            .artillery
            .get_mut(&1)
            .unwrap();
        assert_eq!(gun.skill, level as f32 * 0.2);
        gun.shooter.yaw = 0.;
        gun.shooter.pitch = 0.;
        gun.slew = Vec2::ONE;
        gun.track(gun.pivot() + Vec3::Z * 40., 1., FIXED_DT);
        assert_eq!(gun.slew == Vec2::ZERO, level == 5);
        println!(
            "MISSION w139 controls {difficulty} {level} {:08x?} {:08x}",
            gun.slew.to_array().map(f32::to_bits),
            gun.next_burst.to_bits()
        );
    }
}

#[test]
fn wave140_vehicle_predicates() {
    use StackCell::Int;
    let mut sim = script123();
    let car = &mut sim.vehicles[1];
    car.occupied = true;
    car.carjack_allowed = false;
    car.internal_damage.engine = 1.;
    car.spec.max_armor = 12_500.;
    car.spec.max_internal = 7_500.;
    car.armor = 0.;
    car.internal = 3_000.;
    car.rotation = Quat::from_rotation_z(std::f32::consts::PI);
    let mut rows = Vec::new();
    for speed in [1., 1_f32.next_up(), 2., 2_f32.next_up()] {
        sim.vehicles[1].velocity = Vec3::Y * speed;
        let row = ["isVehicleDrivable", "isVehicleUsable", "isFlipped"]
            .map(|name| builtin123(&mut sim, name, &[Int(1)]).0);
        assert_eq!(row, [true, speed <= 2., speed <= 1.]);
        rows.push(row);
    }
    sim.vehicles[1].internal = 2999.;
    assert!(!builtin123(&mut sim, "isVehicleDrivable", &[Int(1)]).0);
    sim.vehicles[1].internal = 3000.;
    sim.vehicles[1].attach_havik();
    assert!(!builtin123(&mut sim, "isVehicleDrivable", &[Int(1)]).0);
    sim.vehicles[1].clear_threats();
    assert!(builtin123(&mut sim, "isVehicleDrivable", &[Int(1)]).0);
    sim.vehicles[1].destroyed = true;
    assert!(!builtin123(&mut sim, "isVehicleDrivable", &[Int(1)]).0);
    println!("MISSION w140 vehicle {rows:?}");
}

#[test]
fn wave140_attack_reads() {
    use StackCell::Int;
    let mut sim = script123();
    let events = [
        ("red".to_owned(), "Blue".to_owned(), false),
        ("Red".to_owned(), "Sky".to_owned(), true),
        ("Rose".to_owned(), "Blue".to_owned(), false),
    ];
    let read = |sim: &mut crate::SimSession, name, id| builtin123(sim, name, &[Int(id)]).0;
    let mut rows = Vec::new();
    for age in 0..=2 {
        let rt = sim.mission_runtime.as_mut().unwrap();
        rt.begin_attacks(&events);
        for _ in 0..age {
            rt.begin_attacks(&[]);
        }
        let hits = ["isShot", "isShot", "isRammed", "isAttacked", "isAttacked"]
            .map(|name| read(&mut sim, name, 1));
        assert_eq!(hits, [age < 2, false, age < 2, age < 2, false]);
        assert_eq!(read(&mut sim, "isAttacked", 3), age < 2);
        assert!(!read(&mut sim, "isShot", 3));
        rows.push(hits);
    }
    let rt = sim.mission_runtime.as_mut().unwrap();
    rt.begin_attacks(&events);
    rt.begin_attacks(&events);
    assert!(read(&mut sim, "isAttacked", 1));
    assert!(!read(&mut sim, "isRammed", 1));
    assert!(!read(&mut sim, "isShot", 1));
    println!("MISSION w140 attacks {rows:?}");
}

#[test]
fn wave140_follow() {
    use StackCell::Int;
    let mut sim = script123();
    sim.bots_enabled = true;
    sim.vehicle_weapons = vec![vec![]; 4];
    sim.vehicle_specials = vec![vec![]; 4];
    sim.vehicles[0].rotation = Quat::from_rotation_x(0.5);
    let offset = Vec2::new(-5., -30.);
    let slot = sim.vehicles[0].position + sim.vehicles[0].rotation * Vec3::new(-5., 0., -30.);
    sim.vehicles[2].position.x += 40.;
    sim.vehicles[3].position.x -= 40.;
    builtin123(
        &mut sim,
        "follow",
        &[Int(1), Int(0), Int(2), Int(1), Int(-5), Int(-30)],
    );
    let mut results = Vec::new();
    for distance in [0., 2.49, 2.5, 3.] {
        sim.vehicles[1].position = slot + Vec3::Y * distance;
        let (aim, _, arrived) = crate::ai::formation_goal(
            &sim.vehicles[1],
            &sim.vehicles[0],
            offset,
            false,
            &sim.world,
        );
        assert!(aim.distance(slot) < 0.0001);
        assert_eq!(arrived, Some(distance < 2.5));
        results.push(arrived);
    }
    sim.vehicles[1].position = slot;
    assert!(!builtin123(&mut sim, "isAtFollow", &[Int(1)]).0);
    sim.step(FIXED_DT, &PlayerCommand::default());
    sim.vehicles[1].position.x += 50.;
    assert!(builtin123(&mut sim, "isAtFollow", &[Int(1)]).0);
    assert!(!builtin123(&mut sim, "isAtFollow", &[Int(1)]).0);
    assert!(
        matches!(sim.mission_runtime.as_ref().unwrap().vehicle_order(&sim.vehicles[1]),
        Some((ActorOrder::Follow(name), Some(Route::Formation { target: 2, .. }))) if name == "Blue")
    );
    let mut leader = sim.vehicles[0].clone();
    leader.position = Vec3::ZERO;
    leader.rotation = Quat::IDENTITY;
    let mut bot = leader.clone();
    bot.steer_axis = 0.;
    let mut limits = Vec::new();
    for (speed, gap, expected) in [
        (0., 3., 0.),
        (0., 4., 0.9),
        (10., 1., 10.),
        (10., 50., 29.6),
        (10., 51., 44.3),
        (10., 150., 113.6),
        (10., 151., 1000.),
        (10., -5., 7.5),
    ] {
        leader.velocity = Vec3::Z * speed;
        bot.position = -Vec3::Z * gap;
        let (aim, limit, _) =
            crate::ai::formation_goal(&bot, &leader, Vec2::ZERO, false, &sim.world);
        assert!((limit - expected).abs() < 0.0001, "{speed} {gap} {limit}");
        assert_eq!(aim.z, if gap < 0. { 20. } else { 0. });
        limits.push(limit.to_bits());
    }
    println!(
        "MISSION w140 follow {results:?} {limits:08x?} {:08x?}",
        slot.to_array().map(f32::to_bits)
    );
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave140_commands() {
    use StackCell::Int;
    let mut sim = script123();
    for id in [1, 3] {
        builtin123(&mut sim, "attack", &[Int(id), Int(0), Int(2)]);
    }
    for cond in [false, true] {
        sim.mission_runtime.as_mut().unwrap().threads[0].cond = cond;
        for name in ["setMaxAttackers", "setHeliHeight"] {
            assert_eq!(builtin123(&mut sim, name, &[Int(0), Int(1)]).0, cond);
        }
    }
    builtin123(&mut sim, "setAnimation", &[Int(1), Int(-3), Int(27)]);
    let rt = sim.mission_runtime.as_ref().unwrap();
    assert_eq!(rt.presentation.animations[&1], (-3, 27));
    for name in ["Red", "Rose"] {
        assert!(matches!(rt.actor_order(name), Some(ActorOrder::Attack(t)) if t == "Blue"));
    }
    let Some(trip) =
        crate::tests::load_test_session_mode("t14", crate::modes::GameMode::KillFest, true)
    else {
        return;
    };
    let mut gun = trip
        .mission_runtime
        .unwrap()
        .artillery("t01")
        .unwrap()
        .clone();
    gun.shooter.destroyed = true;
    sim.mission_runtime
        .as_mut()
        .unwrap()
        .artillery
        .insert(1, gun);
    for (name, n) in [
        ("setArtillery", -1),
        ("setArtillerySpeed", 7),
        ("setArtilleryRate", -2),
    ] {
        builtin123(&mut sim, name, &[Int(1), Int(n)]);
    }
    builtin123(
        &mut sim,
        "setArtilleryOffset",
        &[Int(1), Int(-125), Int(250), Int(75)],
    );
    let gun = &sim.mission_runtime.as_ref().unwrap().artillery[&1];
    assert!(gun.enabled && gun.is_dead());
    assert_eq!((gun.speed, gun.rate), (1.4, -0.4));
    assert_eq!(gun.offset, Vec3::new(-1.25, 2.5, 0.75));
    println!(
        "MISSION w140 commands {:08x} {:08x} {:08x?}",
        gun.speed.to_bits(),
        gun.rate.to_bits(),
        gun.offset.to_array().map(f32::to_bits)
    );
}

#[test]
fn wave140_nav_and_radio() {
    use StackCell::Int;
    let mut sim = script123();
    let rt = sim.mission_runtime.as_mut().unwrap();
    rt.script.paths.push(i82_formats::slc::SlcPath {
        name: "regen1".into(),
        points: vec![[0.; 3]],
    });
    rt.cb_remaining_secs = 0.1;
    rt.voice_playing = true;
    assert!(!builtin123(&mut sim, "isCBEmpty", &[]).0);
    builtin123(&mut sim, "stopCB", &[]);
    assert!(builtin123(&mut sim, "isCBEmpty", &[]).0);
    sim.mission_runtime
        .as_mut()
        .unwrap()
        .refresh_regen_slots(&sim.world);
    assert!(builtin123(&mut sim, "isNearestRegen", &[]).0);
    let mut inside = Vec::new();
    for x in [-10., -9.99, 9.99, 10.] {
        sim.vehicles[1].position = Vec3::new(x, 300., 9.99);
        inside.push(builtin123(&mut sim, "isWithinSqNav", &[Int(0), Int(1), Int(10)]).0);
    }
    assert_eq!(inside, [false, true, true, false]);
    sim.vehicles[1].grounded = true;
    assert!(!builtin123(&mut sim, "isAirborne", &[Int(1)]).0);
    sim.vehicles[1].body_support_only = true;
    assert!(builtin123(&mut sim, "isAirborne", &[Int(1)]).0);
    sim.player_control = ControlMode::OnFoot;
    assert!(!builtin123(&mut sim, "isVehicleDrivable", &[Int(4)]).0);
    assert!(builtin123(&mut sim, "isVehicleDrivable", &[Int(0)]).0);
    println!("MISSION w140 nav {inside:?}");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave140_fleet() {
    let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
    assert!(std::path::Path::new(data).exists(), "needs the game files");
    use crate::vehicle::VehiclePhysicsSpec;
    use i82_formats::ascii::{decode_i82_text, parse_carlist, parse_cdf, parse_vdf};
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82/i82.zfs");
    if !path.is_file() {
        return;
    }
    let bytes = std::fs::read(path).unwrap();
    let archive = i82_vfs::ZfsDirectory::parse_from_slice(&bytes).unwrap();
    let read = |key: &str| {
        archive
            .read_entry_from_slice(&bytes, archive.get(key).unwrap())
            .unwrap()
    };
    let list = parse_carlist(&decode_i82_text(&read("carlist.def"))).unwrap();
    let stock: BTreeSet<_> = [list.small, list.medium, list.large, list.other]
        .into_iter()
        .flatten()
        .map(|s| s.to_ascii_lowercase())
        .collect();
    let mut stock_cdfs = BTreeSet::new();
    let mut models = BTreeMap::new();
    let mut variants = 0;
    let mut weights = 0;
    let mut armor = 0;
    let mut totals = [0_u64; 5];
    for entry in archive.entries() {
        let name = entry.name.to_ascii_lowercase();
        if !name.ends_with(".vdf") {
            continue;
        }
        let vdf = parse_vdf(&decode_i82_text(&read(&name))).unwrap();
        let key = vdf.chassis.to_ascii_lowercase();
        if stock.contains(&name) {
            stock_cdfs.insert(key.clone());
        }
        let (cdf, model) = models.entry(key.clone()).or_insert_with(|| {
            let cdf = parse_cdf(&decode_i82_text(&read(&key))).unwrap();
            let sbx = cdf.entity.geometry_files[0]
                .to_ascii_lowercase()
                .replace(".six", ".sbx");
            let model = i82_formats::sbx::SbxModel::parse(&read(&sbx)).unwrap();
            (cdf, model)
        });
        let spec = VehiclePhysicsSpec::from_vdf_cdf_sbx(&name, &vdf, &key, cdf, Some(model));
        let chassis = &cdf.chassis;
        let mass = vdf.weight.unwrap_or(chassis.weight) * f32::from_bits(0x3ee8_ba1f);
        assert_eq!(spec.mass_kg, mass, "{name}");
        assert_eq!(
            spec.max_armor,
            (chassis.armor + vdf.armor.unwrap_or_default()) as f32,
            "{name}"
        );
        assert_eq!(
            spec.brakes_force,
            chassis
                .brakes_force
                .get(vdf.brakes as usize)
                .copied()
                .unwrap_or(1.)
        );
        assert_eq!(
            spec.springs,
            chassis
                .springs
                .get(vdf.suspension as usize)
                .copied()
                .unwrap_or(1.)
        );
        assert_eq!(
            spec.cg_offset,
            chassis
                .cg_offset
                .get(vdf.suspension as usize)
                .copied()
                .unwrap_or(0.)
        );
        assert_eq!(
            spec.coef_drag,
            chassis
                .coef_drag
                .get(vdf.engine as usize)
                .copied()
                .unwrap_or(0.)
                * 0.1
        );
        let floor = spec.bbox_min.with_y(0.5 + spec.bbox_bottom_offset);
        let half = ((spec.bbox_max - floor) * 0.5).max(Vec3::splat(0.01));
        let squared = half * half;
        let inertia = Vec3::new(
            squared.y + squared.z,
            squared.x + squared.z,
            squared.x + squared.y,
        ) * (mass / 3.);
        assert_eq!(spec.inertia_dyn, inertia);
        assert_eq!(spec.inertia_col, inertia * Vec3::new(6., 2., 6.));
        for (total, value) in totals.iter_mut().zip([
            mass,
            inertia.y,
            spec.max_armor,
            spec.brakes_force,
            spec.coef_drag,
        ]) {
            *total += u64::from(value.to_bits());
        }
        variants += 1;
        weights += usize::from(vdf.weight.is_some());
        armor += usize::from(vdf.armor.is_some());
    }
    assert_eq!(
        (variants, weights, armor, stock_cdfs.len(), models.len()),
        (182, 113, 120, 33, 39)
    );
    println!("MISSION w140 fleet {variants} {weights} {armor} {totals:x?}");
}

#[test]
fn wave359_the_nearest_target_goes_to_the_end_of_the_list() {
    let mut sim = wave107_session();
    sim.vehicles = wave103_roster();
    // Me, enemy 2, friend 3, enemy 4: both enemies were seen a moment ago.
    sim.vehicles[1].position.z += 20.;
    sim.vehicles[2].position.z += 10.;
    sim.vehicles[3].position.z += 60.;
    for v in &mut sim.vehicles {
        v.target_age = 0.;
    }
    sim.target_lock.targeted_vehicle_id = Some(3);
    let press = |sim: &mut crate::SimSession, friendly| {
        sim.cycle_target(Some(friendly));
        sim.target_lock.targeted_vehicle_id
    };
    let first = press(&mut sim, false).unwrap();
    assert_eq!(sim.target_order.last(), Some(&first));
    let second = press(&mut sim, false).unwrap();
    assert_ne!(first, second);
    assert_eq!(sim.target_order.last(), Some(&first));
    assert_eq!(press(&mut sim, false), Some(first));
}
