use super::wave64::parked_session;
use super::wave66::wall;
use super::wave67::{actor, lethal_hit};
use super::wave69::{assert_released, on_bridge};
use super::*;
use crate::{
    FIXED_DT, PlayerCommand, VehicleInput, modes::GameMode, tests::load_test_session_mode,
};

// Opt in with I82_TRACE_DRIVE=1 and run one test thread with --nocapture.
// The nth line per driver is the nth physics step, before pair resolution.
pub(crate) fn trace_vehicle(v: &VehicleState, input: VehicleInput) {
    thread_local! {
        static ENABLED: bool = std::env::var_os("I82_TRACE_DRIVE").is_some();
    }
    if ENABLED.with(|enabled| *enabled)
        && ["SSS7", "Creep3", "Creep4"]
            .iter()
            .any(|name| v.matches_actor(name))
    {
        println!(
            "TRACE {} steer={:08x} axis={:08x} pos={:08x?} vel={:08x?} rot={:08x?} w={:08x?} euler={:08x?} wh={:08x?} roof={:08x?}",
            v.driver_name,
            input.steer.to_bits(),
            v.steer_axis.to_bits(),
            v.position.to_array().map(f32::to_bits),
            v.velocity.to_array().map(f32::to_bits),
            v.rotation.to_array().map(f32::to_bits),
            v.angular_velocity.to_array().map(f32::to_bits),
            [v.yaw, v.pitch, v.roll].map(f32::to_bits),
            v.prev_wheel_comp.map(f32::to_bits),
            v.prev_bumper_pen.map(f32::to_bits)
        );
    }
}

/// The convoy's speed on the bridge in the recordings the landing numbers come from.
pub(super) const RECORDED_SPEED: f32 = f32::from_bits(0x41ad_069b);

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave72_t11_recording() {
    let Some(mut sim) = load_test_session_mode("t11", GameMode::KillFest, true) else {
        return;
    };
    // One-based input recording from Wave 71. Do not adjust hit times
    // according to the local build's distance or invulnerability checks.
    let mut escape = None;
    let mut due = None;
    let mut met = false;
    for tick in 1..=14_000 {
        let mut cmd = PlayerCommand::default();
        // Also skips the scene after the sixth car.
        cmd.vehicle.handbrake = !met;
        let hit = match tick {
            798 => Some("SSS3"),
            1687 => Some("SSS1"),
            1802 => Some("SSS2"),
            2407 => Some("SSS4"),
            2529 => Some("SSS5"),
            3133 => Some("SSS6"),
            _ => None,
        };
        due = hit.or(due);
        // A car on a bump can slip past the first shot.
        if let Some(target) = due.map(|name| actor(&sim, name)) {
            if sim.vehicles[target].destroyed {
                due = None;
            } else {
                lethal_hit(&mut sim, target);
            }
        }
        sim.step(FIXED_DT, &cmd);
        let rt = sim.mission_runtime.as_ref().unwrap();
        // The exact clock reaches 41.2 s one tick later than a summed one.
        if !met && rt.active_objectives.contains(&2) {
            met = true;
            assert_eq!(rt.globals[26], 6);
            assert!((3290..3330).contains(&tick), "{tick}");
        }
        if rt.globals[33] == 1 {
            escape.get_or_insert(tick);
        }
        if rt.is_failed() {
            // Re-recorded with the retail colliders (0x100b0857) tire slip (0x100cc7a0), lanes (0x10004810)
            // and road points every two metres (0x100a5b30).
            assert_eq!(escape, Some(11_571));
            assert_eq!(tick, 12_024);
            println!("t11 escape {escape:?} failure {tick}");
            return;
        }
    }
    panic!("no failure");
}

