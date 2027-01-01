//! Per-mount state for weapons whose collision shape survives between updates.
use super::{AimPoint, Hazard, SimWorld, VehicleState, WeaponClass, WeaponSlot};
use crate::vehicle::{RETAIL_SEED, retail_draw};
use glam::Vec3;

#[derive(Clone)]
pub(crate) struct Emitters {
    pub(super) dt: f32,
    pub(super) gun_rng: u32,
    /// Laser and shots aim at different points of a car (`AimPoint`).
    pub(crate) aim_points: Vec<AimPoint>,
    jets: Vec<Jet>,
    flame_sights: Vec<(u32, String, Vec3, bool)>,
    trails: Vec<Trail>,
    paint: Vec<PaintStream>,
}

impl Default for Emitters {
    fn default() -> Self {
        Self {
            dt: crate::FIXED_DT,
            gun_rng: RETAIL_SEED,
            aim_points: vec![],
            jets: vec![],
            flame_sights: vec![],
            trails: vec![],
            paint: vec![],
        }
    }
}

pub(super) struct StripRows<'a> {
    pub centers: Vec<Vec3>,
    pub first_id: u64,
    pub life: f32,
    pub previous: Option<&'a Hazard>,
}

impl Emitters {
    // Vehicle IDs are reused on replacement. Drop only attached writers,
    // leaving previously deployed patches and projectiles in the world.
    pub(crate) fn retire_mounts(&mut self, owner: u32) {
        self.flame_sights.retain(|s| s.0 != owner);
        self.trails.retain(|t| t.owner != owner);
        self.paint.retain(|p| p.owner != owner);
        self.jets.retain(|jet| jet.owner != owner);
    }

    pub(crate) fn begin_tick(&mut self, dt: f32) {
        self.dt = dt;
        self.aim_points.clear();
        // Never differentiate across a gap in the controller samples.
        self.flame_sights
            .retain_mut(|(_, _, _, sampled)| std::mem::take(sampled));
        // Releasing the trigger drops the writer's reference. The actual
        // patches remain in the world until their own clock expires.
        self.trails.retain_mut(|t| std::mem::take(&mut t.held));
        self.paint.retain_mut(|p| std::mem::take(&mut p.held));
        self.jets.retain_mut(|jet| {
            jet.hit = None;
            if jet.shot.take().is_none() {
                jet.phase = 0.;
                jet.advance(dt, false, 1.);
            }
            !jet.particles.is_empty()
        });
    }

    // 0x101bb8ee..0x101bb9fb. Reset the phase on a fresh press and
    // emit as long as the accumulator is strictly negative.
    pub(super) fn paint_emissions(&mut self, owner: u32, mount: &str) -> usize {
        let stream = if let Some(p) = self
            .paint
            .iter_mut()
            .find(|p| p.owner == owner && p.mount == mount)
        {
            p
        } else {
            self.paint.push(PaintStream {
                owner,
                mount: mount.to_owned(),
                held: false,
                phase: 0.,
            });
            self.paint.last_mut().unwrap()
        };
        stream.held = true;
        stream.phase -= self.dt.min(1.);
        let mut count = 0;
        while stream.phase < 0. {
            stream.phase += 0.05;
            count += 1;
        }
        count
    }

    // The retail flame effect is allocated even with the trigger
    // released (0x101aba57..abafb). Track its idle tip for AI tests.
    pub(crate) fn flame_tip(
        &mut self,
        slot: &WeaponSlot,
        shooter: &VehicleState,
        world: &SimWorld,
    ) -> Option<Vec3> {
        let axis = slot.bore(shooter);
        let goal = slot.muzzle(shooter, axis, world) + axis * 14. - Vec3::Y * 0.3;
        let sample = self
            .flame_sights
            .iter_mut()
            .find(|(owner, mount, _, _)| *owner == shooter.id && *mount == slot.mount);
        if let Some((_, _, tip, sampled)) = sample {
            // The controller reads the last completed effect. The
            // weapon update (+0x38 at 0x101abc71) supplies the next tip.
            let previous = *tip;
            if !*sampled {
                *tip = (previous + goal) * 0.5;
                *sampled = true;
            }
            Some(previous)
        } else {
            self.flame_sights
                .push((shooter.id, slot.mount.clone(), goal, true));
            None
        }
    }

