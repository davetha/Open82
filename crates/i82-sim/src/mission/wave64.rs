use super::*;
use crate::{FIXED_DT, PlayerCommand, SimSession, VehicleInput, ai, step_vehicle};
use i82_formats::ascii::{MsaLevel, ObjectPlacement};
use i82_formats::slc::{SlcInstruction, SlcPath, SlcThreadInit};
use i82_vfs::MemoryOverlayProvider;

pub(super) fn parked_session() -> SimSession {
    let place = |file: &str, x: f32| ObjectPlacement {
        transform: glam::Mat3::IDENTITY.to_cols_array_2d(),
        position: [x, 0., 100.],
        file: file.into(),
        driver: None,
        driver_id: None,
        name: "van".into(),
        team: 0,
        extra_fields: vec![],
    };
    let msa = MsaLevel {
        user: Some(place("walker.stf", 110.)),
        objects: vec![place("user.vdf", 100.)],
        ..Default::default()
    };
    let vfs = MemoryOverlayProvider::new();
    // Empty script with seven zero-length sections.
    vfs.insert("test.slc", vec![0u8; 28]);
    let mut sim =
        SimSession::from_arena("test.msa", &msa, crate::tests::flat_terrain(), &vfs, None);
    // Sessions start USER at User_Header. These tests begin at the door.
    sim.pedestrian = PedestrianState::start_at_parked_car(&sim.vehicles[0], &sim.world).unwrap();
    sim
}

#[test]
fn wave64_continuous_objectives_and_live_beacons() {
    use SlcOpcode::*;
    let destination = Vec3::new(102., 0., 112.);
    let script = SlcScript {
        commands: [
            "reveal",
            "isWithin",
            "isDead",
            "success",
            "isWithinNav",
            "successAll",
            "failAll",
            "isCamDone",
            "waitForCamera",
            "isOpen",
        ]
        .map(String::from)
        .into(),
        objects: vec!["user".into(), "van".into(), "yard".into()],
        strings: vec![],
        paths: vec![SlcPath {
            name: "finish".into(),
            points: vec![destination.to_array()],
        }],
        threads: vec![SlcThreadInit {
            initial_pc: 0,
            param_count: 0,
            initial_slots: vec![],
        }],
        globals: vec![],
        instructions: [
            (PushConst, 0),
            (PushConst, 1),
            (PushConst, 2), // user, van, radius
            (CallBuiltin, 7),
            (JumpIfFalse, 3),
            (CallBuiltin, 8),
            (JumpIfFalse, 5),
            (ArgVal, 2),
            (CallBuiltin, 0), // 7: show moving target
            (ArgVal, 1),
            (ArgVal, 2),
            (ArgVal, 3),
            (CallBuiltin, 1),
            (YieldJump, 14),
            (ArgVal, 3),
            (CallBuiltin, 9),
            (JumpIfFalse, 13), // 14: wait for the gate
            (ArgVal, 2),
            (CallBuiltin, 3),
            (ArgVal, 3),
            (CallBuiltin, 0),
            (YieldJump, 22),
            (ArgVal, 1),
            (ArgVal, 1),
            (ArgVal, 3),
            (CallBuiltin, 4), // 22: fixed point
            (JumpIfFalse, 28),
            (CallBuiltin, 5),
            (ArgVal, 2),
            (CallBuiltin, 2),
            (JumpIfFalse, 32),
            (CallBuiltin, 6),
            (YieldJump, 22),
        ]
        .into_iter()
        .map(|(op, arg)| SlcInstruction {
            opcode: op as i32,
            arg,
        })
        .collect(),
    };
    for abort in [false, true] {
        let mut sim = parked_session();
        let mut rt = MissionRuntime::new(script.clone(), ObxObjectives::default());
        rt.bind_vehicles(&mut sim.vehicles, "van");
        sim.mission_runtime = Some(rt);
        sim.vehicles[0].position.x = 130.;
        sim.world.gates.push(crate::world::GateInstance {
            prop_id: 1,
            name: "door".into(),
            position: destination,
            open_progress: 0.,
            hold_timer: Some(0.),
            model_file: String::new(),
            animation_duration: 1. / 0.95,
            open_sound: String::new(),
            close_sound: String::new(),
            collider_idx: None,
            is_open_state: false,
        });
        sim.pedestrian.yaw = -std::f32::consts::FRAC_PI_2;
        sim.world.switches.push(crate::world::SwitchInstance {
            prop_id: 2,
            position: sim.pedestrian.position - Vec3::X,
            name: "yard".into(),
            forward: Vec3::X,
            is_open_state: false,
            sound: "click".into(),
        });
        let step = |sim: &mut SimSession, interact| {
            sim.step(
                FIXED_DT,
                &PlayerCommand {
                    toggle_exit_enter: interact,
                    ..Default::default()
                },
            );
        };
        step(&mut sim, false);
        assert_eq!(sim.active_mission_beacon(), Some(sim.vehicles[0].position));
        sim.vehicles[0].position.z += 12.;
        step(&mut sim, false);
        assert_eq!(sim.active_mission_beacon(), Some(sim.vehicles[0].position));
        assert!(!sim.world.gates[0].is_open_state);
        step(&mut sim, true);
        assert!(!sim.world.gates[0].is_open_state);
        assert!(sim.world.is_open("yard"));
        assert!(sim.active_mission_beacon().is_none());
        step(&mut sim, false);
        assert_eq!(sim.active_mission_beacon(), Some(destination));
        assert_eq!(
            sim.mission_runtime.as_ref().unwrap().completed_objectives(),
            &BTreeSet::from([1])
        );
        if abort {
            sim.vehicles[0].destroyed = true;
            step(&mut sim, false);
        } else {
            for _ in 0..400 {
                let to_goal = destination - sim.pedestrian.position;
                let turn = to_goal.x.atan2(to_goal.z) - sim.pedestrian.yaw;
                let mut cmd = PlayerCommand::default();
                cmd.pedestrian.turn_yaw = (turn / FIXED_DT).clamp(-3., 3.);
                cmd.pedestrian.move_forward = 1.;
                cmd.pedestrian.sprint = true;
                sim.step(FIXED_DT, &cmd);
                if sim.mission_runtime.as_ref().unwrap().is_succeeded() {
                    break;
                }
                assert_eq!(sim.active_mission_beacon(), Some(destination));
            }
        }
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert_eq!((rt.is_failed(), rt.is_succeeded()), (abort, !abort));
        assert!(sim.active_mission_beacon().is_none() && sim.active_mission_objective().is_none());
    }
}

