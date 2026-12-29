//! Driving and weapon decisions for the live simulation.
use glam::Vec3;

use crate::modes::{self, AiSkill, ModeRuntime};
use crate::vehicle::{VehicleInput, VehicleState};
use crate::weapons::{Projectile, WeaponClass, WeaponSlot};
use crate::world::SimWorld;
use crate::{SimSession, weapons::fire_weapon_slot};

// Keep turret tracking, seeker acquisition and firing on the same target.
// An explicit mission attack order takes precedence at both call sites.
pub(super) fn combat_target<'a>(
    bot: &VehicleState,
    cars: &'a [VehicleState],
    mode: &ModeRuntime,
) -> Option<&'a VehicleState> {
    if !mode
        .trouts
        .iter()
        .any(|t| t.carrier_vehicle_id == Some(bot.id))
        && let Some(id) = mode
            .trouts
            .iter()
            .find(|t| t.team == bot.team)
            .and_then(|t| t.carrier_vehicle_id)
        && let Some(carrier) = cars
            .iter()
            .find(|v| v.id == id && v.team != bot.team && v.occupied && v.is_active())
    {
        return Some(carrier);
    }
    if let Some(p) = &mode.potato
        && p.carrier_vehicle_id == Some(bot.id)
        && let Some(recipient) = p.recipient(bot, cars)
        && (bot.team == 0 || bot.team != recipient.team)
    {
        return Some(recipient);
    }
    modes::find_nearest_enemy(bot, cars)
}

// 0x100260d4 / 0x10026ced -> 0x10103910. The controller supplies
// an analog axis. Applying the keyboard minimum here doubles the ramp.
pub(super) fn smooth_steering(bot: &VehicleState, input: &mut VehicleInput, dt: f32) {
    input.steer = bot.steer_axis + (input.steer - bot.steer_axis) * (dt / 0.2).min(1.);
    input.steer_is_analog = true;
}

pub(super) fn bot_special(bot: &VehicleState, slots: &[WeaponSlot]) -> Option<usize> {
    let class = if bot.threats.fire_timer > 0. {
        if bot.threats.fire_x_timer > 0. {
            return None;
        }
        WeaponClass::SpecialExtinguisher
    } else if bot.no2_timer <= 0. {
        WeaponClass::SpecialNo2
    } else {
        return None;
    };
    slots
        .iter()
        .position(|slot| slot.class == class && slot.ammo > 0 && slot.cooldown <= 0.)
}

