use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap},
};

use glam::{Vec2, Vec3, Vec3Swizzles};

use crate::SimWorld;

const CELL: f32 = 16.;

// 0x100054d0: off the nav mesh, a goto order searches a 16 m grid. Roads are
// nearly free (0x100027a0) and the estimate is in metres, so it hugs them.
pub(super) fn find(world: &SimWorld, from: Vec3, goal: Vec3) -> Vec<Vec3> {
    let point = |(x, z): (i32, i32)| Vec2::new(x as f32, z as f32) * CELL;
    let estimate = |c| {
        let d = (point(c) - goal.xz()).abs();
        d.max_element() + (std::f32::consts::SQRT_2 - 1.) * d.min_element()
    };
    let snap = |v: f32| (v / CELL).round() as i32;
    let start = (snap(from.x), snap(from.z));
    let key = |f: f32| f.max(0.).to_bits();
    let mut best = HashMap::from([(start, (0., start))]);
    let mut open = BinaryHeap::from([Reverse((key(estimate(start)), start, key(0.)))]);
    let mut expanded = 0;
    while let Some(Reverse((_, cell, g))) = open.pop() {
        let (cost, _) = best[&cell];
        if g != key(cost) {
            continue;
        }
        // 0x10003290 accepts a cell less than one step from the goal.
        if point(cell).distance_squared(goal.xz()) < CELL * CELL {
            let mut cells = vec![cell];
            while let Some(&(_, previous)) = best.get(cells.last().unwrap())
                && previous != *cells.last().unwrap()
            {
                cells.push(previous);
            }
            cells.reverse();
            // Keep only the corners. The exact goal replaces the last cell.
            let mut path: Vec<Vec3> = cells
                .windows(3)
                .filter(|w| {
                    (w[1].0 - w[0].0, w[1].1 - w[0].1) != (w[2].0 - w[1].0, w[2].1 - w[1].1)
                })
                .map(|w| {
                    let p = point(w[1]);
                    let at = Vec3::new(p.x, from.y, p.y);
                    at.with_y(world.sample_ground(at).height)
                })
                .collect();
            path.push(goal);
            return path;
        }
        expanded += 1;
        if expanded > 20_000 {
            break;
        }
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
            let next = (cell.0 + x, cell.1 + z);
            let weight = if world.road_cells.contains(&next) {
                0.8
            } else if world.steep_square(next) {
                1e6
            } else {
                15.
            };
            let length = if x != 0 && z != 0 {
                std::f32::consts::SQRT_2
            } else {
                1.
            };
            let g = cost + weight * length;
            if best.get(&next).is_none_or(|&(old, _)| g < old) {
                best.insert(next, (g, cell));
                open.push(Reverse((key(g + estimate(next)), next, key(g))));
            }
        }
    }
    // No route: the caller drives straight at the goal.
    Vec::new()
}