    pub(super) fn jet(
        &mut self,
        slot: &WeaponSlot,
        shooter: &VehicleState,
        id: u64,
        origin: Vec3,
        axis: Vec3,
    ) -> Vec3 {
        let goal = origin + axis * 14. - Vec3::Y * 0.3;
        let jet = if let Some(jet) = self
            .jets
            .iter_mut()
            .find(|j| j.owner == shooter.id && j.mount == slot.mount)
        {
            jet
        } else {
            self.jets.push(Jet {
                owner: shooter.id,
                mount: slot.mount.clone(),
                shot: None,
                tip: goal,
                curve: [origin, Vec3::ZERO, Vec3::ZERO, Vec3::ZERO],
                lean: 1.,
                reach: 0.,
                phase: 0.,
                particles: vec![],
                rng: RETAIL_SEED,
                hit: None,
            });
            self.jets.last_mut().unwrap()
        };
        jet.shot = Some(id);
        // 0x1018546c..0x101859da. Cubic Hermite curve with a smoothed
        // world-space tip. Motion bends the jet without a carrier impulse.
        // An AI mount keeps updating while idle. Use that same filtered
        // endpoint on the first live frame instead of restarting the curve.
        jet.tip = self
            .flame_sights
            .iter()
            .find(|(owner, mount, _, sampled)| {
                *sampled && *owner == shooter.id && *mount == slot.mount
            })
            .map_or_else(|| (jet.tip + goal) * 0.5, |sight| sight.2);
        let up = shooter.rotation
            * (glam::Quat::from_rotation_y(slot.turret_yaw)
                * glam::Quat::from_rotation_x(-slot.turret_pitch)
                * Vec3::Y);
        let start = (axis + up * 0.1) * 3.;
        let end = (jet.tip - (origin + axis * 5.)) * 1.5;
        let offset = jet.tip - origin;
        jet.curve = [
            origin,
            start,
            3. * offset - 2. * start - end,
            start + end - 2. * offset,
        ];
        jet.bend(jet.reach)
    }

