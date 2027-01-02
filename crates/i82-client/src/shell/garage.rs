use std::collections::BTreeMap;

use i82_formats::ascii::{ChassisGridDef, GridSpace, MountedItem};
use i82_sim::catalog::{
    GarageCatalog, VehicleCatalogEntry, VehicleVariantEntry, WeaponCatalogEntry,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartDrop {
    Mounted(usize),
    Removed,
    NoFit,
    Nothing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedPart {
    pub space_name: String,
    pub part_id: String,
    pub x: u32,
    pub y: u32,
}

#[derive(Debug, Clone, Default)]
pub struct GarageTotals {
    pub cost: u32,
    pub weight: u32,
    pub armor: u32,
    pub hp: u32,
    pub internal_used: u32,
}

#[derive(Debug, Clone)]
pub struct GarageEditorState {
    pub vehicle_vdf: String,
    pub variant_name: String,
    pub engine: u32,
    pub transmission: u32,
    pub suspension: u32,
    pub brakes: u32,
    pub paint: Option<String>,
    pub placements: Vec<PlacedPart>,
    pub active_space_idx: usize,
    pub part_filter: u8,
    pub selected_part_idx: usize,
    pub part_page: usize,
    pub variant_idx: usize,
    pub chassis_class_filter: usize,
    pub chassis_page: usize,
    pub dirty_custom_vdf: bool,
    /// The trip allows two shields and any number of specials (shell 0x1000b52f).
    pub trip_limits: bool,
}

impl Default for GarageEditorState {
    fn default() -> Self {
        Self {
            vehicle_vdf: "litstock.vdf".to_string(),
            variant_name: "Custom".to_string(),
            engine: 0,
            transmission: 0,
            suspension: 0,
            brakes: 0,
            paint: None,
            placements: Vec::new(),
            active_space_idx: 0,
            part_filter: 0,
            selected_part_idx: 0,
            part_page: 0,
            variant_idx: 0,
            chassis_class_filter: 0,
            chassis_page: 0,
            dirty_custom_vdf: false,
            trip_limits: false,
        }
    }
}

pub fn lost_vault_garage_vehicles() -> Vec<VehicleCatalogEntry> {
    vec![
        VehicleCatalogEntry {
            vdf: "lostbike.vdf".into(),
            name: "[LOST] '81 Messernacht Cut Bike".into(),
            description: "Reconstructed from shipped ui565.zfs cftbik01/02.rim bike bays.".into(),
            class: "Lost".into(),
            grid_key: "Bike".into(),
            chassis: "cshiva.cdf".into(),
            cost: 12_500,
            weight_lb: 1150.0,
            armor: 6500,
            internal: 5500,
            engine_power: 420.0,
            engine_power_tiers: vec![420.0, 520.0, 610.0, 700.0],
            coef_drag: 6.0,
            snap_file: String::new(),
            silhouette_file: "cftbik01.rim".into(),
            paints: vec![],
            custom_paints: vec![],
            weapons: vec!["Light_Machine_Gun".into(), "Rocket_Launcher".into()],
            variants: vec![VehicleVariantEntry {
                vdf: "lostbike.vdf".into(),
                variant_name: "Cut Bike Prototype".into(),
                cost: 0,
                engine: 2,
                transmission: 2,
                suspension: 0,
                brakes: 0,
                paint: None,
                weapons: vec![
                    MountedItem {
                        mount: "Front".into(),
                        name: "Light_Machine_Gun".into(),
                        x: 0,
                        y: 0,
                        extra_fields: vec![],
                    },
                    MountedItem {
                        mount: "Back1".into(),
                        name: "Rocket_Launcher".into(),
                        x: 0,
                        y: 0,
                        extra_fields: vec![],
                    },
                ],
                specials: vec![MountedItem {
                    mount: "Front".into(),
                    name: "NO2_Special_1".into(),
                    x: 0,
                    y: 2,
                    extra_fields: vec![],
                }],
                shields: vec![],
            }],
        },
        VehicleCatalogEntry {
            vdf: "ufogen01.vdf".into(),
            name: "[LOST] Area 49 UFO".into(),
            description: "Mission-only flying saucer with plasma laser & missiles.".into(),
            class: "Lost".into(),
            grid_key: "Other".into(),
            chassis: "cheliufo.cdf".into(),
            cost: 82_000,
            weight_lb: 4200.0,
            armor: 18_000,
            internal: 12_000,
            engine_power: 1200.0,
            engine_power_tiers: vec![1200.0, 1400.0, 1600.0, 1800.0],
            coef_drag: 4.0,
            snap_file: String::new(),
            silhouette_file: "svcwcr04.rim".into(),
            paints: vec![],
            custom_paints: vec![],
            weapons: vec![],
            variants: vec![VehicleVariantEntry {
                vdf: "ufogen01.vdf".into(),
                variant_name: "1999 Disc Vault".into(),
                cost: 0,
                engine: 2,
                transmission: 2,
                suspension: 2,
                brakes: 2,
                paint: None,
                weapons: vec![
                    MountedItem {
                        mount: "Front".into(),
                        name: "Cutting_Laser".into(),
                        x: 0,
                        y: 0,
                        extra_fields: vec![],
                    },
                    MountedItem {
                        mount: "Top_Turret".into(),
                        name: "Turreted_Radar_Missile_Launcher".into(),
                        x: 0,
                        y: 0,
                        extra_fields: vec![],
                    },
                ],
                specials: vec![MountedItem {
                    mount: "Front".into(),
                    name: "NO2_Special_2".into(),
                    x: 2,
                    y: 0,
                    extra_fields: vec![],
                }],
                shields: vec![],
            }],
        },
        VehicleCatalogEntry {
            vdf: "helgen01.vdf".into(),
            name: "[LOST] Attack Helicopter".into(),
            description: "Mission-only attack helicopter with rotorcraft flight.".into(),
            class: "Lost".into(),
            grid_key: "Other".into(),
            chassis: "chelicop1.cdf".into(),
            cost: 85_000,
            weight_lb: 6800.0,
            armor: 20_000,
            internal: 12_000,
            engine_power: 1400.0,
            engine_power_tiers: vec![1400.0, 1550.0, 1700.0, 1900.0],
            coef_drag: 8.0,
            snap_file: String::new(),
            silhouette_file: "svcwcr04.rim".into(),
            paints: vec![],
            custom_paints: vec![],
            weapons: vec![],
            variants: vec![],
        },
        VehicleCatalogEntry {
            vdf: "rbtgen01.vdf".into(),
            name: "[LOST] '82rina Giant Boss Robot".into(),
            description: "Mission-only two-legged boss robot.".into(),
            class: "Lost".into(),
            grid_key: "Other".into(),
            chassis: "crobot.cdf".into(),
            cost: 95_000,
            weight_lb: 14_000.0,
            armor: 28_000,
            internal: 18_000,
            engine_power: 1800.0,
            engine_power_tiers: vec![1800.0, 2100.0, 2400.0, 2800.0],
            coef_drag: 10.0,
            snap_file: String::new(),
            silhouette_file: "svcwcr04.rim".into(),
            paints: vec![],
            custom_paints: vec![],
            weapons: vec![],
            variants: vec![],
        },
    ]
}

pub fn bike_chassis_grid() -> ChassisGridDef {
    ChassisGridDef {
        chassis_size: Some(0),
        num_internal_comp: 1,
        chassis_image: "cftbik01.rim".into(),
        spaces: vec![
            GridSpace {
                name: "FrontSpace".into(),
                x: 438,
                y: 120,
                width: 2,
                height: 3,
                mask: 0xfc00_0000,
                filename: "cftbik01.rim".into(),
                image_width: 45,
                image_height: 67,
                max_cell: 6,
                turreted: false,
            },
            GridSpace {
                name: "IntSpace1".into(),
                x: 438,
                y: 242,
                width: 2,
                height: 2,
                mask: 0xf000_0000,
                filename: "svcgric4.rim".into(),
                image_width: 45,
                image_height: 45,
                max_cell: 4,
                turreted: false,
            },
            GridSpace {
                name: "RearSpace1".into(),
                x: 438,
                y: 344,
                width: 2,
                height: 2,
                mask: 0xf000_0000,
                filename: "cftbik02.rim".into(),
                image_width: 45,
                image_height: 45,
                max_cell: 4,
                turreted: false,
            },
        ],
        ..Default::default()
    }
}

pub fn canonical_space_to_vdf_mount(space_name: &str, part: &WeaponCatalogEntry) -> String {
    let s = space_name.to_ascii_lowercase();
    let mp = part.mount_point.to_ascii_lowercase();
    match s.as_str() {
        "frontspace" => {
            if mp == "bumper" {
                "Bumper".into()
            } else {
                "Front".into()
            }
        }
        "roofspace" => {
            if part.turreted || part.id.to_ascii_lowercase().starts_with("turreted_") {
                "Top_Turret".into()
            } else {
                "Top".into()
            }
        }
        "rearspace1" => {
            if mp == "dropper" {
                "Dropper1".into()
            } else {
                "Back1".into()
            }
        }
        "rearspace2" => {
            if mp == "dropper" {
                "Dropper2".into()
            } else {
                "Back2".into()
            }
        }
        _ => space_name.to_string(),
    }
}

pub fn vdf_mount_to_space_name(mount: &str, spaces: &[GridSpace]) -> String {
    let m = mount.trim().to_ascii_lowercase();
    let has = |n: &str| spaces.iter().any(|s| s.name.eq_ignore_ascii_case(n));
    match m.as_str() {
        "front" | "bumper" | "frontspace" => "FrontSpace".into(),
        "top" | "top_turret" | "roof" | "roofspace" => "RoofSpace".into(),
        "back1" | "dropper1" | "back" | "rear" | "rearspace1" => "RearSpace1".into(),
        "back2" | "dropper2" | "rearspace2" => {
            if has("RearSpace2") {
                "RearSpace2".into()
            } else {
                "RearSpace1".into()
            }
        }
        "intspace1" | "internal1" | "internal" => "IntSpace1".into(),
        "intspace2" | "internal2" => "IntSpace2".into(),
        "intspace3" | "internal3" => "IntSpace3".into(),
        _ => spaces
            .first()
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "FrontSpace".into()),
    }
}

pub fn part_allowed_in_space(part: &WeaponCatalogEntry, space: &GridSpace) -> bool {
    let s = space.name.to_ascii_lowercase();
    let mp = part.mount_point.to_ascii_lowercase();
    if mp == "bumper" {
        return s == "frontspace";
    }
    if mp == "dropper" {
        return s == "rearspace1" || s == "rearspace2";
    }
    if part.turreted {
        return s == "roofspace" && space.turreted;
    }
    if part.item_type == 2 {
        if part.file_stem == "garmor" {
            return true;
        }
        // t21's egg1.vdf and t25's t25opp1.vdf carry one under the bonnet.
        return s.starts_with("intspace") || s == "frontspace";
    }
    if part.item_type == 1 {
        return s.starts_with("intspace")
            || s == "roofspace"
            || s == "frontspace"
            || s.starts_with("rearspace");
    }
    s == "frontspace" || s == "roofspace" || s.starts_with("rearspace")
}

pub fn find_weapon<'a>(
    weapons: &'a [WeaponCatalogEntry],
    key: &str,
) -> Option<&'a WeaponCatalogEntry> {
    let low = key.trim().to_ascii_lowercase();
    weapons.iter().find(|w| {
        w.id.eq_ignore_ascii_case(&low)
            || w.file_stem.eq_ignore_ascii_case(&low)
            || w.name.eq_ignore_ascii_case(&low)
    })
}

