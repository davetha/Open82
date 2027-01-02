use std::collections::BTreeMap;

use glam::Vec3;
use i82_formats::ascii::{ObjectPlacement, SimTextTable};
use serde::{Deserialize, Serialize};

const OBJECTIVE_INTERVAL: f32 = 5.;
const HOT_POTATO_MIN_SPIN_RAD_S: f32 = std::f32::consts::TAU / 5.0;
const HOT_POTATO_MAX_SPIN_RAD_S: f32 = std::f32::consts::TAU * 2.0;

use crate::messages::{self, TroutAction};
use crate::vehicle::{VehicleInput, VehicleState};
use crate::weapons::SimEvent;
use crate::world::{SimWorld, TroutZone};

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
        Self::parse(s).unwrap_or_default()
    }

    /// The mode a name stands for, or nothing for an unknown name.
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "ctt" | "ctf" | "trout" | "capturethetrout" | "capture_the_trout" => {
                Self::CaptureTheTrout
            }
            "potato" | "hotpotato" | "hot_potato" => Self::HotPotato,
            "killfest" | "kill_fest" | "dm" | "deathmatch" => Self::KillFest,
            "scored" | "cash" | "salvage" => Self::Scored,
            "race" => Self::Race,
            _ => return None,
        })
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

    /// Modes the host can play in two to four teams: all but Hot Potato, and Trout, which
    /// always has two (shell 0x10095d90).
    pub fn has_team_choice(self) -> bool {
        matches!(self, Self::KillFest | Self::Scored | Self::Race)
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
    /// ACTR +0x2f8/+0x2fc belongs to each former holder independently.
    #[serde(default)]
    pub giveback_timers: BTreeMap<u32, f32>,
    #[serde(default)]
    pub previous_holder: Option<u32>,
    /// The holder's chosen victim and the seconds it is kept for (mpotat PC 3552).
    #[serde(skip)]
    pub(crate) target: Option<(u32, f32)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RaceState {
    pub checkpoints: Vec<Vec3>,
    pub total_laps: u32,
    #[serde(default)]
    pub completed_lap_secs: std::collections::BTreeMap<u32, f32>,
    #[serde(skip)]
    pub(crate) nav: Option<i82_formats::aim::AimNavMesh>,
    /// Seconds on this machine alone, whatever the host's clock says.
    #[serde(skip)]
    pub(crate) clock: f32,
    /// When each car passed its last gate, by that clock.
    #[serde(skip)]
    pub(crate) passed_at: std::collections::BTreeMap<u32, f32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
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
    /// Metres to the next checkpoint, which separates drivers on the same stretch.
    #[serde(default)]
    pub to_checkpoint: f32,
    #[serde(default)]
    pub time_in_game: f32,
    pub ping_ms: u32,
    /// Left the match. The row stays for the sheet and the team total (0x100443ad).
    #[serde(default)]
    pub disconnected: bool,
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

    /// Who is ahead in a race; the greatest is first. The original ranks by laps and their
    /// total time alone (0x10041661), which ties everybody on the first lap.
    pub fn race_progress(&self, other: &Self) -> std::cmp::Ordering {
        (self.score, self.laps, self.next_checkpoint)
            .cmp(&(other.score, other.laps, other.next_checkpoint))
            .then(other.to_checkpoint.total_cmp(&self.to_checkpoint))
    }

    pub(crate) fn points(&self, mode: GameMode) -> i32 {
        match mode {
            GameMode::KillFest | GameMode::Race => self.score,
            GameMode::Scored => self.cash,
            GameMode::HotPotato => self.wins.wrapping_sub(self.losses) as i32,
            GameMode::CaptureTheTrout => self.catches as i32,
        }
    }

    pub(crate) fn has_result(&self) -> bool {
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

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MatchEnd {
    pub vehicle_id: u32,
    pub name: String,
    pub team: i32,
    pub cash: i32,
    pub limit: i32,
    pub tied: bool,
    pub teams: bool,
    pub timed: bool,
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
    // Shared scan at 0x10030c78, independent of the time of a drop.
    #[serde(default)]
    objective_elapsed: f64,
    // Keep the public HUD/snapshot clock in seconds. Integer fixed steps
    // in f64 avoid rounding past an exact deadline (0x10044326, 0x100d97d2).
    #[serde(default)]
    match_ticks: f64,
    pub match_time: f32,
    pub time_limit_sec: f32,
    #[serde(default)]
    pub condition_limit: u32,
    /// Kill Fest sums each team’s kills. Race uses each team’s fastest leader.
    #[serde(default)]
    pub team_count: u8,
    pub match_over: bool,
    /// Deadline for a locally selected result. A network snapshot alone
    /// does not specify when the host latched its result.
    #[serde(default)]
    pub match_exit_deadline: Option<f64>,
    /// Open82 standings while playing, then the localized match result.
    pub status_banner: String,
    /// How the match ended, for peers to word from their own side.
    #[serde(default)]
    pub result: Option<MatchEnd>,
    /// Another machine runs the Hot Potato fuse, so this copy never detonates.
    #[serde(skip)]
    pub(crate) remote_fuse: bool,
    /// The car this guest last touched while one of the two held the potato, and when.
    #[serde(skip)]
    pub(crate) potato_touch: Option<(u32, f64)>,
    /// The team whose trout base this guest's car last touched, and when.
    #[serde(skip)]
    pub(crate) base_touch: Option<(i32, f64)>,
    /// Bases other machines saw their own car touch: `(car, team of the base)`.
    #[serde(skip)]
    pub(crate) reported_bases: Vec<(u32, i32)>,
    /// Cars of other players, and since when a dead carrier waits for word of who killed it.
    #[serde(skip)]
    pub(crate) remote_cars: Vec<u32>,
    #[serde(skip)]
    dead_carriers: BTreeMap<u32, f64>,
}

// Object rewards belong to a loaded arena, not to a network score row.
// The local record stays attached to USER even after changing vehicles.
#[derive(Clone, Default)]
pub(crate) struct SoloCash {
    /// Cash brought into a trip mission (0x1027046c); arenas show the DLL's 10,000.
    carried: Option<f32>,
    chassis: BTreeMap<u32, (i32, f32)>,
    drivers: BTreeMap<String, f32>,
    user_team: i32,
    balance: f32,
    displayed_cash: Option<f32>,
    settled: Option<f32>,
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
        self.displayed_cash = None;
        self.settled = None;
    }

    pub(crate) fn forget(&mut self, id: u32) {
        self.chassis.remove(&id);
        self.drivers.remove(&format!("@{id}"));
    }

    /// An empty car still counts for the team of its last driver (0x100be727, 0x100be900).
    pub(crate) fn drove(&mut self, id: u32, team: i32) {
        if team != 0 {
            self.chassis.entry(id).or_insert((team, 100.)).0 = team;
        }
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
    /// Enters a trip mission with this much cash.
    pub fn set_trip_cash(&mut self, cash: u32) {
        self.solo_cash.carried = Some(cash as f32);
    }

    /// What the player takes out of a trip mission. The original saves whole dollars.
    pub fn trip_cash(&self) -> u32 {
        (self.carried_cash() + self.user_cash()).max(0.) as u32
    }

    fn carried_cash(&self) -> f32 {
        self.solo_cash.carried.unwrap_or(10_000.)
    }

    /// Kills pay in the cash match and in every mission (0x10042070).
    fn kills_pay(&self) -> bool {
        self.mode_runtime.mode == GameMode::Scored || self.mission_runtime.is_some()
    }

    pub(crate) fn score_solo_cash(&mut self, victim: u32, attacker: u32, teams: &KillTeams) {
        if !self.kills_pay()
            || self.local_peer_id.is_some()
            || !self.remote_vehicle_ids.is_empty()
            || teams.on_foot
        {
            return;
        }
        let guns = self.mission_runtime.iter();
        let guns = guns.flat_map(crate::mission::MissionRuntime::targetable_bunkers);
        let Some(car) = self.vehicles.iter().chain(guns).find(|v| v.id == victim) else {
            return;
        };
        // 0x10042208..0x10042226 requires both actors before the
        // one-shot balance reads. An unresolved owner cannot spend them.
        let Some(killer) = self.vehicles.iter().find(|v| v.id == attacker) else {
            return;
        };
        let floor = -self.carried_cash();
        let cash = &mut self.solo_cash;
        // 0x100420d5 falls back to the last driver's team.
        let victim_team = teams
            .victim
            .filter(|&team| team != 0)
            .unwrap_or_else(|| cash.team(car));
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
            cash.balance = (cash.balance + delta).max(floor);
            row.set_retail_cash(cash.balance);
        }
    }
}

// PEDO and its parked chassis share one network/score ID. Only the
// current body participates in objective contacts (0x100785d7, 0x1008908e).
#[derive(Clone, Copy)]
pub(crate) struct FootActor {
    pub id: u32,
    pub team: i32,
    pub position: Vec3,
    pub alive: bool,
}

#[derive(Clone, Copy)]
pub(crate) struct Roster<'a> {
    pub cars: &'a [VehicleState],
    pub pedestrians: &'a [FootActor],
}

#[derive(Clone, Copy)]
struct Actor<'a> {
    car: &'a VehicleState,
    foot: Option<FootActor>,
}

