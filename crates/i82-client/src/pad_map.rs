//! Which controller button does what. Buttons are numbered as in the browser's standard
//! gamepad, on the desktop as well.

pub const START: usize = 9;

/// What each job is called, by the button that does it at first. Back held gives the job after
/// the slash.
pub const JOBS: [(u8, &str); 14] = [
    (7, "Gas"),
    (6, "Brake / Reverse"),
    (0, "Fire"),
    (5, "Fire (Second Button)"),
    (1, "Use Special"),
    (4, "Use Special (Second Button)"),
    (2, "Handbrake / Respawn"),
    (3, "Enter or Leave Car / Poetry"),
    (15, "Next Weapon / Target Friend"),
    (14, "Next Special / Group Weapons"),
    (12, "Camera / Map"),
    (13, "Horn / Headlights"),
    (11, "Target Enemy / Engine On or Off"),
    (8, "Scores / Hold for Second Job"),
];

const NAMES: [&str; 16] = [
    "A",
    "B",
    "X",
    "Y",
    "LB",
    "RB",
    "LT",
    "RT",
    "Back",
    "Start",
    "Left Stick",
    "Right Stick",
    "D-Pad Up",
    "D-Pad Down",
    "D-Pad Left",
    "D-Pad Right",
];

pub fn button_name(button: u8) -> &'static str {
    NAMES.get(usize::from(button)).copied().unwrap_or("?")
}

/// The real button for each job. Every button is used exactly once, and Start stays the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PadMap([u8; 16]);

impl Default for PadMap {
    fn default() -> Self {
        Self(std::array::from_fn(|i| i as u8))
    }
}

impl PadMap {
    /// The normal layout if the saved one is empty or damaged.
    pub fn from_saved(saved: &[u8]) -> Self {
        let Ok(map) = <[u8; 16]>::try_from(saved) else {
            return Self::default();
        };
        let mut seen = map;
        seen.sort_unstable();
        if seen != Self::default().0 || usize::from(map[START]) != START {
            return Self::default();
        }
        Self(map)
    }

    pub fn buttons(&self) -> &[u8; 16] {
        &self.0
    }

    pub fn button(&self, job: u8) -> u8 {
        self.0[usize::from(job)]
    }

    /// Gives `job` this button, and the button's old job the one that becomes free. Returns that
    /// old job.
    pub fn assign(&mut self, job: u8, button: u8) -> Option<u8> {
        if usize::from(button) == START || usize::from(job) == START {
            return None;
        }
        let other = self.0.iter().position(|&b| b == button)?;
        self.0.swap(usize::from(job), other);
        Some(other as u8).filter(|&o| o != job)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_moves_to_its_new_job_and_damaged_layouts_are_dropped() {
        let mut map = PadMap::default();
        assert_eq!(map.assign(0, 7), Some(7), "RT was gas");
        assert_eq!((map.button(0), map.button(7)), (7, 0));
        assert_eq!(map.assign(0, 7), None, "already there");
        assert_eq!(map.assign(0, 9), None, "Start stays the menu");
        assert_eq!(PadMap::from_saved(map.buttons()), map);
        assert_eq!(PadMap::from_saved(&[]), PadMap::default());
        assert_eq!(PadMap::from_saved(&[0; 16]), PadMap::default());
        for (job, _) in JOBS {
            assert_ne!(usize::from(job), START);
        }
    }
}
