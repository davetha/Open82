//! Deterministic `.slc` mission bytecode interpreter (`i82sim.unpacked.dll` `0x1000e290..0x1000e873`).

use crate::pedestrian::{ControlMode, PedAnimState, PedestrianState, RemotePedestrian};
use crate::world::BreakableProp;
use crate::{Projectile, SimEvent, SimWorld, VehicleState, WeaponCatalog, WeaponSlot};
use glam::{Quat, Vec2, Vec3};
use i82_formats::slc::{ObxObjectives, SlcOpcode, SlcScript};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

mod camera;
use camera::SceneCamera;

// Recorded pairs only. In particular, an x-only clip does not imply an a variant.
const VO_PAIRS: [&str; 35] = [
    "an001a05", "an004a16", "an005a01", "an008a01", "an008a11", "an008a20", "an012a07", "an012a13",
    "an012a15", "an014a00", "an016a02", "an017a01", "an017a03", "an017a05", "an017a10", "an020a04",
    "an021a00", "an021a01", "an021a04", "an021a14", "an023a06", "an023a11", "an025a06", "an103a02",
    "an103a05", "an103a10", "an114a06", "an114a13", "an116a01", "an116a03", "an116a06", "an123a04",
    "an124a04", "ep006a01", "gntaua63",
];

/// Resolve an SLC voice token against the shipped VO directory (0x10008eae).
pub fn resolve_profanity_vo_clip(name: &str, profanity_vo: bool) -> String {
    let mut clip = name.to_owned();
    if profanity_vo && matches!(name.as_bytes().get(5), Some(b'a' | b'A')) {
        let lower = name.to_ascii_lowercase();
        let stem = lower.strip_suffix(".wav").unwrap_or(&lower);
        if VO_PAIRS.binary_search(&stem).is_ok() {
            clip.replace_range(5..6, "x");
        }
    }
    clip
}

const MAX_STEPS_PER_THREAD_TICK: usize = 1000;
const TIMER_TICKS_PER_SEC: f32 = 10.0;
const DEFAULT_CB_CLIP_SECS: f32 = 1.6;
/// A line whose length the host never reports must not hold up the mission for ever.
const HOST_VOICE_TIMEOUT: f32 = 12.;
const REGEN_NAMES: [&str; 8] = [
    "regen1", "regen2", "regen3", "regen4", "regen5", "regen6", "regen7", "regen8",
];

#[derive(Debug, Clone, Copy)]
enum StackCell {
    Int(i32),
    GlobalRef(usize),
    LocalRef(usize),
}

#[derive(Debug, Clone)]
struct VmThread {
    stack: Vec<StackCell>,
    bp: usize,
    pc: usize,
    cond: bool,
    args: Vec<StackCell>,
    finished: bool,
}

#[derive(Debug, Clone)]
pub enum ActorOrder {
    Sit,
    /// The script's `hide` (order 0x1d at 0x10266338): sit with the engine off and hold fire. The
    /// name misleads: the actor stays in sight and can be hit.
    Hide,
    Goto(Vec3),
    Follow(String),
    Attack(String),
    Guard(Vec3),
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum PathIntent {
    Travel,
    Target(i32),
    Evade(i32),
}

/// Where `goto` joins a path: the nearest point, or the next one if the car is already past it
/// (0x1001b870).
fn path_entry(points: &[[f32; 3]], pos: Vec3) -> usize {
    let flat = |i: usize| Vec3::from_array(points[i]).with_y(0.);
    let pos = pos.with_y(0.);
    let mut nearest = 0;
    for i in 1..points.len() {
        if pos.distance_squared(flat(i)) < pos.distance_squared(flat(nearest)) {
            nearest = i;
        }
    }
    let mut at = nearest;
    loop {
        let here = flat(at);
        let next = (at + 1) % points.len();
        let way = (flat(next) - here).normalize_or_zero();
        if way.dot((pos - here).normalize_or_zero()) <= -0.1 {
            return at;
        }
        at = next;
        if at == nearest {
            return at;
        }
    }
}

/// How a driver takes the points of a path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum PathGait {
    /// Point after point, round and round (0x1001a18b, 0x1001abcf), this near to each.
    Round(f32),
    /// Once, and close to every point (0x1001b667..0x1001b6c8).
    Exact,
    /// A person on foot.
    Walk,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum Route {
    Path {
        path: usize,
        index: usize,
        speed: f32,
        intent: PathIntent,
        gait: PathGait,
    },
    Formation {
        mesh: bool,
        offset: Vec2,
        target: i32,
    },
    Ram,
    /// Straight to a place, at a speed from the script (0x1000da38).
    Direct {
        speed: f32,
    },
}

/// Stationary BUNK actors have script handles but do not enter the driving AI.
#[derive(Debug, Clone)]
pub struct Artillery {
    pub position: Vec3,
    pub enabled: bool,
    pub rate: f32,
    pub speed: f32,
    pub skill: f32,
    pub offset: Vec3,
    guard_target: Option<usize>,
    shooter: VehicleState,
    weapons: Vec<WeaponSlot>,
    slew: Vec2,
    burst_end: f32,
    next_burst: f32,
    /// What is left of each laser's own burst.
    /// Seconds each weapon still fires by its own decision.
    held: Vec<f32>,
    /// Thirtieths of a second until the guns may decide again.
    dice: f32,
    rng: u32,
}

/// All mounts share the controller's slew error. Each launch then accounts
/// for its own muzzle, flight speed and (for a hitscan laser) zero flight time.
pub(crate) struct ArtilleryAim {
    point: Vec3,
    velocity: Vec3,
    error: Quat,
}

impl ArtilleryAim {
    pub(crate) fn apply(&self, shot: &mut Projectile) {
        let delta = self.point - shot.position;
        let speed = shot.velocity.length();
        let mut direction = delta.normalize_or(Vec3::Z);
        if !matches!(
            shot.class,
            crate::WeaponClass::Laser | crate::WeaponClass::Flame
        ) {
            // Match the target's transverse velocity. The remaining projectile
            // speed closes the distance along the initial sight line.
            let lateral = self.velocity - direction * self.velocity.dot(direction);
            let closing = (speed * speed - lateral.length_squared()).max(0.).sqrt();
            direction = (direction * closing + lateral).normalize_or(direction);
        }
        shot.velocity = self.error * direction * speed;
    }
}

impl Artillery {
    fn retire(&mut self, world: &mut SimWorld) {
        self.enabled = false;
        self.guard_target = None;
        self.burst_end = 0.;
        world.bunker_colliders.remove(&self.owner_id());
    }

    pub fn is_dead(&self) -> bool {
        self.shooter.destroyed
    }

    pub fn owner_id(&self) -> u32 {
        self.shooter.id
    }

    // Keep aim noise independent of the VM's rand instruction and other guns.
    fn random(&mut self, modulus: u32) -> f32 {
        self.rng = self.rng.wrapping_mul(214013).wrapping_add(2531011);
        (((self.rng >> 16) & 0x7fff) % modulus) as f32 * 0.001
    }

    fn pivot(&self) -> Vec3 {
        self.position + Vec3::Y * self.shooter.spec.mount_local("Left", false).y
    }

    fn track(&mut self, target: Vec3, now: f32, dt: f32) -> bool {
        use std::f32::consts::{FRAC_PI_2, PI, TAU};
        // 0x100502a3..0x10050554: tracking error scales with the
        // previous axis movement. Speed controls traverse, not ballistics.
        let dir = (target - self.pivot()).normalize_or(Vec3::Z);
        let yaw = dir.x.atan2(dir.z);
        let pitch = dir.y.clamp(-1., 1.).asin();
        let mut error = Vec2::new(
            (yaw - self.shooter.yaw + PI).rem_euclid(TAU) - PI,
            pitch - self.shooter.pitch,
        );
        let noise = Vec2::new(
            0.3 * (1.0 - self.random(2000)),
            0.15 * (1.0 - self.random(2000)),
        );
        error += noise * self.slew * (1.0 - self.skill);
        let step = FRAC_PI_2 * dt;
        let limit = Vec2::splat(step * self.speed.max(0.0));
        let movement = error.clamp(-limit, limit);
        self.slew = movement.abs() / step.max(f32::EPSILON);
        self.shooter.yaw += movement.x;
        let pitch_limit = 20_f32.to_radians(); // +0x524/+0x528 at 0x1004c2c6
        self.shooter.pitch = (self.shooter.pitch + movement.y).clamp(-pitch_limit, pitch_limit);
        self.shooter.rotation =
            Quat::from_rotation_y(self.shooter.yaw) * Quat::from_rotation_x(-self.shooter.pitch);
        // 0x100505b9..0x100507a7: burst window and start of next burst.
        if now > self.next_burst && (error - movement).length_squared() < 0.25 {
            self.burst_end = now + 2.0 + self.random(1000);
            self.next_burst =
                self.burst_end + 1.0 + 5.0 * (1.1 - self.rate) * (1.0 + self.random(1000));
        }
        now < self.burst_end
    }
}

#[derive(Debug, Clone)]
pub enum MissionAction {
    /// The line of the last objective goes (0x1000aa00 writes an empty one).
    NoticeCleared,
    ObjectiveRevealed {
        index: usize,
        text: String,
    },
    ObjectiveCompleted {
        index: usize,
        text: String,
    },
    PlayVoiceOver {
        clip: String,
    },
    StopVoice,
    TriggerGate {
        name: String,
    },
    /// 0x10010949: moving the player ends every shot and hazard from before.
    ClearShots,
    DestroyActor {
        name: String,
    },
    DestroyBuilding {
        prop_id: u32,
    },
    TeleportActor {
        name: String,
        position: Vec3,
        yaw: f32,
        speed: f32,
    },
    SetActorHp {
        name: String,
        hp_frac: f32,
    },
    ObjectSound {
        sound: String,
        position: Vec3,
    },
    SetLars {
        shooter: usize,
        point: Vec3,
    },
    FireLars {
        shooter: usize,
        target: Option<(Vec3, Vec3)>,
    },
    MissionAnnounced(String),
    MissionSuccess,
    MissionFailed {
        quip: Option<String>,
    },
}

pub struct MissionWorldView<'a> {
    pub vehicles: &'a mut [VehicleState],
    pub world: &'a SimWorld,
    pub pedestrian: &'a mut PedestrianState,
    pub control: &'a mut ControlMode,
    pub sim_time: f32,
    pub difficulty: crate::AiSkill,
    pub any_keypress: bool,
    pub potato: Option<&'a crate::modes::HotPotatoState>,
    pub recent_attacks: &'a [(String, String, bool)],
}

#[derive(Debug, Clone, Copy)]
enum BeaconTarget {
    Actor(i32),
    Point(Vec3),
}

#[derive(Debug, Clone, Copy)]
struct ShotSource {
    actor: i32,
    team: i32,
}

/// Presentation requests retained for a host without running an audio or camera device.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MissionPresentation {
    pub camera_fov_degrees: Option<f32>,
    pub notification: Option<usize>,
    pub music_track: Option<i32>,
    pub music_paused: bool,
    pub animations: BTreeMap<i32, (i32, i32)>,
}

// The three controller timestamps are independent. A typed read leaves
// the aggregate intact, even if the other type was never recorded.
#[derive(Debug, Default, Clone)]
struct AttackFlags {
    shot: bool,
    ram: bool,
    attacked: bool,
}

// 0x10026ba0..0x10026bf3 read these independently of the timestamps.
// Keep the last writer for each field, even after an is* consumes a hit.
#[derive(Debug, Default, Clone)]
struct AttackSources {
    shot: Option<i32>,
    ram: Option<i32>,
    attacked: Option<i32>,
}

#[derive(Debug, Clone)]
pub struct MissionRuntime {
    attack_sources: BTreeMap<i32, AttackSources>,
    regen_available: [bool; 8],
    attacks: [BTreeMap<i32, AttackFlags>; 2],
    pub(crate) at_follow: BTreeSet<u32>,
    script: SlcScript,
    objectives: ObxObjectives,
    /// The objectives with the line breaks of the file, for the list beside the map.
    objective_lines: Vec<String>,
    failure_text: Vec<String>,
    notifications: Vec<String>,
    globals: Vec<i32>,
    threads: Vec<VmThread>,
    active_objectives: BTreeSet<usize>,
    /// What was still to do when the mission was lost. It stays on the map (0x1000beca).
    lost_objectives: BTreeSet<usize>,
    completed_objectives: BTreeSet<usize>,
    pub presentation: MissionPresentation,
    aggression: HashMap<i32, i32>,
    actor_orders: HashMap<String, ActorOrder>,
    routes: HashMap<String, Route>,
    invincible_actors: BTreeSet<String>,
    // Only the revealing thread can supply a fallback navigation target.
    objective_owners: HashMap<usize, usize>,
    objective_targets: HashMap<usize, &'static [&'static str]>,
    beacons: HashMap<usize, BeaconTarget>,
    active_beacon: Option<Vec3>,
    deferred_skip: bool,
    camera_depth: usize,
    player_route_cancelled: bool,
    // Point, speed, and whether to follow the road mesh there (goto, not exactPath).
    pub(crate) player_route: Option<(Vec3, f32, bool)>,
    pending_exits: BTreeMap<i32, u32>,
    pub(crate) user_team: Option<i32>,
    driver_teams: HashMap<i32, i32>,
    // The pedestrian ACTR survives boarding independently of the chassis.
    controlled_drivers: BTreeSet<i32>,
    // Keep script identity separate from the network's chassis IDs.
    projectile_sources: HashMap<u64, ShotSource>,
    hit_sources: HashMap<usize, ShotSource>,
    user_hits: Vec<(u32, ShotSource)>,
    respawn_victim: Option<(u32, usize, String)>,
    pub(crate) team_updates: BTreeMap<u32, i32>,
    /// The host shows scripted scenes: cameras take their real time, speech its real length,
    /// and the player has no control meanwhile. Headless sessions skip all of that.
    presented: bool,
    scene_camera: SceneCamera,
    voices: VecDeque<String>,
    voice_playing: bool,
    camera_callbacks: bool,
    camera_command: Option<(usize, usize, Vec<i32>)>,
    camera_issued: bool,
    camera_generation: u64,
    pending_camera: Option<u64>,
    artillery: BTreeMap<i32, Artillery>,
    pedestrians: BTreeMap<i32, PedestrianState>,
    /// Each actor's own body, from the map's `File` or `Driver` line.
    models: HashMap<i32, String>,
    /// Who each guarding driver guards, so that the post moves along with them.
    guarding: HashMap<String, i32>,
    /// Route ends already reported to the script, until the next order.
    arrivals_read: BTreeSet<String>,
    /// Ends of paths nobody asked about yet.
    path_ends: BTreeSet<String>,
    foot_shots: Vec<(u32, Vec3, Vec3)>,
    next_walker: i32,
    pub(crate) freeze_actors: bool,
    placements: HashMap<i32, (Vec3, Quat)>,
    /// Told to attack without shooting: PED_RAM (0x10023600) holds the trigger off.
    foot_ram: HashSet<String>,
    pub(crate) lars_points: HashMap<(u32, usize), Vec3>,
    cb_remaining_secs: f32,
    rng_state: u32,
    ending: Option<MissionEnding>,
    pub(crate) result_labels: [String; 2],
}

#[derive(Debug, Clone)]
struct MissionEnding {
    deadline: f32,
    succeeded: bool,
    quip: Option<String>,
    locked: bool,
}

// Mission people borrow the online peers' drawing and hit tests. This bit keeps their
// ids apart from cars, which count up from 1, and bunkers, which use the top bit.
const PERSON: u32 = 0x4000_0000;
const FOOT_STANDOFF: f32 = 5.;

pub(crate) fn person_id(id: i32) -> u32 {
    PERSON | id as u32
}

pub(crate) fn is_person(id: u32) -> bool {
    id & 0xc000_0000 == PERSON
}

fn body_model(stf: &str) -> String {
    let stem = stf.trim().to_ascii_lowercase();
    format!("{}.sbx", stem.strip_suffix(".stf").unwrap_or(&stem))
}

impl MissionRuntime {
    /// Lost Feature: the meeting in t16 jumps over five finished shots and their lines.
    /// Going on with the next one brings them back. Returns whether anything was changed.
    pub fn restore_cut_scenes(&mut self, level: &str) -> bool {
        const SKIP: (usize, i32, i32) = (4927, 5181, 5007);
        let level = level.to_ascii_lowercase();
        if level.trim_end_matches(".msa") != "t16" {
            return false;
        }
        match self.script.instructions.get_mut(SKIP.0) {
            Some(jump) if jump.opcode == SlcOpcode::Jump as i32 && jump.arg == SKIP.1 => {
                jump.arg = SKIP.2;
                true
            }
            _ => false,
        }
    }

    pub fn new(script: SlcScript, objectives: ObxObjectives) -> Self {
        let globals = script.globals.clone();
        let mut threads = Vec::with_capacity(script.threads.len());
        for init in &script.threads {
            let n_params = (init.param_count as usize).min(init.initial_slots.len());
            let mut stack = Vec::with_capacity(n_params + 16);
            for &slot_val in &init.initial_slots[..n_params] {
                if let Ok(gidx) = usize::try_from(slot_val)
                    && gidx < globals.len()
                {
                    stack.push(StackCell::GlobalRef(gidx));
                } else {
                    stack.push(StackCell::Int(slot_val));
                }
            }
            stack.push(StackCell::Int(0));
            let bp = stack.len();
            stack.push(StackCell::Int(init.initial_pc as i32));
            threads.push(VmThread {
                stack,
                bp,
                pc: init.initial_pc as usize,
                cond: false,
                args: Vec::with_capacity(16),
                finished: false,
            });
        }
        Self {
            script,
            objectives,
            failure_text: Vec::new(),
            notifications: Vec::new(),
            globals,
            threads,
            objective_lines: Vec::new(),
            active_objectives: BTreeSet::new(),
            lost_objectives: BTreeSet::new(),
            completed_objectives: BTreeSet::new(),
            presentation: MissionPresentation::default(),
            aggression: HashMap::new(),
            actor_orders: HashMap::new(),
            attacks: Default::default(),
            attack_sources: BTreeMap::new(),
            regen_available: [false; 8],
            at_follow: BTreeSet::new(),
            routes: HashMap::new(),
            invincible_actors: BTreeSet::new(),
            objective_owners: HashMap::new(),
            objective_targets: HashMap::new(),
            beacons: HashMap::new(),
            active_beacon: None,
            deferred_skip: false,
            camera_depth: 0,
            player_route_cancelled: false,
            player_route: None,
            pending_exits: BTreeMap::new(),
            user_team: None,
            driver_teams: HashMap::new(),
            controlled_drivers: BTreeSet::new(),
            projectile_sources: HashMap::new(),
            hit_sources: HashMap::new(),
            user_hits: Vec::new(),
            respawn_victim: None,
            team_updates: BTreeMap::new(),
            presented: false,
            scene_camera: SceneCamera::default(),
            voices: VecDeque::new(),
            voice_playing: false,
            camera_callbacks: false,
            camera_command: None,
            camera_issued: false,
            camera_generation: 0,
            pending_camera: None,
            artillery: BTreeMap::new(),
            pedestrians: BTreeMap::new(),
            models: HashMap::new(),
            guarding: HashMap::new(),
            arrivals_read: BTreeSet::new(),
            path_ends: BTreeSet::new(),
            foot_shots: Vec::new(),
            next_walker: 0,
            freeze_actors: false,
            placements: HashMap::new(),
            foot_ram: HashSet::new(),
            lars_points: HashMap::new(),
            cb_remaining_secs: 0.0,
            rng_state: 0x51a7_1982,
            ending: None,
            // Archive-backed sessions replace these standalone VM fallbacks.
            result_labels: ["MISSION FAILED".into(), "MISSION ACCOMPLISHED!".into()],
        }
    }

    // The formats crate exposes a compact display list. The VM needs the
    // two separate one-based tables, including empty objective rows
    // (0x1014cb61, 0x1014d050 and 0x1014d0b0).
    pub(crate) fn load_objective_rows(&mut self, text: &str) {
        let cleaned = text
            .lines()
            .map(|line| line.split("//").next().unwrap_or_default())
            .collect::<Vec<_>>()
            .join("\n");
        self.objectives.color = ObxObjectives::parse(text).color;
        let normalize = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        for section in cleaned.split('}') {
            let Some((header, body)) = section.split_once('{') else {
                continue;
            };
            let notify = header.trim().eq_ignore_ascii_case("Notify_Data");
            if !notify && !header.trim().eq_ignore_ascii_case("Objective_Data") {
                continue;
            }
            for row in body.split("Objective:").skip(1) {
                let mut fields = row.split('"').skip(1).step_by(2);
                let Some(label) = fields.next() else { continue };
                if notify {
                    self.notifications.push(normalize(label));
                } else {
                    self.objectives.objectives.push(normalize(label));
                    let lines: Vec<_> = label.trim().lines().map(normalize).collect();
                    self.objective_lines.push(lines.join("\n"));
                    self.failure_text
                        .push(normalize(fields.next().unwrap_or_default()));
                }
            }
        }
    }

    pub fn notification_text(&self) -> Option<&str> {
        self.notifications
            .get(self.presentation.notification?.checked_sub(1)?)
            .map(String::as_str)
    }

    pub(crate) fn bind_arena(
        &mut self,
        level: &str,
        msa: &i82_formats::ascii::MsaLevel,
        vfs: &dyn i82_vfs::VfsProvider,
        catalog: &WeaponCatalog,
    ) {
        self.user_team = msa.user.as_ref().map(|user| user.team);
        // OBX supplies the objective number and description, but no object
        // reference. Use explicit placement names for early reveals. Resolve
        // each handle again on every tick as drivers and vehicles move.
        match level {
            // The first two tape prompts share a single parked car.
            "a01" => {
                self.objective_targets.insert(1, &["USERcar"]);
                self.objective_targets.insert(2, &["USERcar"]);
            }
            "t04" => {
                self.objective_targets.insert(1, &["skye"]);
            }
            // t17 checks ALEXUFO at 4856 and completes objective 1
            // after the ALEXCHOP death test at 4941.
            "t17" => {
                self.objective_targets.insert(1, &["ALEXUFO", "ALEXCHOP"]);
            }
            "t25" => {
                self.objective_targets.insert(1, &["ronny"]);
            }
            "t09" => {
                self.objective_targets
                    .insert(1, &["Bridge11", "Bridge12", "Bridge13", "Bridge14"]);
                self.objective_targets
                    .insert(2, &["support1", "support2", "support3", "support4"]);
                self.objective_targets.insert(4, &["PTower", "PTower2"]);
            }
            "t14" => {
                self.objective_targets.insert(1, &["tower"]);
            }
            _ => {}
        }
        let mut loadouts = HashMap::new();
        for (placement, obj) in msa.objects.iter().enumerate() {
            let file = obj.file.to_ascii_lowercase();
            if let Some(stf) = obj.driver.as_deref()
                && let Some(id) = obj.driver_id.as_deref().and_then(|n| self.object_id(n))
            {
                self.models.insert(id, body_model(stf));
            }
            if !file.ends_with(".vdf")
                && let Some(id) = self.object_id(&obj.name)
            {
                let position = Vec3::from_array(obj.position);
                self.placements
                    .insert(id, (position, crate::placement_rotation(obj)));
                if file.ends_with(".stf")
                    && vfs
                        .read_bytes(&file)
                        .is_ok_and(|bytes| bytes.starts_with(b"Pedestrian_Object"))
                {
                    self.models.insert(id, body_model(&file));
                    self.pedestrians.insert(
                        id,
                        PedestrianState {
                            position,
                            driver_team: Some(obj.team),
                            yaw: crate::placement_rotation(obj)
                                .to_euler(glam::EulerRot::YXZ)
                                .0,
                            ..Default::default()
                        },
                    );
                }
            }
            if file.ends_with(".vdf")
                && let Some(driver) = &obj.driver_id
                && let Some(id) = self
                    .script
                    .objects
                    .iter()
                    .position(|n| n.eq_ignore_ascii_case(driver))
            {
                // Trip actors awaiting their first command must not fall through
                // to free-for-all AI (t14 goons would attack their own leader).
                if !file.contains("bnk") {
                    if level.starts_with('t') {
                        self.actor_orders
                            .insert(self.script.objects[id].clone(), ActorOrder::Sit);
                    }
                    continue;
                }
                let (spec, weapons, _, _) = loadouts.entry(file.clone()).or_insert_with(|| {
                    let mut loadout =
                        crate::load_vehicle_spec_and_loadout(&file, vfs, catalog, false);
                    loadout.1.iter_mut().for_each(WeaponSlot::stock_bunker);
                    loadout
                });
                let position = Vec3::from_array(obj.position);
                let mut shooter = VehicleState::spawn(
                    crate::world::bunker_id(placement),
                    obj.team,
                    driver,
                    true,
                    false,
                    spec.clone(),
                    position,
                    crate::placement_rotation(obj),
                );
                shooter.mission_driver = Some(driver.clone());
                // A few bunkers on t14 and t24 share a name, which scripts use for one of them.
                // The others still need a handle to be targeted and destroyed.
                if let Some(other) = self.artillery.remove(&(id as i32)) {
                    self.script.objects.push(format!("@bunker{placement}"));
                    let handle = self.script.objects.len() as i32 - 1;
                    self.artillery.insert(handle, other);
                }
                // 0x1004c39b..0x1004c405 constructor defaults.
                self.artillery.insert(
                    id as i32,
                    Artillery {
                        position,
                        guard_target: None,
                        shooter,
                        weapons: weapons.clone(),
                        enabled: false,
                        rate: 0.5,
                        speed: 1.0,
                        skill: 0.5,
                        offset: Vec3::ZERO,
                        slew: Vec2::ZERO,
                        burst_end: 0.0,
                        held: Vec::new(),
                        dice: 0.,
                        next_burst: 0.0,
                        rng: placement as u32 + 1,
                    },
                );
            }
        }
    }

    pub(crate) fn targetable_bunkers(&self) -> impl Iterator<Item = &VehicleState> + Clone {
        self.artillery.values().map(|gun| &gun.shooter)
    }

    pub(crate) fn bunkers_mut(&mut self) -> impl Iterator<Item = &mut VehicleState> {
        self.artillery.values_mut().map(|gun| &mut gun.shooter)
    }

    pub(crate) fn gun_pivot(&self, owner: u32) -> Option<Vec3> {
        (self.artillery.values())
            .find(|gun| gun.owner_id() == owner)
            .map(Artillery::pivot)
    }

    pub(crate) fn bunker_name(&self, owner: u32) -> Option<&str> {
        self.artillery
            .iter()
            .find(|(_, gun)| gun.owner_id() == owner)
            .map(|(&id, _)| self.script.objects[id as usize].as_str())
    }

    pub(crate) fn protect_teammates(&mut self, team: Option<i32>) -> usize {
        let mut protected = 0;
        for gun in self.artillery.values_mut() {
            if team.is_none() || team == Some(gun.shooter.team) {
                gun.shooter.cheat_invincible = team.is_some() && !gun.shooter.cheat_invincible;
                protected += usize::from(gun.shooter.cheat_invincible);
            }
        }
        for (id, ped) in &mut self.pedestrians {
            if team.is_none() || team == self.driver_teams.get(id).copied().or(ped.driver_team) {
                ped.cheat_invincible = team.is_some() && !ped.cheat_invincible;
                protected += usize::from(ped.cheat_invincible);
            }
        }
        protected
    }

    pub(crate) fn bunker_shooter(&self, owner: u32) -> Option<&VehicleState> {
        self.artillery
            .values()
            .find(|gun| gun.owner_id() == owner)
            .map(|gun| &gun.shooter)
    }

    pub(crate) fn bunker_visual_states(&self) -> Vec<(u32, [f32; 2], bool)> {
        self.artillery
            .values()
            .map(|gun| {
                let aim = [gun.shooter.yaw, gun.shooter.pitch];
                (gun.owner_id() & 0x7fff_ffff, aim, gun.is_dead())
            })
            .collect()
    }

    pub(crate) fn clear_hit_sources(&mut self) {
        self.hit_sources.clear();
        self.user_hits.clear();
        self.respawn_victim = None;
    }

