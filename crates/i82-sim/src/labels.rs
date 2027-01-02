//! Actor eligibility before the host applies camera and projection tests.
//! Settings +0x198 includes offline Melee. Trip also has a fallback game
//! mode in Open82, so the mode number alone cannot enable these labels.
use crate::{ControlMode, GameMode, PedAnimState, SimSession, WeaponSlot, messages};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorldLabel<'a> {
    pub text: &'a str,
    pub team: i32,
    /// Index in the normal ACTR color table at 0x1026d798.
    pub palette_index: i32,
    /// Use the camera near depth even if the actor is farther away.
    pub at_near_plane: bool,
    /// The active immunity override selected simtext 63 for this actor.
    pub cheater_flag: bool,
}

impl SimSession {
    // ACTR +0xa0 (0x10080e56). In a free-for-all the local actor uses Blue and every
    // other driver Red; ours have no team there, so 0 is not the neutral Green.
    fn label_palette(&self, team: i32, local: bool) -> i32 {
        if self.mode_runtime.team_count > 1 || self.mode_runtime.mode == GameMode::CaptureTheTrout {
            team
        } else if local {
            1
        } else {
            2
        }
    }

    fn label_text(&self, id: u32, fallback: &'static str) -> &str {
        self.simtext
            .as_ref()
            .map_or(fallback, |table| messages::entry(table, id))
    }

    /// A label stands 2 m in front of its actor (0x100c0bcb), so hills and walls hide it.
    pub fn label_hidden(&self, eye: glam::Vec3, actor: glam::Vec3) -> bool {
        let to = actor - eye;
        let depth = (to.length() - 2.).max(0.);
        self.world
            .weapon_contact(eye, eye + to.normalize_or_zero() * depth, u32::MAX)
            .is_some()
    }

    /// VHCL 0x100c08d0. The local actor and an immune actor bypass
    /// acquisition. A selected driver only changes draw depth.
    pub fn world_label_for_vehicle(&self, vehicle_id: u32) -> Option<WorldLabel<'_>> {
        let car = self.vehicles.iter().find(|v| v.id == vehicle_id)?;
        if self.mission_runtime.is_some() || car.destroyed || car.mission_hidden {
            return None;
        }
        let local = self.player_control == ControlMode::InVehicle(vehicle_id);
        // 0x100c0913: +1a4 == 1, pending bit clear, result not latched.
        // Use the live CUDDLE/HUGS state, including toggles and transfers.
        let cheater_flag = car.invincible() && car.regen.is_none() && !self.mode_runtime.match_over;
        let text = if cheater_flag {
            self.label_text(63, "Loser")
        } else {
            // +160 normally returns null without a driver. The override
            // above is applied before testing that pointer.
            if !car.occupied {
                return None;
            }
            // A pending regeneration suppresses the override, but a
            // powered car can still be drawn until stage 3 hides it.
            if !local
                && (!car.engine_powered()
                    || !WeaponSlot::in_tracking_range(self.player_position(), car.position))
            {
                return None;
            }
            &car.driver_name
        };
        (!text.is_empty()).then_some(WorldLabel {
            text,
            team: car.team,
            palette_index: self.label_palette(car.team, local),
            at_near_plane: local
                || (car.occupied && self.target_lock.targeted_vehicle_id == Some(vehicle_id)),
            cheater_flag,
        })
    }

    /// PEDO 0x10096330. Pass the simulation driver ID, including the
    /// original player slot for the local pedestrian after dismounting.
    pub fn world_label_for_pedestrian(&self, driver_id: u32) -> Option<WorldLabel<'_>> {
        if self.mission_runtime.is_some() {
            return None;
        }
        let player = self.vehicles.first()?;
        let local = driver_id == player.id;
        let cheater_flag = local && self.user_invincible() && !self.mode_runtime.match_over;
        let (text, team) = if local {
            if self.player_control != ControlMode::OnFoot || self.pedestrian.health <= 0. {
                return None;
            }
            let name = if cheater_flag {
                self.label_text(63, "Loser")
            } else {
                &player.driver_name
            };
            (name, self.player_team())
        } else {
            // Remote poses carry the PEDO animation, but no immunity bit.
            let ped = self
                .remote_pedestrians
                .iter()
                .find(|p| p.peer_id == driver_id)?;
            if self.mode_runtime.mode != GameMode::HotPotato
                || ped.anim == PedAnimState::Collapse as u8
                || !WeaponSlot::in_tracking_range(self.player_position(), ped.position)
            {
                return None;
            }
            (ped.name.as_str(), ped.team)
        };
        (!text.is_empty()).then_some(WorldLabel {
            text,
            team,
            palette_index: self.label_palette(team, local),
            at_near_plane: local,
            cheater_flag,
        })
    }

    /// CTFB 0x10075f30. A dropped or carried trout leaves the label at home.
    pub fn world_label_for_base(&self, team: i32) -> Option<WorldLabel<'_>> {
        if self.mission_runtime.is_some() || self.mode_runtime.mode != GameMode::CaptureTheTrout {
            return None;
        }
        let base = self.mode_runtime.trouts.iter().find(|t| t.team == team)?;
        if !WeaponSlot::in_tracking_range(self.player_position(), base.home_pos) {
            return None;
        }
        let fallback = match team {
            1 => "Blue Base",
            2 => "Red Base",
            3 => "Gold Base",
            4 => "Grey Base",
            _ => return None,
        };
        let text = self.label_text(63 + team as u32, fallback);
        (!text.is_empty()).then_some(WorldLabel {
            text,
            team,
            palette_index: team,
            at_near_plane: false,
            cheater_flag: false,
        })
    }
}
