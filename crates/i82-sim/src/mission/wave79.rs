use super::{
    wave64::parked_session,
    wave66::{deck, triangle},
    wave73::command,
    wave74::{query, rocket},
    wave75::{assert_clean, score, stage, transfer},
    *,
};
use crate::{ChassisLocomotion, FIXED_DT, PlayerCommand, world::make_mesh_collider};

pub(super) const BASE: Vec3 = Vec3::new(180., 12., 180.);

pub(super) fn bunker_chain(count: usize) -> crate::SimSession {
    bunker_chain_at(count, BASE)
}

pub(super) fn bunker_chain_at(count: usize, base: Vec3) -> crate::SimSession {
    let mut sim = parked_session();
    deck(&mut sim.world, base + Vec3::X * 8., Quat::IDENTITY);
    let mut car = sim.vehicles.pop().unwrap();
    let width = 2. * (car.spec.half_width - 0.06);
    let hi = car.spec.bbox_max;
    let roof = |x: f32| hi.y + 0.02 - x * 0.006;
    let [a, b, c, d] = [(-2., -4.), (-2., 4.), (24., 4.), (24., -4.)]
        .map(|(x, z)| base + Vec3::new(x, roof(x), z));
    sim.world.mesh_colliders.push(
        make_mesh_collider(
            None,
            "taper".into(),
            false,
            vec![triangle(a, b, c), triangle(c, d, a)],
            vec![],
        )
        .unwrap(),
    );
    for i in 0..=count {
        car.id = i as u32 + 1;
        let rot = if i == 1 + count / 2 {
            Quat::from_rotation_z(0.08)
        } else {
            Quat::IDENTITY
        };
        car.reset_at(base + Vec3::X * (i as f32 * (width - 0.2)), rot);
        car.spec.locomotion = if i == 0 {
            ChassisLocomotion::TurretBunker
        } else {
            ChassisLocomotion::Wheeled
        };
        car.spec.mass_kg = [900., 2400., 1400.][i % 3];
        car.velocity.x = -(i as f32);
        sim.vehicles.push(car.clone());
    }
    sim
}

pub(super) fn interval(v: &VehicleState) -> (f32, f32) {
    let center = (v.position - BASE + v.rotation * v.spec.bbox_center).x;
    let r = x_radius(v);
    (center - r, center + r)
}

pub(super) fn x_radius(v: &VehicleState) -> f32 {
    (v.rotation * Vec3::X).x.abs() * (v.spec.half_width - 0.06)
        + v.up().x.abs() * (v.spec.bbox_max.y - v.spec.bbox_min.y) * 0.5
}

