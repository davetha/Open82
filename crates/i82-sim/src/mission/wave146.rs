use super::{wave64::parked_session, wave78::wave103_roster, *};
use crate::{GameMode, PedAnimState, SimSession, modes::TroutState, pedestrian::RemotePedestrian};

fn arena() -> SimSession {
    let mut sim = parked_session();
    sim.mission_runtime = None;
    sim.vehicles = wave103_roster();
    sim.player_control = ControlMode::InVehicle(1);
    sim.mode_runtime.mode = GameMode::KillFest;
    sim
}

#[test]
fn wave146_labels() {
    let mut sim = arena();
    let origin = sim.player_position();
    let near = origin + Vec3::new(299., 600., 0.);
    let far = origin + Vec3::new(180., 0., 240.);
    sim.vehicles[1].position = near;
    sim.vehicles[3].occupied = false;
    sim.remote_pedestrians.push(RemotePedestrian {
        peer_id: 4,
        name: "Rose".into(),
        team: 2,
        position: near,
        velocity: Vec3::ZERO,
        yaw: 0.,
        grounded: true,
        anim: 0,
        model: None,
    });
    sim.mode_runtime.trouts = vec![TroutState {
        team: 2,
        home_pos: near,
        position: far,
        carrier_vehicle_id: Some(3),
        at_home: false,
        dropped_timer: 0.,
    }];
    let mut rows = Vec::new();
    for (mode, teams) in [
        (GameMode::Scored, 0),
        (GameMode::KillFest, 0),
        (GameMode::KillFest, 2),
        (GameMode::HotPotato, 0),
        (GameMode::CaptureTheTrout, 4),
        (GameMode::Race, 0),
    ] {
        sim.mode_runtime.mode = mode;
        sim.mode_runtime.team_count = teams;
        let red = sim.world_label_for_vehicle(2).unwrap();
        let sky = sim.world_label_for_vehicle(3).unwrap();
        assert_eq!(red.text, "Red");
        assert!(!red.at_near_plane && !sky.at_near_plane);
        assert_eq!(sky.palette_index, if teams > 1 { 1 } else { 2 });
        assert!(sim.world_label_for_vehicle(4).is_none());
        let ped = sim.world_label_for_pedestrian(4).map(|l| l.text);
        let base = sim.world_label_for_base(2).map(|l| l.text);
        assert_eq!(ped, (mode == GameMode::HotPotato).then_some("Rose"));
        assert_eq!(
            base,
            (mode == GameMode::CaptureTheTrout).then_some("Red Base")
        );
        rows.push((sky.palette_index, ped.is_some(), base.is_some()));
    }

    sim.local_peer_id = Some(7);
    sim.mode_runtime.mode = GameMode::HotPotato;
    sim.remote_pedestrians[0].anim = PedAnimState::Collapse as u8;
    assert!(sim.world_label_for_pedestrian(4).is_none());
    sim.remote_pedestrians[0].anim = 0;
    sim.remote_pedestrians[0].position = far;
    assert!(sim.world_label_for_pedestrian(4).is_none());
    sim.mode_runtime.mode = GameMode::CaptureTheTrout;
    sim.mode_runtime.trouts[0].home_pos = far;
    assert!(sim.world_label_for_base(2).is_none());
    sim.mode_runtime.trouts[0].home_pos = near;
    sim.simtext = Some(i82_formats::ascii::parse_simtext("65:Rouge").unwrap());
    assert_eq!(sim.world_label_for_base(2).unwrap().text, "Rouge");
    assert!(sim.world_label_for_base(1).is_none());
    sim.mission_runtime = parked_session().mission_runtime;
    assert!(sim.world_label_for_base(2).is_none());
    assert!(sim.world_label_for_vehicle(1).is_none());
    sim.mode_runtime.mode = GameMode::HotPotato;
    sim.remote_pedestrians[0].position = near;
    assert!(sim.world_label_for_pedestrian(4).is_none());
    println!("MISSION w146 labels {rows:?}");
}

