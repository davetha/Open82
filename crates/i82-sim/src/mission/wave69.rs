use super::wave64::parked_session;
use super::wave67::{actor, lethal_hit, shot};
use super::wave68::disable_survivor;
use super::*;
use crate::{
    FIXED_DT, PlayerCommand, SimSession, VehicleInput, WeaponClass, modes::GameMode, step_vehicle,
    tests::load_test_session_mode,
};

pub(super) fn survivor_session() -> Option<(SimSession, usize)> {
    let mut sim = load_test_session_mode("t11", GameMode::KillFest, true)?;
    let survivor = actor(&sim, "SSS7");
    let others = ["SSS1", "SSS2", "SSS3", "SSS4", "SSS5", "SSS6"].map(|name| actor(&sim, name));
    for _ in 0..4800 {
        let rt = sim.mission_runtime.as_ref().unwrap();
        if rt.active_objectives.contains(&2) {
            assert_eq!(rt.globals[26], 6);
            assert_eq!(rt.read_cell(36, StackCell::LocalRef(17)), 8);
            assert!(rt.completed_objectives.contains(&1));
            assert!(sim.vehicles[survivor].occupied);
            return Some((sim, survivor));
        }
        let mut cmd = PlayerCommand::default();
        cmd.vehicle.handbrake = rt.globals[17] <= 2;
        let targets = others.map(|i| {
            let v = &sim.vehicles[i];
            rt.globals[17] == 2
                && !v.destroyed
                && !rt.is_invincible(v.mission_driver.as_ref().unwrap())
                && v.position.distance(sim.vehicles[0].position) < 300.
        });
        for (i, hit) in others.into_iter().zip(targets) {
            if hit {
                lethal_hit(&mut sim, i);
            }
        }
        sim.step(FIXED_DT, &cmd);
    }
    panic!("no survivor selected");
}

// Stage an eastbound car inside the radius. The vehicle step takes it across
// the boundary while the survivor's exit timer is still running.
#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave69_t11_distant_ending() {
    let Some((mut sim, i)) = survivor_session() else {
        return;
    };
    let origin = sim
        .mission_runtime
        .as_ref()
        .unwrap()
        .path_anchor(8)
        .unwrap();
    let pos = origin + Vec3::X * 340.;
    sim.vehicles[0].reset_at(
        pos.with_y(sim.world.sample_ground(pos).height),
        Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
    );
    sim.vehicles[0].velocity = Vec3::X * 15.;
    disable_survivor(&mut sim.vehicles[i]);
    let mut crossed = false;
    let mut phase = false;
    for _ in 0..2200 {
        let before = (sim.player_position() - origin).with_y(0.).length();
        crossed |= before > 350. && sim.vehicles[i].occupied;
        sim.step(FIXED_DT, &PlayerCommand::default());
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert!(!rt.is_failed() && rt.globals[17] != 4);
        if !phase && rt.globals[17] == 5 {
            assert!(crossed && before > 350.);
            assert!(rt.pedestrians[&8].health > 0.);
            assert_eq!(rt.threads[38].pc, 5105);
            assert!(sim.player_position().distance(rt.path_anchor(4).unwrap()) < 3.);
            println!("phase 5 at {before:.1} m");
            phase = true;
        }
        if rt.is_succeeded() {
            assert!(phase);
            assert_eq!(rt.threads[38].pc, 5127);
            assert_eq!(rt.completed_objectives, BTreeSet::from([1, 2]));
            let events = delayed_result(&mut sim, 3);
            assert!(events.iter().any(|e| matches!(
                e,
                SimEvent::MissionResult {
                    succeeded: true,
                    ..
                }
            )));
            return;
        }
    }
    panic!("distant ending stalled");
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave69_t11_survivor_killed() {
    let Some((mut sim, i)) = survivor_session() else {
        return;
    };
    // Let the scripted teleport finish and the chassis land before impact.
    for _ in 0..60 {
        sim.step(FIXED_DT, &PlayerCommand::default());
    }
    let v = &sim.vehicles[i];
    assert!(v.grounded && v.occupied && v.is_active());
    lethal_hit(&mut sim, i);
    for _ in 0..400 {
        sim.step(FIXED_DT, &PlayerCommand::default());
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert!(sim.vehicles[i].destroyed && !rt.is_succeeded());
        if rt.is_failed() {
            assert!(rt.threads[36].finished);
            assert_eq!(rt.globals[26], 7);
            assert_eq!(rt.completed_objectives, BTreeSet::from([1]));
            assert!(rt.active_objectives.is_empty() && rt.active_beacon().is_none());
            // T11 PC 4948 selects OBX row 2.
            let quip = "You see, the point was to capture the guy.";
            let events = delayed_result(&mut sim, 4);
            assert!(events.iter().any(
                |e| matches!(e, SimEvent::MissionResult { succeeded: false, quip: Some(q) } if q == quip)
            ));
            for _ in 0..80 {
                assert!(
                    !sim.step(FIXED_DT, &PlayerCommand::default())
                        .iter()
                        .any(|e| matches!(e, SimEvent::MissionResult { .. }))
                );
            }
            return;
        }
    }
    panic!("missing failure result");
}