#[test]
fn wave64_on_foot_starts_drivetrain_and_evade_audit() {
    let mut sim = parked_session();
    assert_eq!(sim.player_control, ControlMode::OnFoot);
    assert!(!sim.vehicles[0].occupied);
    assert!(
        sim.pedestrian.position.distance(sim.vehicles[0].position)
            > sim.vehicles[0].spec.half_width
    );
    sim.step(
        FIXED_DT,
        &PlayerCommand {
            toggle_exit_enter: true,
            ..Default::default()
        },
    );
    assert_eq!(sim.player_vehicle_index(), Some(0));
    // 0x1007ccba skips even the tick that finishes the crank.
    let mut car = sim.vehicles[0].clone();
    assert!(car.engine_running && car.ignition_delay() > 0.);
    for _ in 0..80 {
        step_vehicle(&mut car, VehicleInput::default(), &sim.world, FIXED_DT);
    }
    assert_eq!(car.ignition_delay(), 0.);
    let car = &car;
    for (damage, gear) in [(0.374, 4), (0.375, 2), (0.625, 1), (0.874, 1), (0.875, 0)] {
        let mut test = car.clone();
        test.velocity = test.forward() * 60.;
        test.internal_damage.transmission = damage;
        // A just-entered car can still have the all-air flag. Only
        // the gripped path applies the transmission cap (0x1007cdc3).
        for grounded in [true, false] {
            let mut sample = test.clone();
            sample.grounded = grounded;
            sample.skidding = false;
            step_vehicle(&mut sample, VehicleInput::default(), &sim.world, FIXED_DT);
            assert_eq!(sample.gear, if grounded { gear } else { 4 });
            assert_eq!(MissionRuntime::drivable(&sample), gear != 0);
        }
    }
    let mut other = car.clone();
    other.internal_damage.engine = 0.875;
    step_vehicle(&mut other, VehicleInput::default(), &sim.world, FIXED_DT);
    let mut running = car.clone();
    step_vehicle(&mut running, VehicleInput::default(), &sim.world, FIXED_DT);
    assert_eq!((other.gear, other.rpm), (running.gear, running.rpm));
    assert!(!MissionRuntime::drivable(&other));
    // Neither the driver nor the roof rules a car out (0x10011080).
    other.reset_at(car.position, Quat::from_rotation_z(std::f32::consts::PI));
    assert!(other.overturned && other.occupied && MissionRuntime::usable(&other));
    other.flip_upright();
    other.velocity = Vec3::ZERO;
    assert!(other.up().y > 0.99 && !other.overturned && MissionRuntime::usable(&other));
    other.velocity = Vec3::X * 2.1;
    assert!(!MissionRuntime::usable(&other));
    other.velocity = Vec3::ZERO;
    let goal = car.position + Vec3::Z * 20.;
    other.position = car.position + Vec3::X * 5.;
    let offset = ai::evade_goal(car, goal, &other) - goal;
    assert!(offset.x < 0. && offset.length() <= 8.01);
    assert_eq!(ai::evade_goal(car, car.position, &other), car.position);
    other.position.x += 50.;
    assert_eq!(ai::evade_goal(car, goal, &other), goal);
}

