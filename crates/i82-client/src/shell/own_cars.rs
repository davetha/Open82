//! The player's own variants, listed after a car's stock ones in the garage.

use i82_sim::catalog::VehicleCatalogEntry;

use super::state::{ShellCatalogRes, ShellState};

/// Enough for a few builds of every car, and small enough for a browser's storage.
pub const MAX_OWN_CARS: usize = 60;
pub const MAX_NAME: usize = 24;

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct OwnCar {
    /// The stock car it is built on.
    pub vdf: String,
    pub name: String,
    pub text: String,
}

impl OwnCar {
    fn is(&self, vdf: &str, name: &str) -> bool {
        self.vdf.eq_ignore_ascii_case(vdf) && self.name.eq_ignore_ascii_case(name)
    }

    pub fn is_sound(&self) -> bool {
        self.text.len() <= 8192 && i82_formats::ascii::parse_vdf(&self.text).is_ok()
    }
}

/// Adds a save file's cars. One with the same name replaces this device's.
pub fn merge(own: &mut Vec<OwnCar>, file: Vec<OwnCar>) {
    for car in file {
        match own.iter().position(|c| c.is(&car.vdf, &car.name)) {
            Some(same) => own[same] = car,
            None if own.len() < MAX_OWN_CARS => own.push(car),
            None => {}
        }
    }
}

impl ShellState {
    fn own_cars_of<'a>(&'a self, vdf: &'a str) -> impl Iterator<Item = (usize, &'a OwnCar)> {
        let all = self.own_cars.iter().enumerate();
        all.filter(move |(_, c)| c.vdf.eq_ignore_ascii_case(vdf))
    }

    /// Stock and own variants together.
    pub fn variant_count(&self, car: &VehicleCatalogEntry) -> usize {
        car.variants.len() + self.own_cars_of(&car.vdf).count()
    }

    /// Where the chosen variant stands in `own_cars`, if it is one of the player's.
    pub fn chosen_own_car(&self, car: &VehicleCatalogEntry) -> Option<usize> {
        let nth = self.garage.variant_idx.checked_sub(car.variants.len())?;
        Some(self.own_cars_of(&car.vdf).nth(nth)?.0)
    }

    pub fn load_garage_variant(
        &mut self,
        car: &VehicleCatalogEntry,
        idx: usize,
        catalog: &ShellCatalogRes,
    ) -> Result<String, String> {
        let own = idx
            .checked_sub(car.variants.len())
            .and_then(|nth| self.own_cars_of(&car.vdf).nth(nth))
            .map(|(_, c)| c.text.clone());
        let Some(text) = own else {
            let lost = self.lost_features;
            self.garage.load_variant(car, idx, &catalog.garage, lost);
            return Ok(self.garage.variant_name.clone());
        };
        let mut garage = self.garage.clone();
        let (_, loaded) = garage.load_from_vdf_text(
            &text,
            std::slice::from_ref(car),
            &catalog.garage,
            self.lost_features,
        )?;
        garage.variant_idx = idx;
        garage.dirty_custom_vdf = false;
        self.garage = garage;
        // What follows the car's name are the parts that had to stay out.
        let left_out = loaded.strip_prefix(&car.name).unwrap_or_default();
        Ok(format!("{}{left_out}", self.garage.variant_name))
    }

    /// Keeps the car in the garage as an own variant. Only the one being edited is overwritten.
    pub fn keep_own_car(&mut self, catalog: &ShellCatalogRes) -> Result<String, String> {
        let car = self.current_vehicle(catalog);
        let base = clean_name(&self.garage.variant_name);
        let chosen = self
            .chosen_own_car(&car)
            .filter(|&i| self.own_cars[i].is(&car.vdf, &base));
        if chosen.is_none() && self.own_cars.len() >= MAX_OWN_CARS {
            return Err(format!(
                "You have {MAX_OWN_CARS} own cars. Delete one first."
            ));
        }
        let taken = |name: &str| {
            let mut stock = car.variants.iter();
            stock.any(|v| v.variant_name.trim().eq_ignore_ascii_case(name))
                || self.own_cars.iter().any(|c| c.is(&car.vdf, name))
        };
        let name = if chosen.is_some() || !taken(&base) {
            base
        } else {
            (2..)
                .map(|n| format!("{base} #{n}"))
                .find(|n| !taken(n))
                .expect("the list is finite")
        };
        self.garage.variant_name = name.clone();
        let text = self.current_loadout(catalog).1;
        let kept = OwnCar {
            vdf: car.vdf.clone(),
            name: name.clone(),
            text,
        };
        match chosen {
            Some(i) => self.own_cars[i] = kept,
            None => {
                self.own_cars.push(kept);
                self.garage.variant_idx = self.variant_count(&car) - 1;
            }
        }
        self.garage.dirty_custom_vdf = false;
        Ok(name)
    }

    /// Takes the chosen own variant off the list and goes back to the stock car.
    pub fn delete_own_car(&mut self, catalog: &ShellCatalogRes) -> Option<String> {
        let car = self.current_vehicle(catalog);
        let gone = self.own_cars.remove(self.chosen_own_car(&car)?);
        self.garage
            .load_vehicle(&car, &catalog.garage, self.lost_features);
        Some(gone.name)
    }
}