    pub(crate) fn flame_ribbons(&self) -> impl Iterator<Item = FlameRibbon> + '_ {
        self.jets.iter().flat_map(|jet| {
            jet.particles.iter().map(|p| FlameRibbon {
                ends: p.ends.map(|t| jet.curve[0] + jet.bend(t)),
                reach: p.ends,
                lean: p.lean,
                age: p.age,
            })
        })
    }

    pub(crate) fn flame_cores(&self) -> impl Iterator<Item = Vec3> + '_ {
        (self.jets.iter())
            .filter(|jet| !jet.particles.is_empty())
            .map(|jet| jet.curve[0] + jet.bend(jet.reach * 0.6))
    }

    pub(crate) fn flame_hits(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.jets.iter().filter_map(|jet| jet.hit)
    }

    /// Another player's flame thrower: the same jet, without charge or damage.
    pub(crate) fn replay_flame(
        &mut self,
        slot: &WeaponSlot,
        shooter: &VehicleState,
        world: &SimWorld,
        id: u64,
    ) -> (Vec3, Vec3) {
        let axis = slot.bore(shooter);
        let origin = slot.muzzle(shooter, axis, world);
        (origin, self.jet(slot, shooter, id, origin, axis))
    }

    pub(super) fn clip_jet(&mut self, id: u64, fraction: f32) {
        if let Some(jet) = self.jets.iter_mut().find(|j| j.shot == Some(id)) {
            jet.hit = (fraction < 1.).then(|| jet.curve[0] + jet.bend(jet.reach) * fraction);
            jet.advance(self.dt, true, fraction);
        }
    }

    pub(super) fn lay<'a>(
        &mut self,
        slot: &WeaponSlot,
        shooter: &VehicleState,
        world: &SimWorld,
        hazards: &'a [Hazard],
        next_id: u64,
    ) -> StripRows<'a> {
        let outlet = drop_mount(shooter, slot) - shooter.forward() * 0.5;
        // A transverse pair of terrain samples forms one row of the strip.
        let row = |point| {
            let side = shooter.right() * 1.9;
            let edge = |p: Vec3| p.with_y(world.sample_ground(p).height + 0.09);
            (edge(point - side) + edge(point + side)) * 0.5
        };
        let active = self
            .trails
            .iter_mut()
            .find(|t| t.owner == shooter.id && t.mount == slot.mount && t.class == slot.class);
        let mut previous = None;
        if let Some(t) = active {
            t.held = true;
            previous = hazards.iter().find(|h| h.id == t.first);
            if let Some(first) = previous
                && first.remaining_life >= 10.
                && t.rows < 16
            {
                // 0x101a8b2e / 0x101b9621. Only one new row per update,
                // even if the car has travelled several row widths.
                let mut centers = Vec::new();
                if t.last.distance_squared(outlet) >= 3.61 {
                    let next = row(outlet);
                    centers.push((t.last + next) * 0.5);
                    t.last = next;
                    t.rows += 1;
                }
                return StripRows {
                    centers,
                    first_id: t.first,
                    life: first.remaining_life,
                    previous,
                };
            }
            t.held = false;
        }
        // 0x101a773b..0x101a84da. Three rows give two contact
        // centers. New strips also start here after a rollover.
        let a = row(outlet - shooter.forward() * 3.8);
        let b = row(outlet - shooter.forward() * 1.9);
        let c = row(outlet);
        self.trails
            .retain(|t| !(t.owner == shooter.id && t.mount == slot.mount && t.class == slot.class));
        self.trails.push(Trail {
            owner: shooter.id,
            mount: slot.mount.clone(),
            class: slot.class,
            first: next_id,
            held: true,
            last: c,
            rows: 3,
        });
        StripRows {
            centers: vec![(a + b) * 0.5, (b + c) * 0.5],
            first_id: next_id,
            life: 15.,
            previous,
        }
    }
}

pub(crate) fn drop_mount(shooter: &VehicleState, slot: &WeaponSlot) -> Vec3 {
    let mount = if slot.mount.to_ascii_lowercase().starts_with("drop") {
        &slot.mount
    } else {
        "Dropper1"
    };
    shooter.position + shooter.rotation * shooter.spec.muzzle_local_for_mount(mount, false)
}

#[derive(Clone)]
struct PaintStream {
    owner: u32,
    mount: String,
    held: bool,
    phase: f32,
}

#[derive(Clone)]
struct Trail {
    owner: u32,
    mount: String,
    class: WeaponClass,
    held: bool,
    first: u64,
    last: Vec3,
    rows: u8,
}

#[derive(Clone)]
struct Jet {
    owner: u32,
    mount: String,
    shot: Option<u64>,
    tip: Vec3,
    /// Cubic from the muzzle to the tip, lowest power first.
    curve: [Vec3; 4],
    lean: f32,
    reach: f32,
    phase: f32,
    particles: Vec<Particle>,
    rng: u32,
    /// Where the jet ended in something in this tick.
    hit: Option<Vec3>,
}

#[derive(Clone)]
struct Particle {
    ends: [f32; 2],
    rates: [f32; 2],
    /// Sideways share of each end's flame height; the rest points up.
    lean: [f32; 2],
    age: f32,
}

impl Particle {
    fn advance(&mut self, dt: f32, limit: f32) -> bool {
        self.age += dt;
        for (end, rate) in self.ends.iter_mut().zip(self.rates) {
            *end += rate * dt;
            if *end > limit {
                return false;
            }
        }
        self.age < 0.6
    }
}

/// One flame of a flame thrower, for drawing.
pub struct FlameRibbon {
    pub ends: [Vec3; 2],
    /// How far along the jet each end is, 0 to 1.
    pub reach: [f32; 2],
    pub lean: [f32; 2],
    pub age: f32,
}

impl Jet {
    /// From the muzzle to the point `t` of the way along the jet.
    fn bend(&self, t: f32) -> Vec3 {
        let [_, b, c, d] = self.curve;
        ((d * t + c) * t + b) * t
    }

