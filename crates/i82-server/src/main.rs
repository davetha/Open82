use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use i82_server::{AppState, ServerConfig, build_router};

#[derive(Debug, Parser)]
#[command(
    name = "i82-server",
    version,
    about = "Interstate '82 hosted asset server"
)]
struct Cli {
    /// Extracted Interstate '82 game directory to serve.
    #[arg(long, default_value = ".game-data/i82")]
    game_dir: PathBuf,

    /// Address to listen on.
    #[arg(long, default_value = "127.0.0.1:8080")]
    bind: String,

    /// Serve only /health and /api/arenas; no game assets.
    #[arg(long)]
    no_assets: bool,

    /// Hash every asset (SHA-256) for the index at startup. Slower startup.
    #[arg(long)]
    hashes: bool,

    /// Directory of the web build served for unmatched paths. Defaults to `web` when it exists.
    #[arg(long)]
    web_dir: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

async fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let web_dir = match cli.web_dir {
        Some(dir) if !dir.is_dir() => {
            return Err(format!("--web-dir {} is not a directory", dir.display()).into());
        }
        Some(dir) => Some(dir),
        None => Path::new("web").is_dir().then(|| PathBuf::from("web")),
    };
    let config = ServerConfig {
        game_dir: cli.game_dir,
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

    let listener = tokio::net::TcpListener::bind(config.bind.as_str()).await?;
    let local_addr = listener.local_addr()?;
    print_banner(&config, &state, local_addr);

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    eprintln!("i82-server stopped");
    Ok(())
}

fn print_banner(config: &ServerConfig, state: &AppState, local_addr: SocketAddr) {
    let base = format!("http://{local_addr}");
    let custom = state.arenas.iter().filter(|arena| arena.is_custom).count();
    println!("i82-server {}", env!("CARGO_PKG_VERSION"));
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
        Some(dir) => println!(
            "  web        {} (served for unmatched paths)",
            dir.display()
        ),
        None => println!("  web        none"),
    }
    println!("  listening  {base}  (Ctrl-C to stop)");
}

async fn shutdown_signal() {
    if let Err(err) = tokio::signal::ctrl_c().await {
        eprintln!("error: failed to listen for Ctrl-C: {err}");
        std::process::exit(1);
    }
    eprintln!("\ni82-server shutting down, waiting for in-flight requests (Ctrl-C again to force)");
    tokio::spawn(async {
        if tokio::signal::ctrl_c().await.is_ok() {
            eprintln!("i82-server: forced exit");
            std::process::exit(130);
        }
    });
}
