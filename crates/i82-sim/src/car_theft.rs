//! Taking a car that another machine drives (`0x1009cd6e`-`0x1009ce3b`, `0x10099e31`-`0x10099eb0`):
//! the walker asks, the car's owner repeats the door test and answers, and then every machine
//! lets the two cars change places while the ids stay with their drivers.

use crate::bots_on_foot::BotOnFoot;
use crate::pedestrian::{ControlMode, PedestrianState};
use crate::vehicle::InternalDamage;
use crate::weapons::WeaponSlot;
use crate::{SimEvent, SimSession};
use serde::{Deserialize, Serialize};

/// How long a walker waits for an answer (0x10098be8).
const ANSWER_SECONDS: f32 = 4.0;
/// How long old news of the walker may still come in after the swap.
const STALE_SECONDS: f32 = 2.0;
/// The room always answers, so this only ends a promise whose answer was lost with the line.
const PROMISE_SECONDS: f32 = 15.0;

/// What only the machine that drives a car knows about it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CarLoad {
    /// Shots, charge and seconds until ready, per gun.
    pub guns: Vec<(u32, f32, f32)>,
    pub specials: Vec<(u32, f32, f32)>,
    pub damage: InternalDamage,
    /// Seconds of nitrous left.
    #[serde(default)]
    pub boost: f32,
}

impl CarLoad {
    pub fn valid(&self) -> bool {
        let banks = [&self.guns, &self.specials];
        let d = self.damage;
        banks.iter().all(|b| b.len() <= 32)
            && (0. ..=60.).contains(&self.boost)
            && (banks.iter().flat_map(|b| b.iter()))
                .all(|(_, charge, wait)| charge.is_finite() && wait.is_finite())
            && [d.engine, d.transmission, d.suspension, d.brakes]
                .iter()
                .all(|v| (0. ..=1.).contains(v))
    }
}

/// A car this machine will give away once the server has told the room.
#[derive(Clone)]
pub(crate) struct Promise {
    by: u32,
    car: u32,
    until: f32,
    /// What the walker's old car holds; this machine gets that one.
    left: Option<CarLoad>,
}

impl SimSession {
    pub(crate) fn car_index(&self, id: u32) -> Option<usize> {
        self.vehicles.iter().position(|v| v.id == id)
    }

    pub(crate) fn waits_for_car(&self) -> bool {
        self.wanted_car
            .is_some_and(|(_, until)| self.sim_time < until)
    }

    pub(crate) fn ask_for_car(&mut self, index: usize) {
        let car_id = self.vehicles[index].id;
        self.wanted_car = Some((car_id, self.sim_time + ANSWER_SECONDS));
        self.events.push(SimEvent::CarWanted { car_id });
    }

    pub fn car_load(&self, id: u32) -> Option<CarLoad> {
        let i = self.car_index(id)?;
        let bank = |slots: &[WeaponSlot]| {
            slots
                .iter()
                .map(|s| (s.ammo, s.recharge_accum, s.cooldown))
                .collect()
        };
        Some(CarLoad {
            guns: bank(self.vehicle_weapons.get(i)?),
            specials: bank(self.vehicle_specials.get(i)?),
            damage: self.vehicles[i].internal_damage,
            boost: self.vehicles[i].no2_timer.clamp(0., 60.),
        })
    }

    fn set_car_load(&mut self, id: u32, load: &CarLoad) {
        let Some(i) = self.car_index(id).filter(|_| load.valid()) else {
            return;
        };
        for (slots, sent) in [
            (&mut self.vehicle_weapons[i], &load.guns),
            (&mut self.vehicle_specials[i], &load.specials),
        ] {
            // Another number of guns means another build, which this machine does not know yet.
            if slots.len() == sent.len() {
                for (slot, &(ammo, charge, wait)) in slots.iter_mut().zip(sent) {
                    slot.ammo = ammo.min(slot.max_ammo);
                    slot.recharge_accum = charge;
                    slot.cooldown = wait;
                }
            }
        }
        let now = f64::from(self.sim_time) + self.special_time_residual;
        let car = &mut self.vehicles[i];
        car.special_banks.adopt(&self.vehicle_specials[i], now);
        car.internal_damage = load.damage;
        car.no2_timer = load.boost;
    }

    /// A promised car keeps its shots, which the new driver has been told of already.
    pub(crate) fn hold_promised_cars(&mut self) {
        let now = self.sim_time;
        self.promised_cars.retain(|p| now < p.until);
        for car in &mut self.vehicles {
            car.promised = self.promised_cars.iter().any(|p| p.car == car.id);
        }
    }