pub fn grid_for_vehicle(
    catalog: &GarageCatalog,
    car: &VehicleCatalogEntry,
) -> Option<ChassisGridDef> {
    if car.grid_key.eq_ignore_ascii_case("Bike") {
        return Some(bike_chassis_grid());
    }
    catalog
        .grids
        .get(&car.grid_key)
        .or_else(|| catalog.grids.get(&car.class))
        .or_else(|| catalog.grids.values().next())
        .cloned()
}

pub fn mask_bit_msb(mask: u32, width: u32, x: u32, y: u32) -> bool {
    if mask == 0 {
        return true;
    }
    let idx = y * width + x;
    if idx >= 32 {
        return false;
    }
    ((mask >> (31 - idx)) & 1) != 0
}

pub fn cell_usable(space: &GridSpace, x: u32, y: u32) -> bool {
    if x >= space.width || y >= space.height {
        return false;
    }
    mask_bit_msb(space.mask, space.width, x, y)
}

pub fn part_cell_filled(part: &WeaponCatalogEntry, dx: u32, dy: u32) -> bool {
    if dx >= part.width || dy >= part.height {
        return false;
    }
    mask_bit_msb(part.mask, part.width, dx, dy)
}

impl GarageEditorState {
    pub fn load_vehicle(
        &mut self,
        car: &VehicleCatalogEntry,
        catalog: &GarageCatalog,
        include_lost: bool,
    ) {
        let default_idx = car
            .variants
            .iter()
            .position(|v| !v.weapons.is_empty() || !v.specials.is_empty())
            .unwrap_or(0);
        self.load_variant(car, default_idx, catalog, include_lost);
        if self.placements.is_empty() {
            self.fit_starter_kit(car, catalog, include_lost);
        }
    }

    /// The car as a mission hands it out: its own file, with the starter kit if that is bare.
    pub fn load_as_handed_out(
        &mut self,
        car: &VehicleCatalogEntry,
        catalog: &GarageCatalog,
        include_lost: bool,
    ) {
        let own = car
            .variants
            .iter()
            .position(|v| v.vdf.eq_ignore_ascii_case(&car.vdf))
            .unwrap_or(0);
        self.load_variant(car, own, catalog, include_lost);
        if self.placements.is_empty() {
            self.fit_starter_kit(car, catalog, include_lost);
        }
    }

    /// Every stock car file is unarmed. One that is handed out ready to drive gets the same kit
    /// the simulation gives a bare car (`build_session_loadout`), as parts you can take off.
    fn fit_starter_kit(
        &mut self,
        car: &VehicleCatalogEntry,
        catalog: &GarageCatalog,
        include_lost: bool,
    ) {
        let weapons = weapons_with_lost(catalog, include_lost);
        let spaces = grid_for_vehicle(catalog, car)
            .map(|g| g.spaces)
            .unwrap_or_default();
        for (id, bays) in [
            ("Light_Machine_Gun", ["frontspace", "roofspace"]),
            ("Rocket_Launcher", ["roofspace", "frontspace"]),
            ("IR_Missile_Launcher", ["roofspace", "frontspace"]),
            ("Oil_Dropper", ["rearspace1", "rearspace2"]),
            ("gspno2_1", ["intspace1", "intspace2"]),
            ("gspflar1", ["intspace1", "intspace2"]),
        ] {
            let Some(part) = find_weapon(&weapons, id) else {
                continue;
            };
            let _fitted = bays.iter().any(|bay| {
                spaces
                    .iter()
                    .find(|s| s.name.eq_ignore_ascii_case(bay))
                    .is_some_and(|s| self.try_auto_place_in_grid(&spaces, s, part, &weapons))
            });
        }
        self.dirty_custom_vdf = false;
    }

    pub fn load_variant(
        &mut self,
        car: &VehicleCatalogEntry,
        variant_idx: usize,
        catalog: &GarageCatalog,
        include_lost: bool,
    ) {
        self.vehicle_vdf = car.vdf.clone();
        self.active_space_idx = 0;
        self.part_page = 0;
        self.placements.clear();
        self.dirty_custom_vdf = false;

        let all_weapons = weapons_with_lost(catalog, include_lost);
        let grid = grid_for_vehicle(catalog, car);
        let spaces = grid.map(|g| g.spaces).unwrap_or_default();

        let clamped = variant_idx.min(car.variants.len().saturating_sub(1));
        self.variant_idx = clamped;
        if let Some(var) = car.variants.get(clamped) {
            self.variant_name = var.variant_name.clone();
            self.engine = var.engine;
            self.transmission = var.transmission;
            self.suspension = var.suspension;
            self.brakes = var.brakes;
            self.paint = var.paint.clone().or_else(|| car.paints.first().cloned());

            for item in var
                .weapons
                .iter()
                .chain(var.specials.iter())
                .chain(var.shields.iter())
            {
                if let Some(wp) = find_weapon(&all_weapons, &item.name) {
                    let space_name = vdf_mount_to_space_name(&item.mount, &spaces);
                    self.placements.push(PlacedPart {
                        space_name,
                        part_id: wp.id.clone(),
                        x: item.x.max(0) as u32,
                        y: item.y.max(0) as u32,
                    });
                }
            }
        } else {
            self.variant_name = "Custom".to_string();
            self.engine = 0;
            self.transmission = 0;
            self.suspension = 0;
            self.brakes = 0;
            self.paint = car.paints.first().cloned();
        }
    }

    /// Imports any retail or custom `.vdf` text into the Garage editor, matching its
    /// chassis to `vehicles`, applying upgrades, and restoring every mounted weapon/special/shield.
    pub fn load_from_vdf_text(
        &mut self,
        vdf_text: &str,
        vehicles: &[VehicleCatalogEntry],
        catalog: &GarageCatalog,
        include_lost: bool,
    ) -> Result<(usize, String), String> {
        let parsed = i82_formats::ascii::parse_vdf(vdf_text).map_err(|e| format!("{e}"))?;
        let wanted_chassis = parsed.chassis.trim().to_ascii_lowercase();
        // The restored bike shares a car's chassis, so the variant's name goes first.
        let same_chassis =
            |v: &VehicleCatalogEntry| v.chassis.trim().eq_ignore_ascii_case(&wanted_chassis);
        let (veh_idx, car) = vehicles
            .iter()
            .enumerate()
            .find(|(_, v)| {
                same_chassis(v)
                    && v.variants.iter().any(|var| {
                        var.variant_name
                            .trim()
                            .eq_ignore_ascii_case(parsed.variant_name.trim())
                    })
            })
            .or_else(|| vehicles.iter().enumerate().find(|(_, v)| same_chassis(v)))
            .or_else(|| {
                let stem = wanted_chassis.trim_end_matches(".cdf");
                vehicles.iter().enumerate().find(|(_, v)| {
                    v.chassis
                        .trim()
                        .to_ascii_lowercase()
                        .trim_end_matches(".cdf")
                        == stem
                })
            })
            .ok_or_else(|| format!("Unknown vehicle chassis '{}' in .VDF", parsed.chassis))?;

        self.vehicle_vdf = car.vdf.clone();
        self.variant_name = if parsed.variant_name.trim().is_empty() {
            "Imported Custom".to_string()
        } else {
            parsed.variant_name.trim().to_string()
        };
        self.variant_idx = 0;
        self.engine = parsed.engine;
        self.transmission = parsed.transmission;
        self.suspension = parsed.suspension;
        self.brakes = parsed.brakes;
        self.active_space_idx = 0;
        self.part_page = 0;
        self.placements.clear();
        self.paint = parsed
            .paint
            .clone()
            .filter(|p| !p.trim().is_empty())
            .or_else(|| car.paints.first().cloned());

        let (mut unknown, mut misfits) = (Vec::new(), Vec::new());
        let all_weapons = weapons_with_lost(catalog, include_lost);
        let spaces = grid_for_vehicle(catalog, car)
            .map(|g| g.spaces)
            .unwrap_or_default();
        for item in parsed
            .weapons
            .iter()
            .chain(parsed.specials.iter())
            .chain(parsed.shields.iter())
        {
            if let Some(wp) = find_weapon(&all_weapons, &item.name) {
                let space_name = vdf_mount_to_space_name(&item.mount, &spaces);
                let (x, y) = (item.x.max(0) as u32, item.y.max(0) as u32);
                let fits = spaces.is_empty()
                    || spaces
                        .iter()
                        .find(|s| s.name.eq_ignore_ascii_case(&space_name))
                        .is_some_and(|s| {
                            self.can_place_in_grid(&spaces, s, wp, x, y, &all_weapons)
                        });
                if fits {
                    self.placements.push(PlacedPart {
                        space_name,
                        part_id: wp.id.clone(),
                        x,
                        y,
                    });
                } else {
                    misfits.push(wp.name.clone());
                }
            } else {
                unknown.push(item.name.replace('_', " "));
            }
        }
        self.dirty_custom_vdf = true;
        let mut loaded = car.name.clone();
        if !unknown.is_empty() {
            loaded = format!("{loaded} (left out unknown parts: {})", unknown.join(", "));
        }
        if !misfits.is_empty() {
            loaded = format!("{loaded} (did not fit: {})", misfits.join(", "));
        }
        Ok((veh_idx, loaded))
    }

