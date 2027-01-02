use super::*;
use crate::{FIXED_DT, PlayerCommand, SimSession};

thread_local! {
    static TRACE: bool = std::env::var_os("I82_TRACE_POST").is_some();
}

pub(crate) fn trace_pairs(sim: &SimSession) {
    if !TRACE.with(|enabled| *enabled) {
        return;
    }
    for v in &sim.vehicles {
        if ["SSS7", "Creep3", "Creep4"]
            .iter()
            .any(|name| v.matches_actor(name))
        {
            println!(
                "PAIR {:08x} {} {} {:08x?} {:08x?} {:08x?} {:08x?}",
                sim.sim_time.to_bits(),
                v.id,
                v.driver_name,
                v.position.to_array().map(f32::to_bits),
                v.rotation.to_array().map(f32::to_bits),
                v.velocity.to_array().map(f32::to_bits),
                v.angular_velocity.to_array().map(f32::to_bits)
            );
        }
    }
}

pub(crate) fn trace_events(sim: &SimSession) {
    if TRACE.with(|enabled| *enabled) {
        for (i, event) in sim.events.iter().enumerate() {
            if matches!(
                event,
                SimEvent::MissionVo { .. }
                    | SimEvent::MissionObjective { .. }
                    | SimEvent::MissionResult { .. }
            ) {
                println!("MISSION {:08x} {i} {event:?}", sim.sim_time.to_bits());
            }
        }
    }
}

// Branch just before touchdown. Hold the original AI request across
// substeps so only the vehicle integrator runs at the higher rate.
#[derive(Default)]
pub(super) struct ContactReplay {
    cars: Vec<VehicleState>,
    peaks: [f32; 4],
}