    // The next VM tick can transfer the launcher before a shot lands.
    pub(crate) fn remember_shot(&mut self, shot: &Projectile, vehicles: &[VehicleState]) {
        if !shot.cosmetic
            && !self.projectile_sources.contains_key(&shot.id)
            && let Some(v) = vehicles
                .iter()
                .find(|v| v.id == shot.owner_vehicle_id)
                .or_else(|| self.bunker_shooter(shot.owner_vehicle_id))
            && let Some(actor) = self.object_id(v.mission_attack_source())
        {
            self.projectile_sources.insert(
                shot.id,
                ShotSource {
                    actor,
                    team: v.team,
                },
            );
        }
    }

    // Direct hits on the pedestrian have no chassis hit event. Preserve
    // the firing identity before finish_shot retires the projectile.
    pub(crate) fn hit_user(&mut self, shot: &Projectile, vehicles: &[VehicleState]) {
        self.remember_shot(shot, vehicles);
        if let Some(&source) = self.projectile_sources.get(&shot.id) {
            self.user_hits.push((shot.owner_vehicle_id, source));
        }
    }

    /// People a car threw since the last script step, and that car.
    pub(crate) fn thrown_people(&self) -> impl Iterator<Item = (u32, u32)> {
        (self.pedestrians.iter()).filter_map(|(&id, p)| Some((person_id(id), p.rammed_by?)))
    }

    pub(crate) fn forget_throws(&mut self) {
        for ped in self.pedestrians.values_mut() {
            ped.rammed_by = None;
        }
    }

    pub(crate) fn user_attacker(&self) -> Option<&str> {
        self.actor_name(self.user_hits.last()?.1.actor)
    }

    pub(crate) fn credit_user_death(&mut self, event: usize, attacker: Option<u32>) {
        if let Some(&(owner, source)) = self.user_hits.last()
            && Some(owner) == attacker
        {
            self.hit_sources.insert(event, source);
        }
    }

    // Associate only the events emitted by this projectile. Two rounds
    // from the same chassis can arrive together with different gunners.
    pub(crate) fn finish_shot(&mut self, shot: &Projectile, events: &[SimEvent], first: usize) {
        if let Some(source) = self.projectile_sources.remove(&shot.id) {
            for (index, event) in events.iter().enumerate().skip(first) {
                let attacker = match event {
                    SimEvent::VehicleHit { attacker_id, .. } => Some(*attacker_id),
                    SimEvent::VehicleDestroyed { attacker_id, .. } => *attacker_id,
                    _ => None,
                };
                if attacker == Some(shot.owner_vehicle_id) {
                    self.hit_sources.insert(index, source);
                }
            }
        }
    }

    pub(crate) fn hit_actor(&self, event: usize) -> Option<&str> {
        self.actor_name(self.hit_sources.get(&event)?.actor)
    }

    pub(crate) fn firing_team(&self, event: usize) -> Option<i32> {
        self.hit_sources.get(&event).map(|source| source.team)
    }

    /// Moves every driver on a path to its next point once the current one is near enough.
    fn follow_paths(&mut self, view: &MissionWorldView<'_>) {
        for (actor, route) in std::mem::take(&mut self.routes) {
            let mut route = route;
            if let Route::Path {
                path, index, gait, ..
            } = &mut route
                && let Some(ActorOrder::Goto(_)) = self.actor_orders.get(&actor)
                && let Some(points) = self.script.paths.get(*path).map(|p| &p.points)
                && let Some(&point) = points.get(*index)
                && let Some(id) = self.object_id(&actor)
                && let Some((pos, _)) = self.resolve_actor_pos(id, view)
            {
                let last = *index + 1 == points.len();
                let near2 = match gait {
                    PathGait::Round(reach) => *reach * *reach,
                    PathGait::Exact if last => 100.,
                    PathGait::Exact => 80.,
                    PathGait::Walk => 18. * 18.,
                };
                let off = (pos - Vec3::from_array(point)).with_y(0.);
                if off.length_squared() < near2 {
                    *index += 1;
                    if last {
                        self.path_ends.insert(actor.clone());
                        if let PathGait::Round(_) = gait {
                            *index = 0;
                        }
                    }
                    if let Some(&next) = points.get(*index) {
                        self.actor_orders
                            .insert(actor.clone(), ActorOrder::Goto(Vec3::from_array(next)));
                    }
                }
            }
            self.routes.insert(actor, route);
        }
    }

    fn object_id(&self, name: &str) -> Option<i32> {
        self.script
            .objects
            .iter()
            .position(|n| n.eq_ignore_ascii_case(name))
            .map(|i| i as i32)
    }

    // Like 0x10009720, reuse authored object slots and allocate a stable
    // handle for each other chassis, including repeated "Untitled" cars.
    pub(crate) fn bind_vehicles(&mut self, vehicles: &mut [VehicleState], player_car: &str) {
        for (i, v) in vehicles.iter_mut().enumerate() {
            let name = if i == 0 { player_car } else { &v.driver_name };
            let name = self
                .object_id(name)
                .map(|i| self.script.objects[i as usize].clone())
                .unwrap_or_else(|| {
                    let name = format!("@vehicle{}", v.id);
                    self.script.objects.push(name.clone());
                    name
                });
            v.mission_car = Some(name);
        }
    }

    fn vehicle_index(&self, id: i32, view: &MissionWorldView<'_>) -> Option<usize> {
        let name = self.actor_name(id)?;
        view.vehicles.iter().position(|v| v.matches_actor(name))
    }