    pub fn used_cells_in_space(&self, space_name: &str, weapons: &[WeaponCatalogEntry]) -> u32 {
        let mut count = 0u32;
        for pl in &self.placements {
            if !pl.space_name.eq_ignore_ascii_case(space_name) {
                continue;
            }
            if let Some(wp) = find_weapon(weapons, &pl.part_id) {
                for dy in 0..wp.height {
                    for dx in 0..wp.width {
                        if part_cell_filled(wp, dx, dy) {
                            count += 1;
                        }
                    }
                }
            }
        }
        count
    }

    pub fn reserved_internal_cells(&self) -> u32 {
        self.engine + self.transmission + self.suspension + self.brakes
    }

    /// Retail P1-15: each Engine/Trans/Susp/Brakes tier above Stock reserves one internal cell
    /// starting from the end of IntSpace3 backward through IntSpace2 and IntSpace1.
    pub fn internal_cell_locked(
        &self,
        spaces: &[GridSpace],
        space_name: &str,
        x: u32,
        y: u32,
    ) -> bool {
        let reserved = self.reserved_internal_cells();
        if reserved == 0 || !space_name.to_ascii_lowercase().starts_with("intspace") {
            return false;
        }
        let mut cells: Vec<(String, u32, u32)> = Vec::new();
        for name in ["IntSpace1", "IntSpace2", "IntSpace3"] {
            if let Some(sp) = spaces.iter().find(|s| s.name.eq_ignore_ascii_case(name)) {
                let mut added = 0u32;
                let cap = if sp.max_cell > 0 {
                    sp.max_cell
                } else {
                    sp.width * sp.height
                };
                for cy in 0..sp.height {
                    for cx in 0..sp.width {
                        if cell_usable(sp, cx, cy) && added < cap {
                            cells.push((sp.name.clone(), cx, cy));
                            added += 1;
                        }
                    }
                }
            }
        }
        let total = cells.len();
        let lock_count = (reserved as usize).min(total);
        cells[total - lock_count..]
            .iter()
            .any(|(sn, cx, cy)| sn.eq_ignore_ascii_case(space_name) && *cx == x && *cy == y)
    }

    pub fn open_internal_cells_in_space(&self, spaces: &[GridSpace], sp: &GridSpace) -> u32 {
        let mut open = 0u32;
        let cap = if sp.max_cell > 0 {
            sp.max_cell
        } else {
            sp.width * sp.height
        };
        let mut seen = 0u32;
        for y in 0..sp.height {
            for x in 0..sp.width {
                if cell_usable(sp, x, y) && seen < cap {
                    seen += 1;
                    if !self.internal_cell_locked(spaces, &sp.name, x, y) {
                        open += 1;
                    }
                }
            }
        }
        open.clamp(0, 4)
    }

    pub fn can_place_in_grid(
        &self,
        spaces: &[GridSpace],
        space: &GridSpace,
        part: &WeaponCatalogEntry,
        x: u32,
        y: u32,
        weapons: &[WeaponCatalogEntry],
    ) -> bool {
        if !self.can_place(space, part, x, y, weapons) {
            return false;
        }
        if space.name.to_ascii_lowercase().starts_with("intspace") {
            for dy in 0..part.height {
                for dx in 0..part.width {
                    if part_cell_filled(part, dx, dy)
                        && self.internal_cell_locked(spaces, &space.name, x + dx, y + dy)
                    {
                        return false;
                    }
                }
            }
        }
        true
    }

    pub fn try_place_in_grid(
        &mut self,
        spaces: &[GridSpace],
        space: &GridSpace,
        part: &WeaponCatalogEntry,
        x: u32,
        y: u32,
        weapons: &[WeaponCatalogEntry],
    ) -> bool {
        if !self.can_place_in_grid(spaces, space, part, x, y, weapons) {
            return false;
        }
        self.placements.push(PlacedPart {
            space_name: space.name.clone(),
            part_id: part.id.clone(),
            x,
            y,
        });
        self.dirty_custom_vdf = true;
        true
    }

    /// Mounts `part` for a click on cell (`x`, `y`): there if it fits, else in the nearest
    /// position covering that cell. Odd shapes such as the L.A.R.S. Up-link have no square in
    /// their top-left corner, so their only position cannot be clicked directly.
    pub fn try_place_under_click(
        &mut self,
        spaces: &[GridSpace],
        space: &GridSpace,
        part: &WeaponCatalogEntry,
        x: u32,
        y: u32,
        weapons: &[WeaponCatalogEntry],
    ) -> bool {
        if self.try_place_in_grid(spaces, space, part, x, y, weapons) {
            return true;
        }
        let mut offsets: Vec<(u32, u32)> = (0..part.height.min(y + 1))
            .flat_map(|dy| (0..part.width.min(x + 1)).map(move |dx| (dx, dy)))
            .filter(|&(dx, dy)| part_cell_filled(part, dx, dy))
            .collect();
        offsets.sort_by_key(|&(dx, dy)| dx + dy);
        offsets
            .into_iter()
            .any(|(dx, dy)| self.try_place_in_grid(spaces, space, part, x - dx, y - dy, weapons))
    }

    /// Drops a dragged part, `from` its old place if it was already mounted. A part that does
    /// not fit goes back; one dropped beside the car comes off. Returns what happened.
    #[allow(clippy::too_many_arguments)]
    pub fn drop_part(
        &mut self,
        spaces: &[GridSpace],
        part: &WeaponCatalogEntry,
        from: Option<(usize, u32, u32)>,
        corners: &[(usize, u32, u32)],
        under: Option<(usize, u32, u32)>,
        off_car: bool,
        weapons: &[WeaponCatalogEntry],
    ) -> PartDrop {
        let lifted = from
            .and_then(|(bay, x, y)| self.index_at(&spaces.get(bay)?.name, x, y, weapons))
            .map(|i| self.placements.remove(i));
        for &(bay, x, y) in corners {
            if let Some(space) = spaces.get(bay)
                && self.try_place_in_grid(spaces, space, part, x, y, weapons)
            {
                return PartDrop::Mounted(bay);
            }
        }
        if let Some((bay, x, y)) = under
            && let Some(space) = spaces.get(bay)
            && self.try_place_under_click(spaces, space, part, x, y, weapons)
        {
            return PartDrop::Mounted(bay);
        }
        match lifted {
            Some(_) if off_car => {
                self.dirty_custom_vdf = true;
                PartDrop::Removed
            }
            Some(placed) => {
                self.placements.push(placed);
                PartDrop::NoFit
            }
            None if off_car => PartDrop::Nothing,
            None => PartDrop::NoFit,
        }
    }

    pub fn try_auto_place_in_grid(
        &mut self,
        spaces: &[GridSpace],
        space: &GridSpace,
        part: &WeaponCatalogEntry,
        weapons: &[WeaponCatalogEntry],
    ) -> bool {
        for y in 0..space.height {
            for x in 0..space.width {
                if self.try_place_in_grid(spaces, space, part, x, y, weapons) {
                    return true;
                }
            }
        }
        false
    }

    /// Evicts any mounted internal parts overlapping newly locked upgrade cells.
    /// Returns the names of the parts that no longer fit.
    pub fn evict_locked_internal_parts(
        &mut self,
        spaces: &[GridSpace],
        weapons: &[WeaponCatalogEntry],
    ) -> Vec<String> {
        let locked_checker: Vec<(String, u32, u32)> = {
            let mut v = Vec::new();
            for sp in spaces {
                if sp.name.to_ascii_lowercase().starts_with("intspace") {
                    for y in 0..sp.height {
                        for x in 0..sp.width {
                            if self.internal_cell_locked(spaces, &sp.name, x, y) {
                                v.push((sp.name.clone(), x, y));
                            }
                        }
                    }
                }
            }
            v
        };
        if locked_checker.is_empty() {
            return Vec::new();
        }
        let mut removed = Vec::new();
        self.placements.retain(|pl| {
            if !pl.space_name.to_ascii_lowercase().starts_with("intspace") {
                return true;
            }
            let Some(wp) = find_weapon(weapons, &pl.part_id) else {
                return true;
            };
            for dy in 0..wp.height {
                for dx in 0..wp.width {
                    if part_cell_filled(wp, dx, dy)
                        && locked_checker.iter().any(|(sn, lx, ly)| {
                            sn.eq_ignore_ascii_case(&pl.space_name)
                                && *lx == pl.x + dx
                                && *ly == pl.y + dy
                        })
                    {
                        removed.push(wp.name.clone());
                        return false;
                    }
                }
            }
            true
        });
        removed
    }