#[test]
fn wave146_depth() {
    let mut sim = arena();
    sim.vehicles[0].engine_running = false;
    sim.vehicles[1].team = 0;
    sim.target_lock.targeted_vehicle_id = Some(2);
    let red = sim.world_label_for_vehicle(2).unwrap();
    assert_eq!(red.palette_index, 2, "a rival without a team is red");
    assert!(red.at_near_plane && !sim.target_lock.locked);
    assert!(sim.world_label_for_vehicle(1).unwrap().at_near_plane);
    assert!(!sim.world_label_for_vehicle(3).unwrap().at_near_plane);
    sim.vehicles[1].position.x += 300.;
    assert!(sim.world_label_for_vehicle(2).is_none());
    sim.vehicles[1].position.x -= 1.;
    sim.vehicles[1].engine_running = false;
    assert!(sim.world_label_for_vehicle(2).is_none());
    sim.vehicles[1].engine_running = true;
    sim.vehicles[1].threats.stall_timer = 1.;
    assert!(sim.world_label_for_vehicle(2).is_none());
    sim.vehicles[1].threats.stall_timer = 0.;
    sim.vehicles[1].driver_name.clear();
    assert!(sim.world_label_for_vehicle(2).is_none());
    assert!(sim.world_label_for_vehicle(999).is_none());
    sim.vehicles[1].driver_name = "Red".into();
    sim.pedestrian.position = sim.player_position();
    sim.player_control = ControlMode::OnFoot;
    sim.vehicles[0].occupied = false;
    let label = sim.world_label_for_vehicle(2).unwrap();
    assert_eq!(label.text, "Red");
    assert!(sim.world_label_for_pedestrian(1).unwrap().at_near_plane);
    println!(
        "MISSION w146 depth {} {}",
        label.palette_index, label.at_near_plane
    );
}

#[test]
fn wave146_immunity() {
    let mut sim = arena();
    sim.apply_cheat_code("SYRUP");
    assert!(!sim.world_label_for_vehicle(1).unwrap().cheater_flag);
    sim.apply_cheat_code("CUDDLE");
    assert_eq!(sim.world_label_for_vehicle(1).unwrap().text, "Loser");
    sim.simtext = Some(i82_formats::ascii::parse_simtext("63:Perdant").unwrap());
    sim.vehicles[2].engine_running = false;
    sim.vehicles[2].position.z += 310.;
    sim.apply_cheat_code("HUGS");
    let label = sim.world_label_for_vehicle(3).unwrap();
    assert_eq!(label.text, "Perdant");
    assert!(label.cheater_flag && !label.at_near_plane);
    sim.vehicles[2].destroyed = true;
    assert!(sim.world_label_for_vehicle(3).is_none());
    sim.vehicles[2].destroyed = false;
    sim.vehicles[2].regen = Some(Default::default());
    assert!(sim.world_label_for_vehicle(3).is_none());
    sim.vehicles[2].position = sim.player_position();
    sim.vehicles[2].engine_running = true;
    assert_eq!(sim.world_label_for_vehicle(3).unwrap().text, "Sky");
    sim.vehicles[2].mission_hidden = true;
    assert!(sim.world_label_for_vehicle(3).is_none());
    sim.vehicles[2].mission_hidden = false;
    sim.vehicles[2].regen = None;
    sim.vehicles[2].engine_running = false;
    sim.apply_cheat_code("HUGS");
    assert!(sim.world_label_for_vehicle(3).is_none());
    sim.vehicles[0].regen = Some(Default::default());
    assert!(!sim.world_label_for_vehicle(1).unwrap().cheater_flag);
    sim.vehicles[0].regen = None;
    sim.mode_runtime.match_over = true;
    assert_eq!(sim.world_label_for_vehicle(1).unwrap().text, "Blue");
    sim.mode_runtime.match_over = false;
    sim.player_control = ControlMode::OnFoot;
    sim.vehicles[0].occupied = false;
    let ped = sim.world_label_for_pedestrian(1).unwrap();
    assert_eq!(ped.text, "Perdant");
    assert!(ped.cheater_flag);
    sim.apply_cheat_code("CUDDLE");
    assert_eq!(sim.world_label_for_pedestrian(1).unwrap().text, "Blue");
    sim.pedestrian.health = 0.;
    assert!(sim.world_label_for_pedestrian(1).is_none());
    sim.apply_cheat_code("CUDDLE");
    sim.set_local_peer_id(Some(7));
    sim.pedestrian.health = 50.;
    sim.apply_cheat_code("CUDDLE");
    let online = sim.world_label_for_pedestrian(1).unwrap();
    assert!(!online.cheater_flag);
    println!(
        "MISSION w146 immunity {} {}",
        online.text, online.cheater_flag
    );
}

#[test]
fn wave146_smoke() {
    let mut car = wave103_roster().remove(0);
    car.spec.max_armor = 12500.;
    car.spec.max_internal = 7500.;
    let gray = [0_f32, 1., 2000., 5000., 7500., 9999., 10000., 20000.].map(|hp| {
        car.internal = hp.min(car.spec.max_internal);
        car.armor = hp - car.internal;
        car.damage_smoke_gray(1.)
    });
    assert_eq!(
        gray,
        [
            None,
            Some(0),
            Some(51),
            Some(127),
            Some(191),
            Some(254),
            None,
            None
        ]
    );
    car.internal = 7500.;
    car.armor = 500.;
    assert_eq!(car.damage_smoke_gray(0.01), None);
    assert_eq!(car.damage_smoke_gray(0.011), Some(204));
    car.destroyed = true;
    assert_eq!(car.damage_smoke_gray(1.), None);
    println!("MISSION w146 smoke {gray:?}");
}
