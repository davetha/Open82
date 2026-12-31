use super::{
    wave79::{BASE, bunker_chain_at, interval, x_radius},
    *,
};
use crate::{ChassisLocomotion, FIXED_DT};

fn overlaps(a: &VehicleState, b: &VehicleState) -> bool {
    crate::vehicle::resolve_vehicle_pair(&mut a.clone(), &mut b.clone()).is_some()
}

pub(super) fn two_anchors(base: Vec3, slack: f32) -> (crate::SimSession, f32, f32, f32) {
    let mut sim = bunker_chain_at(8, base);
    let mut car = sim.vehicles[0].clone();
    let width = 2. * (car.spec.half_width - 0.06);
    let length = 2. * (car.spec.half_length - 0.12);
    // The last car presses against the opposite anchor. Include
    // the full X projection of the rolled fifth car in the budget.
    let span: f32 = sim.vehicles[1..].iter().map(|v| 2. * x_radius(v)).sum();
    let end = base + Vec3::X * (span + width + slack);
    sim.vehicles[8].position = end - Vec3::X * (width - 0.2);
    car.id = 10;
    car.position = end;
    sim.vehicles.push(car.clone());
    let yaw = Quat::from_rotation_y(0.42);
    let junction = sim.vehicles[4].position + Vec3::Z * (length * 0.5);
    for i in 0..2 {
        car.id = 11 + i;
        car.spec.locomotion = ChassisLocomotion::Wheeled;
        car.spec.mass_kg = [1400., 900.][i as usize];
        car.reset_at(
            junction + yaw * Vec3::Z * (length * 0.5 + (length - 0.2) * i as f32),
            yaw,
        );
        car.velocity = yaw * Vec3::NEG_Z * 4.;
        sim.vehicles.push(car.clone());
    }
    assert!(overlaps(&sim.vehicles[4], &sim.vehicles[10]));
    assert!(overlaps(&sim.vehicles[10], &sim.vehicles[11]));
    (sim, span, width, length)
}

