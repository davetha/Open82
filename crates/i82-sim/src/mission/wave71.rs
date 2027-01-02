use super::wave64::parked_session;
use super::wave66::wall;
use super::wave67::actor;
use super::wave69::{assert_released, on_bridge, survivor_session};
use super::*;
use crate::{
    FIXED_DT, PlayerCommand, VehicleInput, modes::GameMode, step_vehicle,
    tests::load_test_session_mode,
};

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave71_scripted_teams() {
    for arena in ["a02", "t11"] {
        let Some(mut sim) = load_test_session_mode(arena, GameMode::KillFest, true) else {
            return;
        };
        let teams = sim.vehicles.iter().map(|v| v.team).collect::<Vec<_>>();
        assert!(sim.mission_runtime.is_some());
        assert_eq!(teams[0], 1);
        if arena == "a02" {
            assert_eq!(teams, [1, 2, 2, 2]);
        } else {
            assert_eq!(teams[actor(&sim, "SSS7")], 2);
            assert_eq!(teams[actor(&sim, "Groovecar")], 1);
        }
        sim.mode_runtime.match_time = 13.;
        let feed = sim.feed.clone();
        for (count, expected) in [(0, 0), (1, 0), (2, 2), (5, 4), (4, 4), (0, 0)] {
            sim.set_team_count(count);
            assert_eq!(sim.match_team_count, expected);
            assert_eq!(sim.feed, feed);
            assert_eq!(sim.mode_runtime.match_time, 13.);
            assert!(
                sim.vehicles
                    .iter()
                    .map(|v| v.team)
                    .eq(teams.iter().copied())
            );
        }
        sim.set_game_mode(GameMode::KillFest);
        assert!(sim.vehicles.iter().map(|v| v.team).eq(teams));
    }

    // In a regular match a real change still rebalances the teams.
    // Reapplying the same normalized setting must leave the match intact.
    let Some(mut sim) = load_test_session_mode("m03", GameMode::KillFest, true) else {
        return;
    };
    assert!(sim.mission_runtime.is_none());
    sim.set_team_count(4);
    assert_eq!(sim.vehicles[0].team, 1);
    sim.mode_runtime.match_time = 13.;
    let feed = sim.feed.clone();
    sim.set_team_count(5);
    assert_eq!(sim.feed, feed);
    assert_eq!(sim.mode_runtime.match_time, 13.);
    sim.set_team_count(0);
    assert!(sim.vehicles.iter().all(|v| v.team == 0));
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave71_t11_autonomous_escape() {
    let Some((mut sim, i)) = survivor_session() else {
        return;
    };
    // The six projectile kills and both script teleports are handled by
    // survivor_session. From here on the only input is the idle player.
    let mut clocks = [None; 2];
    let mut visited = 0;
    let mut escape = None;
    let rt = sim.mission_runtime.as_ref().unwrap();
    assert_eq!(rt.script.paths[3].name, "SSSEscapePath");
    let count = rt.script.paths[3].points.len();
    assert_eq!(count, 28);
    // The van joins its road at the nearest point, not at the first.
    if let Some(Route::Path { path: 3, index, .. }) = rt.routes.get("SSS7") {
        visited = *index;
    }
    assert!(visited > 0);
    let fail = &rt.script.instructions[4981];
    assert_eq!(fail.opcode, SlcOpcode::CallBuiltin as i32);
    assert_eq!(rt.script.commands[fail.arg as usize], "failAllObj");
    for tick in 1..=16_000 {
        let rt = sim.mission_runtime.as_ref().unwrap();
        if rt.globals[33] == 0 {
            let Route::Path { path: 3, index, .. } = rt.routes["SSS7"] else {
                panic!("lost route")
            };
            if index == visited {
                if index <= 8 || index == count - 1 {
                    println!("t11 tick {} target {index}", tick - 1);
                }
                visited += 1;
            }
            assert_eq!(index + 1, visited);
            let p = Vec3::from_array(rt.script.paths[3].points[index]);
            assert!(matches!(rt.actor_order("SSS7"), Some(ActorOrder::Goto(goal)) if *goal == p));
        }
        sim.step(FIXED_DT, &PlayerCommand::default());
        let rt = sim.mission_runtime.as_ref().unwrap();
        if escape.is_none()
            && !matches!(rt.routes["SSS7"], Route::Path { path: 3, index, .. } if index + 1 == visited)
        {
            let point = Vec3::from_array(rt.script.paths[3].points[visited - 1]);
            let distance = (sim.vehicles[i].position - point).with_y(0.).length();
            assert!(
                distance <= 40.5,
                "target {} missed at {distance} m",
                visited - 1
            );
        }
        if rt.globals[33] == 1 && escape.is_none() {
            assert_eq!(visited, count);
            escape = Some(tick);
        }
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
                println!("t11 escape {escape:?} failure {tick}");
                assert!(escape.is_some() && rt.is_failed() && !rt.is_succeeded());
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
fn wave71_t09_delayed_break() {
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
            .find(|p| p.name == "Bridge12")
            .unwrap();
        let seam = front
            .center
            .midpoint(rear.center)
            .with_y(sim.vehicles[i].position.y);
        let mut ids = [front.prop_id, rear.prop_id];
        if !front_first {
            ids.reverse();
        }
        let speed = sim.vehicles[i].velocity.z;
        assert!(speed > 15.);
        // Use the live convoy speed. Put the seam between the axles for
        // all five intervening physics steps, with both AI drivers active.
        for (k, x) in cars.into_iter().zip([-3., 3.]) {
            let v = &mut sim.vehicles[k];
            v.reset_at(
                seam + Vec3::X * x - Vec3::Z * speed * FIXED_DT * 3.,
                Quat::IDENTITY,
            );
            v.velocity.z = speed;
        }
        sim.step(FIXED_DT, &PlayerCommand::default());
        for k in cars {
            assert_eq!(sim.vehicles[k].prev_wheel_on_prop, [true; 4]);
        }
        sim.apply_remote_prop_broken(ids[0], -Vec3::Y);
        let sign = if front_first { 1. } else { -1. };
        for delay in 0..=5 {
            if delay > 0 {
                sim.step(FIXED_DT, &PlayerCommand::default());
            }
            for k in cars {
                let v = &sim.vehicles[k];
                assert!(v.grounded && v.velocity.z > 15.);
                for w in 0..4 {
                    let hub = v.position + v.rotation * v.spec.wheel_offsets[w];
                    assert_eq!(hub.z > seam.z, w < 2);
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
                if delay == 5 {
                    assert!((0.005..0.03).contains(&(sign * v.pitch)));
                    assert!(v.velocity.y < -0.3);
                }
            }
        }
        let pitch = cars.map(|k| sim.vehicles[k].pitch);
        sim.apply_remote_prop_broken(ids[1], -Vec3::Y);
        for k in cars {
            assert_released(&sim, k);
        }
        let mut contact = [None; 2];
        let mut penetration = [0f32; 2];
        let mut rebound = [false; 2];
        for tick in 1..=720 {
            let before = cars.map(|k| (sim.vehicles[k].position.y, sim.vehicles[k].velocity.y));
            sim.step(FIXED_DT, &PlayerCommand::default());
            for (j, k) in cars.into_iter().enumerate() {
                let v = &sim.vehicles[k];
                let ground = sim.world.sample_ground(v.position);
                let gap = v.position.y - ground.height;
                penetration[j] = penetration[j].max(-gap);
                if tick <= 75 {
                    assert_released(&sim, k);
                    let (y, vy) = before[j];
                    assert!(
                        v.position.y < y
                            && (v.velocity.y - vy + crate::vehicle::GRAVITY * FIXED_DT).abs()
                                < 0.01
                    );
                    assert!(sign * v.pitch > sign * pitch[j] && v.pitch.abs() < 0.6);
                }
                if v.grounded && contact[j].is_none() {
                    assert!(before[j].1 < -10. && v.prev_wheel_comp.iter().any(|&c| c > 0.));
                    contact[j] = Some(tick);
                }
                rebound[j] |= contact[j].is_some() && v.velocity.y >= 0.;
                assert!(!ground.on_driveable_prop && v.prev_wheel_on_prop == [false; 4]);
                assert!(gap >= -1.15, "tick {tick} car {k} gap {gap}");
                if tick >= 700 {
                    // Either driving on the bed or resting on the roof. An
                    // inverted car has no tire load even when fully supported.
                    assert!(v.velocity.y.abs() < 0.05);
                    if v.overturned {
                        assert!(v.prev_bumper_pen[4..].iter().any(|&p| p > 0.));
                    } else {
                        assert!(
                            v.grounded
                                && v.prev_wheel_comp.iter().all(|&c| c > 0.1)
                                && gap.abs() < 0.01
                        );
                    }
                }
            }
        }
        assert!(contact.into_iter().all(|t| matches!(t, Some(76..=105))));
        assert_eq!(rebound, [true; 2]);
        println!(
            "bridge {front_first} speed {speed:.5} pitch {pitch:.6?} contact {contact:?} penetration {penetration:.6?} rebound {rebound:?}"
        );
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave71_reverse_brake() {
    let Some(retail) = load_test_session_mode("m03", GameMode::KillFest, false) else {
        return;
    };
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
    let vfs = i82_vfs::LocalDirProvider::open(dir).unwrap();
    let world = parked_session().world;
    for name in ["busstock.vdf", "trkstock.vdf"] {
        let spec = crate::load_vehicle_spec_and_loadout(name, &vfs, &retail.catalog, false).0;
        for flat in [2, 3] {
            for induce_skid in [false, true] {
                let mut v = VehicleState::spawn(
                    1,
                    0,
                    name,
                    true,
                    true,
                    spec.clone(),
                    Vec3::new(160., 0., 160.),
                    Quat::IDENTITY,
                );
                v.wheel_blown[flat] = true;
                // Health 2 is the last tier above the 0.4 service cutoff.
                v.internal_damage.brakes = 0.375;
                for _ in 0..320 {
                    step_vehicle(
                        &mut v,
                        VehicleInput {
                            brake: 1.,
                            ..Default::default()
                        },
                        &world,
                        FIXED_DT,
                    );
                    if v.velocity.z < -8. {
                        break;
                    }
                }
                assert!(spec.mass_kg > 8000. && v.gear == -1 && v.velocity.z < -8.);
                let mut shift = None;
                let mut zero = None;
                let mut grip = None;
                let mut peak = 0f32;
                for tick in 0..560 {
                    let before = v.velocity.dot(v.forward());
                    // Briefly lock the rear axle just before the changeover to
                    // exercise a real skid latch. Keep the forward pedal down.
                    let lock = induce_skid && (-4.25..-4.).contains(&before);
                    step_vehicle(
                        &mut v,
                        VehicleInput {
                            throttle: 1.,
                            handbrake: lock,
                            ..Default::default()
                        },
                        &world,
                        FIXED_DT,
                    );
                    let after = v.velocity.dot(v.forward());
                    assert!(v.grounded && v.wheel_blown[flat] && v.yaw.abs() < 0.01);
                    assert!(after > before && after - before < 0.2 && after < 45.);
                    peak = peak.max(after - before);
                    if before < -4. {
                        assert!(shift.is_none() && v.braking && v.gear == -1);
                        if lock {
                            assert!(v.skidding && v.wheel_skidding == [false, false, true, true]);
                        }
                    } else {
                        if shift.is_none() {
                            assert!(v.gear == 1 && before < -3.8);
                            assert_eq!(v.skidding, induce_skid);
                            shift = Some(tick);
                        }
                        assert!(!v.braking && v.gear > 0);
                        if after >= 0. {
                            zero.get_or_insert(tick);
                        }
                        if induce_skid && !v.wheel_skidding.contains(&true) {
                            assert!(after > 0.);
                            grip.get_or_insert(tick);
                        }
                        if !induce_skid || grip.is_some() {
                            assert!(!v.skidding && !v.wheel_skidding.contains(&true));
                        }
                    }
                }
                assert!(shift.unwrap() < zero.unwrap());
                if induce_skid {
                    assert!(zero.unwrap() < grip.unwrap() && grip.unwrap() < 520);
                }
                println!(
                    "reverse {name} flat {flat} shift {shift:?} zero {zero:?} grip {grip:?} peak {peak:.5}"
                );
            }
        }
    }
}

#[test]
fn wave71_same_tick_boarding_during_camera_wait() {
    use SlcOpcode::*;
    use i82_formats::slc::{SlcInstruction, SlcThreadInit};
    let mut sim = parked_session();
    let car = &mut sim.vehicles[0];
    car.seat_driver(true, None);
    sim.player_control = ControlMode::InVehicle(car.id);
    let start = car.position;
    let mut truck = VehicleState::spawn(
        99,
        1,
        "truck",
        true,
        false,
        car.spec.clone(),
        start + Vec3::new(3.1, 0., 1.2),
        Quat::IDENTITY,
    );
    truck.mission_driver = Some("guard".into());
    for side in [-1., 1.] {
        for pos in [start, truck.position] {
            sim.world
                .box_colliders
                .push(wall(pos + Vec3::X * (side * 1.3), 0.04, 2.));
        }
    }
    assert!(PedestrianState::exit_car(car, &sim.world, false).is_none());
    assert!(PedestrianState::exit_car(&truck, &sim.world, false).is_none());
    sim.vehicles.push(truck);
    sim.vehicle_weapons.push(vec![]);
    sim.vehicle_specials.push(vec![]);
    let script = SlcScript {
        objects: ["USER", "USERcar", "truck", "guard"]
            .map(String::from)
            .into(),
        commands: [
            "pushCam",
            "camTransDir",
            "exitVehicle",
            "enterVehicle",
            "waitForCamera",
            "popCam",
        ]
        .map(String::from)
        .into(),
        strings: vec![],
        globals: vec![],
        paths: vec![],
        threads: vec![SlcThreadInit {
            initial_pc: 0,
            param_count: 0,
            initial_slots: vec![],
        }],
        instructions: [
            (PushConst, 0),
            (PushConst, 2),
            (CallBuiltin, 0),
            (CallBuiltin, 1),
            (ArgVal, 2),
            (CallBuiltin, 2), // blocked guard exit, addressed to truck
            (YieldJump, 7),
            (ArgVal, 1),
            (CallBuiltin, 2), // USER exits the original car
            (ArgVal, 1),
            (ArgVal, 2),
            (CallBuiltin, 3), // USER takes truck without yielding
            (JumpIfFalse, 18),
            (CallBuiltin, 4),
            (JumpIfFalse, 17),
            (CallBuiltin, 5),
            (Return, 0),
            (YieldJump, 13), // retry only the camera wait
            (Return, 0),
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
    rt.actor_orders.insert("guard".into(), ActorOrder::Sit);
    rt.set_camera_callbacks(true);
    sim.mission_runtime = Some(rt);
    let idle = PlayerCommand::default();
    sim.step(FIXED_DT, &idle);
    let rt = sim.mission_runtime.as_ref().unwrap();
    let generation = rt.pending_camera_transition().unwrap();
    assert_eq!(rt.pending_exits, BTreeMap::from([(3, 99)]));
    assert!(rt.pedestrians.is_empty() && sim.vehicles[1].occupied);
    sim.world.box_colliders.clear();
    sim.target_lock.targeted_vehicle_id = Some(99);
    for _ in 0..16 {
        sim.step(FIXED_DT, &idle);
        assert_eq!(sim.player_vehicle_index(), Some(1));
        assert_eq!(sim.target_lock.targeted_vehicle_id, None);
        let old = &sim.vehicles[0];
        let new = &sim.vehicles[1];
        assert!(
            !old.is_player
                && !old.occupied
                && old.matches_actor("USERcar")
                && !old.matches_actor("USER")
        );
        assert!(
            new.is_player
                && new.occupied
                && new.matches_actor("USER")
                && new.matches_actor("truck")
                && new.mission_driver.is_none()
        );
        let rt = sim.mission_runtime.as_mut().unwrap();
        assert_eq!(rt.threads[0].pc, 13);
        assert_eq!(rt.pending_camera_transition(), Some(generation));
        assert!(!rt.complete_camera_transition(generation.wrapping_sub(1)));
        assert_eq!(rt.camera_depth, 1);
        assert!(rt.pending_exits.is_empty());
        assert_eq!(rt.pedestrians.len(), 1);
        assert!(rt.pedestrians[&3].health > 0.);
        assert!(matches!(rt.actor_order("guard"), Some(ActorOrder::Sit)));
    }
    assert!(
        sim.mission_runtime
            .as_mut()
            .unwrap()
            .complete_camera_transition(generation)
    );
    sim.step(FIXED_DT, &idle);
    let rt = sim.mission_runtime.as_mut().unwrap();
    assert!(rt.threads[0].finished && rt.camera_depth == 0);
    assert!(!rt.complete_camera_transition(generation));
    assert_eq!(sim.player_vehicle_index(), Some(1));
}

#[test]
fn wave71_gate_fairness() {
    assert_eq!(gate_crossings(), gate_crossings());
}

fn gate_crossings() -> (usize, [usize; 6], [usize; 6], usize) {
    let mut sim = parked_session();
    let gate = Vec3::new(180., 12., 180.);
    let yaw = Quat::from_rotation_y(0.54);
    let slope = 0.12_f32;
    let right = yaw * Vec3::X;
    let forward = yaw * Vec3::Z;
    let uphill = forward + Vec3::Y * slope.tan();
    super::wave70::inclined_gate(&mut sim.world, gate, yaw, slope);
    let rt = sim.mission_runtime.as_mut().unwrap();
    let walkers = [
        (0., 1.),
        (0., -1.),
        (-4., 1.),
        (4., -1.),
        (6., 1.),
        (-6., -1.),
    ]
    .map(|(x, sign)| {
        let id = rt.script.objects.len() as i32;
        let name = format!("walker{id}");
        let start = gate + right * x - uphill * (sign * 0.8);
        let goal = gate + right * x + uphill * (sign * 10.);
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
        (id, goal, sign)
    });
    let mut previous = (0, 0);
    let mut solid = true;
    let mut crossed = [0; 6];
    let mut transitions = vec![];
    let mut peak = 0;
    let mut err = 0f32;
    for tick in 0..900 {
        match tick {
            40 | 130 | 220 => sim.world.gates[0].hold_timer = Some(10.),
            79 | 168 => sim.world.gates[0].hold_timer = Some(0.),
            _ => {}
        }
        let peds = &sim.mission_runtime.as_ref().unwrap().pedestrians;
        let before = walkers.map(|(id, _, sign)| (peds[&id].position - gate).dot(forward) * sign);
        sim.step(FIXED_DT, &PlayerCommand::default());
        let peds = &sim.mission_runtime.as_ref().unwrap().pedestrians;
        let total = peds.values().map(|p| p.searches).sum::<usize>();
        let work = peds.values().map(|p| p.expanded).sum::<usize>();
        peak = peak.max(work - previous.1);
        assert!(total - previous.0 <= 1 && work - previous.1 <= 16_770);
        previous = (total, work);
        if sim.world.mesh_colliders[1].active != solid {
            solid = !solid;
            transitions.push(tick);
            if solid {
                // Both aligned walkers overlap the closing leaf on the
                // first attempt. On the second, all six are in its sweep.
                let n = if transitions.len() == 2 { 2 } else { 6 };
                assert!(before[..n].iter().all(|&z| (-0.55..0.).contains(&z)));
            }
        }
        for (j, (id, _, sign)) in walkers.into_iter().enumerate() {
            let p = &peds[&id];
            let delta = p.position - gate;
            let z = delta.dot(forward);
            err = err.max((delta.y - z * slope.tan()).abs());
            assert!(p.grounded && err < 0.002);
            if solid {
                assert!(z * sign <= -0.54, "solid {tick} {j} {}", z * sign);
            }
            if tick == 5 {
                assert_eq!(p.searches, 1);
            }
            if crossed[j] == 0 && z * sign >= 0. {
                assert!(!solid && delta.dot(right).abs() < 0.06);
                crossed[j] = tick;
            }
        }
        if walkers
            .iter()
            .all(|(id, goal, _)| peds[id].position.distance(*goal) < 1.6)
        {
            assert_eq!(transitions, [73, 84, 163, 172, 253]);
            assert!(crossed.iter().all(|&t| (253..=280).contains(&t)));
            let grants = walkers.map(|(id, _, _)| peds[&id].searches);
            println!(
                "gate crossed {crossed:?} arrived {tick} searches {total} peak {peak} err {err} grants {grants:?}"
            );
            return (tick, crossed, grants, peak);
        }
    }
    panic!("stalled {crossed:?}");
}
