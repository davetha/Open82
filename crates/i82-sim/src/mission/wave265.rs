//! Scripted cars that guard or evade.
use super::*;
use crate::{FIXED_DT, GameMode, PlayerCommand, SimEvent, tests::load_test_session_mode};

/// Parks a t04 Creeper 40 m behind the player, nose towards them, and runs its order.
fn shots(order: impl Fn(&mut MissionRuntime, i32)) -> (usize, f32) {
    let mut sim = load_test_session_mode("t04", GameMode::KillFest, true).unwrap();
    let rt = sim.mission_runtime.as_mut().unwrap();
    rt.threads.clear();
    rt.camera_depth = 0;
    let user = rt.object_id("user").unwrap();
    order(rt, user);
    let i = sim
        .vehicles
        .iter()
        .position(|v| v.driver_name.contains("Lightning"))
        .unwrap();
    sim.vehicles[i].mission_driver = Some("Creep3".into());
    let id = sim.vehicles[i].id;
    let target = sim.pedestrian.position;
    let at = target - Vec3::Z * 40. + Vec3::Y * 0.5;
    sim.vehicles[i].reset_at(at, Quat::IDENTITY);
    sim.vehicles[i].mission_hidden = false;
    sim.vehicles[i].occupied = true;
    let (mut fired, mut moved) = (0, 0_f32);
    for _ in 0..240 {
        sim.pedestrian.health = 100.;
        for e in sim.step(FIXED_DT, &PlayerCommand::default()) {
            fired += usize::from(
                matches!(e, SimEvent::WeaponFired { vehicle_id, .. } if vehicle_id == id),
            );
        }
        moved = moved.max((sim.vehicles[i].position - at).with_y(0.).length());
    }
    (fired, moved)
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn a_guarding_car_stands_still_and_shoots() {
    let (fired, moved) = shots(|rt, user| {
        rt.guarding.insert("Creep3".into(), user);
        rt.actor_orders
            .insert("Creep3".into(), ActorOrder::Guard(Vec3::ZERO));
    });
    assert!(fired > 0 && moved < 4., "{fired} shots, {moved} m");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn an_evading_car_shoots_where_there_is_no_nav_mesh() {
    let (fired, moved) = shots(|rt, user| {
        rt.routes.insert(
            "Creep3".into(),
            Route::Path {
                path: 0,
                index: 0,
                speed: 40.,
                intent: PathIntent::Evade(user),
            },
        );
        let at = Vec3::from_array(rt.script.paths[0].points[0]);
        rt.actor_orders
            .insert("Creep3".into(), ActorOrder::Goto(at));
    });
    assert!(fired > 0 && moved > 4., "{fired} shots, {moved} m");
}
