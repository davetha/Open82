use super::wave64::parked_session;
use super::*;
use crate::world::{MeshTri, SolidBoxCollider, make_mesh_collider};
use crate::{FIXED_DT, PlayerCommand, VehicleInput, WeaponClass, step_vehicle, weapons};
use i82_formats::slc::{SlcInstruction, SlcThreadInit};

fn wall(center: Vec3, x: f32, z: f32) -> SolidBoxCollider {
    SolidBoxCollider {
        center: center + Vec3::Y,
        half_extents: Vec3::new(x, 1., z),
        rotation: Quat::IDENTITY,
        inv_rotation: Quat::IDENTITY,
        bounding_radius_xz: x.hypot(z),
    }
}

fn deck(world: &mut SimWorld, id: u32, p: Vec3, rot: Quat) {
    let [a, b, c] =
        [(-30., -30.), (0., 30.), (30., -30.)].map(|(x, z)| p + rot * Vec3::new(x, 0., z));
    let min = a.min(b).min(c);
    let max = a.max(b).max(c);
    let n = rot * Vec3::Y;
    let tri = MeshTri {
        surface: None,
        a,
        b,
        c,
        normal: n,
        faces_up: n.y > 0.0,
        min_x: min.x,
        max_x: max.x,
        min_y: min.y,
        max_y: max.y,
        min_z: min.z,
        max_z: max.z,
    };
    world
        .mesh_colliders
        .push(make_mesh_collider(Some(id), "deck".into(), true, vec![tri], vec![]).unwrap());
}

fn rocket(position: Vec3, velocity: Vec3, splash_radius: f32) -> Projectile {
    Projectile {
        id: 1,
        owner_vehicle_id: 77,
        class: WeaponClass::Rocket,
        position,
        velocity,
        max_speed: 600.,
        damage: 200.,
        splash_radius,
        remaining_life: 1.,
        target_vehicle_id: None,
        cosmetic: false,
        from_handgun: false,
        flight: Default::default(),
    }
}