pub(super) use crate::modes::bot_goal as compute_bot_goal;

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

    let (cruise, fire_range) = match skill {
        AiSkill::Easy => (0.62, 70.0),
        AiSkill::Medium => (0.82, 95.0),
        AiSkill::Hard => (0.98, 125.0),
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
        d > 2.0 && d < fire_range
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

// 0x101c2530 (mine), 0x101b4c70 (oil/fire), 0x101bbbe0 (paint).
// Sample in branch order: speed rejects consume nothing, then the ammo
// draw, then both 80 m spheres, then the distance draw and pursuit lane.
fn drop_trigger(
    bot: &VehicleState,
    enemy: &VehicleState,
    slot: &WeaponSlot,
    rng: &mut u32,
) -> bool {
    let (minimum, fraction) = match slot.class {
        WeaponClass::DropperOil | WeaponClass::DropperFire => (7., 0.35),
        WeaponClass::DropperMine => (8., 0.4),
        WeaponClass::DropperPaint => (3., 1.),
        _ => return false,
    };
    if bot.speed_mps < minimum || enemy.speed_mps < 4. {
        return false;
    }
    let mut draw = || f32::from(crate::vehicle::retail_draw(rng) & 0x7fff);
    let fwd = bot.forward();
    let paint = slot.class == WeaponClass::DropperPaint;
    if (slot.ammo as f32) < draw() * fraction * slot.max_ammo as f32 / 33000.
        || (!paint && fwd.dot(bot.velocity) < 0.)
    {
        return false;
    }
    let delta = bot.position - enemy.position;
    let d2 = delta.length_squared();
    if (delta - 20. * fwd).length_squared() > 6400. || d2 > 6400. || d2 > draw() * 6400. / 33000. {
        return false;
    }
    let pursuit = enemy.forward();
    let width = if paint {
        6.
    } else {
        6. + 8. * (1. - pursuit.dot(fwd).abs())
    };
    let along = pursuit.dot(delta.with_y(0.));
    along >= 0. && d2 - along * along <= width * width
}

impl SimSession {
    pub(super) fn fire_bot_weapons(
        &mut self,
        vi: usize,
        enemy: &VehicleState,
        input: VehicleInput,
        locked: bool,
    ) {
        let offset = enemy.position - self.vehicles[vi].position;
        let fire_dot = match self.ai_skill {
            AiSkill::Easy => 0.94,
            AiSkill::Medium => 0.88,
            AiSkill::Hard => 0.80,
        };

        let bursts = &mut self.vehicles[vi].bot_drop_bursts;
        bursts.resize(self.vehicle_weapons[vi].len(), 0.);
        for index in 0..self.vehicle_weapons[vi].len() {
            let bot = &self.vehicles[vi];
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
                let stream = matches!(
                    slot.class,
                    WeaponClass::DropperOil | WeaponClass::DropperFire
                );
                if !stream || bot.bot_drop_bursts[index] <= 0. {
                    if !drop_trigger(bot, enemy, slot, &mut self.effects_rng) {
                        continue;
                    }
                    if stream {
                        // +0x1fc bypasses pursuit checks for the rest of the burst.
                        self.vehicles[vi].bot_drop_bursts[index] = 0.8;
                    }
                }
                if slot.class == WeaponClass::DropperMine {
                    let bot = &self.vehicles[vi];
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
            } else if !input.fire
                || offset.length_squared() > slot.max_range * slot.max_range
                || (!slot.class.requires_lock()
                    && slot.bore(bot).dot(offset) <= fire_dot * offset.length())
            {
                continue;
            }
            let bot = &self.vehicles[vi];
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
                }
            } else {
                self.emitters.fire(
                    &mut self.vehicle_weapons[vi][index],
                    bot,
                    Some(enemy),
                    slot_locked,
                    &self.world,
                    &mut self.next_id,
                    &mut self.projectiles,
                    &mut self.hazards,
                    &mut self.events,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vehicle::{RETAIL_SEED, VehiclePhysicsSpec};
    use glam::Quat;

    #[test]
    fn wave110_drop_gate_draw_order_and_pursuit_width() {
        let mut bot = VehicleState::spawn(
            1,
            1,
            "Bot",
            true,
            false,
            VehiclePhysicsSpec::fallback_muscle(),
            Vec3::ZERO,
            Quat::IDENTITY,
        );
        let mut enemy = bot.clone();
        enemy.speed_mps = 4.;
        enemy.position = Vec3::new(6., 0., -20.);
        let mut slot = WeaponSlot::from_wdf(&Default::default(), "Back1");
        for (class, minimum) in [
            (WeaponClass::DropperPaint, 3.),
            (WeaponClass::DropperOil, 7.),
            (WeaponClass::DropperFire, 7.),
            (WeaponClass::DropperMine, 8.),
        ] {
            slot.class = class;
            let mut rng = RETAIL_SEED;
            bot.speed_mps = minimum - 0.01;
            assert!(!drop_trigger(&bot, &enemy, &slot, &mut rng));
            assert_eq!(rng, RETAIL_SEED);
            bot.speed_mps = minimum;
            bot.velocity = Vec3::Z * minimum;
            enemy.position.x = 6.;
            assert!(drop_trigger(&bot, &enemy, &slot, &mut rng));
            assert_eq!(rng & 0x7fff, 15226);
            enemy.position.x = 6.01;
            assert!(!drop_trigger(&bot, &enemy, &slot, &mut rng));
            enemy.position.x = 0.;
            enemy.rotation = Quat::from_rotation_y(std::f32::consts::PI);
            assert!(!drop_trigger(&bot, &enemy, &slot, &mut rng));
            enemy.rotation = Quat::IDENTITY;
        }
    }
}
