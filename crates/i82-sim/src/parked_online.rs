//! Empty cars of the map in an online game (`0x10030a0f`-`0x10030bba`): the host puts them there
//! one at a time, picked at random, while there are fewer than three cars for each player.

use glam::{Quat, Vec3};

use crate::vehicle::VehicleState;
use crate::weapons::WeaponSlot;
use crate::{FIRST_BOT_ID, MpBotPose, SimSession, TargetLockState};

/// Parked cars of the host have these ids; its computer drivers come before them.
pub const FIRST_PARKED_ID: u32 = FIRST_BOT_ID + 100;
pub const MAX_PARKED: u32 = 6;
/// The host gives out no more while it moves more cars than this, its own included.
const HOST_CARS: usize = 5;

pub(crate) type MapCar = (VehicleState, Vec<WeaponSlot>, Vec<WeaponSlot>);

pub fn is_parked_id(id: u32) -> bool {
    (FIRST_PARKED_ID..FIRST_PARKED_ID + MAX_PARKED).contains(&id)
}

impl SimSession {
    /// Remembers the empty cars the map places, before anything happens to them.
    pub(crate) fn note_map_cars(&mut self) {
        if self.map_cars.is_some() {
            return;
        }
        let empty = self.vehicles.iter().enumerate().filter(|(_, v)| {
            self.mission_runtime.is_none() && !v.occupied && !v.is_player && !v.destroyed
        });
        let map_cars: Vec<MapCar> = empty
            .map(|(i, v)| {
                let (guns, specials) = (&self.vehicle_weapons, &self.vehicle_specials);
                let mut car = v.clone();
                car.map_car = Some(v.id);
                (car, guns[i].clone(), specials[i].clone())
            })
            .collect();
        for v in &mut self.vehicles {
            if map_cars.iter().any(|c| c.0.id == v.id) {
                v.map_car = Some(v.id);
            }
        }
        self.map_cars = Some(map_cars);
    }

    /// Host only: clears away the wrecks that are due, and parks the next car.
    pub(crate) fn step_parked_cars(&mut self) {
        if !self.mp_is_host || self.local_peer_id.is_none() || self.mode_runtime.match_over {
            return;
        }
        let cleared = |v: &&VehicleState| is_parked_id(v.id) && v.mission_hidden;
        if let Some(id) = self.vehicles.iter().find(cleared).map(|v| v.id) {
            self.remove_remote_vehicle(id);
        }
        // The host moves its parked cars and computer drivers itself, so the rest are players.
        let players = 1 + self.remote_vehicle_ids.len();
        let moved = self.vehicles.len().saturating_sub(players - 1);
        if self.vehicles.len() >= 3 * players || moved > HOST_CARS {
            return;
        }
        let taken = |id: u32| self.vehicles.iter().any(|v| v.id == id);
        let Some(id) = (FIRST_PARKED_ID..FIRST_PARKED_ID + MAX_PARKED).find(|&id| !taken(id))
        else {
            return;
        };
        let free: Vec<usize> = (self.map_cars.iter().flatten().enumerate())
            .filter(|(_, (car, ..))| {
                (self.vehicles.iter()).all(|v| {
                    v.map_car != car.map_car && v.position.distance_squared(car.position) > 25.
                })
            })
            .map(|(i, _)| i)
            .collect();
        if free.is_empty() {
            return;
        }
        let pick = free[crate::ai::crt_draw(&mut self.ai_gun_rng) as usize % free.len()];
        let Some((mut car, guns, specials)) =
            (self.map_cars.as_ref()).and_then(|cars| cars.get(pick).cloned())
        else {
            return;
        };
        car.id = id;
        self.vehicles.push(car);
        self.vehicle_weapons.push(guns);
        self.vehicle_specials.push(specials);
    }

