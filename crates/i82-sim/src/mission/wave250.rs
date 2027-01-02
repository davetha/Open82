//! Kill credit for running somebody over, kept score rows, teams in Scored, the bomb's target.

use super::ActorOrder;
use crate::{
    FIXED_DT, PlayerCommand, SimEvent, SimSession,
    modes::GameMode,
    pedestrian::{ControlMode, PedestrianInput, PedestrianState},
    weapons::{Projectile, WeaponClass},
};
use glam::{Quat, Vec3};

fn load(mode: GameMode) -> SimSession {
    crate::tests::load_test_session_mode("m10", mode, false).unwrap()
}

fn join(sim: &mut SimSession, id: u32, name: &str) {
    let at = sim.vehicles[0].position + Vec3::X * 60.;
    sim.upsert_remote_peer_state(
        id,
        name.into(),
        2,
        "litstock.vdf".into(),
        None,
        at,
        Quat::IDENTITY,
        Vec3::ZERO,
        false,
        false,
        at,
        0.,
        Vec3::ZERO,
        true,
    );
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn the_driver_gets_the_kill_when_the_landing_is_fatal() {
    for (thrower, want) in [(Some(2), Some(2)), (None, None)] {
        let mut sim = load(GameMode::KillFest);
        sim.vehicles.truncate(2);
        sim.vehicle_weapons.truncate(2);
        sim.vehicle_specials.truncate(2);
        sim.vehicles[1].position += Vec3::X * 300.;
        sim.player_control = ControlMode::OnFoot;
        let at = sim.vehicles[0].position + Vec3::new(8., 3., 0.);
        sim.pedestrian = PedestrianState {
            position: at,
            grounded: false,
            thrown_by: thrower,
            fall_origin: Some(at.y + 2000.),
            ..Default::default()
        };
        let killer = (0..400).find_map(|_| {
            let events = sim.step(FIXED_DT, &PlayerCommand::default());
            events.iter().find_map(|e| match e {
                SimEvent::VehicleDestroyed {
                    attacker_id,
                    on_foot: true,
                    ..
                } => Some(*attacker_id),
                _ => None,
            })
        });
        assert_eq!(killer, Some(want));
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn a_protected_person_survives_the_throw() {
    let sim = load(GameMode::KillFest);
    for protected in [false, true] {
        let at = sim.vehicles[0].position + Vec3::new(8., 3., 0.);
        let mut ped = PedestrianState {
            position: at,
            grounded: false,
            protected,
            fall_origin: Some(at.y + 2000.),
            ..Default::default()
        };
        for _ in 0..400 {
            ped.step(PedestrianInput::default(), &sim.world, FIXED_DT);
        }
        assert!(ped.grounded);
        assert_eq!(ped.health > 0., protected);
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn a_player_who_left_stays_on_the_sheet() {
    let mut sim = load(GameMode::KillFest);
    sim.set_local_peer_id(Some(7));
    join(&mut sim, 9, "Skeeter");
    join(&mut sim, 11, "Newcomer");
    let rows = &mut sim.mode_runtime.scores;
    rows.iter_mut().find(|r| r.vehicle_id == 9).unwrap().kills = 3;
    sim.remove_remote_vehicle(9);
    sim.remove_remote_vehicle(11);
    let left: Vec<_> = sim
        .mode_runtime
        .scores
        .iter()
        .filter(|r| r.disconnected)
        .map(|r| (r.vehicle_id, r.kills))
        .collect();
    assert_eq!(left, [(9, 3)]);

    // Somebody who joins later hears of them from the host, and a return revives the row.
    let mut late = load(GameMode::KillFest);
    late.set_local_peer_id(Some(12));
    late.apply_departed_player(9, "Skeeter", "Lightning", 2);
    late.apply_departed_player(12, "Me", "Lightning", 2);
    let gone: Vec<_> = late
        .mode_runtime
        .scores
        .iter()
        .filter(|r| r.disconnected)
        .map(|r| r.vehicle_id)
        .collect();
    assert_eq!(gone, [9]);
    join(&mut late, 9, "Skeeter");
    assert!(late.mode_runtime.scores.iter().all(|r| !r.disconnected));
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn a_returning_player_keeps_the_score_under_a_new_id() {
    let mut sim = load(GameMode::KillFest);
    sim.set_local_peer_id(Some(7));
    join(&mut sim, 9, "Skeeter");
    let rows = &mut sim.mode_runtime.scores;
    rows.iter_mut().find(|r| r.vehicle_id == 9).unwrap().kills = 3;
    sim.remove_remote_vehicle(9);
    sim.resume_player(9, 15);
    join(&mut sim, 15, "Skeeter");
    let rows = sim.mode_runtime.scores.iter();
    let theirs: Vec<_> = rows
        .filter(|r| r.player_name == "Skeeter")
        .map(|r| (r.vehicle_id, r.kills, r.disconnected))
        .collect();
    assert_eq!(theirs, [(15, 3, false)]);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn scored_can_be_played_in_teams() {
    let mut sim = load(GameMode::Scored);
    sim.set_team_count(2);
    assert_eq!(sim.mode_runtime.team_count, 2);
    sim.set_game_mode(GameMode::HotPotato);
    assert_eq!(sim.mode_runtime.team_count, 0);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn the_bomb_holder_keeps_one_victim_for_five_seconds() {
    let mut sim = load(GameMode::HotPotato);
    assert!(sim.vehicles.len() >= 3);
    let holder = sim.vehicles[0].id;
    let potato = sim.mode_runtime.potato.as_mut().unwrap();
    potato.carrier_vehicle_id = Some(holder);
    potato.giveback_timers.clear();
    potato.target = None;
    let at = sim.vehicles[0].position;
    let place = |sim: &mut SimSession, near: usize, far: usize| {
        sim.vehicles[near].position = at + Vec3::X * 30.;
        sim.vehicles[far].position = at + Vec3::X * 90.;
    };
    for other in 3..sim.vehicles.len() {
        sim.vehicles[other].position = at + Vec3::Z * 400.;
    }
    place(&mut sim, 1, 2);
    sim.step(FIXED_DT, &PlayerCommand::default());
    let (first, second) = (sim.vehicles[1].id, sim.vehicles[2].id);
    let target = |sim: &SimSession| sim.mode_runtime.potato.as_ref().unwrap().target.unwrap().0;
    assert_eq!(target(&sim), first);
    for _ in 0..80 {
        place(&mut sim, 2, 1);
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    assert_eq!(target(&sim), first);
    for _ in 0..340 {
        place(&mut sim, 2, 1);
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    assert_eq!(target(&sim), second);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn every_bunker_can_be_targeted() {
    for (level, count) in [("t14", 42), ("t24", 0)] {
        let sim = crate::tests::load_test_session_mode(level, GameMode::KillFest, true).unwrap();
        let rt = sim.mission_runtime.as_ref().unwrap();
        let guns: Vec<_> = rt.targetable_bunkers().map(|v| v.id).collect();
        for id in sim.world.bunker_colliders.keys() {
            assert!(guns.contains(id), "{level}: bunker {id:#x} has no handle");
        }
        assert!(guns.len() >= count);
    }
}

fn bot_on_its_roof() -> (SimSession, usize) {
    let mut sim = load(GameMode::KillFest);
    sim.bots_enabled = true;
    for _ in 0..40 {
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    let vi = (1..sim.vehicles.len())
        .find(|&i| sim.vehicles[i].occupied && sim.vehicles[i].regen.is_none())
        .expect("a bot");
    sim.vehicles.truncate(vi + 1);
    sim.vehicle_weapons.truncate(vi + 1);
    sim.vehicle_specials.truncate(vi + 1);
    let at = sim.vehicles[0].position + Vec3::X * 25.;
    let ground = sim.world.sample_ground(at).height;
    let car = &mut sim.vehicles[vi];
    let top = car.spec.bbox_max.y;
    car.reset_at(
        at.with_y(ground + top),
        Quat::from_rotation_z(std::f32::consts::PI),
    );
    (sim, vi)
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn a_bot_walks_back_to_its_car_once_that_stands_on_its_wheels() {
    let (mut sim, vi) = bot_on_its_roof();
    sim.step(FIXED_DT, &PlayerCommand::default());
    sim.step(FIXED_DT, &PlayerCommand::default());
    assert!(!sim.vehicles[vi].occupied);
    for _ in 0..1000 {
        sim.step(FIXED_DT, &PlayerCommand::default());
        if sim.vehicles[vi].occupied {
            break;
        }
    }
    assert!(sim.vehicles[vi].occupied && sim.vehicles[vi].up().y > 0.5);
    assert!(sim.bots_on_foot.is_empty() && sim.remote_pedestrians.is_empty());
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn a_bot_climbs_out_of_an_overturned_car_and_counts_as_a_kill_on_foot() {
    let (mut sim, vi) = bot_on_its_roof();
    let (me, bot) = (sim.vehicles[0].id, sim.vehicles[vi].id);
    // Nothing to drive: both cars are broken.
    for car in &mut sim.vehicles {
        car.internal_damage.transmission = 1.;
    }
    sim.step(FIXED_DT, &PlayerCommand::default());
    sim.step(FIXED_DT, &PlayerCommand::default());
    assert!(!sim.vehicles[vi].occupied);
    assert_eq!(sim.remote_pedestrians.len(), 1);
    assert_eq!(sim.remote_pedestrians[0].peer_id, bot);
    // The driver stands beside the car, not in it or in the air.
    let ped = &sim.bots_on_foot[0].ped;
    let high = ped.position.y - sim.world.sample_ground(ped.position).height;
    assert!(
        ped.grounded && high.abs() < 0.2 && ped.velocity.y.abs() < 1.,
        "{high}"
    );
    let mut shots = 0;
    for _ in 0..320 {
        sim.step(FIXED_DT, &PlayerCommand::default());
        let fired = |e: &&SimEvent| matches!(e, SimEvent::WeaponFired { vehicle_id, .. } if *vehicle_id == bot);
        shots += sim.events.iter().filter(fired).count();
    }
    assert!(shots > 0, "{shots} shots");
    assert!(!sim.vehicles[vi].occupied && sim.vehicles[vi].regen.is_none());

    let kills = |sim: &SimSession, id| {
        let row = sim.mode_runtime.scores.iter().find(|r| r.vehicle_id == id);
        row.map_or(0, |r| r.kills)
    };
    let before = kills(&sim, me);
    sim.bots_on_foot[0].ped.health = 1.;
    let at = sim.bots_on_foot[0].ped.position + Vec3::Y * 0.95;
    let shot = sim.next_id;
    sim.next_id += 1;
    sim.projectiles.push(crate::weapons::Projectile::handgun(
        shot,
        me,
        at - Vec3::X * 3.,
        Vec3::X,
    ));
    for _ in 0..40 {
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    assert!(!sim.bots_on_foot.iter().any(|b| b.alive()));
    assert_eq!(kills(&sim, me), before + 1);
    // Look at it when it comes back: after that it drives on.
    let back = (0..800).any(|_| {
        sim.step(FIXED_DT, &PlayerCommand::default());
        sim.vehicles[vi].occupied
    });
    assert!(back && sim.vehicles[vi].engine_running && sim.vehicles[vi].up().y > 0.5);
    assert!(sim.bots_on_foot.is_empty() && sim.remote_pedestrians.is_empty());
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn a_bot_on_foot_takes_the_nearest_empty_car() {
    let (mut sim, vi) = bot_on_its_roof();
    let bot = sim.vehicles[vi].id;
    let name = sim.vehicles[vi].driver_name.clone();
    let mut spare = sim.vehicles[0].clone();
    spare.id = 99;
    spare.is_player = false;
    spare.occupied = false;
    let at = sim.vehicles[vi].position + Vec3::X * 12.;
    spare.reset_at(
        at.with_y(sim.world.sample_ground(at).height + 0.5),
        Quat::IDENTITY,
    );
    sim.vehicles.push(spare);
    sim.vehicle_weapons.push(sim.vehicle_weapons[0].clone());
    sim.vehicle_specials.push(sim.vehicle_specials[0].clone());
    for _ in 0..800 {
        sim.step(FIXED_DT, &PlayerCommand::default());
        if sim.vehicles[vi].occupied && sim.vehicles[vi].up().y > 0.5 {
            break;
        }
    }
    let car = &sim.vehicles[vi];
    assert!(car.occupied && car.id == bot && car.driver_name == name);
    assert!(car.up().y > 0.5, "the bot drives the spare car");
    assert!(sim.vehicles[vi + 1].id == 99 && !sim.vehicles[vi + 1].occupied);
    assert!(sim.bots_on_foot.is_empty() && sim.remote_pedestrians.is_empty());
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn a_host_bot_walks_for_everyone_and_dies_by_a_guest() {
    const GUEST: u32 = 102;
    let game = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
    let vfs = i82_vfs::LocalDirProvider::open(game).unwrap();
    let mut host = load(GameMode::KillFest);
    host.set_local_peer_id(Some(101));
    join(&mut host, GUEST, "Guest");
    host.set_mp_ai_config(1, 1, true, &vfs);
    for _ in 0..10 {
        host.step(FIXED_DT, &PlayerCommand::default());
    }
    let bot = host.mp_bot_poses()[0].peer_id;
    assert!(host.mp_bot_poses()[0].walker.is_none());
    let vi = host.vehicles.iter().position(|v| v.id == bot).unwrap();
    let at = host.vehicles[0].position + Vec3::X * 25.;
    let ground = host.world.sample_ground(at).height;
    let car = &mut host.vehicles[vi];
    let top = car.spec.bbox_max.y;
    car.reset_at(
        at.with_y(ground + top),
        Quat::from_rotation_z(std::f32::consts::PI),
    );
    for _ in 0..3 {
        host.step(FIXED_DT, &PlayerCommand::default());
    }
    assert!(!host.vehicles[vi].occupied);
    let walker = host.mp_bot_poses()[0].walker.clone().expect("on foot");
    assert!(Vec3::from(walker.pos).distance(host.vehicles[vi].position) < 6.);
    assert_eq!(host.remote_pedestrians.len(), 1);

    host.apply_remote_bot_damage(bot, GUEST, 100_000., None, true);
    let row = |id| {
        let rows = &host.mode_runtime.scores;
        rows.iter().find(|r| r.vehicle_id == id).unwrap().clone()
    };
    assert_eq!((row(GUEST).kills, row(bot).deaths), (1, 1));
    assert!(!host.vehicles[vi].destroyed, "the car took the shot");
    for _ in 0..900 {
        host.step(FIXED_DT, &PlayerCommand::default());
        if host.vehicles[vi].occupied {
            break;
        }
    }
    assert!(host.vehicles[vi].occupied && host.mp_bot_poses()[0].walker.is_none());
    assert!(host.remote_pedestrians.is_empty());
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave330_a_manned_gun_is_targeted_and_followed_by_a_missile() {
    let mut sim = crate::tests::load_test_session_mode("t14", GameMode::KillFest, true).unwrap();
    let rt = sim.mission_runtime.as_ref().unwrap();
    let gun = (rt.targetable_bunkers().next()).expect("a gun").clone();
    let pivot = rt.gun_pivot(gun.id).unwrap();
    // Nobody else about, 100 m in front of the gun and facing it.
    sim.vehicles.truncate(1);
    sim.vehicle_weapons.truncate(1);
    for other in sim
        .mission_runtime
        .iter_mut()
        .flat_map(|rt| rt.bunkers_mut())
    {
        other.occupied = other.id == gun.id;
    }
    let car = &mut sim.vehicles[0];
    car.position = Vec3::new(pivot.x, pivot.y, pivot.z - 100.);
    car.rotation = Quat::IDENTITY;
    car.team = gun.team + 1;
    car.engine_running = true;
    assert!(sim.ensure_enemy_target());
    assert_eq!(sim.target_lock.targeted_vehicle_id, Some(gun.id));
    let aim = sim.aimed_at(gun.id).unwrap();
    assert_eq!(aim.position, pivot);

    let mut shot = Projectile::handgun(1, sim.vehicles[0].id, pivot - Vec3::Z * 100., Vec3::X);
    shot.class = WeaponClass::RadarMissile;
    shot.velocity = Vec3::new(40., 0., 40.);
    shot.max_speed = 80.;
    shot.target_vehicle_id = Some(gun.id);
    shot.flight.gun_at = Some(pivot);
    let miss = (0..240).fold(f32::MAX, |near, _| {
        crate::weapons::guide_missile(&mut shot, FIXED_DT, &mut sim.vehicles, &[]);
        shot.position += shot.velocity * FIXED_DT;
        near.min(shot.position.distance(pivot))
    });
    assert!(miss < 5., "missed by {miss} m");
}

/// 0x100b709d: a gun that was looked at stays "recent", so the key goes on to the next one.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave334_the_target_key_reaches_every_gun() {
    let mut sim = crate::tests::load_test_session_mode("t23", GameMode::KillFest, true).unwrap();
    let rt = sim.mission_runtime.as_ref().unwrap();
    let guns: Vec<_> = rt.targetable_bunkers().map(|g| g.position).collect();
    let near = |sim: &SimSession| {
        let rt = sim.mission_runtime.as_ref().unwrap();
        (rt.targetable_bunkers()
            .filter(|g| sim.player_target_valid(g)))
        .count()
    };
    let hold = |sim: &mut SimSession, gun: Vec3| {
        let i = sim.player_vehicle_index().unwrap();
        let at = (gun + Vec3::X * 20.).with_y(gun.y + 5.);
        sim.vehicles[i].position = at;
        sim.vehicles[i].velocity = Vec3::ZERO;
        sim.vehicles[i].cheat_invincible = true;
    };
    for v in &mut sim.vehicles[1..] {
        v.mission_hidden = true;
    }
    let in_reach = |sim: &mut SimSession, gun| {
        hold(sim, gun);
        near(sim)
    };
    let gun = guns[(0..guns.len())
        .max_by_key(|&i| in_reach(&mut sim, guns[i]))
        .unwrap()];
    let count = in_reach(&mut sim, gun).min(6);
    assert!(count > 2, "{count} guns");
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..count {
        sim.cycle_target(Some(false));
        seen.extend(sim.target_lock.targeted_vehicle_id);
        for _ in 0..4 * 80 {
            hold(&mut sim, gun);
            sim.step(FIXED_DT, &PlayerCommand::default());
        }
    }
    assert_eq!(seen.len(), count);
}

fn hide_from(sim: &mut SimSession, first: usize) {
    for v in &mut sim.vehicles[first..] {
        v.mission_hidden = true;
    }
}

fn shot(class: WeaponClass, owner: u32, position: Vec3, velocity: Vec3) -> Projectile {
    Projectile {
        id: 900_000,
        owner_vehicle_id: owner,
        class,
        position,
        velocity,
        max_speed: 5.,
        damage: 10.,
        splash_radius: 0.,
        remaining_life: 5.,
        target_vehicle_id: None,
        cosmetic: false,
        from_handgun: true,
        flight: Default::default(),
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave334_a_paint_cloud_grows_and_paints_every_car_in_it() {
    let mut sim = load(GameMode::KillFest);
    hide_from(&mut sim, 2);
    let at = sim.vehicles[0].position + Vec3::Y * 200.;
    let owner = sim.vehicles[1].id;
    let mut cloud = shot(WeaponClass::DropperPaint, owner, at, Vec3::NEG_Z * 8.);
    cloud.damage = 0.;
    sim.projectiles.push(cloud);
    let mut steps = 0;
    while !sim.projectiles.is_empty() {
        let middle = at + Vec3::new(0., 1.28, -12.8);
        // After two seconds the cloud is 2.9 m wide there; both cars wait inside it from then on.
        for (car, side) in sim.vehicles.iter_mut().zip([-2., 2.]) {
            let far = if steps < 160 { 50. } else { 0. };
            car.position = middle + Vec3::X * side + Vec3::Y * far;
            car.velocity = Vec3::ZERO;
        }
        sim.step(FIXED_DT, &PlayerCommand::default());
        steps += 1;
        if steps == 160 {
            assert!(sim.projectiles[0].position.distance(middle) < 0.02);
            assert!(
                sim.vehicles[..2]
                    .iter()
                    .all(|v| v.threats.paint_control_timer == 0.)
            );
        } else if steps == 162 {
            // Its own sprayer too.
            assert!(
                sim.vehicles[..2]
                    .iter()
                    .all(|v| v.threats.paint_control_timer > 7.8)
            );
        }
    }
    assert!((399..=401).contains(&steps), "{steps}");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave334_a_mine_breaks_what_stands_next_to_it() {
    use crate::weapons::{Hazard, HazardKind};
    let mut sim = crate::tests::load_test_session_mode("m07", GameMode::KillFest, false).unwrap();
    let tower = Vec3::new(892.716_9, 22.061_4, 779.868_4);
    // The tower's own origin is off to one side of its middle.
    let prop = |sim: &SimSession| {
        let far = |p: &&crate::world::BreakableProp| p.center.distance(tower);
        let p = (sim.world.breakables.iter())
            .min_by(|a, b| far(a).total_cmp(&far(b)))
            .unwrap();
        (p.broken, p.hp, far(&p))
    };
    assert!(!prop(&sim).0);
    sim.hazards.push(Hazard {
        source_driver: None,
        id: 900_000,
        owner_vehicle_id: 1,
        kind: HazardKind::ProximityMine,
        position: tower + Vec3::X * 9.375,
        radius: 3.,
        damage: 7500.,
        remaining_life: FIXED_DT * 0.5,
        arm_delay: 0.,
        fire_strip: Default::default(),
        mine_sensor_is_driver: false,
        cosmetic: false,
    });
    sim.step(FIXED_DT, &PlayerCommand::default());
    assert!(prop(&sim).0, "{:?}", prop(&sim));
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave334_a_bullet_stops_at_the_nearest_person_and_only_others_feel_the_blast() {
    let mut sim = load(GameMode::KillFest);
    hide_from(&mut sim, 1);
    let at = sim.vehicles[0].position + Vec3::Y * 200.;
    for (peer_id, x) in [(8, 2.), (9, 1.)] {
        sim.remote_pedestrians.push(crate::RemotePedestrian {
            peer_id,
            position: at + Vec3::X * x,
            ..Default::default()
        });
    }
    let fire = |sim: &mut SimSession, class, splash_radius| {
        let mut round = shot(class, 7, at + Vec3::Y, Vec3::X * 200.);
        round.splash_radius = splash_radius;
        sim.projectiles.push(round);
        sim.step(FIXED_DT, &PlayerCommand::default());
        (sim.events.iter())
            .filter_map(|e| match e {
                SimEvent::VehicleHit {
                    target_id, damage, ..
                } => Some((*target_id, *damage)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(fire(&mut sim, WeaponClass::Slug, 0.), [(9, 10.)]);
    let hits = fire(&mut sim, WeaponClass::Rocket, 6.);
    assert_eq!(hits.iter().map(|h| h.0).collect::<Vec<_>>(), [9, 8]);
    assert!(hits[0].1 == 10. && hits[1].1 < 10.);
}

/// The nav mesh of m03 lies up to nine metres under the ground at both bases.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave335_bots_find_their_way_over_a_sunken_nav_mesh() {
    let sim = crate::tests::load_test_session_mode("m03", GameMode::KillFest, false).unwrap();
    let world = &sim.world;
    for (x, z, tri) in [
        (526.403_7, 1232.199_3, 6314),
        (519.960_02, 1124.031_4, 5963),
        (530.435_97, 1157.985_4, 6084),
    ] {
        let at = Vec3::new(x, 10.4, z);
        assert_eq!(crate::ai::nav_triangle(world, at, None), Some(tri));
    }
    let goal = Vec3::new(1280.255_4, 12.5, 655.582_5);
    for (x, z) in [
        (471.111, 1127.111),
        (478.222, 1112.889),
        (520.889, 1224.889),
    ] {
        let mut bot = sim.vehicles[1].clone();
        bot.position = Vec3::new(x, 10.4, z);
        bot.velocity = Vec3::ZERO;
        bot.speed_mps = 0.;
        bot.bot_tactic = None;
        bot.bot_path_timer = 0.;
        crate::ai::refresh_bot_nav_path(&mut bot, Some(goal), false, world, FIXED_DT);
        let next = bot.bot_path[0] - bot.position;
        assert!(next.with_y(0.).length() > 3., "{next}");
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave336_tunnel_lamp_posts_are_poles() {
    let sim = crate::tests::load_test_session_mode("t09", GameMode::KillFest, true).unwrap();
    let world = &sim.world;
    let posts = (world.breakables.iter()).filter(|b| world.solid_poles.contains(&b.prop_id));
    assert_eq!(posts.filter(|b| b.max_hp == 15_000.).count(), 4);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave336_a_crash_sounds_from_where_the_cars_touch() {
    let mut sim = load(GameMode::KillFest);
    hide_from(&mut sim, 2);
    let at = sim.vehicles[0].position + Vec3::Y * 200.;
    for car in &mut sim.vehicles[..2] {
        car.rotation = Quat::IDENTITY;
        car.angular_velocity = Vec3::ZERO;
        car.velocity = Vec3::ZERO;
    }
    // The second car is twice as long, so the middle between the two is inside it.
    sim.vehicles[1].spec.half_length *= 2.;
    let front = |v: &crate::VehicleState, s: f32| v.spec.bbox_center.z + s * v.spec.half_length;
    let gap = front(&sim.vehicles[0], 1.) - front(&sim.vehicles[1], -1.);
    sim.vehicles[0].position = at;
    sim.vehicles[1].position = at + Vec3::Z * (gap - 0.3);
    sim.vehicles[0].velocity = Vec3::Z * 20.;
    let heard = (0..40).find_map(|_| {
        sim.step(FIXED_DT, &PlayerCommand::default());
        (sim.events.iter()).find_map(|e| match e {
            SimEvent::VehicleCollision { position, .. } => Some(position.z),
            _ => None,
        })
    });
    let heard = heard.expect("a crash");
    let [a, b] = [0, 1].map(|i| sim.vehicles[i].position.z);
    let touch = a + front(&sim.vehicles[0], 1.);
    assert!((heard - touch).abs() < 0.4, "{heard} against {touch}");
    assert!(((a + b) * 0.5 - touch).abs() > 0.5);
}

/// One gate lay on the side of the pit, which swallowed every driver who came by.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave337_race_gates_stay_out_of_the_pit() {
    let sim = crate::tests::load_test_session_mode("m06", GameMode::Race, false).unwrap();
    let gates = &sim.mode_runtime.race.as_ref().unwrap().checkpoints;
    assert!(gates.len() >= 5);
    for gate in gates {
        let ground = sim.world.sample_ground(*gate);
        assert!(gate.y > 40. && ground.normal.y > 0.97, "{gate}");
    }
}

/// A car at walking pace pushes a walker ahead of it; only a faster one throws (0x10095d07).
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave338_a_slow_car_pushes_a_walker_along() {
    use crate::pedestrian::PedestrianState;
    let mut sim = crate::tests::load_test_session_mode("m10", GameMode::KillFest, false).unwrap();
    let mut car = sim.vehicles.remove(0);
    (car.occupied, car.rotation) = (true, Quat::IDENTITY);
    car.velocity = Vec3::Z * 1.25;
    let mut ped = PedestrianState {
        position: car.position + Vec3::new(0., -0.6, car.spec.bbox_max.z + 0.1),
        ..Default::default()
    };
    ped.car_impact(&mut car);
    let pushed = ped.velocity.length();
    assert!((3.3..3.7).contains(&pushed) && ped.grounded, "{pushed}");
}

/// A driver in a canyon, with no car near and nobody to shoot at, starts again after a while.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave339_a_stranded_driver_gives_up() {
    let (mut sim, vi) = bot_on_its_roof();
    sim.step(FIXED_DT, &PlayerCommand::default());
    sim.step(FIXED_DT, &PlayerCommand::default());
    for car in &mut sim.vehicles {
        car.internal_damage.transmission = 1.;
    }
    sim.vehicles[0].mission_hidden = true;
    sim.vehicles[0].occupied = false;
    assert!(sim.bots_on_foot[0].alive());
    let seconds = (1..=80 * 60)
        .find(|_| {
            sim.step(FIXED_DT, &PlayerCommand::default());
            sim.vehicles[vi].occupied
        })
        .map(|ticks| ticks / 80);
    assert!(seconds.is_some_and(|s| s >= 45), "{seconds:?}");
}

/// A dead walker still belongs to the team, so its trout stays at the base (0x10031760), and
/// what they carried falls where they lie.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave339_a_trout_stays_home_while_its_only_owner_lies_dead_on_foot() {
    use crate::modes::{FootActor, ModeRuntime};
    let sim = crate::tests::load_test_session_mode("m10", GameMode::CaptureTheTrout, false);
    let sim = sim.unwrap();
    let mut cars = vec![sim.vehicles[0].clone()];
    (cars[0].team, cars[0].occupied) = (0, false);
    let zones = &sim.world.trout_zones;
    let (own, theirs) = (zones[0].team, zones[1].team);
    let mut ctt = ModeRuntime::new(GameMode::CaptureTheTrout, &sim.world, &cars);
    let body = Vec3::new(50., 3., 60.);
    for trout in &mut ctt.trouts {
        trout.at_home = trout.team == own;
        if trout.team == theirs {
            trout.carrier_vehicle_id = Some(cars[0].id);
        }
    }
    let dead = FootActor {
        id: cars[0].id,
        team: own,
        position: body,
        alive: false,
    };
    let mut events = vec![];
    for _ in 0..80 * 6 {
        ctt.step_with_pedestrians(FIXED_DT, &sim.world, &mut cars, &[dead], None, &mut events);
    }
    let of = |team| ctt.trouts.iter().find(|t| t.team == team).unwrap();
    assert!(of(own).at_home);
    assert!(of(theirs).carrier_vehicle_id.is_none());
    assert!((of(theirs).position - body).with_y(0.).length() < 1.);
}

/// mpotat.slc PC 3463: the bomb's victim drives on until an enemy came within 150 m.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave340_a_potato_target_runs_only_from_near_enemies() {
    for (gap, runs) in [(220., false), (100., true)] {
        let mut sim = load(GameMode::HotPotato);
        sim.bots_enabled = true;
        let at = sim.vehicles[1].position;
        let holder = sim.vehicles[0].id;
        for (i, car) in sim.vehicles.iter_mut().enumerate() {
            car.mission_hidden = i > 1;
            car.occupied = i < 2;
        }
        sim.vehicles[0].position = at + Vec3::X * gap;
        let potato = sim.mode_runtime.potato.as_mut().unwrap();
        potato.carrier_vehicle_id = Some(holder);
        potato.giveback_timers.clear();
        potato.target = None;
        for _ in 0..3 {
            sim.step(FIXED_DT, &PlayerCommand::default());
        }
        let (goal, fire) = crate::modes::compute_bot_goal(
            &sim.vehicles[1],
            &sim.vehicles,
            &sim.mode_runtime,
            &sim.world,
        );
        assert_eq!((goal.is_some(), !fire), (true, runs), "{gap} m");
    }
}

/// 0x1006a45a: with a dead engine the light switch is all there is to hear.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave340_the_light_switch_clicks_with_the_engine_off() {
    let mut sim = load(GameMode::KillFest);
    for (running, clicks) in [(true, 0), (false, 1)] {
        sim.vehicles[0].engine_running = running;
        sim.click_dead_light_switch();
        sim.step(FIXED_DT, &PlayerCommand::default());
        let heard = sim
            .events
            .iter()
            .filter(|e| matches!(e, SimEvent::GateSound { sound, .. } if sound == "bswitchn.wav"));
        assert_eq!(heard.count(), clicks);
    }
}

/// 0x1004f55f: between the bursts of a bunker its laser still opens up once it points at somebody.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave340_a_bunker_laser_fires_by_itself() {
    let mut sim = crate::tests::load_test_session_mode("t14", GameMode::KillFest, true).unwrap();
    let rt = sim.mission_runtime.as_mut().unwrap();
    let named = |rt: &super::MissionRuntime, name: &str| {
        let mut names = rt.script.objects.iter();
        names.position(|s| s.eq_ignore_ascii_case(name)).unwrap()
    };
    let (id, user) = (named(rt, "t21") as i32, named(rt, "user"));
    rt.threads.clear();
    (rt.actor_orders).insert("t21".into(), ActorOrder::Guard(Vec3::ZERO));
    let gun = rt.artillery.get_mut(&id).unwrap();
    (gun.enabled, gun.guard_target) = (true, Some(user));
    (gun.rate, gun.speed, gun.skill) = (0.4, 0.4, 0.4);
    gun.next_burst = f32::MAX;
    let ahead = gun.position + gun.shooter.forward() * 70.;
    let y = sim.world.sample_ground(ahead + Vec3::Y * 20.).height + 1.;
    let (mut laser, mut other) = (0, 0);
    for _ in 0..800 {
        sim.vehicles[0].position = ahead.with_y(y);
        sim.vehicles[0].velocity = Vec3::ZERO;
        sim.step(FIXED_DT, &PlayerCommand::default());
        for e in &sim.events {
            match e {
                SimEvent::WeaponFired {
                    class: WeaponClass::Laser,
                    ..
                } => laser += 1,
                SimEvent::WeaponFired { .. } => other += 1,
                _ => {}
            }
        }
    }
    assert!(laser > 40 && other == 0, "{laser} {other}");
}

/// 0x10068469: the potato's victim blows up like any other car, after the win is counted.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave344_a_potato_blast_hits_the_neighbours_once() {
    for remote in [false, true] {
        let mut sim = load(GameMode::HotPotato);
        sim.vehicles[0].engine_running = false;
        for (i, car) in sim.vehicles.iter_mut().enumerate().skip(1) {
            car.position += Vec3::X * 200. * i as f32;
        }
        let mut holder = sim.vehicles[1].id;
        if remote {
            sim.set_local_peer_id(Some(1));
            sim.mp_is_host = true;
            join(&mut sim, 9, "Skeeter");
            holder = 9;
        }
        sim.step(FIXED_DT, &PlayerCommand::default());
        let near = sim.vehicles[0].position + Vec3::X * 4.5;
        let car = sim.vehicles.iter_mut().find(|v| v.id == holder).unwrap();
        car.position = near;
        let potato = sim.mode_runtime.potato.as_mut().unwrap();
        (potato.carrier_vehicle_id, potato.timer) = (Some(holder), 0.001);
        let mut hits = vec![];
        for _ in 0..40 {
            hits.extend(
                sim.step(FIXED_DT, &PlayerCommand::default())
                    .into_iter()
                    .filter_map(|e| match e {
                        SimEvent::VehicleHit {
                            target_id: 1,
                            damage,
                            ..
                        } if damage > 500. => Some(damage),
                        _ => None,
                    }),
            );
        }
        let me = (sim.mode_runtime.scores.iter())
            .find(|r| r.vehicle_id == 1)
            .unwrap();
        assert_eq!(me.wins, 1, "{remote}");
        // A remote holder's own game sends us the blast.
        assert_eq!(hits.len(), usize::from(!remote), "{hits:?}");
        assert!(hits.iter().all(|d| (1400. ..1800.).contains(d)), "{hits:?}");
    }
}

/// 0x10060b3d: a scripted car stands on its tyres and drives along the slope.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave344_a_teleport_seats_the_car_on_the_slope() {
    let mut sim = crate::tests::load_test_session_mode("t01", GameMode::KillFest, true).unwrap();
    let at = sim.vehicles[0].position;
    let (at, n) = (0..4000)
        .map(|i| at + Vec3::new((i % 64) as f32 * 8. - 256., 0., (i / 64) as f32 * 8. - 256.))
        .map(|p| {
            let g = sim.world.sample_ground(p + Vec3::Y * 50.);
            (p.with_y(g.height + 2.), g.normal)
        })
        .find(|(_, n)| (0.9..0.97).contains(&n.y) && n.z.abs() > 0.2)
        .unwrap();
    let car = &mut sim.vehicles[0];
    (car.armor, car.gear) = (77., 2);
    car.teleport(&sim.world, at, 0., 9.);
    assert!((car.velocity.length() - 9.).abs() < 1e-3);
    assert!(car.velocity.dot(n).abs() < 1e-3 && car.velocity.y.abs() > 1.);
    assert!(car.forward().dot(car.velocity) > 8.99);
    assert!((car.position.y - at.y + 2.).abs() < 1.5);
    assert_eq!((car.armor, car.gear), (77., 2));
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave344_a_returning_racer_keeps_the_lap_times() {
    let mut sim = load(GameMode::Race);
    sim.set_local_peer_id(Some(7));
    join(&mut sim, 9, "Skeeter");
    let rows = &mut sim.mode_runtime.scores;
    rows.iter_mut().find(|r| r.vehicle_id == 9).unwrap().laps = 1;
    let race = sim.mode_runtime.race.as_mut().unwrap();
    race.completed_lap_secs.insert(9, 60.);
    sim.remove_remote_vehicle(9);
    sim.resume_player(9, 15);
    let race = sim.mode_runtime.race.as_ref().unwrap();
    assert_eq!(race.completed_lap_secs.get(&15), Some(&60.));
    assert!(!race.completed_lap_secs.contains_key(&9));
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave344_only_the_holder_sees_the_fuse_and_the_verdict_spares_a_walker() {
    let mut sim = load(GameMode::HotPotato);
    let other = sim.vehicles[1].id;
    for (holder, seen) in [(1, true), (other, false)] {
        sim.mode_runtime.potato.as_mut().unwrap().carrier_vehicle_id = Some(holder);
        assert_eq!(sim.hud_snapshot().potato_timer.is_some(), seen);
    }
    sim.player_control = ControlMode::OnFoot;
    assert!(!sim.user_invincible());
    sim.mode_runtime.match_over = true;
    assert!(sim.user_invincible());
}

/// 0x100f03b7: an online match does not roll the same places every time.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave345_an_online_match_rolls_its_own_respawn_places() {
    let mut sim = load(GameMode::KillFest);
    sim.set_local_peer_id(Some(7));
    sim.shuffle_starts(1234);
    assert_eq!(sim.spawn_rng, 1234);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave347_a_bot_with_points_keeps_its_team_when_somebody_joins() {
    let mut sim = load(GameMode::CaptureTheTrout);
    sim.set_local_peer_id(Some(7));
    sim.set_mp_ai_config(2, 1, true, &i82_vfs::MemoryOverlayProvider::new());
    let teams = |sim: &SimSession| -> Vec<(u32, i32)> {
        let bots = sim.vehicles.iter().filter(|v| sim.is_host_bot(v.id));
        bots.map(|v| (v.id, v.team)).collect()
    };
    let before = teams(&sim);
    assert_eq!(before.len(), 2);
    for row in &mut sim.mode_runtime.scores {
        row.catches = u32::from(row.vehicle_id >= 1000);
    }
    join(&mut sim, 9, "Skeeter");
    assert_eq!(teams(&sim), before);
    // Without points one of them makes up for three against one, and only one.
    for row in &mut sim.mode_runtime.scores {
        row.catches = 0;
    }
    join(&mut sim, 10, "Bravo");
    join(&mut sim, 11, "Charlie");
    let size = |team| sim.vehicles.iter().filter(|v| v.team == team).count();
    assert!(size(1).abs_diff(size(2)) <= 1, "{:?}", teams(&sim));
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave347_a_guest_waits_for_the_result_and_old_rows_go() {
    let mut sim = load(GameMode::KillFest);
    sim.set_local_peer_id(Some(12));
    sim.apply_departed_player(9, "Skeeter", "Lightning", 2);
    let host_row = (12, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0);
    let sync = |sim: &mut SimSession, over| {
        sim.apply_authoritative_mode_sync([0; 5], &[], None, 0., over, Some(50.), &[host_row]);
    };
    sync(&mut sim, false);
    assert!(sim.mode_runtime.scores.iter().all(|r| !r.disconnected));
    sim.mode_runtime.time_limit_sec = 50.;
    for _ in 0..80 {
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    assert!(!sim.mode_runtime.match_over);
    sync(&mut sim, true);
    assert!(sim.mode_runtime.match_over);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave347_a_wreck_comes_to_rest() {
    let mut sim = load(GameMode::KillFest);
    let at = sim.vehicles[0].position + sim.vehicles[0].forward() * 15.;
    let ground = sim.world.sample_ground(at).height;
    let car = &mut sim.vehicles[1];
    car.reset_at(at.with_y(ground + 0.3), Quat::IDENTITY);
    (car.destroyed, car.respawn_timer) = (true, 1e6);
    for _ in 0..20 * 80 {
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    let start = sim.vehicles[1].position;
    for _ in 0..10 * 80 {
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    assert!(sim.vehicles[1].destroyed);
    assert!(sim.vehicles[1].position.distance(start) < 0.01);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave350_a_walking_bot_outlives_its_host_and_changes_sides_whole() {
    const BOT: u32 = crate::FIRST_BOT_ID;
    let game = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
    let vfs = i82_vfs::LocalDirProvider::open(game).unwrap();
    let mut guest = load(GameMode::KillFest);
    guest.set_local_peer_id(Some(102));
    guest.set_mp_ai_config(1, 1, false, &vfs);
    let at = guest.vehicles[0].position + Vec3::X * 25.;
    let feet = (at + Vec3::Z * 4.).with_y(guest.world.sample_ground(at + Vec3::Z * 4.).height);
    guest.upsert_remote_peer_state(
        BOT,
        "Bot".into(),
        1,
        "litstock.vdf".into(),
        None,
        at.with_y(guest.world.sample_ground(at).height + 1.),
        Quat::from_rotation_z(std::f32::consts::PI),
        Vec3::ZERO,
        false,
        true,
        feet,
        0.5,
        Vec3::ZERO,
        true,
    );
    guest.set_mp_ai_config(1, 1, true, &vfs);
    for _ in 0..3 {
        guest.step(FIXED_DT, &PlayerCommand::default());
    }
    let walker = guest.mp_bot_poses()[0].walker.clone().expect("on foot");
    assert!(Vec3::from(walker.pos).distance(feet) < 1.);
    assert_eq!(
        (guest.bots_on_foot.len(), guest.remote_pedestrians.len()),
        (1, 1)
    );

    // Two Blue and a Blue bot: on foot or not, the player counts, and the walker goes along.
    guest.mode_runtime.team_count = 2;
    join(&mut guest, 7, "Friend");
    for v in &mut guest.vehicles {
        v.team = 1;
    }
    guest.bots_on_foot[0].ped.driver_team = Some(1);
    guest.exit_to_pedestrian(true);
    guest.set_local_team(1);
    let bot = guest.vehicles.iter().find(|v| v.id == BOT).unwrap();
    assert_eq!(bot.team, 2);
    assert_eq!(guest.bots_on_foot[0].ped.driver_team, Some(2));
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave351_a_guest_passes_the_last_gate_once() {
    let mut sim = load(GameMode::Race);
    sim.set_local_peer_id(Some(7));
    join(&mut sim, 9, "Skeeter");
    let gates = sim.mode_runtime.race.as_ref().unwrap().checkpoints.len();
    let last = *(sim.mode_runtime.race.as_ref().unwrap().checkpoints)
        .last()
        .unwrap();
    let row = |sim: &SimSession| {
        let rows = &sim.mode_runtime.scores;
        let r = rows.iter().find(|r| r.vehicle_id == 1).unwrap();
        (r.laps, r.next_checkpoint)
    };
    let rows = &mut sim.mode_runtime.scores;
    (rows.iter_mut().find(|r| r.vehicle_id == 1))
        .unwrap()
        .next_checkpoint = gates - 1;
    sim.vehicles[0].position = last;
    sim.step(FIXED_DT, &PlayerCommand::default());
    assert_eq!(row(&sim), (1, 0));
    // The host has not seen it yet, and says so for a moment.
    let hear = |sim: &mut SimSession, after: f32| {
        let time = sim.mode_runtime.match_time + after;
        let late = [(7, 0, 0, 0, 0, 0, 0, gates - 1, 0, 0, 0, 0)];
        sim.apply_authoritative_mode_sync([0; 5], &[], None, 0., false, Some(time), &late);
    };
    hear(&mut sim, 0.3);
    assert_eq!(row(&sim), (1, 0));
    // Its clock may be behind ours, too.
    hear(&mut sim, -0.4);
    assert_eq!(row(&sim), (1, 0));
    // Whoever it never counted for goes back after all.
    sim.mode_runtime.race.as_mut().unwrap().clock += 3.;
    hear(&mut sim, 0.);
    assert_eq!(row(&sim), (0, gates - 1));
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave351_every_gun_fires_from_where_it_is_drawn() {
    let sim = load(GameMode::KillFest);
    let car = &sim.vehicles[0].spec;
    assert!(!car.is_hidden());
    let at = |mount: &str| -> Vec<Vec3> {
        (sim.vehicle_weapons[0].iter())
            .filter(|w| w.mount.starts_with(mount))
            .map(|w| car.mount_local(&w.mount, false))
            .collect()
    };
    let tops = at("Top");
    assert!(tops.len() >= 2, "{tops:?}");
    assert!(tops[0].x * tops[1].x < 0., "{tops:?}");
}

/// 0x10079b37 measures from the pivot of the gun and leaves no kind of actor out.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave351_an_exploding_car_hurts_the_bunker_next_to_it() {
    use crate::weapons::BlastSource;
    let mut sim = crate::tests::load_test_session_mode("t14", GameMode::KillFest, true).unwrap();
    let rt = sim.mission_runtime.as_mut().unwrap();
    rt.invincible_actors.clear();
    let (&id, gun) = rt.artillery.iter().next().unwrap();
    let (at, full) = (gun.position, gun.shooter.armor + gun.shooter.internal);
    let blast = |props| BlastSource {
        event: 0,
        owner: Some(1),
        damage: 2500.,
        scripted: false,
        class: WeaponClass::Rocket,
        props,
        struck: None,
    };
    for (props, want) in [(false, 0.), (true, 1600.)] {
        let mut events = vec![SimEvent::Explosion {
            position: at + Vec3::X * 4.5,
            radius: 7.5,
            look: crate::weapons::BlastLook::Ring,
        }];
        rt.blast_artillery(&mut sim.world, &[blast(props)], &mut events);
        let hit: f32 = (events.iter())
            .filter_map(|e| match e {
                SimEvent::VehicleHit {
                    target_id, damage, ..
                } if *target_id == rt.artillery[&id].owner_id() => Some(*damage),
                _ => None,
            })
            .sum();
        assert!((hit - want).abs() < 1., "{hit}");
    }
    let gun = &rt.artillery[&id].shooter;
    assert!(gun.armor + gun.internal < full);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave352_a_mission_gun_pays_once() {
    let mut sim = crate::tests::load_test_session_mode("t24", GameMode::KillFest, true).unwrap();
    let rt = sim.mission_runtime.as_ref().unwrap();
    let gun = (rt.targetable_bunkers().map(|g| g.id))
        .find(|&id| rt.bunker_name(id) == Some("blockA3"))
        .expect("the gun");
    let cash = |sim: &SimSession| {
        let rows = &sim.mode_runtime.scores;
        rows.iter().find(|r| r.vehicle_id == 1).unwrap().cash
    };
    let before = cash(&sim);
    for _ in 0..2 {
        sim.record_kill(gun, Some(1));
        assert_eq!(cash(&sim) - before, 250);
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave352_a_wounded_bot_rolls_on_under_the_next_host() {
    const BOT: u32 = crate::FIRST_BOT_ID;
    let game = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
    let vfs = i82_vfs::LocalDirProvider::open(game).unwrap();
    let mut guest = load(GameMode::KillFest);
    guest.set_local_peer_id(Some(102));
    guest.set_mp_ai_config(1, 1, false, &vfs);
    let at = guest.vehicles[0].position + Vec3::X * 25.;
    let on_ground = |p: Vec3, up| p.with_y(guest.world.sample_ground(p).height + up);
    let (car, feet) = (on_ground(at, 1.), on_ground(at + Vec3::Z * 2., 0.));
    guest.upsert_remote_peer_state(
        BOT,
        "Bot".into(),
        1,
        "litstock.vdf".into(),
        None,
        car,
        Quat::IDENTITY,
        Vec3::ZERO,
        false,
        true,
        feet,
        0.5,
        Vec3::ZERO,
        true,
    );
    let walker = crate::BotWalker {
        pos: feet.to_array(),
        yaw: 0.5,
        vel: [0.; 3],
        anim: 4,
        health: 10.,
        roll: 0.5,
        airborne: false,
        fall: Some(2040.),
        thrower: Some(102),
    };
    guest.set_remote_walker(BOT, Some(walker));
    guest.set_mp_ai_config(1, 1, true, &vfs);
    // 102 is this machine, whose own car is number 1.
    let thrown = &guest.bots_on_foot[0].ped;
    assert_eq!(
        (thrown.fall_origin, thrown.thrown_by),
        (Some(2040.), Some(1))
    );
    for _ in 0..20 {
        guest.step(FIXED_DT, &PlayerCommand::default());
        assert!(!guest.vehicles.iter().any(|v| v.id == BOT && v.occupied));
    }
    assert_eq!(guest.bots_on_foot[0].ped.health, 10.);
    guest.hit_bot_on_foot(BOT, 1, 15., WeaponClass::Slug);
    assert!(!guest.bots_on_foot[0].alive());
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave352_a_bot_killed_by_its_landing_counts_for_the_driver() {
    let (mut sim, vi) = bot_on_its_roof();
    sim.step(FIXED_DT, &PlayerCommand::default());
    sim.step(FIXED_DT, &PlayerCommand::default());
    let bot = sim.vehicles[vi].id;
    let kills = |sim: &SimSession| {
        let rows = &sim.mode_runtime.scores;
        rows.iter().find(|r| r.vehicle_id == 1).unwrap().kills
    };
    let ped = &mut sim.bots_on_foot[0].ped;
    ped.position.y += 3.;
    ped.grounded = false;
    ped.fall_origin = Some(ped.position.y + 2000.);
    ped.thrown_by = Some(sim.vehicles[0].id);
    for _ in 0..240 {
        sim.step(FIXED_DT, &PlayerCommand::default());
        if sim.bots_on_foot.iter().any(|b| b.id == bot && !b.alive()) {
            break;
        }
    }
    assert_eq!(kills(&sim), 1);
    for _ in 0..40 {
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    assert_eq!(kills(&sim), 1);
}

/// 0x1005c027: the file's first roof gun is on the first mount, in whatever group it ends up.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave354_sorting_the_guns_does_not_move_them() {
    let sim = crate::tests::load_test_session_mode("t24", GameMode::KillFest, true).unwrap();
    let game = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
    let vfs = i82_vfs::LocalDirProvider::open(game).unwrap();
    let (car, guns, ..) =
        crate::load_vehicle_spec_and_loadout("t24fuzz.vdf", &vfs, &sim.catalog, false);
    let side = |class| {
        let gun = (guns.iter())
            .find(|g| g.class == class && g.mount.to_ascii_lowercase().starts_with("top"))
            .unwrap();
        car.mount_local(&gun.mount, false).x
    };
    assert!(side(WeaponClass::Rocket) > 0.4);
    assert!(side(WeaponClass::Slug) < -0.4);
}
