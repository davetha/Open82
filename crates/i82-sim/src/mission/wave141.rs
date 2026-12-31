use super::{
    wave78::{builtin123, script123, triangle_nav, wave103_roster},
    *,
};
use crate::{
    ChassisLocomotion, FIXED_DT,
    messages::{self, TroutAction},
    modes::{GameMode, ModeRuntime},
    tests::load_test_session_mode,
};
use StackCell::{GlobalRef, Int};

#[test]
fn wave141_sources() {
    let mut sim = script123();
    let read = |sim: &mut crate::SimSession| {
        ["whoShot", "whoRammed", "whoAttacked"]
            .map(|name| builtin123(sim, name, &[Int(1), GlobalRef(0)]).1)
    };
    sim.mission_runtime.as_mut().unwrap().globals[0] = 99;
    assert_eq!(read(&mut sim), [-1; 3]);
    sim.mission_runtime.as_mut().unwrap().begin_attacks(&[
        ("Red".into(), "Sky".into(), false),
        ("red".into(), "Rose".into(), true),
        ("Red".into(), "Blue".into(), false),
    ]);
    let mut rows = vec![read(&mut sim)];
    assert_eq!(rows[0], [0, 3, 0]);
    sim.mission_runtime.as_mut().unwrap().begin_attacks(&[]);
    assert!(builtin123(&mut sim, "isAttacked", &[Int(1)]).0);
    assert!(!builtin123(&mut sim, "isShot", &[Int(1)]).0);
    rows.push(read(&mut sim));
    sim.mission_runtime.as_mut().unwrap().begin_attacks(&[]);
    rows.push(read(&mut sim));
    assert_eq!(rows, [[0, 3, 0]; 3]);
    sim.mission_runtime
        .as_mut()
        .unwrap()
        .begin_attacks(&[("Red".into(), "Sky".into(), true)]);
    assert!(builtin123(&mut sim, "isRammed", &[Int(1)]).0);
    rows.push(read(&mut sim));
    assert_eq!(rows[3], [0, 2, 2]);
    println!("MISSION w141 sources {rows:?}");
}

#[test]
fn wave141_regen() {
    let mut sim = script123();
    let rt = sim.mission_runtime.as_mut().unwrap();
    rt.script.paths = REGEN_NAMES
        .into_iter()
        .map(|s| i82_formats::slc::SlcPath {
            name: s.into(),
            points: vec![],
        })
        .collect();
    let pos = sim.vehicles[0].position;
    rt.script.paths[7].points = vec![pos.to_array(), [400., 0., 400.]];
    rt.refresh_regen_slots(&sim.world);
    assert!(builtin123(&mut sim, "isNearestRegen", &[]).0);
    sim.world.nav_mesh = Some(triangle_nav());
    let rt = sim.mission_runtime.as_mut().unwrap();
    rt.refresh_regen_slots(&sim.world);
    assert_eq!(rt.script.paths[7].points.len(), 2);
    assert!(!builtin123(&mut sim, "isNearestRegen", &[]).0);
    let args = [Int(0), GlobalRef(0)];
    assert_eq!(builtin123(&mut sim, "nearestRegen", &args).1, -1);
    let rt = sim.mission_runtime.as_mut().unwrap();
    rt.script.paths[7].points.pop();
    rt.refresh_regen_slots(&sim.world);
    let slot = builtin123(&mut sim, "nearestRegen", &args).1;
    assert_eq!(slot, 7);
    println!("MISSION w141 regen {slot}");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave141_bunker() {
    let Some(mut trip) = load_test_session_mode("t14", GameMode::KillFest, true) else {
        return;
    };
    let rt = trip.mission_runtime.as_mut().unwrap();
    let id = rt.object_id("t01").unwrap();
    let gun = rt.artillery.get_mut(&id).unwrap();
    assert_eq!((gun.shooter.armor, gun.shooter.internal), (15000., 10000.));
    assert_eq!(gun.weapons.len(), 2);
    let owner = gun.owner_id();
    let position = trip.world.bunker_colliders[&owner].center;
    let mut shot = Projectile::handgun(99, 1, position, Vec3::Z);
    gun.shooter.damage_scale = 1.;
    let mut sim = script123();
    sim.vehicles.clear();
    sim.mission_runtime
        .as_mut()
        .unwrap()
        .artillery
        .insert(2, gun.clone());
    let predicates = |sim: &mut crate::SimSession| {
        ["isAirborne", "isVehicleDrivable", "isVehicleUsable"]
            .map(|s| builtin123(sim, s, &[Int(2)]).0)
    };
    let live = predicates(&mut sim);
    assert_eq!(live, [false, true, true]);
    let mut events = Vec::new();
    for damage in [15000., 9999., 1., 1.] {
        shot.damage = damage;
        rt.hit_artillery(&mut trip.world, &shot, position, &mut events);
        assert_eq!(rt.artillery[&id].is_dead(), damage == 1.);
    }
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, SimEvent::VehicleDestroyed { .. }))
            .count(),
        1
    );
    assert!(!trip.world.bunker_colliders.contains_key(&owner));
    sim.mission_runtime
        .as_mut()
        .unwrap()
        .artillery
        .insert(2, rt.artillery[&id].clone());
    let dead = predicates(&mut sim);
    assert_eq!(dead, [false; 3]);
    let Some(police) = load_test_session_mode("t24", GameMode::KillFest, true) else {
        return;
    };
    let police = police
        .mission_runtime
        .as_ref()
        .unwrap()
        .artillery
        .values()
        .next()
        .unwrap();
    assert_eq!(
        (police.shooter.armor, police.shooter.internal),
        (75000., 10000.)
    );
    println!(
        "MISSION w141 bunker {live:?} {dead:?} {}",
        police.weapons.len()
    );
}

