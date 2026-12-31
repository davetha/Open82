use super::wave64::parked_session;
use super::wave66::{deck, wall};
use super::wave67::{actor, lethal_hit, shot};
use super::*;
use crate::{
    FIXED_DT, PlayerCommand, SimSession, VehicleInput, WeaponClass, modes::GameMode, step_vehicle,
    tests::load_test_session_mode,
};

// T11 PC 6000 checks combined HP and HaVIK, not the engine tier.
// Keep the disabled engine and also cross the retail 15% threshold.
pub(super) fn disable_survivor(car: &mut VehicleState) {
    car.internal_damage.engine = 1.;
    car.armor = 0.;
    car.internal = 0.1 * (car.spec.max_internal + car.spec.max_armor);
    assert!(car.internal > 0. && !MissionRuntime::script_drivable(car));
}

// Supply slug contacts, leaving death events, counts, the survivor
// selection and both teleports to the unmodified startup threads.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave68_t11_interrogation() {
    let Some(mut sim) = load_test_session_mode("t11", GameMode::KillFest, true) else {
        return;
    };
    let survivor = actor(&sim, "SSS7");
    let others = ["SSS1", "SSS2", "SSS3", "SSS4", "SSS5", "SSS6"].map(|name| actor(&sim, name));
    let boxes = sim.world.box_colliders.len();
    let mut blocked = 0;
    let mut disabled = false;
    let mut heard = false;
    let mut routed = false;
    for tick in 0..6500 {
        let rt = sim.mission_runtime.as_ref().unwrap();
        let mut cmd = PlayerCommand::default();
        cmd.vehicle.handbrake = rt.globals[17] <= 2;
        if !disabled && rt.active_objectives.contains(&2) {
            assert_eq!(rt.globals[26], 6);
            assert!(others.iter().all(|&i| sim.vehicles[i].destroyed));
            assert!(rt.completed_objectives.contains(&1));
            assert_eq!(rt.read_cell(36, StackCell::LocalRef(17)), 8);
            let car = &mut sim.vehicles[survivor];
            assert!(car.occupied && car.has_forward_drive());
            disable_survivor(car);
            assert!(!car.has_forward_drive());
            disabled = true;
        }
        // Place both barriers after the car has landed, clear of the
        // chassis but within a walker's radius of all six exit points.
        let car = &sim.vehicles[survivor];
        if disabled
            && car.grounded
            && rt.threads[49].pc == 6021
            && sim.world.box_colliders.len() == boxes
        {
            for side in [-1., 1.] {
                let rot = Quat::from_rotation_y(car.yaw);
                let mut barrier = wall(
                    car.position + rot * Vec3::X * (side * (car.spec.half_width + 0.25)),
                    0.08,
                    3.,
                );
                barrier.rotation = rot;
                barrier.inv_rotation = rot.inverse();
                sim.world.box_colliders.push(barrier);
            }
            assert!(PedestrianState::exit_car(car, &sim.world, false).is_none());
        }
        let vulnerable = others.map(|i| {
            let v = &sim.vehicles[i];
            rt.globals[17] == 2
                && !v.destroyed
                && !rt.is_invincible(v.mission_driver.as_ref().unwrap())
        });
        for (i, target) in others.into_iter().zip(vulnerable) {
            let v = &sim.vehicles[i];
            if target && v.position.distance(sim.vehicles[0].position) < 300. {
                lethal_hit(&mut sim, i);
            }
        }
        let events = sim.step(FIXED_DT, &cmd);
        let rt = sim.mission_runtime.as_ref().unwrap();
        let car = &sim.vehicles[survivor];
        assert!(
            !rt.is_failed() && !car.destroyed,
            "tick {tick} failed {} pos {:?} glob {:?}",
            rt.is_failed(),
            car.position,
            &rt.globals[17..28]
        );
        if rt.pending_exits.contains_key(&8) {
            assert!(car.occupied && !rt.pedestrians.contains_key(&8));
            assert_eq!(rt.globals[17], 3);
            blocked += 1;
            if blocked == 8 {
                sim.world.box_colliders.truncate(boxes);
            }
        }
        if rt.globals[17] == 4 {
            assert!(!car.occupied && rt.pedestrians[&8].health > 0.);
            heard |= events
                .iter()
                .any(|e| matches!(e, SimEvent::MissionVo { .. }));
            routed |= rt.player_route.is_some() && rt.threads[37].pc == 5035;
        }
        if rt.is_succeeded() {
            assert!(disabled && heard && routed);
            assert_eq!(blocked, 8);
            assert_eq!(rt.globals[26], 6);
            assert_eq!(rt.threads[37].pc, 5054);
            assert_eq!(rt.completed_objectives, BTreeSet::from([1, 2]));
            let events = delayed_result(&mut sim, 3);
            assert!(events.iter().any(|e| matches!(
                e,
                SimEvent::MissionResult {
                    succeeded: true,
                    ..
                }
            )));
            println!("t11 success at {tick}");
            return;
        }
    }
    panic!("stalled, disabled={disabled} blocked={blocked} heard={heard} routed={routed}");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave68_t11_parked_van_approach() {
    let Some(sim) = load_test_session_mode("t11", GameMode::KillFest, true) else {
        return;
    };
    let p = Vec3::new(2160., 45., 1944.);
    let car = &sim.vehicles[actor(&sim, "'81 Courcheval Van")];
    assert!(!car.occupied && car.position.distance(p) < 11.);
    for start in [p, p + Vec3::Z * 26., p - Vec3::X * 20., p + Vec3::X * 20.] {
        let mut ped = PedestrianState {
            position: start.with_y(sim.world.sample_ground(start).height),
            ..Default::default()
        };
        let mut excursion = 0_f32;
        for _ in 0..4000 {
            let goal = ped.approach_door(car, &sim.world).unwrap();
            ped.walk_to(goal, &sim.world, FIXED_DT);
            excursion = excursion.max((ped.position.x - p.x).abs());
            if ped.entry_door(car, &sim.world).is_some() {
                break;
            }
        }
        assert!(
            ped.entry_door(car, &sim.world).is_some(),
            "{start:?} {:?}",
            ped.position
        );
        assert!(
            excursion > 25. && ped.searches <= 6,
            "{excursion} {}",
            ped.searches
        );
    }
}

