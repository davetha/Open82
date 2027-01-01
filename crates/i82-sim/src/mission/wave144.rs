use super::{wave64::parked_session, wave78::wave103_roster, *};
use crate::{
    FIXED_DT, GameMode, PedAnimState, PlayerCommand, WeaponSlot,
    tests::load_test_session_mode,
    weapons::{fire_weapon_slot, step_projectiles_and_hazards},
};

#[test]
fn wave144_dive() {
    let mut states = Vec::new();
    for (enabled, speed, expected) in [
        (false, 9., Some(PedAnimState::Locomotion)),
        (true, 5., Some(PedAnimState::Locomotion)),
        (true, 5.01, Some(PedAnimState::BailOutDive)),
        (true, -9.99, Some(PedAnimState::BailOutDive)),
        (true, 10., None),
        (true, -11., None),
    ] {
        let mut sim = parked_session();
        assert!(!sim.bail_out_dive);
        sim.bail_out_dive = enabled;
        sim.mission_runtime = None;
        sim.bots_enabled = false;
        sim.vehicles = wave103_roster();
        sim.vehicles.truncate(1);
        sim.player_control = ControlMode::InVehicle(1);
        let car = &mut sim.vehicles[0];
        car.position = Vec3::new(150., 0.04, 150.);
        car.velocity = Vec3::Z * speed;
        // Keep the fixture clear of a separate, same-step chassis contact.
        car.spec.ped_door_local = Vec3::X * 3.;
        let hp = sim.pedestrian.health;
        sim.step(
            FIXED_DT,
            &PlayerCommand {
                toggle_exit_enter: true,
                ..Default::default()
            },
        );
        let state =
            (sim.player_control == ControlMode::OnFoot).then_some(sim.pedestrian.anim_state);
        states.push(state);
        assert_eq!(state, expected, "{speed}");
        if state.is_none() {
            assert!(sim.force_exit_to_pedestrian());
            assert_ne!(sim.pedestrian.anim_state, PedAnimState::BailOutDive);
        }
        let ped = &mut sim.pedestrian;
        assert_eq!(ped.health, hp);
        if ped.anim_state == PedAnimState::BailOutDive {
            assert_eq!(ped.anim_state.clip(), Some((18, 1.533_333)));
            assert_eq!(ped.anim_time, FIXED_DT);
            assert_eq!(ped.velocity, Vec3::ZERO);
            for _ in 1..122 {
                ped.advance_anim(FIXED_DT);
            }
            assert_eq!(ped.anim_state, PedAnimState::BailOutDive);
            ped.advance_anim(FIXED_DT);
            assert_eq!(ped.anim_state, PedAnimState::Locomotion);
            assert_eq!(ped.anim_time, 0.);
        }
    }
    println!("MISSION w144 dive {states:?}");
}

#[test]
fn wave144_ricochet() {
    let world = parked_session().world;
    let cars = wave103_roster();
    let mut cues = Vec::new();
    for (gun, id, slope, expected) in [
        ("Light_Machine_Gun", 1, 0.1, 1),
        ("Light_Machine_Gun", 3, 0.1, 0),
        ("Light_Machine_Gun", 1, 0.2, 0),
        ("Heavy_Machine_Gun", 3, 0.8, 1),
        ("Turreted_Heavy_Machine_Gun", 3, 4., 0),
        ("Turreted_Heavy_Machine_Gun", 3, 1., 1),
    ] {
        let mut gun = WeaponSlot::from_wdf(
            &i82_formats::ascii::WeaponDef {
                id: gun.into(),
                max_ammo: 1,
                bullet_velocity: 150.,
                max_range: 300.,
                damages: 400.,
                ..Default::default()
            },
            "Front",
        );
        let mut shots = Vec::new();
        let mut events = Vec::new();
        assert!(fire_weapon_slot(
            &mut gun,
            &cars[0],
            None,
            false,
            &world,
            &mut 1,
            &mut shots,
            &mut vec![],
            &mut events
        ));
        let shot = &mut shots[0];
        shot.id = id;
        shot.position = Vec3::new(120., 0.1, 120.);
        shot.velocity = Vec3::new(100., -100. * slope, 0.);
        step_projectiles_and_hazards(
            FIXED_DT,
            &world,
            &mut [],
            &mut shots,
            &mut vec![],
            &mut vec![],
            &mut events,
        );
        assert!(shots.is_empty());
        let count = events
            .iter()
            .filter(
                |e| matches!(e,SimEvent::BulletRicochet{position, from_handgun: false} if position.y.abs() < 0.00001),
            )
            .count();
        assert_eq!(count, expected, "{} {id} {slope}", gun.id);
        cues.push(count);
    }
    println!("MISSION w144 ricochet {cues:?}");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave144_clown_town() {
    let Some(sim) = load_test_session_mode("m06", GameMode::KillFest, true) else {
        return;
    };
    let mut drivers = Vec::new();
    for car in &sim.vehicles {
        if car.is_player || !car.occupied {
            continue;
        }
        let slot = sim
            .world
            .spawn_points
            .iter()
            .position(|sp| (sp.position - car.position).with_y(0.).length_squared() < 0.001)
            .unwrap();
        drivers.push((
            slot,
            car.spec.vdf_file.as_str(),
            car.bot_aggression.unwrap(),
        ));
    }
    assert_eq!(
        drivers
            .iter()
            .map(|&(_, file, row)| (file, row))
            .collect::<Vec<_>>(),
        [
            ("vaoer996.vdf", 0),
            ("vas0x999.vdf", 1),
            ("val_x999.vdf", 1),
            ("vasny999.vdf", 2)
        ]
    );
    println!("MISSION w144 clown {drivers:?}");
}
