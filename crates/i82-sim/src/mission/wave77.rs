use super::{
    wave64::parked_session,
    wave66::{deck, triangle},
    wave67::actor,
    wave73::{command, dual_gate},
    wave74::{query, rocket},
    wave75::{assert_clean, score, stage, transfer},
    *,
};
use crate::{FIXED_DT, PlayerCommand, VehicleInput, world::make_mesh_collider};

const BASE: Vec3 = Vec3::new(180., 12., 180.);

fn slab(world: &mut SimWorld, x: [f32; 2], y: f32, z: f32, support: bool) {
    let [a, b, c, d] =
        [(x[0], -z), (x[0], z), (x[1], z), (x[1], -z)].map(|(x, z)| BASE + Vec3::new(x, y, z));
    world.mesh_colliders.push(
        make_mesh_collider(
            None,
            "slab".into(),
            support,
            vec![triangle(a, b, c), triangle(c, d, a)],
            vec![],
        )
        .unwrap(),
    );
}

#[test]
fn wave77_pair_under_beam() {
    for half_length in [0.18, 4.] {
        let mut sim = parked_session();
        deck(&mut sim.world, BASE, Quat::IDENTITY);
        let car = &mut sim.vehicles[0];
        car.reset_at(BASE, Quat::IDENTITY);
        let hi = car.spec.bbox_max;
        let edge = hi.x + 0.07;
        let x = [edge, edge + 1.];
        slab(&mut sim.world, x, hi.y + 0.02, half_length, false);
        sim.step(FIXED_DT, &PlayerCommand::default());
        sim.world.mesh_colliders.pop();
        let height = hi.y - 0.04;
        slab(&mut sim.world, x, height, half_length, false);
        let mut control = sim.clone();
        control.step(FIXED_DT, &PlayerCommand::default());
        let before = &control.vehicles[0];
        let mut other = sim.vehicles[0].clone();
        other.id += 100;
        other.position.x -= 2. * other.spec.half_width - 0.5;
        other.velocity.x = 5.;
        sim.vehicles.push(other);
        sim.vehicle_weapons.push(vec![]);
        sim.vehicle_specials.push(vec![]);
        sim.step(FIXED_DT, &PlayerCommand::default());
        let v = &sim.vehicles[0];
        assert!(
            sim.events
                .iter()
                .any(|e| matches!(e, SimEvent::VehicleCollision { .. }))
        );
        assert_eq!(before.rotation, v.rotation);
        let push = v.position.x - before.position.x;
        let [back, front] = [v.spec.bbox_min.z, hi.z].map(|z| {
            let p = before.position - BASE + before.rotation * Vec3::new(hi.x, hi.y, z);
            assert!(p.x < edge && p.x + push > edge && p.x + push < x[1]);
            p
        });
        // Pitch only. Clip the leading side of the translated roof against
        // the ends of the beam independently of the collision query.
        let high = [back.z.max(-half_length), front.z.min(half_length)]
            .map(|z| back.lerp(front, (z - back.z) / (front.z - back.z)).y)
            .into_iter()
            .fold(f32::NEG_INFINITY, f32::max);
        let penetration = high - height;
        let clearance = before.position.y - v.position.y - penetration;
        println!("beam {half_length} push {push} penetration {penetration} clearance {clearance}");
        assert!(penetration > 0.02 && (0.00045..0.00055).contains(&clearance));
        assert!(v.grounded && v.up().y > 0.99);
        assert!(
            crate::vehicle::resolve_vehicle_pair(&mut v.clone(), &mut sim.vehicles[1].clone())
                .is_none()
        );
    }
}

