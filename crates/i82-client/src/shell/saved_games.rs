//! Named Instant Action setups, as the original's game editor kept them (`editgame.ldl`).
use i82_sim::CustomBotConfig;

use super::state::{ALL_GAME_MODES, ShellCatalogRes, ShellState};

pub const MAX_SAVED_GAMES: usize = 12;
pub const MAX_NAME: usize = 24;

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, PartialEq)]
#[serde(default)]
pub struct SavedGame {
    pub name: String,
    /// The level's file name: its place in the list changes with the lost features.
    pub level: String,
    /// The mode's English name.
    pub mode: String,
    pub bots: usize,
    pub skill: u8,
    pub time_limit_min: u32,
    pub condition_limit: u32,
    pub low_gravity: bool,
    pub land_mines: bool,
    pub weather: usize,
    pub roster: Vec<CustomBotConfig>,
    pub use_roster: bool,
}

/// Adds a save file's games. One with the same name replaces this device's.
pub fn merge(own: &mut Vec<SavedGame>, file: Vec<SavedGame>) {
    for game in file {
        match own
            .iter()
            .position(|g| g.name.eq_ignore_ascii_case(&game.name))
        {
            Some(same) => own[same] = game,
            None if own.len() < MAX_SAVED_GAMES => own.push(game),
            None => {}
        }
    }
}

impl ShellState {
    /// Keeps the match setup under the typed name, or under the map's name. Returns the message.
    pub fn save_game_setup(&mut self, catalog: &ShellCatalogRes) -> String {
        let arenas = self.available_arenas(catalog);
        let Some((level, title)) = arenas.get(self.ia_arena_idx % arenas.len().max(1)) else {
            return "There is no map to save.".to_string();
        };
        let mode = ALL_GAME_MODES[self.ia_mode_idx % ALL_GAME_MODES.len()];
        let typed = self.saved_game_name.trim();
        let name: String = if typed.is_empty() { title } else { typed }
            .chars()
            .take(MAX_NAME)
            .collect();
        let game = SavedGame {
            name: name.trim().to_string(),
            level: level.clone(),
            mode: mode.label().to_string(),
            bots: self.ia_bots,
            skill: self.ia_skill,
            time_limit_min: self.ia_time_limit_min,
            condition_limit: self.ia_condition_limit,
            low_gravity: self.ia_low_gravity,
            land_mines: self.ia_land_mines,
            weather: self.ia_weather,
            roster: self.ia_custom_roster.clone(),
            use_roster: self.ia_use_custom_roster,
        };
        merge(&mut self.saved_games, vec![game.clone()]);
        if !self.saved_games.contains(&game) {
            return format!("Only {MAX_SAVED_GAMES} games fit. Delete one first.");
        }
        self.saved_game_name.clear();
        format!("{} saved.", game.name)
    }

    /// Puts a saved game into the match setup. Returns the message.
    pub fn load_game_setup(&mut self, idx: usize, catalog: &ShellCatalogRes) -> Option<String> {
        let game = self.saved_games.get(idx)?.clone();
        let arenas = self.available_arenas(catalog);
        let Some(arena) = arenas
            .iter()
            .position(|a| a.0.eq_ignore_ascii_case(&game.level))
        else {
            return Some(format!("{}: its map is not in the list now.", game.name));
        };
        let Some(mode) = ALL_GAME_MODES.iter().position(|m| m.label() == game.mode) else {
            return Some(format!("{}: unknown mode \"{}\".", game.name, game.mode));
        };
        self.ia_arena_idx = arena;
        self.ia_mode_idx = mode;
        self.ia_bots = game.bots.min(7);
        self.ia_skill = game.skill.min(2);
        self.ia_time_limit_min = game.time_limit_min;
        self.ia_condition_limit = game.condition_limit;
        self.ia_low_gravity = game.low_gravity;
        self.ia_land_mines = game.land_mines;
        self.ia_weather = game.weather;
        self.ia_custom_roster = super::state::full_roster(game.roster);
        self.ia_use_custom_roster = game.use_roster;
        Some(format!("{} loaded.", game.name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::KeyBindings;
    use i82_sim::modes::GameMode;

    #[test]
    fn a_saved_game_comes_back_and_replaces_its_namesake() {
        let catalog = ShellCatalogRes::default();
        let mut shell = ShellState::new(
            true,
            "m10".into(),
            GameMode::KillFest,
            None,
            KeyBindings::default(),
        );
        shell.saved_game_name = " Friday ".into();
        shell.ia_mode_idx = 2;
        shell.ia_arena_idx = 1;
        shell.ia_time_limit_min = 20;
        shell.ia_bots = 3;
        assert_eq!(shell.save_game_setup(&catalog), "Friday saved.");
        let saved = shell.saved_games[0].clone();
        shell.ia_mode_idx = 0;
        shell.ia_arena_idx = 0;
        shell.ia_time_limit_min = 0;
        shell.ia_bots = 7;
        assert_eq!(
            shell.load_game_setup(0, &catalog).as_deref(),
            Some("Friday loaded.")
        );
        assert_eq!((shell.ia_mode_idx, shell.ia_arena_idx), (2, 1), "{saved:?}");
        assert_eq!((shell.ia_time_limit_min, shell.ia_bots), (20, 3));

        shell.saved_game_name = "friday".into();
        shell.ia_bots = 5;
        shell.save_game_setup(&catalog);
        assert_eq!(shell.saved_games.len(), 1);
        assert_eq!(shell.saved_games[0].bots, 5);
        for n in 1..MAX_SAVED_GAMES {
            shell.saved_game_name = format!("game {n}");
            assert!(shell.save_game_setup(&catalog).ends_with("saved."));
        }
        shell.saved_game_name = "one too many".into();
        assert!(shell.save_game_setup(&catalog).starts_with("Only 12"));
        let text = serde_json::to_string(&shell.saved_games).unwrap();
        let back: Vec<SavedGame> = serde_json::from_str(&text).unwrap();
        assert_eq!(back, shell.saved_games);
    }
}
