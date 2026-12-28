use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use i82_formats::ascii::{
    decode_i82_text, parse_carlist, parse_cdf, parse_chassis_grid, parse_map_radar, parse_msa,
    parse_netgame_cfg, parse_paint_chart, parse_simtext, parse_stf, parse_vdf, parse_wdf,
};
use i82_formats::image_fmt::{RimfPixelFormat, decode_bmp, decode_tga, parse_rimf};
use i82_formats::mrm::MrmTerrain;
use i82_formats::sbx::SbxModel;
use i82_vfs::{LocalDirProvider, VfsProvider, ZfsArchive};
use serde::Serialize;

#[derive(Debug, Parser)]
#[command(
    name = "i82-inspect",
    about = "Inspect and verify Interstate '82 assets"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    Verify {
        game_dir: PathBuf,
        #[arg(long)]
        json: bool,
    },
    List {
        game_dir: PathBuf,
        #[arg(long)]
        ext: Option<String>,
    },
    Index {
        game_dir: PathBuf,
        #[arg(long)]
        hashes: bool,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    Level {
        game_dir: PathBuf,
        name: String,
        #[arg(long)]
        json: bool,
    },
    Model {
        game_dir: PathBuf,
        name: String,
        #[arg(long)]
        json: bool,
    },
    Vehicle {
        game_dir: PathBuf,
        name: String,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Default, Serialize)]
struct CategoryReport {
    category: String,
    total: usize,
    passed: usize,
    failed: usize,
}

#[derive(Debug, Serialize)]
struct FailureRecord {
    category: String,
    file: String,
    error: String,
}

#[derive(Debug, Serialize)]
struct VerifyReport {
    game_dir: String,
    vfs_entries: usize,
    categories: Vec<CategoryReport>,
    total_checked: usize,
    total_passed: usize,
    total_failed: usize,
    failures: Vec<FailureRecord>,
}

fn check_batch<F>(
    category: &str,
    items: Vec<(String, Vec<u8>)>,
    failures: &mut Vec<FailureRecord>,
    mut parse_fn: F,
) -> CategoryReport
where
    F: FnMut(&str, &[u8]) -> Result<(), String>,
{
    let total = items.len();
    let mut passed = 0;
    for (name, bytes) in items {
        match parse_fn(&name, &bytes) {
            Ok(()) => passed += 1,
            Err(error) => failures.push(FailureRecord {
                category: category.to_string(),
                file: name,
                error,
            }),
        }
    }
    CategoryReport {
        category: category.to_string(),
        total,
        passed,
        failed: total - passed,
    }
}

fn load_vfs_ext(vfs: &LocalDirProvider, ext: &str) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut names = vfs.list_by_ext(ext);
    names.sort();
    let mut out = Vec::with_capacity(names.len());
    for name in names {
        let bytes = vfs
            .read_bytes(&name)
            .map_err(|e| format!("failed to read {name}: {e}"))?;
        out.push((name, bytes));
    }
    Ok(out)
}

fn load_dir_ext(dir: &Path, prefix: &str, ext: &str) -> Result<Vec<(String, Vec<u8>)>, String> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("failed to read {}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case(ext))
        })
        .collect();
    entries.sort();
    let mut out = Vec::with_capacity(entries.len());
    for path in entries {
        let fname = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        let bytes =
            std::fs::read(&path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
        out.push((format!("{prefix}/{fname}"), bytes));
    }
    Ok(out)
}

fn load_zfs_archive_entries(path: &Path, label: &str) -> Result<Vec<(String, Vec<u8>)>, String> {
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let archive =
        ZfsArchive::open(path).map_err(|e| format!("failed to open {}: {e}", path.display()))?;
    let mut entries: Vec<_> = archive.directory().entries().to_vec();
    entries.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
    });
    let mut out = Vec::with_capacity(entries.len());
    for entry in &entries {
        let bytes = archive
            .read_entry(entry)
            .map_err(|e| format!("failed to read {label}/{}: {e}", entry.name))?;
        out.push((format!("{label}/{}", entry.name), bytes));
    }
    Ok(out)
}