pub(super) fn on_bridge() -> Option<(SimSession, usize, usize)> {
    let mut sim = load_test_session_mode("t09", GameMode::KillFest, true)?;
    sim.recorded_drivers = true;
    let i = actor(&sim, "Creep3");
    let bi = sim
        .world
        .breakables
        .iter()
        .position(|p| p.name == "Bridge11")
        .unwrap();
    for t in 0..8000 {
        sim.step(
            FIXED_DT,
            &PlayerCommand {
                cycle_weapon: t == 0,
                ..Default::default()
            },
        );
        let v = &sim.vehicles[i];
        let center = sim.world.breakables[bi].center;
        if (v.position.z - center.z).abs() < 0.5 {
            assert!(v.velocity.z > 15. && (v.position.x - center.x).abs() < 3.);
            assert!(v.grounded && v.prev_wheel_on_prop == [true; 4]);
            assert!(v.prev_wheel_comp.iter().all(|&c| c > 0.1));
            return Some((sim, i, bi));
        }
    }
    panic!("convoy missed Bridge11");
}

pub(super) fn assert_released(sim: &SimSession, i: usize) {
    let car = &sim.vehicles[i];
    assert!(car.is_active() && !car.grounded && !car.skidding);
    assert_eq!(car.prev_wheel_comp, [0.; 4]);
    assert_eq!(car.prev_wheel_on_prop, [false; 4]);
    assert_eq!(car.wheel_skidding, [false; 4]);
    assert!(car.wheel_travel.iter().all(|&d| d < 0.));
}