    // A dismounted character and the parked chassis have distinct handles.
    fn predicate_car<'a>(
        &'a self,
        id: i32,
        view: &'a MissionWorldView<'_>,
    ) -> Option<&'a VehicleState> {
        if self.pedestrians.contains_key(&id)
            || (*view.control == ControlMode::OnFoot
                && self.actor_name(id)?.eq_ignore_ascii_case("user"))
        {
            return None;
        }
        self.vehicle_index(id, view)
            .map(|i| &view.vehicles[i])
            .or_else(|| self.artillery.get(&id).map(|gun| &gun.shooter))
    }

    fn vehicle_handle(&self, v: &VehicleState) -> Option<i32> {
        self.object_id(v.mission_car.as_deref()?)
    }

    // 0x100111c0..0x10011240. CAR +0xb0 (0x1022d560) reads the
    // linear velocity through 0x10080710 -> 0x10101b50, including Y.
    pub(crate) fn flipped(v: &VehicleState) -> bool {
        v.up().y <= 0. && v.velocity.length_squared() <= 1.
    }

    // 0x10011100 checks the combined health and HaVIK count. The
    // additional seat, access and mechanical tests below are for boarding.
    fn script_drivable(v: &VehicleState) -> bool {
        !v.destroyed && v.condition_fraction() >= 0.15 && v.havik_count() == 0
    }

    fn drivable(v: &VehicleState) -> bool {
        v.is_active() && Self::script_drivable(v) && v.has_forward_drive()
    }

    /// Cars a driver on foot goes for. Somebody at the wheel, a locked door or lying on the roof
    /// does not rule a car out (0x10011080).
    pub(crate) fn usable(v: &VehicleState) -> bool {
        Self::drivable(v) && v.velocity.length_squared() <= 4.
    }

    // The occupied chassis follows the driver (+0x194). On exit the
    // displaced driver retains the team and the chassis becomes neutral.
    fn assign_team(&mut self, car: &mut VehicleState, team: i32) {
        if car.team != team {
            car.team = team;
            self.team_updates.insert(car.id, team);
        }
    }

    // The VM reads this tick's hits after respawn. Earlier hits belong
    // to the parked car or its previous driver, never the incoming USER.
    pub(crate) fn board_respawn(&mut self, car: &mut VehicleState, event_count: usize) {
        self.respawn_victim = Some((car.id, event_count, car.mission_actor().to_owned()));
        self.board_user(car);
    }

    pub(crate) fn pre_respawn_actor(&self, id: u32, index: usize) -> Option<&str> {
        let (victim, end, actor) = self.respawn_victim.as_ref()?;
        (*victim == id && index < *end).then_some(actor)
    }

    pub(crate) fn board_user(&mut self, car: &mut VehicleState) {
        if let Some(team) = self.user_team {
            self.assign_team(car, team);
        }
        car.seat_driver(true, None);
        self.sync_invincibility(car);
    }

    pub(crate) fn release_user(&mut self, car: &mut VehicleState) {
        // 0x100be937..0x100be95f clears the vacated controller when
        // the mission VM exists, after a successful dismount.
        car.script_controlled = false;
        self.assign_team(car, 0);
        self.sync_invincibility(car);
        if let Some(user) = self.object_id("USER") {
            self.pending_exits.remove(&user);
        }
        self.cancel_player_route();
    }

    pub(crate) fn driver_scripted(&self, name: &str) -> bool {
        self.object_id(name).is_some_and(|id| {
            self.controlled_drivers.contains(&id)
                || self
                    .pedestrians
                    .get(&id)
                    .is_some_and(|p| p.script_controlled)
        })
    }

    // PEDO +0x88 leaves a dead actor for isDead, without running either
    // door animation or destroying the chassis.
    pub(crate) fn kill_driver(&mut self, car: &mut VehicleState) {
        if let Some(name) = car.mission_driver.take()
            && let Some(id) = self.object_id(&name)
        {
            self.pending_exits.remove(&id);
            self.controlled_drivers.remove(&id);
            self.driver_teams.insert(id, car.team);
            self.pedestrians.insert(
                id,
                PedestrianState {
                    position: car.position,
                    health: 0.,
                    ..Default::default()
                },
            );
            self.actor_orders.remove(&name);
        }
        car.occupied = false;
        car.driver_dead = true;
        car.script_controlled = false;
        self.assign_team(car, 0);
    }

    pub(crate) fn unseat_driver(
        &mut self,
        v: &mut VehicleState,
        world: &SimWorld,
        forced: bool,
    ) -> bool {
        if !v.occupied {
            return true;
        }
        if let Some(name) = v.mission_driver.as_deref()
            && let Some(id) = self.object_id(name)
        {
            let Some(mut ped) = PedestrianState::exit_car(v, world, forced) else {
                return false;
            };
            self.pending_exits.remove(&id);
            ped.script_controlled = self.controlled_drivers.remove(&id);
            self.driver_teams.insert(id, v.team);
            self.assign_team(v, 0);
            self.pedestrians.insert(id, ped);
            self.actor_orders
                .insert(self.script.objects[id as usize].clone(), ActorOrder::Sit);
        }
        v.mission_driver = None;
        v.script_controlled = false;
        v.occupied = false;
        true
    }

    fn exit_vehicle(&mut self, id: i32, view: &mut MissionWorldView<'_>) {
        if let Some(gun) = self.artillery.get_mut(&id) {
            if gun.shooter.occupied {
                gun.shooter.occupied = false;
                gun.shooter.script_controlled = false;
                gun.enabled = false;
                gun.guard_target = None;
                self.pedestrians.insert(
                    id,
                    PedestrianState::spawn_beside_vehicle(
                        gun.position,
                        gun.shooter.yaw,
                        view.world,
                    ),
                );
            }
            return;
        }
        let Some(i) = self.vehicle_index(id, view) else {
            return;
        };
        let car = &mut view.vehicles[i];
        if !car.occupied || car.destroyed {
            return;
        }
        if car.is_player {
            let Some(ped) = view.pedestrian.dismount(car, view.world, false) else {
                if let Some(user) = self.object_id("USER") {
                    self.pending_exits.insert(user, car.id);
                }
                return;
            };
            self.user_on_foot(car, ped, view.pedestrian, view.control);
        }
        if !self.unseat_driver(car, view.world, false)
            && let Some(driver) = car
                .mission_driver
                .as_deref()
                .and_then(|name| self.object_id(name))
        {
            // exitVehicle may have been addressed to the chassis. Bind
            // the retry to its driver so it cannot eject a new occupant.
            self.pending_exits.insert(driver, car.id);
        }
    }

    /// Whoever sits in the car lands beside it (0x10099e94). False if there is no room.
    fn throw_out(&mut self, i: usize, view: &mut MissionWorldView<'_>) -> bool {
        let car = &mut view.vehicles[i];
        if car.occupied && car.is_player {
            let Some(ped) = view.pedestrian.dismount(car, view.world, true) else {
                return false;
            };
            self.user_on_foot(car, ped, view.pedestrian, view.control);
        }
        self.unseat_driver(car, view.world, true)
    }

    fn user_on_foot(
        &mut self,
        car: &mut VehicleState,
        ped: PedestrianState,
        pedestrian: &mut PedestrianState,
        control: &mut ControlMode,
    ) {
        *pedestrian = ped;
        *control = ControlMode::OnFoot;
        car.is_player = false;
        car.cheat_invincible = false;
        self.release_user(car);
    }

    fn enter_vehicle(&mut self, id: i32, target: i32, view: &mut MissionWorldView<'_>) -> bool {
        let Some(i) = self.vehicle_index(target, view) else {
            return false;
        };
        let Some(name) = self.actor_name(id).map(str::to_owned) else {
            return false;
        };
        let user = name.eq_ignore_ascii_case("user");
        let ped = if user && *view.control == ControlMode::OnFoot {
            &*view.pedestrian
        } else if let Some(ped) = self.pedestrians.get(&id) {
            ped
        } else {
            return false;
        };
        let car = &view.vehicles[i];
        // 0x1001179d is a strict 4.5 m 3D gate before the interaction call.
        if !Self::drivable(car)
            || !car.carjack_allowed
            || ped.position.distance_squared(car.position) >= 20.25
            || !ped.scripted_entry(car)
        {
            return false;
        }
        if car.up().y < 0. {
            ped.push_car(&mut view.vehicles[i]);
            return false;
        }
        let scripted = ped.script_controlled;
        if !self.throw_out(i, view) {
            return false;
        }
        let car = &mut view.vehicles[i];
        if user {
            self.board_user(car);
            *view.control = ControlMode::InVehicle(car.id);
        } else {
            car.seat_driver(false, Some(name));
            if scripted {
                self.controlled_drivers.insert(id);
            }
            if let Some(team) = self.driver_teams.remove(&id) {
                self.assign_team(car, team);
            }
            self.pedestrians.remove(&id);
        }
        true
    }

    /// A manned gun counts as a person for the aim help.
    pub(crate) fn bunker_aims(&self) -> impl Iterator<Item = crate::weapons::AimPoint> {
        self.artillery
            .values()
            .filter(|gun| !gun.is_dead())
            .map(|gun| crate::weapons::AimPoint::person(gun.owner_id(), gun.pivot()))
    }

    pub fn artillery(&self, name: &str) -> Option<&Artillery> {
        let id = self
            .script
            .objects
            .iter()
            .position(|n| n.eq_ignore_ascii_case(name))?;
        self.artillery.get(&(id as i32))
    }

    pub(crate) fn set_artillery_damage_scale(&mut self, scale: impl Fn(i32) -> f32) {
        for gun in self.artillery.values_mut() {
            gun.shooter.damage_scale = scale(gun.shooter.team);
        }
    }

    pub(crate) fn destroy_artillery(
        &mut self,
        name: &str,
        world: &mut SimWorld,
        events: &mut Vec<SimEvent>,
    ) {
        let Some(id) = self.object_id(name) else {
            return;
        };
        let Some(gun) = self.artillery.get_mut(&id) else {
            return;
        };
        if gun.is_dead() {
            return;
        }
        gun.shooter.destroy();
        gun.retire(world);
        self.actor_orders.remove(name);
        events.push(SimEvent::VehicleDestroyed {
            target_id: gun.owner_id(),
            attacker_id: None,
            position: gun.position,
            message: format!("{name} destroyed!"),
            on_foot: false,
        });
    }

    pub(crate) fn hit_artillery(
        &mut self,
        world: &mut SimWorld,
        shot: &Projectile,
        position: Vec3,
        events: &mut Vec<SimEvent>,
    ) {
        for (&id, gun) in &mut self.artillery {
            let name = &self.script.objects[id as usize];
            if gun.is_dead()
                || gun.shooter.cheat_invincible
                || self.invincible_actors.contains(name)
            {
                continue;
            }
            let Some(body) = world.bunker_colliders.get(&gun.owner_id()) else {
                continue;
            };
            // Same 35 cm probe as the projectile's horizontal collision test.
            let local = body.inv_rotation * (position + Vec3::Y * 0.35 - body.center);
            let delta = local - local.clamp(-body.half_extents, body.half_extents);
            let direct = delta.y.abs() <= 0.25 && delta.with_y(0.0).length_squared() <= 0.35 * 0.35;
            let damage = if direct {
                shot.damage
            } else {
                shot.damage
                    * crate::weapons::splash_falloff(
                        shot.class,
                        position.distance(body.center),
                        shot.splash_radius,
                    )
            };
            if damage <= 0.0 {
                continue;
            }
            events.push(SimEvent::VehicleHit {
                target_id: gun.owner_id(),
                attacker_id: shot.owner_vehicle_id,
                damage,
                position,
                weapon_class: shot.class,
                from_handgun: shot.from_handgun,
                person: false,
            });
            if gun.shooter.apply_actor_damage(damage, shot.id as u32) {
                gun.retire(world);
                self.actor_orders.remove(name);
                events.push(SimEvent::VehicleDestroyed {
                    target_id: gun.owner_id(),
                    attacker_id: Some(shot.owner_vehicle_id),
                    position: gun.position,
                    message: format!("{name} destroyed!"),
                    on_foot: false,
                });
            }
        }
    }

    /// 0x10079b37: mines and exploding cars hurt the guns nearby, measured from their pivot.
    /// A shot has already seen to that itself.
    pub(crate) fn blast_artillery(
        &mut self,
        world: &mut SimWorld,
        blasts: &[crate::weapons::BlastSource],
        events: &mut Vec<SimEvent>,
    ) {
        for blast in blasts.iter().filter(|b| b.props) {
            let Some(&SimEvent::Explosion {
                position, radius, ..
            }) = events.get(blast.event)
            else {
                continue;
            };
            for (&id, gun) in &mut self.artillery {
                let name = &self.script.objects[id as usize];
                let d2 = position.distance_squared(gun.position);
                // 0x10079de8: scripts on both sides soften the blow.
                let scripted = blast.scripted && gun.shooter.script_controlled;
                let damage = blast.damage
                    * crate::weapons::blast_factor(blast.class, d2, radius)
                    * if scripted { 0.4 } else { 1. };
                if damage <= 0.0
                    || gun.is_dead()
                    || gun.shooter.cheat_invincible
                    || self.invincible_actors.contains(name)
                {
                    continue;
                }
                events.push(SimEvent::VehicleHit {
                    target_id: gun.owner_id(),
                    attacker_id: blast.owner.unwrap_or(0),
                    damage,
                    position: gun.position,
                    weapon_class: blast.class,
                    from_handgun: false,
                    person: false,
                });
                if gun.shooter.apply_actor_damage(damage, blast.event as u32) {
                    gun.retire(world);
                    self.actor_orders.remove(name);
                    events.push(SimEvent::VehicleDestroyed {
                        target_id: gun.owner_id(),
                        attacker_id: blast.owner,
                        position: gun.position,
                        message: format!("{name} destroyed!"),
                        on_foot: false,
                    });
                }
            }
        }
    }

    pub(crate) fn fire_artillery(
        &mut self,
        vehicles: &[VehicleState],
        pedestrian: Option<&crate::PedestrianState>,
        now: f32,
        dt: f32,
        mut fire: impl FnMut(&VehicleState, &mut WeaponSlot, &ArtilleryAim),
    ) {
        if self.freeze_actors || self.is_succeeded() || self.is_failed() {
            return;
        }
        for (&id, gun) in &mut self.artillery {
            for slot in &mut gun.weapons {
                slot.step_cooldown(dt);
            }
            let name = &self.script.objects[id as usize];
            if !gun.enabled
                || !gun.shooter.occupied
                || gun.shooter.havik_count() != 0
                || gun.is_dead()
            {
                continue;
            }
            if !matches!(self.actor_orders.get(name), Some(ActorOrder::Guard(_))) {
                continue;
            }
            // 0x1000a54f passes an object, not a fixed point. Reacquire the
            // current body after a vehicle exit or a script teleport.
            let Some(target) = gun
                .guard_target
                .and_then(|idx| self.script.objects.get(idx))
            else {
                continue;
            };
            let (pos, velocity, rotation, height) = if target.eq_ignore_ascii_case("user")
                && let Some(ped) = pedestrian
            {
                if ped.health <= 0. {
                    continue;
                }
                (
                    ped.position,
                    ped.velocity,
                    Quat::from_rotation_y(ped.yaw),
                    0.95,
                )
            } else if let Some(car) = vehicles
                .iter()
                .find(|v| v.matches_actor(target) && v.is_active())
            {
                (car.position, car.velocity, car.rotation, 0.9)
            } else {
                continue;
            };
            let offset = pos - gun.position;
            let distance = offset.length();
            let pivot = gun.pivot();
            // 0x1004fc59, 0x1004fef5: one selected speed drives the shared
            // controller. Keep it stable during ordinary cooldowns.
            let Some(primary) = gun.weapons.first() else {
                continue;
            };
            let flight = if matches!(
                primary.class,
                crate::WeaponClass::Laser | crate::WeaponClass::Flame
            ) {
                0.
            } else {
                distance / primary.bullet_velocity.max(1.)
            };
            let point = pos + Vec3::Y * height + rotation * gun.offset;
            let predicted = point + velocity * flight;
            // 0x1004f5cd: a burst pulls every trigger at any distance, like held buttons. The 200 m
            // and laser range tests belong to the weapons' own decisions before it.
            let bursting = gun.track(predicted, now, dt);
            // 0x1004f4ad-0x1004f592: besides, within 200 m every weapon decides for itself once it
            // points at the target.
            let nerve = crate::ai::LaserNerve::new(gun.rate, gun.skill);
            let body = &gun.shooter;
            let near = offset.with_y(0.).length_squared() < 40_000.;
            gun.dice += dt * 30.;
            let due = gun.dice >= 1.;
            gun.dice = gun.dice.fract();
            gun.held.resize(gun.weapons.len(), 0.);
            let mut pulls = vec![bursting; gun.weapons.len()];
            // 0x1004f538: a weapon of the same kind follows the one before it.
            let mut before = None;
            for (i, (slot, left)) in gun.weapons.iter().zip(&mut gun.held).enumerate() {
                *left = (*left - dt).max(0.);
                let class = std::mem::discriminant(&slot.class);
                let fires = *left > 0.
                    || match before {
                        Some((kind, fired)) if kind == class => near && fired,
                        _ if !near => false,
                        _ => {
                            let bore = slot.bore(body);
                            let mount =
                                (body.spec).muzzle_local_for_mount(&slot.mount, slot.turreted);
                            let muzzle = body.position + body.rotation * mount;
                            match slot.class {
                                crate::WeaponClass::Laser => {
                                    *left = crate::ai::laser_burst(
                                        &nerve,
                                        muzzle,
                                        bore,
                                        pos,
                                        slot,
                                        &mut gun.rng,
                                    )
                                    .unwrap_or(0.);
                                    *left > 0.
                                }
                                // Its jet has to sweep the target first, which a burst sees to.
                                crate::WeaponClass::Flame => false,
                                class => {
                                    let hits = due
                                        && crate::ai::gun_decides(
                                            pos - muzzle,
                                            bore * slot.bullet_velocity - velocity,
                                            [gun.rate, gun.skill],
                                            false,
                                            &mut gun.rng,
                                        );
                                    if hits && class == crate::WeaponClass::Slug {
                                        *left = 1.3;
                                    }
                                    hits
                                }
                            }
                        }
                    };
                before = Some((class, fires));
                pulls[i] |= fires;
            }
            if !pulls.contains(&true) {
                continue;
            }
            let error = Quat::from_rotation_arc(
                (predicted - pivot).normalize_or(Vec3::Z),
                gun.shooter.forward(),
            );
            let aim = ArtilleryAim {
                point,
                velocity,
                error,
            };
            for (slot, pull) in gun.weapons.iter_mut().zip(pulls).take(6) {
                if pull && slot.cooldown <= 0. && slot.ammo > 0 {
                    fire(&gun.shooter, slot, &aim);
                }
            }
        }
        for gun in self.artillery.values_mut() {
            for slot in &mut gun.weapons {
                slot.finish_trigger(dt);
            }
        }
    }

    /// Whether this object is someone on foot whom the mission moves.
    pub fn is_person(&self, name: &str) -> bool {
        self.object_id(name)
            .is_some_and(|id| self.pedestrians.contains_key(&id))
    }

    #[cfg(test)]
    fn is_hiding(&self, name: &str) -> bool {
        matches!(self.drive_order(name), Some((ActorOrder::Hide, _)))
    }

    pub fn active_objective_text(&self) -> Option<String> {
        let idx = *self.active_objectives.iter().next_back()?;
        self.objectives
            .get_one_based(idx)
            .map(ToOwned::to_owned)
            .or_else(|| Some(format!("Objective {idx}")))
    }

    /// The list beside the map: every line shown so far, and whether it is done.
    pub fn objective_rows(&self) -> Vec<(String, bool)> {
        let open = &self.active_objectives | &self.lost_objectives;
        open.union(&self.completed_objectives)
            .filter_map(|&idx| {
                let text = self.objective_lines.get(idx.checked_sub(1)?)?;
                Some((text.clone(), !open.contains(&idx)))
            })
            .collect()
    }

    pub fn objective_rgb(&self) -> [u8; 3] {
        self.objectives.rgb()
    }

    pub fn active_objectives(&self) -> &BTreeSet<usize> {
        &self.active_objectives
    }

    pub fn completed_objectives(&self) -> &BTreeSet<usize> {
        &self.completed_objectives
    }

    /// The announced verdict can change until the result locks.
    pub fn is_succeeded(&self) -> bool {
        self.ending.as_ref().is_some_and(|e| e.succeeded)
    }

    pub fn is_failed(&self) -> bool {
        self.ending.as_ref().is_some_and(|e| !e.succeeded)
    }

    /// Absolute simulation seconds. The host receives MissionResult once,
    /// on the first VM pass starting at or beyond this time.
    pub fn result_deadline(&self) -> Option<f32> {
        self.ending.as_ref().map(|e| e.deadline)
    }

    pub fn result_locked(&self) -> bool {
        self.ending.as_ref().is_some_and(|e| e.locked)
    }

    // Host exits and auto-win call 0x100f0130 directly. The VM must
    // not dispatch a second verdict on the next pass.
    pub(crate) fn lock_result(&mut self, now: f32, succeeded: bool) -> bool {
        if self.result_locked() {
            return false;
        }
        self.pending_camera = None;
        self.ending = Some(MissionEnding {
            deadline: now,
            succeeded,
            quip: None,
            locked: true,
        });
        true
    }

    fn announce(
        &mut self,
        now: f32,
        delay: i32,
        succeeded: bool,
        quip: Option<String>,
        reason: Option<String>,
        actions: &mut Vec<MissionAction>,
    ) {
        // failAllObj shows its sentence alone (0x1000c131), the others the plain verdict.
        let text = reason.unwrap_or_else(|| self.result_labels[usize::from(succeeded)].clone());
        actions.push(MissionAction::MissionAnnounced(text));
        // 0x100f0136 guards the host verdict, not the script dispatcher.
        // A later announcement still runs its UI and objective side effects.
        self.pending_camera = None;
        if self.result_locked() {
            return;
        }
        self.ending = Some(MissionEnding {
            deadline: (f64::from(now) + f64::from(delay)) as f32,
            succeeded,
            quip,
            locked: false,
        });
    }

    /// Headless sessions complete camera commands synchronously. A host
    /// opting in must acknowledge the latest transition or skip it.
    pub fn set_camera_callbacks(&mut self, enabled: bool) {
        self.camera_callbacks = enabled;
        if !enabled {
            self.camera_command = None;
            self.pending_camera = None;
        }
    }

    pub fn present_scenes(&mut self) {
        self.presented = true;
        self.set_camera_callbacks(true);
    }

    pub(crate) fn is_presented(&self) -> bool {
        self.presented
    }

    /// Whether the player is watching a scene instead of driving.
    pub fn scene_playing(&self) -> bool {
        self.presented && self.camera_depth > 0
    }

    /// Eye, rotation (+Z forward) and shot number. A new number is a cut.
    pub fn scene_view(&self) -> Option<(Vec3, Quat, u32)> {
        let (eye, rotation) = self.scene_camera.pose?;
        self.scene_playing()
            .then_some((eye, rotation, self.scene_camera.number))
    }

    /// The host started the line of the last `MissionVo` event, or failed to (0 seconds).
    pub fn voice_length(&mut self, seconds: f32) {
        if self.voice_playing {
            self.cb_remaining_secs = seconds.clamp(0., 120.);
        }
    }

    // 0x101f1370. Lines wait their turn; 1 interrupts, 5 and 6 are dropped while someone speaks.
    fn say(&mut self, clip: i32, priority: i32, actions: &mut Vec<MissionAction>) {
        let Some(clip) = self.script.string_at(clip).filter(|c| !c.is_empty()) else {
            return;
        };
        let clip = clip.to_owned();
        if self.voice_playing {
            match priority {
                1 => self.hush(actions),
                5 | 6 => return,
                _ => {}
            }
        }
        self.voices.push_back(clip);
        self.next_voice(actions);
    }

    /// Lines that wait their turn behind whatever is being said.
    pub(crate) fn queue_lines(&mut self, clips: impl IntoIterator<Item = String>) {
        self.voices.extend(clips);
    }

    fn next_voice(&mut self, actions: &mut Vec<MissionAction>) {
        if self.voice_playing {
            return;
        }
        if let Some(clip) = self.voices.pop_front() {
            self.voice_playing = true;
            // Until the host reports the real length.
            self.cb_remaining_secs = if self.presented {
                HOST_VOICE_TIMEOUT
            } else {
                DEFAULT_CB_CLIP_SECS
            };
            actions.push(MissionAction::PlayVoiceOver { clip });
        }
    }

    // 0x101f1830
    fn hush(&mut self, actions: &mut Vec<MissionAction>) {
        self.voices.clear();
        if std::mem::take(&mut self.voice_playing) {
            actions.push(MissionAction::StopVoice);
        }
        self.cb_remaining_secs = 0.;
    }

    // Runs after this tick's teleports: a cut usually follows one in the same pass.
    pub(crate) fn aim_scene_camera(&mut self, view: &MissionWorldView<'_>, dt: f32) {
        let Some(shot) = self.scene_camera.issued.take() else {
            return;
        };
        let mut camera = std::mem::take(&mut self.scene_camera);
        let done = camera.aim(
            &shot,
            |path| self.script.paths.get(path).map(|p| p.points.as_slice()),
            |id| self.actor_pose(id, view),
            |x, z| view.world.terrain.sample(x, z).map(|s| s.height),
            dt,
        );
        self.scene_camera = camera;
        if done && self.presented {
            self.pending_camera = None;
        }
    }

    fn actor_pose(&self, id: i32, view: &MissionWorldView<'_>) -> Option<(Vec3, Quat)> {
        let (position, _) = self.resolve_actor_pos(id, view)?;
        let user = self
            .actor_name(id)
            .is_some_and(|name| name.eq_ignore_ascii_case("user"));
        let rotation = if user && *view.control == ControlMode::OnFoot {
            Quat::from_rotation_y(view.pedestrian.yaw)
        } else if let Some(ped) = self.pedestrians.get(&id) {
            Quat::from_rotation_y(ped.yaw)
        } else if let Some(i) = self.vehicle_index(id, view) {
            view.vehicles[i].rotation
        } else if let Some(gun) = self.artillery.get(&id) {
            Quat::from_rotation_y(gun.shooter.yaw)
        } else {
            self.placements.get(&id).map_or(Quat::IDENTITY, |p| p.1)
        };
        Some((position, rotation))
    }

    pub fn pending_camera_transition(&self) -> Option<u64> {
        self.pending_camera
    }

    pub fn is_scripted_camera_active(&self) -> bool {
        self.camera_depth > 0 || self.pending_camera.is_some()
    }

    /// Late completion of an interrupted camera must not release its successor.
    pub fn complete_camera_transition(&mut self, generation: u64) -> bool {
        if self.pending_camera != Some(generation) {
            return false;
        }
        self.pending_camera = None;
        true
    }

    pub fn active_beacon(&self) -> Option<Vec3> {
        self.active_beacon
    }

    // Resolve the handle every tick, even when its owner is yielding on
    // another condition. Moving actors can leave a car or change vehicles.
    pub(crate) fn refresh_beacon(&mut self, view: &MissionWorldView<'_>) {
        self.active_beacon = self.resolve_beacon(view);
    }

    /// The arrow points at the middle of a building; its base can lie well outside the walls.
    fn beacon_pos(&self, id: i32, view: &MissionWorldView<'_>) -> Option<(Vec3, bool)> {
        let (position, dead) = self.resolve_actor_pos(id, view)?;
        let name = self.actor_name(id);
        let building = self
            .vehicle_index(id, view)
            .is_none()
            .then(|| {
                view.world.breakables.iter().find(|b| {
                    !b.script_only() && name.is_some_and(|n| b.name.eq_ignore_ascii_case(n))
                })
            })
            .flatten();
        Some((building.map_or(position, |b| b.center), dead))
    }

    fn resolve_beacon(&self, view: &MissionWorldView<'_>) -> Option<Vec3> {
        let idx = self.active_objectives.last()?;
        if let Some(names) = self.objective_targets.get(idx) {
            return names.iter().find_map(|name| {
                if let Some(id) = self.object_id(name) {
                    let (pos, dead) = self.beacon_pos(id, view)?;
                    return (!dead).then_some(pos);
                }
                view.world
                    .breakables
                    .iter()
                    .find(|b| !b.broken && b.name.eq_ignore_ascii_case(name))
                    .map(|b| b.center)
            });
        }
        match *self.beacons.get(idx)? {
            BeaconTarget::Point(pos) => Some(pos),
            BeaconTarget::Actor(id) => self
                .beacon_pos(id, view)
                .and_then(|(pos, dead)| (!dead).then_some(pos)),
        }
    }

    fn update_beacon(&mut self, tidx: usize, target: Option<BeaconTarget>) {
        if let Some(&idx) = self
            .active_objectives
            .iter()
            .rev()
            .find(|idx| self.objective_owners.get(idx) == Some(&tidx))
            && !self.objective_targets.contains_key(&idx)
        {
            if let Some(pos) = target {
                self.beacons.insert(idx, pos);
            } else {
                self.beacons.remove(&idx);
            }
        }
    }

    fn finish_objective(&mut self, idx: usize, actions: &mut Vec<MissionAction>) {
        if self.active_objectives.remove(&idx) {
            self.objective_owners.remove(&idx);
            self.beacons.remove(&idx);
            self.completed_objectives.insert(idx);
            let text = self
                .objectives
                .get_one_based(idx)
                .map(ToOwned::to_owned)
                .unwrap_or_else(|| format!("Objective {idx}"));
            actions.push(MissionAction::ObjectiveCompleted { index: idx, text });
        }
    }

    pub(crate) fn drive_order(&self, name: &str) -> Option<(&ActorOrder, Option<Route>)> {
        let (key, order) = self.actor_orders.get_key_value(name).or_else(|| {
            self.actor_orders
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
        })?;
        Some((order, self.routes.get(key).copied()))
    }

    pub(crate) fn vehicle_order(&self, v: &VehicleState) -> Option<(&ActorOrder, Option<Route>)> {
        v.mission_driver
            .as_deref()
            .and_then(|id| self.drive_order(id))
            .or_else(|| self.drive_order(&v.driver_name))
    }

    /// Everything somebody has the order to attack.
    pub(crate) fn attacked(&self) -> impl Iterator<Item = &str> {
        self.actor_orders.values().filter_map(|o| match o {
            ActorOrder::Attack(name) => Some(name.as_str()),
            _ => None,
        })
    }

    /// The point this far ahead on a path, for a driver on the way to point `index`.
    pub(crate) fn along_path(
        &self,
        path: usize,
        index: usize,
        from: Vec3,
        mut ahead: f32,
    ) -> Option<Vec3> {
        let points = self.script.paths.get(path)?.points.get(index..)?;
        let mut last = from.with_y(0.);
        for p in points {
            let next = Vec3::from_array(*p).with_y(0.);
            let length = next.distance(last);
            if length > ahead {
                return Some(last + (next - last) / length * ahead);
            }
            ahead -= length;
            last = next;
        }
        (!points.is_empty()).then_some(last)
    }

    /// The way a path runs at point `index`: from the point before it, or at the start to the next.
    pub(crate) fn path_heading(&self, path: usize, index: usize) -> Option<Vec3> {
        let points = &self.script.paths.get(path)?.points;
        let from = index.saturating_sub(1);
        let at = |i: usize| points.get(i).map(|p| Vec3::from_array(*p).with_y(0.));
        (at(from + 1)? - at(from)?).try_normalize()
    }

    pub(crate) fn path_target(&self, v: &VehicleState, world: &SimWorld) -> Option<&str> {
        let (ActorOrder::Goto(_), Some(Route::Path { path, intent, .. })) =
            self.vehicle_order(v)?
        else {
            return None;
        };
        match intent {
            PathIntent::Target(id) => self.actor_name(id),
            // 0x1000a882: an evade that starts off the nav mesh shoots too.
            PathIntent::Evade(id) if self.evades_by_hand(path, world) => self.actor_name(id),
            _ => None,
        }
    }

    pub(crate) fn evades_by_hand(&self, path: usize, world: &SimWorld) -> bool {
        self.script.paths.get(path).is_some_and(|p| {
            p.points.first().is_some_and(|&at| {
                crate::ai::nav_triangle(world, Vec3::from_array(at), None).is_none()
            })
        })
    }

    /// The object named in the car's guard order.
    pub(crate) fn guard_target(&self, v: &VehicleState) -> Option<&str> {
        let post = |name: &str| {
            self.guarding
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .and_then(|(_, &id)| self.actor_name(id))
        };
        v.mission_driver
            .as_deref()
            .and_then(post)
            .or_else(|| post(&v.driver_name))
    }

    /// Zero-based controller profile written by setAgg.
    pub fn actor_aggression(&self, name: &str) -> Option<i32> {
        self.aggression.get(&self.object_id(name)?).copied()
    }

    pub fn actor_order(&self, name: &str) -> Option<&ActorOrder> {
        self.drive_order(name).map(|(order, _)| order)
    }

    // Project the live driver and chassis identities onto the damage path.
    // Restoring HP after scoring would leave a false kill and a death blast.
    pub(crate) fn sync_invincibility(&self, car: &mut VehicleState) {
        car.mission_invincible = self
            .invincible_actors
            .iter()
            .any(|name| car.matches_actor(name));
    }

    pub fn is_invincible(&self, name: &str) -> bool {
        self.invincible_actors
            .iter()
            .any(|n| n.eq_ignore_ascii_case(name))
    }

    // A skip or dismount applies to the entire nested shot. A continuing
    // exactPath thread must not reclaim the wheel on the next tick.
    pub(crate) fn cancel_player_route(&mut self) {
        self.player_route = None;
        self.player_route_cancelled = self.camera_depth > 0;
    }

    // 0x10026950..0x10026cac. Rotate once per VM pass, before any
    // thread can consume the current or preceding tick's notification.
    fn begin_attacks(&mut self, events: &[(String, String, bool)]) {
        self.attacks.swap(0, 1);
        self.attacks[0].clear();
        for (victim, source, ram) in events {
            if let Some(id) = self.object_id(victim) {
                let flags = self.attacks[0].entry(id).or_default();
                flags.attacked = true;
                flags.ram |= ram;
                flags.shot |= !ram;
                let actor = self.object_id(source);
                let sources = self.attack_sources.entry(id).or_default();
                sources.attacked = actor;
                if *ram {
                    sources.ram = actor;
                } else {
                    sources.shot = actor;
                }
            }
        }
    }

    /// Living targets of everyone on foot with an attack or follow order.
    fn foot_quarry(&self, view: &MissionWorldView<'_>) -> BTreeMap<i32, Vec3> {
        self.pedestrians
            .iter()
            .filter(|(_, ped)| ped.health > 0.)
            .filter_map(|(&id, _)| {
                let (ActorOrder::Attack(target) | ActorOrder::Follow(target)) =
                    self.actor_orders.get(self.actor_name(id)?)?
                else {
                    return None;
                };
                let (position, dead) = self.resolve_actor_pos(self.object_id(target)?, view)?;
                (!dead).then_some((id, position))
            })
            .collect()
    }

    pub(crate) fn take_foot_shots(&mut self) -> Vec<(u32, Vec3, Vec3)> {
        std::mem::take(&mut self.foot_shots)
    }

    pub(crate) fn person_name(&self, id: u32) -> Option<&str> {
        is_person(id).then(|| self.actor_name((id & !PERSON) as i32))?
    }

    /// Everyone on foot who can be hurt, by the id their hits carry.
    pub(crate) fn standing_people(&self) -> impl Iterator<Item = (u32, &PedestrianState)> {
        self.pedestrians
            .iter()
            .filter(|&(&id, ped)| ped.health > 0. && self.actor_name(id).is_some())
            .map(|(&id, ped)| (person_id(id), ped))
    }

    /// Everyone visible on foot, in the form online peers use. A driver killed in the seat
    /// (`kill_driver`) has no body of their own.
    pub(crate) fn people(&self) -> Vec<RemotePedestrian> {
        self.pedestrians
            .iter()
            .filter_map(|(&id, ped)| {
                let name = self.actor_name(id)?;
                let fell = ped.anim_state == PedAnimState::Collapse;
                if ped.health <= 0. && !fell {
                    return None;
                }
                Some(RemotePedestrian {
                    peer_id: person_id(id),
                    name: name.to_owned(),
                    team: self.person_team(id, ped),
                    position: ped.position,
                    velocity: ped.velocity,
                    yaw: ped.yaw,
                    grounded: ped.grounded,
                    anim: ped.wire_anim(),
                    model: self.models.get(&id).cloned(),
                })
            })
            .collect()
    }

    fn person_team(&self, id: i32, ped: &PedestrianState) -> i32 {
        self.driver_teams
            .get(&id)
            .copied()
            .or(ped.driver_team)
            .unwrap_or(0)
    }

    /// PEDO +0x38 for everyone but the player. `hits` lists the rounds that struck each body.
    /// Returns blast and ram damage, for the script's isAttacked and whoAttacked.
    pub(crate) fn hurt_people(
        &mut self,
        events: &[crate::SimEvent],
        first: usize,
        blasts: &[crate::weapons::BlastSource],
        mut cars: Option<&mut [VehicleState]>,
        burning: impl Fn(Vec3) -> Option<u32>,
        scale: impl Fn(i32) -> f32,
    ) -> Vec<(u32, u32, f32, Vec3)> {
        use crate::{SimEvent, difficulty::pedestrian_damage};
        let mut felt = Vec::new();
        let teams: BTreeMap<i32, i32> = self
            .pedestrians
            .iter()
            .map(|(&id, ped)| (id, self.person_team(id, ped)))
            .collect();
        for (&id, ped) in &mut self.pedestrians {
            let name = &self.script.objects[id as usize];
            let listed =
                |names: &BTreeSet<String>| names.iter().any(|n| n.eq_ignore_ascii_case(name));
            if ped.health <= 0. {
                continue;
            }
            let scale = scale(teams[&id]);
            let mut hits = Vec::new();
            ped.collect_blasts(events, first, blasts, Some(person_id(id)), scale, &mut hits);
            if let Some(cars) = cars.as_deref_mut() {
                for car in cars {
                    if let Some((damage, _)) = ped.car_impact(car)
                        && damage > 0.
                    {
                        hits.push((events.len(), damage, Some(car.id)));
                    }
                }
                if let Some(owner) = burning(ped.position) {
                    hits.push((first, ped.health, Some(owner)));
                }
            }
            felt.extend(
                hits.iter()
                    .filter_map(|h| Some((person_id(id), h.2?, h.1, ped.position))),
            );
            for (i, event) in events.iter().enumerate().skip(first) {
                if let SimEvent::VehicleHit {
                    target_id,
                    attacker_id,
                    damage,
                    ..
                } = *event
                    && target_id == person_id(id)
                {
                    hits.push((i, pedestrian_damage(damage, scale), Some(attacker_id)));
                }
            }
            let invincible = ped.cheat_invincible || listed(&self.invincible_actors);
            if ped.take_hits(&mut hits, invincible).is_some() {
                ped.collapse();
            }
        }
        felt
    }

    pub fn step(&mut self, view: &mut MissionWorldView<'_>, dt: f32) -> Vec<MissionAction> {
        self.begin_attacks(view.recent_attacks);
        for (actor, target) in std::mem::take(&mut self.guarding) {
            let post = self.resolve_actor_pos(target, view);
            if let Some(ActorOrder::Guard(at)) = self.actor_orders.get_mut(&actor) {
                if let Some((position, false)) = post {
                    *at = position;
                }
                self.guarding.insert(actor, target);
            }
        }
        self.follow_paths(view);
        self.player_route = None;
        // 0x1000e90b..e92c runs before the thread walk. 0x100f0136
        // accepts the first due verdict only. Earlier writes can be replaced.
        let mut actions = Vec::new();
        if let Some(end) = &mut self.ending
            && !end.locked
            && view.sim_time >= end.deadline
        {
            end.locked = true;
            self.pending_camera = None;
            actions.push(if end.succeeded {
                MissionAction::MissionSuccess
            } else {
                MissionAction::MissionFailed {
                    quip: end.quip.take(),
                }
            });
        }
        // Both branches reach 0x1000e948, including the pass that locked.
        // A one-shot exit (e.g. t11 PC 6032) can be followed by an
        // indefinite sit. Retry only while the same actor is still aboard.
        for (actor, car) in std::mem::take(&mut self.pending_exits) {
            if let Some(v) = view.vehicles.iter().find(|v| v.id == car)
                && v.is_active()
                && v.occupied
                && let Some(driver) = if v.is_player {
                    Some("USER")
                } else {
                    v.mission_driver.as_deref()
                }
                && self.object_id(driver) == Some(actor)
            {
                self.exit_vehicle(actor, view);
            }
        }
        // Multiple walkers can hit the same gate together. Spread expensive
        // searches over successive ticks, still sweeping every walker.
        let mut search_available = true;
        // Resume after the previous winner. With more walkers than
        // cooldown ticks a fixed iteration order can starve the last IDs.
        let cursor = self.next_walker;
        let quarry = self.foot_quarry(view);
        if !self.freeze_actors {
            for range in [cursor..i32::MAX, 0..cursor] {
                for (&id, ped) in self.pedestrians.range_mut(range) {
                    let name = &self.script.objects[id as usize];
                    if ped.health <= 0. {
                        ped.lie(view.world, dt);
                        continue;
                    }
                    ped.protected = self
                        .invincible_actors
                        .iter()
                        .any(|n| n.eq_ignore_ascii_case(name));
                    let order = self.actor_orders.get(name);
                    let armed = matches!(order, Some(ActorOrder::Attack(_)))
                        && !self.foot_ram.contains(name);
                    if let Some(&target) = quarry.get(&id).filter(|_| armed) {
                        let available = search_available;
                        ped.run_to_attack(target, view.world, dt);
                        if available && !search_available {
                            self.next_walker = id + 1;
                        }
                        if let Some(dir) = ped.attack_on_foot(target) {
                            let origin = ped.muzzle(dir);
                            self.foot_shots.push((person_id(id), origin, dir));
                        }
                        continue;
                    }
                    let goal = match order {
                        Some(ActorOrder::Goto(goal)) => Some(*goal),
                        _ => quarry
                            .get(&id)
                            .copied()
                            .filter(|p| (*p - ped.position).with_y(0.).length() > FOOT_STANDOFF),
                    };
                    if let Some(goal) = goal {
                        let available = search_available;
                        ped.walk_with_budget(goal, view.world, dt, &mut search_available);
                        if available && !search_available {
                            self.next_walker = id + 1;
                        }
                    } else if !ped.grounded
                        || ped.handgun_cooldown > 0.
                        || ped.velocity.length_squared() > 1e-4
                    {
                        ped.step(crate::PedestrianInput::default(), view.world, dt);
                    }
                }
            }
        }
        // The t11 intro precedes the convoy threads. Skipping immediately
        // would advance phase 1 before the convoy has initialized (5657).
        let keypress = view.any_keypress;
        if view.sim_time <= dt && view.world.level_name.eq_ignore_ascii_case("t11.msa") {
            self.deferred_skip = keypress;
            view.any_keypress = false;
        } else {
            view.any_keypress |= std::mem::take(&mut self.deferred_skip);
        }
        self.camera_issued = false;
        self.cb_remaining_secs = (self.cb_remaining_secs - dt).max(0.0);
        if self.cb_remaining_secs <= 0. {
            self.voice_playing = false;
            self.next_voice(&mut actions);
        }
        for tidx in 0..self.threads.len() {
            if self.threads[tidx].finished {
                continue;
            }
            self.step_thread(tidx, view, &mut actions);
        }
        // While a scene plays, a key only matters if its script asks (t11 "turn back", PC 0-80).
        let scene = self.scene_playing();
        let stop = !scene && (view.any_keypress || *view.control == ControlMode::OnFoot);
        if stop || self.ending.is_some() {
            self.cancel_player_route();
        }
        view.any_keypress = keypress;
        if !self.camera_issued {
            self.camera_command = None;
        }
        self.refresh_beacon(view);
        actions
    }

    fn read_cell(&self, tidx: usize, cell: StackCell) -> i32 {
        match cell {
            StackCell::Int(v) => v,
            StackCell::GlobalRef(g) => self.globals.get(g).copied().unwrap_or(0),
            StackCell::LocalRef(s) => match self.threads[tidx].stack.get(s).copied() {
                Some(StackCell::Int(v)) => v,
                Some(StackCell::GlobalRef(g)) => self.globals.get(g).copied().unwrap_or(0),
                Some(StackCell::LocalRef(inner)) if inner != s => {
                    self.read_cell(tidx, StackCell::LocalRef(inner))
                }
                _ => 0,
            },
        }
    }

    fn write_cell(&mut self, tidx: usize, cell: StackCell, value: i32) {
        match cell {
            StackCell::GlobalRef(g) => {
                if let Some(slot) = self.globals.get_mut(g) {
                    *slot = value;
                }
            }
            StackCell::LocalRef(s) => {
                if let Some(slot) = self.threads[tidx].stack.get_mut(s) {
                    *slot = StackCell::Int(value);
                }
            }
            StackCell::Int(_) => {}
        }
    }

    fn next_rand(&mut self, max_val: i32) -> i32 {
        if max_val <= 1 {
            return 0;
        }
        self.rng_state = self
            .rng_state
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        ((self.rng_state >> 16) as i32).rem_euclid(max_val)
    }

    fn step_thread(
        &mut self,
        tidx: usize,
        view: &mut MissionWorldView<'_>,
        actions: &mut Vec<MissionAction>,
    ) {
        let n_insts = self.script.instructions.len();
        for _ in 0..MAX_STEPS_PER_THREAD_TICK {
            let pc = self.threads[tidx].pc;
            if pc >= n_insts {
                self.threads[tidx].finished = true;
                return;
            }
            let inst = self.script.instructions[pc];
            let Some(op) = SlcOpcode::from_raw(inst.opcode) else {
                self.threads[tidx].pc += 1;
                continue;
            };
            match op {
                SlcOpcode::PushConst => {
                    self.threads[tidx].stack.push(StackCell::Int(inst.arg));
                    self.threads[tidx].pc += 1;
                }
                SlcOpcode::PushLocalAddr => {
                    let target =
                        (self.threads[tidx].bp as isize + inst.arg as isize).max(0) as usize;
                    self.threads[tidx].stack.push(StackCell::LocalRef(target));
                    self.threads[tidx].pc += 1;
                }
                SlcOpcode::PushLocalVal => {
                    let idx = (self.threads[tidx].bp as isize + inst.arg as isize).max(0) as usize;
                    let cell = self.threads[tidx]
                        .stack
                        .get(idx)
                        .copied()
                        .unwrap_or(StackCell::Int(0));
                    self.threads[tidx].stack.push(cell);
                    self.threads[tidx].pc += 1;
                }
                SlcOpcode::ArgAddr => {
                    let idx = (self.threads[tidx].bp as isize + inst.arg as isize).max(0) as usize;
                    self.threads[tidx].args.push(StackCell::LocalRef(idx));
                    self.threads[tidx].pc += 1;
                }
                SlcOpcode::ArgVal => {
                    let idx = (self.threads[tidx].bp as isize + inst.arg as isize).max(0) as usize;
                    let cell = self.threads[tidx]
                        .stack
                        .get(idx)
                        .copied()
                        .unwrap_or(StackCell::Int(0));
                    self.threads[tidx].args.push(cell);
                    self.threads[tidx].pc += 1;
                }
                SlcOpcode::AllocLocals => {
                    let n = inst.arg.max(0) as usize;
                    for _ in 0..n {
                        self.threads[tidx].stack.push(StackCell::Int(0));
                    }
                    self.threads[tidx].pc += 1;
                }
                SlcOpcode::FreeLocals => {
                    let n = inst.arg.max(0) as usize;
                    let keep = self.threads[tidx].stack.len().saturating_sub(n);
                    self.threads[tidx].stack.truncate(keep);
                    self.threads[tidx].pc += 1;
                }
                SlcOpcode::Jump => {
                    self.threads[tidx].pc = inst.arg.max(0) as usize;
                }
                SlcOpcode::JumpIfFalse => {
                    if !self.threads[tidx].cond {
                        self.threads[tidx].pc = inst.arg.max(0) as usize;
                    } else {
                        self.threads[tidx].pc += 1;
                    }
                }
                SlcOpcode::YieldJump => {
                    self.threads[tidx].pc = inst.arg.max(0) as usize;
                    return;
                }
                SlcOpcode::Call => {
                    let old_bp = self.threads[tidx].bp as i32;
                    let ret_pc = (pc + 1) as i32;
                    self.threads[tidx].stack.push(StackCell::Int(old_bp));
                    let new_bp = self.threads[tidx].stack.len();
                    self.threads[tidx].bp = new_bp;
                    self.threads[tidx].stack.push(StackCell::Int(ret_pc));
                    self.threads[tidx].pc = inst.arg.max(0) as usize;
                }
                SlcOpcode::Return => {
                    let bp = self.threads[tidx].bp;
                    let ret_pc = self.threads[tidx]
                        .stack
                        .get(bp)
                        .map(|c| self.read_cell(tidx, *c))
                        .unwrap_or(0)
                        .max(0) as usize;
                    let old_bp = bp
                        .checked_sub(1)
                        .and_then(|i| self.threads[tidx].stack.get(i).copied())
                        .map(|c| self.read_cell(tidx, c))
                        .unwrap_or(0)
                        .max(0) as usize;
                    let drop_count = inst.arg.max(0) as usize + 1;
                    let new_len = bp.saturating_sub(drop_count);
                    self.threads[tidx].stack.truncate(new_len);
                    self.threads[tidx].bp = old_bp;
                    self.threads[tidx].pc = ret_pc;
                    if new_len == 0 {
                        self.threads[tidx].finished = true;
                        return;
                    }
                }
                SlcOpcode::CallBuiltin => {
                    let args = std::mem::take(&mut self.threads[tidx].args);
                    self.exec_builtin(tidx, inst.arg, &args, view, actions);
                    self.threads[tidx].pc += 1;
                }
                SlcOpcode::NotCond => {
                    self.threads[tidx].cond = !self.threads[tidx].cond;
                    self.threads[tidx].pc += 1;
                }
            }
        }
    }

    // The initial global values already index the object table (e.g.
    // t09 Bridge11 = 3). Index zero is valid, -1 is the null handle.
    pub(crate) fn actor_name(&self, obj_id: i32) -> Option<&str> {
        usize::try_from(obj_id)
            .ok()
            .and_then(|i| self.script.objects.get(i))
            .map(String::as_str)
    }

    // The shipped dispatcher has no body for either building command. Use
    // script objects by default. An explicit MSA team also admits unnamed
    // structures, which need distinct handles even when all are "Untitled".
    fn buildings<'a>(
        &'a self,
        view: &'a MissionWorldView<'_>,
        team: Option<i32>,
    ) -> impl Iterator<Item = (i32, &'a BreakableProp)> {
        view.world
            .breakables
            .iter()
            .enumerate()
            .filter_map(move |(i, b)| {
                if !b.weapon_only || b.script_only() || team.is_some_and(|t| t != b.team) {
                    return None;
                }
                let named = self.script.objects.iter().position(|n| {
                    !n.is_empty()
                        && !n.eq_ignore_ascii_case("Untitled")
                        && n.eq_ignore_ascii_case(&b.name)
                });
                let id = named.or_else(|| team.map(|_| self.script.objects.len() + i))?;
                Some((id as i32, b))
            })
    }

    fn extra_building<'a>(
        &self,
        id: i32,
        view: &MissionWorldView<'a>,
    ) -> Option<&'a BreakableProp> {
        let index = usize::try_from(id)
            .ok()?
            .checked_sub(self.script.objects.len())?;
        view.world.breakables.get(index).filter(|b| b.weapon_only)
    }

    fn resolve_actor_pos(&self, obj_id: i32, view: &MissionWorldView<'_>) -> Option<(Vec3, bool)> {
        if self
            .actor_name(obj_id)
            .is_some_and(|name| name.eq_ignore_ascii_case("user"))
            && *view.control == ControlMode::OnFoot
        {
            return Some((view.pedestrian.position, view.pedestrian.health <= 0.));
        }
        if let Some(ped) = self.pedestrians.get(&obj_id) {
            return Some((ped.position, ped.health <= 0.));
        }
        if let Some(i) = self.vehicle_index(obj_id, view) {
            let v = &view.vehicles[i];
            return Some((v.position, v.destroyed));
        }
        if let Some(turret) = self.artillery.get(&obj_id) {
            return Some((turret.position, turret.is_dead()));
        }
        if let Some(b) = self.extra_building(obj_id, view) {
            return Some((b.center, b.broken));
        }
        let name = self.actor_name(obj_id)?;
        // A destructible gate also has a breakable placement. Prefer its
        // live state over the gate animation, which can survive destruction.
        view.world
            .breakables
            .iter()
            .find(|b| !b.name.is_empty() && b.name.eq_ignore_ascii_case(name))
            .map(|b| {
                // 0x1000c79b uses the object's own base point, not the middle of its box.
                let placed = self.placements.get(&obj_id);
                (placed.map_or(b.center, |p| p.0), b.broken)
            })
            .or_else(|| {
                view.world
                    .gates
                    .iter()
                    .find(|g| g.name.eq_ignore_ascii_case(name))
                    .map(|g| (g.position, false))
            })
            .or_else(|| self.placements.get(&obj_id).map(|p| (p.0, false)))
    }

    fn motion(&self, id: i32, view: &MissionWorldView<'_>) -> Option<(Vec3, Vec3)> {
        let (p, dead) = self.resolve_actor_pos(id, view)?;
        if dead {
            return None;
        }
        let velocity = if let Some(i) = self.vehicle_index(id, view) {
            view.vehicles[i].velocity
        } else if self.actor_name(id)?.eq_ignore_ascii_case("user") {
            view.pedestrian.velocity
        } else {
            self.pedestrians
                .get(&id)
                .map_or(Vec3::ZERO, |ped| ped.velocity)
        };
        Some((p, velocity))
    }

    fn path_anchor(&self, path_id: i32) -> Option<Vec3> {
        let idx = usize::try_from(path_id).ok()?;
        let pt = self.script.paths.get(idx)?.points.first()?;
        Some(Vec3::new(pt[0], pt[1], pt[2]))
    }

    // Multiplayer paths replace the eight dummy regen paths in mbrawl and
    // mpotat (0x10007b05..0x10007efc). Keep empty slots for absent tubes.
    pub(crate) fn bind_regen_paths(
        &mut self,
        msa: &i82_formats::ascii::MsaLevel,
        world: &SimWorld,
    ) {
        if self.script.paths.len() < 8
            || !self
                .script
                .paths
                .iter()
                .zip(REGEN_NAMES)
                .all(|(p, name)| p.name.eq_ignore_ascii_case(name))
        {
            return;
        }
        let mut tubes = msa
            .objects
            .iter()
            .filter(|p| p.file.trim().eq_ignore_ascii_case("aagyrpt2.stf"));
        for path in self.script.paths.iter_mut().take(8) {
            path.points.clear();
            if let Some(tube) = tubes.next() {
                let base = Vec3::from_array(tube.position);
                let axis = crate::placement_rotation(tube) * Vec3::Z;
                path.points
                    .extend((0..5).map(|i| (base + axis * (12. * i as f32 - 38.)).to_array()));
            }
        }
        self.refresh_regen_slots(world);
    }

    // 0x10008be0 validates all points once after binding. A failed triangle
    // disables a slot without erasing the VM path or renumbering later slots.
    fn refresh_regen_slots(&mut self, world: &SimWorld) {
        self.regen_available = std::array::from_fn(|i| {
            self.script.paths.get(i).is_some_and(|path| {
                !path.points.is_empty()
                    && (world.nav_mesh.is_none()
                        || path.points.iter().all(|&p| {
                            crate::ai::nav_triangle(world, Vec3::from_array(p), None).is_some()
                        }))
            })
        });
    }

    fn regen_paths(&self) -> impl Iterator<Item = (i32, Vec3)> + '_ {
        self.script
            .paths
            .iter()
            .take(8)
            .enumerate()
            .filter(|(i, _)| self.regen_available[*i])
            .map(|(i, path)| (i as i32, Vec3::from_array(path.points[0])))
    }

    fn potato_holder(&self, view: &MissionWorldView<'_>) -> Option<i32> {
        let id = view.potato?.carrier_vehicle_id?;
        let car = view.vehicles.iter().find(|v| v.id == id)?;
        if car.is_player && *view.control == ControlMode::OnFoot {
            return (view.pedestrian.health > 0.).then(|| self.object_id("USER"))?;
        }
        if !car.is_active() || !car.occupied {
            return None;
        }
        self.vehicle_handle(car)
            .or_else(|| self.object_id(car.mission_actor()))
    }

    fn exec_builtin(
        &mut self,
        tidx: usize,
        cmd_id: i32,
        args: &[StackCell],
        view: &mut MissionWorldView<'_>,
        actions: &mut Vec<MissionAction>,
    ) {
        let Some(name) = self.script.command_name(cmd_id).map(str::to_owned) else {
            return;
        };
        // The dispatch table at 0x1000dffa routes these orders to
        // byte stores through ACTR+0x2dc (0x1000a2d6..0x1000d9c8).
        // This bit persists independently of the driver's team or identity.
        if matches!(
            name.as_str(),
            "attack"
                | "sit"
                | "goto"
                | "guard"
                | "hide"
                | "race"
                | "follow"
                | "evade"
                | "exactPath"
                | "exactPathTarget"
                | "pathToTarget"
        ) && !args.is_empty()
        {
            let id = self.read_cell(tidx, args[0]);
            if *view.control == ControlMode::OnFoot
                && self
                    .actor_name(id)
                    .is_some_and(|n| n.eq_ignore_ascii_case("user"))
            {
                view.pedestrian.script_controlled = true;
            } else if let Some(i) = self.vehicle_index(id, view) {
                view.vehicles[i].script_controlled = true;
            } else if let Some(gun) = self.artillery.get_mut(&id) {
                gun.shooter.script_controlled = true;
            } else if let Some(ped) = self.pedestrians.get_mut(&id) {
                ped.script_controlled = true;
            }
        }
        let shot = camera::Shot::parse(&name, |i| {
            args.get(i).map_or(0, |c| self.read_cell(tidx, *c))
        });
        if let Some(shot) = shot {
            let site = (tidx, self.threads[tidx].pc);
            self.scene_camera.issue(shot, site);
        }
        let arg_val =
            |i: usize| -> i32 { args.get(i).map(|c| self.read_cell(tidx, *c)).unwrap_or(0) };
        // 0x1000bd00, 0x1000c56f and 0x1000c640 multiply seconds by
        // ten and add 0.5 before the x87 nearest-even integer conversion.
        let now_ticks = (view.sim_time * TIMER_TICKS_PER_SEC + 0.5).round_ties_even() as i32;

        match name.as_str() {
            "camTransObj" | "camTransObjDisp" | "camTransDir" => {
                if self.camera_callbacks {
                    // t17 reissues a transition at the same PC each tick
                    // while waiting on dialogue or a timer. Preserve its
                    // generation (including an acknowledgement) until a cut,
                    // a different shot, or a break in the command stream.
                    let pc = self.threads[tidx].pc;
                    let values = || args.iter().map(|&cell| self.read_cell(tidx, cell));
                    if self
                        .camera_command
                        .as_ref()
                        .is_some_and(|(thread, site, params)| {
                            (*thread, *site) == (tidx, pc) && params.iter().copied().eq(values())
                        })
                    {
                        self.camera_issued = true;
                        return;
                    }
                    self.camera_command = Some((tidx, pc, values().collect()));
                    self.camera_issued = true;
                    self.camera_generation = self.camera_generation.wrapping_add(1);
                    self.pending_camera = Some(self.camera_generation);
                }
            }
            // Cuts and scripted skips replace the active camera immediately.
            "pushCam" | "popCam" | "camObjObj" | "camObjObjDisp" | "camObjDir" | "camPosObj"
            | "camPosObjDisp" | "camPosDir" | "camF12" => {
                // A push can yield before the inner transition starts. Retire
                // the interrupted generation even during that gap.
                // 0x100107d7 / 0x1001080a set or clear the current
                // USER controller directly, even on nested camera cuts.
                if matches!(name.as_str(), "pushCam" | "popCam") {
                    let on = name == "pushCam";
                    match *view.control {
                        ControlMode::OnFoot => view.pedestrian.script_controlled = on,
                        ControlMode::InVehicle(id) => {
                            if let Some(v) = view.vehicles.iter_mut().find(|v| v.id == id) {
                                v.script_controlled = on;
                            }
                        }
                    }
                }
                if name == "pushCam" {
                    if self.camera_depth == 0 {
                        self.player_route_cancelled = false;
                    }
                    // 0x100107b0 and 0x100107f0 write a flag. One pop ends any number of pushes.
                    if self.camera_depth == 0 {
                        self.scene_camera.pose = None;
                    }
                    self.camera_depth = 1;
                    self.player_route = None;
                } else if name == "popCam" {
                    self.camera_depth = 0;
                    self.player_route = None;
                }
                self.camera_command = None;
                self.pending_camera = None;
            }
            // These IDs point directly at the common epilogue (0x1000dfcc).
            // In particular the predicate-shaped names leave cond untouched.
            "null" | "behave" | "do" | "setSkill" | "setAvoid" | "setUserRadar"
            | "setHeliHeight" | "setMaxAttackers" | "control" | "salvage" | "isWithinEnemy"
            | "controlAll" | "controlDone" | "driveControl" | "isGroovesFault" | "startCar"
            | "toggleAvoid" | "playScene" | "playMovie" => {}
            "camSetFOV" => self.presentation.camera_fov_degrees = Some(arg_val(0) as f32 * 0.01),
            "setNotify" => {
                let index = arg_val(0);
                self.presentation.notification = usize::try_from(index)
                    .ok()
                    .filter(|&i| (1..=self.notifications.len()).contains(&i));
                if self.presentation.notification.is_none() {
                    actions.push(MissionAction::NoticeCleared);
                }
            }
            "musicPlay" => {
                // The track number also indexes the WAV validity flag at
                // +0x50 (0x10008e70..0x10008eef, 0x1000ba45).
                let track = arg_val(0);
                if self.script.string_at(track).is_some_and(|s| {
                    s.as_bytes()
                        .last_chunk::<3>()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case(b"wav"))
                }) {
                    self.presentation.music_track = Some(track);
                    self.presentation.music_paused = false;
                }
            }
            "musicStop" => {
                self.presentation.music_track = None;
                self.presentation.music_paused = false;
            }
            "musicPause" => {
                self.presentation.music_paused = self.presentation.music_track.is_some()
            }
            "musicResume" => self.presentation.music_paused = false,
            "setAgg" => {
                // 0x1000bb16..0x1000bb25 stores the index without clamping.
                let actor = arg_val(0);
                let value = arg_val(1).wrapping_sub(1);
                if self.resolve_actor_pos(actor, view).is_some() {
                    self.aggression.insert(actor, value);
                }
            }
            "whichVehicle" => {
                // 0x10010f40 uses PEDO, CAR and BUNK type tests in that order.
                let actor = arg_val(0);
                if let Some(&dst) = args.get(1) {
                    let kind = if self.pedestrians.contains_key(&actor)
                        || (*view.control == ControlMode::OnFoot
                            && self
                                .actor_name(actor)
                                .is_some_and(|name| name.eq_ignore_ascii_case("user")))
                    {
                        0
                    } else if self.artillery.contains_key(&actor) {
                        4
                    } else if let Some(i) = self.vehicle_index(actor, view) {
                        match view.vehicles[i].spec.locomotion {
                            crate::ChassisLocomotion::Wheeled => 1,
                            crate::ChassisLocomotion::TurretBunker => 4,
                            _ => 5,
                        }
                    } else {
                        5
                    };
                    self.write_cell(tidx, dst, kind);
                }
            }
            "isNearestRegen" => {
                let available = self.regen_available.contains(&true);
                self.threads[tidx].cond = available;
            }
            "nearestRegen" => {
                if let Some(&dst) = args.get(1) {
                    let nearest =
                        self.resolve_actor_pos(arg_val(0), view)
                            .and_then(|(origin, _)| {
                                self.regen_paths()
                                    .map(|(id, point)| (id, point.distance_squared(origin)))
                                    .filter(|(_, d)| *d < 1e10)
                                    .min_by(|a, b| a.1.total_cmp(&b.1))
                            });
                    self.write_cell(tidx, dst, nearest.map_or(-1, |(id, _)| id));
                }
            }
            "respawn" => {
                // The request goes to the driver (+0x338) and is consumed by
                // the spawn reservation code. Never teleport a live car here.
                if let Some(i) = self.vehicle_index(arg_val(0), view) {
                    let car = &mut view.vehicles[i];
                    if car.destroyed && car.occupied && car.regen.is_none() {
                        car.regen = Some(crate::RegenRequest {
                            from_wreck: true,
                            ..Default::default()
                        });
                    }
                }
            }
            "isPotato" => self.threads[tidx].cond = self.potato_holder(view).is_some(),
            "whoHasPotato" => {
                if let Some(&dst) = args.first() {
                    self.write_cell(tidx, dst, self.potato_holder(view).unwrap_or(-1));
                }
            }
            "nearestPotatoTarget" => {
                if let Some(&dst) = args.get(1) {
                    let source = arg_val(0);
                    let nearest = self.vehicle_index(source, view).and_then(|i| {
                        let origin = &view.vehicles[i];
                        let potato = view.potato?;
                        view.vehicles
                            .iter()
                            .filter(|v| {
                                v.id != origin.id
                                    && origin.team != 0
                                    && v.team != 0
                                    && v.team != origin.team
                                    && v.occupied
                                    && v.is_active()
                                    && !potato.giveback_timers.contains_key(&v.id)
                            })
                            .filter_map(|v| {
                                Some((
                                    self.vehicle_handle(v)?,
                                    v.position.distance_squared(origin.position),
                                ))
                            })
                            .filter(|(_, d)| *d < 1e10)
                            .min_by(|a, b| a.1.total_cmp(&b.1))
                    });
                    self.write_cell(tidx, dst, nearest.map_or(-1, |(id, _)| id));
                }
            }
            "setAnimation" => {
                // 0x1000df83..0x1000df90 forwards both arguments to the entity.
                let actor = arg_val(0);
                let request = (arg_val(1), arg_val(2));
                if self.resolve_actor_pos(actor, view).is_some() {
                    self.presentation.animations.insert(actor, request);
                }
            }
            "setCarjack" | "setLights" | "setSiren" => {
                let id = arg_val(0);
                let on = arg_val(1) != 0;
                let vehicle = if let Some(i) = self.vehicle_index(id, view) {
                    &mut view.vehicles[i]
                } else if let Some(gun) = self.artillery.get_mut(&id) {
                    &mut gun.shooter
                } else {
                    return;
                };
                match name.as_str() {
                    "setLights" => vehicle.headlights_on = on,
                    "setSiren" => vehicle.request_siren(on, true),
                    _ => vehicle.carjack_allowed = on,
                }
            }
            "isLit" => {
                let id = arg_val(0);
                self.threads[tidx].cond = self
                    .vehicle_index(id, view)
                    .is_some_and(|i| view.vehicles[i].headlights_on)
                    || self
                        .artillery
                        .get(&id)
                        .is_some_and(|a| a.shooter.headlights_on);
            }
            "exitVehicle" => self.exit_vehicle(arg_val(0), view),
            "enterVehicle" => {
                self.threads[tidx].cond = self.enter_vehicle(arg_val(0), arg_val(1), view);
            }
            "getVehicle" => {
                if let Some(&dst) = args.get(1) {
                    let id = arg_val(0);
                    let handle = self
                        .vehicle_index(id, view)
                        .and_then(|i| {
                            let v = &view.vehicles[i];
                            if v.occupied && !v.destroyed {
                                self.vehicle_handle(v)
                            } else {
                                None
                            }
                        })
                        .or_else(|| {
                            self.artillery
                                .get(&id)
                                .filter(|g| g.shooter.occupied)
                                .map(|_| id)
                        });
                    self.write_cell(tidx, dst, handle.unwrap_or(-1));
                }
            }
            "nearestUsableVehicle" => {
                if let Some(&dst) = args.get(2) {
                    let id = arg_val(0);
                    let cars_only = arg_val(1) == 1;
                    let exclude = self.vehicle_index(id, view);
                    let handle = self.resolve_actor_pos(id, view).and_then(|(p, _)| {
                        view.vehicles
                            .iter()
                            .enumerate()
                            .filter(|(i, v)| {
                                Some(*i) != exclude
                                    && Self::usable(v)
                                    && (!cars_only
                                        || v.spec.locomotion == crate::ChassisLocomotion::Wheeled)
                            })
                            .map(|(_, v)| (v, v.position.distance_squared(p)))
                            .filter(|(_, d)| *d < 250_000.)
                            .min_by(|a, b| a.1.total_cmp(&b.1))
                            .and_then(|(v, _)| self.vehicle_handle(v))
                    });
                    self.write_cell(tidx, dst, handle.unwrap_or(-1));
                }
            }
            "timeToPoint" => {
                let radius = arg_val(2);
                let seconds = arg_val(3) as f32 * 0.1;
                self.threads[tidx].cond = self
                    .motion(arg_val(0), view)
                    .zip(self.path_anchor(arg_val(1)))
                    .is_some_and(|((position, velocity), point)| {
                        (point - position - velocity * seconds)
                            .with_y(0.)
                            .length_squared()
                            < radius.wrapping_mul(radius) as f32
                    });
            }
            "setLARS" => {
                if let Some(shooter) = self.vehicle_index(arg_val(0), view)
                    && let Some(point) = self.path_anchor(arg_val(1))
                {
                    actions.push(MissionAction::SetLars { shooter, point });
                }
            }
            "fireLARS" => {
                if let Some(shooter) = self.vehicle_index(arg_val(0), view) {
                    actions.push(MissionAction::FireLars {
                        shooter,
                        target: self.motion(arg_val(1), view),
                    });
                }
            }
            // 0x1000b681: indexed positional sound. Neither argument is an output.
            "objFrom" => {
                if let Some(sound) = self.script.string_at(arg_val(0)).filter(|s| !s.is_empty())
                    && let Some((position, false)) = self.resolve_actor_pos(arg_val(1), view)
                {
                    actions.push(MissionAction::ObjectSound {
                        sound: sound.to_owned(),
                        position,
                    });
                }
            }
            "setInvincibility" => {
                if let Some(actor) = self.actor_name(arg_val(0)).map(str::to_owned) {
                    if arg_val(1) != 0 {
                        self.invincible_actors.insert(actor);
                    } else {
                        self.invincible_actors
                            .retain(|n| !n.eq_ignore_ascii_case(&actor));
                    }
                }
            }
            "setHP" => {
                if let Some(actor) = self.actor_name(arg_val(0)).map(str::to_owned) {
                    let frac = (arg_val(1) as f32 / 100.0).clamp(0.0, 1.0);
                    actions.push(MissionAction::SetActorHp {
                        name: actor,
                        hp_frac: frac,
                    });
                }
            }
            "destroy" => {
                let id = arg_val(0);
                if let Some(ped) = self.pedestrians.get_mut(&id) {
                    ped.health = 0.;
                    ped.collapse();
                } else if let Some(actor) = self.actor_name(id).map(str::to_owned) {
                    actions.push(MissionAction::DestroyActor { name: actor });
                } else if let Some(b) = self.extra_building(id, view) {
                    actions.push(MissionAction::DestroyBuilding { prop_id: b.prop_id });
                }
            }
            "teleport" | "teleportOffset" => {
                // Both dispatch to 0x10010830. The last two arguments are
                // world X/Z centimetres relative to the first path point.
                if let Some(actor) = self.actor_name(arg_val(0)).map(str::to_owned)
                    && let Some(base) = self.path_anchor(arg_val(1))
                {
                    let offset = Vec3::new(arg_val(4) as f32 * 0.01, 2.0, arg_val(5) as f32 * 0.01);
                    let position = base + offset;
                    let yaw = (-(arg_val(3) % 36000) as f32 * 0.01).to_radians();
                    let speed = arg_val(2) as f32;
                    let id = arg_val(0);
                    let ped = if actor.eq_ignore_ascii_case("user")
                        && *view.control == ControlMode::OnFoot
                    {
                        actions.push(MissionAction::ClearShots);
                        Some(&mut *view.pedestrian)
                    } else {
                        self.pedestrians.get_mut(&id)
                    };
                    if let Some(ped) = ped {
                        ped.position = position.with_y(view.world.sample_ground(position).height);
                        ped.yaw = yaw;
                        ped.velocity = Vec3::new(yaw.sin(), 0., yaw.cos()) * speed;
                    } else {
                        // Later commands in the same pass already see the new place.
                        for v in view.vehicles.iter_mut().filter(|v| v.matches_actor(&actor)) {
                            v.teleport(view.world, position, yaw, speed);
                        }
                        actions.push(MissionAction::TeleportActor {
                            name: actor,
                            position,
                            yaw,
                            speed,
                        });
                    }
                }
            }
            "getDifficulty" => {
                // 0x1000df97 copies the global difficulty into the output cell.
                if let Some(&dst) = args.first() {
                    self.write_cell(tidx, dst, view.difficulty as i32);
                }
            }
            "hide" => {
                let id = arg_val(0);
                if let Some(actor) = self.actor_name(id).map(str::to_owned) {
                    self.pending_exits.remove(&id);
                    self.actor_orders.insert(actor, ActorOrder::Hide);
                    if let Some(turret) = self.artillery.get_mut(&id) {
                        turret.enabled = false;
                    }
                }
            }
            "setArtillery" | "setArtilleryRate" | "setArtillerySpeed" | "setArtillerySkill"
            | "setArtilleryOffset" => {
                // 0x1000d6a2..0x1000d986 checks BUNK, uses 0.2 for the
                // three scalar controls and converts centimetres to metres.
                let id = arg_val(0);
                let value = arg_val(1);
                let scaled = value as f32 * 0.2;
                let offset = Vec3::new(value as f32, arg_val(2) as f32, arg_val(3) as f32) * 0.01;
                if let Some(turret) = self.artillery.get_mut(&id) {
                    match name.as_str() {
                        "setArtillery" => turret.enabled = value != 0,
                        "setArtilleryRate" => turret.rate = scaled,
                        "setArtillerySpeed" => turret.speed = scaled,
                        "setArtillerySkill" => turret.skill = scaled,
                        _ => turret.offset = offset,
                    }
                }
            }
            "sit" => {
                if let Some(actor) = self.actor_name(arg_val(0)).map(str::to_owned) {
                    self.actor_orders.insert(actor, ActorOrder::Sit);
                }
            }
            "goto" | "exactPath" | "exactPathTarget" | "evade" => {
                let id = arg_val(0);
                let path = arg_val(1) as usize;
                if let Some(actor) = self.actor_name(id).map(str::to_owned)
                    && let Some(points) = self.script.paths.get(path).map(|p| &p.points)
                    && !points.is_empty()
                {
                    // Scripts reissue the order each tick, which changes nothing.
                    // A teleport of this same pass has not moved the car yet.
                    let pos = actions
                        .iter()
                        .rev()
                        .find_map(|a| match a {
                            MissionAction::TeleportActor { name, position, .. }
                                if *name == actor =>
                            {
                                Some(*position)
                            }
                            _ => None,
                        })
                        .or_else(|| self.resolve_actor_pos(id, view).map(|x| x.0));
                    let gait = if self.pedestrians.contains_key(&id) {
                        PathGait::Walk
                    } else {
                        match name.as_str() {
                            "goto" => PathGait::Round(40.),
                            "evade" => PathGait::Round(30.),
                            _ => PathGait::Exact,
                        }
                    };
                    let under_way = match self.routes.get(&actor) {
                        Some(&Route::Path {
                            path: old,
                            index,
                            gait: was,
                            ..
                        }) if old == path
                            && was == gait
                            && matches!(
                                self.actor_orders.get(&actor),
                                Some(ActorOrder::Goto(_))
                            )
                            // A path ordered again after its end was reported starts over.
                            && (index < points.len() || self.path_ends.contains(&actor)) =>
                        {
                            Some(index)
                        }
                        _ => None,
                    };
                    let index = under_way.unwrap_or_else(|| match pos {
                        Some(pos) if name == "goto" && gait != PathGait::Walk => {
                            path_entry(points, pos)
                        }
                        _ => 0,
                    });
                    // 0x1000a655 and 0x1000a71d store the third argument
                    // as a float in the path controller at +0x84.
                    let speed = arg_val(2) as f32;
                    let intent = match name.as_str() {
                        "exactPathTarget" => PathIntent::Target(arg_val(3)),
                        "evade" => PathIntent::Evade(arg_val(3)),
                        _ => PathIntent::Travel,
                    };
                    self.routes.insert(
                        actor.clone(),
                        Route::Path {
                            path,
                            index,
                            speed,
                            intent,
                            gait,
                        },
                    );
                    if under_way.is_none() {
                        self.path_ends.remove(&actor);
                    }
                    let point = Vec3::from_array(points[index.min(points.len() - 1)]);
                    // Reissued cinematic paths drive USER only during the shot.
                    // A persistent order must not seize control after a skip.
                    if self.camera_depth > 0
                        && !self.player_route_cancelled
                        && (self.presented || matches!(*view.control, ControlMode::InVehicle(_)))
                        && (name == "exactPath" || self.presented && name == "goto")
                        && actor.eq_ignore_ascii_case("user")
                    {
                        self.player_route = Some((point, speed, name == "goto"));
                    }
                    self.actor_orders.insert(actor, ActorOrder::Goto(point));
                }
            }
            "pathToTarget" => {
                if let Some(actor) = self.actor_name(arg_val(0)).map(str::to_owned)
                    && let Some((dst, _)) = self.resolve_actor_pos(arg_val(1), view)
                {
                    let dst = self
                        .pedestrians
                        .get(&arg_val(0))
                        .zip(self.vehicle_index(arg_val(1), view))
                        .filter(|(_, i)| Self::usable(&view.vehicles[*i]))
                        .and_then(|(ped, i)| ped.approach_door(&view.vehicles[i], view.world))
                        .unwrap_or(dst);
                    let speed = arg_val(2) as f32;
                    self.routes.insert(actor.clone(), Route::Direct { speed });
                    self.arrivals_read.remove(&actor);
                    self.actor_orders.insert(actor, ActorOrder::Goto(dst));
                }
            }
            "guard" => {
                if let Some(actor) = self.actor_name(arg_val(0)).map(str::to_owned)
                    // An object handle for guns (0x1000a54f) and drivers (0x1000a5b7) alike.
                    && let Some((dst, _)) = self.resolve_actor_pos(arg_val(1), view)
                {
                    let target = arg_val(1);
                    if let Some(gun) = self.artillery.get_mut(&arg_val(0)) {
                        if gun.is_dead() {
                            return;
                        }
                        gun.guard_target = usize::try_from(target).ok();
                    }
                    self.guarding.insert(actor.clone(), target);
                    self.actor_orders.insert(actor, ActorOrder::Guard(dst));
                }
            }
            "follow" => {
                if let Some(actor) = self.actor_name(arg_val(0)).map(str::to_owned)
                    && let Some(target) = self.actor_name(arg_val(1)).map(str::to_owned)
                {
                    // 0x1000d2a1..0x1000d2ef loads signed local X and Z,
                    // in metres (unlike teleportOffset's centimetres).
                    let offset = Vec2::new(arg_val(4) as f32, arg_val(5) as f32);
                    // 0x1000d2ff chooses 0x1a vs 0x23 at command issue.
                    let mesh = self.vehicle_index(arg_val(0), view).is_some_and(|i| {
                        let v = &view.vehicles[i];
                        crate::ai::nav_triangle(view.world, v.position, v.bot_nav_triangle)
                            .is_some()
                    });
                    let target_id = arg_val(2);
                    self.routes.insert(
                        actor.clone(),
                        Route::Formation {
                            mesh,
                            offset,
                            target: target_id,
                        },
                    );
                    self.actor_orders.insert(actor, ActorOrder::Follow(target));
                }
            }
            "attack" => {
                if let Some(actor) = self.actor_name(arg_val(0)).map(str::to_owned)
                    && let Some(target) = self.actor_name(arg_val(1)).map(str::to_owned)
                {
                    let shoot = arg_val(2) == 1;
                    if arg_val(2) == 2 {
                        self.routes.insert(actor.clone(), Route::Ram);
                    } else {
                        self.routes.remove(&actor);
                    }
                    // 0x1000a2e1: on foot only 1 means shoot.
                    if shoot {
                        self.foot_ram.remove(&actor);
                    } else {
                        self.foot_ram.insert(actor.clone());
                    }
                    self.actor_orders.insert(actor, ActorOrder::Attack(target));
                }
            }
            "true" => self.threads[tidx].cond = true,
            "false" => self.threads[tidx].cond = false,
            "set" | "setId" => {
                if let Some(&dst) = args.first() {
                    let v = arg_val(1);
                    self.write_cell(tidx, dst, v);
                }
            }
            "inc" => {
                if let Some(&dst) = args.first() {
                    let v = self.read_cell(tidx, dst).wrapping_add(1);
                    self.write_cell(tidx, dst, v);
                }
            }
            "dec" => {
                if let Some(&dst) = args.first() {
                    let v = self.read_cell(tidx, dst).wrapping_sub(1);
                    self.write_cell(tidx, dst, v);
                }
            }
            "rand" => {
                if let Some(&dst) = args.first() {
                    let max_v = arg_val(1);
                    let r = self.next_rand(max_v);
                    self.write_cell(tidx, dst, r);
                }
            }
            "isEqualId" => {
                // 0x1000cd4b and 0x1000cd65 resolve both before comparison.
                let (a, b) = (arg_val(0), arg_val(1));
                self.threads[tidx].cond = a == b
                    || self
                        .vehicle_index(a, view)
                        .is_some_and(|i| Some(i) == self.vehicle_index(b, view));
            }
            "isEqual" => {
                self.threads[tidx].cond = arg_val(0) == arg_val(1);
            }
            "isGreater" => {
                self.threads[tidx].cond = arg_val(0) > arg_val(1);
            }
            "isLesser" => {
                self.threads[tidx].cond = arg_val(0) < arg_val(1);
            }
            "test" => {
                self.threads[tidx].cond = arg_val(0) != 0;
            }
            "startTimer" => {
                if let Some(&dst) = args.first() {
                    self.write_cell(tidx, dst, now_ticks);
                }
            }
            "timeGreater" => {
                let start = arg_val(0);
                let limit = arg_val(1);
                // 0x1000c670..0x1000c676 uses signed start + limit < now.
                self.threads[tidx].cond = now_ticks > start.wrapping_add(limit);
            }
            "timeLesser" => {
                let start = arg_val(0);
                let limit = arg_val(1);
                self.threads[tidx].cond = now_ticks < start.wrapping_add(limit);
            }
            "reveal" => {
                let idx = arg_val(0).max(0) as usize;
                if idx > 0 && self.active_objectives.insert(idx) {
                    self.objective_owners.insert(idx, tidx);
                    self.completed_objectives.remove(&idx);
                    let text = self
                        .objectives
                        .get_one_based(idx)
                        .map(ToOwned::to_owned)
                        .unwrap_or_else(|| format!("Objective {idx}"));
                    actions.push(MissionAction::ObjectiveRevealed { index: idx, text });
                }
            }
            "unReveal" => {
                // Only takes the line off the list; nothing was achieved.
                let idx = arg_val(0).max(0) as usize;
                self.active_objectives.remove(&idx);
                self.completed_objectives.remove(&idx);
                self.objective_owners.remove(&idx);
                self.beacons.remove(&idx);
            }
            "success" => {
                // success(index) completes one objective. t09 continues to
                // the tunnel after the span falls, before successAll.
                self.finish_objective(arg_val(0).max(0) as usize, actions);
            }
            "successAll" => {
                let delay = arg_val(0);
                while let Some(&idx) = self.active_objectives.first() {
                    self.finish_objective(idx, actions);
                }
                self.announce(view.sim_time, delay, true, None, None, actions);
            }
            "fail" | "failAll" | "failAllObj" => {
                // failAllObj(delay, row) copies row's second string, even
                // for rows with a nonempty description (0x1000c0b0..0x1000c131).
                let reason = usize::try_from(arg_val(1))
                    .ok()
                    .filter(|_| name == "failAllObj")
                    .and_then(|row| row.checked_sub(1))
                    .and_then(|row| self.failure_text.get(row))
                    .filter(|s| !s.is_empty())
                    .cloned();
                let quip = match name.as_str() {
                    "failAllObj" if !self.failure_text.is_empty() => reason.clone(),
                    _ => self.objectives.failure_quip.clone(),
                };
                let delay = if name == "fail" { 0 } else { arg_val(0) };
                self.lost_objectives.append(&mut self.active_objectives);
                self.objective_owners.clear();
                self.beacons.clear();
                self.announce(view.sim_time, delay, false, quip, reason, actions);
            }
            "cb" => self.say(arg_val(0), 3, actions),
            "cbPrior" => self.say(arg_val(0), arg_val(1), actions),
            // 0x1000b78a and 0x1000b8ed: the dead do not talk.
            "cbFrom" | "cbFromPrior" => {
                let dead = self
                    .resolve_actor_pos(arg_val(1), view)
                    .is_some_and(|(_, dead)| dead);
                if !dead {
                    let priority = if name == "cbFrom" { 3 } else { arg_val(2) };
                    self.say(arg_val(0), priority, actions);
                }
            }
            "isCBEmpty" => {
                self.threads[tidx].cond = !self.voice_playing;
            }
            "killCB" | "stopCB" => self.hush(actions),
            "isInVehicle" => {
                // Occupancy survives a fatal hit. The t11 survivor thread
                // distinguishes dying aboard from getting out on foot.
                // getVehicle separately excludes the unusable wreck.
                let id = arg_val(0);
                self.threads[tidx].cond = self
                    .vehicle_index(id, view)
                    .is_some_and(|i| view.vehicles[i].occupied)
                    || self
                        .artillery
                        .get(&id)
                        .is_some_and(|gun| gun.shooter.occupied);
            }
            "isWithin" => {
                let a_name = self.actor_name(arg_val(0)).unwrap_or("");
                let b_name = self.actor_name(arg_val(1)).unwrap_or("");
                let a = self.resolve_actor_pos(arg_val(0), view).map(|x| x.0);
                let b = self.resolve_actor_pos(arg_val(1), view).map(|x| x.0);
                let radius = arg_val(2);
                let within = match (a, b) {
                    (Some(pa), Some(pb)) => {
                        pa.distance_squared(pb) < radius.wrapping_mul(radius) as f32
                    }
                    _ => false,
                };
                if a_name.eq_ignore_ascii_case("USER") || a_name.eq_ignore_ascii_case("USERcar") {
                    self.update_beacon(tidx, (!within).then(|| BeaconTarget::Actor(arg_val(1))));
                } else if b_name.eq_ignore_ascii_case("USER")
                    || b_name.eq_ignore_ascii_case("USERcar")
                {
                    self.update_beacon(tidx, (!within).then(|| BeaconTarget::Actor(arg_val(0))));
                }
                self.threads[tidx].cond = within;
            }
            "isWithinNav" | "isWithinSqNav" => {
                let nav = self.path_anchor(arg_val(0));
                let actor_name = self.actor_name(arg_val(1)).unwrap_or("");
                let actor = self.resolve_actor_pos(arg_val(1), view).map(|x| x.0);
                let radius = arg_val(2);
                let within = match (nav, actor) {
                    (Some(pn), Some(pa)) => {
                        if name == "isWithinSqNav" {
                            // 0x1000cfed..0x1000d02b is an open XZ square.
                            let delta = (pa - pn).abs();
                            delta.x < radius as f32 && delta.z < radius as f32
                        } else {
                            pa.distance_squared(pn) < radius.wrapping_mul(radius) as f32
                        }
                    }
                    _ => false,
                };
                if actor_name.eq_ignore_ascii_case("USER")
                    || actor_name.eq_ignore_ascii_case("USERcar")
                {
                    self.update_beacon(tidx, nav.filter(|_| !within).map(BeaconTarget::Point));
                }
                self.threads[tidx].cond = within;
            }
            "isDead" => {
                // 0x1000cb0d: nobody, such as an enemy search that found no one, counts as dead.
                self.threads[tidx].cond = arg_val(0) == -1
                    || self
                    .resolve_actor_pos(arg_val(0), view)
                    .is_some_and(|(_, dead)| dead)
                    // 0x1000cb6d: a car whose driver was killed counts too.
                    || self
                        .predicate_car(arg_val(0), view)
                        .is_some_and(|car| car.driver_dead);
            }
            "hpLesser" => {
                // 0x10011048 compares the named structure's integer HP
                // percentage with the third argument (t14 PC 4234).
                let actor = self.actor_name(arg_val(0)).unwrap_or("");
                let threshold = arg_val(if args.len() >= 3 { 2 } else { 1 });
                self.threads[tidx].cond = if let Some(gun) = self.artillery.get(&arg_val(0)) {
                    ((100.0 * gun.shooter.condition_fraction()) as i32) < threshold
                } else if let Some(b) = view
                    .world
                    .breakables
                    .iter()
                    .find(|b| b.name.eq_ignore_ascii_case(actor))
                {
                    ((100.0 * b.hp / b.max_hp) as i32) < threshold
                } else {
                    self.vehicle_index(arg_val(0), view).is_some_and(|i| {
                        let v = &view.vehicles[i];
                        // 0x10011002..0x1001102f sums both pools before division.
                        v.condition_fraction() * 100. < threshold as f32
                    })
                };
            }
            "isAirborne" | "isFlipped" | "isVehicleDrivable" | "isVehicleUsable" => {
                self.threads[tidx].cond = self.predicate_car(arg_val(0), view).is_some_and(|car| {
                    match name.as_str() {
                        // BUNK starts with +19c = 0x400001. Death changes bit 29,
                        // never the airborne bit read by shared virtual +120.
                        "isAirborne" => {
                            !car.spec.is_bunker() && (!car.grounded || car.body_support_only)
                        }
                        "isFlipped" => Self::flipped(car),
                        // CAR +0xbc reads the magnitude of the full velocity.
                        "isVehicleUsable" => {
                            Self::script_drivable(car) && car.velocity.length() <= 2.
                        }
                        _ => Self::script_drivable(car),
                    }
                });
            }
            "isOpen" => {
                let gname = self.actor_name(arg_val(0)).unwrap_or("");
                // 0x10087770 flips the flag at once, so a toggle earlier in this pass counts.
                let flips = actions.iter().filter(|a| {
                    matches!(a, MissionAction::TriggerGate { name }
                        if name.eq_ignore_ascii_case(gname))
                });
                self.threads[tidx].cond = view.world.has_gate(gname)
                    && view.world.is_open(gname) != (flips.count() % 2 == 1);
            }
            "triggerGate" => {
                if let Some(gname) = self.actor_name(arg_val(0)) {
                    actions.push(MissionAction::TriggerGate {
                        name: gname.to_owned(),
                    });
                }
            }
            "isArrived" => {
                // 0x10010df0 clears the flag as it reads it, and guarding never sets it.
                let actor = self.actor_name(arg_val(0)).unwrap_or("").to_owned();
                let pos = self.resolve_actor_pos(arg_val(0), view).map(|x| x.0);
                let on_path = matches!(self.routes.get(&actor), Some(Route::Path { .. }));
                let there = match (self.actor_order(&actor), pos) {
                    (Some(ActorOrder::Goto(_)), _) if on_path => self.path_ends.contains(&actor),
                    (Some(ActorOrder::Goto(dst)), Some(p)) => {
                        let dx = p.x - dst.x;
                        let dz = p.z - dst.z;
                        (dx * dx + dz * dz).sqrt() <= 18.0
                    }
                    _ => false,
                };
                self.threads[tidx].cond = there
                    && if on_path {
                        self.path_ends.remove(&actor)
                    } else {
                        self.arrivals_read.insert(actor)
                    };
            }
            "isAtFollow" => {
                // 0x10010e30 consumes the AI result, without resampling poses.
                let vehicle = self.vehicle_index(arg_val(0), view);
                self.threads[tidx].cond =
                    vehicle.is_some_and(|i| self.at_follow.remove(&view.vehicles[i].id));
            }
            "canSee" => {
                // 0x10010700: a ray 0.8 m above each origin, with no distance limit. Hitting
                // the target itself still counts.
                let a = self.resolve_actor_pos(arg_val(0), view).map(|x| x.0);
                let b = self.resolve_actor_pos(arg_val(1), view).map(|x| x.0);
                self.threads[tidx].cond = a.zip(b).is_some_and(|(a, b)| {
                    let lift = Vec3::Y * 0.8;
                    !view.world.exit_ray_blocked(a + lift, b + lift)
                });
            }
            "allEnemyDead" => {
                self.threads[tidx].cond = !view
                    .vehicles
                    .iter()
                    .any(|v| !v.is_player && v.occupied && !v.destroyed);
            }
            "nearestBlg" => {
                // Match nearestEnemy(origin, out), with an optional third team argument.
                if let Some(&dst) = args.get(1) {
                    let source = arg_val(0);
                    let team = args.get(2).map(|_| arg_val(2));
                    let nearest = self
                        .resolve_actor_pos(source, view)
                        .and_then(|(origin, _)| {
                            self.buildings(view, team)
                                .filter(|(id, b)| !b.broken && *id != source)
                                .map(|(id, b)| (id, b.center.distance_squared(origin)))
                                .min_by(|a, b| a.1.total_cmp(&b.1))
                        });
                    self.write_cell(tidx, dst, nearest.map_or(-1, |(id, _)| id));
                }
            }
            "allBlgDead" => {
                let team = args.first().map(|_| arg_val(0));
                // An absent team or missing placement must not complete an objective.
                let dead = {
                    let mut group = self.buildings(view, team).peekable();
                    group.peek().is_some() && group.all(|(_, b)| b.broken)
                };
                self.threads[tidx].cond = dead;
            }
            "isAttacked" | "isShot" | "isRammed" => {
                let id = arg_val(0);
                let mut hit = false;
                for frame in &mut self.attacks {
                    if let Some(flags) = frame.get_mut(&id) {
                        hit |= match name.as_str() {
                            "isShot" => std::mem::take(&mut flags.shot),
                            "isRammed" => std::mem::take(&mut flags.ram),
                            _ => std::mem::take(flags).attacked,
                        };
                    }
                }
                self.threads[tidx].cond = hit;
            }
            "whoAttacked" | "whoShot" | "whoRammed" => {
                if let Some(&dst) = args.get(1) {
                    let source =
                        self.attack_sources
                            .get(&arg_val(0))
                            .and_then(|s| match name.as_str() {
                                "whoShot" => s.shot,
                                "whoRammed" => s.ram,
                                _ => s.attacked,
                            });
                    // 0x10009729 returns -1 for null, overwriting the destination.
                    self.write_cell(tidx, dst, source.unwrap_or(-1));
                }
            }
            "nearestEnemy" => {
                if let Some((origin, _)) = self.resolve_actor_pos(arg_val(0), view)
                    && let Some(&dst) = args.get(1)
                {
                    let source = arg_val(0);
                    let exclude = self.vehicle_index(source, view);
                    let team = exclude
                        .map(|i| view.vehicles[i].team)
                        .or_else(|| self.driver_teams.get(&source).copied())
                        .or_else(|| {
                            self.actor_name(source)
                                .filter(|n| n.eq_ignore_ascii_case("USER"))
                                .and(self.user_team)
                        })
                        .or_else(|| self.pedestrians.get(&source)?.driver_team)
                        .or_else(|| Some(self.artillery.get(&source)?.shooter.team))
                        .unwrap_or_default();
                    // Story nearestEnemy (0x10009d10..0x10009ed3).
                    // The initial best squared distance is 250000, and
                    // neither a neutral observer nor a neutral candidate
                    // participates. Arena FFA uses its own team mapping.
                    // The list holds every living actor: drivers, people on foot and guns.
                    let nearest = self
                        .script
                        .objects
                        .iter()
                        .enumerate()
                        .filter_map(|(i, name)| {
                            let id = i as i32;
                            let (position, other) = if name.eq_ignore_ascii_case("USER")
                                && *view.control == ControlMode::OnFoot
                            {
                                let ped = &*view.pedestrian;
                                (ped.health > 0.).then_some((ped.position, self.user_team?))?
                            } else if let Some(ped) = self.pedestrians.get(&id) {
                                (ped.health > 0.)
                                    .then(|| (ped.position, self.person_team(id, ped)))?
                            } else if let Some(gun) = self.artillery.get(&id) {
                                (!gun.is_dead()).then_some((gun.position, gun.shooter.team))?
                            } else {
                                let vi = self.vehicle_index(id, view)?;
                                let v = &view.vehicles[vi];
                                (Some(vi) != exclude && v.occupied && v.is_active())
                                    .then_some((v.position, v.team))?
                            };
                            let distance_sq = position.distance_squared(origin);
                            (id != source
                                && team != 0
                                && other != 0
                                && other != team
                                && distance_sq < 250_000.)
                                .then_some((id, distance_sq))
                        })
                        .min_by(|a, b| a.1.total_cmp(&b.1));
                    self.write_cell(tidx, dst, nearest.map_or(-1, |(id, _)| id));
                }
            }
            "isKeypress" => {
                self.threads[tidx].cond = view.any_keypress;
            }
            "camIsArrived" | "isCamDone" | "waitForCamera" => {
                self.threads[tidx].cond = self.pending_camera.is_none();
            }
            _ => {
                self.threads[tidx].cond = false;
            }
        }
    }
}