#[test]
fn wave65_unified_prop_break_idempotency_and_collider_removal() {
    use SlcOpcode::*;
    for source in ["ram", "direct", "splash", "script", "remote"] {
        let mut sim = parked_session();
        let center = Vec3::new(150., 1., 150.);
        let id = 42;
        let world = &mut sim.world;
        world.breakables.push(BreakableProp {
            prop_id: id,
            team: 1,
            name: "Span".into(),
            center,
            half_extents: Vec3::ONE,
            rotation: Quat::IDENTITY,
            inv_rotation: Quat::IDENTITY,
            bounding_radius_xz: 2.,
            is_window: false,
            weapon_only: source != "ram",
            explodes: false,
            hp: 100.,
            max_hp: 100.,
            sound: "break.wav".into(),
            broken: false,
            impact_velocity: Vec3::ZERO,
            rammed: false,
        });
        let support = center + Vec3::Y * 5.;
        deck(world, id, support, Quat::IDENTITY);
        deck(world, id, support, Quat::IDENTITY);
        deck(world, id + 1, support + Vec3::X * 70., Quat::IDENTITY);
        world.gates.push(crate::world::GateInstance {
            prop_id: id,
            name: "Span".into(),
            position: support,
            open_progress: 0.,
            hold_timer: Some(0.),
            model_file: String::new(),
            animation_duration: 1. / 0.95,
            open_sound: String::new(),
            close_sound: String::new(),
            collider_idx: Some(1),
            is_open_state: false,
        });
        let box_pos = if source == "ram" {
            center + Vec3::X * 5.
        } else {
            center
        };
        world
            .breakable_boxes
            .insert(id, vec![wall(box_pos - Vec3::Y, 1., 1.)]);
        assert!(world.sample_ground(support).on_driveable_prop);
        assert!(
            world
                .resolve_horizontal_collision(box_pos, 0.2, 0.5)
                .is_some()
        );

        let script = SlcScript {
            commands: vec!["destroy".into(), "isDead".into()],
            objects: vec!["span".into()],
            strings: vec![],
            paths: vec![],
            globals: vec![],
            threads: vec![SlcThreadInit {
                initial_pc: 0,
                param_count: 0,
                initial_slots: vec![],
            }],
            instructions: [
                (PushConst, 0),
                (ArgVal, 1),
                (CallBuiltin, 0),
                (YieldJump, 4),
                (ArgVal, 1),
                (CallBuiltin, 1),
                (YieldJump, 4),
            ]
            .into_iter()
            .map(|(op, arg)| SlcInstruction {
                opcode: op as i32,
                arg,
            })
            .collect(),
        };
        let rt = MissionRuntime::new(script, ObxObjectives::default());
        match source {
            "ram" => {
                // Enter the front face instead of spawning inside the prop.
                sim.vehicles[0].position = center - Vec3::Y - Vec3::Z * 3.6;
                sim.vehicles[0].velocity = Vec3::Z * 9.;
                sim.step(FIXED_DT, &PlayerCommand::default());
            }
            "direct" | "splash" => {
                let shot = if source == "direct" {
                    rocket(center - Vec3::Z * 3., Vec3::Z * 320., 0.)
                } else {
                    rocket(center + Vec3::X * 4., -Vec3::Y * 120., 6.)
                };
                sim.projectiles.push(shot.clone());
                sim.projectiles.push(shot);
                sim.step(FIXED_DT, &PlayerCommand::default());
            }
            "remote" => sim.apply_remote_prop_broken(id, Vec3::X * 8.),
            "script" => {
                sim.mission_runtime = Some(rt.clone());
                sim.step_mission_runtime(FIXED_DT, false);
            }
            _ => unreachable!(),
        }
        let first = sim.world.breakables[0].impact_velocity;
        assert!(sim.world.breakables[0].broken, "{source}");
        assert_eq!(sim.world.breakables[0].hp, 0.);
        match source {
            "ram" => assert!(first.z < -10_000.),
            "direct" => assert_eq!(first, -Vec3::Z),
            "splash" => assert_eq!(first, Vec3::ZERO),
            "remote" => assert_eq!(first, Vec3::X * 8.),
            _ => assert_eq!(first, Vec3::ZERO),
        }
        sim.apply_remote_prop_broken(id, Vec3::ONE);
        sim.apply_remote_prop_broken(999, Vec3::ONE);
        sim.mission_runtime = Some(rt);
        sim.step_mission_runtime(FIXED_DT, false);
        sim.step_mission_runtime(FIXED_DT, false);
        assert!(
            sim.mission_runtime.as_ref().unwrap().threads[0].cond,
            "{source}"
        );
        assert_eq!(sim.world.breakables[0].impact_velocity, first);
        assert_eq!(sim.events.iter().filter(|e| matches!(e, SimEvent::PropBroken { prop_id: 42, position, sound, .. } if *position == center && sound == "break.wav")).count(), 1);
        sim.world.step_gates_and_switches(FIXED_DT);
        assert!(
            sim.world
                .mesh_colliders
                .iter()
                .all(|m| m.active == (m.prop_id != Some(id)))
        );
        assert!(!sim.world.sample_ground(support).on_driveable_prop);
        assert!(
            sim.world
                .resolve_horizontal_collision(box_pos, 0.2, 0.5)
                .is_none()
        );
    }
}