    /// The car already has all the shields or specials it may carry; armour is never capped.
    pub fn capped(&self, part: &WeaponCatalogEntry, weapons: &[WeaponCatalogEntry]) -> bool {
        let limited = |w: &WeaponCatalogEntry| {
            w.item_type == part.item_type && (w.item_type != 2 || w.file_stem != "garmor")
        };
        let most = match (part.item_type, self.trip_limits) {
            (2, true) => 2,
            (2, false) => 1,
            (1, false) => 2,
            _ => return false,
        };
        let placed = self.placements.iter();
        limited(part)
            && (placed.filter_map(|p| find_weapon(weapons, &p.part_id)))
                .filter(|w| limited(w))
                .count()
                >= most
    }

    pub fn can_place(
        &self,
        space: &GridSpace,
        part: &WeaponCatalogEntry,
        x: u32,
        y: u32,
        weapons: &[WeaponCatalogEntry],
    ) -> bool {
        if !part_allowed_in_space(part, space) {
            return false;
        }
        if self.capped(part, weapons) {
            return false;
        }
        if x + part.width > space.width || y + part.height > space.height {
            return false;
        }
        if space.max_cell > 0 {
            let mut part_cells = 0u32;
            for dy in 0..part.height {
                for dx in 0..part.width {
                    if part_cell_filled(part, dx, dy) {
                        part_cells += 1;
                    }
                }
            }
            if self.used_cells_in_space(&space.name, weapons) + part_cells > space.max_cell {
                return false;
            }
        }
        for dy in 0..part.height {
            for dx in 0..part.width {
                if !part_cell_filled(part, dx, dy) {
                    continue;
                }
                if !cell_usable(space, x + dx, y + dy) {
                    return false;
                }
                // i82shell 0x100032c2: this corner of a turret roof takes nothing but turrets, told
                // by their names (0x10032aa3), and the L.A.R.S. Up-link is called one too.
                let corner = x + dx + 1 == space.width && y + dy == 0;
                let turret = part.turreted || part.id.to_ascii_lowercase().contains("turreted");
                if corner && space.turreted && !turret {
                    return false;
                }
            }
        }
        for existing in &self.placements {
            if !existing.space_name.eq_ignore_ascii_case(&space.name) {
                continue;
            }
            let Some(ew) = find_weapon(weapons, &existing.part_id) else {
                continue;
            };
            for dy in 0..part.height {
                for dx in 0..part.width {
                    if !part_cell_filled(part, dx, dy) {
                        continue;
                    }
                    let gx = x + dx;
                    let gy = y + dy;
                    if gx >= existing.x
                        && gx < existing.x + ew.width
                        && gy >= existing.y
                        && gy < existing.y + ew.height
                        && part_cell_filled(ew, gx - existing.x, gy - existing.y)
                    {
                        return false;
                    }
                }
            }
        }
        true
    }

    pub fn try_place_at(
        &mut self,
        space: &GridSpace,
        part: &WeaponCatalogEntry,
        x: u32,
        y: u32,
        weapons: &[WeaponCatalogEntry],
    ) -> bool {
        if !self.can_place(space, part, x, y, weapons) {
            return false;
        }
        self.placements.push(PlacedPart {
            space_name: space.name.clone(),
            part_id: part.id.clone(),
            x,
            y,
        });
        self.dirty_custom_vdf = true;
        true
    }

    pub fn try_auto_place(
        &mut self,
        space: &GridSpace,
        part: &WeaponCatalogEntry,
        weapons: &[WeaponCatalogEntry],
    ) -> bool {
        for y in 0..space.height {
            for x in 0..space.width {
                if self.try_place_at(space, part, x, y, weapons) {
                    return true;
                }
            }
        }
        false
    }

    pub fn part_at(
        &self,
        space_name: &str,
        x: u32,
        y: u32,
        weapons: &[WeaponCatalogEntry],
    ) -> Option<&PlacedPart> {
        self.index_at(space_name, x, y, weapons)
            .map(|i| &self.placements[i])
    }

    fn index_at(
        &self,
        space_name: &str,
        x: u32,
        y: u32,
        weapons: &[WeaponCatalogEntry],
    ) -> Option<usize> {
        self.placements.iter().position(|pl| {
            if !pl.space_name.eq_ignore_ascii_case(space_name) {
                return false;
            }
            let Some(wp) = find_weapon(weapons, &pl.part_id) else {
                return false;
            };
            x >= pl.x
                && x < pl.x + wp.width
                && y >= pl.y
                && y < pl.y + wp.height
                && part_cell_filled(wp, x - pl.x, y - pl.y)
        })
    }

    pub fn remove_at(
        &mut self,
        space_name: &str,
        x: u32,
        y: u32,
        weapons: &[WeaponCatalogEntry],
    ) -> bool {
        if let Some(i) = self.index_at(space_name, x, y, weapons) {
            self.placements.remove(i);
            self.dirty_custom_vdf = true;
            true
        } else {
            false
        }
    }

    pub fn compute_totals(
        &self,
        car: &VehicleCatalogEntry,
        catalog: &GarageCatalog,
        include_lost: bool,
    ) -> GarageTotals {
        let all_weapons = weapons_with_lost(catalog, include_lost);
        let mut cost = car.cost;
        let mut weight = car.weight_lb.max(0.0) as u32;
        let mut armor = car.armor;
        let mut internal_used = self.engine + self.transmission + self.suspension + self.brakes;

        if let Some(t) = catalog.engine_tiers.get(self.engine as usize) {
            cost += t.cost;
        }
        if let Some(t) = catalog.transmission_tiers.get(self.transmission as usize) {
            cost += t.cost;
        }
        if let Some(t) = catalog.suspension_tiers.get(self.suspension as usize) {
            cost += t.cost;
        }
        if let Some(t) = catalog.brakes_tiers.get(self.brakes as usize) {
            cost += t.cost;
        }
        let hp = car
            .engine_power_tiers
            .get(self.engine as usize)
            .copied()
            .unwrap_or(car.engine_power)
            .max(0.0) as u32;

        for pl in &self.placements {
            if let Some(wp) = find_weapon(&all_weapons, &pl.part_id) {
                cost += wp.cost;
                weight += wp.weight;
                armor += wp.armor_points;
                if pl.space_name.to_ascii_lowercase().starts_with("intspace") {
                    for dy in 0..wp.height {
                        for dx in 0..wp.width {
                            if part_cell_filled(wp, dx, dy) {
                                internal_used += 1;
                            }
                        }
                    }
                }
            }
        }
        GarageTotals {
            cost,
            weight,
            armor,
            hp,
            internal_used,
        }
    }

    pub fn build_vdf_text(
        &self,
        car: &VehicleCatalogEntry,
        all_vehicles: &[VehicleCatalogEntry],
        catalog: &GarageCatalog,
        include_lost: bool,
    ) -> String {
        let all_weapons = weapons_with_lost(catalog, include_lost);
        let totals = self.compute_totals(car, catalog, include_lost);
        let vname = self.variant_name.trim().replace(['\r', '\n', '{', '}'], "");
        // The restored bike is told from the car it is built on by these words.
        let bike = car.variants.iter().any(|v| is_cut_bike(&v.variant_name));
        let vname = if vname.is_empty() {
            "Custom".to_string()
        } else if bike && !is_cut_bike(&vname) {
            format!("Cut Bike {vname}")
        } else {
            vname
        };
        let car_idx = all_vehicles
            .iter()
            .position(|v| v.vdf.eq_ignore_ascii_case(&car.vdf))
            .unwrap_or(0);
        let stock_idx = car
            .variants
            .iter()
            .position(|v| v.variant_name.eq_ignore_ascii_case(&vname))
            .unwrap_or(0);

        let mut lines = vec![
            "Vehicle_Object".to_string(),
            "Vehicle_Data {".to_string(),
            format!("\tVariant_Name = {vname}"),
            format!("\tCost = {}.00", totals.cost),
            format!("\tChassis = {}", car.chassis),
            // The shop's own scale counts the parts, but the saved car weighs what its chassis
            // does (i82shell 0x1000c76f), and that is what it drives with.
            format!("\tWeight = {}", car.weight_lb.max(0.0) as u32),
            "\tTopSpeed = 0".to_string(),
            "\tZeroToSixty = 0.00".to_string(),
            "\tTurn = 0".to_string(),
            "\tLateral = 0.00".to_string(),
            "\tStop = 0".to_string(),
            format!("\tArmor = {}", totals.armor),
            format!("\tEngine = {}", self.engine),
            format!("\tTransmission = {}", self.transmission),
            format!("\tSuspension = {}", self.suspension),
            format!("\tBrakes = {}", self.brakes),
            format!("\tIndex = {car_idx}"),
            format!("\tStock_Index = {stock_idx}"),
        ];
        if let Some(paint) = &self.paint
            && !paint.trim().is_empty()
        {
            lines.push(format!("\tPaint = {}", paint.trim()));
        }

        let mut w_blocks = Vec::new();
        let mut sp_blocks = Vec::new();
        let mut sh_blocks = Vec::new();
        // i82shell 0x1001e313: an edited car lists its parts bay by bay, so the gun in front comes
        // on key 1 whatever was fitted first.
        let mut placed: Vec<&PlacedPart> = self.placements.iter().collect();
        if self.dirty_custom_vdf {
            placed.sort_by_key(|pl| bay_order(&pl.space_name));
        }
        for pl in placed {
            let Some(wp) = find_weapon(&all_weapons, &pl.part_id) else {
                continue;
            };
            let mount = canonical_space_to_vdf_mount(&pl.space_name, wp);
            let blk = format!(
                "\t\t{mount} {{\r\n\t\t\tName = {}\r\n\t\t\tX = {}\r\n\t\t\tY = {}\r\n\t\t}}",
                wp.id, pl.x, pl.y
            );
            match wp.item_type {
                1 => sp_blocks.push(blk),
                2 => sh_blocks.push(blk),
                _ => w_blocks.push(blk),
            }
        }
        lines.push("\tWeapons {".to_string());
        lines.extend(w_blocks);
        lines.push("\t}".to_string());
        lines.push("\tSpecials {".to_string());
        lines.extend(sp_blocks);
        lines.push("\t}".to_string());
        lines.push("\tShields {".to_string());
        lines.extend(sh_blocks);
        lines.push("\t}".to_string());
        lines.push("}".to_string());
        lines.join("\r\n")
    }
}

