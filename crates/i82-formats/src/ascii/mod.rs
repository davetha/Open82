pub mod cdf;
mod common;
pub mod def;
pub mod msa;
pub mod stf;
pub mod vdf;
pub mod wdf;

pub use cdf::{BBoxOffsets, ChassisData, ChassisDef, PaintOption, parse_cdf};
pub use common::{EntityData, decode_i82_text};
pub use def::{
    CarListDef, ChassisGridDef, DLevelCfg, DifficultyScale, GridSpace, MapRadarDef, NetGameCfg,
    PaintChart, PaintChartEntry, SimTextTable, SubtitleTable, UpgradeTier, parse_carlist,
    parse_chassis_grid, parse_dlevel_cfg, parse_map_radar, parse_netgame_cfg, parse_paint_chart,
    parse_simtext, parse_subtitle_txt,
};
pub use msa::{
    EnvSound, FogConfig, LightConfig, LightObject, MapWeaponRestrictions, MsaLevel,
    ObjectPlacement, PathDef, RoadDef, RoadSegment, SkyConfig, StickySound, SurfaceDef, WaterFile,
    WeatherKind, WorldData, parse_msa,
};
pub use stf::{ObjectClass, ObjectDef, PedestrianData, parse_stf};
pub use vdf::{MountedItem, VehicleDef, VehicleObjectKind, parse_vdf};
pub use wdf::{WeaponDef, parse_wdf};

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::*;

    fn game_data_dir() -> PathBuf {
        let cwd = Path::new(".game-data/i82");
        if cwd.join("i82.zfs").exists() {
            return cwd.to_path_buf();
        }
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82")
    }

    fn read_zfs_entries(path: &Path) -> Vec<(String, Vec<u8>)> {
        let data = std::fs::read(path).expect("failed to read i82.zfs fixture");
        assert_eq!(&data[0..4], b"ZFS3");
        let u32_at = |off: usize| u32::from_le_bytes(data[off..off + 4].try_into().unwrap());
        let files_per_dir = u32_at(12) as usize;
        let mut dir_off = u32_at(24) as usize;
        let mut out = Vec::new();
        while dir_off != 0 && dir_off < data.len() {
            let next_dir = u32_at(dir_off) as usize;
            let mut pos = dir_off + 4;
            for _ in 0..files_per_dir {
                if pos + 36 > data.len() {
                    break;
                }
                let raw_name = &data[pos..pos + 16];
                let end = raw_name.iter().position(|&b| b == 0).unwrap_or(16);
                let name = String::from_utf8_lossy(&raw_name[..end]).into_owned();
                let offset = u32_at(pos + 16) as usize;
                let size = u32_at(pos + 24) as usize;
                pos += 36;
                if !name.is_empty() {
                    out.push((name, data[offset..offset + size].to_vec()));
                }
            }
            dir_off = next_dir;
        }
        out
    }

    fn entries_with_ext<'a>(
        entries: &'a [(String, Vec<u8>)],
        ext: &str,
    ) -> Vec<(&'a str, &'a [u8])> {
        entries
            .iter()
            .filter(|(name, _)| {
                Path::new(name)
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case(ext))
            })
            .map(|(n, b)| (n.as_str(), b.as_slice()))
            .collect()
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn parse_all_shipped_msa_files() {
        let entries = read_zfs_entries(&game_data_dir().join("i82.zfs"));
        let files = entries_with_ext(&entries, "msa");
        assert!(
            files.len() >= 30,
            "expected >=30 .msa files, got {}",
            files.len()
        );

        let mut total_objects = 0usize;
        let mut total_roads = 0usize;
        let mut total_paths = 0usize;
        let mut total_lights = 0usize;
        let mut a01 = None;
        let mut m05 = None;
        let mut t05 = None;

        for (name, bytes) in &files {
            let text = decode_i82_text(bytes);
            let level = parse_msa(&text).unwrap_or_else(|e| panic!("failed to parse {name}: {e}"));
            assert!(!level.terrain_file.is_empty(), "{name}: empty terrain_file");
            assert!(!level.surfaces.is_empty(), "{name}: empty surfaces");
            total_objects += level.objects.len();
            total_roads += level.roads.len();
            total_paths += level.paths.len();
            total_lights += level.lights.len();
            if name.eq_ignore_ascii_case("a01.msa") {
                a01 = Some(level);
            } else if name.eq_ignore_ascii_case("m05.msa") {
                m05 = Some(level);
            } else if name.eq_ignore_ascii_case("t05.msa") {
                t05 = Some(level);
            }
        }

        assert_eq!(files.len(), 34);
        assert!(total_objects > 10_000);
        assert!(total_roads > 100);
        assert!(total_paths > 500);
        assert!(total_lights > 300);

        let a01 = a01.expect("a01.msa present");
        assert_eq!(a01.world.mission_description, "Commence head punching");
        assert_eq!(a01.world.fog.color_rgba, [163, 182, 213, 128]);
        assert!((a01.world.lighting.ambient - 0.20).abs() < 1e-5);
        assert_eq!(a01.terrain_file, "a01.MRM");
        assert_eq!(a01.music_track, Some(0));
        assert_eq!(a01.env_sounds.len(), 3);
        assert_eq!(a01.surfaces.len(), 6);
        assert_eq!(a01.surfaces[0].name, "Light-Vegetation");
        assert_eq!(a01.fsm_script.as_deref(), Some("a01.SLC"));
        let user = a01.user.expect("a01 has User_Header");
        assert_eq!(user.file, "taurus.stf");
        assert_eq!(user.name, "USER");
        assert_eq!(user.team, 1);
        assert!(user.driver.is_none());

        let m05 = m05.expect("m05.msa present");
        assert!(m05.user.is_none());
        assert_eq!(m05.world.mission_description, "Vegas, Baby");

        let t05 = t05.expect("t05.msa present");
        assert!(
            t05.objects
                .iter()
                .any(|o| o.extra_fields.iter().any(|(k, _)| k == "Sticky_Sound"))
        );
        let t05_sticky: Vec<StickySound> =
            t05.objects.iter().flat_map(|o| o.sticky_sounds()).collect();
        assert_eq!(t05_sticky.len(), 1);
        assert_eq!(t05_sticky[0].file, "littled.wav");
        assert_eq!(t05_sticky[0].min_interval, 0.0);
        assert_eq!(t05_sticky[0].max_interval, 0.0);
        assert!((t05_sticky[0].radius - 35.0).abs() < 1e-4);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn parse_all_shipped_cdf_files() {
        let entries = read_zfs_entries(&game_data_dir().join("i82.zfs"));
        let files = entries_with_ext(&entries, "cdf");
        assert_eq!(files.len(), 39);

        let mut calisbon = None;
        let mut crobot = None;
        let mut cpolice = None;
        let mut aaebnkr1 = None;
        let mut colightn = None;

        for (name, bytes) in &files {
            let text = decode_i82_text(bytes);
            let def = parse_cdf(&text).unwrap_or_else(|e| panic!("failed to parse {name}: {e}"));
            assert!(
                !def.entity.geometry_files.is_empty(),
                "{name}: empty geometry_files"
            );
            assert!(!def.chassis.name.is_empty(), "{name}: empty chassis name");
            if name.eq_ignore_ascii_case("calisbon.cdf") {
                calisbon = Some(def);
            } else if name.eq_ignore_ascii_case("crobot.cdf") {
                crobot = Some(def);
            } else if name.eq_ignore_ascii_case("cpolice.cdf") {
                cpolice = Some(def);
            } else if name.eq_ignore_ascii_case("aaebnkr1.cdf") {
                aaebnkr1 = Some(def);
            } else if name.eq_ignore_ascii_case("colightn.cdf") {
                colightn = Some(def);
            }
        }

        let calisbon = calisbon.unwrap();
        assert_eq!(calisbon.chassis.name, "'59 Adirondac Lisbon");
        assert_eq!(calisbon.chassis.code_name.as_deref(), Some("lis"));
        assert_eq!(calisbon.chassis.cost, 17995);
        assert_eq!(calisbon.chassis.coef_drag, vec![10.0, 6.5, 4.0, 2.4]);
        assert_eq!(
            calisbon.chassis.engine_power,
            vec![246.0, 300.0, 323.0, 380.0]
        );
        assert_eq!(calisbon.chassis.wheels, vec!["walisbon.six"]);
        assert_eq!(
            calisbon.chassis.stock_paint,
            Some(PaintOption {
                file: "calisbon.tga".to_owned(),
                display_name: Some("Turquoise Dream".to_owned()),
            })
        );

        let crobot = crobot.unwrap();
        assert_eq!(crobot.chassis.cost, 10_000_000_000);
        assert!(crobot.chassis.bbox_offsets.is_some());
        assert_eq!(crobot.chassis.bbox_offsets.unwrap().top, Some(10.0));

        let cpolice = cpolice.unwrap();
        assert!(cpolice.chassis.siren);

        let aaebnkr1 = aaebnkr1.unwrap();
        assert_eq!(aaebnkr1.chassis.mass, Some(1.0));
        assert!(aaebnkr1.chassis.wheels.is_empty());

        let colightn = colightn.unwrap();
        assert_eq!(colightn.chassis.alt_paints.len(), 2);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn parse_all_shipped_vdf_files() {
        let entries = read_zfs_entries(&game_data_dir().join("i82.zfs"));
        let zfs_vdfs = entries_with_ext(&entries, "vdf");
        assert_eq!(zfs_vdfs.len(), 182);

        let mut t01manta = None;
        let mut bnkgen01 = None;
        let mut helgen01 = None;

        for (name, bytes) in &zfs_vdfs {
            let text = decode_i82_text(bytes);
            let def =
                parse_vdf(&text).unwrap_or_else(|e| panic!("failed to parse zfs {name}: {e}"));
            assert!(!def.chassis.is_empty(), "{name}: empty chassis");
            if name.eq_ignore_ascii_case("t01manta.vdf") {
                t01manta = Some(def);
            } else if name.eq_ignore_ascii_case("bnkgen01.vdf") {
                bnkgen01 = Some(def);
            } else if name.eq_ignore_ascii_case("helgen01.vdf") {
                helgen01 = Some(def);
            }
        }

        let variant_dir = game_data_dir().join("variant");
        let mut loose_count = 0usize;
        let mut oiler = None;
        for entry in std::fs::read_dir(&variant_dir).expect("read variant dir") {
            let path = entry.unwrap().path();
            if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("vdf"))
            {
                let bytes = std::fs::read(&path).unwrap();
                let text = decode_i82_text(&bytes);
                let def = parse_vdf(&text)
                    .unwrap_or_else(|e| panic!("failed to parse loose {}: {e}", path.display()));
                assert!(!def.chassis.is_empty());
                if path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case("vaL_X999.vdf"))
                {
                    oiler = Some(def);
                }
                loose_count += 1;
            }
        }
        assert_eq!(loose_count, 30);

        let t01manta = t01manta.unwrap();
        assert_eq!(t01manta.variant_name, "t01manta");
        assert_eq!(t01manta.weapons.len(), 2);

        let bnkgen01 = bnkgen01.unwrap();
        assert_eq!(bnkgen01.object_kind, VehicleObjectKind::Bunker);
        assert_eq!(bnkgen01.weapons.len(), 2);

        let helgen01 = helgen01.unwrap();
        assert_eq!(helgen01.weapons.len(), 4);
        assert_eq!(helgen01.weapons[0].x, 0);

        let oiler = oiler.unwrap();
        assert_eq!(oiler.variant_name, "Oiler");
        assert_eq!(oiler.paint.as_deref(), Some("colightn.tga"));
        assert_eq!(oiler.weapons.len(), 4);
        assert_eq!(oiler.specials.len(), 2);
        assert_eq!(oiler.shields.len(), 5);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn parse_all_shipped_wdf_files() {
        let entries = read_zfs_entries(&game_data_dir().join("i82.zfs"));
        let files = entries_with_ext(&entries, "wdf");
        assert_eq!(files.len(), 42);

        let mut garmor = None;
        let mut gccannot = None;
        let mut gdpspray = None;

        for (name, bytes) in &files {
            let text = decode_i82_text(bytes);
            let def = parse_wdf(&text).unwrap_or_else(|e| panic!("failed to parse {name}: {e}"));
            assert!(!def.id.is_empty(), "{name}: empty id");
            assert_eq!(def.kind, "Weapon_Name");
            assert!(
                !def.geometry_files.is_empty(),
                "{name}: empty geometry_files"
            );
            if name.eq_ignore_ascii_case("garmor.wdf") {
                garmor = Some(def);
            } else if name.eq_ignore_ascii_case("gccannot.wdf") {
                gccannot = Some(def);
            } else if name.eq_ignore_ascii_case("gdpspray.wdf") {
                gdpspray = Some(def);
            }
        }

        let garmor = garmor.unwrap();
        assert_eq!(garmor.id, "Armor");
        assert_eq!(garmor.armor_points, Some(1500));
        assert_eq!(garmor.mask, 2147483648);
        assert_eq!(garmor.item_type, 2);

        let gccannot = gccannot.unwrap();
        assert_eq!(gccannot.yaw_rate, Some(2.0));
        assert_eq!(gccannot.pitch_rate, Some(2.0));

        let gdpspray = gdpspray.unwrap();
        assert_eq!(gdpspray.max_ammo, 14);
        assert!((gdpspray.fire_rate - 0.25).abs() < 1e-6);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn parse_all_shipped_stf_files() {
        let entries = read_zfs_entries(&game_data_dir().join("i82.zfs"));
        let files = entries_with_ext(&entries, "stf");
        assert_eq!(files.len(), 494);

        let mut saw_regen = false;
        let mut saw_ped = false;
        let mut saw_ctf_base = false;
        let mut saw_gate = false;
        let mut bsp_count = 0usize;

        for (name, bytes) in &files {
            let text = decode_i82_text(bytes);
            let def = parse_stf(&text).unwrap_or_else(|e| panic!("failed to parse {name}: {e}"));
            assert!(
                !def.entity.geometry_files.is_empty(),
                "{name}: empty geometry"
            );
            if def.bsp_collision {
                bsp_count += 1;
            }
            match def.class {
                ObjectClass::Regen => {
                    saw_regen = true;
                    assert_eq!(def.trigger_radius, Some(3.0));
                    assert!(def.driveable);
                }
                ObjectClass::Pedestrian => {
                    saw_ped = true;
                    let ped = def.pedestrian.as_ref().expect("pedestrian data");
                    assert!(!ped.name.is_empty());
                    assert!(ped.run_speed > ped.walk_speed);
                }
                ObjectClass::CtfBase => {
                    saw_ctf_base = true;
                    assert!(def.driveable);
                }
                ObjectClass::Gate => saw_gate = true,
                ObjectClass::Other(ref other) => panic!("unexpected stf class {other} in {name}"),
                _ => {}
            }
        }

        assert!(saw_regen && saw_ped && saw_ctf_base && saw_gate);
        assert!(bsp_count > 200);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn parse_all_shipped_def_map_simtext_paint_netgame() {
        let gdir = game_data_dir();
        let entries = read_zfs_entries(&gdir.join("i82.zfs"));

        let map_files = entries_with_ext(&entries, "map");
        assert_eq!(map_files.len(), 34);
        for (name, bytes) in &map_files {
            let text = decode_i82_text(bytes);
            let radar =
                parse_map_radar(&text).unwrap_or_else(|e| panic!("failed to parse {name}: {e}"));
            assert!(radar.world_size > 0, "{name}: zero world_size");
        }

        let carlist_bytes = entries
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case("carlist.def"))
            .map(|(_, b)| b.as_slice())
            .expect("carlist.def");
        let carlist = parse_carlist(&decode_i82_text(carlist_bytes)).unwrap();
        assert_eq!(carlist.small.len(), 10);
        assert_eq!(carlist.medium.len(), 7);
        assert_eq!(carlist.large.len(), 9);
        assert_eq!(carlist.other.len(), 7);

        let cft_files: Vec<_> = entries
            .iter()
            .filter(|(n, _)| {
                let lower = n.to_ascii_lowercase();
                lower.starts_with("cft") && lower.ends_with(".def")
            })
            .collect();
        assert_eq!(cft_files.len(), 4);
        for (name, bytes) in &cft_files {
            let grid = parse_chassis_grid(&decode_i82_text(bytes))
                .unwrap_or_else(|e| panic!("failed to parse {name}: {e}"));
            assert_eq!(grid.num_internal_comp, 4);
            assert!(!grid.chassis_image.is_empty());
            assert!(grid.spaces.len() >= 6);
            assert_eq!(grid.engine_upgrades.len(), 4);
            assert_eq!(grid.transmission_upgrades.len(), 4);
            assert_eq!(grid.suspension_upgrades.len(), 4);
            assert_eq!(grid.brakes_upgrades.len(), 4);
        }

        let simtext_bytes = entries
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case("simtext.txt"))
            .map(|(_, b)| b.as_slice())
            .expect("simtext.txt");
        let simtext = parse_simtext(&decode_i82_text(simtext_bytes)).unwrap();
        assert_eq!(simtext.entries.len(), 141);
        assert_eq!(
            simtext.entries.get(&1).map(String::as_str),
            Some("Current scores")
        );
        assert_eq!(simtext.entries.get(&136).map(String::as_str), Some(""));

        let paint_text = decode_i82_text(&std::fs::read(gdir.join("paint/chart.txt")).unwrap());
        let paint_chart = parse_paint_chart(&paint_text).unwrap();
        assert_eq!(paint_chart.entries.len(), 33);
        assert_eq!(paint_chart.entries[0].file_mask, "BUS*.TGA");
        assert_eq!(paint_chart.entries[0].vehicle_name, "Bus");

        let netgame_text = decode_i82_text(&std::fs::read(gdir.join("netgame.cfg")).unwrap());
        let netgame = parse_netgame_cfg(&netgame_text).unwrap();
        assert_eq!(netgame.game_name, "My Game");
        assert_eq!(netgame.max_players, 4);
        assert_eq!(netgame.game_type, "Kills");
        assert_eq!(netgame.condition, 10);

        let dlevel_text = decode_i82_text(&std::fs::read(gdir.join("DLevel.cfg")).unwrap());
        let dlevel = parse_dlevel_cfg(&dlevel_text).unwrap();
        assert!((dlevel.easy.user_define - 3.0).abs() < 1e-6);
        assert!((dlevel.easy.ai_define - 0.33).abs() < 1e-6);
        assert!((dlevel.medium.user_define - 1.75).abs() < 1e-6);
        assert!((dlevel.medium.ai_define - 0.5).abs() < 1e-6);
        assert!((dlevel.hard.user_define - 1.0).abs() < 1e-6);
        assert!((dlevel.hard.ai_define - 1.0).abs() < 1e-6);

        let subs = parse_subtitle_txt(
            "// retail subtitle.txt sample\nGNTauV00.wav\n\"Never get out of the boat.\"\n",
        );
        assert_eq!(
            subs.entries.get("gntauv00.wav").map(String::as_str),
            Some("Never get out of the boat.")
        );
    }

    #[test]
    fn rejects_malformed_inputs() {
        assert!(parse_msa("World_Data { Fog_Min: not_a_float }").is_err());
        assert!(parse_msa("World_Data {").is_err());
        assert!(parse_cdf("Entity_Data {}").is_err());
        assert!(parse_vdf("Vehicle_Object").is_err());
        assert!(parse_wdf("NotAValidHeader").is_err());
        assert!(parse_stf("Structure_Object").is_err());
        assert!(parse_map_radar("Map_Data {}").is_err());
        assert!(parse_simtext("not_a_number : text").is_err());
        assert!(parse_netgame_cfg("").is_err());
        assert!(parse_dlevel_cfg("").is_err());
        assert!(parse_dlevel_cfg("Easy_Level { User_Define = nope }").is_err());
    }
}
