use super::{
    wave64::parked_session,
    wave66::{deck, triangle},
    wave73::dual_gate,
    wave74::{query, rocket},
    wave75::{assert_clean, score, stage, transfer},
    *,
};
use crate::{FIXED_DT, PlayerCommand, VehicleInput, world::make_mesh_collider};

const BASE: Vec3 = Vec3::new(180., 12., 180.);

#[test]
fn wave76_tight_gap() {
    let mut sim = parked_session();
    deck(&mut sim.world, BASE, Quat::IDENTITY);
    let car = &mut sim.vehicles[0];
    let hi = car.spec.bbox_max;
    let lo = car.spec.bbox_min;
    let gap = hi.y - lo.y - 0.05;
    let raised = hi.y - 0.08;
    let mut min_floor = f32::INFINITY;
    let mut min_roof = f32::INFINITY;
    car.reset_at(
        BASE + Vec3::Y * hi.y,
        Quat::from_rotation_z(std::f32::consts::PI),
    );
    let mut reference = car.clone();
    let mut blocked = 0;
    for tick in 1..=700 {
        if tick == 330 {
            deck(&mut sim.world, BASE + Vec3::Y * gap, Quat::IDENTITY);
            sim.world.mesh_colliders[1].is_support = false;
        }
        if tick == 480 {
            // Leave the ceiling low enough that the springs alone would
            // raise the roof through it, even after the car has settled.
            sim.world.mesh_colliders.pop();
            deck(&mut sim.world, BASE + Vec3::Y * raised, Quat::IDENTITY);
            sim.world.mesh_colliders[1].is_support = false;
        }
        // Compare against the same roof springs with no attempted flip.
        // The resting suspension compresses even without an obstruction.
        if tick < 480 {
            crate::step_vehicle(
                &mut reference,
                VehicleInput::default(),
                &sim.world,
                FIXED_DT,
            );
        }
        sim.step(FIXED_DT, &PlayerCommand::default());
        let v = &sim.vehicles[0];
        if (330..480).contains(&tick) {
            assert_eq!(v.position, reference.position);
            assert_eq!(v.rotation, reference.rotation);
            assert_eq!(v.prev_bumper_pen, reference.prev_bumper_pen);
            if v.bot_overturned_timer > 4.5 {
                blocked += 1;
            }
            assert!(v.overturned && v.up().y < -0.99, "flipped {tick}");
            for x in [lo.x, hi.x] {
                for z in [lo.z, hi.z] {
                    let top = v.position - BASE + v.rotation * Vec3::new(x, lo.y, z);
                    assert!(top.y < gap, "top {top:?}");
                }
            }
        }
        if tick >= 480 {
            assert!(v.up().y > 0.99 && !v.overturned && v.bot_overturned_timer == 0.);
            for x in [lo.x, hi.x] {
                for z in [lo.z, hi.z] {
                    let corner = |y| (v.position - BASE + v.rotation * Vec3::new(x, y, z)).y;
                    min_floor = min_floor.min(corner(lo.y));
                    min_roof = min_roof.min(raised - corner(hi.y));
                }
            }
            assert!(
                min_floor >= 0. && min_roof >= 0.,
                "{tick} {min_floor} {min_roof}"
            );
        }
    }
    println!(
        "blocked {blocked} gap {gap} raised {raised} min floor {min_floor} min roof {min_roof}"
    );
    assert_eq!(blocked, 120);
    assert_eq!(sim.vehicles[0].prev_wheel_on_prop, [true; 4]);
}

