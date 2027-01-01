//! Sounds the original plays that were missing: impacts, landings, horns, target keys.

use crate::{FIXED_DT, PlayerCommand, SimEvent, SimSession, modes::GameMode};
use glam::Vec3;

fn load() -> SimSession {
    crate::tests::load_test_session_mode("m10", GameMode::KillFest, false).unwrap()
}

fn sounds(events: &[SimEvent]) -> Vec<&str> {
    events
        .iter()
        .filter_map(|e| match e {
            SimEvent::Impact { sound, .. } | SimEvent::GateSound { sound, .. } => {
                Some(sound.as_str())
            }
            _ => None,
        })
        .collect()
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn a_hard_landing_thuds_and_a_soft_one_does_not() {
    for (height, loud) in [(0.3, false), (8., true)] {
        let mut sim = load();
        for _ in 0..80 {
            sim.step(FIXED_DT, &PlayerCommand::default());
        }
        sim.vehicles[0].position.y += height;
        let mut heard = false;
        for _ in 0..240 {
            let events = sim.step(FIXED_DT, &PlayerCommand::default());
            heard |= sounds(&events).contains(&"tconimpa.wav");
        }
        assert_eq!(heard, loud, "{height} m");
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn hitting_a_building_is_heard() {
    let mut sim = load();
    assert!(sim.world.collision_sound(None).is_some());
    let solid: Vec<_> = (0..4000)
        .filter(|&id| sim.world.collision_sound(Some(id)).is_some())
        .collect();
    assert!(!solid.is_empty());
    // Drive at full speed in many directions until something solid is struck.
    let start = sim.vehicles[0].position;
    let heard = (0..16).any(|i| {
        let turn = glam::Quat::from_rotation_y(i as f32 * std::f32::consts::TAU / 16.);
        sim.vehicles[0].reset_at(start, turn);
        sim.vehicles[0].velocity = turn * Vec3::Z * 35.;
        let mut cmd = PlayerCommand::default();
        cmd.vehicle.throttle = 1.;
        (0..400).any(|_| sounds(&sim.step(FIXED_DT, &cmd)).contains(&"rockhit.wav"))
    });
    assert!(heard);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn horns_last_as_long_as_the_key_and_target_keys_answer() {
    let mut sim = load();
    let mut cmd = PlayerCommand::default();
    cmd.vehicle.horn = true;
    sim.step(FIXED_DT, &cmd);
    assert!(sim.vehicles[0].horn_time > 0.3);
    for _ in 0..40 {
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    assert_eq!(sim.vehicles[0].horn_time, 0.);

    for (others, want) in [(true, true), (false, false)] {
        if others {
            let near = sim.vehicles[0].position + sim.vehicles[0].forward() * 30.;
            sim.vehicles[1].position = near;
            sim.vehicles[1].team = 2;
            sim.vehicles[0].team = 1;
        } else {
            sim.vehicles.truncate(1);
            sim.vehicle_weapons.truncate(1);
            sim.vehicle_specials.truncate(1);
        }
        let cmd = PlayerCommand {
            cycle_target_enemy: true,
            ..Default::default()
        };
        let events = sim.step(FIXED_DT, &cmd);
        assert!(
            events
                .iter()
                .any(|e| matches!(e, SimEvent::TargetKey { found } if *found == want))
        );
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn a_script_brings_down_what_weapons_cannot() {
    for (level, names) in [("t09", vec!["Tunnel1"]), ("t14", vec!["propA1", "propB7"])] {
        let mut sim =
            crate::tests::load_test_session_mode(level, GameMode::KillFest, true).unwrap();
        for name in names {
            let prop = sim
                .world
                .breakables
                .iter()
                .find(|b| b.name.eq_ignore_ascii_case(name))
                .unwrap_or_else(|| panic!("{level} {name}"))
                .clone();
            sim.world
                .damage_direct_prop(prop.prop_id, 1e9, Vec3::ZERO, &mut Vec::new());
            let state = |sim: &SimSession| {
                sim.world
                    .breakables
                    .iter()
                    .any(|b| b.prop_id == prop.prop_id && b.broken)
            };
            assert!(!state(&sim), "{level} {name}");
            sim.destroy_mission_building(prop.prop_id);
            assert!(state(&sim), "{level} {name}");
        }
    }
}
