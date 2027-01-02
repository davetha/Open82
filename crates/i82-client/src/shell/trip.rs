//! The trip's own car and cash, and the garage between its missions.

use i82_sim::SimSession;
use i82_sim::catalog::{TRIP_MISSIONS, WeaponCatalogEntry};
use i82_vfs::VfsProvider;

use crate::shell::garage::{GarageEditorState, weapons_with_lost};
use crate::shell::state::{ShellCatalogRes, ShellScreen, ShellState, TripSaveSlot};

/// The car the next mission starts with.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct TripCar {
    /// A shipped car on the same chassis, so the browser can fetch its parts.
    pub vdf: String,
    pub text: String,
}

/// Set while the garage shows the trip's car instead of the free one.
#[derive(Debug, Clone)]
pub struct TripGarage {
    /// The free car, put back afterwards, and its text for the settings file.
    pub free: GarageEditorState,
    pub free_text: Option<String>,
    free_vehicle_idx: usize,
    worth: u32,
    /// The car as it was brought in.
    before: String,
    back: ShellScreen,
}

fn place(level: &str) -> Option<usize> {
    let code = level.trim().trim_end_matches(".msa");
    TRIP_MISSIONS
        .iter()
        .position(|m| m.0.eq_ignore_ascii_case(code))
}

/// The balance the original shows while `zz_creditline.cfg` is there (shell 0x1000b4fb).
pub const CREDIT_LINE: i64 = 0x5015_02f9;

impl ShellState {
    /// The car for this mission. The first one names its own (`usercar.vdf`).
    pub fn trip_launch_car(&self, level: &str) -> Option<&TripCar> {
        place(level).filter(|&i| i > 0)?;
        match self.trip_checkpoint(level) {
            Some(then) => then.car.as_ref(),
            None => self.trip_car.as_ref(),
        }
    }

    /// Whether the mission is driven in the car of today, which the garage can change.
    pub fn drives_trip_car(&self, level: &str) -> bool {
        place(level).is_some_and(|i| i > 0) && self.trip_checkpoint(level).is_none()
    }

    /// What the player had when a mission before the present one was first reached. The original
    /// saves it after every success and replays from it (shell `0x10008500`).
    pub fn trip_checkpoint(&self, level: &str) -> Option<&TripSaveSlot> {
        let mission = place(level)?;
        place(&self.trip_place()).filter(|&now| mission < now)?;
        self.trip_checkpoints
            .iter()
            .find(|c| place(&c.mission) == Some(mission))
    }

    /// Remembers cash and car for the mission that was just reached.
    pub fn keep_trip_checkpoint(&mut self) {
        let mission = self.trip_place();
        self.trip_checkpoints
            .retain(|c| !c.mission.eq_ignore_ascii_case(&mission));
        self.trip_checkpoints.push(TripSaveSlot {
            mission,
            completed: self.completed_missions.clone(),
            cash: self.trip_cash,
            car: self.trip_car.clone(),
            checkpoints: Vec::new(),
        });
    }

    /// Cash to start this mission with. The trip itself begins with none.
    pub fn trip_launch_cash(&self, level: &str) -> u32 {
        match place(level) {
            Some(0) | None => 0,
            Some(_) => self
                .trip_checkpoint(level)
                .map_or(self.trip_cash, |then| then.cash),
        }
    }

