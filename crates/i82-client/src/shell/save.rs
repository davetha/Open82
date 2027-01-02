//! Save files: a browser player's campaign, car, name and controls, to keep or move elsewhere.

use i82_sim::catalog::TRIP_MISSIONS;

use super::state::ShellPersistedSettings;

/// The file's text. It has the layout of the settings file, minus the server address.
pub fn export(settings: &ShellPersistedSettings) -> String {
    let mut settings = settings.clone();
    settings.server_base_url = None;
    let mut file = serde_json::to_value(&settings).expect("settings are plain data");
    file["open82_save"] = 1.into();
    serde_json::to_string_pretty(&file).expect("settings are plain data")
}

/// Settings take a default for whatever they cannot read, so anything odd in a file is refused
/// here instead of quietly wiping progress.
pub fn parse(text: &str) -> Result<ShellPersistedSettings, String> {
    let file: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|_| "This is not an Open82 save file, or it is damaged.")?;
    let (Some(missions), Some(slots)) = (
        file["completed_missions"].as_array(),
        file["trip_save_slots"].as_array(),
    ) else {
        return Err("This is not an Open82 save file.".into());
    };
    if file["open82_save"].as_u64().is_some_and(|v| v > 1) {
        return Err("This save file was made by a newer version of Open82.".into());
    }
    let settings: ShellPersistedSettings =
        serde_json::from_value(file.clone()).map_err(|e| format!("This save is damaged: {e}"))?;
    let level = |code: &str| {
        (1..=32).contains(&code.len())
            && code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    };
    let slot_codes = settings
        .trip_save_slots
        .iter()
        .flatten()
        .flat_map(|s| s.completed.iter().chain([&s.mission]));
    let complete = settings.completed_missions.len() == missions.len()
        && settings.trip_save_slots.len() == slots.len()
        && slots.len() <= 6
        && settings
            .trip_save_slots
            .iter()
            .zip(slots)
            .all(|(read, raw)| read.is_some() != raw.is_null());
    if !complete
        || !settings
            .completed_missions
            .iter()
            .chain(&settings.last_trip_mission)
            .chain(slot_codes)
            .all(|code| level(code))
    {
        return Err("This save file is damaged.".into());
    }
    if let Some(car) = &settings.custom_vdf
        && (car.len() > 8192 || i82_formats::ascii::parse_vdf(car).is_err())
    {
        return Err("The car in this save file is damaged.".into());
    }
    if settings.own_cars.len() > super::own_cars::MAX_OWN_CARS
        || !settings.own_cars.iter().all(|car| car.is_sound())
    {
        return Err("A car in this save file is damaged.".into());
    }
    Ok(settings)
}

pub fn describe(settings: &ShellPersistedSettings) -> String {
    let done = |code: &str| {
        let mut all = settings.completed_missions.iter();
        all.any(|m| m.eq_ignore_ascii_case(code))
    };
    let slots = settings.trip_save_slots.iter().flatten().count();
    format!(
        "{} of {} missions done, {slots} of 6 save slots used",
        TRIP_MISSIONS.iter().filter(|m| done(m.0)).count(),
        TRIP_MISSIONS.len()
    )
}

/// Takes the player's part of a save file. Graphics and sound suit this device and stay.
pub fn merge(own: &mut ShellPersistedSettings, file: ShellPersistedSettings) {
    own.player_name = file.player_name;
    own.lost_features = file.lost_features;
    own.vehicle_vdf = file.vehicle_vdf;
    own.variant_idx = file.variant_idx;
    own.paint = file.paint;
    own.custom_vdf = file.custom_vdf;
    super::own_cars::merge(&mut own.own_cars, file.own_cars);
    super::saved_games::merge(&mut own.saved_games, file.saved_games);
    own.keybindings_json = file.keybindings_json;
    own.pad_map = file.pad_map;
    own.mouse_steering = file.mouse_steering;
    super::standings::merge(&mut own.standings, file.standings);
    own.completed_missions = file.completed_missions;
    own.last_trip_mission = file.last_trip_mission;
    own.trip_skill = file.trip_skill;
    own.trip_save_slots = file.trip_save_slots;
    own.trip_cash = file.trip_cash;
    own.trip_car = file.trip_car;
    own.trip_checkpoints = file.trip_checkpoints;
}

#[cfg(test)]
mod tests {
    use super::super::state::TripSaveSlot;
    use super::*;

    fn progress() -> ShellPersistedSettings {
        ShellPersistedSettings {
            player_name: "Taurus".into(),
            server_base_url: Some("http://private.example".into()),
            completed_missions: vec!["t01".into(), "t04".into()],
            last_trip_mission: Some("t03".into()),
            trip_skill: Some(2),
            trip_save_slots: vec![
                None,
                Some(TripSaveSlot {
                    mission: "t02".into(),
                    completed: vec!["t01".into()],
                    ..Default::default()
                }),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn a_save_file_brings_everything_back_without_the_server_address() {
        let text = export(&progress());
        assert!(!text.contains("private.example"));
        let back = parse(&text).unwrap();
        assert_eq!(back.player_name, "Taurus");
        assert_eq!(back.completed_missions, ["t01", "t04"]);
        assert_eq!(back.last_trip_mission.as_deref(), Some("t03"));
        assert_eq!(back.trip_skill, Some(2));
        assert_eq!(back.trip_save_slots[1].as_ref().unwrap().mission, "t02");
        assert_eq!(
            describe(&back),
            "2 of 17 missions done, 1 of 6 save slots used"
        );
    }

    #[test]
    fn importing_keeps_this_devices_graphics_and_sound() {
        let mut own = ShellPersistedSettings {
            graphics_preset: 2,
            muted: true,
            ..Default::default()
        };
        merge(&mut own, progress());
        assert_eq!((own.graphics_preset, own.muted), (2, true));
        assert_eq!(own.completed_missions.len(), 2);
        assert_eq!(own.server_base_url, None);
    }

    #[test]
    fn other_and_damaged_files_are_refused() {
        let good = export(&progress());
        for bad in [
            "",
            "hello",
            "[]",
            "{}",
            &good[..good.len() / 2],
            &good.replace("\"t03\"", "\"../t03\""),
            &good.replace("\"open82_save\": 1", "\"open82_save\": 2"),
            &good.replace("\"mission\": \"t02\"", "\"mission\": 7"),
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}
