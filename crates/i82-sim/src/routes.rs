//! Ways to fixed places (trout bases, race gates) on arenas that ship without an `.aim` mesh.
//! The original's 16 m road search knows no walls, tunnels or floors above each other, and its
//! arena scripts never send a bot home with a trout, so this part is ours.
//!
//! Each goal has a map of ways that grows outward from it, a little every tick, until it has
//! reached everybody who asks.

use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap},
};

use glam::{Vec2, Vec3, Vec3Swizzles};

use crate::SimWorld;

const CELL: f32 = 8.;
/// Steepest way up and down (height over length) that a car is sent along.
const CLIMB: f32 = 0.5;
const DROP: f32 = 0.8;
/// Slope that a car climbs from standstill for each unit of grip, and how much longer steeper
/// ground counts. Snow has a grip of 1, sand about 1.8.
const EASY: f32 = 0.17;
const STRUGGLE: f32 = 40.;
/// A bank tilted more than this (the ground normal's height) counts as steep whichever way the
/// car crosses it.
const BANK: f32 = 0.86;
/// Floors at one place that are closer than this count as one.
const STOREY: f32 = 2.5;
/// Spots looked at per tick, all goals together.
const PER_TICK: u32 = 40;

#[derive(Debug, Clone)]
struct Field {
    goal: Vec3,
    spots: Vec<Spot>,
    /// The spots above each other in one cell.
    cells: HashMap<(i32, i32), Vec<u32>>,
    open: BinaryHeap<Reverse<(u32, u32)>>,
}

#[derive(Debug, Clone, Copy)]
struct Spot {
    at: Vec3,
    cost: f32,
    /// The next spot on the way to the goal; the goal's own spot leads to itself.
    next: u32,
    settled: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Routes {
    fields: Vec<Field>,
    left: u32,
}

fn cell_of(at: Vec3) -> (i32, i32) {
    ((at.x / CELL).round() as i32, (at.z / CELL).round() as i32)
}

/// The steepest climb from `a` to `b` if a car fits through: no wall in the way, no step.
/// Ground that falls away beside the car counts as a climb of its own.
fn climb(world: &SimWorld, a: Vec3, b: Vec3) -> Option<f32> {
    let length = (b - a).xz().length();
    let slope = |from: Vec3, to: Vec3, length: f32| {
        let rise = to.y - from.y;
        rise <= CLIMB * length && -rise <= DROP * length
    };
    let middle = (a + b) * 0.5;
    let floor = world.sample_ground_below(middle, a.y.max(b.y) + 1.).height;
    let middle = middle.with_y(floor);
    if !slope(a, b, length) || !slope(a, middle, length * 0.5) || !slope(middle, b, length * 0.5) {
        return None;
    }
    let side = Vec2::new(a.z - b.z, b.x - a.x) / length;
    let free = [-1.2, 1.2].into_iter().all(|off| {
        let shift = Vec3::new(side.x * off, 0.9, side.y * off);
        !world.near_ray_blocked(a + shift, middle + shift)
            && !world.near_ray_blocked(middle + shift, b + shift)
    });
    let fall = [-2.5, 2.5].into_iter().map(|off| {
        let beside = middle + Vec3::new(side.x * off, 0., side.y * off);
        (middle.y - world.sample_ground_below(beside, middle.y + 2.).height) / 2.5
    });
    let rise = (middle.y - a.y).max(b.y - middle.y) / (length * 0.5);
    free.then(|| fall.fold(rise, f32::max))
}

impl Field {
    fn new(world: &SimWorld, goal: Vec3) -> Self {
        let mut field = Self {
            goal,
            spots: Vec::new(),
            cells: HashMap::new(),
            open: BinaryHeap::new(),
        };
        let (x, z) = cell_of(goal);
        for (dx, dz) in [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)] {
            let cell = (x + dx, z + dz);
            let at = Vec3::new(cell.0 as f32 * CELL, goal.y, cell.1 as f32 * CELL);
            let at = at.with_y(world.sample_ground_below(at, goal.y + 1.5).height);
            // A base's flag hangs 2.5 m over its floor.
            if (at.y - goal.y).abs() < 6. {
                let id = field.spots.len() as u32;
                field.offer(cell, at, at.distance(goal), id);
            }
        }
        field
    }