    /// Somebody else's walker wants the car `car`, which this machine drives. Says whether they
    /// may have it. It changes hands when the server passes the answer on, because by then the
    /// walker may have asked for another car or left.
    pub fn answer_car_request(&mut self, by: u32, car: u32, left: Option<CarLoad>) -> bool {
        let now = self.sim_time;
        self.promised_cars.retain(|p| now < p.until);
        if self.promised_cars.iter().any(|p| p.car == car) {
            return false;
        }
        let (Some(vi), Some(_)) = (self.car_index(car), self.car_index(by)) else {
            return false;
        };
        let v = &self.vehicles[vi];
        let Some(walker) = self
            .remote_pedestrians
            .iter()
            .find(|p| p.peer_id == by && !p.is_dead())
        else {
            return false;
        };
        let at_door = PedestrianState {
            position: walker.position,
            yaw: walker.yaw,
            ..Default::default()
        };
        if self.mission_runtime.is_some()
            || self.remote_vehicle_ids.contains(&car)
            || self.waits_for_car()
            || !v.is_active()
            || !v.carjack_allowed
        {
            return false;
        }
        let Some((_, sign)) = at_door.entry_door(v, &self.world) else {
            return false;
        };
        if v.up().y < 0. {
            self.turn_over(vi, sign);
            return false;
        }
        self.promised_cars.push(Promise {
            by,
            car,
            until: now + PROMISE_SECONDS,
            left,
        });
        true
    }

    /// 0x1009cbb7-0x1009cd25: a car on its roof is pushed back onto its wheels and loses its
    /// driver, and the walker outside stays on foot.
    fn turn_over(&mut self, vi: usize, sign: f32) {
        if vi != 0 {
            let (id, at) = (self.vehicles[vi].id, self.vehicles[vi].objective_position());
            self.mode_runtime.remove_objective_holder(id, Some(at));
            self.throw_out_driver(vi);
        } else if self.player_control != ControlMode::OnFoot && !self.exit_to_pedestrian(true) {
            return;
        }
        let car = &mut self.vehicles[vi];
        PedestrianState::push_from_door(car, sign);
        let position = car.position;
        // The request comes in between two steps, and a step starts with an empty list.
        (self.pending_cheats.events).push(SimEvent::VehiclePushed { position });
    }

    /// The owner has answered, and the server tells every machine in the room.
    pub fn car_answered(&mut self, by: u32, car: u32, granted: bool, load: Option<CarLoad>) {
        if !self.remote_vehicle_ids.contains(&car) {
            let asked = |p: &Promise| (p.by, p.car) == (by, car);
            let Some(i) = self.promised_cars.iter().position(asked) else {
                return;
            };
            let promise = self.promised_cars.swap_remove(i);
            if !granted {
                return;
            }
            if let Some(left) = &promise.left {
                self.set_car_load(by, left);
            }
            if self.vehicles.first().is_some_and(|v| v.id == car) {
                if self.player_control != ControlMode::OnFoot {
                    self.exit_to_pedestrian(true);
                }
                self.interaction_delay = 0.5;
            }
            self.trade_cars(by, car);
            return;
        }
        let mine = self.vehicles.first().is_some_and(|v| v.id == by);
        if mine {
            self.wanted_car = None;
        }
        if !granted {
            return;
        }
        if let Some(load) = &load {
            self.set_car_load(car, load);
        }
        if !self.trade_cars(by, car) {
            return;
        }
        if mine && self.player_control == ControlMode::OnFoot && self.pedestrian.health > 0. {
            self.take_wheel();
        }
    }

    /// The walker `by` gets the body of `car`, whose driver keeps the one left behind.
    pub(crate) fn trade_cars(&mut self, by: u32, car: u32) -> bool {
        let (Some(own), Some(vi)) = (self.car_index(by), self.car_index(car)) else {
            return false;
        };
        if own == vi {
            return false;
        }
        let evicted = self.vehicles[vi].occupied;
        let at = self.vehicles[vi].objective_position();
        self.mode_runtime.remove_objective_holder(car, Some(at));
        if evicted && vi != 0 && !self.remote_vehicle_ids.contains(&car) {
            self.throw_out_driver(vi);
        }
        self.swap_chassis(own, vi);
        let theirs = &mut self.vehicles[vi];
        theirs.occupied = false;
        theirs.is_player = false;
        theirs.driver_lost |= evicted && !self.remote_vehicle_ids.contains(&car) && vi != 0;
        for id in [by, car] {
            self.remote_pose_targets.remove(&id);
            self.remote_turrets.remove(&id);
        }
        if self.remote_vehicle_ids.contains(&by) {
            self.boarding_peers
                .insert(by, (self.sim_time + STALE_SECONDS, true));
        }
        if evicted && self.remote_vehicle_ids.contains(&car) && car < crate::FIRST_BOT_ID {
            self.boarding_peers
                .insert(car, (self.sim_time + STALE_SECONDS, false));
        }
        self.target_lock = Default::default();
        true
    }

