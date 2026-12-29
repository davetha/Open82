use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use i82_server::{AppState, ServerConfig, build_router};
use i82_vfs::{
    detect_installed_game_dir, load_saved_game_dir, normalize_game_dir, resolve_web_dir,
    save_game_dir,
};

#[derive(Debug, Parser)]
#[command(
    name = "i82-server",
    version,
    about = "Open82 hosted asset & multiplayer server"
)]
struct Cli {
    #[arg(long)]
    game_dir: Option<PathBuf>,

    #[arg(long)]
    pick_dir: bool,

    #[arg(long)]
    no_picker: bool,

    #[arg(long)]
    open: bool,

    #[arg(long)]
    no_open: bool,

    #[arg(long, default_value = "127.0.0.1:8080")]
    bind: String,

    #[arg(long)]
    no_assets: bool,

    #[arg(long)]
    hashes: bool,

    #[arg(long)]
    web_dir: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    let show_gui_errors = cli.game_dir.is_none() && !cli.no_picker;
    match run(cli).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            if show_gui_errors {
                rfd::MessageDialog::new()
                    .set_title("Open82 Server - Unable to Start")
                    .set_level(rfd::MessageLevel::Error)
                    .set_description(err.to_string())
                    .set_buttons(rfd::MessageButtons::Ok)
                    .show();
            }
            ExitCode::FAILURE
        }
    }
}

fn pick_game_dir_interactive(initial: Option<&Path>) -> Result<PathBuf, String> {
    loop {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Open82 - Select your Interstate '82 folder (containing i82.zfs)");
        if let Some(dir) = initial
            && dir.is_dir()
        {
            dialog = dialog.set_directory(dir);
        }
        let Some(picked) = dialog.pick_folder() else {
            return Err(
                "No Interstate '82 folder selected. Run again and select the folder containing i82.zfs (or pass --game-dir <path>).".to_string(),
            );
        };
        if let Some(valid) = normalize_game_dir(&picked) {
            save_game_dir(&valid);
            return Ok(valid);
        }
        let retry = rfd::MessageDialog::new()
            .set_title("Open82 - Interstate '82 Files Not Found")
            .set_level(rfd::MessageLevel::Warning)
            .set_description(format!(
                "Could not find i82.zfs inside:\n{}\n\nPlease select your extracted Interstate '82 installation folder (such as your GOG Games\\Interstate '82 directory).",
                picked.display()
            ))
            .set_buttons(rfd::MessageButtons::OkCancel)
            .show();
        if retry != rfd::MessageDialogResult::Ok {
            return Err(format!(
                "i82.zfs not found in selected folder {}",
                picked.display()
            ));
        }
    }
}

fn resolve_server_game_dir(cli: &Cli) -> Result<PathBuf, String> {
    if let Some(explicit) = &cli.game_dir {
        if let Some(valid) = normalize_game_dir(explicit) {
            save_game_dir(&valid);
            return Ok(valid);
        }
        return Ok(explicit.clone());
    }
    let saved = load_saved_game_dir();
    if !cli.pick_dir {
        if let Some(dir) = saved {
            return Ok(dir);
        }
        if let Some(dir) = detect_installed_game_dir() {
            save_game_dir(&dir);
            return Ok(dir);
        }
    }
    if !cli.no_picker {
        return pick_game_dir_interactive(saved.as_deref());
    }
    Ok(PathBuf::from(".game-data/i82"))
}

fn open_url_in_browser(url: &str) {
    #[cfg(target_os = "windows")]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(url).spawn();
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

async fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let double_click_launch = cli.game_dir.is_none() && !cli.no_picker;
    let game_dir = resolve_server_game_dir(&cli)?;
    let web_dir = resolve_web_dir(cli.web_dir.as_deref())?;
    let should_open_browser =
        !cli.no_open && web_dir.is_some() && (cli.open || double_click_launch);
    let config = ServerConfig {
        game_dir,
        bind: cli.bind,
        serve_assets: !cli.no_assets,
        compute_hashes: cli.hashes,
        web_dir,
    };
    let state = AppState::load(&config.game_dir, config.compute_hashes)?;
    let app = build_router(
        state.clone(),
        config.serve_assets,
        config.web_dir.as_deref(),
    );

    let listener = match tokio::net::TcpListener::bind(config.bind.as_str()).await {
        Ok(l) => l,
        Err(err) if double_click_launch && config.bind == "127.0.0.1:8080" => {
            let mut bound = None;
            for port in 8081..=8095 {
                if let Ok(l) = tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
                    bound = Some(l);
                    break;
                }
            }
            match bound {
                Some(l) => l,
                None => tokio::net::TcpListener::bind("127.0.0.1:0")
                    .await
                    .map_err(|_| err)?,
            }
        }
        Err(err) => return Err(Box::new(err)),
    };
    let local_addr = listener.local_addr()?;
    print_banner(&config, &state, local_addr);

    if should_open_browser {
        let host = if local_addr.ip().is_unspecified() {
            "127.0.0.1".to_string()
        } else {
            local_addr.ip().to_string()
        };
        let url = format!("http://{host}:{}", local_addr.port());
        println!("  opening    {url}");
        open_url_in_browser(&url);
    }

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    eprintln!("i82-server stopped");
    Ok(())
}

fn print_banner(config: &ServerConfig, state: &AppState, local_addr: SocketAddr) {
    let base = format!("http://{local_addr}");
    let custom = state.arenas.iter().filter(|arena| arena.is_custom).count();
    println!("Open82 server {}", env!("CARGO_PKG_VERSION"));
    println!("  game dir   {}", config.game_dir.display());
    println!(
        "             {} VFS entries, {} arenas ({} custom)",
        state.index.entries.len(),
        state.arenas.len(),
        custom
    );
    if config.serve_assets {
        println!("  assets     {base}/assets/index.json");
        println!("             {base}/assets/file/{{name}}");
        println!("             {base}/assets/raw/{{path}} (HTTP Range)");
    } else {
        println!("  assets     not hosted (--no-assets)");
    }
    match &config.web_dir {
        Some(dir) => println!("  web        {base}/ (from {})", dir.display()),
        None => println!("  web        not mounted (pass --web-dir <path>)"),
    }
    println!("  health     {base}/health");
    println!("  arenas     {base}/api/arenas");
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
}