/// Without the signs that mean something in a car file.
fn clean_name(name: &str) -> String {
    let name: String = name
        .chars()
        .filter(|c| !c.is_control() && !"{}=;\"/\\".contains(*c))
        .take(MAX_NAME)
        .collect();
    match name.trim() {
        "" => "My car".into(),
        name => name.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use i82_sim::catalog::build_garage_catalog;

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave290_own_cars_are_kept_loaded_and_deleted() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        let vfs = i82_vfs::LocalDirProvider::open(dir).expect("open vfs");
        let catalog = ShellCatalogRes {
            garage: build_garage_catalog(&vfs, Some(dir.as_ref())),
            loaded: true,
            ..Default::default()
        };
        let mut shell = ShellState::new(
            true,
            "m10".into(),
            i82_sim::modes::GameMode::KillFest,
            None,
            crate::KeyBindings::default(),
        );
        shell.select_default_vehicle(&catalog);
        let car = shell.current_vehicle(&catalog);
        let stock = car.variants.len();
        let stock_name = shell.garage.variant_name.clone();

        // A stock name is never taken over, and a second copy never overwrites the first.
        shell.garage.engine = 2;
        let first = shell.keep_own_car(&catalog).unwrap();
        assert_eq!(first, format!("{} #2", clean_name(&stock_name)));
        assert!(!shell.garage.dirty_custom_vdf);
        shell.load_garage_variant(&car, 0, &catalog).unwrap();
        shell.garage.variant_name = first.clone();
        let second = shell.keep_own_car(&catalog).unwrap();
        assert_ne!(first, second);
        assert_eq!(shell.variant_count(&car), stock + 2);

        let parts = shell.garage.placements.len();
        shell.load_garage_variant(&car, stock, &catalog).unwrap();
        assert_eq!(
            (shell.garage.engine, &shell.garage.variant_name),
            (2, &first)
        );
        assert!(!shell.garage.dirty_custom_vdf);

        // Changing it and keeping it again updates the same entry.
        shell.garage.engine = 1;
        assert_eq!(shell.keep_own_car(&catalog).unwrap(), first);
        assert_eq!(shell.variant_count(&car), stock + 2);
        shell
            .load_garage_variant(&car, stock + 1, &catalog)
            .unwrap();
        assert_eq!(shell.garage.placements.len(), parts);
        shell.load_garage_variant(&car, stock, &catalog).unwrap();
        assert_eq!(shell.garage.engine, 1);

        assert_eq!(shell.delete_own_car(&catalog), Some(first));
        assert_eq!(shell.variant_count(&car), stock + 1);
        assert_eq!(shell.delete_own_car(&catalog), None);
    }

    #[test]
    fn wave290_names_cannot_break_the_car_file() {
        assert_eq!(clean_name(" a{b}=c//d\n "), "abcd");
        assert_eq!(clean_name("{}"), "My car");
        assert_eq!(clean_name(&"x".repeat(99)).len(), MAX_NAME);
    }

    #[test]
    fn wave290_importing_cars_keeps_the_ones_already_here() {
        let car = |name: &str, text: &str| OwnCar {
            vdf: "a.vdf".into(),
            name: name.into(),
            text: text.into(),
        };
        let mut own = vec![car("one", "old"), car("two", "here")];
        merge(&mut own, vec![car("One", "new"), car("three", "")]);
        let names: Vec<_> = own.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["One", "two", "three"]);
        assert_eq!(own[0].text, "new");
    }
}
