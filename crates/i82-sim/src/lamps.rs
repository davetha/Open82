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
