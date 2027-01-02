use super::wave64::parked_session;
use super::*;
use crate::world::{GateInstance, MeshTri, SolidBoxCollider, make_mesh_collider};
use crate::{
    FIXED_DT, PlayerCommand, SimSession, VehicleInput, modes::GameMode, step_vehicle,
    tests::load_test_session_mode,
};

fn interact(sim: &mut SimSession) {
    // Exercise the doors after the prior handoff lock expires.
    for _ in 0..40 {
        if sim.interaction_delay <= 0.001 {
            break;
        }
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    sim.step(
        FIXED_DT,
        &PlayerCommand {
            toggle_exit_enter: true,
            ..Default::default()
        },
    );
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave66_continuous_parked_starts() {
    for level in ["t04", "t17", "t25"] {
        let Some(mut sim) = load_test_session_mode(level, GameMode::KillFest, true) else {
            return;
        };
        assert_eq!(sim.player_control, ControlMode::OnFoot);
        assert!(!sim.vehicles[0].occupied);
        // t17 starts 73 m from the car, as in retail.
        for t in 0..1200 {
            if t >= 60 && sim.entry_target() == Some(0) {
                break;
            }
            let d = (sim.vehicles[0].position - sim.pedestrian.position).with_y(0.);
            let mut cmd = PlayerCommand::default();
            // Signal the intro skip before boarding so the script moves
            // the pedestrian and leaves the parked chassis in place.
            cmd.vehicle.brake = if t == 0 { 0.1 } else { 0. };
            cmd.pedestrian.turn_yaw = (d.x.atan2(d.z) - sim.pedestrian.yaw) / FIXED_DT;
            cmd.pedestrian.move_forward = if d.length() > 2.5 { 1. } else { 0. };
            cmd.pedestrian.sprint = true;
            sim.step(FIXED_DT, &cmd);
        }
        assert_eq!(sim.entry_target(), Some(0), "{level}");
        assert!(sim.hud_snapshot().nearby_car_prompt.is_some());
        interact(&mut sim);
        for _ in 0..8 {
            sim.step(FIXED_DT, &PlayerCommand::default());
        }
        let rt = sim.mission_runtime.as_ref().unwrap();
        let expected = match level {
            "t04" => rt.pedestrians[&rt.object_id("skye").unwrap()].position,
            "t17" => {
                sim.vehicles
                    .iter()
                    .find(|v| v.matches_actor("ALEXUFO"))
                    .unwrap()
                    .position
            }
            _ => {
                sim.vehicles
                    .iter()
                    .find(|v| v.matches_actor("ronny"))
                    .unwrap()
                    .position
            }
        };
        assert_eq!(sim.active_mission_beacon(), Some(expected), "{level}");
        assert_eq!(sim.player_vehicle_index(), Some(0));
        interact(&mut sim);
        assert_eq!(sim.player_control, ControlMode::OnFoot);
        let to_car = sim.vehicles[0].position - sim.pedestrian.position;
        let mut cmd = PlayerCommand::default();
        cmd.pedestrian.turn_yaw = (to_car.x.atan2(to_car.z) - sim.pedestrian.yaw) / FIXED_DT;
        sim.step(FIXED_DT, &cmd);
        assert_eq!(sim.entry_target(), Some(0), "{level}");
        interact(&mut sim);
        assert_eq!(sim.player_vehicle_index(), Some(0));
        assert!(!sim.mission_runtime.as_ref().unwrap().is_failed());
        if level == "t17" {
            sim.vehicles
                .iter_mut()
                .find(|v| v.matches_actor("ALEXUFO"))
                .unwrap()
                .destroyed = true;
            sim.step(FIXED_DT, &PlayerCommand::default());
            let chopper = sim
                .vehicles
                .iter()
                .find(|v| v.matches_actor("ALEXCHOP"))
                .unwrap();
            assert_eq!(sim.active_mission_beacon(), Some(chopper.position));
        }
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave66_t11_replacement_walk_from_front() {
    let Some(mut sim) = load_test_session_mode("t11", GameMode::KillFest, true) else {
        return;
    };

    let old = sim
        .vehicles
        .iter()
        .position(|v| v.matches_actor("SSS1"))
        .unwrap();
    let new = sim
        .vehicles
        .iter()
        .position(|v| v.matches_actor("BlownUpCar"))
        .unwrap();
    for _ in 0..20 {
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    // Stage the dismount and enable SSS1's replacement phase. The complete
    // retail VM (including the thread at 6570) runs from its original entry.
    let rt = sim.mission_runtime.as_mut().unwrap();
    let car = &sim.vehicles[old];
    let local = car.spec.ped_door_local;
    let count = sim.world.box_colliders.len();
    for door in [local, local.with_x(-local.x)] {
        let pos = car.position + car.rotation * door;
        sim.world.box_colliders.push(wall(pos, 0.8, 0.8));
    }
    assert!(!rt.unseat_driver(&mut sim.vehicles[old], &sim.world, false));
    assert!(sim.vehicles[old].occupied && !rt.pedestrians.contains_key(&2));
    sim.world.box_colliders.truncate(count);
    assert!(rt.unseat_driver(&mut sim.vehicles[old], &sim.world, false));
    sim.vehicles[old].destroyed = true;
    let start = rt.pedestrians[&2].position;
    let place = start - Vec3::Z * 13.;
    sim.vehicles[new].reset_at(
        place.with_y(sim.world.sample_ground(place).height),
        Quat::IDENTITY,
    );
    rt.globals[19] = 1;
    // Nobody else's car stands nearer.
    for (i, car) in sim.vehicles.iter_mut().enumerate() {
        if i != new && car.position.distance(start) < 15. {
            car.position.x += 60.;
        }
    }
    let mut walked = false;
    for _ in 0..240 {
        sim.step(FIXED_DT, &PlayerCommand::default());
        let rt = sim.mission_runtime.as_ref().unwrap();
        if let Some(ped) = rt.pedestrians.get(&2) {
            walked |= ped.position.distance(start) > 8.;
            assert!(!sim.vehicles[new].occupied);
        }
    }
    assert!(walked);
    assert_eq!(sim.vehicles[new].mission_driver.as_deref(), Some("SSS1"));
    let rt = sim.mission_runtime.as_ref().unwrap();
    assert!(!rt.pedestrians.contains_key(&2));
    assert!(matches!(
        rt.actor_order("SSS1"),
        Some(ActorOrder::Attack(_))
    ));
}

pub(crate) fn triangle(a: Vec3, b: Vec3, c: Vec3) -> MeshTri {
    let min = a.min(b).min(c);
    let max = a.max(b).max(c);
    let n = (b - a).cross(c - a).normalize();
    MeshTri {
        surface: None,
        a,
        b,
        c,
        normal: n,
        faces_up: n.y > 0.0,
        min_x: min.x,
        min_y: min.y,
        min_z: min.z,
        max_x: max.x,
        max_y: max.y,
        max_z: max.z,
    }
}

pub(super) fn deck(world: &mut SimWorld, p: Vec3, rot: Quat) {
    let [a, b, c] =
        [(-30., -30.), (0., 30.), (30., -30.)].map(|(x, z)| p + rot * Vec3::new(x, 0., z));
    world.mesh_colliders.push(
        make_mesh_collider(None, "deck".into(), true, vec![triangle(a, b, c)], vec![]).unwrap(),
    );
}

pub(crate) fn wall(p: Vec3, x: f32, z: f32) -> SolidBoxCollider {
    SolidBoxCollider {
        center: p + Vec3::Y,
        half_extents: Vec3::new(x, 1., z),
        rotation: Quat::IDENTITY,
        inv_rotation: Quat::IDENTITY,
        bounding_radius_xz: x.hypot(z),
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave66_banked_deck_obstructed_exit_and_reentry() {
    check_banked_deck(parked_session());
    if let Some(sim) = load_test_session_mode("t25", GameMode::KillFest, true) {
        check_banked_deck(sim);
    }
}

fn check_banked_deck(mut sim: SimSession) {
    let p = sim.vehicles[0].position + Vec3::Y * 12.;
    let rot = Quat::from_rotation_z(0.26) * Quat::from_rotation_x(0.08);
    deck(&mut sim.world, p, rot);
    let car = &mut sim.vehicles[0];
    car.reset_at(p, rot);
    // Extend the barrier below the tilted deck so the downhill
    // clearance ray cannot pass underneath it.
    sim.world
        .box_colliders
        .push(wall(p - Vec3::X * 1.2 - Vec3::Y * 0.6, 0.1, 3.));
    sim.pedestrian = PedestrianState::start_at_parked_car(car, &sim.world).unwrap();
    assert!(sim.pedestrian.position.y > p.y + 0.35);
    assert_eq!(sim.entry_target(), Some(0));
    interact(&mut sim);
    assert_eq!(sim.player_vehicle_index(), Some(0));
    sim.world
        .box_colliders
        .push(wall(p + Vec3::X * 1.2, 0.1, 3.));
    interact(&mut sim);
    assert_eq!(sim.player_vehicle_index(), Some(0));
    sim.world.box_colliders.pop();
    interact(&mut sim);
    assert_eq!(sim.player_control, ControlMode::OnFoot);
    assert!(sim.pedestrian.position.y > p.y && sim.pedestrian.grounded);
    let to_car = sim.vehicles[0].position - sim.pedestrian.position;
    let mut cmd = PlayerCommand::default();
    cmd.pedestrian.turn_yaw = (to_car.x.atan2(to_car.z) - sim.pedestrian.yaw) / FIXED_DT;
    sim.step(FIXED_DT, &cmd);
    interact(&mut sim);
    assert_eq!(sim.player_vehicle_index(), Some(0));
}

#[test]
fn wave66_hill_hold_brake_tiers_and_reverse() {
    let mut sim = parked_session();
    let p = Vec3::new(160., 12., 160.);
    let mut car = sim.vehicles[0].clone();
    car.is_player = true;
    car.occupied = true;
    let hold = VehicleInput {
        handbrake: true,
        brake: 1.,
        ..Default::default()
    };
    for grade in [15.8_f32, 29.9, 30.1] {
        let rot = Quat::from_rotation_x(grade.to_radians());
        sim.world.mesh_colliders.clear();
        deck(&mut sim.world, p, rot);
        for damage in [0., 0.125, 0.375, 0.625, 0.875] {
            car.reset_at(p, rot);
            car.internal_damage.brakes = damage;
            for _ in 0..120 {
                step_vehicle(&mut car, hold, &sim.world, FIXED_DT);
            }

            if grade < 16. {
                assert!(car.position.distance(p) < 0.2 && car.speed_mps < 0.01);
                // The rear lock holds the car even with reverse selected.
                assert_eq!(car.gear, -1);
                step_vehicle(
                    &mut car,
                    VehicleInput {
                        handbrake: false,
                        ..hold
                    },
                    &sim.world,
                    FIXED_DT,
                );
                assert_eq!(car.gear, -1);
            } else {
                assert!(car.position.z > p.z + 0.3);
            }
        }
    }
    // The rear handbrake bypasses the service pedal even on the
    // weakest package with exhausted service brakes.
    let slope = Quat::from_rotation_x(0.27);
    sim.world.mesh_colliders.clear();
    deck(&mut sim.world, p, slope);
    car.spec.brakes_force = 2.;
    for damaged in [false, true] {
        car.reset_at(p, slope);
        if damaged {
            car.internal_damage.brakes = 1.;
        }
        for _ in 0..80 {
            step_vehicle(&mut car, hold, &sim.world, FIXED_DT);
        }
        assert!(car.position.distance(p) < 0.2 && car.speed_mps < 0.01);
    }
    car.spec.brakes_force = 12.;
    car.reset_at(p, slope);
    sim.world.mesh_colliders.clear();
    // Diagonal deck edge x + z = -1 misses just the rear right wheel.
    let [a, b, c] =
        [(-7., 6.), (6., 6.), (6., -7.)].map(|(x, z)| p + car.rotation * Vec3::new(x, 0., z));
    sim.world.mesh_colliders.push(
        make_mesh_collider(None, "edge".into(), true, vec![triangle(a, b, c)], vec![]).unwrap(),
    );
    car.internal_damage.brakes = 0.;
    step_vehicle(&mut car, hold, &sim.world, FIXED_DT);
    assert!(car.prev_wheel_comp[..3].iter().all(|&c| c > 0.));
    assert_eq!(car.prev_wheel_comp[3], 0.);
    // 0x10062150 asks for ground, not for all four wheels.
    assert_eq!(car.velocity.z, 0.);
}

#[test]
fn wave66_half_cell_gap_and_deep_pocket() {
    let mut sim = parked_session();
    let start = Vec3::new(150., 0., 150.);
    let goal = start + Vec3::Z * 16.;
    for x in [3.25, 12.75] {
        sim.world.box_colliders = vec![
            wall(start + Vec3::new(x - 16.6, 0., 6.), 16., 0.2),
            wall(start + Vec3::new(x + 8.6, 0., 6.), 8., 0.2),
            wall(start + Vec3::new(-2., 0., 3.), 0.2, 3.),
        ];
        let mut ped = PedestrianState {
            position: start,
            ..Default::default()
        };
        let mut crossed = false;
        for _ in 0..720 {
            ped.walk_to(goal, &sim.world, FIXED_DT);
            assert!(
                sim.world
                    .resolve_horizontal_collision(ped.position, 0.54, 0.85)
                    .is_none()
            );
            if (ped.position.z - start.z - 6.).abs() < 0.05 {
                assert!(
                    (ped.position.x - start.x - x).abs() < 0.06,
                    "{x} {:?}",
                    ped.position
                );
                crossed = true;
            }
        }
        assert!(
            crossed && ped.position.distance(goal) < 1.6,
            "{x} {:?} {}",
            ped.position,
            ped.searches
        );
        assert!(ped.searches <= 2);
    }
}

pub(crate) fn panel(p: Vec3, span: Vec3) -> [MeshTri; 2] {
    let top = p + Vec3::Y * 4.;
    [
        triangle(p, top, top + span),
        triangle(p, top + span, p + span),
    ]
}

#[test]
fn wave66_walkers_at_closing_and_reopening_gate() {
    let mut sim = parked_session();
    let gate = Vec3::new(180., 0., 180.);
    sim.world.mesh_colliders.push(
        make_mesh_collider(
            Some(7),
            "leaf".into(),
            false,
            vec![],
            panel(gate - Vec3::X * 50., Vec3::X * 100.).into(),
        )
        .unwrap(),
    );
    sim.world.gates.push(GateInstance {
        prop_id: 7,
        name: "Gate_Object".into(),
        position: gate,
        open_progress: 1.,
        hold_timer: Some(0.),
        model_file: String::new(),
        animation_duration: 1. / 0.95,
        open_sound: String::new(),
        close_sound: String::new(),
        collider_idx: Some(0),
        is_open_state: true,
    });
    let rt = sim.mission_runtime.as_mut().unwrap();
    let mut goals = vec![];
    for n in 0..8 {
        let id = rt.script.objects.len() as i32;
        let name = format!("walker{n}");
        let origin = gate + Vec3::X * (n as f32 * 2. - 7.);
        let goal = origin + Vec3::Z * 8.;
        rt.script.objects.push(name.clone());
        rt.pedestrians.insert(
            id,
            PedestrianState {
                position: origin - Vec3::Z * 8.,
                ..Default::default()
            },
        );
        rt.actor_orders.insert(name, ActorOrder::Goto(goal));
        goals.push((id, goal));
    }
    let mut previous = 0;
    for t in 0..600 {
        if t == 200 {
            sim.world.gates[0].hold_timer = Some(4.);
        }
        sim.step(FIXED_DT, &PlayerCommand::default());
        let count: usize = sim
            .mission_runtime
            .as_ref()
            .unwrap()
            .pedestrians
            .values()
            .map(|p| p.searches)
            .sum();
        assert!(count - previous <= 1);
        previous = count;
        if (56..=200).contains(&t) {
            assert!(sim.world.mesh_colliders[0].active);
            for ped in sim.mission_runtime.as_ref().unwrap().pedestrians.values() {
                assert!(ped.position.z <= gate.z - 0.54);
            }
        }
    }
    let rt = sim.mission_runtime.as_ref().unwrap();
    for (id, goal) in goals {
        let ped = &rt.pedestrians[&id];
        assert!(
            ped.position.distance(goal) < 1.6,
            "{:?} {goal:?}",
            ped.position
        );
        assert!((1..=4).contains(&ped.searches), "{}", ped.searches);
    }
}

#[test]
fn wave66_irregular_prop_blast_and_late_join() {
    let mut sim = parked_session();
    let p = Vec3::new(160., 0., 160.);
    for (id, hp) in [(42, 100.), (43, 200.)] {
        let mut tris = panel(p, Vec3::X * 12.).to_vec();
        tris.extend(panel(p, Vec3::Z * 12.));
        sim.world
            .mesh_colliders
            .push(make_mesh_collider(Some(id), "L".into(), false, vec![], tris).unwrap());
        sim.world.breakables.push(BreakableProp {
            prop_id: id,
            team: 0,
            name: "tower".into(),
            center: p + Vec3::new(6., 2., 6.),
            half_extents: Vec3::new(6., 2., 6.),
            rotation: Quat::IDENTITY,
            inv_rotation: Quat::IDENTITY,
            bounding_radius_xz: 9.,
            is_window: false,
            weapon_only: true,
            explodes: false,
            hp,
            max_hp: hp,
            sound: String::new(),
            broken: false,
            impact_velocity: Vec3::ZERO,
            rammed: false,
        });
    }
    let mut join = parked_session();
    join.world.breakables = sim.world.breakables.clone();
    join.world.mesh_colliders = sim.world.mesh_colliders.clone();
    let blast = |sim: &mut SimSession, offset: Vec3, velocity: Vec3| {
        sim.projectiles.push(Projectile {
            id: 1,
            owner_vehicle_id: 77,
            class: crate::WeaponClass::OrbitalUplink,
            position: p + offset - velocity * FIXED_DT,
            velocity,
            max_speed: 600.,
            damage: 100.,
            splash_radius: 4.,
            remaining_life: FIXED_DT,
            target_vehicle_id: None,
            cosmetic: false,
            from_handgun: false,
            flight: Default::default(),
        });
        sim.step(FIXED_DT, &PlayerCommand::default())
            .into_iter()
            .filter_map(|e| {
                if let SimEvent::PropBroken { prop_id, .. } = e {
                    Some(prop_id)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
    };
    assert!(blast(&mut sim, Vec3::new(11., 2., 11.), Vec3::X).is_empty());
    assert_eq!(sim.world.breakables[0].hp, 100.);
    // Two metres from both faces, outside the actor sphere.
    assert!(blast(&mut sim, Vec3::splat(2.), Vec3::X).is_empty());
    assert_eq!(sim.world.breakables[0].hp, 100.);
    // 1.25 eighths from each actor. The uplink band rounds 75.625 to 76.
    let at = Vec3::new(6.625, 2., 6.);
    assert!(blast(&mut sim, at, Vec3::X).is_empty());
    assert_eq!(sim.world.breakables[0].hp, 24.);
    assert_eq!(sim.world.breakables[1].hp, 124.);
    assert_eq!(blast(&mut sim, at, Vec3::Y * 4.), [42]);
    assert!(!sim.world.mesh_colliders[0].active && sim.world.mesh_colliders[1].active);
    assert_eq!(blast(&mut sim, at, Vec3::Z * 4.), [43]);
    assert!(blast(&mut sim, at, Vec3::ONE).is_empty());
    for prop in sim.world.breakables.iter().rev() {
        join.apply_remote_prop_broken(prop.prop_id, prop.impact_velocity);
        join.apply_remote_prop_broken(prop.prop_id, Vec3::ZERO);
    }
    for i in 0..2 {
        assert_eq!(join.world.breakables[i].impact_velocity, Vec3::ZERO);
        assert_eq!(join.world.breakables[i].hp, 0.);
        assert!(!join.world.mesh_colliders[i].active);
    }
    assert_eq!(
        join.events
            .iter()
            .filter(|e| matches!(e, SimEvent::PropBroken { .. }))
            .count(),
        2
    );
}

#[test]
fn wave66_camera_interruption_skip_and_early_reveal() {
    use SlcOpcode::*;
    use i82_formats::slc::{SlcInstruction, SlcThreadInit};
    for skip in [false, true] {
        let mut sim = parked_session();
        let script = SlcScript {
            commands: [
                "reveal",
                "camTransDir",
                "camTransObj",
                "isCamDone",
                "waitForCamera",
                "popCam",
                "successAll",
                "isKeypress",
                "camIsArrived",
            ]
            .map(String::from)
            .into(),
            objects: vec!["van".into()],
            strings: vec![],
            paths: vec![],
            globals: vec![],
            threads: vec![SlcThreadInit {
                initial_pc: 0,
                param_count: 0,
                initial_slots: vec![],
            }],
            instructions: [
                (PushConst, 1),
                (ArgVal, 1),
                (CallBuiltin, 0),
                (CallBuiltin, 1),
                (YieldJump, 5),
                (CallBuiltin, 2),
                (YieldJump, 7),
                (CallBuiltin, 7),
                (JumpIfFalse, 10),
                (CallBuiltin, 5),
                (CallBuiltin, 3),
                (JumpIfFalse, 17),
                (CallBuiltin, 4),
                (JumpIfFalse, 17),
                (CallBuiltin, 8),
                (JumpIfFalse, 17),
                (CallBuiltin, 6),
                (YieldJump, 7),
            ]
            .into_iter()
            .map(|(op, arg)| SlcInstruction {
                opcode: op as i32,
                arg,
            })
            .collect(),
        };
        let mut rt = MissionRuntime::new(script, ObxObjectives::default());
        rt.bind_vehicles(&mut sim.vehicles, "van");
        rt.objective_targets.insert(1, &["van"]);
        rt.set_camera_callbacks(true);
        sim.mission_runtime = Some(rt);
        let tick = |sim: &mut SimSession| {
            sim.step(FIXED_DT, &PlayerCommand::default());
        };
        tick(&mut sim);
        assert_eq!(sim.active_mission_beacon(), Some(sim.vehicles[0].position));
        let first = sim
            .mission_runtime
            .as_ref()
            .unwrap()
            .pending_camera_transition()
            .unwrap();
        sim.vehicles[0].position.z += 3.;
        tick(&mut sim);
        assert_eq!(sim.active_mission_beacon(), Some(sim.vehicles[0].position));
        let rt = sim.mission_runtime.as_mut().unwrap();
        let second = rt.pending_camera_transition().unwrap();
        assert_ne!(first, second);
        assert!(!rt.complete_camera_transition(first));
        tick(&mut sim);
        assert!(!sim.mission_runtime.as_ref().unwrap().is_succeeded());
        if skip {
            let mut cmd = PlayerCommand::default();
            cmd.vehicle.brake = 1.;
            sim.step(FIXED_DT, &cmd);
        } else {
            assert!(
                sim.mission_runtime
                    .as_mut()
                    .unwrap()
                    .complete_camera_transition(second)
            );
            tick(&mut sim);
        }
        let rt = sim.mission_runtime.as_mut().unwrap();
        assert!(rt.is_succeeded());
        assert!(!rt.complete_camera_transition(second));
        assert!(rt.active_beacon().is_none());
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave66_retail_bridge_surface_splash() {
    let Some(mut sim) = load_test_session_mode("t09", GameMode::KillFest, true) else {
        return;
    };
    // The extreme vertex touches a supporting plane normal to d. A blast
    // two metres farther along d is exactly two metres from the whole mesh.
    let d = Vec3::new(1., 2., 3.).normalize();
    for name in ["Bridge11", "PTower"] {
        let prop = sim
            .world
            .breakables
            .iter()
            .position(|b| b.name == name)
            .unwrap();
        let b = &sim.world.breakables[prop];
        let vertex = sim
            .world
            .mesh_colliders
            .iter()
            .filter(|m| m.prop_id == Some(b.prop_id))
            .flat_map(|m| m.wall_tris.iter().chain(&m.floor_tris))
            .flat_map(|t| [t.a, t.b, t.c])
            .max_by(|a, b| d.dot(*a).total_cmp(&d.dot(*b)))
            .unwrap_or_else(|| panic!("{name} missing mesh"));
        let hp = b.hp;
        sim.world
            .damage_breakables_near(vertex + 2. * d, 4., 100., Vec3::ZERO);
        let loss = hp - sim.world.breakables[prop].hp;
        assert!((loss - 75.).abs() < 0.05, "{name} {loss}");
    }
}

/// 0x10062150: a car that has all but stopped stays where it is, whatever the slope.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave334_a_stopped_car_rests_on_any_slope() {
    let mut sim = parked_session();
    let p = Vec3::new(160., 12., 160.);
    let mut car = sim.vehicles[0].clone();
    car.is_player = true;
    car.occupied = true;
    for grade in [5_f32, 15., 25.] {
        let rot = Quat::from_rotation_x(grade.to_radians());
        sim.world.mesh_colliders.clear();
        deck(&mut sim.world, p, rot);
        car.reset_at(p, rot);
        let idle = VehicleInput::default();
        for _ in 0..40 {
            step_vehicle(&mut car, idle, &sim.world, FIXED_DT);
            car.velocity = Vec3::ZERO.with_y(car.velocity.y);
        }
        let at = car.position;
        for _ in 0..400 {
            step_vehicle(&mut car, idle, &sim.world, FIXED_DT);
        }
        assert!(
            car.position.distance(at) < 0.1,
            "{grade}: {}",
            car.position - at
        );
        // Reversing, a push or the throttle wakes it.
        let back = VehicleInput { brake: 1., ..idle };
        for _ in 0..80 {
            step_vehicle(&mut car, back, &sim.world, FIXED_DT);
        }
        assert!(car.position.distance(at) > 0.3, "{grade}");
    }
}
