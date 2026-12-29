//! Driving and weapon decisions for the live simulation.
use glam::Vec3;

use crate::modes::{self, AiSkill, ModeRuntime};
use crate::vehicle::{VehicleInput, VehicleState};
use crate::weapons::{Projectile, WeaponClass, WeaponSlot};
use crate::world::SimWorld;
use crate::{SimSession, weapons::fire_weapon_slot};

pub(super) fn nearest_enemy<'a>(
    bot: &VehicleState,
    cars: &'a [VehicleState],
) -> Option<&'a VehicleState> {
    cars.iter()
        .filter(|v| {
            v.id != bot.id && v.occupied && !v.destroyed && (bot.team == 0 || v.team != bot.team)
        })
        .min_by(|a, b| {
            a.position
                .distance_squared(bot.position)
                .total_cmp(&b.position.distance_squared(bot.position))
        })
}

pub(super) fn compute_bot_goal(
    bot: &VehicleState,
    cars: &[VehicleState],
    mode: &ModeRuntime,
    world: &SimWorld,
    multiplayer: bool,
) -> (Option<Vec3>, bool) {
    // An imminent handoff takes priority even when combined health is low
    // enough to trigger the generic mode planner's emergency repair goal.
    if let Some(p) = &mode.potato
        && p.carrier_vehicle_id == Some(bot.id)
        && p.timer < 8.0
    {
        let recipient = cars
            .iter()
            .filter(|v| v.id != bot.id && v.occupied && !v.destroyed)
            .min_by(|a, b| {
                let immune =
                    |v: &VehicleState| p.no_giveback_timer > 0.0 && p.last_giver_id == Some(v.id);
                immune(a).cmp(&immune(b)).then_with(|| {
                    a.position
                        .distance_squared(bot.position)
                        .total_cmp(&b.position.distance_squared(bot.position))
                })
            });
        return (recipient.map(|v| v.position), false);
    }
    if multiplayer
        && bot.armor < 0.35 * bot.spec.max_armor
        && !mode
            .trouts
            .iter()
            .any(|t| t.carrier_vehicle_id == Some(bot.id))
        && let Some(pad) = world.regen_pads.iter().min_by(|a, b| {
            a.position
                .distance_squared(bot.position)
                .total_cmp(&b.position.distance_squared(bot.position))
        })
    {
        return (Some(pad.position), false);
    }
    modes::bot_goal(bot, cars, mode, world, multiplayer)
}

// The retail Tube is one way. A direct path to the elevated H_REGEN
// marker from the back or side leads into its skirt, below the trigger.
#[cfg_attr(test, derive(Clone))]
pub(super) struct RegenApproach {
    marker: Vec3,
    entry: Vec3,
    forward: Vec3,
}

impl RegenApproach {
    pub(super) fn from_arena(msa: &crate::MsaLevel, world: &SimWorld) -> Vec<Self> {
        msa.objects
            .iter()
            .filter(|p| p.file.trim().eq_ignore_ascii_case("aagyrpt2.stf"))
            .filter_map(|p| {
                let base = Vec3::from_array(p.position);
                let rotation = crate::placement_rotation(p);
                let expected = base + rotation * Vec3::new(0.0, 10.028, 9.535);
                let marker = world
                    .regen_pads
                    .iter()
                    .find(|pad| pad.position.distance_squared(expected) < 0.01)?
                    .position;
                let forward = rotation * Vec3::Z;
                let entry = base - forward * 21.0;
                Some(Self {
                    marker,
                    entry: entry.with_y(world.sample_ground(entry).height),
                    forward,
                })
            })
            .collect()
    }

    pub(super) fn waypoint(&self, from: Vec3, goal: Vec3) -> Option<Vec3> {
        if self.marker != goal {
            return None;
        }
        let offset = (self.marker - from).with_y(0.0);
        let ahead = offset.dot(self.forward);
        let aligned = (offset - self.forward * ahead).length_squared() < 4.0 * 4.0;
        Some(if aligned && (0.0..=36.0).contains(&ahead) {
            self.marker
        } else {
            self.entry
        })
    }
}

