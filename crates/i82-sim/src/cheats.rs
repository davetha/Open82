use super::*;

// Commands arrive between steps. Keep the blast indices relative to the next
// event stream so the normal damage, score and respawn paths run exactly once.
#[derive(Default, Clone)]
pub(super) struct PendingCheats {
    pub events: Vec<SimEvent>,
    pub blasts: Vec<weapons::BlastSource>,
    pub foot: bool,
}

/// The 9 retail `i82sim.dll` (`0x100f400e..0x100f40dd`) cheat codes.
pub const RETAIL_CHEAT_CODES: &[&str] = &[
    "KISS", "LOVE", "CUDDLE", "HUGS", "CARESS", "IMLAME", "SYRUP", "MRFREEZE", "NUKEME",
];

/// Matches a rolling uppercase ASCII keystroke buffer against any retail cheat suffix (`0x100f41b0`).
pub fn match_cheat_code_suffix(buffer: &str) -> Option<&'static str> {
    RETAIL_CHEAT_CODES
        .iter()
        .copied()
        .find(|&code| buffer.ends_with(code))
}

impl SimSession {
    pub(crate) fn cheat_destroy(
        &mut self,
        id: u32,
        attacker: Option<u32>,
        allow_blast: bool,
    ) -> bool {
        let pending = &mut self.pending_cheats;
        if let Some(v) = self
            .vehicles
            .iter_mut()
            .find(|v| v.id == id && v.is_active())
        {
            v.destroy();
            v.armor = 0.;
            v.internal = 0.;
            pending.events.push(SimEvent::VehicleDestroyed {
                target_id: id,
                attacker_id: attacker,
                position: v.position,
                message: format!("{} destroyed!", v.driver_name),
                on_foot: false,
            });
            if allow_blast && !v.spec.is_bunker() {
                weapons::death_blast(
                    v.position,
                    attacker,
                    &mut self.vehicles,
                    &mut pending.events,
                    &mut pending.blasts,
                );
            }
            return true;
        }
        if let Some(rt) = &mut self.mission_runtime
            && let Some(name) = rt.bunker_name(id).map(str::to_owned)
        {
            let before = pending.events.len();
            rt.destroy_artillery(&name, &mut self.world, &mut pending.events);
            return pending.events.len() > before;
        }
        false
    }

    /// 0x100f400e skips the eight gameplay cheats online but keeps `NUKEME` registered
    /// so a stuck player can self-destruct and respawn without affecting remote actors.
    pub fn apply_cheat_code(&mut self, raw_code: &str) -> String {
        let code = raw_code.trim().to_ascii_uppercase();
        if self.local_peer_id.is_some() && code != "NUKEME" {
            return "Cheats are disabled in online multiplayer.".into();
        }
        let player = self.player_vehicle_index();
        let on_off = |on| if on { "ON" } else { "OFF" };
        let status = match code.as_str() {
            "KISS" => {
                if self
                    .target_lock
                    .targeted_vehicle_id
                    .is_some_and(|id| self.cheat_destroy(id, None, true))
                {
                    self.target_lock = TargetLockState::default();
                    "Target destroyed".into()
                } else {
                    "No current target".into()
                }
            }
            "LOVE" => {
                // 0x100f4c24 reselects *before* each KISS, with no delay.
                let mut count = 0;
                while let Some(id) = self.next_target(Some(false), true) {
                    if !self.cheat_destroy(id, None, true) {
                        break;
                    }
                    self.target_lock = TargetLockState {
                        targeted_vehicle_id: Some(id),
                        ..Default::default()
                    };
                    count += 1;
                }
                if count != 0 {
                    self.target_lock = TargetLockState::default();
                }
                format!("Destroyed {count} enemy targets")
            }
            "CUDDLE" => {
                self.cheat_god_mode = !self.cheat_god_mode;
                if let Some(i) = player {
                    self.vehicles[i].cheat_invincible = self.cheat_god_mode;
                }
                format!("Invincibility {}", on_off(self.cheat_god_mode))
            }
            "HUGS" => {
                let team = self.player_team();
                let mut protected = 0;
                for (i, v) in self.vehicles.iter_mut().enumerate() {
                    if Some(i) != player
                        && v.team == team
                        && (team != 0 || self.mission_runtime.is_some())
                    {
                        v.cheat_invincible = !v.cheat_invincible;
                        protected += usize::from(v.cheat_invincible);
                    }
                }
                if let Some(rt) = &mut self.mission_runtime {
                    protected += rt.protect_teammates(Some(team));
                }
                format!("Teammate invincibility toggled ({protected} protected)")
            }
            "CARESS" => {
                if let Some(i) = player {
                    for slot in self.vehicle_weapons[i]
                        .iter_mut()
                        .chain(&mut self.vehicle_specials[i])
                    {
                        slot.ammo = slot.max_ammo;
                        slot.recharge_accum = 0.;
                        // 0x101b24bc: only the uplink's refill clears its timer.
                        if slot.class == crate::WeaponClass::OrbitalUplink {
                            slot.cooldown = 0.;
                        }
                    }
                    "Weapons and specials refilled".into()
                } else {
                    "No vehicle inventory".into()
                }
            }
            "IMLAME" => {
                if self.finish_mission_now(true) {
                    return "CHEAT [IMLAME] Cheater!".into();
                }
                "No unfinished mission".into()
            }
            "SYRUP" => {
                self.cheat_syrup = !self.cheat_syrup;
                format!("Other vehicles stranded {}", on_off(self.cheat_syrup))
            }
            "MRFREEZE" => {
                self.cheat_freeze_ai = !self.cheat_freeze_ai;
                format!(
                    "Other vehicles and pedestrians frozen {}",
                    on_off(self.cheat_freeze_ai)
                )
            }
            "NUKEME" => {
                let allow_blast = self.local_peer_id.is_none();
                if let Some(i) = player {
                    let id = self.vehicles[i].id;
                    if self.cheat_destroy(id, Some(id), allow_blast) {
                        "Your vehicle destroyed".into()
                    } else {
                        "Vehicle already destroyed".into()
                    }
                } else {
                    if self.pedestrian.health > 0. {
                        self.pedestrian.health = 0.;
                        self.pending_cheats.foot = true;
                    }
                    "You were wasted on foot!".into()
                }
            }
            _ => return format!("Unknown cheat code: {code}"),
        };
        let message = format!("CHEAT [{code}] {status}");
        self.push_helper(message.clone());
        message
    }
}
