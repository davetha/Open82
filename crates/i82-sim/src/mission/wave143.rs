use super::{wave64::parked_session, wave78::wave103_roster, *};
use crate::{
    FIXED_DT, GameMode, PedAnimState, PlayerCommand, SimSession, WeaponClass,
    tests::load_test_session_mode,
};

fn arena() -> SimSession {
    let mut sim = parked_session();
    sim.mission_runtime = None;
    sim.bots_enabled = false;
    sim.vehicles = wave103_roster();
    sim.player_control = ControlMode::InVehicle(1);
    for (i, car) in sim.vehicles.iter_mut().enumerate() {
        car.position = Vec3::new(100. + i as f32 * 40., 0.04, 100.);
        car.engine_running = true;
    }
    sim.vehicle_weapons.resize(4, vec![]);
    sim.vehicle_specials.resize(4, vec![]);
    sim
}

#[test]
fn wave143_cheats() {
    let mut sim = arena();
    sim.vehicles[0].armor = 42.;
    assert!(sim.apply_cheat_code(" kiss ").contains("No current"));
    sim.apply_cheat_code("CUDDLE");
    sim.apply_cheat_code("HUGS");
    assert_eq!(
        sim.vehicles
            .iter()
            .map(VehicleState::invincible)
            .collect::<Vec<_>>(),
        [true, false, true, false]
    );
    sim.vehicles[0].apply_damage(500., 0);
    assert_eq!(sim.vehicles[0].armor, 42.);
    sim.vehicles[2].mission_invincible = true;
    sim.apply_cheat_code("HUGS");
    assert!(sim.vehicles[2].invincible() && !sim.vehicles[2].cheat_invincible);
    for s in sim.vehicle_weapons[0]
        .iter_mut()
        .chain(&mut sim.vehicle_specials[0])
    {
        s.ammo = 0;
        s.cooldown = 1.;
    }
    sim.apply_cheat_code("CARESS");
    for s in sim.vehicle_weapons[0]
        .iter()
        .chain(&sim.vehicle_specials[0])
    {
        assert_eq!((s.ammo, s.cooldown), (s.max_ammo, 1.));
    }
    assert_eq!(sim.vehicles[0].no2_timer, 0.);
    sim.apply_cheat_code("IMLAME");
    assert_eq!(sim.mode_runtime.scores[0].kills, 0);
    sim.target_lock.targeted_vehicle_id = Some(3);
    sim.apply_cheat_code("KISS");
    assert!(sim.vehicles[2].destroyed);
    sim.apply_cheat_code("NUKEME");
    assert!(sim.vehicles[0].destroyed);
    let ids = sim
        .step(FIXED_DT, &Default::default())
        .into_iter()
        .filter_map(|e| match e {
            SimEvent::VehicleDestroyed { target_id, .. } => Some(target_id),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(ids, [3, 1]);
    assert!(
        !sim.step(FIXED_DT, &Default::default())
            .iter()
            .any(|e| matches!(e, SimEvent::VehicleDestroyed { .. }))
    );
    let mut foot = parked_session();
    foot.apply_cheat_code("NUKEME");
    assert_eq!(foot.pedestrian.health, 0.);
    assert!(!foot.vehicles[0].destroyed);
    assert!(
        foot.step(FIXED_DT, &Default::default())
            .iter()
            .any(|e| matches!(e, SimEvent::VehicleDestroyed { .. }))
    );
    let mut mp = arena();
    mp.apply_cheat_code("CUDDLE");
    mp.set_local_peer_id(Some(7));
    assert!(!mp.vehicles[0].invincible());
    for code in [
        "KISS", "LOVE", "CARESS", "CUDDLE", "HUGS", "IMLAME", "SYRUP", "MRFREEZE",
    ] {
        assert!(mp.apply_cheat_code(code).contains("disabled"));
    }
    assert!(!mp.vehicles[0].destroyed);
    // Retail 0x100f400e keeps NUKEME enabled online for unsticking your own vehicle,
    // without triggering any blast damage on nearby network peers.
    let mut remote_peer = mp.vehicles[0].clone();
    remote_peer.id = 99;
    remote_peer.is_player = false;
    remote_peer.position = mp.vehicles[0].position + Vec3::X * 2.0;
    let peer_armor_before = remote_peer.armor;
    mp.vehicles.push(remote_peer);
    assert!(mp.apply_cheat_code("NUKEME").contains("destroyed"));
    assert!(mp.vehicles[0].destroyed);
    assert!(!mp.vehicles[1].destroyed);
    assert_eq!(mp.vehicles[1].armor, peer_armor_before);
    assert_eq!(
        crate::match_cheat_code_suffix("XYZNUMNUKEME"),
        Some("NUKEME")
    );
    assert_eq!(
        crate::match_cheat_code_suffix("ABCMRFREEZE"),
        Some("MRFREEZE")
    );
    assert_eq!(crate::match_cheat_code_suffix("NOTHING"), None);
    println!(
        "MISSION w143 cheats {ids:?} {}",
        mp.vehicles[0].armor.to_bits()
    );
}

#[test]
fn wave143_targets() {
    let mut sim = arena();
    sim.vehicles[3].position.x = 400.;
    sim.target_lock.targeted_vehicle_id = Some(2);
    assert!(sim.apply_cheat_code("LOVE").contains("0 enemy"));
    sim.vehicles[3].position.x = 399.;
    sim.vehicles[3].engine_running = false;
    assert!(sim.apply_cheat_code("LOVE").contains("0 enemy"));
    sim.vehicles[3].engine_running = true;
    assert!(sim.apply_cheat_code("LOVE").contains("2 enemy"));
    assert!(!sim.vehicles[0].destroyed && !sim.vehicles[2].destroyed);
    let victims: Vec<_> = sim
        .step(FIXED_DT, &Default::default())
        .into_iter()
        .filter_map(|e| match e {
            SimEvent::VehicleDestroyed { target_id, .. } => Some(target_id),
            _ => None,
        })
        .collect();
    assert_eq!(victims, [4, 2]);
    let mut ffa = arena();
    for car in &mut ffa.vehicles {
        car.team = 0;
    }
    ffa.apply_cheat_code("HUGS");
    assert!(!ffa.vehicles.iter().any(VehicleState::invincible));
    assert!(ffa.apply_cheat_code("LOVE").contains("3 enemy"));
    println!("MISSION w143 targets {victims:?}");
}

#[test]
fn wave143_motion() {
    let mut sim = arena();
    let pos = sim.vehicles[1].position;
    sim.vehicles[1].velocity = Vec3::Z * 8.;
    sim.vehicle_weapons[1] = sim.vehicle_weapons[0].clone();
    sim.vehicle_weapons[1][0].cooldown = 1.;
    sim.apply_cheat_code("MRFREEZE");
    sim.step(FIXED_DT, &Default::default());
    assert_eq!(sim.vehicles[1].position, pos);
    assert_eq!(sim.vehicles[1].velocity, Vec3::Z * 8.);
    assert_eq!(sim.vehicle_weapons[1][0].cooldown, 1.);
    let mut walker = PedestrianState {
        position: pos,
        grounded: true,
        ..Default::default()
    };
    assert_eq!(walker.car_impact(&mut sim.vehicles[1]), None);
    assert_eq!(sim.vehicles[1].velocity, Vec3::Z * 8.);
    sim.apply_cheat_code("MRFREEZE");
    sim.apply_cheat_code("SYRUP");
    sim.step(FIXED_DT, &Default::default());
    assert_eq!(sim.vehicles[1].position, pos);
    assert_eq!(sim.vehicles[1].velocity, Vec3::ZERO);
    assert_eq!(sim.sim_time, 2. * FIXED_DT);
    assert_eq!(sim.vehicle_weapons[1][0].cooldown, 1. - FIXED_DT);
    let mut trip = parked_session();
    let rt = trip.mission_runtime.as_mut().unwrap();
    rt.script.objects.push("walker".into());
    let start = Vec3::new(150., 0., 150.);
    let id = rt.object_id("walker").unwrap();
    rt.pedestrians.insert(
        id,
        PedestrianState {
            position: start,
            ..Default::default()
        },
    );
    rt.actor_orders
        .insert("walker".into(), ActorOrder::Goto(start + Vec3::Z * 10.));
    trip.apply_cheat_code("MRFREEZE");
    trip.step(FIXED_DT, &Default::default());
    assert_eq!(
        trip.mission_runtime.as_ref().unwrap().pedestrians[&id].position,
        start
    );
    trip.apply_cheat_code("MRFREEZE");
    trip.step(FIXED_DT, &Default::default());
    let z = trip.mission_runtime.as_ref().unwrap().pedestrians[&id]
        .position
        .z;
    assert!(z > start.z);
    println!(
        "MISSION w143 motion {} {}",
        sim.sim_time.to_bits(),
        z.to_bits()
    );
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave143_bunkers() {
    let Some(mut sim) = load_test_session_mode("t14", GameMode::KillFest, true) else {
        return;
    };
    for _ in 0..100 {
        sim.step(FIXED_DT, &Default::default());
    }
    let gun = sim
        .mission_runtime
        .as_ref()
        .unwrap()
        .artillery("t01")
        .unwrap();
    let owner = gun.owner_id();
    let pos = gun.position + gun.shooter.forward().with_y(0.).normalize() * 40.;
    sim.vehicles[0].position = pos.with_y(sim.world.sample_ground(pos).height + 0.04);
    sim.apply_cheat_code("MRFREEZE");
    for _ in 0..45 {
        let events = sim.step(FIXED_DT, &Default::default());
        assert!(
            !events
                .iter()
                .any(|e| matches!(e,SimEvent::WeaponFired{vehicle_id,..} if *vehicle_id==owner))
        );
    }
    let mut kiss = sim.clone();
    kiss.target_lock.targeted_vehicle_id = Some(owner);
    kiss.apply_cheat_code("KISS");
    assert!(
        kiss.mission_runtime
            .as_ref()
            .unwrap()
            .artillery("t01")
            .unwrap()
            .is_dead()
    );
    // LOVE passes over the present target, which by now is this gun.
    sim.target_lock = Default::default();
    sim.apply_cheat_code("LOVE");
    assert!(
        sim.mission_runtime
            .as_ref()
            .unwrap()
            .artillery("t01")
            .unwrap()
            .is_dead()
    );
    assert!(!sim.world.bunker_colliders.contains_key(&owner));
    println!(
        "MISSION w143 bunkers {owner} {:?}",
        sim.bunker_visual_states().iter().filter(|b| b.2).count()
    );
}

#[test]
fn wave143_landing() {
    let mut sim = parked_session();
    let mut durations = vec![];
    for (height, state) in [(2., PedAnimState::Landing), (7., PedAnimState::Collapse)] {
        let mut ped = PedestrianState {
            position: Vec3::new(150., height, 150.),
            grounded: false,
            ..Default::default()
        };
        ped.step(Default::default(), &sim.world, FIXED_DT);
        assert_eq!(ped.anim_state.clip(), Some((1, 0.8)));
        for _ in 0..150 {
            ped.step(Default::default(), &sim.world, FIXED_DT);
            if ped.grounded {
                break;
            }
        }
        assert_eq!(ped.anim_state, state);
        let (clip, duration) = state.clip().unwrap();
        let ticks = (duration / FIXED_DT).ceil() as usize;
        for _ in 1..ticks {
            ped.step(Default::default(), &sim.world, FIXED_DT);
        }
        assert_eq!(ped.anim_state, state);
        ped.step(Default::default(), &sim.world, FIXED_DT);
        if height == 2. {
            assert_eq!(
                (ped.health, ped.anim_state),
                (100., PedAnimState::Locomotion)
            );
        } else {
            assert_eq!(
                (ped.health, ped.anim_state, ped.anim_time),
                (0., PedAnimState::Collapse, duration)
            );
        }
        durations.push((clip, duration.to_bits(), ticks));
    }
    sim.pedestrian.position = Vec3::new(150., 7., 150.);
    sim.pedestrian.grounded = false;
    sim.apply_cheat_code("CUDDLE");
    for _ in 0..100 {
        sim.step(FIXED_DT, &Default::default());
    }
    assert_eq!(sim.pedestrian.anim_state, PedAnimState::Landing);
    assert_eq!(sim.pedestrian.health, 100.);
    sim.pedestrian.anim_state = PedAnimState::Collapse;
    sim.pedestrian.anim_time = 0.2;
    sim.finish_player_respawn();
    assert_eq!(sim.pedestrian.anim_state, PedAnimState::Locomotion);
    assert_eq!(sim.pedestrian.anim_time, 0.);
    println!("MISSION w143 landing {durations:?}");
}

#[test]
fn wave143_voice() {
    use i82_formats::slc::{SlcInstruction, SlcOpcode::*};
    for stem in VO_PAIRS {
        let name = format!("{stem}.wav");
        let mut expected = name.clone();
        expected.replace_range(5..6, "x");
        assert_eq!(resolve_profanity_vo_clip(&name, true), expected);
        assert_eq!(resolve_profanity_vo_clip(&name, false), name);
    }
    for name in [
        "",
        "é🦀",
        "an001a05.ogg",
        "an999a05.wav",
        "an102a05.wav",
        "an001v00.wav",
    ] {
        assert_eq!(resolve_profanity_vo_clip(name, true), name);
    }
    let mut sim = parked_session();
    assert!(!sim.profanity_vo);
    let rt = sim.mission_runtime.as_mut().unwrap();
    rt.script.commands = vec!["cbFromPrior".into()];
    rt.script.strings = vec!["AN001A05.WAV".into()];
    rt.script.instructions = [ArgVal, CallBuiltin, YieldJump]
        .map(|op| SlcInstruction {
            opcode: op as i32,
            arg: 0,
        })
        .into();
    rt.threads.push(VmThread {
        stack: vec![StackCell::Int(0)],
        bp: 0,
        pc: 0,
        args: vec![],
        cond: true,
        finished: false,
    });
    for expected in ["AN001A05.WAV", "AN001x05.WAV"] {
        let events = sim.step(FIXED_DT, &Default::default());
        assert!(
            events
                .iter()
                .any(|e| matches!(e,SimEvent::MissionVo{clip} if clip==expected))
        );
        sim.profanity_vo = true;
        // The second line would wait for the first.
        sim.mission_runtime.as_mut().unwrap().voice_length(0.);
    }
    println!(
        "MISSION w143 voice {} {}",
        VO_PAIRS.len(),
        resolve_profanity_vo_clip("gntaua63.wav", true)
    );
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave143_garage() {
    let Some(sim) = load_test_session_mode("m03", GameMode::KillFest, true) else {
        return;
    };
    let starter = sim.vehicle_specials[0]
        .iter()
        .map(|s| s.class)
        .collect::<Vec<_>>();
    assert_eq!(
        starter,
        [WeaponClass::SpecialFlare, WeaponClass::SpecialNo2]
    );
    let mut vdf = parse_vdf_for_test();
    let (_, trip, _) = sim.catalog.build_loadout(&vdf, false);
    let (_, arena, _) = sim.catalog.build_session_loadout(&vdf, false, true);
    assert_eq!(trip.len(), 3);
    assert_eq!(arena.len(), 2);
    assert_eq!(arena[0].max_ammo, 10);
    assert_eq!(arena[1].class, WeaponClass::SpecialAcidX);
    crate::limit_arena_shields(&mut vdf);
    assert_eq!(
        vdf.shields
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>(),
        ["Armor", "Heat_Missile_Shielding", "Acid_Shielding"]
    );
    println!(
        "MISSION w143 garage {starter:?} {} {}",
        trip.len(),
        arena[0].max_ammo
    );
}

fn parse_vdf_for_test() -> i82_formats::ascii::VehicleDef {
    let mut text = String::from("Vehicle_Object\nVehicle_Data {\nChassis = colightn.cdf\n");
    for (section, items) in [
        (
            "Specials",
            [
                "NO2_Special_1",
                "Acid-X_Special_1",
                "NO2_Special_1",
                "Chaff_Special_1",
            ],
        ),
        (
            "Shields",
            [
                "Armor",
                "Heat_Missile_Shielding",
                "Flame_Shielding",
                "Acid_Shielding",
            ],
        ),
    ] {
        text.push_str(&format!("{section} {{\n"));
        for (i, item) in items.iter().enumerate() {
            text.push_str(&format!("Front{i} {{\nName = {item}\n}}\n"));
        }
        text.push_str("}\n");
    }
    text.push('}');
    crate::parse_vdf(&text).unwrap()
}

fn online_arena() -> SimSession {
    let mut sim = arena();
    sim.set_local_peer_id(Some(7));
    sim.vehicles.truncate(1);
    sim.vehicle_weapons.truncate(1);
    sim.vehicle_specials.truncate(1);
    sim
}

fn peer(sim: &mut SimSession, id: u32, pos: Vec3, destroyed: bool) {
    sim.upsert_remote_vehicle(
        id,
        "Rival".into(),
        0,
        String::new(),
        pos,
        Quat::IDENTITY,
        Vec3::ZERO,
        destroyed,
    );
}

fn deaths(events: &[SimEvent]) -> Vec<(u32, Option<u32>, bool)> {
    events
        .iter()
        .filter_map(|e| match e {
            SimEvent::VehicleDestroyed {
                target_id,
                attacker_id,
                on_foot,
                ..
            } => Some((*target_id, *attacker_id, *on_foot)),
            _ => None,
        })
        .collect()
}

// A death between ticks used to be cleared before the client could report it.
#[test]
fn wave243_remote_kill_reaches_the_client_once() {
    let mut sim = online_arena();
    let at = sim.vehicles[0].position + Vec3::X * 60.;
    peer(&mut sim, 9, at, false);
    sim.apply_remote_damage(9, 1e6, Some("rocket"));
    let row = |sim: &SimSession, id| {
        let r = sim.mode_runtime.scores.iter().find(|r| r.vehicle_id == id);
        r.map(|r| (r.kills, r.deaths)).unwrap()
    };
    assert_eq!((row(&sim, 1), row(&sim, 9)), ((0, 1), (1, 0)));
    let events = sim.step(FIXED_DT, &Default::default());
    assert_eq!(deaths(&events), [(1, Some(9), false)]);
    assert_eq!((row(&sim, 1), row(&sim, 9)), ((0, 1), (1, 0)));
    assert!(deaths(&sim.step(FIXED_DT, &Default::default())).is_empty());
}

#[test]
fn wave243_a_peer_wreck_is_shown_once() {
    let mut sim = online_arena();
    let at = sim.vehicles[0].position + Vec3::X * 60.;
    peer(&mut sim, 9, at, false);
    peer(&mut sim, 9, at, true);
    peer(&mut sim, 9, at, true);
    assert_eq!(
        deaths(&sim.step(FIXED_DT, &Default::default())),
        [(9, None, false)]
    );
    // A late pose from before the kill must not replay the blast.
    peer(&mut sim, 9, at, false);
    peer(&mut sim, 9, at, true);
    assert!(deaths(&sim.step(FIXED_DT, &Default::default())).is_empty());
}

#[test]
fn wave243_foot_death_leaves_no_wreck() {
    let mut foot = parked_session();
    foot.apply_cheat_code("NUKEME");
    let events = foot.step(FIXED_DT, &Default::default());
    assert_eq!(deaths(&events), [(1, Some(1), true)]);
}

#[test]
fn wave243_online_headshot_rolls_on_the_victim() {
    let killed = |class: &str| {
        let mut sim = online_arena();
        let at = sim.vehicles[0].position + Vec3::X * 60.;
        peer(&mut sim, 9, at, false);
        sim.vehicles[0].armor = 0.;
        // A quarter chance at worst, so a dead driver is certain well before this.
        for _ in 0..200 {
            sim.vehicles[0].internal = 50.;
            sim.apply_remote_damage(9, 1., Some(class));
            let events = sim.step(FIXED_DT, &Default::default());
            if events.iter().any(|e| {
                matches!(
                    e,
                    SimEvent::DriverKilled {
                        vehicle_id: 1,
                        attacker_id: 9
                    }
                )
            }) {
                assert!(deaths(&events).is_empty());
                let row = sim.mode_runtime.scores.iter().find(|r| r.vehicle_id == 9);
                assert_eq!(row.unwrap().kills, 1);
                return true;
            }
        }
        false
    };
    assert!(killed(crate::weapons::HANDGUN_SLUG));
    assert!(!killed("slug"));
}

#[test]
fn wave243_foot_shot_dips_onto_a_low_car() {
    let mut sim = arena();
    sim.player_control = ControlMode::OnFoot;
    sim.cheat_freeze_ai = true;
    let car = sim.vehicles[1].position;
    sim.pedestrian.health = sim.pedestrian.max_health;
    sim.pedestrian.yaw = 0.;
    let mut shoot = |x: f32| {
        sim.projectiles.clear();
        sim.pedestrian.position = car + Vec3::new(x, 0., -12.);
        sim.pedestrian.handgun_cooldown = 0.;
        let mut cmd = PlayerCommand::default();
        cmd.pedestrian.fire_handgun = true;
        let mut events = sim.step(FIXED_DT, &cmd);
        let slope = sim.projectiles[0].velocity.y;
        for _ in 0..20 {
            events.extend(sim.step(FIXED_DT, &Default::default()));
        }
        let hit = events.iter().any(|e| {
            matches!(
                e,
                SimEvent::VehicleHit {
                    target_id: 2,
                    from_handgun: true,
                    ..
                }
            )
        });
        (slope < 0., hit)
    };
    assert_eq!(shoot(0.), (true, true));
    assert_eq!(shoot(8.), (false, false));
}

#[test]
fn wave243_respawn_button_brings_a_wreck_back() {
    let mut sim = online_arena();
    sim.request_respawn();
    sim.step(FIXED_DT, &Default::default());
    assert!(!sim.awaiting_respawn());
    sim.apply_cheat_code("NUKEME");
    assert!(sim.awaiting_respawn());
    sim.request_respawn();
    sim.step(FIXED_DT, &Default::default());
    assert!(sim.vehicles[0].regen.is_some() || !sim.awaiting_respawn());
}

fn ledger(sim: &SimSession, id: u32) -> (i32, i32) {
    let row = sim.mode_runtime.scores.iter().find(|r| r.vehicle_id == id);
    row.map(|r| (r.kills as i32, r.deaths as i32)).unwrap()
}

#[test]
fn wave244_a_lethal_ram_scores_for_the_other_car() {
    let mut sim = arena();
    sim.mode_runtime =
        crate::modes::ModeRuntime::new(GameMode::KillFest, &sim.world, &sim.vehicles);
    let at = sim.vehicles[1].position;
    sim.vehicles[0].position = at - Vec3::Z * 9.;
    sim.vehicles[0].velocity = Vec3::Z * 45.;
    (sim.vehicles[1].armor, sim.vehicles[1].internal) = (0., 1.);
    let mut events = Vec::new();
    for _ in 0..30 {
        events.extend(sim.step(FIXED_DT, &Default::default()));
        if sim.vehicles[1].destroyed {
            break;
        }
    }
    assert_eq!(deaths(&events), [(2, Some(1), false)]);
    assert_eq!(ledger(&sim, 2).1, 1);
    assert_eq!(ledger(&sim, 1).0, 1);
}

#[test]
fn wave244_a_dead_peer_on_foot_blocks_nothing() {
    let mut sim = online_arena();
    sim.remote_pedestrians.push(crate::RemotePedestrian {
        peer_id: 9,
        ..Default::default()
    });
    sim.mode_runtime.mode = GameMode::HotPotato;
    assert_eq!(sim.objective_pedestrians(false).len(), 1);
    sim.remote_pedestrians[0].anim = crate::PedAnimState::Collapse as u8;
    assert!(sim.objective_pedestrians(false).is_empty());
    assert_eq!(sim.objective_pedestrians(true).len(), 1);
}

#[test]
fn wave244_a_near_miss_hurts_a_peer_on_foot() {
    let mut sim = online_arena();
    let at = sim.vehicles[0].position + Vec3::X * 40.;
    sim.remote_pedestrians.push(crate::RemotePedestrian {
        peer_id: 9,
        position: at,
        ..Default::default()
    });
    let ground = sim.world.sample_ground(at + Vec3::Z * 3.).height;
    sim.projectiles.push(crate::Projectile {
        splash_radius: 6.5,
        ..super::wave67::shot(
            Vec3::new(at.x, ground + 0.5, at.z + 3.),
            Vec3::NEG_Y * 60.,
            crate::WeaponClass::Rocket,
            2600.,
        )
    });
    let mut hit = 0.;
    for _ in 0..10 {
        for e in sim.step(FIXED_DT, &Default::default()) {
            if let SimEvent::VehicleHit {
                target_id: 9,
                attacker_id: 1,
                damage,
                ..
            } = e
            {
                hit += damage;
            }
        }
    }
    assert!(hit > 1000., "{hit}");
}

#[test]
fn wave244_a_bot_returns_after_losing_its_driver() {
    let mut sim = arena();
    sim.bots_enabled = true;
    sim.headshot_kill(1, 1, None);
    assert!(!sim.vehicles[1].occupied);
    for _ in 0..300 {
        sim.step(FIXED_DT, &Default::default());
    }
    assert!(sim.vehicles[1].occupied && !sim.vehicles[1].driver_lost);
}

#[test]
fn wave244_only_the_host_counts_a_potato_loss() {
    let mut sim = online_arena();
    let at = sim.vehicles[0].position + Vec3::X * 60.;
    peer(&mut sim, 9, at, false);
    sim.step(FIXED_DT, &Default::default());
    let before = ledger(&sim, 1);
    sim.apply_remote_damage(9, 1., Some(crate::weapons::POTATO_SLUG));
    let events = sim.step(FIXED_DT, &Default::default());
    assert!(sim.vehicles[0].destroyed);
    assert_eq!(ledger(&sim, 1), before);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, SimEvent::PotatoDetonated { vehicle_id: 1 }))
    );
}

#[test]
fn wave244_the_result_is_worded_for_the_viewer() {
    let mut sim = online_arena();
    sim.simtext = None;
    sim.local_peer_id = Some(7);
    let end = |id| crate::modes::MatchEnd {
        vehicle_id: id,
        name: "Ace".into(),
        team: 99,
        ..Default::default()
    };
    sim.apply_match_end(end(7));
    assert_eq!(sim.mode_runtime.result.as_ref().unwrap().vehicle_id, 1);
    sim.apply_match_end(end(9));
    assert!(sim.mode_runtime.status_banner.contains("Ace"));
}

#[test]
fn wave244_lost_weather_gives_way_to_the_map() {
    use i82_formats::ascii::WeatherKind;
    let mut sim = arena();
    let own = sim.world.weather;
    sim.set_lost_weather(WeatherKind::Windy);
    assert_eq!(sim.world.weather_loop(), Some("wind.wav"));
    sim.set_lost_weather(WeatherKind::None);
    assert_eq!(sim.world.weather, own);
}
