use super::*;
use crate::tests::load_test_session_mode;

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave142_roster() {
    let mut out = Vec::new();
    for (level, n, first, file) in [
        ("m02", 6, "The A Group", "vaoan999.vdf"),
        ("m05", 4, "Blue Llama", "vasny999.vdf"),
        ("m06", 4, "Radiator Mother", "vaoer996.vdf"),
        ("m09", 4, "Blue Llama", "vasny999.vdf"),
        ("m12", 6, "Radiator Mother", "vaoer996.vdf"),
        ("m14", 5, "Griffin Farquar", "vas0x999.vdf"),
        ("m15", 5, "Blue Llama", "vasny999.vdf"),
        ("m10", 4, "Stubbs", "vasau999.vdf"),
    ] {
        let Some(mut sim) = load_test_session_mode(level, GameMode::KillFest, true) else {
            return;
        };
        let bots: Vec<_> = sim
            .vehicles
            .iter()
            .filter(|c| c.bot_aggression.is_some())
            .collect();
        assert_eq!(bots.len(), n, "{level}");
        assert_eq!(bots[0].driver_name, first);
        assert_eq!(bots[0].spec.vdf_file, file);
        if level == "m02" {
            assert_eq!(bots[2].spec.vdf_file, "vamna999.vdf");
            assert_eq!(bots[3].spec.cdf_file, "cxgolfct.cdf");
            assert_eq!(
                bots.iter()
                    .map(|v| v.bot_aggression.unwrap())
                    .collect::<Vec<_>>(),
                [1, 0, 0, 2, 2, 3]
            );
        }
        out.push(
            bots.iter()
                .map(|v| (&v.spec.vdf_file, v.bot_aggression.unwrap()))
                .map(|(f, p)| format!("{f}/{p}"))
                .collect::<Vec<_>>(),
        );
        sim.step(FIXED_DT, &PlayerCommand::default());
        // Farther than 150 m from every enemy they only drive there (wave 300).
        let cars = &sim.vehicles;
        let near = |bot: &VehicleState| {
            cars.iter()
                .any(|c| c.id != bot.id && c.occupied && c.position.distance(bot.position) < 145.)
        };
        let bots = || cars.iter().filter(|c| c.bot_aggression.is_some());
        assert!(
            bots().any(|c| c.bot_tactic.is_some()) || !bots().any(near),
            "{level}"
        );
    }
    println!("MISSION w142 roster {out:?}");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave142_ticker() {
    let Some(mut sim) = load_test_session_mode("m02", GameMode::KillFest, false) else {
        return;
    };
    sim.strip_solo_bots();
    sim.mode_runtime.scores[0].score = -1;
    sim.mode_runtime.scores[0].deaths = 2;
    sim.mode_runtime.set_match_time(30. - 2. * FIXED_DT);
    sim.step(FIXED_DT, &PlayerCommand::default());
    assert!(sim.score_ticker.is_none());
    sim.step(FIXED_DT, &PlayerCommand::default());
    let line = sim.score_ticker.clone().unwrap();
    assert_eq!(line, "Current scores:  You  -1 kill  2 died");
    sim.step(FIXED_DT, &PlayerCommand::default());
    assert!(sim.score_ticker.is_none());
    let mode = &mut sim.mode_runtime;
    mode.team_count = 2;
    mode.scores[0].team = 1;
    for (name, score) in [("Bob", 2), ("Ann", 3)] {
        let mut r = mode.scores[0].clone();
        r.vehicle_id = mode.scores.len() as u32 + 1;
        r.player_name = name.into();
        r.score = score;
        mode.scores.push(r);
    }
    let team = messages::score_ticker(sim.simtext.as_ref().unwrap(), mode, 0.);
    assert_eq!(team, "Current scores:  Blue team:  4 kills  (Ann 3, Bob 2)");
    mode.mode = GameMode::Scored;
    mode.scores[0].cash = 10;
    mode.scores[1].cash = -2;
    mode.scores[2].cash = 3;
    let scored = messages::score_ticker(sim.simtext.as_ref().unwrap(), mode, 10.5);
    assert_eq!(
        scored,
        "Current scores:  Blue team:  $11.50  (You $10.50, Ann $3.00)"
    );
    println!("MISSION w142 ticker {line} / {team} / {scored}");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave142_salvage() {
    let Some(mut sim) = load_test_session_mode("t17", GameMode::Scored, true) else {
        return;
    };
    assert_eq!(sim.salvage_hud(), None);
    let id = sim
        .vehicles
        .iter()
        .find(|v| v.mission_driver.as_deref() == Some("ALEXUFO"))
        .unwrap()
        .id;
    sim.record_kill(id, Some(1));
    sim.step_score_hud(0., FIXED_DT);
    let reward = sim.salvage_hud().unwrap();
    assert_eq!(reward.label, "SALVAGE");
    assert_eq!(reward.amount, "$10062.50");
    for _ in 0..20 {
        sim.step_score_hud(0., 0.1);
    }
    let total = sim.salvage_hud().unwrap();
    assert_eq!(total.label, "TOTAL");
    assert_eq!(total.amount, "$11000.00");
    assert_eq!(total.argb, 0xc6c6c6c6);
    for _ in 0..25 {
        sim.step_score_hud(0., 0.1);
    }
    assert_eq!(sim.salvage_hud(), None);
    sim.mode_runtime.scores[0].cash = -10_000;
    sim.step_score_hud(0., 1.);
    let penalty = sim.salvage_hud().unwrap();
    assert_eq!(penalty.label, "BAD FORM");
    assert_eq!(penalty.amount, "$5500.00");
    sim.set_game_mode(GameMode::KillFest);
    assert!(sim.salvage_hud().is_none());
    println!("MISSION w142 cash {reward:?} {total:?} {penalty:?}");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave142_paint() {
    let Some(mut sim) = load_test_session_mode("m10", GameMode::KillFest, false) else {
        return;
    };
    let car = &mut sim.vehicles[0];
    car.position = Vec3::new(50., 3., 21.);
    car.rotation = Quat::from_xyzw(0., 1., 0., 0.);
    let point = car.position + Vec3::X;
    let mut shot = Projectile::handgun(5, 2, point + Vec3::X, -Vec3::X);
    let mut hit = |shot: &Projectile| {
        weapons::apply_projectile_hit(
            shot,
            point,
            Some(0),
            &mut sim.vehicles,
            &mut sim.events,
            &mut Vec::new(),
        )
    };
    hit(&shot);
    shot.cosmetic = true;
    hit(&shot);
    shot.cosmetic = false;
    shot.class = WeaponClass::Laser;
    hit(&shot);
    let dents = sim.vehicles[0].paint_dents.clone();
    assert_eq!(dents.len(), 1);
    assert_eq!(dents[0].local_point, -Vec3::X);
    assert_eq!(dents[0].local_normal, -Vec3::X);
    sim.respawn_player_vehicle();
    assert!(sim.vehicles[0].paint_dents.is_empty());
    assert_eq!(sim.vehicles[0].paint_generation, 1);
    println!("DAMAGE w142 gun {dents:?}");
}

#[test]
fn wave142_contact() {
    let car = |id, z| {
        VehicleState::spawn(
            id,
            0,
            "test",
            true,
            false,
            VehiclePhysicsSpec::fallback_muscle(),
            Vec3::Z * z,
            Quat::IDENTITY,
        )
    };
    let mut results = Vec::new();
    for (pass, speed, expected) in [(0, 10., 0), (0, 25., 1), (1, 25., 0)] {
        let mut a = car(1, 0.);
        let mut b = car(2, 5.);
        a.velocity.z = speed;
        vehicle::resolve_vehicle_pair_with_iter(&mut a, &mut b, pass).unwrap();
        assert_eq!(a.paint_dents.len(), expected);
        assert_eq!(b.paint_dents.len(), expected);
        if expected > 0 {
            assert_eq!(a.paint_dents[0].local_normal, Vec3::Z);
            assert_eq!(b.paint_dents[0].local_normal, -Vec3::Z);
        }
        results.push((a.paint_dents, b.paint_dents));
    }
    println!("DAMAGE w142 contact {results:?}");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave256_race_bots_finish_laps() {
    // The mall's nav mesh leads through shop walls.
    for (level, seconds) in [("m03", 165), ("m05", 120)] {
        let Some(mut sim) = load_test_session_mode(level, GameMode::Race, true) else {
            return;
        };
        for _ in 0..seconds * 80 {
            sim.step(FIXED_DT, &PlayerCommand::default());
        }
        let laps: Vec<_> = sim
            .mode_runtime
            .scores
            .iter()
            .map(|r| (r.laps, r.next_checkpoint))
            .collect();
        let done = laps.iter().filter(|r| r.0 > 0).count();
        assert!(done >= 2, "{level} {laps:?}");
    }
}

// Roadblock7 and Roadblock8 are in the level, but no script line ever orders them.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave257_drivers_without_orders_stay_put() {
    let Some(mut sim) = load_test_session_mode("t23", GameMode::KillFest, true) else {
        return;
    };
    let places = |sim: &SimSession| -> Vec<_> {
        let cars = sim.vehicles.iter().filter(|v| {
            ["Roadblock7", "Roadblock8"]
                .iter()
                .any(|name| v.matches_actor(name))
        });
        cars.map(|v| v.position).collect()
    };
    let start = places(&sim);
    assert_eq!(start.len(), 2);
    for _ in 0..150 * 80 {
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    for (a, b) in start.iter().zip(places(&sim)) {
        assert!(a.distance(b) < 5., "{a} {b}");
    }
    assert!(!sim.mode_runtime.match_over);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave258_help_lines_reach_the_screen() {
    let Some(mut sim) = load_test_session_mode("m05", GameMode::Race, true) else {
        return;
    };
    sim.vehicles[0].velocity = Vec3::X * 25.;
    let cmd = PlayerCommand {
        toggle_exit_enter: true,
        ..Default::default()
    };
    sim.step(FIXED_DT, &cmd);
    let shown = |helpers| {
        let feed = sim.hud_snapshot_with_helpers(helpers).feed_entries;
        feed.iter().any(|e| e.text.starts_with("Slow down"))
    };
    assert!(shown(true));
    assert!(!shown(false));
}

#[test]
fn wave258_race_order_has_no_ties() {
    let row = |laps, next_checkpoint, to_checkpoint| crate::modes::ScoreRow {
        laps,
        next_checkpoint,
        to_checkpoint,
        ..Default::default()
    };
    assert!(row(1, 0, 90.).race_progress(&row(0, 5, 10.)).is_gt());
    assert!(row(0, 2, 10.).race_progress(&row(0, 2, 90.)).is_gt());
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave272_plants_stand_on_open_ground() {
    for level in [
        "m01", "m03", "m04", "m05", "m10", "m12", "m13", "t04", "t12", "t14",
    ] {
        let Some(sim) = load_test_session_mode(level, GameMode::KillFest, false) else {
            return;
        };
        let near = sim.vehicles[0].position;
        let mut kinds = std::collections::BTreeMap::<u8, u32>::new();
        for x in -40..40 {
            for z in -40..40 {
                let at = glam::vec2(near.x + x as f32 * 10., near.z + z as f32 * 10.);
                *kinds
                    .entry(sim.world.plant_spot(at).map_or(0, |s| s.1))
                    .or_default() += 1;
            }
        }
        let plants: u32 = kinds.iter().filter(|k| *k.0 > 0).map(|k| k.1).sum();
        assert!(!kinds.contains_key(&1) && plants > 100, "{level} {kinds:?}");
    }
}

fn play(level: &str, mode: GameMode, seconds: u32) -> Option<SimSession> {
    let mut sim = load_test_session_mode(level, mode, true)?;
    for _ in 0..seconds * 80 {
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    Some(sim)
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave273_drivers_find_home_without_a_nav_mesh() {
    std::thread::scope(|s| {
        for level in ["m02", "m10", "m13"] {
            s.spawn(move || {
                let Some(sim) = play(level, GameMode::CaptureTheTrout, 240) else {
                    return;
                };
                let scores = sim.mode_runtime.team_scores;
                assert!(scores.iter().sum::<i32>() > 0, "{level} {scores:?}");
            });
        }
        for (level, seconds) in [("m10", 200), ("m11", 130), ("m13", 200)] {
            s.spawn(move || {
                let Some(sim) = play(level, GameMode::Race, seconds) else {
                    return;
                };
                let rows = sim.mode_runtime.scores.iter();
                let on = rows.filter(|r| r.laps > 0 || r.next_checkpoint > 0).count();
                assert!(on >= 2, "{level}: {on} drivers passed a gate");
            });
        }
    });
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave273_a_driver_without_a_car_comes_back_with_a_running_engine() {
    let Some(mut sim) = play("m02", GameMode::KillFest, 1) else {
        return;
    };
    let car = sim
        .vehicles
        .iter_mut()
        .find(|v| !v.is_player && v.occupied)
        .unwrap();
    let id = car.id;
    (car.occupied, car.driver_lost, car.engine_running) = (false, true, false);
    for _ in 0..20 * 80 {
        sim.step(FIXED_DT, &PlayerCommand::default());
        let car = sim.vehicles.iter().find(|v| v.id == id).unwrap();
        if car.occupied {
            assert!(car.engine_running);
            return;
        }
    }
    panic!("the driver never came back");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave273_the_potato_target_attacks_where_no_pad_is() {
    let Some(mut sim) = play("m08", GameMode::HotPotato, 1) else {
        return;
    };
    sim.world.regen_pads.clear();
    let ids: Vec<u32> = sim
        .vehicles
        .iter()
        .filter(|v| v.occupied)
        .map(|v| v.id)
        .collect();
    let potato = sim.mode_runtime.potato.as_mut().unwrap();
    potato.carrier_vehicle_id = Some(ids[0]);
    let holder = sim.vehicles.iter().find(|v| v.id == ids[0]).unwrap();
    let potato = sim.mode_runtime.potato.as_ref().unwrap();
    let target = potato.recipient(holder, &sim.vehicles).unwrap();
    let (goal, fire) =
        crate::modes::bot_goal(target, &sim.vehicles, &sim.mode_runtime, &sim.world, false);
    assert!(
        fire && sim
            .vehicles
            .iter()
            .any(|v| v.id != target.id && Some(v.position) == goal)
    );
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave274_drivers_do_not_stay_wedged() {
    // Without the three-point turn these had drivers wedged for 81 and 157 s.
    std::thread::scope(|s| {
        for level in ["m05", "m09"] {
            s.spawn(move || {
                let Some(mut sim) = load_test_session_mode(level, GameMode::KillFest, true) else {
                    return;
                };
                let mut last = std::collections::HashMap::new();
                for t in 0..180 * 80 {
                    sim.step(FIXED_DT, &PlayerCommand::default());
                    for v in sim.vehicles.iter().filter(|v| !v.is_player) {
                        let at = last.entry(v.id).or_insert((v.position, t));
                        if at.0.distance(v.position) > 6. || !v.occupied || v.destroyed {
                            *at = (v.position, t);
                        }
                        let secs = (t - at.1) / 80;
                        assert!(secs < 60, "{level}: {} stood at {}", v.id, v.position);
                    }
                }
            });
        }
    });
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave275_a_punch_lands_once_and_a_thrown_body_flies_on() {
    let Some(mut sim) = load_test_session_mode("m10", GameMode::KillFest, false) else {
        return;
    };
    sim.cheat_freeze_ai = true;
    assert!(sim.force_exit_to_pedestrian());
    let quiet = PlayerCommand::default();
    for _ in 0..100 {
        sim.step(FIXED_DT, &quiet);
    }
    let ahead = Quat::from_rotation_y(sim.pedestrian.yaw) * Vec3::Z;
    let mut near = crate::RemotePedestrian {
        peer_id: 7,
        position: sim.pedestrian.position + ahead * 1.3,
        ..Default::default()
    };
    let mut hits = |sim: &mut SimSession, near: &crate::RemotePedestrian| {
        sim.remote_pedestrians = vec![near.clone()];
        let mut cmd = PlayerCommand::default();
        cmd.pedestrian.punch = true;
        let mut hits = 0;
        for _ in 0..130 {
            let events = sim.step(FIXED_DT, &cmd);
            cmd.pedestrian.punch = false;
            hits += events
                .iter()
                .filter(|e| matches!(e, SimEvent::VehicleHit { target_id: 7, .. }))
                .count();
        }
        hits
    };
    assert_eq!(hits(&mut sim, &near), 1);
    near.position = sim.pedestrian.position - ahead * 1.3;
    assert_eq!(hits(&mut sim, &near), 0);
    sim.remote_pedestrians.clear();

    // 15 m/s: 1.3 times the speed plus 2, and up by its root plus 2.
    let ped = &mut sim.pedestrian;
    ped.velocity = ahead * 21.5 + Vec3::Y * 6.6;
    ped.grounded = false;
    ped.health = 0.;
    ped.collapse();
    let from = ped.position;
    for _ in 0..240 {
        sim.step(FIXED_DT, &quiet);
    }
    let ped = &sim.pedestrian;
    assert!(ped.grounded && ped.velocity == Vec3::ZERO && ped.health <= 0.);
    assert_eq!(ped.anim_state, crate::PedAnimState::Collapse);
    let flew = ped.position.with_y(0.).distance(from.with_y(0.));
    println!("T flew {flew}");
    assert!(flew > 8., "{flew}");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave276_another_players_horn_is_heard_while_it_is_held() {
    let Some(mut sim) = load_test_session_mode("m10", GameMode::KillFest, false) else {
        return;
    };
    let place = sim.vehicles[0].position + Vec3::new(20., 0., 0.);
    sim.upsert_remote_vehicle(
        501,
        "Ann".to_string(),
        0,
        "litstock.vdf".to_string(),
        place,
        Quat::IDENTITY,
        Vec3::ZERO,
        false,
    );
    sim.vehicles[0].horn_time = 0.2;
    let flags = sim.vehicles[0].wire_flags();
    sim.set_remote_vehicle_visuals(501, 0., flags, 0, 0);
    let horn = |sim: &SimSession| sim.vehicles.iter().find(|v| v.id == 501).unwrap().horn_time;
    assert!(horn(&sim) > 0.);
    for _ in 0..60 {
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    // Without news from that player it ends by itself.
    assert_eq!(horn(&sim), 0.);
    sim.set_remote_vehicle_visuals(501, 0., flags, 0, 0);
    sim.set_remote_vehicle_visuals(501, 0., flags & !64, 0, 0);
    assert_eq!(horn(&sim), 0.);
}

/// Two other players, 501 in the blue and 502 in the red team; 501 is where the local car is.
#[cfg(test)]
fn guest_match(mode: GameMode) -> Option<SimSession> {
    let mut sim = load_test_session_mode("m10", mode, false)?;
    sim.strip_solo_bots();
    for (id, team, away) in [(501, 1, 20.), (502, 2, 60.)] {
        let place = sim.vehicles[0].position + Vec3::new(away, 0., 0.);
        let car = "litstock.vdf".to_string();
        sim.upsert_remote_vehicle(
            id,
            format!("P{id}"),
            team,
            car,
            place,
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
        );
    }
    sim.local_peer_id = Some(7);
    sim.mp_is_host = false;
    Some(sim)
}

#[cfg(test)]
fn wreck(sim: &mut SimSession, id: u32, ticks: u32) {
    let car = sim.vehicles.iter_mut().find(|v| v.id == id).unwrap();
    car.destroyed = true;
    for _ in 0..ticks {
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave286_a_dead_player_keeps_the_potato_until_the_killer_is_known() {
    let Some(mut sim) = guest_match(GameMode::HotPotato) else {
        return;
    };
    let me = sim.vehicles[0].id;
    let holder = |sim: &SimSession| sim.mode_runtime.potato.as_ref().unwrap().carrier_vehicle_id;
    sim.mode_runtime.potato.as_mut().unwrap().carrier_vehicle_id = Some(501);
    wreck(&mut sim, 501, 20);
    assert_eq!(holder(&sim), Some(501));
    sim.record_remote_kill(501, Some(7));
    assert_eq!(holder(&sim), Some(me));
    // Nobody says who did it: it does not stay with the wreck.
    sim.mode_runtime.potato.as_mut().unwrap().carrier_vehicle_id = Some(502);
    wreck(&mut sim, 502, 130);
    assert_eq!(holder(&sim), None);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave286_a_guest_who_stops_a_thief_gets_the_save() {
    let Some(mut sim) = guest_match(GameMode::CaptureTheTrout) else {
        return;
    };
    let (me, team) = (sim.vehicles[0].id, sim.vehicles[0].team);
    let thief = if team == 1 { 502 } else { 501 };
    let own = |sim: &SimSession| {
        let trouts = &sim.mode_runtime.trouts;
        trouts.iter().position(|t| t.team == team).unwrap()
    };
    let trout = own(&sim);
    sim.mode_runtime.trouts[trout].carrier_vehicle_id = Some(thief);
    sim.mode_runtime.trouts[trout].at_home = false;
    wreck(&mut sim, thief, 20);
    sim.record_remote_kill(thief, Some(7));
    let row = (sim.mode_runtime.scores.iter()).find(|r| r.vehicle_id == me);
    assert_eq!(row.unwrap().saves, 1);
    assert_eq!(sim.mode_runtime.trouts[trout].carrier_vehicle_id, None);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave286_a_player_alone_holds_no_potato() {
    let Some(mut sim) = load_test_session_mode("m10", GameMode::HotPotato, false) else {
        return;
    };
    sim.strip_solo_bots();
    for _ in 0..40 {
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    let potato = sim.mode_runtime.potato.as_ref().unwrap();
    assert_eq!(potato.carrier_vehicle_id, None);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave287_objectives_nobody_was_given() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
    if !dir.is_dir() {
        return;
    }
    let disc = i82_vfs::LocalDirProvider::open(&dir).unwrap();
    let texts = crate::catalog::unused_objectives(&disc);
    let levels: Vec<&str> = texts.iter().map(|t| &t[..5]).collect();
    assert_eq!(levels, ["T01: ", "T01: ", "T06: ", "T16: "]);
    assert!(texts.iter().all(|t| t.len() > 20));
    let all = crate::catalog::lost_texts(&disc);
    for (line, start, end) in [
        (4, "Title page: V-NET", "INC."),
        (
            5,
            "Names of Brawl maps that were never on the disc: Cloverleaf, ",
            "Snowy Run",
        ),
        (6, "Help in the garage: I hate rainbows!", "rainbows!"),
    ] {
        let text = &all[line];
        assert!(text.starts_with(start) && text.ends_with(end), "{text}");
    }
    assert_eq!(all.len(), 7);
}

/// The player stands on the bridge with the potato, and two drivers who ran from it used to go over the edge.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn nobody_flees_into_the_gorge() {
    let mut sim = load_test_session_mode("m10", GameMode::HotPotato, true).unwrap();
    for _ in 0..80 * 30 {
        for event in sim.step(FIXED_DT, &PlayerCommand::default()) {
            if let SimEvent::FeedMessage(line) = event {
                assert!(!line.contains("stupidity"), "{line}");
            }
        }
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn a_car_that_never_loads_is_mentioned_once() {
    let mut sim = load_test_session_mode("m10", GameMode::KillFest, false).unwrap();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
    let vfs = i82_vfs::LocalDirProvider::open(&dir).unwrap();
    let at = sim.vehicles[0].position + Vec3::X * 20.;
    for (id, name, car) in [(55, "Zero", "no_such.vdf"), (56, "One", "busstock.vdf")] {
        let (rot, still) = (Quat::IDENTITY, Vec3::ZERO);
        sim.upsert_remote_vehicle(id, name.into(), 0, car.into(), at, rot, still, false);
    }
    assert!(!sim.try_apply_remote_vdf_by_name(55, "no_such.vdf", &vfs));
    assert!(sim.try_apply_remote_vdf_by_name(56, "busstock.vdf", &vfs));
    let mut lines = 0;
    for _ in 0..80 * 40 {
        sim.step(FIXED_DT, &PlayerCommand::default());
        lines += sim
            .feed
            .iter()
            .filter(|l| l.contains("did not load"))
            .count();
        assert!(!sim.feed.iter().any(|l| l.contains("car of One")));
        sim.feed.clear();
    }
    assert_eq!(lines, 1);
}

/// "Save Here" keeps a copy of the running game, so the copy must go on just as the game does.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn a_kept_game_goes_on_exactly_like_the_first() {
    for level in ["m10", "t03"] {
        let Some(mut sim) = load_test_session_mode(level, GameMode::KillFest, true) else {
            return;
        };
        let mut drive = PlayerCommand::default();
        drive.vehicle.throttle = 1.0;
        for _ in 0..80 * 5 {
            sim.step(FIXED_DT, &drive);
        }
        let mut kept = sim.clone();
        let places = |s: &mut SimSession| {
            for _ in 0..80 * 5 {
                s.step(FIXED_DT, &drive);
            }
            let cars = s.vehicles.iter().map(|v| (v.id, v.position, v.armor));
            (s.sim_time, cars.collect::<Vec<_>>())
        };
        assert_eq!(places(&mut sim), places(&mut kept), "{level}");
    }
}

/// Somebody on a cliff starts slowly and gets faster and faster (0x100970d9).
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn a_slide_down_a_cliff_starts_slowly() {
    let Some(sim) = load_test_session_mode("t12", GameMode::KillFest, true) else {
        return;
    };
    let mut longest = 0;
    for i in 0..400 {
        let mut ped = sim.pedestrian.clone();
        ped.position = Vec3::new(
            1634.0 + (i % 20) as f32,
            0.0,
            1500.0 + (i / 20) as f32 * 3.0,
        );
        ped.position.y = sim.world.sample_ground(ped.position.with_y(500.0)).height;
        ped.velocity = Vec3::ZERO;
        ped.grounded = true;
        let mut before = 0.0;
        for tick in 0..160 {
            ped.step(Default::default(), &sim.world, FIXED_DT);
            let speed = ped.velocity.with_y(0.0).length();
            if speed < before || !ped.grounded {
                break;
            }
            assert!(speed - before <= 9.8 * FIXED_DT + 0.001 || tick == 0 && speed < 0.2);
            if speed > 0.0 {
                longest = longest.max(tick);
            }
            before = speed;
        }
    }
    assert!(longest > 40, "nobody slid: {longest}");
}

/// The map mine nobody ever placed: it lies still until a car drives over it.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn land_mines_wait_for_a_car() {
    for level in ["m10", "m05", "m12", "m14"] {
        let Some(mut sim) = load_test_session_mode(level, GameMode::KillFest, false) else {
            return;
        };
        sim.set_land_mines(true);
        assert!(sim.hazards.len() >= 12, "{level}: {}", sim.hazards.len());
        let count = sim.hazards.len();
        for _ in 0..80 * 12 {
            sim.step(FIXED_DT, &PlayerCommand::default());
        }
        assert_eq!(sim.hazards.len(), count, "{level}: one went off by itself");
        let whole = sim.vehicles[0].armor;
        sim.vehicles[0].position = sim.hazards[0].position + Vec3::Y * 0.5;
        for _ in 0..20 {
            sim.step(FIXED_DT, &PlayerCommand::default());
        }
        assert!(sim.hazards.len() < count, "{level}");
        let lost = whole - sim.vehicles[0].armor;
        assert!((3500.0..=5001.0).contains(&lost), "{level} {lost}");
        sim.set_land_mines(false);
        assert!(sim.hazards.is_empty());
    }
}

/// 0x100d6258: the world loader deletes the bases and the teams' markers in every other mode.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn trout_bases_only_stand_in_capture_the_trout() {
    let standing = |sim: &SimSession| {
        let meshes = sim.world.mesh_colliders.iter();
        meshes
            .filter(|m| m.active && m.name.contains("ctfba"))
            .count()
    };
    for level in ["m01", "m02", "m05", "m10", "m12"] {
        let Some(mut sim) = load_test_session_mode(level, GameMode::KillFest, true) else {
            return;
        };
        assert_eq!(standing(&sim), 0, "{level}");
        // Cars the map itself places stand wherever it says.
        for bot in sim.vehicles.iter().filter(|v| !v.is_player) {
            let near = |p: &Vec3| p.with_y(0.0).distance(bot.position.with_y(0.0)) < 1.0;
            let mut markers = sim.world.spawn_points.iter();
            let marker = markers.find(|p| near(&p.position));
            assert!(marker.is_none_or(|p| p.team == 0), "{level}");
        }
        let neutral: Vec<_> = (sim.world.spawn_points.iter())
            .filter(|p| p.team == 0)
            .map(|p| p.position)
            .collect();
        for place in 0..neutral.len() {
            sim.place_for_match(place, 0);
            let at = sim.vehicles[0].position.with_y(0.0);
            assert!(at.distance(neutral[place].with_y(0.0)) < 1.0, "{level}");
        }
        sim.set_game_mode(GameMode::CaptureTheTrout);
        assert!(standing(&sim) >= 2, "{level}");
        sim.set_game_mode(GameMode::HotPotato);
        assert_eq!(standing(&sim), 0, "{level}");
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave321_released_pedals_brake_and_light_the_lamps() {
    use crate::vehicle::{VehicleInput, step_vehicle};
    let Some(mut sim) = load_test_session_mode("m10", GameMode::KillFest, false) else {
        return;
    };
    let forward = sim.vehicles[0].forward();
    let mut roll = |speed: f32, input: VehicleInput, steps: u32| {
        let mut car = sim.vehicles[0].clone();
        car.engine_running = true;
        car.velocity = forward * speed;
        let mut lamps = Vec::new();
        for _ in 0..steps {
            step_vehicle(&mut car, input, &sim.world, FIXED_DT);
            lamps.push(car.brake_lamps_lit());
        }
        (car.velocity.dot(forward), lamps)
    };
    let none = VehicleInput::default();
    let (slow, lamps) = roll(2., none, 80);
    assert!(slow.abs() < 0.5, "{slow}");
    assert!(!lamps[0] && lamps[1], "the lamps wait for the second step");
    // Above the band a released pedal only coasts, and a slight one does not drive.
    let (coast, lamps) = roll(10., none, 40);
    assert!(coast > 9. && !lamps.contains(&true), "{coast}");
    let gas = |throttle| VehicleInput { throttle, ..none };
    assert_eq!(roll(10., gas(0.4), 40).0, coast);
    assert!(roll(10., gas(0.5), 40).0 > coast);
    // Reversing with the pedal down is driving, not braking.
    let back = VehicleInput { brake: 1., ..none };
    assert!(!roll(-6., back, 10).1.contains(&true));
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave321_weapon_icons_keys_and_refills() {
    let Some(mut sim) = load_test_session_mode("m10", GameMode::KillFest, false) else {
        return;
    };
    let weapon = |id: &str| WeaponSlot::from_wdf(sim.catalog.get(id).unwrap(), "Front1");
    let mut fast = weapon("gmlight1");
    fast.cooldown = 0.5 / fast.fire_rate;
    assert_eq!(fast.icon_charge(), 1., "a fast gun shows no reload");
    let mut slow = weapon("ghakarpo");
    slow.cooldown = 0.5 / slow.fire_rate;
    assert!((slow.icon_charge() - 0.5).abs() < 1e-4);
    slow.ammo = 0;
    assert_eq!(slow.icon_charge(), 0.);

    let mut uplink = weapon("guplink");
    uplink.cooldown = 4.;
    // One weapon: the key has nowhere to go and says so. Two: it changes in silence.
    sim.vehicles[0].engine_running = true;
    let refused = |sim: &mut SimSession, weapons: Vec<WeaponSlot>| {
        sim.vehicle_weapons[0] = weapons;
        sim.selected_weapon = 0;
        sim.weapons_grouped = false;
        sim.events.clear();
        let cmd = PlayerCommand {
            cycle_weapon: true,
            ..Default::default()
        };
        sim.step(FIXED_DT, &cmd);
        let no = |e: &SimEvent| matches!(e, SimEvent::TargetKey { found: false });
        (sim.selected_weapon, sim.events.iter().any(no))
    };
    assert_eq!(refused(&mut sim, vec![fast.clone()]), (0, true));
    assert_eq!(refused(&mut sim, vec![fast, uplink]), (1, false));
    sim.apply_cheat_code("CARESS");
    assert_eq!(sim.vehicle_weapons[0][1].cooldown, 0.);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave321_own_empty_car_can_be_shot_on_foot() {
    let Some(mut sim) = load_test_session_mode("m10", GameMode::KillFest, false) else {
        return;
    };
    let id = sim.vehicles[0].id;
    sim.exit_to_pedestrian(false);
    let car = sim.vehicles[0].position;
    let from = car + Vec3::new(8., 0.8, 0.);
    let whole = sim.vehicles[0].armor + sim.vehicles[0].internal;
    for n in 0..10 {
        let aim = (car + Vec3::Y * 0.7 - from).normalize();
        sim.projectiles
            .push(Projectile::handgun(9000 + n, id, from, aim));
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    for _ in 0..40 {
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    assert!(sim.vehicles[0].armor + sim.vehicles[0].internal < whole);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave322_a_wrecked_map_car_comes_back_to_its_place() {
    let mut seen = 0;
    for level in [
        "m01", "m02", "m03", "m04", "m05", "m06", "m07", "m08", "m09", "m10",
    ] {
        let Some(mut sim) = load_test_session_mode(level, GameMode::KillFest, false) else {
            return;
        };
        sim.step(FIXED_DT, &PlayerCommand::default());
        let empty = |v: &VehicleState| !v.occupied && !v.is_player && !v.destroyed;
        let Some(n) = sim.vehicles.iter().position(empty) else {
            continue;
        };
        seen += 1;
        let place = sim.vehicles[n].position;
        sim.vehicles[n].position.x += 20.;
        sim.vehicles[n].destroyed = true;
        for _ in 0..80 * 45 {
            sim.step(FIXED_DT, &PlayerCommand::default());
        }
        let car = &sim.vehicles[n];
        assert!(!car.destroyed && !car.mission_hidden, "{level}");
        let off = (car.position - place).with_y(0.).length();
        assert!(off < 1., "{level}: {off} m away");
        break;
    }
    assert_eq!(seen, 1);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave326_a_map_car_is_never_on_the_map_twice() {
    let Some(mut sim) = load_test_session_mode("m02", GameMode::KillFest, false) else {
        return;
    };
    let run = |sim: &mut crate::SimSession, seconds: usize| {
        for _ in 0..80 * seconds {
            sim.step(FIXED_DT, &PlayerCommand::default());
        }
    };
    let copies = |sim: &crate::SimSession, mark| {
        (sim.vehicles.iter())
            .filter(|v| !v.mission_hidden && v.map_car == Some(mark))
            .count()
    };
    run(&mut sim, 1);
    let n = (sim.vehicles.iter())
        .position(|v| v.map_car.is_some())
        .unwrap();
    let mark = sim.vehicles[n].map_car.unwrap();
    let bodies = [0, n].map(|i| sim.vehicles[i].body_id());
    sim.take_chassis(n);
    sim.player_control = crate::ControlMode::InVehicle(sim.vehicles[0].id);
    assert_eq!(sim.vehicles[0].map_car, Some(mark));
    // The dents stay with the car, not with the driver.
    assert_eq!([n, 0].map(|i| sim.vehicles[i].body_id()), bodies);
    // The car left behind is wrecked and cleared away: no second cart while this one drives.
    sim.vehicles[n].destroyed = true;
    run(&mut sim, 40);
    assert!(sim.vehicles[n].mission_hidden);
    assert_eq!(copies(&sim, mark), 1);
    // The cart is lost with its driver: the map gets its cart back, the driver another car.
    let id = sim.vehicles[0].id;
    sim.cheat_destroy(id, Some(id), false);
    sim.respawn_requested = true;
    sim.mp_auto_respawn = true;
    run(&mut sim, 60);
    run(&mut sim, 60);
    assert!(!sim.vehicles[0].destroyed && sim.vehicles[0].map_car.is_none());
    assert_eq!(copies(&sim, mark), 1);
    assert!(!sim.vehicles[n].mission_hidden);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave326_the_creepers_shoot_at_the_trailer() {
    let Some(mut sim) = load_test_session_mode("t04", GameMode::KillFest, true) else {
        return;
    };
    let trailer = |sim: &crate::SimSession| {
        let named = |b: &&crate::world::BreakableProp| b.name.eq_ignore_ascii_case("trailer");
        let b = sim.world.breakables.iter().find(named).unwrap();
        (b.center, b.hp, b.broken)
    };
    let (at, whole, _) = trailer(&sim);
    let mut nearest = f32::INFINITY;
    for _ in 0..80 * 150 {
        sim.step(FIXED_DT, &PlayerCommand::default());
        for v in sim.vehicles.iter().filter(|v| !v.is_player) {
            nearest = nearest.min(v.position.distance(at));
        }
    }
    assert!(nearest < 60., "{nearest}");
    assert!(trailer(&sim).1 < whole);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave322_shooting_a_walking_thief_far_away_still_saves_the_trout() {
    let Some(mut sim) = guest_match(GameMode::CaptureTheTrout) else {
        return;
    };
    let (me, team) = (sim.vehicles[0].id, sim.vehicles[0].team);
    let thief = if team == 1 { 502 } else { 501 };
    let car = sim.vehicles.iter().find(|v| v.id == thief).unwrap();
    let walker = crate::RemotePedestrian {
        peer_id: thief,
        team: car.team,
        position: car.position,
        ..Default::default()
    };
    sim.remote_pedestrians.push(walker);
    let trouts = &mut sim.mode_runtime.trouts;
    let trout = trouts.iter_mut().find(|t| t.team == team).unwrap();
    trout.carrier_vehicle_id = Some(thief);
    trout.at_home = false;
    sim.record_remote_kill(thief, Some(7));
    let row = (sim.mode_runtime.scores.iter()).find(|r| r.vehicle_id == me);
    assert_eq!(row.unwrap().saves, 1);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave322_scripts_hear_of_a_gentle_nudge() {
    let Some(mut sim) = load_test_session_mode("t11", GameMode::KillFest, true) else {
        return;
    };
    let (me, other) = (sim.vehicles[0].id, sim.vehicles[1].id);
    let place = sim.vehicles[0].position + sim.vehicles[0].rotation * Vec3::Z * 4.;
    let turn = sim.vehicles[0].rotation;
    sim.vehicles[1].position = place;
    sim.vehicles[1].rotation = turn;
    sim.vehicles[0].velocity = turn * Vec3::Z * 0.3;
    sim.vehicles[1].velocity = Vec3::ZERO;
    sim.soft_rams.clear();
    sim.events.clear();
    sim.resolve_vehicle_collisions(FIXED_DT);
    let pair = |p: &(u32, u32)| *p == (me, other) || *p == (other, me);
    assert!(sim.soft_rams.iter().any(pair));
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave322_points_of_a_player_who_left_still_win_for_the_team() {
    let Some(mut sim) = load_test_session_mode("m10", GameMode::KillFest, true) else {
        return;
    };
    let modes = &mut sim.mode_runtime;
    modes.team_count = 2;
    modes.condition_limit = 5;
    for (n, row) in modes.scores.iter_mut().enumerate() {
        row.team = if n < 2 { 1 } else { 2 };
        row.score = 0;
    }
    (modes.scores[0].score, modes.scores[1].score) = (2, 3);
    modes.disconnect_row(modes.scores[1].vehicle_id);
    let end = modes.match_result(5).expect("team 1 has five");
    assert_eq!(end.team, 1);
    // Every driver for themselves: the one who left has five alone and wins nothing.
    modes.team_count = 0;
    modes.scores[0].score = 0;
    modes.scores[1].score = 5;
    assert!(modes.match_result(5).is_none());
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave323_an_havik_dart_leaves_the_driver_helpless() {
    let Some(mut sim) = load_test_session_mode("m10", GameMode::KillFest, false) else {
        return;
    };
    let keys = PlayerCommand {
        vehicle: crate::vehicle::VehicleInput {
            fire: true,
            steer: 1.,
            handbrake: true,
            ..Default::default()
        },
        fire_hardpoints: 0x3f,
        ..Default::default()
    };
    sim.vehicles[0].engine_running = true;
    let mut shots = |sim: &mut SimSession| {
        let mut count = 0;
        for _ in 0..80 {
            sim.step(FIXED_DT, &keys);
            let fired = |e: &&SimEvent| matches!(e, SimEvent::WeaponFired { .. });
            count += sim.events.iter().filter(fired).count();
        }
        count
    };
    assert!(shots(&mut sim) > 0);
    let normal = sim.vehicles[0].steer_angle;
    sim.vehicles[0].attach_havik();
    assert_eq!(shots(&mut sim), 0);
    let car = &sim.vehicles[0];
    assert!(
        car.steer_angle.abs() < normal.abs() * 0.001,
        "{normal} {}",
        car.steer_angle
    );
    assert!(!car.brake_lamps_lit());
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave323_a_shield_sends_a_glancing_dart_on() {
    let Some(mut sim) = load_test_session_mode("m10", GameMode::KillFest, false) else {
        return;
    };
    sim.vehicles[0].spec.shields.surge_shield = true;
    let (car, turn) = (sim.vehicles[0].position, sim.vehicles[0].rotation);
    let wall = sim.vehicles[0].spec.bbox_max.x;
    // 30 degrees to the side of the car, and straight at it.
    let (mut bounced, mut square) = (0, 0);
    for n in 0..40 {
        for (into, tally) in [(0.5f32, &mut bounced), (1., &mut square)] {
            let way = turn * Vec3::new(-into, 0., (1. - into * into).sqrt());
            let mut dart = Projectile::handgun(9000 + n, 77, Vec3::ZERO, way);
            dart.class = WeaponClass::KarpoonHavik;
            dart.from_handgun = false;
            dart.velocity = way * 60.;
            dart.position = car + Vec3::Y * 0.7 + turn * Vec3::X * (wall + 0.2) - way * 0.2;
            sim.projectiles = vec![dart];
            sim.step(FIXED_DT, &PlayerCommand::default());
            sim.step(FIXED_DT, &PlayerCommand::default());
            if let [dart] = &sim.projectiles[..] {
                *tally += 1;
                let away = turn.inverse() * dart.velocity;
                assert!((away - Vec3::new(30., 0., 51.96)).length() < 0.5, "{away}");
            }
        }
    }
    assert!((20..40).contains(&bounced), "{bounced}");
    assert_eq!(square, 0);
    assert_eq!(sim.vehicles[0].havik_count(), 0);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave323_paint_adds_one_mark_per_hit_and_fades() {
    let Some(mut sim) = load_test_session_mode("m10", GameMode::KillFest, false) else {
        return;
    };
    let car = &mut sim.vehicles[0];
    car.paint_hit();
    let first = car.paint_marks[0];
    assert!(first[0] < 48 && first[1] < 48 && first[2] == 0);
    car.threats.paint_blind_timer = 2.5;
    assert_eq!(car.paint_faded(), 128);
    car.paint_hit();
    assert_eq!(car.paint_marks.len(), 2);
    assert_eq!((car.paint_marks[0][2], car.paint_marks[1][2]), (128, 0));
    assert_eq!(car.paint_faded(), 0);
    car.threats.paint_blind_timer = 0.;
    car.paint_hit();
    assert_eq!(car.paint_marks.len(), 1);
    // A parked car under a steady shower gets its splashes all over the glass.
    (0..400).for_each(|_| car.paint_hit());
    let places: std::collections::HashSet<_> =
        car.paint_marks.iter().map(|m| (m[0], m[1])).collect();
    assert!(places.len() > 120, "{}", places.len());
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave324_the_scope_reaches_300_m_and_spreads_what_is_near() {
    let Some(mut sim) = load_test_session_mode("m10", GameMode::KillFest, true) else {
        return;
    };
    let (me, yaw) = (sim.vehicles[0].position, sim.player_yaw());
    let ahead = Vec3::new(yaw.sin(), 0., yaw.cos());
    sim.vehicles.truncate(2);
    sim.vehicles[1].engine_running = true;
    let id = sim.vehicles[1].id;
    let mut look = |metres: f32, occupied: bool| {
        let car = &mut sim.vehicles[1];
        (car.position, car.occupied) = (me + ahead * metres, occupied);
        let seen = sim.scope_contacts().unwrap().contains(&id);
        let blips = sim.hud_snapshot().radar_blips;
        let blip = blips.iter().find(|b| b.vehicle_id == id);
        assert_eq!(seen, blip.is_some_and(|b| b.on_scope));
        blip.filter(|b| b.on_scope).map(|b| (b.rel_x, b.rel_z))
    };
    let (x, z) = look(150., true).unwrap();
    assert!(x.abs() < 1e-3 && (z - 0.875).abs() < 1e-3, "{x} {z}");
    assert!(look(299., true).is_some());
    assert!(look(301., true).is_none());
    assert!(look(50., false).is_none());
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave325_a_mall_window_breaks_with_its_own_sound() {
    let Some(sim) = load_test_session_mode("m03", GameMode::KillFest, false) else {
        panic!("m03 must load");
    };
    let windows: Vec<_> = sim
        .world
        .breakables
        .iter()
        .filter(|p| p.is_window)
        .collect();
    assert!(windows.len() >= 32);
    assert!(windows.iter().all(|p| p.sound != "bcactusx.wav"));
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave328_a_driver_on_foot_outlives_his_wreck() {
    let Some(mut sim) = play("m10", GameMode::KillFest, 1) else {
        return;
    };
    let cars = sim.vehicles.iter_mut();
    let car = cars
        .into_iter()
        .find(|v| !v.is_player && v.occupied)
        .unwrap();
    let id = car.id;
    let bot = crate::bots_on_foot::BotOnFoot::leave(car, &sim.world, false).unwrap();
    car.destroyed = true;
    sim.bots_on_foot.push(bot);
    // Nobody lends him another car.
    for v in &mut sim.vehicles {
        v.velocity = Vec3::ZERO;
    }
    for tick in 0..60 * 80 {
        sim.step(FIXED_DT, &PlayerCommand::default());
        let car = sim.vehicles.iter().find(|v| v.id == id).unwrap();
        if car.occupied {
            assert!(tick > 31 * 80 && !car.destroyed && !car.mission_hidden);
            return;
        }
        for b in &mut sim.bots_on_foot {
            // Out of everybody's reach until the wreck is gone, and then dead.
            b.ped.position = Vec3::new(5., 900., 5.);
            b.ped.health = if tick < 31 * 80 { 100. } else { 0. };
        }
    }
    panic!("the driver never came back");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave328_a_driver_tries_a_dead_starter_again() {
    let Some(mut sim) = play("m10", GameMode::KillFest, 1) else {
        return;
    };
    let at = (sim.vehicles.iter())
        .position(|v| !v.is_player && v.occupied)
        .unwrap();
    sim.vehicles[at].engine_running = false;
    sim.step(FIXED_DT, &PlayerCommand::default());
    assert!(sim.vehicles[at].engine_running);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave328_the_hotel_front_lets_a_car_out_but_not_in() {
    // 0x101e876d: the glass front of the Desert Sands at z 2374 only stops who comes from outside.
    for (z, yaw) in [(2390., std::f32::consts::PI), (2358., 0.)] {
        let Some(mut sim) = play("m05", GameMode::KillFest, 1) else {
            return;
        };
        for v in &mut sim.vehicles[1..] {
            (v.mission_hidden, v.occupied) = (true, false);
        }
        let at = Vec3::new(2526., sim.vehicles[0].position.y, z);
        let ground = sim.world.sample_ground(at).height;
        let car = &mut sim.vehicles[0];
        car.reset_at(at.with_y(ground + 0.1), Quat::from_rotation_y(yaw));
        car.velocity = car.forward() * 12.;
        let gas = PlayerCommand {
            vehicle: crate::vehicle::VehicleInput {
                throttle: 0.6,
                ..Default::default()
            },
            ..Default::default()
        };
        for _ in 0..3 * 80 {
            sim.step(FIXED_DT, &gas);
        }
        let end = sim.vehicles[0].position;
        assert!(end.z > if yaw == 0. { 2385. } else { 2374. }, "{z}: {end}");
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave347_a_dead_engine_is_off_the_scope_and_darkens_it() {
    let Some(mut sim) = play("m10", GameMode::KillFest, 1) else {
        return;
    };
    for v in &mut sim.vehicles[2..] {
        (v.mission_hidden, v.occupied) = (true, false);
    }
    let at = sim.vehicles[0].position + sim.vehicles[0].forward() * 40.;
    let id = sim.vehicles[1].id;
    for v in &mut sim.vehicles[..2] {
        (v.engine_running, v.occupied) = (true, true);
    }
    sim.vehicles[1].position = at;
    let on_scope = |sim: &SimSession| {
        let dot = (sim.hud_snapshot().radar_blips.iter()).any(|b| b.vehicle_id == id);
        assert_eq!(dot, sim.scope_contacts().unwrap().contains(&id));
        dot
    };
    assert!(on_scope(&sim) && sim.hud_snapshot().engine_running);
    sim.vehicles[1].internal_damage.engine = 1.;
    assert!(!on_scope(&sim));
    sim.vehicles[0].internal_damage.engine = 1.;
    assert!(!sim.hud_snapshot().engine_running);
}