pub(super) fn refresh_bot_nav_path(
    bot: &mut VehicleState,
    goal: Option<Vec3>,
    world: &SimWorld,
    dt: f32,
) {
    let (Some(nav), Some(goal)) = (&world.nav_mesh, goal) else {
        bot.bot_path.clear();
        bot.bot_path_timer = 0.0;
        return;
    };
    if bot.bot_reverse_timer > 0.0
        || goal.distance_squared(bot.position) < 5.0 * 5.0
        || world
            .regen_pads
            .iter()
            .any(|p| p.position == goal && p.position.distance_squared(bot.position) < 40.0 * 40.0)
    {
        bot.bot_path.clear();
        bot.bot_path_timer = 0.0;
        return;
    }
    bot.bot_path_timer -= dt;
    if bot.bot_path_timer <= 0.0
        || bot
            .bot_path
            .last()
            .is_some_and(|p| p.distance_squared(goal) > 18.0 * 18.0)
    {
        // .aim returns the original start as waypoint zero. Never turn
        // back toward it after travelling more than a lookahead per tick.
        bot.bot_path = nav
            .find_path(bot.position.to_array(), goal.to_array(), nav.tris.len())
            .into_iter()
            .skip(1)
            .map(Vec3::from_array)
            .collect();
        // Cache failed routes too (disconnected islands, off-mesh goals).
        bot.bot_path_timer = 0.5;
    }
    let lookahead = (bot.speed_mps * 0.4).clamp(3.5, 10.0);
    let reached = bot
        .bot_path
        .iter()
        .take_while(|wp| wp.distance_squared(bot.position) < lookahead * lookahead)
        .count()
        .min(bot.bot_path.len().saturating_sub(1));
    bot.bot_path.drain(..reached);
}

fn lob_time(height: f32, vertical_speed: f32, gravity: f32) -> f32 {
    if gravity <= 0. {
        return 0.;
    }
    let vertical_speed = vertical_speed + gravity * crate::FIXED_DT * 0.5;
    (vertical_speed
        + (vertical_speed * vertical_speed + 2.0 * gravity * height)
            .max(0.0)
            .sqrt())
        / gravity
}

fn usable(slot: &WeaponSlot) -> bool {
    slot.cooldown <= 0.0 && (slot.ammo > 0 || slot.max_ammo == 0)
}

// Single-precision sin/cos round differently across targets even at
// ordinary steering angles. Round once when returning to the drive loop.
fn heading(yaw: f32) -> Vec3 {
    let (sin, cos) = f64::from(yaw).sin_cos();
    Vec3::new(sin as f32, 0., cos as f32)
}

pub(super) fn formation_goal(
    bot: &VehicleState,
    leader: &VehicleState,
    offset: glam::Vec2,
) -> (Vec3, f32) {
    // Keep lateral spacing in the leader's yaw frame even on a bank.
    // Steer toward a point ahead of the slot, but regulate speed against
    // the current slot so a follower cannot drive through the leader.
    let forward = heading(leader.yaw);
    let position = leader.position + forward * offset.y + Vec3::Y.cross(forward) * offset.x;
    let velocity = leader.velocity.with_y(0.);
    let gap = (position - bot.position).dot(forward);
    (
        position + velocity * 0.65,
        (velocity.length() + gap * 0.8).max(0.),
    )
}

pub(super) fn pace_route(bot: &VehicleState, input: &mut VehicleInput, limit: f32) {
    if bot.bot_reverse_timer > 0. {
        return;
    }
    input.use_special = bot.threats.fire_timer > 0.;
    let speed = bot.velocity.with_y(0.).length();
    input.throttle = input.throttle.min(((limit - speed) * 0.5 + 0.2).max(0.));
    if speed > limit + 0.5 {
        input.brake = input.brake.max(((speed - limit) * 0.25).min(0.85));
    }
}

// Preserve the authored escape route and arrival point. Bias only the
// intermediate steering goal away from a nearby pursuer.
pub(super) fn evade_goal(bot: &VehicleState, point: Vec3, threat: &VehicleState) -> Vec3 {
    let away = (bot.position - threat.position).with_y(0.);
    let distance = away.length();
    let to_point = (point - bot.position).with_y(0.);
    let bias = (35. - distance).clamp(0., 12.).min(to_point.length() * 0.4);
    point + away.normalize_or_zero() * bias
}

