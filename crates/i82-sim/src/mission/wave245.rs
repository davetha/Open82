use super::{wave64::parked_session, *};
use crate::{FIXED_DT, GameMode, PlayerCommand, SimSession, tests::load_test_session_mode};

fn with_walker(at: Vec3, order: ActorOrder) -> (SimSession, i32) {
    let mut sim = parked_session();
    let rt = sim.mission_runtime.as_mut().unwrap();
    rt.script.objects.push("walker".into());
    let id = rt.object_id("walker").unwrap();
    rt.pedestrians.insert(
        id,
        PedestrianState {
            position: at,
            ..Default::default()
        },
    );
    rt.actor_orders.insert("walker".into(), order);
    (sim, id)
}

fn walker(sim: &SimSession, id: i32) -> &PedestrianState {
    &sim.mission_runtime.as_ref().unwrap().pedestrians[&id]
}

#[test]
fn wave245_people_on_foot_can_be_shot_dead() {
    let at = Vec3::new(150., 0., 150.);
    let (mut sim, id) = with_walker(at, ActorOrder::Sit);
    sim.step(FIXED_DT, &PlayerCommand::default());
    let seen = sim.remote_pedestrians.clone();
    assert_eq!((seen.len(), seen[0].peer_id), (1, person_id(id)));
    let owner = sim.vehicles[0].id;
    for shot in 0..10 {
        assert!(walker(&sim, id).health > 0., "died after {shot}");
        let from = at + Vec3::new(0., 1., -4.);
        sim.projectiles
            .push(Projectile::handgun(900 + shot, owner, from, Vec3::Z));
        for _ in 0..10 {
            sim.step(FIXED_DT, &PlayerCommand::default());
        }
    }
    assert_eq!(walker(&sim, id).health, 0.);
    assert!(sim.remote_pedestrians[0].is_dead());
}

#[test]
fn wave245_a_moving_car_runs_people_over() {
    let at = Vec3::new(150., 0., 150.);
    let (mut sim, id) = with_walker(at, ActorOrder::Sit);
    sim.vehicles[0].position = at - Vec3::Z * 4. + Vec3::Y * 0.5;
    sim.vehicles[0].rotation = Quat::IDENTITY;
    sim.vehicles[0].velocity = Vec3::Z * 30.;
    for _ in 0..30 {
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    assert_eq!(walker(&sim, id).health, 0.);
}

#[test]
fn wave245_an_attacker_on_foot_shoots_the_player() {
    let (mut sim, id) = with_walker(Vec3::new(150., 0., 150.), ActorOrder::Attack("user".into()));
    let objects = &mut sim.mission_runtime.as_mut().unwrap().script.objects;
    if !objects.iter().any(|n| n.eq_ignore_ascii_case("user")) {
        objects.push("USER".into());
    }
    sim.player_control = ControlMode::OnFoot;
    sim.pedestrian.position = Vec3::new(150., 0., 170.);
    let health = sim.pedestrian.health;
    for _ in 0..200 {
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    assert!(sim.pedestrian.health < health, "never hit");
    let gap = walker(&sim, id).position.distance(sim.pedestrian.position);
    // 0x100272f0: facing each other, the gunman steps back.
    assert!((20. ..25.).contains(&gap), "{gap} m away");
}

#[cfg_attr(no_game_data, ignore = "needs the game files")]
#[test]
fn wave245_a_bailed_out_driver_can_be_finished_off() {
    let Some(mut sim) = load_test_session_mode("t05", GameMode::KillFest, true) else {
        return;
    };
    sim.step(FIXED_DT, &PlayerCommand::default());
    let i = sim
        .vehicles
        .iter()
        .position(|v| !v.is_player && !v.mission_hidden && v.mission_driver.is_some())
        .unwrap();
    let name = sim.vehicles[i].mission_driver.clone().unwrap();
    let rt = sim.mission_runtime.as_mut().unwrap();
    assert!(rt.unseat_driver(&mut sim.vehicles[i], &sim.world, true));
    let id = rt.object_id(&name).unwrap();
    sim.step(FIXED_DT, &PlayerCommand::default());
    let body = |sim: &SimSession| {
        sim.remote_pedestrians
            .iter()
            .find(|p| p.peer_id == person_id(id))
            .cloned()
    };
    assert_eq!(body(&sim).unwrap().model.as_deref(), Some("dickie.sbx"));
    sim.mission_runtime
        .as_mut()
        .unwrap()
        .pedestrians
        .get_mut(&id)
        .unwrap()
        .health = 1.;
    // They stand at the door, where the car would take the bullet.
    sim.vehicles[i].position += Vec3::Y * 40.;
    let at = walker(&sim, id).position;
    let owner = sim.vehicles[0].id;
    sim.projectiles.push(Projectile::handgun(
        9000,
        owner,
        at + Vec3::new(0.2, 1., 0.),
        Vec3::X,
    ));
    for _ in 0..3 {
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    assert!(body(&sim).unwrap().is_dead());
}

#[test]
fn wave245_a_parked_car_is_not_its_driver() {
    let mut sim = parked_session();
    sim.player_control = ControlMode::OnFoot;
    let health = sim.pedestrian.health;
    sim.apply_remote_parked_damage(9, 1e7, Some("rocket"));
    assert!(sim.vehicles[0].destroyed);
    assert_eq!(sim.pedestrian.health, health);
}

#[test]
fn wave258_a_blast_pushes_the_owners_car_online() {
    let (mut shooter, mut owner) = (parked_session(), parked_session());
    let id = shooter.vehicles[0].id;
    let at = shooter.vehicles[0].position - Vec3::X * 3.;
    crate::weapons::apply_explosion_knockback(&mut shooter.vehicles[0], at, 5_000.);
    let moved = shooter.vehicles[0].velocity;
    let push = shooter.take_net_push(id).expect("a push to send");
    assert!(shooter.take_net_push(id).is_none());
    owner.apply_remote_push(None, push);
    assert!(moved.length() > 0.5);
    assert_eq!(owner.vehicles[0].velocity, moved);
}