#[cfg(test)]
fn delayed_result(sim: &mut crate::SimSession, seconds: i32) -> Vec<SimEvent> {
    let rt = sim.mission_runtime.as_ref().unwrap();
    let deadline = rt.result_deadline().unwrap();
    assert_eq!(deadline, sim.sim_time + seconds as f32);
    assert!(!rt.result_locked());
    assert!(
        !sim.events
            .iter()
            .any(|e| matches!(e, SimEvent::MissionResult { .. }))
    );
    loop {
        let events = sim.step(crate::FIXED_DT, &Default::default());
        if sim.sim_time >= deadline {
            assert!(sim.mission_runtime.as_ref().unwrap().result_locked());
            assert_eq!(
                events
                    .iter()
                    .filter(|e| matches!(e, SimEvent::MissionResult { .. }))
                    .count(),
                1
            );
            return events;
        }
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, SimEvent::MissionResult { .. }))
        );
    }
}

#[cfg(test)]
mod tests {
    mod wave129;
    use super::*;
    use crate::{FIXED_DT, SimSession, modes::GameMode, tests::load_test_session_mode};
    use i82_formats::slc::{SlcInstruction, SlcThreadInit};
    use i82_vfs::{LocalDirProvider, VfsProvider};

    // None of the retail instruction streams calls these two commands. Keep
    // the loaded command/object tables and run a small probe through the VM.
    fn probe(sim: &mut SimSession, team: Option<i32>) -> (i32, bool) {
        use SlcOpcode::{ArgVal, CallBuiltin};
        let mut script = sim.mission_runtime.take().unwrap().script;
        let command = |name| script.commands.iter().position(|n| n == name).unwrap() as i32;
        let user = script
            .objects
            .iter()
            .position(|n| n.eq_ignore_ascii_case("user"))
            .unwrap();
        let mut code = vec![(ArgVal, -4), (ArgVal, -3)];
        if team.is_some() {
            code.push((ArgVal, -2));
        }
        code.push((CallBuiltin, command("nearestBlg")));
        if team.is_some() {
            code.push((ArgVal, -2));
        }
        code.extend([
            (CallBuiltin, command("allBlgDead")),
            (ArgVal, -3),
            (CallBuiltin, command("destroy")),
        ]);
        script.instructions = code
            .into_iter()
            .map(|(op, arg)| SlcInstruction {
                opcode: op as i32,
                arg,
            })
            .collect();
        script.globals = vec![user as i32, 99, team.unwrap_or_default()];
        script.threads = vec![SlcThreadInit {
            initial_pc: 0,
            param_count: 3,
            initial_slots: vec![0, 1, 2],
        }];
        sim.mission_runtime = Some(MissionRuntime::new(script, ObxObjectives::default()));
        sim.step_mission_runtime(FIXED_DT, false);
        let rt = sim.mission_runtime.as_ref().unwrap();
        (rt.globals[1], rt.threads[0].cond)
    }

