//! Taking a car that another machine drives (`0x1009cd6e`-`0x1009ce3b`, `0x10099e31`-`0x10099eb0`):
//! the walker asks, the car's owner repeats the door test and answers, and then every machine
//! lets the two cars change places while the ids stay with their drivers.

use crate::bots_on_foot::BotOnFoot;
use crate::pedestrian::{ControlMode, PedestrianState};
use crate::{SimEvent, SimSession};

/// How long a walker waits for an answer (0x10098be8).
const ANSWER_SECONDS: f32 = 4.0;
/// How long old news of the walker may still come in after the swap.
const STALE_SECONDS: f32 = 2.0;

impl SimSession {
    fn car_index(&self, id: u32) -> Option<usize> {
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

    /// Somebody else's walker wants the car `car`, which this machine drives. Gives it away and
    /// returns true, or leaves everything as it is.
    pub fn answer_car_request(&mut self, by: u32, car: u32) -> bool {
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
        if vi == 0 {
            if self.player_control != ControlMode::OnFoot && !self.exit_to_pedestrian(true) {
                return false;
            }
            self.interaction_delay = 0.5;
        }
        self.trade_cars(by, car);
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

    /// The owner has answered. Every machine in the room but the owner's calls this.
    pub fn car_answered(&mut self, by: u32, car: u32, granted: bool) {
        let mine = self.vehicles.first().is_some_and(|v| v.id == by);
        if mine {
            self.wanted_car = None;
        }
        if !granted || !self.trade_cars(by, car) {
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
        }
        if self.remote_vehicle_ids.contains(&by) {
            self.boarding_peers
                .insert(by, self.sim_time + STALE_SECONDS);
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

    /// News a player sent before hearing that they got the car still shows their old one.
    pub fn is_stale_state(&mut self, peer: u32, on_foot: bool) -> bool {
        let Some(&until) = self.boarding_peers.get(&peer) else {
            return false;
        };
        let stale = on_foot && self.sim_time < until;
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
        assert!(!ben.answer_car_request(ANN, id));
        walker(&mut ben, ANN, door - to_car.normalize() * 10., yaw);
        assert!(!ben.answer_car_request(ANN, id));
        ben.remote_pedestrians[0].position = door;
        assert!(ben.answer_car_request(ANN, id));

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
        // The car is gone, so a second request finds the bus 40 m off.
        assert!(!ben.answer_car_request(ANN, id));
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
        assert!(!ben.answer_car_request(ANN, id));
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
        ann.car_answered(me, BEN, false);
        assert_eq!(ann.player_control, ControlMode::OnFoot);
        ann.car_answered(me, BEN, true);
        assert_eq!(ann.player_control, ControlMode::InVehicle(me));
        assert_eq!(ann.vehicles[0].spec.vdf_file, "busstock.vdf");
        assert!(ann.vehicles[0].occupied && !ann.vehicles[1].occupied);
        assert_eq!(ann.vehicles[1].id, BEN);
    }
}