fn fall_step(sim: &mut SimSession, i: usize) {
    let v = &sim.vehicles[i];
    let (height, vy) = (v.position.y, v.velocity.y);
    sim.step(FIXED_DT, &PlayerCommand::default());
    let v = &sim.vehicles[i];
    assert!(
        v.position.y < height
            && (v.velocity.y - vy + crate::vehicle::GRAVITY * FIXED_DT).abs() < 0.01
    );
    assert_released(sim, i);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave69_bridge11_moving_convoy_and_delayed_break() {
    let Some((mut host, i, bi)) = on_bridge() else {
        return;
    };
    let (mut peer, j, bj) = on_bridge().unwrap();
    let prop = &host.world.breakables[bi];
    let id = prop.prop_id;
    let center = host.vehicles[i].position;
    // Hit the outer deck away from the moving chassis, with no splash.
    host.projectiles.push(shot(
        center + Vec3::new(-7., 2., 0.),
        -Vec3::Y * 400.,
        WeaponClass::Rocket,
        prop.hp + 1.,
    ));
    let breaks = |s: &SimSession| {
        s.events
            .iter()
            .filter(|e| matches!(e, SimEvent::PropBroken { prop_id, .. } if *prop_id == id))
            .count()
    };
    host.step(FIXED_DT, &PlayerCommand::default());
    assert_released(&host, i);
    assert_eq!(breaks(&host), 1);
    let impact = host.world.breakables[bi].impact_velocity;
    assert!(impact.y > 0. && host.world.sample_ground(center).height < center.y - 20.);
    // Integrate the impact tick on the peer, then delay delivery by 6 ticks.
    for t in 0..=6 {
        if t > 0 {
            fall_step(&mut host, i);
        }
        peer.step(FIXED_DT, &PlayerCommand::default());
        let prop = &peer.world.breakables[bj];
        assert!(!prop.broken && prop.hp == prop.max_hp);
        assert!(peer.vehicles[j].grounded && peer.vehicles[j].prev_wheel_on_prop == [true; 4]);
    }
    let before = peer.vehicles[j].position;
    peer.apply_remote_prop_broken(id, impact);
    peer.apply_remote_prop_broken(id, Vec3::ZERO);
    assert_eq!(peer.vehicles[j].position, before);
    assert_eq!(breaks(&peer), 1);
    for (sim, car, bridge) in [(&host, i, bi), (&peer, j, bj)] {
        let b = &sim.world.breakables[bridge];
        assert!(b.broken && b.hp == 0. && b.impact_velocity == impact);
        assert!(
            sim.world
                .mesh_colliders
                .iter()
                .filter(|m| m.prop_id == Some(id))
                .all(|m| !m.active)
        );
        assert_released(sim, car);
    }
    for _ in 0..30 {
        fall_step(&mut host, i);
        fall_step(&mut peer, j);
    }
    assert!(host.vehicles[i].position.y < peer.vehicles[j].position.y);
    assert!(peer.vehicles[j].position.y < center.y - 1.);
    let velocity = peer.vehicles[j].velocity;
    peer.apply_remote_prop_broken(id, Vec3::X);
    assert_eq!(breaks(&peer), 0);
    assert_eq!(peer.vehicles[j].velocity, velocity);
    assert_eq!(peer.world.breakables[bj].impact_velocity, impact);
    assert_released(&peer, j);
}

// Require a continuous traversal. The tire starts loaded, leaves the
// staggered track and regains load without a chassis reset or pose edit.
pub(super) fn traverse(car: &mut VehicleState, world: &SimWorld, reverse: bool) {
    assert!(car.prev_wheel_comp[2] > 0.1);
    let mut lost = false;
    let input = VehicleInput {
        brake: if reverse { 1. } else { 0. },
        ..Default::default()
    };
    for _ in 0..240 {
        step_vehicle(car, input, world, FIXED_DT);
        assert!(car.grounded && car.prev_wheel_comp[3] > 0.1);
        assert!(car.yaw.abs() < 0.1 && car.angular_velocity.y.abs() < 0.35);
        assert_eq!(car.gear, if reverse { -1 } else { 1 });
        if car.prev_wheel_comp[2] == 0. {
            lost = true;
            assert!(!car.wheel_skidding[2] && !car.prev_wheel_on_prop[2]);
            assert!(if reverse {
                car.velocity.z < -1.
            } else {
                car.velocity.z > 1.
            });
        }
        if lost && car.prev_wheel_comp[2] > 0.1 {
            assert!(car.prev_wheel_on_prop[2]);
            return;
        }
    }
    panic!("incomplete crest traversal, reverse={reverse}");
}

// Release the signed pedal at the changeover so the test stops in first.
// Holding it below 4 m/s requests reverse even with the rear wheels locked.
pub(super) fn stop_in_first(car: &VehicleState) -> VehicleInput {
    VehicleInput {
        handbrake: true,
        brake: f32::from(car.velocity.dot(car.forward()) > 4.),
        ..Default::default()
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave69_heavy_worn_brakes_and_powered_reverse() {
    let Some(retail) = load_test_session_mode("m03", GameMode::KillFest, false) else {
        return;
    };
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
    let vfs = i82_vfs::LocalDirProvider::open(dir).unwrap();
    for name in ["busstock.vdf", "trkstock.vdf"] {
        let spec = crate::load_vehicle_spec_and_loadout(name, &vfs, &retail.catalog, false).0;
        assert!(spec.mass_kg > 8000.);
        for slope in [2., 6.] {
            for ice in [0, 1] {
                let (world, base) = super::wave68::crest(4., slope, ice);
                // Align the rear axle, accounting for the different wheelbases.
                let pos =
                    super::wave68::SPAN - base.rotation * Vec3::Z * (3. + spec.wheel_offsets[2].z);
                let mut car =
                    VehicleState::spawn(1, 0, name, true, true, spec.clone(), pos, base.rotation);
                car.velocity = car.forward() * 5.;
                car.internal_damage.brakes = 0.625;
                step_vehicle(&mut car, VehicleInput::default(), &world, FIXED_DT);
                assert!(car.prev_wheel_comp.iter().all(|&c| c > 0.1));
                traverse(&mut car, &world, false);
                for (i, material) in [(2, 1), (3, 0)] {
                    let hub = car.position + car.rotation * car.spec.wheel_offsets[i];
                    assert_eq!(
                        world.sample_ground(hub).friction,
                        if ice == material { 0.08 } else { 1.9 }
                    );
                }
                let mut healthy = car.clone();
                healthy.internal_damage.brakes = 0.;
                for v in [&mut healthy, &mut car] {
                    for _ in 0..320 {
                        step_vehicle(v, stop_in_first(v), &world, FIXED_DT);
                        assert!(v.braking && v.gear == 1 && v.grounded);
                        assert!(v.yaw.abs() < 0.1 && v.angular_velocity.y.abs() < 0.35);
                        if v.velocity.z < 0.1 {
                            break;
                        }
                    }
                    assert!(v.velocity.z.abs() < 0.1 && v.wheel_skidding[2] && v.wheel_skidding[3]);
                }
                let extra = car.position.z - healthy.position.z;
                assert!(extra > 0.1);
                // Compare with an unpowered release from exactly the same pose.
                let mut coast = car.clone();
                for _ in 0..20 {
                    step_vehicle(&mut coast, VehicleInput::default(), &world, FIXED_DT);
                    step_vehicle(
                        &mut car,
                        VehicleInput {
                            brake: 1.,
                            ..Default::default()
                        },
                        &world,
                        FIXED_DT,
                    );
                }
                assert!(car.velocity.z < coast.velocity.z - 0.2 && car.gear == -1);
                traverse(&mut car, &world, true);
                println!(
                    "{name} {slope} degrees ice {ice}, extra travel {extra:.2} m, reverse reload {:.2} m/s",
                    car.velocity.z
                );
            }
        }
    }
}

fn cinematic(scripted_exit: bool) -> SimSession {
    use SlcOpcode::*;
    use i82_formats::slc::{SlcInstruction, SlcPath, SlcThreadInit};
    let mut sim = parked_session();
    sim.player_control = ControlMode::InVehicle(sim.vehicles[0].id);
    sim.vehicles[0].is_player = true;
    sim.vehicles[0].occupied = true;
    sim.vehicles[0].engine_running = true;
    let mut code = vec![(PushConst, 0), (PushConst, 0), (PushConst, 20)];
    // Every frame renew the same USER path, including after the final pop.
    for frame in 0..8 {
        match frame {
            0 | 1 | 7 => code.push((CallBuiltin, 0)), // pushCam
            3 | 5 => code.push((CallBuiltin, 1)),     // popCam
            _ => {}
        }
        code.extend([(ArgVal, 1), (ArgVal, 2), (ArgVal, 3), (CallBuiltin, 2)]);
        if scripted_exit && frame == 1 {
            code.extend([(ArgVal, 1), (CallBuiltin, 3)]);
        }
        code.push((YieldJump, code.len() as i32 + 1));
    }
    let script = SlcScript {
        commands: ["pushCam", "popCam", "exactPath", "exitVehicle"]
            .map(String::from)
            .into(),
        objects: vec!["USER".into()],
        paths: vec![SlcPath {
            name: "drive".into(),
            points: vec![[100., 0., 160.]],
        }],
        strings: vec![],
        globals: vec![],
        threads: vec![SlcThreadInit {
            initial_pc: 0,
            param_count: 0,
            initial_slots: vec![],
        }],
        instructions: code
            .into_iter()
            .map(|(op, arg)| SlcInstruction {
                opcode: op as i32,
                arg,
            })
            .collect(),
    };
    sim.mission_runtime = Some(MissionRuntime::new(script, ObxObjectives::default()));
    sim
}

#[test]
fn wave69_nested_camera_and_skip() {
    for skip in [false, true] {
        let mut sim = cinematic(false);
        for frame in 0..9 {
            let mut cmd = PlayerCommand::default();
            cmd.vehicle.handbrake = skip && frame == 2;
            sim.step(FIXED_DT, &cmd);
            let rt = sim.mission_runtime.as_ref().unwrap();
            assert_eq!(
                rt.player_route.is_some(),
                frame == 7 || frame < if skip { 2 } else { 3 },
                "frame {frame} skip {skip}"
            );
            if frame == 2 {
                assert_eq!(sim.vehicles[0].braking, skip);
            }
        }
    }
}

#[test]
fn wave69_camera_dismount() {
    for scripted_exit in [false, true] {
        let mut sim = cinematic(scripted_exit);
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert!(sim.mission_runtime.as_ref().unwrap().player_route.is_some());
        if !scripted_exit {
            assert!(sim.force_exit_to_pedestrian());
            assert!(sim.mission_runtime.as_ref().unwrap().player_route.is_none());
        }
        sim.step(FIXED_DT, &PlayerCommand::default());
        let d = sim.vehicles[0].position - sim.pedestrian.position;
        sim.pedestrian.yaw = d.x.atan2(d.z);
        assert_eq!(sim.player_control, ControlMode::OnFoot);
        assert!(sim.mission_runtime.as_ref().unwrap().player_route.is_none());
        sim.step(
            FIXED_DT,
            &PlayerCommand {
                toggle_exit_enter: true,
                ..Default::default()
            },
        );
        assert_eq!(sim.player_vehicle_index(), Some(0));
        for _ in 0..4 {
            sim.step(FIXED_DT, &PlayerCommand::default());
            assert!(sim.mission_runtime.as_ref().unwrap().player_route.is_none());
        }
    }
}

#[test]
fn wave69_distant_narrow_gap_and_closing_gate() {
    use super::wave66::{panel, wall};
    use crate::world::{GateInstance, make_mesh_collider};
    for (x, close) in [(22.25, false), (22.5, true), (22.25, true), (-22., true)] {
        let mut world = parked_session().world;
        let start = Vec3::new(180., 0., 180.);
        let goal = start + Vec3::Z * 12.;
        let gate = start + Vec3::new(x, 0., 0.8);
        for side in [-1., 1.] {
            world
                .box_colliders
                .push(wall(gate + Vec3::X * (side * 48.6), 48., 0.15));
        }
        let mut mesh = make_mesh_collider(
            Some(7),
            "leaf".into(),
            false,
            vec![],
            panel(gate - Vec3::X, Vec3::X * 2.).into(),
        )
        .unwrap();
        mesh.active = false;
        world.mesh_colliders.push(mesh);
        world.gates.push(GateInstance {
            prop_id: 7,
            name: "Gate_Object".into(),
            position: gate,
            open_progress: 1.,
            hold_timer: Some(60.),
            model_file: String::new(),
            animation_duration: 1. / 0.95,
            open_sound: String::new(),
            close_sound: String::new(),
            collider_idx: Some(0),
            is_open_state: true,
        });
        let mut ped = PedestrianState {
            // The gate is timed for this pace.
            jog_speed: 6.84,
            position: if close { start } else { start - Vec3::Z * 6. },
            ..Default::default()
        };
        let mut closing = None;
        let mut blocked = false;
        let mut crossed = false;
        for t in 0..1800 {
            if close
                && closing.is_none()
                && ped
                    .detour
                    .last()
                    .is_some_and(|p| p.z > gate.z + 0.56 && p.z - ped.position.z > 1.1)
                && ped.position.z > start.z + 0.06
            {
                // Enter the last part of the closing animation. The active
                // threshold crosses while the walker straddles the panel.
                assert!((ped.position.x - gate.x).abs() < 0.05);
                closing = Some(t);
                world.gates[0].hold_timer = Some(0.);
                world.gates[0].open_progress = 0.525;
            }
            if closing.is_some_and(|c| t == c + 80) {
                world.gates[0].hold_timer = Some(30.);
            }
            world.step_gates_and_switches(FIXED_DT);
            let solid = world.mesh_colliders[0].active;
            if solid && !blocked {
                let remaining = gate.z - ped.position.z;
                assert!(remaining > 0. && remaining < ped.velocity.z * FIXED_DT);
                assert!(ped.detour.last().unwrap().z > gate.z + 0.55);
                blocked = true;
            }
            let expanded = ped.expanded;
            ped.walk_to(goal, &world, FIXED_DT);
            assert!(ped.expanded - expanded <= 16_770);
            if solid {
                assert!(ped.position.z <= gate.z - 0.54);
            }
            if !crossed && ped.position.z >= gate.z {
                assert_eq!(blocked, close);
                assert!(!solid && (ped.position.x - gate.x).abs() < 0.06);
                crossed = true;
            }
            if ped.position.distance(goal) < 1.6 {
                break;
            }
        }
        assert!(crossed && ped.position.distance(goal) < 1.6);
        assert!((2..=4).contains(&ped.searches));
    }
}