fn bay_order(space: &str) -> usize {
    const ORDER: [&str; 7] = [
        "FrontSpace",
        "RoofSpace",
        "IntSpace1",
        "IntSpace2",
        "IntSpace3",
        "RearSpace1",
        "RearSpace2",
    ];
    let mut order = ORDER.iter();
    (order.position(|s| s.eq_ignore_ascii_case(space))).unwrap_or(ORDER.len())
}

fn is_cut_bike(variant_name: &str) -> bool {
    variant_name.to_ascii_lowercase().contains("cut bike")
}

pub fn part_banned_by_room(wp: &WeaponCatalogEntry, restrict_flags: &[String]) -> bool {
    let low_id = wp.file_stem.to_ascii_lowercase();
    let low_name = wp.name.to_ascii_lowercase();
    let low_mount = wp.mount_point.to_ascii_lowercase();
    for flag in restrict_flags {
        match flag.trim().to_ascii_lowercase().as_str() {
            "no_specials" if wp.item_type == 1 => return true,
            // 0x10029cf9 lists the paint sprayer with the droppers.
            "no_droppers"
                if low_mount.contains("dropper")
                    || wp.item_type == 0
                        && (low_name.contains("paint") || low_name.contains("spray")) =>
            {
                return true;
            }
            "no_mortars" if low_id.contains("mort") || low_name.contains("mortar") => return true,
            "no_shields" if wp.item_type == 2 && low_id != "garmor" => return true,
            "no_armor" if low_id == "garmor" || low_name.contains("armor") => return true,
            "no_bumpers"
                if low_id.contains("bump")
                    || low_id.contains("cut")
                    || low_name.contains("bumper")
                    || low_name.contains("cutter") =>
            {
                return true;
            }
            "no_missiles"
                // Missile shielding is not a missile (shell DLL 0x100298d0).
                if wp.item_type != 2
                    && (low_id.contains("mis")
                        || low_name.contains("rocket")
                        || low_name.contains("mortar")
                        || low_name.contains("missile")
                        || low_name.contains("aim-nein")
                        || low_name.contains("dr. radar")) =>
            {
                return true;
            }
            "no_energy_weapons" | "no_lasers"
                if low_id.contains("laser")
                    || low_id == "guplink"
                    || low_name.contains("laser")
                    || low_name.contains("uplink")
                    || low_name.contains("l.a.r.s")
                    || (flag.eq_ignore_ascii_case("no_energy_weapons")
                        && matches!(low_id.as_str(), "ghakarpo" | "gmakarpo")) =>
            {
                return true;
            }
            "no_liquid_throwers"
                if low_id.starts_with("gflthro")
                    || low_id == "gchipkpo"
                    || low_name.contains("flame")
                    || low_name.contains("fire-fry")
                    || low_name.contains("chip") =>
            {
                return true;
            }
            "no_slug"
                if low_id.starts_with("gmlight")
                    || low_id.starts_with("gmheavy")
                    || low_id.starts_with("gccanno")
                    || low_name.contains("machine")
                    || low_name.contains("cannon")
                    || low_name.contains("mg") =>
            {
                return true;
            }
            "no_flame_mortar"
                if low_id.starts_with("gflthro")
                    || low_id.contains("mort")
                    || low_name.contains("flame")
                    || low_name.contains("mortar") =>
            {
                return true;
            }
            "no_weapons" if wp.item_type == 0 => return true,
            _ => {}
        }
    }
    false
}

pub fn room_rule_violations(
    car: &VehicleCatalogEntry,
    totals: &GarageTotals,
    placements: &[PlacedPart],
    weapons: &[WeaponCatalogEntry],
    max_value: u32,
    max_weight_class: &str,
    restrict_flags: &[String],
) -> Vec<String> {
    let mw = max_weight_class.trim().to_ascii_lowercase();
    if !mw.is_empty() && mw != "any" {
        let rank = |k: &str| match k {
            "bike" | "motorcycle" | "motorcycles" => 1u8,
            "small" | "light" | "compact" => 2,
            "medium" | "mid-size" => 3,
            "large" | "heavy" | "full-size" => 4,
            "other" | "bus" | "super_heavy" | "super-heavy" => 5,
            _ => 5,
        };
        if rank(&car.grid_key.to_ascii_lowercase()) > rank(&mw) {
            // No other part would help this car (shell 0x1002991a).
            return vec![format!("Class {} exceeds room limit ({mw})", car.class)];
        }
    }
    let mut errs = Vec::new();
    if max_value > 0 && totals.cost > max_value {
        errs.push(format!(
            "Over room budget (${} > ${max_value})",
            totals.cost
        ));
    }
    for pl in placements {
        if let Some(wp) = find_weapon(weapons, &pl.part_id)
            && part_banned_by_room(wp, restrict_flags)
        {
            let space = pl.space_name.to_ascii_lowercase();
            let place = match space.as_str() {
                "roofspace" => " on the roof",
                "frontspace" => " on the hood",
                s if s.starts_with("rear") => " at the rear",
                _ => "",
            };
            let line = format!("{}{place} is banned here", wp.name);
            if !errs.contains(&line) {
                errs.push(line);
            }
        }
    }
    // 0x10029880: three in full, then only that there are more.
    if errs.len() > 3 {
        errs.truncate(3);
        errs.push("and more".into());
    }
    errs
}

pub fn grid_plate_rim_for_state(
    car: &VehicleCatalogEntry,
    spaces: &[GridSpace],
    space: &GridSpace,
    state: &GarageEditorState,
) -> String {
    if space.name.to_ascii_lowercase().starts_with("intspace") {
        let open = state.open_internal_cells_in_space(spaces, space);
        return format!("svcgric{open}.rim");
    }
    grid_plate_rim(car, space)
}

pub fn grid_plate_rim(car: &VehicleCatalogEntry, space: &GridSpace) -> String {
    let s = space.name.to_ascii_lowercase();
    if s.starts_with("intspace") {
        let mut usable = 0u32;
        for y in 0..space.height {
            for x in 0..space.width {
                if cell_usable(space, x, y) {
                    usable += 1;
                }
            }
        }
        let open = if space.max_cell > 0 {
            usable.min(space.max_cell)
        } else {
            usable
        }
        .clamp(0, 4);
        return format!("svcgric{open}.rim");
    }
    let trimmed = space.filename.trim().to_ascii_lowercase();
    if !trimmed.is_empty() {
        let stem = trimmed
            .trim_end_matches(".bmp")
            .trim_end_matches(".tga")
            .trim_end_matches(".rim");
        if !stem.is_empty() {
            return format!("{stem}.rim");
        }
    }
    let cls = car.grid_key.to_ascii_lowercase();
    match (cls.as_str(), s.as_str()) {
        ("small", "frontspace") => "sgrsmhd1.rim",
        ("small", "roofspace") => "sgrsmrf1.rim",
        ("small", _) => "sgrsmbm1.rim",
        ("bike", "frontspace") => "cftbik01.rim",
        ("bike", _) => "cftbik02.rim",
        ("medium", "frontspace") => "sgrmdhd1.rim",
        ("medium", "roofspace") => "sgrmdrf1.rim",
        ("medium", _) => "sgrmdbm1.rim",
        ("other", "frontspace") => "sgrtkhd1.rim",
        ("other", "roofspace") => "sgrtkrf1.rim",
        ("other", "rearspace1") => "sgrtkbm1.rim",
        ("other", _) => "sgrtktr1.rim",
        (_, "frontspace") => "sgrlghd1.rim",
        (_, "roofspace") => "sgrlgrf1.rim",
        (_, "rearspace1") => "sgrlgbm1.rim",
        _ => "sgrlgtr1.rim",
    }
    .to_string()
}

