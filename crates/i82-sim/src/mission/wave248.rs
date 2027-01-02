//! Open gates stay solid where their leaves stand. Team changes, lost connections and jumps.
use glam::{Quat, Vec3};

use crate::{
    FIXED_DT, PlayerCommand, SimSession,
    modes::GameMode,
    pedestrian::{ControlMode, PedestrianInput, PedestrianState},
};

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave248_open_gates_keep_solid_leaves() {
    for level in ["a01", "m03", "m04", "m09", "m12", "t05", "t06", "t23"] {
        let Some(mut sim) = crate::tests::load_test_session_mode(level, GameMode::KillFest, false)
        else {
            return;
        };
        let world = &mut sim.world;
        for gate in &mut world.gates {
            gate.is_open_state = true;
        }
        assert!(!world.gates.is_empty(), "{level}");
        for _ in 0..1200 {
            world.step_gates_and_switches(FIXED_DT);
        }
        for gate in &world.gates {
            let name = format!("{level} {} at {}", gate.model_file, gate.position);
            let closed = &world.mesh_colliders[gate.collider_idx.expect("closed leaves")];
            let open = &world.mesh_colliders[world.open_leaves[&gate.prop_id]];
            assert!(!closed.active && open.active, "{name}");
            // The middle of the doorway is free, up to the height of a car with a roof gun.
            let blocked = open.wall_tris.iter().any(|t| {
                t.min_y < closed.min_y + 2.
                    && t.max_y > closed.min_y + 0.4
                    && t.min_x < closed.center.x + 1.
                    && t.max_x > closed.center.x - 1.
                    && t.min_z < closed.center.z + 1.
                    && t.max_z > closed.center.z - 1.
            });
            assert!(!blocked, "{name}");
        }
        let gates = world.gates.clone();
        for gate in &mut world.gates {
            gate.is_open_state = false;
        }
        for _ in 0..1200 {
            world.step_gates_and_switches(FIXED_DT);
        }
        for gate in gates {
            assert!(world.mesh_colliders[gate.collider_idx.unwrap()].active);
            assert!(!world.mesh_colliders[world.open_leaves[&gate.prop_id]].active);
        }
    }
}

