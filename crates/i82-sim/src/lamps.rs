//! The four component damage lamps on the dashboard (0x10149290) and their beep (0x1014191f).

use crate::vehicle::InternalDamage;

/// Seconds a lamp stays on, then off, by damage level. 0x102752f0 lists them from wrecked to intact.
const PERIODS: [Option<f32>; 5] = [None, Some(1.), Some(0.4), Some(0.15), Some(0.)];

#[derive(Debug, Clone, Default)]
pub(crate) struct DamageLamps {
    levels: [usize; 4],
    clocks: [f64; 4],
    pub lit: [bool; 4],
    beeped: bool,
}

impl DamageLamps {
    /// Transmission, engine, suspension, brakes. True when the worst flashing lamp comes on.
    pub fn step(&mut self, damage: &InternalDamage, running: bool, dt: f32) -> bool {
        let parts = [
            damage.transmission,
            damage.engine,
            damage.suspension,
            damage.brakes,
        ];
        let mut worst = (f32::INFINITY, 0);
        for (i, part) in parts.into_iter().enumerate() {
            let level = InternalDamage::tier(part);
            if level != self.levels[i] {
                self.levels[i] = level;
                self.clocks[i] = 0.;
            }
            // The clock stands still with the engine off, so a lamp holds its state.
            if running {
                self.clocks[i] += f64::from(dt);
            }
            self.lit[i] = match PERIODS[level] {
                None => false,
                Some(0.) => true,
                Some(period) => {
                    if period < worst.0 {
                        worst = (period, i);
                    }
                    self.clocks[i] % f64::from(2. * period) < f64::from(period)
                }
            };
        }
        let on = self.lit[worst.1];
        let beep = on && !self.beeped;
        self.beeped = on;
        beep
    }
}

/// The radar and heat lamps (0x1014184a). Each has a clock of its own.
#[derive(Debug, Clone, Default)]
pub(crate) struct ThreatLamps {
    levels: [u8; 2],
    clocks: [f64; 2],
    pub lit: [bool; 2],
}

impl ThreatLamps {
    const HALF_PERIOD: f64 = 0.2;

    /// True for each lamp that just came on and sounds its alarm. A missile holds its lamp on,
    /// with a steady tone instead.
    pub fn step(&mut self, levels: [u8; 2], powered: bool, dt: f32) -> [bool; 2] {
        std::array::from_fn(|i| {
            if levels[i] != self.levels[i] {
                self.levels[i] = levels[i];
                self.clocks[i] = 0.;
            } else if powered {
                self.clocks[i] += f64::from(dt);
            }
            let was = self.lit[i];
            self.lit[i] = match levels[i] {
                0 => false,
                1 => self.clocks[i] % (2. * Self::HALF_PERIOD) < Self::HALF_PERIOD,
                _ => true,
            };
            powered && levels[i] == 1 && self.lit[i] && !was
        })
    }
}

#[test]
fn wave342_each_seeker_lamp_blinks_on_its_own_clock() {
    let mut lamps = ThreatLamps::default();
    let dt = 1. / 80.;
    let mut run = |levels, powered, steps| {
        let mut beeps = [0; 2];
        for _ in 0..steps {
            let on = lamps.step(levels, powered, dt);
            (0..2).for_each(|i| beeps[i] += usize::from(on[i]));
        }
        (beeps, lamps.lit)
    };
    assert_eq!(run([1, 0], true, 20), ([1, 0], [false, false]));
    // Heat starts lit although radar is dark by now.
    assert_eq!(run([1, 1], true, 8), ([0, 1], [false, true]));
    assert_eq!(run([1, 1], true, 16).1, [true, false]);
    // A missile holds the lamp without beeping, and no power means no sound.
    assert_eq!(run([2, 0], true, 80), ([0, 0], [true, false]));
    assert_eq!(run([2, 1], false, 80).0, [0, 0]);
}

#[test]
fn wave249_lamps_flash_faster_with_damage_and_beep_when_they_come_on() {
    let run = |engine: f32, running: bool| {
        let mut lamps = DamageLamps::default();
        let damage = InternalDamage {
            engine,
            ..Default::default()
        };
        let beeps = (0..240)
            .filter(|_| lamps.step(&damage, running, 1. / 80.))
            .count();
        (beeps, lamps.lit[1])
    };
    assert_eq!(run(0., true), (0, false));
    // Three seconds: on at 0 and 2.
    assert_eq!(run(0.25, true).0, 2);
    assert_eq!(run(0.75, true).0, 10);
    // Wrecked stays lit, and a dead engine stops the flashing.
    assert!(run(1., true).1);
    assert_eq!(run(0.75, false), (1, true));
}
