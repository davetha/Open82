use super::wave64::parked_session;
use super::wave66::{deck, triangle, wall};
use super::*;
use crate::world::make_mesh_collider;
use crate::{
    FIXED_DT, PlayerCommand, SimSession, VehicleInput, WeaponClass, modes::GameMode, step_vehicle,
    tests::load_test_session_mode,
};

pub(super) fn shot(position: Vec3, velocity: Vec3, class: WeaponClass, damage: f32) -> Projectile {
    Projectile {
        id: 600,
        owner_vehicle_id: 1,
        class,
        position,
        velocity,
        max_speed: 600.,
        damage,
        splash_radius: 0.,
        remaining_life: 1.,
        target_vehicle_id: None,
        cosmetic: false,
        from_handgun: false,
        flight: Default::default(),
    }
}

// Supply the lethal contact only. Let the normal weapon step apply
// damage, death blasts and events before the retail threads run.
pub(super) fn lethal_hit(sim: &mut SimSession, i: usize) {
    let v = &sim.vehicles[i];
    sim.projectiles.push(shot(
        v.position + Vec3::Y * 0.9,
        Vec3::Z * 10.,
        WeaponClass::Slug,
        v.armor + v.internal + 1.,
    ));
}

pub(super) fn actor(sim: &SimSession, name: &str) -> usize {
    sim.vehicles
        .iter()
        .position(|v| v.matches_actor(name))
        .unwrap()
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave67_t11_single_frame_skip_starts_convoy() {
    let Some(mut sim) = load_test_session_mode("t11", GameMode::KillFest, true) else {
        return;
    };
    let mut skip = PlayerCommand::default();
    skip.vehicle.brake = 1.;
    sim.step(FIXED_DT, &skip);
    let rt = sim.mission_runtime.as_ref().unwrap();
    assert_eq!(rt.globals[17], 1);
    assert_eq!(rt.globals[19], 0);
    sim.step(FIXED_DT, &PlayerCommand::default());
    let rt = sim.mission_runtime.as_ref().unwrap();
    assert_eq!(rt.globals[17], 2);
    assert!(matches!(rt.actor_order("SSS1"), Some(ActorOrder::Goto(_))));
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave67_t11_chip_ejection_and_replacement_from_startup() {
    let Some(mut sim) = load_test_session_mode("t11", GameMode::KillFest, true) else {
        return;
    };
    let old = actor(&sim, "SSS1");
    // The VM selects the nearest usable empty car: a parked one, or USER's own once it is left.
    let mut replacement = None;
    let chip = WeaponSlot::from_wdf(sim.catalog.get("gchipkpo").unwrap(), "Back1");
    let muzzle_speed = chip.bullet_velocity.max(60.);
    sim.vehicle_weapons[0].push(chip);
    let mut fired = false;
    let mut ejected = None;
    let mut sought = false;
    let mut walked = 0_f32;
    for t in 0..7400 {
        let mut cmd = PlayerCommand::default();
        // Skip the opening immediately. Use closed-loop rear alignment to aim the
        // Back1 CHIP launcher at SSS1 across compiler/FP differences, then exit once
        // the shot hits/flies.
        // The CHIP inherits shooter velocity. Account for SSS1's closing
        // speed when estimating flight time on the approach to Groove.
        let delta = sim.vehicles[old].position - sim.vehicles[0].position;
        let d = delta.length();
        let relative = sim.vehicles[old].velocity - sim.vehicles[0].velocity;
        let closing = muzzle_speed - relative.dot(delta.normalize_or_zero());
        let to_sss1 = (delta + relative * (d / closing.max(1.))).with_y(0.);
        let rear_fwd = -(sim.vehicles[0].rotation * Vec3::Z)
            .with_y(0.0)
            .normalize_or_zero();
        let right = (sim.vehicles[0].rotation * Vec3::X)
            .with_y(0.0)
            .normalize_or_zero();
        let to_dir = to_sss1.normalize_or_zero();
        let rear_dot = rear_fwd.dot(to_dir);
        let lateral = right.dot(to_dir);
        if !fired && sim.vehicles[0].is_player {
            let speed_fwd = sim.vehicles[0]
                .velocity
                .dot(sim.vehicles[0].rotation * Vec3::Z);
            // Reverse gently onto the open road behind the player so Back1 aligns dead-center
            // with SSS1 without nosing into the parked vehicles ahead of spawn.
            if d < 150.0 && d > 20.0 && rear_dot < 0.9999 {
                if speed_fwd > -5.0 {
                    cmd.vehicle.brake = 0.55;
                }
                cmd.vehicle.steer_is_analog = true;
                // Without wreck pushes (0x1006844f), gain 1.5 leaves
                // the shot over two metres off axis at 33 m; 6 holds it under one.
                cmd.vehicle.steer = (-lateral * 6.).clamp(-0.75, 0.75);
            } else {
                cmd.vehicle.handbrake = true;
            }
        } else {
            cmd.vehicle.handbrake = true;
        }
        // Stay within attack range during the longer walk to the van.
        if sim.player_control == ControlMode::OnFoot && ejected.is_none() {
            cmd.pedestrian.strafe = 1.;
            cmd.pedestrian.sprint = true;
        }
        // Exit once SSS1 has selected a replacement.
        if fired && sought && sim.vehicles[0].is_player {
            cmd.toggle_exit_enter = true;
        }
        // Keep the other approaching Creepers from killing the player.
        for i in 1..sim.vehicles.len() {
            let v = &sim.vehicles[i];
            if !v.destroyed
                && v.mission_driver.as_deref().is_some_and(|n| {
                    matches!(n, "SSS2" | "SSS3" | "SSS4" | "SSS5" | "SSS6")
                        || (n == "SSS7" && ejected.is_some())
                })
                && v.position.distance(sim.vehicles[0].position) < 260.
            {
                lethal_hit(&mut sim, i);
            }
        }
        // With the retail inventory order the later .998 alignment leaves
        // the player exposed until mission failure, and Groove can kill SSS1
        // before the chip's 2.5 s delay. Fire early, within a degree or so.
        if !fired
            && d < 50.
            && rear_dot > 0.9998
            && sim.vehicles[0].is_player
            && sim.vehicle_weapons[0]
                .last()
                .is_some_and(|w| w.cooldown <= 0.0 && w.ammo > 0)
        {
            assert_eq!(sim.mission_runtime.as_ref().unwrap().globals[19], 1);
            cmd.fire_hardpoint = Some(sim.vehicle_weapons[0].len() - 1);
        } else if ejected.is_some() {
            // Wrecked without a blast, which would kill SSS1 standing beside it.
            sim.vehicles[old].destroyed = true;
        }
        let events = sim.step(FIXED_DT, &cmd);
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert!(
            !rt.is_failed(),
            "tick {t} d={d:.1} rear_dot={rear_dot:.3} lat={lateral:.3} fired={fired} ejected={}",
            ejected.is_some()
        );
        if cmd.fire_hardpoint.is_some() {
            assert!(events.iter().any(|e| matches!(
                e,
                SimEvent::WeaponFired {
                    class: WeaponClass::KarpoonChip,
                    ..
                }
            )));
            fired = true;
        }
        if events.iter().any(|e| {
            matches!(e, SimEvent::DriverEjected { vehicle_id } if *vehicle_id == sim.vehicles[old].id)
        }) {
            assert!(fired && !sim.vehicles[old].occupied);
            ejected = Some(rt.pedestrians[&2].position);
        }
        if let (Some(start), Some(ped)) = (ejected, rt.pedestrians.get(&2)) {
            walked = walked.max(start.distance(ped.position));
            if rt.threads[3].pc == 6650 {
                let handle = rt.read_cell(3, StackCell::LocalRef(9));
                let i = sim
                    .vehicles
                    .iter()
                    .position(|v| rt.vehicle_handle(v) == Some(handle))
                    .unwrap();
                assert!(i != old && !sim.vehicles[i].occupied && !sim.vehicles[i].destroyed);
                replacement = Some(i);
                sought = true;
            }
        }
        if replacement.and_then(|i| sim.vehicles[i].mission_driver.as_deref()) == Some("SSS1")
            && matches!(rt.actor_order("SSS1"), Some(ActorOrder::Attack(name)) if name == "USER")
        {
            assert!(sought && walked > 20. && sim.vehicles[old].destroyed);
            assert!(!rt.pedestrians.contains_key(&2));
            println!("t11 boarded at tick {t} after {walked:.1} m");
            return;
        }
    }
    panic!(
        "SSS1 did not board and resume attacking (fired={fired}, ejected={ejected:?}, sought={sought}, walked={walked:.1}, old_dead={}, old_occ={}, drv={:?}, pc3={}, d={:.1})",
        sim.vehicles[old].destroyed,
        sim.vehicles[old].occupied,
        replacement.map(|i| sim.vehicles[i].mission_driver.clone()),
        sim.mission_runtime.as_ref().unwrap().threads[3].pc,
        sim.vehicles[old]
            .position
            .distance(sim.vehicles[0].position),
    );
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave67_t17_interrupted_intro_handoff_and_finale() {
    for skip in [false, true] {
        let Some(mut sim) = load_test_session_mode("t17", GameMode::KillFest, true) else {
            return;
        };
        sim.mission_runtime
            .as_mut()
            .unwrap()
            .set_camera_callbacks(true);
        let ufo = actor(&sim, "ALEXUFO");
        let chop = actor(&sim, "ALEXCHOP");
        let mut generation = 0;
        let mut seen = [false; 3];
        let mut acknowledged = 0;
        for t in 0..6500 {
            let mut cmd = PlayerCommand::default();
            if skip && t == 60 {
                cmd.vehicle.brake = 1.;
            }
            let rt = sim.mission_runtime.as_ref().unwrap();
            if rt.threads[0].pc == 4515 && sim.player_control == ControlMode::OnFoot {
                let d = (sim.vehicles[0].position - sim.pedestrian.position).with_y(0.);
                cmd.pedestrian.turn_yaw = (d.x.atan2(d.z) - sim.pedestrian.yaw) / FIXED_DT;
                cmd.pedestrian.move_forward = if d.length() > 2.5 { 1. } else { 0. };
                cmd.pedestrian.sprint = true;
                cmd.toggle_exit_enter = sim.entry_target() == Some(0);
            }
            if rt.threads[4].pc == 4855
                && rt.active_objectives.contains(&1)
                && !sim.vehicles[ufo].destroyed
            {
                lethal_hit(&mut sim, ufo);
            } else if rt.threads[5].pc == 4940 && !sim.vehicles[chop].destroyed {
                lethal_hit(&mut sim, chop);
            } else if rt.threads[5].pc == 4966 {
                for n in 1..=6 {
                    let i = actor(&sim, &format!("Bronco{n}"));
                    if !sim.vehicles[i].destroyed {
                        lethal_hit(&mut sim, i);
                        break;
                    }
                }
            }
            sim.step(FIXED_DT, &cmd);
            let rt = sim.mission_runtime.as_mut().unwrap();
            assert!(!rt.is_failed());
            if rt.active_objectives.contains(&1) {
                let target = if sim.vehicles[ufo].destroyed {
                    seen[1] = true;
                    chop
                } else {
                    seen[0] = true;
                    ufo
                };
                assert_eq!(
                    rt.active_beacon(),
                    Some(sim.vehicles[target].position),
                    "{skip} {t}"
                );
            }
            if rt.completed_objectives.contains(&1) {
                seen[2] = true;
                assert!(sim.vehicles[chop].destroyed && rt.active_beacon().is_none());
            }
            // Leave the first shot pending through its interruption or
            // skip. Acknowledge each successor after one frame of latency.
            if let Some(g) = rt.pending_camera_transition() {
                if g != generation {
                    assert_eq!(g, generation + 1);
                    assert!(!rt.complete_camera_transition(generation));
                    generation = g;
                } else if g != 1 {
                    assert!(rt.complete_camera_transition(g));
                    acknowledged += 1;
                    assert!(!rt.complete_camera_transition(g));
                }
            }
            if skip && t == 60 {
                assert_eq!(rt.pending_camera_transition(), None);
                assert!(!rt.complete_camera_transition(1));
            }
            if rt.is_succeeded() {
                println!("t17 skip={skip} succeeded at tick {t}");
                break;
            }
        }
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert!(rt.is_succeeded() && rt.pending_camera_transition().is_none());
        assert_eq!(seen, [true; 3]);
        assert_eq!(generation, if skip { 4 } else { 5 });
        assert_eq!(acknowledged, generation - 1);
    }
}

#[test]
fn wave67_overlapping_span_salvo() {
    let mut sim = parked_session();
    let p = Vec3::new(160., 12., 160.);
    for (prop_id, hp) in [(43, 100.), (44, 200.)] {
        deck(&mut sim.world, p, Quat::IDENTITY);
        sim.world.mesh_colliders.last_mut().unwrap().prop_id = Some(prop_id);
        sim.world.breakables.push(BreakableProp {
            prop_id,
            team: 0,
            name: "span".into(),
            center: p,
            half_extents: Vec3::new(30., 0.1, 30.),
            rotation: Quat::IDENTITY,
            inv_rotation: Quat::IDENTITY,
            bounding_radius_xz: 43.,
            is_window: false,
            weapon_only: true,
            explodes: false,
            hp,
            max_hp: hp,
            sound: String::new(),
            broken: false,
            impact_velocity: Vec3::ZERO,
            rammed: false,
        });
    }
    assert_eq!(sim.world.sample_ground(p).height, p.y);
    let rocket = shot(p + Vec3::Y * 2., -Vec3::Y * 400., WeaponClass::Rocket, 100.);
    sim.projectiles.extend([
        Projectile {
            cosmetic: true,
            ..rocket.clone()
        },
        Projectile {
            class: WeaponClass::OrbitalUplink,
            remaining_life: FIXED_DT,
            position: p + Vec3::Y,
            velocity: -Vec3::Y * 80.,
            splash_radius: 3.,
            ..rocket.clone()
        },
        rocket.clone(),
        Projectile {
            velocity: Vec3::Y * 400.,
            position: p - Vec3::Y * 2.,
            ..rocket.clone()
        },
        Projectile {
            class: WeaponClass::Laser,
            ..rocket.clone()
        },
        rocket,
    ]);
    let events = sim.step(FIXED_DT, &PlayerCommand::default());
    let ids: Vec<_> = events
        .iter()
        .filter_map(|e| {
            if let SimEvent::PropBroken { prop_id, .. } = e {
                Some(*prop_id)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(ids, [43, 44]);
    assert_eq!(sim.world.breakables[0].impact_velocity, Vec3::ZERO);
    assert_eq!(sim.world.breakables[1].impact_velocity, Vec3::Y);
    assert_eq!(sim.projectiles.len(), 2);
    assert!(sim.projectiles[0].position.y > p.y && sim.projectiles[1].position.y < p.y);
    assert!(sim.active_laser_beams[0].end_point.y < p.y - 5.);
    assert_eq!(sim.world.sample_ground(p).height, 0.);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave67_retail_bridge_salvo() {
    let Some(mut sim) = load_test_session_mode("t09", GameMode::KillFest, true) else {
        return;
    };
    let prop = sim
        .world
        .breakables
        .iter()
        .find(|b| b.name == "Bridge11")
        .unwrap();
    let id = prop.prop_id;
    let p = sim
        .world
        .mesh_colliders
        .iter()
        .filter(|m| m.prop_id == Some(id) && m.is_support)
        .flat_map(|m| &m.floor_tris)
        .map(|t| (t.a + t.b + t.c) / 3.)
        .find(|p| {
            (sim.world.sample_ground(*p).height - p.y).abs() < 0.05
                && sim.world.sample_ground_below(*p, p.y - 0.1).height < p.y - 4.
        })
        .unwrap();
    let rocket = shot(
        p + Vec3::Y * 2.,
        -Vec3::Y * 400.,
        WeaponClass::Rocket,
        prop.hp + 10.,
    );
    sim.projectiles.extend([rocket.clone(), rocket]);
    let events = sim.step(FIXED_DT, &PlayerCommand::default());
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, SimEvent::PropBroken { prop_id, .. } if *prop_id == id))
            .count(),
        1
    );
    assert!(sim.world.sample_ground(p).height < p.y - 3.);
    assert!(
        sim.projectiles
            .iter()
            .any(|shot| shot.id == 600 && shot.position.y < p.y - 2.)
    );
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave67_heavy_brakes() {
    use i82_formats::ascii::SurfaceDef;
    let Some(retail) = load_test_session_mode("m03", GameMode::KillFest, false) else {
        return;
    };
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
    let vfs = i82_vfs::LocalDirProvider::open(&dir).unwrap();
    let mut sim = parked_session();
    let p = Vec3::new(160., 12., 160.);
    let rot = Quat::from_rotation_x(-6_f32.to_radians());
    deck(&mut sim.world, p, rot);
    let terrain = &mut sim.world.terrain;
    terrain.bounds.x0 = 144;
    terrain.bounds.z0 = 144;
    let mut tile = retail.world.terrain.tiles[0].clone();
    tile.heights.fill(0);
    tile.texture_indices = [0, 1, 0, 1];
    terrain.tiles.push(tile);
    sim.world.surfaces = [1.9, 1.9]
        .into_iter()
        .enumerate()
        .map(|(i, friction)| SurfaceDef {
            index: i as u32,
            friction,
            rolling_resistance: 0.03,
            ..Default::default()
        })
        .collect();
    let hold = VehicleInput {
        handbrake: true,
        ..Default::default()
    };
    for name in ["busstock.vdf", "trkstock.vdf", "t07rank.vdf"] {
        let spec = crate::load_vehicle_spec_and_loadout(name, &vfs, &retail.catalog, false).0;
        assert!(spec.mass_kg > 8000., "{name} fell back to a starter car");
        let mut car = VehicleState::spawn(1, 0, name, true, true, spec, p, rot);
        for ice_side in [None, Some(0), Some(1)] {
            for (i, surface) in sim.world.surfaces.iter_mut().enumerate() {
                surface.friction = if ice_side == Some(i) { 0.08 } else { 1.9 };
            }
            car.reset_at(p, rot);
            if ice_side.is_some() {
                // Standing, it would rest even on ice.
                car.velocity = rot * Vec3::NEG_Z;
            }
            // Isolate rear parking grip from the centered pedal's service
            // braking. A failed service circuit leaves the rear lock intact.
            let mut healthy = car.clone();
            car.internal_damage.brakes = 1.;
            for _ in 0..160 {
                step_vehicle(&mut car, hold, &sim.world, FIXED_DT);
                step_vehicle(&mut healthy, hold, &sim.world, FIXED_DT);
            }
            if ice_side.is_some() {
                assert!(car.position.z < p.z - 1. && car.velocity.z < -1., "{name}");
                assert!(healthy.position.z > car.position.z && healthy.position.z < p.z);
                continue;
            }
            assert!(healthy.position.distance(p) < 0.05 && healthy.speed_mps < 0.01);
            assert!(
                car.position.distance(p) < 0.05 && car.speed_mps < 0.01,
                "{name}"
            );
            let mut release = car.clone();
            step_vehicle(&mut release, VehicleInput::default(), &sim.world, FIXED_DT);
            assert!(!release.braking && release.gear == 1);
            for _ in 0..39 {
                step_vehicle(&mut release, VehicleInput::default(), &sim.world, FIXED_DT);
            }
            // 0x10062150: once at rest it stays, without the handbrake too.
            assert!(release.position.distance(car.position) < 0.05);
            let mut reverse = car.clone();
            step_vehicle(
                &mut reverse,
                VehicleInput {
                    brake: 1.,
                    ..Default::default()
                },
                &sim.world,
                FIXED_DT,
            );
            assert_eq!(reverse.gear, -1);
            // Pitch forward at a crest, raising both rear mounts while the front stays loaded.
            let rear = car.prev_wheel_comp[2];
            car.rotation = rot * Quat::from_rotation_x(0.025);
            step_vehicle(&mut car, hold, &sim.world, FIXED_DT);
            assert!(
                car.prev_wheel_comp[2] < rear && car.velocity.z <= 0.,
                "{name} {:?} {:?}",
                car.velocity,
                car.prev_wheel_comp
            );
        }
    }
}

#[test]
fn wave67_ramp_back_above_start() {
    let mut sim = parked_session();
    let start = Vec3::new(180., 0., 180.);
    let goal = start + Vec3::Y * 3.;
    let mut floors = vec![];
    for (x0, x1, z0, z1, y0, y1) in [
        (3., 7., 0., 10., 0., 3.),
        (-3., 7., 10., 13., 3., 3.),
        (-3., 2., -2., 10., 3., 3.),
    ] {
        let [a, b, c, d] = [(x0, y0, z0), (x0, y1, z1), (x1, y1, z1), (x1, y0, z0)]
            .map(|(x, y, z)| start + Vec3::new(x, y, z));
        floors.extend([triangle(a, b, c), triangle(a, c, d)]);
    }
    sim.world
        .mesh_colliders
        .push(make_mesh_collider(None, "ramp".into(), true, floors, vec![]).unwrap());
    let mut ped = PedestrianState {
        position: start,
        ..Default::default()
    };
    let mut climbed = false;
    for _ in 0..650 {
        let y = ped.position.y;
        ped.walk_to(goal, &sim.world, FIXED_DT);
        assert!((ped.position.y - y).abs() < 0.36);
        climbed |= ped.position.y > 1. && ped.position.y < 2.;
    }
    assert!(
        climbed && ped.position.distance(goal) < 1.6,
        "{:?} {} {:?}",
        ped.position,
        ped.searches,
        ped.detour.last()
    );
    assert_eq!(ped.searches, 1);
}

#[test]
fn wave67_moving_goal_around_wall() {
    let mut sim = parked_session();
    let start = Vec3::new(180., 0., 180.);
    sim.world
        .box_colliders
        .push(wall(start + Vec3::Z * 4., 7., 0.2));
    let mut ped = PedestrianState {
        position: start,
        ..Default::default()
    };
    let mut goal = start + Vec3::Z * 12.;
    for t in 0..540 {
        goal.x = start.x + 3. * (t.min(270) as f32 * 0.025).sin();
        ped.walk_to(goal, &sim.world, FIXED_DT);
    }
    assert!(
        ped.position.distance(goal) < 1.6 && ped.searches <= 2,
        "{:?} {}",
        ped.position,
        ped.searches
    );
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave67_dense_map_search_profile() {
    for level in ["m05", "m03", "t14"] {
        let Some(mut sim) = load_test_session_mode(level, GameMode::KillFest, false) else {
            return;
        };
        let origin = sim.vehicles[0].position;
        let start = origin.with_y(sim.world.sample_ground(origin).height);
        sim.world
            .box_colliders
            .push(wall(start + Vec3::Z * 1.1, 32., 0.1));
        let mut visits = None;
        let mut timings = vec![];
        for _ in 0..11 {
            let mut ped = PedestrianState {
                position: start,
                ..Default::default()
            };
            let clock = std::time::Instant::now();
            ped.walk_to(start + Vec3::Z * 15., &sim.world, FIXED_DT);
            timings.push(clock.elapsed());
            assert_eq!(ped.searches, 1);
            assert!((1000..=16_770).contains(&ped.expanded));
            assert_eq!(*visits.get_or_insert(ped.expanded), ped.expanded);
        }
        let visits = visits.unwrap();
        timings.sort();
        println!(
            "{level} {} meshes {} boxes {visits} expanded median {:?}",
            sim.world.mesh_colliders.len(),
            sim.world.box_colliders.len(),
            timings[5]
        );
    }
}

#[test]
fn wave67_fair_budget_48_blocked_walkers() {
    let mut sim = parked_session();
    let rt = sim.mission_runtime.as_mut().unwrap();
    for n in 0..48 {
        let origin = Vec3::new(150. + n as f32 * 6., 0., 150.);
        for axis in [Vec3::X, -Vec3::X, Vec3::Z, -Vec3::Z] {
            sim.world.box_colliders.push(wall(
                origin + axis * 1.1,
                if axis.x == 0. { 1.2 } else { 0.1 },
                if axis.z == 0. { 1.2 } else { 0.1 },
            ));
        }
        let id = rt.script.objects.len() as i32;
        let name = format!("blocked{n}");
        rt.script.objects.push(name.clone());
        rt.actor_orders
            .insert(name, ActorOrder::Goto(origin + Vec3::Z * 10.));
        rt.pedestrians.insert(
            id,
            PedestrianState {
                position: origin,
                ..Default::default()
            },
        );
    }
    let mut previous = 0;
    for t in 1..=96 {
        sim.step(FIXED_DT, &PlayerCommand::default());
        let peds = &sim.mission_runtime.as_ref().unwrap().pedestrians;
        assert_eq!(peds.values().map(|p| p.searches).sum::<usize>(), t);
        let work = peds.values().map(|p| p.expanded).sum::<usize>();
        assert!(work - previous <= 16_770);
        previous = work;
        if t % 48 == 0 {
            assert!(peds.values().all(|p| p.searches == t / 48));
        }
    }
}
