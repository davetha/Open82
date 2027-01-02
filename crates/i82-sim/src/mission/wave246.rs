//! Arena drivers, boarding and online score rules.
use crate::modes::{self, GameMode};
use crate::pedestrian::ControlMode;
use crate::tests::load_test_session_mode;
use crate::{FIXED_DT, PlayerCommand, SimSession, VehicleState};
use glam::Vec3;

fn arena(mode: GameMode) -> Option<SimSession> {
    load_test_session_mode("m10", mode, true)
}

fn bots(sim: &SimSession) -> Vec<usize> {
    (1..sim.vehicles.len())
        .filter(|&i| sim.vehicles[i].occupied)
        .collect()
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave246_boarding_a_bots_car_keeps_both_drivers() {
    let Some(mut sim) = arena(GameMode::KillFest) else {
        return;
    };
    let bot = bots(&sim)[0];
    assert_eq!(sim.vehicles[bot].team, 0);
    let (bot_id, bot_name) = (sim.vehicles[bot].id, sim.vehicles[bot].driver_name.clone());
    let (own_car, bot_car) = (
        sim.vehicles[0].spec.vdf_file.clone(),
        sim.vehicles[bot].spec.vdf_file.clone(),
    );
    sim.force_exit_to_pedestrian();
    for i in bots(&sim) {
        sim.vehicles[i].velocity = Vec3::ZERO;
    }
    let car = &sim.vehicles[bot];
    let door = car.position + car.rotation * car.spec.ped_door_local;
    let facing = car.position - door;
    sim.pedestrian.position = door;
    sim.pedestrian.yaw = facing.x.atan2(facing.z);
    sim.step(
        FIXED_DT,
        &PlayerCommand {
            toggle_exit_enter: true,
            ..Default::default()
        },
    );
    assert_eq!(sim.player_control, ControlMode::InVehicle(1));
    assert_eq!(sim.vehicles[0].spec.vdf_file, bot_car);
    assert_eq!(sim.vehicles[bot].spec.vdf_file, own_car);
    assert!(!sim.vehicles[0].own_build && sim.vehicles[bot].own_build);
    assert_eq!(sim.vehicles[bot].id, bot_id);
    assert!(!sim.vehicles[bot].occupied);
    assert!(
        sim.bots_on_foot.iter().any(|b| b.id == bot_id),
        "walks to the other car"
    );
    // The player is not hit meanwhile.
    for _ in 0..2400 {
        sim.vehicles[0].cheat_invincible = true;
        sim.cheat_god_mode = true;
        sim.step(FIXED_DT, &PlayerCommand::default());
        if sim.vehicles[bot].occupied {
            break;
        }
    }
    assert!(sim.vehicles[bot].occupied, "the thrown-out driver returns");
    assert_eq!(sim.vehicles[bot].driver_name, bot_name);
    let rows = &sim.mode_runtime.scores;
    assert_eq!(rows.iter().filter(|r| r.vehicle_id == 1).count(), 1);
    assert_eq!(rows.iter().filter(|r| r.vehicle_id == bot_id).count(), 1);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave246_bots_attack_a_player_on_foot() {
    let Some(mut sim) = arena(GameMode::KillFest) else {
        return;
    };
    let all = bots(&sim);
    for &i in &all[1..] {
        sim.vehicles[i].occupied = false;
    }
    sim.force_exit_to_pedestrian();
    sim.step(FIXED_DT, &PlayerCommand::default());
    assert_eq!(sim.vehicles[all[0]].bot_foe, Some(1));
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave246_only_the_holders_target_runs() {
    let Some(mut sim) = arena(GameMode::HotPotato) else {
        return;
    };
    let all = bots(&sim);
    assert!(all.len() >= 3);
    for (k, &i) in all.iter().enumerate() {
        sim.vehicles[i].position = Vec3::new(2000. + 20. * (k * k) as f32, 20., 2000.);
    }
    for v in &mut sim.vehicles {
        v.team = 0;
    }
    sim.vehicles[0].position = Vec3::new(3000., 20., 3000.);
    sim.vehicles[all[1]].bot_foe_near = true;
    let holder = sim.vehicles[all[0]].id;
    let potato = sim.mode_runtime.potato.as_mut().unwrap();
    potato.carrier_vehicle_id = Some(holder);
    potato.giveback_timers.clear();
    let goal = |i: usize| {
        modes::bot_goal(
            &sim.vehicles[i],
            &sim.vehicles,
            &sim.mode_runtime,
            &sim.world,
            true,
        )
    };
    assert_eq!(goal(all[0]), (Some(sim.vehicles[all[1]].position), true));
    assert!(!goal(all[1]).1, "the nearest car runs");
    assert!(goal(all[2]).1, "the others fight");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave246_bots_keep_their_target() {
    let Some(sim) = arena(GameMode::KillFest) else {
        return;
    };
    let mut cars: Vec<VehicleState> = bots(&sim)[..3]
        .iter()
        .map(|&i| sim.vehicles[i].clone())
        .collect();
    for (k, car) in cars.iter_mut().enumerate() {
        car.team = 0;
        car.position = Vec3::X * 30. * k as f32;
    }
    let pick = |cars: &[VehicleState]| modes::find_nearest_enemy(&cars[0], cars).unwrap().id;
    assert_eq!(pick(&cars), cars[1].id);
    cars[0].bot_foe = Some(cars[2].id);
    assert_eq!(pick(&cars), cars[1].id);
    cars[0].bot_foe_hold = 1.;
    assert_eq!(pick(&cars), cars[2].id);
    cars[2].destroyed = true;
    assert_eq!(pick(&cars), cars[1].id);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave246_scores_close_with_the_match() {
    let Some(mut sim) = arena(GameMode::KillFest) else {
        return;
    };
    let bot = sim.vehicles[bots(&sim)[0]].id;
    sim.record_kill(bot, Some(1));
    let before = sim
        .mode_runtime
        .scores
        .iter()
        .find(|r| r.vehicle_id == 1)
        .unwrap()
        .score;
    assert_eq!(before, 1);
    sim.mode_runtime.match_over = true;
    sim.record_kill(bot, Some(1));
    let after = sim
        .mode_runtime
        .scores
        .iter()
        .find(|r| r.vehicle_id == 1)
        .unwrap();
    assert_eq!((after.score, after.kills), (1, 1));
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave246_guests_see_negative_totals() {
    let Some(mut sim) = arena(GameMode::CaptureTheTrout) else {
        return;
    };
    let net = |sim: &SimSession| {
        let mode = &sim.mode_runtime;
        mode.net_kills_and_saves(mode.scores.iter().find(|r| r.vehicle_id == 1).unwrap())
    };
    sim.apply_net_counts(1, -1, -2);
    assert_eq!(net(&sim), (-1, -2));
    sim.apply_net_counts(1, 0, 0);
    assert_eq!(net(&sim), (0, 0));
}

/// 0x10009f30 takes the nearest car whoever sits in it, and 0x10099e94 throws them out.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave281_a_driver_on_foot_takes_an_occupied_car() {
    for players_car in [true, false] {
        let Some(mut sim) = arena(GameMode::KillFest) else {
            return;
        };
        let all = bots(&sim);
        let (thief, other) = (all[0], all[1]);
        let victim = if players_car { 0 } else { other };
        for &i in &all[2..] {
            sim.vehicles[i].position += Vec3::X * 400.;
        }
        let at = sim.vehicles[0].position;
        let far = at + Vec3::new(0., 300., 0.);
        sim.vehicles[if players_car { other } else { 0 }].position = far;
        sim.vehicles[victim].position = at;
        sim.vehicles[victim].velocity = Vec3::ZERO;
        let (thief_id, victim_id) = (sim.vehicles[thief].id, sim.vehicles[victim].id);
        let wanted = sim.vehicles[victim].spec.vdf_file.clone();
        sim.throw_out_driver(thief);
        sim.vehicles[thief].destroyed = true;
        let car = &sim.vehicles[victim];
        let ped = &mut sim.bots_on_foot[0].ped;
        ped.position = car.position + car.rotation * car.spec.ped_door_local;
        (ped.grounded, ped.roll_timer) = (true, 0.);
        sim.step_bots_on_foot(&[], FIXED_DT);

        let taken = sim.vehicles.iter().find(|v| v.id == thief_id).unwrap();
        assert!(taken.occupied && !taken.destroyed);
        assert_eq!(taken.spec.vdf_file, wanted);
        let left = sim.vehicles.iter().find(|v| v.id == victim_id).unwrap();
        assert!(!left.occupied && left.destroyed);
        assert_eq!(sim.player_control == ControlMode::OnFoot, players_car);
        let walks = sim.bots_on_foot.iter().any(|b| b.id == victim_id);
        assert_eq!(walks, !players_car);
    }
}

/// Cutter blades go for whoever is in their way (0x101a130e), computer drivers on foot included.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave292_cutters_hurt_a_bot_on_foot() {
    let Some(mut sim) = arena(GameMode::KillFest) else {
        return;
    };
    let all = bots(&sim);
    for &i in &all {
        sim.vehicles[i].position += Vec3::X * 400.;
    }
    sim.throw_out_driver(all[0]);
    let car = &mut sim.vehicles[0];
    car.spec.has_carbide_cutters = true;
    car.contact_damage_bonus = 7000.;
    car.velocity = Vec3::ZERO;
    let points = &car.spec.weapon_hardpoints;
    let (_, mount) = points.iter().find(|(n, _)| n.contains("bumpl")).unwrap();
    let nose = car.position + car.rotation * (*mount + Vec3::new(0., 0.2, 0.6));
    let ped = &mut sim.bots_on_foot[0].ped;
    ped.position = nose - Vec3::Y * crate::pedestrian::HALF_HEIGHT;
    let before = ped.health;
    sim.resolve_vehicle_collisions(FIXED_DT);
    sim.step_bots_on_foot(&[], FIXED_DT);
    assert!(sim.bots_on_foot[0].ped.health < before);
}

/// Touching a car always gives 2 m/s away from it (0x10095d07), so nobody stays on a roof.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave292_nobody_stays_on_a_roof() {
    let Some(mut sim) = arena(GameMode::KillFest) else {
        return;
    };
    for &i in &bots(&sim) {
        sim.vehicles[i].position += Vec3::X * 400.;
    }
    assert!(sim.exit_to_pedestrian(true));
    sim.vehicles[0].velocity = Vec3::ZERO;
    sim.pedestrian.position = sim.vehicles[0].position + Vec3::Y * 2.;
    sim.pedestrian.grounded = false;
    for _ in 0..240 {
        sim.step(FIXED_DT, &Default::default());
    }
    let away = sim.pedestrian.position - sim.vehicles[0].position;
    assert!(sim.pedestrian.grounded && sim.pedestrian.health > 0.);
    assert!(away.with_y(0.).length() > 0.9, "{away}");
}
