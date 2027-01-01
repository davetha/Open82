use super::*;
use crate::{FIXED_DT, PlayerCommand};

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave74_t09_reverse_wave75_depth() {
    super::wave73::staggered(true);
}

#[test]
fn wave74_low_roof_recovery() {
    for angle in [-0.08, 0.08] {
        let mut sim = super::wave64::parked_session();
        let base = Vec3::new(180., 12., 180.);
        let bank = Quat::from_rotation_z(angle);
        let up = bank * Vec3::Y;
        let right = bank * Vec3::X;
        let ceiling = 1.95;
        for offset in [0., ceiling] {
            super::wave66::deck(&mut sim.world, base + up * offset, bank);
        }
        let car = &mut sim.vehicles[0];
        car.reset_at(
            base + up * car.spec.bbox_max.y,
            bank * Quat::from_rotation_z(std::f32::consts::PI),
        );
        let mut other = car.clone();
        other.id = 99;
        other.reset_at(base + right * 2.65, bank);
        sim.vehicles.push(other);
        sim.vehicle_weapons.push(vec![]);
        sim.vehicle_specials.push(vec![]);
        let mut separation = f32::INFINITY;
        let mut clearance = f32::INFINITY;
        let mut flips = vec![];
        for tick in 1..=600 {
            let timer = sim.vehicles[0].bot_overturned_timer;
            sim.step(FIXED_DT, &PlayerCommand::default());

            for v in &sim.vehicles {
                assert!(v.is_active() && (v.position - base).dot(up) > -0.25);
                let lo = v.spec.bbox_min;
                let hi = v.spec.bbox_max;
                for x in [lo.x, hi.x] {
                    for y in [lo.y, hi.y] {
                        for z in [lo.z, hi.z] {
                            let d = v.position - base + v.rotation * Vec3::new(x, y, z);
                            clearance = clearance.min(ceiling - d.dot(up));
                        }
                    }
                }
            }
            // Reprobe the actual inset collision hulls after pair correction.
            let mut a = sim.vehicles[0].clone();
            let mut b = sim.vehicles[1].clone();
            assert!(crate::vehicle::resolve_vehicle_pair(&mut a, &mut b).is_none());

            separation = separation.min((b.position - a.position).dot(right));
            let v = &sim.vehicles[0];
            if timer + FIXED_DT > 4.5 && v.bot_overturned_timer == 0. {
                assert!(v.up().y > 0.999 && !v.overturned);
                flips.push(tick);
            }
        }
        println!("bank {angle} flips {flips:?} separation {separation} clearance {clearance}");
        assert!(clearance >= 0. && separation > 2.);
        assert_eq!(flips, [360]);
        assert!(
            sim.vehicles
                .iter()
                .all(|v| v.grounded && v.prev_wheel_on_prop == [true; 4] && v.up().dot(up) > 0.99)
        );
    }
}