pub fn lost_vault_garage_weapons() -> Vec<WeaponCatalogEntry> {
    vec![
        WeaponCatalogEntry {
            id: "Acid_Thrower".into(),
            file_stem: "gacthro".into(),
            name: "[LOST] Acid Thrower".into(),
            manuf: "1999 Disc Vault".into(),
            description: "Cut corrosive acid projector recovered from ui565.zfs (gacthro.rim) & wacidthr.wav.".into(),
            kind: "Weapon_Name".into(),
            mount_point: "Weapon".into(),
            width: 3,
            height: 3,
            mask: 0xff80_0000,
            item_type: 0,
            turreted: false,
            sprite_file: "gacthro.rim".into(),
            image_width: 67,
            image_height: 67,
            damage: 1450,
            ammo: 18,
            armor_points: 0,
            cost: 4295,
            weight: 1100,
            mission_available: 0,
        },
        WeaponCatalogEntry {
            id: "Turreted_Acid_Thrower".into(),
            file_stem: "gacthrot".into(),
            name: "[LOST] Turreted Acid Thrower".into(),
            manuf: "1999 Disc Vault".into(),
            description: "Cut 360-degree roof-mounted Acid Thrower recovered from ui565.zfs (gacthrot.rim).".into(),
            kind: "Weapon_Name".into(),
            mount_point: "Roof".into(),
            width: 4,
            height: 4,
            mask: 0x1fff_0000,
            item_type: 0,
            turreted: true,
            sprite_file: "gacthrot.rim".into(),
            image_width: 89,
            image_height: 89,
            damage: 1450,
            ammo: 18,
            armor_points: 0,
            cost: 6895,
            weight: 1650,
            mission_available: 0,
        },
        WeaponCatalogEntry {
            id: "Turreted_IR_Missile_Launcher".into(),
            file_stem: "grlirmit".into(),
            name: "[LOST] Turreted AIM-nein IR Missile".into(),
            manuf: "Lockwell Global".into(),
            description: "Cut 360-degree roof-mounted IR missile launcher recovered from ui565.zfs (grlirmit.rim).".into(),
            kind: "Weapon_Name".into(),
            mount_point: "Roof".into(),
            width: 3,
            height: 4,
            mask: 0x3ff0_0000,
            item_type: 0,
            turreted: true,
            sprite_file: "grlirmit.rim".into(),
            image_width: 67,
            image_height: 89,
            damage: 7500,
            ammo: 10,
            armor_points: 0,
            cost: 4295,
            weight: 2600,
            mission_available: 0,
        },
        WeaponCatalogEntry {
            id: "Turreted_Radar_Missile_Launcher".into(),
            file_stem: "grradmit".into(),
            name: "[LOST] Turreted Dr. Radar Missile".into(),
            manuf: "4U Propulsion".into(),
            description: "Cut 360-degree roof-mounted radar missile launcher recovered from ui565.zfs (grradmit.rim).".into(),
            kind: "Weapon_Name".into(),
            mount_point: "Roof".into(),
            width: 4,
            height: 4,
            mask: 0x1fff_0000,
            item_type: 0,
            turreted: true,
            sprite_file: "grradmit.rim".into(),
            image_width: 89,
            image_height: 89,
            damage: 10_000,
            ammo: 8,
            armor_points: 0,
            cost: 8495,
            weight: 4800,
            mission_available: 0,
        },
        WeaponCatalogEntry {
            id: "PopUp_Mine_Dropper".into(),
            file_stem: "gbilmin".into(),
            name: "[LOST] Pop-Up Bouncing Mine".into(),
            manuf: "1999 Disc Vault".into(),
            description: "Cut 2x3 bouncing anti-vehicle mine dropper recovered from ui565.zfs (gbilmin.rim).".into(),
            kind: "Weapon_Name".into(),
            mount_point: "Dropper".into(),
            width: 2,
            height: 3,
            mask: 0xfc00_0000,
            item_type: 0,
            turreted: false,
            sprite_file: "gbilmin.rim".into(),
            image_width: 45,
            image_height: 67,
            damage: 9000,
            ammo: 12,
            armor_points: 0,
            cost: 3495,
            weight: 950,
            mission_available: 0,
        },
        // Cut items whose icons and code shipped without a weapon file. Price and weight are ours,
        // set beside the nearest retail part.
        WeaponCatalogEntry {
            id: "Smoke_Sprayer".into(),
            file_stem: "gdsmoke".into(),
            name: "[LOST] Smoke Sprayer".into(),
            manuf: "1999 Disc Vault".into(),
            description: "Cut smoke screen dropper. Its icon, sound and code are on the disc. Breaks the view of whoever is on your tail.".into(),
            kind: "Weapon_Name".into(),
            mount_point: "Dropper".into(),
            width: 1,
            height: 4,
            mask: 0xf000_0000,
            item_type: 0,
            turreted: false,
            sprite_file: "gdsmoke.rim".into(),
            image_width: 23,
            image_height: 89,
            damage: 0,
            ammo: 14,
            armor_points: 0,
            cost: 595,
            weight: 600,
            mission_available: 0,
        },
        WeaponCatalogEntry {
            id: "Acid_Shielding".into(),
            file_stem: "gshacid".into(),
            name: "[LOST] Acid Shielding".into(),
            manuf: "1999 Disc Vault".into(),
            description: "Cut shielding that stops the Acid Thrower. Its icon and the check for it are on the disc.".into(),
            kind: "Weapon_Name".into(),
            mount_point: "Shield".into(),
            width: 4,
            height: 1,
            mask: 0xf000_0000,
            item_type: 2,
            turreted: false,
            sprite_file: "gshacid.rim".into(),
            image_width: 89,
            image_height: 23,
            damage: 0,
            ammo: 0,
            armor_points: 0,
            cost: 1895,
            weight: 3000,
            mission_available: 0,
        },
        WeaponCatalogEntry {
            id: "Acid-X_Special_1".into(),
            file_stem: "gspacid1".into(),
            name: "[LOST] Acid-X".into(),
            manuf: "1999 Disc Vault".into(),
            description: "Cut neutralizer that washes off acid. Only its icon is on the disc.".into(),
            kind: "Weapon_Name".into(),
            mount_point: "Special".into(),
            width: 2,
            height: 1,
            mask: 0xc000_0000,
            item_type: 1,
            turreted: false,
            sprite_file: "gspacid1.rim".into(),
            image_width: 45,
            image_height: 23,
            damage: 0,
            ammo: 5,
            armor_points: 0,
            cost: 695,
            weight: 400,
            mission_available: 0,
        },
        WeaponCatalogEntry {
            id: "Acid-X_Special_2".into(),
            file_stem: "gspacid2".into(),
            name: "[LOST] Acid-X".into(),
            manuf: "1999 Disc Vault".into(),
            description: "Cut neutralizer that washes off acid. Only its icon is on the disc.".into(),
            kind: "Weapon_Name".into(),
            mount_point: "Special".into(),
            width: 1,
            height: 2,
            mask: 0xc000_0000,
            item_type: 1,
            turreted: false,
            sprite_file: "gspacid2.rim".into(),
            image_width: 23,
            image_height: 45,
            damage: 0,
            ammo: 5,
            armor_points: 0,
            cost: 695,
            weight: 400,
            mission_available: 0,
        },
        WeaponCatalogEntry {
            id: "Radar-X_Special_1".into(),
            file_stem: "gspcloa1".into(),
            name: "[LOST] Radar-X Cloak".into(),
            manuf: "1999 Disc Vault".into(),
            description: "Cut cloak that hides you from radar and missile locks for a while. Only its icon is on the disc.".into(),
            kind: "Weapon_Name".into(),
            mount_point: "Special".into(),
            width: 2,
            height: 1,
            mask: 0xc000_0000,
            item_type: 1,
            turreted: false,
            sprite_file: "gspcloa1.rim".into(),
            image_width: 45,
            image_height: 23,
            damage: 0,
            ammo: 3,
            armor_points: 0,
            cost: 1495,
            weight: 400,
            mission_available: 0,
        },
        WeaponCatalogEntry {
            id: "Radar-X_Special_2".into(),
            file_stem: "gspcloa2".into(),
            name: "[LOST] Radar-X Cloak".into(),
            manuf: "1999 Disc Vault".into(),
            description: "Cut cloak that hides you from radar and missile locks for a while. Only its icon is on the disc.".into(),
            kind: "Weapon_Name".into(),
            mount_point: "Special".into(),
            width: 1,
            height: 2,
            mask: 0xc000_0000,
            item_type: 1,
            turreted: false,
            sprite_file: "gspcloa2.rim".into(),
            image_width: 23,
            image_height: 45,
            damage: 0,
            ammo: 3,
            armor_points: 0,
            cost: 1495,
            weight: 400,
            mission_available: 0,
        },
        // Unreachable retail projectile 0x101ac910. No icon shipped, so it
        // borrows the IR missile's; name and stats are ours.
        WeaponCatalogEntry {
            id: "Bouncing_Missile".into(),
            file_stem: "bouncing_missile".into(),
            name: "[LOST] Bouncing Ground Missile".into(),
            manuf: "1999 Disc Vault".into(),
            description: "Unused missile found in i82sim.dll. Ricochets off the ground at half speed each time and explodes on contact or when its fuse runs out. Stats and icon are Open82's.".into(),
            kind: "Weapon_Name".into(),
            mount_point: "Weapon".into(),
            width: 2,
            height: 3,
            mask: 0xfc00_0000,
            item_type: 0,
            turreted: false,
            sprite_file: "grlirmis.rim".into(),
            image_width: 45,
            image_height: 67,
            damage: 5000,
            ammo: 12,
            armor_points: 0,
            cost: 3995,
            weight: 1800,
            mission_available: 0,
        },
    ]
}

