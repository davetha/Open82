//! Retail DLevel.cfg damage factors. The selector in 0x10079240 compares
//! the victim's current team with the USER actor's, independent of the shot.
use crate::{AiSkill, VfsProvider, decode_i82_text};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DamageLevels([[f32; 2]; 3]);

impl Default for DamageLevels {
    fn default() -> Self {
        Self([[3., 0.33], [1.75, 0.5], [1., 1.]])
    }
}

impl DamageLevels {
    pub(crate) fn load(vfs: &dyn VfsProvider) -> Self {
        let mut levels = Self::default();
        let Ok(bytes) = vfs.read_bytes("DLevel.cfg") else {
            return levels;
        };
        let mut section: Option<usize> = None;
        for line in decode_i82_text(&bytes).lines() {
            let line = line.split("//").next().unwrap_or_default().trim();
            if line.is_empty() || line == "{" {
                continue;
            }
            if let Some((name, value)) = line.split_once('=') {
                let field = ["User_Define", "AI_Define"]
                    .iter()
                    .position(|k| name.trim().eq_ignore_ascii_case(k));
                if let (Some(i), Some(j), Ok(v)) = (section, field, value.trim().parse::<f32>())
                    && v.is_finite()
                    && v >= 0.
                {
                    levels.0[i][j] = v;
                }
            } else {
                let name = line.trim_end_matches('{').trim();
                section = ["Easy_Level", "Medium_Level", "Hard_Level"]
                    .iter()
                    .position(|k| name.eq_ignore_ascii_case(k));
            }
        }
        levels
    }

    pub(crate) fn factor(
        self,
        skill: AiSkill,
        is_multiplayer: bool,
        user: i32,
        victim: i32,
    ) -> f32 {
        if is_multiplayer || victim == 0 {
            return 1.;
        }
        self.0[skill as usize][usize::from(victim == user)]
    }
}

// 0x10079277 stores the scaled damage as f32. The PEDO branch at
// 0x10079580 adds 1.5 * 2^52 and passes the low dword of the stored
// double to 0x1002e820. Round each hit before accumulating this tick.
pub(crate) fn pedestrian_damage(raw: f32, scale: f32) -> f32 {
    (raw * scale).round_ties_even()
}

#[cfg(test)]
mod tests {
    use super::*;
    use i82_vfs::MemoryOverlayProvider;

    #[test]
    fn wave97_pedo_conversion() {
        for (raw, factor, expected) in [
            (1., 0.5, 0.),
            (3., 0.5, 2.),
            (5., 0.5, 2.),
            (10., 1.75, 18.),
            (10., 0.33, 3.),
            (50., 0.33, 16.), // f32 store gives exactly 16.5
            (0.5_f32.next_up(), 1., 1.),
            (0.5_f32.next_down(), 1., 0.),
        ] {
            assert_eq!(pedestrian_damage(raw, factor), expected);
        }
    }

    #[test]
    fn wave96_damage_levels() {
        let vfs = MemoryOverlayProvider::new();
        let levels = DamageLevels::load(&vfs);
        for (skill, enemy, ally) in [
            (AiSkill::Easy, 3., 0.33),
            (AiSkill::Medium, 1.75, 0.5),
            (AiSkill::Hard, 1., 1.),
        ] {
            assert_eq!(levels.factor(skill, false, 2, 1), enemy);
            assert_eq!(levels.factor(skill, false, 2, 2), ally);
            assert_eq!(levels.factor(skill, false, 0, 2), enemy);
            assert_eq!(levels.factor(skill, false, 1, 0), 1.);
            for victim in 0..=2 {
                assert_eq!(levels.factor(skill, true, 1, victim), 1.);
            }
        }
        vfs.insert("dlevel.cfg", b"Hard_Level {\r\nAI_Define=0.8\r\n}\nEasy_Level\n{\nUser_Define = 4 // mod\nAI_Define=NaN\n}\n".to_vec());
        assert_eq!(
            DamageLevels::load(&vfs).0,
            [[4., 0.33], [1.75, 0.5], [1., 0.8]]
        );
    }

    #[test]
    fn wave96_fire_and_raw_damage() {
        use crate::{FIXED_DT, MsaLevel, SimSession, tests::flat_terrain};
        let vfs = MemoryOverlayProvider::new();
        vfs.insert(
            "DLevel.cfg",
            b"Medium_Level {
 AI_Define = 0.25
}
"
            .to_vec(),
        );
        let mut sim =
            SimSession::from_arena("test.msa", &MsaLevel::default(), flat_terrain(), &vfs, None);
        sim.vehicles[0].team = 1;
        for (peer, factor) in [(None, 0.25), (Some(101), 1.), (None, 0.25)] {
            sim.set_local_peer_id(peer);
            sim.vehicles[0].spec.shields.fire_shield = false;
            sim.vehicles[0].threats.fire_timer = 1.;
            let armor = sim.vehicles[0].armor;
            sim.step(FIXED_DT, &Default::default());
            assert_eq!(sim.vehicles[0].armor, armor - 900. * FIXED_DT * factor);
            sim.vehicles[0].apply_damage(16., 0);
            assert_eq!(
                sim.vehicles[0].armor,
                armor - 900. * FIXED_DT * factor - 16.
            );
        }
    }
}