#[test]
fn wave76_driving_overhang() {
    for moving in [false, true] {
        let mut sim = parked_session();
        deck(&mut sim.world, BASE, Quat::IDENTITY);
        if moving {
            let mut leaf = dual_gate().0.world.gates.remove(0);
            leaf.position = BASE;
            leaf.open_progress = 1.;
            leaf.hold_timer = Some(0.);
            sim.world.gates.push(leaf);
        }
        let v = &mut sim.vehicles[0];
        sim.player_control = ControlMode::InVehicle(v.id);
        v.occupied = true;
        v.is_player = true;
        v.reset_at(BASE - Vec3::Z * 8., Quat::IDENTITY);
        v.velocity.z = 12.;
        let hi = v.spec.bbox_max;
        let lo = v.spec.bbox_min;
        let mut minimum = f32::INFINITY;
        let mut contacts = 0;
        let mut last = v.position;
        let command = PlayerCommand {
            vehicle: VehicleInput {
                throttle: 0.41,
                ..Default::default()
            },
            ..Default::default()
        };
        for tick in 0..135 {
            // Gates toggle solidity at 40%. Move the test mesh as well
            // to model a downward stroke that continues after activation.
            let y = if moving {
                1.49 + 0.18 * sim.world.gates[0].open_progress
            } else {
                1.55
            };
            let height = |x: f32, z: f32| y + 0.035 * x - 0.012 * z;
            let [a, b, c, d] = [(-0.24, -3.), (-0.24, 3.), (0.24, 3.), (0.24, -3.)]
                .map(|(x, z)| BASE + Vec3::new(x, height(x, z), z));
            let was_active = !moving || sim.world.mesh_colliders.get(1).is_some_and(|m| m.active);
            let mut leaf = make_mesh_collider(
                Some(7),
                "leaf".into(),
                false,
                vec![triangle(a, b, c), triangle(c, d, a)],
                vec![],
            )
            .unwrap();
            leaf.active = was_active;
            sim.world.mesh_colliders.truncate(1);
            sim.world.mesh_colliders.push(leaf);
            sim.step(FIXED_DT, &command);
            let v = &sim.vehicles[0];
            let delta = v.position - last;
            last = v.position;
            assert!(
                delta.z > 0.14 && delta.y.abs() < 0.06 && delta.x.abs() < 1e-4,
                "{tick} {delta:?}"
            );
            assert!(v.grounded && v.up().y > 0.99 && v.velocity.z > 11.9);
            if !sim.world.mesh_colliders[1].active {
                continue;
            }
            // The car pitches about X. Each beam edge cuts both lateral
            // edges of the roof. Clip that segment to the beam's Z range.
            let mut clearance = f32::INFINITY;
            for x in [-0.24, 0.24] {
                let [back, front] = [lo.z, hi.z].map(|z| {
                    let [left, right] = [lo.x, hi.x]
                        .map(|xx| v.position - BASE + v.rotation * Vec3::new(xx, hi.y, z));
                    let t = (x - left.x) / (right.x - left.x);
                    assert!((0.0..1.).contains(&t));
                    left.lerp(right, t)
                });
                for z in [back.z.max(-3.), front.z.min(3.)] {
                    if (back.z..=front.z).contains(&z) && z.abs() <= 3. {
                        let p = back.lerp(front, (z - back.z) / (front.z - back.z));
                        clearance = clearance.min(height(x, z) - p.y);
                    }
                }
            }
            if !was_active {
                assert_eq!(tick, 50);
                assert!(clearance < 0.001);
            }
            minimum = minimum.min(clearance);
            if clearance < 0.002 {
                contacts += 1;
            }
            assert!(clearance >= 0., "{moving} {tick} {clearance}");
        }
        println!("moving {moving} minimum {minimum} contacts {contacts}");
        assert!(contacts >= 10 && last.z > BASE.z + 5.7);
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave76_shared_victim() {
    for splash_first in [false, true] {
        for reverse in [false, true] {
            let Some(mut sim) = super::wave72::t17_takeover() else {
                return;
            };
            let (victim, launcher) = stage(&mut sim, 4.);
            let rt = sim.mission_runtime.as_ref().unwrap();
            let [user, old, groove, guard] =
                ["USER", "USERcar", "Groove", "Bronco1"].map(|s| rt.object_id(s).unwrap());
            let bronco = rt.vehicle_handle(&sim.vehicles[victim]).unwrap();
            let first = rocket(&mut sim, launcher, if splash_first { 0 } else { victim });
            transfer(&mut sim, launcher);
            let second = rocket(&mut sim, launcher, if splash_first { victim } else { 0 });
            let p = sim.projectiles.last_mut().unwrap();
            p.velocity *= 1.08;
            p.max_speed *= 1.08;
            sim.vehicles[victim].armor = 2700.;
            sim.vehicles[victim].internal = 300.;
            // Shot type and processing order vary independently. Neither
            // hit alone can exhaust the 3000 points of armor and internal HP.
            let mut order = [(first, groove, "Groove", 1), (second, guard, "Bronco1", 2)];
            let mut damage = if splash_first {
                [1309.9303, 2600.]
            } else {
                [2600., 1310.3235]
            };
            if reverse {
                sim.projectiles.reverse();
                order.reverse();
                damage.reverse();
            }
            let target = sim.vehicles[victim].id;
            let source = sim.vehicles[launcher].id;
            for tick in 3..=27 {
                sim.step(FIXED_DT, &PlayerCommand::default());
                let rt = sim.mission_runtime.as_ref().unwrap();
                for (id, actor, _, team) in order {
                    assert_eq!(sim.projectiles.iter().any(|p| p.id == id), tick < 27);
                    assert_eq!(
                        rt.projectile_sources.get(&id).map(|s| (s.actor, s.team)),
                        (tick < 27).then_some((actor, team))
                    );
                }
                if tick < 27 {
                    assert_eq!(score(&sim, launcher), (0, 0, 2));
                    assert_eq!(
                        (sim.vehicles[victim].armor, sim.vehicles[victim].internal),
                        (2700., 300.)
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
                        assert_eq!(*attacker_id, source);
                        hits.push((*damage, rt.hit_actor(i), rt.firing_team(i)));
                    }
                    SimEvent::VehicleDestroyed {
                        target_id,
                        attacker_id,
                        ..
                    } => {
                        assert_eq!((*target_id, *attacker_id), (target, Some(source)));
                        deaths.push((rt.hit_actor(i), rt.firing_team(i)));
                    }
                    _ => {}
                }
            }
            assert_eq!(
                hits,
                [
                    (damage[0], Some(order[0].2), Some(order[0].3)),
                    (damage[1], Some(order[1].2), Some(order[1].3))
                ]
            );
            assert_eq!(
                hits[0].0 + hits[1].0,
                if splash_first { 3909.9302 } else { 3910.3235 }
            );
            assert_eq!(deaths, [(Some(order[1].2), Some(order[1].3))]);
            assert!(sim.vehicles[victim].destroyed && !sim.vehicles[0].destroyed);
            assert!(rt.projectile_sources.is_empty());
            assert_eq!(
                score(&sim, launcher),
                if reverse { (-1, 0, 2) } else { (1, 1, 2) }
            );
            assert_eq!(
                sim.mode_runtime.team_scores,
                if reverse {
                    [0, -1, 0, 0, 0]
                } else {
                    [0, 0, 1, 0, 0]
                }
            );
            // The later, fatal hit overwrites both controller sources.
            for subject in [user, bronco] {
                assert_eq!(query(&mut sim, "whoShot", subject), order[1].1);
                assert_eq!(query(&mut sim, "whoAttacked", subject), order[1].1);
            }
            assert_clean(&mut sim, &[first, second], [user, bronco, old]);
        }
    }
}

#[test]
fn wave76_occupied_doors() {
    const N: usize = 16;
    let (mut sim, gate, right, forward, uphill) = dual_gate();
    for leaf in &mut sim.world.gates {
        leaf.open_progress = 0.8;
        leaf.hold_timer = Some(0.);
    }
    let rt = sim.mission_runtime.as_mut().unwrap();
    let walkers = std::array::from_fn::<_, N, _>(|j| {
        let id = rt.script.objects.len() as i32;
        let name = format!("walker{id}");
        let sign = if j % 2 == 0 { 1. } else { -1. };
        let x = if j % 4 < 2 { 0.02 } else { 5.8 };
        let lane = gate + right * x;
        rt.script.objects.push(name.clone());
        rt.actor_orders
            .insert(name, ActorOrder::Goto(lane + uphill * (sign * 9.)));
        rt.pedestrians.insert(
            id,
            PedestrianState {
                // The gates in this test are timed for this pace.
                jog_speed: 6.84,
                position: lane - uphill * (sign * (2.5 - 0.04 * (j / 4) as f32)),
                velocity: forward * (sign * 6.84),
                ..Default::default()
            },
        );
        (id, lane, sign)
    });
    let mut work = 0;
    let mut peak = 0;
    let mut searches = 0;
    let mut changes = vec![];
    let mut previous = None;
    let mut crossed = [false; N];
    for tick in 0..500 {
        if tick == 33 {
            let rt = sim.mission_runtime.as_mut().unwrap();
            for (id, lane, sign) in walkers {
                let p = &rt.pedestrians[&id];
                let d = (p.position - lane).dot(forward) * sign;
                assert!((p.position - lane).dot(right).abs() < 0.01);
                assert!(p.velocity.dot(forward) * sign > 6.);
                assert!((0.01..0.54).contains(&d));
                rt.actor_orders.insert(
                    rt.script.objects[id as usize].clone(),
                    ActorOrder::Goto(lane - uphill * (sign * 9.)),
                );
            }
        }
        if tick == 150 {
            for leaf in &mut sim.world.gates {
                leaf.hold_timer = Some(10.);
            }
        }
        sim.step(FIXED_DT, &PlayerCommand::default());
        let closed = sim.world.mesh_colliders[1].active;
        assert_eq!(closed, sim.world.mesh_colliders[2].active);
        if previous != Some(closed) {
            changes.push((tick, closed));
            previous = Some(closed);
        }
        let rt = sim.mission_runtime.as_ref().unwrap();
        let mut arrived = 0;
        let mut expanded = 0;
        let mut n = 0;
        for (j, (id, lane, sign)) in walkers.into_iter().enumerate() {
            let p = &rt.pedestrians[&id];
            let d = (p.position - lane).dot(forward) * sign;
            if closed {
                assert!(d >= 0.54995, "{tick} {id} {d}");
            }
            if tick >= 183 {
                if d < 0. && !crossed[j] {
                    let x = (p.position - gate).dot(right);
                    assert!(x.abs() <= 0.6 || (4.8..7.2).contains(&x));
                    crossed[j] = true;
                }
                assert!(!crossed[j] || d < 0.);
            }
            assert!(p.grounded);
            if p.position.distance(lane - uphill * (sign * 9.)) < 1.6 {
                arrived += 1;
            }
            n += p.searches;
            expanded += p.expanded;
        }
        peak = peak.max(expanded - work);
        assert!(n - searches <= 1 && peak <= 16770);
        searches = n;
        work = expanded;
        if tick > 150 && arrived == N {
            println!("arrived {tick} {changes:?} work {work} peak {peak} searches {searches}");
            assert!(crossed.into_iter().all(|done| done));
            assert_eq!((tick, work, peak, searches), (490, 129423, 4230, 64));
            assert_eq!(changes, [(0, false), (33, true), (183, false)]);
            return;
        }
    }
    panic!("stalled {changes:?}");
}