pub fn weapons_with_lost(catalog: &GarageCatalog, include_lost: bool) -> Vec<WeaponCatalogEntry> {
    let mut list = catalog.weapons.clone();
    if include_lost {
        for lw in lost_vault_garage_weapons() {
            if !list.iter().any(|w| w.id.eq_ignore_ascii_case(&lw.id)) {
                list.push(lw);
            }
        }
    }
    list
}

pub fn vehicles_with_lost(catalog: &GarageCatalog, include_lost: bool) -> Vec<VehicleCatalogEntry> {
    let mut list = catalog.vehicles.clone();
    if include_lost {
        let lost = lost_vault_garage_vehicles().into_iter();
        for lv in lost.chain(catalog.mission_only_vehicles.iter().cloned()) {
            if !list.iter().any(|v| v.vdf.eq_ignore_ascii_case(&lv.vdf)) {
                list.push(lv);
            }
        }
    }
    if list.is_empty() {
        list.push(VehicleCatalogEntry {
            vdf: "litstock.vdf".into(),
            name: "'69 Dover Lightning V/X".into(),
            description: "Classic muscle car.".into(),
            class: "Medium".into(),
            grid_key: "Medium".into(),
            chassis: "clightn.cdf".into(),
            cost: 15_000,
            weight_lb: 3200.0,
            armor: 10_000,
            internal: 8_000,
            engine_power: 350.0,
            engine_power_tiers: vec![350.0, 420.0, 500.0, 600.0],
            coef_drag: 6.0,
            snap_file: "litsnap.rim".into(),
            silhouette_file: "svcwcr01.rim".into(),
            paints: vec!["clightn.tga".into()],
            custom_paints: vec![],
            weapons: vec![],
            variants: vec![],
        });
    }
    list
}