fn run_verify(game_dir: &Path, as_json: bool) -> Result<bool, String> {
    let vfs = LocalDirProvider::open(game_dir)
        .map_err(|e| format!("failed to open {}: {e}", game_dir.display()))?;

    let mut failures = Vec::new();
    let mut categories = Vec::new();

    categories.push(check_batch(
        "msa",
        load_vfs_ext(&vfs, "msa")?,
        &mut failures,
        |_, b| {
            parse_msa(&decode_i82_text(b))
                .map(|_| ())
                .map_err(|e| e.to_string())
        },
    ));
    categories.push(check_batch(
        "mrm",
        load_vfs_ext(&vfs, "mrm")?,
        &mut failures,
        |_, b| MrmTerrain::parse(b).map(|_| ()).map_err(|e| e.to_string()),
    ));
    categories.push(check_batch(
        "sbx",
        load_vfs_ext(&vfs, "sbx")?,
        &mut failures,
        |_, b| SbxModel::parse(b).map(|_| ()).map_err(|e| e.to_string()),
    ));
    categories.push(check_batch(
        "stf",
        load_vfs_ext(&vfs, "stf")?,
        &mut failures,
        |_, b| {
            parse_stf(&decode_i82_text(b))
                .map(|_| ())
                .map_err(|e| e.to_string())
        },
    ));
    categories.push(check_batch(
        "cdf",
        load_vfs_ext(&vfs, "cdf")?,
        &mut failures,
        |_, b| {
            parse_cdf(&decode_i82_text(b))
                .map(|_| ())
                .map_err(|e| e.to_string())
        },
    ));

    let mut vdf_items = load_vfs_ext(&vfs, "vdf")?;
    vdf_items.extend(load_dir_ext(&game_dir.join("variant"), "variant", "vdf")?);
    categories.push(check_batch("vdf", vdf_items, &mut failures, |_, b| {
        parse_vdf(&decode_i82_text(b))
            .map(|_| ())
            .map_err(|e| e.to_string())
    }));

    categories.push(check_batch(
        "wdf",
        load_vfs_ext(&vfs, "wdf")?,
        &mut failures,
        |_, b| {
            parse_wdf(&decode_i82_text(b))
                .map(|_| ())
                .map_err(|e| e.to_string())
        },
    ));
    categories.push(check_batch(
        "map",
        load_vfs_ext(&vfs, "map")?,
        &mut failures,
        |_, b| {
            parse_map_radar(&decode_i82_text(b))
                .map(|_| ())
                .map_err(|e| e.to_string())
        },
    ));

    let mut aux_items = Vec::new();
    for name in [
        "carlist.def",
        "cftbus00.def",
        "cftlrg00.def",
        "cftmed00.def",
        "cftsml00.def",
        "simtext.txt",
        "paint/chart.txt",
        "netgame.cfg",
    ] {
        if let Ok(bytes) = vfs.read_bytes(name) {
            aux_items.push((name.to_string(), bytes));
        }
    }
    categories.push(check_batch(
        "def/txt/cfg",
        aux_items,
        &mut failures,
        |name, b| {
            let low = name.to_ascii_lowercase();
            let text = decode_i82_text(b);
            if low == "carlist.def" {
                parse_carlist(&text).map(|_| ()).map_err(|e| e.to_string())
            } else if low.starts_with("cft") && low.ends_with(".def") {
                parse_chassis_grid(&text)
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            } else if low == "simtext.txt" {
                parse_simtext(&text).map(|_| ()).map_err(|e| e.to_string())
            } else if low.ends_with("chart.txt") {
                parse_paint_chart(&text)
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            } else if low == "netgame.cfg" {
                parse_netgame_cfg(&text)
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            } else {
                Ok(())
            }
        },
    ));

    categories.push(check_batch(
        "bmp",
        load_vfs_ext(&vfs, "bmp")?,
        &mut failures,
        |_, b| decode_bmp(b).map(|_| ()).map_err(|e| e.to_string()),
    ));

    let mut tga_items = load_vfs_ext(&vfs, "tga")?;
    tga_items.extend(load_dir_ext(&game_dir.join("paint"), "paint", "tga")?);
    categories.push(check_batch("tga", tga_items, &mut failures, |_, b| {
        decode_tga(b).map(|_| ()).map_err(|e| e.to_string())
    }));

    let mut rim_items = Vec::new();
    rim_items.extend(load_zfs_archive_entries(
        &game_dir.join("Data/Shell/ui555.zfs"),
        "ui555.zfs",
    )?);
    rim_items.extend(load_zfs_archive_entries(
        &game_dir.join("Data/Shell/ui565.zfs"),
        "ui565.zfs",
    )?);
    if rim_items.is_empty() {
        rim_items = load_vfs_ext(&vfs, "rim")?;
    }
    categories.push(check_batch("rim", rim_items, &mut failures, |_, b| {
        parse_rimf(b, RimfPixelFormat::Auto)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }));

    let total_checked: usize = categories.iter().map(|c| c.total).sum();
    let total_passed: usize = categories.iter().map(|c| c.passed).sum();
    let total_failed: usize = categories.iter().map(|c| c.failed).sum();

    let report = VerifyReport {
        game_dir: game_dir.display().to_string(),
        vfs_entries: vfs.list_files().len(),
        categories,
        total_checked,
        total_passed,
        total_failed,
        failures,
    };

    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
        );
    } else {
        println!(
            "Interstate '82 Asset Verification: {} ({} VFS entries)",
            report.game_dir, report.vfs_entries
        );
        println!(
            "{:<14} {:>8} {:>8} {:>8}",
            "Category", "Total", "Passed", "Failed"
        );
        println!("{}", "-".repeat(42));
        for cat in &report.categories {
            println!(
                "{:<14} {:>8} {:>8} {:>8}",
                cat.category, cat.total, cat.passed, cat.failed
            );
        }
        println!("{}", "-".repeat(42));
        println!(
            "{:<14} {:>8} {:>8} {:>8}",
            "TOTAL", report.total_checked, report.total_passed, report.total_failed
        );
        if !report.failures.is_empty() {
            println!("\nFailures:");
            for f in &report.failures {
                println!("  [{}] {}: {}", f.category, f.file, f.error);
            }
        }
    }

    Ok(report.total_failed == 0)
}

