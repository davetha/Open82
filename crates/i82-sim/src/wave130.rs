use super::*;
use crate::vehicle::{angular_response, collision_arm, contact_resistance, resolve_vehicle_pair};
use crate::world::TroutZone;

fn duel(mode: GameMode, teams: u8) -> SimSession {
    let mut sim = SimSession::from_arena_with_mode(
        "room.msa",
        &MsaLevel::default(),
        tests::flat_terrain(),
        &i82_vfs::MemoryOverlayProvider::new(),
        None,
        mode,
        false,
    );
    sim.set_local_peer_id(Some(101));
    let start = sim.player_position();
    sim.vehicles[0].driver_name = "Local".into();
    sim.vehicles[0].team = 1;
    sim.upsert_remote_vehicle(
        202,
        "Rival".into(),
        2,
        "litstock.vdf".into(),
        start + Vec3::X * 100.,
        Quat::IDENTITY,
        Vec3::ZERO,
        false,
    );
    if mode == GameMode::CaptureTheTrout {
        sim.world.trout_zones = [1, 2]
            .map(|team| TroutZone {
                team,
                position: start + Vec3::Z * ((team - 1) as f32 * 100.),
                radius: 5.,
            })
            .into();
    }
    sim.mode_runtime = ModeRuntime::new(mode, &sim.world, &sim.vehicles);
    sim.mode_runtime.team_count = teams;
    // Only the host runs the Hot Potato fuse online.
    sim.mp_is_host = true;
    sim
}

#[test]
fn wave130_match_endings() {
    use GameMode::*;
    let cmd = PlayerCommand::default();
    for (mode, teams) in [
        (KillFest, 0),
        (KillFest, 2),
        (CaptureTheTrout, 2),
        (HotPotato, 0),
        (Race, 0),
        (Scored, 0),
    ] {
        let base = duel(mode, teams);
        for timed in [false, true] {
            let mut sim = base.clone();
            sim.mode_runtime.time_limit_sec = 1.;
            // The timer is still live on tick 80. A condition at equality
            // wins immediately. Equal scores one tick later are a draw.
            for _ in 0..79 {
                sim.step(FIXED_DT, &cmd);
                assert!(!sim.mode_runtime.match_over);
            }
            if timed {
                sim.step(FIXED_DT, &cmd);
                assert_eq!(sim.mode_runtime.match_time, 1.);
                assert!(!sim.mode_runtime.match_over);
            } else {
                sim.mode_runtime.condition_limit = 1;
                match mode {
                    KillFest => sim.record_remote_kill(202, Some(101)),
                    CaptureTheTrout => sim.mode_runtime.trouts[1].carrier_vehicle_id = Some(1),
                    HotPotato => {
                        let hp = sim.mode_runtime.potato.as_mut().unwrap();
                        hp.carrier_vehicle_id = Some(202);
                        hp.timer = FIXED_DT;
                    }
                    Race => {
                        let finish = sim.player_position();
                        sim.mode_runtime.race.as_mut().unwrap().checkpoints = vec![finish];
                    }
                    Scored => sim.mode_runtime.scores[0].set_retail_cash(800.875),
                }
            }
            let events = sim.step(FIXED_DT, &cmd);
            let result = sim.mode_runtime.status_banner.clone();
            assert!(sim.mode_runtime.match_over, "{mode:?} {timed}: {result}");
            assert!(
                if timed {
                    result.starts_with("DRAW")
                } else {
                    result.starts_with("VICTORY") && result.contains("Local")
                },
                "{mode:?} {timed}: {result}"
            );
            let count = |events: &[SimEvent]| {
                events
                    .iter()
                    .filter(|e| matches!(e, SimEvent::FeedMessage(s) if s == &result))
                    .count()
            };
            assert_eq!(count(&events), 1);
            let deadline = sim.mode_runtime.match_exit_deadline.unwrap();
            assert_eq!(deadline, if timed { 21.0125 } else { 21. });
            for tick in 1..=1601 {
                let events = sim.step(FIXED_DT, &cmd);
                assert_eq!(count(&events), 0);
                assert_eq!(sim.mode_runtime.status_banner, result);
                assert_eq!(sim.mode_runtime.match_exit_deadline, Some(deadline));
                assert_eq!(
                    sim.mode_runtime.match_exit_due(),
                    tick > 1600,
                    "{mode:?} {tick}"
                );
            }
            println!(
                "MISSION w130 {mode:?} {teams} {timed} {} {result}",
                deadline.to_bits()
            );
        }
    }
}

#[test]
fn wave130_timeout_over_condition() {
    let mut sim = duel(GameMode::KillFest, 0);
    sim.mode_runtime.time_limit_sec = 3600.;
    sim.mode_runtime.match_time = 3600.;
    sim.mode_runtime.condition_limit = 2;
    sim.mode_runtime.scores[0].score = 3;
    sim.mode_runtime.scores[1].score = 2;
    sim.step(FIXED_DT, &Default::default());
    assert_eq!(
        sim.mode_runtime.status_banner,
        "TIME UP! Match Winner: Local"
    );
    assert_eq!(sim.mode_runtime.match_exit_deadline, Some(3620.0125));
    println!("MISSION w130 timeout {}", sim.mode_runtime.status_banner);
}

#[test]
fn wave130_oblique_impulse() {
    let sim = duel(GameMode::KillFest, 0);
    let mut car = sim.vehicles[0].clone();
    car.position = Vec3::ZERO;
    car.spec.cg_local = Vec3::ZERO;
    car.spec.inertia_col = Vec3::new(200., 400., 800.);
    let reach = 1.48 * f32::from_bits(0x3f7f_fffe);
    let normal = Vec3::new(0., 0.6, 0.8);
    let point = Vec3::new(3., 4., 0.);
    let arm = collision_arm(&car, point);
    assert_eq!(arm, Vec3::X * reach);
    let response = angular_response(&car, arm, normal);
    let expected = Vec3::new(0., -reach * 0.8 / 400., reach * 0.6 / 800.);
    assert!(response.abs_diff_eq(expected, 1e-8));
    // The paired denominator keeps all four metres of vertical offset.
    let full = 3.2_f32.powi(2) / 200. + 2.4_f32.powi(2) / 400. + 1.8_f32.powi(2) / 800.;
    assert!((contact_resistance(&car, point, normal) - full).abs() < 1e-6);
    let q = Quat::from_rotation_z(0.77);
    car.rotation = q;
    let rotated = angular_response(&car, collision_arm(&car, q * point), q * normal);
    assert!(rotated.abs_diff_eq(q * expected, 1e-8));
    // Equal mass, head-on normal, independent 7 m/s tangential motion.
    car.rotation = Quat::IDENTITY;
    let mut other = car.clone();
    other.id = 2;
    other.position.z = 5.;
    car.velocity = Vec3::new(7., 0., 25.);
    let (speed, _, _) = resolve_vehicle_pair(&mut car, &mut other).unwrap();
    assert_eq!(speed, 25.);
    assert_eq!((car.velocity.x, other.velocity.x), (7., 0.));
    assert!((other.velocity.z - car.velocity.z - 15.64).abs() < 1e-4);
    println!(
        "DAMAGE w130 impulse {:?} {:?}",
        response.to_array().map(f32::to_bits),
        other.velocity.to_array().map(f32::to_bits)
    );
}