pub fn cell_occupant_map<'a>(
    placements: &'a [PlacedPart],
    space_name: &str,
    weapons: &'a [WeaponCatalogEntry],
) -> BTreeMap<(u32, u32), &'a WeaponCatalogEntry> {
    let mut map = BTreeMap::new();
    for pl in placements {
        if !pl.space_name.eq_ignore_ascii_case(space_name) {
            continue;
        }
        let Some(wp) = find_weapon(weapons, &pl.part_id) else {
            continue;
        };
        for dy in 0..wp.height {
            for dx in 0..wp.width {
                if part_cell_filled(wp, dx, dy) {
                    map.insert((pl.x + dx, pl.y + dy), wp);
                }
            }
        }
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use i82_formats::ascii::parse_vdf;
    use i82_sim::catalog::{
        default_brakes_tiers, default_engine_tiers, default_suspension_tiers,
        default_transmission_tiers,
    };

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave292_ranks_light_drill_is_in_the_garage_once() {
        let dir =
            std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82"));
        let vfs = i82_vfs::LocalDirProvider::open(dir).expect("game files");
        let catalog = i82_sim::catalog::build_garage_catalog(&vfs, Some(dir));
        let drill = |lost| {
            let mut cars = vehicles_with_lost(&catalog, lost);
            cars.retain(|c| c.vdf == "t07rank.vdf");
            cars
        };
        assert!(drill(false).is_empty());
        let cars = drill(true);
        assert_eq!(cars.len(), 1);
        assert!(cars[0].name.starts_with("[LOST]"));
        assert_eq!(cars[0].snap_file, "drlsnap.rim");
        assert_eq!(cars[0].variants.len(), 1);
        assert!(!cars[0].variants[0].weapons.is_empty());
    }

    /// Every shipped part mounts on some vehicle, and wherever it fits, a click on any square it
    /// would cover mounts it.
    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn shipped_cars_load_whole_and_stacked_guns_do_not() {
        use i82_vfs::VfsProvider;
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        let vfs = i82_vfs::LocalDirProvider::open(dir).expect("open vfs");
        let catalog = i82_sim::catalog::build_garage_catalog(&vfs, Some(dir.as_ref()));
        let load = |text: &str| {
            let mut garage = GarageEditorState::default();
            garage
                .load_from_vdf_text(text, &catalog.vehicles, &catalog, false)
                .map(|(_, name)| (name, garage.placements.len()))
        };
        // Every stock car loads whole. A few cars made for one mission do not.
        let offered: std::collections::HashSet<String> = catalog
            .vehicles
            .iter()
            .flat_map(|v| v.variants.iter().map(|x| &x.vdf).chain([&v.vdf]))
            .map(|f| f.to_ascii_lowercase())
            .filter(|f| f.ends_with("stock.vdf"))
            .collect();
        assert!(offered.len() > 30, "{}", offered.len());
        for file in &offered {
            let text = i82_formats::ascii::decode_i82_text(&vfs.read_bytes(file).unwrap());
            let (name, _) = load(&text).unwrap();
            assert!(!name.contains("did not fit"), "{file}: {name}");
        }

        // A car picked in the menu is never unarmed, and its text says so.
        for car in &catalog.vehicles {
            let mut garage = GarageEditorState::default();
            garage.load_vehicle(car, &catalog, false);
            let text = garage.build_vdf_text(car, &catalog.vehicles, &catalog, false);
            let parsed = i82_formats::ascii::parse_vdf(&text).unwrap();
            assert!(!garage.dirty_custom_vdf);
            assert!(
                !parsed.weapons.is_empty() || !parsed.specials.is_empty(),
                "{}: unarmed",
                car.vdf
            );
            garage.load_as_handed_out(car, &catalog, false);
            let parts: Vec<_> = garage.placements.iter().map(|p| &p.part_id).collect();
            println!("KIT {} {parts:?}", car.vdf);
            assert!(!parts.is_empty(), "{}: no kit", car.vdf);
        }

        let armed = catalog
            .vehicles
            .iter()
            .flat_map(|v| &v.variants)
            .find(|v| !v.weapons.is_empty())
            .unwrap();
        let stock = i82_formats::ascii::decode_i82_text(&vfs.read_bytes(&armed.vdf).unwrap());
        let start = stock.find("Weapons {").unwrap() + "Weapons {".len();
        let end = start + stock[start..].find('}').unwrap() + 1;
        let first_gun = &stock[start..end];
        let stacked = format!("{}{first_gun}{}", &stock[..start], &stock[start..]);
        let (name, parts) = load(&stacked).unwrap();
        assert!(name.contains("did not fit"), "{name}");
        assert_eq!(parts, load(&stock).unwrap().1);

        // Wave 278: a car finished in on the trip keeps its two shields and three specials.
        for file in ["t06dick1.vdf", "t14opp1.vdf"] {
            let text = i82_formats::ascii::decode_i82_text(&vfs.read_bytes(file).unwrap());
            for (trip_limits, whole) in [(false, false), (true, true)] {
                let mut garage = GarageEditorState {
                    trip_limits,
                    ..Default::default()
                };
                let (_, name) = garage
                    .load_from_vdf_text(&text, &catalog.vehicles, &catalog, false)
                    .unwrap();
                assert_eq!(!name.contains("did not fit"), whole, "{file}: {name}");
            }
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn every_shipped_part_can_be_mounted_by_clicking_a_square_it_covers() {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        assert!(std::path::Path::new(data).exists(), "needs the game files");
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = i82_vfs::LocalDirProvider::open(&dir).expect("open vfs");
        let catalog = i82_sim::catalog::build_garage_catalog(&vfs, Some(&dir));
        let empty = || GarageEditorState {
            placements: Vec::new(),
            ..Default::default()
        };
        let mut nowhere = Vec::new();
        for part in &catalog.weapons {
            let mut fits = Vec::new();
            for car in &catalog.vehicles {
                let grid = grid_for_vehicle(&catalog, car).unwrap();
                for space in &grid.spaces {
                    for (y, x) in
                        (0..space.height).flat_map(|y| (0..space.width).map(move |x| (y, x)))
                    {
                        let mut state = empty();
                        if !state.try_place_in_grid(
                            &grid.spaces,
                            space,
                            part,
                            x,
                            y,
                            &catalog.weapons,
                        ) {
                            continue;
                        }
                        fits.push(format!("{}/{}", car.name, space.name));
                        for (dy, dx) in
                            (0..part.height).flat_map(|b| (0..part.width).map(move |a| (b, a)))
                        {
                            if part_cell_filled(part, dx, dy) {
                                let mut clicked = empty();
                                assert!(
                                    clicked.try_place_under_click(
                                        &grid.spaces,
                                        space,
                                        part,
                                        x + dx,
                                        y + dy,
                                        &catalog.weapons
                                    ),
                                    "{} on {} {}: click ({},{})",
                                    part.name,
                                    car.name,
                                    space.name,
                                    x + dx,
                                    y + dy
                                );
                            }
                        }
                    }
                }
            }
            fits.dedup();
            if part.file_stem == "guplink" {
                assert!(
                    fits.iter().any(|f| f == "'82 Moth Loadmaster/RoofSpace"),
                    "{fits:?}"
                );
            }
            if fits.is_empty() {
                nowhere.push(part.name.clone());
            }
        }
        assert!(nowhere.is_empty(), "mount nowhere: {nowhere:?}");
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave340_the_garage_keeps_the_shops_rules() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        let vfs = i82_vfs::LocalDirProvider::open(&dir).unwrap();
        let catalog = i82_sim::catalog::build_garage_catalog(&vfs, Some(&dir));
        let weapons = &catalog.weapons;
        let part = |stem: &str| weapons.iter().find(|w| w.file_stem == stem).unwrap();
        let mut cars = catalog.vehicles.iter();
        let car = cars.find(|v| v.vdf == "litstock.vdf").unwrap();
        let spaces = grid_for_vehicle(&catalog, car).unwrap().spaces;
        let (front, roof) = (&spaces[0], spaces.iter().find(|s| s.turreted).unwrap());
        let mut garage = GarageEditorState::default();
        garage.load_vehicle(car, &catalog, false);
        garage.placements.clear();

        // Only a turret gets the roof's corner.
        let (corner, armor) = (roof.width - 1, part("garmor"));
        assert!(!garage.can_place_in_grid(&spaces, roof, armor, corner, 0, weapons));
        assert!(garage.can_place_in_grid(&spaces, roof, armor, corner, 1, weapons));
        // A dropped part takes the next free place beside its corner.
        assert!(garage.try_place_in_grid(&spaces, front, armor, 0, 0, weapons));
        let near = [(0, 0, 0), (0, 0, 1)];
        let drop = garage.drop_part(&spaces, armor, None, &near, None, false, weapons);
        assert!(matches!(drop, PartDrop::Mounted(0)));
        let last = garage.placements.pop().unwrap();
        assert_eq!((last.x, last.y), (0, 1));
        garage.placements.clear();

        // The gun in front comes first, and the car weighs what its chassis does.
        assert!(garage.try_place_in_grid(&spaces, roof, part("grlfirit"), 0, 1, weapons));
        assert!(garage.try_place_in_grid(&spaces, front, part("gmlight1"), 0, 0, weapons));
        let text = garage.build_vdf_text(car, &catalog.vehicles, &catalog, false);
        let saved = i82_formats::ascii::parse_vdf(&text).unwrap();
        assert_eq!(saved.weapons[0].mount, "Front");
        assert_eq!(saved.weight, Some(car.weight_lb));
        assert!(garage.compute_totals(car, &catalog, false).weight as f32 > car.weight_lb);

        // Shielding fits under the bonnet.
        let shields = weapons
            .iter()
            .filter(|w| w.item_type == 2 && w.file_stem != "garmor" && w.mount_point != "Bumper");
        assert!(shields.clone().count() > 0);
        for shield in shields {
            assert!(part_allowed_in_space(shield, front), "{}", shield.name);
        }
    }

    #[test]
    fn wave162_rust_tetris_garage_places_validates_and_roundtrips_vdf() {
        let front = GridSpace {
            name: "FrontSpace".into(),
            width: 5,
            height: 3,
            mask: 0xff8b_0000,
            turreted: false,
            ..Default::default()
        };
        let roof = GridSpace {
            name: "RoofSpace".into(),
            width: 2,
            height: 2,
            mask: 0xf000_0000,
            turreted: true,
            ..Default::default()
        };
        let gun = WeaponCatalogEntry {
            id: "Heavy_Machine_Gun".into(),
            file_stem: "ghvymg".into(),
            name: "Heavy Machine Gun".into(),
            manuf: "Browning".into(),
            description: "".into(),
            kind: "Weapon".into(),
            mount_point: "Weapon".into(),
            width: 2,
            height: 2,
            mask: 0xf000_0000,
            item_type: 0,
            turreted: false,
            sprite_file: "ghvymg.rim".into(),
            image_width: 64,
            image_height: 32,
            damage: 180,
            ammo: 200,
            armor_points: 0,
            cost: 1200,
            weight: 300,
            mission_available: 0,
        };
        let turret = WeaponCatalogEntry {
            id: "Turreted_Radar_Missile_Launcher".into(),
            file_stem: "gturmisl".into(),
            name: "Turreted Missile".into(),
            manuf: "DynaDyne".into(),
            description: "".into(),
            kind: "Weapon".into(),
            mount_point: "Turret".into(),
            width: 2,
            height: 2,
            mask: 0,
            item_type: 0,
            turreted: true,
            sprite_file: "gturmisl.rim".into(),
            image_width: 64,
            image_height: 64,
            damage: 800,
            ammo: 12,
            armor_points: 0,
            cost: 4000,
            weight: 500,
            mission_available: 0,
        };
        let weapons = vec![gun.clone(), turret.clone()];

        let mut g = GarageEditorState::default();
        assert!(g.try_place_at(&front, &gun, 0, 0, &weapons));
        assert!(!g.try_place_at(&front, &gun, 1, 0, &weapons));
        assert!(!g.try_place_at(&front, &turret, 0, 0, &weapons));
        assert!(g.try_place_at(&roof, &turret, 0, 0, &weapons));

        let car = VehicleCatalogEntry {
            vdf: "litstock.vdf".into(),
            name: "Lightning".into(),
            description: "".into(),
            class: "Medium".into(),
            grid_key: "Medium".into(),
            chassis: "clightn.cdf".into(),
            cost: 15_000,
            weight_lb: 3000.0,
            armor: 8000,
            internal: 6000,
            engine_power: 320.0,
            engine_power_tiers: vec![320.0, 420.0],
            coef_drag: 6.0,
            snap_file: "litsnap.rim".into(),
            silhouette_file: "svcwcr01.rim".into(),
            paints: vec!["clightn.tga".into()],
            custom_paints: vec![],
            weapons: vec![],
            variants: vec![],
        };
        let catalog = GarageCatalog {
            vehicles: vec![car.clone()],
            weapons,
            grids: BTreeMap::new(),
            instant_presets: vec![],
            engine_tiers: default_engine_tiers(),
            transmission_tiers: default_transmission_tiers(),
            suspension_tiers: default_suspension_tiers(),
            brakes_tiers: default_brakes_tiers(),
            poetry_clips: vec![],
            credits_lines: vec![],
            lost_audio_clips: vec![],
            lost_texts: vec![],
            ..Default::default()
        };
        let vdf_text = g.build_vdf_text(&car, std::slice::from_ref(&car), &catalog, false);
        let parsed = parse_vdf(&vdf_text).expect("valid retail VDF");
        assert_eq!(parsed.chassis, "clightn.cdf");
        assert_eq!(parsed.weapons.len(), 2);
        assert_eq!(parsed.weapons[0].mount, "Front");
        assert_eq!(parsed.weapons[1].mount, "Top_Turret");

        // Wave 179: verify room_rule_violations aligns with server-normalized weight classes
        let totals = GarageTotals {
            cost: 18_000,
            weight: 4200,
            armor: 8000,
            hp: 320,
            internal_used: 0,
        };
        assert!(
            room_rule_violations(&car, &totals, &[], &catalog.weapons, 25_000, "heavy", &[])
                .is_empty(),
            "large car must pass server-normalized 'heavy' limit"
        );
        assert!(
            !room_rule_violations(&car, &totals, &[], &catalog.weapons, 25_000, "light", &[])
                .is_empty(),
            "large car must fail server-normalized 'light' limit"
        );
        assert!(
            !room_rule_violations(
                &car,
                &totals,
                &[],
                &catalog.weapons,
                25_000,
                "motorcycle",
                &[]
            )
            .is_empty(),
            "large car must fail 'motorcycle' limit"
        );

        // Wave 183: verify Load .VDF roundtrips placements and upgrades
        let mut loaded = GarageEditorState::default();
        let (idx, loaded_name) = loaded
            .load_from_vdf_text(&vdf_text, std::slice::from_ref(&car), &catalog, false)
            .expect("load_from_vdf_text succeeds");
        assert_eq!(idx, 0);
        assert_eq!(loaded_name, "Lightning");
        assert_eq!(loaded.placements.len(), 2);
        assert_eq!(loaded.engine, g.engine);
        // The saved file always names a paint, even when the garage was left on the default.
        assert_eq!(loaded.paint.as_deref(), Some("clightn.tga"));

        // Wave 204: verify all 4 extended editgame.ldl flags ban matching weapons in Garage
        let base_w = catalog.weapons[0].clone();
        let mk_w = |stem: &str, name: &str| {
            let mut w = base_w.clone();
            w.id = stem.into();
            w.file_stem = stem.into();
            w.name = name.into();
            w
        };
        assert!(part_banned_by_room(
            &mk_w("grlirmis", "AIM-NEIN IR Missile"),
            &["no_missiles".into()]
        ));
        assert!(part_banned_by_room(
            &mk_w("glaser", "Laser"),
            &["no_energy_weapons".into()]
        ));
        assert!(part_banned_by_room(
            &mk_w("gflthro", "Fire-Fry Flamethrower"),
            &["no_liquid_throwers".into()]
        ));
        assert!(part_banned_by_room(
            &mk_w("gmlight1", "Light Machine Gun"),
            &["no_slug".into()]
        ));

        // Wave 328: every forbidden part is named with its place, three at most.
        let guns = [
            mk_w("grlirmis", "AIM-NEIN"),
            mk_w("glaser", "Laser"),
            mk_w("gflthro", "Fire-Fry"),
            mk_w("gmlight1", "Light MG"),
        ];
        let places = ["RoofSpace", "FrontSpace", "RearSpace1", "FrontSpace"];
        let at = |(gun, place): (&WeaponCatalogEntry, &str)| PlacedPart {
            space_name: place.into(),
            part_id: gun.id.clone(),
            x: 0,
            y: 0,
        };
        let placed: Vec<_> = guns.iter().zip(places).map(at).collect();
        let bans = ["no_missiles", "no_lasers", "no_liquid_throwers", "no_slug"].map(String::from);
        let found = |placed: &[PlacedPart], class: &str| {
            room_rule_violations(&car, &totals, placed, &guns, 0, class, &bans)
        };
        assert_eq!(
            found(&placed, "any"),
            [
                "AIM-NEIN on the roof is banned here",
                "Laser on the hood is banned here",
                "Fire-Fry at the rear is banned here",
                "and more"
            ]
        );
        assert_eq!(found(&placed[..1], "any").len(), 1);
        assert_eq!(found(&placed, "light").len(), 1);
    }
}
