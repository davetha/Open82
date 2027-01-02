//! Driving and weapon decisions for the live simulation.
use glam::Vec3;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::SimSession;
use crate::modes::{self, AiSkill, ModeRuntime};
use crate::vehicle::{VehicleInput, VehicleState};
use crate::weapons::{WeaponClass, WeaponSlot};
use crate::world::SimWorld;

// Keep turret tracking, seeker acquisition and firing on the same target.
// An explicit mission attack order takes precedence at both call sites.
pub(super) fn combat_target<'a>(
    bot: &VehicleState,
    cars: &'a [VehicleState],
    mode: &ModeRuntime,
) -> Option<&'a VehicleState> {
    if !mode
        .trouts
        .iter()
        .any(|t| t.carrier_vehicle_id == Some(bot.id))
        && let Some(id) = mode
            .trouts
            .iter()
            .find(|t| t.team == bot.team)
            .and_then(|t| t.carrier_vehicle_id)
        && let Some(carrier) = cars
            .iter()
            .find(|v| v.id == id && v.team != bot.team && v.occupied && v.is_active())
    {
        return Some(carrier);
    }
    if let Some(p) = &mode.potato
        && p.carrier_vehicle_id == Some(bot.id)
        && let Some(recipient) = p.recipient(bot, cars)
        && (bot.team == 0 || bot.team != recipient.team)
    {
        return Some(recipient);
    }
    // +0x15c is an actor reference, replaced on an identity change
    // (0x10024ab0, 0x100265fa). No distance margin was found. Keep
    // the current eligible target on an exact tie in the free-play scan.
    let closest = modes::find_nearest_enemy(bot, cars)?;
    if let Some(current) = cars.iter().find(|v| Some(v.id) == bot.bot_lock_target)
        && current.id != bot.id
        && current.occupied
        && current.is_active()
        && (current.team == 0 || bot.team == 0 || current.team != bot.team)
        && current.position.distance_squared(bot.position)
            == closest.position.distance_squared(bot.position)
    {
        return Some(current);
    }
    Some(closest)
}

// 0x100260d4 / 0x10026ced -> 0x10103910. The controller supplies
// an analog axis. Applying the keyboard minimum here doubles the ramp.
pub(super) fn smooth_steering(bot: &VehicleState, input: &mut VehicleInput, dt: f32) {
    // 0x10103942 stores the increment before comparing it with the
    // remaining difference. On saturation the target is copied exactly.
    let delta = input.steer - bot.steer_axis;
    let step = (f64::from(delta) * f64::from(dt) / f64::from(0.2_f32)) as f32;
    if step.abs() < delta.abs() {
        input.steer = bot.steer_axis + step;
    }
    input.steer_is_analog = true;
}

// CAR +0x144 (0x1006a1a0). Both comparisons are strict, with a
// neutral band and the same magnitude limit in either direction.
fn speed_pedal(speed: f32, desired: f32) -> f32 {
    if speed + 0.4 < desired || desired + 0.4 < speed {
        ((desired - speed) * 0.5).clamp(-0.9999, 0.9999)
    } else {
        0.
    }
}

// 0x1006a280 / 0x10026f90. The immediate bank write moves halfway
// to the command. The periodic 0.2 s smoother has a separate target.
fn tactical_turn(angle: f32, dt: f32) -> f32 {
    if dt < 0.01 {
        return 0.;
    }
    (angle * 1.8 / std::f32::consts::FRAC_PI_4).clamp(-1., 1.)
}

fn write_turn(bot: &VehicleState, target: f32) -> f32 {
    bot.steer_axis + (target - bot.steer_axis) * 0.5
}

pub(super) use crate::modes::bot_goal as compute_bot_goal;

// The retail Tube is one way. A direct path to the elevated H_REGEN
// marker from the back or side leads into its skirt, below the trigger.
#[derive(Clone)]
pub(super) struct RegenApproach {
    marker: Vec3,
    entry: Vec3,
    forward: Vec3,
    /// Point zero of the tube's path (0x10007d51); the script measures to it.
    start: Vec3,
    usable: bool,
}

impl RegenApproach {
    pub(super) fn from_arena(msa: &crate::MsaLevel, world: &SimWorld) -> Vec<Self> {
        msa.objects
            .iter()
            .filter(|p| p.file.trim().eq_ignore_ascii_case("aagyrpt2.stf"))
            .filter_map(|p| {
                let base = Vec3::from_array(p.position);
                let rotation = crate::placement_rotation(p);
                let expected = base + rotation * Vec3::new(0.0, 10.028, 9.535);
                let marker = world
                    .regen_pads
                    .iter()
                    .find(|pad| pad.position.distance_squared(expected) < 0.01)?
                    .position;
                let forward = rotation * Vec3::Z;
                let entry = base - forward * 21.0;
                let usable = world.nav_mesh.is_none()
                    || (0..5).all(|i| {
                        let point = base + forward * (12. * i as f32 - 38.);
                        nav_triangle(world, point, None).is_some()
                    });
                Some(Self {
                    start: base - forward * 38.0,
                    usable,
                    marker,
                    entry: entry.with_y(world.sample_ground(entry).height),
                    forward,
                })
            })
            .collect()
    }

    /// 0x100095c0: the tube whose path starts nearest, not the nearest pad.
    pub(super) fn nearest(tubes: &[Self], from: Vec3) -> Option<Vec3> {
        tubes
            .iter()
            .take(8)
            .filter(|t| t.usable)
            .min_by(|a, b| {
                a.start
                    .distance_squared(from)
                    .total_cmp(&b.start.distance_squared(from))
            })
            .map(|t| t.marker)
    }

    pub(super) fn waypoint(&self, from: Vec3, goal: Vec3) -> Option<Vec3> {
        if self.marker != goal {
            return None;
        }
        let offset = (self.marker - from).with_y(0.0);
        let ahead = offset.dot(self.forward);
        let aligned = (offset - self.forward * ahead).length_squared() < 4.0 * 4.0;
        Some(if aligned && (0.0..=36.0).contains(&ahead) {
            self.marker
        } else {
            self.entry
        })
    }
}

fn evade_destination(mut delta: Vec3, flags: u32) -> bool {
    // 0x10005c1e..0x10005c84 weights height only for acceptance.
    delta.y *= 2.5;
    delta.length_squared() > if flags & 2 != 0 { 3600. } else { 14400. }
}