    /// The parked cars for the guests, as the computer drivers are sent.
    pub fn mp_parked_poses(&self) -> Vec<MpBotPose<'_>> {
        if !self.mp_is_host {
            return Vec::new();
        }
        (self.vehicles.iter())
            .filter(|v| is_parked_id(v.id) && !v.mission_hidden)
            .map(|v| self.bot_pose(v))
            .collect()
    }

    /// Guest: shows one of the host's parked cars.
    pub fn upsert_parked_car(
        &mut self,
        id: u32,
        name: String,
        vehicle: String,
        pos: Vec3,
        rot: Quat,
        vel: Vec3,
        destroyed: bool,
    ) {
        if self.mp_is_host || !is_parked_id(id) {
            return;
        }
        self.upsert_remote_vehicle(id, name, 0, vehicle, pos, rot, vel, destroyed);
        if let Some(v) = self.vehicles.iter_mut().find(|v| v.id == id) {
            v.occupied = false;
            v.engine_running = false;
        }
    }

    /// Guest: drops those the host no longer has.
    pub fn keep_parked_cars(&mut self, ids: &[u32]) {
        if !self.mp_is_host {
            self.drop_parked_cars(|id| !ids.contains(&id));
        }
    }

    pub(crate) fn drop_parked_cars(&mut self, gone: impl Fn(u32) -> bool) {
        let ids: Vec<u32> = (self.vehicles.iter().map(|v| v.id))
            .filter(|&id| is_parked_id(id) && gone(id))
            .collect();
        for id in ids {
            self.remove_remote_vehicle(id);
            if self.target_lock.targeted_vehicle_id == Some(id) {
                self.target_lock = TargetLockState::default();
            }
        }
    }

    /// The host left and this machine takes over its parked cars where they stand.
    pub(crate) fn adopt_parked_cars(&mut self) {
        for i in 0..self.vehicles.len() {
            let id = self.vehicles[i].id;
            if !is_parked_id(id) || !self.remote_vehicle_ids.contains(&id) {
                continue;
            }
            self.remote_vehicle_ids.retain(|&remote| remote != id);
            self.remote_generations.remove(&id);
            self.stand_ins.remove(&id);
            self.remote_pose_targets.remove(&id);
            let marks: Vec<_> = self.vehicles.iter().filter_map(|v| v.map_car).collect();
            let at = self.vehicles[i].position;
            let same = (self.map_cars.iter().flatten())
                .filter(|(car, ..)| {
                    car.spec.vdf_file == self.vehicles[i].spec.vdf_file
                        && car.map_car.is_some_and(|m| !marks.contains(&m))
                })
                .min_by(|a, b| {
                    let far = |c: &MapCar| c.0.position.distance_squared(at);
                    far(a).total_cmp(&far(b))
                })
                .cloned();
            if let Some((car, guns, specials)) = same {
                let v = &mut self.vehicles[i];
                v.map_car = car.map_car;
                v.spec = car.spec;
                self.vehicle_weapons[i] = guns;
                self.vehicle_specials[i] = specials;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modes::GameMode;
    use crate::tests::load_test_session_mode;
    use crate::{FIXED_DT, PlayerCommand};

    fn online(me: u32, host: bool) -> SimSession {
        let mut sim = load_test_session_mode("m02", GameMode::KillFest, false).unwrap();
        sim.set_local_peer_id(Some(me));
        sim.mp_is_host = host;
        sim
    }

    fn parked(sim: &SimSession) -> Vec<u32> {
        let ids = sim.vehicles.iter().map(|v| v.id);
        ids.filter(|&id| is_parked_id(id)).collect()
    }

    fn run(sim: &mut SimSession, ticks: usize) {
        for _ in 0..ticks {
            sim.step(FIXED_DT, &PlayerCommand::default());
        }
    }

    fn join(sim: &mut SimSession, id: u32) {
        let at = sim.vehicles[0].position + Vec3::new(300., 0., 300.);
        sim.upsert_remote_vehicle(
            id,
            "Ann".into(),
            0,
            "litstock.vdf".into(),
            at,
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
        );
    }

    fn show(guest: &mut SimSession, host: &SimSession) {
        let poses = host.mp_parked_poses();
        for p in &poses {
            guest.upsert_parked_car(
                p.peer_id,
                p.name.into(),
                p.vehicle.into(),
                p.pos.into(),
                Quat::from_array(p.rot),
                p.vel.into(),
                p.destroyed,
            );
        }
        let ids: Vec<u32> = poses.iter().map(|p| p.peer_id).collect();
        guest.keep_parked_cars(&ids);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave334_the_host_parks_up_to_three_cars_for_each_player() {
        let mut host = online(101, true);
        run(&mut host, 10);
        assert_eq!(parked(&host).len(), 2);
        join(&mut host, 102);
        run(&mut host, 10);
        assert_eq!(parked(&host).len(), 4);
        for id in 103..108 {
            join(&mut host, id);
        }
        run(&mut host, 20);
        // Its own car and five others, however many play.
        assert_eq!(parked(&host).len(), 5);
        let scores = &host.mode_runtime.scores;
        assert!(scores.iter().all(|r| !is_parked_id(r.vehicle_id)));
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave334_a_guest_sees_shoots_and_inherits_them() {
        let (mut host, mut guest) = (online(101, true), online(102, false));
        join(&mut host, 102);
        join(&mut guest, 101);
        run(&mut host, 10);
        run(&mut guest, 10);
        assert!(parked(&guest).is_empty());
        show(&mut guest, &host);
        assert_eq!(parked(&guest), parked(&host));
        let id = parked(&host)[0];
        let car = guest.vehicles.iter().find(|v| v.id == id).unwrap();
        assert!(!car.occupied && guest.remote_vehicle_ids.contains(&id));
        let rows = &guest.mode_runtime.scores;
        assert!(rows.iter().all(|r| !is_parked_id(r.vehicle_id)));

        // The guest's shots arrive at the host. The wreck counts for nobody.
        host.apply_remote_bot_damage(id, 102, 1e6, None, false);
        let wreck = host.vehicles.iter().find(|v| v.id == id).unwrap();
        assert!(wreck.destroyed);
        let ann = host
            .mode_runtime
            .scores
            .iter()
            .find(|r| r.vehicle_id == 102);
        assert_eq!(ann.map(|r| (r.kills, r.score)), Some((0, 0)));
        // It goes after half a minute, and another car stands somewhere.
        run(&mut host, 32 * 80);
        assert_eq!(parked(&host).len(), 4);
        assert!(host.vehicles.iter().all(|v| !v.destroyed));
        show(&mut guest, &host);
        assert_eq!(parked(&guest).len(), 4);

        // The host goes: the guest keeps them, as its own.
        guest.adopt_parked_cars();
        guest.mp_is_host = true;
        guest.remove_remote_vehicle(101);
        run(&mut guest, 10);
        assert_eq!(parked(&guest).len(), 4);
        assert!(guest.remote_vehicle_ids.is_empty());
        let armed = |s: &SimSession| {
            let i = s.vehicles.iter().position(|v| v.id == id).unwrap();
            s.vehicles[i].map_car
        };
        assert!(armed(&guest).is_some());
        guest.set_local_peer_id(None);
        assert!(parked(&guest).is_empty());
    }
}