    fn tick(sim: &mut SimSession, count: usize) {
        for _ in 0..count {
            sim.sim_time += FIXED_DT;
            sim.step_mission_runtime(FIXED_DT, true);
        }
    }
    fn target(sim: &SimSession, name: &str) -> (u32, Vec3) {
        let b = sim
            .world
            .breakables
            .iter()
            .find(|p| p.name == name)
            .unwrap();
        (b.prop_id, b.center)
    }

    fn actor(sim: &SimSession, name: &str) -> usize {
        sim.vehicles
            .iter()
            .position(|v| v.matches_actor(name))
            .unwrap_or_else(|| panic!("missing {name}"))
    }

    fn demolish(sim: &mut SimSession, name: &str) {
        let (id, _) = target(sim, name);
        sim.destroy_mission_building(id);
        tick(sim, 3);
    }

    // Isolate the original thread and its global references. When starting
    // mid-thread, provide the locals normally allocated by the prologue.
    fn retail_thread(sim: &mut SimSession, entry: usize, pc: usize, locals: usize) {
        let rt = sim.mission_runtime.as_mut().unwrap();
        let init = rt
            .script
            .threads
            .iter()
            .find(|t| t.initial_pc as usize == entry)
            .unwrap();
        let mut stack: Vec<_> = init.initial_slots[..init.param_count as usize]
            .iter()
            .map(|&g| StackCell::GlobalRef(g as usize))
            .collect();
        stack.push(StackCell::Int(0));
        let bp = stack.len();
        stack.push(StackCell::Int(entry as i32));
        stack.resize(stack.len() + locals, StackCell::Int(0));
        rt.threads = vec![VmThread {
            stack,
            bp,
            pc,
            cond: false,
            args: vec![],
            finished: false,
        }];
    }

    // Stop just after a retail instruction without modifying its operands,
    // then restore the next instruction for subsequent VM ticks.
    fn through(sim: &mut SimSession, pc: usize) {
        let inst = &mut sim.mission_runtime.as_mut().unwrap().script.instructions[pc + 1];
        let saved = *inst;
        *inst = SlcInstruction {
            opcode: SlcOpcode::YieldJump as i32,
            arg: (pc + 1) as i32,
        };
        tick(sim, 1);
        let rt = sim.mission_runtime.as_mut().unwrap();
        rt.script.instructions[pc + 1] = saved;
        assert_eq!(rt.threads[0].pc, pc + 1, "did not reach PC {pc}");
    }

    fn stage_trip_car(car: &mut VehicleState, position: Vec3, forward: Vec3, speed: f32) {
        car.position = position;
        car.rotation = Quat::from_rotation_arc(Vec3::Z, forward);
        car.yaw = crate::vehicle::heading_angle(forward.x, forward.z);
        car.velocity = forward * speed;
        car.angular_velocity = Vec3::ZERO;
    }