    /// Keeps the cash and the last car driven. Returns what the mission paid, or `None` when an
    /// earlier mission was only replayed.
    pub fn bank_mission(
        &mut self,
        session: &SimSession,
        vfs: &dyn VfsProvider,
        catalog: &ShellCatalogRes,
    ) -> Option<i64> {
        let done = place(&self.active_level)?;
        if self
            .last_trip_mission
            .as_deref()
            .and_then(place)
            .is_some_and(|now| now > done)
        {
            return None;
        }
        // The film after the last mission leads to no shop, and playing it again must not pay
        // twice (shell 0x1000ef65).
        if done + 1 == i82_sim::catalog::TRIP_MISSIONS.len() {
            return None;
        }
        let before = self.trip_launch_cash(&self.active_level);
        self.trip_cash = session.trip_cash();
        let vdf = session.last_car_file().to_ascii_lowercase();
        // A built car is called "custom_…" and is the one we already hold.
        if let Ok(bytes) = vfs.read_bytes(&vdf) {
            let mut text = i82_formats::ascii::decode_i82_text(&bytes).to_string();
            let vehicles = self.available_vehicles(catalog);
            // A bare stock car was driven with the starter kit, which its file does not list.
            if session.last_car_armed()
                && i82_formats::ascii::parse_vdf(&text)
                    .is_ok_and(|v| v.weapons.is_empty() && v.specials.is_empty())
                && let Some(car) = vehicles.iter().find(|v| v.vdf.eq_ignore_ascii_case(&vdf))
            {
                let mut garage = GarageEditorState::default();
                garage.load_as_handed_out(car, &catalog.garage, self.lost_features);
                text = garage.build_vdf_text(car, &vehicles, &catalog.garage, self.lost_features);
            }
            self.trip_car = Some(TripCar { vdf, text });
        }
        Some(i64::from(self.trip_cash) - i64::from(before))
    }

    pub fn open_trip_garage(&mut self, catalog: &ShellCatalogRes) {
        let free = self.garage.clone();
        let free_text = free
            .dirty_custom_vdf
            .then(|| self.current_loadout(catalog).1);
        let vehicles = self.available_vehicles(catalog);
        self.garage.trip_limits = true;
        let loaded = match &self.trip_car {
            Some(car) => self.garage.load_from_vdf_text(
                &car.text,
                &vehicles,
                &catalog.garage,
                self.lost_features,
            ),
            None => vehicles
                .iter()
                .position(|v| v.vdf.eq_ignore_ascii_case("litstock.vdf"))
                .map(|i| {
                    self.garage.load_as_handed_out(
                        &vehicles[i],
                        &catalog.garage,
                        self.lost_features,
                    );
                    (i, vehicles[i].name.clone())
                })
                .ok_or_else(|| "no starting car".to_string()),
        };
        self.status_message = match loaded {
            Ok((idx, name)) => {
                let trip = TripGarage {
                    free,
                    free_text,
                    free_vehicle_idx: self.ia_vehicle_idx,
                    worth: 0,
                    before: String::new(),
                    back: self.screen,
                };
                self.ia_vehicle_idx = idx;
                self.garage.part_filter = 0;
                self.garage_snapshot = Some(self.garage.clone());
                self.screen = ShellScreen::Garage;
                self.trip_garage = Some(trip);
                let worth = self.garage_cost(catalog);
                let before = self.current_loadout(catalog).1;
                if let Some(trip) = &mut self.trip_garage {
                    trip.worth = worth;
                    trip.before = before;
                }
                if let Some(first) = weapons_with_lost(&catalog.garage, self.lost_features)
                    .iter()
                    .position(|w| w.item_type == 0 && self.part_on_sale(w))
                {
                    self.garage.selected_part_idx = first;
                }
                Some(format!("Your trip car: {name}"))
            }
            Err(e) => {
                self.garage = free;
                Some(format!("This car can't be changed: {e}"))
            }
        };
        self.dirty = true;
    }

    /// Whether the trip car in the garage differs from the one that was brought in.
    pub fn trip_car_changed(&self, catalog: &ShellCatalogRes) -> bool {
        self.trip_garage
            .as_ref()
            .is_some_and(|trip| trip.before != self.current_loadout(catalog).1)
    }

    /// Leaves the trip garage, buying the changes or dropping them.
    pub fn close_trip_garage(&mut self, catalog: &ShellCatalogRes, buy: bool) {
        let cash = self.trip_balance(catalog);
        if buy && let Some(cash) = cash {
            if !self.has_credit() {
                self.trip_cash = cash.max(0) as u32;
            }
            let (vdf, text) = self.current_loadout(catalog);
            self.trip_car = Some(TripCar { vdf, text });
            // Shell 0x100346df: a changed car is saved again, after a win or a loss.
            self.keep_trip_checkpoint();
        }
        self.leave_trip_garage();
        self.status_message =
            buy.then(|| format!("Car ready for the next mission. ${} left.", self.trip_cash));
    }