impl<'a> Roster<'a> {
    fn iter(self) -> impl Iterator<Item = Actor<'a>> {
        self.cars.iter().map(move |car| Actor {
            car,
            foot: self.pedestrians.iter().find(|p| p.id == car.id).copied(),
        })
    }

    fn viewer(self) -> Option<(u32, i32)> {
        self.iter()
            .find(|a| a.car.is_player || (a.foot.is_some() && a.car.id == 1))
            .map(|a| (a.car.id, a.team()))
    }

    fn find(self, id: u32) -> Option<Actor<'a>> {
        self.iter().find(|a| a.car.id == id)
    }
}

/// How high a person carries a trout or potato: one metre over the eye point (0x1004a1ee) and
/// another for a person (0x1009c2a0..c2ce). The figures have their H_POV at 1.55 m.
pub(crate) const FOOT_MOUNT: f32 = 3.55;

impl Actor<'_> {
    fn active(self) -> bool {
        (self.foot).map_or(self.car.occupied && self.car.is_active(), |p| p.alive)
    }

    fn team(self) -> i32 {
        self.foot.map_or(self.car.team, |p| p.team)
    }

    fn position(self) -> Vec3 {
        self.foot.map_or(self.car.position, |p| p.position)
    }

    fn mount(self) -> Vec3 {
        self.foot.map_or_else(
            || self.car.objective_position(),
            |p| p.position + Vec3::Y * FOOT_MOUNT,
        )
    }

    fn touches(self, base: &TroutZone) -> bool {
        match self.foot {
            Some(p) => {
                let r = crate::pedestrian::RADIUS;
                let height = 2. * crate::pedestrian::HALF_HEIGHT;
                let y = (base.position.y - p.position.y).clamp(r, height - r);
                let center = p.position + Vec3::Y * y;
                center.distance_squared(base.position) <= (base.radius + r).powi(2)
            }
            None => base.touches(self.car),
        }
    }

    fn touches_pedestrian(self, p: FootActor) -> bool {
        let center = p.position + Vec3::Y * crate::pedestrian::HALF_HEIGHT;
        let radius = crate::pedestrian::RADIUS;
        self.touches(&TroutZone {
            position: center,
            radius,
            team: p.team,
        })
    }
}

#[derive(Default)]
pub(crate) struct KillTeams {
    pub on_foot: bool,
    /// An empty car did it: its number has no score record (0x100423eb), so nobody gains or
    /// loses a point.
    pub driverless: bool,
    pub firing: Option<i32>,
    pub victim: Option<i32>,
    pub mission: bool,
    /// Killer and victim play on different machines.
    pub across: bool,
}

// Mode 5 (0x1004163d..67, 0x10043e61..7f). Accumulate completed
// lap times in f32, then truncate hundredths after the wider multiply.
fn race_score(laps: u32, seconds: f32) -> i32 {
    let base = laps.wrapping_add(1) << 22;
    (base as i32).wrapping_sub((f64::from(seconds) * 100.) as i64 as i32)
}

/// The shipped arenas have no race course. Takes start points that are far apart and can be
/// reached from each other, and puts the gates half-way between them, so nobody starts on one.
fn improvised_course(world: &SimWorld, nav: Option<&i82_formats::aim::AimNavMesh>) -> Vec<Vec3> {
    const GATES: usize = 6;
    const MIN_LEG: f32 = 150.;
    let starts: Vec<Vec3> = world.spawn_points.iter().map(|s| s.position).collect();
    let way = |a: Vec3, b: Vec3| -> Vec<Vec3> {
        match nav {
            Some(nav) => nav
                .find_path(a.to_array(), b.to_array(), nav.tris.len())
                .into_iter()
                .map(Vec3::from_array)
                .collect(),
            None => crate::road_route::find(world, a, b),
        }
    };
    let spread = |from: Vec3| {
        let mut picked = vec![from];
        let mut left = starts.clone();
        while picked.len() < GATES {
            let gap = |p: &Vec3| {
                picked
                    .iter()
                    .map(|q| q.distance(*p))
                    .fold(f32::INFINITY, f32::min)
            };
            left.retain(|p| gap(p) >= MIN_LEG);
            let Some(next) =
                (0..left.len()).max_by(|&a, &b| gap(&left[a]).total_cmp(&gap(&left[b])))
            else {
                break;
            };
            let next = left.swap_remove(next);
            if !way(from, next).is_empty() && !way(next, from).is_empty() {
                picked.push(next);
            }
        }
        picked
    };
    // A first start point may be cut off from all others.
    let mut corners: Vec<Vec3> = Vec::new();
    for &from in &starts {
        let picked = spread(from);
        if picked.len() > corners.len() {
            corners = picked;
        }
        if corners.len() >= 4 {
            break;
        }
    }
    let middle = corners.iter().copied().sum::<Vec3>() / corners.len().max(1) as f32;
    let turn = |p: &Vec3| (p.z - middle.z).atan2(p.x - middle.x);
    corners.sort_by(|a, b| turn(a).total_cmp(&turn(b)));
    let mut gates: Vec<Vec3> = Vec::new();
    for (i, &a) in corners.iter().enumerate() {
        let path = way(a, corners[(i + 1) % corners.len()]);
        let Some(mut gate) = half_way(&path) else {
            continue;
        };
        // The way is straightened and may cross a hill; the mesh itself is where cars drive.
        // Nor do gates belong in a pit or on its side, where cars cannot get going again.
        if nav.is_none() && !fit_for_gate(world, gate, a) {
            let on_way = path.windows(2).flat_map(|w| {
                let steps = (w[0].distance(w[1]) / 8.).ceil() as u32;
                (0..steps).map(move |i| w[0].lerp(w[1], i as f32 / steps as f32))
            });
            let fit = on_way.map(|p| p.with_y(world.sample_ground(p).height));
            let fit = fit.filter(|&p| fit_for_gate(world, p, a));
            let best = fit.min_by(|p, q| p.distance(gate).total_cmp(&q.distance(gate)));
            gate = best.unwrap_or(gate);
        }
        if let Some(nav) = nav
            && let Some(tri) = nav.find_nearest_tri(gate.to_array())
        {
            gate = Vec3::from_array(nav.tris[tri].centroid);
        }
        if gates.iter().all(|g| g.distance(gate) >= MIN_LEG * 0.5) {
            gates.push(gate);
        }
    }
    // Start the lap at the gate that lies best for everybody.
    let first = (0..gates.len()).min_by(|&a, &b| {
        let far = |g: usize| starts.iter().map(|s| s.distance(gates[g])).sum::<f32>();
        far(a).total_cmp(&far(b))
    });
    gates.rotate_left(first.unwrap_or(0));
    gates
}

