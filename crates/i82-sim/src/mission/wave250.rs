//! Kill credit for running somebody over, kept score rows, teams in Scored, the bomb's target.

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
