use std::collections::BTreeMap;

use glam::Vec3;
use i82_formats::ascii::{ObjectPlacement, SimTextTable};
use serde::{Deserialize, Serialize};

const HOT_POTATO_MIN_SPIN_RAD_S: f32 = std::f32::consts::TAU / 5.0;
const HOT_POTATO_MAX_SPIN_RAD_S: f32 = std::f32::consts::TAU * 2.0;

use crate::vehicle::{VehicleInput, VehicleState};
use crate::weapons::SimEvent;
use crate::world::SimWorld;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum GameMode {
    #[default]
    CaptureTheTrout,
    HotPotato,
    KillFest,
    Scored,
    Race,
}

impl GameMode {
    pub fn from_str_lossy(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "ctt" | "ctf" | "trout" | "capturethetrout" | "capture_the_trout" => {
                Self::CaptureTheTrout
            }
            "potato" | "hotpotato" | "hot_potato" => Self::HotPotato,
            "killfest" | "kill_fest" | "dm" | "deathmatch" => Self::KillFest,
            "scored" | "cash" | "salvage" => Self::Scored,
            "race" => Self::Race,
            _ => Self::CaptureTheTrout,
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::CaptureTheTrout => "ctt",
            Self::HotPotato => "potato",
            Self::KillFest => "killfest",
            Self::Scored => "scored",
            Self::Race => "race",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::CaptureTheTrout => "Capture the Trout",
            Self::HotPotato => "Hot Potato",
            Self::KillFest => "Kill Fest",
            Self::Scored => "Scored",
            Self::Race => "Race",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::CaptureTheTrout => Self::HotPotato,
            Self::HotPotato => Self::KillFest,
            Self::KillFest => Self::Scored,
            Self::Scored => Self::Race,
            Self::Race => Self::CaptureTheTrout,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TroutState {
    pub team: i32,
    pub home_pos: Vec3,
    pub position: Vec3,
    pub carrier_vehicle_id: Option<u32>,
    pub at_home: bool,
    pub dropped_timer: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HotPotatoState {
    pub position: Vec3,
    pub carrier_vehicle_id: Option<u32>,
    pub timer: f32,
    pub max_timer: f32,
    pub spin_angle: f32,
    pub spin_rate: f32,
    pub handoff_cooldown: f32,
    pub last_giver_id: Option<u32>,
    pub no_giveback_timer: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RaceState {
    pub checkpoints: Vec<Vec3>,
    pub total_laps: u32,
    #[serde(default)]
    pub completed_lap_secs: std::collections::BTreeMap<u32, f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoreRow {
    pub vehicle_id: u32,
    pub player_name: String,
    pub vehicle_name: String,
    pub team: i32,
    pub score: i32,
    pub kills: u32,
    pub deaths: u32,
    pub catches: u32,
    pub saves: u32,
    pub cash: i32,
    pub wins: u32,
    pub losses: u32,
    pub carries: u32,
    pub laps: u32,
    pub next_checkpoint: usize,
    pub last_lap_secs: f32,
    pub lap_start_time: f32,
    #[serde(default)]
    pub time_in_game: f32,
    pub ping_ms: u32,
}

impl ScoreRow {
    /// Import the first word of a retail Scored record. The x87 helper
    /// truncates to i64 and returns its low word (0x10043e4d).
    pub fn set_retail_cash(&mut self, cash: f32) {
        self.cash = if cash.abs() < i64::MAX as f32 {
            cash as i64 as i32
        } else {
            // FISTP integer indefinite also has a zero low word.
            0
        };
        self.score = self.cash;
    }

    fn points(&self, mode: GameMode) -> i32 {
        match mode {
            GameMode::KillFest | GameMode::Race => self.score,
            GameMode::Scored => self.cash,
            GameMode::HotPotato => self.wins.wrapping_sub(self.losses) as i32,
            GameMode::CaptureTheTrout => self.catches as i32,
        }
    }

    fn has_result(&self) -> bool {
        self.score != 0
            || self.kills != 0
            || self.deaths != 0
            || self.catches != 0
            || self.saves != 0
            || self.cash != 0
            || self.wins != 0
            || self.losses != 0
            || self.carries != 0
            || self.laps != 0
            || self.next_checkpoint != 0
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModeRuntime {
    pub mode: GameMode,
    pub trouts: Vec<TroutState>,
    pub potato: Option<HotPotatoState>,
    pub race: Option<RaceState>,
    pub team_scores: [i32; 5],
    pub scores: Vec<ScoreRow>,
    /// Negative balances that the unsigned kill/save fields cannot
    /// represent in Scored and CTT. Kill Fest uses score for net kills.
    #[serde(default)]
    pub penalties: std::collections::BTreeMap<u32, [u32; 2]>,
    pub match_time: f32,
    pub time_limit_sec: f32,
    #[serde(default)]
    pub condition_limit: u32,
    /// M1: 0 = FFA Kill Fest; 2..=4 = Team Kill Fest (teams 1..=team_count sum kills & win as a team).
    #[serde(default)]
    pub team_count: u8,
    pub match_over: bool,
    /// Deadline for a locally selected result. A network snapshot alone
    /// does not specify when the host latched its result.
    #[serde(default)]
    pub match_exit_deadline: Option<f64>,
    pub status_banner: String,
}

// Object rewards belong to a loaded arena, not to a network score row.
// The local record stays attached to USER even after changing vehicles.
#[derive(Clone, Default)]
pub(crate) struct SoloCash {
    chassis: BTreeMap<u32, (i32, f32)>,
    drivers: BTreeMap<String, f32>,
    user_team: i32,
    balance: f32,
}

impl SoloCash {
    pub(crate) fn new(user: Option<&ObjectPlacement>) -> Self {
        Self {
            user_team: user.map_or(0, |o| o.team),
            ..Self::default()
        }
    }

    pub(crate) fn place(&mut self, id: u32, obj: &ObjectPlacement) {
        let field = |key: &str| {
            obj.extra_fields
                .iter()
                .rev()
                .find(|(k, _)| k.eq_ignore_ascii_case(key))
                .and_then(|(_, v)| v.trim().parse::<f32>().ok())
                .filter(|v| v.is_finite() && *v != -1.)
        };
        // 0x100bd1a5 is the vehicle default. 0x100dadbe..0x100dae03
        // only overrides it (or the driver's zero) for non-sentinel values.
        self.chassis
            .insert(id, (obj.team, field("Cash").unwrap_or(100.)));
        if let Some(cash) = field("Driver_Cash")
            && obj.driver.is_some()
        {
            self.drivers.insert(
                obj.driver_id.clone().unwrap_or_else(|| format!("@{id}")),
                cash,
            );
        }
    }

    pub(crate) fn reset_score(&mut self) {
        self.balance = 0.;
    }

    pub(crate) fn forget(&mut self, id: u32) {
        self.chassis.remove(&id);
        self.drivers.remove(&format!("@{id}"));
    }

    fn team(&self, car: &VehicleState) -> i32 {
        if car.team != 0 {
            car.team
        } else if car.is_player {
            self.user_team
        } else {
            self.chassis.get(&car.id).map_or(0, |&(team, _)| team)
        }
    }
}

impl crate::SimSession {
    pub(crate) fn score_solo_cash(&mut self, victim: u32, attacker: u32, teams: &KillTeams) {
        if self.mode_runtime.mode != GameMode::Scored
            || self.local_peer_id.is_some()
            || !self.remote_vehicle_ids.is_empty()
            || teams.on_foot
        {
            return;
        }
        let Some(car) = self.vehicles.iter().find(|v| v.id == victim) else {
            return;
        };
        // 0x10042208..0x10042226 requires both actors before the
        // one-shot balance reads. An unresolved owner cannot spend them.
        let Some(killer) = self.vehicles.iter().find(|v| v.id == attacker) else {
            return;
        };
        let cash = &mut self.solo_cash;
        let victim_team = teams.victim.unwrap_or_else(|| cash.team(car));
        // 0x10042099..0x100420c8 and 0x1007eeef. Consume both values
        // before testing the beneficiary, even if nobody will be paid.
        let (_, value) = cash.chassis.entry(victim).or_insert((car.team, 100.));
        let mut delta = std::mem::take(value);
        if car.occupied && !car.is_player && !cash.drivers.is_empty() {
            let driver = car
                .mission_driver
                .clone()
                .unwrap_or_else(|| format!("@{victim}"));
            delta += cash.drivers.remove(&driver).unwrap_or_default();
        }
        let user = self.vehicles.iter().find(|v| v.is_player);
        let user_team = user.map_or(cash.user_team, |v| cash.team(v));
        let user_kill = killer.is_player || (user.is_none() && attacker == 1);
        let killer_team = teams.firing.unwrap_or_else(|| {
            if user_kill {
                user_team
            } else if killer.occupied {
                cash.team(killer)
            } else {
                killer.team
            }
        });
        // 0x10042138..0x10042180 selects the single local record. An
        // allied kill pays USER, never the allied vehicle's score row.
        if !user_kill && killer_team != user_team {
            return;
        }
        if victim_team == killer_team {
            delta = 0.;
        } else if victim_team == 0 {
            delta = -delta;
        }
        if let Some(row) = self
            .mode_runtime
            .scores
            .iter_mut()
            .find(|r| r.vehicle_id == 1)
        {
            if cash.balance as i64 as i32 != row.cash {
                cash.balance = row.cash as f32;
            }
            cash.balance = (cash.balance + delta).max(-10_000.);
            row.set_retail_cash(cash.balance);
        }
    }
}

#[derive(Default)]
pub(crate) struct KillTeams {
    pub on_foot: bool,
    pub firing: Option<i32>,
    pub victim: Option<i32>,
    pub mission: bool,
}

// Mode 5 (0x1004163d..67, 0x10043e61..7f). Accumulate completed
// lap times in f32, then truncate hundredths after the wider multiply.
fn race_score(laps: u32, seconds: f32) -> i32 {
    let base = laps.wrapping_add(1) << 22;
    (base as i32).wrapping_sub((f64::from(seconds) * 100.) as i64 as i32)
}

impl ModeRuntime {
    // The first result latches immediately. Retail dispatch at 0x100d9829
    // waits until strictly after the separate 20-second deadline.
    pub fn match_exit_due(&self) -> bool {
        self.match_over
            && self
                .match_exit_deadline
                .is_some_and(|t| f64::from(self.match_time) > t)
    }

    fn time_expired(&self) -> bool {
        self.time_limit_sec > 0. && self.match_time > self.time_limit_sec
    }

    // 0x10042031 jump table, then signed clamp at 0x10044268.
    fn score_limit(&self) -> i32 {
        let raw = self.condition_limit as i32;
        match self.mode {
            GameMode::Scored => raw.wrapping_mul(800),
            GameMode::Race if raw == 0 => self.race.as_ref().map_or(0, |r| r.total_laps as i32),
            _ => raw,
        }
        .max(0)
    }

    pub fn new(mode: GameMode, world: &SimWorld, vehicles: &[VehicleState]) -> Self {
        let mut trouts = Vec::new();
        if mode == GameMode::CaptureTheTrout {
            for tz in &world.trout_zones {
                trouts.push(TroutState {
                    team: tz.team,
                    home_pos: tz.position,
                    position: tz.position + Vec3::Y * 2.6,
                    carrier_vehicle_id: None,
                    at_home: true,
                    dropped_timer: 0.0,
                });
            }
        }

        let potato = if mode == GameMode::HotPotato {
            let start_pos = world
                .trout_zones
                .first()
                .map(|t| t.position)
                .or_else(|| world.spawn_points.first().map(|s| s.position))
                .unwrap_or(Vec3::new(2048.0, 10.0, 2048.0));
            let carrier = vehicles
                .iter()
                .find(|v| !v.destroyed && v.occupied)
                .or_else(|| vehicles.first())
                .map(|v| v.id);
            Some(HotPotatoState {
                position: start_pos + Vec3::Y * 2.4,
                carrier_vehicle_id: carrier,
                // Exact DLL 0x10087ce1: retail default Hot Potato timer is 60.0s
                timer: 60.0,
                max_timer: 60.0,
                spin_angle: 0.0,
                spin_rate: std::f32::consts::TAU / 5.0,
                handoff_cooldown: 0.0,
                last_giver_id: None,
                no_giveback_timer: 0.0,
            })
        } else {
            None
        };

        let race = if mode == GameMode::Race {
            let mut cps = if world.race_checkpoints.len() >= 2 {
                // R1: use authentic .msa CheckPoint1..N path gates (e.g. a01.msa / a02.msa) when present
                world.race_checkpoints.clone()
            } else {
                let raw_cps: Vec<Vec3> = world
                    .spawn_points
                    .iter()
                    .step_by((world.spawn_points.len() / 6).max(1))
                    .take(6)
                    .map(|s| s.position)
                    .collect();
                if raw_cps.len() >= 3 {
                    // Order improvised checkpoints into a smooth perimeter circuit by angle around centroid
                    let centroid = raw_cps.iter().copied().sum::<Vec3>() / raw_cps.len() as f32;
                    let mut ordered = raw_cps;
                    ordered.sort_by(|a, b| {
                        let ang_a = (a.z - centroid.z).atan2(a.x - centroid.x);
                        let ang_b = (b.z - centroid.z).atan2(b.x - centroid.x);
                        ang_a.total_cmp(&ang_b)
                    });
                    ordered
                } else {
                    raw_cps
                }
            };
            if cps.len() < 3 {
                let c = vehicles
                    .first()
                    .map(|v| v.position)
                    .unwrap_or(Vec3::new(2048.0, 0.0, 2048.0));
                cps = vec![
                    c + Vec3::new(0.0, 0.0, 90.0),
                    c + Vec3::new(90.0, 0.0, 0.0),
                    c + Vec3::new(0.0, 0.0, -90.0),
                    c + Vec3::new(-90.0, 0.0, 0.0),
                ];
            }
            Some(RaceState {
                checkpoints: cps,
                total_laps: 0,
                completed_lap_secs: Default::default(),
            })
        } else {
            None
        };

        let scores = vehicles
            .iter()
            .filter(|v| !v.ambient || v.occupied || v.is_player)
            .map(|v| ScoreRow {
                vehicle_id: v.id,
                player_name: v.driver_name.clone(),
                vehicle_name: v.spec.name.clone(),
                team: v.team,
                score: 0,
                kills: 0,
                deaths: 0,
                catches: 0,
                saves: 0,
                cash: 0,
                wins: 0,
                losses: 0,
                carries: if potato
                    .as_ref()
                    .is_some_and(|p| p.carrier_vehicle_id == Some(v.id))
                {
                    1
                } else {
                    0
                },
                laps: 0,
                next_checkpoint: 0,
                last_lap_secs: 0.0,
                lap_start_time: 0.0,
                time_in_game: 0.0,
                ping_ms: if v.is_player { 0 } else { 18 },
            })
            .collect();

        let status_banner = format!("{} - Fight!", mode.label());
        Self {
            mode,
            trouts,
            potato,
            race,
            team_scores: [0; 5],
            scores,
            penalties: Default::default(),
            match_time: 0.0,
            time_limit_sec: 0.0,
            condition_limit: 0,
            team_count: 0,
            match_over: false,
            match_exit_deadline: None,
            status_banner,
        }
    }

    fn team_name(team: i32) -> &'static str {
        match team {
            1 => "Blue team",
            2 => "Red team",
            3 => "Gold team",
            4 => "Grey team",
            _ => "Neutral",
        }
    }

    pub(crate) fn sync_ambient_rows(&mut self, vehicles: &[VehicleState]) {
        for v in vehicles.iter().filter(|v| v.ambient) {
            if v.occupied || v.is_player {
                self.ensure_score_row(v);
            } else if self.penalties.get(&v.id).is_none_or(|p| *p == [0; 2]) {
                self.scores
                    .retain(|r| r.vehicle_id != v.id || r.has_result());
            }
        }
    }

    pub fn ensure_score_row(&mut self, v: &VehicleState) {
        if !v.ambient || v.occupied || v.is_player {
            self.insert_score_row(v);
        }
    }

    pub(crate) fn insert_score_row(&mut self, v: &VehicleState) {
        if !self.scores.iter().any(|r| r.vehicle_id == v.id) {
            self.penalties.remove(&v.id);
            self.scores.push(ScoreRow {
                vehicle_id: v.id,
                player_name: v.driver_name.clone(),
                vehicle_name: v.spec.name.clone(),
                team: v.team,
                score: 0,
                kills: 0,
                deaths: 0,
                catches: 0,
                saves: 0,
                cash: 0,
                wins: 0,
                losses: 0,
                carries: 0,
                laps: 0,
                next_checkpoint: 0,
                last_lap_secs: 0.0,
                lap_start_time: self.match_time,
                time_in_game: 0.0,
                ping_ms: if v.is_player { 0 } else { 22 },
            });
        }
    }

    /// Signed retail kill/save counters without changing the wire
    /// representation of the unsigned fields on ScoreRow.
    pub fn net_kills_and_saves(&self, row: &ScoreRow) -> (i32, i32) {
        let [kills, saves] = self
            .penalties
            .get(&row.vehicle_id)
            .copied()
            .unwrap_or_default();
        let net = if self.mode == GameMode::KillFest {
            row.score
        } else {
            row.kills.wrapping_sub(kills) as i32
        };
        (net, row.saves.wrapping_sub(saves) as i32)
    }

    pub fn record_kill(
        &mut self,
        victim_id: u32,
        attacker_id: Option<u32>,
        vehicles: &[VehicleState],
        simtext: Option<&SimTextTable>,
        events: &mut Vec<SimEvent>,
    ) {
        self.record_kill_for_team(
            victim_id,
            attacker_id,
            KillTeams::default(),
            vehicles,
            simtext,
            events,
        );
    }

    pub(crate) fn record_kill_for_team(
        &mut self,
        victim_id: u32,
        attacker_id: Option<u32>,
        teams: KillTeams,
        vehicles: &[VehicleState],
        simtext: Option<&SimTextTable>,
        events: &mut Vec<SimEvent>,
    ) {
        // A projectile can outlive the driver's stay in an ambient car.
        if let Some(v) = vehicles
            .iter()
            .find(|v| Some(v.id) == attacker_id && v.ambient)
        {
            self.insert_score_row(v);
        }
        let victim_name = vehicles
            .iter()
            .find(|v| v.id == victim_id)
            .map(|v| v.driver_name.clone())
            .unwrap_or_else(|| "Driver".to_string());
        let attacker_name = attacker_id.and_then(|aid| {
            vehicles
                .iter()
                .find(|v| v.id == aid)
                .map(|v| v.driver_name.clone())
        });

        let victim_team = teams.victim.unwrap_or_else(|| {
            vehicles
                .iter()
                .find(|v| v.id == victim_id)
                .map(|v| v.team)
                .unwrap_or(0)
        });
        let attacker_team = attacker_id.and_then(|aid| {
            teams
                .firing
                .or_else(|| vehicles.iter().find(|v| v.id == aid).map(|v| v.team))
        });
        let team_play = self.mode == GameMode::CaptureTheTrout || self.team_count >= 2;
        let is_friendly_kill = attacker_team
            .is_some_and(|at| at == victim_team && (team_play || teams.mission && at != 0));
        let trout = self
            .trouts
            .iter()
            .find(|t| t.carrier_vehicle_id == Some(victim_id))
            .map(|t| t.team);
        let suicide = attacker_id.is_none() || attacker_id == Some(victim_id);
        let victim = self.scores.iter_mut().find(|r| r.vehicle_id == victim_id);
        let tracked = victim.is_some();
        if let Some(row) = victim {
            row.deaths = row.deaths.wrapping_add(1);
            // Ordinary suicide / environment loss, independent of the
            // detonation loop in step_hot_potato (0x100424ae..0x10042550).
            if self.mode == GameMode::HotPotato && suicide {
                row.losses = row.losses.wrapping_add(1);
                row.score = row.points(self.mode);
            }
        }

        // 0x1004232d..0x1004249e. A missing victim record (e.g. a
        // parked prop) cannot supply a kill. A distinct unknown attacker
        // is not the null attacker used for environmental deaths.
        let credited = attacker_id.unwrap_or(victim_id);
        if tracked && let Some(row) = self.scores.iter_mut().find(|r| r.vehicle_id == credited) {
            let penalty = suicide || is_friendly_kill;
            match self.mode {
                GameMode::KillFest => {
                    let delta = if penalty { -1 } else { 1 };
                    if !penalty {
                        row.kills = row.kills.wrapping_add(1);
                    }
                    row.score = row.score.wrapping_add(delta);
                    let team = if suicide {
                        Some(victim_team)
                    } else {
                        attacker_team
                    };
                    if team_play && let Some(t @ 1..=4) = team {
                        self.team_scores[t as usize] =
                            self.team_scores[t as usize].wrapping_add(delta);
                    }
                }
                GameMode::Scored | GameMode::CaptureTheTrout => {
                    // 0x100426bd..0x100428ca. A friendly carrier costs
                    // a save. Only recovering our own trout earns one.
                    let save = trout.is_some() && (penalty || trout == attacker_team);
                    let counter = if save { &mut row.saves } else { &mut row.kills };
                    let debt = &mut self.penalties.entry(credited).or_default()[usize::from(save)];
                    let net = counter.wrapping_sub(*debt) as i32;
                    let next = net.wrapping_add(if penalty { -1 } else { 1 });
                    *counter = next.max(0) as u32;
                    *debt = next.min(0).unsigned_abs();
                    // 0x10042092 skips the cash writer in multiplayer.
                    row.score = row.points(self.mode);
                }
                GameMode::HotPotato | GameMode::Race => {}
            }
        }

        if let Some(aname) = attacker_name.filter(|_| !suicide) {
            let verb = simtext
                .and_then(|s| s.entries.get(&24))
                .map(|s| s.as_str())
                .unwrap_or("roasted");
            let msg = if is_friendly_kill {
                format!("BAD FORM! {aname} destroyed teammate {victim_name}!")
            } else {
                format!("{aname} {verb} {victim_name} in a burning wreck!")
            };
            events.push(SimEvent::FeedMessage(msg));
        }

        for trout in &mut self.trouts {
            if trout.carrier_vehicle_id == Some(victim_id) {
                trout.carrier_vehicle_id = None;
                // Exact DLL 0x10030c78: loose trout returns home within 5.0s
                trout.dropped_timer = 5.0;
                if let Some(v) = vehicles.iter().find(|v| v.id == victim_id) {
                    trout.position = v.position + Vec3::Y * 1.4;
                }
                events.push(SimEvent::FeedMessage(format!(
                    "{victim_name} dropped {}'s trout!",
                    Self::team_name(trout.team)
                )));
            }
        }
    }

    pub fn handle_vehicle_collision(
        &mut self,
        a_id: u32,
        b_id: u32,
        vehicles: &[VehicleState],
        events: &mut Vec<SimEvent>,
    ) {
        if self.mode != GameMode::HotPotato {
            return;
        }
        let Some(potato) = &mut self.potato else {
            return;
        };
        if potato.handoff_cooldown > 0.0 {
            return;
        }
        let prev_carrier = potato.carrier_vehicle_id;
        let new_carrier = if prev_carrier == Some(a_id) {
            Some(b_id)
        } else if prev_carrier == Some(b_id) {
            Some(a_id)
        } else {
            None
        };
        // Exact readme.txt:462-466 retail 5.0s "No Give-Back" immunity for the previous holder
        if let Some(cid) = new_carrier
            && potato.no_giveback_timer > 0.0
            && potato.last_giver_id == Some(cid)
        {
            return;
        }
        if let Some(cid) = new_carrier
            && vehicles
                .iter()
                .any(|v| v.id == cid && !v.destroyed && v.occupied)
        {
            potato.last_giver_id = prev_carrier;
            potato.no_giveback_timer = 5.0;
            potato.carrier_vehicle_id = Some(cid);
            potato.handoff_cooldown = 0.45;
            if let Some(row) = self.scores.iter_mut().find(|r| r.vehicle_id == cid) {
                row.carries += 1;
            }
            let cname = vehicles
                .iter()
                .find(|v| v.id == cid)
                .map(|v| v.driver_name.as_str())
                .unwrap_or("Driver");
            events.push(SimEvent::FeedMessage(format!(
                "{cname} has the hot potato!"
            )));
        }
    }

    // 0x10044436..0x10044542 and 0x1004457a..0x10044642.
    // Compare each running team sum, retaining the first strictly
    // highest individual as that team's representative.
    fn ordinary_result(&self, limit: i32) -> Option<String> {
        let timed = self.time_expired();
        if !timed && limit == 0 {
            return None;
        }
        let teams = self.mode == GameMode::CaptureTheTrout || self.team_count >= 2;
        let mut totals = [0i32; 5];
        let mut leaders: [Option<&ScoreRow>; 5] = [None; 5];
        let mut best = -i32::MAX;
        let mut winner: Option<&ScoreRow> = None;
        let mut tied = false;
        for row in &self.scores {
            let value = row.points(self.mode);
            let (points, leader) = if teams {
                let team = row.team as usize;
                if !(1..=4).contains(&team) {
                    continue;
                }
                totals[team] = totals[team].wrapping_add(value);
                if value > leaders[team].map_or(-i32::MAX, |r| r.points(self.mode)) {
                    leaders[team] = Some(row);
                }
                (totals[team], leaders[team])
            } else {
                (value, Some(row))
            };
            // Condition compares only to the limit. Timeout compares
            // to the previous best. Each accepted row replaces the tie bit.
            let threshold = if timed { best } else { limit };
            if points < threshold {
                continue;
            }
            tied = (!timed || points == best)
                && winner.is_some_and(|prev| !teams || prev.team != row.team);
            best = best.max(points);
            winner = leader;
        }
        let winner = winner?;
        Some(if tied {
            format!("DRAW - {} tied!", self.mode.label())
        } else if teams {
            format!(
                "VICTORY - {} has won! ({} leads)",
                Self::team_name(winner.team),
                winner.player_name
            )
        } else if timed {
            format!("TIME UP! Match Winner: {}", winner.player_name)
        } else {
            match self.mode {
                GameMode::KillFest => {
                    format!("VICTORY - {} reached {limit} kills!", winner.player_name)
                }
                GameMode::Scored => {
                    format!("VICTORY - {} reached ${}!", winner.player_name, winner.cash)
                }
                _ => format!(
                    "VICTORY - {} wins {}!",
                    winner.player_name,
                    self.mode.label()
                ),
            }
        })
    }

    pub fn step(
        &mut self,
        dt: f32,
        world: &SimWorld,
        vehicles: &mut [VehicleState],
        events: &mut Vec<SimEvent>,
    ) {
        self.sync_ambient_rows(vehicles);
        self.match_time += dt;
        if self.match_over {
            return;
        }
        // When time has expired, retail ranks the scores instead of
        // testing a condition on the same tick (0x100443ef..0x1004441f).
        let limit = if self.time_expired() {
            0
        } else {
            self.score_limit()
        };
        for r in &mut self.scores {
            r.time_in_game += dt;
        }
        match self.mode {
            GameMode::CaptureTheTrout => self.step_ctt(dt, world, vehicles, events),
            GameMode::HotPotato => self.step_hot_potato(dt, vehicles, events),
            GameMode::Race => self.step_race(vehicles, events, limit),
            GameMode::KillFest if self.team_count >= 2 => {
                let tc = usize::from(self.team_count.min(4));
                let summary = (1..=tc)
                    .map(|t| {
                        let name = ["", "Blue", "Red", "Gold", "Grey"][t];
                        format!("{name} {}", self.team_scores[t])
                    })
                    .collect::<Vec<_>>()
                    .join(" - ");
                self.status_banner = if limit > 0 {
                    format!("Team Kill Fest (to {limit}) | {summary}")
                } else {
                    format!("Team Kill Fest | {summary}")
                };
            }
            GameMode::KillFest => {
                let leader = self
                    .scores
                    .iter()
                    .max_by_key(|r| r.score)
                    .map(|r| format!("{} ({} kills)", r.player_name, r.score))
                    .unwrap_or_else(|| "None".into());
                self.status_banner = if limit > 0 {
                    format!("Kill Fest (to {limit}) | Leader: {leader}")
                } else {
                    format!("Kill Fest | Leader: {leader}")
                };
            }
            GameMode::Scored => {
                let leader = self
                    .scores
                    .iter()
                    .max_by_key(|r| r.cash)
                    .map(|r| format!("{} (${})", r.player_name, r.cash))
                    .unwrap_or_else(|| "None".into());
                self.status_banner = format!("Scored Salvage | Leader: {leader}");
            }
        }
        if self.mode != GameMode::Race
            && let Some(result) = self.ordinary_result(limit)
        {
            self.match_over = true;
            self.status_banner = result;
            events.push(SimEvent::FeedMessage(self.status_banner.clone()));
        }
        if self.time_limit_sec > 0. && !self.time_expired() {
            let rem = (self.time_limit_sec - self.match_time) as u32;
            self.status_banner =
                format!("[{:02}:{:02}] {}", rem / 60, rem % 60, self.status_banner);
        }
        if self.match_over {
            self.match_exit_deadline = Some(f64::from(self.match_time) + 20.);
        }
    }

    fn step_ctt(
        &mut self,
        dt: f32,
        world: &SimWorld,
        vehicles: &mut [VehicleState],
        events: &mut Vec<SimEvent>,
    ) {
        let mut carried_by_team: Vec<(u32, usize)> = Vec::new();
        for (ti, trout) in self.trouts.iter_mut().enumerate() {
            if let Some(cid) = trout.carrier_vehicle_id {
                if let Some(carrier) = vehicles
                    .iter()
                    .find(|v| v.id == cid && !v.destroyed && v.occupied)
                {
                    trout.position = carrier.position + Vec3::Y * 2.55;
                    trout.at_home = false;
                    carried_by_team.push((cid, ti));
                } else {
                    if let Some(former) = vehicles.iter().find(|v| v.id == cid) {
                        trout.position = former.position + Vec3::Y * 1.4;
                        events.push(SimEvent::FeedMessage(format!(
                            "{} dropped {}'s trout!",
                            former.driver_name,
                            Self::team_name(trout.team)
                        )));
                    }
                    trout.carrier_vehicle_id = None;
                    trout.dropped_timer = 5.0;
                }
            } else {
                if !trout.at_home {
                    trout.dropped_timer -= dt;
                    if trout.dropped_timer <= 0.0 {
                        trout.position = trout.home_pos + Vec3::Y * 2.6;
                        trout.at_home = true;
                        events.push(SimEvent::FeedMessage(format!(
                            "{}'s trout returned home!",
                            Self::team_name(trout.team)
                        )));
                    }
                }
                for v in vehicles.iter() {
                    // Guard against neutral team-0 sinking a trout into never-displayed team_scores[0]
                    if v.destroyed || !v.occupied || v.team < 1 {
                        continue;
                    }
                    let d = Vec3::new(
                        v.position.x - trout.position.x,
                        0.0,
                        v.position.z - trout.position.z,
                    );
                    if d.length_squared() <= 8.5 * 8.5 {
                        if v.team == trout.team && !trout.at_home {
                            trout.position = trout.home_pos + Vec3::Y * 2.6;
                            trout.at_home = true;
                            if let Some(r) = self.scores.iter_mut().find(|r| r.vehicle_id == v.id) {
                                r.saves += 1;
                                r.score += 1;
                            }
                            events.push(SimEvent::FeedMessage(format!(
                                "{} has saved {}'s trout",
                                v.driver_name,
                                Self::team_name(trout.team)
                            )));
                            break;
                        } else if v.team != trout.team {
                            trout.carrier_vehicle_id = Some(v.id);
                            trout.at_home = false;
                            events.push(SimEvent::FeedMessage(format!(
                                "{} has taken {}'s trout!",
                                v.driver_name,
                                Self::team_name(trout.team)
                            )));
                            break;
                        }
                    }
                }
            }
        }

        for (cid, ti) in carried_by_team {
            let Some(carrier) = vehicles.iter().find(|v| v.id == cid) else {
                continue;
            };
            let own_base = world.trout_zones.iter().find(|z| z.team == carrier.team);
            if let Some(base) = own_base {
                let d = Vec3::new(
                    carrier.position.x - base.position.x,
                    0.0,
                    carrier.position.z - base.position.z,
                );
                if d.length_squared() <= (base.radius + 3.5).powi(2) {
                    let own_trout_home = self
                        .trouts
                        .iter()
                        .find(|t| t.team == carrier.team)
                        .is_none_or(|t| t.at_home);
                    if !own_trout_home {
                        continue;
                    }
                    let scored_team = self.trouts[ti].team;
                    self.trouts[ti].carrier_vehicle_id = None;
                    self.trouts[ti].position = self.trouts[ti].home_pos + Vec3::Y * 2.6;
                    self.trouts[ti].at_home = true;
                    let idx = (carrier.team as usize).min(4);
                    self.team_scores[idx] += 1;
                    if let Some(r) = self.scores.iter_mut().find(|r| r.vehicle_id == cid) {
                        // Exact DLL 0x10043e30: CTF catch scores +1
                        r.catches += 1;
                        r.score += 1;
                    }
                    events.push(SimEvent::FeedMessage(format!(
                        "{} has scored with {}'s trout!",
                        carrier.driver_name,
                        Self::team_name(scored_team)
                    )));
                }
            }
        }

        if !self.match_over {
            self.status_banner = if self.trouts.len() > 2 {
                format!(
                    "Capture the Trout | Blue {} - Red {} - Gold {} - Grey {}",
                    self.team_scores[1],
                    self.team_scores[2],
                    self.team_scores[3],
                    self.team_scores[4]
                )
            } else {
                format!(
                    "Capture the Trout | Blue {} - Red {}",
                    self.team_scores[1], self.team_scores[2]
                )
            };
        }
    }

    fn step_hot_potato(
        &mut self,
        dt: f32,
        vehicles: &mut [VehicleState],
        events: &mut Vec<SimEvent>,
    ) {
        let Some(potato) = &mut self.potato else {
            return;
        };
        potato.handoff_cooldown = (potato.handoff_cooldown - dt).max(0.0);
        potato.no_giveback_timer = (potato.no_giveback_timer - dt).max(0.0);
        if potato.no_giveback_timer <= 0.0 {
            potato.last_giver_id = None;
        }
        potato.timer = (potato.timer - dt).max(0.0);

        // Exact DLL 0x10088a50: quadratic spin rate omega = (1 - x^2)*2pi/5 + x^2*4pi
        let x = 1.0 - (potato.timer / potato.max_timer.max(1.0)).clamp(0.0, 1.0);
        let x2 = x * x;
        potato.spin_rate = ((1.0 - x2) * HOT_POTATO_MIN_SPIN_RAD_S
            + x2 * HOT_POTATO_MAX_SPIN_RAD_S)
            .min(HOT_POTATO_MAX_SPIN_RAD_S);
        potato.spin_angle = (potato.spin_angle + potato.spin_rate * dt) % std::f32::consts::TAU;

        // Exact DLL 0x10044eb0 (M1): round-robin strictly to living occupied drivers — never fall
        // back to unoccupied parked arena vehicles (leave potato loose if everyone is on foot).
        let pick_next_alive = |vehicles: &[VehicleState], last_owner: Option<u32>| {
            let mut alive: Vec<u32> = vehicles
                .iter()
                .filter(|v| !v.destroyed && v.occupied)
                .map(|v| v.id)
                .collect();
            alive.sort_unstable();
            if alive.is_empty() {
                return None;
            }
            if let Some(prev) = last_owner {
                alive
                    .iter()
                    .copied()
                    .find(|&id| id > prev)
                    .or_else(|| alive.iter().copied().find(|&id| id != prev))
                    .or_else(|| alive.first().copied())
            } else {
                alive.first().copied()
            }
        };
        if let Some(cid) = potato.carrier_vehicle_id {
            if let Some(carrier) = vehicles
                .iter()
                .find(|v| v.id == cid && !v.destroyed && v.occupied)
            {
                potato.position = carrier.position + Vec3::Y * 2.55;
            } else {
                potato.carrier_vehicle_id = pick_next_alive(vehicles, Some(cid));
            }
        } else {
            potato.carrier_vehicle_id = pick_next_alive(vehicles, None);
        }

        if potato.timer <= 0.0 {
            let prev_cid = potato.carrier_vehicle_id;
            if let Some(cid) = prev_cid
                && let Some(victim) = vehicles.iter_mut().find(|v| v.id == cid)
            {
                let vpos = victim.position;
                let vname = victim.driver_name.clone();
                // Exact DLL: carrier destroyed cleanly with no bystander explosion
                victim.apply_damage(999_999.0, 0x7070);
                events.push(SimEvent::VehicleDestroyed {
                    target_id: cid,
                    attacker_id: None,
                    position: vpos,
                    message: format!("{vname} held the hot potato too long!"),
                });
                let living_ids: Vec<u32> = vehicles
                    .iter()
                    .filter(|v| !v.destroyed && v.occupied && v.id != cid)
                    .map(|v| v.id)
                    .collect();
                for row in &mut self.scores {
                    if row.vehicle_id == cid {
                        row.losses += 1;
                    } else if living_ids.contains(&row.vehicle_id) {
                        row.wins += 1;
                    }
                    // Exact DLL 0x10043e30: Hot Potato score = wins - losses
                    row.score = row.points(self.mode);
                }
            }
            potato.timer = potato.max_timer;
            potato.carrier_vehicle_id = pick_next_alive(vehicles, prev_cid);
            if let Some(cid) = potato.carrier_vehicle_id {
                if let Some(row) = self.scores.iter_mut().find(|r| r.vehicle_id == cid) {
                    row.carries += 1;
                }
                if let Some(v) = vehicles.iter().find(|v| v.id == cid) {
                    events.push(SimEvent::FeedMessage(format!(
                        "{} has the hot potato!",
                        v.driver_name
                    )));
                }
            }
        }

        let holder_name = potato
            .carrier_vehicle_id
            .and_then(|cid| vehicles.iter().find(|v| v.id == cid))
            .map(|v| v.driver_name.as_str())
            .unwrap_or("None");
        self.status_banner = format!(
            "Hot Potato | Holder: {} | BOOM in {:.1}s",
            holder_name, potato.timer
        );
    }

    fn step_race(&mut self, vehicles: &[VehicleState], events: &mut Vec<SimEvent>, limit: i32) {
        let timed = self.time_expired();
        let Some(race) = &mut self.race else {
            return;
        };
        let cp_count = race.checkpoints.len();
        if cp_count == 0 {
            return;
        }
        let goal = if self.condition_limit != 0 {
            self.condition_limit.to_string()
        } else if race.total_laps == 0 {
            "∞".into()
        } else {
            race.total_laps.to_string()
        };
        for v in vehicles {
            if v.destroyed || !v.occupied {
                continue;
            }
            if let Some(row) = self.scores.iter_mut().find(|r| r.vehicle_id == v.id) {
                let cp = race.checkpoints[row.next_checkpoint % cp_count];
                let d = Vec3::new(v.position.x - cp.x, 0.0, v.position.z - cp.z);
                if d.length_squared() <= 18.0 * 18.0 {
                    row.next_checkpoint += 1;
                    if row.next_checkpoint >= cp_count {
                        row.next_checkpoint = 0;
                        row.laps += 1;
                        row.last_lap_secs = self.match_time - row.lap_start_time;
                        let elapsed = race.completed_lap_secs.entry(v.id).or_default();
                        *elapsed += row.last_lap_secs;
                        row.score = race_score(row.laps, *elapsed);
                        row.lap_start_time = self.match_time;
                        events.push(SimEvent::FeedMessage(format!(
                            "{} completed Lap {}/{} ({:.1}s)!",
                            v.driver_name, row.laps, goal, row.last_lap_secs
                        )));
                    }
                }
            }
        }
        // The timeout branch compares against the previous best
        // (0x100444c3..1004451b). The condition branch updates the
        // running best *before* testing for a tie (0x10044689..c5).
        // A second qualifying leader can therefore tie even if faster.
        if limit > 0 || timed {
            let mut best = -i32::MAX;
            let mut winner = None;
            let mut tied = false;
            for row in &self.scores {
                if row.score < best {
                    continue;
                }
                let equal = row.score == best;
                best = row.score;
                if !timed && ((best & i32::MAX) >> 22) < limit {
                    continue;
                }
                tied = winner.is_some() && (!timed || equal);
                winner = Some(row);
            }
            if let Some(row) = winner {
                self.match_over = true;
                self.status_banner = if tied {
                    "DRAW - Race tied!".into()
                } else if timed {
                    format!("TIME UP! Match Winner: {}", row.player_name)
                } else {
                    format!("VICTORY - {} wins the Race!", row.player_name)
                };
                events.push(SimEvent::FeedMessage(self.status_banner.clone()));
            }
        }
        if !self.match_over {
            let player_vid = vehicles.iter().find(|v| v.is_player).map(|v| v.id);
            let p_lap = player_vid
                .and_then(|pid| self.scores.iter().find(|r| r.vehicle_id == pid))
                .or_else(|| self.scores.first())
                .map(|r| (r.laps, r.next_checkpoint))
                .unwrap_or((0, 0));
            self.status_banner = format!(
                "Race | Lap {}/{} | CP {}/{}",
                p_lap.0 + 1,
                goal,
                p_lap.1 + 1,
                cp_count
            );
        }
    }
}

impl HotPotatoState {
    // mpotat.slc PC 3410 / 3472: nearestPotatoTarget returns an
    // eligible recipient. Ignore unoccupied shells and the immune giver.
    pub(super) fn recipient<'a>(
        &self,
        bot: &VehicleState,
        cars: &'a [VehicleState],
    ) -> Option<&'a VehicleState> {
        cars.iter()
            .filter(|v| {
                v.id != bot.id
                    && v.occupied
                    && v.is_active()
                    && !(self.no_giveback_timer > 0. && self.last_giver_id == Some(v.id))
            })
            .min_by(|a, b| {
                a.position
                    .distance_squared(bot.position)
                    .total_cmp(&b.position.distance_squared(bot.position))
            })
    }
}

pub(super) fn find_nearest_enemy<'a>(
    bot: &VehicleState,
    all_vehicles: &'a [VehicleState],
) -> Option<&'a VehicleState> {
    all_vehicles
        .iter()
        .filter(|v| {
            v.id != bot.id
                && v.is_active()
                && v.occupied
                && (v.team == 0 || bot.team == 0 || v.team != bot.team)
        })
        .min_by(|a, b| {
            a.position
                .distance_squared(bot.position)
                .total_cmp(&b.position.distance_squared(bot.position))
        })
}

pub fn compute_bot_goal(
    bot: &VehicleState,
    all_vehicles: &[VehicleState],
    mode: &ModeRuntime,
    world: &SimWorld,
) -> (Option<Vec3>, bool) {
    bot_goal(bot, all_vehicles, mode, world, true)
}

pub(super) fn bot_goal(
    bot: &VehicleState,
    all_vehicles: &[VehicleState],
    mode: &ModeRuntime,
    world: &SimWorld,
    multiplayer: bool,
) -> (Option<Vec3>, bool) {
    let nearest_enemy = find_nearest_enemy(bot, all_vehicles);

    let mut goal: Option<Vec3> = None;
    let mut allow_fire_at_goal = false;

    // mbrawl.slc PC 3501 and mpotat.slc PC 3533 use hpLesser(actor,1,50).
    // 0x10010fc0 tests combined HP, including while carrying the potato.
    let needs_repair = match mode.mode {
        GameMode::KillFest | GameMode::HotPotato => bot.condition_fraction() < 0.5,
        _ => bot.condition_fraction() < 0.35 || bot.armor < 0.35 * bot.spec.max_armor,
    };
    if multiplayer
        && needs_repair
        && !world.regen_pads.is_empty()
        && !mode
            .trouts
            .iter()
            .any(|t| t.carrier_vehicle_id == Some(bot.id))
    {
        goal = world
            .regen_pads
            .iter()
            .min_by(|a, b| {
                a.position
                    .distance_squared(bot.position)
                    .total_cmp(&b.position.distance_squared(bot.position))
            })
            .map(|p| p.position);
    } else {
        match mode.mode {
            GameMode::CaptureTheTrout => {
                let carrying = mode
                    .trouts
                    .iter()
                    .any(|t| t.carrier_vehicle_id == Some(bot.id));
                if carrying {
                    goal = world
                        .trout_zones
                        .iter()
                        .find(|z| z.team == bot.team)
                        .map(|z| z.position);
                } else {
                    let own_trout = mode.trouts.iter().find(|t| t.team == bot.team);
                    let enemy_has_ours =
                        own_trout
                            .and_then(|t| t.carrier_vehicle_id)
                            .and_then(|cid| {
                                all_vehicles
                                    .iter()
                                    .find(|v| v.id == cid && v.occupied && v.is_active())
                            });
                    if let Some(carrier) = enemy_has_ours {
                        goal = Some(carrier.position);
                        allow_fire_at_goal = true;
                    } else if let Some(loose_own) =
                        own_trout.filter(|t| !t.at_home && t.carrier_vehicle_id.is_none())
                    {
                        // B3: recover our dropped trout before chasing another flag
                        goal = Some(loose_own.position);
                    } else {
                        // B3: pick nearest enemy trout NOT already carried by a teammate (never ram allies!)
                        let enemy_trout = mode
                            .trouts
                            .iter()
                            .filter(|t| {
                                t.team != bot.team
                                    && !t.carrier_vehicle_id.is_some_and(|cid| {
                                        all_vehicles
                                            .iter()
                                            .any(|v| v.id == cid && v.team == bot.team)
                                    })
                            })
                            .min_by(|a, b| {
                                a.position
                                    .distance_squared(bot.position)
                                    .total_cmp(&b.position.distance_squared(bot.position))
                            });
                        if let Some(t) = enemy_trout {
                            goal = Some(t.position);
                        } else {
                            goal = nearest_enemy.map(|v| v.position);
                            allow_fire_at_goal = true;
                        }
                    }
                }
            }
            GameMode::HotPotato => {
                if let Some(p) = &mode.potato {
                    if p.carrier_vehicle_id == Some(bot.id) {
                        goal = p.recipient(bot, all_vehicles).map(|v| v.position);
                        allow_fire_at_goal = goal.is_some();
                    } else if let Some(carrier) = p.carrier_vehicle_id.and_then(|cid| {
                        all_vehicles
                            .iter()
                            .find(|v| v.id == cid && v.occupied && v.is_active())
                    }) {
                        let away = (bot.position - carrier.position).normalize_or(Vec3::Z);
                        goal = Some(bot.position + away * 70.0);
                    }
                }
            }
            GameMode::Race => {
                if let Some(race) = &mode.race
                    && let Some(row) = mode.scores.iter().find(|r| r.vehicle_id == bot.id)
                    && !race.checkpoints.is_empty()
                {
                    goal = Some(race.checkpoints[row.next_checkpoint % race.checkpoints.len()]);
                }
            }
            GameMode::KillFest | GameMode::Scored => {
                goal = nearest_enemy.map(|v| v.position);
                allow_fire_at_goal = true;
            }
        }
    }

    (goal, allow_fire_at_goal)
}

pub fn refresh_bot_nav_path(bot: &mut VehicleState, goal: Vec3, world: &SimWorld, dt: f32) {
    bot.bot_path_timer = (bot.bot_path_timer - dt).max(0.0);
    let Some(nav) = &world.nav_mesh else {
        bot.bot_path.clear();
        return;
    };
    if goal.distance_squared(bot.position) <= 22.0 * 22.0 {
        bot.bot_path.clear();
        return;
    }
    // B4: uncapped A* search (full triangle count) cached & replanned every 0.5 s
    if bot.bot_path_timer <= 0.0 || bot.bot_path.is_empty() {
        let cap = nav.tris.len().max(1200);
        bot.bot_path = nav
            .find_path(bot.position.to_array(), goal.to_array(), cap)
            .into_iter()
            .map(Vec3::from_array)
            .collect();
        bot.bot_path_timer = 0.5;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AiSkill {
    Easy,
    #[default]
    Medium,
    Hard,
}

impl AiSkill {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Easy,
            2 => Self::Hard,
            _ => Self::Medium,
        }
    }
}

pub fn compute_bot_input(
    bot: &VehicleState,
    all_vehicles: &[VehicleState],
    mode: &ModeRuntime,
    world: &SimWorld,
) -> VehicleInput {
    compute_bot_input_with_skill(bot, all_vehicles, mode, world, AiSkill::Medium)
}

pub fn compute_bot_input_with_skill(
    bot: &VehicleState,
    all_vehicles: &[VehicleState],
    mode: &ModeRuntime,
    world: &SimWorld,
    skill: AiSkill,
) -> VehicleInput {
    if bot.destroyed || !bot.occupied {
        return VehicleInput::default();
    }

    // Stuck-reverse recovery (matches HANDLE_REVERSE in i82sim.dll)
    if bot.bot_reverse_timer > 0.0 {
        let turn_dir = if bot.id.is_multiple_of(2) { 1.0 } else { -1.0 };
        return VehicleInput {
            throttle: 0.0,
            brake: 0.9,
            steer: turn_dir,
            ..Default::default()
        };
    }

    let nearest_enemy = find_nearest_enemy(bot, all_vehicles);
    let (goal, allow_fire_at_goal) = compute_bot_goal(bot, all_vehicles, mode, world);

    let Some(mut target) = goal else {
        return VehicleInput::default();
    };

    // Follow cached retail version:2 .aim 3D navmesh corridor (or compute once if cache empty)
    if target.distance_squared(bot.position) > 22.0 * 22.0 {
        if let Some(&wp) = bot
            .bot_path
            .iter()
            .find(|wp| wp.distance_squared(bot.position) > 9.0 * 9.0)
        {
            target = wp;
        } else if let Some(nav) = &world.nav_mesh {
            let cap = nav.tris.len().max(1200);
            let path = nav.find_path(bot.position.to_array(), target.to_array(), cap);
            if let Some(wp) = path
                .iter()
                .map(|&p| Vec3::from_array(p))
                .find(|wp| wp.distance_squared(bot.position) > 9.0 * 9.0)
            {
                target = wp;
            }
        }
    }

    let to_target = Vec3::new(target.x - bot.position.x, 0.0, target.z - bot.position.z);
    let dist = to_target.length();
    if dist < 2.0 {
        return VehicleInput::default();
    }

    let dir = to_target / dist;
    let fwd = Vec3::new(bot.yaw.sin(), 0.0, bot.yaw.cos());
    let right = Vec3::new(-bot.yaw.cos(), 0.0, bot.yaw.sin());
    let forward_dot = fwd.dot(dir);
    let right_dot = right.dot(dir);

    let mut steer = (right_dot * 2.0).clamp(-1.0, 1.0);
    // Whisker obstacle avoidance (HANDLE_AVOID_CLSN)
    let look_dist = (bot.speed_mps * 0.65).clamp(6.0, 14.0);
    let left_probe = bot.position + (fwd * 0.86 - right * 0.5) * look_dist;
    let right_probe = bot.position + (fwd * 0.86 + right * 0.5) * look_dist;
    let hit_l = world
        .resolve_horizontal_collision(left_probe, bot.spec.half_width, bot.spec.half_height)
        .is_some();
    let hit_r = world
        .resolve_horizontal_collision(right_probe, bot.spec.half_width, bot.spec.half_height)
        .is_some();
    if hit_l && !hit_r {
        steer = (steer + 0.85).clamp(-1.0, 1.0);
    } else if hit_r && !hit_l {
        steer = (steer - 0.85).clamp(-1.0, 1.0);
    }

    let (cruise_thr, fire_range, fire_dot) = match skill {
        AiSkill::Easy => (0.62_f32, 70.0_f32, 0.94_f32),
        AiSkill::Medium => (0.82_f32, 95.0_f32, 0.88_f32),
        AiSkill::Hard => (0.98_f32, 125.0_f32, 0.80_f32),
    };
    let throttle = if hit_l && hit_r {
        0.25
    } else if forward_dot > -0.2 {
        cruise_thr
    } else {
        0.38
    };

    // Fire ONLY when an actual enemy vehicle is in front (never fire at own Trout home base!)
    let mut should_fire = false;
    if let Some(enemy) = nearest_enemy {
        let to_e = Vec3::new(
            enemy.position.x - bot.position.x,
            0.0,
            enemy.position.z - bot.position.z,
        );
        let edist = to_e.length();
        if edist > 2.0 && edist < fire_range && fwd.dot(to_e / edist) > fire_dot {
            should_fire = true;
        }
    }
    if !should_fire
        && allow_fire_at_goal
        && dist < fire_range * 0.9
        && forward_dot > fire_dot + 0.03
    {
        should_fire = true;
    }

    VehicleInput {
        throttle,
        brake: if (forward_dot < -0.5 || (hit_l && hit_r)) && bot.speed_mps > 6.0 {
            0.75
        } else {
            0.0
        },
        steer,
        handbrake: forward_dot < 0.1 && bot.speed_mps > 12.0,
        fire: should_fire,
        use_special: bot.threats.fire_timer > 0.0 || (dist > 60.0 && forward_dot > 0.95),
        toggle_engine: false,
        ..Default::default()
    }
}