#[test]
fn wave80_two_anchors() {
    for slack in [0.02, 0.002, -0.02] {
        for reverse in [false, true] {
            let (mut sim, span, width, length) = two_anchors(BASE, slack);
            let end = sim.vehicles[9].position;
            if reverse {
                sim.vehicles.reverse();
            }
            sim.resolve_vehicle_collisions(FIXED_DT);
            if reverse {
                sim.vehicles.reverse();
            }
            assert_eq!(sim.vehicles[0].position, BASE);
            assert_eq!(sim.vehicles[9].position, end);
            let gaps = sim.vehicles[..10]
                .windows(2)
                .map(|p| interval(&p[1]).0 - interval(&p[0]).1)
                .collect::<Vec<_>>();
            let mut residual = vec![];
            for (i, a) in sim.vehicles.iter().enumerate() {
                for b in &sim.vehicles[i + 1..] {
                    if overlaps(a, b) {
                        residual.push((a.id, b.id));
                    }
                }
            }
            for i in [0, 9] {
                assert_eq!(sim.vehicles[i].velocity, Vec3::ZERO);
            }
            // The row stays abreast, so its nine signed gaps must add
            // up to the free space between the two bunker faces.
            let available = interval(&sim.vehicles[9]).0 - interval(&sim.vehicles[0]).1;
            assert!((gaps.iter().sum::<f32>() - (available - span)).abs() < 0.00001);
            for v in &sim.vehicles[1..9] {
                assert!((v.position.z - BASE.z).abs() < length * 0.5);
                let (lo, hi) = (v.spec.bbox_min, v.spec.bbox_max);
                for x in [lo.x, hi.x] {
                    let point = |y| v.position - BASE + v.rotation * Vec3::new(x, y, 0.);
                    let top = point(hi.y);
                    assert!(point(lo.y).y >= 0. && top.y <= hi.y + 0.02 - 0.006 * top.x);
                }
            }
            println!(
                "span {span} width {width} slack {slack} reverse {reverse} gaps {gaps:?} residual {residual:?}"
            );
            if available < span {
                assert!(slack < 0. && !residual.is_empty());
                assert!(residual.iter().all(|&(_, b)| b <= 10));
                continue;
            }
            assert!(slack > 0. && gaps.iter().all(|&gap| gap >= 0.));
            assert!(residual.is_empty());
            let solved = sim.vehicles.clone();
            sim.resolve_vehicle_collisions(FIXED_DT);
            for (a, b) in sim.vehicles.iter().zip(solved) {
                assert_eq!(a.position, b.position);
                assert_eq!(a.velocity, b.velocity);
                assert_eq!(a.angular_velocity, b.angular_velocity);
            }
        }
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave80_t17_separate_attackers() {
    use super::{
        wave67::{actor, shot},
        wave73::command,
        wave74::query,
        wave75::{assert_clean, score, stage},
    };
    use crate::{PlayerCommand, WeaponClass};
    let Some(base) = super::wave72::t17_takeover() else {
        return;
    };
    for held in [false, true] {
        for reverse in [false, true] {
            let mut sim = base.clone();
            let (loan, groove) = stage(&mut sim, 12.);
            let ufo = actor(&sim, "ALEXUFO");
            let rt = sim.mission_runtime.as_ref().unwrap();
            let [user, old, guard, ally, alien] =
                ["USER", "USERcar", "Bronco1", "Groove", "ALEXUFO"]
                    .map(|s| rt.object_id(s).unwrap());
            let borrowed = rt.vehicle_handle(&sim.vehicles[loan]).unwrap();
            command(&mut sim, "exitVehicle", &[user]);
            if held {
                let ped = sim
                    .mission_runtime
                    .as_mut()
                    .unwrap()
                    .pedestrians
                    .get_mut(&guard)
                    .unwrap();
                ped.position = sim.vehicles[0].position - Vec3::X * 2.5;
                ped.yaw = std::f32::consts::FRAC_PI_2;
                command(&mut sim, "enterVehicle", &[guard, old]);
                assert_eq!(query(&mut sim, "getVehicle", guard), old);
            }
            assert_eq!(sim.player_control, ControlMode::OnFoot);
            assert!(!sim.user_invincible());
            let car = sim.vehicles[0].position;
            let pos = car - Vec3::X * 16.;
            sim.pedestrian.position = pos.with_y(sim.world.sample_ground(pos).height);
            sim.vehicles[0].armor = if held { 1000. } else { 100. };
            sim.vehicles[0].internal = 100.;
            let mut body = shot(
                sim.pedestrian.position + Vec3::Y * 0.95,
                Vec3::Z * 10.,
                WeaponClass::Slug,
                400.,
            );
            body.owner_vehicle_id = sim.vehicles[ufo].id;
            let mut chassis = shot(car + Vec3::Y * 0.9, Vec3::Z * 10., WeaponClass::Slug, 300.);
            chassis.id += 1;
            chassis.owner_vehicle_id = sim.vehicles[groove].id;
            sim.projectiles.extend([body, chassis]);
            if reverse {
                sim.projectiles.reverse();
            }
            sim.step(FIXED_DT, &PlayerCommand::default());
            let deaths = sim
                .events
                .iter()
                .filter_map(|e| {
                    if let SimEvent::VehicleDestroyed {
                        target_id,
                        attacker_id,
                        ..
                    } = e
                    {
                        Some((*target_id, *attacker_id))
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            println!(
                "held {held} reverse {reverse} deaths {deaths:?} teams {:?} attacks {:?}",
                sim.mode_runtime.team_scores,
                sim.recent_mission_attacks()
            );
            assert_eq!(
                deaths,
                [(
                    sim.vehicles[0].id,
                    Some(sim.vehicles[if held { ufo } else { groove }].id)
                )]
            );
            assert_eq!(
                sim.mode_runtime
                    .scores
                    .iter()
                    .map(|r| r.deaths)
                    .sum::<u32>(),
                1
            );
            assert_eq!(
                sim.mode_runtime
                    .scores
                    .iter()
                    .find(|r| r.vehicle_id == sim.vehicles[0].id)
                    .unwrap()
                    .deaths,
                1
            );
            assert_eq!(sim.player_vehicle_index(), (!held).then_some(0));
            assert_eq!(sim.pedestrian.health, 100.);
            assert_eq!(sim.vehicles[0].is_player, !held);
            assert!(sim.vehicles[0].occupied && sim.vehicles[0].is_active());
            assert_eq!(
                sim.vehicles.iter().filter(|v| v.is_player).count(),
                usize::from(!held)
            );
            assert_eq!(
                query(&mut sim, "getVehicle", user),
                if held { -1 } else { old }
            );
            assert_eq!(
                query(&mut sim, "getVehicle", guard),
                if held { old } else { -1 }
            );
            assert_eq!(query(&mut sim, "getVehicle", borrowed), -1);
            if held {
                assert_eq!(sim.vehicles[0].armor, 700.);
                assert!(sim.vehicles[0].position.distance(car) < 0.1);
                assert!(sim.pedestrian.position.distance(pos) > 1.);
            }
            for builtin in ["whoShot", "whoAttacked"] {
                assert_eq!(query(&mut sim, builtin, user), alien);
                assert_eq!(query(&mut sim, builtin, old), ally);
                assert_eq!(
                    query(&mut sim, builtin, guard),
                    if held { ally } else { -1 }
                );
                assert_eq!(query(&mut sim, builtin, borrowed), -1);
            }
            let check = |sim: &crate::SimSession| {
                let n = i32::from(held);
                assert_eq!(score(sim, 0), (0, 0, 1 + n));
                assert_eq!(score(sim, groove), (1 - n, (1 - n) as u32, 1));
                assert_eq!(score(sim, ufo), (n, n as u32, 2));
                assert_eq!(sim.mode_runtime.team_scores, [0, 1 - n, n, 0, 0]);
            };
            check(&sim);
            assert_clean(&mut sim, &[600, 601], [user, old, guard]);
            check(&sim);
        }
    }
}
