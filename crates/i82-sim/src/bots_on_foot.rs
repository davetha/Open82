//! Arena drivers who left their car (mbrawl.slc PC 3192-3310). Like an online peer they keep
//! their car's id, so aiming, hits and scores need nothing new.

use crate::mission::MissionRuntime;
use crate::weapons::{self, BlastSource, Projectile, WeaponClass};
use crate::{
    FIRST_BOT_ID, PedestrianState, RemotePedestrian, SimEvent, SimSession, SimWorld, VehicleState,
};
use glam::Vec3;

/// PC 3235: a driver looks no further than this for another car.
const CAR_RANGE: f32 = 150.;

#[derive(Debug, Clone)]
pub(crate) struct BotOnFoot {
    pub(crate) id: u32,
    pub(crate) ped: PedestrianState,
    /// Where they last got somewhere, and how long ago.
    pub(crate) rest: (Vec3, f32),
    /// The car they run to, and for how long already.
    goal: Option<(u32, f32)>,
}

/// Somebody who fell into a canyon finds no car and no way out. After this long without a step
/// they give up and start again, which is Open82's own rule.
const GIVES_UP: f32 = 45.;

impl BotOnFoot {
    pub(crate) fn leave(car: &mut VehicleState, world: &SimWorld, thrown: bool) -> Option<Self> {
        let mut ped = PedestrianState::exit_car(car, world, thrown)?;
        ped.driver_team = Some(car.team);
        car.occupied = false;
        car.driver_lost = true;
        let rest = (ped.position, 0.);
        Some(Self {
            id: car.id,
            ped,
            rest,
            goal: None,
        })
    }

    pub(crate) fn alive(&self) -> bool {
        self.ped.health > 0.
    }

    fn pose(&self, name: &str) -> RemotePedestrian {
        RemotePedestrian {
            peer_id: self.id,
            name: name.to_owned(),
            team: self.ped.driver_team.unwrap_or(0),
            position: self.ped.position,
            velocity: self.ped.velocity,
            yaw: self.ped.yaw,
            grounded: self.ped.grounded,
            anim: self.ped.wire_anim(),
            model: None,
        }
    }
}

impl SimSession {
    /// The host before us left while this bot was walking: it goes on from the pose we saw.
    pub(crate) fn adopt_walking_bot(&mut self, index: usize) {
        let walker = self.remote_walkers.remove(&self.vehicles[index].id);
        let thrower = (walker.as_ref())
            .and_then(|w| w.thrower)
            .map(|id| self.from_wire_vid(id));
        let car = &mut self.vehicles[index];
        let Some(at) = (self.remote_pedestrians.iter()).position(|p| p.peer_id == car.id) else {
            return;
        };
        let seen = self.remote_pedestrians.swap_remove(at);
        self.remote_ped_targets.remove(&car.id);
        car.occupied = false;
        car.driver_lost = true;
        let mut ped = PedestrianState {
            position: seen.position,
            velocity: seen.velocity,
            yaw: seen.yaw,
            grounded: seen.grounded,
            driver_team: Some(car.team),
            ..Default::default()
        };
        if let Some(walker) = walker {
            ped.health = walker.health.clamp(0., ped.health);
            ped.roll_timer = walker.roll.clamp(0., crate::pedestrian::ROLL_DURATION);
            ped.roll_dir = if seen.anim == 3 { -1. } else { 1. };
            ped.grounded = !walker.airborne;
            ped.fall_origin = walker.fall.filter(|y| y.is_finite());
            ped.thrown_by = thrower;
        }
        if seen.is_dead() || ped.health <= 0. {
            ped.health = 0.;
            ped.collapse();
        }
        self.bots_on_foot.push(BotOnFoot {
            id: car.id,
            rest: (ped.position, 0.),
            ped,
            goal: None,
        });
    }