#[test]
fn wave74_moving_gate() {
    let (mut sim, gate, right, forward, uphill) = super::wave73::dual_gate();
    let mut walkers = vec![];
    let mut grants = vec![];
    let mut peak = 0;
    let mut work = 0;
    let mut crossed = [None; 12];
    for tick in 0..850 {
        let rt = sim.mission_runtime.as_mut().unwrap();
        if tick == 0 || tick == 285 {
            if tick != 0 {
                assert!(sim.world.mesh_colliders[1..].iter().all(|m| m.active));
            }
            let count = if tick == 0 { 8 } else { 12 };
            for j in walkers.len()..count {
                let id = rt.script.objects.len() as i32;
                let sign = if j % 2 == 0 { 1. } else { -1. };
                let from = gate + right * (1.48 + 0.01 * (j / 2) as f32);
                rt.script.objects.push(format!("walker{id}"));
                rt.pedestrians.insert(
                    id,
                    PedestrianState {
                        // The gates in this test are timed for this pace.
                        jog_speed: 6.84,
                        position: from - uphill * (0.8 * sign),
                        ..Default::default()
                    },
                );
                walkers.push((id, from, sign));
            }
            if tick == 0 {
                rt.next_walker = walkers[3].0;
            }
        }
        let drift = (tick as f32 - 172.).clamp(0., 400.) * 0.008;
        let destination =
            |from: Vec3, sign: f32| from + uphill * (10. * sign) + right * (drift * sign);
        for &(id, from, sign) in &walkers {
            let goal = destination(from, sign);
            rt.actor_orders.insert(
                rt.script.objects[id as usize].clone(),
                ActorOrder::Goto(goal),
            );
        }
        if tick == 267 {
            sim.world.gates[0].hold_timer = Some(10.);
        }
        let before = rt
            .pedestrians
            .values()
            .map(|p| p.searches)
            .collect::<Vec<_>>();
        sim.step(FIXED_DT, &PlayerCommand::default());
        let rt = sim.mission_runtime.as_ref().unwrap();
        let now = [1, 2].map(|i| sim.world.mesh_colliders[i].active);
        assert_eq!(now, [(15..300).contains(&tick), tick >= 173]);
        let expanded = rt.pedestrians.values().map(|p| p.expanded).sum::<usize>();
        peak = peak.max(expanded - work);
        work = expanded;
        assert!(peak <= 16_770);
        let mut arrived = 0;
        let mut awarded = 0;
        for (j, &(id, from, sign)) in walkers.iter().enumerate() {
            let p = &rt.pedestrians[&id];
            if p.searches != before[j] {
                assert_eq!(p.searches, before[j] + 1);
                grants.push((tick, j));
                awarded += 1;
            }
            let d = p.position - gate;
            let z = d.dot(forward);
            assert!(p.grounded && (d.y - z * uphill.y).abs() < 0.002);
            if z * sign >= 0. {
                if crossed[j].is_none() {
                    assert_eq!(now, [false, true]);
                    assert!(d.dot(right).abs() < 0.6);
                    crossed[j] = Some(tick);
                }
            } else {
                assert_eq!(crossed[j], None);
            }
            let goal = destination(from, sign);
            if p.position.distance(goal) < 1.6 {
                arrived += 1;
            }
        }
        assert!(awarded <= 1);
        if tick > 572 && arrived == 12 {
            println!("gate {tick} peak {peak} work {work} grants {grants:?} crossed {crossed:?}");
            assert!(crossed.iter().all(Option::is_some));
            for (start, count) in [(0, 8), (112, 8), (285, 12)] {
                for n in 0..count {
                    assert!(grants.contains(&(start + n, (n + 3) % count)));
                }
            }
            return;
        }
    }
    panic!("stalled {grants:?} {crossed:?}");
}

pub(super) fn rocket(sim: &mut crate::SimSession, src: usize, target: usize) -> u64 {
    use crate::weapons::fire_weapon_slot;
    let mut slot = WeaponSlot::from_wdf(sim.catalog.get("grlfirit").unwrap(), "Front");
    // Schedule the staged volley against the chassis faces.
    slot.bullet_velocity = 58.;
    // Its timing was laid out from a point 0.85 m ahead of the mount.
    slot.barrel = None;
    let shooter = &sim.vehicles[src];
    let victim = &sim.vehicles[target];
    assert!(fire_weapon_slot(
        &mut slot,
        shooter,
        None,
        false,
        &sim.world,
        &mut sim.next_id,
        &mut sim.projectiles,
        &mut sim.hazards,
        &mut sim.events
    ));
    let shot = sim.projectiles.last_mut().unwrap();
    assert_eq!(shot.class, crate::WeaponClass::Rocket);
    shot.velocity = (victim.position + Vec3::Y * 0.9 - shot.position).normalize() * shot.max_speed;
    shot.id
}

pub(super) fn query(sim: &mut crate::SimSession, builtin: &str, subject: i32) -> i32 {
    probe(sim, builtin, subject, true).0
}

pub(super) fn is_dead(sim: &mut crate::SimSession, subject: i32) -> bool {
    probe(sim, "isDead", subject, false).1
}

