use super::{wave64::parked_session, wave66::deck, wave68::crest};
use crate::modes::GameMode;
use crate::{
    CustomBotConfig, FIXED_DT, PlayerCommand, VehicleInput, custom_teams, step_vehicle,
    tests::remote_vdf_fixture,
};
use glam::{Quat, Vec3};

#[test]
fn wave147_roster() {
    let (mut sim, vfs, peer) = remote_vdf_fixture();
    vfs.insert("peer.vdf", peer);
    let mut bots: Vec<_> = ["Ana", "Bo", "Cal", "Dee", "Eli"]
        .into_iter()
        .enumerate()
        .map(|(i, name)| CustomBotConfig {
            name: name.into(),
            vdf_file: ["busstock.vdf", "peer.vdf", "litstock.vdf"][i % 3].into(),
            team: i as i32,
            aggression: i as u8,
        })
        .collect();
    let mut trip = parked_session();
    trip.set_custom_ai_roster(&bots, &vfs);
    assert_eq!(trip.vehicles.len(), 1);
    sim.set_custom_ai_roster(&bots, &vfs);
    assert!(sim.bots_enabled);
    assert_eq!(sim.vehicles.len(), 6);
    sim.step(FIXED_DT, &PlayerCommand::default());
    let mut profiles = Vec::new();
    // Four sides are in use, so the player is Blue and the driver without a side is Red.
    assert_eq!(sim.mode_runtime.team_count, 4);
    assert_eq!(sim.vehicles[0].team, 1);
    assert_eq!(sim.mode_runtime.scores[0].team, 1);
    bots[0].team = 2;
    for (i, bot) in bots.iter().enumerate() {
        let car = &sim.vehicles[i + 1];
        let row = &sim.mode_runtime.scores[i + 1];
        assert_eq!(car.driver_name, bot.name);
        assert_eq!(car.spec.vdf_file, bot.vdf_file);
        assert_eq!(car.team, bot.team);
        assert_eq!(car.bot_aggression, Some(i as i32));
        assert_eq!(row.vehicle_id, car.id);
        assert_eq!(row.player_name, bot.name);
        assert_eq!(row.vehicle_name, car.spec.name);
        assert_eq!(row.team, bot.team);
        profiles.push(car.bot_tactic.unwrap().profile());
    }
    assert_eq!(profiles, [0, 1, 2, 3, 4]);
    let id = sim.vehicles[1].id;
    let pos = sim.vehicles[1].position;
    sim.mode_runtime.scores[1].score = 8;
    sim.vehicles[2].armor = 42.;
    sim.set_custom_ai_roster(&bots, &vfs);
    assert!(sim.vehicles[1].bot_tactic.is_some());
    bots[0] = CustomBotConfig {
        name: "Fox".into(),
        vdf_file: "peer.vdf".into(),
        team: 2,
        aggression: 255,
    };
    bots[1].aggression = 3;
    sim.target_lock.targeted_vehicle_id = Some(sim.vehicles[4].id);
    sim.set_custom_ai_roster(&bots[..2], &vfs);
    let car = &sim.vehicles[1];
    assert_eq!(
        (car.id, car.position, car.bot_aggression),
        (id, pos, Some(4))
    );
    assert_eq!(car.spec.cdf_file, "peer.cdf");
    assert_eq!(sim.vehicle_weapons[1][0].max_ammo, 12);
    let row = &sim.mode_runtime.scores[1];
    assert_eq!(
        (row.player_name.as_str(), row.team, row.score),
        ("Fox", 2, 8)
    );
    assert_eq!(sim.vehicles[2].armor, 42.);
    assert_eq!(sim.vehicles[2].bot_aggression, Some(3));
    assert!(sim.vehicles[2].bot_tactic.is_none());
    assert_eq!(sim.target_lock.targeted_vehicle_id, None);
    assert_eq!(sim.vehicle_weapons.len(), 3);
    assert_eq!(sim.vehicle_specials.len(), 3);
    let full = vec![bots[0].clone(); 8];
    sim.set_custom_ai_roster(&full, &vfs);
    assert_eq!(sim.vehicles.len(), 8);
    sim.set_custom_ai_roster(&[], &vfs);
    assert!(!sim.bots_enabled);
    assert_eq!(sim.mode_runtime.scores.len(), 1);
    sim.set_local_peer_id(Some(2));
    sim.set_custom_ai_roster(&bots, &vfs);
    assert_eq!(sim.vehicles.len(), 1);
    println!("MISSION w147 roster {profiles:?} {id}");
}