    pub(crate) fn step_bots_on_foot(&mut self, blasts: &[BlastSource], dt: f32) {
        let online = self.local_peer_id.is_some();
        let steers = self.mission_runtime.is_none() && (!online || self.mp_is_host);
        if steers && online {
            // Walking bots of the host before us come back as ours.
            let (first, last) = (FIRST_BOT_ID, u32::from(self.mp_ai_bots));
            self.remote_pedestrians
                .retain(|p| !(first..first + last).contains(&p.peer_id));
        }
        let mut bots = std::mem::take(&mut self.bots_on_foot);
        if bots.is_empty() {
            return;
        }
        if !steers {
            self.remote_pedestrians
                .retain(|p| !bots.iter().any(|b| b.id == p.peer_id));
        }
        // A new car or a new match ends the walk.
        bots.retain(|b| {
            steers
                && self
                    .vehicles
                    .iter()
                    .any(|v| v.id == b.id && v.driver_lost && !v.occupied)
        });
        for bot in &mut bots {
            if bot.alive() {
                self.hurt_bot_on_foot(bot, blasts);
            }
        }
        let mut search_available = true;
        for i in 0..bots.len() {
            if !bots[i].alive() {
                bots[i].ped.lie(&self.world, dt);
                continue;
            }
            if self.mode_runtime.match_over {
                continue;
            }
            let bot = &mut bots[i];
            if bot.rest.0.distance(bot.ped.position) > 4. || bot.ped.handgun_cooldown > 0. {
                bot.rest = (bot.ped.position, 0.);
            }
            bot.rest.1 += dt;
            if bot.rest.1 > GIVES_UP {
                bot.ped.health = 0.;
                bot.ped.thrown_by = None;
                bot.ped.collapse();
                continue;
            }
            // PC 3257-3279: they stay with one car for five seconds, whatever comes nearer.
            let (id, from) = (bots[i].id, bots[i].ped.position);
            let kept = bots[i].goal.filter(|&(_, age)| age <= 5.).and_then(|goal| {
                let vi = self.vehicles.iter().position(|v| v.id == goal.0)?;
                self.usable_on_foot(id, &self.vehicles[vi])
                    .then_some((vi, goal.1))
            });
            let chosen = kept.or_else(|| Some((self.nearest_usable_car(id, from)?, 0.)));
            bots[i].goal = chosen.map(|(vi, age)| (self.vehicles[vi].id, age + dt));
            let car = chosen.map(|c| c.0);
            if let Some(vi) = car {
                // Somebody who just landed beside a car gets up first.
                let stands = bots[i].ped.grounded && bots[i].ped.roll_timer <= 0.;
                if stands && bots[i].ped.scripted_entry(&self.vehicles[vi]) {
                    if self.vehicles[vi].up().y < 0. {
                        bots[i].ped.push_car(&mut self.vehicles[vi]);
                    } else {
                        self.board_bot(bots[i].id, vi);
                    }
                    continue;
                }
                let goal = self.vehicles[vi].position;
                bots[i]
                    .ped
                    .walk_with_budget(goal, &self.world, dt, &mut search_available);
                continue;
            }
            let Some(target) = self.foe_of_bot_on_foot(&bots, i) else {
                bots[i].ped.step(Default::default(), &self.world, dt);
                continue;
            };
            let bot = &mut bots[i];
            bot.ped.run_to_attack(target, &self.world, dt);
            if let Some(dir) = bot.ped.attack_on_foot(target) {
                let origin = bot.ped.muzzle(dir);
                let dir = self.handgun_aim(origin, dir, Vec3::Y, bot.id);
                let shot = self.next_id;
                self.next_id += 1;
                let round = Projectile::handgun(shot, bot.id, origin, dir);
                if online {
                    self.launched.push(round.clone());
                }
                self.projectiles.push(round);
                self.events.push(SimEvent::WeaponFired {
                    vehicle_id: bot.id,
                    class: WeaponClass::Slug,
                    sound: "h45chxxx.wav".to_string(),
                    position: origin,
                    projectile_id: Some(shot),
                });
            }
        }
        // 0x10095e0e: the car that threw somebody has killed them when the landing does.
        for bot in bots.iter_mut().filter(|b| !b.alive()) {
            if let Some(car) = bot.ped.thrown_by.take()
                && (self.vehicles.iter()).any(|v| v.id == car && v.occupied)
            {
                self.record_kill(bot.id, Some(car));
            }
        }
        // Drivers thrown out just now.
        bots.append(&mut self.bots_on_foot);
        bots.retain(|b| {
            self.vehicles
                .iter()
                .any(|v| v.id == b.id && v.driver_lost && !v.occupied)
        });
        if steers {
            self.remote_pedestrians
                .retain(|p| online && !bots.iter().any(|b| b.id == p.peer_id));
            self.remote_pedestrians.extend(bots.iter().filter_map(|b| {
                let car = self.vehicles.iter().find(|v| v.id == b.id)?;
                Some(b.pose(&car.driver_name))
            }));
        }
        self.bots_on_foot = bots;
    }

    pub(crate) fn usable_on_foot(&self, id: u32, v: &VehicleState) -> bool {
        MissionRuntime::usable(v)
            && (v.occupied || !v.driver_lost || v.id == id)
            && !v.mission_hidden
            && v.regen.is_none()
            // Another player has been told they get this car.
            && !v.promised
            // A player on foot wants to come back to the car they parked.
            && !self.remote_vehicle_ids.contains(&v.id)
    }

