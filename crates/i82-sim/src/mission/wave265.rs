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
                gait: PathGait::Round(30.),
            },
        );
        let at = Vec3::from_array(rt.script.paths[0].points[0]);
        rt.actor_orders
            .insert("Creep3".into(), ActorOrder::Goto(at));
    });
    assert!(fired > 0 && moved > 4., "{fired} shots, {moved} m");
}

#[test]
fn a_round_is_joined_at_the_nearest_point_still_ahead() {
    let road = [0., 100., 200., 300.].map(|x| [x, 0., 0.]);
    let at = |x| path_entry(&road, Vec3::new(x, 5., 10.));
    assert_eq!([at(-20.), at(70.), at(120.), at(290.)], [0, 1, 2, 3]);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn a_driver_sent_round_a_path_starts_over_and_reports_each_round_once() {
    let Some(mut sim) =
        crate::tests::load_test_session_mode("t01", crate::GameMode::KillFest, true)
    else {
        return;
    };
    let i = (0..sim.vehicles.len())
        .find(|&i| sim.vehicles[i].mission_driver.is_some() && !sim.vehicles[i].is_player)
        .expect("a driver");
    let name = sim.vehicles[i].mission_driver.clone().unwrap();
    let rt = sim.mission_runtime.as_mut().unwrap();
    let path = rt
        .script
        .paths
        .iter()
        .position(|p| p.points.len() > 2)
        .unwrap();
    let points = rt.script.paths[path].points.clone();
    for (gait, rounds) in [(PathGait::Round(40.), 2), (PathGait::Exact, 1)] {
        let rt = sim.mission_runtime.as_mut().unwrap();
        rt.threads.clear();
        rt.path_ends.clear();
        rt.routes.insert(
            name.clone(),
            Route::Path {
                path,
                index: 0,
                speed: 10.,
                intent: PathIntent::Travel,
                gait,
            },
        );
        rt.actor_orders
            .insert(name.clone(), ActorOrder::Goto(Vec3::from_array(points[0])));
        let mut ends = 0;
        for _ in 0..2 {
            for p in &points {
                sim.vehicles[i].position = Vec3::from_array(*p);
                sim.step(FIXED_DT, &PlayerCommand::default());
            }
            let rt = sim.mission_runtime.as_mut().unwrap();
            ends += usize::from(rt.path_ends.remove(&name));
        }
        assert_eq!(ends, rounds, "{gait:?}");
    }
}