#[test]
fn wave77_stepped_gap() {
    for side in [-1., 1.] {
        let mut sim = parked_session();
        deck(&mut sim.world, BASE, Quat::IDENTITY);
        let step = 0.10;
        slab(
            &mut sim.world,
            if side > 0. { [0.3, 6.] } else { [-6., -0.3] },
            step,
            6.,
            true,
        );
        let v = &mut sim.vehicles[0];
        let (lo, hi) = (v.spec.bbox_min, v.spec.bbox_max);
        let low = hi.y - lo.y + 0.055;
        let high = hi.y + 0.04;
        v.reset_at(
            BASE + Vec3::Y * (hi.y + step),
            Quat::from_rotation_z(std::f32::consts::PI),
        );
        let mut control = v.clone();
        let mut blocked = 0;
        let mut floor = f32::INFINITY;
        let mut roof = f32::INFINITY;
        for tick in 1..=700 {
            if tick == 330 {
                slab(&mut sim.world, [-8., 8.], low, 8., false);
            }
            if tick == 480 {
                sim.world.mesh_colliders.pop();
                slab(&mut sim.world, [-8., 8.], high, 8., false);
            }
            if tick < 480 {
                crate::step_vehicle(&mut control, VehicleInput::default(), &sim.world, FIXED_DT);
            }
            sim.step(FIXED_DT, &PlayerCommand::default());
            let v = &sim.vehicles[0];
            if (330..480).contains(&tick) {
                assert_eq!(v.position, control.position);
                assert_eq!(v.rotation, control.rotation);
                assert_eq!(v.prev_bumper_pen, control.prev_bumper_pen);
                assert!(v.overturned && v.up().y < -0.99);
                blocked += usize::from(v.bot_overturned_timer > 4.5);
                assert!((v.position.x - BASE.x) * side < 0.3);
            }
            if tick < 330 {
                continue;
            }
            if tick >= 480 {
                assert!(v.up().y > 0.99 && !v.overturned && v.bot_overturned_timer == 0.);
            }
            for z in [lo.z, hi.z] {
                let corner = |x, y| v.position - BASE + v.rotation * Vec3::new(x, y, z);
                if tick < 480 {
                    assert!([lo.x, hi.x].into_iter().all(|x| corner(x, lo.y).y < low));
                    continue;
                }
                // The low side may be below the step's elevation. Check
                // the raised side and the two cuts at the step edge.
                let [a, b] = [lo.x, hi.x].map(|x| corner(x, lo.y));
                let (lower, upper) = if side > 0. { (a, b) } else { (b, a) };
                assert!(side * lower.x < 0.3 && side * upper.x > 0.3);
                let edge = a.lerp(b, (side * 0.3 - a.x) / (b.x - a.x));
                floor = floor.min(lower.y).min(upper.y.min(edge.y) - step);
                roof = roof.min(high - corner(lo.x, hi.y).y.max(corner(hi.x, hi.y).y));
                assert!(
                    floor >= 0. && roof >= 0.,
                    "tick {tick} floor {floor} roof {roof}"
                );
            }
        }
        println!("side {side} blocked {blocked} floor {floor} roof {roof}");
        assert_eq!(blocked, 120);
        let v = &sim.vehicles[0];
        assert!(v.grounded && v.prev_wheel_on_prop == [true; 4]);
        assert!(v.prev_wheel_comp.iter().all(|&c| c > 0.));
        assert_eq!(
            v.spec
                .wheel_offsets
                .iter()
                .filter(|&&p| side * (v.position - BASE + v.rotation * p).x > 0.3)
                .count(),
            2
        );
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave77_t17_three_shooters() {
    let Some(base) = super::wave72::t17_takeover() else {
        return;
    };
    for protected in [false, true] {
        for order in [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ] {
            let mut sim = base.clone();
            let (victim, launcher) = stage(&mut sim, 4.);
            let third = actor(&sim, "ALEXUFO");
            let rt = sim.mission_runtime.as_ref().unwrap();
            let names = ["Groove", "Bronco1", "ALEXUFO"];
            let actors = names.map(|s| rt.object_id(s).unwrap());
            let user = rt.object_id("USER").unwrap();
            let old = rt.object_id("USERcar").unwrap();
            let bronco = rt.vehicle_handle(&sim.vehicles[victim]).unwrap();
            // Two direct hits and one splash. Any two hits leave some
            // of the 5400 HP for the third shooter.
            let first = rocket(&mut sim, launcher, victim);
            transfer(&mut sim, launcher);
            let second = rocket(&mut sim, launcher, 0);
            let p = sim.projectiles.last_mut().unwrap();
            p.velocity *= 1.08;
            p.max_speed *= 1.08;
            let target = &sim.vehicles[victim];
            let pos = target.position;
            let radius = -target.spec.bbox_min.x;
            sim.vehicles[third].reset_at(
                pos - Vec3::X * 25.,
                Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            );
            let last = rocket(&mut sim, third, victim);
            // Approach from the side. Cross the left face midway
            // through flight step 25, synchronized with the shared launcher.
            let p = sim.projectiles.last_mut().unwrap();
            p.position = pos + Vec3::Y * 0.9 - Vec3::X * (radius + 24.5 * 60. * FIXED_DT);
            p.velocity = Vec3::X * 60.;
            let ids = [first, second, last];
            let teams = [1, 2, 2];
            let sources = [launcher, launcher, third].map(|i| sim.vehicles[i].id);
            assert_eq!(sim.projectiles.len(), 3);
            let shots = sim.projectiles.clone();
            sim.projectiles = order.map(|i| shots[i].clone()).into();
            let subject = if order[0] == 0 { user } else { bronco };
            command(
                &mut sim,
                "setInvincibility",
                &[subject, i32::from(protected)],
            );
            sim.vehicles[victim].armor = 1400.;
            sim.vehicles[victim].internal = 4000.;
            sim.vehicles[0].armor = 20000.;
            let target = sim.vehicles[victim].id;
            for tick in 4..=27 {
                sim.step(FIXED_DT, &PlayerCommand::default());
                let rt = sim.mission_runtime.as_ref().unwrap();
                for i in 0..3 {
                    assert_eq!(
                        sim.projectiles.iter().any(|p| p.id == ids[i]),
                        tick < 27,
                        "{tick} {i}"
                    );
                    assert_eq!(
                        rt.projectile_sources
                            .get(&ids[i])
                            .map(|s| (s.actor, s.team)),
                        (tick < 27).then_some((actors[i], teams[i]))
                    );
                }
                if tick < 27 {
                    assert_eq!(
                        (sim.vehicles[victim].armor, sim.vehicles[victim].internal),
                        (1400., 4000.)
                    );
                }
            }
            let rt = sim.mission_runtime.as_ref().unwrap();
            let mut hits = vec![];
            let mut deaths = vec![];
            for (i, e) in sim.events.iter().enumerate() {
                match e {
                    SimEvent::VehicleHit {
                        target_id,
                        attacker_id,
                        damage,
                        ..
                    } if *target_id == target => {
                        hits.push((*attacker_id, *damage, rt.hit_actor(i), rt.firing_team(i)))
                    }
                    SimEvent::VehicleDestroyed {
                        target_id,
                        attacker_id,
                        ..
                    } => {
                        deaths.push((*target_id, *attacker_id, rt.hit_actor(i), rt.firing_team(i)))
                    }
                    _ => {}
                }
            }
            let car = &sim.vehicles[victim];
            println!("protected {protected} order {order:?} hits {hits:?} deaths {deaths:?}");
            assert_eq!(
                hits,
                order.map(|i| (
                    sources[i],
                    [2600., 1310.3235, 2600.][i],
                    Some(names[i]),
                    Some(teams[i])
                ))
            );
            assert!(rt.projectile_sources.is_empty());
            assert_eq!(car.destroyed, !protected);
            if protected {
                assert!(deaths.is_empty());
                assert_eq!((car.armor, car.internal), (1400., 4000.));
                assert_eq!(sim.mode_runtime.team_scores, [0; 5]);
                assert_eq!(score(&sim, launcher), (0, 0, 2));
                assert_eq!(score(&sim, third), (0, 0, 2));
            } else {
                let k = order[2];
                assert_eq!(score(&sim, launcher), [(-1, 0, 2), (1, 1, 2), (0, 0, 2)][k]);
                assert_eq!(
                    score(&sim, third),
                    (i32::from(k == 2), u32::from(k == 2), 2)
                );
                assert_eq!(
                    sim.mode_runtime.team_scores,
                    if k == 0 {
                        [0, -1, 0, 0, 0]
                    } else {
                        [0, 0, 1, 0, 0]
                    }
                );
                assert_eq!(
                    deaths,
                    [(target, Some(sources[k]), Some(names[k]), Some(teams[k]))]
                );
            }
            for id in [user, bronco] {
                for builtin in ["whoShot", "whoAttacked"] {
                    assert_eq!(query(&mut sim, builtin, id), actors[order[2]]);
                }
            }
            assert_clean(&mut sim, &ids, [user, bronco, old]);
            if protected {
                assert_eq!(
                    (sim.vehicles[victim].armor, sim.vehicles[victim].internal),
                    (1400., 4000.)
                );
                command(&mut sim, "setInvincibility", &[subject, 0]);
                sim.vehicles[victim].apply_damage(1., 0);
                assert_eq!(sim.vehicles[victim].armor, 1399.);
            }
        }
    }
}

#[test]
fn wave77_staggered_doors() {
    const N: usize = 16;
    let (mut sim, gate, right, forward, uphill) = dual_gate();
    for (i, leaf) in sim.world.gates.iter_mut().enumerate() {
        leaf.open_progress = 0.8 + i as f32 * 0.95 * FIXED_DT;
        leaf.hold_timer = Some(0.);
    }
    let rt = sim.mission_runtime.as_mut().unwrap();
    let walkers = std::array::from_fn::<_, N, _>(|j| {
        let id = rt.script.objects.len() as i32;
        let name = format!("walker{id}");
        let sign = if j % 2 == 0 { 1. } else { -1. };
        let x = if j % 4 < 2 { 0.02 } else { 5.8 };
        let lane = gate + right * x;
        let lag = if x > 4. { 6.84 * FIXED_DT } else { 0. };
        rt.script.objects.push(name.clone());
        rt.actor_orders
            .insert(name, ActorOrder::Goto(lane + uphill * (sign * 9.)));
        rt.pedestrians.insert(
            id,
            PedestrianState {
                // The gates in this test are timed for this pace.
                jog_speed: 6.84,
                position: lane - uphill * (sign * (2.5 + lag - 0.04 * (j / 4) as f32)),
                velocity: forward * (sign * 6.84),
                ..Default::default()
            },
        );
        (id, lane, sign)
    });
    let mut work = 0;
    let mut peak = 0;
    let mut searches = 0;
    let mut changes = [vec![], vec![]];
    let mut closed = [false; 2];
    let mut crossings = [0; N];
    let mut turns = [0; N];
    let mut min_distance = f32::INFINITY;
    for tick in 0..800 {
        for (offset, leaf) in sim.world.gates.iter_mut().enumerate() {
            if tick == 150 + offset {
                leaf.hold_timer = Some(10.);
            }
            if tick == 193 + offset {
                leaf.hold_timer = Some(0.);
            }
            if tick == 320 + offset {
                leaf.hold_timer = Some(10.);
            }
            if tick == 33 + offset || tick == 202 + offset {
                let rt = sim.mission_runtime.as_mut().unwrap();
                for (j, (id, lane, sign)) in walkers.iter().copied().enumerate() {
                    let p = &rt.pedestrians[&id];
                    // A walker can choose the other doorway after a search.
                    let x = (p.position - gate).dot(right);
                    if usize::from(x > 4.) != offset {
                        continue;
                    }
                    assert!(x.abs() < 0.6 || (4.8..7.2).contains(&x));
                    let d = (p.position - lane).dot(forward) * sign;
                    let dir = if tick == 33 + offset { -1. } else { 1. };
                    assert!((0.01..0.54).contains(&(-d * dir)));
                    assert!(p.velocity.dot(forward) * sign * dir < -6.);
                    turns[j] += 1;
                    rt.actor_orders.insert(
                        rt.script.objects[id as usize].clone(),
                        ActorOrder::Goto(lane + uphill * (dir * sign * 9.)),
                    );
                }
            }
        }
        sim.step(FIXED_DT, &PlayerCommand::default());
        let rt = sim.mission_runtime.as_ref().unwrap();
        for g in 0..2 {
            let active = sim.world.mesh_colliders[g + 1].active;
            if closed[g] != active {
                changes[g].push((tick, active));
                closed[g] = active;
            }
        }
        let mut expanded = 0;
        let mut n = 0;
        let mut arrived = 0;
        for (j, (id, lane, sign)) in walkers.into_iter().enumerate() {
            let p = &rt.pedestrians[&id];
            let d = p.position - gate;
            let z = d.dot(forward);
            let x = d.dot(right);
            let crossed = z * sign > 0.;
            if crossed != (crossings[j] % 2 == 1) {
                assert!(x.abs() <= 0.6 || (4.8..7.2).contains(&x));
                assert!(!closed[usize::from(x > 4.)]);
                crossings[j] += 1;
            }
            for (g, (l, r)) in [(-1.0f32, 1.0f32), (4.8, 7.2)].into_iter().enumerate() {
                if closed[g] {
                    min_distance = min_distance.min(z.hypot(x - x.clamp(l, r)));
                    assert!(min_distance >= 0.54995, "{tick} {j} {x} {z}");
                }
            }
            assert!(p.grounded && (d.y - z * uphill.y).abs() < 0.002);
            n += p.searches;
            expanded += p.expanded;
            if p.position.distance(lane + uphill * (sign * 9.)) < 1.6 {
                arrived += 1;
            }
        }
        peak = peak.max(expanded - work);
        assert!(n - searches <= 1 && peak <= 16770);
        searches = n;
        work = expanded;
        if tick > 320 && arrived == N {
            println!(
                "arrived {tick} {changes:?} work {work} peak {peak} searches {searches} minimum {min_distance}"
            );
            assert_eq!((tick, work, peak, searches), (665, 256464, 4230, 125));
            assert_eq!(turns, [2; N]);
            assert_eq!(crossings, [3; N]);
            for (i, times) in changes.into_iter().enumerate() {
                assert_eq!(
                    times,
                    [
                        (33 + i, true),
                        (183 + i, false),
                        (202 + i, true),
                        (353 + i, false)
                    ]
                );
            }
            return;
        }
    }
    panic!("stalled {changes:?}");
}

// Creep4, Bridge12 first, 1.1 m lead and five ticks between breaks.
// Recompute the loads from the recorded displacements in f64, independently
// of ContactSample's accumulation and without another integration step.
#[derive(Default)]
pub(super) struct LandingLoads {
    wheels: [f32; 4],
    corners: [f32; 8],
    peak: [f32; 2],
    error: f64,
}

impl LandingLoads {
    pub(super) fn observe(&mut self, tick: usize, v: &VehicleState, world: &SimWorld) {
        let (start, end, normal, expected) = match tick {
            93..=115 => (94, 114, 0.5098024, [1154617.0, 384872.34]),
            235..=258 => (236, 257, 1., [0., 1539489.4]),
            _ => return,
        };
        let s = v.contact_sample;
        assert!((world.sample_ground(v.position).normal.y - normal).abs() < 1e-5);
        if tick < start {
            self.peak = [0.; 2];
            self.error = 0.;
        }
        let mass = f64::from(v.spec.mass_kg);
        let weight = mass * 19.6;
        let rate = |current: f32, last: f32| (f64::from(current) - f64::from(last)) * 80.;
        let mut wheel = 0.;
        for (i, c) in v.prev_wheel_comp.into_iter().enumerate() {
            if c <= 0. {
                continue;
            }
            let r = f64::from(v.spec.wheel_offsets[i].y);
            let rest = 0.34 * f64::from(v.spec.springs) * r;
            let k = weight / (4. * rest);
            let damper = 0.75 * (mass * k).sqrt();
            let scale = if f64::from(c) > rest + 0.2 * r {
                2.
            } else {
                1.
            };
            wheel += ((k * f64::from(c) + damper * rate(c, self.wheels[i]).min(12.)) * scale)
                .clamp(0., 4.5 * weight);
        }
        let mut roof = 0.;
        for (i, d) in v.prev_bumper_pen.into_iter().enumerate().skip(4) {
            if d <= 0. {
                continue;
            }
            assert!(d <= 2.);
            let k = 1.22 * weight;
            roof += (k * f64::from(d) + 3. * (mass * k).sqrt() * rate(d, self.corners[i]))
                .clamp(0., 6. * weight);
        }
        self.wheels = v.prev_wheel_comp;
        self.corners = v.prev_bumper_pen;
        for (i, sample) in [s.wheel_n, s.roof_n].into_iter().enumerate() {
            self.peak[i] = self.peak[i].max(sample);
            self.error = self.error.max((f64::from(sample) - [wheel, roof][i]).abs());
        }
        if tick == end + 1 {
            println!(
                "loads {start}..{end} peak {:?} max error {} N",
                self.peak, self.error
            );
            assert_eq!(self.peak, expected);
            assert!(self.error < 1.);
        }
    }
}
