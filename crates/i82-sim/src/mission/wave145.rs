use super::{wave64::parked_session, wave78::wave103_roster, *};
use crate::{
    ChassisLocomotion, FIXED_DT, GameMode, messages,
    modes::{FootActor, ModeRuntime},
    tests::load_test_session_mode,
    weapons::step_projectiles_and_hazards,
};

#[test]
fn wave145_handgun() {
    let world = parked_session().world;
    let mut shots = vec![Projectile::handgun(
        1,
        1,
        Vec3::new(120., 0.1, 120.),
        Vec3::new(1., -0.1, 0.).normalize(),
    )];
    let mut events = vec![];
    step_projectiles_and_hazards(
        FIXED_DT,
        &world,
        &mut [],
        &mut shots,
        &mut vec![],
        &mut vec![],
        &mut events,
    );
    assert!(events.iter().any(|e| matches!(
        e,
        SimEvent::BulletRicochet {
            from_handgun: true,
            ..
        }
    )));
    println!("MISSION w145 handgun {}", events.len());
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave145_messages() {
    let Some(archive) = load_test_session_mode("m02", GameMode::KillFest, false) else {
        return;
    };
    let table = archive.simtext.as_ref().unwrap();
    // Translation slots exist even though these actor branches skip the formatter.
    for id in [21, 23, 26, 27, 30, 31, 42, 44, 125, 128, 130] {
        assert!(!messages::entry(table, id).is_empty());
    }
    let mut cars = wave103_roster();
    cars[1].occupied = false;
    for attacker in [None, Some(&cars[0])] {
        let mut victim = cars[1].clone();
        for kind in [ChassisLocomotion::Wheeled, ChassisLocomotion::TurretBunker] {
            victim.spec.locomotion = kind;
            assert!(messages::death(table, &victim, attacker, false, Some(1)).is_none());
        }
        victim.driver_name.clear();
        assert!(messages::death(table, &victim, attacker, true, Some(1)).is_none());
    }
    // A foot carrier still has a player record, even with an empty parked car.
    let mut mode = ModeRuntime::new(GameMode::HotPotato, &archive.world, &cars);
    let potato = mode.potato.as_mut().unwrap();
    potato.carrier_vehicle_id = Some(2);
    potato.timer = FIXED_DT;
    let ped = FootActor {
        id: 2,
        team: 2,
        position: Vec3::ZERO,
        alive: true,
    };
    let mut events = vec![];
    assert_eq!(
        mode.step_with_pedestrians(
            FIXED_DT,
            &archive.world,
            &mut cars,
            &[ped],
            Some(table),
            &mut events
        ),
        Some(2)
    );
    let [
        SimEvent::PotatoDetonated { vehicle_id: 2 },
        SimEvent::VehicleDestroyed { message, .. },
        ..,
    ] = &events[..]
    else {
        panic!("missing expiry")
    };
    assert_eq!(message, "Red held the hot potato too long!");

    let mut sim = parked_session();
    sim.simtext = archive.simtext;
    sim.mission_runtime = None;
    sim.bots_enabled = false;
    sim.player_control = ControlMode::InVehicle(1);
    sim.vehicles = wave103_roster();
    sim.vehicle_weapons.resize(4, vec![]);
    sim.vehicle_specials.resize(4, vec![]);
    for (i, car) in sim.vehicles.iter_mut().enumerate() {
        car.position = Vec3::new(100. + i as f32 * 40., 0.04, 100.);
    }
    sim.set_game_mode(GameMode::KillFest);
    let red = &mut sim.vehicles[1];
    red.armor = 0.;
    red.internal = 1.;
    red.threats.fire_timer = 1.;
    red.threats.fire_owner = Some(1);
    sim.step(FIXED_DT, &Default::default());
    let classic = sim.hud_snapshot_with_helpers(false);
    assert_eq!(classic.feed, ["You roasted Red in a burning wreck"]);
    assert!(classic.mode_banner.is_empty());
    assert!(sim.hud_snapshot().mode_banner.contains("Leader:"));
    // The origin of a line determines its visibility, even with a helper-like name.
    sim.push_feed("Entered the game has won!".into());
    for _ in 0..7 {
        sim.toggle_player_headlights();
    }
    assert_eq!(sim.hud_snapshot().feed.len(), 6);
    sim.mode_runtime.condition_limit = 1;
    sim.step(FIXED_DT, &Default::default());
    let result = sim.hud_snapshot_with_helpers(false);
    assert_eq!(result.mode_banner, "You have won!");
    assert_eq!(
        result.feed,
        [
            "You roasted Red in a burning wreck",
            "Entered the game has won!",
            "You have won!"
        ]
    );
    println!("MISSION w145 messages {message:?} {:?}", result.feed);
}