pub(super) fn drive(
    bot: &VehicleState,
    goal: (Option<Vec3>, bool),
    enemy: Option<&VehicleState>,
    weapons: &[WeaponSlot],
    world: &SimWorld,
    skill: AiSkill,
) -> VehicleInput {
    let (Some(goal), attack) = goal else {
        return VehicleInput::default();
    };
    let from_vertical = std::f32::consts::FRAC_PI_2 - bot.pitch.abs();
    let fwd = heading(bot.yaw);
    let right = Vec3::new(-fwd.z, 0.0, fwd.x);
    let blocked = |offset: Vec3| {
        world
            .resolve_horizontal_collision(
                bot.position + offset,
                bot.spec.half_width,
                bot.spec.half_height,
            )
            .is_some()
    };
    let tie_break = if bot.id.is_multiple_of(2) { 1.0 } else { -1.0 };
    let nose = bot.spec.half_length + 0.6;
    if bot.bot_reverse_timer > 0.0 {
        let rear = -fwd * (nose + 2.0);
        let steer = match (blocked(rear - right * 2.0), blocked(rear + right * 2.0)) {
            (true, false) => 1.0,
            (false, true) => -1.0,
            _ => -tie_break,
        };
        return VehicleInput {
            brake: 1.0,
            steer,
            ..Default::default()
        };
    }

    let (cruise, fire_range, fire_dot) = match skill {
        AiSkill::Easy => (0.62, 70.0, 0.94),
        AiSkill::Medium => (0.82, 95.0, 0.88),
        AiSkill::Hard => (0.98, 125.0, 0.80),
    };
    let mut target = if bot.bot_path.len() > 1 {
        bot.bot_path[0]
    } else {
        goal
    };
    // Fixed mortars are aimed with the chassis. Lead only on the final
    // approach to a combat target, never while navigating to a checkpoint.
    if attack
        && bot.bot_path.len() <= 1
        && let Some(enemy) = enemy.filter(|e| e.position == goal)
        && (22.0..=55.0).contains(&goal.distance(bot.position))
        && let Some(slot) = weapons
            .iter()
            .find(|s| s.class == WeaponClass::Mortar && usable(s))
    {
        let vy = 0.699_682_95 * slot.bullet_velocity * 0.25 + bot.velocity.y;
        let flight = lob_time(bot.position.y + 1.5 - goal.y, vy, world.gravity);
        target += (enemy.velocity - bot.velocity) * flight;
    }
    let delta = (target - bot.position).with_y(0.0);
    let distance = delta.length();
    let dir = delta.normalize_or(fwd);
    let forward = fwd.dot(dir);
    let side = right.dot(dir);
    let mut steer = if forward < 0.0 && side.abs() < 0.05 {
        tie_break
    } else {
        (crate::vehicle::heading_angle(side, forward) * 1.8).clamp(-1.0, 1.0)
    };

    // Check the bumper as well as the distant probes. Opposing hits used
    // to cancel steering and leave too little throttle to trigger recovery.
    let look = (bot.speed_mps * 0.8).clamp(6.0, 20.0);
    let left = blocked((fwd * 0.92 - right * 0.4) * look);
    let right_hit = blocked((fwd * 0.92 + right * 0.4) * look);
    let wall = blocked(fwd * nose) || blocked(fwd * (look * 0.6)) || blocked(fwd * look);
    match (left, right_hit) {
        (true, false) => steer = steer.max(0.75),
        (false, true) => steer = steer.min(-0.75),
        _ if wall || left => {
            steer = if steer.abs() < 0.1 {
                tie_break
            } else {
                steer.signum()
            }
        }
        _ => {}
    }
    // At vertical pitch the horizontal heading is undefined and YXZ yaw
    // changes by pi across the pole. Fade steering through that narrow band.
    if from_vertical < f32::EPSILON.sqrt() {
        steer *= (from_vertical / f32::EPSILON.sqrt()).max(0.);
    }
    // Brake before the bend, even when the current waypoint is dead ahead.
    let bend = bot.bot_path.get(1).map_or(1.0, |next| {
        dir.dot((*next - target).with_y(0.0).normalize_or(dir))
    });
    let corner_speed = |dot: f32| 6.0 + 25.0 * dot.max(0.0).powi(4);
    let approach_speed =
        (corner_speed(bend).powi(2) + 2.0 * 8.0 * (distance - 4.0).max(0.0)).sqrt();
    let limit = if wall || (left && right_hit) {
        5.5
    } else if left || right_hit {
        12.0
    } else {
        corner_speed(forward).min(approach_speed)
    };
    let braking = bot.velocity.dot(fwd) > limit + 1.0;
    let fire = enemy.is_some_and(|v| {
        let offset = (v.position - bot.position).with_y(0.0);
        let d = offset.length();
        d > 2.0 && d < fire_range && fwd.dot(offset) > fire_dot * d
    });
    VehicleInput {
        throttle: if braking || distance < 1.0 {
            0.0
        } else if limit < 10.0 {
            0.45
        } else {
            cruise
        },
        brake: if braking { 0.85 } else { 0.0 },
        steer,
        handbrake: braking && forward < 0.1 && bot.speed_mps > 12.0,
        fire,
        use_special: bot.threats.fire_timer > 0.0
            || (!braking && limit > 25.0 && distance > 60.0 && forward > 0.95),
        ..Default::default()
    }
}