fn run_list(game_dir: &Path, ext: Option<&str>) -> Result<(), String> {
    let vfs = LocalDirProvider::open(game_dir).map_err(|e| e.to_string())?;
    let mut names = match ext {
        Some(ext) => vfs.list_by_ext(ext),
        None => vfs.list_files(),
    };
    names.sort();
    for name in &names {
        if let Some(info) = vfs.entry_info(name) {
            println!("{:<28} {:>10}  {}", info.name, info.size, info.source);
        } else {
            println!("{name}");
        }
    }
    println!("({} files)", names.len());
    Ok(())
}

fn run_index(game_dir: &Path, hashes: bool, out: Option<&Path>) -> Result<(), String> {
    let vfs = LocalDirProvider::open(game_dir).map_err(|e| e.to_string())?;
    let index = vfs.build_index(hashes).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(&index).map_err(|e| e.to_string())?;
    if let Some(out_path) = out {
        std::fs::write(out_path, &json).map_err(|e| e.to_string())?;
        println!(
            "Wrote {} entries to {}",
            index.entries.len(),
            out_path.display()
        );
    } else {
        println!("{json}");
    }
    Ok(())
}

fn run_level(game_dir: &Path, name: &str, as_json: bool) -> Result<(), String> {
    let vfs = LocalDirProvider::open(game_dir).map_err(|e| e.to_string())?;
    let msa_name = if name.to_ascii_lowercase().ends_with(".msa") {
        name.to_string()
    } else {
        format!("{name}.msa")
    };
    let msa_bytes = vfs.read_bytes(&msa_name).map_err(|e| e.to_string())?;
    let msa = parse_msa(&decode_i82_text(&msa_bytes)).map_err(|e| e.to_string())?;

    let terrain_name = msa.terrain_file.clone();
    let terrain = if !terrain_name.is_empty() && vfs.exists(&terrain_name) {
        let mrm_bytes = vfs.read_bytes(&terrain_name).map_err(|e| e.to_string())?;
        Some(MrmTerrain::parse(&mrm_bytes).map_err(|e| e.to_string())?)
    } else {
        None
    };

    if as_json {
        #[derive(Serialize)]
        struct LevelDump<'a> {
            msa: &'a i82_formats::ascii::MsaLevel,
            terrain_version: Option<u32>,
            terrain_textures: usize,
            terrain_tiles: usize,
            terrain_splines: usize,
        }
        let dump = LevelDump {
            msa: &msa,
            terrain_version: terrain.as_ref().map(|t| t.version),
            terrain_textures: terrain.as_ref().map_or(0, |t| t.textures.len()),
            terrain_tiles: terrain.as_ref().map_or(0, |t| t.tiles.len()),
            terrain_splines: terrain.as_ref().map_or(0, |t| t.splines.len()),
        };
        println!(
            "{}",
            serde_json::to_string_pretty(&dump).map_err(|e| e.to_string())?
        );
        return Ok(());
    }

    let spawns = msa
        .objects
        .iter()
        .filter(|o| o.file.to_ascii_lowercase().contains("spawn"))
        .count();
    let ctf_bases = msa
        .objects
        .iter()
        .filter(|o| o.file.to_ascii_lowercase().contains("ctfba"))
        .count();
    let regens = msa
        .objects
        .iter()
        .filter(|o| o.file.to_ascii_lowercase().contains("gyrpt"))
        .count();

    println!(
        "Level: {} — \"{}\"",
        msa_name, msa.world.mission_description
    );
    println!(
        "  Terrain: {} | Music track: {:?} | Instant Action: {} | Underground: {}",
        msa.terrain_file, msa.music_track, msa.world.instant_action, msa.world.underground
    );
    println!(
        "  Surfaces: {} | Roads: {} | Objects: {} (spawns={}, ctf_bases={}, regen_pads={}) | Lights: {}",
        msa.surfaces.len(),
        msa.roads.len(),
        msa.objects.len(),
        spawns,
        ctf_bases,
        regens,
        msa.lights.len()
    );
    if let Some(mrm) = &terrain {
        let mut diffs: Vec<f32> = msa
            .objects
            .iter()
            .filter_map(|o| {
                mrm.sample_height(o.position[0], o.position[2])
                    .map(|h| (o.position[1] - h).abs())
            })
            .collect();
        diffs.sort_by(|a, b| a.total_cmp(b));
        let median = diffs.get(diffs.len() / 2).copied().unwrap_or(0.0);
        println!(
            "  MRM v{}: {} tiles, {} textures, {} splines | Object-to-terrain median |dy| = {:.4}m ({} objects sampled)",
            mrm.version,
            mrm.tiles.len(),
            mrm.textures.len(),
            mrm.splines.len(),
            median,
            diffs.len()
        );
    }
    Ok(())
}