    /// Keeps the better of a spot's known way and this one.
    fn offer(&mut self, cell: (i32, i32), at: Vec3, cost: f32, next: u32) {
        let storeys = self.cells.entry(cell).or_default();
        let known = storeys
            .iter()
            .copied()
            .find(|id| (self.spots[*id as usize].at.y - at.y).abs() < STOREY);
        let id = known.unwrap_or(self.spots.len() as u32);
        if known.is_none() {
            storeys.push(id);
            self.spots.push(Spot {
                at,
                cost: f32::INFINITY,
                next,
                settled: false,
            });
        }
        let spot = &mut self.spots[id as usize];
        if cost < spot.cost {
            spot.cost = cost;
            spot.next = next;
            self.open.push(Reverse((cost.to_bits(), id)));
        }
    }

    fn grow(&mut self, world: &SimWorld) -> bool {
        let Some(Reverse((cost, id))) = self.open.pop() else {
            return false;
        };
        let spot = self.spots[id as usize];
        if spot.settled || cost != spot.cost.to_bits() {
            return true;
        }
        self.spots[id as usize].settled = true;
        let cell = cell_of(spot.at);
        for (x, z) in [
            (-1, -1),
            (0, -1),
            (1, -1),
            (-1, 0),
            (1, 0),
            (-1, 1),
            (0, 1),
            (1, 1),
        ] {
            let before = (cell.0 + x, cell.1 + z);
            let length = Vec2::new(x as f32, z as f32).length() * CELL;
            let at = Vec3::new(before.0 as f32 * CELL, spot.at.y, before.1 as f32 * CELL);
            if world.terrain.sample_height(at.x, at.z).is_none() {
                continue;
            }
            // Backwards: a car comes from there, so that end may be the higher one.
            let top = spot.at.y + DROP * length + 0.5;
            let ground = world.sample_ground_below(at, top);
            let at = at.with_y(ground.height);
            if world.water_level > 0.01 && at.y < world.water_level - 0.5 {
                continue;
            }
            let Some(climb) = climb(world, at, spot.at) else {
                continue;
            };
            let square = ((at.x / 16.).round() as i32, (at.z / 16.).round() as i32);
            let road = world.road_cells.contains(&square);
            let cost = spot.cost
                + length
                    * if climb > EASY * ground.friction || ground.normal.y < BANK {
                        STRUGGLE
                    } else if road {
                        1.
                    } else {
                        1.6
                    };
            self.offer(before, at, cost, id);
        }
        true
    }

    fn start_near(&self, at: Vec3) -> Option<u32> {
        let cell = cell_of(at);
        (-1..=1)
            .flat_map(|x| (-1..=1).map(move |z| (cell.0 + x, cell.1 + z)))
            .filter_map(|c| self.cells.get(&c))
            .flatten()
            .copied()
            .filter(|id| {
                let spot = self.spots[*id as usize];
                spot.settled && (spot.at.y - at.y).abs() < 4.
            })
            .min_by(|a, b| {
                let far = |id: u32| self.spots[id as usize].at.distance_squared(at);
                far(*a).total_cmp(&far(*b))
            })
    }
}

impl Routes {
    pub fn new_tick(&mut self) {
        self.left = PER_TICK;
    }

    /// The way from here to a place that stays where it is. None while the map has not grown
    /// this far, or if there is no way.
    pub fn way(&mut self, world: &SimWorld, from: Vec3, goal: Vec3) -> Option<Vec<Vec3>> {
        let known = self
            .fields
            .iter()
            .position(|f| f.goal.distance_squared(goal) < 1.);
        let i = known.unwrap_or_else(|| {
            self.fields.push(Field::new(world, goal));
            self.fields.len() - 1
        });
        let field = &mut self.fields[i];
        let mut start = field.start_near(from);
        while start.is_none() && self.left > 0 && field.grow(world) {
            self.left -= 1;
            if self.left.is_multiple_of(16) {
                start = field.start_near(from);
            }
        }
        let mut at = start?;
        let mut way = Vec::new();
        while field.spots[at as usize].next != at {
            way.push(field.spots[at as usize].at);
            at = field.spots[at as usize].next;
        }
        way.push(goal);
        Some(way)
    }

    #[cfg(test)]
    pub fn size(&self) -> usize {
        self.fields.iter().map(|f| f.spots.len()).sum()
    }
}
