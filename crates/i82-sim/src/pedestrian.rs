use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::vehicle::VehicleState;
use crate::world::SimWorld;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlMode {
    InVehicle(u32),
    OnFoot,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct PedestrianInput {
    pub move_forward: f32,
    pub strafe: f32,
    pub turn_yaw: f32,
    #[serde(default)]
    pub walk: bool,
    pub sprint: bool,
    pub jump: bool,
    pub roll_left: bool,
    pub roll_right: bool,
    pub fire_handgun: bool,
    pub interact_vehicle: bool,
    /// Lost Feature: the cut swing of the fist.
    #[serde(default)]
    pub punch: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RemotePedestrian {
    pub peer_id: u32,
    pub name: String,
    pub team: i32,
    pub position: Vec3,
    pub velocity: Vec3,
    pub yaw: f32,
    pub grounded: bool,
    #[serde(default)]
    pub anim: u8,
    /// The body to draw, when the map names one.
    #[serde(default)]
    pub model: Option<String>,
}

impl RemotePedestrian {
    /// The wire pose has no health. A dead peer sends the collapse clip.
    pub fn is_dead(&self) -> bool {
        self.anim == PedAnimState::Collapse as u8
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct GateTip {
    pub(crate) collider: usize,
    activation: u32,
    gate: usize,
    prop: Option<u32>,
    count: usize,
    slot: usize,
    point: Vec3,
    extent: Vec3,
    local: Vec3,
}

/// Animation states that override the host's ordinary gait/roll selection.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum PedAnimState {
    #[default]
    Locomotion = 0,
    Falling = 9,
    Landing = 10,
    Collapse = 11,
    /// Optional cut clip, outside the retail PEDO +0x34c dispatch table.
    BailOutDive = 128,
    /// Lost Feature: every character ships this swing and nothing plays it.
    Punch = 129,
    /// Steps on the spot while turning (state 0x15).
    Turn = 130,
    /// Comes to a stand after running (state 3).
    Stop = 131,
    /// Throws a switch over, and back (states 0x1b and 0x1a).
    SwitchOver = 132,
    SwitchBack = 133,
    /// Slides down a steep slope, facing uphill or downhill (states 7 and 8).
    SlideUphill = 134,
    SlideDownhill = 135,
}

impl PedAnimState {
    /// SBX Handle clip and duration in seconds. Retail states use rows 16..18 at 0x1026eec8.
    pub fn clip(self) -> Option<(usize, f32)> {
        match self {
            Self::Locomotion => None,
            Self::Falling => Some((1, 0.8)),
            Self::Landing => Some((3, 0.733_333)),
            Self::Collapse => Some((2, 0.466_667)),
            // Clip 17 has a stationary Handle. Clip 18 travels 3.81 m sideways.
            Self::BailOutDive => Some((18, 1.533_333)),
            Self::Punch => Some((17, 1.533_333)),
            Self::Turn => Some((19, 0.8)),
            // 0.4 s at 1.25 (0x100994b1).
            Self::Stop => Some((12, 0.32)),
            Self::SwitchOver | Self::SwitchBack => Some((16, 1.7)),
            // 0x10096d85 by way of two tables: who faces uphill plays clip 13.
            Self::SlideUphill => Some((13, 0.766_667)),
            Self::SlideDownhill => Some((14, 0.766_667)),
        }
    }

    pub fn from_wire(code: u8) -> Option<Self> {
        [
            Self::Falling,
            Self::Landing,
            Self::Collapse,
            Self::BailOutDive,
            Self::Punch,
            Self::Turn,
            Self::Stop,
            Self::SwitchOver,
            Self::SwitchBack,
            Self::SlideUphill,
            Self::SlideDownhill,
        ]
        .into_iter()
        .find(|&s| s as u8 == code)
    }

    pub fn repeats(self) -> bool {
        matches!(
            self,
            Self::Falling | Self::Turn | Self::SlideUphill | Self::SlideDownhill
        )
    }

    pub fn backwards(self) -> bool {
        self == Self::SwitchBack
    }

    /// Nothing else moves the body until the clip is over.
    fn on_the_spot(self) -> bool {
        matches!(
            self,
            Self::Landing | Self::Punch | Self::SwitchOver | Self::SwitchBack
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PedestrianState {
    pub position: Vec3,
    pub velocity: Vec3,
    pub yaw: f32,
    pub grounded: bool,
    /// Kept for old snapshots. PEDO uses ordinary ground support under water.
    pub swimming: bool,
    pub health: f32,
    pub max_health: f32,
    #[serde(default)]
    pub(crate) driver_team: Option<i32>,
    #[serde(skip)]
    pub(crate) cheat_invincible: bool,
    /// On the script's invincible list, which a hard landing respects too (0x10099306).
    #[serde(skip)]
    pub(crate) protected: bool,
    /// The car that threw this walker, credited if the landing kills (0x10095e0e).
    #[serde(skip)]
    pub(crate) thrown_by: Option<u32>,
    /// The car whose throw the mission script has yet to hear of.
    #[serde(skip)]
    pub(crate) rammed_by: Option<u32>,
    // Controller save/restore at 0x10027461 / 0x100276d0.
    #[serde(default)]
    pub(crate) script_controlled: bool,
    pub walk_speed: f32,
    pub jog_speed: f32,
    pub run_speed: f32,
    pub jump_height: f32,
    // PEDO +0x358 retains the takeoff support through the airborne state.
    #[serde(default)]
    pub(crate) fall_origin: Option<f32>,
    /// In the air because of our own jump key, which the original does not have.
    pub(crate) jumped: bool,
    /// The landing now shown ended a jump.
    #[serde(default)]
    pub(crate) sprang: bool,
    #[serde(default)]
    pub anim_state: PedAnimState,
    /// Seconds into the override. Loop fall, hold the final collapse pose.
    #[serde(default)]
    pub anim_time: f32,
    /// What the legs do while nothing overrides them: `Turn`, `Stop`, a slide or plain walking.
    #[serde(skip)]
    pub gait: PedAnimState,
    #[serde(skip)]
    pub gait_time: f32,
    #[serde(skip)]
    pub(crate) ran: bool,
    /// Keeps the steps going between two movements of the mouse.
    #[serde(skip)]
    pub(crate) turn_hold: f32,
    /// Seconds left of the step back at the foot of a slope.
    pub(crate) back_step: f32,
    pub handgun_cooldown: f32,
    /// The walker's own lamp (0x10094de8): 20 m, switched with the headlight key.
    #[serde(default)]
    pub light_on: bool,
    pub roll_timer: f32,
    pub roll_dir: f32,
    /// Outward normal of the parked vehicle just walked into, else zero.
    #[serde(default)]
    pub(crate) shove: Vec3,
    #[serde(skip)]
    pub(crate) detour: Vec<Vec3>,
    #[serde(skip)]
    pub(crate) detour_goal: Vec3,
    #[serde(skip)]
    pub(crate) detour_retry: f32,
    #[serde(skip)]
    pub(crate) detour_blocked_secs: f32,
    #[serde(skip)]
    pub(crate) detour_revision: u32,
    #[serde(skip)]
    pub(crate) wide_pass: u8,
    #[serde(skip)]
    pub(crate) gate_tips: Vec<GateTip>,
    #[cfg(test)]
    #[serde(skip)]
    pub(crate) searches: usize,
    #[cfg(test)]
    #[serde(skip)]
    pub(crate) expanded: usize,
    #[cfg(test)]
    #[serde(skip)]
    pub(crate) checked_samples: Option<usize>,
    #[cfg(test)]
    #[serde(skip)]
    pub(crate) swept_passes: usize,
    #[cfg(test)]
    #[serde(skip)]
    pub(crate) swept_exhausted: bool,
    #[cfg(test)]
    #[serde(skip)]
    pub(crate) stride_points: Option<Vec<Vec3>>,
}

impl Default for PedestrianState {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            yaw: 0.0,
            grounded: true,
            swimming: false,
            health: 100.0,
            max_health: 100.0,
            driver_team: None,
            cheat_invincible: false,
            protected: false,
            thrown_by: None,
            rammed_by: None,
            script_controlled: false,
            walk_speed: 1.7,
            // The body's own clip sets the pace (0x10092605): 4.32 m/s, played at 1.25
            // (0x1009946b). `Jog_speed` and the other two in the .stf files go unread.
            jog_speed: 5.4,
            run_speed: 6.84,
            jump_height: 2.0,
            fall_origin: None,
            jumped: false,
            sprang: false,
            anim_state: PedAnimState::Locomotion,
            anim_time: 0.,
            gait: PedAnimState::Locomotion,
            gait_time: 0.,
            ran: false,
            turn_hold: 0.,
            back_step: 0.,
            handgun_cooldown: 0.0,
            light_on: false,
            roll_timer: 0.0,
            roll_dir: 0.0,
            shove: Vec3::ZERO,
            detour: Vec::new(),
            detour_goal: Vec3::ZERO,
            detour_retry: 0.,
            detour_blocked_secs: 0.,
            detour_revision: 0,
            wide_pass: 0,
            gate_tips: Vec::new(),
            #[cfg(test)]
            searches: 0,
            #[cfg(test)]
            expanded: 0,
            #[cfg(test)]
            checked_samples: None,
            #[cfg(test)]
            swept_passes: 0,
            #[cfg(test)]
            swept_exhausted: false,
            #[cfg(test)]
            stride_points: None,
        }
    }
}

pub(crate) const RADIUS: f32 = 0.55;
const GATE_HOLD_SECS: f32 = 1.1;
pub(crate) const HALF_HEIGHT: f32 = 0.85;
const STEP_HEIGHT: f32 = 0.35;
/// 0x10096d36: closer to the ground than this is still standing on it.
const DROP_HEIGHT: f32 = 0.5;
const MIN_UP: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// Clip 7 at its own pace (0x1009952e).
const BACK_SPEED: f32 = 1.03;
// 0x100994c6/0x100994fa → Taurus Handle clips 4/5. 0x10092562
// uses the penultimate key and key zero, not the clip end pose.
pub const ROLL_DURATION: f32 = 1.533_333;
const EXIT_ROLL: f32 = ROLL_DURATION - 0.5;
const ROLL_SPEEDS: [f32; 2] = [3.754_583 / 1.511_111, 4.576_651 / 1.511_111];
// 0x10092434 indexes clip 23 on Taurus (0x1026eec8 + 0x28).
// PEDO advances the clip clock as a stored float at 0x10097889.
pub const HANDGUN_INTERVAL: f32 = 0.45;
/// The node "POF" of the figures at the start of a shot.
const MUZZLE: Vec3 = Vec3::new(-0.12, 1.6, 0.7);
pub(crate) const PED_GRAVITY: f32 = 9.8;
// Reach past the chassis box. The running game stops a walker 2.03 m from the
// center line of a Dover, whose half width is 1.15 m.
const TOUCH_RADIUS: f32 = 0.88;
const TOUCH_HEIGHT: f32 = 0.904;

// 0x1007b1e0..0x1007b295 plays the last part of each side's clip.
// One update starts recoil and another returns the arm to ready.
pub(crate) const ARM_OUT: f32 = 0.666_667 - 0.0001;

pub(crate) fn window_interval(yaw: f32, dt: f32) -> f32 {
    let end = if yaw < 0. { 0.966_667 } else { 1. };
    end - 0.666_667 - 0.0001 + 2. * dt
}

// Distance to the first intersection on a unit ray, including starts inside.
pub(crate) fn ray_sphere_entry(offset: Vec3, axis: Vec3, radius: f32) -> Option<f32> {
    let along = offset.dot(axis);
    let chord_sq = radius * radius - (offset - axis * along).length_squared();
    if chord_sq < 0. {
        return None;
    }
    let half = chord_sq.sqrt();
    (along + half >= 0.).then_some((along - half).max(0.))
}

fn wrap_angle(angle: f32) -> f32 {
    angle.sin().atan2(angle.cos())
}

fn fatal_landing(drop: f32, velocity: Vec3) -> bool {
    // 0x10099258..0x1009930e tests the entire velocity before the snap.
    drop > 6. || velocity.length_squared() > 100.
}

/// Seconds into the swing at which the arm is furthest forward.
pub(crate) const PUNCH_LANDS: f32 = 0.87;

type FootHit = (usize, f32, Option<u32>);

impl PedestrianState {
    /// Starts a swing when asked to, and says whether the fist lands on this tick.
    pub(crate) fn swing(&mut self, wanted: bool, dt: f32) -> bool {
        if self.anim_state == PedAnimState::Punch {
            return self.anim_time - dt < PUNCH_LANDS && self.anim_time >= PUNCH_LANDS;
        }
        if wanted
            && self.health > 0.
            && self.grounded
            && self.roll_timer <= 0.
            && self.handgun_cooldown <= 0.
            && self.anim_state == PedAnimState::Locomotion
        {
            self.set_anim(PedAnimState::Punch);
        }
        false
    }

    /// 0x1009a768: which way the arm goes depends on how the switch stood before.
    pub(crate) fn work_switch(&mut self, was_open: bool) {
        self.roll_timer = 0.;
        self.velocity = Vec3::ZERO;
        self.set_anim(if was_open {
            PedAnimState::SwitchOver
        } else {
            PedAnimState::SwitchBack
        });
    }

    /// The state to draw and the time into its clip. `Locomotion` leaves the choice to the speed.
    pub fn shown(&self) -> (PedAnimState, f32) {
        if self.anim_state != PedAnimState::Locomotion {
            (self.anim_state, self.anim_time)
        } else if self.roll_timer > 0. || !self.grounded || self.handgun_cooldown > 0.05 {
            (PedAnimState::Locomotion, 0.)
        } else {
            (self.gait, self.gait_time)
        }
    }

    /// The same as one number, for other machines and for everybody who is not the player.
    pub fn wire_anim(&self) -> u8 {
        let state = self.shown().0;
        if self.health <= 0. {
            PedAnimState::Collapse as u8
        } else if state != PedAnimState::Locomotion {
            state as u8
        } else if self.roll_timer > 0. {
            if self.roll_dir < 0. { 3 } else { 4 }
        } else if !self.grounded {
            2
        } else if self.handgun_cooldown > 0.05 {
            5
        } else {
            u8::from(self.velocity.with_y(0.).length_squared() > 0.25 * 0.25)
        }
    }

    /// The states 1, 2, 3 and 0x15 (0x10098696-0x100988dc).
    fn choose_gait(&mut self, input: &PedestrianInput, slide: Option<Vec3>, dt: f32) {
        let runs = input.move_forward > 0.3;
        let moves = runs || input.move_forward < -0.5 || input.strafe != 0.;
        self.turn_hold = if input.turn_yaw.abs() > 0.8 {
            0.15
        } else {
            (self.turn_hold - dt).max(0.)
        };
        let next = if let Some(slide) = slide {
            if slide.dot(Vec3::new(self.yaw.sin(), 0., self.yaw.cos())) > 0. {
                PedAnimState::SlideDownhill
            } else {
                PedAnimState::SlideUphill
            }
        } else if moves || !self.grounded || self.roll_timer > 0. {
            PedAnimState::Locomotion
        } else if self.ran || (self.gait == PedAnimState::Stop && self.gait_time < 0.32) {
            PedAnimState::Stop
        } else if self.turn_hold > 0. {
            PedAnimState::Turn
        } else {
            PedAnimState::Locomotion
        };
        self.ran = runs && self.grounded && slide.is_none();
        if self.gait == next {
            self.gait_time += dt;
        } else {
            (self.gait, self.gait_time) = (next, 0.);
        }
    }

    fn set_anim(&mut self, state: PedAnimState) {
        if self.anim_state != state {
            self.anim_state = state;
            self.anim_time = 0.;
        }
    }

    pub(crate) fn advance_anim(&mut self, dt: f32) {
        let Some((_, duration)) = self.anim_state.clip() else {
            return;
        };
        self.anim_time += dt;
        match self.anim_state {
            PedAnimState::Falling => self.anim_time %= duration,
            PedAnimState::Landing
            | PedAnimState::BailOutDive
            | PedAnimState::Punch
            | PedAnimState::SwitchOver
            | PedAnimState::SwitchBack
                if self.anim_time >= duration =>
            {
                self.set_anim(PedAnimState::Locomotion);
            }
            // A thrown body finishes its fall on the ground.
            PedAnimState::Collapse if !self.grounded => {
                self.anim_time = self.anim_time.min(duration * 0.5);
            }
            PedAnimState::Collapse => self.anim_time = self.anim_time.min(duration),
            _ => {}
        }
    }

    pub(crate) fn survive_landing(&mut self, health: f32) {
        self.health = health;
        self.thrown_by = None;
        self.sprang = false;
        self.set_anim(PedAnimState::Landing);
    }

    pub(crate) fn collect_blasts(
        &mut self,
        events: &[crate::SimEvent],
        first: usize,
        blasts: &[crate::weapons::BlastSource],
        me: crate::weapons::Person,
        scale: f32,
        hits: &mut Vec<FootHit>,
    ) {
        use crate::{SimEvent, weapons};
        let ped_pos = self.position;
        for (index, event) in events.iter().enumerate().skip(first) {
            let SimEvent::Explosion {
                position: epos,
                radius: erad,
                ..
            } = *event
            else {
                continue;
            };
            let source = blasts.iter().find(|b| b.event == index);
            let distance = ped_pos.distance(epos);
            if erad <= 0. || distance > erad || source.is_some_and(|b| b.struck == Some(me)) {
                continue;
            }
            let (raw, scripted) = if let Some(b) = source {
                (
                    b.damage * weapons::splash_falloff(b.class, distance, erad),
                    b.scripted,
                )
            } else {
                // Unattributed scenery and destruction effects.
                (
                    110. * weapons::quadratic_splash_falloff(distance, erad),
                    false,
                )
            };
            if raw != 0. {
                let both = self.script_controlled && scripted;
                hits.push((
                    index,
                    crate::difficulty::pedestrian_damage(if both { raw * 0.4 } else { raw }, scale),
                    source.and_then(|b| b.owner),
                ));
                // PEDO +0x364 accumulates the unscaled blast kick (0x1007a039).
                let push = (ped_pos - epos + Vec3::Y * 1.3).normalize_or(Vec3::Y);
                self.velocity += push * ((raw + 5000.).min(15000.) / 600.) + Vec3::Y * 2.;
                self.position.y += 0.2;
                self.grounded = false;
            }
        }
    }

    // Once a hit kills USER, a later nonlethal hit cannot steal credit.
    /// Falls down. Dying leaves the speed of a throw alone (0x1009a7f0), so `lie` carries it on.
    pub(crate) fn collapse(&mut self) {
        self.anim_state = PedAnimState::Collapse;
        self.anim_time = 0.;
        if self.grounded {
            self.velocity = Vec3::ZERO;
        }
    }

    /// The dead: 0x10096b70 goes on moving a body until it has landed.
    pub(crate) fn lie(&mut self, world: &SimWorld, dt: f32) {
        self.advance_anim(dt);
        if self.grounded {
            return;
        }
        let pose = (self.anim_state, self.anim_time);
        self.walk_strides(world, dt);
        (self.anim_state, self.anim_time) = pose;
        if self.grounded {
            self.velocity = Vec3::ZERO;
        }
    }

    /// PED_ATTACK 0x100232e0: step back from a target within 36 degrees of straight ahead
    /// (0x100272f0 pulls the stick), and circle one that is further round with the gun arm out to
    /// its side. Never stand still.
    pub(crate) fn run_to_attack(&mut self, target: Vec3, world: &SimWorld, dt: f32) {
        let (heading, arm) = self.attack_heading(target);
        self.detour.clear();
        let turn = wrap_angle(heading - self.yaw) / dt.max(1e-4);
        self.step(
            PedestrianInput {
                turn_yaw: turn.clamp(-4., 4.),
                move_forward: if arm == 0. { -1. } else { 1. },
                ..Default::default()
            },
            world,
            dt,
        );
    }

    /// The yaw to run at and which way the gun arm points from it. 0x100232e0: both sides are
    /// asked for 0.2 radians too far to the right, so walkers miss on one side.
    fn attack_heading(&self, target: Vec3) -> (f32, f32) {
        let to = target - self.position;
        let bearing = to.x.atan2(to.z);
        let off = wrap_angle(bearing - self.yaw);
        if off.abs() < std::f32::consts::PI / 5. {
            (bearing, 0.)
        } else {
            let arm = std::f32::consts::FRAC_PI_2.copysign(off);
            (bearing - arm - 0.2, arm)
        }
    }

    /// Pulls the trigger once the gun is within 18 degrees of the target, at any distance.
    /// Returns the shot's direction.
    pub(crate) fn attack_on_foot(&mut self, target: Vec3) -> Option<Vec3> {
        let to = target - self.position;
        // 0x10095622: whoever just died of a fall does not fire any more.
        let dead = self.health <= 0.;
        if dead || to.with_y(0.).length_squared() < 1e-3 || self.handgun_cooldown > 0. {
            return None;
        }
        let (heading, arm) = self.attack_heading(target);
        if wrap_angle(heading - self.yaw).abs() >= 0.314_159_27 {
            return None;
        }
        self.handgun_cooldown = HANDGUN_INTERVAL;
        // 0x1009af18: along the arm, not at the target. Only the aim help bends it from there.
        Some(Quat::from_rotation_y(self.yaw + arm) * Vec3::Z)
    }

    /// 0x1009b10b: a shot leaves the tip of the gun, which points along `dir`.
    pub(crate) fn muzzle(&self, dir: Vec3) -> Vec3 {
        self.position + Quat::from_rotation_y(dir.x.atan2(dir.z)) * MUZZLE
    }

    pub(crate) fn take_hits(
        &mut self,
        hits: &mut Vec<FootHit>,
        invincible: bool,
    ) -> Option<Option<u32>> {
        hits.sort_by_key(|h| h.0);
        for (_, damage, owner) in hits.drain(..) {
            if !invincible && self.health > 0. {
                self.health = (self.health - damage).max(0.);
                if self.health == 0. {
                    return Some(owner);
                }
            }
        }
        None
    }

    pub fn spawn_beside_vehicle(veh_pos: Vec3, veh_yaw: f32, world: &SimWorld) -> Self {
        let side = Vec3::new(veh_yaw.cos(), 0.0, -veh_yaw.sin());
        Self::try_exit_vehicle(veh_pos, veh_pos + side * 2.4, veh_yaw, world).unwrap_or_else(|| {
            Self {
                position: veh_pos.with_y(world.sample_ground(veh_pos).height),
                yaw: veh_yaw,
                ..Self::default()
            }
        })
    }

    /// Start outside the body, facing the car for the first interaction.
    #[cfg(test)]
    pub(crate) fn start_at_parked_car(car: &VehicleState, world: &SimWorld) -> Option<Self> {
        let door = car.spec.ped_door_local;
        let side = (car.spec.half_width + 2. * RADIUS).max(door.x.abs());
        let mut ped = Self::exit_at(
            car.position,
            car.rotation,
            door.with_x(side.copysign(door.x)),
            world,
        )?;
        let toward_car = car.position - ped.position;
        ped.yaw = toward_car.x.atan2(toward_car.z);
        Some(ped)
    }

    pub(crate) fn dismount(
        &self,
        car: &VehicleState,
        world: &SimWorld,
        forced: bool,
    ) -> Option<Self> {
        let mut ped = Self::exit_car(car, world, forced)?;
        ped.health = self.health;
        ped.max_health = self.max_health;
        ped.driver_team = Some(car.team);
        // 0x100be95f clears only the vacated chassis.
        ped.script_controlled = self.script_controlled;
        Some(ped)
    }

    pub(crate) fn exit_car(car: &VehicleState, world: &SimWorld, forced: bool) -> Option<Self> {
        if let Some((rotation, local)) = Self::beside_overturned(car, world) {
            let mut ped = Self::door_exit(car.position, rotation, local, world, forced)?;
            let reach = ped.position.y + STEP_HEIGHT;
            ped.position.y = world.sample_ground_below(ped.position, reach).height;
            ped.grounded = true;
            ped.roll_timer = EXIT_ROLL;
            return Some(ped);
        }
        Self::door_exit(
            car.position,
            car.rotation,
            car.spec.ped_door_local,
            world,
            forced,
        )
    }

    /// The door of a car that lies on its roof or side is under the car or up in the air.
    /// Gives a level rotation and a place on the ground next to the body instead.
    fn beside_overturned(car: &VehicleState, world: &SimWorld) -> Option<(Quat, Vec3)> {
        let height = car.position.y - world.sample_ground(car.position).height;
        if car.up().y > 0.5 || height > 2.5 {
            return None;
        }
        let forward = (car.rotation * Vec3::Z).with_y(0.).normalize_or(Vec3::Z);
        let level = Quat::from_rotation_y(forward.x.atan2(forward.z));
        let side = level * Vec3::X;
        let half = car.spec.bbox_min.abs().max(car.spec.bbox_max.abs());
        let wide: f32 = [Vec3::X, Vec3::Y, Vec3::Z]
            .into_iter()
            .map(|axis| (car.rotation * (axis * half.dot(axis))).dot(side).abs())
            .sum();
        let door = (car.rotation * car.spec.ped_door_local).dot(side);
        let reach = (wide + RADIUS + 0.2).copysign(door);
        Some((level, Vec3::X * reach))
    }

    fn door_exit(
        center: Vec3,
        rotation: Quat,
        local: Vec3,
        world: &SimWorld,
        forced: bool,
    ) -> Option<Self> {
        let first = center + rotation * local;
        let second = center + rotation * local.with_x(-local.x);
        // 0x10069bc2 retries the first door unconditionally for a forced
        // exit. State 14/15 copies the door transform and zeros velocity.
        let (position, side) = [(first, local.x), (second, -local.x)]
            .into_iter()
            .find(|&(door, _)| {
                (32. ..=4064.).contains(&door.x)
                    && (32. ..=4064.).contains(&door.z)
                    && Self::door_clear(center, door, world)
            })
            .or_else(|| forced.then_some((first, local.x)))?;
        let forward = rotation * Vec3::Z;
        let grounded = position.y <= world.sample_ground(position).height + STEP_HEIGHT;
        Some(Self {
            position,
            yaw: forward.x.atan2(forward.z),
            grounded,
            // 0x100999ca/0x10099c45: the sideways roll from half a second in, away from the car.
            roll_timer: if grounded { EXIT_ROLL } else { 0. },
            // The walker's right is the car's -X.
            roll_dir: -side.signum(),
            ..Self::default()
        })
    }

    fn door_clear(center: Vec3, door: Vec3, world: &SimWorld) -> bool {
        // 0x100bef94..0x100bf1fb. The rise denominator is the original
        // 3D door offset. A steep rise leaves the endpoint unadjusted.
        let offset = door - center;
        let mut end = center + 1.5 * offset;
        let rise = world.sample_ground(end).height - end.y;
        if rise > 0. && rise < 0.8 * offset.length() {
            end.y += rise;
        }
        let lift = Vec3::Y * 0.25;
        !world.exit_ray_blocked(center + lift, end + lift)
    }

    pub fn try_exit_vehicle(center: Vec3, door: Vec3, yaw: f32, world: &SimWorld) -> Option<Self> {
        let rotation = Quat::from_rotation_y(yaw);
        Self::door_exit(
            center,
            rotation,
            rotation.inverse() * (door - center),
            world,
            false,
        )
    }

    // A parked start needs space for the whole standing pedestrian.
    #[cfg(test)]
    fn exit_at(center: Vec3, rotation: Quat, local: Vec3, world: &SimWorld) -> Option<Self> {
        let forward = rotation * Vec3::Z;
        let door = center + rotation * local;
        let opposite = center + rotation * local.with_x(-local.x);
        // 0x10069b93 and 0x10069bad probe these two doors only.
        for mut pos in [door, opposite] {
            if !(32.0..=4064.0).contains(&pos.x) || !(32.0..=4064.0).contains(&pos.z) {
                continue;
            }
            let ground = world.sample_ground_below(pos, pos.y.max(center.y) + STEP_HEIGHT);
            pos.y = ground.height;
            if center.y - pos.y >= 2.6 || pos.y > center.y + 1.5 || ground.normal.y < MIN_UP {
                continue;
            }
            // Check the path as well as the destination. An otherwise
            // clear door point can be just beyond a thin wall.
            if !Self::passage_clear(center, pos, world) {
                continue;
            }
            return Some(Self {
                position: pos,
                yaw: forward.x.atan2(forward.z),
                ..Self::default()
            });
        }
        None
    }

    fn passage_clear(from: Vec3, to: Vec3, world: &SimWorld) -> bool {
        let samples = (from.distance(to) / RADIUS).ceil().clamp(1., 64.) as u32;
        (0..=samples).all(|i| {
            let p = from.lerp(to, i as f32 / samples as f32);
            world
                .resolve_horizontal_collision(p, RADIUS, HALF_HEIGHT)
                .is_none()
                && world
                    .ceiling_hit(p + Vec3::Y * 0.02, p + Vec3::Y * (2. * HALF_HEIGHT))
                    .is_none()
        })
    }

    // pathToTarget normally stops 1.5 m short. Aiming that far
    // short of the chassis center can leave both doors out of reach.
    pub(crate) fn approach_door(&self, car: &VehicleState, world: &SimWorld) -> Option<Vec3> {
        let local = car.spec.ped_door_local;
        [local, local.with_x(-local.x)]
            .map(|offset| car.position + car.rotation * offset)
            .into_iter()
            .filter(|&door| Self::passage_clear(door, car.position, world))
            .min_by(|a, b| {
                a.distance_squared(self.position)
                    .total_cmp(&b.distance_squared(self.position))
            })
    }

    // 0x1009dd40 checks speed and horizontal range before either
    // interaction. The script flag bypasses door distance and facing
    // within 5.5 m, after enterVehicle's tighter 4.5 m gate. Walls do
    // not matter.
    pub(crate) fn scripted_entry(&self, car: &VehicleState) -> bool {
        self.health > 0.
            && (car.position - self.position).with_y(0.).length_squared() < 30.25
            && car.velocity.length_squared() <= 25.
    }

    // 0x1009dfab / 0x1009e140 test H_PED before its mirror. Each
    // successful door supplies a fixed push sign, even in overlapping reach.
    pub(crate) fn entry_door(&self, car: &VehicleState, world: &SimWorld) -> Option<(f32, f32)> {
        let to_car = car.position - self.position;
        // The place beside the UFO's wide hull lies on the 10 m line itself.
        let reach = (car.spec.ped_door_local.x.abs() + 1.8).max(10.);
        if self.health <= 0.
            || car.velocity.length_squared() > 25.
            || to_car.with_y(0.).length_squared() > reach * reach
        {
            return None;
        }
        // 0x1009e01b / 0x1009e08d: weight only the door's vertical
        // offset. Facing always uses the full vector to the chassis.
        let fwd = Vec3::new(self.yaw.sin(), 0., self.yaw.cos());
        if fwd.dot(crate::vehicle::contact_direction(to_car)) <= 0.3 {
            return None;
        }
        let local = car.spec.ped_door_local;
        [(local, -1.), (local.with_x(-local.x), 1.)]
            .into_iter()
            .find_map(|(offset, sign)| {
                let door = car.position + car.rotation * offset;
                let delta = door - self.position;
                let d2 = delta.with_y(delta.y * 0.1).length_squared();
                (d2 < 1.8_f32 * 1.8
                    && Self::passage_clear(self.position, door, world)
                    && Self::passage_clear(door, car.position, world))
                .then_some((d2, sign))
            })
    }

    // PEDO +0x758 is the push sound. The preceding +0xc4 dispatch
    // replaces both velocities, preserving the car transform (0x1009dbf0).
    pub(crate) fn push_car(&self, car: &mut VehicleState) {
        let side = car.rotation * Vec3::X;
        let sign = if (car.position - self.position).dot(side) > 0. {
            -1.
        } else {
            1.
        };
        Self::push_from_door(car, sign);
    }

    pub(crate) fn push_from_door(car: &mut VehicleState, sign: f32) {
        car.velocity = (car.rotation * Vec3::X) * (2. * sign) - car.up() * 4.5;
        car.angular_velocity = Vec3::Z * (3. * sign);
    }

    /// Input that runs straight to a point and stops there.
    pub(crate) fn walk_toward(&self, to: Vec3, dt: f32) -> PedestrianInput {
        let way = (to - self.position).with_y(0.);
        if way.length_squared() < 4. || dt <= 0. {
            return PedestrianInput::default();
        }
        let turn = way.x.atan2(way.z) - self.yaw;
        PedestrianInput {
            turn_yaw: turn.sin().atan2(turn.cos()) / dt,
            move_forward: 1.,
            ..Default::default()
        }
    }

    // 0x10095bd0: touching a vehicle replaces the pedestrian velocity with
    // 2 m/s (plus 1.3 x closing speed) along the contact normal. The car
    // keeps its own motion. Measured the same against a parked retail car.
    pub(crate) fn vehicle_touch(&mut self, car: &VehicleState) {
        // Scripted walkers have no path around chassis, so they still overlap.
        if !self.grounded
            || self.script_controlled
            || car.mission_hidden
            || (car.velocity.length_squared() >= 1. && !car.cheat_stranded)
        {
            return;
        }
        let center = self.position + Vec3::Y * TOUCH_HEIGHT;
        let local = car.rotation.inverse() * (center - car.position);
        let delta = local - local.clamp(car.spec.bbox_min, car.spec.bbox_max);
        if delta.length_squared() > TOUCH_RADIUS * TOUCH_RADIUS {
            return;
        }
        // Door exits can start inside the box. Use the nearest side there.
        let side = if delta.with_y(0.).length_squared() > 1e-6 {
            delta
        } else {
            let mid = (car.spec.bbox_min + car.spec.bbox_max) * 0.5;
            let half = (car.spec.bbox_max - car.spec.bbox_min) * 0.5;
            let p = local - mid;
            if half.x - p.x.abs() < half.z - p.z.abs() {
                Vec3::X * p.x.signum()
            } else {
                Vec3::Z * p.z.signum()
            }
        };
        let n = (car.rotation * side).with_y(0.).normalize_or(car.forward());
        // They also face along the car. Only bounce when walking in, and
        // slide when running alongside.
        let relative = self.velocity - car.velocity;
        let inward = relative.dot(n);
        if inward >= -0.1 * relative.length() {
            self.velocity -= n * inward.min(0.);
            return;
        }
        let push = 1.3 * car.velocity.dot(n).max(0.) + 2.;
        self.velocity = n * push;
        self.shove = n;
        self.roll_timer = 0.;
    }

    // 0x100932c9 supplies a 100 kg PEDO body. Use the same contact
    // impulse as a moving vehicle pair, with the walker as a point mass.
    pub(crate) fn car_impact(&mut self, car: &mut VehicleState) -> Option<(f32, bool)> {
        if !car.is_active() {
            return None;
        }
        // A frozen car keeps its speed for later, but it stands still and throws nobody.
        if car.cheat_stranded && (car.velocity != Vec3::ZERO || car.angular_velocity != Vec3::ZERO)
        {
            let kept = (car.velocity, car.angular_velocity);
            (car.velocity, car.angular_velocity) = (Vec3::ZERO, Vec3::ZERO);
            let hit = self.car_impact(car);
            (car.velocity, car.angular_velocity) = kept;
            return hit;
        }
        // vehicle_touch handles walking into a parked chassis.
        let moving = car.velocity.length_squared() >= 1.;
        if !moving && self.grounded {
            return None;
        }
        let center = self.position + Vec3::Y * HALF_HEIGHT;
        let local = car.rotation.inverse() * (center - car.position);
        let closest = local.clamp(car.spec.bbox_min, car.spec.bbox_max);
        let delta = local - closest;
        if delta.length_squared() > RADIUS * RADIUS {
            return None;
        }
        let point = car.position + car.rotation * closest;
        let n = (car.rotation * delta).normalize_or(
            (center - car.position)
                .with_y(0.)
                .normalize_or(car.forward()),
        );
        // 0x100a1c00..0x100a21d0 uses the full CG offset for both
        // point velocity and resistance. Only the angular kick shortens it.
        let separation = (self.velocity - crate::vehicle::contact_velocity(car, point)).dot(n);
        if separation >= 0. {
            return None;
        }
        let arm = crate::vehicle::collision_arm(car, point);
        let dw = crate::vehicle::angular_response(car, arm, n);
        let inv_car = 1. / car.spec.mass_kg.max(1.);
        let inv_ped = 1. / 100.;
        let inv_sum = inv_car + inv_ped;
        let impulse = 1.6 * crate::vehicle::closing_speed(separation)
            / (inv_sum + crate::vehicle::contact_resistance(car, point, n));
        // 0x10095ce8 reads the car again once the contact has slowed it down.
        let closing = (car.velocity.dot(n) - impulse * inv_car).max(0.);
        self.velocity += n * (impulse * inv_ped);
        // Nobody can stand on a car. Hop off it at the speed any touch gives, over the side
        // or the way one is going already.
        if !moving && n.y > 0.7 {
            let side = car.rotation * (Vec3::X * local.x.signum());
            let way = self.velocity.with_y(0.);
            let way = if way.length() > 0.5 {
                way
            } else {
                side.with_y(0.)
            };
            self.velocity = (way.normalize_or(car.forward()) + Vec3::Y) * 2.;
        }
        // 0x10095bc0: a moving car throws a walker, and above 10 m/s the landing always kills.
        let throw = 1.3 * closing + 2.;
        if moving && throw > 4. {
            self.velocity = n * throw + Vec3::Y * (throw.sqrt() + 2.);
            self.shove = Vec3::ZERO;
            self.roll_timer = 0.;
            self.jumped = false;
            self.set_anim(PedAnimState::Falling);
            self.thrown_by = Some(car.id);
            self.rammed_by = Some(car.id);
            let deadly = if closing > 10. { 2000. } else { 0. };
            let top = self.fall_origin.unwrap_or(self.position.y);
            self.fall_origin = Some(top.max(self.position.y + deadly));
        } else if moving {
            // A slower one pushes him along (0x10095d07).
            self.velocity = n * throw;
        }
        self.grounded &= self.velocity.y <= 0.;
        car.velocity -= n * (impulse * inv_car);
        car.angular_velocity -= dw * impulse;
        // 0x101cffa1..0x101d0007, CAR vs non-CAR +0x21. The
        // pedestrian receives the full share without difficulty scaling.
        let speed = (impulse * inv_sum).min(60.);
        // The audio gate is independent of damage. 0x101d0698
        // requires effective speed > 5 before looking up Collision.
        if speed <= 5. {
            return None;
        }
        if !moving {
            return Some((0., false));
        }
        let mut damage = crate::vehicle::impact_damage(speed);
        let bumper = speed > 20. && car.bumper_hit(point);
        if bumper {
            damage *= 3.;
        }
        Some((crate::difficulty::pedestrian_damage(damage, 1.), bumper))
    }

    pub(crate) fn cutter_entry(&self, from: Vec3, delta: Vec3) -> Option<f32> {
        let offset = self.position + Vec3::Y * HALF_HEIGHT - from;
        let length = delta.length();
        let axis = delta.try_normalize()?;
        ray_sphere_entry(offset, axis, RADIUS)
            .filter(|&entry| entry <= length)
            .map(|entry| entry / length)
    }

    // Search only after a blocked approach. A short four-connected grid can
    // back out of a corner before turning, unlike a greedy tangent choice.
    // Retain the route in reverse order so it costs one pop per waypoint.
    fn plan_detour(&mut self, goal: Vec3, world: &SimWorld) {
        // A quarter metre across the approach samples half-cell gaps.
        // If the local search ran out of space, spend the next granted
        // search on a wider grid. Keep the node budget and sample every
        // intermediate step so a coarse edge cannot skip a wall or drop.
        let stride = if self.wide_pass > 0 { 3 } else { 1 };
        // A 0.75 m grid skips two of the three local approach columns.
        // On a failed wide pass, try those columns on subsequent grants.
        // Pull each half toward the center so no edge becomes longer.
        let inset = self.wide_pass.saturating_sub(1) as f32 * 0.25;
        const WIDTH: usize = 129;
        const HEIGHT: usize = 65;
        const COUNT: usize = WIDTH * HEIGHT;
        const CENTER: usize = COUNT / 2;
        let start = self.position;
        let forward = (goal - start).with_y(0.).normalize_or(Vec3::Z);
        let right = forward.cross(Vec3::Y);
        let probe = world.walk_probe(
            start,
            16. * stride as f32 * std::f32::consts::SQRT_2,
            RADIUS,
            HALF_HEIGHT,
            STEP_HEIGHT,
        );
        let point = |i: usize, height: f32| {
            let x = (i % WIDTH) as f32 - (WIDTH / 2) as f32;
            let z = ((i % COUNT) / WIDTH) as f32 - (HEIGHT / 2) as f32;
            let lateral = (x.abs() * 0.25 * stride as f32 - inset).max(0.).copysign(x);
            start.with_y(height) + (right * lateral + forward * (z * 0.5 * stride as f32))
        };
        // A ramp can return over the approach. Allow two distinct levels
        // at one XZ cell. A failed edge must not close a cell to a later
        // approach from a different height.
        const NODES: usize = COUNT * 2;
        let mut parent = [u16::MAX; NODES];
        let mut heights = [0_f32; NODES];
        parent[CENTER] = CENTER as u16;
        heights[CENTER] = start.y;
        let mut queue = [0u16; NODES];
        queue[0] = CENTER as u16;
        let (mut head, mut tail) = (0, 1);
        let mut best = CENTER;
        let mut reached_edge = false;
        let mut remaining = start.distance_squared(goal);
        while head < tail {
            let i = usize::from(queue[head]);
            let cell = i % COUNT;
            head += 1;
            let distance = point(i, heights[i]).distance_squared(goal);
            if distance < remaining {
                best = i;
                remaining = distance;
                if distance <= 1. || (cell / WIDTH == HEIGHT - 1 && cell % WIDTH == WIDTH / 2) {
                    break;
                }
            }
            if cell / WIDTH == 0
                || cell / WIDTH == HEIGHT - 1
                || cell.is_multiple_of(WIDTH)
                || cell % WIDTH == WIDTH - 1
            {
                reached_edge = true;
                continue;
            }
            'edge: for mut next in [cell + WIDTH, cell - 1, cell + 1, cell - WIDTH] {
                if parent[next] != u16::MAX {
                    if (heights[next] - heights[i]).abs() <= 2. * STEP_HEIGHT {
                        continue;
                    }
                    next += COUNT;
                    if parent[next] != u16::MAX {
                        continue;
                    }
                }
                let pos = point(next, heights[i]);
                if !(32.0..=4064.0).contains(&pos.x) || !(32.0..=4064.0).contains(&pos.z) {
                    continue;
                }
                let from = point(i, heights[i]);
                let mut y = heights[i];
                for step in 1..=stride {
                    let sample = if step == stride {
                        pos
                    } else {
                        from.lerp(pos, step as f32 / stride as f32)
                    };
                    let Some(ground) = probe(sample.with_y(y)) else {
                        continue 'edge;
                    };
                    let next_y = ground.height;
                    let rise = next_y - y;
                    if rise.abs() > STEP_HEIGHT || (rise > 0.001 && ground.normal.y < MIN_UP) {
                        continue 'edge;
                    }
                    y = next_y;
                }
                heights[next] = y;
                parent[next] = i as u16;
                queue[tail] = next as u16;
                tail += 1;
            }
        }
        self.detour_goal = goal;
        self.detour_retry = 0.5;
        self.wide_pass = if self.wide_pass < 3
            && reached_edge
            && remaining > 1.
            && start.distance(goal) - remaining.sqrt() < 2.
        {
            self.wide_pass + 1
        } else {
            0
        };
        #[cfg(test)]
        {
            self.searches += 1;
            self.expanded += head;
        }
        while best != CENTER {
            self.detour.push(point(best, heights[best]));
            best = usize::from(parent[best]);
        }
    }

    #[cfg(test)]
    pub(crate) fn walk_to(&mut self, goal: Vec3, world: &SimWorld, dt: f32) {
        self.walk_with_budget(goal, world, dt, &mut true);
    }

    pub(crate) fn walk_with_budget(
        &mut self,
        goal: Vec3,
        world: &SimWorld,
        dt: f32,
        search_available: &mut bool,
    ) {
        let delta = (goal - self.position).with_y(0.);
        let mut direction = delta.normalize_or_zero();
        self.detour_retry = (self.detour_retry - dt).max(0.);
        let on_level = (goal.y - self.position.y).abs() < 2. * HALF_HEIGHT;
        let arrived = on_level && delta.length_squared() <= 1.5 * 1.5;
        // A moving door can cross many grid cells before a walker gets
        // around a corner. Keep the useful prefix until the goal reverses
        // direction, moves outside the local grid, or becomes reachable.
        let moved = goal.distance_squared(self.detour_goal);
        if arrived
            || (moved > 4.
                && (moved > 16. * 16.
                    || delta.dot((self.detour_goal - self.position).with_y(0.)) <= 0.))
        {
            self.detour.clear();
            self.wide_pass = 0;
        }
        // Test the full shortcut on a gate change or significant goal
        // motion. A closing leaf is also checked at the next waypoint.
        if self.detour_revision != world.gate_revision && self.detour.is_empty() {
            // A newly open passage can be narrower than the wide grid.
            // Retry locally on the next grant, even during the cooldown.
            self.wide_pass = 0;
            self.detour_retry = 0.;
        }
        if self.detour_revision != world.gate_revision || (!self.detour.is_empty() && moved > 4.) {
            self.detour_goal = goal;
            if !self.detour.is_empty()
                && on_level
                && delta.length_squared() <= 32. * 32.
                && Self::passage_clear(self.position, self.position + delta, world)
            {
                self.detour.clear();
            }
        }
        while self
            .detour
            .last()
            .is_some_and(|p| (*p - self.position).with_y(0.).length_squared() < 0.18 * 0.18)
        {
            self.detour.pop();
        }
        if self
            .detour
            .last()
            .is_some_and(|p| p.distance_squared(self.position) > 2. * 2.)
        {
            self.detour.clear();
        }
        // A closing gate can cover the next cell of a previously clear
        // route. Replanning mid-turn rotates the grid away from the gap.
        // Brake in place for one gate stroke, then seek an alternate path.
        let blocked_waypoint = self.detour.last().is_some_and(|p| {
            world
                .resolve_horizontal_collision(*p, RADIUS, HALF_HEIGHT)
                .is_some()
        });
        if blocked_waypoint {
            self.detour_blocked_secs += dt;
            // Keep the blocked waypoint until this walker gets a search.
            // Its direction can differ from the short probe toward the goal.
            if self.detour_blocked_secs < GATE_HOLD_SECS || !*search_available {
                self.step(PedestrianInput::default(), world, dt);
                return;
            }
            self.detour.clear();
        }
        self.detour_blocked_secs = 0.;
        if self.detour.is_empty() && !arrived {
            let ahead = self.position + direction * (1.5 * RADIUS);
            // Close to a thin wall the far probe can be on its back
            // face, with the normal pointing in the direction of travel.
            let hit = [self.position + direction * (0.5 * RADIUS), ahead]
                .into_iter()
                .find_map(|p| {
                    world
                        .resolve_horizontal_collision(p, RADIUS, HALF_HEIGHT)
                        .filter(|hit| direction.dot(hit.normal) < 0.)
                });
            let floor = world.sample_ground(ahead).height;
            let rise = floor - self.position.y;
            if blocked_waypoint
                || hit.is_some()
                || rise.abs() > STEP_HEIGHT
                || (!on_level && delta.length_squared() < 4.)
            {
                let last_wide_pass = self.wide_pass == 3;
                if self.detour_retry <= 0. && *search_available {
                    *search_available = false;
                    self.plan_detour(goal, world);
                }
                if self.wide_pass > 0 || self.detour_retry <= 0. {
                    // Hold the search origin while waiting for a wider pass.
                    // Sliding along the wall rotates the grid away from gaps.
                    direction = Vec3::ZERO;
                } else if let Some(hit) = hit {
                    // Very long walls can extend beyond the local search.
                    let tangent = Vec3::Y.cross(hit.normal);
                    let along = tangent.dot(self.velocity.normalize_or_zero() + direction);
                    // A head-on approach has no preferred side. Floating
                    // point noise on rotated walls must not choose one.
                    direction = if along.abs() >= 1e-4 {
                        tangent * along.signum()
                    } else if last_wide_pass {
                        // All three wide grids failed. Pick a consistent
                        // side to keep exploring beyond the search window.
                        tangent
                    } else {
                        Vec3::ZERO
                    };
                } else {
                    direction = Vec3::ZERO;
                }
            }
        }
        if let Some(p) = self.detour.last() {
            direction = (*p - self.position).with_y(0.).normalize_or_zero();
        }
        // At sprint speed a right-angle turn needs more than a cell
        // to brake. Slow before corners to keep the feet on the ramp.
        let turning = self.detour.iter().rev().take(3).any(|p| {
            let to = (*p - self.position).with_y(0.);
            to.dot(direction) < 0.9 * to.length()
        });
        self.yaw = direction.x.atan2(direction.z);
        self.step(
            PedestrianInput {
                move_forward: if direction == Vec3::ZERO {
                    0.
                } else if turning {
                    0.5
                } else if !self.detour.is_empty() {
                    1.
                } else {
                    (delta.length() - 1.5).clamp(0., 1.)
                },
                ..Default::default()
            },
            world,
            dt,
        );
    }

    pub fn step(&mut self, input: PedestrianInput, world: &SimWorld, dt: f32) {
        self.step_with_roll(input, world, dt, ROLL_DURATION, ROLL_SPEEDS);
    }

    pub(crate) fn step_with_roll(
        &mut self,
        mut input: PedestrianInput,
        world: &SimWorld,
        dt: f32,
        duration: f32,
        speeds: [f32; 2],
    ) {
        if dt <= 0.0 || !dt.is_finite() {
            return;
        }
        self.advance_anim(dt);
        if self.anim_state == PedAnimState::Collapse {
            return;
        }
        // A jump is Open82's own, and nobody has to wait after one.
        if self.anim_state.on_the_spot() && !self.sprang {
            let punches = self.anim_state == PedAnimState::Punch;
            input = PedestrianInput {
                turn_yaw: if punches { input.turn_yaw } else { 0. },
                ..Default::default()
            };
        }
        self.handgun_cooldown = (self.handgun_cooldown - dt).max(0.0);
        // 0x10096d1c probes the ground and 0x10097261 uses its friction.
        // There is no separate support plane or locomotion state for water.
        self.swimming = false;
        let was_rolling = self.roll_timer > 0.0;
        self.roll_timer = (self.roll_timer - dt).max(0.0);
        self.yaw += input.turn_yaw * dt;

        let fwd = Vec3::new(self.yaw.sin(), 0.0, self.yaw.cos());
        // With +Z forward and +Y up, screen right is -X at yaw zero.
        let right = fwd.cross(Vec3::Y);
        let slide = self.slope_slide(world, dt);
        // 0x10096ea1: whoever slid down backwards takes one step back at the bottom.
        if slide.is_none() && self.gait == PedAnimState::SlideUphill && self.grounded {
            self.back_step = 0.8;
        }
        self.back_step = (self.back_step - dt).max(0.);
        if input.roll_left || input.roll_right || slide.is_some() || !self.grounded {
            self.back_step = 0.;
        } else if self.back_step > 0. {
            input.move_forward = -1.;
            input.strafe = 0.;
        }
        self.choose_gait(&input, slide, dt);
        if let Some(slide) = slide {
            self.velocity = slide.with_y(self.velocity.y);
            self.roll_timer = 0.;
            self.walk_strides(world, dt);
            return;
        }
        // 0x1009847c tests left first. States 4/5 can only leave
        // through the completion flag (0x1009892d / 0x1009910c).
        if self.grounded && !was_rolling && (input.roll_left || input.roll_right) {
            self.roll_timer = duration;
            self.roll_dir = if input.roll_left { -1.0 } else { 1.0 };
        }

        if self.roll_timer > 0.0 {
            self.velocity = (right * (self.roll_dir * speeds[usize::from(self.roll_dir > 0.)]))
                .with_y(self.velocity.y);
        } else {
            let direction = (fwd * input.move_forward + right * input.strafe).clamp_length_max(1.0);
            let speed = if input.move_forward < 0.0 {
                BACK_SPEED
            } else if input.walk {
                self.walk_speed
            } else if input.sprint {
                self.run_speed
            } else {
                self.jog_speed
            };
            let target = direction * speed;
            if !self.grounded || target.dot(self.shove) >= 0. {
                self.shove = Vec3::ZERO;
            }
            // A short ground response (~0.09 s to jog) and weaker air control
            // preserve momentum from jumps and blast impulses.
            // Nobody steers who simply ran off an edge.
            let acceleration = match self.grounded {
                true => 52.0,
                false if self.jumped || self.thrown_by.is_some() => 7.0,
                false => 0.0,
            };
            let horizontal = if was_rolling {
                Vec3::ZERO
            } else {
                self.velocity.with_y(0.0)
            };
            let change = if self.shove == Vec3::ZERO {
                (target - horizontal).clamp_length_max(acceleration * dt)
            } else {
                // Retail regains speed at about 1/s while pressing into a car.
                (target - horizontal) * (1. - (-dt).exp())
            };
            self.velocity = (horizontal + change).with_y(self.velocity.y);
            if self.grounded && input.jump {
                // Low gravity keeps the same takeoff, so the jump goes higher.
                self.velocity.y = (2.0 * PED_GRAVITY * self.jump_height).sqrt();
                self.grounded = false;
                self.jumped = true;
            }
        }

        self.walk_strides(world, dt);
    }

    /// 0x10096d85 and 0x1009705e: ground steeper than 45 degrees carries a walker downhill, faster
    /// by 9.8 m/s2 times what the normal lacks of upright. The foot of a gully lets go again.
    fn slope_slide(&self, world: &SimWorld, dt: f32) -> Option<Vec3> {
        if !self.grounded || self.script_controlled || !self.detour.is_empty() {
            return None;
        }
        let ground = world.sample_ground_below(self.position, self.position.y + STEP_HEIGHT);
        if ground.normal.y >= MIN_UP || (ground.height - self.position.y).abs() > DROP_HEIGHT {
            return None;
        }
        let downhill = ground.normal.with_y(0.).try_normalize()?;
        let ahead = self.position + downhill * 0.3;
        let below = world.sample_ground_below(ahead, self.position.y + STEP_HEIGHT);
        let up = ground.normal.y.max(0.1);
        let along = self.velocity.with_y(0.).dot(downhill).max(0.) / up;
        let speed = (along + (1. - ground.normal.y) * PED_GRAVITY * dt).min(40.);
        (below.height < self.position.y - 0.15).then(|| downhill * (speed * up))
    }

    fn walk_strides(&mut self, world: &SimWorld, dt: f32) {
        // A leaf can become solid around a moving walker. Resolve on the
        // original side before the next stride can cross its center plane.
        if self.detour_revision != world.gate_revision {
            self.detour_revision = world.gate_revision;
            self.position = self.resolve_walls(world, self.position);
        }

        // Bound each horizontal sweep so a roll or explosion cannot skip a thin wall.
        let steps = (self.velocity.with_y(0.0).length() * dt / (RADIUS * 0.5))
            .ceil()
            .clamp(1.0, 64.0) as u32;
        for i in 0..steps {
            self.advance(
                world,
                dt / steps as f32,
                [i, i + 1].map(|k| k as f32 / steps as f32),
            );
            #[cfg(test)]
            if let Some(points) = &mut self.stride_points {
                points.push(self.position);
            }
        }
    }

    fn resolve_walls(&mut self, world: &SimWorld, mut pos: Vec3) -> Vec3 {
        // At a closing tip beside a jamb the normals can oppose each
        // other. Each correction then re-enters the other collider.
        let mut previous: Option<Vec3> = None;
        for _ in 0..8 {
            for axis in [0, 2] {
                let bounded = pos[axis].clamp(32.0, 4064.0);
                if bounded != pos[axis] {
                    self.velocity[axis] = 0.0;
                    pos[axis] = bounded;
                }
            }
            let scale = pos.x.abs().max(pos.z.abs());
            let ulp = scale.next_up() - scale;
            // A rounded endpoint and a rounded closest point can each
            // shift half a spacing in both X and Z. Cover their combined
            // diagonal error during detection, keeping the total push
            // allowance at two spacings on coarse grids.
            let margin = if ulp >= 0.0001 { ulp } else { 0. };
            let detection = std::f32::consts::SQRT_2 * margin;
            let Some(hit) =
                world.resolve_horizontal_collision(pos, RADIUS + detection, HALF_HEIGHT)
            else {
                break;
            };
            let mut push = hit.push_out + hit.normal * (2. * margin - detection);
            if let Some(normal) = previous.filter(|n| n.dot(hit.normal) < 0.) {
                // Slide along the preceding contact plane to clear both
                // constraints. Bound the step for nearly parallel faces.
                let tangent = Vec3::new(-normal.z, 0., normal.x);
                let slope = tangent.dot(hit.normal);
                if slope.abs() > 1e-5 {
                    let travel = push.dot(hit.normal) / slope;
                    // A rounded tip curves away from its tangent. Limit
                    // travel to the approximate half-chord at this depth
                    // and never exceed the normal horizontal sweep step.
                    let limit = (2. * RADIUS * push.length()).sqrt().min(RADIUS * 0.5);
                    push = tangent * travel.clamp(-limit, limit);
                }
            }
            pos += push;
            previous = Some(hit.normal);
            let inward = self.velocity.dot(hit.normal).min(0.0);
            self.velocity -= hit.normal * inward;
        }
        pos
    }

    // A receding gate can expose a shortcut through its old corner.
    // The closest vertex may change mid-stride. Keep the nearby active
    // corners in collider space. Replacing a panel may reorder triangles
    // even when the same physical corner continues moving.
    fn remember_gate_tips(&mut self, world: &SimWorld) {
        self.gate_tips.clear();
        for (gate, leaf) in world.gates.iter().enumerate() {
            let Some(index) = leaf.collider_idx else {
                continue;
            };
            let Some(mesh) = world.mesh_colliders.get(index).filter(|m| m.active) else {
                continue;
            };
            if self.position.y + 2. * HALF_HEIGHT < mesh.min_y
                || self.position.y + 0.35 > mesh.max_y
            {
                continue;
            }
            let min = Vec3::new(mesh.min_x, mesh.min_y, mesh.min_z);
            let extent = Vec3::new(mesh.max_x, mesh.max_y, mesh.max_z) - min;
            for (slot, point) in mesh
                .wall_tris
                .iter()
                .flat_map(|tri| [tri.a, tri.b, tri.c])
                .enumerate()
            {
                let d = (point - self.position).with_y(0.).length_squared();
                if d < (2. * RADIUS).powi(2) {
                    self.gate_tips.push(GateTip {
                        collider: index,
                        activation: mesh.activation,
                        gate,
                        slot,
                        prop: mesh.prop_id,
                        count: mesh.wall_tris.len(),
                        point,
                        extent,
                        local: (point - min) / extent.max(Vec3::splat(f32::EPSILON)),
                    });
                }
            }
        }
    }

    fn advance_narrow(
        &mut self,
        world: &SimWorld,
        dt: f32,
        height: f32,
        travel: f32,
        spacing: f32,
        interval: [f32; 2],
    ) -> Vec3 {
        let start = self.position;
        // Match once per stride, before testing the candidate chords.
        // Ignore removed and inactive leaves. Only follow corners of the
        // same prop which still occupy the same place on the panel.
        let mut moving = self
            .gate_tips
            .iter()
            .filter_map(|tip| {
                let mesh = world.mesh_colliders.get(tip.collider)?;
                if !mesh.active
                    || mesh.activation != tip.activation
                    || world.wall_sweeps.contains_key(&tip.collider)
                    || mesh.prop_id != tip.prop
                    || mesh.wall_tris.len() != tip.count
                {
                    return None;
                }
                if world.gates.get(tip.gate)?.collider_idx != Some(tip.collider) {
                    return None;
                }
                let min = Vec3::new(mesh.min_x, mesh.min_y, mesh.min_z);
                let extent = Vec3::new(mesh.max_x, mesh.max_y, mesh.max_z) - min;
                // Allow a stretching leaf, but neither end can move
                // farther than a stride. A larger resize is a new panel.
                if (extent - tip.extent).length_squared() > 4. * travel * travel {
                    return None;
                }
                let target = min + tip.local * extent;
                let matches = |p: Vec3| (p - target).abs().max_element() <= 2. * spacing;
                let tri = &mesh.wall_tris[tip.slot / 3];
                let mut new = [tri.a, tri.b, tri.c][tip.slot % 3];
                if !matches(new) {
                    new = mesh
                        .wall_tris
                        .iter()
                        .flat_map(|t| [t.a, t.b, t.c])
                        .find(|&p| matches(p))?;
                }
                // Only infer continuous motion for a nearby receding tip.
                // Explicit samples below also cover fast approaching arcs.
                let motion = (new - tip.point).with_y(0.);
                if motion.length_squared() > travel * travel || motion.dot(start - tip.point) >= 0.
                {
                    return None;
                }
                Some((tip.point.as_dvec3(), new.as_dvec3(), 0.))
            })
            .collect::<Vec<_>>();
        // Explicit correspondences supersede inferred history. A solid
        // replacement need not be a gate or have the old triangle count.
        for (&index, sweep) in &world.wall_sweeps {
            let Some(mesh) = world.mesh_colliders.get(index) else {
                continue;
            };
            if !mesh.active
                || mesh.activation != sweep.activation
                || mesh.prop_id != sweep.prop
                || start.y + 2. * HALF_HEIGHT < mesh.min_y
                || start.y + 0.35 > mesh.max_y
            {
                continue;
            }
            for &(old, new) in &sweep.corners {
                let [from, to] =
                    interval.map(|t| old.as_dvec3().lerp(new.as_dvec3(), f64::from(t)));
                moving.push((from, to, sweep.deviation));
            }
        }
        let cuts_corner = |end: Vec3| {
            moving.iter().any(|&(old, new, deviation)| {
                // Relative motion is linear between stored poses. Account for
                // rounding the tip in both horizontal coordinates.
                let a = (start.as_dvec3() - old).with_y(0.);
                let b = (end.as_dvec3() - new).with_y(0.);
                let d = b - a;
                if d == glam::DVec3::ZERO {
                    return false;
                }
                let t = (-a.dot(d) / d.length_squared()).clamp(0., 1.);
                let radius =
                    f64::from(RADIUS + spacing * std::f32::consts::FRAC_1_SQRT_2) + deviation;
                (a + t * d).length_squared() < (radius * radius).min(a.length_squared())
            })
        };
        // Samples a chord apart cut into a radius-R circle by about
        // chord²/(8R), or 1/8 spacing. Leave room for the sampled X/Z
        // coordinates and the contact point to round independently.
        let count = (travel / (RADIUS * spacing).sqrt()).ceil().min(64.) as u32;
        let mut pos = start.with_y(height);
        for i in 1..=count {
            let mut next = pos + self.velocity.with_y(0.) * (dt / count as f32);
            // A sequence of clear substeps can still cut a corner between
            // the two stored poses. An inward error at fraction t requires
            // an endpoint correction of error/t. Suppress extra padding
            // between opposing faces where it can block the only exit.
            let mut prev = Vec3::ZERO;
            // A miss at the larger validation radius also rules out a
            // correction. Reuse it only on this identical chord, with
            // the world borrowed immutably for the entire sweep.
            let mut clear = true;
            for j in 1..=i {
                let t = j as f32 / i as f32;
                let sample = start + (next - start) * t;
                if clear {
                    if world
                        .resolve_horizontal_collision(sample, RADIUS + spacing * 1.8, HALF_HEIGHT)
                        .is_none()
                    {
                        continue;
                    }
                    // A hit at the wider radius need not cause a correction.
                    // Keep the original correction and recheck order.
                    clear = false;
                }
                if let Some(hit) =
                    world.resolve_horizontal_collision(sample, RADIUS + spacing * 1.25, HALF_HEIGHT)
                {
                    let inward = self.velocity.dot(hit.normal).min(0.0);
                    self.velocity -= hit.normal * inward;
                    let padding = if hit.normal.dot(prev) < -0.9 {
                        0.
                    } else {
                        spacing * 0.5
                    };
                    next += (hit.push_out + hit.normal * padding) / t;
                    prev = hit.normal;
                }
            }
            let exceeds =
                |end: Vec3| (end - start).with_y(0.).length_squared() > (travel + spacing).powi(2);
            if clear && start + (next - start) == next {
                if exceeds(next) || cuts_corner(next) {
                    break;
                }
                #[cfg(test)]
                if let Some(checked) = &mut self.checked_samples {
                    for j in 1..=i {
                        let at = start + (next - start) * (j as f32 / i as f32);
                        assert!(
                            world
                                .resolve_horizontal_collision(
                                    at,
                                    RADIUS + spacing * 1.8,
                                    HALF_HEIGHT
                                )
                                .is_none()
                        );
                        *checked += 1;
                    }
                }
                pos = next;
                continue;
            }
            // A correction can land on the opposite wall after rounding.
            for _ in 0..3 {
                if let Some(hit) =
                    world.resolve_horizontal_collision(next, RADIUS + spacing, HALF_HEIGHT)
                {
                    next += hit.push_out + hit.normal * spacing * 0.5;
                } else {
                    break;
                }
            }
            // A later projection can invalidate earlier samples. Keep the
            // last clear chord if that happens or the stride overextends.
            if exceeds(next)
                || cuts_corner(next)
                || (1..=i).any(|j| {
                    // The stored sample can round away from a tip by up to
                    // sqrt(2)/2 spacings. Probe 0.75 wider, then subtract
                    // that allowance after restoring the normal component
                    // of the rounding error. Allow extra motion along
                    // the chord unless the opposite face is also close.
                    let along = (next - start) * (j as f32 / i as f32);
                    let sample = start + along;
                    let error = (sample - start) - along;
                    world
                        .resolve_horizontal_collision(sample, RADIUS + spacing * 1.8, HALF_HEIGHT)
                        .is_some_and(|hit| {
                            let depth = (hit.push_out + error).dot(hit.normal);
                            if depth <= spacing * 0.75 {
                                return false;
                            }
                            if depth > spacing * 0.95 {
                                return true;
                            }
                            !world
                                .resolve_horizontal_collision(
                                    sample + hit.normal * (3. * spacing),
                                    RADIUS + spacing * 3.,
                                    HALF_HEIGHT,
                                )
                                .is_some_and(|other| other.normal.dot(hit.normal) < -0.9)
                        })
                })
            {
                break;
            }
            pos = next;
        }
        self.remember_gate_tips(world);
        // A gate tip may have advanced into the previous pose without
        // changing its activation revision. A rejected stride then leaves
        // no clear chord to reuse. Separate against the current geometry.
        if pos.x == start.x && pos.z == start.z {
            return self.resolve_walls(world, pos);
        }
        pos
    }

    // A moving segment can cross a sliding walker between two clear
    // samples, even with both tips metres away. Interpolate separating
    // normals along the walker's chord. Their length is at most one.
    fn separate_swept_edges(
        &mut self,
        world: &SimWorld,
        requested: Vec3,
        interval: [f32; 2],
        spacing: f32,
    ) -> Vec3 {
        let start = self.position.as_dvec3().with_y(0.);
        // Opposing end-pose corrections can walk the candidate along
        // a leaf beyond the substep bound. Restart the joint solve at
        // the stored pose in that case. Moving planes can still push it.
        let end = if (requested - self.position).with_y(0.).length() > RADIUS * 0.5 {
            self.position.with_y(requested.y)
        } else {
            requested
        };
        let mut constraints = Vec::new();
        for (&index, sweep) in &world.wall_sweeps {
            let Some(mesh) = world.mesh_colliders.get(index) else {
                continue;
            };
            if !mesh.active
                || mesh.activation != sweep.activation
                || mesh.prop_id != sweep.prop
                || self.position.y + 2. * HALF_HEIGHT < mesh.min_y
                || self.position.y + 0.35 > mesh.max_y
            {
                continue;
            }
            for &edge in &sweep.edges {
                let [old, new] = interval.map(|t| {
                    edge.map(|i| {
                        let (a, b) = sweep.corners[i];
                        a.as_dvec3().lerp(b.as_dvec3(), f64::from(t)).with_y(0.)
                    })
                });
                let finish = end.as_dvec3().with_y(0.);
                let normal = |p: glam::DVec3, [a, b]: [glam::DVec3; 2]| {
                    let d = b - a;
                    let t = ((p - a).dot(d) / d.length_squared().max(1e-20)).clamp(0., 1.);
                    (p - a - t * d).normalize_or_zero()
                };
                let n = normal(start, old);
                let mut m = normal(finish, new);
                // If the new face has crossed the walker, separate on
                // the original side instead of following a flipped normal.
                if n.dot(m) < 0.5 {
                    m = n;
                }
                if n == glam::DVec3::ZERO {
                    continue;
                }
                let radius = f64::from(RADIUS)
                    + sweep.deviation
                    + f64::from(spacing) * std::f64::consts::SQRT_2;

                for (a, b) in old.into_iter().zip(new) {
                    // The projection of each relative endpoint on the
                    // interpolated normal is quadratic. Bound its middle
                    // and final Bernstein coefficients by moving only the
                    // free end of the stride. The start is already stored.
                    let middle = (start - a).dot(m) + (finish - b).dot(n);
                    // A crushed start is immutable. Interpolate its existing
                    // deficit down to the new one instead of demanding twice
                    // the missing clearance from this tick's free endpoint.
                    let deficit = (radius - (start - a).dot(n)).max(0.);
                    constraints.push((n, 2. * radius - middle - deficit));
                    constraints.push((m, radius - (finish - b).dot(m)));
                }
            }
        }
        if constraints.is_empty() {
            return requested;
        }
        let moving = constraints.len();
        let fallback = |planes: &[(glam::DVec3, f64)]| {
            // The ordinary wall pass may itself have stopped mid-crush.
            // Prefer a stationary chord if its fixed geometry is clear.
            let at = self.position.with_y(end.y);
            let Some(start_hit) = world.static_wall_hit(at, RADIUS, HALF_HEIGHT) else {
                // A moving leaf can still sweep through the stationary
                // circle. Near a fixed face, intersect its tangent through
                // the stored start with every moving half-plane. The usual
                // inflated fixed radius can erase this narrow escape.
                let offset = (at - end).as_dvec3();
                let pad = f64::from(spacing) * std::f64::consts::SQRT_2;
                if planes.iter().all(|(n, d)| offset.dot(*n) + pad >= *d) {
                    return at;
                }
                let Some(face) = world.static_wall_hit(at, RADIUS + 1.8 * spacing, HALF_HEIGHT)
                else {
                    return at;
                };
                let normal = face.normal.as_dvec3().normalize_or_zero();
                let tangent = glam::DVec3::Y.cross(normal);
                let limit = f64::from(RADIUS * 0.5);
                let (mut lo, mut hi) = (-limit, limit);
                for &(n, depth) in planes {
                    let need = depth - offset.dot(n);
                    let slope = tangent.dot(n);
                    if slope > 1e-10 {
                        lo = lo.max(need / slope);
                    } else if slope < -1e-10 {
                        hi = hi.min(need / slope);
                    } else if need > 0. {
                        return at;
                    }
                }
                if lo > hi {
                    return at;
                }
                let slide = (at.as_dvec3() + tangent * 0_f64.clamp(lo, hi)).as_vec3();
                if slide.as_dvec3().distance_squared(at.as_dvec3()) <= limit * limit
                    && world.clear_wall_slide(at, slide, RADIUS, HALF_HEIGHT)
                {
                    return slide;
                }
                return at;
            };
            // A newly activated obstacle may already cover the start.
            // Allow an escape, never a larger fixed-wall penetration.
            if world
                .static_wall_hit(end, RADIUS, HALF_HEIGHT)
                .is_some_and(|hit| {
                    hit.push_out.length_squared() >= start_hit.push_out.length_squared()
                })
            {
                at
            } else {
                end
            }
        };
        // A leaf correction can put a previously clear walker through a
        // fixed jamb. Add its tangent and re-solve all planes together.
        #[cfg(test)]
        {
            self.swept_passes = 0;
            self.swept_exhausted = false;
        }
        let mut padded_plane = None;
        // Use the same iteration cap as resolve_walls.
        for _ in 0..8 {
            #[cfg(test)]
            {
                self.swept_passes += 1;
            }
            let solve = |slack: f64| {
                // A push away from one leaf can violate the other. Project the
                // requested endpoint onto their common feasible region. Each
                // violated constraint reduces the problem to an interval along
                // its tangent, clipped by all earlier half-planes.
                let mut push = glam::DVec3::ZERO;
                for (i, &(normal, depth)) in constraints.iter().enumerate() {
                    let depth = depth - if i < moving { slack } else { 0. };
                    if push.dot(normal) >= depth {
                        continue;
                    }
                    let base = normal * depth;
                    let tangent = glam::DVec3::Y.cross(normal);
                    let (mut lo, mut hi) = (f64::NEG_INFINITY, f64::INFINITY);
                    for (j, &(axis, bound)) in constraints[..i].iter().enumerate() {
                        let bound = bound - if j < moving { slack } else { 0. };
                        let slope = tangent.dot(axis);
                        let need = bound - base.dot(axis);
                        if slope > 1e-10 {
                            lo = lo.max(need / slope);
                        } else if slope < -1e-10 {
                            hi = hi.min(need / slope);
                        } else if need > 1e-10 {
                            return None;
                        }
                    }

                    if lo > hi {
                        return None;
                    }
                    push = base + tangent * 0_f64.clamp(lo, hi);
                    if push.length_squared() > f64::from(RADIUS).powi(2) {
                        return None;
                    }
                }
                Some(push)
            };
            let mut try_tight = false;
            let push = if let Some(push) = solve(0.) {
                push
            } else {
                // Try a tighter fixed tangent only when the moving
                // planes alone are already infeasible.
                // A fixed wedge retains its ordinary padding and escape.
                try_tight = constraints.len() == moving;
                // Find the smallest uniform deficit on the moving planes
                // to one storage spacing. Fixed obstacles stay hard.
                let (mut lo, mut hi) = (0., f64::from(RADIUS));
                let Some(mut best) = solve(hi) else {
                    return fallback(&constraints[..moving]);
                };
                while hi - lo > f64::from(spacing) {
                    let mid = (lo + hi) * 0.5;
                    if let Some(push) = solve(mid) {
                        hi = mid;
                        best = push;
                    } else {
                        lo = mid;
                    }
                }
                best
            };
            let candidate = (end.as_dvec3() + push).as_vec3();
            // Two clear endpoints can straddle a rounded jamb. Sample
            // at the narrow-walk chord spacing. A tangent at
            // fraction t needs 1/t as much correction at the free end.
            let delta = candidate.as_dvec3().with_y(0.) - start;
            let count = (delta.length() / f64::from(RADIUS * spacing).sqrt())
                .ceil()
                .clamp(1., 128.) as u32;
            if let Some(plane) = padded_plane.take() {
                if delta.length_squared() <= f64::from(RADIUS * 0.5).powi(2)
                    && world.clear_wall_slide(
                        self.position.with_y(end.y),
                        candidate,
                        RADIUS,
                        HALF_HEIGHT,
                    )
                {
                    return candidate;
                }
                constraints[moving] = plane;
                continue;
            }
            let violation = (1..=count)
                .filter_map(|i| {
                    let t = f64::from(i) / f64::from(count);
                    let at = (start + t * delta).as_vec3().with_y(end.y);
                    let hit = world.static_wall_hit(at, RADIUS + 1.8 * spacing, HALF_HEIGHT)?;
                    let normal = hit.normal.as_dvec3().normalize_or_zero();
                    let depth = (at.as_dvec3() + hit.push_out.as_dvec3() - start).dot(normal);
                    let offset = (end.as_dvec3() - start).dot(normal);
                    let padded = (depth + f64::from(spacing)) / t - offset;
                    // Remove the detection margin at the sample. Only
                    // endpoint rounding (half the cell diagonal) remains.
                    let tight = (depth - 1.8 * f64::from(spacing)) / t - offset
                        + f64::from(spacing) * std::f64::consts::FRAC_1_SQRT_2;
                    Some((normal, padded, tight))
                })
                .max_by(|&(n, a, x), &(m, b, y)| {
                    let (a, b) = if try_tight { (x, y) } else { (a, b) };
                    (a - push.dot(n)).total_cmp(&(b - push.dot(m)))
                });
            let Some((normal, padded, tight)) = violation else {
                // The joint correction can itself run along a shallow
                // wedge much farther than the original wall pass.
                if delta.length_squared() > f64::from(RADIUS * 0.5).powi(2) {
                    return fallback(&constraints[..moving]);
                }
                return candidate;
            };
            if try_tight {
                padded_plane = Some((normal, padded));
                constraints.push((normal, tight));
            } else {
                constraints.push((normal, padded));
            }
        }
        #[cfg(test)]
        {
            self.swept_exhausted = true;
        }
        fallback(&constraints[..moving])
    }

    fn advance(&mut self, world: &SimWorld, dt: f32, interval: [f32; 2]) {
        let start = self.position;
        if !self.grounded {
            // 0x10096bde..0x10096cb9 integrates and limits velocity first.
            self.set_anim(PedAnimState::Falling);
            self.fall_origin.get_or_insert(start.y);
            self.velocity.y = (self.velocity.y - world.ped_gravity() * dt).max(-40.);
        }
        let mut pos = start + self.velocity * dt;
        let travel = (pos - start).with_y(0.).length();
        // Include the far side of a spacing boundary in the rounding budget.
        let scale = start.x.abs().max(start.z.abs()) + travel;
        let spacing = scale.next_up() - scale;
        let chord = (RADIUS * spacing).sqrt();
        // A rounded corner can be in reach a radius before or after the
        // throat. Look along the stride for opposing walls with less than
        // one stride of free width. Leave ordinary wall sliding unchanged.
        let probe = RADIUS + travel;
        let narrow = |at| {
            let Some(first) = world.resolve_horizontal_collision(at, probe, HALF_HEIGHT) else {
                return false;
            };
            let Some(second) =
                world.resolve_horizontal_collision(at + first.push_out, probe, HALF_HEIGHT)
            else {
                return false;
            };
            first.normal.dot(second.normal) < -0.9 && second.push_out.length() > travel
        };
        if spacing >= 0.0001
            && travel > chord
            && world
                .resolve_horizontal_collision(start, probe, HALF_HEIGHT)
                .is_some()
            && (-4..=4).any(|i| {
                narrow(start + (pos - start).with_y(0.) * (RADIUS * (i as f32 * 0.25) / travel))
            })
        {
            pos = self.advance_narrow(world, dt, pos.y, travel, spacing, interval);
        } else {
            self.gate_tips.clear();
            pos = self.resolve_walls(world, pos);
        }
        if !world.wall_sweeps.is_empty() {
            pos = self.separate_swept_edges(world, pos, interval, spacing);
        }
        if !(32.0..=4064.0).contains(&pos.x) || !(32.0..=4064.0).contains(&pos.z) {
            pos.x = start.x.clamp(32.0, 4064.0);
            pos.z = start.z.clamp(32.0, 4064.0);
            self.velocity = Vec3::Y * self.velocity.y;
        }

        let supported = self.grounded;
        let max_rise = if supported { STEP_HEIGHT } else { 0.02 };
        // Probe the body volume for a raised support before accepting it.
        // The car solver can exempt ramp skirts up to 1.5 m high.
        let mut ground = world.sample_ground_below(pos, start.y.max(pos.y) + 1.5);
        let rise = ground.height - start.y;
        let step_up = rise > max_rise && ground.height > pos.y;
        let steep = rise > 0.001 && ground.normal.y < MIN_UP && ground.height > pos.y;
        if step_up || steep {
            pos.x = start.x;
            pos.z = start.z;
            self.velocity = Vec3::Y * self.velocity.y;
            ground = world.sample_ground_below(start, start.y + max_rise);
        }

        let head = Vec3::Y * (2.0 * HALF_HEIGHT);
        if pos.y > start.y
            && let Some(hit) = world.ceiling_hit(start + head, pos + head)
        {
            pos.y += hit.push_out.y;
            self.velocity.y = 0.0;
        }
        let snap = if supported { DROP_HEIGHT } else { 0.0 };
        if self.velocity.y <= 0.0 && pos.y <= ground.height + snap {
            if let Some(origin) = self.fall_origin.take()
                && !supported
            {
                // The running speed of a jump would make landing on a gentle slope fatal.
                let landing = if self.jumped {
                    Vec3::Y * self.velocity.y
                } else {
                    self.velocity
                };
                // 0x100989cc stores the support height before requesting state 10.
                let safe = self.cheat_invincible || self.protected;
                if !safe && fatal_landing(origin - ground.height, landing) {
                    self.health = 0.;
                    self.velocity = Vec3::ZERO;
                    self.set_anim(PedAnimState::Collapse);
                } else {
                    self.thrown_by = None;
                    self.sprang = self.jumped;
                    // 0x1009934b: the feet stand still until the clip is over.
                    if !self.jumped {
                        self.velocity = Vec3::ZERO;
                    }
                    self.set_anim(PedAnimState::Landing);
                }
                self.roll_timer = 0.;
            }
            pos.y = ground.height;
            self.velocity.y = 0.0;
            self.grounded = true;
            self.jumped = false;
        } else {
            if supported {
                self.set_anim(PedAnimState::Falling);
                self.fall_origin = Some(start.y);
                // 0x10095236..0x1009550e: the falling clip does not carry a runner forward.
                if !self.jumped && self.velocity.y <= 0. && self.thrown_by.is_none() {
                    self.velocity = Vec3::Y * self.velocity.y;
                }
            }
            self.grounded = false;
        }
        self.position = pos;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FIXED_DT;
    use crate::world::SolidBoxCollider;
    use glam::Quat;
    use i82_formats::mrm::{MrmBounds, MrmTerrain};
    use i82_vfs::MemoryOverlayProvider;

    fn flat_world() -> SimWorld {
        let terrain = MrmTerrain {
            version: 1,
            bounds: MrmBounds {
                x0: 0,
                z0: 0,
                x1: 4096,
                z1: 4096,
            },
            textures: vec![],
            tiles: vec![],
            normal_count: 0,
            normal_table: vec![],
            splines: vec![],
            spline_flags: vec![],
        };
        SimWorld::from_arena(
            "flat",
            &Default::default(),
            terrain,
            &MemoryOverlayProvider::new(),
        )
    }

    #[test]
    fn wave347_walkers_shoot_along_the_arm_and_lean_to_one_side() {
        for (off, turn, fires) in [
            (75_f32, -26.459_f32, false),
            (-75., 3.541, true),
            (15., 15., true),
        ] {
            let mut ped = PedestrianState::default();
            ped.yaw = 0.;
            let (sin, cos) = off.to_radians().sin_cos();
            let target = ped.position + Vec3::new(sin, 0., cos) * 40.;
            let (heading, arm) = ped.attack_heading(target);
            assert!((heading.to_degrees() - turn).abs() < 0.01, "{off}");
            let shot = ped.attack_on_foot(target);
            assert_eq!(shot.is_some(), fires, "{off}");
            if let Some(dir) = shot {
                assert!(dir.angle_between(Vec3::new(arm.sin(), 0., arm.cos())) < 1e-3);
            }
        }
    }

    /// 0x100272f0: a gunman keeps facing his target and steps back from it.
    #[test]
    fn wave354_gunmen_back_away_from_a_target_ahead() {
        let world = flat_world();
        let at = Vec3::new(2048., 0., 2048.);
        let mut ped = PedestrianState {
            position: at,
            yaw: 0.,
            ..standing()
        };
        let target = at + Vec3::Z * 10.;
        for _ in 0..80 {
            ped.run_to_attack(target, &world, FIXED_DT);
        }
        let away = target.distance(ped.position);
        assert!((10.5..11.5).contains(&away), "{away}");
        assert!(ped.yaw.abs() < 0.01 && ped.attack_on_foot(target).is_some());
        (ped.handgun_cooldown, ped.health) = (0., 0.);
        assert!(ped.attack_on_foot(target).is_none());
    }

    #[test]
    fn wave288_running_off_an_edge_drops_straight_down() {
        for (height, alive) in [(4.6, true), (5.6, false)] {
            let mut world = flat_world();
            let at = Vec3::new(2048., height, 2048.);
            world.box_colliders.push(SolidBoxCollider {
                center: at - Vec3::Y * (height * 0.5),
                half_extents: Vec3::new(3., height * 0.5, 3.),
                rotation: Quat::IDENTITY,
                inv_rotation: Quat::IDENTITY,
                bounding_radius_xz: 4.3,
            });
            let mut ped = PedestrianState {
                position: at,
                ..standing()
            };
            let run = PedestrianInput {
                move_forward: 1.,
                ..Default::default()
            };
            for _ in 0..240 {
                ped.step(run, &world, FIXED_DT);
                if ped.grounded && ped.position.y < 0.1 {
                    break;
                }
            }
            let beyond = ped.position.z - at.z - 3.;
            assert!(ped.grounded && (0. ..1.).contains(&beyond), "{beyond}");
            assert_eq!(ped.health > 0., alive, "{height}");
        }
    }

    #[test]
    fn wave101_swept_fallbacks() {
        wedge_cases(false);
    }

    #[test]
    fn wave103_fixed_chord_certificate() {
        use crate::{mission::wave66::triangle, world::make_mesh_collider};
        let mut world = flat_world();
        let center = Vec3::new(2048., 12., 2048.);
        let along = Vec3::new(0.8, 0., 0.6);
        let normal = Vec3::Y.cross(along);
        let tip = center + normal * 0.545;
        let ends = [center - along * 0.12, center + along * 0.12];
        world.mesh_colliders.push(
            make_mesh_collider(
                None,
                "tip".into(),
                false,
                vec![],
                vec![triangle(tip, tip + Vec3::Y * 4., tip + normal)],
            )
            .unwrap(),
        );
        let clear = |world: &SimWorld, a, b| world.clear_wall_slide(a, b, RADIUS, HALF_HEIGHT);
        // Both ends clear the tip. The middle of this chord clips it.
        for p in ends {
            assert!(clear(&world, p, p));
        }
        assert!(!clear(&world, ends[0], ends[1]));
        let [a, b] = ends.map(|p| p - normal * 0.01);
        assert!(clear(&world, a, b));
        world.box_colliders.push(SolidBoxCollider {
            center: center + Vec3::Y,
            half_extents: Vec3::new(0.1, 1., 0.1),
            rotation: Quat::IDENTITY,
            inv_rotation: Quat::IDENTITY,
            bounding_radius_xz: 0.15,
        });
        assert!(!clear(&world, a, b));
    }

    #[test]
    fn wave104_oblique_box_crush() {
        use crate::{
            mission::wave66::{panel, wall},
            world::make_mesh_collider,
        };
        let start = Vec3::new(2048., 12., 2048.);
        let spacing = start.x.next_up() - start.x;
        for half_gap in [0.56, 0.49] {
            for sign in [-1., 1.] {
                for boxed in [false, true] {
                    let mut world = flat_world();
                    let normal = Vec3::new(sign * 0.6, 0., 0.8);
                    let span = Vec3::Y.cross(normal);
                    let face = start + normal * 0.57;
                    let a = face - span;
                    let b = a + 2. * span;
                    let mesh = |a, span| {
                        make_mesh_collider(
                            None,
                            "wall".into(),
                            false,
                            vec![],
                            panel(a, span).into(),
                        )
                        .unwrap()
                    };
                    world.mesh_colliders.push(mesh(a, 2. * span));
                    let back = wall(start - Vec3::Z * 0.69, 0.35, 0.05);
                    if boxed {
                        world.box_colliders.push(back.clone());
                    }
                    let leaves = [-1., 1.].map(|side| {
                        let old = start + Vec3::X * (side * 0.60);
                        let new = start + Vec3::X * (sign * 0.12 + side * half_gap);
                        let i = world.mesh_colliders.len();
                        world.mesh_colliders.push(mesh(new - Vec3::Z, 2. * Vec3::Z));
                        world.set_wall_sweep(i, &[(0, old - Vec3::Z), (2, old + Vec3::Z)], 0.);
                        (old, new)
                    });
                    let mut ped = PedestrianState {
                        position: start,
                        ..Default::default()
                    };
                    let end = ped.separate_swept_edges(&world, start, [0., 1.], spacing);
                    // All three segments translate without rotating. Independent
                    // signed distances on fixed axes are affine over the chord.
                    let axis = (b.as_dvec3() - a.as_dvec3())
                        .cross(glam::DVec3::Y)
                        .normalize();
                    let mut fixed = f64::INFINITY;
                    let mut moving = f64::INFINITY;
                    for (i, p) in [start, end].into_iter().enumerate() {
                        fixed = fixed.min((a.as_dvec3() - p.as_dvec3()).dot(axis));
                        if boxed {
                            fixed = fixed.min(
                                f64::from(p.z)
                                    - f64::from(back.center.z)
                                    - f64::from(back.half_extents.z),
                            );
                        }
                        for (j, (old, new)) in leaves.into_iter().enumerate() {
                            moving = moving
                                .min((f64::from([old, new][i].x) - f64::from(p.x)) * [-1., 1.][j]);
                        }
                    }
                    println!(
                        "box crush {half_gap} {sign} {boxed} {fixed} {moving} {}",
                        ped.swept_passes
                    );
                    // At 980 mm the leaves cannot fit a 1100 mm diameter.
                    // Bound the unavoidable deficit by half the gap plus rounding.
                    let required = if half_gap >= RADIUS {
                        RADIUS
                    } else {
                        half_gap - 2. * spacing
                    };
                    assert!(fixed >= f64::from(RADIUS) && moving >= f64::from(required));
                    assert!(end.distance(start) <= 0.5 * RADIUS && !ped.swept_exhausted);
                    assert!((2..=8).contains(&ped.swept_passes));
                    assert_eq!(
                        world.clear_wall_slide(start, end, RADIUS, HALF_HEIGHT),
                        !boxed
                    );
                    assert_eq!(ped.swept_passes > 2, boxed && half_gap < RADIUS);
                }
            }
        }
    }

    #[test]
    fn wave102_moving_wedge() {
        wedge_cases(true);
    }

    fn wedge_cases(crossing: bool) {
        use crate::{mission::wave66::triangle, world::make_mesh_collider};
        let base = Vec3::new(258., 12., 258.);
        let spacing = base.x.next_up() - base.x;
        // A shallow wedge amplifies successive fixed-tangent corrections.
        // Use the stored wall vertices and the real eight-pass limit.
        let run = |gap: f32, slope: f32, margin: f32, travel: f32| {
            let mut world = flat_world();
            let fixed = base - Vec3::Z * gap;
            let normal = Vec3::new(slope, 0., -1.).normalize();
            let along = Vec3::new(1., 0., slope).normalize();
            let leaf = base - normal * (RADIUS + spacing * margin);
            for (p, d) in [(fixed, Vec3::X), (leaf, along)] {
                let (a, b, t) = (p - d, p + d, Vec3::Y * 4.);
                world.mesh_colliders.push(
                    make_mesh_collider(
                        None,
                        "wall".into(),
                        false,
                        vec![],
                        vec![triangle(a, a + t, b + t), triangle(a, b + t, b)],
                    )
                    .unwrap(),
                );
            }
            let old = base - normal * 0.60;
            world.set_wall_sweep(1, &[(0, old - along), (2, old + along)], 0.);
            let mut p = PedestrianState {
                position: base,
                ..Default::default()
            };
            assert_eq!(
                world.static_wall_hit(base, RADIUS, HALF_HEIGHT).is_some(),
                gap < RADIUS
            );
            let end = p.separate_swept_edges(&world, base + Vec3::Z * travel, [0., 1.], spacing);
            if crossing {
                let [a, b] = [leaf - along, leaf + along].map(|v| v.as_dvec3());
                let edge = b - a;
                let inward = glam::DVec3::Y.cross(edge).normalize();
                // For a translating segment both ends move linearly.
                // Signed separation on one fixed axis is minimal at a
                // chord endpoint. Use the actual rounded endpoints.
                let gap = |p: Vec3, v: Vec3| (p.as_dvec3() - v.as_dvec3()).dot(inward);
                let before = gap(base, leaf - along);
                let after = gap(end, leaf - along);
                println!("crossing {slope} {margin} {before} {after}");
                assert!(before < 0.55 && after >= 0.55);
                for v in [old - along, old + along] {
                    assert!(gap(base, v) >= 0.55);
                }
                assert!(end.z - fixed.z >= RADIUS && end.distance(base) <= RADIUS * 0.5);
            }
            println!(
                "wedge {gap} {slope} {margin} {travel} {} {:?} {}",
                p.swept_passes,
                end - base,
                end.z - fixed.z
            );
            (p.swept_passes, end, p.swept_exhausted)
        };
        if crossing {
            for slope in [0.0055, -0.0055, 0.00775, -0.00775] {
                for margin in [-5., -10., -20., -40.] {
                    run(RADIUS + spacing, slope, margin, 0.);
                }
            }
            return;
        }
        let exhausted = run(RADIUS + spacing, 31. * 0.00025, 2., 0.);
        let oversized = run(RADIUS + spacing, 11. * 0.0005, 3., 0.);
        let deeper = run(0.5, 0., 5000., -0.1);
        let escape = run(0.5, 0., 5000., 0.1);
        assert_eq!(exhausted, (8, base, true));
        assert_eq!(oversized, (8, base, false));
        assert_eq!(deeper.1, base);
        assert_eq!(escape.1, base + Vec3::Z * 0.1);
    }

    fn standing() -> PedestrianState {
        PedestrianState {
            position: Vec3::new(100.0, 0.0, 100.0),
            ..Default::default()
        }
    }

    #[test]
    fn gait_speeds_are_bounded_and_turns_and_rolls_are_camera_relative() {
        let world = flat_world();
        let mut ped = standing();
        for (walk, sprint, speed) in [(true, false, 1.7), (false, false, 5.4), (false, true, 6.84)]
        {
            let input = PedestrianInput {
                move_forward: 1.0,
                strafe: 1.0,
                walk,
                sprint,
                ..Default::default()
            };
            for _ in 0..20 {
                ped.step(input, &world, FIXED_DT);
            }
            assert!(ped.velocity.x < 0.0 && ped.velocity.z > 0.0);
            assert!((ped.velocity.length() - speed).abs() < 1e-4);
        }
        ped.step(
            PedestrianInput {
                roll_left: true,
                jump: true,
                ..Default::default()
            },
            &world,
            FIXED_DT,
        );
        assert!(ped.grounded && ped.velocity.x > 0.0);
        for _ in 0..(ROLL_DURATION / FIXED_DT).ceil() as usize {
            ped.step(Default::default(), &world, FIXED_DT);
        }
        assert_eq!(ped.velocity, Vec3::ZERO);
        ped.step(
            PedestrianInput {
                turn_yaw: 2.4,
                roll_right: true,
                ..Default::default()
            },
            &world,
            FIXED_DT,
        );
        assert!(ped.velocity.x < 0.0 && ped.velocity.z > 0.0);
    }

    #[test]
    fn wave110_fatal_drop_and_terminal_speed() {
        assert!(!fatal_landing(6., Vec3::new(6., -8., 0.)));
        assert!(fatal_landing(6_f32.next_up(), Vec3::ZERO));
        assert!(fatal_landing(1., Vec3::new(6.01, -8., 0.)));
        let mut ped = standing();
        ped.position.y = 100.;
        ped.velocity.y = -40.;
        ped.grounded = false;
        ped.step(PedestrianInput::default(), &flat_world(), FIXED_DT);
        assert_eq!((ped.position.y, ped.velocity.y), (99.5, -40.));
    }

    #[test]
    fn jump_apex_landing_and_handgun_clock_match_the_simulation() {
        let world = flat_world();
        let mut ped = standing();
        ped.handgun_cooldown = HANDGUN_INTERVAL;
        let mut apex = 0.0_f32;
        for frame in 0..110 {
            ped.step(
                PedestrianInput {
                    jump: frame == 0,
                    ..Default::default()
                },
                &world,
                FIXED_DT,
            );
            apex = apex.max(ped.position.y);
            assert_eq!(ped.handgun_cooldown > 0.0, frame < 36);
        }
        // Velocity-first integration loses half a step of launch distance.
        assert!((apex - 1.961).abs() < 0.001);
        assert_eq!(ped.health, ped.max_health);
        assert!(ped.grounded && ped.position.y == 0.0 && ped.velocity.y == 0.0);
    }

    #[test]
    fn walking_into_a_parked_car_bounces_off_like_retail() {
        let world = flat_world();
        let mut car = VehicleState::spawn(
            2,
            2,
            "Parked",
            false,
            false,
            crate::vehicle::VehiclePhysicsSpec::fallback_muscle(),
            Vec3::new(100., 1., 100.),
            Quat::IDENTITY,
        );
        let edge = car.spec.bbox_max.x;
        for destroyed in [false, true] {
            car.destroyed = destroyed;
            for sprint in [false, true] {
                let mut ped = PedestrianState {
                    position: Vec3::new(105., 0., 100.),
                    yaw: -std::f32::consts::FRAC_PI_2,
                    ..standing()
                };
                let input = PedestrianInput {
                    move_forward: 1.,
                    sprint,
                    ..Default::default()
                };
                let (mut nearest, mut bounce) = (f32::MAX, 0_f32);
                for _ in 0..400 {
                    ped.step(input, &world, FIXED_DT);
                    ped.vehicle_touch(&car);
                    nearest = nearest.min(ped.position.x - 100.);
                    bounce = bounce.max(ped.velocity.x);
                }
                assert!(nearest > edge + 0.75, "reached {nearest}, side at {edge}");
                assert!((bounce - 2.).abs() < 1e-3, "bounced at {bounce}");
                assert!(ped.position.x < 103., "kept away at {}", ped.position);
                // Turning away restores the normal response at once.
                ped.yaw = std::f32::consts::FRAC_PI_2;
                for _ in 0..20 {
                    ped.step(input, &world, FIXED_DT);
                    ped.vehicle_touch(&car);
                }
                assert!(ped.velocity.x > 4.);
            }
        }
        // A door exit starts inside the contact radius and must stay put.
        let mut ped = PedestrianState {
            position: Vec3::new(100. + edge + 0.3, 0., 100.),
            ..standing()
        };
        ped.step(PedestrianInput::default(), &world, FIXED_DT);
        ped.vehicle_touch(&car);
        assert_eq!(ped.velocity, Vec3::ZERO);
    }

    #[test]
    fn wave76_reverse_inside_closing_leaf_without_search_grant() {
        let mut world = flat_world();
        let center = standing().position;
        let thickness = 0.01;
        world.box_colliders.push(SolidBoxCollider {
            center: center + Vec3::Y,
            half_extents: Vec3::new(4., 1., thickness),
            rotation: Quat::IDENTITY,
            inv_rotation: Quat::IDENTITY,
            bounding_radius_xz: 4.1,
        });
        world.gate_revision += 1;
        for sign in [-1., 1.] {
            let side = Vec3::Z * sign;
            let mut ped = standing();
            // Even after reversing, momentum alone would carry the walker
            // through the center plane on this stride.
            ped.position += side * 0.02;
            ped.velocity = -side * ped.run_speed;
            ped.detour_goal = center - side * 6.;
            ped.detour.push(center - side * 0.7);
            let goal = center + side * 6.;
            let mut grant = false;
            for _ in 0..120 {
                ped.walk_with_budget(goal, &world, FIXED_DT, &mut grant);
                assert!((ped.position - center).dot(side) >= RADIUS + thickness - 1e-5);
                assert!(ped.detour.is_empty() && ped.velocity.dot(side) >= 0.);
            }
            assert!(ped.position.distance(goal) < 1.6);
            assert_eq!((ped.searches, ped.expanded), (0, 0));
        }
    }

    #[test]
    fn blocked_door_uses_other_side_and_walls_cancel_inward_velocity() {
        let mut world = flat_world();
        let center = standing().position;
        let wall = SolidBoxCollider {
            center: center + Vec3::new(2.0, 1.0, 0.0),
            half_extents: Vec3::new(0.1, 1.0, 4.0),
            rotation: Quat::IDENTITY,
            inv_rotation: Quat::IDENTITY,
            bounding_radius_xz: 4.1,
        };
        world.box_colliders.push(wall.clone());
        let door = center + Vec3::X * 2.0;
        let mut ped = PedestrianState::try_exit_vehicle(center, door, 0.0, &world).unwrap();
        assert_eq!(ped.position, center - Vec3::X * 2.0);
        for _ in 0..200 {
            ped.step(
                PedestrianInput {
                    strafe: -1.0,
                    ..Default::default()
                },
                &world,
                FIXED_DT,
            );
        }
        assert!((ped.position.x - (door.x - 0.1 - RADIUS)).abs() < 0.001);
        assert_eq!(ped.velocity.x, 0.0);
        world.box_colliders.push(SolidBoxCollider {
            center: wall.center - Vec3::X * 4.0,
            ..wall
        });
        assert!(PedestrianState::try_exit_vehicle(center, door, 0.0, &world).is_none());
    }

    #[test]
    fn wave107_underwater_fall_and_jump_use_the_bed() {
        let mut world = flat_world();
        world.water_level = 3.0;
        let mut ped = standing();
        ped.position.y = 3.0;
        ped.grounded = false;
        for _ in 0..160 {
            ped.step(Default::default(), &world, FIXED_DT);
        }
        assert!(!ped.swimming && ped.grounded);
        let surface = ped.position.y;
        assert_eq!(surface, world.sample_ground(ped.position).height);
        ped.step(
            PedestrianInput {
                jump: true,
                ..Default::default()
            },
            &world,
            FIXED_DT,
        );
        assert!(ped.position.y > surface && !ped.swimming && !ped.grounded);
    }

    #[test]
    fn wave340_nobody_walks_or_rolls_until_the_landing_is_over() {
        let world = flat_world();
        let forward = PedestrianInput {
            move_forward: 1.,
            roll_left: true,
            ..Default::default()
        };
        let moved_after = |jumped: bool| {
            let mut ped = standing();
            let ground = ped.position;
            ped.position.y += 1.5;
            (ped.grounded, ped.jumped) = (false, jumped);
            ped.velocity = Vec3::Z * 3.;
            ped.fall_origin = Some(ped.position.y);
            while !ped.grounded {
                ped.step(Default::default(), &world, FIXED_DT);
            }
            let landed = ped.position;
            for _ in 0..50 {
                ped.step(forward, &world, FIXED_DT);
            }
            assert!(ped.position.y - ground.y < 0.1 && ped.health > 0.);
            ped.position.distance(landed)
        };
        assert_eq!(moved_after(false), 0.);
        assert!(moved_after(true) > 0.5);
    }

    #[test]
    fn wave279_a_driver_rolls_away_from_the_car_and_the_legs_follow() {
        let world = flat_world();
        let center = standing().position;
        for side in [-1., 1.] {
            let door = center + Vec3::X * 2. * side;
            let mut ped = PedestrianState::try_exit_vehicle(center, door, 0., &world).unwrap();
            assert_eq!(ped.velocity, Vec3::ZERO);
            ped.step(Default::default(), &world, FIXED_DT);
            // The walker's left is the car's +X.
            assert_eq!(ped.wire_anim(), if side > 0. { 3 } else { 4 });
            // 1.033 s of the roll are left.
            for _ in 0..72 {
                ped.step(Default::default(), &world, FIXED_DT);
            }
            assert_ne!(ped.wire_anim(), 0);
            for _ in 0..12 {
                ped.step(Default::default(), &world, FIXED_DT);
            }
            let rolled = (ped.position.x - door.x) * side;
            assert!((2.4..3.3).contains(&rolled), "{rolled}");
            assert_eq!(ped.wire_anim(), 0);
        }

        let mut ped = standing();
        let mut shown = |forward: f32, turn: f32, ticks: u32| {
            for _ in 0..ticks {
                ped.step(
                    PedestrianInput {
                        move_forward: forward,
                        turn_yaw: turn,
                        ..Default::default()
                    },
                    &world,
                    FIXED_DT,
                );
            }
            ped.shown().0
        };
        assert_eq!(shown(1., 0., 40), PedAnimState::Locomotion);
        assert_eq!(shown(0., 0., 1), PedAnimState::Stop);
        assert_eq!(shown(0., 0., 30), PedAnimState::Locomotion);
        assert_eq!(shown(0., 0.7, 5), PedAnimState::Locomotion);
        assert_eq!(shown(0., 2., 5), PedAnimState::Turn);
        // The mouse reports nothing on some ticks.
        assert_eq!(shown(0., 0., 5), PedAnimState::Turn);
        assert_eq!(shown(1., 2., 1), PedAnimState::Locomotion);
        ped.work_switch(true);
        assert_eq!(ped.shown(), (PedAnimState::SwitchOver, 0.));
        let at = ped.position;
        for _ in 0..130 {
            ped.step(
                PedestrianInput {
                    move_forward: 1.,
                    ..Default::default()
                },
                &world,
                FIXED_DT,
            );
        }
        assert!(ped.position.distance(at) < 0.1);
    }
}
