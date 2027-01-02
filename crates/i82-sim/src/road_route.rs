use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap},
};

use glam::{Vec2, Vec3, Vec3Swizzles};

use crate::SimWorld;

const CELL: f32 = 16.;

// 0x100054d0: off the nav mesh, a goto order searches a 16 m grid. Roads are
// nearly free (0x100027a0) and the estimate is in metres, so it hugs them.
fn search(world: &SimWorld, from: Vec3, goal: Vec3) -> Vec<(i32, i32)> {
    let point = |(x, z): (i32, i32)| Vec2::new(x as f32, z as f32) * CELL;
    let estimate = |c| {
        let d = (point(c) - goal.xz()).abs();
        d.max_element() + (std::f32::consts::SQRT_2 - 1.) * d.min_element()
    };
    let snap = |v: f32| (v / CELL).round() as i32;
    let start = (snap(from.x), snap(from.z));
    let key = |f: f32| f.max(0.).to_bits();
    // Nobody gets through to a goal among steep squares, and looking for one took 30 ms. The
    // nearest level square will do, the goal itself ends the route anyway.
    let (gx, gz) = (snap(goal.x), snap(goal.z));
    let reach = (1..=4)
        .find(|&r| {
            (-r..=r)
                .flat_map(|x| (-r..=r).map(move |z| (gx + x, gz + z)))
                .any(|c| {
                    point(c).distance(goal.xz()) < CELL * r as f32
                        && (world.road_cells.contains(&c) || !world.steep_square(c))
                })
        })
        .unwrap_or(1) as f32
        * CELL;
    let mut best = HashMap::from([(start, (0., start))]);
    let mut open = BinaryHeap::from([Reverse((key(estimate(start)), start, key(0.)))]);
    let mut expanded = 0;
    while let Some(Reverse((_, cell, g))) = open.pop() {
        let (cost, _) = best[&cell];
        if g != key(cost) {
            continue;
        }
        // 0x10003290 accepts a cell less than one step from the goal.
        if point(cell).distance_squared(goal.xz()) < reach * reach {
            let mut cells = vec![cell];
            while let Some(&(_, previous)) = best.get(cells.last().unwrap())
                && previous != *cells.last().unwrap()
            {
                cells.push(previous);
            }
            cells.reverse();
            return cells;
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
    Vec::new()
}

/// The corners of the route, then the goal. Empty without a route: the caller drives straight.
pub(super) fn find(world: &SimWorld, from: Vec3, goal: Vec3) -> Vec<Vec3> {
    let cells = search(world, from, goal);
    if cells.is_empty() {
        return Vec::new();
    }
    let corners = cells
        .windows(3)
        .filter(|w| (w[1].0 - w[0].0, w[1].1 - w[0].1) != (w[2].0 - w[1].0, w[2].1 - w[1].1))
        .map(|w| Vec2::new(w[1].0 as f32, w[1].1 as f32) * CELL);
    on_ground(world, corners, from.y, goal)
}

fn on_ground(
    world: &SimWorld,
    points: impl Iterator<Item = Vec2>,
    y: f32,
    goal: Vec3,
) -> Vec<Vec3> {
    points
        .map(|p| {
            let at = Vec3::new(p.x, y, p.y);
            at.with_y(world.sample_ground(at).height)
        })
        .chain([goal])
        .collect()
}

/// The route of a scripted goto: tile middles, and the right-hand lane where it follows a road.
pub(super) fn lanes(world: &SimWorld, from: Vec3, goal: Vec3) -> Vec<Vec3> {
    let cells = search(world, from, goal);
    let (Some(&first), last) = (cells.first(), cells.len().saturating_sub(1)) else {
        return Vec::new();
    };
    let road = |c: (i32, i32)| world.road_cells.contains(&c);
    let middle = |c: (i32, i32)| (Vec2::new(c.0 as f32, c.1 as f32) + 0.5) * CELL;
    // 0x10003990 walks back from the goal and keeps a tile where direction or ground changes.
    let mut points = Vec::new();
    let mut kept = None;
    for i in (1..=last).rev() {
        let (c, before) = (cells[i], cells[i - 1]);
        let step = ((before.0 - c.0, before.1 - c.1), road(c));
        if kept != Some(step) || road(c) != road(before) {
            let shift = if i == last { CELL * 0.5 } else { 0. };
            points.push((middle(c) - shift, road(c)));
        }
        kept = Some(step);
    }
    points.push((middle(first), road(first)));
    points.reverse();

    // 0x100a7e20 measures from the left edge.
    let nearest = |p: Vec2| {
        world
            .road_edges
            .iter()
            .enumerate()
            .flat_map(|(r, edges)| edges.iter().enumerate().map(move |(i, e)| ((r, i), e.1)))
            .min_by(|a, b| a.1.distance_squared(p).total_cmp(&b.1.distance_squared(p)))
            .map(|(at, _)| at)
    };
    // 0x10004000: of a run on one road only the ends count.
    let mut ends = Vec::new();
    let mut i = 0;
    while let Some(&(p, on_road)) = points.get(i) {
        ends.push((p, on_road));
        i += 1;
        if !on_road || !points.get(i).is_some_and(|n| n.1) {
            continue;
        }
        let run = points[i..].iter().take_while(|n| n.1).count();
        let start = nearest(p).map(|a| a.0);
        let end = (i + 1..i + run)
            .rev()
            .find(|&k| nearest(points[k].0).map(|a| a.0) == start)
            .unwrap_or(i);
        ends.push(points[end]);
        i = end + 1;
    }
    // 0x10004810: between two ends on one road, a quarter of the way in from the right-hand edge.
    let mut route = Vec::new();
    let mut i = 0;
    while let Some(&(p, on_road)) = ends.get(i) {
        let next = ends.get(i + 1).filter(|n| on_road && n.1);
        let pair = next.and_then(|n| nearest(p).zip(nearest(n.0)));
        let Some(((r, a), (_, b))) = pair.filter(|(a, b)| a.0 == b.0) else {
            route.push(p);
            i += 1;
            continue;
        };
        let edges = &world.road_edges[r][a.min(b)..=a.max(b)];
        if b > a {
            route.extend(edges.iter().map(|&(right, left)| right.lerp(left, 0.24)));
        } else {
            let back = edges.iter().rev();
            route.extend(back.map(|&(right, left)| left.lerp(right, 0.24)));
        }
        i += 2;
    }
    on_ground(world, route.into_iter(), from.y, goal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modes::GameMode;
    use crate::tests::load_test_session_mode;

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave334_a_goal_on_a_steep_square_is_still_reached() {
        let Some(sim) = load_test_session_mode("m10", GameMode::KillFest, false) else {
            return;
        };
        let world = &sim.world;
        let from = sim.vehicles[0].position;
        let cell = |v: f32| (v / CELL).round() as i32;
        // The steep squares that have only steep ones round them.
        let (x0, z0) = (cell(from.x), cell(from.z));
        let steep = |c| world.steep_square(c) && !world.road_cells.contains(&c);
        let goal = (-60..=60)
            .flat_map(|x| (-60..=60).map(move |z| (x0 + x, z0 + z)))
            .find(|&(x, z)| (-1..=1).all(|a| (-1..=1).all(|b| steep((x + a, z + b)))))
            .expect("m10 has hills");
        let goal = Vec3::new(goal.0 as f32, 0., goal.1 as f32) * CELL;
        let route = find(world, from, goal);
        assert_eq!(route.last(), Some(&goal));
    }
}