#[test]
fn wave79_bunker_chain() {
    for count in 4..=8 {
        for reverse in [false, true] {
            // A stationary bunker followed by 4-8 wheeled cars. Each
            // neighbour starts 200 mm inside its nominal contact width.
            let mut sim = bunker_chain(count);
            let car = &sim.vehicles[0];
            let (lo, hi) = (car.spec.bbox_min, car.spec.bbox_max);
            let roof = |x: f32| hi.y + 0.02 - x * 0.006;
            if reverse {
                sim.vehicles.reverse();
            }
            sim.resolve_vehicle_collisions(FIXED_DT);
            if reverse {
                sim.vehicles.reverse();
            }
            assert_eq!(sim.vehicles[0].position, BASE);
            assert_eq!(sim.vehicles[0].velocity, Vec3::ZERO);
            // Roll only. Roof height varies in X, so both vertical
            // clearances attain their minima at an end of the X interval.
            let mut floor = f32::INFINITY;
            let mut clearance = f32::INFINITY;
            for v in &sim.vehicles[1..] {
                for x in [lo.x, hi.x] {
                    let point = |y| v.position - BASE + v.rotation * Vec3::new(x, y, 0.);
                    floor = floor.min(point(lo.y).y);
                    let top = point(hi.y);
                    clearance = clearance.min(roof(top.x) - top.y);
                }
            }
            // Independent X projection of the inset hulls, including the
            // tilted chassis' vertical extent. Also run SAT again on copies.
            let gap = sim
                .vehicles
                .windows(2)
                .map(|p| interval(&p[1]).0 - interval(&p[0]).1)
                .fold(f32::INFINITY, f32::min);
            let residual = sim
                .vehicles
                .windows(2)
                .filter(|p| {
                    crate::vehicle::resolve_vehicle_pair(&mut p[0].clone(), &mut p[1].clone())
                        .is_some()
                })
                .count();
            println!(
                "cars {count} reverse {reverse} gap {gap} residual {residual} floor {floor} roof {clearance}"
            );
            assert_eq!(residual, 0);
            assert!(gap >= 0. && floor >= 0. && (0.00045..0.00055).contains(&clearance));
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
fn wave79_t17_shared_victim() {
    let Some(mut sim) = super::wave72::t17_takeover() else {
        return;
    };
    let (loan, launcher) = stage(&mut sim, 12.);
    let rt = sim.mission_runtime.as_ref().unwrap();
    let [user, old, groove] = ["USER", "USERcar", "Groove"].map(|s| rt.object_id(s).unwrap());
    let bronco = rt.vehicle_handle(&sim.vehicles[loan]).unwrap();
    let shot = rocket(&mut sim, launcher, 0);
    transfer(&mut sim, launcher);
    command(&mut sim, "exitVehicle", &[user]);
    let victim = sim.vehicles[0].id;
    sim.vehicles[0].armor = 100.;
    sim.vehicles[0].internal = 100.;
    for _ in 4..31 {
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert!(sim.projectiles.iter().any(|p| p.id == shot));
    }
    assert_eq!(sim.player_control, ControlMode::OnFoot);
    assert!(!sim.user_invincible());
    assert_eq!(sim.pedestrian.health, 100.);
    assert_eq!(sim.vehicles[0].team, 0);
    assert_eq!(query(&mut sim, "getVehicle", user), -1);
    assert_eq!(score(&sim, launcher), (0, 0, 2));
    // A high-HP copy measures the pedestrian's two blasts independently
    // of the immediate respawn that restores 100 HP on the lethal path.
    sim.pedestrian.position = sim.vehicles[0].position + Vec3::X * 1.5;
    let mut control = sim.clone();
    control.pedestrian.health = 6000.;
    control.step(FIXED_DT, &PlayerCommand::default());
    let damage = 6000. - control.pedestrian.health;
    assert!(damage > sim.pedestrian.health);
    assert!(control.vehicles[0].destroyed);
    assert_eq!(control.player_control, ControlMode::OnFoot);
    assert_eq!(query(&mut control, "whoShot", user), -1);

    sim.step(FIXED_DT, &PlayerCommand::default());
    let deaths: Vec<_> = sim
        .events
        .iter()
        .enumerate()
        .filter_map(|(i, e)| match e {
            SimEvent::VehicleDestroyed {
                target_id,
                attacker_id,
                ..
            } => Some((i, *target_id, *attacker_id)),
            _ => None,
        })
        .collect();
    assert_eq!(deaths.len(), 1);
    let (index, target, attacker) = deaths[0];
    assert_eq!(
        (target, attacker),
        (victim, Some(sim.vehicles[launcher].id))
    );
    let rt = sim.mission_runtime.as_ref().unwrap();
    assert_eq!(
        (rt.hit_actor(index), rt.firing_team(index)),
        (Some("Groove"), Some(1))
    );
    assert!(!rt.projectile_sources.contains_key(&shot));
    assert_eq!(sim.player_control, ControlMode::InVehicle(victim));
    assert_eq!(sim.pedestrian.health, 100.);
    assert!(sim.vehicles[0].is_active() && sim.vehicles[0].occupied);
    assert_eq!(sim.vehicles.iter().filter(|v| v.is_player).count(), 1);
    assert_eq!(sim.vehicles[0].team, 1);
    assert_eq!(query(&mut sim, "getVehicle", user), old);
    assert_eq!(query(&mut sim, "getVehicle", bronco), -1);
    for builtin in ["whoShot", "whoAttacked"] {
        assert_eq!(query(&mut sim, builtin, old), groove);
        assert_eq!(query(&mut sim, builtin, user), -1);
        assert_eq!(query(&mut sim, builtin, bronco), -1);
    }
    println!(
        "tick 31 victim {victim} USER {user} USERcar {old} Bronco {bronco} Groove {groove} damage {damage}"
    );
    let check_scores = |sim: &crate::SimSession| {
        let row = sim
            .mode_runtime
            .scores
            .iter()
            .find(|r| r.vehicle_id == victim)
            .unwrap();
        assert_eq!(row.deaths, 1);
        assert_eq!(score(sim, 0), (0, 0, 1));
        assert_eq!(score(sim, launcher), (1, 1, 2));
        assert_eq!(sim.mode_runtime.team_scores, [0, 1, 0, 0, 0]);
    };
    check_scores(&sim);
    assert_clean(&mut sim, &[shot], [user, old, bronco]);
    check_scores(&sim);
    assert_eq!(query(&mut sim, "getVehicle", user), old);
    assert!(
        sim.mission_runtime
            .as_ref()
            .unwrap()
            .respawn_victim
            .is_none()
    );
}