    /// A computer driver goes on on foot (0x10099e94).
    pub(crate) fn throw_out_driver(&mut self, vi: usize) {
        let car = &mut self.vehicles[vi];
        if car.occupied
            && let Some(bot) = BotOnFoot::leave(car, &self.world, true)
        {
            self.bots_on_foot.push(bot);
        }
    }

    /// Seats the walker in car 0, which is theirs now.
    pub(crate) fn take_wheel(&mut self) {
        if let Some(team) = self.pedestrian.driver_team {
            self.vehicles[0].team = team;
        }
        self.vehicles[0].seat_driver(true, None);
        let (id, at) = (self.vehicles[0].id, self.vehicles[0].objective_position());
        self.mode_runtime.change_body(id, id, at);
        self.sit_down(0);
    }

    pub(crate) fn sit_down(&mut self, index: usize) {
        self.player_control = ControlMode::InVehicle(self.vehicles[index].id);
        self.vehicles[index].headlights_on = self.pedestrian.light_on;
        self.interaction_delay = 0.5;
        self.reset_boarding_controls();
        self.push_helper(format!("Entered {}", self.vehicles[index].spec.name));
    }

    /// News a player sent before hearing that they got the car still shows their old one, and
    /// news of the driver who lost it still shows them at the wheel.
    pub fn is_stale_state(&mut self, peer: u32, on_foot: bool) -> bool {
        let Some(&(until, walked)) = self.boarding_peers.get(&peer) else {
            return false;
        };
        let stale = on_foot == walked && self.sim_time < until;
        if !stale {
            self.boarding_peers.remove(&peer);
        }
        stale
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modes::GameMode;
    use crate::tests::load_test_session_mode;
    use crate::{FIXED_DT, PlayerCommand};
    use glam::{Quat, Vec3};

    const ANN: u32 = 501;
    const BEN: u32 = 502;

    /// A machine in an online match, with its own player and the other one.
    fn machine(me: u32, other: u32) -> Option<SimSession> {
        let mut sim = load_test_session_mode("m10", GameMode::KillFest, false)?;
        sim.set_local_peer_id(Some(me));
        sim.cheat_freeze_ai = true;
        for _ in 0..80 {
            sim.step(FIXED_DT, &PlayerCommand::default());
        }
        let at = sim.vehicles[0].position;
        sim.upsert_remote_vehicle(
            other,
            "Other".into(),
            0,
            "busstock.vdf".into(),
            at,
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
        );
        Some(sim)
    }

    fn walker(sim: &mut SimSession, peer: u32, position: Vec3, yaw: f32) {
        sim.remote_pedestrians.push(crate::RemotePedestrian {
            peer_id: peer,
            position,
            yaw,
            ..Default::default()
        });
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave278_a_walker_takes_another_players_car() {
        // Ben's machine: Ann stands at the door of Ben's car.
        let Some(mut ben) = machine(BEN, ANN) else {
            return;
        };
        let car = &mut ben.vehicles[0];
        car.velocity = Vec3::ZERO;
        let (id, stock) = (car.id, car.spec.vdf_file.clone());
        let door = car.position + car.rotation * car.spec.ped_door_local;
        let to_car = car.position - door;
        let yaw = to_car.x.atan2(to_car.z);
        let left_behind = ben.vehicles[0].position + Vec3::new(40., 0., 0.);
        ben.vehicles[1].position = left_behind;

        // Not from ten metres away, and not by somebody who is in a car.
        assert!(!ben.answer_car_request(ANN, id, None));
        walker(&mut ben, ANN, door - to_car.normalize() * 10., yaw);
        assert!(!ben.answer_car_request(ANN, id, None));
        ben.remote_pedestrians[0].position = door;
        let worn = CarLoad {
            damage: InternalDamage {
                brakes: 0.5,
                ..Default::default()
            },
            ..ben.car_load(ANN).unwrap()
        };
        assert!(ben.answer_car_request(ANN, id, Some(worn)));
        // Nothing moves before the room knows, and nobody else gets it meanwhile.
        assert_ne!(ben.player_control, ControlMode::OnFoot);
        assert!(!ben.answer_car_request(ANN, id, None));
        // Ben's guns are counted already, and a slow answer does not lose the car.
        let shots = ben.car_load(id).unwrap();
        let fire = PlayerCommand {
            fire_hardpoints: 0x3f,
            use_special_slot: Some(0),
            ..Default::default()
        };
        for _ in 0..4 * 80 {
            ben.step(FIXED_DT, &fire);
        }
        assert_eq!(ben.car_load(id).unwrap().guns, shots.guns);
        assert!(!ben.usable_on_foot(crate::FIRST_BOT_ID, &ben.vehicles[0]));
        assert!(!ben.answer_car_request(ANN, id, None));
        let left_behind = ben.vehicles.iter().find(|v| v.id == ANN).unwrap().position;
        ben.car_answered(ANN, id, true, None);
        assert_eq!(ben.vehicles[0].internal_damage.brakes, 0.5);

        assert_eq!(ben.player_control, ControlMode::OnFoot);
        assert_eq!(ben.vehicles[0].id, id);
        assert_eq!(ben.vehicles[0].position, left_behind);
        assert_eq!(ben.vehicles[0].spec.vdf_file, "busstock.vdf");
        let hers = ben.vehicles.iter().find(|v| v.id == ANN).unwrap();
        assert_eq!(hers.spec.vdf_file, stock);
        // Her last news from before the answer does not undo it; her first from the car counts.
        assert!(ben.is_stale_state(ANN, true));
        assert!(!ben.is_stale_state(ANN, false));
        assert!(!ben.is_stale_state(ANN, true));
        // To a third player Ben's last news from the wheel is old as well.
        ben.boarding_peers.insert(77, (ben.sim_time + 2., false));
        assert!(ben.is_stale_state(77, false));
        assert!(!ben.is_stale_state(77, true));
        // The car is gone, so a second request finds the bus 40 m off.
        assert!(!ben.answer_car_request(ANN, id, None));
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave346_the_room_shares_scratches_guns_and_stolen_bots() {
        let Some(mut ann) = machine(ANN, BEN) else {
            return;
        };
        // Ben's half of the damage counts, and the thing breaks here with the second half.
        let Some(mut mall) = load_test_session_mode("m03", GameMode::KillFest, false) else {
            return;
        };
        let prop = (mall.world.breakables.iter())
            .find(|p| !p.broken && !p.script_only())
            .unwrap();
        let (id, hp) = (prop.prop_id, prop.hp);
        let whole =
            |s: &SimSession| (s.world.breakables.iter()).any(|p| p.prop_id == id && !p.broken);
        mall.hear_prop_hurt(id, hp * 0.6);
        assert!(whole(&mall) && mall.world.prop_hurts.is_empty());
        mall.hear_prop_hurt(id, hp * 0.6);
        assert!(!whole(&mall) && !mall.broken_by_peer(id));

        // His turret turns where he says, not at Ann.
        let mut gun = ann.vehicle_weapons[0][0].clone();
        gun.turreted = true;
        (gun.yaw_rate, gun.pitch_rate) = (2., 2.);
        ann.vehicle_weapons[1].push(gun);
        // The first news puts it in place, later ones turn it.
        ann.set_remote_turrets(BEN, Some(vec![[0., 0.]]));
        ann.set_remote_turrets(BEN, Some(vec![[3., 0.5]]));
        for _ in 0..40 {
            ann.step(FIXED_DT, &PlayerCommand::default());
        }
        let [yaw, pitch] = ann.turret_angles(BEN)[0];
        assert!(
            (yaw - 1.).abs() < 0.05 && (pitch - 0.5).abs() < 0.01,
            "{yaw} {pitch}"
        );

        // The host leaves while bot 1000 drives a stolen bus.
        let at = ann.vehicles[0].position + Vec3::new(60., 1., 0.);
        let bot = crate::FIRST_BOT_ID;
        ann.upsert_remote_vehicle(
            bot,
            "Bot".into(),
            0,
            "busstock.vdf".into(),
            at,
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
        );
        let vfs = i82_vfs::LocalDirProvider::open(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82"),
        )
        .unwrap();
        ann.set_mp_ai_config(1, 1, true, &vfs);
        let bus = ann.vehicles.iter().find(|v| v.id == bot).unwrap();
        assert_eq!(bus.spec.vdf_file, "busstock.vdf");
        assert!(ann.is_host_bot(bot));
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave342_a_walker_tips_another_players_car() {
        // Ben lies on his roof, and Ann stands at his door.
        let Some(mut ben) = machine(BEN, ANN) else {
            return;
        };
        let car = &mut ben.vehicles[0];
        car.velocity = Vec3::ZERO;
        car.position.y += 1.;
        car.rotation *= Quat::from_rotation_z(std::f32::consts::PI);
        let (id, stock) = (car.id, car.spec.vdf_file.clone());
        let door = car.position + car.rotation * car.spec.ped_door_local;
        let to_car = car.position - door;
        walker(&mut ben, ANN, door, to_car.x.atan2(to_car.z));
        // The answer is no, because the car stays Ben's, but Ben is out and it rolls over.
        assert!(!ben.answer_car_request(ANN, id, None));
        assert_eq!(ben.player_control, ControlMode::OnFoot);
        assert_eq!(ben.vehicles[0].spec.vdf_file, stock);
        assert!(ben.vehicles[0].angular_velocity.length() > 2.);
        let heard = ben.step(FIXED_DT, &PlayerCommand::default());
        let pushed = |e: &SimEvent| matches!(e, SimEvent::VehiclePushed { .. });
        assert!(heard.iter().any(pushed));

        // Ann's machine asks Ben's instead of moving the car itself.
        let Some(mut ann) = machine(ANN, BEN) else {
            return;
        };
        ann.force_exit_to_pedestrian();
        let theirs = ann.vehicles[0].position + Vec3::new(30., 1., 0.);
        let car = &mut ann.vehicles[1];
        car.position = theirs;
        car.rotation = Quat::from_rotation_z(std::f32::consts::PI);
        car.occupied = true;
        let door = theirs + car.rotation * car.spec.ped_door_local;
        let to_car = theirs - door;
        ann.pedestrian.position = door;
        ann.pedestrian.yaw = to_car.x.atan2(to_car.z);
        ann.interaction_delay = 0.;
        let press = PlayerCommand {
            toggle_exit_enter: true,
            ..Default::default()
        };
        let asked = ann.step(FIXED_DT, &press);
        assert!((asked.iter()).any(|e| matches!(e, SimEvent::CarWanted { car_id: BEN })));
        assert!(!asked.iter().any(pushed));
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave278_the_walker_asks_waits_and_drives_off() {
        let Some(mut ann) = machine(ANN, BEN) else {
            return;
        };
        ann.force_exit_to_pedestrian();
        let theirs = ann.vehicles[0].position + Vec3::new(30., 0., 0.);
        ann.vehicles[1].position = theirs;
        ann.vehicles[1].occupied = true;
        let door = theirs + ann.vehicles[1].spec.ped_door_local;
        let to_car = theirs - door;
        ann.pedestrian.position = door;
        ann.pedestrian.yaw = to_car.x.atan2(to_car.z);
        let press = PlayerCommand {
            toggle_exit_enter: true,
            ..Default::default()
        };
        ann.interaction_delay = 0.;
        let asked = ann.step(FIXED_DT, &press);
        let wanted = |e: &SimEvent| matches!(e, SimEvent::CarWanted { car_id: BEN });
        assert!(asked.iter().any(wanted));
        assert_eq!(ann.player_control, ControlMode::OnFoot);
        // One question at a time.
        ann.interaction_delay = 0.;
        assert!(!ann.step(FIXED_DT, &press).iter().any(wanted));

        let me = ann.vehicles[0].id;
        ann.car_answered(me, BEN, false, None);
        assert_eq!(ann.player_control, ControlMode::OnFoot);
        // A bus has no guns, so it gets one from her car.
        let gun = ann.vehicle_weapons[0][0].clone();
        assert!(gun.ammo > 1);
        ann.vehicle_weapons[1].push(gun);
        let mut load = ann.car_load(BEN).unwrap();
        load.guns[0].0 = 1;
        ann.car_answered(me, BEN, true, Some(load));
        assert_eq!(ann.vehicle_weapons[0][0].ammo, 1);
        assert_eq!(ann.player_control, ControlMode::InVehicle(me));
        assert_eq!(ann.vehicles[0].spec.vdf_file, "busstock.vdf");
        assert!(ann.vehicles[0].occupied && !ann.vehicles[1].occupied);
        assert_eq!(ann.vehicles[1].id, BEN);
    }
}
