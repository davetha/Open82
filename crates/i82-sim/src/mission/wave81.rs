use super::*;
use crate::{FIXED_DT, vehicle::resolve_vehicle_pair};

// The chassis origin is stored as f32. Keep the rotated offset and the two
// projected faces local until after selecting the next representable origin.
fn faces(v: &VehicleState) -> (f64, f64) {
    let center = f64::from((v.rotation * v.spec.bbox_center).x);
    let radius = f64::from((v.rotation * Vec3::X).x.abs()) * f64::from(v.spec.half_width - 0.06)
        + f64::from(v.up().x.abs()) * f64::from(v.spec.bbox_max.y - v.spec.bbox_min.y) * 0.5;
    (center - radius, center + radius)
}

#[test]
fn wave81_two_anchors() {
    let base = Vec3::new(4044., 12., 4053.);
    for i in 1..=20 {
        let slack = i as f32 * 0.00025;
        for reverse in [false, true] {
            let (mut sim, _, _, length) = super::wave80::two_anchors(base, slack);
            let end = sim.vehicles[9].position;
            let mut minimum = base.x;
            for pair in sim.vehicles[..10].windows(2) {
                let bound = f64::from(minimum) + faces(&pair[0]).1 - faces(&pair[1]).0;
                minimum = bound as f32;
                if f64::from(minimum) < bound {
                    minimum = minimum.next_up();
                }
                assert!(f64::from(minimum.next_down()) < bound && f64::from(minimum) >= bound);
            }
            if reverse {
                sim.vehicles.reverse();
            }
            sim.resolve_vehicle_collisions(FIXED_DT);
            if reverse {
                sim.vehicles.reverse();
            }
            assert_eq!(sim.vehicles[0].position, base);
            assert_eq!(sim.vehicles[9].position, end);
            let gaps = sim.vehicles[..10]
                .windows(2)
                .map(|p| {
                    (f64::from(p[1].position.x - p[0].position.x) + faces(&p[1]).0 - faces(&p[0]).1)
                        * 1000.
                })
                .collect::<Vec<_>>();
            let mut residual = vec![];
            for (j, a) in sim.vehicles.iter().enumerate() {
                for b in &sim.vehicles[j + 1..] {
                    if resolve_vehicle_pair(&mut a.clone(), &mut b.clone()).is_some() {
                        residual.push((a.id, b.id));
                    }
                }
            }
            for v in &sim.vehicles[1..9] {
                assert!((v.position.z - base.z).abs() < length * 0.5);
                let (lo, hi) = (v.spec.bbox_min, v.spec.bbox_max);
                for x in [lo.x, hi.x] {
                    let point = |y| v.position - base + v.rotation * Vec3::new(x, y, 0.);
                    let top = point(hi.y);
                    assert!(point(lo.y).y >= 0. && top.y <= hi.y + 0.02 - 0.006 * top.x);
                }
            }
            let extra = (end.x - minimum) / (base.x.next_up() - base.x);
            assert_eq!(end.x >= minimum, i >= 4);
            for anchor in [0, 9] {
                assert_eq!(sim.vehicles[anchor].velocity, Vec3::ZERO);
            }
            println!(
                "i {i} rev {reverse} min {minimum:.9} end {:.9} extra {extra} gaps {gaps:.6?} residual {residual:?}",
                end.x
            );
            if end.x < minimum {
                assert!(gaps.iter().any(|&gap| gap < 0.) && !residual.is_empty());
                assert!(residual.iter().all(|&(a, b)| a + 1 == b && b <= 10));
                continue;
            }
            assert!(gaps.iter().all(|&gap| gap >= 0.) && residual.is_empty());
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
fn wave81_t17_borrowed() {
    use super::{
        wave67::{actor, shot},
        wave73::command,
        wave74::{is_dead, query},
        wave75::{score, stage},
    };
    use crate::{PlayerCommand, WeaponClass};
    let Some(base) = super::wave72::t17_takeover() else {
        return;
    };
    #[derive(Debug, PartialEq, Clone, Copy)]
    enum Case {
        Held,
        EmptyBronco,
        GuardAboard,
        UserAboard,
    }
    use Case::*;
    for case in [Held, EmptyBronco, GuardAboard, UserAboard] {
        for reverse in [false, true] {
            // Aboard USER and the Bronco die from the same shot.
            if case == UserAboard && reverse {
                continue;
            }
            let mut sim = base.clone();
            let (loan, groove) = stage(&mut sim, 12.);
            let ufo = actor(&sim, "ALEXUFO");
            let rt = sim.mission_runtime.as_ref().unwrap();
            let [user, old, guard, ally, alien] =
                ["USER", "USERcar", "Bronco1", "Groove", "ALEXUFO"]
                    .map(|s| rt.object_id(s).unwrap());
            let borrowed = rt.vehicle_handle(&sim.vehicles[loan]).unwrap();
            let target = if case == Held { 0 } else { loan };
            if case != UserAboard {
                command(&mut sim, "exitVehicle", &[user]);
                let seat = if case == GuardAboard { loan } else { 0 };
                let ped = sim
                    .mission_runtime
                    .as_mut()
                    .unwrap()
                    .pedestrians
                    .get_mut(&guard)
                    .unwrap();
                ped.position = sim.vehicles[seat].position - Vec3::X * 2.5;
                ped.yaw = std::f32::consts::FRAC_PI_2;
                command(
                    &mut sim,
                    "enterVehicle",
                    &[guard, if seat == 0 { old } else { borrowed }],
                );
                assert_eq!(
                    query(&mut sim, "getVehicle", guard),
                    if seat == 0 { old } else { borrowed }
                );
                let pos = sim.vehicles[0].position + Vec3::X * 16.;
                sim.pedestrian.position = pos.with_y(sim.world.sample_ground(pos).height);
                let mut body = shot(
                    sim.pedestrian.position + Vec3::Y * 0.95,
                    Vec3::Z * 10.,
                    WeaponClass::Slug,
                    400.,
                );
                body.owner_vehicle_id = sim.vehicles[ufo].id;
                sim.projectiles.push(body);
            }
            sim.vehicles[target].armor = if case == Held { 1000. } else { 100. };
            sim.vehicles[target].internal = 100.;
            let mut chassis = shot(
                sim.vehicles[target].position + Vec3::Y * 0.9,
                Vec3::Z * 10.,
                WeaponClass::Slug,
                300.,
            );
            chassis.id += 1;
            chassis.owner_vehicle_id = sim.vehicles[groove].id;
            sim.projectiles.push(chassis);
            if reverse {
                sim.projectiles.reverse();
            }
            let subjects = [user, old, guard, borrowed];
            let home = sim.world.user_spawn.as_ref().unwrap().position;
            let ground = sim.world.sample_ground(home).height;
            let on_foot = case != UserAboard;
            let in_loan = !on_foot;
            let fell_at = sim.pedestrian.position;
            let loan_id = sim.vehicles[loan].id;
            let impact = sim.vehicles[loan].position;
            sim.step(FIXED_DT, &PlayerCommand::default());
            let deaths = sim
                .events
                .iter()
                .filter_map(|e| match e {
                    SimEvent::VehicleDestroyed {
                        target_id,
                        attacker_id,
                        ..
                    } => Some((*target_id, *attacker_id)),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let mut expected = vec![];
            if case != Held {
                expected.push((loan_id, Some(sim.vehicles[groove].id)));
            }
            if !in_loan {
                expected.push((sim.vehicles[0].id, Some(sim.vehicles[ufo].id)));
            }
            assert_eq!(deaths, expected);
            let check_scores = |sim: &crate::SimSession| {
                let rows = &sim.mode_runtime.scores;
                assert_eq!(
                    rows.iter().map(|r| r.deaths).sum::<u32>(),
                    expected.len() as u32
                );
                for (id, _) in &expected {
                    assert_eq!(rows.iter().find(|r| r.vehicle_id == *id).unwrap().deaths, 1);
                }
                let g = match case {
                    Held => 0,
                    UserAboard => -1,
                    _ => 1,
                };
                let a = i32::from(!in_loan);
                assert_eq!(score(sim, groove), (g, u32::from(g > 0), 1));
                assert_eq!(score(sim, ufo), (a, a as u32, 2));
                assert_eq!(sim.mode_runtime.team_scores, [0, g, a, 0, 0]);
            };
            check_scores(&sim);
            let handles = match case {
                Held | EmptyBronco => [-1, old, old, -1],
                GuardAboard => [-1; 4],
                UserAboard => [-1; 4],
            };
            let attackers = match case {
                Held => [alien, ally, ally, -1],
                EmptyBronco => [alien, -1, -1, ally],
                GuardAboard => [alien, -1, ally, ally],
                // The evicted guard still stands beside the car that blows up.
                UserAboard => [ally, -1, ally, ally],
            };
            assert_eq!(
                subjects.map(|id| query(&mut sim, "getVehicle", id)),
                handles
            );
            for name in ["whoShot", "whoAttacked"] {
                assert_eq!(subjects.map(|id| query(&mut sim, name, id)), attackers);
            }
            assert_eq!(
                subjects.map(|id| is_dead(&mut sim, id)),
                [
                    true,
                    false,
                    matches!(case, GuardAboard | UserAboard),
                    case != Held
                ]
            );
            assert_eq!(sim.vehicles[loan].destroyed, case != Held);
            assert_eq!(
                sim.vehicles[loan].occupied,
                matches!(case, GuardAboard | UserAboard)
            );
            assert!(!sim.vehicles[0].is_player);
            assert_eq!(
                sim.vehicles[0].mission_driver.as_deref(),
                matches!(case, Held | EmptyBronco).then_some("Bronco1")
            );
            assert_eq!(
                sim.vehicles[loan].mission_driver.as_deref(),
                (case == GuardAboard).then_some("Bronco1")
            );
            if case == Held {
                assert_eq!(sim.vehicles[0].armor, 700.);
            }
            if in_loan {
                // t17 has no arena spawn points. Death aboard leaves the
                // driver in the wreck for VM death checks until manual reset.
                assert!(sim.world.spawn_points.is_empty());
                assert!(sim.player_position().distance(impact) < 0.1);
                sim.respawn_player_vehicle();
            }
            if on_foot {
                // The body stays where it fell until the script ends the mission.
                assert!(sim.player_position().distance(fell_at) < 1.);
                assert_eq!(sim.pedestrian.health, 0.);
            } else {
                assert_eq!(sim.player_position(), home.with_y(ground + 0.08));
                assert_eq!(sim.pedestrian.health, 100.);
            }
            assert_eq!(
                sim.vehicles.iter().filter(|v| v.is_player).count(),
                usize::from(!on_foot)
            );
            let live = if in_loan {
                [borrowed, -1, -1, borrowed]
            } else {
                handles
            };
            println!(
                "{case:?} reverse {reverse} deaths {deaths:?} handles {handles:?} attackers {attackers:?} respawn {:?} {:?}",
                sim.player_control,
                sim.player_position()
            );
            for _ in 0..20 {
                sim.step(FIXED_DT, &PlayerCommand::default());
                assert_eq!(subjects.map(|id| query(&mut sim, "getVehicle", id)), live);
                assert_eq!(
                    subjects.map(|id| is_dead(&mut sim, id)),
                    [
                        on_foot,
                        false,
                        matches!(case, GuardAboard | UserAboard),
                        matches!(case, GuardAboard | EmptyBronco)
                    ]
                );
                for name in ["whoShot", "whoAttacked"] {
                    assert_eq!(subjects.map(|id| query(&mut sim, name, id)), attackers);
                }
                assert!(sim.recent_mission_attacks().is_empty());
                check_scores(&sim);
            }
        }
    }
}