    fn advance(&mut self, dt: f32, held: bool, limit: f32) {
        // The ray uses LAST update's farthest surviving second endpoint
        // (+0x194). Newly emitted particles don't extend it until next pass.
        self.reach = 0.;
        self.particles.retain_mut(|p| {
            if !p.advance(dt, limit) {
                return false;
            }
            self.reach = self.reach.max(p.ends[1]);
            retail_draw(&mut self.rng);
            true
        });
        if !held {
            return;
        }
        self.phase += dt.min(1.);
        while self.phase > 0. {
            self.phase -= 0.025;
            let r = f32::from(retail_draw(&mut self.rng) as i16) / 33000.;
            let wide = (f32::from(retail_draw(&mut self.rng)) * 0.55 / 33000.).clamp(0., 1.);
            let side = self.lean;
            self.lean = -side;
            let (ends, rates, lean) = if r > 0. {
                ([0., 0.1], [1. + 0.3 * r, 1.1 + 0.4 * r], [0.01, wide])
            } else {
                ([0.1, 0.], [1.1 + 0.4 * r, 1. + 0.3 * r], [wide, 0.01])
            };
            let mut p = Particle {
                ends,
                rates,
                lean: lean.map(|w| w * side),
                age: 0.,
            };
            if p.advance(self.phase, limit) {
                retail_draw(&mut self.rng);
                self.particles.push(p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wave108_tank_and_particle_boundaries() {
        let mut slot = WeaponSlot::from_wdf(
            &i82_formats::ascii::WeaponDef {
                id: "Turreted_Cutting_Laser".into(),
                max_ammo: 5,
                fire_rate: 0.5,
                yaw_rate: Some(2.),
                ..Default::default()
            },
            "Top1",
        );
        slot.ammo = 0;
        // No recharge latency. Exactly enough charge to cover the drain
        // leaves zero and therefore cannot produce a damaging sample.
        for _ in 0..2 {
            slot.finish_trigger(crate::FIXED_DT);
        }
        assert_eq!((slot.ammo, slot.recharge_accum), (0, 0.5));
        assert!(!slot.adjust_charge(-0.5));
        for _ in 0..3 {
            slot.finish_trigger(crate::FIXED_DT);
        }
        assert!(slot.adjust_charge(-0.5));
        assert_eq!((slot.ammo, slot.recharge_accum), (0, 0.25));
        let mut p = Particle {
            ends: [0., 0.125],
            rates: [1., 1.],
            lean: [0.; 2],
            age: 0.,
        };
        assert!(p.advance(0.125, 0.25));
        assert!(!p.advance(0.001, 0.25));
        let mut p = Particle {
            ends: [0., 0.],
            rates: [1., 1.],
            lean: [0.; 2],
            age: 0.,
        };
        assert!(!p.advance(0.6, 1.));
    }
}

#[test]
fn wave112_spray_classes_and_per_mount_phase() {
    for (id, class) in [
        ("gdpspray.wdf", WeaponClass::DropperPaint),
        ("gdsmoke.wdf", WeaponClass::DropperSmoke),
        ("Acid_Shielding", WeaponClass::Shield),
    ] {
        assert_eq!(WeaponClass::classify(id, ""), class);
        assert_eq!(WeaponClass::from_slug(class.slug()), class);
    }
    let mut jets = Emitters::default();
    jets.begin_tick(0.05);
    assert_eq!(jets.paint_emissions(1, "Dropper1"), 1);
    jets.begin_tick(crate::FIXED_DT);
    assert_eq!(jets.paint_emissions(1, "Dropper1"), 1);
    jets.begin_tick(crate::FIXED_DT);
    assert_eq!(jets.paint_emissions(1, "Dropper1"), 0);
    assert_eq!(jets.paint_emissions(1, "Dropper2"), 1);
    assert_eq!(jets.paint_emissions(2, "Dropper1"), 1);
    jets.begin_tick(crate::FIXED_DT);
    jets.begin_tick(0.125);
    assert_eq!(jets.paint_emissions(1, "Dropper1"), 3);
}