pub(super) fn update_recovery(bot: &mut VehicleState, input: VehicleInput, impact: f32, dt: f32) {
    if bot.bot_reverse_timer > 0.0 {
        bot.bot_reverse_timer = (bot.bot_reverse_timer - dt).max(0.0);
        bot.bot_stuck_timer = 0.0;
    } else if bot.grounded
        && !bot.overturned
        && input.throttle > 0.0
        && bot.velocity.dot(bot.forward()).abs() < 1.8
    {
        bot.bot_stuck_timer += dt;
        if impact > 2.0 || input.steer.abs() > 0.7 {
            bot.bot_stuck_timer += dt;
        }
        if bot.bot_stuck_timer > 1.1 {
            bot.bot_reverse_timer = 1.35;
            bot.bot_stuck_timer = 0.0;
            bot.bot_path.clear();
            bot.bot_path_timer = 0.0;
        }
    } else {
        bot.bot_stuck_timer = (bot.bot_stuck_timer - dt * 2.0).max(0.0);
    }
}

fn blast_clear(
    bot: &VehicleState,
    cars: &[VehicleState],
    point: Vec3,
    time: f32,
    radius: f32,
) -> bool {
    cars.iter()
        .filter(|v| !v.destroyed && (v.id == bot.id || (bot.team != 0 && v.team == bot.team)))
        .all(|v| (v.position + v.velocity * time).distance_squared(point) >= (radius + 6.0).powi(2))
}

fn safe_explosive(
    sim: &SimSession,
    bot: &VehicleState,
    enemy: &VehicleState,
    shot: &Projectile,
) -> bool {
    let radius = shot.splash_radius;
    let distance = bot.position.distance(enemy.position);
    if distance < radius + 6.0 {
        return false;
    }
    if shot.class == WeaponClass::OrbitalUplink {
        return blast_clear(
            bot,
            &sim.vehicles,
            shot.position.with_y(enemy.position.y),
            shot.remaining_life,
            radius,
        );
    }

    let mortar = shot.class == WeaponClass::Mortar;
    let missile = shot.class.requires_lock();
    let direction = shot.velocity.normalize_or_zero();
    let target = enemy.position + Vec3::Y * 0.9;
    let range = target.distance(shot.position);
    let flight = if mortar {
        if !(22.0..=55.0).contains(&distance) {
            return false;
        }
        // Use the actual pitched muzzle velocity, including bank, launcher
        // momentum and the 44.402 degree bore, for the descending intercept.
        let t = lob_time(
            shot.position.y - enemy.position.y,
            shot.velocity.y,
            sim.world.gravity,
        );
        if t <= 0.0
            || t > shot.remaining_life
            || shot
                .mortar_prediction(t, sim.world.gravity)
                .distance(enemy.position + enemy.velocity * t)
                > radius * 0.75
        {
            return false;
        }
        t
    } else {
        if direction.dot(target - shot.position) < range * 0.85 {
            return false;
        }
        if missile {
            if sim.decoys.iter().any(|d| {
                d.is_flare == (shot.class == WeaponClass::IrMissile)
                    && d.position.distance_squared(shot.position) < 64.0
            }) {
                return false;
            }
            // Missile starts at 1 m/s and accelerates at half max speed.
            (2.0 * range / (shot.max_speed * 0.5)).sqrt()
        } else {
            range / shot.velocity.length().max(1.0)
        }
    };
    let impact = if mortar {
        shot.mortar_prediction(flight, sim.world.gravity)
    } else {
        target
    };
    if !blast_clear(bot, &sim.vehicles, impact, flight, radius) {
        return false;
    }

    // Probe the actual launch line, not just the vector to the enemy.
    // For homing rounds also require a clear route to the lock target.
    let steps = ((range + if mortar { 15.0 } else { 0.0 }) / 0.55).ceil() as u32;
    let mut prev = shot.position;
    for i in 0..steps {
        let fraction = i as f32 / steps as f32;
        let time = flight * fraction;
        let point = if mortar {
            shot.mortar_prediction(time, sim.world.gravity)
        } else {
            shot.position + direction * (range * fraction)
        };
        if sim
            .world
            .resolve_horizontal_collision(point, 0.45, 0.35)
            .is_some()
            || sim.world.ceiling_hit(prev, point).is_some()
            || point.y
                <= sim
                    .world
                    .sample_ground_below(point, prev.y.max(point.y))
                    .height
            || (missile
                && sim
                    .world
                    .resolve_horizontal_collision(shot.position.lerp(target, fraction), 0.45, 0.35)
                    .is_some())
        {
            return false;
        }
        if sim.vehicles.iter().any(|v| {
            v.id != bot.id
                && v.id != enemy.id
                && (v.position + Vec3::Y * 0.9).distance_squared(point)
                    <= (v.spec.collision_radius + 0.5).powi(2)
        }) {
            return false;
        }
        prev = point;
    }
    true
}