fn run_model(game_dir: &Path, name: &str, as_json: bool) -> Result<(), String> {
    let vfs = LocalDirProvider::open(game_dir).map_err(|e| e.to_string())?;
    let sbx_name = if name.to_ascii_lowercase().ends_with(".sbx") {
        name.to_string()
    } else {
        format!("{name}.sbx")
    };
    let bytes = vfs.read_bytes(&sbx_name).map_err(|e| e.to_string())?;
    let model = SbxModel::parse(&bytes).map_err(|e| e.to_string())?;

    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&model).map_err(|e| e.to_string())?
        );
        return Ok(());
    }

    println!(
        "Model: {} (v{}, flags=0x{:x})",
        sbx_name, model.version, model.header_flags
    );
    println!(
        "  Materials: {} | Nodes: {} | Vertices: {} | Triangles: {} | BSP nodes: {}",
        model.materials.len(),
        model.nodes.len(),
        model.total_vertices(),
        model.total_triangles(),
        model.total_bsp_nodes()
    );
    println!("  Textures: {:?}", model.referenced_textures());
    println!("  Named nodes:");
    for (idx, node) in model.nodes.iter().enumerate() {
        let verts = node.mesh.as_ref().map_or(0, |m| m.vertices.len());
        let faces = node.mesh.as_ref().map_or(0, |m| m.faces.len());
        let bsp = node.bsp.as_ref().map_or(0, |b| b.nodes.len());
        let wp = model.world_transform(idx).w_axis;
        println!(
            "    [{idx:2}] {:<16} parent={:?} verts={verts} faces={faces} bsp={bsp} world=({:.2}, {:.2}, {:.2})",
            node.name, node.parent, wp.x, wp.y, wp.z
        );
    }
    Ok(())
}