#[test]
fn wave65_pedestrian_corner_detour_and_entry_limits() {
    let mut sim = parked_session();
    let start = Vec3::new(150., 0., 150.);
    let goal = start + Vec3::Z * 16.;
    for gap in [0.9, 1.3] {
        // A blind left turn against the first wall ends in a pocket.
        sim.world.box_colliders = vec![
            wall(start + Vec3::new(-0.15, 0., 6.), 3., 0.2),
            wall(start + Vec3::new(-3., 0., 4.), 0.2, 2.),
            wall(start + Vec3::new(4.85 + gap, 0., 6.), 2., 0.2),
        ];
        let mut ped = PedestrianState {
            position: start,
            ..Default::default()
        };
        let mut crossing = 0.0_f32;
        for _ in 0..640 {
            ped.walk_to(goal, &sim.world, FIXED_DT);
            assert!(
                sim.world
                    .resolve_horizontal_collision(ped.position, 0.54, 0.85)
                    .is_none()
            );
            if (ped.position.z - start.z - 6.).abs() < 0.05 {
                crossing = ped.position.x - start.x;
            }
        }
        assert!(
            ped.position.distance(goal) < 1.6,
            "{gap}: {:?} {crossing}",
            ped.position
        );
        if gap < 1.1 {
            assert!(!(-3.7..=8.2).contains(&crossing), "{crossing}");
        } else {
            assert!((3.39..3.61).contains(&crossing), "{crossing}");
        }
    }
    let car = &mut sim.vehicles[0];
    let door = (car.position + car.spec.ped_door_local).with_y(0.);
    sim.pedestrian.position = door + Vec3::X * 1.5;
    sim.pedestrian.yaw = -std::f32::consts::FRAC_PI_2;
    sim.world.box_colliders = vec![
        wall(door + Vec3::X * 0.75, 0.05, 2.),
        wall(door - Vec3::X * (2. * car.spec.ped_door_local.x), 0.05, 2.),
    ];
    let interact = PlayerCommand {
        toggle_exit_enter: true,
        ..Default::default()
    };
    for _ in 0..5 {
        assert!(sim.hud_snapshot().nearby_car_prompt.is_none());
        sim.step(FIXED_DT, &interact);
        assert_eq!(sim.player_control, ControlMode::OnFoot);
        assert!(!sim.vehicles[0].occupied);
    }
    for _ in 5..16 {
        sim.step(FIXED_DT, &interact);
        assert_eq!(sim.player_control, ControlMode::OnFoot);
    }
    sim.world.box_colliders.remove(0);
    let car = &sim.vehicles[0];
    let door = (car.position + car.rotation * car.spec.ped_door_local).with_y(0.);
    sim.pedestrian.position = door + Vec3::X * 1.81;
    assert_eq!(sim.entry_target(), None);
    sim.pedestrian.position = door + Vec3::X * 1.79;
    sim.pedestrian.yaw *= -1.;
    assert_eq!(sim.entry_target(), None);
    sim.pedestrian.yaw *= -1.;
    sim.vehicles[0].velocity = Vec3::Z * 5.01;
    assert_eq!(sim.entry_target(), None);
    sim.vehicles[0].velocity = Vec3::Z * 5.;
    assert!(sim.hud_snapshot().nearby_car_prompt.is_some());
    sim.step(FIXED_DT, &interact);
    assert_eq!(sim.player_vehicle_index(), Some(0));

    // A car that still rolls must not remove the actor while the same enterVehicle
    // call is retried. Walls at the doors do not matter to a script (0x1009de92).
    let mut sim = parked_session();
    let rt = sim.mission_runtime.as_mut().unwrap();
    let driver = rt.script.objects.len() as i32;
    rt.script.objects.push("driver".into());
    rt.pedestrians.insert(driver, sim.pedestrian.clone());
    let target = rt.vehicle_handle(&sim.vehicles[0]).unwrap();
    let car = &sim.vehicles[0];
    let door = car.spec.ped_door_local;
    for offset in [door, door.with_x(-door.x)] {
        sim.world
            .box_colliders
            .push(wall(car.position + offset, 0.05, 2.));
    }
    for attempt in 0..4 {
        sim.vehicles[0].velocity = Vec3::Z * if attempt == 3 { 5. } else { 5.01 };
        let mut view = MissionWorldView {
            vehicles: &mut sim.vehicles,
            world: &sim.world,
            pedestrian: &mut sim.pedestrian,
            control: &mut sim.player_control,
            sim_time: sim.sim_time,
            difficulty: sim.ai_skill,
            any_keypress: false,
            potato: None,
            recent_attacks: &[],
        };
        assert_eq!(rt.enter_vehicle(driver, target, &mut view), attempt == 3);
        assert_eq!(rt.pedestrians.contains_key(&driver), attempt != 3);
        assert_eq!(sim.vehicles[0].occupied, attempt == 3);
    }
}