impl SimSession {
    pub(super) fn fire_bot_weapons(
        &mut self,
        vi: usize,
        enemy: &VehicleState,
        input: VehicleInput,
        locked: bool,
    ) {
        let bot = &self.vehicles[vi];
        let offset = enemy.position - bot.position;
        let pursued = offset.length_squared() > 9.0
            && offset.length_squared() < 32.0 * 32.0
            && bot.forward().dot(offset.normalize_or_zero()) < -0.55;
        for index in 0..self.vehicle_weapons[vi].len() {
            let slot = &self.vehicle_weapons[vi][index];
            if !usable(slot) {
                continue;
            }
            let dropper = matches!(
                slot.class,
                WeaponClass::DropperOil
                    | WeaponClass::DropperFire
                    | WeaponClass::DropperMine
                    | WeaponClass::DropperPaint
            );
            if dropper {
                if !pursued || bot.bot_reverse_timer > 0.0 || input.brake > 0.0 {
                    continue;
                }
                if slot.class == WeaponClass::DropperMine {
                    // The sensor is live immediately. The 0.75 s lookahead
                    // is an AI escape prediction, not an arming delay.
                    let drop = crate::weapons::drop_mount(bot, slot);
                    let radius = slot.damage * 0.0025;
                    if bot.velocity.dot(bot.forward()) <= 0.0
                        || !blast_clear(bot, &self.vehicles, drop, 0.75, radius)
                    {
                        continue;
                    }
                }
            } else if !input.fire {
                continue;
            }
            let slot_locked =
                locked && bot.bot_seeker == Some(slot.class) && slot.can_lock(bot, enemy);
            if slot.class.requires_lock() && !slot_locked {
                continue;
            }
            if matches!(
                slot.class,
                WeaponClass::Rocket
                    | WeaponClass::IrMissile
                    | WeaponClass::RadarMissile
                    | WeaponClass::Mortar
                    | WeaponClass::OrbitalUplink
            ) {
                // Stage the real projectile so safety checks share the weapon
                // code's damage, muzzle and launch physics. Commit only safe
                // shots. A failed check leaves ammo, cooldown and events alone.
                let mut candidate = slot.clone();
                let mut shots = Vec::new();
                let mut events = Vec::new();
                let mut next = self.next_id;
                if fire_weapon_slot(
                    &mut candidate,
                    bot,
                    Some(enemy),
                    slot_locked,
                    &self.world,
                    &mut next,
                    &mut shots,
                    &mut Vec::new(),
                    &mut events,
                ) && let Some(shot) = shots.pop()
                    && safe_explosive(self, bot, enemy, &shot)
                {
                    self.vehicle_weapons[vi][index] = candidate;
                    self.next_id = next;
                    self.projectiles.push(shot);
                    self.events.extend(events);
                    break;
                }
            } else if self.emitters.fire(
                &mut self.vehicle_weapons[vi][index],
                bot,
                Some(enemy),
                slot_locked,
                &self.world,
                &mut self.next_id,
                &mut self.projectiles,
                &mut self.hazards,
                &mut self.events,
            ) && !dropper
            {
                break;
            }
        }
    }
}
