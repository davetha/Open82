use super::*;
use crate::PlayerCommand;

fn board(sim: &mut SimSession, cmd: &mut PlayerCommand) {
    let car = &sim.vehicles[0];
    let d = car.rotation * car.spec.ped_door_local;
    sim.pedestrian.position = car.position + d;
    sim.pedestrian.velocity = Vec3::ZERO;
    sim.pedestrian.yaw = (-d.x).atan2(-d.z);
    cmd.toggle_exit_enter = true;
}
fn interact(sim: &mut SimSession, cmd: &mut PlayerCommand, name: &str) {
    let sw = sim
        .world
        .switches
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case(name))
        .unwrap();
    sim.pedestrian.position = sw.position + sw.forward;
    sim.pedestrian.velocity = Vec3::ZERO;
    sim.pedestrian.yaw = (-sw.forward.x).atan2(-sw.forward.z);
    cmd.toggle_exit_enter = true;
}
// Keep the unedited retail thread table. Only stage poses, inputs and
// damageable targets. No VM globals, clocks or verdicts are injected.
fn run(level: &str, expected: &[&[usize]], announcement: usize, commit: usize, win: bool) {
    let Some(mut sim) = load_test_session_mode(level, GameMode::KillFest, true) else {
        return;
    };
    let mut prev = BTreeSet::new();
    let mut phases = vec![];
    let mut results = vec![];
    let mut announced = None;
    let mut kills = vec![];
    let mut impacts = vec![];

    for t in 0..commit + 20 {
        let mut cmd = PlayerCommand::default();
        let rt = sim.mission_runtime.as_ref().unwrap();
        if t < 120 || level == "t05" {
            cmd.vehicle.throttle = 0.3;
        }
        // The player is put in the middle of the base's traffic here.
        if level == "t05" && (650..1800).contains(&t) {
            for car in &mut sim.vehicles[1..] {
                car.velocity = Vec3::ZERO;
            }
        }
        match level {
            "a01" => {
                if t == 1300 {
                    board(&mut sim, &mut cmd);
                } else if let Some(path) = match t {
                    2800 => Some(3),
                    3400 => Some(4),
                    4000 => Some(2),
                    4100 => Some(6),
                    4200 => Some(7),
                    _ => None,
                } {
                    stage_trip_car(
                        &mut sim.vehicles[0],
                        rt.path_anchor(path).unwrap(),
                        Vec3::Z,
                        0.,
                    );
                } else if (4300..4600).contains(&t) && t % 20 == 0 {
                    let p = (t - 4300) / 20 % 5;
                    let pos = if p == 4 {
                        rt.placements[&6].0
                    } else {
                        rt.path_anchor((8 + p) as i32).unwrap()
                    };
                    stage_trip_car(&mut sim.vehicles[0], pos, Vec3::Z, 0.);
                }
            }
            "a02" => {
                if t == 4400 || t == 5000 {
                    let path = if t == 4400 { 4 } else { 2 };
                    stage_trip_car(
                        &mut sim.vehicles[0],
                        rt.path_anchor(path).unwrap(),
                        Vec3::Z,
                        0.,
                    );
                }
                if matches!(t, 5100 | 5220 | 5340) {
                    let i = actor(&sim, &format!("Racer{}", 1 + (t - 5100) / 120));
                    let v = &mut sim.vehicles[i];
                    v.armor = 0.;
                    v.internal = 1.;
                    let pos = v.position;
                    stage_trip_car(&mut sim.vehicles[0], pos - Vec3::Z * 10., Vec3::Z, 0.);
                    cmd.fire_hardpoint = Some(0);
                }
            }
            "t05" => match t {
                120 => stage_trip_car(
                    &mut sim.vehicles[0],
                    rt.path_anchor(6).unwrap() - Vec3::Z * 23.,
                    Vec3::Z,
                    18.,
                ),
                220 | 300 => {
                    let i = actor(&sim, if t == 220 { "wavetwo1" } else { "wavetwo2" });
                    let v = &mut sim.vehicles[i];
                    v.armor = 0.;
                    v.internal = 1.;
                    let pos = v.position;
                    stage_trip_car(&mut sim.vehicles[0], pos - Vec3::Z * 10., Vec3::Z, 0.);
                    cmd.fire_hardpoint = Some(usize::from(t == 220));
                }
                400 => {
                    sim.vehicles[0].velocity = Vec3::ZERO;
                    cmd.toggle_exit_enter = true;
                }
                470 => interact(&mut sim, &mut cmd, "switch1"),
                650 => {
                    sim.pedestrian.position = rt.path_anchor(7).unwrap();
                }
                800 | 950 | 1100 => {
                    let name = format!("gen{}", 1 + (t - 800) / 150);
                    let b = sim
                        .world
                        .breakables
                        .iter_mut()
                        .find(|b| b.name.eq_ignore_ascii_case(&name))
                        .unwrap();
                    b.hp = 1.;
                    // From the ground: the top half is mostly air between the masts.
                    sim.pedestrian.position =
                        b.center - Vec3::Z * (b.half_extents.z + 3.) - Vec3::Y * b.half_extents.y;
                    sim.pedestrian.velocity = Vec3::ZERO;
                    sim.pedestrian.yaw = 0.;
                    cmd.pedestrian.fire_handgun = true;
                }
                1500 => sim.pedestrian.position = rt.path_anchor(15).unwrap(),
                1600 => interact(&mut sim, &mut cmd, "switch2"),
                1800 => board(&mut sim, &mut cmd),
                1950 => stage_trip_car(
                    &mut sim.vehicles[0],
                    rt.placements[&1].0 - Vec3::Z * 45.,
                    Vec3::Z,
                    0.,
                ),
                _ => {}
            },
            "t25" if t == 200 => {
                sim.pedestrian.position.y += 14.;
                sim.pedestrian.grounded = false;
            }
            // The fall is under test, so the robot may not get there first.
            "t25" if t == 0 => {
                for loadout in &mut sim.vehicle_weapons[1..] {
                    loadout.clear();
                }
            }
            // Nor may it throw the falling player on with its body.
            "t25" if (201..=345).contains(&t) => {
                for car in &mut sim.vehicles[1..] {
                    car.velocity = Vec3::ZERO;
                }
            }
            "t21" if (120..=601).contains(&t) => {
                let pos = rt.path_anchor(9).unwrap();
                let v = &mut sim.vehicles[0];
                v.armor = 0.;
                v.internal = 1.;
                stage_trip_car(v, pos, Vec3::Z, 0.);
            }
            _ => {}
        }
        for e in sim.step(FIXED_DT, &cmd) {
            match e {
                SimEvent::LarsImpact { .. } => impacts.push(t),
                SimEvent::MissionResult { succeeded, quip } => {
                    assert_eq!(
                        quip.as_deref(),
                        match level {
                            "t08" => Some("Don't think you're digging your way out of that one."),
                            "t21" => Some("Sizzle..."),
                            "t25" => Some("Elvis has left the building..."),
                            _ => None,
                        }
                    );
                    results.push((t, succeeded));
                }
                SimEvent::VehicleDestroyed {
                    target_id,
                    attacker_id,
                    ..
                } => {
                    kills.push((t, target_id, attacker_id));
                }
                _ => {}
            }
        }
        let rt = sim.mission_runtime.as_ref().unwrap();
        if prev != rt.active_objectives {
            prev.clone_from(&rt.active_objectives);
            phases.push((t, prev.iter().copied().collect::<Vec<_>>()));
        }
        if announced.is_none() && (rt.is_succeeded() || rt.is_failed()) {
            assert!(!rt.result_locked());
            announced = Some(t);
        }
    }
    println!("Trip {level} {phases:?} {kills:?} {impacts:?} {announced:?} {results:?}");
    let rt = sim.mission_runtime.as_ref().unwrap();
    assert_eq!(
        phases.iter().map(|p| p.1.as_slice()).collect::<Vec<_>>(),
        expected
    );
    assert_eq!(announced, Some(announcement));
    assert_eq!(results, [(commit, win)]);
    assert!(rt.result_locked());
    assert_eq!((rt.is_succeeded(), rt.is_failed()), (win, !win));
    match level {
        "a01" => assert_eq!((rt.globals[6], rt.globals[10]), (3, 3)),
        "a02" => {
            assert_eq!(rt.globals[12], 3);
            assert_eq!(
                kills,
                [(5102, 2, Some(1)), (5222, 3, Some(1)), (5343, 4, Some(1))]
            );
        }
        "t05" => {
            assert_eq!(
                (
                    rt.globals[79],
                    rt.globals[82],
                    rt.globals[85],
                    rt.globals[86]
                ),
                (8, 2, 3, 1)
            );
            assert_eq!(kills, [(225, 4, Some(1)), (302, 5, Some(1))]);
        }
        "t08" => {
            // No script command starts a driver while the player idles, so nobody fights.
            assert_eq!(kills, []);
            assert_eq!(rt.globals[145], 4);
        }
        "t21" => {
            assert_eq!(impacts, [602]);
            assert_eq!(
                kills,
                [(602, 1, Some(sim.vehicles[actor(&sim, "LARS")].id))]
            );
        }
        "t25" => assert_eq!(kills, [(334, 1, None)]),
        _ => unreachable!(),
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave129_training_laps() {
    run(
        "a01",
        &[&[2], &[1, 2], &[], &[3], &[4], &[5], &[6], &[]],
        4759,
        4999,
        true,
    )
}
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave129_training_racers() {
    run(
        "a02",
        &[&[1], &[2], &[3], &[4], &[5], &[]],
        5727,
        5967,
        true,
    )
}
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave129_t05_escape() {
    run(
        "t05",
        &[
            &[1],
            &[2],
            &[],
            &[3],
            &[],
            &[4],
            &[5],
            &[6],
            &[7],
            &[8],
            &[],
        ],
        2912,
        2992,
        true,
    )
}
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave129_t08_timeout() {
    run("t08", &[&[1], &[]], 21008, 21248, false)
}
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave129_t21_lars() {
    run("t21", &[&[1], &[1, 2], &[]], 602, 1082, false)
}
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave129_t25_fall() {
    run("t25", &[&[1], &[]], 462, 702, false)
}