/// Level ground that is not far below `start`, with room to turn before the next drop.
fn fit_for_gate(world: &SimWorld, at: Vec3, start: Vec3) -> bool {
    world.sample_ground(at).normal.y > 0.97
        && at.y > start.y - 15.
        && !(0..16).any(|i| {
            drops_off(
                world,
                at,
                glam::Quat::from_rotation_y(i as f32 * std::f32::consts::FRAC_PI_8) * Vec3::Z,
            )
        })
}

fn drops_off(world: &SimWorld, mut at: Vec3, way: Vec3) -> bool {
    (0..7).any(|_| {
        let next = at + way * 4.;
        let floor = world.sample_ground_below(next, at.y + 1.5).height;
        let falls = at.y - floor > 4.8;
        at = next.with_y(floor);
        falls
    })
}

fn half_way(path: &[Vec3]) -> Option<Vec3> {
    let total: f32 = path.windows(2).map(|w| w[0].distance(w[1])).sum();
    let mut left = total * 0.5;
    for w in path.windows(2) {
        let leg = w[0].distance(w[1]);
        if leg >= left {
            return Some(w[0].lerp(w[1], left / leg.max(0.01)));
        }
        left -= leg;
    }
    path.last().copied()
}

impl ModeRuntime {
    const TICKS_PER_SECOND: f64 = 80.;

    pub(crate) fn set_match_time(&mut self, seconds: f32) {
        self.match_time = seconds;
        self.match_ticks = f64::from(seconds) * Self::TICKS_PER_SECOND;
    }

    fn clock_ticks(&self) -> f64 {
        // Legacy snapshots and callers can set the public clock directly.
        if (self.match_ticks / Self::TICKS_PER_SECOND) as f32 == self.match_time {
            self.match_ticks
        } else {
            f64::from(self.match_time) * Self::TICKS_PER_SECOND
        }
    }

    // The first result latches immediately. Retail dispatch at 0x100d9829
    // waits until strictly after the separate 20-second deadline.
    pub fn match_exit_due(&self) -> bool {
        self.match_over
            && self
                .match_exit_deadline
                .is_some_and(|t| self.clock_ticks() / Self::TICKS_PER_SECOND > t)
    }

    /// The gate a racing driver came through last.
    pub(crate) fn gate_before(&self, vehicle_id: u32) -> Option<Vec3> {
        let gates = &self.race.as_ref()?.checkpoints;
        let row = self.scores.iter().find(|r| r.vehicle_id == vehicle_id)?;
        let last = row.next_checkpoint + gates.len().checked_sub(1)?;
        gates.get(last % gates.len()).copied()
    }

    fn time_expired(&self) -> bool {
        self.time_limit_sec > 0.
            && self.clock_ticks() > f64::from(self.time_limit_sec) * Self::TICKS_PER_SECOND
    }

    // 0x10042031 jump table, then signed clamp at 0x10044268.
    pub(crate) fn score_limit(&self) -> i32 {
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
                    position: tz.position,
                    carrier_vehicle_id: None,
                    // 0x10031816 builds a flag only for a team somebody plays on.
                    // The next scan restores it when one joins.
                    at_home: vehicles.iter().any(|v| v.team == tz.team && v.occupied),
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
            let mut potato = HotPotatoState {
                position: start_pos + Vec3::Y * 2.4,
                carrier_vehicle_id: None,
                // Exact DLL 0x10087ce1: retail default Hot Potato timer is 60.0s
                timer: 60.0,
                max_timer: 60.0,
                spin_angle: 0.0,
                spin_rate: std::f32::consts::TAU / 5.0,
                giveback_timers: BTreeMap::new(),
                previous_holder: None,
                target: None,
            };
            if let Some(car) = potato.next_holder(
                Roster {
                    cars: vehicles,
                    pedestrians: &[],
                },
                None,
            ) {
                potato.carrier_vehicle_id = Some(car.car.id);
                potato.position = car.mount();
            }
            Some(potato)
        } else {
            None
        };