impl ContactReplay {
    pub(super) fn step(&mut self, tick: usize, v: &VehicleState, world: &SimWorld) {
        if tick == 80 {
            self.cars = vec![v.clone(); 4];
        }
        if !(81..=110).contains(&tick) {
            return;
        }
        for (i, car) in self.cars.iter_mut().enumerate() {
            let steps = 1 << i;
            for _ in 0..steps {
                crate::step_vehicle(car, v.contact_sample.input, world, FIXED_DT / steps as f32);
                self.peaks[i] = self.peaks[i].max(car.contact_sample.uncorrected_depth);
            }
        }
        if tick == 110 {
            self.cars.clear();
        }
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub(super) struct Landing {
    raw: f32,
    wheel: f32,
    roof: f32,
    penetration: f32,
    first_load: usize,
    first_roof: usize,
    peak_tick: usize,
    loads_at_peak: [f32; 2],
    bank_ticks: usize,
    flat_ticks: usize,
}

impl Landing {
    pub(super) fn observe(&mut self, tick: usize, v: &VehicleState, world: &SimWorld) {
        let s = v.contact_sample;
        self.wheel = self.wheel.max(s.wheel_n);
        self.roof = self.roof.max(s.roof_n);
        self.penetration = self
            .penetration
            .max(v.prev_bumper_pen.into_iter().fold(0., f32::max));
        if self.first_load == 0 && s.wheel_n > 0. {
            self.first_load = tick;
        }
        if self.first_roof == 0 && s.roof_n > 0. {
            self.first_roof = tick;
        }
        if s.uncorrected_depth > self.raw {
            self.raw = s.uncorrected_depth;
            self.peak_tick = tick;
            self.loads_at_peak = [s.wheel_n, s.roof_n];
        }
        if s.uncorrected_depth > 1.15 {
            // These are loaded strikes, not free falls past missed probes.
            // A rebounding corner is damped to no load while still in contact.
            let touching = v.prev_bumper_pen.iter().any(|&d| d > 0.);
            assert!(s.wheel_n + s.roof_n > 0. || touching);
            assert!(
                [self.first_load, self.first_roof]
                    .iter()
                    .any(|t| (1..tick).contains(t))
            );
            let ground = world.sample_ground(v.position);
            assert!(!ground.on_driveable_prop);
            assert!((ground.height - v.position.y - 1.15).abs() < 0.00001);
            if ground.normal.y < 0.6 {
                assert!((ground.normal.y - 0.5098024).abs() < 1e-5);
                self.bank_ticks += 1;
            } else {
                assert_eq!(ground.normal, Vec3::Y);
                self.flat_ticks += 1;
            }
        }
    }

    pub(super) fn check(samples: [Self; 2], lead: f32, delay: usize, replay: ContactReplay) {
        let index = usize::from(delay == 5);
        let s = samples[index];
        let case = usize::from(lead > 1.2) * 3 + delay / 5 - 1;
        let (peak, depth, count, first_load, first_roof) = [
            (98, 1.6453638, 7, 100, 97),
            (95, 1.2380934, 2, 88, 89),
            (91, 1.2884741, 3, 84, 85),
            (98, 1.4529791, 8, 100, 96),
            (94, 1.272337, 2, 88, 89),
            (90, 1.3726139, 3, 83, 84),
        ][case];
        assert_eq!(replay.peaks[0], s.raw);
        assert!(replay.peaks.iter().all(|&d| d > 1.15));
        println!("80/160/320/640 Hz peak depth {:?}", replay.peaks);
        assert_eq!(s.peak_tick, peak);
        assert!((s.raw - depth).abs() < 1e-3);
        assert_eq!(s.bank_ticks, count);
        assert_eq!(s.flat_ticks, 0);
        assert!(samples[1 - index].raw < 1.15);
        assert_eq!((s.first_load, s.first_roof), (first_load, first_roof));
        assert!(s.penetration < 2. && s.roof > 0. && s.loads_at_peak != [0.; 2]);
        println!("lead {lead} delay {delay} Creep{} {s:?}", index + 3);
    }
}

#[test]
fn wave75_yawed_box_overhang() {
    let mut sim = super::wave64::parked_session();
    let car = &mut sim.vehicles[0];
    let yaw = Quat::from_rotation_y(0.64);
    let origin = Vec3::new(180., 12., 180.);
    let hi = car.spec.bbox_max;
    // A small cap inside the footprint misses both center and corner rays.
    let mut cap = super::wave66::wall(origin, 0.08, 0.08);
    cap.center += yaw * Vec3::new(hi.x * 0.6, hi.y - 0.4, hi.z * 0.5);
    sim.world.box_colliders.push(cap);
    for (offset, drop) in [(0., 0.4005), (2. * hi.x, 0.)] {
        let p = origin + yaw * Vec3::X * offset;
        car.reset_at(p, yaw * Quat::from_rotation_z(std::f32::consts::PI));
        car.recover_upright(&sim.world);
        assert!((car.position - (p - Vec3::Y * drop)).length() < 0.00001);
    }
}

#[test]
fn wave75_partial_ceiling() {
    use super::wave66::{deck, triangle};
    for angle in [-0.08, 0.08] {
        let mut sim = super::wave64::parked_session();
        let base = Vec3::new(180., 12., 180.);
        let bank = Quat::from_rotation_z(angle);
        let up = bank * Vec3::Y;
        let right = bank * Vec3::X;
        deck(&mut sim.world, base, bank);
        let ceiling = 1.95;
        let half = 0.38;
        let [a, b, c, d] = [(-12., -half), (-12., half), (12., half), (12., -half)]
            .map(|(x, z)| base + bank * Vec3::new(x, ceiling, z));
        sim.world.mesh_colliders.push(
            crate::world::make_mesh_collider(
                None,
                "beam".into(),
                true,
                vec![triangle(a, b, c), triangle(c, d, a)],
                vec![],
            )
            .unwrap(),
        );
        let car = &mut sim.vehicles[0];
        car.reset_at(
            base + up * car.spec.bbox_max.y,
            bank * Quat::from_rotation_z(std::f32::consts::PI),
        );
        let mut clearance = f32::INFINITY;
        let mut flips = vec![];
        for tick in 1..=600 {
            if tick == 345 {
                for sign in [-1., 1.] {
                    let mut other = sim.vehicles[0].clone();
                    other.id = 90 + sim.vehicles.len() as u32;
                    other.reset_at(
                        base + right * ((sim.vehicles[0].position - base).dot(right) + sign * 2.38)
                            - Vec3::Z * (1.6 * sign),
                        bank,
                    );
                    other.velocity.z = sign * 10.;
                    sim.vehicles.push(other);
                    sim.vehicle_weapons.push(vec![]);
                    sim.vehicle_specials.push(vec![]);
                }
            }
            let timer = sim.vehicles[0].bot_overturned_timer;
            sim.step(FIXED_DT, &PlayerCommand::default());
            let car = &sim.vehicles[0];
            if timer + FIXED_DT > 4.5 && car.bot_overturned_timer == 0. {
                assert_eq!(sim.vehicles.len(), 3);
                for x in [car.spec.bbox_min.x, car.spec.bbox_max.x] {
                    for z in [car.spec.bbox_min.z, car.spec.bbox_max.z] {
                        let corner = car.position - base
                            + car.rotation * Vec3::new(x, car.spec.bbox_max.y, z);
                        assert!(corner.z.abs() > half);
                    }
                }
                for (sign, neighbor) in [-1., 1.].into_iter().zip(&sim.vehicles[1..]) {
                    let separation = sign * (neighbor.position - car.position).dot(right);
                    assert!((2.0..2.7).contains(&separation) && sign * neighbor.velocity.z > 2.5);
                    println!("bank {angle} gap {separation} vz {}", neighbor.velocity.z);
                }
                assert!(car.up().y > 0.999 && !car.overturned);
                flips.push(tick);
            }
            for (i, v) in sim.vehicles.iter().enumerate() {
                for other in &sim.vehicles[..i] {
                    assert!(
                        crate::vehicle::resolve_vehicle_pair(&mut v.clone(), &mut other.clone())
                            .is_none(),
                        "overlap {angle} {tick}"
                    );
                }
                // Independent of the recovery query: the highest point under
                // the beam is a box vertex or a box edge cut by a beam end.
                assert!(v.is_active() && (v.position - base).dot(right).abs() < 8.);
                let lo = v.spec.bbox_min;
                let hi = v.spec.bbox_max;
                for x in [lo.x, hi.x] {
                    for y in [lo.y, hi.y] {
                        for z in [lo.z, hi.z] {
                            let p = Vec3::new(x, y, z);
                            let a = v.position - base + v.rotation * p;
                            if a.z.abs() <= half {
                                clearance = clearance.min(ceiling - a.dot(up));
                            }
                            for q in [p.with_x(hi.x), p.with_y(hi.y), p.with_z(hi.z)] {
                                let b = v.position - base + v.rotation * q;
                                if a.z == b.z {
                                    continue;
                                }
                                for edge in [-half, half] {
                                    let t = (edge - a.z) / (b.z - a.z);
                                    if (0.0..=1.).contains(&t) {
                                        clearance = clearance.min(ceiling - a.lerp(b, t).dot(up));
                                    }
                                }
                            }
                        }
                    }
                }
            }
            assert!(clearance >= 0., "{angle} {tick} clearance {clearance}");
        }
        println!("bank {angle} clearance {clearance}");
        assert!((0.0004..0.0006).contains(&clearance));
        assert_eq!(flips, [360]);
        assert!(
            sim.vehicles
                .iter()
                .all(|v| v.grounded && v.prev_wheel_on_prop == [true; 4] && v.up().dot(up) > 0.99)
        );
    }
}

#[test]
fn wave75_gate_reversal() {
    const N: usize = 96;
    let (mut sim, gate, right, forward, uphill) = super::wave73::dual_gate();
    for leaf in &mut sim.world.gates {
        leaf.hold_timer = Some(0.);
        leaf.open_progress = 0.;
    }
    let rt = sim.mission_runtime.as_mut().unwrap();
    let walkers = std::array::from_fn::<_, N, _>(|j| {
        let id = rt.script.objects.len() as i32;
        let sign = if j % 2 == 0 { 1. } else { -1. };
        let start = gate + right * (1.48 + 0.005 * (j / 2) as f32);
        rt.script.objects.push(format!("walker{id}"));
        rt.pedestrians.insert(
            id,
            PedestrianState {
                // The gates in this test are timed for this pace.
                jog_speed: 6.84,
                position: start - uphill * (0.8 * sign),
                ..Default::default()
            },
        );
        (id, start, sign)
    });
    rt.next_walker = walkers[71].0;
    // At 80 Hz the retry is 40 ticks and the blocked waypoint hold is 88.
    let mut changes = vec![];
    let mut grants = vec![];
    let mut searches = [0; N];
    let mut crossed = [None; N];
    let mut passages = [0; 2];
    let mut reversed = [0; 2];
    let mut work = 0;
    let mut peak = 0;
    let mut open = None;
    for tick in 0..1200 {
        if tick == 120 || tick == 380 {
            for leaf in &mut sim.world.gates {
                leaf.hold_timer = Some(if tick == 120 { 0.85 } else { 12. });
            }
        }
        let dir = if (153..220).contains(&tick) { -1. } else { 1. };
        let goal = |start: Vec3, sign: f32| start + uphill * (dir * sign * 10.);
        if matches!(tick, 0 | 153 | 220) {
            let rt = sim.mission_runtime.as_mut().unwrap();
            for (id, start, sign) in walkers {
                rt.actor_orders.insert(
                    rt.script.objects[id as usize].clone(),
                    ActorOrder::Goto(goal(start, sign)),
                );
            }
        }
        sim.step(FIXED_DT, &PlayerCommand::default());
        let now = !sim.world.mesh_colliders[1].active;
        assert_eq!(now, !sim.world.mesh_colliders[2].active);
        if open != Some(now) {
            changes.push((tick, now));
            open = Some(now);
        }
        let rt = sim.mission_runtime.as_ref().unwrap();
        let expanded = rt.pedestrians.values().map(|p| p.expanded).sum::<usize>();
        peak = peak.max(expanded - work);
        work = expanded;
        let before = grants.len();
        let mut arrived = 0;
        for (j, (id, start, sign)) in walkers.into_iter().enumerate() {
            let p = &rt.pedestrians[&id];
            if p.searches != searches[j] {
                searches[j] += 1;
                assert_eq!(searches[j], p.searches);
                grants.push((tick, j));
            }
            let d = p.position - gate;
            let z = d.dot(forward);
            assert!(p.grounded && (d.y - z * uphill.y).abs() < 0.002);
            if tick == 219 && z * sign < -2. {
                reversed[0] += 1;
            }
            if tick == 293 && p.velocity.dot(forward) * sign > 0. {
                reversed[1] += 1;
            }
            if z * sign >= 0. {
                if crossed[j].is_none() {
                    assert!(now, "crossed closed {tick} {j}");
                    let x = d.dot(right);
                    assert!(x.abs() < 0.6 || (4.8..7.2).contains(&x));
                    passages[usize::from(x > 4.)] += 1;
                    crossed[j] = Some(tick);
                }
            } else {
                assert_eq!(crossed[j], None);
            }
            if p.position.distance(goal(start, sign)) < 1.6 {
                arrived += 1;
            }
        }
        assert!(grants.len() - before <= 1 && peak <= 16_770);
        if tick > 380 && arrived == N {
            assert_eq!(
                changes,
                [(0, false), (153, true), (222, false), (413, true)]
            );
            // The queue wraps before reversal and again when it reforms.
            // Even after early winners become eligible, nobody gets skipped.
            for (offset, start, first, count) in [(0, 0, 71, 153), (153, 294, 32, 182)] {
                for i in 0..count {
                    assert_eq!(grants[offset + i], (start + i, (first + i) % N));
                }
            }
            assert_eq!((grants.len(), work, peak, tick), (358, 932_907, 4318, 786));
            println!(
                "arrived {tick} changes {changes:?} work {work} peak {peak} grants {} passages {passages:?} crossed {:?}..{:?}",
                grants.len(),
                crossed.iter().flatten().min(),
                crossed.iter().flatten().max()
            );
            assert!(crossed.iter().all(Option::is_some));
            assert_eq!(reversed, [N, N]);
            assert_eq!(passages, [46, 50]);
            return;
        }
    }
    panic!("stalled {changes:?} {grants:?} {crossed:?}");
}

use super::{
    wave67::actor,
    wave73::command,
    wave74::{death_objective, query, rocket},
};

pub(super) fn transfer(sim: &mut SimSession, launcher: usize) {
    let rt = sim.mission_runtime.as_ref().unwrap();
    let loan = rt.vehicle_handle(&sim.vehicles[launcher]).unwrap();
    let [groove, guard] = ["Groove", "Bronco1"].map(|s| rt.object_id(s).unwrap());
    command(sim, "exitVehicle", &[groove]);
    let ped = sim
        .mission_runtime
        .as_mut()
        .unwrap()
        .pedestrians
        .get_mut(&guard)
        .unwrap();
    ped.position = sim.vehicles[launcher].position - Vec3::X * 2.5;
    ped.yaw = std::f32::consts::FRAC_PI_2;
    command(sim, "enterVehicle", &[guard, loan]);
    assert_eq!(sim.vehicles[launcher].team, 2);
    assert_eq!(actor(sim, "Bronco1"), launcher);
}

pub(super) fn stage(sim: &mut SimSession, side: f32) -> (usize, usize) {
    // Isolate attribution across driver changes. These scripts rely on
    // unmodified blast thresholds and an exact order of lethal hits.
    sim.set_ai_skill(crate::AiSkill::Hard);
    let player = actor(sim, "USER");
    let launcher = actor(sim, "Groove");
    let pos = sim.vehicles[player].position;
    for (i, p) in [
        (launcher, pos - Vec3::Z * 25.),
        (player, pos),
        (0, pos + Vec3::X * side),
    ] {
        sim.vehicles[i].reset_at(p.with_y(sim.world.sample_ground(p).height), Quat::IDENTITY);
    }
    sim.mode_runtime.team_count = 2;
    assert_eq!(sim.vehicles[launcher].team, 1);
    (player, launcher)
}

pub(super) fn score(sim: &SimSession, i: usize) -> (i32, u32, i32) {
    let row = sim
        .mode_runtime
        .scores
        .iter()
        .find(|r| r.vehicle_id == sim.vehicles[i].id)
        .unwrap();
    (row.score, row.kills, row.team)
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave75_successive_drivers() {
    let Some(mut sim) = super::wave72::t17_takeover() else {
        return;
    };
    let (player, launcher) = stage(&mut sim, 12.);
    let rt = sim.mission_runtime.as_ref().unwrap();
    let [user, old, groove, guard] =
        ["USER", "USERcar", "Groove", "Bronco1"].map(|s| rt.object_id(s).unwrap());
    let bronco = rt.vehicle_handle(&sim.vehicles[player]).unwrap();
    let first = rocket(&mut sim, launcher, player);
    transfer(&mut sim, launcher);
    let second = rocket(&mut sim, launcher, 0);
    // Two ticks later and aiming at the more distant car.
    let shot = sim.projectiles.last_mut().unwrap();
    shot.velocity *= 1.24;
    shot.max_speed *= 1.24;
    for i in [0, player] {
        sim.vehicles[i].armor = 1.;
        sim.vehicles[i].internal = 1.;
    }
    let objective = sim.active_mission_objective();
    for tick in 3..=27 {
        sim.step(FIXED_DT, &PlayerCommand::default());
        let rt = sim.mission_runtime.as_ref().unwrap();
        for (id, actor, team) in [(first, groove, 1), (second, guard, 2)] {
            assert_eq!(sim.projectiles.iter().any(|p| p.id == id), tick < 27);
            assert_eq!(
                rt.projectile_sources.get(&id).map(|s| (s.actor, s.team)),
                (tick < 27).then_some((actor, team))
            );
        }
        if tick < 27 {
            assert_eq!(score(&sim, launcher), (0, 0, 2));
            continue;
        }
        assert_eq!(score(&sim, launcher), (0, 1, 2));
        assert_eq!(sim.mode_runtime.team_scores, [0, -1, 1, 0, 0]);
        let hits: Vec<_> = sim
            .events
            .iter()
            .enumerate()
            .filter_map(|(i, e)| match e {
                SimEvent::VehicleHit {
                    target_id,
                    attacker_id,
                    damage,
                    ..
                } => {
                    assert_eq!((*attacker_id, *damage), (sim.vehicles[launcher].id, 2600.));
                    Some((*target_id, rt.hit_actor(i), rt.firing_team(i)))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            hits,
            [
                (sim.vehicles[player].id, Some("Groove"), Some(1)),
                (sim.vehicles[0].id, Some("Bronco1"), Some(2))
            ]
        );
        assert!(sim.vehicles[0].destroyed && sim.vehicles[player].destroyed);
        for (subject, src) in [(user, groove), (bronco, groove), (old, guard)] {
            assert_eq!(query(&mut sim, "whoAttacked", subject), src);
            assert_eq!(query(&mut sim, "whoShot", subject), src);
        }
        assert_eq!(sim.active_mission_objective(), objective);
        assert_clean(&mut sim, &[first, second], [user, bronco, old]);
        return;
    }
    panic!("no impacts");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave75_delayed_splash() {
    let Some(mut sim) = super::wave72::t17_takeover() else {
        return;
    };
    let (player, launcher) = stage(&mut sim, 4.);
    transfer(&mut sim, launcher);
    let rt = sim.mission_runtime.as_ref().unwrap();
    let [user, old, guard] = ["USER", "USERcar", "Bronco1"].map(|s| rt.object_id(s).unwrap());
    let bronco = rt.vehicle_handle(&sim.vehicles[player]).unwrap();
    let objective = sim.active_mission_objective();
    // USER is already inside the Bronco. Measure isWithin from USERcar
    // so the VM tracks the target beacon until the fatal splash.
    let tid = death_objective(&mut sim, bronco, old);
    let id = rocket(&mut sim, launcher, 0);
    sim.vehicles[player].armor = 1.;
    sim.vehicles[player].internal = 1.;
    let pos = sim.vehicles[launcher].position;
    // The attribution window begins at ejection. Stage a CHIP dart
    // already at its strict 2.5 s deadline so the rocket stays in flight.
    sim.vehicles[launcher].chip_ages.push(2.5);
    sim.step(FIXED_DT, &PlayerCommand::default());
    assert!(sim.events.iter().any(|event| matches!(
        event, SimEvent::DriverEjected { vehicle_id } if *vehicle_id == sim.vehicles[launcher].id
    )));
    assert_eq!(score(&sim, launcher), (0, 0, 0));
    assert_eq!(query(&mut sim, "getVehicle", guard), -1);
    assert!(!sim.vehicles[launcher].occupied);
    super::wave67::lethal_hit(&mut sim, launcher);
    sim.step(FIXED_DT, &PlayerCommand::default());
    assert!(sim.vehicles[launcher].destroyed);
    // Stage a replacement chassis explicitly. Trip wrecks no longer
    // receive the arena timer. The in-flight source remains the driver.
    sim.vehicles[launcher].reset_at(pos - Vec3::Z * 15., Quat::IDENTITY);
    for tick in 3..=27 {
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert!(sim.vehicles[launcher].is_active());
        assert!(sim.vehicles[launcher].position.distance(pos) > 14.);
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert!(rt.pedestrians.contains_key(&guard));
        assert_eq!(sim.projectiles.iter().any(|p| p.id == id), tick < 27);
        assert_eq!(
            rt.projectile_sources.get(&id).map(|s| (s.actor, s.team)),
            (tick < 27).then_some((guard, 2))
        );
        if tick < 27 {
            assert_eq!(rt.objective_owners.get(&99), Some(&tid));
            assert_eq!(
                sim.active_mission_beacon(),
                Some(sim.vehicles[player].position)
            );
            continue;
        }
        let hits: Vec<_> = sim
            .events
            .iter()
            .enumerate()
            .filter_map(|(i, event)| match event {
                SimEvent::VehicleHit {
                    target_id,
                    attacker_id,
                    damage,
                    ..
                } => {
                    assert_eq!(*attacker_id, sim.vehicles[launcher].id);
                    assert_eq!(
                        (rt.hit_actor(i), rt.firing_team(i)),
                        (Some("Bronco1"), Some(2))
                    );
                    Some((*target_id, *damage))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            hits,
            [
                (sim.vehicles[0].id, 2600.),
                (sim.vehicles[player].id, 1309.9303),
                (sim.vehicles[0].id, 1788.8889)
            ]
        );
        assert_eq!(score(&sim, launcher), (1, 1, 0));
        assert_eq!(sim.mode_runtime.team_scores, [0, 0, 1, 0, 0]);
        assert!(rt.completed_objectives.contains(&99) && !rt.active_objectives.contains(&99));
        assert!(!rt.objective_owners.contains_key(&99) && !rt.beacons.contains_key(&99));
        assert_eq!(
            sim.events
                .iter()
                .filter(|e| matches!(
                    e,
                    SimEvent::MissionObjective {
                        index: 99,
                        completed: true,
                        ..
                    }
                ))
                .count(),
            1
        );
        assert!(sim.vehicles[player].destroyed && !sim.vehicles[0].destroyed);
        for subject in [user, bronco, old] {
            assert_eq!(query(&mut sim, "whoAttacked", subject), guard);
            assert_eq!(query(&mut sim, "whoShot", subject), guard);
        }
        assert_eq!(sim.active_mission_objective(), objective);
        assert_eq!(
            sim.active_mission_beacon(),
            Some(sim.vehicles[actor(&sim, "ALEXUFO")].position)
        );
        assert_clean(&mut sim, &[id], [user, bronco, old]);
        return;
    }
    panic!("no impact");
}

pub(super) fn assert_clean(sim: &mut SimSession, shots: &[u64], subjects: [i32; 3]) {
    let sources = subjects.map(|id| [query(sim, "whoShot", id), query(sim, "whoAttacked", id)]);
    for _ in 0..20 {
        sim.step(FIXED_DT, &PlayerCommand::default());
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert!(
            shots
                .iter()
                .all(|id| !rt.projectile_sources.contains_key(id))
        );
        assert!(rt.hit_sources.is_empty());
        assert!(
            !sim.events
                .iter()
                .any(|e| matches!(e, SimEvent::MissionObjective { index: 99, .. }))
        );
        for (id, [shot, attacked]) in subjects.into_iter().zip(sources) {
            assert_eq!(query(sim, "whoShot", id), shot);
            assert_eq!(query(sim, "whoAttacked", id), attacked);
        }
    }
}