    fn nearest_usable_car(&self, id: u32, from: Vec3) -> Option<usize> {
        self.vehicles
            .iter()
            .enumerate()
            .filter(|(_, v)| self.usable_on_foot(id, v))
            .map(|(i, v)| (i, v.position.distance(from)))
            .filter(|&(_, d)| d < CAR_RANGE)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    fn foe_of_bot_on_foot(&self, bots: &[BotOnFoot], me: usize) -> Option<Vec3> {
        let bot = &bots[me];
        let team = bot.ped.driver_team.unwrap_or(0);
        let cars = self
            .vehicles
            .iter()
            .filter(|v| v.id != bot.id && v.is_active() && v.occupied && !v.mission_hidden)
            .map(|v| (v.team, v.position));
        let user = (self.player_control == crate::ControlMode::OnFoot
            && self.pedestrian.health > 0.)
            .then(|| {
                (
                    self.pedestrian.driver_team.unwrap_or(0),
                    self.pedestrian.position,
                )
            });
        let others = bots
            .iter()
            .filter(|b| b.id != bot.id && b.alive())
            .map(|b| (b.ped.driver_team.unwrap_or(0), b.ped.position));
        let walkers = self
            .remote_pedestrians
            .iter()
            .filter(|p| self.remote_vehicle_ids.contains(&p.peer_id) && !p.is_dead())
            .map(|p| (p.team, p.position));
        cars.chain(user)
            .chain(others)
            .chain(walkers)
            .filter(|&(t, _)| t == 0 || team == 0 || t != team)
            .map(|(_, at)| at)
            .min_by(|a, b| {
                a.distance_squared(bot.ped.position)
                    .total_cmp(&b.distance_squared(bot.ped.position))
            })
    }

    /// Another player's machine saw them hit this bot. False if it is not on foot.
    pub(crate) fn hit_bot_on_foot(
        &mut self,
        id: u32,
        attacker: u32,
        amount: f32,
        class: WeaponClass,
    ) -> bool {
        let Some(bot) = self.bots_on_foot.iter_mut().find(|b| b.id == id) else {
            return false;
        };
        if class == WeaponClass::AcidThrower || !bot.alive() {
            return true;
        }
        let damage = crate::difficulty::pedestrian_damage(class.contact_damage(amount), 1.);
        let mut hits = vec![(0, damage, Some(attacker))];
        let killer = bot.ped.take_hits(&mut hits, false);
        self.events.push(SimEvent::PedestrianShot {
            position: bot.ped.position,
            damage: amount,
        });
        if let Some(killer) = killer {
            bot.ped.thrown_by = None;
            bot.ped.collapse();
            self.record_kill(id, killer);
        }
        true
    }

    fn hurt_bot_on_foot(&mut self, bot: &mut BotOnFoot, blasts: &[BlastSource]) {
        let scale = self
            .vehicles
            .iter()
            .find(|v| v.id == bot.id)
            .map_or(1., |v| v.damage_scale);
        let mut hits = Vec::new();
        bot.ped
            .collect_blasts(&self.events, 0, blasts, Some(bot.id), scale, &mut hits);
        for car in &mut self.vehicles {
            if let Some((damage, _)) = bot.ped.car_impact(car)
                && damage > 0.
            {
                hits.push((self.events.len(), damage, car.occupied.then_some(car.id)));
            }
        }
        if let Some(fire) = weapons::fire_contact(&self.hazards, bot.ped.position) {
            hits.push((0, bot.ped.health, Some(fire.owner_vehicle_id)));
        }
        for (i, event) in self.events.iter().enumerate() {
            if let SimEvent::VehicleHit {
                target_id,
                attacker_id,
                damage,
                person: true,
                ..
            } = *event
                && target_id == bot.id
            {
                let damage = crate::difficulty::pedestrian_damage(damage, scale);
                hits.push((i, damage, Some(attacker_id)));
            }
        }
        if let Some(killer) = bot.ped.take_hits(&mut hits, false) {
            bot.ped.thrown_by = None;
            bot.ped.collapse();
            self.record_kill(bot.id, killer);
        }
    }

    fn board_bot(&mut self, id: u32, vi: usize) {
        let Some(own) = self.vehicles.iter().position(|v| v.id == id) else {
            return;
        };
        let aggression = self.vehicles[own].bot_aggression;
        let evicted = self.vehicles[vi].occupied;
        if evicted && vi == 0 {
            if !self.exit_to_pedestrian(true) {
                return;
            }
            self.interaction_delay = 0.5;
        }
        if evicted {
            self.trade_cars(id, self.vehicles[vi].id);
        } else if own != vi {
            self.swap_chassis(own, vi);
        }
        let car = &mut self.vehicles[own];
        car.driver_lost = false;
        car.seat_driver(false, None);
        car.bot_aggression = aggression;
        let at = car.objective_position();
        self.mode_runtime.change_body(id, id, at);
    }
}
