//! Collision shapes: sloped banks, wrecks, gun emplacements and the restored motorcycle.
use glam::{Quat, Vec3, Vec3Swizzles};

use crate::{FIXED_DT, VehicleInput, modes::GameMode, vehicle::step_vehicle};

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave247_sloped_bank_stops_a_car() {
    let Some(sim) = crate::tests::load_test_session_mode("m01", GameMode::KillFest, false) else {
        return;
    };
    let silo = sim
        .world
        .mesh_colliders
        .iter()
        .find(|m| m.name.contains("a_49mnrm") && !m.bank_tris.is_empty())
        .expect("a missile silo with an earth bank");
    let middle = Vec3::new(silo.center.x, silo.min_y, silo.center.z);
    let mut stopped = 0;
    for i in 0..16 {
        let (s, c) = (i as f32 / 16. * std::f32::consts::TAU).sin_cos();
        let out = Vec3::new(s, 0., c);
        let mut car = sim.vehicles[0].clone();
        let start = middle + out * (silo.bounding_radius_xz + 6.);
        let y = sim.world.sample_ground(start + Vec3::Y * 3.).height;
        car.reset_at(
            start.with_y(y + 0.3),
            Quat::from_rotation_arc(Vec3::Z, -out),
        );
        car.engine_running = true;
        car.occupied = true;
        let input = VehicleInput {
            throttle: 1.,
            ..Default::default()
        };
        let mut nearest = f32::INFINITY;
        for _ in 0..300 {
            step_vehicle(&mut car, input, &sim.world, FIXED_DT);
            nearest = nearest.min((car.position - middle).xz().length());
        }
        stopped += u32::from(nearest > 3.);
    }
    assert!(
        stopped >= 14,
        "only {stopped} of 16 approaches were stopped"
    );
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave247_fallen_pylon_keeps_a_solid_wreck() {
    let Some(mut sim) = crate::tests::load_test_session_mode("t03", GameMode::KillFest, false)
    else {
        return;
    };
    let index = sim
        .world
        .breakables
        .iter()
        .position(|p| sim.world.wrecks.contains_key(&p.prop_id))
        .expect("a pylon with a wreck");
    let wreck = sim.world.wrecks[&sim.world.breakables[index].prop_id];
    assert!(!sim.world.mesh_colliders[wreck].active);
    sim.world.break_prop(index, Vec3::ZERO, &mut Vec::new());
    let mesh = &sim.world.mesh_colliders[wreck];
    assert!(mesh.active);
    let tri = mesh
        .wall_tris
        .iter()
        .max_by(|a, b| (a.max_y - a.min_y).total_cmp(&(b.max_y - b.min_y)))
        .expect("the wreck has sides");
    let (at, n) = ((tri.a + tri.b + tri.c) / 3., tri.normal);
    assert!(
        sim.world
            .solid_ray_fraction(at + n * 0.5, at - n * 0.5)
            .is_some(),
        "a shot passes through the wreck"
    );
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave247_trailer_gun_is_solid_to_its_tail() {
    let Some(sim) = crate::tests::load_test_session_mode("t24", GameMode::KillFest, false) else {
        return;
    };
    let longest = sim
        .world
        .bunker_colliders
        .values()
        .map(|b| b.half_extents)
        .max_by(|a, b| a.z.total_cmp(&b.z))
        .expect("t24 has trailer guns");
    assert!((4.5..6.5).contains(&longest.z), "{longest:?}");
    assert!((2.0..2.8).contains(&longest.x), "{longest:?}");
}

/// A key pressed in the "turn back" scene at the map's edge used to strand the car.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave247_key_in_the_turn_back_scene_gives_control_back() {
    let Some(mut sim) = crate::tests::load_test_session_mode("t11", GameMode::KillFest, true)
    else {
        return;
    };
    sim.mission_runtime.as_mut().unwrap().present_scenes();
    let run = |sim: &mut crate::SimSession, seconds: u32, until: &dyn Fn(bool) -> bool| {
        (0..seconds * 60).find(|t| {
            sim.vehicles[0].armor = sim.vehicles[0].spec.max_armor;
            let cmd = crate::PlayerCommand {
                skip_scene: *t == 30,
                ..Default::default()
            };
            for e in sim.step(FIXED_DT, &cmd) {
                if format!("{e:?}").contains("MissionVo") {
                    sim.mission_runtime.as_mut().unwrap().voice_length(1.);
                }
            }
            until(sim.mission_runtime.as_ref().unwrap().scene_playing())
        })
    };
    run(&mut sim, 60, &|playing| !playing).expect("the opening ends");
    // Thread 0 (PC 0-80) turns the car round within 175 m of its second argument.
    let rt = sim.mission_runtime.as_ref().unwrap();
    let edge = rt
        .script
        .threads
        .iter()
        .filter(|t| t.initial_pc == 0)
        .find_map(|t| rt.path_anchor(rt.globals[t.initial_slots[1] as usize]))
        .expect("an edge marker");
    let y = sim.world.sample_ground(edge.with_y(500.)).height;
    sim.vehicles[0].reset_at(edge.with_y(y + 0.5), Quat::IDENTITY);
    run(&mut sim, 10, &|playing| playing).expect("the turn back scene starts");
    assert!(
        run(&mut sim, 90, &|playing| !playing).is_some(),
        "stranded at {:?}",
        sim.vehicles[0].position
    );
}
