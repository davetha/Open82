use super::*;

#[cfg_attr(no_game_data, ignore = "needs the game files")]
#[test]
fn improvised_courses_are_spread_out_and_drivable() {
    std::thread::scope(|scope| {
        for n in 1..=15 {
            scope.spawn(move || {
                let level = format!("m{n:02}");
                let Some(mut sim) = tests::load_test_session_mode(&level, GameMode::Race, true)
                else {
                    return;
                };
                let gates = sim.mode_runtime.race.as_ref().unwrap().checkpoints.clone();
                assert!(gates.len() >= 3, "{level}");
                for (i, a) in gates.iter().enumerate() {
                    let leg = a.distance(gates[(i + 1) % gates.len()]);
                    assert!(leg >= 75., "{level} leg {i}: {leg}");
                }
                for _ in 0..(150. / FIXED_DT) as usize {
                    sim.step(FIXED_DT, &PlayerCommand::default());
                }
                let rows = sim.mode_runtime.scores.iter();
                let drivers: Vec<_> = rows.filter(|r| r.vehicle_id != 1).collect();
                let on_the_way = drivers
                    .iter()
                    .filter(|r| r.laps > 0 || r.next_checkpoint > 0)
                    .count();
                assert!(on_the_way * 2 > drivers.len(), "{level}: {on_the_way}");
            });
        }
    });
}