    /// Puts the free car back and returns to the page the trip garage was opened from.
    pub fn leave_trip_garage(&mut self) {
        let Some(trip) = self.trip_garage.take() else {
            return;
        };
        self.garage = trip.free;
        self.ia_vehicle_idx = trip.free_vehicle_idx;
        self.garage_snapshot = None;
        if matches!(self.screen, ShellScreen::Garage | ShellScreen::Repaint) {
            self.screen = trip.back;
        }
        self.dirty = true;
    }

    fn garage_cost(&self, catalog: &ShellCatalogRes) -> u32 {
        self.garage
            .compute_totals(
                &self.current_vehicle(catalog),
                &catalog.garage,
                self.lost_features,
            )
            .cost
    }

    pub fn has_credit(&self) -> bool {
        self.credit_line || self.credit_file
    }

    /// Cash left once this car is paid for: removed parts are refunded in full (shell 0x1001ef10).
    pub fn trip_balance(&self, catalog: &ShellCatalogRes) -> Option<i64> {
        let trip = self.trip_garage.as_ref()?;
        if self.has_credit() {
            return Some(CREDIT_LINE);
        }
        Some(
            i64::from(self.trip_cash) + i64::from(trip.worth)
                - i64::from(self.garage_cost(catalog)),
        )
    }

    /// The trip garage lists a part once its mission is reached (shell 0x1001224d).
    pub fn part_on_sale(&self, part: &WeaponCatalogEntry) -> bool {
        // Endless money does not bring the later parts any sooner (0x1001224d has no such test).
        self.trip_garage.is_none()
            || part.mission_available as usize <= place(&self.trip_place()).unwrap_or(0) + 1
    }

