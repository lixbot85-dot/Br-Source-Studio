use axum::Router;
use clap::Parser;
use inquire::Select;
use std::net::SocketAddr;
use std::sync::Arc;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

mod app_state;
mod asset_types;
mod routes;

use app_state::AppState;

#[derive(Parser, Debug)]
#[command(name = "SSBE", about = "SourceStudio Backend Emulator")]
struct Args {
    #[arg(long)]
    mode: Option<String>,

    #[arg(long, default_value_t = 80)]
    port: u16,

    #[arg(long)]
    dev: bool,
}

fn mode_from_arg(arg: &str) -> Option<&'static str> {
    match arg.to_lowercase().as_str() {
        "asset-grab" | "assetgrab" | "grab" => Some("Asset Grab Mode"),
        "normal" | "regular" => Some("Regular Mode"),
        "mirror" | "reflection" => Some("Reflection Mode"),
        _ => None,
    }
}

#[tokio::main]
async fn main() {
    let args = Args::parse();

    let log_level = if args.dev { "debug" } else { "info" };
    tracing_subscriber::registry()
        .with(tracing_subscriber::EnvFilter::new(
            std::env::var("RUST_LOG").unwrap_or_else(|_| log_level.into()),
        ))
        .with(tracing_subscriber::fmt::layer())
        .init();

    // gimme cookie :)
    let exe_dir = match std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
    {
        Some(d) => d,
        None => {
            // no cookie :(
            tracing::error!("nao foi possivel determinar pasta do SSBE.exe");
            std::process::exit(1);
        }
    };
    if let Err(e) = std::env::set_current_dir(&exe_dir) {
        tracing::error!("falha ao chdir para {}: {}", exe_dir.display(), e);
        std::process::exit(1);
    }

    let mode = match &args.mode {
        Some(m) => match mode_from_arg(m) {
            Some(l) => l.to_string(),
            None => {
                tracing::error!(
                    "modo invalido: '{}'. Use: asset-grab | normal | mirror",
                    m
                );
                std::process::exit(1);
            }
        },
        None => {
            let modes = vec!["Asset Grab Mode", "Regular Mode", "Reflection Mode"];
            match Select::new("Como iniciar o backend do SourceStudio?", modes).prompt() {
                Ok(m) => m.to_string(),
                Err(_) => {
                    println!("Modo nao selecionado, saindo...");
                    return;
                }
            }
        }
    };

    let static_dir = exe_dir.join("static");
    if !static_dir.exists() {
        tracing::error!("static/ nao encontrado em {}", static_dir.display());
        tracing::error!("Copie a pasta static/ do studio-offline para junto do SSBE.exe");
        std::process::exit(1);
    }

    if mode == "Asset Grab Mode" {
        let cookie = exe_dir.join("cookie.txt");
        if !cookie.exists() {
            tracing::error!("cookie.txt nao encontrado em {}", cookie.display());
            tracing::error!("Crie cookie.txt com seu .ROBLOSECURITY (uma linha)");
            std::process::exit(1);
        }
    }

    tracing::info!("modo: {}", mode);
    tracing::info!("static: {}", static_dir.display());

    let app_state = Arc::new(AppState { mode: mode.clone() });

    let app = Router::new()
        .nest(
            "/v2/settings/application/PCStudioApp",
            routes::client_settings::routes(),
        )
        .nest("/oauth", routes::oauth::routes())
        .nest("/assets", routes::upload::routes())
        .merge(routes::assets::routes())
        .merge(routes::static_handlers::routes())
        .merge(routes::telemetry::routes())
        .merge(routes::universal_app_config::routes())
        .with_state(app_state);

    let addr = SocketAddr::from(([127, 0, 0, 1], args.port));
    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            tracing::error!("falha ao bind em {}: {}", addr, e);
            tracing::error!("Porta 80 no Windows pode exigir admin; tente --port 8080");
            std::process::exit(1);
        }
    };
    tracing::info!("listening on http://{}", addr);
    if let Err(e) = axum::serve(listener, app).await {
        tracing::error!("servidor encerrado: {}", e);
        std::process::exit(1);
    }
}