#[test]
fn wave72_heading_rounding() {
    // Identical (side, forward) inputs that differed by one ULP between
    // glibc 2.44 and 2.36 for SSS7, Creep3 and Creep4 respectively.
    for (side, forward, expected) in [
        (0xbd35_a6ac, 0x3f7f_bf86, 0xbd35_b5ed),
        (0xbc8d_16cf, 0x3f7f_f647, 0xbc8d_1898),
        (0xbd24_f93d, 0x3f7f_cad2, 0xbd25_04ab),
    ] {
        assert_eq!(
            crate::vehicle::heading_angle(f32::from_bits(side), f32::from_bits(forward)).to_bits(),
            expected
        );
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave72_t09_sweep() {
    let Some((base, i, bi)) = on_bridge() else {
        return;
    };
    // Clone after the 6,856-step recording so every break starts with
    // identical AI, VM, collision and suspension state.
    assert!((base.vehicles[i].velocity.z - RECORDED_SPEED).abs() < 1.);
    for front_first in [false, true] {
        for delay in [4, 5, 6] {
            for ds in [0., -0.25, 0.25] {
                let mut sim = base.clone();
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
                let speed = RECORDED_SPEED + ds;
                for (k, x) in cars.into_iter().zip([-3., 3.]) {
                    let v = &mut sim.vehicles[k];
                    v.reset_at(
                        seam + Vec3::X * x - Vec3::Z * speed * FIXED_DT * 3.,
                        Quat::IDENTITY,
                    );
                    v.velocity.z = speed;
                }
                let idle = PlayerCommand::default();
                sim.step(FIXED_DT, &idle);
                for k in cars {
                    assert_eq!(sim.vehicles[k].prev_wheel_on_prop, [true; 4]);
                }
                sim.apply_remote_prop_broken(ids[0], -Vec3::Y);
                for _ in 0..delay {
                    sim.step(FIXED_DT, &idle);
                    for k in cars {
                        assert_eq!(
                            sim.vehicles[k].prev_wheel_on_prop,
                            [!front_first, !front_first, front_first, front_first]
                        );
                    }
                }
                sim.apply_remote_prop_broken(ids[1], -Vec3::Y);
                for k in cars {
                    assert_released(&sim, k);
                }
                // First wheel compression, roof penetration and chassis
                // origin below terrain are three separate measurements.
                let mut contacts = [[0; 3]; 2];
                let mut peak = [0f32; 2];
                let mut jump = [0f32; 2];
                let mut rest = [0; 2];
                let mut settled = [0; 2];
                let mut clips = [0; 2];
                for tick in 1..=1000 {
                    let before = cars.map(|k| sim.vehicles[k].position.y);
                    sim.step(FIXED_DT, &idle);
                    for (j, k) in cars.into_iter().enumerate() {
                        if settled[j] != 0 {
                            continue;
                        }
                        let v = &sim.vehicles[k];
                        let depth = sim.world.sample_ground(v.position).height - v.position.y;
                        let wheel = v.prev_wheel_comp.iter().any(|&c| c > 0.);
                        let roof = v.prev_bumper_pen[4..].iter().any(|&p| p > 0.);
                        for (t, hit) in contacts[j].iter_mut().zip([wheel, roof, depth > 0.]) {
                            if *t == 0 && hit {
                                *t = tick;
                            }
                        }
                        peak[j] = peak[j].max(depth);
                        jump[j] = jump[j].max(v.position.y - before[j]);
                        assert!(
                            depth <= 1.15001 && jump[j] < 0.35,
                            "{tick} {k} {depth} {jump:?}"
                        );
                        assert_eq!(v.prev_wheel_on_prop, [false; 4]);
                        if depth > 1.1499 {
                            clips[j] += 1;
                        }
                        if (v.grounded || roof) && v.velocity.y.abs() < 0.05 {
                            rest[j] += 1;
                        } else {
                            rest[j] = 0;
                        }
                        if rest[j] == 40 {
                            settled[j] = tick;
                        }
                    }
                    if !settled.contains(&0) {
                        break;
                    }
                }
                assert!(!settled.contains(&0));
                for [wheel, roof, _] in contacts {
                    assert!((80..=100).contains(&wheel) && (80..=250).contains(&roof));
                }
                let origins = contacts.map(|c| c[2]);
                if front_first && delay == 6 && ds == 0. {
                    assert_eq!(origins, [298, 503]);
                } else {
                    assert!(origins.iter().all(|t| (80..=600).contains(t)));
                }
                for count in clips {
                    if front_first {
                        assert_eq!(count, 0);
                    } else {
                        assert!((1..=6).contains(&count));
                    }
                }
                if front_first && delay == 5 && ds == 0. {
                    assert!((peak[1] - 0.074092).abs() < 0.00001);
                }
                println!(
                    "sweep front_first={front_first} {delay} {speed:.6} {contacts:?} peak={peak:.6?} jump={jump:.5?} settled={settled:?} clips={clips:?}"
                );
            }
        }
    }
}

#[test]
fn wave72_gate_held_then_reopened() {
    for reopen in [false, true] {
        let mut sim = parked_session();
        let gate = Vec3::new(180., 12., 180.);
        let yaw = Quat::from_rotation_y(0.54);
        let slope = 0.12_f32;
        let right = yaw * Vec3::X;
        let forward = yaw * Vec3::Z;
        let uphill = forward + Vec3::Y * slope.tan();
        super::wave70::inclined_gate(&mut sim.world, gate, yaw, slope);
        // Split the right wall to add an opening from 4.8 to 7.2 m.
        sim.world.box_colliders.pop();
        for (x, width) in [(2.7, 2.1), (55.2, 48.)] {
            let mut w = wall(gate + right * x, width, 0.15);
            w.rotation = yaw;
            w.inv_rotation = yaw.inverse();
            sim.world.box_colliders.push(w);
        }
        // Both walkers first plan through the open central gap.
        sim.world.gates[0].open_progress = 0.58;
        let rt = sim.mission_runtime.as_mut().unwrap();
        let walkers = [1., -1.].map(|sign| {
            let id = rt.script.objects.len() as i32;
            let goal = gate + right * 1.5 + uphill * (10. * sign);
            let name = format!("walker{id}");
            rt.script.objects.push(name.clone());
            rt.actor_orders.insert(name, ActorOrder::Goto(goal));
            rt.pedestrians.insert(
                id,
                PedestrianState {
                    // The gates in this test are timed for this pace.
                    jog_speed: 6.84,
                    position: gate + right * 1.5 - uphill * (0.8 * sign),
                    ..Default::default()
                },
            );
            (id, goal, sign)
        });
        let mut previous = (0, 0);
        let mut peak = 0;
        let mut held = [0; 2];
        let mut crossed = [0; 2];
        let mut replanned = [0; 2];
        let mut last_x = [0.; 2];
        let mut changes = vec![];
        let mut solid = false;
        for tick in 0..600 {
            if reopen && tick == 120 {
                sim.world.gates[0].hold_timer = Some(10.);
            }
            sim.step(FIXED_DT, &PlayerCommand::default());
            let peds = &sim.mission_runtime.as_ref().unwrap().pedestrians;
            let searches = peds.values().map(|p| p.searches).sum::<usize>();
            let work = peds.values().map(|p| p.expanded).sum::<usize>();
            peak = peak.max(work - previous.1);
            assert!(searches - previous.0 <= 1 && peak <= 16770);
            previous = (searches, work);
            if solid != sim.world.mesh_colliders[1].active {
                solid = !solid;
                changes.push(tick);
            }
            for (j, (id, _, sign)) in walkers.into_iter().enumerate() {
                let p = &peds[&id];
                let delta = p.position - gate;
                let x = delta.dot(right);
                let z = delta.dot(forward) * sign;
                assert!(p.grounded && (delta.y - z * sign * slope.tan()).abs() < 0.002);
                if p.detour_blocked_secs > 0. {
                    assert!(solid && z < 0. && p.searches == 1);
                    held[j] += 1;
                    if held[j] == 88 {
                        // A different walker may already have consumed this
                        // tick's search. Keep the path until the next grant.
                        let mut waiting = p.clone();
                        waiting.walk_with_budget(walkers[j].1, &sim.world, FIXED_DT, &mut false);
                        assert_eq!(waiting.detour, p.detour);
                        assert_eq!(waiting.searches, 1);
                        waiting.walk_with_budget(walkers[j].1, &sim.world, FIXED_DT, &mut true);
                        assert_eq!(waiting.searches, 2);
                    }
                }
                if crossed[j] > 0 {
                    assert!(z >= 0.);
                }
                if p.searches == 2 && replanned[j] == 0 {
                    replanned[j] = tick;
                }
                if replanned[j] > 0 && crossed[j] == 0 {
                    assert!(x >= last_x[j] - 0.01, "turned back at tick {tick}");
                }
                last_x[j] = x;
                if crossed[j] == 0 && z >= 0. {
                    assert!((5.34..=6.66).contains(&x));
                    crossed[j] = tick;
                }
            }
            if walkers
                .iter()
                .all(|(id, goal, _)| peds[id].position.distance(*goal) < 1.6)
            {
                assert_eq!(changes, if reopen { vec![15, 153] } else { vec![15] });
                assert_eq!(held, [88, 88]);
                assert_eq!(replanned, [112, 113]);
                assert_eq!(searches, 4);
                assert!(crossed.iter().all(|t| (200..=240).contains(t)));
                println!(
                    "gate {reopen} transitions {changes:?} held {held:?} replanned {replanned:?} crossed {crossed:?} arrived {tick} searches {searches} peak {peak}"
                );
                break;
            }
            assert!(tick < 599);
        }
    }
}

pub(super) fn t17_takeover() -> Option<crate::SimSession> {
    let mut sim = load_test_session_mode("t17", GameMode::KillFest, true)?;
    let bronco = actor(&sim, "Bronco1");
    let ufo = actor(&sim, "ALEXUFO");
    assert_eq!(sim.player_control, ControlMode::OnFoot);
    assert_eq!((sim.vehicles[0].team, sim.vehicles[bronco].team), (0, 2));
    let interact = PlayerCommand {
        toggle_exit_enter: true,
        ..Default::default()
    };
    for tick in 0..520 {
        if tick >= 60 && sim.entry_target() == Some(0) {
            break;
        }
        let d = (sim.vehicles[0].position - sim.pedestrian.position).with_y(0.);
        let mut cmd = PlayerCommand::default();
        cmd.vehicle.brake = if tick == 0 { 0.1 } else { 0. };
        cmd.pedestrian.turn_yaw = (d.x.atan2(d.z) - sim.pedestrian.yaw) / FIXED_DT;
        cmd.pedestrian.move_forward = if d.length() > 2.5 { 1. } else { 0. };
        cmd.pedestrian.sprint = true;
        sim.step(FIXED_DT, &cmd);
    }
    sim.step(FIXED_DT, &interact);
    assert_eq!(sim.player_vehicle_index(), Some(0));
    assert_eq!(sim.vehicles[0].team, 1);
    for _ in 0..8 {
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    assert_eq!(
        sim.active_mission_beacon(),
        Some(sim.vehicles[ufo].position)
    );
    // Preserve the VM frame used by the delayed-damage fixtures. Only
    // advance the handoff clock between their staged changes of driver.
    sim.advance_interaction_delay(0.5);
    sim.step(FIXED_DT, &interact);
    assert_eq!(sim.player_control, ControlMode::OnFoot);
    sim.advance_interaction_delay(0.5);
    assert_eq!(sim.vehicles[0].team, 0);
    // Stage the live Bronco beside the pedestrian. Both transfers go
    // through the ordinary entry checks and the retail VM stays running.
    let dir = (sim.pedestrian.position - sim.vehicles[0].position)
        .with_y(0.)
        .normalize();
    let pos = sim.pedestrian.position + dir * 2.2;
    let rot = Quat::from_rotation_y((-dir.z).atan2(dir.x));
    sim.vehicles[bronco].reset_at(pos.with_y(sim.world.sample_ground(pos).height), rot);
    sim.pedestrian.yaw = dir.x.atan2(dir.z);
    assert_eq!(sim.entry_target(), Some(bronco));
    let id = sim.vehicles[bronco].id;
    sim.target_lock.targeted_vehicle_id = Some(id);
    sim.step(FIXED_DT, &interact);
    assert_eq!(sim.player_vehicle_index(), Some(bronco));
    assert_eq!(sim.target_lock.targeted_vehicle_id, None);
    assert_eq!(sim.vehicles[bronco].team, 1);
    assert_eq!(actor(&sim, "USER"), bronco);
    assert_eq!(actor(&sim, "USERcar"), 0);
    assert_eq!(sim.vehicles.iter().filter(|car| car.is_player).count(), 1);
    let rt = sim.mission_runtime.as_ref().unwrap();
    assert!(
        rt.pedestrians
            .contains_key(&rt.object_id("Bronco1").unwrap())
    );
    Some(sim)
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave72_t17_team_swap() {
    let Some(mut sim) = t17_takeover() else {
        return;
    };
    let bronco = actor(&sim, "USER");
    let id = sim.vehicles[bronco].id;
    let groove = actor(&sim, "Groove");
    let ufo = actor(&sim, "ALEXUFO");
    let chop = actor(&sim, "ALEXCHOP");
    let rt = sim.mission_runtime.as_ref().unwrap();
    let user = rt.object_id("USER").unwrap();
    let old = rt.object_id("USERcar").unwrap();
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
    assert_eq!(
        rt.motion(user, &view),
        Some((
            view.vehicles[bronco].position,
            view.vehicles[bronco].velocity
        ))
    );
    assert_eq!(rt.vehicle_index(old, &view), Some(0));
    // Probe the VM independently of the running threads, placing the
    // ally closer than any enemy. Preserve the retail positions for play.
    let mut probe = rt.clone();
    let cmd = probe.script.commands.len() as i32;
    probe.script.commands.push("nearestEnemy".into());
    probe.globals.push(-1);
    let dst = probe.globals.len() - 1;
    let original = view.vehicles[groove].position;
    view.vehicles[groove].position = view.vehicles[bronco].position;
    probe.exec_builtin(
        0,
        cmd,
        &[StackCell::Int(user), StackCell::GlobalRef(dst)],
        &mut view,
        &mut vec![],
    );
    // Guns and people on foot count too; the ally never does.
    let nearest = probe.globals[dst];
    assert!(nearest >= 0);
    if let Some(vi) = probe.vehicle_index(nearest, &view) {
        assert_eq!(view.vehicles[vi].team, 2);
    }
    // Keep the ally in radar range for the friendly selection probe.
    sim.events.clear();
    sim.events.push(SimEvent::VehicleHit {
        from_handgun: false,
        person: false,
        target_id: id,
        attacker_id: sim.vehicles[ufo].id,
        damage: 1.,
        position: sim.vehicles[bronco].position,
        weapon_class: crate::WeaponClass::Slug,
    });
    let hits = sim.recent_mission_attacks();
    assert!(hits.iter().any(|(victim, _, _)| victim == "USER"));
    assert!(!hits.iter().any(|(victim, _, _)| victim == "USERcar"));
    assert_eq!(
        sim.mode_runtime
            .scores
            .iter()
            .find(|r| r.vehicle_id == id)
            .unwrap()
            .team,
        1
    );
    sim.cycle_target(Some(true));
    assert_eq!(
        sim.target_lock.targeted_vehicle_id,
        Some(sim.vehicles[groove].id)
    );
    sim.vehicles[groove].position = original;
    sim.vehicles[ufo].destroyed = true;
    sim.step(FIXED_DT, &PlayerCommand::default());
    assert_eq!(
        sim.active_mission_beacon(),
        Some(sim.vehicles[chop].position)
    );
    assert!(sim.force_exit_to_pedestrian());
    assert_eq!(sim.vehicles[bronco].team, 0);
}

#[test]
fn wave72_interrupted_guard_exit() {
    for interruption in ["destroy", "replace", "hide", "reboard"] {
        let mut sim = parked_session();
        let mut rt = sim.mission_runtime.take().unwrap();
        let guard = rt.script.objects.len() as i32;
        rt.script.objects.extend(["guard".into(), "other".into()]);
        let v = &mut sim.vehicles[0];
        v.seat_driver(false, Some("guard".into()));
        let car = rt.vehicle_handle(v).unwrap();
        let vid = v.id;
        let open_world = sim.world.clone();
        for side in [-1., 1.] {
            sim.world
                .box_colliders
                .push(wall(v.position + Vec3::X * (side * 1.3), 0.04, 2.));
        }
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
        rt.exit_vehicle(car, &mut view);
        for _ in 0..4 {
            rt.step(&mut view, FIXED_DT);
            assert_eq!(rt.pending_exits.get(&guard), Some(&vid));
            assert!(rt.pedestrians.is_empty());
        }
        view.world = &open_world;
        match interruption {
            "destroy" => view.vehicles[0].destroyed = true,
            "replace" => view.vehicles[0].seat_driver(false, Some("other".into())),
            "hide" => {
                rt.script.commands.push("hide".into());
                rt.exec_builtin(0, 0, &[StackCell::Int(guard)], &mut view, &mut vec![]);
            }
            "reboard" => {
                // A fresh occupancy can have exactly the same actor and car
                // IDs. Completing the first exit must retire its queued retry.
                rt.exit_vehicle(guard, &mut view);
                let ped = rt.pedestrians.get_mut(&guard).unwrap();
                let delta = view.vehicles[0].position - ped.position;
                ped.yaw = delta.x.atan2(delta.z);
                assert!(rt.enter_vehicle(guard, car, &mut view));
            }
            _ => unreachable!(),
        }
        for _ in 0..8 {
            rt.step(&mut view, FIXED_DT);
            assert!(
                rt.pending_exits.is_empty() && rt.pedestrians.is_empty(),
                "{interruption}"
            );
            assert!(view.vehicles[0].occupied);
            assert_eq!(
                view.vehicles[0].mission_driver.as_deref(),
                Some(if interruption == "replace" {
                    "other"
                } else {
                    "guard"
                })
            );
        }
    }
}