    /// Why the trip garage refuses the change from `before` to the present build.
    pub fn trip_refusal(
        &self,
        before: &GarageEditorState,
        catalog: &ShellCatalogRes,
    ) -> Option<&'static str> {
        let balance = self.trip_balance(catalog)?;
        let mut old = self.clone();
        old.garage = before.clone();
        if balance < 0 && balance < old.trip_balance(catalog)? {
            return Some("You can't afford that.");
        }
        let count = |build: &GarageEditorState, id: &str| {
            build
                .placements
                .iter()
                .filter(|p| p.part_id.eq_ignore_ascii_case(id))
                .count()
        };
        weapons_with_lost(&catalog.garage, self.lost_features)
            .iter()
            .any(|w| !self.part_on_sale(w) && count(&self.garage, &w.id) > count(before, &w.id))
            .then_some("That part is not for sale yet.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::KeyBindings;
    use i82_sim::catalog::{GarageCatalog, VehicleCatalogEntry};
    use i82_sim::modes::GameMode;

    fn shell_with(cash: u32, place: &str) -> (ShellState, ShellCatalogRes) {
        let mut parts = crate::shell::garage::lost_vault_garage_weapons();
        parts.truncate(2);
        for (part, from) in parts.iter_mut().zip([1, 7]) {
            part.cost = 500;
            part.mission_available = from;
        }
        let mut car: VehicleCatalogEntry = crate::shell::garage::lost_vault_garage_vehicles()
            .into_iter()
            .next()
            .expect("a lost car");
        car.vdf = "litstock.vdf".into();
        car.cost = 3000;
        car.variants.clear();
        let catalog = ShellCatalogRes {
            garage: GarageCatalog {
                vehicles: vec![car],
                weapons: parts,
                ..Default::default()
            },
            loaded: true,
            ..Default::default()
        };
        let mut shell = ShellState::new(
            true,
            "m10".into(),
            GameMode::KillFest,
            None,
            KeyBindings::default(),
        );
        shell.last_trip_mission = Some(place.into());
        shell.trip_cash = cash;
        shell.screen = ShellScreen::MatchResult;
        (shell, catalog)
    }

    fn mount(shell: &mut ShellState, catalog: &ShellCatalogRes, part: usize) {
        shell
            .garage
            .placements
            .push(crate::shell::garage::PlacedPart {
                space_name: "Roof".into(),
                part_id: catalog.garage.weapons[part].id.clone(),
                x: 0,
                y: 0,
            });
    }

    #[test]
    fn wave303_a_credit_line_pays_for_everything_and_keeps_the_cash() {
        let (mut shell, catalog) = shell_with(700, "t04");
        shell.credit_line = true;
        shell.open_trip_garage(&catalog);
        let before = shell.garage.clone();
        mount(&mut shell, &catalog, 0);
        mount(&mut shell, &catalog, 0);
        assert_eq!(shell.trip_refusal(&before, &catalog), None);
        shell.close_trip_garage(&catalog, true);
        assert_eq!(shell.trip_cash, 700);
    }

    #[test]
    fn wave255_trip_garage_charges_refunds_and_gives_the_free_car_back() {
        let (mut shell, catalog) = shell_with(700, "t04");
        shell.garage.variant_name = "My free car".into();
        shell.open_trip_garage(&catalog);
        assert_eq!(shell.trip_balance(&catalog), Some(700));

        // One part is affordable, two are not.
        let before = shell.garage.clone();
        mount(&mut shell, &catalog, 0);
        assert_eq!(shell.trip_refusal(&before, &catalog), None);
        assert_eq!(shell.trip_balance(&catalog), Some(200));
        let before = shell.garage.clone();
        mount(&mut shell, &catalog, 0);
        assert_eq!(
            shell.trip_refusal(&before, &catalog),
            Some("You can't afford that.")
        );
        shell.garage = before;

        shell.close_trip_garage(&catalog, true);
        assert_eq!(shell.trip_cash, 200);
        assert_eq!(shell.screen, ShellScreen::MatchResult);
        assert_eq!(shell.garage.variant_name, "My free car");
        let car = shell.trip_launch_car("t04").expect("the bought car");
        assert!(car.text.contains(&catalog.garage.weapons[0].id));
        assert!(shell.trip_launch_car("t01").is_none());
        assert!(shell.trip_launch_car("m04").is_none());
        assert_eq!(shell.trip_launch_cash("t01"), 0);

        // Cancelling keeps cash and car.
        let bought = shell.trip_car.clone();
        shell.open_trip_garage(&catalog);
        shell.garage.placements.clear();
        shell.close_trip_garage(&catalog, false);
        assert_eq!((shell.trip_cash, &shell.trip_car), (200, &bought));
    }

    #[test]
    fn wave281_an_earlier_mission_is_replayed_with_the_car_of_that_time() {
        let (mut shell, _) = shell_with(300, "t04");
        let car = |name: &str| {
            Some(TripCar {
                vdf: name.into(),
                text: String::new(),
            })
        };
        shell.trip_car = car("old.vdf");
        shell.keep_trip_checkpoint();
        // Still the present mission: what the garage did since counts.
        shell.trip_cash = 250;
        assert_eq!(shell.trip_launch_cash("t04"), 250);

        shell.last_trip_mission = Some("t05".into());
        (shell.trip_cash, shell.trip_car) = (9000, car("new.vdf"));
        shell.keep_trip_checkpoint();
        assert_eq!(shell.trip_launch_cash("t04"), 300);
        assert_eq!(shell.trip_launch_car("t04").unwrap().vdf, "old.vdf");
        assert_eq!(shell.trip_launch_cash("t05"), 9000);
        assert_eq!(shell.trip_launch_car("t05").unwrap().vdf, "new.vdf");
        assert!(shell.drives_trip_car("t05") && !shell.drives_trip_car("t04"));
        assert!(!shell.drives_trip_car("t01") && !shell.drives_trip_car("m10"));
        // Nothing was kept for this one.
        assert_eq!(shell.trip_launch_cash("t03"), 9000);
    }

    #[test]
    fn wave255_trip_garage_sells_parts_from_their_mission_on() {
        for (place, on_sale) in [("t07", false), ("t08", true)] {
            let (mut shell, catalog) = shell_with(9000, place);
            assert!(shell.part_on_sale(&catalog.garage.weapons[1]));
            shell.open_trip_garage(&catalog);
            assert_eq!(shell.part_on_sale(&catalog.garage.weapons[1]), on_sale);
            let before = shell.garage.clone();
            mount(&mut shell, &catalog, 1);
            assert_eq!(shell.trip_refusal(&before, &catalog).is_none(), on_sale);
        }
    }
}
