use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::vehicle::GRAVITY;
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PedestrianState {
    pub position: Vec3,
    pub velocity: Vec3,
    pub yaw: f32,
    pub grounded: bool,
    pub swimming: bool,
    pub health: f32,
    pub max_health: f32,
    pub walk_speed: f32,
    pub jog_speed: f32,
    pub run_speed: f32,
    pub jump_height: f32,
    pub handgun_cooldown: f32,
    pub roll_timer: f32,
    pub roll_dir: f32,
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
            walk_speed: 1.7,
            jog_speed: 4.62,
            run_speed: 6.84,
            jump_height: 2.0,
            handgun_cooldown: 0.0,
            roll_timer: 0.0,
            roll_dir: 0.0,
        }
    }
}

const RADIUS: f32 = 0.55;
const HALF_HEIGHT: f32 = 0.85;
const STEP_HEIGHT: f32 = 0.35;
const MIN_UP: f32 = std::f32::consts::FRAC_1_SQRT_2;
pub const ROLL_DURATION: f32 = 0.36;
pub const HANDGUN_INTERVAL: f32 = 0.35;

fn swim_height(world: &SimWorld, floor: f32) -> Option<f32> {
    let level = world.water_level - 1.10;
    (world.water_level > 0.01 && floor < level).then_some(level)
}

impl PedestrianState {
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

    /// Prefer the authored H_PED point, then try the opposite door and
    /// nearby positions on either side. Keep the driver seated if boxed in.
    pub fn try_exit_vehicle(center: Vec3, door: Vec3, yaw: f32, world: &SimWorld) -> Option<Self> {
        let left = Vec3::new(yaw.cos(), 0.0, -yaw.sin());
        let forward = Vec3::new(yaw.sin(), 0.0, yaw.cos());
        let across = (door - center).dot(left);
        let opposite = door - left * (2.0 * across);
        for offset in [0.0, -1.1, 1.1] {
            for mut pos in [door, opposite] {
                pos += forward * offset;
                if !(32.0..=4064.0).contains(&pos.x) || !(32.0..=4064.0).contains(&pos.z) {
                    continue;
                }
                let ground = world.sample_ground_below(pos, center.y + STEP_HEIGHT);
                let swim = swim_height(world, ground.height);
                pos.y = swim.unwrap_or(ground.height);
                if pos.y > center.y + 1.5 || (swim.is_none() && ground.normal.y < MIN_UP) {
                    continue;
                }
                // Check the path as well as the destination. An otherwise
                // clear door point can be just beyond a thin wall.
                let origin = center.with_y(pos.y);
                let samples = (origin.distance(pos) / RADIUS).ceil().clamp(1.0, 64.0) as u32;
                let blocked = (1..=samples).any(|i| {
                    let point = origin.lerp(pos, i as f32 / samples as f32);
                    world
                        .resolve_horizontal_collision(point, RADIUS, HALF_HEIGHT)
                        .is_some()
                });
                let head = pos + Vec3::Y * (2.0 * HALF_HEIGHT);
                if blocked || world.ceiling_hit(pos + Vec3::Y * 0.02, head).is_some() {
                    continue;
                }
                return Some(Self {
                    position: pos,
                    yaw,
                    swimming: swim.is_some(),
                    grounded: swim.is_none(),
                    ..Self::default()
                });
            }
        }
        None
    }