        let race = if mode == GameMode::Race {
            let nav = crate::ai::race_nav(world);
            let mut cps = if world.race_checkpoints.len() >= 2 {
                let mut route = world.race_checkpoints.clone();
                route.extend(world.race_finish);
                route
            } else {
                improvised_course(world, nav.as_ref())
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
                clock: 0.,
                passed_at: Default::default(),
                nav,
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
                to_checkpoint: 0.0,
                time_in_game: 0.0,
                ping_ms: 0,
                disconnected: false,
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
            objective_elapsed: 0.,
            match_ticks: 0.,
            match_time: 0.0,
            time_limit_sec: 0.0,
            condition_limit: 0,
            team_count: 0,
            match_over: false,
            match_exit_deadline: None,
            status_banner,
            result: None,
            remote_fuse: false,
            potato_touch: None,
            base_touch: None,
            reported_bases: Vec::new(),
            remote_cars: Vec::new(),
            dead_carriers: BTreeMap::new(),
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
        // The same player came back: their row goes on. Anybody else starts at nothing.
        if let Some(i) = self
            .scores
            .iter()
            .position(|r| r.vehicle_id == v.id && r.disconnected)
        {
            if self.scores[i].player_name == v.driver_name {
                let row = &mut self.scores[i];
                row.disconnected = false;
                row.vehicle_name = v.spec.name.clone();
                row.team = v.team;
            } else {
                self.scores.remove(i);
            }
        }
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
                to_checkpoint: 0.0,
                time_in_game: 0.0,
                ping_ms: 0,
                disconnected: false,
            });
        }
    }

    /// Takes a leaving player off the live sheet, keeping the row if there is a result on it.
    pub(crate) fn disconnect_row(&mut self, vehicle_id: u32) {
        self.scores
            .retain(|r| r.vehicle_id != vehicle_id || r.has_result());
        match self.scores.iter_mut().find(|r| r.vehicle_id == vehicle_id) {
            Some(row) => row.disconnected = true,
            None => {
                self.penalties.remove(&vehicle_id);
            }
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
        if self.mode == GameMode::KillFest
            && let Some(table) = simtext
            && let Some(victim) = vehicles.iter().find(|v| v.id == victim_id)
            && let Some(line) = messages::death(
                table,
                victim,
                vehicles.iter().find(|v| Some(v.id) == attacker_id),
                false,
                vehicles.iter().find(|v| v.is_player).map(|v| v.id),
            )
        {
            events.push(SimEvent::FeedMessage(line));
        }
        self.record_kill_for_team(
            victim_id,
            attacker_id,
            KillTeams::default(),
            Roster {
                cars: vehicles,
                pedestrians: &[],
            },
            simtext,
            events,
        );
    }

    pub(crate) fn record_kill_for_team(
        &mut self,
        victim_id: u32,
        attacker_id: Option<u32>,
        teams: KillTeams,
        roster: Roster<'_>,
        simtext: Option<&SimTextTable>,
        events: &mut Vec<SimEvent>,
    ) {
        // The result is already on screen. Later wrecks still happen, but no longer count.
        let closed = (self.match_over && !teams.mission).then(|| {
            (
                self.scores.clone(),
                self.team_scores,
                self.penalties.clone(),
            )
        });
        self.score_kill(victim_id, attacker_id, teams, roster, simtext, events);
        if let Some(ledger) = closed {
            (self.scores, self.team_scores, self.penalties) = ledger;
        }
    }

    fn score_kill(
        &mut self,
        victim_id: u32,
        attacker_id: Option<u32>,
        teams: KillTeams,
        roster: Roster<'_>,
        simtext: Option<&SimTextTable>,
        events: &mut Vec<SimEvent>,
    ) {
        let vehicles = roster.cars;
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

        let victim_team = teams
            .victim
            .unwrap_or_else(|| roster.find(victim_id).map_or(0, Actor::team));
        let attacker_team =
            attacker_id.and_then(|aid| teams.firing.or_else(|| roster.find(aid).map(Actor::team)));
        let team_play = self.mode == GameMode::CaptureTheTrout || self.team_count >= 2;
        let is_friendly_kill = attacker_team
            .is_some_and(|at| at == victim_team && (team_play || teams.mission && at != 0));
        // An unseated PEDO retires its attachment and passes null to
        // the ledger (0x1009aa49..ab00). VHCL scores first (0x100680b1).
        // A killer on another machine was told of the trout first (0x1009d9fb).
        let on_foot = !teams.across && roster.find(victim_id).is_some_and(|a| a.foot.is_some());
        if on_foot {
            self.carrier_lost(
                victim_id,
                attacker_id,
                roster,
                &victim_name,
                simtext,
                events,
            );
        }
        let trout = self
            .trouts
            .iter()
            .find(|t| t.carrier_vehicle_id == Some(victim_id))
            .map(|t| t.team);
        let suicide =
            !teams.driverless && (attacker_id.is_none() || attacker_id == Some(victim_id));
        let victim = self.scores.iter_mut().find(|r| r.vehicle_id == victim_id);
        let tracked = victim.is_some();
        if let Some(row) = victim {
            // 0x1004158b..0x100415b9 only writes +0x38 in modes 0/1.
            if matches!(self.mode, GameMode::KillFest | GameMode::Scored) || teams.mission {
                row.deaths = row.deaths.wrapping_add(1);
            }
            // Ordinary suicide / environment loss, independent of the
            // detonation loop in step_hot_potato (0x10042550..0x1004260c).
            if self.mode == GameMode::HotPotato && suicide {
                // 0x100424c0..0x10042541. The fuse itself uses #134/#41.
                if let Some(table) = simtext
                    && !self
                        .potato
                        .as_ref()
                        .is_some_and(|p| p.carrier_vehicle_id == Some(victim_id))
                {
                    events.push(SimEvent::FeedMessage(messages::suicide(
                        table,
                        &row.player_name,
                        roster.viewer().is_some_and(|(id, _)| id == victim_id),
                    )));
                }
                row.losses = row.losses.wrapping_add(1);
                row.score = row.points(self.mode);
            }
        }

        // 0x1004232d..0x1004249e. A missing victim record (e.g. a
        // parked prop) cannot supply a kill. A distinct unknown attacker
        // is not the null attacker used for environmental deaths.
        // In Capture the Trout both cost the victim (0x100427f4).
        let unknown = self.mode == GameMode::CaptureTheTrout
            && attacker_id.is_some_and(|id| !self.scores.iter().any(|r| r.vehicle_id == id));
        let credited = attacker_id.filter(|_| !unknown).unwrap_or(victim_id);
        if tracked
            && !teams.driverless
            && let Some(row) = self.scores.iter_mut().find(|r| r.vehicle_id == credited)
        {
            let penalty = suicide || is_friendly_kill || unknown;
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

        if let Some(table) = simtext {
            if let Some(team) = trout {
                let (action, id) = if let Some(id) = attacker_id.filter(|_| !suicide) {
                    (TroutAction::Save, id)
                } else {
                    (TroutAction::Killed, victim_id)
                };
                if let Some(actor) = roster.find(id)
                    && let Some(line) = messages::trout(
                        table,
                        action,
                        team,
                        actor.car,
                        roster.viewer(),
                        Some(victim_id),
                    )
                {
                    events.push(SimEvent::FeedMessage(line));
                }
            }
        } else if let Some(aname) = attacker_name.filter(|_| !suicide) {
            let msg = if is_friendly_kill {
                format!("BAD FORM! {aname} destroyed teammate {victim_name}!")
            } else {
                format!("{aname} roasted {victim_name} in a burning wreck!")
            };
            events.push(SimEvent::FeedMessage(msg));
        }

        if !on_foot {
            self.carrier_lost(
                victim_id,
                attacker_id,
                roster,
                &victim_name,
                simtext,
                events,
            );
        }
    }

    fn carrier_lost(
        &mut self,
        victim_id: u32,
        attacker_id: Option<u32>,
        roster: Roster<'_>,
        victim_name: &str,
        simtext: Option<&SimTextTable>,
        events: &mut Vec<SimEvent>,
    ) {
        if let Some(potato) = &mut self.potato
            && potato.carrier_vehicle_id == Some(victim_id)
        {
            // 0x10088cf8..0x10088db1 clears the killer's immunity and
            // transfers the live fuse. A suicide retires the objective.
            potato.retire();
            if let Some(id) = attacker_id.filter(|id| *id != victim_id)
                && let Some(car) = roster.find(id).filter(|v| v.active())
            {
                potato.giveback_timers.remove(&id);
                potato.assign(car, &mut self.scores, simtext, events);
            }
        }
        for trout in &mut self.trouts {
            if trout.carrier_vehicle_id == Some(victim_id) {
                trout.retire(
                    roster.find(victim_id).map(Actor::mount),
                    self.objective_elapsed,
                );
                if simtext.is_none() {
                    events.push(SimEvent::FeedMessage(format!(
                        "{victim_name} dropped {}'s trout!",
                        Self::team_name(trout.team)
                    )));
                }
            }
        }
    }

    pub(crate) fn remove_objective_holder(&mut self, id: u32, position: Option<Vec3>) -> bool {
        if let Some(potato) = &mut self.potato {
            potato.giveback_timers.remove(&id);
            if potato.carrier_vehicle_id == Some(id) {
                potato.retire();
            }
        }
        let mut dropped = false;
        for trout in &mut self.trouts {
            if trout.carrier_vehicle_id == Some(id) {
                trout.retire(position, self.objective_elapsed);
                dropped = true;
            }
        }
        dropped
    }

    pub fn handle_vehicle_collision(
        &mut self,
        a_id: u32,
        b_id: u32,
        vehicles: &[VehicleState],
        events: &mut Vec<SimEvent>,
    ) {
        self.localized_collision(a_id, b_id, vehicles, None, events);
    }

    /// The server says who killed a player, a moment after the car breaks here. Until then the
    /// dead keep what they carry, or the killer would get neither the save nor the potato.
    fn note_dead_carriers(&mut self, roster: Roster<'_>) {
        let now = self.match_ticks;
        let carriers = (self.trouts.iter())
            .map(|t| t.carrier_vehicle_id)
            .chain(self.potato.as_ref().map(|p| p.carrier_vehicle_id))
            .flatten()
            .filter(|id| self.remote_cars.contains(id))
            .filter(|&id| (roster.find(id)).is_some_and(|a| a.foot.is_none() && a.car.destroyed));
        self.dead_carriers = carriers
            .map(|id| (id, self.dead_carriers.get(&id).copied().unwrap_or(now)))
            .collect();
    }

    fn awaits_killer(dead: &BTreeMap<u32, f64>, id: u32, now: f64) -> bool {
        dead.get(&id)
            .is_some_and(|since| (now - since).abs() < 1.5 * Self::TICKS_PER_SECOND)
    }

    /// Hands the potato out again when the cars it was dealt among have gone.
    pub(crate) fn redeal_potato(&mut self) {
        if let Some(potato) = &mut self.potato {
            potato.carrier_vehicle_id = None;
            potato.previous_holder = None;
            potato.timer = potato.max_timer;
        }
        // The first deal counted as a carry.
        for row in &mut self.scores {
            row.carries = 0;
        }
    }

    /// The car of `potato_touch`, for a quarter of a second.
    pub(crate) fn fresh_potato_touch(&self) -> Option<u32> {
        self.potato_touch
            .filter(|(_, at)| (self.match_ticks - at).abs() < 0.25 * Self::TICKS_PER_SECOND)
            .map(|(id, _)| id)
    }

    /// The team of `base_touch`, for three seconds: a line can be quiet that long.
    pub(crate) fn fresh_base_touch(&self) -> Option<i32> {
        self.base_touch
            .filter(|(_, at)| self.match_ticks - at < 3. * Self::TICKS_PER_SECOND)
            .map(|(team, _)| team)
    }

    pub(crate) fn localized_collision(
        &mut self,
        a_id: u32,
        b_id: u32,
        vehicles: &[VehicleState],
        simtext: Option<&SimTextTable>,
        events: &mut Vec<SimEvent>,
    ) {
        if self.mode != GameMode::HotPotato {
            return;
        }
        if self.remote_fuse {
            // Only the host passes the potato; this machine tells it who touched.
            self.potato_touch = self
                .potato
                .as_ref()
                .and_then(|p| p.carrier_vehicle_id)
                .filter(|holder| a_id.min(b_id) == 1 && [a_id, b_id].contains(holder))
                .map(|_| (a_id.max(b_id), self.match_ticks))
                .or(self.potato_touch);
            return;
        }
        let roster = Roster {
            cars: vehicles,
            pedestrians: &[],
        };
        if let (Some(a), Some(b)) = (roster.find(a_id), roster.find(b_id)) {
            self.pass_potato(a, b, simtext, events);
        }
    }

    fn pass_potato(
        &mut self,
        a: Actor<'_>,
        b: Actor<'_>,
        simtext: Option<&SimTextTable>,
        events: &mut Vec<SimEvent>,
    ) {
        let Some(potato) = &mut self.potato else {
            return;
        };
        let Some(holder) = potato.carrier_vehicle_id else {
            return;
        };
        if !a.active() || !b.active() || a.car.id == b.car.id {
            return;
        }
        let to = if holder == a.car.id {
            b
        } else if holder == b.car.id {
            a
        } else {
            return;
        };
        if !potato.giveback_timers.contains_key(&to.car.id) {
            potato.giveback_timers.insert(holder, 5.);
            potato.assign(to, &mut self.scores, simtext, events);
        }
    }

    // +0x11c/+0x120 transfer between bodies without the contact
    // notification or giver delay. The carried fuse keeps running.
    pub(crate) fn change_body(&mut self, from: u32, to: u32, mount: Vec3) {
        if let Some(potato) = &mut self.potato
            && potato.carrier_vehicle_id == Some(from)
        {
            potato.giveback_timers.remove(&from);
            potato.giveback_timers.remove(&to);
            potato.carrier_vehicle_id = Some(to);
            potato.position = mount;
        } else if let Some(potato) = &mut self.potato
            && let Some(time) = potato.giveback_timers.remove(&from)
        {
            // The no-give-back time belongs to the driver, not to the car they left.
            potato.giveback_timers.insert(to, time);
        }
        for trout in &mut self.trouts {
            if trout.carrier_vehicle_id == Some(from) {
                trout.carrier_vehicle_id = Some(to);
                trout.position = mount;
            }
        }
    }

    /// What a driver's team has reached together, in games with teams.
    pub fn team_total(&self, team: i32) -> Option<i32> {
        if self.mode != GameMode::CaptureTheTrout && self.team_count < 2 {
            return None;
        }
        let rows = self.scores.iter().filter(|r| r.team == team);
        let points = rows.map(|r| r.points(self.mode));
        if self.mode == GameMode::Race {
            points.max()
        } else {
            points.reduce(i32::wrapping_add)
        }
    }

    // 0x10044436..0x10044542 and 0x1004457a..0x10044642.
    // Compare running team sums, except for Race which compares each
    // team’s running maximum (0x10044481..bd, 0x10044647..83).
    pub(crate) fn match_result(&self, limit: i32) -> Option<MatchEnd> {
        let timed = self.time_expired();
        if !timed && limit == 0 {
            return None;
        }
        let teams = self.mode == GameMode::CaptureTheTrout || self.team_count >= 2;
        let race = self.mode == GameMode::Race;
        // A race compares the best single driver, so nobody's points add up there.
        // 0x1004438c: players who left still score for their team, and can be named as its
        // best. Without teams they cannot win.
        let mut totals = [0i32; 5];
        let mut leaders: [Option<&ScoreRow>; 5] = [None; 5];
        let mut best = -i32::MAX;
        let mut winner: Option<&ScoreRow> = None;
        let mut tied = false;
        for row in self.scores.iter().filter(|r| teams || !r.disconnected) {
            let value = row.points(self.mode);
            let (points, leader) = if teams {
                let team = row.team as usize;
                if !(1..=4).contains(&team) {
                    continue;
                }
                totals[team] = if race {
                    totals[team].max(value)
                } else {
                    totals[team].wrapping_add(value)
                };
                if value > leaders[team].map_or(-i32::MAX, |r| r.points(self.mode)) {
                    leaders[team] = Some(row);
                }
                (totals[team], leaders[team])
            } else {
                (value, Some(row))
            };
            // Race updates the best before the condition tie test
            // (0x10044689..c5). Timeout compares to the previous best.
            if race && !timed {
                best = best.max(points);
                if points < best || ((points & i32::MAX) >> 22) < limit {
                    continue;
                }
            } else if points < if timed { best } else { limit } {
                continue;
            }
            tied = (!timed || points == best)
                && winner.is_some_and(|prev| !teams || prev.team != row.team);
            best = best.max(points);
            winner = leader;
        }
        let winner = winner?;
        Some(MatchEnd {
            vehicle_id: winner.vehicle_id,
            name: winner.player_name.clone(),
            team: winner.team,
            cash: winner.cash,
            limit,
            tied,
            teams,
            timed,
        })
    }

    /// The closing line, worded for this viewer.
    pub fn result_line(
        &self,
        end: &MatchEnd,
        viewer: Option<(u32, i32)>,
        simtext: Option<&SimTextTable>,
    ) -> String {
        let MatchEnd {
            tied,
            teams,
            timed,
            limit,
            ..
        } = *end;
        if let Some(table) = simtext {
            let id = if tied {
                11
            } else if teams {
                if viewer.is_some_and(|(_, team)| team == end.team) {
                    12
                } else {
                    13 + end.team as u32
                }
            } else if viewer.is_some_and(|(id, _)| id == end.vehicle_id) {
                19
            } else {
                return format!("{} {}", end.name, messages::entry(table, 18));
            };
            return messages::entry(table, id).into();
        }
        if tied {
            format!("DRAW - {} tied!", self.mode.label())
        } else if teams {
            format!(
                "VICTORY - {} has won! ({} leads)",
                Self::team_name(end.team),
                end.name
            )
        } else if timed {
            format!("TIME UP! Match Winner: {}", end.name)
        } else {
            match self.mode {
                GameMode::Race => format!("VICTORY - {} wins the Race!", end.name),
                GameMode::KillFest => {
                    format!("VICTORY - {} reached {limit} kills!", end.name)
                }
                GameMode::Scored => {
                    format!("VICTORY - {} reached ${}!", end.name, end.cash)
                }
                _ => format!("VICTORY - {} wins {}!", end.name, self.mode.label()),
            }
        }
    }

    pub fn step(
        &mut self,
        dt: f32,
        world: &SimWorld,
        vehicles: &mut [VehicleState],
        events: &mut Vec<SimEvent>,
    ) {
        // Standalone mode callers have one unlocalized feed. Only the
        // session path below needs to route hints to a separate HUD view.
        let first = events.len();
        self.step_with_pedestrians(dt, world, vehicles, &[], None, events);
        for event in &mut events[first..] {
            if let SimEvent::HelperMessage(text) = event {
                *event = SimEvent::FeedMessage(std::mem::take(text));
            }
        }
    }

    /// Returns the ID of a pedestrian killed by fuse expiry, if any.
    pub(crate) fn step_with_pedestrians(
        &mut self,
        dt: f32,
        world: &SimWorld,
        vehicles: &mut [VehicleState],
        pedestrians: &[FootActor],
        simtext: Option<&SimTextTable>,
        events: &mut Vec<SimEvent>,
    ) -> Option<u32> {
        self.sync_ambient_rows(vehicles);
        self.match_ticks = self.clock_ticks()
            + if dt == crate::FIXED_DT {
                1.
            } else {
                f64::from(dt) * Self::TICKS_PER_SECOND
            };
        self.match_time = (self.match_ticks / Self::TICKS_PER_SECOND) as f32;
        if self.match_over {
            return None;
        }
        // When time has expired, retail ranks the scores instead of
        // testing a condition on the same tick (0x100443ef..0x1004441f).
        let limit = if self.time_expired() {
            0
        } else {
            self.score_limit()
        };
        for r in self.scores.iter_mut().filter(|r| !r.disconnected) {
            r.time_in_game += dt;
        }
        let scan = if matches!(self.mode, GameMode::CaptureTheTrout | GameMode::HotPotato) {
            self.objective_elapsed += f64::from(dt);
            if self.objective_elapsed >= f64::from(OBJECTIVE_INTERVAL) {
                self.objective_elapsed = 0.;
                true
            } else {
                false
            }
        } else {
            false
        };
        let roster = Roster {
            cars: vehicles,
            pedestrians,
        };
        let viewer = roster.viewer();
        let mut foot_expiry = None;
        match self.mode {
            GameMode::CaptureTheTrout => self.step_ctt(scan, world, roster, simtext, events),
            GameMode::HotPotato => {
                for p in pedestrians {
                    if let Some(a) = roster.find(p.id) {
                        for b in roster
                            .iter()
                            .filter(|b| b.foot.is_none() || b.car.id > p.id)
                        {
                            if b.touches_pedestrian(*p) {
                                self.pass_potato(a, b, simtext, events);
                            }
                        }
                    }
                }
                if let Some(id) = self.step_hot_potato(dt, scan, roster, simtext, events) {
                    if pedestrians.iter().any(|p| p.id == id) {
                        foot_expiry = Some(id);
                    } else if let Some(v) = vehicles.iter_mut().find(|v| v.id == id) {
                        v.destroy();
                        v.potato_blast = !self.remote_cars.contains(&id);
                    }
                }
            }
            GameMode::Race => self.step_race(world, vehicles, events),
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
                    .filter(|r| !r.disconnected)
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
                    .filter(|r| !r.disconnected)
                    .max_by_key(|r| r.cash)
                    .map(|r| format!("{} (${})", r.player_name, r.cash))
                    .unwrap_or_else(|| "None".into());
                self.status_banner = format!("Scored Salvage | Leader: {leader}");
            }
        }
        // A guest is told the result: its points may be a moment old (0x10043ca5).
        let judged = (!self.remote_fuse)
            .then(|| self.match_result(limit))
            .flatten();
        if let Some(end) = judged {
            self.match_over = true;
            self.status_banner = self.result_line(&end, viewer, simtext);
            self.result = Some(end);
            events.push(SimEvent::FeedMessage(self.status_banner.clone()));
        }
        if !self.match_over && self.time_limit_sec > 0. && !self.time_expired() {
            let rem = (self.time_limit_sec - self.match_time) as u32;
            self.status_banner =
                format!("[{:02}:{:02}] {}", rem / 60, rem % 60, self.status_banner);
        }
        if self.match_over {
            self.match_exit_deadline =
                Some((self.match_ticks + 20. * Self::TICKS_PER_SECOND) / Self::TICKS_PER_SECOND);
        }
        foot_expiry
    }

    fn step_ctt(
        &mut self,
        scan: bool,
        world: &SimWorld,
        roster: Roster<'_>,
        simtext: Option<&SimTextTable>,
        events: &mut Vec<SimEvent>,
    ) {
        self.note_dead_carriers(roster);
        // 0x10078100: every machine decides about its own car, so a quiet line costs no trout.
        let reported = std::mem::take(&mut self.reported_bases);
        let reaches = |v: Actor<'_>, base: &TroutZone| {
            v.touches(base) || reported.contains(&(v.car.id, base.team))
        };
        let (dead, now) = (&self.dead_carriers, self.match_ticks);
        let mut carried_by_team: Vec<(u32, usize)> = Vec::new();
        for (ti, trout) in self.trouts.iter_mut().enumerate() {
            if let Some(cid) = trout.carrier_vehicle_id {
                let former = roster.find(cid);
                if Self::awaits_killer(dead, cid, now) {
                    continue;
                }
                // Somebody who changed to the trout's own team can neither score nor return it.
                if let Some(carrier) = former.filter(|v| v.active() && v.team() != trout.team) {
                    trout.position = carrier.mount();
                    trout.at_home = false;
                    carried_by_team.push((cid, ti));
                    continue;
                }
                trout.retire(former.map(Actor::mount), self.objective_elapsed);
                if let Some(former) = former {
                    events.push(SimEvent::HelperMessage(format!(
                        "{} dropped {}'s trout!",
                        former.car.driver_name,
                        Self::team_name(trout.team)
                    )));
                }
            }
            // A retired CTFF cannot be touched. The host restores it
            // only with a matching team participant and base (0x10031760).
            if !trout.at_home {
                if !scan
                    || !roster
                        .iter()
                        .any(|v| v.team() == trout.team && (v.car.occupied || v.foot.is_some()))
                {
                    trout.dropped_timer = OBJECTIVE_INTERVAL - self.objective_elapsed as f32;
                    continue;
                }
                trout.position = trout.home_pos;
                trout.at_home = true;
                trout.dropped_timer = 0.;
                events.push(SimEvent::HelperMessage(format!(
                    "{}'s trout returned home!",
                    Self::team_name(trout.team)
                )));
            }
            // Somebody waiting to respawn still has a car here, so their flag stays.
            if scan && !roster.iter().any(|v| v.team() == trout.team) {
                trout.at_home = false;
                continue;
            }
            let Some(base) = world.trout_zones.iter().find(|z| z.team == trout.team) else {
                continue;
            };
            for v in roster.iter() {
                if !v.active() || v.team() < 1 || v.team() == trout.team {
                    continue;
                }
                if reaches(v, base) {
                    if v.car.id == 1 {
                        self.base_touch = Some((base.team, now));
                    }
                    trout.carrier_vehicle_id = Some(v.car.id);
                    trout.position = v.mount();
                    trout.at_home = false;
                    let line = simtext
                        .and_then(|t| {
                            messages::trout(
                                t,
                                TroutAction::Take,
                                trout.team,
                                v.car,
                                roster.viewer(),
                                None,
                            )
                        })
                        .unwrap_or_else(|| {
                            format!(
                                "{} has taken {}'s trout!",
                                v.car.driver_name,
                                Self::team_name(trout.team)
                            )
                        });
                    events.push(SimEvent::FeedMessage(line));
                    break;
                }
            }
        }

        for (cid, ti) in carried_by_team {
            let Some(carrier) = roster.find(cid) else {
                continue;
            };
            let own_base = world.trout_zones.iter().find(|z| z.team == carrier.team());
            if let Some(base) = own_base.filter(|base| reaches(carrier, base)) {
                let own_trout_home = self
                    .trouts
                    .iter()
                    .find(|t| t.team == carrier.team())
                    .is_some_and(|t| t.at_home);
                if !own_trout_home {
                    continue;
                }
                if cid == 1 {
                    self.base_touch = Some((base.team, now));
                }
                let scored_team = self.trouts[ti].team;
                // The catch callback retires the flag at 0x100782f9.
                self.trouts[ti].retire(None, self.objective_elapsed);
                let idx = (carrier.team() as usize).min(4);
                self.team_scores[idx] += i32::from(!self.match_over);
                if !self.match_over
                    && let Some(r) = self.scores.iter_mut().find(|r| r.vehicle_id == cid)
                {
                    // Exact DLL 0x10043e30: CTF catch scores +1
                    r.catches += 1;
                    r.score += 1;
                }
                let line = simtext
                    .and_then(|t| {
                        messages::trout(
                            t,
                            TroutAction::Score,
                            scored_team,
                            carrier.car,
                            roster.viewer(),
                            None,
                        )
                    })
                    .unwrap_or_else(|| {
                        format!(
                            "{} has scored with {}'s trout!",
                            carrier.car.driver_name,
                            Self::team_name(scored_team)
                        )
                    });
                events.push(SimEvent::FeedMessage(line));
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
        scan: bool,
        roster: Roster<'_>,
        simtext: Option<&SimTextTable>,
        events: &mut Vec<SimEvent>,
    ) -> Option<u32> {
        self.note_dead_carriers(roster);
        let potato = self.potato.as_mut()?;
        let mut expired = None;
        potato.giveback_timers.retain(|_, time| {
            *time -= dt;
            *time > 0.
        });
        potato.hold_target(roster.cars, dt);
        let holder = potato
            .carrier_vehicle_id
            .and_then(|id| roster.find(id))
            .filter(|a| a.active());
        if let Some(victim) = holder {
            potato.position = victim.mount();
            potato.timer = (potato.timer - dt).max(0.);
            if potato.timer <= 0. && !self.remote_fuse {
                let cid = victim.car.id;
                expired = Some(cid);
                events.push(SimEvent::PotatoDetonated { vehicle_id: cid });
                events.push(SimEvent::VehicleDestroyed {
                    target_id: cid,
                    attacker_id: None,
                    position: victim.position(),
                    message: match simtext {
                        Some(table) if roster.viewer().is_some_and(|(id, _)| id == cid) => {
                            messages::entry(table, 134).into()
                        }
                        Some(table) => {
                            format!("{} {}", victim.car.driver_name, messages::entry(table, 41))
                        }
                        None => format!("{} held the hot potato too long!", victim.car.driver_name),
                    },
                    on_foot: victim.foot.is_some(),
                });
                for row in &mut self.scores {
                    if row.vehicle_id == cid {
                        row.losses += 1;
                    } else if roster.find(row.vehicle_id).is_some_and(Actor::active) {
                        row.wins += 1;
                    }
                    row.score = row.points(self.mode);
                }
                potato.retire();
            } else {
                // 0x10088aa0..0x10088b0b only advances a live fuse.
                let x = 1. - potato.timer / potato.max_timer;
                potato.spin_rate = ((1. - x * x) * HOT_POTATO_MIN_SPIN_RAD_S
                    + x * x * HOT_POTATO_MAX_SPIN_RAD_S)
                    .min(HOT_POTATO_MAX_SPIN_RAD_S);
                potato.spin_angle =
                    (potato.spin_angle + potato.spin_rate * dt) % std::f32::consts::TAU;
            }
        } else if !(potato.carrier_vehicle_id)
            .is_some_and(|id| Self::awaits_killer(&self.dead_carriers, id, self.match_ticks))
        {
            potato.retire();
        }
        if scan
            && !self.remote_fuse
            && potato.carrier_vehicle_id.is_none()
            && let Some(car) = potato.next_holder(roster, expired)
        {
            potato.timer = potato.max_timer;
            potato.spin_rate = HOT_POTATO_MIN_SPIN_RAD_S;
            potato.assign(car, &mut self.scores, simtext, events);
        }

        let holder_name = potato
            .carrier_vehicle_id
            .and_then(|cid| roster.find(cid))
            .map(|v| v.car.driver_name.as_str())
            .unwrap_or("None");
        self.status_banner = format!(
            "Hot Potato | Holder: {} | BOOM in {:.1}s",
            holder_name, potato.timer
        );
        expired
    }

    fn step_race(
        &mut self,
        world: &SimWorld,
        vehicles: &[VehicleState],
        events: &mut Vec<SimEvent>,
    ) {
        let Some(race) = &mut self.race else {
            return;
        };
        race.clock += crate::FIXED_DT;
        let cp_count = race.checkpoints.len();
        if cp_count == 0 {
            return;
        }
        let goal = match (self.condition_limit, race.total_laps) {
            (0, 0) => String::new(),
            (0, laps) => format!("/{laps}"),
            (limit, _) => format!("/{limit}"),
        };
        for v in vehicles {
            if !v.is_active() || !v.occupied {
                continue;
            }
            if let Some(row) = self.scores.iter_mut().find(|r| r.vehicle_id == v.id) {
                let cp = race.checkpoints[row.next_checkpoint % cp_count];
                let reached = if world.race_finish.is_some()
                    && race.checkpoints.last() == world.race_finish.as_ref()
                {
                    // a01.slc PCs 3790..3834. Both comparisons are strict
                    // 3D tests (0x1000ce42..cee5, 0x1000c88a..c90d).
                    let radius = if row.next_checkpoint + 1 == cp_count {
                        10.
                    } else {
                        30.
                    };
                    v.position.distance_squared(cp) < radius * radius
                } else {
                    // Improvised circuits have no script-defined volumes.
                    (v.position - cp).with_y(0.).length_squared() <= 18. * 18.
                };
                if reached {
                    row.next_checkpoint += 1;
                    race.passed_at.insert(v.id, race.clock);
                    if row.next_checkpoint >= cp_count {
                        row.next_checkpoint = 0;
                        row.laps += 1;
                        row.last_lap_secs = self.match_time - row.lap_start_time;
                        let elapsed = race.completed_lap_secs.entry(v.id).or_default();
                        *elapsed += row.last_lap_secs;
                        row.score = race_score(row.laps, *elapsed);
                        row.lap_start_time = self.match_time;
                        events.push(SimEvent::FeedMessage(format!(
                            "{} completed lap {}{} in {:.1}s",
                            v.driver_name, row.laps, goal, row.last_lap_secs
                        )));
                    }
                }
                let next = race.checkpoints[row.next_checkpoint % cp_count];
                row.to_checkpoint = v.position.distance(next);
            }
        }
        let player_vid = vehicles.iter().find(|v| v.is_player).map(|v| v.id);
        let Some(me) = player_vid
            .and_then(|pid| self.scores.iter().find(|r| r.vehicle_id == pid))
            .or_else(|| self.scores.first())
        else {
            return;
        };
        let p_lap = (me.laps, me.next_checkpoint);
        // A parked map car is no racer.
        let parked = |r: &ScoreRow| {
            (r.score, r.laps, r.next_checkpoint) == (0, 0, 0)
                && vehicles
                    .iter()
                    .any(|v| v.id == r.vehicle_id && !v.occupied && !v.is_player)
        };
        let running = || (self.scores.iter()).filter(|r| !r.disconnected && !parked(r));
        let place = 1 + running().filter(|r| r.race_progress(me).is_gt()).count();
        self.status_banner = format!(
            "Race | Lap {}{} | Checkpoint {}/{} | Place {}/{}",
            p_lap.0 + 1,
            goal,
            p_lap.1 + 1,
            cp_count,
            place,
            running().count().max(place)
        );
    }
}

impl TroutZone {
    // The base contact callback dispatches both flags (0x100761c1..0x10076209).
    // Approximate the touching car with its oriented chassis bounds.
    fn touches(&self, car: &VehicleState) -> bool {
        let local = car.rotation.conjugate() * (self.position - car.position);
        local.distance_squared(local.clamp(car.spec.bbox_min, car.spec.bbox_max))
            <= self.radius * self.radius
    }
}

impl TroutState {
    fn retire(&mut self, position: Option<Vec3>, elapsed: f64) {
        self.carrier_vehicle_id = None;
        self.at_home = false;
        self.dropped_timer = OBJECTIVE_INTERVAL - elapsed as f32;
        if let Some(pos) = position {
            self.position = pos;
        }
    }
}

impl HotPotatoState {
    fn eligible(&self, car: &VehicleState) -> bool {
        car.occupied && car.is_active() && !self.giveback_timers.contains_key(&car.id)
    }

    // 0x10044fb0..0x1004501e requires two eligible records, then
    // chooses the next higher ID or wraps to the lowest.
    fn next_holder<'a>(&self, roster: Roster<'a>, expired: Option<u32>) -> Option<Actor<'a>> {
        let mut eligible = roster.iter().filter(|v| {
            v.active() && Some(v.car.id) != expired && !self.giveback_timers.contains_key(&v.car.id)
        });
        let first = eligible.next()?;
        let second = eligible.next()?;
        [first, second]
            .into_iter()
            .chain(eligible)
            .min_by_key(|v| (Some(v.car.id) <= self.previous_holder, v.car.id))
    }

    fn retire(&mut self) {
        if let Some(id) = self.carrier_vehicle_id.take() {
            self.previous_holder = Some(id);
        }
    }

    fn assign(
        &mut self,
        actor: Actor<'_>,
        scores: &mut [ScoreRow],
        simtext: Option<&SimTextTable>,
        events: &mut Vec<SimEvent>,
    ) {
        let car = actor.car;
        self.carrier_vehicle_id = Some(car.id);
        self.target = None;
        self.position = actor.mount();
        if let Some(row) = scores.iter_mut().find(|r| r.vehicle_id == car.id) {
            row.carries += 1;
        }
        events.push(SimEvent::FeedMessage(format!(
            "{} {}",
            car.driver_name,
            simtext.map_or("has the hot potato!", |t| messages::entry(t, 62))
        )));
    }

    // mpotat.slc PC 3410 / 3472: nearestPotatoTarget returns an
    // eligible recipient. Ignore unoccupied shells and the immune giver.
    pub(super) fn recipient<'a>(
        &self,
        bot: &VehicleState,
        cars: &'a [VehicleState],
    ) -> Option<&'a VehicleState> {
        let held = self
            .target
            .and_then(|(id, _)| cars.iter().find(|v| v.id == id && self.eligible(v)));
        held.or_else(|| self.nearest_recipient(bot, cars))
    }

    // Keep one victim for 5 s, or until it can no longer take the bomb.
    fn hold_target(&mut self, cars: &[VehicleState], dt: f32) {
        self.target = self.target.and_then(|(id, left)| {
            let valid = left > dt && cars.iter().any(|v| v.id == id && self.eligible(v));
            valid.then_some((id, left - dt))
        });
        if self.target.is_none()
            && let Some(holder) = self
                .carrier_vehicle_id
                .and_then(|id| cars.iter().find(|v| v.id == id))
        {
            self.target = self.nearest_recipient(holder, cars).map(|v| (v.id, 5.));
        }
    }

    fn nearest_recipient<'a>(
        &self,
        bot: &VehicleState,
        cars: &'a [VehicleState],
    ) -> Option<&'a VehicleState> {
        cars.iter()
            .filter(|v| v.id != bot.id && self.eligible(v))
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
    let enemies = || {
        all_vehicles.iter().filter(|v| {
            v.id != bot.id
                && v.is_active()
                && v.occupied
                && (v.team == 0 || bot.team == 0 || v.team != bot.team)
        })
    };
    if bot.bot_foe_hold > 0.
        && let Some(held) = enemies().find(|v| Some(v.id) == bot.bot_foe)
    {
        return Some(held);
    }
    enemies().min_by(|a, b| {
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

// mbrawl.slc PC 3501 and mpotat.slc PC 3533 use hpLesser(actor,1,50).
// 0x10010fc0 tests combined HP, including while carrying the potato.
pub(super) fn needs_repair(bot: &VehicleState, mode: GameMode) -> bool {
    match mode {
        // 0x10007450: Scored and Kill Fest share one script, which repairs at half.
        GameMode::KillFest | GameMode::Scored | GameMode::HotPotato => {
            bot.condition_fraction() < 0.5
        }
        _ => bot.condition_fraction() < 0.35 || bot.armor < 0.35 * bot.spec.max_armor,
    }
}

fn nearest_pad(from: Vec3, world: &SimWorld) -> Option<Vec3> {
    world.regen_pads.iter().map(|p| p.position).min_by(|a, b| {
        a.distance_squared(from)
            .total_cmp(&b.distance_squared(from))
    })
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

    if multiplayer
        && needs_repair(bot, mode.mode)
        && bot.bot_repair >= 0.
        && !world.regen_pads.is_empty()
        && !mode
            .trouts
            .iter()
            .any(|t| t.carrier_vehicle_id == Some(bot.id))
    {
        goal = bot.bot_pad.or_else(|| nearest_pad(bot.position, world));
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
                    } else {
                        // B3: pick nearest enemy trout NOT already carried by a teammate (never ram allies!)
                        let enemy_trout = mode
                            .trouts
                            .iter()
                            .filter(|t| {
                                t.team != bot.team
                                    && (t.at_home || t.carrier_vehicle_id.is_some())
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
                    }) && p
                        .recipient(carrier, all_vehicles)
                        .is_some_and(|v| v.id == bot.id)
                    {
                        // Only the holder's target runs, to the nearest pad (mpotat.slc PC 3497).
                        // Without one (m08) it attacks like the others (PC 3631).
                        // Nor does it run before an enemy came near (PC 3463).
                        if let Some(pad) =
                            nearest_pad(bot.position, world).filter(|_| bot.bot_foe_near)
                        {
                            goal = Some(crate::ai::evade_goal(bot, pad, carrier));
                        } else {
                            goal = nearest_enemy.map(|v| v.position);
                            allow_fire_at_goal = true;
                        }
                    } else {
                        goal = nearest_enemy.map(|v| v.position);
                        allow_fire_at_goal = true;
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
        toggle_engine: false,
        ..Default::default()
    }
}

/// The animated cash amount in the Scored HUD. Color is packed AARRGGBB.
#[derive(Clone, Debug, PartialEq)]
pub struct SalvageHud {
    pub label: String,
    pub amount: String,
    pub argb: u32,
}

impl crate::SimSession {
    // USER's score retains fractions. Network snapshots and cheats can
    // replace the integer row without passing through score_solo_cash.
    fn user_cash(&self) -> f32 {
        let row = self
            .mode_runtime
            .scores
            .iter()
            .find(|r| r.vehicle_id == 1)
            .map_or(0, |r| r.cash);
        if self.solo_cash.balance as i64 as i32 == row {
            self.solo_cash.balance
        } else {
            row as f32
        }
    }

    pub(crate) fn step_score_hud(&mut self, before: f32, dt: f32) {
        let mode = &self.mode_runtime;
        self.score_ticker = None;
        if self.mission_runtime.is_none()
            && !mode.match_over
            && (before / 30.).floor() < (mode.match_time / 30.).floor()
            && let Some(table) = self.simtext.as_ref()
        {
            let line = crate::messages::score_ticker(table, mode, self.user_cash());
            if !line.is_empty() {
                self.score_ticker = Some(line);
            }
        }
        if !self.kills_pay() {
            return;
        }
        let carried = self.carried_cash();
        let target = (carried + self.user_cash()).max(0.);
        let cash = &mut self.solo_cash;
        let dt = dt.min(0.1);
        let displayed = cash.displayed_cash.unwrap_or(carried);
        let diff = target - displayed;
        if diff == 0. {
            if let Some(time) = &mut cash.settled {
                *time += dt;
                if *time > 2.4 {
                    cash.settled = None;
                }
            }
        } else if diff.abs() < 0.01 {
            cash.displayed_cash = Some(target);
            cash.settled = Some(0.);
        } else {
            cash.displayed_cash =
                Some((f64::from(displayed) + f64::from(diff) * f64::from(dt) * 5.) as f32);
        }
    }

    /// Sample every render frame. Returns None once the TOTAL has faded.
    pub fn salvage_hud(&self) -> Option<SalvageHud> {
        if !self.kills_pay() {
            return None;
        }
        let table = self.simtext.as_ref()?;
        let carried = self.carried_cash();
        let displayed = self.solo_cash.displayed_cash.unwrap_or(carried);
        let target = (carried + self.user_cash()).max(0.);
        let (id, argb) = if target > displayed {
            (137, 0xff60ff90)
        } else if target < displayed {
            (138, 0xffff4040)
        } else {
            let fade = (-1.25 * self.solo_cash.settled?).exp();
            if fade < 0.15 {
                return None;
            }
            // 0x10140490 adds 1.5 * 2^20 and takes the low word of the
            // high dword of the double. For these channels this truncates.
            let channel = (255. * f64::from(fade)) as u32;
            (139, channel * 0x01010101)
        };
        Some(SalvageHud {
            label: crate::messages::entry(table, id).to_owned(),
            amount: format!("${displayed:.2}"),
            argb,
        })
    }
}