#[test]
fn wave355_custom_drivers_take_sides() {
    let bot = |team| CustomBotConfig {
        name: "Ana".into(),
        vdf_file: "litstock.vdf".into(),
        team,
        aggression: 0,
    };
    let bots = [bot(0), bot(0), bot(3)];
    assert_eq!(custom_teams(GameMode::KillFest, &bots), [2, 1, 3]);
    assert_eq!(custom_teams(GameMode::KillFest, &bots[..2]), [0, 0]);
    assert_eq!(custom_teams(GameMode::HotPotato, &bots), [0, 0, 0]);
    assert_eq!(custom_teams(GameMode::CaptureTheTrout, &bots), [2, 1, 1]);

    let (mut sim, vfs, _) = remote_vdf_fixture();
    sim.set_custom_ai_roster(&bots[..2], &vfs);
    assert_eq!(sim.mode_runtime.team_count, 0);
    assert!(sim.vehicles.iter().all(|v| v.team == 0));
}

#[test]
fn wave147_lights() {
    let (_, mut car) = crest(0., 0., 0);
    assert!(!car.headlights_on && !car.headlights_lit());
    car.headlights_on = true;
    car.armor = 0.;
    let mut lit = Vec::new();
    for (ignition, damage, stall, wreck) in [
        (true, 0., 0., false),
        (false, 0., 0., false),
        (true, 1., 0., false),
        (true, 0., 0.01, false),
        (true, 0., 0., true),
        (true, 0., 0., false),
    ] {
        car.engine_running = ignition;
        car.internal_damage.engine = damage;
        car.threats.stall_timer = stall;
        car.destroyed = wreck;
        lit.push(car.headlights_lit());
        assert!(car.headlights_on);
    }
    assert_eq!(lit, [true, false, false, false, false, true]);
    println!("MISSION w147 lights {lit:?}");
}

#[test]
fn wave147_hill() {
    let (mut world, mut car) = crest(0., 0., 2);
    let pos = Vec3::new(160., 12., 160.);
    let mut speeds = Vec::new();
    for grade in [15.8_f32, 30.1] {
        let rotation = Quat::from_rotation_x(grade.to_radians());
        world.mesh_colliders.clear();
        deck(&mut world, pos, rotation);
        car.reset_at(pos, rotation);
        car.velocity = car.forward() * 2.;
        let reverse = VehicleInput {
            brake: 1.,
            handbrake: true,
            ..Default::default()
        };
        step_vehicle(&mut car, reverse, &world, FIXED_DT);
        assert!(car.grounded && car.reverse_direction && car.gear == -1);
        assert!(car.contact_sample.axle_drive < 0.);
        assert_eq!(car.contact_sample.brakes[..2], [0.; 2]);
        assert_eq!(car.wheel_skidding, [false, false, true, true]);
        for force in &car.contact_sample.brakes[2..] {
            if grade < 30. {
                assert!(*force < 0.);
            } else {
                assert_eq!(*force, 0.);
            }
        }
        speeds.push(car.velocity.z.to_bits());
        step_vehicle(
            &mut car,
            VehicleInput {
                handbrake: false,
                ..reverse
            },
            &world,
            FIXED_DT,
        );
        assert_eq!(car.gear, -1);
    }
    world.mesh_colliders.clear();
    deck(&mut world, pos, Quat::IDENTITY);
    for (speed, brake, gear, fronts) in [
        (2., 0.4_f32, 1, true),
        (2., 0.4_f32.next_up(), -1, false),
        (3., 0., 1, false),
        (4., 1., -1, false),
        (4_f32.next_up(), 1., 1, true),
    ] {
        car.reset_at(pos, Quat::IDENTITY);
        car.velocity = Vec3::Z * speed;
        let input = VehicleInput {
            brake,
            handbrake: true,
            ..Default::default()
        };
        step_vehicle(&mut car, input, &world, FIXED_DT);
        assert_eq!(car.gear, gear);
        assert!(
            car.contact_sample.brakes[..2]
                .iter()
                .all(|&f| (f < 0.) == fronts)
        );
    }
    println!("DAMAGE w147 hill {speeds:08x?}");
}

#[test]
fn wave147_water() {
    let (mut world, mut seed) = crest(0., 0., 2);
    world.mesh_colliders.clear();
    seed.reset_at(Vec3::new(160., 0., 160.), Quat::IDENTITY);
    seed.velocity = Vec3::Z * 12.;
    let mut speeds = Vec::new();
    for height in [0., 0.5, 40.] {
        let mut car = seed.clone();
        world.water_level = height;
        step_vehicle(&mut car, VehicleInput::default(), &world, FIXED_DT);
        assert_eq!(car.in_water, height > 0.);
        assert!(car.grounded && car.engine_running);
        speeds.push(car.velocity.z);
        world.water_level = 0.;
        let mut dry = car.clone();
        dry.in_water = false;
        for v in [&mut dry, &mut car] {
            step_vehicle(v, VehicleInput::default(), &world, FIXED_DT);
            assert!(!v.in_water && v.engine_running && v.threats.stall_timer == 0.);
        }
        assert_eq!(car.velocity, dry.velocity);
    }
    assert!(speeds[0] > speeds[1]);
    assert_eq!(speeds[1], speeds[2]);
    println!(
        "DAMAGE w147 water {:08x?}",
        speeds.iter().map(|s| s.to_bits()).collect::<Vec<_>>()
    );
}