#[test]
fn wave141_fleet_edges() {
    use i82_formats::ascii::{parse_cdf, parse_vdf};
    let cdf = parse_cdf("Entity_Data {\n Name = Test\n}\nChassis_Data {\n Name = Test\n Armor = 50\n Internal = 100\n}").unwrap();
    let vdf = parse_vdf(
        "Vehicle_Object\nVehicle_Data {\n Chassis = test.cdf\n Armor = 25\n Internal = 12\n}",
    )
    .unwrap();
    let mut rows = vec![];
    for chassis in [
        "chelicop1.cdf",
        "cheliufo.cdf",
        "crobot.cdf",
        "cxmindr2.cdf",
        "aaepbkr1.cdf",
    ] {
        let spec =
            crate::VehiclePhysicsSpec::from_vdf_cdf_sbx("test.vdf", &vdf, chassis, &cdf, None);
        assert_eq!((spec.max_armor, spec.max_internal), (75., 112.));
        assert!(spec.bbox_min.cmplt(spec.bbox_max).all());
        if spec.is_bunker() {
            assert_eq!(spec.ped_door_local, Vec3::new(0.4, 0.1, -4.5));
        }
        let mut car =
            VehicleState::spawn(1, 1, "Test", true, false, spec, Vec3::ZERO, Quat::IDENTITY);
        assert!(!car.apply_damage(75., 1));
        assert_eq!((car.armor, car.internal), (0., 112.));
        assert!(car.apply_damage(112., 1));
        rows.push((car.spec.locomotion, car.spec.is_bunker()));
    }
    assert_eq!(rows.iter().filter(|(_, b)| *b).count(), 3);
    for (kind, blast) in [
        (ChassisLocomotion::TurretBunker, false),
        (ChassisLocomotion::HoverAircraft, false),
        (ChassisLocomotion::Wheeled, true),
    ] {
        let mut cars = wave103_roster();
        cars[1].spec.locomotion = kind;
        let at = cars[1].position;
        let mut shot = Projectile::handgun(99, 1, at, Vec3::Z);
        shot.damage = 1_000_000.;
        let mut blasts = vec![];
        crate::weapons::apply_projectile_hit(
            &shot,
            at,
            Some(1),
            &mut cars,
            &mut vec![],
            &mut blasts,
        );
        assert!(cars[1].destroyed);
        assert_eq!(!blasts.is_empty(), blast);
    }
    println!("DAMAGE w141 fleet {rows:?}");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave141_messages() {
    let Some(mut sim) = load_test_session_mode("t14", GameMode::KillFest, true) else {
        return;
    };
    let table = sim.simtext.as_ref().unwrap();
    let mut cars = wave103_roster();
    for (teams, scores, expected) in [
        (0, [1, 0], "You have won!"),
        (0, [0, 1], "Red has won!"),
        (0, [1, 1], "It's a tie!!"),
        (2, [1, 0], "Your team has won!"),
        (2, [0, 1], "Red team has won!"),
    ] {
        let mut mode = ModeRuntime::new(GameMode::KillFest, &sim.world, &cars);
        mode.team_count = teams;
        mode.condition_limit = 1;
        for (row, points) in mode.scores.iter_mut().zip(scores) {
            row.score = points;
        }
        mode.step_with_pedestrians(
            FIXED_DT,
            &sim.world,
            &mut cars,
            &[],
            Some(table),
            &mut vec![],
        );
        assert_eq!(mode.status_banner, expected);
    }
    let mut rows = Vec::new();
    for (foot, kind) in [
        (true, ChassisLocomotion::Wheeled),
        (false, ChassisLocomotion::Wheeled),
        (false, ChassisLocomotion::TurretBunker),
    ] {
        cars[1].spec.locomotion = kind;
        for viewer in [1, 2, 3] {
            rows.push(
                messages::death(table, &cars[1], Some(&cars[0]), foot, Some(viewer)).unwrap(),
            );
        }
    }
    assert_eq!(rows[0], "You mowed down Red ");
    assert_eq!(rows[4], "Blue roasted you in a burning wreck");
    assert_eq!(rows[8], "Blue barbequed Red in a burning bunker");
    cars[1].occupied = false;
    assert!(messages::death(table, &cars[1], Some(&cars[0]), false, Some(1)).is_none());
    assert!(sim.end_mission_incomplete());
    assert!(!sim.end_mission_incomplete());
    assert_eq!(sim.feed.last().unwrap(), "Mission Incomplete");
    let mut cheat = script123();
    cheat.simtext = sim.simtext.take();
    cheat.apply_cheat_code("IMLAME");
    assert!(cheat.mission_runtime.as_ref().unwrap().result_locked());
    assert_eq!(cheat.feed.last().unwrap(), "Cheater!");
    println!("MISSION w141 feed {rows:?}");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave141_objectives() {
    let Some(sim) = load_test_session_mode("m02", GameMode::CaptureTheTrout, false) else {
        return;
    };
    let table = sim.simtext.as_ref().unwrap();
    let mut cars = wave103_roster();
    let local = Some((1, 1));
    let mut rows = vec![];
    for action in [
        TroutAction::Score,
        TroutAction::Save,
        TroutAction::Take,
        TroutAction::Killed,
    ] {
        for (actor, team) in [(0, 2), (1, 1), (2, 4)] {
            rows.push(messages::trout(table, action, team, &cars[actor], local, Some(4)).unwrap());
        }
    }
    assert_eq!(rows[0], "You scored with Red team's trout");
    assert_eq!(rows[4], "Red has saved your trout");
    assert_eq!(rows[8], "Sky has taken Grey team's trout");
    assert_eq!(rows[10], "Red was killed with your trout");
    assert!(messages::trout(table, TroutAction::Killed, 2, &cars[0], local, Some(1)).is_none());
    let mut ctt = ModeRuntime::new(GameMode::CaptureTheTrout, &sim.world, &cars);
    let blue = ctt.trouts.iter_mut().find(|t| t.team == 1).unwrap();
    blue.carrier_vehicle_id = Some(2);
    let mut saved = vec![];
    ctt.record_kill(2, Some(1), &cars, Some(table), &mut saved);
    assert_eq!(saved.len(), 1);
    assert!(
        saved
            .iter()
            .any(|e| matches!(e, SimEvent::FeedMessage(m) if m == "You have saved your trout"))
    );
    let mut mode = ModeRuntime::new(GameMode::HotPotato, &sim.world, &cars);
    let potato = mode.potato.as_mut().unwrap();
    potato.carrier_vehicle_id = Some(1);
    potato.timer = FIXED_DT;
    let mut events = vec![];
    mode.step_with_pedestrians(
        FIXED_DT,
        &sim.world,
        &mut cars,
        &[],
        Some(table),
        &mut events,
    );
    assert!(events.iter().any(|e| matches!(e, SimEvent::VehicleDestroyed{message,..} if message == "You held the hot potato too long!")));
    println!("MISSION w141 objectives {rows:?}");
}