    // Stage positions, input and low-HP targets. The retail threads own every change to
    // objectives, globals, control, timers and verdicts.
    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave128_trip_progression() {
        use crate::PlayerCommand;

        for (level, limit, expected_kills, expected) in [
            ("t03", 1050, 0, &[&[1, 2][..], &[2, 3], &[]][..]),
            ("t04", 3100, 7, &[&[1][..], &[1, 2], &[]]),
            ("t06", 2800, 2, &[&[1][..], &[3], &[4], &[5], &[]]),
            ("t07", 1600, 4, &[&[1][..], &[], &[2], &[]]),
            ("t12", 1500, 0, &[&[1][..], &[1, 2], &[]]),
            (
                "t16",
                4700,
                12,
                &[&[1][..], &[2], &[2, 5], &[2, 6], &[2, 7], &[2, 8], &[]],
            ),
            (
                "t23",
                4400,
                0,
                &[&[1][..], &[4], &[3, 4], &[4], &[5], &[6], &[]],
            ),
            ("t24", 2150, 1, &[&[1][..], &[2], &[]]),
        ] {
            let Some(mut sim) = load_test_session_mode(level, GameMode::KillFest, true) else {
                return;
            };
            let mut phases = Vec::new();
            let mut previous = BTreeSet::new();
            let mut kills = Vec::new();
            let mut results = Vec::new();
            let mut announced = None;
            for t in 0..limit {
                let rt = sim.mission_runtime.as_ref().unwrap();
                let mut cmd = PlayerCommand::default();
                // Allow the t16 guard threads to observe phase 1 before skipping.
                if (t < 120 && (level != "t16" || t >= 20))
                    || matches!((level, t), ("t07" | "t12" | "t16", 200..) | ("t24", 850..))
                {
                    cmd.vehicle.throttle = 0.41;
                }
                let approach = match (level, t) {
                    ("t03", 150) => Some((rt.placements[&2].0, 50., Vec3::Z)),
                    ("t12", 420) => Some((rt.path_anchor(17).unwrap(), 74., Vec3::X)),
                    ("t12", 810) => Some((rt.path_anchor(21).unwrap(), 72., Vec3::X)),
                    ("t16", 150) => Some((
                        sim.vehicles[actor(&sim, "DedSSSCar")].position,
                        50.,
                        Vec3::Z,
                    )),
                    ("t24", 1120) => Some((rt.path_anchor(3).unwrap(), 5., Vec3::X)),
                    ("t24", 1650) => Some((rt.path_anchor(5).unwrap(), 60., Vec3::X)),
                    _ => None,
                };
                if let Some((dest, radius, forward)) = approach {
                    let start = dest - forward * (radius + 8.);
                    let height = sim.world.sample_ground(start).height + 0.1;
                    stage_trip_car(&mut sim.vehicles[0], start.with_y(height), forward, 18.);
                }
                // The C wave starts hidden. Enter its activation radius
                // before firing so the projectiles encounter live cars.
                if level == "t07" && t == 190 {
                    let pos = sim.vehicles[actor(&sim, "C1")].position;
                    stage_trip_car(&mut sim.vehicles[0], pos - Vec3::Z * 25., Vec3::Z, 0.);
                }
                // PC 6266 needs a surviving pursuer at chaseEndPoint.
                // Leave the pursuers behind after the final teleport.
                if level == "t06" && t == 1600 {
                    let pos = rt.path_anchor(47).unwrap();
                    let i = ["Dickie3", "Dickie4", "Dickie5"]
                        .iter()
                        .find_map(|name| {
                            sim.vehicles
                                .iter()
                                .position(|v| v.matches_actor(name) && v.is_active())
                        })
                        .unwrap();
                    stage_trip_car(&mut sim.vehicles[i], pos, Vec3::Z, 0.);
                    stage_trip_car(&mut sim.vehicles[0], pos - Vec3::Z * 30., Vec3::Z, 0.);
                }
                if level == "t06" && t == 2150 {
                    let pos = rt.path_anchor(45).unwrap();
                    stage_trip_car(&mut sim.vehicles[0], pos, Vec3::Z, 0.);
                }
                // Start the firing cadence at 630, before the ninth guard
                // can die to another actor during the approach.
                let guard = if level == "t16" && t >= 630 && (t - 630) % 80 == 0 {
                    (1..=12)
                        .map(|i| format!("Bronco{i}"))
                        .find(|n| sim.vehicles[actor(&sim, n)].is_active())
                } else {
                    None
                };
                let victim = match (level, t) {
                    ("t04", 660) => Some("A1"),
                    ("t04", 780) => Some("A2"),
                    ("t04", 1000) => Some("A3"),
                    ("t04", 1200) => Some("A4"),
                    ("t04", 1450) => Some("B1"),
                    ("t04", 1650) => Some("B2"),
                    ("t04", 1850) => Some("B3"),
                    ("t07", 850) => Some("realRank"),
                    ("t16", _) => guard.as_deref(),
                    ("t06", 950) => Some("DickieLeader"),
                    ("t06", 1080) => Some("Dickie2"),
                    ("t07", 200) => Some("C1"),
                    ("t07", 320) => Some("C2"),
                    ("t07", 440) => Some("C3"),
                    ("t24", 850) => Some("blockG1"),
                    ("t24", 940) => Some("blockG2"),
                    _ => None,
                };
                if let Some(name) = victim {
                    let i = actor(&sim, name);
                    let victim = &mut sim.vehicles[i];
                    assert!(victim.is_active(), "{level} {name}");
                    if level == "t04" && t >= 1000 {
                        // Use the clear firing lane from A2 for the remaining waves.
                        stage_trip_car(victim, Vec3::new(1077., 3., 707.), Vec3::Z, 0.);
                    }
                    // Keep blockG2 alive for the nearest-enemy branch at PC 4427.
                    if name != "blockG2" {
                        victim.armor = 0.;
                        victim.internal = 1.;
                    }
                    let pos = victim.position;
                    if level == "t04" {
                        assert_eq!(sim.player_control, ControlMode::OnFoot);
                        sim.pedestrian.position = pos - Vec3::Z * 15.;
                        sim.pedestrian.yaw = 0.;
                        cmd.pedestrian.fire_handgun = true;
                    } else {
                        stage_trip_car(&mut sim.vehicles[0], pos - Vec3::Z * 10., Vec3::Z, 0.);
                        cmd.fire_hardpoint = Some(0);
                    }
                }
                if level == "t24" && t == 1120 {
                    let i = actor(&sim, "blockG2");
                    assert!(sim.vehicles[i].is_active());
                    let pos = rt.path_anchor(3).unwrap() - Vec3::X * 90.;
                    stage_trip_car(&mut sim.vehicles[i], pos, Vec3::Z, 0.);
                }
                if level == "t23" {
                    cmd.toggle_exit_enter = matches!(t, 150 | 210 | 310 | 2750 | 3000);
                    let exit = rt.path_anchor(15).unwrap();
                    match t {
                        // The road drops away here: put the car down before getting out.
                        150 => {
                            let car = &mut sim.vehicles[0];
                            car.velocity = Vec3::ZERO;
                            car.position.y = sim.world.sample_ground(car.position).height;
                        }
                        210 | 310 | 2750 => {
                            assert_eq!(sim.player_control, ControlMode::OnFoot);
                            let name = match t {
                                210 => "Switch1",
                                310 => "Switch2",
                                _ => "Switch4",
                            };
                            let sw = sim
                                .world
                                .switches
                                .iter()
                                .find(|s| s.name.eq_ignore_ascii_case(name))
                                .unwrap();
                            sim.pedestrian.position = sw.position + sw.forward;
                            sim.pedestrian.yaw = (-sw.forward.x).atan2(-sw.forward.z);
                        }
                        600 => sim.pedestrian.position = rt.path_anchor(37).unwrap(),
                        700 => sim.pedestrian.position = rt.path_anchor(28).unwrap(),
                        // Fire from the courtyard side of the two southern generators.
                        800..=1900 if t % 100 == 0 => {
                            let b = sim
                                .world
                                .breakables
                                .iter_mut()
                                .find(|b| b.name.starts_with("TurretPower") && !b.broken)
                                .unwrap();
                            b.hp = 1.;
                            let dir = if b.center.z < 1800. {
                                -Vec3::Z
                            } else {
                                Vec3::Z
                            };
                            sim.pedestrian.position =
                                b.center - dir * (b.half_extents.z + 3.) - Vec3::Y;
                            sim.pedestrian.velocity = Vec3::ZERO;
                            sim.pedestrian.yaw = dir.x.atan2(dir.z);
                            // Nobody dodges for this walk, and the guards do hit.
                            sim.pedestrian.health = 3000.;
                            cmd.pedestrian.fire_handgun = true;
                        }
                        2600 => {
                            stage_trip_car(&mut sim.vehicles[0], exit - Vec3::Z * 60., Vec3::Z, 0.)
                        }
                        3000 => {
                            assert_eq!(rt.globals[94], 12);
                            let car = &mut sim.vehicles[0];
                            stage_trip_car(car, exit - Vec3::Z * 50., Vec3::Z, 0.);
                            let d = car.rotation * car.spec.ped_door_local;
                            sim.pedestrian.position = car.position + d;
                            sim.pedestrian.yaw = (-d.x).atan2(-d.z);
                        }
                        3700 => {
                            assert_eq!(
                                sim.player_control,
                                ControlMode::InVehicle(sim.vehicles[0].id)
                            );
                            assert_eq!(Some(rt.globals[20]), rt.vehicle_handle(&sim.vehicles[0]));
                            stage_trip_car(&mut sim.vehicles[0], exit, Vec3::Z, 0.);
                        }
                        _ => {}
                    }
                }
                for event in sim.step(FIXED_DT, &cmd) {
                    match event {
                        SimEvent::VehicleDestroyed {
                            target_id,
                            attacker_id: Some(1),
                            ..
                        } => kills.push((t, target_id)),
                        SimEvent::MissionResult { succeeded, .. } => results.push((t, succeeded)),
                        _ => {}
                    }
                }
                let rt = sim.mission_runtime.as_ref().unwrap();
                assert!(!rt.is_failed(), "{level} tick {t}");
                if previous != rt.active_objectives {
                    phases.push((t, rt.active_objectives.iter().copied().collect::<Vec<_>>()));
                    previous.clone_from(&rt.active_objectives);
                }
                if rt.is_succeeded() && announced.is_none() {
                    assert!(!rt.result_locked());
                    announced = Some(t);
                }
            }
            let rt = sim.mission_runtime.as_ref().unwrap();
            println!(
                "Trip {level} phases {phases:?} kills {kills:?} announced {announced:?} results {results:?}"
            );
            assert_eq!(
                phases.iter().map(|(_, p)| p.as_slice()).collect::<Vec<_>>(),
                expected,
                "{level}"
            );
            assert_eq!(kills.len(), expected_kills, "{level}");
            assert_eq!(results.len(), 1, "{level}");
            assert!(
                results[0].1 && results[0].0 > announced.unwrap() && rt.result_locked(),
                "{level}"
            );
            match level {
                "t04" => assert_eq!(rt.globals[25], 4),
                // The handle of the pursuer staged at chaseEndPoint: whoever lived that long.
                "t06" => {
                    assert!((5..=7).contains(&rt.globals[22]));
                    assert_eq!(rt.globals[23], 9);
                }
                "t07" => assert_eq!(rt.globals[47], 5),
                "t16" => {
                    // CAR leaves the collision list at 0x1006844f.
                    // The waiting Broncos can be hit before the script wakes them.
                    assert_eq!(kills[8], (1271, 11));
                    assert_eq!((rt.globals[52], rt.globals[81]), (5, 12));
                }
                "t23" => assert_eq!((rt.globals[74], rt.globals[94]), (3, 12)),
                "t24" => {
                    // No push from the wreck at 853 after 0x1006844f.
                    // Path 3 and the result both move three ticks later.
                    // Pole colliders (0x100b0857) and tire slip (0x100cc7a0) shift the last two again,
                    // and so do shots that only meet visible faces (0x100eba20).
                    assert_eq!(
                        phases.iter().map(|p| p.0).collect::<Vec<_>>(),
                        [752, 1153, 1816]
                    );
                    assert_eq!(kills, [(853, 7)]);
                    assert_eq!(announced, Some(1816));
                    assert_eq!(results, [(2056, true)]);
                }
                _ => {}
            }
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave277_the_cut_lines_of_the_t16_meeting_come_back() {
        let lines = |restore: bool| {
            let mut sim = load_test_session_mode("t16", GameMode::KillFest, true)?;
            sim.cheat_freeze_ai = true;
            let rt = sim.mission_runtime.as_mut().unwrap();
            assert_eq!(restore, restore && rt.restore_cut_scenes("t16.msa"));
            retail_thread(&mut sim, 4215, 4906, 4);
            let mut heard = Vec::new();
            for _ in 0..80 * 90 {
                sim.step(FIXED_DT, &crate::PlayerCommand::default());
                for event in std::mem::take(&mut sim.events) {
                    if let crate::SimEvent::MissionVo { clip } = event {
                        heard.push(clip.trim_end_matches(".wav").to_string());
                    }
                }
            }
            Some(heard)
        };
        let (Some(cut), Some(whole)) = (lines(false), lines(true)) else {
            return;
        };
        println!("T {cut:?}");
        println!("T {whole:?}");
        assert!(!cut.iter().any(|l| l == "an116v05"));
        let back = [
            "an116a03", "an116v04", "an116v05", "an116a06", "an116v07", "an116v08", "an116v09",
            "an116v10",
        ];
        let at = whole.iter().position(|l| l == back[0]).unwrap();
        assert_eq!(whole[at..at + back.len()], back);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave128_t06_no_survivors() {
        let Some(mut sim) = load_test_session_mode("t06", GameMode::KillFest, true) else {
            return;
        };
        let mut results = Vec::new();
        for t in 0..1900 {
            let mut cmd = crate::PlayerCommand::default();
            if t < 120 {
                cmd.vehicle.throttle = 0.3;
            }
            if let Some(i) = [950, 1080, 1160, 1240, 1320]
                .iter()
                .position(|&tick| tick == t)
            {
                let index = actor(
                    &sim,
                    ["DickieLeader", "Dickie2", "Dickie3", "Dickie4", "Dickie5"][i],
                );
                let victim = &mut sim.vehicles[index];
                victim.armor = 0.;
                victim.internal = 1.;
                let pos = victim.position;
                stage_trip_car(&mut sim.vehicles[0], pos - Vec3::Z * 10., Vec3::Z, 0.);
                cmd.fire_hardpoint = Some(0);
            }
            for event in sim.step(FIXED_DT, &cmd) {
                if let SimEvent::MissionResult { succeeded, .. } = event {
                    results.push((t, succeeded));
                }
            }
        }
        let rt = sim.mission_runtime.as_ref().unwrap();
        println!("t06 loss {results:?} {:?}", &rt.globals[23..27]);
        assert_eq!(rt.globals[26], 5);
        assert!(rt.is_failed() && rt.result_locked());
        assert!(matches!(results.as_slice(), [(_, false)]));
    }

    // Keep every retail thread and the live clock. Stage the approach
    // outside each trigger, then cross it under normal physics and input.
    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave126_trip_progression() {
        use crate::PlayerCommand;

        fn face(car: &mut VehicleState, position: Vec3, forward: Vec3, speed: f32) {
            car.position = position;
            car.rotation = Quat::from_rotation_arc(Vec3::Z, forward);
            car.yaw = crate::vehicle::heading_angle(forward.x, forward.z);
            car.velocity = forward * speed;
            car.angular_velocity = Vec3::ZERO;
        }

        for (level, limit) in [
            ("t01", 900),
            ("t05", 400),
            ("t08", 2100),
            ("t21", 1900),
            ("t25", 700),
        ] {
            let Some(mut sim) = load_test_session_mode(level, GameMode::KillFest, true) else {
                return;
            };
            let mut phases = Vec::new();
            let mut shots = Vec::new();
            let mut results = Vec::new();
            let mut previous = BTreeSet::new();
            let mut cameras = Vec::new();
            let mut announced = None;
            for t in 0..limit {
                let mut cmd = PlayerCommand::default();
                let rt = sim.mission_runtime.as_ref().unwrap();
                let approach = match (level, t) {
                    ("t01", 120) => Some((19, 25., Vec3::X)),
                    ("t01", 240) => Some((20, 40., Vec3::Z)),
                    ("t05", 120) => Some((6, 15., Vec3::Z)),
                    ("t08", 610) => Some((4, 50., Vec3::Z)),
                    ("t21", 500) => Some((0, 40., Vec3::Z)),
                    _ => None,
                };
                if let Some((path, radius, forward)) = approach {
                    let dest = rt.path_anchor(path).unwrap();
                    if level == "t21" || (level == "t01" && path == 19) {
                        assert_eq!(rt.active_beacon(), Some(dest));
                    }
                    face(
                        &mut sim.vehicles[0],
                        dest - forward * (radius + 8.),
                        forward,
                        18.,
                    );
                }
                if t < 120
                    || matches!(
                        (level, t),
                        ("t01" | "t05" | "t25", 120..210)
                            | ("t01", 240..460)
                            | ("t08", 610..700)
                            | ("t21", 500..590)
                    )
                {
                    cmd.vehicle.throttle = 0.3;
                }
                if level == "t25" && t == 0 {
                    // Standing idle next to the robot is fatal, and not what this plays.
                    for loadout in &mut sim.vehicle_weapons[1..] {
                        loadout.clear();
                    }
                }
                if level == "t01" {
                    cmd.toggle_exit_enter = t == 360;
                    if t == 400 {
                        assert_eq!(sim.player_control, ControlMode::OnFoot);
                        sim.pedestrian.position = rt.path_anchor(20).unwrap() - Vec3::Z * 13.;
                        sim.pedestrian.yaw = 0.;
                    }
                    if (400..540).contains(&t) {
                        cmd.pedestrian.move_forward = 1.;
                    }
                }

                // One-hit targets. The actual weapon, flight, damage, death
                // and cross-thread counters all run through SimSession.
                let target = match (level, t) {
                    ("t05", 220) => Some("wavetwo1"),
                    ("t05", 300) => Some("wavetwo2"),
                    ("t25", 220) => Some("ronny"),
                    _ => None,
                };
                if let Some(name) = target {
                    let i = actor(&sim, name);
                    let victim = &mut sim.vehicles[i];
                    assert!(victim.is_active());
                    victim.armor = 0.;
                    victim.internal = 1.;
                    let pos = victim.position;
                    if level == "t25" {
                        assert_eq!(rt.active_beacon(), Some(pos));
                        sim.pedestrian.position = pos - Vec3::Z * 15.;
                        sim.pedestrian.yaw = 0.;
                        cmd.pedestrian.fire_handgun = true;
                    } else {
                        face(&mut sim.vehicles[0], pos - Vec3::Z * 10., Vec3::Z, 0.);
                        cmd.fire_hardpoint = Some(usize::from(t == 220));
                    }
                }
                let events = sim.step(FIXED_DT, &cmd);
                for event in events {
                    match event {
                        SimEvent::VehicleDestroyed { target_id, .. }
                            if matches!(level, "t05" | "t25") =>
                        {
                            shots.push((t, target_id))
                        }
                        SimEvent::MissionResult { succeeded, .. } => results.push((t, succeeded)),
                        _ => {}
                    }
                }
                let rt = sim.mission_runtime.as_ref().unwrap();
                assert!(!rt.is_failed(), "{level} tick {t}");
                if previous != rt.active_objectives {
                    phases.push((t, rt.active_objectives.iter().copied().collect::<Vec<_>>()));
                    previous.clone_from(&rt.active_objectives);
                }
                if level == "t08" && rt.globals[145] == 3 {
                    let state = (rt.globals[146], rt.presentation.camera_fov_degrees.unwrap());
                    if cameras.last() != Some(&state) {
                        cameras.push(state);
                    }
                }
                if rt.is_succeeded() && announced.is_none() {
                    assert!(!rt.result_locked() && rt.active_beacon().is_none());
                    if level == "t25" {
                        // PC 4551 writes phase 3 after successAll in this pass.
                        assert_eq!(rt.globals[18], 3);
                    }
                    announced = Some(t);
                }
            }
            let rt = sim.mission_runtime.as_ref().unwrap();
            let active: Vec<_> = phases.iter().map(|(_, p)| p.as_slice()).collect();
            let expected: &[usize] = match level {
                "t01" => {
                    assert_eq!(active, [&[1][..], &[5], &[]]);
                    &[1, 5]
                }
                "t05" => {
                    assert_eq!(active, [&[1][..], &[2], &[], &[3]]);
                    assert_eq!(rt.globals[82], 2);
                    assert_eq!(shots.len(), 2);
                    assert_eq!(phases[2].0, shots[1].0);
                    assert_eq!(phases[3].0, shots[1].0 + 1);
                    &[1, 2]
                }
                "t08" => {
                    assert_eq!(active, [&[1][..], &[]]);
                    assert_eq!(cameras, [(1, 60.), (2, 30.), (3, 15.), (4, 60.), (5, 30.)]);
                    &[1]
                }
                "t21" => {
                    assert_eq!(active, [&[1][..], &[1, 2], &[]]);
                    assert_eq!(rt.globals[74], 2);
                    &[1, 2]
                }
                "t25" => {
                    assert_eq!(active, [&[1][..], &[]]);
                    assert_eq!(shots.len(), 1);
                    assert_eq!(announced, Some(shots[0].0));
                    &[1]
                }
                _ => unreachable!(),
            };
            assert!(
                rt.completed_objectives
                    .iter()
                    .copied()
                    .eq(expected.iter().copied())
            );
            if level == "t05" {
                assert!(results.is_empty() && announced.is_none());
            } else {
                assert!(rt.result_locked() && matches!(results.as_slice(), [(_, true)]));
            }
            println!(
                "Trip {level} phases {phases:?} kills {shots:?} announced {announced:?} results {results:?}"
            );
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave125_trip_chapters() {
        for (
            level,
            cars,
            track,
            fov,
            entry,
            locals,
            win,
            start,
            delay,
            death,
            fail_pc,
            lose,
            quip,
        ) in [
            (
                "t01",
                12,
                5,
                None,
                4674,
                1,
                4721,
                4717,
                1,
                2731,
                2804,
                2809,
                Some("Hi. You're dead."),
            ),
            (
                "t03",
                15,
                4,
                Some(60.),
                5848,
                3,
                5921,
                5917,
                2,
                2731,
                2804,
                2809,
                Some("Not good. Not good."),
            ),
            (
                "t05",
                24,
                3,
                Some(90.),
                5340,
                1,
                5388,
                5380,
                1,
                2731,
                2804,
                2809,
                None,
            ),
            (
                "t06",
                15,
                9,
                None,
                5402,
                1,
                5434,
                5428,
                3,
                2731,
                2804,
                2809,
                Some("Ooh... that looked painful."),
            ),
            (
                "t08",
                6,
                2,
                Some(45.),
                5137,
                2,
                5542,
                5538,
                3,
                5559,
                6067,
                6073,
                Some("Don't think you're digging your way out of that one."),
            ),
            (
                "t21",
                22,
                10,
                None,
                4215,
                1,
                4917,
                4913,
                3,
                6319,
                6334,
                6349,
                Some("Sizzle..."),
            ),
            (
                "t23",
                25,
                5,
                Some(60.),
                4125,
                2,
                4933,
                4929,
                5,
                2641,
                2714,
                2719,
                Some("Ouch. Taurus sleeps with the feces... er, fishes."),
            ),
            (
                "t25",
                7,
                8,
                None,
                4518,
                4,
                4546,
                4540,
                5,
                2731,
                2804,
                2809,
                Some("Elvis has left the building..."),
            ),
        ] {
            let Some(mut sim) = load_test_session_mode(level, GameMode::KillFest, true) else {
                return;
            };
            let cmd = crate::PlayerCommand {
                vehicle: crate::VehicleInput {
                    throttle: 0.3,
                    ..Default::default()
                },
                ..Default::default()
            };
            for _ in 0..120 {
                sim.step(FIXED_DT, &cmd);
            }
            let rt = sim.mission_runtime.as_ref().unwrap();
            assert_eq!(sim.vehicles.len(), cars);
            assert_eq!(rt.presentation.music_track, Some(track));
            assert!(!rt.presentation.music_paused);
            assert_eq!(rt.presentation.camera_fov_degrees, fov);
            assert_eq!(
                rt.active_objectives,
                if level == "t03" {
                    BTreeSet::from([1, 2])
                } else {
                    BTreeSet::from([1])
                }
            );
            assert_eq!(rt.active_beacon().is_some(), matches!(level, "t01" | "t25"));
            assert!(rt.result_deadline().is_none());
            for (success, entry, pc, call, n) in [
                (true, entry, start, win, locals),
                (false, death, fail_pc, lose, 1),
            ] {
                let mut branch = sim.clone();
                retail_thread(&mut branch, entry, pc, n);
                branch.mission_runtime.as_mut().unwrap().cb_remaining_secs = 0.;
                if success && level == "t05" {
                    // Strict 120 decisecond gate, with a zero local timer.
                    branch.sim_time = 11.98;
                    branch.step(FIXED_DT, &Default::default());
                    assert!(
                        branch
                            .mission_runtime
                            .as_ref()
                            .unwrap()
                            .result_deadline()
                            .is_none()
                    );
                    retail_thread(&mut branch, entry, pc, n);
                    branch.sim_time = 12.01;
                }
                let events = branch.step(FIXED_DT, &Default::default());
                let rt = branch.mission_runtime.as_ref().unwrap();
                // 0x1000e7d5 continues through the epilogue or camera loop.
                match call {
                    5921 => assert_eq!(rt.threads[0].pc, 5939),
                    5434 => assert_eq!(rt.threads[0].pc, 5446),
                    5542 => assert_eq!(rt.threads[0].pc, 5552),
                    6073 => assert_eq!(rt.threads[0].pc, 6088),
                    _ => assert!(rt.threads[0].finished, "{level} {call}"),
                }
                assert_eq!((rt.is_succeeded(), rt.is_failed()), (success, !success));
                assert!(rt.active_objectives.is_empty() && rt.active_beacon().is_none());
                // A failure shows its own sentence alone (0x1000c131).
                let shown = match quip {
                    Some(sentence) if !success => sentence,
                    _ if success => "Mission Successful",
                    _ => "Mission Failed",
                };
                assert!(
                    events
                        .iter()
                        .any(|e| matches!(e,SimEvent::FeedMessage(m) if m.starts_with(shown))),
                    "{level}"
                );
                if level == "t21" && !success {
                    assert!(
                        events
                            .iter()
                            .any(|e| matches!(e, SimEvent::MissionVo { .. }))
                    );
                }
                let seconds = if success {
                    delay
                } else if level == "t21" {
                    6
                } else {
                    3
                };
                let events = delayed_result(&mut branch, seconds);
                assert!(events.iter().any(|e| matches!(e,SimEvent::MissionResult{succeeded,quip:q} if *succeeded==success && q.as_deref()==if success {None} else {quip})), "{level}");
                assert!(
                    !branch
                        .step(FIXED_DT, &Default::default())
                        .iter()
                        .any(|e| matches!(e, SimEvent::MissionResult { .. }))
                );
            }
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave124_trip_chapters() {
        for (level, cars, track, fov, entry, locals, win, death, lose, quip) in [
            (
                "t04",
                10,
                6,
                Some(60.),
                4624,
                1,
                4693,
                2653,
                2731,
                "Ouch. That'll leave a mark.",
            ),
            (
                "t07",
                12,
                7,
                Some(60.),
                5302,
                0,
                5340,
                2731,
                2809,
                "The mines make a fitting grave.",
            ),
            (
                "t12",
                24,
                3,
                None,
                5371,
                1,
                5436,
                2731,
                2809,
                "Death becomes you.",
            ),
            (
                "t16",
                22,
                8,
                Some(45.),
                4215,
                4,
                5410,
                2731,
                2809,
                "...I wonder what they'll do with your bodies...",
            ),
            (
                "t24",
                8,
                7,
                None,
                4605,
                0,
                4625,
                2641,
                2719,
                "You want fries with that?",
            ),
        ] {
            let Some(mut sim) = load_test_session_mode(level, GameMode::KillFest, true) else {
                return;
            };
            let cmd = crate::PlayerCommand {
                vehicle: crate::VehicleInput {
                    throttle: 0.3,
                    ..Default::default()
                },
                ..Default::default()
            };
            for _ in 0..120 {
                sim.step(FIXED_DT, &cmd);
            }
            let rt = sim.mission_runtime.as_ref().unwrap();
            assert_eq!(sim.vehicles.len(), cars);
            assert_eq!(rt.presentation.camera_fov_degrees, fov);
            assert_eq!(rt.presentation.music_track, Some(track));
            assert_eq!(rt.presentation.music_paused, level == "t24");
            assert_eq!(rt.active_objectives.contains(&1), level != "t24");
            match level {
                "t04" => {
                    let hide = |o: &&ActorOrder| matches!(o, ActorOrder::Hide);
                    assert_eq!(rt.actor_orders.values().filter(hide).count(), 5);
                    assert_eq!(rt.active_beacon(), Some(rt.pedestrians[&1].position));
                }
                "t07" => {
                    assert!(
                        rt.objectives
                            .get_one_based(4)
                            .unwrap()
                            .contains("headlights")
                    );
                    for name in ["C1", "C2", "C3"] {
                        assert_eq!(rt.actor_aggression(name), Some(2));
                    }
                }
                "t16" => assert_eq!(
                    rt.objectives.get_one_based(4),
                    Some("Kill all Base guards.")
                ),
                "t24" => {
                    let nav = rt.path_anchor(3).unwrap();
                    retail_thread(&mut sim, 4399, 4399, 0);
                    sim.mission_runtime.as_mut().unwrap().globals[35] = 2;
                    tick(&mut sim, 1);
                    assert_eq!(sim.active_mission_beacon(), Some(nav));
                    sim.vehicles[0].position = nav;
                    through(&mut sim, 4419);
                    assert_eq!(sim.active_mission_beacon(), None);
                }
                _ => {}
            }
            // Exercise both original terminal blocks starting at isCBEmpty.
            for (success, entry, pc, locals) in
                [(true, entry, win, locals), (false, death, lose, 1)]
            {
                let mut branch = sim.clone();
                retail_thread(&mut branch, entry, pc - if success { 4 } else { 5 }, locals);
                branch.mission_runtime.as_mut().unwrap().cb_remaining_secs = 0.;
                branch.step(FIXED_DT, &crate::PlayerCommand::default());
                let rt = branch.mission_runtime.as_ref().unwrap();
                match pc {
                    4693 => assert_eq!(rt.threads[0].pc, 4709),
                    5340 => assert_eq!(rt.threads[0].pc, 5359),
                    4625 => assert_eq!(rt.threads[0].pc, 4644),
                    _ => assert!(rt.threads[0].finished, "{level} {pc}"),
                }
                assert!(rt.active_beacon().is_none() && rt.active_objectives.is_empty());
                let delay = match (success, level) {
                    (true, "t04") => 4,
                    (true, "t07") => 5,
                    _ => 3,
                };
                let events = delayed_result(&mut branch, delay);
                let results = events
                    .iter()
                    .filter_map(|e| match e {
                        SimEvent::MissionResult { succeeded, quip } => {
                            Some((*succeeded, quip.as_deref()))
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                assert_eq!(results, [(success, (!success).then_some(quip))], "{level}");
                assert!(
                    !branch
                        .step(FIXED_DT, &Default::default())
                        .iter()
                        .any(|e| matches!(e, SimEvent::MissionResult { .. }))
                );
            }
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave124_t16_square_patrol_and_t03_notify() {
        let Some(mut sim) = load_test_session_mode("t16", GameMode::KillFest, true) else {
            return;
        };
        let bronco = actor(&sim, "Bronco4");
        retail_thread(&mut sim, 6173, 6173, 0);
        through(&mut sim, 6187);
        assert_eq!(
            sim.mission_runtime
                .as_ref()
                .unwrap()
                .actor_aggression("Bronco4"),
            Some(2)
        );
        for first in [6291, 6395, 6443, 6502, 6554, 6601] {
            for i in 0..4 {
                let pc = first + 8 * i;
                let nav = sim
                    .mission_runtime
                    .as_ref()
                    .unwrap()
                    .path_anchor(49 + i as i32)
                    .unwrap();
                for (dx, dz, expected) in [(49., -49., true), (50., 0., false), (0., -50., false)] {
                    sim.vehicles[bronco].position = nav + Vec3::new(dx, 300., dz);
                    retail_thread(&mut sim, 6173, pc - 4, 5);
                    through(&mut sim, pc);
                    assert_eq!(
                        sim.mission_runtime.as_ref().unwrap().threads[0].cond,
                        expected,
                        "PC {pc}"
                    );
                }
            }
        }
        let mut sim = load_test_session_mode("t03", GameMode::KillFest, true).unwrap();
        retail_thread(&mut sim, 4589, 4597, 1);
        sim.mission_runtime
            .as_mut()
            .unwrap()
            .presentation
            .notification = Some(7);
        through(&mut sim, 4599);
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert!(rt.objectives.get_one_based(1).is_some());
        assert_eq!(rt.presentation.notification, None);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave63_trip_vehicle_ownership_setid_and_objfrom() {
        let Some(mut sim) = load_test_session_mode("t05", GameMode::KillFest, true) else {
            return;
        };
        let initial_count = sim.mission_runtime.as_ref().unwrap().pedestrians.len();
        for pc in [4936, 5018, 5098, 5208] {
            retail_thread(&mut sim, 4843, pc, 1);
            through(&mut sim, pc + 5);
            let rt = sim.mission_runtime.as_ref().unwrap();
            for id in 22..=24 {
                assert!(rt.pedestrians.contains_key(&id));
                assert!(!rt.artillery[&id].shooter.occupied);
            }
            assert_eq!(rt.pedestrians.len(), initial_count + 3);
        }
        for (entry, pc, bus) in [
            (6812, 6827, "bus1"),
            (6867, 6882, "bus2"),
            (6901, 6916, "bus3"),
            (6935, 6950, "bus6"),
            (6969, 6984, "bus7"),
            (7003, 7018, "bus8"),
        ] {
            let vi = actor(&sim, bus);
            assert!(sim.vehicles[vi].carjack_allowed);
            retail_thread(&mut sim, entry, pc - 3, 0);
            through(&mut sim, pc);
            assert!(!sim.vehicles[vi].carjack_allowed);
        }

        // The same interaction at the bus door fails while locked, then
        // removes the original driver when carjacking is re-enabled.
        let bus = actor(&sim, "bus1");
        assert!(sim.force_exit_to_pedestrian());
        let car = &sim.vehicles[bus];
        sim.pedestrian.position = car.position + car.rotation * car.spec.ped_door_local;
        let dir = car.position - sim.pedestrian.position;
        sim.pedestrian.yaw = dir.x.atan2(dir.z);
        sim.mission_runtime.as_mut().unwrap().threads.clear();
        let interact = crate::PlayerCommand {
            toggle_exit_enter: true,
            ..Default::default()
        };
        sim.step(FIXED_DT, &interact);
        assert_eq!(sim.player_control, ControlMode::OnFoot);
        sim.vehicles[bus].carjack_allowed = true;
        for _ in 1..16 {
            sim.step(FIXED_DT, &interact);
            assert_eq!(sim.player_control, ControlMode::OnFoot);
        }
        sim.step(FIXED_DT, &interact);
        assert_eq!(sim.player_vehicle_index(), Some(bus));
        assert!(sim.vehicles[bus].mission_driver.is_none());
        assert!(
            sim.mission_runtime
                .as_ref()
                .unwrap()
                .pedestrians
                .contains_key(&29)
        );

        let mut sim = load_test_session_mode("t08", GameMode::KillFest, true).unwrap();
        for i in 0..3 {
            let vi = actor(&sim, &format!("car{}", i + 1));
            if i != 0 {
                assert!(sim.force_exit_to_pedestrian());
                let car = &mut sim.vehicles[vi];
                car.mission_hidden = false;
                sim.pedestrian.position = car.position + car.rotation * car.spec.ped_door_local;
                let dir = car.position - sim.pedestrian.position;
                sim.pedestrian.yaw = dir.x.atan2(dir.z);
                sim.step(
                    FIXED_DT,
                    &crate::PlayerCommand {
                        toggle_exit_enter: true,
                        ..Default::default()
                    },
                );
                assert_eq!(sim.player_vehicle_index(), Some(vi));
            }
            retail_thread(&mut sim, 7460, 7460, 0);
            tick(&mut sim, 1);
            let rt = sim.mission_runtime.as_ref().unwrap();
            assert_eq!((rt.globals[144], rt.globals[143]), (137 + i, 140 + i));
            assert_eq!(rt.threads[0].pc, 7496);
        }

        let mut sim = load_test_session_mode("t11", GameMode::KillFest, true).unwrap();
        retail_thread(&mut sim, 4720, 4823, 2);
        through(&mut sim, 4829);
        assert_eq!(
            sim.mission_runtime
                .as_ref()
                .unwrap()
                .read_cell(0, StackCell::LocalRef(17)),
            2
        );
        let old = actor(&sim, "SSS1");
        retail_thread(&mut sim, 6570, 6587, 4);
        through(&mut sim, 6599);
        let rt = sim.mission_runtime.as_ref().unwrap();
        let old_id = rt.read_cell(0, StackCell::LocalRef(9));
        assert_eq!(rt.vehicle_handle(&sim.vehicles[old]), Some(old_id));
        // Dismount the first SSS actor with the chapter's own exit call.
        retail_thread(&mut sim, 5655, 6031, 1);
        through(&mut sim, 6032);
        assert!(!sim.vehicles[old].occupied);
        sim.vehicles[old].destroyed = true;
        let new_car = actor(&sim, "BlownUpCar");
        let start = sim.mission_runtime.as_ref().unwrap().pedestrians[&2].position;
        for car in &mut sim.vehicles {
            if car.position.distance(start) < 15. {
                car.position.x += 60.;
            }
        }
        sim.vehicles[new_car].position = start + Vec3::X * 10.;
        retail_thread(&mut sim, 6570, 6587, 4);
        tick(&mut sim, 1);
        let rt = sim.mission_runtime.as_ref().unwrap();
        let chosen = rt.read_cell(0, StackCell::LocalRef(9));
        assert_eq!(chosen, 11);
        assert_ne!(chosen, old_id);
        assert_eq!(rt.threads[0].pc, 6650);
        for _ in 0..240 {
            tick(&mut sim, 1);
            if sim.vehicles[new_car].occupied {
                break;
            }
        }
        assert_eq!(actor(&sim, "SSS1"), new_car);
        assert!(
            !sim.mission_runtime
                .as_ref()
                .unwrap()
                .pedestrians
                .contains_key(&2)
        );
        retail_thread(&mut sim, 6570, 6587, 4);
        through(&mut sim, 6599);
        assert_eq!(
            sim.mission_runtime
                .as_ref()
                .unwrap()
                .read_cell(0, StackCell::LocalRef(9)),
            chosen
        );

        let mut sim = load_test_session_mode("t23", GameMode::KillFest, true).unwrap();
        retail_thread(&mut sim, 5858, 5858, 0);
        tick(&mut sim, 1);
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert_eq!(Some(rt.globals[20]), rt.vehicle_handle(&sim.vehicles[0]));
        let source = rt.placements[&37].0;
        let gate = rt.placements[&55].0;
        assert!(sim.force_exit_to_pedestrian());
        retail_thread(&mut sim, 5858, 5858, 0);
        tick(&mut sim, 1);
        assert_eq!(sim.mission_runtime.as_ref().unwrap().globals[20], -1);
        retail_thread(&mut sim, 7525, 7544, 1);
        through(&mut sim, 7553);
        for (clip, at) in [("Bguardbk.wav", source), ("Bdoor49o.wav", gate)] {
            assert!(sim.events.iter().any(|e| matches!(e,SimEvent::GateSound {sound,position} if sound==clip && position.distance(at)<0.1)));
        }
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert_eq!((rt.globals[38], rt.globals[56]), (37, 55));
        assert_eq!(rt.cb_remaining_secs, 0.);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave63_t21_scripted_lars_and_t25_exact_path_target() {
        use crate::{PlayerCommand, WeaponClass};
        let Some(mut sim) = load_test_session_mode("t21", GameMode::KillFest, true) else {
            return;
        };
        retail_thread(&mut sim, 5445, 5445, 0);
        let shooter = actor(&sim, "LARS");
        let owner = sim.vehicles[shooter].id;
        let rt = sim.mission_runtime.as_mut().unwrap();
        let fixed = rt.path_anchor(9).unwrap();
        rt.globals[73] = 1;
        through(&mut sim, 5480);
        // The original announces the strike with its warning sound only.
        assert!(
            !sim.events
                .iter()
                .any(|e| matches!(e,SimEvent::FeedMessage(msg) if msg.contains("Orbital Strike")))
        );
        let shot = sim
            .projectiles
            .iter()
            .find(|p| p.class == WeaponClass::OrbitalUplink)
            .unwrap();
        assert_eq!(shot.owner_vehicle_id, owner);
        assert!(sim.events.iter().any(
            |e| matches!(e, SimEvent::WeaponFired {position, class:WeaponClass::OrbitalUplink, ..}
            if (*position-fixed).with_y(0.).length()<0.01)
        ));
        assert!((shot.position - fixed).with_y(0.).length() < 0.01);
        assert!(sim.mission_runtime.as_ref().unwrap().lars_points.is_empty());
        // A second command during cooldown cannot spend another round.
        let count = sim.projectiles.len();
        retail_thread(&mut sim, 5445, 5684, 3);
        through(&mut sim, 5686);
        assert_eq!(sim.projectiles.len(), count);
        sim.mission_runtime.as_mut().unwrap().threads.clear();
        let mut impacts = vec![];
        for frame in 1..=285 {
            for e in sim.step(FIXED_DT, &PlayerCommand::default()) {
                if let SimEvent::LarsImpact { position } = e {
                    assert!((position - fixed).with_y(0.).length() < 0.01);
                    impacts.push(frame);
                }
            }
        }
        assert_eq!(impacts, vec![282]);
        let slot = sim.vehicle_weapons[shooter]
            .iter()
            .position(|s| s.class == WeaponClass::OrbitalUplink)
            .unwrap();
        for pc in [5686, 5708, 5730, 5936, 5956, 5976] {
            // The six sites are alternative branches. Reset ammunition and
            // cooldown to test each branch from the same ready state.
            sim.vehicle_weapons[shooter][slot].cooldown = 0.;
            sim.vehicle_weapons[shooter][slot].ammo = 5;
            sim.vehicles[0].velocity = Vec3::new(12., 0., -4.);
            let aim = sim.vehicles[0].position + sim.vehicles[0].velocity * 2.;
            retail_thread(&mut sim, 5445, pc - 2, 3);
            through(&mut sim, pc);
            let shot = sim.projectiles.last().unwrap();
            assert_eq!(shot.owner_vehicle_id, owner);
            assert!((shot.position - aim).with_y(0.).length() < 0.01);
            assert_eq!(sim.vehicle_weapons[shooter][slot].ammo, 0);
        }

        let mut sim = load_test_session_mode("t25", GameMode::KillFest, true).unwrap();
        assert_eq!(sim.player_control, ControlMode::OnFoot);
        assert!(!sim.vehicles[0].occupied);
        assert!(sim.player_position().distance(sim.vehicles[0].position) > 2.);
        let robot = actor(&sim, "ronny");
        for (pc, path) in [
            (4724, 1),
            (4740, 2),
            (4756, 3),
            (4772, 4),
            (4788, 5),
            (4804, 7),
        ] {
            retail_thread(&mut sim, 4660, pc - 5, 1);
            tick(&mut sim, 1);
            let rt = sim.mission_runtime.as_ref().unwrap();
            assert_eq!(
                rt.path_target(&sim.vehicles[robot], &sim.world),
                Some("user")
            );
            assert!(
                matches!(rt.routes["ronny"],Route::Path{path:p,speed:16.,intent:PathIntent::Target(0),..} if path==p)
            );
        }
        let start = sim.vehicles[robot].position;
        for _ in 0..160 {
            sim.step(FIXED_DT, &PlayerCommand::default());
        }
        assert!(sim.vehicles[robot].position.distance(start) > 1.);

        let mut sim = load_test_session_mode("t03", GameMode::KillFest, true).unwrap();
        let point = sim
            .mission_runtime
            .as_ref()
            .unwrap()
            .path_anchor(28)
            .unwrap();
        for (speed, expected) in [(10., false), (11., true), (-10., false)] {
            sim.vehicles[0].position = point - 90. * Vec3::X + 80. * Vec3::Y;
            sim.vehicles[0].velocity = speed * Vec3::X;
            retail_thread(&mut sim, 5517, 5537, 3);
            through(&mut sim, 5543);
            assert_eq!(
                sim.mission_runtime.as_ref().unwrap().threads[0].cond,
                expected
            );
        }
        // Check the prediction against live movement outside the 60 m radius.
        sim.mission_runtime.as_mut().unwrap().threads.clear();
        let start = point - Vec3::X * 72.;
        let ground = sim.world.sample_ground(start).height;
        sim.vehicles[0].reset_at(
            start.with_y(ground + 0.04),
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
        );
        sim.vehicles[0].velocity = Vec3::X * 10.;
        for _ in 0..8 {
            sim.step(FIXED_DT, &PlayerCommand::default());
        }
        assert!(sim.vehicles[0].position.x > start.x);
        retail_thread(&mut sim, 5517, 5537, 3);
        through(&mut sim, 5543);
        assert!(sim.mission_runtime.as_ref().unwrap().threads[0].cond);
        retail_thread(&mut sim, 6022, 6124, 2);
        through(&mut sim, 6127);
        assert!(
            sim.events
                .iter()
                .any(|e| matches!(e,SimEvent::GateSound {sound,..} if sound=="btowfall.wav"))
        );
        for (level, entry, pc, name, path) in [
            ("t04", 5019, 5116, "A1", 5),
            ("t06", 6194, 6350, "DickieLeader", 44),
        ] {
            let mut sim = load_test_session_mode(level, GameMode::KillFest, true).unwrap();
            let driver = actor(&sim, name);
            if level == "t06" {
                retail_thread(&mut sim, entry, 6276, 1);
                through(&mut sim, 6278);
                assert_eq!(sim.mission_runtime.as_ref().unwrap().globals[22], 3);
            }
            retail_thread(&mut sim, entry, pc - 5, 1);
            tick(&mut sim, 1);
            let rt = sim.mission_runtime.as_ref().unwrap();
            assert!(
                matches!(rt.routes[name],Route::Path {path:p, speed:40., intent:PathIntent::Evade(0),..} if path==p),
                "{:?}",
                rt.routes[name]
            );
            let start = sim.vehicles[driver].position;
            for _ in 0..160 {
                sim.step(FIXED_DT, &PlayerCommand::default());
            }
            assert!(
                sim.vehicles[driver].position.distance(start) > 1.,
                "{level}"
            );
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave63_scripted_lights_siren_and_bunker_visual_states() {
        let Some(mut sim) = load_test_session_mode("t07", GameMode::KillFest, true) else {
            return;
        };
        for (entry, wait, lit, foot) in [(5997, 5998, 6007, 6019), (7503, 7504, 7513, 7525)] {
            if entry == 7503 {
                sim = load_test_session_mode("t08", GameMode::KillFest, true).unwrap();
            }
            retail_thread(&mut sim, entry, entry, 0);
            tick(&mut sim, 1);
            assert_eq!(sim.mission_runtime.as_ref().unwrap().threads[0].pc, wait);
            sim.toggle_player_headlights();
            tick(&mut sim, 1);
            assert_eq!(sim.mission_runtime.as_ref().unwrap().threads[0].pc, lit);
            assert!(sim.force_exit_to_pedestrian());
            tick(&mut sim, 1);
            assert_eq!(sim.mission_runtime.as_ref().unwrap().threads[0].pc, foot);
            sim.vehicles[0].headlights_on = false;
            let car = &sim.vehicles[0];
            sim.pedestrian.position = car.position + car.rotation * car.spec.ped_door_local;
            let dir = car.position - sim.pedestrian.position;
            sim.pedestrian.yaw = dir.x.atan2(dir.z);
            sim.step(
                FIXED_DT,
                &crate::PlayerCommand {
                    toggle_exit_enter: true,
                    ..Default::default()
                },
            );
            assert!(sim.vehicles[0].headlights_on);
        }
        let mut sim = load_test_session_mode("t16", GameMode::KillFest, true).unwrap();
        let groove = actor(&sim, "Groove");
        for (pc, expected) in [(7459, true), (7486, false)] {
            retail_thread(&mut sim, 6642, pc - 3, 2);
            through(&mut sim, pc);
            assert_eq!(sim.vehicles[groove].headlights_on, expected);
        }
        let mut sim = load_test_session_mode("t24", GameMode::KillFest, true).unwrap();
        retail_thread(&mut sim, 4125, 4146, 2);
        through(&mut sim, 4154);
        assert!(sim.vehicles[0].headlights_on);
        assert!(sim.vehicles[actor(&sim, "groove")].headlights_on);

        let mut sim = load_test_session_mode("t12", GameMode::KillFest, true).unwrap();
        retail_thread(&mut sim, 6536, 6536, 0);
        tick(&mut sim, 1);
        assert!(sim.vehicles[actor(&sim, "cop1")].siren_on);
        let mut sim = load_test_session_mode("t23", GameMode::KillFest, true).unwrap();
        retail_thread(&mut sim, 8584, 8584, 0);
        tick(&mut sim, 1);
        let cop = actor(&sim, "Roadblock1");
        assert!(sim.vehicles[cop].siren_on);
        sim.mission_runtime.as_mut().unwrap().globals[74] = 2;
        tick(&mut sim, 1);
        assert!(!sim.vehicles[cop].siren_on);

        let mut sim = load_test_session_mode("t14", GameMode::KillFest, true).unwrap();
        tick(&mut sim, 100);
        let initial = sim.bunker_visual_states();
        assert_eq!(initial.len(), 42);
        let gun = sim
            .mission_runtime
            .as_ref()
            .unwrap()
            .artillery("t01")
            .unwrap();
        let base = gun.position;
        let owner = gun.owner_id();
        let placement = owner & 0x7fff_ffff;
        let yaw = gun.shooter.yaw;
        assert!(initial.contains(&(placement, [yaw, gun.shooter.pitch], false)));
        sim.vehicles[0].position = base + Vec3::Y.cross(gun.shooter.forward()) * 60.;
        tick(&mut sim, 120);
        for _ in 0..400 {
            if sim.projectiles.iter().any(|p| p.owner_vehicle_id == owner) {
                break;
            }
            tick(&mut sim, 1);
        }
        let gun = sim
            .mission_runtime
            .as_ref()
            .unwrap()
            .artillery("t01")
            .unwrap();
        assert!((gun.shooter.yaw - yaw).abs() > 0.5);
        let aim = [gun.shooter.yaw, gun.shooter.pitch];
        let mut shot = sim
            .projectiles
            .iter()
            .find(|p| p.owner_vehicle_id == owner)
            .unwrap()
            .clone();
        shot.damage = 30000.;
        sim.mission_runtime.as_mut().unwrap().hit_artillery(
            &mut sim.world,
            &shot,
            base + Vec3::Y,
            &mut sim.events,
        );
        assert!(sim.bunker_visual_states().contains(&(placement, aim, true)));
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave62_live_ai_t09_convoy_and_t14_escort_routes() {
        use crate::PlayerCommand;
        let Some(mut sim) = load_test_session_mode("t09", GameMode::KillFest, true) else {
            return;
        };
        let convoy =
            ["Creep3", "Creep4", "Creep5", "Creep6", "Creep7"].map(|name| actor(&sim, name));
        let mut progress = [0; 5];
        let mut crossed = [false; 5];
        let mut released = None;
        let mut arrived = None;
        for frame in 0..100 * 80 {
            let events = sim.step(
                FIXED_DT,
                &PlayerCommand {
                    cycle_weapon: frame == 0,
                    ..Default::default()
                },
            );
            let rt = sim.mission_runtime.as_ref().unwrap();
            if sim.sim_time < 70.1 {
                assert!(matches!(rt.actor_order("Creep3"), Some(ActorOrder::Sit)));
            }
            if let Some(Route::Path { path: 6, .. }) = rt.routes.get("Creep3") {
                released.get_or_insert(sim.sim_time);
            }
            for (i, &index) in convoy.iter().enumerate() {
                let v = &sim.vehicles[index];
                assert!(v.is_active() && !v.overturned);
                assert!(!events.iter().any(|event| {
                    matches!(event, SimEvent::WeaponFired { vehicle_id, .. } if *vehicle_id == v.id)
                }));
                if (1970.0..2070.0).contains(&v.position.z) {
                    assert!(
                        (26.0..28.0).contains(&v.position.y),
                        "{:?} left the deck at {:?}",
                        v.mission_driver,
                        v.position
                    );
                    crossed[i] = true;
                }
                let points = &rt.script.paths[6].points;
                if let Some(point) = points.get(progress[i])
                    && (v.position - Vec3::from_array(*point)).with_y(0.).length() <= 18.
                {
                    progress[i] += 1;
                    if i == 0 && progress[i] == points.len() {
                        arrived = Some(sim.sim_time);
                    }
                }
            }
            if rt.is_failed() {
                break;
            }
        }
        assert!((70.1..70.13).contains(&released.unwrap()));
        assert_eq!(crossed, [true; 5]);
        assert_eq!(&progress[..4], &[4; 4]);
        assert!(sim.mission_runtime.as_ref().unwrap().is_failed());
        assert!((3.0..4.0).contains(&(sim.sim_time - arrived.unwrap())));
        for name in ["Bridge11", "Bridge12", "Bridge13", "Bridge14"] {
            assert!(
                !sim.world
                    .breakables
                    .iter()
                    .find(|p| p.name == name)
                    .unwrap()
                    .broken
            );
        }

        // Start the player outside PC 4220's 160 m volume. Only change the
        // initial user spawn, leaving the script, all actors and terrain intact.
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        let vfs = LocalDirProvider::open(dir).unwrap();
        let mut msa = i82_formats::ascii::parse_msa(&crate::decode_i82_text(
            &vfs.read_bytes("t14.msa").unwrap(),
        ))
        .unwrap();
        let terrain =
            crate::MrmTerrain::parse(&vfs.read_bytes(&msa.terrain_file).unwrap()).unwrap();
        msa.user.as_mut().unwrap().position = [2603.31, 27., 3100.];
        let mut sim = SimSession::from_arena_with_mode(
            "t14.msa",
            &msa,
            terrain,
            &vfs,
            None,
            GameMode::KillFest,
            true,
        );
        let [skye, leader, left, right] =
            ["skye", "leader", "goon1", "goon2"].map(|name| actor(&sim, name));
        let dest = sim
            .mission_runtime
            .as_ref()
            .unwrap()
            .path_anchor(1)
            .unwrap();
        let mut entered = false;
        let mut escort_start = None;
        let mut in_formation = 0;
        let mut leader_advanced = false;
        let mut skye_advanced = false;
        for frame in 0..42 * 80 {
            let mut cmd = PlayerCommand {
                cycle_weapon: frame == 0,
                ..Default::default()
            };
            entered |= sim.player_position().distance(dest) < 155.;
            if !entered {
                cmd.vehicle = crate::ai::drive(
                    &sim.vehicles[0],
                    (Some(dest), false),
                    None,
                    &[],
                    &sim.world,
                    crate::AiSkill::Medium,
                );
            }
            sim.step(FIXED_DT, &cmd);
            let rt = sim.mission_runtime.as_ref().unwrap();
            assert!(!rt.is_failed());
            if matches!(rt.actor_order("leader"), Some(ActorOrder::Attack(_))) {
                let port = rt.path_anchor(7).unwrap();
                assert!(
                    (sim.vehicles[leader].position - port - Vec3::X * 30.)
                        .with_y(0.)
                        .length()
                        < 1.
                );
                break;
            }
            if !matches!(rt.routes.get("leader"), Some(Route::Path { path: 5, .. })) {
                continue;
            }
            for index in [skye, leader, left, right] {
                assert!(sim.vehicles[index].is_active());
            }
            if escort_start.is_none() {
                assert!(entered);
                assert!(matches!(
                    rt.routes.get("skye"),
                    Some(Route::Path { path: 5, .. })
                ));
                escort_start = Some(sim.sim_time);
            }
            let lead = &sim.vehicles[leader];
            leader_advanced |= matches!(
                rt.routes.get("leader"),
                Some(Route::Path {
                    path: 5,
                    index: 1,
                    ..
                })
            );
            skye_advanced |= matches!(
                rt.routes.get("skye"),
                Some(Route::Path {
                    path: 6,
                    index: 1,
                    ..
                })
            ) && sim.vehicles[skye]
                .position
                .distance(rt.path_anchor(6).unwrap())
                < 18.;
            let local = Quat::from_rotation_y(-lead.yaw);
            let mut aligned = true;
            for (index, x) in [(left, -5.), (right, 5.)] {
                let follower = &sim.vehicles[index];
                assert!(
                    matches!(rt.actor_order(follower.mission_driver.as_ref().unwrap()), Some(ActorOrder::Follow(name)) if name == "leader")
                );
                let delta = local * (follower.position - lead.position);
                aligned &= (delta - Vec3::new(x, 0., -7.)).with_y(0.).length() < 3.;
            }
            if aligned && lead.speed_mps > 18. {
                in_formation += 1;
            }
        }
        assert!(
            leader_advanced && skye_advanced,
            "{leader_advanced} {skye_advanced}"
        );
        assert!(in_formation > 10 * 80, "{in_formation} ticks");
        assert!((21.5..22.5).contains(&(sim.sim_time - escort_start.unwrap())));
        assert!(sim.mission_runtime.as_ref().unwrap().is_hiding("skye"));
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave62_bunk_moving_vehicle_and_pedestrian_lead_and_destruction() {
        use crate::{ControlMode, PlayerCommand, WeaponClass};
        let Some(mut sim) = load_test_session_mode("t14", GameMode::KillFest, true) else {
            return;
        };
        tick(&mut sim, 100);
        let gun = sim
            .mission_runtime
            .as_ref()
            .unwrap()
            .artillery("t01")
            .unwrap();
        let base = gun.position;
        let owner = gun.owner_id();
        let forward = gun.shooter.forward().with_y(0.).normalize();
        let across = Vec3::Y.cross(forward);
        let start = base + forward * 80.;
        let start = start.with_y(sim.world.sample_ground(start).height + 0.04);
        let check_lead = |p: &Projectile, center: Vec3, velocity: Vec3| {
            let relative = p.velocity - velocity;
            let t = (center - p.position).dot(relative) / relative.length_squared();
            let miss = (p.position + relative * t).distance(center);
            assert!(
                t > 0. && t < p.remaining_life && miss < 0.8,
                "{:?} miss {miss}, t={t}, velocity={velocity:?}",
                p.class
            );
            assert!((center - p.position).cross(p.velocity.normalize()).length() > 1.5);
        };
        sim.vehicles[0].reset_at(start, Quat::from_rotation_y(across.x.atan2(across.z)));
        sim.vehicles[0].velocity = across * 18.;
        let mut slug = false;
        let mut rocket = None;
        for frame in 0..55 {
            let first_id = sim.next_id;
            sim.step(FIXED_DT, &Default::default());
            if frame == 2 {
                // Remove the script's deliberate random aim error to isolate
                // lead. Traverse, burst timing and slot cooldowns stay live.
                let rt = sim.mission_runtime.as_mut().unwrap();
                let gun = rt
                    .artillery
                    .values_mut()
                    .find(|g| g.owner_id() == owner)
                    .unwrap();
                gun.skill = 1.;
            }
            let car = &sim.vehicles[0];
            if frame < 24 {
                continue;
            }
            for shot in sim
                .projectiles
                .iter()
                .filter(|p| p.owner_vehicle_id == owner && p.id >= first_id)
            {
                assert!(car.velocity.dot(across) > 10.);
                check_lead(shot, car.position + Vec3::Y * 0.9, car.velocity);
                match shot.class {
                    WeaponClass::Rocket => rocket = Some(shot.clone()),
                    WeaponClass::Slug => slug = true,
                    _ => unreachable!(),
                }
            }
        }
        assert!(slug);
        let rocket = rocket.unwrap();

        // Exit through a real door and run across the line of fire while the
        // parked car stays behind. Inspect new launches only, after traversal.
        sim.projectiles.clear();
        sim.vehicles[0].reset_at(start, Quat::from_rotation_y(forward.x.atan2(forward.z)));
        let mut led_ped = false;
        for frame in 0..60 {
            let first_id = sim.next_id;
            let mut cmd = PlayerCommand {
                toggle_exit_enter: frame == 0,
                ..Default::default()
            };
            cmd.pedestrian.strafe = -sim.vehicles[0].spec.ped_door_local.x.signum();
            cmd.pedestrian.sprint = true;
            sim.step(FIXED_DT, &cmd);
            sim.pedestrian.roll_timer = 0.;
            assert_eq!(sim.player_control, ControlMode::OnFoot);
            if frame >= 40
                && let Some(shot) = sim
                    .projectiles
                    .iter()
                    .find(|p| p.owner_vehicle_id == owner && p.id >= first_id)
            {
                assert!(sim.pedestrian.velocity.dot(across).abs() > 3.);
                check_lead(
                    shot,
                    sim.pedestrian.position + Vec3::Y * 0.95,
                    sim.pedestrian.velocity,
                );
                led_ped = true;
                break;
            }
        }
        assert!(led_ped);
        sim.projectiles.clear();
        sim.events.clear();
        let rt = sim.mission_runtime.as_mut().unwrap();
        let hit = Projectile {
            damage: 30000.,
            owner_vehicle_id: sim.vehicles[0].id,
            ..rocket
        };
        for _ in 0..2 {
            rt.hit_artillery(&mut sim.world, &hit, base + Vec3::Y, &mut sim.events);
        }
        assert_eq!(
            sim.events
                .iter()
                .filter(
                    |e| matches!(e, SimEvent::VehicleDestroyed { target_id, .. } if *target_id == owner)
                )
                .count(),
            1
        );
        for distance in [240., 60., 240., 60.] {
            sim.pedestrian.position = base + forward * distance;
            tick(&mut sim, 3 * 80);
            let rt = sim.mission_runtime.as_ref().unwrap();
            let gun = rt.artillery("t01").unwrap();
            assert!(gun.is_dead() && !gun.enabled && rt.actor_order("t01").is_none());
            assert!(!sim.world.bunker_colliders.contains_key(&owner));
            assert!(!sim.projectiles.iter().any(|p| p.owner_vehicle_id == owner));
        }

        let mut sim = load_test_session_mode("t14", GameMode::KillFest, true).unwrap();
        tick(&mut sim, 240);
        sim.vehicles[0].position = sim
            .mission_runtime
            .as_ref()
            .unwrap()
            .path_anchor(1)
            .unwrap();
        tick(&mut sim, 240);
        let gun = sim
            .mission_runtime
            .as_ref()
            .unwrap()
            .artillery("t21")
            .unwrap();
        let owner = gun.owner_id();
        let forward = gun.shooter.forward().with_y(0.).normalize();
        let base = gun.position;
        assert_eq!(gun.weapons[0].bullet_velocity, 12.);
        assert_eq!(gun.weapons[0].max_range, 10.);
        for (distance, flames, lasers) in [
            // A burst holds every trigger, whatever the weapons themselves could reach.
            (160., 16, 8),
            (140., 16, 8),
            (11., 16, 8),
            (9., 16, 8),
            (200., 16, 8),
        ] {
            sim.projectiles.clear();
            // Use an axis-aligned delta for an exactly representable boundary.
            let direction = if distance == 200. { Vec3::X } else { forward };
            sim.vehicles[0].position = base + direction * distance;
            sim.vehicles[0].velocity = if distance == 140. {
                Vec3::Y.cross(forward) * 20.
            } else {
                Vec3::ZERO
            };
            tick(&mut sim, 8);
            if distance == 140. {
                let laser = sim
                    .projectiles
                    .iter()
                    .find(|p| p.owner_vehicle_id == owner && p.class == WeaponClass::Laser)
                    .unwrap();
                let center = sim.vehicles[0].position + Vec3::Y * 0.9;
                assert!(
                    (center - laser.position)
                        .cross(laser.velocity.normalize())
                        .length()
                        < 1.
                );
            }
            let count = |class| {
                sim.projectiles
                    .iter()
                    .filter(|p| p.owner_vehicle_id == owner && p.class == class)
                    .count()
            };
            assert_eq!(
                (count(WeaponClass::Flame), count(WeaponClass::Laser)),
                (flames, lasers),
                "range {distance}"
            );
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave61_t14_bunk_artillery_fires_and_shuts_down_on_tower_loss() {
        use crate::WeaponClass;
        let Some(mut sim) = load_test_session_mode("t14", GameMode::KillFest, true) else {
            return;
        };
        tick(&mut sim, 100);
        let rt = sim.mission_runtime.as_ref().unwrap();
        let gun = rt.artillery("t01").unwrap();
        let owner = gun.owner_id();
        let base = gun.position;
        let player = base + gun.shooter.forward().with_y(0.).normalize() * 40.;
        let player = player.with_y(sim.world.sample_ground(player).height + 0.04);
        sim.vehicles[0].rotation = Quat::IDENTITY;
        sim.vehicles[0].velocity = Vec3::ZERO;
        sim.vehicles[0].position = player;
        tick(&mut sim, 45);
        let rocket = sim
            .projectiles
            .iter()
            .rev()
            .find(|p| p.owner_vehicle_id == owner && p.class == WeaponClass::Rocket)
            .unwrap()
            .clone();
        assert!(!rocket.cosmetic);
        assert!(sim.events.iter().any(|e| matches!(
            e, SimEvent::WeaponFired {vehicle_id,projectile_id:Some(id), position, ..}
                if *vehicle_id == owner && *id == rocket.id && *position == rocket.position
        )));
        assert_eq!((rocket.damage, rocket.splash_radius), (2600., 6.5));
        assert!((rocket.velocity.length() - 125.).abs() < 0.01);
        assert!(
            rocket
                .velocity
                .normalize()
                .dot((player - rocket.position).normalize())
                > 0.995
        );
        assert!(
            sim.world
                .resolve_horizontal_collision(rocket.position, 0.35, 0.35)
                .is_none()
        );
        sim.projectiles.retain(|p| p.id == rocket.id);
        sim.events.clear();
        for _ in 0..80 {
            crate::weapons::step_projectiles_and_hazards(
                FIXED_DT,
                &sim.world,
                &mut sim.vehicles,
                &mut sim.projectiles,
                &mut sim.hazards,
                &mut sim.active_laser_beams,
                &mut sim.events,
            );
        }
        assert!(sim.events.iter().any(
            |e| matches!(e, SimEvent::Explosion{position, ..} if position.distance(player)<6.5)
        ));
        assert!(sim.vehicles[0].armor < sim.vehicles[0].spec.max_armor);
        let gun = sim
            .mission_runtime
            .as_ref()
            .unwrap()
            .artillery("t01")
            .unwrap();
        let until = gun.next_burst;
        let gap = until - gun.burst_end;
        assert!((4.5..8.0).contains(&gap));
        let mut faster = gun.clone();
        faster.rate = 1.0;
        let mut slower = gun.clone();
        for g in [&mut faster, &mut slower] {
            g.track(player, until + 0.1, FIXED_DT);
        }
        assert!(faster.next_burst < slower.next_burst);

        // Exercise a non-zero offset in the target frame during this burst.
        let rt = sim.mission_runtime.as_mut().unwrap();
        let id = rt.script.objects.iter().position(|s| s == "t01").unwrap() as i32;
        let gun = rt.artillery.get_mut(&id).unwrap();
        gun.offset = Vec3::X * 8.;
        gun.skill = 1.;
        sim.vehicles[0].velocity = Vec3::ZERO;
        tick(&mut sim, 51);
        let shifted = sim
            .projectiles
            .iter()
            .find(|p| p.owner_vehicle_id == owner && p.class == WeaponClass::Rocket)
            .unwrap();
        let aim = (player + Vec3::X * 8. - base - Vec3::Y * 0.75).normalize();
        assert!(shifted.velocity.normalize().dot(aim) > 0.999);
        assert!(
            shifted
                .velocity
                .normalize()
                .dot(rocket.velocity.normalize())
                < 0.995
        );
        sim.projectiles.clear();
        sim.events.clear();
        tick(&mut sim, 3 * 80);
        assert!(sim.sim_time < until);
        let fires = |sim: &mut SimSession, seconds: usize| {
            sim.events.clear();
            tick(sim, seconds * 80);
            (sim.events.iter())
                .any(|e| matches!(e, SimEvent::WeaponFired{vehicle_id,..} if *vehicle_id == owner))
        };
        // Between bursts its weapons go on by themselves while the target is within 200 m.
        let (near, clock) = (sim.vehicles[0].position, sim.sim_time);
        sim.sim_time = until - 2.;
        assert!(fires(&mut sim, 1));
        sim.vehicles[0].position += Vec3::X * 220.;
        tick(&mut sim, 20);
        assert!(!fires(&mut sim, 1) || sim.sim_time > until);
        sim.vehicles[0].position = near;
        sim.sim_time = clock;
        sim.sim_time = until;
        tick(&mut sim, 1);
        assert!(
            sim.events
                .iter()
                .any(|e| matches!(e, SimEvent::WeaponFired{vehicle_id,..} if *vehicle_id == owner))
        );

        sim.vehicles[0].position = base + Vec3::X * 205.;
        tick(&mut sim, 40);
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert!(rt.artillery("t01").unwrap().enabled);
        sim.vehicles[0].position = base + Vec3::X * 220.;
        sim.events.clear();
        tick(&mut sim, 80);
        assert!(sim.mission_runtime.as_ref().unwrap().is_hiding("t01"));
        assert!(
            !sim.events
                .iter()
                .any(|e| matches!(e, SimEvent::WeaponFired{vehicle_id,..} if *vehicle_id == owner))
        );
        sim.vehicles[0].position = player;
        tick(&mut sim, 2);
        assert!(
            sim.mission_runtime
                .as_ref()
                .unwrap()
                .artillery("t01")
                .unwrap()
                .enabled
        );
        sim.events.clear();
        demolish(&mut sim, "tower");
        tick(&mut sim, 12 * 80);
        assert!(
            !sim.events
                .iter()
                .any(|e| matches!(e, SimEvent::WeaponFired{vehicle_id,..} if *vehicle_id == owner))
        );
        assert!(sim.mission_runtime.as_ref().unwrap().is_hiding("t01"));

        // Send actual cannon rounds through the normal session impact path.
        let mut sim = load_test_session_mode("t14", GameMode::KillFest, true).unwrap();
        tick(&mut sim, 100);
        sim.vehicles[0].position = player;
        tick(&mut sim, 2);
        let shot = Projectile {
            id: 10000,
            owner_vehicle_id: sim.vehicles[0].id,
            class: WeaponClass::Cannon,
            position: base + Vec3::Y * 1.5 + Vec3::Z * 4.0,
            velocity: -Vec3::Z * 125.,
            max_speed: 125.,
            damage: 12500.,
            splash_radius: 0.,
            remaining_life: 2.,
            target_vehicle_id: None,
            cosmetic: false,
            from_handgun: false,
            flight: Default::default(),
        };
        for (i, cosmetic) in [true, false, false].into_iter().enumerate() {
            sim.projectiles.clear();
            sim.projectiles.push(Projectile {
                id: shot.id + i as u64,
                cosmetic,
                ..shot.clone()
            });
            let events = sim.step(FIXED_DT, &Default::default());
            let rt = sim.mission_runtime.as_ref().unwrap();
            let gun = rt.artillery("t01").unwrap();
            assert_eq!(gun.is_dead(), i == 2);
            assert_eq!(
                gun.shooter.armor + gun.shooter.internal,
                // Medium against a non-USER team, including overkill.
                25000. - i as f32 * 12500. * 1.75
            );
            assert_eq!(
                sim.world.bunker_colliders.contains_key(&gun.owner_id()),
                i != 2
            );
            assert!(!rt.artillery("t02").unwrap().is_dead());
            let kills = events
                .iter()
                .filter(|e| {
                    matches!(
                        e, SimEvent::VehicleDestroyed {target_id,..} if *target_id == owner
                    )
                })
                .count();
            assert_eq!(kills, usize::from(i == 2));
        }
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert!(rt.actor_order("t01").is_none());
        // Retail PC 6439 isDead(t01) returns from this gun's thread.
        let thread = rt
            .script
            .threads
            .iter()
            .position(|t| t.initial_pc == 6372 && rt.globals[t.initial_slots[1] as usize] == id)
            .unwrap();
        assert!(rt.threads[thread].finished);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn t03_opening_ends_once_the_car_follows_the_road() {
        let Some(mut sim) = load_test_session_mode("t03", GameMode::KillFest, true) else {
            return;
        };
        sim.mission_runtime.as_mut().unwrap().present_scenes();
        let end = (0..45 * 80).find(|_| {
            let events = sim.step(FIXED_DT, &crate::PlayerCommand::default());
            let rt = sim.mission_runtime.as_mut().unwrap();
            if events
                .iter()
                .any(|e| format!("{e:?}").contains("MissionVo"))
            {
                rt.voice_length(3.);
            }
            !rt.scene_playing()
        });
        assert!(end.is_some_and(|t| t > 10 * 80), "{end:?}");
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave61_t09_full_demolition_victory_and_t14_phase_six() {
        let Some(mut sim) = load_test_session_mode("t09", GameMode::KillFest, true) else {
            return;
        };
        tick(&mut sim, 3);
        for (guards, structures, objective) in [
            (&["PointCreep1", "PointCreep2"][..], &["Bridge11"][..], 1),
            (
                &["PointCreep6", "PointCreep7"],
                &["support1", "support2"],
                2,
            ),
            (
                &[
                    "PointCreep9",
                    "PointCreep10",
                    "PointCreep11",
                    "PointCreep12",
                ],
                &["PTower", "PTower2"],
                4,
            ),
        ] {
            assert_eq!(
                sim.active_mission_beacon(),
                Some(target(&sim, structures[0]).1)
            );
            for name in guards {
                let i = actor(&sim, name);
                sim.vehicles[0].position = sim.vehicles[i].position;
                tick(&mut sim, 2);
                assert!(!sim.vehicles[i].mission_hidden);
                sim.vehicles[i].destroyed = true;
                tick(&mut sim, 2);
            }
            for name in structures {
                assert_eq!(sim.active_mission_beacon(), Some(target(&sim, name).1));
                demolish(&mut sim, name);
            }
            tick(&mut sim, 12 * 80);
            let rt = sim.mission_runtime.as_ref().unwrap();
            assert!(
                rt.completed_objectives().contains(&objective),
                "{objective} {:?}",
                rt.active_objectives()
            );
        }
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert!(rt.is_succeeded() && !rt.is_failed() && rt.active_beacon().is_none());

        // 700 deciseconds start the convoy. Only arrival across the
        // intact bridge, followed by both radio clips, is terminal.
        let mut sim = load_test_session_mode("t09", GameMode::KillFest, true).unwrap();
        tick(&mut sim, 3);
        let creep = actor(&sim, "Creep3");
        sim.sim_time += 69.0;
        tick(&mut sim, 1);
        assert!(matches!(
            sim.mission_runtime.as_ref().unwrap().actor_order("Creep3"),
            Some(ActorOrder::Sit)
        ));
        tick(&mut sim, 100);
        let path = sim.mission_runtime.as_ref().unwrap().script.paths[6]
            .points
            .clone();
        for point in path {
            let rt = sim.mission_runtime.as_ref().unwrap();
            assert!(!rt.is_failed());
            assert!(
                matches!(rt.actor_order("Creep3"),Some(ActorOrder::Goto(p)) if *p==Vec3::from_array(point)),
                "{:?}",
                rt.actor_order("Creep3")
            );
            sim.vehicles[creep].position = Vec3::from_array(point);
            tick(&mut sim, 2);
        }
        tick(&mut sim, 4 * 80);
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert!(rt.is_failed() && !rt.is_succeeded() && rt.active_beacon().is_none());

        let mut sim = load_test_session_mode("t14", GameMode::KillFest, true).unwrap();
        tick(&mut sim, 3 * 80);
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert!(!rt.artillery("t21").unwrap().enabled);
        sim.vehicles[0].position = rt.path_anchor(1).unwrap();
        // No keys during phase five. PC 2699 would otherwise skip it.
        for _ in 0..15 * 80 {
            sim.sim_time += FIXED_DT;
            sim.step_mission_runtime(FIXED_DT, false);
        }
        let rt = sim.mission_runtime.as_ref().unwrap();
        for name in ["skye", "leader"] {
            assert!(
                matches!(rt.actor_order(name), Some(ActorOrder::Goto(p)) if Some(*p)==rt.path_anchor(5)),
                "{name} {:?}",
                rt.actor_order(name)
            );
        }
        for name in ["goon1", "goon2"] {
            assert!(matches!(rt.actor_order(name), Some(ActorOrder::Follow(id)) if id=="leader"));
        }
        for _ in 0..24 * 80 {
            sim.sim_time += FIXED_DT;
            sim.step_mission_runtime(FIXED_DT, false);
        }
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert!(rt.is_hiding("skye"));
        assert!(matches!(rt.actor_order("leader"),Some(ActorOrder::Attack(id)) if id=="user"));
        let port = rt.path_anchor(7).unwrap();
        for (name, offset) in [
            ("user", 20.),
            ("leader", 30.),
            ("goon1", 40.),
            ("goon2", 50.),
        ] {
            let i = actor(&sim, name);
            let v = &sim.vehicles[i];
            // Along the road, which is not quite level.
            assert!((v.velocity.length() - 20.).abs() < 0.001);
            assert!(v.velocity.x < -19.5 && v.velocity.z.abs() < 0.001);
            assert!(
                (v.position.x - port.x - offset).abs() < 0.01
                    && (v.position.z - port.z).abs() < 0.01,
                "{name} {:?}",
                v.position
            );
        }
        let gun = rt.artillery("t21").unwrap();
        let owner = gun.owner_id();
        sim.vehicles[0].position = gun.position + gun.shooter.forward() * 100.;
        sim.vehicles[0].velocity = Vec3::ZERO;
        tick(&mut sim, 2);
        assert!(
            sim.projectiles
                .iter()
                .any(|p| p.owner_vehicle_id == owner && p.class == crate::WeaponClass::Laser)
        );
        assert!(
            sim.mission_runtime
                .as_ref()
                .unwrap()
                .artillery("t21")
                .unwrap()
                .enabled
        );
        demolish(&mut sim, "tower");
        tick(&mut sim, 12 * 80);
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert!(rt.is_hiding("t21") && rt.is_succeeded() && !rt.is_failed());
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave60_t09_and_t14_mission_progression_and_beacon_lifecycle() {
        // Run every shipped thread, advancing only the VM clock. Keypress
        // skips the intro without changing any PCs, locals or globals.
        let Some(mut sim) = load_test_session_mode("t09", GameMode::KillFest, true) else {
            return;
        };
        tick(&mut sim, 3);
        let (span, bridge) = target(&sim, "Bridge11");
        assert_eq!(sim.active_mission_beacon(), Some(bridge));
        let guard = sim
            .vehicles
            .iter()
            .position(|v| v.matches_actor("PointCreep1"))
            .unwrap();
        // It waits in plain sight with the engine off.
        let waiting = &sim.vehicles[guard];
        assert!(!waiting.mission_hidden && waiting.is_active() && !waiting.engine_running);
        sim.vehicles[0].position = sim.vehicles[guard].position;
        // The script itself waits some five seconds before it sends the guard.
        tick(&mut sim, 7 * 80);
        assert!(sim.vehicles[guard].engine_running);
        for id in ["PointCreep1", "PointCreep2"] {
            sim.vehicles
                .iter_mut()
                .find(|v| v.matches_actor(id))
                .unwrap()
                .destroyed = true;
        }
        tick(&mut sim, 2);
        sim.destroy_mission_building(span);
        tick(&mut sim, 2);
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert!(!rt.is_succeeded() && !rt.is_failed());
        assert!(rt.completed_objectives().contains(&1));
        assert_eq!(rt.active_objectives(), &BTreeSet::from([2]));
        let (support, first) = target(&sim, "support1");
        assert_eq!(rt.active_beacon(), Some(first));
        sim.destroy_mission_building(support);
        tick(&mut sim, 1);
        assert_eq!(
            sim.active_mission_beacon(),
            Some(target(&sim, "support2").1)
        );

        let mut sim = load_test_session_mode("t14", GameMode::KillFest, true).unwrap();
        tick(&mut sim, 100);
        let (tower, pos) = target(&sim, "tower");
        assert_eq!(sim.active_mission_beacon(), Some(pos));
        let rt = sim.mission_runtime.as_ref().unwrap();
        // Two bunkers share the name "t38".
        assert_eq!(rt.artillery.len(), 42);
        let base = rt.artillery("t01").unwrap().position;
        let mut failed = load_test_session_mode("t14", GameMode::KillFest, true).unwrap();
        tick(&mut failed, 100);
        assert_eq!(failed.active_mission_beacon(), Some(pos));
        failed.vehicles[0].destroyed = true;
        tick(&mut failed, 200);
        assert!(failed.mission_runtime.as_ref().unwrap().is_failed());
        assert!(failed.active_mission_beacon().is_none());
        assert!(failed.active_mission_objective().is_none());

        // Enter, remain inside the hysteresis band, exit and re-enter.
        for (distance, active) in [
            (220., false),
            (199., true),
            (205., true),
            (211., false),
            (180., true),
        ] {
            let player = base + Vec3::X * distance;
            sim.vehicles[0].position = player;
            tick(&mut sim, 2);
            let rt = sim.mission_runtime.as_ref().unwrap();
            let gun = rt.artillery("t01").unwrap();
            assert_eq!(gun.enabled, active);
            assert_eq!(rt.is_hiding("t01"), !active);
            if active {
                assert_eq!(
                    (gun.rate, gun.speed, gun.skill, gun.offset),
                    (0.4, 0.4, 0.4, Vec3::ZERO)
                );
                assert!(matches!(rt.actor_order("t01"), Some(ActorOrder::Guard(p)) if *p==player));
            }
            assert_eq!(rt.active_beacon(), Some(pos));
        }
        sim.destroy_mission_building(tower);
        tick(&mut sim, 1);
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert!(rt.is_hiding("t01") && !rt.artillery("t01").unwrap().enabled);
        assert!(rt.active_beacon().is_none());
        tick(&mut sim, 12 * 80);
        let rt = sim.mission_runtime.as_ref().unwrap();
        assert!(rt.is_succeeded() && !rt.is_failed());
        assert!(rt.completed_objectives().contains(&1));
        assert!(rt.active_objectives().is_empty() && rt.active_beacon().is_none());
        // PC 5703 announces success before the three second handoff.
        assert!(rt.result_deadline().unwrap() > sim.sim_time);
        tick(&mut sim, 3 * 80 + 1);
        assert!(sim.mission_runtime.as_ref().unwrap().result_locked());
        assert_eq!(
            sim.events
                .iter()
                .filter(|event| matches!(
                    event,
                    crate::SimEvent::MissionResult {
                        succeeded: true,
                        ..
                    }
                ))
                .count(),
            1
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave59_slc_nearest_blg_and_group_dead() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        for (level, name, handle, team) in [
            ("t09", "Bridge11", 3, None),
            ("t14", "tower", 5, Some(2)),
            ("a02", "Untitled", -1, Some(0)),
        ] {
            let mut sim = load_test_session_mode(level, GameMode::KillFest, true).unwrap();
            let bytes = vfs.read_bytes(&format!("{level}.msa")).unwrap();
            let msa = i82_formats::ascii::parse_msa(&i82_formats::ascii::decode_i82_text(&bytes))
                .unwrap();
            let rt = sim.mission_runtime.as_ref().unwrap();
            let target = sim
                .world
                .breakables
                .iter()
                .position(|b| {
                    b.name == name
                        && (level != "a02"
                            || msa.objects[b.prop_id as usize]
                                .file
                                .eq_ignore_ascii_case("a_pbrrl2.stf"))
                })
                .unwrap();
            let b = &sim.world.breakables[target];
            assert_eq!(b.team, team.unwrap_or_default());
            let expected = if level == "a02" {
                assert!(rt.actor_name(handle).is_none());
                (rt.script.objects.len() + target) as i32
            } else {
                assert_eq!(rt.actor_name(handle), Some(name));
                handle
            };
            // Retain the actual retail parameter binding and isDead pair.
            let retail_check = match level {
                "t09" => Some((5700, 5739)),
                "t14" => Some((6372, 6442)),
                _ => None,
            }
            .map(|(entry, pc)| {
                let mut script = rt.script.clone();
                script.threads.retain(|t| t.initial_pc == entry);
                script.threads.truncate(1);
                script.threads[0].initial_pc = pc;
                script.instructions.truncate(pc as usize + 2);
                assert_eq!(
                    script.command_name(script.instructions[pc as usize + 1].arg),
                    Some("isDead")
                );
                MissionRuntime::new(script, ObxObjectives::default())
            });
            let origin = b.center;
            let prop_id = b.prop_id;
            sim.pedestrian.position = origin;
            sim.vehicles
                .iter_mut()
                .find(|v| v.is_player)
                .unwrap()
                .position = origin;
            if let Some(check) = retail_check.clone() {
                sim.mission_runtime = Some(check);
                sim.step_mission_runtime(FIXED_DT, false);
                assert!(!sim.mission_runtime.as_ref().unwrap().threads[0].cond);
            }
            assert_eq!(probe(&mut sim, Some(99)), (-1, false));
            if level == "a02" {
                assert_eq!(probe(&mut sim, None), (-1, false));
            }
            assert_eq!(probe(&mut sim, team), (expected, false), "{level}");
            if let Some(check) = retail_check {
                sim.mission_runtime = Some(check);
                sim.step_mission_runtime(FIXED_DT, false);
                assert!(sim.mission_runtime.as_ref().unwrap().threads[0].cond);
            }
            assert!(sim.world.breakables[target].broken);
            assert_eq!(sim.world.breakables.iter().filter(|b| b.broken).count(), 1);
            assert!(
                !sim.world
                    .mesh_colliders
                    .iter()
                    .any(|m| m.prop_id == Some(prop_id) && m.active)
            );
            // The script binds four spans, two towers and four supports
            // on t09. On a02 the 29 barrels are all team zero.
            let count = match level {
                "t09" => 10,
                "t14" => 1,
                _ => 29,
            };
            let mut destroyed = BTreeSet::from([expected]);
            for _ in 1..count {
                let (next, dead) = probe(&mut sim, team);
                assert!(!dead && next >= 0 && destroyed.insert(next), "{level}");
            }
            if level == "t09" {
                assert!(
                    sim.world
                        .breakables
                        .iter()
                        .any(|b| b.weapon_only && !b.broken)
                );
            }
            assert_eq!(probe(&mut sim, team), (-1, true), "{level}");
        }
    }
}

#[cfg(test)]
mod wave64;

#[cfg(test)]
mod wave65;

#[cfg(test)]
pub(crate) mod wave66;

#[cfg(test)]
mod wave67;

#[cfg(test)]
mod wave68;

#[cfg(test)]
mod wave69;

#[cfg(test)]
mod wave70;

#[cfg(test)]
mod wave71;

#[cfg(test)]
pub(super) mod wave72;

#[cfg(test)]
mod wave73;

#[cfg(test)]
mod wave74;

#[cfg(test)]
pub(super) mod wave75;

#[cfg(test)]
mod wave76;

#[cfg(test)]
mod wave77;

#[cfg(test)]
mod wave78;

#[cfg(test)]
mod wave79;

#[cfg(test)]
mod wave80;

#[cfg(test)]
mod wave81;

#[cfg(test)]
mod wave82;

#[cfg(test)]
mod wave141;

#[cfg(test)]
mod wave143;

#[cfg(test)]
mod wave144;

#[cfg(test)]
mod wave145;

#[cfg(test)]
mod wave146;

#[cfg(test)]
mod wave147;

#[cfg(test)]
mod wave245;

#[cfg(test)]
mod wave246;
#[cfg(test)]
mod wave247;
#[cfg(test)]
mod wave248;
#[cfg(test)]
mod wave249;
#[cfg(test)]
mod wave250;
#[cfg(test)]
mod wave265;