fn online_match() -> Option<SimSession> {
    let mut sim = crate::tests::load_test_session_mode("m10", GameMode::CaptureTheTrout, false)?;
    sim.set_local_peer_id(Some(7));
    sim.set_local_team(1);
    let at = sim.vehicles[0].position + Vec3::X * 60.;
    sim.upsert_remote_peer_state(
        9,
        "Skeeter".into(),
        2,
        "litstock.vdf".into(),
        None,
        at,
        Quat::IDENTITY,
        Vec3::ZERO,
        false,
        false,
        at,
        0.,
        Vec3::ZERO,
        true,
    );
    Some(sim)
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave248_trout_is_dropped_by_a_carrier_who_joins_its_team() {
    let Some(mut sim) = online_match() else {
        return;
    };
    let id = sim.vehicles[0].id;
    let blue = sim.mode_runtime.trouts.iter().position(|t| t.team == 2);
    let index = blue.expect("a second team's trout");
    sim.mode_runtime.trouts[index].carrier_vehicle_id = Some(id);
    sim.step(FIXED_DT, &PlayerCommand::default());
    assert_eq!(sim.mode_runtime.trouts[index].carrier_vehicle_id, Some(id));
    sim.set_local_team(2);
    sim.step(FIXED_DT, &PlayerCommand::default());
    assert_eq!(sim.mode_runtime.trouts[index].carrier_vehicle_id, None);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave248_losing_the_connection_clears_the_other_players() {
    let Some(mut sim) = online_match() else {
        return;
    };
    assert!(sim.vehicles.iter().any(|v| v.id == 9));
    sim.set_local_peer_id(None);
    assert!(sim.vehicles.iter().all(|v| v.id != 9));
    assert!(sim.remote_vehicle_ids.is_empty());
    assert_eq!(sim.vehicles.len(), sim.vehicle_weapons.len());
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave248_team_changes_on_foot_count() {
    let Some(mut sim) = online_match() else {
        return;
    };
    sim.player_control = ControlMode::OnFoot;
    sim.pedestrian.driver_team = Some(1);
    sim.set_local_team(2);
    assert_eq!(sim.pedestrian.driver_team, Some(2));
    let id = sim.vehicles[0].id;
    let row = sim.mode_runtime.scores.iter().find(|r| r.vehicle_id == id);
    assert_eq!(row.expect("own row").team, 2);
}

// Running and jumping off a ledge of 1.5 m was fatal through the forward speed alone.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave248_a_running_jump_down_is_survived() {
    let Some(sim) = crate::tests::load_test_session_mode("m10", GameMode::KillFest, false) else {
        return;
    };
    let world = &sim.world;
    let start = sim.vehicles[0].position;
    let survives = |lift: f32| {
        let ground = world.sample_ground(start + Vec3::Y * 2.).height;
        let mut ped = PedestrianState {
            position: start.with_y(ground + lift),
            velocity: Vec3::new(4.8, 6.2, 4.8),
            grounded: false,
            jumped: true,
            ..Default::default()
        };
        for _ in 0..300 {
            ped.step(PedestrianInput::default(), world, FIXED_DT);
            if ped.grounded {
                break;
            }
        }
        assert!(ped.grounded);
        ped.health > 0.
    };
    assert!(survives(1.5));
    assert!(!survives(8.));
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave248_everybody_starts_at_their_own_base() {
    let Some(sim) = crate::tests::load_test_session_mode("m10", GameMode::CaptureTheTrout, true)
    else {
        return;
    };
    assert!(sim.vehicles.len() > 2);
    for car in sim.vehicles.iter().filter(|v| v.occupied) {
        let nearest = sim
            .world
            .spawn_points
            .iter()
            .min_by(|a, b| {
                let far = |p: Vec3| p.distance_squared(car.position);
                far(a.position).total_cmp(&far(b.position))
            })
            .unwrap();
        assert_eq!(nearest.team, car.team, "{}", car.driver_name);
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave248_players_of_one_room_start_apart() {
    for mode in [GameMode::KillFest, GameMode::CaptureTheTrout] {
        let starts: Vec<_> = (0..4)
            .filter_map(|place| {
                let mut sim = crate::tests::load_test_session_mode("m10", mode, false)?;
                sim.set_local_peer_id(Some(place as u32 + 1));
                sim.place_for_match(place, place);
                Some(sim.vehicles[0].position)
            })
            .collect();
        for (i, a) in starts.iter().enumerate() {
            assert!(starts[..i].iter().all(|b| a.distance(*b) > 4.), "{mode:?}");
        }
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn two_of_one_team_start_apart_whoever_joined_between_them() {
    for level in ["m02", "m10"] {
        for team in [1, 2] {
            let starts = [(0, 0), (2, 1)].map(|(place, in_team)| {
                let mode = GameMode::CaptureTheTrout;
                let mut sim = crate::tests::load_test_session_mode(level, mode, false).unwrap();
                sim.set_local_peer_id(Some(place as u32 + 1));
                sim.set_local_team(team);
                sim.place_for_match(place, in_team);
                assert_eq!(sim.vehicles[0].team, team);
                sim.vehicles[0].position
            });
            assert!(starts[0].distance(starts[1]) > 4., "{level} team {team}");
        }
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave248_a_team_keeps_the_points_of_somebody_who_left() {
    let Some(mut sim) = online_match() else {
        return;
    };
    let own = sim.vehicles[0].id;
    for row in &mut sim.mode_runtime.scores {
        row.catches = if row.vehicle_id == own { 1 } else { 2 };
    }
    let again = sim.vehicles[1].position;
    let peer = |sim: &mut SimSession, id| {
        sim.upsert_remote_peer_state(
            id,
            "Pixley".into(),
            2,
            "litstock.vdf".into(),
            None,
            again,
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
            false,
            again,
            0.,
            Vec3::ZERO,
            true,
        );
    };
    peer(&mut sim, 10);
    sim.remove_remote_vehicle(9);
    sim.mp_is_host = true;
    sim.mode_runtime.time_limit_sec = 1.;
    for _ in 0..200 {
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    let end = sim.mode_runtime.result.as_ref().expect("time is up");
    assert_eq!((end.team, end.tied), (2, false));
}