    pub fn step(&mut self, input: PedestrianInput, world: &SimWorld, dt: f32) {
        if dt <= 0.0 || !dt.is_finite() {
            return;
        }
        self.handgun_cooldown = (self.handgun_cooldown - dt).max(0.0);
        if self.handgun_cooldown < 1e-6 {
            self.handgun_cooldown = 0.0;
        }
        let was_rolling = self.roll_timer > 0.0;
        self.roll_timer = (self.roll_timer - dt).max(0.0);
        self.yaw += input.turn_yaw * dt;

        let fwd = Vec3::new(self.yaw.sin(), 0.0, self.yaw.cos());
        // With +Z forward and +Y up, screen right is -X at yaw zero.
        let right = fwd.cross(Vec3::Y);
        if self.grounded && !was_rolling && input.roll_left != input.roll_right {
            self.roll_timer = ROLL_DURATION;
            self.roll_dir = if input.roll_left { -1.0 } else { 1.0 };
        }

        if self.roll_timer > 0.0 {
            self.velocity = (right * (self.roll_dir * 8.6)).with_y(self.velocity.y);
        } else {
            let direction = (fwd * input.move_forward + right * input.strafe).clamp_length_max(1.0);
            let speed = if input.walk || input.move_forward < 0.0 {
                self.walk_speed
            } else if input.sprint {
                self.run_speed
            } else {
                self.jog_speed
            };
            let target = direction * speed * if self.swimming { 0.58 } else { 1.0 };
            // A short ground response (~0.09 s to jog) and weaker air control
            // preserve momentum from jumps and blast impulses.
            let acceleration = if self.swimming {
                14.0
            } else if self.grounded {
                52.0
            } else {
                7.0
            };
            let horizontal = if was_rolling {
                Vec3::ZERO
            } else {
                self.velocity.with_y(0.0)
            };
            self.velocity = (horizontal
                + (target - horizontal).clamp_length_max(acceleration * dt))
            .with_y(self.velocity.y);
            if (self.grounded || self.swimming) && input.jump {
                self.velocity.y = (2.0 * GRAVITY * self.jump_height).sqrt();
                self.grounded = false;
                self.swimming = false;
            }
        }

        // Bound each horizontal sweep so a roll or explosion cannot skip a thin wall.
        let steps = (self.velocity.with_y(0.0).length() * dt / (RADIUS * 0.5))
            .ceil()
            .clamp(1.0, 64.0) as u32;
        for _ in 0..steps {
            self.advance(world, dt / steps as f32);
        }
    }

    fn advance(&mut self, world: &SimWorld, dt: f32) {
        let start = self.position;
        let mut pos = start + self.velocity * dt;
        if !self.grounded && !self.swimming {
            pos.y -= 0.5 * GRAVITY * dt * dt;
            self.velocity.y -= GRAVITY * dt;
        }
        for _ in 0..4 {
            for axis in [0, 2] {
                let bounded = pos[axis].clamp(32.0, 4064.0);
                if bounded != pos[axis] {
                    self.velocity[axis] = 0.0;
                    pos[axis] = bounded;
                }
            }
            let Some(hit) = world.resolve_horizontal_collision(pos, RADIUS, HALF_HEIGHT) else {
                break;
            };
            pos += hit.push_out;
            let inward = self.velocity.dot(hit.normal).min(0.0);
            self.velocity -= hit.normal * inward;
        }
        if !(32.0..=4064.0).contains(&pos.x) || !(32.0..=4064.0).contains(&pos.z) {
            pos.x = start.x.clamp(32.0, 4064.0);
            pos.z = start.z.clamp(32.0, 4064.0);
            self.velocity = Vec3::Y * self.velocity.y;
        }

        let supported = self.grounded || self.swimming;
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
        let snap = if supported { 0.12 } else { 0.0 };
        if let Some(level) = swim_height(world, ground.height)
            && self.velocity.y <= 0.0
            && pos.y <= level + snap
        {
            pos.y = level;
            self.velocity.y = 0.0;
            self.swimming = true;
            self.grounded = false;
            self.roll_timer = 0.0;
        } else if self.velocity.y <= 0.0 && pos.y <= ground.height + snap {
            pos.y = ground.height;
            self.velocity.y = 0.0;
            self.grounded = true;
            self.swimming = false;
        } else {
            self.grounded = false;
            self.swimming = false;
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
        for (walk, sprint, speed) in [
            (true, false, 1.7),
            (false, false, 4.62),
            (false, true, 6.84),
        ] {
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
        for _ in 0..32 {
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
    fn jump_apex_landing_and_handgun_clock_match_the_simulation() {
        let world = flat_world();
        let mut ped = standing();
        ped.handgun_cooldown = HANDGUN_INTERVAL;
        let mut apex = 0.0_f32;
        for frame in 0..80 {
            ped.step(
                PedestrianInput {
                    jump: frame == 0,
                    ..Default::default()
                },
                &world,
                FIXED_DT,
            );
            apex = apex.max(ped.position.y);
            assert_eq!(ped.handgun_cooldown > 0.0, frame < 27);
        }
        assert!((apex - ped.jump_height).abs() < 0.001);
        assert!(ped.grounded && ped.position.y == 0.0 && ped.velocity.y == 0.0);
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
        for _ in 0..100 {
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
    fn water_catches_a_fall_but_does_not_recapture_an_upward_jump() {
        let mut world = flat_world();
        world.water_level = 3.0;
        let mut ped = standing();
        ped.position.y = 3.0;
        ped.grounded = false;
        for _ in 0..60 {
            ped.step(Default::default(), &world, FIXED_DT);
        }
        assert!(ped.swimming && !ped.grounded);
        let surface = ped.position.y;
        assert!((surface - 1.9).abs() < 1e-5);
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
}