#[test]
fn wave64_walker_detours_around_a_wall() {
    let mut sim = parked_session();
    let start = Vec3::new(150., 0., 150.);
    let goal = start + Vec3::Z * 16.;
    sim.world
        .box_colliders
        .push(crate::world::SolidBoxCollider {
            center: start + Vec3::new(0., 1., 8.),
            half_extents: Vec3::new(3., 1., 0.2),
            rotation: Quat::IDENTITY,
            inv_rotation: Quat::IDENTITY,
            bounding_radius_xz: 3.1,
        });
    let rt = sim.mission_runtime.as_mut().unwrap();
    rt.script.objects.push("walker".into());
    let id = rt.object_id("walker").unwrap();
    rt.pedestrians.insert(
        id,
        PedestrianState {
            position: start,
            ..Default::default()
        },
    );
    rt.actor_orders
        .insert("walker".into(), ActorOrder::Goto(goal));
    let mut widest = 0f32;
    for _ in 0..480 {
        sim.sim_time += FIXED_DT;
        sim.step_mission_runtime(FIXED_DT, false);
        let p = sim.mission_runtime.as_ref().unwrap().pedestrians[&id].position;
        assert!(
            sim.world
                .resolve_horizontal_collision(p, 0.54, 0.85)
                .is_none()
        );
        widest = widest.max((p.x - start.x).abs());
    }
    let p = sim.mission_runtime.as_ref().unwrap().pedestrians[&id].position;
    assert!(
        widest > 3.5 && p.distance(goal) < 1.6,
        "{p:?}, lateral extent {widest}"
    );
}

#[test]
fn wave64_parked_start_uses_unobstructed_passenger_door() {
    let mut sim = parked_session();
    let car = &mut sim.vehicles[0];
    car.reset_at(car.position, Quat::from_rotation_y(1.2));
    let left = car.rotation * Vec3::X;
    let wall = crate::world::SolidBoxCollider {
        center: car.position + left * 1.75 + Vec3::Y,
        half_extents: Vec3::new(0.1, 1., 4.),
        rotation: car.rotation,
        inv_rotation: car.rotation.inverse(),
        bounding_radius_xz: 4.1,
    };
    sim.world.box_colliders.push(wall.clone());
    sim.pedestrian = PedestrianState::start_at_parked_car(car, &sim.world).unwrap();
    assert!((sim.pedestrian.position - car.position).dot(left) < -car.spec.half_width);
    sim.world
        .box_colliders
        .push(crate::world::SolidBoxCollider {
            center: wall.center - left * 3.5,
            ..wall
        });
    assert!(PedestrianState::start_at_parked_car(car, &sim.world).is_none());
    sim.world.box_colliders.pop();
    let mut cmd = PlayerCommand::default();
    cmd.pedestrian.interact_vehicle = true;
    sim.step(FIXED_DT, &cmd);
    assert_eq!(sim.player_vehicle_index(), Some(0));
}

#[test]
fn wave64_background_objective_keeps_its_own_target() {
    use SlcOpcode::*;
    let mut sim = parked_session();
    let point = Vec3::new(110., 0., 130.);
    let script = SlcScript {
        commands: ["reveal", "isWithin", "isWithinNav", "success"]
            .map(String::from)
            .into(),
        objects: vec!["user".into(), "van".into()],
        strings: vec![],
        paths: vec![SlcPath {
            name: "door".into(),
            points: vec![point.to_array()],
        }],
        globals: vec![],
        threads: [0, 10]
            .map(|initial_pc| SlcThreadInit {
                initial_pc,
                param_count: 0,
                initial_slots: vec![],
            })
            .into(),
        instructions: [
            // The first thread reveals objective one, then waits a tick to bind its actor.
            (PushConst, 0),
            (PushConst, 1),
            (ArgVal, 2),
            (CallBuiltin, 0),
            (YieldJump, 5),
            (ArgVal, 1),
            (ArgVal, 2),
            (ArgVal, 2),
            (CallBuiltin, 1),
            (YieldJump, 9),
            // Objective two is in the foreground while the actor binds.
            (PushConst, 0),
            (PushConst, 2),
            (ArgVal, 2),
            (CallBuiltin, 0),
            (ArgVal, 1),
            (ArgVal, 1),
            (ArgVal, 2),
            (CallBuiltin, 2),
            (YieldJump, 19),
            (YieldJump, 20),
            (ArgVal, 2),
            (CallBuiltin, 3),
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
    sim.mission_runtime = Some(rt);
    for _ in 0..2 {
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert_eq!(sim.active_mission_beacon(), Some(point));
    }
    sim.step(FIXED_DT, &PlayerCommand::default());
    assert_eq!(sim.active_mission_beacon(), Some(sim.vehicles[0].position));
    sim.vehicles[0].destroyed = true;
    sim.step(FIXED_DT, &PlayerCommand::default());
    assert!(sim.active_mission_beacon().is_none());
}
