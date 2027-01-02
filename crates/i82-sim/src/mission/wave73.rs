use super::*;
use crate::{FIXED_DT, PlayerCommand, modes::GameMode, tests::load_test_session_mode};

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave73_race_start() {
    for level in ["a01", "a02"] {
        let Some(mut race) = load_test_session_mode(level, GameMode::Race, true) else {
            return;
        };
        assert!(race.mission_runtime.is_none());
        assert!(race.mode_runtime.race.is_some());
        assert_eq!(
            race.player_control,
            ControlMode::InVehicle(race.vehicles[0].id)
        );
        assert!(race.vehicles[0].is_player && race.vehicles[0].occupied);
        for _ in 0..160 {
            let events = race.step(FIXED_DT, &PlayerCommand::default());
            assert!(!events.iter().any(|ev| matches!(
                ev,
                SimEvent::MissionVo { .. } | SimEvent::MissionObjective { .. }
            )));
        }
    }
    let training = load_test_session_mode("a01", GameMode::KillFest, true).unwrap();
    assert!(training.mission_runtime.is_some());
    assert_eq!(training.player_control, ControlMode::OnFoot);
    assert!(!training.vehicles[0].occupied);
    assert_eq!(training.vehicles[0].mission_car.as_deref(), Some("USERcar"));
    let approach = training
        .pedestrian
        .position
        .distance(training.vehicles[0].position);
    assert!((8.8..8.9).contains(&approach));
    println!("Tape 1 approach {approach:.6} m");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave73_t09_staggered() {
    staggered(false);
}

pub(super) fn staggered(reverse: bool) {
    let Some((base, i, bi)) = super::wave69::on_bridge() else {
        return;
    };
    let cars = [i, super::wave67::actor(&base, "Creep4")];
    let front = &base.world.breakables[bi];
    let rear = base
        .world
        .breakables
        .iter()
        .find(|p| p.name == "Bridge12")
        .unwrap();
    let seam = front
        .center
        .midpoint(rear.center)
        .with_y(base.vehicles[i].position.y);
    let speed = super::wave72::RECORDED_SPEED;
    // Longitudinal stagger of 3.5 m. Opposite yaw offsets bring each
    // rear wheel to the seam at a different time.
    for lead in [1.1, 1.4] {
        for delay in [5, 10, 15] {
            let mut sim = base.clone();
            for (j, k) in cars.into_iter().enumerate() {
                let v = &mut sim.vehicles[k];
                v.reset_at(
                    seam + Vec3::new(
                        if j == 0 { -3. } else { 3. },
                        0.,
                        lead - j as f32 * 3.5 - speed * FIXED_DT,
                    ),
                    Quat::from_rotation_y(if j == 0 { 0.42 } else { -0.42 }),
                );
                v.velocity.z = speed;
            }
            sim.step(FIXED_DT, &PlayerCommand::default());
            let (first, second) = if reverse {
                (rear, front)
            } else {
                (front, rear)
            };
            sim.apply_remote_prop_broken(first.prop_id, -Vec3::Y);
            let expected = if reverse {
                [[true, true, false, true], [false; 4]]
            } else {
                [[false, false, true, false], [true; 4]]
            };
            for (k, flags) in cars.into_iter().zip(expected) {
                assert_eq!(sim.vehicles[k].prev_wheel_on_prop, flags);
                assert_eq!(sim.vehicles[k].prev_wheel_comp.map(|c| c > 0.), flags);
            }
            if reverse {
                super::wave69::assert_released(&sim, cars[1]);
            }
            for _ in 0..delay {
                sim.step(FIXED_DT, &PlayerCommand::default());
            }
            if !reverse {
                super::wave69::assert_released(&sim, i);
            }
            let support = sim.vehicles[cars[1]].prev_wheel_on_prop;
            if reverse {
                // Creep4 loses all four tires, then rolls onto Bridge11.
                assert_eq!(sim.vehicles[i].prev_wheel_on_prop, [true; 4]);
                assert_eq!(support, std::array::from_fn(|j| j < delay / 5));
            } else {
                assert!(support.contains(&true));
                if lead == 1.4 && delay == 15 {
                    assert_eq!(support, [false, false, false, true]);
                }
            }
            sim.apply_remote_prop_broken(second.prop_id, -Vec3::Y);
            for k in cars {
                super::wave69::assert_released(&sim, k);
            }
            let mut samples = [super::wave75::Landing::default(); 2];
            let mut replay = super::wave75::ContactReplay::default();
            let mut loads = super::wave77::LandingLoads::default();
            let mut peak = [0f32; 2];
            let mut jumps = [0f32; 2];
            let mut flips = vec![];
            let mut upright = [0; 2];
            let mut recovered = [0; 2];
            let mut landed = [0; 2];
            // The 10-tick reverse case crosses another bank at tick 1600.
            // Follow it through the second recovery before checking posture.
            let end = if reverse && lead == 1.1 && delay == 10 {
                1720
            } else {
                1600
            };
            for tick in 1..=end {
                let before = cars.map(|k| {
                    (
                        sim.vehicles[k].position.y,
                        sim.vehicles[k].bot_overturned_timer,
                    )
                });
                sim.step(FIXED_DT, &PlayerCommand::default());
                for (j, k) in cars.into_iter().enumerate() {
                    let v = &sim.vehicles[k];
                    let depth = sim.world.sample_ground(v.position).height - v.position.y;
                    let rise = v.position.y - before[j].0;
                    if landed[j] == 0 && (v.grounded || v.prev_bumper_pen.iter().any(|&d| d > 0.)) {
                        landed[j] = tick;
                    }
                    if reverse {
                        samples[j].observe(tick, v, &sim.world);
                        if lead == 1.1 && delay == 5 && j == 1 {
                            loads.observe(tick, v, &sim.world);
                        }
                        if j == usize::from(delay == 5) {
                            replay.step(tick, v, &sim.world);
                        }
                    }
                    peak[j] = peak[j].max(depth);
                    jumps[j] = jumps[j].max(rise);
                    assert!(depth <= 1.15001 && rise < 0.4 && v.is_active());
                    assert!(v.rotation.is_finite() && v.velocity.is_finite());
                    assert_eq!(v.prev_wheel_on_prop, [false; 4]);
                    if before[j].1 + FIXED_DT > 4.5 && v.bot_overturned_timer == 0. {
                        assert!(v.up().y > 0.999 && v.angular_velocity == Vec3::ZERO);
                        flips.push((j, tick));
                        println!("righted {j} tick {tick} rise {rise:.7}");
                    }
                    if v.grounded && v.up().y > 0.5 {
                        upright[j] += 1;
                        if upright[j] == 40 && recovered[j] == 0 {
                            recovered[j] = tick;
                        }
                    } else {
                        upright[j] = 0;
                    }
                }
            }
            if reverse {
                super::wave75::Landing::check(samples, lead, delay, replay);
            }
            assert!(landed[0] < landed[1] && landed.iter().all(|t| (65..=105).contains(t)));
            assert!(!recovered.contains(&0));
            if lead == 1.1 && delay == 5 {
                let recorded = if reverse { [241, 675] } else { [667, 272] };
                assert!(
                    recorded
                        .iter()
                        .zip(recovered)
                        .all(|(a, b)| b.abs_diff(*a) <= 15),
                    "{recovered:?}"
                );
            }
            for k in cars {
                let v = &sim.vehicles[k];
                assert!(v.grounded && !v.overturned && v.bot_overturned_timer == 0.);
            }
            // Recorded with the raised-floor inertia (0x10100497). Cars that land on
            // their roof are righted by the overturned timer.
            let expected: &[(usize, usize)] = match (reverse, lead > 1.2, delay) {
                (false, false, 5) => &[(0, 600)],
                (false, false, 10) => &[(0, 599)],
                (false, false, 15) => &[(0, 594)],
                (false, true, 5) => &[(0, 598)],
                (true, false, 5) => &[(1, 599)],
                (true, false, 10) => &[(0, 599)],
                (true, false, 15) => &[(1, 470)],
                (true, true, 15) => &[(1, 469)],
                _ => &[],
            };
            let near =
                |(a, b): (&(usize, usize), &(usize, usize))| a.0 == b.0 && a.1.abs_diff(b.1) <= 15;
            assert!(
                flips.len() == expected.len() && flips.iter().zip(expected).all(near),
                "{flips:?} instead of {expected:?}"
            );
            println!(
                "lead {lead} delay {delay} support {support:?} peak {peak:.6?} jump {jumps:.6?} contact {landed:?} upright {recovered:?}"
            );
        }
    }
}

#[test]
fn wave73_contested_gate() {
    let (mut sim, gate, right, forward, uphill) = dual_gate();
    let rt = sim.mission_runtime.as_mut().unwrap();
    let walkers = std::array::from_fn::<_, 8, _>(|j| {
        let id = rt.script.objects.len() as i32;
        let sign = if j % 2 == 0 { 1. } else { -1. };
        let from = gate + right * (1.48 + 0.01 * (j / 2) as f32);
        let goal = from + uphill * (10. * sign);
        let name = format!("walker{id}");
        rt.script.objects.push(name.clone());
        rt.actor_orders.insert(name, ActorOrder::Goto(goal));
        rt.pedestrians.insert(
            id,
            PedestrianState {
                // The gates in this test are timed for this pace.
                jog_speed: 6.84,
                position: from - uphill * (0.8 * sign),
                ..Default::default()
            },
        );
        (id, goal, sign)
    });
    // Start partway through the ID order to exercise the cursor wrap.
    rt.next_walker = walkers[3].0;
    let mut grants: [Vec<usize>; 8] = Default::default();
    let mut peak = 0;
    let mut work = 0;
    let mut crossed = [0; 8];
    let mut gates = [false; 2];
    let mut changes = vec![];
    for tick in 0..800 {
        if tick == 267 {
            sim.world.gates[0].hold_timer = Some(10.);
        }
        sim.step(FIXED_DT, &PlayerCommand::default());
        let now = [1, 2].map(|i| sim.world.mesh_colliders[i].active);
        if gates != now {
            changes.push((tick, now));
            gates = now;
        }
        let peds = &sim.mission_runtime.as_ref().unwrap().pedestrians;
        let expanded = peds.values().map(|p| p.expanded).sum::<usize>();
        peak = peak.max(expanded - work);
        work = expanded;
        let mut awarded = 0;
        for (j, (id, _, sign)) in walkers.into_iter().enumerate() {
            let p = &peds[&id];
            let delta = p.position - gate;
            let x = delta.dot(right);
            let z = delta.dot(forward);
            assert!(p.grounded && (delta.y - z * uphill.y).abs() < 0.002);
            if p.searches != grants[j].len() {
                grants[j].push(tick);
                assert_eq!(p.searches, grants[j].len());
                awarded += 1;
                if p.searches == 2 {
                    assert_eq!(gates, [true, false]);
                    assert!(p.detour.iter().any(|p| (*p - gate).dot(right) > 5.34));
                }
                if p.searches == 3 {
                    assert_eq!(gates, [true, true]);
                    assert!(x > 5.);
                }
            }
            if crossed[j] != 0 {
                assert!(z * sign >= 0.);
            } else if z * sign >= 0. {
                assert_eq!(gates, [false, true]);
                assert!(x.abs() < 0.06);
                crossed[j] = tick;
            }
        }
        assert!(awarded <= 1 && peak <= 16_770);
        if walkers
            .iter()
            .all(|(id, goal, _)| peds[id].position.distance(*goal) < 1.6)
        {
            assert_eq!(
                changes,
                [
                    (15, [true, false]),
                    (173, [true, true]),
                    (300, [false, true])
                ]
            );
            for (j, times) in grants.iter().enumerate() {
                let offset = (j + 5) % 8;
                assert_eq!(times, &[offset, 112 + offset, 285 + offset, 414 + offset]);
                assert_eq!(crossed[j], 423 + offset);
            }
            println!("gate tick {tick} {changes:?} {grants:?} peak {peak} crossed {crossed:?}");
            return;
        }
    }
    panic!("stalled with grants {grants:?}, crossings {crossed:?}");
}

#[test]
fn wave73_singular_steering() {
    use std::f32::consts::{FRAC_PI_2, PI};
    let mut sim = super::wave64::parked_session();
    let bot = &mut sim.vehicles[0];
    let mut peak = 0f32;
    let mut steer_delta = 0f32;
    let trace = std::env::var_os("I82_TRACE_DRIVE").is_some();
    let mut n = 0;
    let mut locks = 0;
    for sign in [-1., 1.] {
        for roll in [0., 0.83, -1.75, PI] {
            let mut prev = None;
            for offset in -64..=64 {
                let q = Quat::from_euler(
                    glam::EulerRot::YXZ,
                    0.37,
                    sign * FRAC_PI_2 + offset as f32 * f32::EPSILON,
                    roll,
                );
                let m = glam::Mat3::from_quat(q);
                let cy = (m.y_axis.y * m.y_axis.y + m.x_axis.y * m.x_axis.y).sqrt();
                bot.reset_at(Vec3::splat(120.), q);
                let steer = crate::ai::drive(
                    bot,
                    (Some(bot.position + Vec3::Z * 20.), false),
                    None,
                    &[],
                    &sim.world,
                    sim.ai_skill,
                )
                .steer;
                if cy <= 16. * f32::EPSILON {
                    assert_eq!(bot.roll, 0.);
                    locks += 1;
                }
                let rebuilt = Quat::from_euler(glam::EulerRot::YXZ, bot.yaw, bot.pitch, bot.roll);
                // Individual YXZ angles wrap at the pole. Compare the pose
                // modulo quaternion sign, and the actual steering command.
                assert!(rebuilt.is_finite() && (-1.0..=1.0).contains(&steer));
                let err = (q - rebuilt).length().min((q + rebuilt).length());
                peak = peak.max(err);
                if let Some(last) = prev {
                    steer_delta = steer_delta.max(f32::abs(steer - last));
                }
                prev = Some(steer);
                n += 1;
                if trace {
                    println!(
                        "POSE {:08x?} {:08x?}",
                        q.to_array().map(f32::to_bits),
                        [bot.yaw, bot.pitch, bot.roll, steer].map(f32::to_bits)
                    );
                }
            }
        }
    }
    assert!(locks > 0 && locks < n);
    assert!(peak < 0.000003 && steer_delta < 0.02);
    println!("poses {n} lock {locks} error {peak} steer delta {steer_delta}");

    // Away from the poles even a fully inverted roll should preserve
    // the horizontal heading. Both quaternion signs describe that pose.
    for roll in [-PI, -FRAC_PI_2, FRAC_PI_2, PI] {
        let q = Quat::from_euler(glam::EulerRot::YXZ, 0.37, 0., roll);
        for rotation in [q, -q] {
            bot.reset_at(Vec3::splat(120.), rotation);
            assert!((bot.yaw - 0.37).abs() < 1e-6 && bot.pitch.abs() < 1e-6);
            assert!((bot.roll.abs() - roll.abs()).abs() < 1e-6);
            let input = crate::ai::drive(
                bot,
                (Some(bot.position + Vec3::Z * 20.), false),
                None,
                &[],
                &sim.world,
                sim.ai_skill,
            );
            assert!((input.steer - 0.37 * 1.8).abs() < 1e-6);
        }
    }
}

// Issue a one-shot command alongside the running mission's other threads.
pub(super) fn command(sim: &mut crate::SimSession, builtin: &str, args: &[i32]) {
    use i82_formats::slc::SlcInstruction;
    let rt = sim.mission_runtime.as_mut().unwrap();
    let pc = rt.script.instructions.len();
    let cmd = rt
        .script
        .commands
        .iter()
        .position(|c| c == builtin)
        .unwrap();
    let stack = args.iter().copied().map(StackCell::Int).collect();
    rt.threads.push(VmThread {
        pc,
        bp: 0,
        stack,
        cond: false,
        args: vec![],
        finished: false,
    });
    for i in 0..args.len() {
        rt.script.instructions.push(SlcInstruction {
            opcode: SlcOpcode::ArgVal as i32,
            arg: i as i32,
        });
    }
    rt.script.instructions.push(SlcInstruction {
        opcode: SlcOpcode::CallBuiltin as i32,
        arg: cmd as i32,
    });
    sim.step(FIXED_DT, &PlayerCommand::default());
    let rt = sim.mission_runtime.as_mut().unwrap();
    let result = rt.threads.pop().unwrap();
    assert!(result.finished);
    if builtin == "enterVehicle" {
        assert!(result.cond);
    }
    rt.script.instructions.truncate(pc);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave73_t17_displaced_driver() {
    use super::wave67::{actor, shot};
    let Some(mut sim) = super::wave72::t17_takeover() else {
        return;
    };
    let bronco = actor(&sim, "USER");
    let third = actor(&sim, "Groove");
    let ufo = actor(&sim, "ALEXUFO");
    let rt = sim.mission_runtime.as_ref().unwrap();
    let [user, old, guard, ally] =
        ["USER", "USERcar", "Bronco1", "Groove"].map(|name| rt.object_id(name).unwrap());
    let rammer = rt.object_id("ALEXUFO").unwrap();
    let [taken, loan] = [bronco, third].map(|i| rt.vehicle_handle(&sim.vehicles[i]).unwrap());
    let score = |s: &crate::SimSession, i: usize| {
        s.mode_runtime
            .scores
            .iter()
            .find(|row| row.vehicle_id == s.vehicles[i].id)
            .unwrap()
            .team
    };
    // Vacate the allied car and stage its door beside the displaced guard.
    command(&mut sim, "exitVehicle", &[ally]);
    let rt = sim.mission_runtime.as_mut().unwrap();
    let ped = rt.pedestrians.get_mut(&guard).unwrap();
    let dir = (ped.position - sim.vehicles[bronco].position)
        .with_y(0.)
        .normalize();
    let pos = ped.position + dir * 2.5;
    sim.vehicles[third].reset_at(
        pos.with_y(sim.world.sample_ground(pos).height),
        Quat::from_rotation_y((-dir.z).atan2(dir.x)),
    );
    ped.yaw = dir.x.atan2(dir.z);
    command(&mut sim, "enterVehicle", &[guard, loan]);
    for round in 0..2 {
        assert_eq!(sim.player_vehicle_index(), Some(bronco));
        assert_eq!(actor(&sim, "Bronco1"), third);
        assert_eq!(actor(&sim, "USERcar"), 0);
        assert_eq!([0, bronco, third].map(|k| sim.vehicles[k].team), [0, 1, 2]);
        assert_eq!([0, bronco, third].map(|k| score(&sim, k)), [0, 1, 2]);
        assert_eq!(
            sim.active_mission_beacon(),
            Some(sim.vehicles[ufo].position)
        );
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert!(!rt.pedestrians.contains_key(&guard));
        assert!(rt.pedestrians.contains_key(&ally));
        sim.events.clear();
        // A ram first must not mask the gunner in whoShot.
        sim.events.push(SimEvent::VehicleCollision {
            a_id: sim.vehicles[bronco].id,
            b_id: sim.vehicles[ufo].id,
            impact_speed: 5.,
            damage: 0.,
            position: sim.vehicles[bronco].position,
            carbide_cutters: false,
            structo_bumper: false,
        });
        for (src, dst) in [(third, bronco), (bronco, third)] {
            let pos = sim.vehicles[dst].position + Vec3::Y * 0.9;
            let mut slug = shot(pos, Vec3::Z * 10., crate::WeaponClass::Slug, 1.);
            slug.owner_vehicle_id = sim.vehicles[src].id;
            crate::weapons::apply_projectile_hit(
                &slug,
                pos,
                Some(dst),
                &mut sim.vehicles,
                &mut sim.events,
                &mut Vec::new(),
            );
        }
        let attacks = sim.recent_mission_attacks();
        let mut rt = rt.clone();
        rt.begin_attacks(&attacks);
        let mut view = MissionWorldView {
            vehicles: &mut sim.vehicles,
            world: &sim.world,
            pedestrian: &mut sim.pedestrian,
            control: &mut sim.player_control,
            sim_time: sim.sim_time,
            difficulty: sim.ai_skill,
            any_keypress: false,
            potato: None,
            recent_attacks: &attacks,
        };
        let dst = rt.globals.len();
        rt.globals.push(-1);
        let mut query = |builtin: &str, subject| {
            rt.globals[dst] = -1;
            let cmd = rt
                .script
                .commands
                .iter()
                .position(|c| c == builtin)
                .unwrap();
            rt.exec_builtin(
                0,
                cmd as i32,
                &[StackCell::Int(subject), StackCell::GlobalRef(dst)],
                &mut view,
                &mut vec![],
            );
            rt.globals[dst]
        };
        for id in [user, taken] {
            assert_eq!(query("whoAttacked", id), guard);
            assert_eq!(query("whoShot", id), guard);
            assert_eq!(query("whoRammed", id), rammer);
        }
        for id in [guard, loan] {
            assert_eq!(query("whoShot", id), taken);
            assert_eq!(query("whoAttacked", id), taken);
            assert_eq!(query("whoRammed", id), -1);
        }
        for id in [old, ally] {
            assert_eq!(query("whoAttacked", id), -1);
        }
        assert_eq!(query("getVehicle", guard), loan);
        assert_eq!(query("getVehicle", user), taken);
        rt.active_objectives = BTreeSet::from([99]);
        for (id, k) in [
            (user, bronco),
            (old, 0),
            (taken, bronco),
            (guard, third),
            (loan, third),
        ] {
            rt.beacons.insert(99, BeaconTarget::Actor(id));
            assert_eq!(rt.resolve_beacon(&view), Some(view.vehicles[k].position));
        }
        command(&mut sim, "exitVehicle", &[guard]);
        assert_eq!(sim.vehicles[third].team, 0);
        assert_eq!(score(&sim, third), 0);
        if round == 0 {
            command(&mut sim, "exitVehicle", &[user]);
            assert_eq!(sim.vehicles[bronco].team, 0);
            assert_eq!(score(&sim, bronco), 0);
            let d = sim.vehicles[bronco].position - sim.pedestrian.position;
            sim.pedestrian.yaw = d.x.atan2(d.z);
            command(&mut sim, "enterVehicle", &[user, taken]);
            let p = sim
                .mission_runtime
                .as_mut()
                .unwrap()
                .pedestrians
                .get_mut(&guard)
                .unwrap();
            let d = sim.vehicles[third].position - p.position;
            p.yaw = d.x.atan2(d.z);
            command(&mut sim, "enterVehicle", &[guard, loan]);
        }
    }
}

pub(super) fn dual_gate() -> (crate::SimSession, Vec3, Vec3, Vec3, Vec3) {
    dual_gate_at(Vec3::new(180., 12., 180.))
}

pub(super) fn dual_gate_at(gate: Vec3) -> (crate::SimSession, Vec3, Vec3, Vec3, Vec3) {
    use super::wave66::{panel, wall};
    let mut sim = super::wave64::parked_session();
    let yaw = Quat::from_rotation_y(0.54);
    let slope = 0.12_f32;
    let right = yaw * Vec3::X;
    let forward = yaw * Vec3::Z;
    let uphill = forward + Vec3::Y * slope.tan();
    super::wave70::inclined_gate(&mut sim.world, gate, yaw, slope);
    sim.world.box_colliders.pop();
    for (x, width) in [(2.7, 2.1), (55.2, 48.)] {
        let mut w = wall(gate + right * x, width, 0.15);
        w.rotation = yaw;
        w.inv_rotation = yaw.inverse();
        sim.world.box_colliders.push(w);
    }
    sim.world.gates[0].open_progress = 0.58;
    sim.world.mesh_colliders.push(
        crate::world::make_mesh_collider(
            Some(8),
            "alternate".into(),
            false,
            vec![],
            panel(gate + right * 4.8, right * 2.4).into(),
        )
        .unwrap(),
    );
    sim.world.gates.push(crate::world::GateInstance {
        prop_id: 8,
        position: gate + right * 6.,
        open_progress: 1.,
        hold_timer: Some(1.55),
        collider_idx: Some(2),
        ..sim.world.gates[0].clone()
    });
    (sim, gate, right, forward, uphill)
}

/// 0x1001179d runs the same routine as the player's own key: whoever drives lands outside.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave281_a_mission_driver_pulls_the_player_out() {
    use super::wave67::actor;
    let Some(mut sim) = super::wave72::t17_takeover() else {
        return;
    };
    let bronco = actor(&sim, "USER");
    let rt = sim.mission_runtime.as_mut().unwrap();
    let guard = rt.object_id("Bronco1").unwrap();
    let taken = rt.vehicle_handle(&sim.vehicles[bronco]).unwrap();
    let ped = rt.pedestrians.get_mut(&guard).unwrap();
    let car = &mut sim.vehicles[bronco];
    car.velocity = Vec3::ZERO;
    ped.position = car.position + car.rotation * car.spec.ped_door_local;
    command(&mut sim, "enterVehicle", &[guard, taken]);
    assert_eq!(sim.player_control, crate::ControlMode::OnFoot);
    assert!(sim.vehicles[bronco].occupied && !sim.vehicles[bronco].is_player);
    assert_eq!(actor(&sim, "Bronco1"), bronco);
}
