//! Arena drivers who left their car (mbrawl.slc PC 3192-3310). Like an online peer they keep
//! their car's id, so aiming, hits and scores need nothing new.

use crate::mission::MissionRuntime;
use crate::weapons::{self, BlastSource, Projectile, WeaponClass};
use crate::{PedestrianState, RemotePedestrian, SimEvent, SimSession, SimWorld, VehicleState};
use glam::Vec3;

/// PC 3235: a driver looks no further than this for another car.
const CAR_RANGE: f32 = 150.;

#[derive(Debug, Clone)]
pub(crate) struct BotOnFoot {
    pub(crate) id: u32,
    pub(crate) ped: PedestrianState,
}

impl BotOnFoot {
    pub(crate) fn leave(car: &mut VehicleState, world: &SimWorld, thrown: bool) -> Option<Self> {
        let mut ped = PedestrianState::exit_car(car, world, thrown)?;
        ped.driver_team = Some(car.team);
        car.occupied = false;
        car.driver_lost = true;
        Some(Self { id: car.id, ped })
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
            anim: self.ped.anim_state as u8,
            model: None,
        }
    }
}

impl SimSession {
    pub(crate) fn step_bots_on_foot(&mut self, blasts: &[BlastSource], dt: f32) {
        let alone = self.local_peer_id.is_none() && self.mission_runtime.is_none();
        let mut bots = std::mem::take(&mut self.bots_on_foot);
        if bots.is_empty() {
            return;
        }
        if !alone {
            self.remote_pedestrians
                .retain(|p| !bots.iter().any(|b| b.id == p.peer_id));
        }
        // A new car or a new match ends the walk.
        bots.retain(|b| {
            alone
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
                bots[i].ped.advance_anim(dt);
                continue;
            }
            if self.mode_runtime.match_over {
                continue;
            }
            let car = self.nearest_usable_car(bots[i].id, bots[i].ped.position);
            if let Some(vi) = car {
                if bots[i].ped.scripted_entry(&self.vehicles[vi], &self.world) {
                    self.board_bot(bots[i].id, vi);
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
            bot.ped
                .run_to_attack(target, &self.world, dt, &mut search_available);
            if let Some(dir) = bot.ped.attack_on_foot(target) {
                let origin = bot.ped.position + Vec3::Y * 1.45 + dir * 0.6;
                let shot = self.next_id;
                self.next_id += 1;
                self.projectiles
                    .push(Projectile::handgun(shot, bot.id, origin, dir));
                self.events.push(SimEvent::WeaponFired {
                    vehicle_id: bot.id,
                    class: WeaponClass::Slug,
                    sound: "h45chxxx.wav".to_string(),
                    position: origin,
                    projectile_id: Some(shot),
                });
            }
        }
        bots.retain(|b| {
            self.vehicles
                .iter()
                .any(|v| v.id == b.id && v.driver_lost && !v.occupied)
        });
        if alone {
            self.remote_pedestrians = bots
                .iter()
                .filter_map(|b| {
                    let car = self.vehicles.iter().find(|v| v.id == b.id)?;
                    Some(b.pose(&car.driver_name))
                })
                .collect();
        }
        self.bots_on_foot = bots;
    }

    fn nearest_usable_car(&self, id: u32, from: Vec3) -> Option<usize> {
        self.vehicles
            .iter()
            .enumerate()
            .filter(|(_, v)| {
                MissionRuntime::usable(v)
                    && (!v.driver_lost || v.id == id)
                    && !v.mission_hidden
                    && v.regen.is_none()
                    && v.velocity.length() <= 2.
            })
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
        cars.chain(user)
            .chain(others)
            .filter(|&(t, _)| t == 0 || team == 0 || t != team)
            .map(|(_, at)| at)
            .min_by(|a, b| {
                a.distance_squared(bot.ped.position)
                    .total_cmp(&b.distance_squared(bot.ped.position))
            })
    }

    fn hurt_bot_on_foot(&mut self, bot: &mut BotOnFoot, blasts: &[BlastSource]) {
        let scale = self
            .vehicles
            .iter()
            .find(|v| v.id == bot.id)
            .map_or(1., |v| v.damage_scale);
        let mut hits = Vec::new();
        bot.ped
            .collect_blasts(&self.events, 0, blasts, scale, &mut hits);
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
            bot.ped.collapse();
            self.record_kill(bot.id, killer);
        }
    }

    fn board_bot(&mut self, id: u32, vi: usize) {
        let Some(own) = self.vehicles.iter().position(|v| v.id == id) else {
            return;
        };
        let aggression = self.vehicles[own].bot_aggression;
        if own != vi {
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