// 0x10002e20 and 0x10002f40 use different road bonuses. Both
// inspect the destination triangle, with the highest flag taking priority.
fn mesh_weights(flags: u32) -> (f32, f32) {
    if flags & 1 == 0 {
        (15., 3.)
    } else if flags & 32 != 0 {
        (0.6, 0.8)
    } else if flags & 16 != 0 {
        (0.8, 0.9)
    } else if flags & 8 != 0 {
        (0.9, 0.95)
    } else {
        (1., 1.)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct MeshSearch {
    start: usize,
    target: usize,
    parent: Vec<usize>,
    costs: Vec<f32>,
    open: BinaryHeap<Reverse<(u32, usize, u32)>>,
}

impl MeshSearch {
    fn new(len: usize, start: usize, target: usize) -> Self {
        let mut costs = vec![f32::INFINITY; len];
        costs[start] = 0.;
        Self {
            start,
            target,
            parent: vec![usize::MAX; len],
            costs,
            open: BinaryHeap::from([Reverse((0, start, 0))]),
        }
    }
}

// Return the directed shared edges, followed separately by the goal.
// AIM's public find_path smooths centroids and loses those edge pairs.
fn mesh_route(
    nav: &i82_formats::aim::AimNavMesh,
    start: usize,
    target: usize,
    evade: bool,
    pending: &mut Option<Box<MeshSearch>>,
) -> Option<(Vec<[Vec3; 2]>, Vec3)> {
    let center = |i: usize| Vec3::from_array(nav.tris[i].centroid);
    let mut search = pending
        .take()
        .filter(|s| !evade && s.target == target && s.costs.len() == nav.tris.len())
        .unwrap_or_else(|| Box::new(MeshSearch::new(nav.tris.len(), start, target)));
    let start = search.start;
    let MeshSearch {
        parent,
        costs,
        open,
        ..
    } = &mut *search;
    let mut expanded = 0;
    while let Some(Reverse((_, i, g))) = open.pop() {
        if g != costs[i].to_bits() {
            continue;
        }
        let tri = &nav.tris[i];
        // 0x100052b2 / 0x10005b4c pop before checking the root.
        // The synthetic start represents the initial neighbor seeding.
        while open
            .peek()
            .is_some_and(|&Reverse((_, j, g))| g != costs[j].to_bits())
        {
            open.pop();
        }
        let done = if evade {
            if expanded >= 200 || (i != start && open.is_empty()) {
                return None;
            }
            i != start && evade_destination(center(i) - center(target), tri.tri_flags)
        } else if i == target {
            // Unlike evade, 0x10005439 accepts even the very last pop.
            true
        } else {
            if i != start && open.is_empty() {
                return None;
            }
            if expanded >= 200 {
                // 0x100054a8 saves the remaining trees, excluding the
                // already removed candidate. Resume on the next request.
                *pending = Some(search);
                return None;
            }
            false
        };
        if done {
            let mut path = Vec::new();
            let mut cursor = i;
            while cursor != start {
                let prev = parent[cursor];
                let edge = nav.tris[prev]
                    .edges
                    .iter()
                    .find(|e| e.neighbor_tri == cursor as i32)?;
                // 0x10004d70 copies the stored edge in vertex order.
                path.push(
                    [edge.v_start, edge.v_end].map(|v| Vec3::from_array(nav.vertices[v as usize])),
                );
                cursor = prev;
            }
            path.reverse();
            return Some((path, center(i)));
        }
        expanded += usize::from(i != start);
        for edge in &tri.edges {
            let Ok(j) = usize::try_from(edge.neighbor_tri) else {
                continue;
            };
            let next = &nav.tris[j];
            let flags = next.tri_flags;
            // 0x10002a30 filters successors when already on a road.
            if evade && tri.tri_flags & 1 != 0 && flags & 1 == 0 {
                continue;
            }
            let step = center(i) - center(j);
            let delta = (center(j) - center(target)).with_y(0.);
            let (weight, heuristic) = mesh_weights(flags);
            // AIM v2 loader 0x100146fb..0x10014744 rounds small
            // interpolation noise (including 1.01 exactly) back to one.
            let factor = if next.traversal_cost.is_finite() && next.traversal_cost > 1.01 {
                next.traversal_cost
            } else {
                1.
            };
            let cost = step.with_y(0.).length_squared() * weight;
            let h = if evade {
                (16777216. - delta.length_squared()) * factor / 25.
            } else {
                delta.length_squared() * (heuristic * factor)
            };
            let g = costs[i] + cost;
            if g < costs[j] {
                costs[j] = g;
                parent[j] = i;
                // Monotone key for signed f32 scores, then triangle ID.
                let score = (g + h).to_bits();
                let key = if score >> 31 == 0 {
                    score ^ 0x8000_0000
                } else {
                    !score
                };
                open.push(Reverse((key, j, g.to_bits())));
            }
        }
    }
    None
}

// 0x1001aa90..0x1001ab50 advances on equality. The signed line
// equation is independent of the steering interpolation fraction.
fn crossed([a, b]: [Vec3; 2], p: Vec3) -> bool {
    let c = (f64::from(b.x) * f64::from(a.z) - f64::from(a.x) * f64::from(b.z)) as f32;
    f64::from(b.z - a.z) * f64::from(p.x) + f64::from(a.x - b.x) * f64::from(p.z) + f64::from(c)
        <= 0.
}

fn refresh_mesh(
    bot: &mut VehicleState,
    world: &SimWorld,
    goal: Vec3,
    tactic: AttackTactic,
    dt: f32,
) {
    let evade = tactic.escape_from.is_some();
    bot.bot_path_timer -= dt;
    let following = evade && tactic.mesh_drive == MeshDrive::Follow && !bot.bot_path.is_empty();
    if !following
        && (bot.bot_search.is_some()
            || tactic.mesh_drive == MeshDrive::Reenter
            || bot.bot_path_timer <= 0.
            || (!evade
                && bot
                    .bot_path
                    .last()
                    .is_some_and(|p| p.distance_squared(goal) > 324.)))
    {
        bot.bot_path.clear();
        bot.bot_portals.clear();
        bot.bot_path_timer = 0.5;
        if let (Some(nav), Some(start), Some(target)) = (
            &world.nav_mesh,
            nav_triangle(world, bot.position, bot.bot_nav_triangle),
            nav_triangle(world, goal, None),
        ) {
            let Some((mut portals, end)) =
                mesh_route(nav, start, target, evade, &mut bot.bot_search)
            else {
                return;
            };
            // 0x10004f2e returns node count minus two. Attack replaces
            // the last edge with its goal (0x1001d17d). Evade instead
            // takes that edge's midpoint as the request (0x1001d371).
            let mut endpoint = if evade { end } else { goal };
            if portals.len() > 1 {
                let [a, b] = portals.pop().unwrap();
                if evade {
                    endpoint = b + (a - b) * 0.5;
                }
            }
            bot.bot_portals = portals;
            bot.bot_path.push(endpoint);
        } else {
            bot.bot_search = None;
        }
    }
    let Some(&end) = bot.bot_path.last() else {
        return;
    };
    let passed = bot
        .bot_portals
        .iter()
        .take_while(|&&pair| crossed(pair, bot.position))
        .count();
    bot.bot_portals.drain(..passed);
    // Modes 1 and 2 at 0x1026bc20.
    let blend = if bot.position.distance_squared(goal) < 8100. {
        0.5
    } else {
        0.7
    };
    bot.bot_path.clear();
    bot.bot_path
        .extend(bot.bot_portals.iter().map(|&[a, b]| b + (a - b) * blend));
    bot.bot_path.push(end);
}

pub(super) fn refresh_bot_nav_path(
    bot: &mut VehicleState,
    goal: Option<Vec3>,
    roads: bool,
    world: &SimWorld,
    dt: f32,
) {
    let (Some(nav), Some(goal)) = (&world.nav_mesh, goal) else {
        bot.bot_portals.clear();
        bot.bot_search = None;
        match goal {
            Some(goal) if roads => refresh_road_path(bot, goal, world, dt),
            _ => {
                bot.bot_path.clear();
                bot.bot_path_timer = 0.0;
            }
        }
        return;
    };
    if bot.bot_reverse_timer <= 0.
        && let Some(tactic) = bot.bot_tactic.filter(|t| t.kind == Tactic::Mesh)
    {
        refresh_mesh(bot, world, goal, tactic, dt);
        return;
    }
    bot.bot_portals.clear();
    bot.bot_search = None;
    if bot.bot_reverse_timer > 0.0
        || goal.distance_squared(bot.position) < 5.0 * 5.0
        || world
            .regen_pads
            .iter()
            .any(|p| p.position == goal && p.position.distance_squared(bot.position) < 40.0 * 40.0)
    {
        bot.bot_path.clear();
        bot.bot_path_timer = 0.0;
        return;
    }
    bot.bot_path_timer -= dt;
    if bot.bot_path_timer <= 0.0
        || bot
            .bot_path
            .last()
            .is_some_and(|p| p.distance_squared(goal) > 18.0 * 18.0)
    {
        // .aim returns the original start as waypoint zero. Never turn
        // back toward it after travelling more than a lookahead per tick.
        bot.bot_path = nav
            .find_path(bot.position.to_array(), goal.to_array(), nav.tris.len())
            .into_iter()
            .skip(1)
            .map(Vec3::from_array)
            .collect();
        // Cache failed routes too (disconnected islands, off-mesh goals).
        bot.bot_path_timer = 0.5;
    }
    let lookahead = (bot.speed_mps * 0.4).clamp(3.5, 10.0);
    let reached = bot
        .bot_path
        .iter()
        .take_while(|wp| {
            // The mesh may lie metres under the ground, where a bot can never touch it.
            let way = **wp - bot.position;
            way.with_y(0.).length_squared() < lookahead * lookahead && way.y.abs() < 10.
        })
        .count()
        .min(bot.bot_path.len().saturating_sub(1));
    bot.bot_path.drain(..reached);
}

// 0x1001be40 on a map without a nav mesh: a far goal is reached by the road search, a near one
// (within 150 m, 0x10021ee0) head on.
fn refresh_road_path(bot: &mut VehicleState, goal: Vec3, world: &SimWorld, dt: f32) {
    let near = if world.regen_pads.iter().any(|p| p.position == goal) {
        40.
    } else {
        150.
    };
    if bot.bot_reverse_timer > 0. || bot.position.distance_squared(goal) < near * near {
        bot.bot_path.clear();
        return;
    }
    // The original lets one bot search at a time. Ours take turns within two seconds.
    if bot.bot_path_timer == 0. {
        bot.bot_path_timer = (bot.id % 8) as f32 * 0.25 + 0.01;
    }
    bot.bot_path_timer -= dt;
    let moved = bot
        .bot_path
        .last()
        .is_none_or(|end| end.distance_squared(goal) > 60. * 60.);
    if moved && bot.bot_path_timer < 0. {
        bot.bot_path = crate::road_route::find(world, bot.position, goal);
        if bot.bot_path.is_empty() {
            bot.bot_path.push(goal);
        }
        bot.bot_path_timer = 4.;
    }
    drop_reached(bot);
}

/// On an arena without a nav mesh: the worked-out way to a base or a race gate. False while
/// there is none, so that the road search leads for now.
pub(super) fn follow_way(
    bot: &mut VehicleState,
    goal: Vec3,
    routes: &mut crate::routes::Routes,
    world: &SimWorld,
    dt: f32,
) -> bool {
    if bot.bot_reverse_timer > 0. {
        bot.bot_path.clear();
        return true;
    }
    bot.bot_path_timer -= dt;
    if bot.bot_path_timer <= 0. || bot.bot_path.last() != Some(&goal) {
        let Some(way) = routes.way(world, bot.position, goal) else {
            return false;
        };
        bot.bot_path = way;
        bot.bot_path_timer = 0.5;
    }
    drop_reached(bot);
    true
}

/// A driver who breaks off a fight still has its speed when it turns to drive elsewhere. On the bridge of m10 that
/// took two of them into the gorge in every match.
pub(super) fn brake_at_edge(bot: &VehicleState, world: &SimWorld, input: &mut VehicleInput) {
    const STEP: f32 = 4.;
    let speed = bot.velocity.with_y(0.).length();
    if !bot.grounded || speed < 4. {
        return;
    }
    let hop = bot.velocity.with_y(0.) / speed * STEP;
    let mut at = bot.position;
    for _ in 0..((speed * speed / 14. + 6.) / STEP) as usize {
        let next = at + hop;
        let floor = world.sample_ground_below(next, at.y + 1.5).height;
        if at.y - floor > STEP * 1.2 {
            input.throttle = 0.;
            input.brake = 1.;
            return;
        }
        at = next.with_y(floor);
    }
}

fn drop_reached(bot: &mut VehicleState) {
    let reached = bot
        .bot_path
        .iter()
        .take_while(|p| (**p - bot.position).with_y(0.).length_squared() < 121.)
        .count()
        .min(bot.bot_path.len().saturating_sub(1));
    bot.bot_path.drain(..reached);
}

// 0x1001be40. A scripted goto is searched once per path point, on the open
// ground only. On a nav mesh the point itself stays the target.
pub(super) fn refresh_goto_path(bot: &mut VehicleState, goal: Option<Vec3>, world: &SimWorld) {
    let Some(goal) =
        goal.filter(|_| nav_triangle(world, bot.position, bot.bot_nav_triangle).is_none())
    else {
        bot.bot_path.clear();
        return;
    };
    if bot.bot_path.last() != Some(&goal) {
        bot.bot_path = crate::road_route::find(world, bot.position, goal);
        if bot.bot_path.is_empty() {
            bot.bot_path.push(goal);
        }
    }
    drop_reached(bot);
}

/// 0x1001be40 for a script's path point: searched once, on open ground only. False on a nav mesh.
pub(super) fn refresh_lane_path(bot: &mut VehicleState, goal: Vec3, world: &SimWorld) -> bool {
    if nav_triangle(world, bot.position, bot.bot_nav_triangle).is_some() {
        return false;
    }
    // The timer is idle here. It marks a route whose first point is still ahead.
    const FRESH: f32 = 99.;
    if bot.bot_path.last() != Some(&goal) {
        bot.bot_path = crate::road_route::lanes(world, bot.position, goal);
        if bot.bot_path.is_empty() {
            bot.bot_path.push(goal);
        }
        bot.bot_path_timer = FRESH;
    }
    let fresh = bot.bot_path_timer == FRESH;
    // 0x10019f60: the first point counts within 27 m, a later one once it lies abeam.
    let at = bot.position.with_y(0.);
    let done = bot
        .bot_path
        .windows(2)
        .enumerate()
        .take_while(|(i, w)| {
            let a = w[0].with_y(0.);
            if fresh && *i == 0 {
                return a.distance_squared(at) < 725.;
            }
            let (along, off) = (
                (w[1].with_y(0.) - a).normalize_or_zero(),
                (at - a).normalize_or_zero(),
            );
            along.dot(off) > -0.1
        })
        .count();
    if done > 0 {
        bot.bot_path.drain(..done);
        bot.bot_path_timer = 0.;
    }
    true
}

// Some nav meshes lead through solid walls (the m03 shops). Cut those links for racing.
pub(crate) fn race_nav(world: &SimWorld) -> Option<i82_formats::aim::AimNavMesh> {
    let mut nav = world.nav_mesh.clone()?;
    let up = Vec3::Y * 0.8;
    let middles: Vec<_> = nav
        .tris
        .iter()
        .map(|t| Vec3::from_array(t.centroid) + up)
        .collect();
    for (tri, &from) in nav.tris.iter_mut().zip(&middles) {
        for edge in &mut tri.edges {
            let Some(&to) = usize::try_from(edge.neighbor_tri)
                .ok()
                .and_then(|n| middles.get(n))
            else {
                continue;
            };
            let [a, b] =
                [edge.v_start, edge.v_end].map(|v| Vec3::from_array(nav.vertices[v as usize]));
            let gate = (a + b) * 0.5 + up;
            if world.exit_ray_blocked(from, gate) || world.exit_ray_blocked(gate, to) {
                edge.neighbor_tri = -1;
            }
        }
    }
    Some(nav)
}

// 0x1001bba0, the race order. It steers for a point 11 m ahead on the route, or within 90 m of
// the goal for one 22 m ahead, where it takes turns beside the route so that cars can pass.
pub(super) fn race(
    bot: &mut VehicleState,
    goal: Vec3,
    nav: Option<&i82_formats::aim::AimNavMesh>,
    on_way: bool,
    world: &SimWorld,
    skill: AiSkill,
    now: f32,
    rng: &mut u32,
    dt: f32,
) -> VehicleInput {
    if !on_way {
        bot.bot_path_timer -= dt;
    }
    if on_way {
        // The path is set.
    } else if let (Some(nav), Some(whole)) = (nav, &world.nav_mesh) {
        if bot.bot_reverse_timer <= 0. && bot.bot_path_timer <= 0. {
            let (from, to) = (bot.position.to_array(), goal.to_array());
            let mut path = nav.find_path(from, to, nav.tris.len());
            if path.is_empty() {
                path = whole.find_path(from, to, nav.tris.len());
            }
            bot.bot_path = path.into_iter().skip(1).map(Vec3::from_array).collect();
            bot.bot_path_timer = 0.5;
        }
        drop_reached(bot);
    } else if bot.bot_reverse_timer <= 0. {
        bot.bot_nav_triangle = None;
        refresh_goto_path(bot, Some(goal), world);
    }
    if bot.bot_reverse_timer > 0. {
        return plan_drive(bot, (Some(goal), false), None, &[], world, skill, Some(dt));
    }
    let close = bot.position.distance_squared(goal) < 8100.;
    let (reach, sharp) = if close { (22., 0.6) } else { (11., 0.5) };
    let mut aim = path_aim(bot, reach).unwrap_or(goal);
    if keeps_aside(bot, now, rng) && close {
        let ahead = (aim - bot.position).with_y(0.).normalize_or_zero();
        aim += Vec3::new(ahead.z, 0., -ahead.x) * 5.;
    }
    let fwd = heading(bot.yaw);
    let to = (aim - bot.position).with_y(0.).normalize_or(fwd);
    let angle = crate::vehicle::heading_angle(Vec3::new(-fwd.z, 0., fwd.x).dot(to), fwd.dot(to));
    let steer = write_turn(bot, tactical_turn(angle, dt));
    // 25 m/s is the original's speed for any order (0x100221aa).
    let straight = match skill {
        AiSkill::Easy => 20.,
        AiSkill::Medium => 25.,
        AiSkill::Hard => 32.,
    };
    let speed = if steer.abs() > sharp {
        cruise_speed(bot).min(straight)
    } else {
        straight
    };
    let pedal = speed_pedal(bot.velocity.length(), speed);
    VehicleInput {
        throttle: pedal.max(0.),
        brake: (-pedal).max(0.),
        steer,
        steer_is_analog: true,
        ..Default::default()
    }
}

// Class 11, 0x101c2a50..0x101c2d74. This is a firing decision, not a
// simulation of the shell. The sight uses a literal 9.8 even on maps
// with scaled gravity, and flattens only the shell's displacement.
fn mortar_trigger(origin: Vec3, velocity: Vec3, enemy: &VehicleState) -> bool {
    let time = 2. * velocity.y / 9.8;
    let landing = origin + velocity.with_y(0.) * time;
    let target = enemy.position + enemy.velocity * time;
    landing.distance_squared(target) < 64.
}

// 0x10233ea8 + 0xb4 -> 0x101b24d0. The uplink uses the
// carrier's velocity, not its bore or the target's predicted position.
fn uplink_trigger(delta: Vec3, velocity: Vec3) -> bool {
    (10_000. ..=40_000.).contains(&delta.length_squared()) && delta.dot(velocity) <= 0.
}

fn usable(slot: &WeaponSlot) -> bool {
    slot.cooldown <= 0.0
        && (slot.class == WeaponClass::OrbitalUplink
            || slot.ammo > 0
            || (slot.class == WeaponClass::DropperPaint && slot.recharge_accum > 0.))
}

// Single-precision sin/cos round differently across targets even at
// ordinary steering angles. Round once when returning to the drive loop.
fn heading(yaw: f32) -> Vec3 {
    let (sin, cos) = f64::from(yaw).sin_cos();
    Vec3::new(sin as f32, 0., cos as f32)
}

pub(super) fn formation_goal(
    bot: &VehicleState,
    leader: &VehicleState,
    offset: glam::Vec2,
    mesh: bool,
    world: &SimWorld,
) -> (Vec3, f32, Option<bool>) {
    // 0x10021647..0x100219d6 rotates the local X/Z pair with the
    // complete leader basis. A blocked mesh probe skips the direct
    // handler entirely (0x10023baa), leaving its arrival bit alone.
    let delta = leader.rotation * Vec3::new(offset.x, 0., offset.y);
    let slot = leader.position + delta;
    if mesh
        && world
            .solid_ray_fraction(bot.position, leader.position + delta.with_y(2.))
            .is_some()
    {
        return (slot, cruise_speed(bot), None);
    }
    let to = slot - bot.position;
    let distance = to.length();
    let arrived = Some(distance < 2.5);
    let speed = leader.velocity.length();
    let turn = if distance < 1e-6 {
        0.
    } else {
        tactical_turn(
            crate::vehicle::heading_angle(to.dot(bot.right()), to.dot(bot.forward())),
            crate::FIXED_DT,
        )
    };
    // 0x10021a02..0x10021ed5 uses the just-written steering axis.
    let limit = if write_turn(bot, turn).abs() < 0.4 {
        if speed < 1. {
            if distance < 4. {
                0.
            } else {
                (distance - 1.) * 0.3
            }
        } else if distance > 150. {
            1000.
        } else if distance > 50. {
            speed + (distance - 2.) * 0.7
        } else {
            speed + (distance - 1.).max(0.) * 0.4
        }
    } else if distance < 100. && speed > 5. {
        if bot.forward().dot(leader.forward()) > 0.7 && to.dot(bot.forward()) < 0. {
            return (
                slot + leader.forward() * (4. * distance),
                speed * 0.75,
                arrived,
            );
        }
        // Sign of time to closest approach (0x1001fe80).
        if to.dot(bot.velocity - leader.velocity) > 0. {
            speed - 5.
        } else {
            cruise_speed(bot)
        }
    } else {
        cruise_speed(bot)
    };
    (slot, limit, arrived)
}

// The route driver steers at a point ahead of a moving vehicle. Inside
// that lookahead, use its signed longitudinal error to avoid chasing a
// point under the front axle. The AI arrival bit always uses the real slot.
pub(super) fn pace_formation(
    bot: &VehicleState,
    leader: &VehicleState,
    offset: glam::Vec2,
    mesh: bool,
    world: &SimWorld,
) -> (Vec3, f32, Option<bool>) {
    let (goal, limit, arrived) = formation_goal(bot, leader, offset, mesh, world);
    let velocity = leader.velocity.with_y(0.);
    let lead = velocity * 0.65;
    let slot = leader.position + leader.rotation * Vec3::new(offset.x, 0., offset.y);
    let to = slot - bot.position;
    if arrived.is_some()
        && velocity.length_squared() >= 1.
        && to.length_squared() < lead.length_squared()
    {
        let gap = to.dot(heading(leader.yaw));
        (
            slot + lead,
            (velocity.length() + gap * 0.8).max(0.),
            arrived,
        )
    } else {
        (goal, limit, arrived)
    }
}

pub(super) fn pace_route(bot: &VehicleState, input: &mut VehicleInput, limit: f32) {
    if bot.bot_reverse_timer > 0. {
        return;
    }
    let speed = bot.velocity.with_y(0.).length();
    input.throttle = input.throttle.min(((limit - speed) * 0.5 + 0.2).max(0.));
    if speed > limit + 0.5 {
        input.brake = input.brake.max(((speed - limit) * 0.25).min(0.85));
    }
}

/// 0x1001bc83 and 0x1001c566: a driver changes sides every 2 to 5 s, near an enemy or not.
fn keeps_aside(bot: &mut VehicleState, now: f32, rng: &mut u32) -> bool {
    let (until, aside) = &mut bot.bot_lane;
    if *until < now {
        *until = now + 2. + (crt_draw(rng) % 4) as f32;
        *aside = !*aside;
    }
    *aside
}

/// 0x1001c480 swings between the path and a line 5 m beside it while the pursuer is within 90 m.
/// `along` is the way the path runs at this point, not the way to it (0x10019b39).
pub(super) fn zigzag(
    bot: &mut VehicleState,
    point: Vec3,
    along: Vec3,
    threat: &VehicleState,
    time: f32,
    rng: &mut u32,
) -> Vec3 {
    let beside = keeps_aside(bot, time, rng);
    if !beside || bot.position.distance_squared(threat.position) >= 90. * 90. {
        return point;
    }
    point + Vec3::new(along.z, 0., -along.x) * 5.
}

// Preserve the authored escape route and arrival point. Bias only the
// intermediate steering goal away from a nearby pursuer.
pub(super) fn evade_goal(bot: &VehicleState, point: Vec3, threat: &VehicleState) -> Vec3 {
    let away = (bot.position - threat.position).with_y(0.);
    let distance = away.length();
    let to_point = (point - bot.position).with_y(0.);
    let bias = (35. - distance).clamp(0., 12.).min(to_point.length() * 0.4);
    point + away.normalize_or_zero() * bias
}

pub(super) fn drive(
    bot: &VehicleState,
    goal: (Option<Vec3>, bool),
    enemy: Option<&VehicleState>,
    weapons: &[WeaponSlot],
    world: &SimWorld,
    skill: AiSkill,
) -> VehicleInput {
    plan_drive(bot, goal, enemy, weapons, world, skill, None)
}

// Authored routes retain their own pacing and steering. Arena tactics
// issue analog commands on every decision, including during recovery.
pub(super) fn plan_drive(
    bot: &VehicleState,
    goal: (Option<Vec3>, bool),
    enemy: Option<&VehicleState>,
    weapons: &[WeaponSlot],
    world: &SimWorld,
    skill: AiSkill,
    tactical_dt: Option<f32>,
) -> VehicleInput {
    let (Some(goal), attack) = goal else {
        return VehicleInput::default();
    };
    let from_vertical = std::f32::consts::FRAC_PI_2 - bot.pitch.abs();
    let fwd = heading(bot.yaw);
    let right = Vec3::new(-fwd.z, 0.0, fwd.x);
    let blocked = |offset: Vec3| {
        world
            .resolve_horizontal_collision(
                bot.position + offset,
                bot.spec.half_width,
                bot.spec.half_height,
            )
            .is_some()
    };
    let tie_break = if bot.id.is_multiple_of(2) { 1.0 } else { -1.0 };
    let nose = bot.spec.half_length + 0.6;
    if bot.bot_reverse_timer > 0.0 {
        let rear = -fwd * (nose + 2.0);
        let steer = match (blocked(rear - right * 2.0), blocked(rear + right * 2.0)) {
            (true, false) => 1.0,
            (false, true) => -1.0,
            _ => -tie_break,
        };
        return VehicleInput {
            brake: 1.0,
            steer: if tactical_dt.is_some() {
                write_turn(bot, steer * 0.9999)
            } else {
                steer
            },
            steer_is_analog: tactical_dt.is_some(),
            ..Default::default()
        };
    }

    let (cruise, fire_range) = match skill {
        AiSkill::Easy => (0.62, 70.0),
        AiSkill::Medium => (0.82, 95.0),
        AiSkill::Hard => (0.98, 125.0),
    };
    let mut target = if bot.bot_path.len() > 1 {
        bot.bot_path[0]
    } else {
        goal
    };
    // Fixed mortars are aimed with the chassis. Lead only on the final
    // approach to a combat target, never while navigating to a checkpoint.
    if attack
        && bot.bot_path.len() <= 1
        && let Some(enemy) = enemy.filter(|e| e.position == goal)
        && let Some(slot) = weapons
            .iter()
            .find(|s| s.class == WeaponClass::Mortar && usable(s))
    {
        let vy = slot.mortar_bore(bot).y * (slot.bullet_velocity * 0.25) + bot.velocity.y;
        let flight = 2. * vy / 9.8;
        target += (enemy.velocity - bot.velocity) * flight;
    }
    let mut desired = None;
    let mut hold = None;
    let mut mesh_follow = None;
    if attack
        && let Some(tactic) = bot.bot_tactic
        && let Some(enemy) = enemy.filter(|v| v.position == goal)
    {
        let mesh_attack = tactic.kind == Tactic::Mesh && tactic.escape_from.is_none();
        if tactic.kind == Tactic::Mesh && tactic.mesh_drive == MeshDrive::Searching {
            // 0x1001d448..0x1001d473 calls the neutral steering writer.
            target = bot.position + fwd;
            desired = Some(cruise_speed(bot) * 0.15);
        } else if mesh_attack && tactic.mesh_drive == MeshDrive::Hold {
            hold = Some(tactic.last_pedal);
        } else if tactic.kind == Tactic::Mesh
            && (!mesh_attack || tactic.mesh_drive == MeshDrive::Follow)
        {
            mesh_follow = Some(enemy);
            let reach = if bot.position.distance_squared(enemy.position) < 8100. {
                22.
            } else {
                11.
            };
            target = path_aim(bot, reach).unwrap_or_else(|| tactic.path_goal(bot, enemy));
        } else if (mesh_attack && tactic.mesh_drive == MeshDrive::Direct)
            || (!mesh_attack && bot.bot_path.len() <= 1)
        {
            let (aim, speed) = tactic.drive(bot, enemy);
            target = aim;
            desired = Some(speed);
        }
    }
    let delta = (target - bot.position).with_y(0.0);
    let distance = delta.length();
    let dir = delta.normalize_or(fwd);
    let forward = fwd.dot(dir);
    let side = right.dot(dir);
    let mut steer = if forward < 0.0 && side.abs() < 0.05 {
        tie_break
    } else {
        let angle = crate::vehicle::heading_angle(side, forward);
        tactical_dt.map_or_else(
            || (angle * 1.8).clamp(-1., 1.),
            |dt| tactical_turn(angle, dt),
        )
    };

    // Check the bumper as well as the distant probes. Opposing hits used
    // to cancel steering and leave too little throttle to trigger recovery.
    let look = (bot.speed_mps * 0.8).clamp(6.0, 20.0);
    let legacy_probes = bot.bot_tactic.is_none();
    let left = legacy_probes && blocked((fwd * 0.92 - right * 0.4) * look);
    let right_hit = legacy_probes && blocked((fwd * 0.92 + right * 0.4) * look);
    let wall = legacy_probes
        && (blocked(fwd * nose) || blocked(fwd * (look * 0.6)) || blocked(fwd * look));
    match (left, right_hit) {
        (true, false) => steer = steer.max(0.75),
        (false, true) => steer = steer.min(-0.75),
        _ if wall || left => {
            steer = if steer.abs() < 0.1 {
                tie_break
            } else {
                steer.signum()
            }
        }
        _ => {}
    }
    // At vertical pitch the horizontal heading is undefined and YXZ yaw
    // changes by pi across the pole. Fade steering through that narrow band.
    if from_vertical < f32::EPSILON.sqrt() {
        steer *= (from_vertical / f32::EPSILON.sqrt()).max(0.);
    }
    // Brake before the bend, even when the current waypoint is dead ahead.
    let bend = bot.bot_path.get(1).map_or(1.0, |next| {
        dir.dot((*next - target).with_y(0.0).normalize_or(dir))
    });
    let corner_speed = |dot: f32| 6.0 + 25.0 * dot.max(0.0).powi(4);
    let approach_speed =
        (corner_speed(bend).powi(2) + 2.0 * 8.0 * (distance - 4.0).max(0.0)).sqrt();
    let limit = if let Some(enemy) = mesh_follow {
        mesh_speed(bot, enemy, write_turn(bot, steer), 50.)
    } else if wall || (left && right_hit) {
        5.5
    } else if left || right_hit {
        12.0
    } else {
        desired.unwrap_or_else(|| corner_speed(forward).min(approach_speed))
    };
    let pedal = if tactical_dt.is_some() {
        speed_pedal(
            bot.velocity.length(),
            if mesh_follow.is_none() && desired.is_none() && distance < 1. {
                0.
            } else {
                limit
            },
        )
    } else if bot.velocity.dot(fwd) > limit + 1.0 {
        -0.85
    } else if distance < 1. {
        0.
    } else if limit < 10. {
        0.45
    } else {
        cruise
    };
    let pedal = hold.unwrap_or(pedal);
    let braking = pedal < 0.;
    let fire = enemy.is_some_and(|v| {
        let offset = (v.position - bot.position).with_y(0.0);
        let d = offset.length();
        d > 2.0 && d < fire_range
    });
    VehicleInput {
        throttle: pedal.max(0.),
        brake: (-pedal).max(0.),
        steer: if hold.is_some() {
            bot.steer_axis
        } else if tactical_dt.is_some() {
            write_turn(bot, steer)
        } else {
            steer
        },
        steer_is_analog: tactical_dt.is_some(),
        handbrake: hold.is_none() && braking && forward < 0.1 && bot.speed_mps > 12.0,
        fire,
        ..Default::default()
    }
}

// 0x10020601..0x10020888. The tipped branch also returns true on
// a second miss, substituting -forward for the obstacle normal.
pub(super) fn blocked_at_rest(
    bot: &VehicleState,
    input: VehicleInput,
    world: &SimWorld,
    cars: &[VehicleState],
) -> bool {
    stall_normal(bot, input, world, cars).is_some()
}

fn stall_normal(
    bot: &VehicleState,
    input: VehicleInput,
    world: &SimWorld,
    cars: &[VehicleState],
) -> Option<Vec3> {
    // +0xbc returns a float, compared to a double at 0x10020607.
    if f64::from(bot.velocity.length()) > 0.8 || (input.throttle - input.brake).abs() < 0.2 {
        return None;
    }
    let start = bot.position + Vec3::Y;
    let cast = |end| crate::weapons::stall_ray_normal(world, cars, bot.id, start, end);
    let end = start + bot.forward() * 5.;
    cast(end).or_else(|| {
        (f64::from(bot.up().y) < 0.8).then(|| cast(end.with_y(start.y)).unwrap_or(-bot.forward()))
    })
}

// 0x1009eac0 subtracts headings and wraps only outside [-pi,pi].
// The sign of an exactly opposing normal must survive the wrap.
fn relative_bearing(from: Vec3, to: Vec3) -> f32 {
    use std::f32::consts::{PI, TAU};
    let d = bearing(to) - bearing(from);
    if d > PI {
        d - TAU
    } else if d < -PI {
        d + TAU
    } else {
        d
    }
}

// Horizontal path distance, interpolating only when the lookahead
// ends inside a later segment (0x10019c85, 0x10019e8f, 0x1001a79b).
pub(crate) fn path_aim(bot: &VehicleState, mut remaining: f32) -> Option<Vec3> {
    let mut last = bot.position;
    for (index, &next) in bot.bot_path.iter().enumerate() {
        let delta = (next - last).with_y(0.);
        let length = delta.length();
        if remaining < length {
            return Some(if index == 0 {
                next
            } else {
                last + delta / length * remaining
            });
        }
        remaining -= length;
        last = next;
    }
    bot.bot_path.last().copied()
}

/// The original's drivers on a script path (0x1001dc00, 0x10026f90) only head for a point 11 m
/// ahead: no feelers, no test for being stuck. Above 0.45 of steering they slow to cruise speed.
pub(super) fn drive_path(
    bot: &VehicleState,
    aim: Vec3,
    speed: Option<f32>,
    dt: f32,
) -> VehicleInput {
    let to = (aim - bot.position)
        .with_y(0.)
        .normalize_or(heading(bot.yaw));
    let fwd = bot.forward().with_y(0.).normalize_or(Vec3::Z);
    let right = Vec3::new(-fwd.z, 0., fwd.x);
    let angle = crate::vehicle::heading_angle(to.dot(right), to.dot(fwd));
    let steer = write_turn(bot, tactical_turn(angle, dt));
    let speed = speed.unwrap_or(25.);
    let desired = if steer.abs() > 0.45 {
        cruise_speed(bot).min(speed.max(5.))
    } else {
        speed
    };
    let pedal = speed_pedal(bot.velocity.length(), desired);
    VehicleInput {
        throttle: pedal.max(0.),
        brake: (-pedal).max(0.),
        steer,
        steer_is_analog: true,
        ..Default::default()
    }
}

/// Watches whether a driver gets anywhere.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Hang {
    at: Vec3,
    /// Seconds spent on the pedal at this spot.
    pushed: f32,
    escape: f32,
    whole: f32,
    tries: u32,
}

/// The original's drivers stay in some corners for minutes: pushing up a slope, against a rock,
/// or circling a waypoint inside their own turn. Ours then back out, each time another way.
/// True once nothing helped and the car is better given up.
pub(super) fn leave_hang(bot: &mut VehicleState, input: &mut VehicleInput, dt: f32) -> bool {
    let hang = &mut bot.bot_hang;
    if hang.escape > 0. {
        hang.escape -= dt;
        if hang.escape <= 0. {
            bot.bot_path.clear();
            bot.bot_path_timer = 0.;
        }
    } else {
        if bot.position.distance_squared(hang.at) > 36. {
            (hang.at, hang.pushed) = (bot.position, 0.);
            // It is free for good once it has come some way without a new escape.
            hang.tries = hang.tries.saturating_sub(1);
        }
        if (input.throttle - input.brake).abs() > 0.2 {
            hang.pushed += dt;
        }
        if hang.pushed < 5. {
            return false;
        }
        hang.pushed = 0.;
        hang.tries += 2;
        if hang.tries > 10 {
            hang.tries = 0;
            return true;
        }
        hang.escape = (2. + 0.5 * hang.tries as f32).min(5.);
        hang.whole = hang.escape;
    }
    // A three-point turn; the next tries go on turning the same way.
    let back = hang.escape > hang.whole * 0.45;
    let side = if (hang.tries / 8 + bot.id).is_multiple_of(2) {
        1.
    } else {
        -1.
    };
    (input.throttle, input.brake) = if back { (0., 1.) } else { (1., 0.) };
    input.steer = if back { side } else { -side };
    input.steer_is_analog = true;
    input.handbrake = false;
    false
}

pub(super) fn update_recovery(bot: &mut VehicleState, input: VehicleInput, impact: f32, dt: f32) {
    if bot.bot_reverse_timer > 0.0 {
        bot.bot_reverse_timer = (bot.bot_reverse_timer - dt).max(0.0);
        bot.bot_stuck_timer = 0.0;
    } else if bot.grounded
        && !bot.overturned
        && input.throttle > 0.0
        && bot.velocity.dot(bot.forward()).abs() < 1.8
    {
        bot.bot_stuck_timer += dt;
        if impact > 2.0 || input.steer.abs() > 0.7 {
            bot.bot_stuck_timer += dt;
        }
        if bot.bot_stuck_timer > 1.1 {
            bot.bot_reverse_timer = 1.35;
            bot.bot_stuck_timer = 0.0;
            bot.bot_path.clear();
            bot.bot_path_timer = 0.0;
        }
    } else {
        bot.bot_stuck_timer = (bot.bot_stuck_timer - dt * 2.0).max(0.0);
    }
}

// 0x101c2530 (mine), 0x101b4c70 (oil/fire), 0x101bbbe0 (paint).
// Sample in branch order: speed rejects consume nothing, then the ammo
// draw, then both 80 m spheres, then the distance draw and pursuit lane.
fn drop_trigger(
    bot: &VehicleState,
    enemy: &VehicleState,
    slot: &WeaponSlot,
    rng: &mut u32,
) -> bool {
    let (minimum, fraction) = match slot.class {
        WeaponClass::DropperOil | WeaponClass::DropperFire => (7., 0.35),
        WeaponClass::DropperMine | WeaponClass::DropperPopUpMine => (8., 0.4),
        WeaponClass::DropperPaint | WeaponClass::DropperSmoke => (3., 1.),
        _ => return false,
    };
    // +0xbc returns the rigid body's full speed at +0x3c (0x100821c0,
    // 0x1010256d..0x101025af), including vertical motion.
    if bot.velocity.length() < minimum || enemy.velocity.length() < 4. {
        return false;
    }
    let mut draw = || f64::from(crate::vehicle::retail_draw(rng) & 0x7fff);
    let fwd = bot.forward();
    let spray = matches!(
        slot.class,
        WeaponClass::DropperPaint | WeaponClass::DropperSmoke
    );
    // 0x101b4d1c..37 and 0x101b4fdf..f1 round only after division.
    let required = (draw() * f64::from(fraction as f32) * f64::from(slot.max_ammo) / 33000.) as f32;
    if (slot.ammo as f32 + slot.recharge_accum) < required || (!spray && fwd.dot(bot.velocity) < 0.)
    {
        return false;
    }
    let delta = bot.position - enemy.position;
    let d2 = delta.length_squared();
    if (delta - 20. * fwd).length_squared() > 6400.
        || d2 > 6400.
        || d2 > (draw() * 6400. / 33000.) as f32
    {
        return false;
    }
    let pursuit = enemy.forward();
    let width = if spray {
        6.
    } else {
        6. + 8. * (1. - pursuit.dot(fwd).abs())
    };
    let along = pursuit.dot(delta.with_y(0.));
    // 0x101c2962 accepts pursuit directly, even at zero forward speed.
    // The vertical component is cleared only for the projection. The
    // squared range still includes it (0x101b5056..0x101b50c9).
    along >= 0. && f64::from(d2) - f64::from(along).powi(2) <= f64::from(width).powi(2)
}

// 0x1020ec40 is the CRT generator, independent of the effect register.
pub(crate) fn crt_draw(state: &mut u32) -> u32 {
    *state = state.wrapping_mul(214013).wrapping_add(2531011);
    (*state >> 16) & 0x7fff
}

fn gun_draw(state: &mut u32) -> u32 {
    crt_draw(state) % 1000
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tactic {
    MinMax,
    Ram,
    Brave,
    Gunner,
    Flee,
    Mesh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MeshDrive {
    Reenter,
    Searching,
    Direct,
    Hold,
    Follow,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct AttackTactic {
    pub(crate) target: u32,
    profile: usize,
    pub(crate) until: f32,
    escape_from: Option<Vec3>,
    mesh_drive: MeshDrive,
    last_pedal: f32,
    pub(crate) handler: Handler,
    reverse: Option<(f32, f32)>,
    forced: bool,
    pub(crate) kind: Tactic,
}

// What the original writes to its `aistate.txt` for one chosen bot (0x10007f10), by its names.
fn thought(bot: &VehicleState) -> &'static str {
    let Some(tactic) = bot.bot_tactic else {
        return match () {
            _ if bot.bot_reverse_timer > 0. => "HANDLE_REVERSE",
            _ if bot.bot_path.len() > 1 => "HANDLE_FOLLOW_PATH_TO_TARGET",
            _ => "HANDLE_JUSTDOIT",
        };
    };
    if tactic.reverse.is_some() {
        return "HANDLE_REVERSE";
    }
    match tactic.handler {
        Handler::Avoid { .. } => "HANDLE_AVOID_CLSN",
        Handler::Search { following: false } => "HANDLE_TOO_FAR_SEARCH",
        Handler::Search { following: true } => "HANDLE_TOO_FAR_FOLLOW",
        Handler::Base => match tactic.kind {
            Tactic::MinMax => "TACTIC_MIN_MAX",
            Tactic::Ram if tactic.forced => "TACTIC_RAM_ONLY",
            Tactic::Ram => "TACTIC_RAM",
            Tactic::Brave => "TACTIC_BRAVE",
            Tactic::Gunner => "TACTIC_GUNNER",
            Tactic::Flee => "TACTIC_FLEE",
            Tactic::Mesh => "TACTIC_MIN_MAX_MESH",
        },
    }
}

impl SimSession {
    /// The plan of a bot driven on this machine.
    pub fn bot_thought(&self, vehicle_id: u32) -> Option<&'static str> {
        let bot = self.vehicles.iter().find(|v| v.id == vehicle_id)?;
        let ours = self.local_peer_id.is_none() || self.is_host_bot(vehicle_id);
        (ours && !bot.is_player && bot.occupied && bot.is_active()).then(|| thought(bot))
    }
}

// 0x100250c0 sums each row. 0x10025486 draws modulo that sum and
// 0x100252f0 advances past equal weights. The two trailing zero entries
// of TERRAIN_ATTACK are omitted.
fn choose_tactic(
    profile: usize,
    mesh: bool,
    walker: bool,
    previous: Option<Tactic>,
    rng: &mut u32,
) -> Tactic {
    use Tactic::*;
    const TERRAIN: [[u32; 5]; 5] = [
        [9, 4, 9, 1, 1],
        [8, 2, 5, 2, 1],
        [7, 1, 3, 3, 1],
        [6, 0, 2, 4, 2],
        [5, 0, 1, 5, 2],
    ];
    let (kinds, mut weights) = match previous {
        None | Some(Mesh) if mesh => (
            [Mesh, Ram, Brave, Gunner, Flee],
            [59 - 10 * profile as u32, 0, 0, 1, 0],
        ),
        None | Some(Mesh) => ([MinMax, Ram, Brave, Gunner, Flee], TERRAIN[profile]),
        Some(kind) => {
            // Time-up rows 0x1024723c, 0x102495cc, 0x1024a794,
            // 0x1024b95c and 0x1025007c share the first four weights.
            let [ram, brave, gunner, flee] = [
                [1, 2, 3, 1],
                [2, 2, 2, 2],
                [1, 1, 2, 3],
                [0, 1, 1, 4],
                [0, 0, 1, 5],
            ][profile];
            let min_max = match kind {
                Ram => [3, 2, 2, 3, 3],
                Brave | Flee => [2, 3, 4, 3, 3],
                Gunner => [4, 4, 4, 4, 5],
                MinMax => [1, 1, 1, 1, 2],
                Mesh => unreachable!(),
            }[profile];
            // The sixth entry is tested separately below.
            (
                [Ram, Brave, Gunner, Flee, MinMax],
                [ram, brave, gunner, flee, min_max],
            )
        }
    };
    let mut mesh_weight = if matches!(previous, None | Some(Mesh)) {
        0
    } else {
        [25, 20, 15, 10, 10][profile]
    };
    loop {
        let mut roll = crt_draw(rng) % (weights.iter().sum::<u32>() + mesh_weight);
        let mut chosen = Mesh;
        let mut entry = None;
        for (i, (kind, weight)) in kinds.into_iter().zip(&weights).enumerate() {
            if roll < *weight {
                chosen = kind;
                entry = Some(i);
                break;
            }
            roll -= *weight;
        }
        // 0x100254da discards a rejected entry and draws again.
        // The mesh-only test is 0x1001ff80, the one for a car as the enemy 0x100229f0.
        let allowed = match chosen {
            Mesh => mesh,
            Ram | Brave | MinMax => !walker,
            Gunner | Flee => true,
        };
        if allowed {
            return chosen;
        }
        match entry {
            Some(i) => weights[i] = 0,
            None => mesh_weight = 0,
        }
    }
}

pub(crate) fn attack_order(
    bot: &VehicleState,
    enemy: &VehicleState,
    profile: Option<i32>,
    forced: bool,
    now: f32,
    rng: &mut u32,
) -> Option<AttackTactic> {
    if forced {
        if let Some(current) = bot.bot_tactic.filter(|t| t.forced && t.target == enemy.id) {
            return Some(current);
        }
        // TACTIC_RAM_ONLY (0x10248320) has no time-up event.
        return Some(AttackTactic {
            target: enemy.id,
            profile: 4,
            forced: true,
            kind: Tactic::Ram,
            until: f32::INFINITY,
            escape_from: None,
            mesh_drive: MeshDrive::Direct,
            last_pedal: 0.,
            handler: Handler::Base,
            reverse: None,
        });
    }
    let profile = profile.unwrap_or(4);
    // Command entry calls 0x100253e0 twice. 0x10024bda overwrites
    // the first choice with the result of 0x10024990. Time-up calls
    // it only once (0x10024cf5).
    if (0..5).contains(&profile)
        && !bot
            .bot_tactic
            .is_some_and(|t| !t.forced && t.target == enemy.id && t.profile == profile as usize)
    {
        let mesh = bot.bot_nav_triangle.is_some();
        choose_tactic(profile as usize, mesh, enemy.on_foot, None, rng);
    }
    attack_tactic(bot, enemy, profile, now, rng)
}

pub(crate) fn attack_tactic(
    bot: &VehicleState,
    enemy: &VehicleState,
    profile: i32,
    now: f32,
    rng: &mut u32,
) -> Option<AttackTactic> {
    let profile = usize::try_from(profile).ok().filter(|&p| p < 5)?;
    let current = bot
        .bot_tactic
        .filter(|t| !t.forced && t.target == enemy.id && t.profile == profile);
    // Mesh stores a deadline but its +0xe0 event count is zero.
    if current.is_some_and(|t| {
        t.kind == Tactic::Mesh || t.reversing() || t.handler != Handler::Base || now <= t.until
    }) {
        return current;
    }
    let mesh = bot.bot_nav_triangle.is_some();
    let kind = choose_tactic(profile, mesh, enemy.on_foot, current.map(|t| t.kind), rng);
    // 0x10022626 rolls for the target at +0x15c, which the order itself puts back (0x10024e8a).
    if kind == Tactic::Flee {
        crt_draw(rng);
    }
    let duration = match kind {
        Tactic::MinMax => 16.,
        Tactic::Ram => 7.,
        Tactic::Brave => 8. + (crt_draw(rng) % 16) as f32,
        Tactic::Gunner => 12. + (crt_draw(rng) % 12) as f32,
        // 0x10022656 jumps over the 0.5 second branch.
        Tactic::Flee => 8. + (crt_draw(rng) % (3 * (profile as u32 + 1))) as f32,
        Tactic::Mesh => 14. + (crt_draw(rng) % 4) as f32,
    };
    Some(AttackTactic {
        target: enemy.id,
        profile,
        until: now + duration,
        forced: false,
        escape_from: None,
        mesh_drive: MeshDrive::Direct,
        last_pedal: 0.,
        handler: Handler::Base,
        reverse: None,
        kind,
    })
}

// 0x1001fbdd..fc16. Each character is the action number for a pair
// of 45-degree sectors (own bearing first, reciprocal bearing second).
// Only the four reachable terrain matrices are represented here.
const MANEUVERS: [[&[u8; 64]; 5]; 4] = [
    [
        b"5555555555455555334444443222200073224001122200001444444155555545",
        b"5555555555455555334444442222200072224000022200001444444155555545",
        b"5555555555445555334444442244400072224000022244401444444155555445",
        b"5555555555445555334444443322420172224000130000011444444155555445",
        b"5555555555445555334444442222222232224000000000001444444155555445",
    ],
    [
        b"71866683aa4886633388888822888000732280010222888018888881a166668a",
        b"71866680aa8666633388888822888800732280010228888018886681a166668a",
        b"71666663aa8666633388888822444400732444010224444014446641a166664a",
        b"71566653aa5556633344444422444400732444010224444014446641a166665a",
        b"5555555555555555334444442244440073244401022444401444444155555555",
    ],
    [
        b"886666888a4886683388888822888000732280010222888018888881a166888a",
        b"8886668888866668338888882288880072228000022888801888668188666688",
        b"6666666666866666224444442244440072244400022444400444664066666646",
        b"6656665666565666224444442244440072244401022444400444664066665656",
        b"5555555555555555224444442244440072244400022444400444444055555555",
    ],
    [
        b"7000722200000000111111111111111173337111333333333333333333333333",
        b"7000722200000000111111111111111173337111333333333333333333333333",
        b"7000722200000000111111111111111173337111333333333333333333333333",
        b"5566666555446655334444443322420172224000130000011444444155566445",
        b"5555555555446555334444442222222232224000000000001444444155556445",
    ],
];

fn sector(yaw: f32, bearing: f32) -> usize {
    use std::f32::consts::{FRAC_PI_4, FRAC_PI_8, TAU};
    let delta = bearing - yaw;
    let angle = if delta < 0. { delta + TAU } else { delta };
    ((angle + FRAC_PI_8) / FRAC_PI_4).floor() as usize & 7
}

fn bearing(v: Vec3) -> f32 {
    crate::vehicle::heading_angle(v.x, v.z)
}

// 0x1001dfb5..0x1001e273. Both prediction paths include a 90 ms
// offset. The turning path transforms a local point about the turn centre.
fn predict(enemy: &VehicleState, time: f32) -> Vec3 {
    let yaw_rate = (enemy.rotation.inverse() * enemy.angular_velocity).y;
    let t = time + 0.09;
    if yaw_rate.abs() < 0.05 {
        return enemy.position + enemy.velocity * t;
    }
    let direction = if enemy.reverse_direction { -1. } else { 1. };
    let side = -yaw_rate.signum() * direction;
    let radius = enemy.velocity.length() / yaw_rate.abs();
    let angle = side * (yaw_rate * t - std::f32::consts::FRAC_PI_2);
    let (sin, cos) = f64::from(angle).sin_cos();
    let local = Vec3::new(sin as f32, 0., cos as f32) * radius;
    let centre = (enemy.rotation * Vec3::X).with_y(0.) * (radius * side);
    enemy.position + centre + enemy.rotation * local
}

// CAR +0x170 is a navigation triangle, independent of wheel support.
// 0x10061eb8 reuses the previous triangle, falling back to an XZ lookup
// (0x10017730). Use the AIM nearest-triangle index as the search seed.
pub(crate) fn nav_triangle(world: &SimWorld, pos: Vec3, previous: Option<usize>) -> Option<usize> {
    let nav = world.nav_mesh.as_ref()?;
    let contains = |&i: &usize| {
        let Some(tri) = nav.tris.get(i) else {
            return false;
        };
        let [a, b, c] = tri
            .verts
            .map(|v| Vec3::from_array(nav.vertices[v as usize]) - pos);
        let sides = [a.cross(b).y, b.cross(c).y, c.cross(a).y];
        sides.iter().any(|&v| v != 0.)
            && (sides.iter().all(|&v| v >= 0.) || sides.iter().all(|&v| v <= 0.))
    };
    if let Some(i) = previous.filter(contains) {
        return Some(i);
    }
    let seed = nav.find_nearest_tri(pos.to_array())?;
    if contains(&seed) {
        return Some(seed);
    }
    // 0x10017a20 goes by X and Z alone: the mesh of m03 lies metres under the ground.
    let gap = |i: usize| (nav.tris[i].centroid[1] - pos.y).abs();
    nav.tris_near(pos.x, pos.z)
        .filter(contains)
        .min_by(|&a, &b| gap(a).total_cmp(&gap(b)))
}

// The reachable stack for these records is a base tactic, one of the
// handlers below (search can push follow), and at most one reverse.
// 0x10023020 is a false stub, so follow cannot push avoidance.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) enum Handler {
    #[default]
    Base,
    Search {
        following: bool,
    },
    Avoid {
        yaw: f32,
        side: f32,
        probes: Probes,
    },
}

fn too_far(bot: &VehicleState, enemy: &VehicleState, entering: bool) -> bool {
    // 0x10021ee0 / 0x10021ff0 enter. 0x10022230 ignores height on exit.
    let delta = enemy.position - bot.position;
    let mesh = bot.bot_nav_triangle.is_some();
    (entering && !mesh && delta.y.abs() > 30.)
        || delta.with_y(0.).length() > if mesh { 90. } else { 180. }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Probes {
    reach: f32,
    left: f32,
    right: f32,
}

// 0x100eb4af..0x100eb4f5 and 0x100eb8e0. Height is tested
// before inflation. A negative entry distance is not a contact.
pub(crate) fn probe_distance(
    start: Vec3,
    direction: Vec3,
    center: Vec3,
    radius: f32,
    limit: f32,
) -> Option<f32> {
    let offset = center - start;
    if f64::from(offset.y.abs()) >= 1.2 * f64::from(radius) {
        return None;
    }
    let flat = offset.with_y(0.);
    let projected = flat.dot(direction);
    let square = (radius + 1.).powi(2) - (flat.length_squared() - projected * projected);
    if projected < 0. || square <= 0. {
        return None;
    }
    let hit = (f64::from(projected) - crate::retail_recip_sqrt(f64::from(square))) as f32;
    (hit >= 0. && hit < limit).then_some(hit)
}

fn obstacles(
    bot: &VehicleState,
    enemy: &VehicleState,
    world: &SimWorld,
    cars: &[VehicleState],
) -> Option<Probes> {
    // Controller +0x50 defaults on (0x10026155). Mode 3 casts from
    // either side of the nose along the flattened forward vector.
    let reach = bot.velocity.length() * 0.35 + 5.;
    let nose = bot.position + bot.forward() * 1.4;
    let direction = bot.forward().with_y(0.).normalize_or_zero() * f32::from_bits(0x3f7f_fffe);
    let delta = direction * reach;
    let mut blocked = false;
    let mut cast = |start: Vec3| {
        // These casts originate at chassis base height. A weapon ray
        // would report the supporting terrain itself as an obstacle.
        let mut first = world
            .probe_fraction(start, start + delta)
            .map(|f| (f * reach, true));
        for car in cars {
            // Wrecks have already left the +0x78 list (0x1006844f).
            if car.id == bot.id || !car.is_active() {
                continue;
            }
            let distance = first.map_or(reach, |h| h.0);
            if let Some(hit) = probe_distance(
                start,
                direction,
                car.hull_center(),
                car.spec.bounding_radius,
                distance,
            ) {
                first = Some((hit, car.id != enemy.id));
            }
        }
        if let Some((distance, obstacle)) = first {
            // The second hit writes the result again, even for the target.
            blocked = obstacle;
            distance
        } else {
            reach
        }
    };
    let offset = bot.right() * 1.1;
    let right = cast(nose + offset);
    let left = cast(nose - offset);
    blocked.then_some(Probes { reach, left, right })
}

fn cruise_speed(bot: &VehicleState) -> f32 {
    let wheels = &bot.spec.wheel_offsets;
    (crate::vehicle::GRAVITY * 0.8 * 4. * 2. * wheels[0].distance(wheels[2])).sqrt()
}

pub(crate) fn mesh_speed(
    bot: &VehicleState,
    enemy: &VehicleState,
    turn: f32,
    straight: f32,
) -> f32 {
    // 0x1001d7a4..0x1001d9ab. The mode follows 3D separation.
    let threshold = if bot.position.distance_squared(enemy.position) < 8100. {
        0.6
    } else {
        0.4
    };
    if turn.abs() > threshold {
        cruise_speed(bot)
    } else {
        straight
    }
}

impl AttackTactic {
    #[cfg(test)]
    pub(crate) fn profile(&self) -> usize {
        self.profile
    }

    pub(crate) fn reversing(&self) -> bool {
        self.reverse.is_some()
    }

    // 0x10024c89..0x10024d3e repeatedly tests the exposed parent in
    // this pass. Only an exposed root may consume a weighted draw.
    pub(crate) fn pop_interrupts(
        &mut self,
        bot: &VehicleState,
        enemy: &VehicleState,
        world: &SimWorld,
        cars: &[VehicleState],
        now: f32,
    ) {
        if let Some((until, _)) = self.reverse {
            if now <= until {
                return;
            }
            self.reverse = None;
        }
        match self.handler {
            Handler::Avoid { yaw, side, .. } => {
                self.handler = obstacles(bot, enemy, world, cars)
                    .map_or(Handler::Base, |probes| Handler::Avoid { yaw, side, probes });
            }
            Handler::Search { following } => {
                // termTF is first on both records. The remaining path
                // represents +0xac - +0xa8. A failed search or a changed
                // goal invalidates the cached request (termSrch).
                let stale = bot
                    .bot_path
                    .last()
                    .is_some_and(|end| end.distance_squared(enemy.position) > 18. * 18.);
                if !too_far(bot, enemy, false)
                    || stale
                    || (bot.bot_path.is_empty() && bot.bot_path_timer > 0.)
                {
                    self.handler = Handler::Base;
                } else if following && bot.bot_path.is_empty() {
                    self.handler = Handler::Search { following: false };
                }
            }
            _ => {}
        }
    }

    pub(crate) fn path_goal(&self, bot: &VehicleState, enemy: &VehicleState) -> Vec3 {
        if self.kind == Tactic::Mesh && self.escape_from.is_some() {
            // Preserve the request while the evade child is following.
            // Re-projecting from the moving car would prevent wrap.
            if self.mesh_drive == MeshDrive::Follow
                && let Some(&goal) = bot.bot_path.last()
            {
                return goal;
            }
            bot.position + (bot.position - enemy.position).normalize_or_zero() * 70.
        } else {
            enemy.position
        }
    }

    // 0x10024d87 calls drive before trying each ordered interrupt. On
    // entry the interrupt also drives immediately, with no tactic redraw.
    pub(crate) fn interrupt(
        &mut self,
        bot: &VehicleState,
        enemy: &VehicleState,
        world: &SimWorld,
        cars: &[VehicleState],
        now: f32,
        input: &mut VehicleInput,
    ) {
        if let Some((_, turn)) = self.reverse {
            // The entry handler writes the bank once. 0x100203e0 and
            // 0x10020580 only command the pedal on subsequent frames.
            input.steer = turn;
            smooth_steering(bot, input, crate::FIXED_DT);
            set_pedal(input, -speed_pedal(bot.velocity.length(), 10.));
            return;
        }
        if self.handler == Handler::Base {
            if self.kind == Tactic::Mesh && self.mesh_drive == MeshDrive::Searching {
                return;
            }
            self.advance(bot, enemy);
            if let Some(normal) = stall_normal(bot, *input, world, cars) {
                self.start_reverse(bot, now, input, normal);
                return;
            }
            if self.kind == Tactic::Mesh {
                return;
            }
            let far = self.kind != Tactic::Flee && too_far(bot, enemy, true);
            if far && self.kind != Tactic::Gunner {
                self.handler = Handler::Search { following: false };
            } else if let Some(p) = obstacles(bot, enemy, world, cars) {
                self.handler = Handler::Avoid {
                    yaw: bot.yaw,
                    probes: p,
                    side: if p.left < p.right { 1. } else { -1. },
                };
            } else if far {
                self.handler = Handler::Search { following: false };
            }
        }
        match &mut self.handler {
            Handler::Search { following } => {
                *following = !bot.bot_path.is_empty();
                let turn = bot
                    .bot_path
                    .first()
                    .map_or(0., |&goal| turn_to(bot, bearing(goal - bot.position)));
                input.steer = write_turn(bot, turn);
                // +0x84 is set to 25 by 0x100221aa. The search
                // fallback (0x1001c00a) uses a quarter of cruise.
                let speed = if !*following {
                    cruise_speed(bot) * 0.25
                } else if bot.bot_nav_triangle.is_some() {
                    mesh_speed(bot, enemy, input.steer, 25.)
                } else if input.steer > 0.45 {
                    cruise_speed(bot)
                } else {
                    25.
                };
                set_pedal(input, speed_pedal(bot.velocity.length(), speed));
            }
            Handler::Avoid {
                yaw,
                side,
                probes: p,
            } => {
                // 0x100213ee..0x10021554 latches the initial heading
                // and requires a 30 cm advantage before switching sides.
                if f64::from(p.left) + f64::from(0.3_f32) < f64::from(p.right) {
                    *side = 1.;
                } else if f64::from(p.right) + f64::from(0.3_f32) < f64::from(p.left) {
                    *side = -1.;
                }
                let hit = if *side > 0. { p.left } else { p.right };
                let angle = ((1. + p.reach - hit) * 0.2).min(1.1);
                input.steer = write_turn(bot, turn_to(bot, *yaw - *side * angle));
                set_pedal(input, speed_pedal(bot.velocity.length(), 6.));
                if let Some(normal) = stall_normal(bot, *input, world, cars) {
                    self.start_reverse(bot, now, input, normal);
                }
            }
            Handler::Base => {}
        }
    }

    fn start_reverse(
        &mut self,
        bot: &VehicleState,
        now: f32,
        input: &mut VehicleInput,
        normal: Vec3,
    ) {
        // Handler 31 compares normal yaw to chassis yaw. Handler 30
        // reads the bank on mesh and the absolute path yaw off mesh.
        let turn = if self.kind != Tactic::Mesh {
            relative_bearing(bot.forward(), normal)
        } else if bot.bot_nav_triangle.is_some() {
            input.steer
        } else {
            path_aim(bot, 11.).map_or(0., |p| bearing(p - bot.position))
        };
        // 0x1002024a and 0x10020551 set distinct absolute deadlines.
        let duration = if self.kind == Tactic::Mesh { 1.1 } else { 1.2 };
        let target = if turn > 0. { -0.9999 } else { 0.9999 };
        self.reverse = Some((now + duration, target));
        input.steer = write_turn(bot, target);
        input.steer_is_analog = true;
        set_pedal(input, -speed_pedal(bot.velocity.length(), 10.));
    }
}

fn turn_to(bot: &VehicleState, yaw: f32) -> f32 {
    let angle = (bot.yaw - yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    tactical_turn(angle, crate::FIXED_DT)
}

fn set_pedal(input: &mut VehicleInput, pedal: f32) {
    input.throttle = pedal.max(0.);
    input.brake = (-pedal).max(0.);
    input.handbrake = false;
}

impl AttackTactic {
    // HANDLE_MIN_MAX_MESH_ATTACK (+0x58 at 0x1024dc60). The first
    // obstructed decision sets +0x16c to 2 without writing either control.
    pub(crate) fn check_mesh(
        &mut self,
        bot: &VehicleState,
        enemy: &VehicleState,
        world: &SimWorld,
        cars: &[VehicleState],
    ) {
        if self.reversing() {
            return;
        }
        if self.kind != Tactic::Mesh {
            return;
        }
        // The parent validates target +0x170 before either search.
        // A failed search keeps driving the parent, with no child.
        if world.nav_mesh.is_some() && nav_triangle(world, enemy.position, None).is_none() {
            self.mesh_drive = MeshDrive::Searching;
            return;
        }
        if self.escape_from.is_some() {
            self.mesh_drive = if bot.bot_path.is_empty() {
                MeshDrive::Searching
            } else {
                MeshDrive::Follow
            };
            return;
        }
        let lift = Vec3::Y * 0.8;
        let clear = crate::weapons::weapon_ray(
            world,
            cars,
            bot.id,
            bot.position + lift,
            enemy.position + lift,
        )
        .is_none_or(|(_, i)| i.is_some_and(|i| cars[i].id == enemy.id));
        self.mesh_drive = if clear {
            MeshDrive::Direct
        } else if self.mesh_drive == MeshDrive::Direct {
            MeshDrive::Hold
        } else if bot.bot_path.is_empty() {
            MeshDrive::Searching
        } else {
            MeshDrive::Follow
        };
    }

    pub(crate) fn remember_pedal(&mut self, input: VehicleInput) {
        self.last_pedal = input.throttle - input.brake;
    }

    // The switch affects the next command. MinMax uses horizontal
    // distance and also limits how far it drives from the turn point.
    pub(crate) fn advance(&mut self, bot: &VehicleState, enemy: &VehicleState) {
        let offset = enemy.position - bot.position;
        match self.kind {
            Tactic::MinMax => {
                let d2 = offset.with_y(0.).length_squared();
                if let Some(origin) = self.escape_from {
                    if d2 > 4900. || (bot.position - origin).with_y(0.).length_squared() > 150. {
                        self.escape_from = None;
                    }
                } else if d2 < 225. {
                    self.escape_from = Some(bot.position);
                }
            }
            Tactic::Mesh => {
                // The AIM adapter supplies one request waypoint. Reaching
                // it wraps +0xa0 and sets +0x9a (0x1001abbf..1ac0c).
                let wrapped = self.mesh_drive == MeshDrive::Follow
                    && bot.bot_path.last().is_some_and(|end| {
                        (*end - bot.position).with_y(0.).length_squared() < 900.
                    });
                // Attack tests termFllw (+0x98) before range. Preserve
                // the current child selection on either exit.
                // Evade tests +0x9a first too (0x1001d55a), and far out every way counts as
                // finished. There the original's script gives a new order; here 70 m does it.
                let away = self.escape_from.is_some() && offset.length_squared() > 4900.;
                if wrapped && !away {
                    self.mesh_drive = MeshDrive::Reenter;
                } else if self.escape_from.is_none() && offset.length_squared() < 324. {
                    self.escape_from = Some(bot.position);
                    self.mesh_drive = MeshDrive::Reenter;
                } else if away {
                    self.escape_from = None;
                    self.mesh_drive = MeshDrive::Reenter;
                }
            }
            _ => {}
        }
    }

    pub(crate) fn drive(&self, bot: &VehicleState, enemy: &VehicleState) -> (Vec3, f32) {
        use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};
        let delta = enemy.position - bot.position;
        let distance = delta.with_y(0.).length();
        let speed = enemy.velocity.length();
        // CAR +0x154 returns +0x2e0. 0x1006a369..3c9 uses twice the
        // wheelbase and four unit loads at 0.8 g.
        let cruise = cruise_speed(bot);
        let full = 1000.;
        let relative = bot.velocity - enemy.velocity;
        let time = if relative.length_squared() < 0.01 {
            5.
        } else {
            (delta.dot(relative) / relative.length_squared()).clamp(0.01, 5.)
        };
        let lead = predict(enemy, time) - bot.position;
        let matrix = match self.kind {
            Tactic::Ram => 0,
            Tactic::Gunner => 1,
            Tactic::Brave => 2,
            Tactic::Flee => 3,
            Tactic::MinMax | Tactic::Mesh if self.escape_from.is_some() => {
                return (bot.position - delta, full);
            }
            Tactic::MinMax => {
                return (
                    bot.position + lead,
                    if (25.0..=60.).contains(&distance) {
                        full
                    } else {
                        cruise
                    },
                );
            }
            Tactic::Mesh => return (enemy.position, full),
        };
        let band = [9., 24., 60., 200.].partition_point(|&edge| distance >= edge);
        let own = sector(bot.yaw, bearing(delta));
        // 0x1001fb51 calls +0x150 on the target. The two-wheel skid
        // aggregate (+0x19c & 2) substitutes sector four only here.
        let other = if enemy.skidding {
            4
        } else {
            sector(enemy.yaw, bearing(-delta))
        };
        let action = MANEUVERS[matrix][band][8 * own + other];
        let turn = |angle| bot.position + heading(bot.yaw + angle) * 25.;
        let error = |v: Vec3, yaw: f32| {
            let angle = bearing(v) - yaw;
            if angle > std::f32::consts::PI {
                angle - std::f32::consts::TAU
            } else if angle < -std::f32::consts::PI {
                angle + std::f32::consts::TAU
            } else {
                angle
            }
        };
        match action {
            b'0' | b'1' => (turn(-FRAC_PI_4), if action == b'0' { cruise } else { full }),
            b'2' | b'3' => (turn(FRAC_PI_4), if action == b'2' { cruise } else { full }),
            b'5' => (bot.position + lead, full),
            b'6' => {
                // 0x1001edc0 / 0x1001f1e0, velocity required to close
                // after allowing 25 m/s for the shot.
                let t = (delta.length() / (speed + 25.)).clamp(0.4, 1.75);
                let required = (predict(enemy, t) - bot.position) / t;
                let length = required.length();
                let scale = if length > 25. {
                    1. - 25. / length
                } else if length < 1e-5 {
                    1000.
                } else {
                    0.9 * speed / length
                };
                let adjusted = required * scale;
                let v = if adjusted.dot(enemy.velocity) > 0. {
                    adjusted
                } else {
                    required
                };
                let aim = if v.with_y(0.).length_squared() > 0. {
                    v
                } else {
                    heading(bot.yaw)
                };
                let goal = if speed < 1. {
                    if error(aim, bot.yaw).abs() < 0.14 {
                        ((distance - 60.) * 0.2).max(3.)
                    } else {
                        cruise
                    }
                } else if bot.steer_axis.abs() > 0.4 {
                    cruise
                } else {
                    2. + v.length()
                };
                (bot.position + aim, goal)
            }
            b'7' => {
                let opposite = error(-delta, enemy.yaw);
                let left = if error(delta, bot.yaw).abs() < FRAC_PI_2 {
                    opposite > 0.
                } else {
                    opposite < 0.
                };
                (turn(if left { -FRAC_PI_4 } else { FRAC_PI_4 }), full)
            }
            b'a' => (turn(0.), full),
            b'4' | b'8' => {
                // 0x1001e5d9..823 subtracts 20 m before applying the
                // pursuit law. 0x1001f52a overrides close aligned shots.
                let gap = (lead.length() - 20.).max(0.);
                let goal = if action == b'8' && distance < 24. && error(delta, bot.yaw).abs() < 0.15
                {
                    3.
                } else if error(lead, bot.yaw).abs() >= 0.1 {
                    if speed < 1. || gap >= 100. {
                        cruise
                    } else if bot.forward().dot(enemy.forward()) > 0.7
                        && lead.dot(bot.forward()) < 0.
                    {
                        0.75 * speed + 2.
                    } else {
                        (speed - 5.).max(2.)
                    }
                } else if speed < 1. {
                    ((gap - 1.) * 0.5).max(3.)
                } else if gap > 150. {
                    full
                } else if gap < 1. {
                    speed * 0.5 + 2.
                } else if gap > 50. {
                    speed + ((gap - 2.) * 0.7).max(2.)
                } else {
                    speed + (gap - 1.).max(2.) * 0.4
                };
                (bot.position + lead, goal)
            }
            _ => unreachable!(),
        }
    }
}

// 0x101c8df0 computes the time of closest approach along the actual
// bore. It does not rotate a fixed weapon to intercept the target.
fn shot_passes(delta: Vec3, relative: Vec3, error: f32, top_turret: bool) -> bool {
    let speed_sq = relative.length_squared();
    if speed_sq < 0.01 {
        return false;
    }
    let time = (delta.dot(relative) / speed_sq + error).max(0.);
    let range_sq = delta.x * delta.x + delta.z * delta.z;
    // 0x1005c140 assigns mount 2 to Top_Turret. 0x101c32c2
    // selects its special radius even if the model has no rotating GN.
    let radius = if top_turret {
        if range_sq < 10_000. { 100. } else { 3. }
    } else if range_sq < 144. {
        3.
    } else if range_sq < 625. {
        6.
    } else {
        10.
    };
    time < 4. && (delta - relative * time).length() < radius
}

fn gun_trigger(
    bot: &VehicleState,
    enemy: &VehicleState,
    slot: &WeaponSlot,
    world: &SimWorld,
    rng: &mut u32,
    skill: f32,
) -> Option<Vec3> {
    // 0x101c2ea6 measures from the firing node, not from where the gun is bolted on.
    let origin = slot.muzzle(bot, slot.bore(bot), world);
    let velocity = bot.velocity + slot.bore(bot) * slot.bullet_velocity;
    let top_turret = crate::mount_group(&slot.mount).eq_ignore_ascii_case("Top_Turret");
    // 0x100268a2 supplies 0.2 for the vehicle controller's rate.
    gun_decides(
        enemy.position - origin,
        velocity - enemy.velocity,
        [0.2, skill],
        top_turret,
        rng,
    )
    .then_some(origin)
}

/// 0x101c2d80: whether a gun whose shot would pass its target pulls the trigger now.
pub(crate) fn gun_decides(
    delta: Vec3,
    relative: Vec3,
    [rate, skill]: [f32; 2],
    top_turret: bool,
    rng: &mut u32,
) -> bool {
    let draws = gun_draw(rng) + gun_draw(rng) + gun_draw(rng);
    if draws as f32 > rate * 500. + 300. {
        return false;
    }
    let error = (gun_draw(rng) as f32 - 500.) * ((1. - skill) * 1.1) * 0.0005;
    shot_passes(delta, relative, error, top_turret)
}

/// How readily a laser opens up on its own (0x10279a10, 0x10279a28, 0x102799f8).
pub(crate) struct LaserNerve {
    seconds: f32,
    charge: f32,
    miss: f32,
}

impl LaserNerve {
    /// Both settings run from 0.2 to 1. A driver has rate 0.2 and skill 1.
    pub(crate) fn new(rate: f32, skill: f32) -> Self {
        let row = |setting: f32| (setting * 5. - 1.).round().clamp(0., 4.) as usize;
        Self {
            seconds: [0.5, 0.8, 1.1, 1.4, 1.7][row(rate)],
            charge: [1.5, 1.3, 1.1, 1., 0.9][row(rate)],
            miss: [4.25, 4., 3.5, 3., 2.75][row(skill)],
        }
    }
}

// 0x101a54f0..5724.
pub(crate) fn laser_burst(
    nerve: &LaserNerve,
    muzzle: Vec3,
    bore: Vec3,
    target: Vec3,
    slot: &WeaponSlot,
    rng: &mut u32,
) -> Option<f32> {
    let draw = f32::from(crate::vehicle::retail_draw(rng) & 0x7fff);
    if draw * nerve.charge * slot.max_ammo as f32 / 33000. > slot.ammo as f32 + slot.recharge_accum
    {
        return None;
    }
    let delta = target + Vec3::Y * 0.6 - muzzle;
    let d2 = delta.length_squared();
    let along = delta.dot(bore);
    if d2 > 22500. || along < 0. || d2 - along * along > nerve.miss * nerve.miss {
        return None;
    }
    let jitter = f32::from(crate::vehicle::retail_draw(rng) as i16) * 0.3 / 33000.;
    Some(nerve.seconds + jitter)
}

// 0x101abe55..101ac149. Either root in [0,1] arms the next
// decision, including a jet exiting the sphere from inside it.
fn flame_crossing(tip: Vec3, enemy: &VehicleState) -> bool {
    let delta = tip - enemy.position;
    // 0x10185813 copies the filtered tip to history before returning.
    // Between effect callbacks the two fields are identical.
    let relative = -enemy.velocity;
    let a = relative.length_squared();
    let b = 2. * delta.dot(relative);
    let c = delta.length_squared() - 25.;
    let disc = b * b - 4. * a * c;
    if a == 0. || disc < 0. {
        return false;
    }
    let root = disc.sqrt();
    let scale = 0.5 / a;
    [(-b + root) * scale, (-b - root) * scale]
        .into_iter()
        .any(|t| (0. ..=1.).contains(&t))
}

impl SimSession {
    pub(super) fn fire_bot_weapons(
        &mut self,
        vi: usize,
        enemy: &VehicleState,
        input: VehicleInput,
        locked: bool,
    ) {
        // 0x10026690..0x1002672c gates the entire inventory before
        // the first trial, including a weapon with a live burst.
        if !self.vehicles[vi].seeker_powered() || !enemy.is_active() {
            return;
        }
        let offset = enemy.position - self.vehicles[vi].position;
        let fire_dot = match self.ai_skill {
            AiSkill::Easy => 0.94,
            AiSkill::Medium => 0.88,
            AiSkill::Hard => 0.80,
        };

        let bursts = &mut self.vehicles[vi].bot_weapon_bursts;
        bursts.resize(self.vehicle_weapons[vi].len(), 0.);
        for index in 0..self.vehicle_weapons[vi].len() {
            let bot = &self.vehicles[vi];
            let slot = &self.vehicle_weapons[vi][index];
            // 0x10026845 looks at neither ammo nor cooldown: a gun goes on testing its aim, and a
            // burst can start before the last round's wait is over.
            let gun = matches!(
                slot.class,
                WeaponClass::Slug
                    | WeaponClass::Cannon
                    | WeaponClass::Rocket
                    | WeaponClass::KarpoonChip
                    | WeaponClass::KarpoonHavik
                    | WeaponClass::KarpoonMagma
            );
            // 0x101a54f0: a live burst holds the laser's trigger even when it is empty, and only
            // letting go recharges it.
            let held = slot.class == WeaponClass::Laser
                && slot.cooldown <= 0.
                && bot.bot_weapon_bursts[index] > 0.;
            if !gun && !held && !usable(slot) {
                continue;
            }
            let dropper = matches!(
                slot.class,
                WeaponClass::DropperOil
                    | WeaponClass::DropperFire
                    | WeaponClass::DropperMine
                    | WeaponClass::DropperPopUpMine
                    | WeaponClass::DropperPaint
                    | WeaponClass::DropperSmoke
            );
            if dropper {
                let stream = matches!(
                    slot.class,
                    WeaponClass::DropperOil | WeaponClass::DropperFire
                );
                if !stream || bot.bot_weapon_bursts[index] <= 0. {
                    if !self.bot_dice_due {
                        continue;
                    }
                    if !drop_trigger(bot, enemy, slot, &mut self.effects_rng) {
                        continue;
                    }
                    if stream {
                        // +0x1fc bypasses pursuit checks for the rest of the burst.
                        self.vehicles[vi].bot_weapon_bursts[index] = 0.8;
                    }
                }
            } else if slot.class == WeaponClass::Mortar {
                let axis = slot.mortar_bore(bot);
                if !mortar_trigger(
                    slot.muzzle(bot, axis, &self.world),
                    slot.mortar_velocity(bot, axis),
                    enemy,
                ) {
                    continue;
                }
            } else if slot.class == WeaponClass::OrbitalUplink {
                if !uplink_trigger(offset, bot.velocity) {
                    continue;
                }
            } else if slot.class == WeaponClass::Laser {
                if bot.bot_weapon_bursts[index] <= 0. {
                    let bore = slot.bore(bot);
                    let Some(duration) = laser_burst(
                        &LaserNerve::new(0.2, 1.),
                        slot.muzzle(bot, bore, &self.world),
                        bore,
                        enemy.position,
                        slot,
                        &mut self.effects_rng,
                    ) else {
                        continue;
                    };
                    self.vehicles[vi].bot_weapon_bursts[index] += duration;
                }
            } else if slot.class == WeaponClass::Flame {
                let tip = self.emitters.flame_tip(slot, bot, &self.world);
                if bot.bot_weapon_bursts[index] <= 0. {
                    if tip.is_some_and(|tip| flame_crossing(tip, enemy)) {
                        self.vehicles[vi].bot_weapon_bursts[index] = 0.9;
                    }
                    // Both successful paths set the latch, then return false.
                    continue;
                }
            } else if gun {
                if bot.bot_weapon_bursts[index] <= 0. {
                    if !self.bot_dice_due {
                        continue;
                    }
                    // The controller's +0x1c profile defaults to skill 1
                    // at +0xc (0x100256fd), distinct from damage difficulty.
                    // +0xb4 decides first. +0xac then sets the trigger
                    // (0x100268b3..cc), independent of the drive bank.
                    let Some(mount) =
                        gun_trigger(bot, enemy, slot, &self.world, &mut self.ai_gun_rng, 1.)
                    else {
                        continue;
                    };
                    // 0x10026878 and 0x101c345c..0x101c34c7. Only the
                    // USER team checks a raised ray to the current target.
                    if self.player_team() == bot.team
                        && let Some((_, hit)) = crate::weapons::weapon_ray(
                            &self.world,
                            &self.vehicles,
                            bot.id,
                            mount + Vec3::Y,
                            enemy.position + Vec3::Y,
                        )
                        && hit.is_none_or(|i| self.vehicles[i].id != enemy.id)
                    {
                        continue;
                    }
                    if slot.class == WeaponClass::Slug {
                        // 0x101c34c7..0x101c34f5 latches only classes 1/2.
                        self.vehicles[vi].bot_weapon_bursts[index] = 1.3;
                    }
                }
                if !usable(&self.vehicle_weapons[vi][index]) {
                    continue;
                }
            } else if !slot.class.requires_lock()
                && (!input.fire
                    || offset.length_squared() > slot.max_range * slot.max_range
                    || slot.bore(bot).dot(offset) <= fire_dot * offset.length())
            {
                continue;
            }
            let bot = &self.vehicles[vi];
            // 0x101c29a0..2a46 checks complete lock, with no second
            // AI range, blast radius or trajectory veto.
            // All missile mounts see the same +0x1c. The constructor
            // separately requires matching +0x20 for guided flight.
            let slot_locked = locked && bot.bot_seeker == Some(slot.class);
            if slot.class.requires_lock() && (!locked || bot.bot_seeker.is_none()) {
                continue;
            }
            self.emitters.fire(
                &mut self.vehicle_weapons[vi][index],
                bot,
                Some(enemy),
                slot_locked,
                &self.world,
                &mut self.next_id,
                &mut self.projectiles,
                &mut self.hazards,
                &mut self.events,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vehicle::{RETAIL_SEED, VehiclePhysicsSpec};
    use glam::Quat;

    #[test]
    fn wave112_pedals_and_closest_approach_boundaries() {
        assert_eq!(speed_pedal(0., 0.4), 0.);
        assert_eq!(speed_pedal(0.4, 0.), 0.);
        assert_eq!(speed_pedal(11., 10.), -0.5);
        assert_eq!(speed_pedal(2., 10.), 0.9999);
        assert_eq!(tactical_turn(0.5, 0.009), 0.);
        assert_eq!(tactical_turn(-0.5, 0.01), -1.);
        for (range, radius) in [(10., 3.), (12., 6.), (25., 10.)] {
            let delta = Vec3::Z * range + Vec3::Y * radius;
            assert!(!shot_passes(delta, Vec3::Z * 10., 0., false));
            assert!(shot_passes(
                delta - Vec3::Y * 0.01,
                Vec3::Z * 10.,
                0.,
                false
            ));
        }
        assert!(!shot_passes(Vec3::Z * 40., Vec3::Z * 10., 0., false));
        assert!(shot_passes(Vec3::Z * 40., Vec3::Z * 10., -0.01, false));
        assert!(!shot_passes(Vec3::Z, Vec3::Z * 0.09, 0., false));
        assert!(!shot_passes(Vec3::Z * 10., -Vec3::Z * 10., 0., false));
    }

    fn somebody(id: u32) -> VehicleState {
        VehicleState::spawn(
            id,
            id as i32,
            "Somebody",
            true,
            false,
            VehiclePhysicsSpec::fallback_muscle(),
            Vec3::ZERO,
            Quat::IDENTITY,
        )
    }

    #[test]
    fn wave325_nobody_rams_a_walker() {
        let bot = somebody(1);
        let mut walker = somebody(2);
        let kinds = |enemy: &VehicleState| -> Vec<Tactic> {
            (0..200)
                .map(|seed| {
                    attack_tactic(&bot, enemy, 0, 0., &mut (seed * 7919))
                        .unwrap()
                        .kind
                })
                .collect()
        };
        assert!(kinds(&walker).contains(&Tactic::Ram));
        walker.on_foot = true;
        let seen = kinds(&walker);
        assert!(seen.contains(&Tactic::Gunner) && seen.contains(&Tactic::Flee));
        assert!(
            seen.iter()
                .all(|k| matches!(k, Tactic::Gunner | Tactic::Flee))
        );
    }

    #[test]
    fn wave325_every_driver_has_a_side_and_a_clock_of_its_own() {
        let mut bots = [somebody(1), somebody(3)];
        let mut rng = 5;
        let mut changes = [vec![], vec![]];
        for tick in 1..80 * 40 {
            let now = tick as f32 / 80.;
            for (bot, changes) in bots.iter_mut().zip(&mut changes) {
                let before = bot.bot_lane.1;
                if keeps_aside(bot, now, &mut rng) != before {
                    changes.push(now);
                }
            }
        }
        assert_ne!(changes[0], changes[1]);
        for pair in changes.iter().flat_map(|c| c.windows(2)) {
            assert!((2.0..5.1).contains(&(pair[1] - pair[0])), "{pair:?}");
        }
    }

    #[test]
    fn wave132_pursuit_and_relative_tip() {
        let mut bot = VehicleState::spawn(
            1,
            1,
            "Bot",
            true,
            false,
            VehiclePhysicsSpec::fallback_muscle(),
            Vec3::ZERO,
            Quat::IDENTITY,
        );
        let mut target = bot.clone();
        let mut slot = WeaponSlot::from_wdf(&Default::default(), "Back1");
        let mut decisions = Vec::new();
        for (class, minimum) in [
            (WeaponClass::DropperPaint, 3.),
            (WeaponClass::DropperOil, 7.),
            (WeaponClass::DropperFire, 7.),
            (WeaponClass::DropperMine, 8.),
        ] {
            slot.class = class;
            target.position = Vec3::new(0., 6., -20.);
            target.velocity = Vec3::Z * 3.999;
            bot.velocity = Vec3::Z * minimum;
            let mut rng = RETAIL_SEED;
            assert!(!drop_trigger(&bot, &target, &slot, &mut rng));
            assert_eq!(rng, RETAIL_SEED);
            target.velocity.z = 4.;
            assert!(drop_trigger(&bot, &target, &slot, &mut rng));
            target.position.y = 6.01;
            rng = RETAIL_SEED;
            assert!(!drop_trigger(&bot, &target, &slot, &mut rng));
            target.position.y = 0.;
            bot.velocity = -bot.velocity;
            rng = RETAIL_SEED;
            let reverse = drop_trigger(&bot, &target, &slot, &mut rng);
            assert_eq!(reverse, class == WeaponClass::DropperPaint);
            decisions.push((reverse, rng));
        }
        target.position = Vec3::Z * 10.;
        target.velocity = Vec3::ZERO;
        assert!(!flame_crossing(Vec3::ZERO, &target));
        target.velocity = -Vec3::Z * 4.99;
        assert!(!flame_crossing(Vec3::ZERO, &target));
        target.velocity = -Vec3::Z * 5.;
        assert!(flame_crossing(Vec3::ZERO, &target));
        assert!(flame_crossing(target.position, &target));
        assert!(flame_crossing(target.position + 5. * Vec3::X, &target));
        println!("MISSION w132 pursuit {decisions:?}");
    }

    #[test]
    fn wave110_drop_gate_draw_order_and_pursuit_width() {
        let mut bot = VehicleState::spawn(
            1,
            1,
            "Bot",
            true,
            false,
            VehiclePhysicsSpec::fallback_muscle(),
            Vec3::ZERO,
            Quat::IDENTITY,
        );
        let mut enemy = bot.clone();
        enemy.velocity = Vec3::Y * 4.;
        enemy.position = Vec3::new(6., 0., -20.);
        let mut slot = WeaponSlot::from_wdf(&Default::default(), "Back1");
        for (class, minimum) in [
            (WeaponClass::DropperPaint, 3.),
            (WeaponClass::DropperSmoke, 3.),
            (WeaponClass::DropperOil, 7.),
            (WeaponClass::DropperFire, 7.),
            (WeaponClass::DropperMine, 8.),
        ] {
            slot.class = class;
            let mut rng = RETAIL_SEED;
            bot.velocity = Vec3::Y * (minimum - 0.01);
            assert!(!drop_trigger(&bot, &enemy, &slot, &mut rng));
            assert_eq!(rng, RETAIL_SEED);
            bot.velocity = Vec3::Y * minimum;
            enemy.position.x = 6.;
            assert!(drop_trigger(&bot, &enemy, &slot, &mut rng));
            assert_eq!(rng & 0x7fff, 15226);
            enemy.position.x = 6.01;
            assert!(!drop_trigger(&bot, &enemy, &slot, &mut rng));
            enemy.position.x = 0.;
            enemy.rotation = Quat::from_rotation_y(std::f32::consts::PI);
            assert!(!drop_trigger(&bot, &enemy, &slot, &mut rng));
            enemy.rotation = Quat::IDENTITY;
        }
    }
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave129_evade_portals() {
    assert!(!evade_destination(Vec3::Y * 24., 2));
    assert!(evade_destination(Vec3::Y * 24.1, 2));
    assert!(!evade_destination(Vec3::X * 120., 0));
    assert!(evade_destination(Vec3::X * 120.1, 0));
    let edge = [Vec3::new(1., 0., 4.), Vec3::new(-1., 0., 4.)];
    assert!(crossed(edge, Vec3::Z * 4.));
    assert!(!crossed(edge, Vec3::Z * 5.));
    assert!(crossed([edge[1], edge[0]], Vec3::Z * 5.));
    let Some(sim) =
        crate::tests::load_test_session_mode("m01", crate::modes::GameMode::KillFest, false)
    else {
        return;
    };
    let nav = sim.world.nav_mesh.as_ref().unwrap();
    // Triangle 0 has just one successor. The same successor can
    // still be selected by the ordinary point-to-point search.
    assert!(mesh_route(nav, 0, 0, true, &mut None).is_none());
    assert_eq!(mesh_route(nav, 0, 1, false, &mut None).unwrap().0.len(), 1);
    let (path, goal) = mesh_route(nav, 1, 1, true, &mut None).unwrap();
    assert!(!path.is_empty());
    assert!(!crossed(path[0], Vec3::from_array(nav.tris[1].centroid)));
    let last = nav
        .tris
        .iter()
        .position(|tri| tri.centroid == goal.to_array())
        .unwrap();
    assert!(evade_destination(
        goal - Vec3::from_array(nav.tris[1].centroid),
        nav.tris[last].tri_flags
    ));
    println!("MISSION w129 escape {} {last}", path.len());
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave130_attack_search() {
    for (flags, expected) in [
        (0x38, (15., 3.)),
        (1, (1., 1.)),
        (9, (0.9, 0.95)),
        (0x19, (0.8, 0.9)),
        (0x39, (0.6, 0.8)),
    ] {
        assert_eq!(mesh_weights(flags), expected);
    }
    let Some(sim) = crate::tests::load_test_session_mode("m01", modes::GameMode::KillFest, false)
    else {
        return;
    };
    let mut nav = sim.world.nav_mesh.unwrap();
    // The only successor is accepted as a goal, but cannot be expanded.
    assert!(mesh_route(&nav, 0, 2, false, &mut None).is_none());
    let (route, _) = mesh_route(&nav, 1, 172, false, &mut None).unwrap();
    assert_eq!(route.len(), 18);
    let edge = route[0];
    assert!(!crossed(edge, Vec3::from_array(nav.tris[1].centroid)));
    println!(
        "MISSION w130 attack {} {:?}",
        route.len(),
        edge.map(|v| v.to_array().map(f32::to_bits))
    );

    // A synthetic fork keeps a high-cost goal in the open tree while
    // 201 cheaper candidates are removed. Height must not affect costs.
    nav.tris.truncate(203);
    for (i, tri) in nav.tris.iter_mut().enumerate() {
        tri.tri_flags = 1;
        tri.traversal_cost = 1.;
        tri.centroid = [i as f32, (i % 2) as f32 * 5000., 0.];
        for e in &mut tri.edges {
            e.neighbor_tri = -1;
        }
        if i < 201 {
            tri.edges[0].neighbor_tri = i as i32 + 1;
        }
    }
    nav.tris[0].edges[1].neighbor_tri = 202;
    let mut pending = None;
    assert!(mesh_route(&nav, 0, 202, false, &mut pending).is_none());
    let state = pending.as_ref().unwrap();
    assert_eq!(state.costs[201], 201.);
    assert_eq!(state.open.len(), 1);
    let (path, _) = mesh_route(&nav, 0, 202, false, &mut pending).unwrap();
    assert_eq!(path.len(), 1);
    assert!(pending.is_none());
    // Tie on cost and heuristic. Insert triangle 2 first, select 1.
    nav.tris[0].edges[0].neighbor_tri = 2;
    nav.tris[0].edges[1].neighbor_tri = 1;
    nav.tris[1].edges[0].neighbor_tri = 3;
    nav.tris[2].centroid = nav.tris[1].centroid;
    nav.tris[1].traversal_cost = 1.01;
    let first = nav.tris[0].edges[1];
    let expected = [first.v_start, first.v_end].map(|i| Vec3::from_array(nav.vertices[i as usize]));
    let (path, _) = mesh_route(&nav, 0, 3, false, &mut None).unwrap();
    assert_eq!(path[0], expected);
    nav.tris[1].traversal_cost = 1.01_f32.next_up();
    let (path, _) = mesh_route(&nav, 0, 3, false, &mut None).unwrap();
    assert_ne!(path[0], expected);
}

#[test]
fn wave130_reverse_bank_and_turret() {
    use crate::vehicle::{ChassisLocomotion, VehiclePhysicsSpec};
    let mut bot = VehicleState::spawn(
        2,
        2,
        "Bot",
        true,
        false,
        VehiclePhysicsSpec::fallback_muscle(),
        Vec3::ZERO,
        glam::Quat::IDENTITY,
    );
    let mut enemy = bot.clone();
    enemy.id = 1;
    enemy.team = 1;
    enemy.position = Vec3::Z * 45.;
    let world = SimWorld::from_arena(
        "test",
        &crate::MsaLevel::default(),
        crate::tests::flat_terrain(),
        &i82_vfs::MemoryOverlayProvider::new(),
    );
    for sign in [-1., 1.] {
        let mut tactic = attack_tactic(&bot, &enemy, 0, 0., &mut 13).unwrap();
        bot.steer_axis = 0.;
        let mut input = VehicleInput::default();
        tactic.start_reverse(&bot, 0., &mut input, Vec3::X * sign);
        let target = input.steer * 2.;
        assert_eq!(target.abs(), 0.9999);
        bot.steer_axis = input.steer;
        tactic.interrupt(&bot, &enemy, &world, &[], crate::FIXED_DT, &mut input);
        assert_eq!(
            input.steer,
            bot.steer_axis + (target - bot.steer_axis) / 16.
        );
        assert!(input.steer_is_analog && input.brake > 0.);
        println!("MISSION w130 bank {sign} {:08x}", input.steer.to_bits());
        input.steer = target;
        smooth_steering(&bot, &mut input, 0.3);
        assert_eq!(input.steer, target);
    }
    let mut slot = WeaponSlot::from_wdf(
        &i82_formats::ascii::WeaponDef {
            id: "Turreted_Heavy_Machine_Gun".into(),
            bullet_velocity: 150.,
            yaw_rate: Some(2.),
            ..Default::default()
        },
        "Top_Turret#1",
    );
    for class in [
        ChassisLocomotion::Wheeled,
        ChassisLocomotion::HoverAircraft,
        ChassisLocomotion::GiantRobot,
        ChassisLocomotion::TurretBunker,
    ] {
        bot.spec.locomotion = class;
        let mount = bot.spec.mount_local(&slot.mount, true);
        enemy.position = mount + Vec3::new(50., 0., 50.);
        let mut rng = 904946;
        assert!(gun_trigger(&bot, &enemy, &slot, &world, &mut rng, 1.).is_some());
        let mut fixed = slot.clone();
        fixed.mount = "Top".into();
        assert!(gun_trigger(&bot, &enemy, &fixed, &world, &mut 904946, 1.).is_none());
        println!("MISSION w130 turret {class:?} {rng}");
    }
    // t14's bunkers (setting 2 of 5) open up sooner, wider and longer than a driver.
    let mut laser = slot.clone();
    (laser.ammo, laser.max_ammo, laser.recharge_accum) = (140, 200, 0.);
    let aim = Vec3::new(3.5, -0.6, 60.);
    let burst = |nerve: LaserNerve, rng: u32| {
        laser_burst(&nerve, Vec3::ZERO, Vec3::Z, aim, &laser, &mut { rng })
    };
    let lucky = (0..).find(|r| burst(LaserNerve::new(0.4, 0.4), *r).is_some());
    let lucky = lucky.unwrap();
    assert!(burst(LaserNerve::new(0.4, 0.4), lucky).unwrap() > 0.49);
    assert!(burst(LaserNerve::new(0.4, 1.), lucky).is_none());
    // 0x101c2ea6: near the 12 m step in the allowed miss, the barrel's length decides.
    bot.spec.locomotion = ChassisLocomotion::Wheeled;
    let mut fixed = slot.clone();
    (fixed.mount, fixed.turreted) = ("Top".into(), false);
    let hull = bot.spec.muzzle_local_for_mount(&fixed.mount, false);
    enemy.position = bot.position + bot.rotation * (hull + Vec3::new(4., 0., 11.8));
    for (barrel, fires) in [(Vec3::ZERO, true), (Vec3::Z, false)] {
        fixed.barrel = Some(barrel.to_array());
        let shot = gun_trigger(&bot, &enemy, &fixed, &world, &mut 904946, 1.);
        assert_eq!(shot.is_some(), fires, "{barrel}");
    }
    let u = Vec3::Z * 150.;
    assert!(shot_passes(Vec3::X * 99.99, u, 0., true));
    assert!(!shot_passes(Vec3::X * 100., u, 0., true));
    assert!(!shot_passes(Vec3::Z * 100. + Vec3::Y * 3., u, 0., true));
    slot.turret_yaw = std::f32::consts::FRAC_PI_2;
    assert!(slot.bore(&bot).dot(Vec3::X) > 0.999);
}
