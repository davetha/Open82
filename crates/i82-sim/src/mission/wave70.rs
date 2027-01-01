use super::wave64::parked_session;
use super::wave66::{deck, panel, wall};
use super::wave67::actor;
use super::wave68::disable_survivor;
use super::wave68::{SPAN, crest};
use super::wave69::{assert_released, on_bridge, stop_in_first, survivor_session, traverse};
use super::*;
use crate::{
    FIXED_DT, PlayerCommand, VehicleInput, modes::GameMode, step_vehicle,
    tests::load_test_session_mode,
};

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave70_t11_ground_zero_boundary() {
    for (offset, phase) in [(-1, 4), (0, 5), (1, 5)] {
        let Some((mut sim, i)) = survivor_session() else {
            return;
        };
        disable_survivor(&mut sim.vehicles[i]);
        for _ in 0..320 {
            sim.step(FIXED_DT, &PlayerCommand::default());
            if !sim.vehicles[i].occupied {
                break;
            }
        }
        // SSS7's thread exits after thread 36 has checked occupancy. Stage
        // USER one world-coordinate ULP either side of the strict 3D check.
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert!(rt.pedestrians[&8].health > 0.);
        assert_eq!(rt.threads[36].pc, 4881);
        let origin = rt.path_anchor(8).unwrap();
        let edge = origin.x + 350.;
        let x = match offset {
            -1 => edge.next_down(),
            1 => edge.next_up(),
            _ => edge,
        };
        // Hold Y at the anchor and sample the VM before suspension moves it.
        sim.vehicles[0].reset_at(origin.with_x(x), Quat::IDENTITY);
        sim.step_mission_runtime(FIXED_DT, false);
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert_eq!(rt.globals[17], phase, "offset={offset}");
        assert!(!rt.is_failed() && rt.threads[36].finished);
        assert!(
            sim.player_position()
                .distance(rt.path_anchor(if phase == 4 { 5 } else { 4 }).unwrap())
                < 3.
        );
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave70_t11_survivor_escape() {
    let Some((mut sim, i)) = survivor_session() else {
        return;
    };
    // Feed only chassis poses at the current scripted targets. The route
    // cursor, arrival test, escape flag and timers belong to the VM.
    let mut waypoints = 0;
    let mut clocks = [None; 2];
    for _ in 0..800 {
        let rt = sim.mission_runtime.as_ref().unwrap();
        if rt.globals[33] == 0 {
            let Some(ActorOrder::Goto(p)) = rt.actor_order("SSS7") else {
                panic!("no escape route")
            };
            assert!(matches!(rt.routes["SSS7"], Route::Path { path: 3, .. }));
            sim.vehicles[i].reset_at(*p, Quat::IDENTITY);
            waypoints += 1;
        }
        sim.step(FIXED_DT, &PlayerCommand::default());
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert!(sim.vehicles[i].occupied && sim.vehicles[i].is_active());
        assert_eq!(rt.globals[26], 6);
        let now = (sim.sim_time * 10. + 0.5).round_ties_even() as i32;
        let timer = rt.read_cell(36, StackCell::LocalRef(18));
        match rt.threads[36].pc {
            4881 => continue,
            4953 => {
                assert_eq!(rt.globals[33], 1);
                assert_eq!(*clocks[0].get_or_insert(now), timer);
                assert!(now - timer <= 5);
            }
            4971 => {
                assert_eq!(*clocks[1].get_or_insert(now), timer);
                assert_eq!(timer - clocks[0].unwrap(), 6);
                assert!(now - timer <= 50);
            }
            4720 if rt.threads[36].finished => {
                assert_eq!(now - clocks[1].unwrap(), 51);
                assert!(waypoints > 1 && rt.is_failed() && !rt.is_succeeded());
                assert_eq!(rt.completed_objectives, BTreeSet::from([1]));
                assert!(rt.active_objectives.is_empty() && rt.active_beacon().is_none());
                let events = delayed_result(&mut sim, 4);
                assert!(events.iter().any(|e| matches!(
                    e,
                    SimEvent::MissionResult {
                        succeeded: false,
                        ..
                    }
                )));
                return;
            }
            pc => panic!("unexpected PC {pc}"),
        }
    }
    panic!("no escape result");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave70_t09_adjacent_span_landings() {
    for front_first in [true, false] {
        let Some((mut sim, i, bi)) = on_bridge() else {
            return;
        };
        let cars = [i, actor(&sim, "Creep4")];
        let front = &sim.world.breakables[bi];
        let rear = sim
            .world
            .breakables
            .iter()
            .find(|b| b.name == "Bridge12")
            .unwrap();
        let seam = front
            .center
            .midpoint(rear.center)
            .with_y(sim.vehicles[i].position.y);
        let mut ids = [front.prop_id, rear.prop_id];
        if !front_first {
            ids.reverse();
        }
        // Stage both convoy chassis abreast and slow enough to land inside
        // the two-span opening. Leave both drivers under convoy AI.
        for (k, x) in cars.into_iter().zip([-3., 3.]) {
            let v = &mut sim.vehicles[k];
            v.reset_at(seam + Vec3::X * x, Quat::IDENTITY);
            v.velocity.z = 4.;
        }
        sim.step(FIXED_DT, &PlayerCommand::default());
        for k in cars {
            assert_eq!(sim.vehicles[k].prev_wheel_on_prop, [true; 4]);
        }
        for (n, id) in ids.into_iter().enumerate() {
            let impact = -Vec3::Y * (n + 1) as f32;
            sim.apply_remote_prop_broken(id, impact);
            sim.apply_remote_prop_broken(id, Vec3::X);
            assert_eq!(
                sim.events
                    .iter()
                    .filter(|e| matches!(e, SimEvent::PropBroken { prop_id, .. } if *prop_id == id))
                    .count(),
                1
            );
            let b = sim
                .world
                .breakables
                .iter()
                .find(|b| b.prop_id == id)
                .unwrap();
            assert!(b.broken && b.hp == 0. && b.impact_velocity == impact);
            for k in cars {
                let v = &sim.vehicles[k];
                if n == 0 {
                    assert!(v.grounded);
                    for w in 0..4 {
                        let supported = (w < 2) != front_first;
                        assert_eq!(v.prev_wheel_on_prop[w], supported);
                        if supported {
                            assert!(v.prev_wheel_comp[w] > 0.1);
                        } else {
                            assert!(
                                v.prev_wheel_comp[w] == 0.
                                    && v.wheel_travel[w] < 0.
                                    && !v.wheel_skidding[w]
                            );
                        }
                    }
                } else {
                    assert_released(&sim, k);
                }
            }
        }
        let mut landed = [false; 2];
        for tick in 1..=220 {
            let before = cars.map(|k| (sim.vehicles[k].position.y, sim.vehicles[k].velocity.y));
            sim.step(FIXED_DT, &PlayerCommand::default());
            for (j, k) in cars.into_iter().enumerate() {
                let v = &sim.vehicles[k];
                let floor = sim.world.sample_ground(v.position);
                assert!(!floor.on_driveable_prop && floor.height < seam.y - 25.);
                assert!(v.is_active() && v.prev_wheel_on_prop == [false; 4]);
                let gap = v.position.y - floor.height;
                if !landed[j] {
                    let (y, vy) = before[j];
                    if v.grounded {
                        assert!(gap.abs() < 0.6 && vy < -30. && v.velocity.y > vy);
                        assert!(v.prev_wheel_comp.iter().any(|&c| c > 0.));
                        landed[j] = true;
                    } else {
                        assert_released(&sim, k);
                        assert!(
                            v.position.y < y
                                && (v.velocity.y - vy + crate::vehicle::GRAVITY * FIXED_DT).abs()
                                    < 0.01
                        );
                    }
                }
                assert!(gap >= -1.15);
                if tick >= 205 {
                    assert!(
                        landed[j]
                            && v.grounded
                            && v.in_water
                            && v.prev_wheel_comp.iter().all(|&c| c > 0.1)
                    );
                    assert!(gap.abs() < 0.01 && v.velocity.y.abs() < 0.02);
                }
            }
        }
    }
}

pub(super) fn inclined_gate(world: &mut SimWorld, gate: Vec3, yaw: Quat, slope: f32) {
    use crate::world::{GateInstance, make_mesh_collider};
    let right = yaw * Vec3::X;
    deck(world, gate, yaw * Quat::from_rotation_x(-slope));
    for side in [-1., 1.] {
        let mut w = wall(gate + right * (side * 48.6), 48., 0.15);
        w.rotation = yaw;
        w.inv_rotation = yaw.inverse();
        world.box_colliders.push(w);
    }
    world.mesh_colliders.push(
        make_mesh_collider(
            Some(7),
            "leaf".into(),
            false,
            vec![],
            panel(gate - right, right * 2.).into(),
        )
        .unwrap(),
    );
    world.gates.push(GateInstance {
        prop_id: 7,
        name: "Gate_Object".into(),
        position: gate,
        open_progress: 0.,
        hold_timer: Some(0.),
        model_file: String::new(),
        animation_duration: 1. / 0.95,
        open_sound: String::new(),
        close_sound: String::new(),
        collider_idx: Some(1),
        is_open_state: false,
    });
}

#[test]
fn wave70_rotated_gate_walkers() {
    let mut sim = parked_session();
    let gate = Vec3::new(180., 12., 180.);
    let yaw = Quat::from_rotation_y(0.54);
    let slope = 0.12_f32;
    let right = yaw * Vec3::X;
    let forward = yaw * Vec3::Z;
    let uphill = forward + Vec3::Y * slope.tan();
    inclined_gate(&mut sim.world, gate, yaw, slope);
    let rt = sim.mission_runtime.as_mut().unwrap();
    let walkers = [-6., -4., 4., 6., 0.].map(|x| {
        let id = rt.script.objects.len() as i32;
        let name = format!("walker{id}");
        let start = gate + right * x - uphill * 0.8;
        let goal = gate + right * x + uphill * 10.;
        rt.script.objects.push(name.clone());
        rt.actor_orders.insert(name, ActorOrder::Goto(goal));
        rt.pedestrians.insert(
            id,
            PedestrianState {
                // The gates in this test are timed for this pace.
                jog_speed: 6.84,
                position: start,
                ..Default::default()
            },
        );
        (id, goal)
    });
    let mut previous = (0, 0);
    let mut crossed = [false; 5];
    let mut reopened = None;
    for t in 0..900 {
        if t == 80 {
            sim.world.gates[0].hold_timer = Some(30.);
        }
        let peds = &sim.mission_runtime.as_ref().unwrap().pedestrians;
        let before = walkers.map(|(id, _)| peds[&id].position);
        sim.step(FIXED_DT, &PlayerCommand::default());
        let solid = sim.world.mesh_colliders[1].active;
        if !solid && reopened.is_none() {
            assert!(t > 80);
            reopened = Some(t);
        }
        let peds = &sim.mission_runtime.as_ref().unwrap().pedestrians;
        let total = peds.values().map(|p| p.searches).sum::<usize>();
        let work = peds.values().map(|p| p.expanded).sum::<usize>();
        assert!(total - previous.0 <= 1 && work - previous.1 <= 16_770);
        previous = (total, work);
        for (j, (id, _)) in walkers.into_iter().enumerate() {
            let p = &peds[&id];
            let d = p.position - gate;
            let z = d.dot(forward);
            assert!(
                p.grounded
                    && (d.y - z * slope.tan()).abs() < 0.002
                    && (before[j].y - p.position.y).abs() < 0.02
            );
            if solid {
                assert!(z <= -0.54);
            }
            if t == 4 {
                assert_eq!(p.searches, 1);
            }
            // The fifth walker is aligned with the gap and can go straight.
            if j < 4 && reopened.is_some_and(|start| t == start + 3) {
                assert!(!p.detour.is_empty(), "walker {id} missed its grant");
            }
            if !crossed[j] && z >= 0. {
                assert!(!solid && d.dot(right).abs() < 0.06);
                crossed[j] = true;
            }
        }
        if walkers
            .iter()
            .all(|(id, goal)| peds[id].position.distance(*goal) < 1.6)
        {
            assert_eq!(crossed, [true; 5]);
            println!("gate reopened at {reopened:?}, all arrived at {t}, {total} searches");
            return;
        }
    }
    panic!("walkers stalled {crossed:?}");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave70_heavy_reverse_flat_and_service_brake() {
    let Some(retail) = load_test_session_mode("m03", GameMode::KillFest, false) else {
        return;
    };
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
    let vfs = i82_vfs::LocalDirProvider::open(dir).unwrap();
    let reverse = VehicleInput {
        brake: 1.,
        ..Default::default()
    };
    // Above 4 m/s in reverse the forward pedal applies service braking.
    let service = VehicleInput {
        throttle: 1.,
        ..Default::default()
    };
    for name in ["busstock.vdf", "trkstock.vdf"] {
        let spec = crate::load_vehicle_spec_and_loadout(name, &vfs, &retail.catalog, false).0;
        assert!(spec.mass_kg > 8000.);
        for slope in [2., 6.] {
            for ice in [0, 1] {
                for flat in [2, 3] {
                    let (world, base) = crest(4., slope, ice);
                    let pos = SPAN - base.rotation * Vec3::Z * (3. + spec.wheel_offsets[2].z);
                    let mut v = VehicleState::spawn(
                        1,
                        0,
                        name,
                        true,
                        true,
                        spec.clone(),
                        pos,
                        base.rotation,
                    );
                    v.velocity = v.forward() * 5.;
                    // Health 2 is the last tier above the 0.4 service cutoff.
                    v.internal_damage.brakes = 0.375;
                    v.wheel_blown[flat] = true;
                    step_vehicle(&mut v, VehicleInput::default(), &world, FIXED_DT);
                    traverse(&mut v, &world, false);
                    for _ in 0..320 {
                        let stop = stop_in_first(&v);
                        step_vehicle(&mut v, stop, &world, FIXED_DT);
                        if v.velocity.z < 0.1 {
                            break;
                        }
                    }
                    assert!(v.velocity.z.abs() < 0.1 && v.prev_wheel_comp[2] > 0.1);
                    for _ in 0..320 {
                        step_vehicle(&mut v, reverse, &world, FIXED_DT);
                        if v.prev_wheel_comp[2] == 0. {
                            break;
                        }
                    }
                    assert_eq!(v.prev_wheel_comp[2], 0.);
                    assert!(v.velocity.dot(v.forward()) < -4.);
                    let mut coast = v.clone();
                    // An imported tire bit cannot substitute for the
                    // water test on either the loaded or unloaded side.
                    let mut inflated = v.clone();
                    inflated.wheel_blown[flat] = false;
                    let mut ticks = 0;
                    for _ in 0..40 {
                        step_vehicle(&mut v, service, &world, FIXED_DT);
                        step_vehicle(&mut coast, VehicleInput::default(), &world, FIXED_DT);
                        step_vehicle(&mut inflated, service, &world, FIXED_DT);
                        assert!(
                            v.braking && v.gear == -1 && v.grounded && v.prev_wheel_comp[3] > 0.1
                        );
                        assert!(
                            v.wheel_blown[flat]
                                && v.yaw.abs() < 0.1
                                && v.angular_velocity.y.abs() < 0.35
                        );
                        if v.prev_wheel_comp[2] == 0. {
                            ticks += 1;
                            assert_eq!(v.velocity, inflated.velocity);
                            assert_eq!(v.angular_velocity, inflated.angular_velocity);
                            assert!(
                                !v.wheel_skidding[2]
                                    && !v.prev_wheel_on_prop[2]
                                    && v.wheel_travel[2] < 0.
                            );
                        } else if v.prev_wheel_comp[2] > 0.1 {
                            break;
                        }
                    }
                    println!(
                        "{name} grade {slope} ice {ice} flat {flat} ticks {ticks} speed {} delta {}",
                        v.velocity.z,
                        v.velocity.z - coast.velocity.z
                    );
                    assert!(ticks > 0 && v.prev_wheel_comp[2] > 0.1 && v.prev_wheel_on_prop[2]);
                    assert!(v.velocity.z > coast.velocity.z + 0.01);
                }
            }
        }
    }
}

#[test]
fn wave70_nested_camera_reboard_and_late_ack() {
    use SlcOpcode::*;
    use i82_formats::slc::{SlcInstruction, SlcPath, SlcThreadInit};
    let mut sim = parked_session();
    sim.vehicles[0].is_player = true;
    sim.vehicles[0].occupied = true;
    sim.vehicles[0].engine_running = true;
    sim.player_control = ControlMode::InVehicle(sim.vehicles[0].id);
    // Give the second chassis a longer wheelbase and a different door.
    let mut truck = crate::VehiclePhysicsSpec::fallback_muscle();
    truck.ped_door_local = Vec3::new(-1.4, 0., 0.5);
    for wheel in &mut truck.wheel_offsets {
        wheel.z *= 1.25;
    }
    let mut other = VehicleState::spawn(
        99,
        1,
        "truck",
        true,
        false,
        truck,
        Vec3::new(110., 0., 100.),
        Quat::IDENTITY,
    );
    other.mission_driver = Some("guard".into());
    sim.vehicles.push(other);
    sim.vehicle_weapons.push(vec![]);
    sim.vehicle_specials.push(vec![]);
    let script = SlcScript {
        commands: [
            "pushCam",
            "popCam",
            "camTransDir",
            "waitForCamera",
            "exactPath",
        ]
        .map(String::from)
        .into(),
        objects: ["USER", "USERcar", "truck", "guard"]
            .map(String::from)
            .into(),
        paths: vec![SlcPath {
            name: "drive".into(),
            points: vec![[100., 0., 160.]],
        }],
        strings: vec![],
        globals: vec![],
        threads: [0, 17]
            .map(|initial_pc| SlcThreadInit {
                initial_pc,
                param_count: 0,
                initial_slots: vec![],
            })
            .into(),
        instructions: [
            (CallBuiltin, 0),
            (CallBuiltin, 2),
            (YieldJump, 3), // outer transition
            (CallBuiltin, 0),
            (YieldJump, 5), // nested camera, no transition yet
            (CallBuiltin, 2),
            (YieldJump, 7),
            (YieldJump, 8),
            (YieldJump, 9), // exit, then carjack
            (CallBuiltin, 1),
            (YieldJump, 11),
            (CallBuiltin, 2),
            (CallBuiltin, 3),
            (JumpIfFalse, 16),
            (CallBuiltin, 1),
            (Return, 0),
            (YieldJump, 11),
            // A concurrent script keeps issuing USER exactPath.
            (PushConst, 0),
            (PushConst, 0),
            (PushConst, 20),
            (ArgVal, 1),
            (ArgVal, 2),
            (ArgVal, 3),
            (CallBuiltin, 4),
            (YieldJump, 20),
        ]
        .into_iter()
        .map(|(op, arg)| SlcInstruction {
            opcode: op as i32,
            arg,
        })
        .collect(),
    };
    let mut rt = MissionRuntime::new(script, ObxObjectives::default());
    rt.bind_vehicles(&mut sim.vehicles, "USERcar");
    rt.set_camera_callbacks(true);
    sim.mission_runtime = Some(rt);
    let idle = PlayerCommand::default();
    sim.step(FIXED_DT, &idle);
    let rt = sim.mission_runtime.as_ref().unwrap();
    let outer = rt.pending_camera_transition().unwrap();
    assert!(rt.player_route.is_some());
    sim.step(FIXED_DT, &idle);
    let rt = sim.mission_runtime.as_mut().unwrap();
    assert_eq!(rt.camera_depth, 1);
    assert!(!rt.complete_camera_transition(outer));
    sim.step(FIXED_DT, &idle);
    let inner = sim
        .mission_runtime
        .as_ref()
        .unwrap()
        .pending_camera_transition()
        .unwrap();
    assert_ne!(inner, outer);
    assert!(sim.force_exit_to_pedestrian());
    sim.step(FIXED_DT, &idle);
    let v = &mut sim.vehicles[1];
    sim.target_lock.targeted_vehicle_id = Some(v.id);
    v.bot_path = vec![v.position + Vec3::Z * 5.];
    v.bot_path_timer = 0.4;
    v.bot_reverse_timer = 1.;
    v.bot_lock_target = Some(1);
    v.bot_lock_progress = 1.;
    sim.pedestrian.position = v.position + v.rotation * v.spec.ped_door_local;
    let d = v.position - sim.pedestrian.position;
    sim.pedestrian.yaw = d.x.atan2(d.z);
    let mut board = PlayerCommand {
        toggle_exit_enter: true,
        ..Default::default()
    };
    board.vehicle.handbrake = true;
    sim.step(FIXED_DT, &board);
    assert_eq!(sim.player_vehicle_index(), Some(1));
    assert_eq!(sim.target_lock.targeted_vehicle_id, None);
    let old = &sim.vehicles[0];
    assert!(old.matches_actor("USERcar") && !old.matches_actor("USER") && !old.occupied);
    let v = &sim.vehicles[1];
    assert!(v.matches_actor("USER") && !v.matches_actor("USERcar") && v.matches_actor("truck"));
    assert!(v.braking && v.occupied && v.mission_driver.is_none());
    assert!(v.bot_path.is_empty() && v.bot_path_timer == 0. && v.bot_reverse_timer == 0.);
    assert!(v.bot_lock_target.is_none() && v.bot_lock_progress == 0.);
    let rt = sim.mission_runtime.as_ref().unwrap();
    assert_eq!(rt.pending_camera_transition(), Some(inner));
    assert!(matches!(rt.actor_order("guard"), Some(ActorOrder::Sit)));
    assert_eq!(rt.pedestrians.keys().copied().collect::<Vec<_>>(), [3]);
    sim.step(FIXED_DT, &idle);
    let rt = sim.mission_runtime.as_mut().unwrap();
    assert!(rt.player_route.is_none() && !rt.complete_camera_transition(inner));
    sim.step(FIXED_DT, &idle);
    let resumed = sim
        .mission_runtime
        .as_ref()
        .unwrap()
        .pending_camera_transition()
        .unwrap();
    for _ in 0..16 {
        sim.step(FIXED_DT, &idle);
        let rt = sim.mission_runtime.as_mut().unwrap();
        assert!(!rt.complete_camera_transition(outer) && !rt.complete_camera_transition(inner));
        assert_eq!(rt.pending_camera_transition(), Some(resumed));
        assert_eq!(rt.camera_depth, 0);
        assert!(rt.player_route.is_none() && !sim.vehicles[1].braking);
    }
    assert!(
        sim.mission_runtime
            .as_mut()
            .unwrap()
            .complete_camera_transition(resumed)
    );
    sim.step(FIXED_DT, &idle);
    let rt = sim.mission_runtime.as_mut().unwrap();
    assert!(!rt.complete_camera_transition(resumed));
    assert_eq!(rt.camera_depth, 0);
    assert!(rt.threads[0].finished && rt.player_route.is_none());
    assert_eq!(sim.player_vehicle_index(), Some(1));
}