#[test]
fn wave68_concave_barrier() {
    let mut sim = parked_session();
    let start = Vec3::new(180., 0., 180.);
    let goal = start + Vec3::Z * 12.;
    sim.world
        .box_colliders
        .push(wall(start + Vec3::Z * 4., 22., 0.2));
    for side in [-1., 1.] {
        sim.world
            .box_colliders
            .push(wall(start + Vec3::new(22. * side, 0., -9.), 0.2, 13.));
    }
    let mut ped = PedestrianState {
        position: start,
        ..Default::default()
    };
    let mut backed_out = false;
    for _ in 0..2400 {
        let prev = ped.expanded;
        ped.walk_to(goal, &sim.world, FIXED_DT);
        assert!(ped.expanded - prev <= 16_770);
        backed_out |= ped.position.z < start.z - 22.;
    }
    assert!(backed_out && ped.position.distance(goal) < 1.6);
    assert!((2..=4).contains(&ped.searches));
}

pub(super) const SPAN: Vec3 = Vec3::new(160., 12., 160.);

fn supported_session(weapon_only: bool) -> SimSession {
    let mut sim = parked_session();
    deck(&mut sim.world, SPAN, Quat::IDENTITY);
    sim.world.mesh_colliders.last_mut().unwrap().prop_id = Some(68);
    sim.world.breakables.push(BreakableProp {
        prop_id: 68,
        team: 0,
        name: "span".into(),
        center: SPAN,
        half_extents: Vec3::new(30., 0.1, 30.),
        rotation: Quat::IDENTITY,
        inv_rotation: Quat::IDENTITY,
        bounding_radius_xz: 43.,
        is_window: false,
        weapon_only,
        explodes: false,
        hp: 150.,
        max_hp: 150.,
        sound: String::new(),
        broken: false,
        impact_velocity: Vec3::ZERO,
    });
    sim.vehicles[0].reset_at(SPAN, Quat::IDENTITY);
    for _ in 0..80 {
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    let car = &sim.vehicles[0];
    assert!(
        car.grounded
            && car.prev_wheel_on_prop == [true; 4]
            && car.prev_wheel_comp.iter().all(|c| *c > 0.1)
    );
    sim
}

fn assert_unsupported(sim: &SimSession) {
    let car = &sim.vehicles[0];
    assert!(!car.grounded && !car.skidding);
    assert_eq!(car.prev_wheel_comp, [0.; 4]);
    assert_eq!(car.prev_wheel_on_prop, [false; 4]);
    assert!(car.wheel_travel.iter().all(|t| *t < 0.));
    assert_eq!(sim.world.sample_ground(SPAN).height, 0.);
}

fn hit_span(sim: &mut SimSession, damage: f32) {
    sim.projectiles.push(shot(
        SPAN + Vec3::new(6., 2., 0.),
        -Vec3::Y * 400.,
        WeaponClass::Rocket,
        damage,
    ));
    sim.step(FIXED_DT, &PlayerCommand::default());
}

#[test]
fn wave68_contact_collapse_and_landing() {
    let mut sim = supported_session(true);
    hit_span(&mut sim, 200.);
    assert!(sim.world.breakables[0].broken);
    assert_unsupported(&sim);
    for _ in 0..70 {
        let v = &sim.vehicles[0];
        let (height, speed) = (v.position.y, v.velocity.y);
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert_unsupported(&sim);
        let v = &sim.vehicles[0];
        assert!(
            v.position.y < height
                && (v.velocity.y - speed + crate::vehicle::GRAVITY * FIXED_DT).abs() < 0.01
        );
    }
    for _ in 0..250 {
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    let car = &sim.vehicles[0];
    assert!(car.grounded && car.position.y.abs() < 0.1 && car.velocity.y.abs() < 0.1);
    assert_eq!(car.prev_wheel_on_prop, [false; 4]);
}

#[test]
fn wave68_collapse_preserves_surviving_axle() {
    let mut sim = supported_session(true);
    // An independent approach slab covers the front tires only.
    deck(&mut sim.world, SPAN + Vec3::Z * 30., Quat::IDENTITY);
    let before = sim.vehicles[0].prev_wheel_comp;
    sim.apply_remote_prop_broken(68, Vec3::ZERO);
    let car = &sim.vehicles[0];
    assert!(car.grounded);
    assert_eq!(car.prev_wheel_on_prop, [true, true, false, false]);
    assert_eq!(car.prev_wheel_comp, [before[0], before[1], 0., 0.]);
    sim.step(FIXED_DT, &PlayerCommand::default());
    assert!(sim.vehicles[0].grounded && sim.vehicles[0].velocity.y < -0.05);
}

#[test]
fn wave68_mixed_damage_late_join() {
    let mut host = supported_session(false);
    let mut late = supported_session(false);
    hit_span(&mut host, 60.);
    assert_eq!(host.world.breakables[0].hp, 90.);
    assert!(host.vehicles[0].grounded && host.vehicles[0].prev_wheel_on_prop == [true; 4]);
    // The deck supports the tires. Strike a breakaway rail on that same
    // placement, since rolling over a flat deck is not a chassis impact.
    for sim in [&mut host, &mut late] {
        let rail = &mut sim.world.breakables[0];
        rail.center = SPAN + Vec3::new(0., 1., 2.8);
        rail.half_extents = Vec3::new(4., 1., 0.2);
        rail.bounding_radius_xz = 4.1;
    }
    host.vehicles[0].velocity = Vec3::Z * 6.;
    host.step(FIXED_DT, &PlayerCommand::default());
    let prop = &host.world.breakables[0];
    assert!(prop.broken && prop.impact_velocity.z < -5_000.);
    late.apply_remote_prop_broken(prop.prop_id, prop.impact_velocity);
    late.apply_remote_prop_broken(prop.prop_id, Vec3::ZERO);
    for sim in [&host, &late] {
        let p = &sim.world.breakables[0];
        assert!(p.broken && p.hp == 0. && p.impact_velocity == prop.impact_velocity);
        assert_eq!(
            sim.events
                .iter()
                .filter(|e| matches!(e, SimEvent::PropBroken { prop_id: 68, .. }))
                .count(),
            1
        );
        assert_unsupported(sim);
    }
}

pub(super) fn crest(bank: f32, slope: f32, ice: usize) -> (SimWorld, VehicleState) {
    use super::wave66::triangle;
    use crate::world::make_mesh_collider;
    use i82_formats::{ascii::SurfaceDef, mrm::MrmTile};
    let mut world = parked_session().world;
    world.terrain.bounds.x0 = 144;
    world.terrain.bounds.z0 = 144;
    world.terrain.tiles.push(MrmTile {
        x0: 144,
        z0: 144,
        x1: 176,
        z1: 176,
        detail_level: 0,
        grid_dim: 2,
        step: 32,
        heights: vec![0; 4],
        normal_indices: vec![0; 4],
        diagonal_mask: 0,
        tex_flip_u: 0,
        tex_flip_v: 0,
        tex_rotations: [0; 4],
        texture_indices: [0, 1, 0, 1],
        extra_flags: 0,
        bounding_center: [160., 0., 160.],
        bounding_radius: 23.,
    });
    world.surfaces = (0..2)
        .map(|i| SurfaceDef {
            index: i as u32,
            friction: if i == ice { 0.08 } else { 1.9 },
            rolling_resistance: 0.03,
            ..Default::default()
        })
        .collect();
    let rot = Quat::from_rotation_z(bank.to_radians()) * Quat::from_rotation_x(-slope.to_radians());
    let mut faces = vec![];
    // Stagger the two wheel tracks at the lip. Only +X loses support.
    for side in [-1., 1.] {
        let dip = if side > 0. { -0.42 } else { 0. };
        let profile = [(-12., 0.), (-2.25, 0.), (-1.65, dip), (-1., 0.), (12., 0.)];
        for edge in profile.windows(2) {
            let (lo, y0) = edge[0];
            let (hi, y1) = edge[1];
            let [a, b, c, d] = [
                (0., y0, lo),
                (0., y1, hi),
                (side * 8., y1, hi),
                (side * 8., y0, lo),
            ]
            .map(|(x, y, z)| SPAN + rot * Vec3::new(x, y, z));
            if side < 0. {
                faces.extend([triangle(a, c, b), triangle(a, d, c)]);
            } else {
                faces.extend([triangle(a, b, c), triangle(a, c, d)]);
            }
        }
    }
    world
        .mesh_colliders
        .push(make_mesh_collider(None, "crest".into(), true, faces, vec![]).unwrap());
    let car = VehicleState::spawn(
        1,
        0,
        "crest",
        true,
        true,
        crate::VehiclePhysicsSpec::fallback_muscle(),
        SPAN - rot * Vec3::Z * 1.2,
        rot,
    );
    (world, car)
}

#[test]
fn wave68_banked_split_traction_crest() {
    let hold = VehicleInput {
        handbrake: true,
        ..Default::default()
    };
    for slope in [2., 6.] {
        for ice in [0, 1] {
            let (world, mut car) = crest(4., slope, ice);
            car.velocity = car.forward() * 5.;
            let mut lost = false;
            let mut returned = false;
            let mut yaw = 0_f32;
            let mut omega = 0_f32;
            // Enter loaded and coast through the lip. Apply the brake
            // only after the unsupported rear tire takes load again.
            for t in 0..80 {
                step_vehicle(&mut car, VehicleInput::default(), &world, FIXED_DT);
                yaw = yaw.max(car.yaw.abs());
                omega = omega.max(car.angular_velocity.y.abs());
                if t == 0 {
                    assert!(car.prev_wheel_comp.iter().all(|&c| c > 0.1));
                }
                if car.prev_wheel_comp[2] == 0. {
                    lost = true;
                    assert!(car.grounded && car.prev_wheel_comp[3] > 0.1);
                    assert!(!car.wheel_skidding[2]);
                }
                if lost && car.prev_wheel_comp[2] > 0.12 {
                    returned = true;
                    break;
                }
            }
            assert!(returned);
            for (i, material) in [(2, 1), (3, 0)] {
                let hub = car.position + car.rotation * car.spec.wheel_offsets[i];
                let contact = world.sample_ground(hub);
                assert_eq!(contact.friction, if material == ice { 0.08 } else { 1.9 });
            }
            let mut settled = Vec3::ZERO;
            // Measure the split rear axle alone, without low-speed service
            // braking from the centered player pedal.
            let mut healthy = car.clone();
            car.internal_damage.brakes = 1.;
            for t in 0..200 {
                step_vehicle(&mut car, hold, &world, FIXED_DT);
                step_vehicle(&mut healthy, hold, &world, FIXED_DT);
                yaw = yaw.max(car.yaw.abs());
                omega = omega.max(car.angular_velocity.y.abs());
                if t == 139 {
                    settled = car.position;
                }
            }
            println!(
                "slope {slope}, ice {ice}, max yaw {yaw:.3}, max yaw rate {omega:.3}, hold dz {:.3}",
                car.position.z - settled.z
            );
            assert!(yaw < 0.09 && omega < 0.35);
            assert!(car.braking && car.wheel_skidding[2] && car.wheel_skidding[3]);
            if slope == 2. {
                assert!(car.position.distance(settled) < 0.02 && car.speed_mps < 0.01);
                assert!(healthy.speed_mps < 0.01);
            } else {
                assert!(car.position.z < settled.z - 0.15 && car.velocity.z < -0.2);
                assert!(healthy.velocity.z > car.velocity.z && healthy.velocity.z < 0.);
            }
            // The DLL retains opposed spin while RPM is above idle.
            // Killing ignition must still clear both on the first tick.
            let mut coast = car.clone();
            step_vehicle(
                &mut coast,
                VehicleInput {
                    toggle_engine: true,
                    ..Default::default()
                },
                &world,
                FIXED_DT,
            );
            assert!(!coast.braking && !coast.wheel_skidding.contains(&true));
            let held = car.velocity.z;
            for _ in 0..28 {
                step_vehicle(&mut car, VehicleInput::default(), &world, FIXED_DT);
                assert!(!car.braking && car.rpm > 1050.);
                // On 2 degrees of dry road the handbrake stopped it dead, so nothing opposes the spin.
                let rear = slope == 6. || ice == 1;
                assert_eq!(car.wheel_skidding, [false, false, rear, rear]);
                assert_eq!(car.tire_audio.skid.is_some(), car.skidding);
                assert!(car.yaw.abs() < 0.09 && car.angular_velocity.y.abs() < 0.1);
            }
            assert!(car.velocity.z < held - 0.15 && car.gear == 1);
            if slope == 2. {
                for _ in 0..80 {
                    step_vehicle(&mut car, hold, &world, FIXED_DT);
                }
                assert!(car.braking && car.speed_mps < 0.01);
            }
        }
    }
}