#[test]
fn wave65_suspension_hill_hold_splash_and_turret_slew() {
    let mut sim = parked_session();
    let mut car = sim.vehicles[0].clone();
    car.occupied = true;
    car.is_player = true;
    car.position.y = 2.;
    let mut bottomed = false;
    for _ in 0..320 {
        step_vehicle(&mut car, VehicleInput::default(), &sim.world, FIXED_DT);
        bottomed |= car
            .wheel_travel
            .iter()
            .any(|&t| t >= 0.199 * car.spec.wheel_radius);
        assert!(car.position.is_finite() && car.velocity.is_finite());
    }
    assert!(bottomed && car.grounded && car.velocity.length() < 0.05);
    assert!(car.wheel_travel.iter().all(|t| t.abs() < 0.02));
    let slope = Quat::from_rotation_x(15.8_f32.to_radians());
    let p = Vec3::new(180., 12., 180.);
    deck(&mut sim.world, 1, p, slope);
    for brake in [0., 1.] {
        car.reset_at(p, slope);
        car.velocity = car.forward() * 0.4;
        for _ in 0..320 {
            step_vehicle(
                &mut car,
                VehicleInput {
                    handbrake: true,
                    brake,
                    ..Default::default()
                },
                &sim.world,
                FIXED_DT,
            );
        }
        assert!(
            car.grounded && car.position.distance(p) < 0.2 && car.speed_mps < 0.01,
            "{brake}: {:?} {:?}",
            car.position,
            car.velocity
        );
    }

    car.reset_at(Vec3::new(200., 0., 200.), Quat::IDENTITY);
    let mut turret = WeaponSlot::from_wdf(
        &i82_formats::ascii::WeaponDef {
            yaw_rate: Some(2.),
            pitch_rate: Some(0.05),
            ..Default::default()
        },
        "Top_Turret",
    );
    let mut target = car.clone();
    target.position += Vec3::new(5., 100., 0.);
    weapons::step_turret_slew(&mut turret, &car, Some(&target), 0.1);
    assert!((turret.turret_yaw - 0.2).abs() < 1e-5 && (turret.turret_pitch - 0.005).abs() < 1e-5);
    for angle in [45_f32, -15.] {
        target.position.y = angle.signum() * 100.;
        // The normalized vertical residual is recomputed on each update.
        for _ in 0..2400 {
            weapons::step_turret_slew(&mut turret, &car, Some(&target), FIXED_DT);
        }
        assert!((turret.turret_pitch - angle.to_radians()).abs() < 1e-5);
    }

    turret.turret_yaw = std::f32::consts::PI - 0.01;
    target.position = car.position + Vec3::new(-1., 0., -10.);
    weapons::step_turret_slew(&mut turret, &car, Some(&target), 0.01);
    assert!((turret.turret_yaw + std::f32::consts::PI - 0.01).abs() < 1e-5);
    let hit = car.position + Vec3::Y * 0.9;
    let mut cars = [car.clone(), car.clone(), car];
    for (i, v) in cars.iter_mut().enumerate() {
        v.id = i as u32 + 1;
        v.position.x += [1., 5., 10.][i];
    }
    let mut events = Vec::new();
    weapons::apply_projectile_hit(
        &rocket(hit, Vec3::ZERO, 10.),
        hit,
        Some(0),
        &mut cars,
        &mut events,
        &mut Vec::new(),
    );
    let hits: Vec<_> = events
        .iter()
        .filter_map(|ev| match ev {
            SimEvent::VehicleHit {
                target_id, damage, ..
            } => Some((*target_id, *damage)),
            _ => None,
        })
        .collect();
    assert_eq!(hits, [(1, 200.), (2, 148.38)]);
    for (distance, cosmetic, expected) in [
        (0., false, 50.),
        (0., true, 100.),
        (2., false, 65.),
        (4., false, 100.),
        (2., true, 100.),
    ] {
        let mut session = parked_session();
        session.pedestrian.position = Vec3::new(160., 0., 160.);
        let center = session.pedestrian.position + Vec3::Y * 0.95;
        let mut shot = rocket(center + Vec3::X * distance, Vec3::ZERO, 4.);
        shot.cosmetic = cosmetic;
        shot.damage = 50.;
        shot.class = WeaponClass::Mortar;
        // Direct hits occur on a live sweep. Splash-only cases expire first.
        shot.remaining_life = if distance == 0. { FIXED_DT } else { 0. };
        session.projectiles.push(shot);
        let events = session.step(FIXED_DT, &PlayerCommand::default());
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, SimEvent::Explosion { .. }))
                .count(),
            1
        );
        assert!(
            (session.pedestrian.health - expected).abs() < 0.01,
            "{distance} {cosmetic}: {}",
            session.pedestrian.health
        );
    }
}