fn probe(
    sim: &mut crate::SimSession,
    builtin: &str,
    subject: i32,
    has_output: bool,
) -> (i32, bool) {
    let recent = sim.recent_mission_attacks();
    let rt = sim.mission_runtime.as_mut().unwrap();
    let mut view = MissionWorldView {
        vehicles: &mut sim.vehicles,
        world: &sim.world,
        pedestrian: &mut sim.pedestrian,
        control: &mut sim.player_control,
        sim_time: sim.sim_time,
        difficulty: sim.ai_skill,
        any_keypress: false,
        potato: None,
        recent_attacks: &recent,
    };
    let cmd = rt
        .script
        .commands
        .iter()
        .position(|s| s == builtin)
        .unwrap();
    let dst = rt.globals.len();
    rt.globals.push(-1);
    let args = [StackCell::Int(subject), StackCell::GlobalRef(dst)];
    let previous = rt.threads[0].cond;
    rt.exec_builtin(
        0,
        cmd as i32,
        &args[..if has_output { 2 } else { 1 }],
        &mut view,
        &mut vec![],
    );
    let cond = std::mem::replace(&mut rt.threads[0].cond, previous);
    (rt.globals.pop().unwrap(), cond)
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave74_delayed_takeover() {
    use super::{wave67::actor, wave73::command};
    let Some(mut sim) = super::wave72::t17_takeover() else {
        return;
    };
    let player = actor(&sim, "USER");
    let ally = actor(&sim, "Groove");
    let ufo = actor(&sim, "ALEXUFO");
    let rt = sim.mission_runtime.as_ref().unwrap();
    let [user, guard, groove, old] =
        ["USER", "Bronco1", "Groove", "USERcar"].map(|s| rt.object_id(s).unwrap());
    let [bronco, loan] = [player, ally].map(|i| rt.vehicle_handle(&sim.vehicles[i]).unwrap());
    let pos = sim.vehicles[player].position;
    let start = pos - Vec3::Z * 25.;
    sim.vehicles[0].reset_at(pos + Vec3::X * 20., Quat::IDENTITY);
    sim.vehicles[ally].reset_at(
        start.with_y(sim.world.sample_ground(start).height),
        Quat::IDENTITY,
    );
    sim.vehicles[player].reset_at(pos, Quat::from_rotation_y(std::f32::consts::PI));
    let initial_objective = sim.active_mission_objective().unwrap();
    let first = rocket(&mut sim, ally, player);
    command(&mut sim, "exitVehicle", &[groove]);
    let rt = sim.mission_runtime.as_mut().unwrap();
    let ped = rt.pedestrians.get_mut(&guard).unwrap();
    ped.position = sim.vehicles[ally].position - Vec3::X * 2.5;
    ped.yaw = std::f32::consts::FRAC_PI_2;
    command(&mut sim, "enterVehicle", &[guard, loan]);
    assert_eq!(sim.vehicles[ally].team, 2);
    command(&mut sim, "exitVehicle", &[user]);
    assert_eq!(sim.vehicles[player].team, 0);
    let d = sim.vehicles[player].position - sim.pedestrian.position;
    sim.pedestrian.yaw = d.x.atan2(d.z);
    command(&mut sim, "enterVehicle", &[user, bronco]);
    assert!(sim.projectiles.iter().any(|s| s.id == first));
    assert_eq!(sim.vehicles[player].team, 1);
    // A lethal copy distinguishes scoring with Groove's original team
    // from the enemy team that took over the launcher.
    let mut lethal = sim.clone();
    lethal.vehicles[player].armor = 1.;
    lethal.vehicles[player].internal = 1.;
    let score = |s: &crate::SimSession| {
        let row = s
            .mode_runtime
            .scores
            .iter()
            .find(|r| r.vehicle_id == s.vehicles[ally].id)
            .unwrap();
        (row.score, row.kills)
    };
    let (points, kills) = score(&lethal);
    for tick in 5..=80 {
        lethal.step(FIXED_DT, &PlayerCommand::default());
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert_eq!(
            sim.active_mission_beacon(),
            Some(sim.vehicles[ufo].position)
        );
        if sim.projectiles.iter().all(|s| s.id != first) {
            assert!(lethal.vehicles[player].destroyed);
            assert_eq!(score(&lethal), (points - 1, kills));
            assert!(
                !sim.mission_runtime
                    .as_ref()
                    .unwrap()
                    .projectile_sources
                    .contains_key(&first)
            );
            println!("first tick {tick} {:?}", sim.recent_mission_attacks());
            for id in [user, bronco] {
                assert_eq!(query(&mut sim, "whoShot", id), groove);
                assert_eq!(query(&mut sim, "whoAttacked", id), groove);
            }
            assert_eq!(query(&mut sim, "whoShot", old), -1);
            break;
        }
        assert!(tick < 80);
    }
    assert_eq!(query(&mut sim, "getVehicle", guard), loan);
    // The temporary objective is owned by a thread that waits for the
    // borrowed car to die, then hands control back to the live UFO objective.
    let tid = death_objective(&mut sim, loan, user);
    sim.vehicles[ally].armor = 1.;
    sim.vehicles[ally].internal = 1.;
    let second = rocket(&mut sim, player, ally);
    for tick in 1..=80 {
        sim.step(FIXED_DT, &PlayerCommand::default());
        let rt = sim.mission_runtime.as_ref().unwrap();
        for (i, team) in [(0, 0), (player, 1), (ally, 2)] {
            let v = &sim.vehicles[i];
            assert_eq!(v.team, team);
            assert_eq!(
                sim.mode_runtime
                    .scores
                    .iter()
                    .find(|s| s.vehicle_id == v.id)
                    .unwrap()
                    .team,
                team
            );
        }
        if sim.projectiles.iter().any(|s| s.id == second) {
            assert_eq!(rt.active_objectives.last(), Some(&99));
            assert_eq!(rt.objective_owners.get(&99), Some(&tid));
            assert_eq!(
                sim.active_mission_beacon(),
                Some(sim.vehicles[ally].position)
            );
            continue;
        }
        println!("second tick {tick} {:?}", sim.recent_mission_attacks());
        assert!(tick > 1 && sim.vehicles[ally].destroyed);
        assert!(rt.completed_objectives.contains(&99) && !rt.active_objectives.contains(&99));
        assert_eq!(sim.active_mission_objective(), Some(initial_objective));
        assert!(!rt.projectile_sources.contains_key(&second));
        assert!(sim.events.iter().any(|e| matches!(
            e,
            SimEvent::MissionObjective {
                index: 99,
                completed: true,
                ..
            }
        )));
        assert!(!rt.objective_owners.contains_key(&99) && !rt.beacons.contains_key(&99));
        assert_eq!(
            sim.active_mission_beacon(),
            Some(sim.vehicles[ufo].position)
        );
        for id in [guard, loan] {
            assert_eq!(query(&mut sim, "whoShot", id), bronco);
            assert_eq!(query(&mut sim, "whoAttacked", id), bronco);
        }
        // Groove was thrown out beside this car, so the same blast reaches them on foot.
        assert_eq!(query(&mut sim, "whoShot", groove), bronco);
        assert_eq!(query(&mut sim, "getVehicle", guard), -1);
        for _ in 0..20 {
            sim.step(FIXED_DT, &PlayerCommand::default());
            assert_eq!(
                sim.active_mission_beacon(),
                Some(sim.vehicles[ufo].position)
            );
            assert_eq!(query(&mut sim, "whoShot", loan), bronco);
        }
        return;
    }
    panic!("rocket did not hit borrowed chassis");
}

pub(super) fn death_objective(sim: &mut crate::SimSession, target: i32, observer: i32) -> usize {
    let rt = sim.mission_runtime.as_mut().unwrap();
    let pc = rt.script.instructions.len();
    let tid = rt.threads.len();
    let cmd = |name: &str| rt.script.commands.iter().position(|s| s == name).unwrap() as i32;
    use SlcOpcode::*;
    let code = [
        (ArgVal, 0),
        (CallBuiltin, cmd("reveal")),
        (ArgVal, 2),
        (ArgVal, 1),
        (ArgVal, 3),
        (CallBuiltin, cmd("isWithin")),
        (ArgVal, 1),
        (CallBuiltin, cmd("isDead")),
        (JumpIfFalse, pc as i32 + 12),
        (ArgVal, 0),
        (CallBuiltin, cmd("success")),
        (Jump, pc as i32 + 13),
        (YieldJump, pc as i32 + 6),
    ];
    rt.script
        .instructions
        .extend(code.map(|(op, arg)| i82_formats::slc::SlcInstruction {
            opcode: op as i32,
            arg,
        }));
    rt.threads.push(VmThread {
        pc,
        bp: 0,
        stack: [99, target, observer, 1].map(StackCell::Int).into(),
        cond: false,
        args: vec![],
        finished: false,
    });
    tid
}