fn run_vehicle(game_dir: &Path, name: &str, as_json: bool) -> Result<(), String> {
    let vfs = LocalDirProvider::open(game_dir).map_err(|e| e.to_string())?;
    let vdf_name = if name.to_ascii_lowercase().ends_with(".vdf") {
        name.to_string()
    } else {
        format!("{name}.vdf")
    };
    let vdf_bytes = vfs.read_bytes(&vdf_name).map_err(|e| e.to_string())?;
    let vdf = parse_vdf(&decode_i82_text(&vdf_bytes)).map_err(|e| e.to_string())?;

    let cdf_name = if vdf.chassis.to_ascii_lowercase().ends_with(".cdf") {
        vdf.chassis.clone()
    } else {
        format!("{}.cdf", vdf.chassis)
    };
    let cdf_bytes = vfs.read_bytes(&cdf_name).map_err(|e| e.to_string())?;
    let cdf = parse_cdf(&decode_i82_text(&cdf_bytes)).map_err(|e| e.to_string())?;

    if as_json {
        #[derive(Serialize)]
        struct VehicleDump<'a> {
            vdf: &'a i82_formats::ascii::VehicleDef,
            cdf: &'a i82_formats::ascii::ChassisDef,
        }
        println!(
            "{}",
            serde_json::to_string_pretty(&VehicleDump {
                vdf: &vdf,
                cdf: &cdf
            })
            .map_err(|e| e.to_string())?
        );
        return Ok(());
    }

    println!(
        "Vehicle: {} (variant=\"{}\", chassis={} / \"{}\")",
        vdf_name, vdf.variant_name, cdf_name, cdf.chassis.name
    );
    println!(
        "  Weight: {:?} lb (base {}) | Armor: {:?} (base {}) | Internal: {}",
        vdf.weight, cdf.chassis.weight, vdf.armor, cdf.chassis.armor, cdf.chassis.internal
    );
    println!(
        "  Tiers: Engine={} Transmission={} Suspension={} Brakes={}",
        vdf.engine, vdf.transmission, vdf.suspension, vdf.brakes
    );
    println!(
        "  Physics: power={:?} drag={:?} diff={:?} grip={:?} skid={:?} cg={:?}",
        cdf.chassis.engine_power,
        cdf.chassis.coef_drag,
        cdf.chassis.rear_differential,
        cdf.chassis.tire_friction,
        cdf.chassis.tire_skid_friction,
        cdf.chassis.cg_offset
    );
    println!(
        "  Geometry: {:?} | Wheels: {:?}",
        cdf.entity.geometry_files, cdf.chassis.wheels
    );
    println!(
        "  Loadout: {} weapons, {} specials, {} shields",
        vdf.weapons.len(),
        vdf.specials.len(),
        vdf.shields.len()
    );
    for w in &vdf.weapons {
        println!(
            "    Weapon [{} @ ({:?}, {:?})]: {}",
            w.mount, w.x, w.y, w.name
        );
    }
    Ok(())
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Verify { game_dir, json } => match run_verify(&game_dir, json) {
            Ok(true) => Ok(()),
            Ok(false) => return ExitCode::FAILURE,
            Err(e) => Err(e),
        },
        Command::List { game_dir, ext } => run_list(&game_dir, ext.as_deref()),
        Command::Index {
            game_dir,
            hashes,
            out,
        } => run_index(&game_dir, hashes, out.as_deref()),
        Command::Level {
            game_dir,
            name,
            json,
        } => run_level(&game_dir, &name, json),
        Command::Model {
            game_dir,
            name,
            json,
        } => run_model(&game_dir, &name, json),
        Command::Vehicle {
            game_dir,
            name,
            json,
        } => run_vehicle(&game_dir, &name, json),
    };

    if let Err(err) = result {
        eprintln!("error: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
