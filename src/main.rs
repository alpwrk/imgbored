mod auth;
mod config;
mod db;
mod error;
mod images;
mod routes;
mod seed;
mod state;

use std::sync::Arc;

use anyhow::Result;
use tokio::net::TcpListener;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

use crate::{config::Config, state::AppState};

#[tokio::main]
async fn main() -> Result<()> {
    dotenvy::dotenv().ok();
    init_tracing();

    let config = Config::from_env()?;
    config.ensure_dirs()?;

    if std::env::args().nth(1).as_deref() == Some("seed") {
        let count = seed_count_argument().unwrap_or(config.seed_count);
        let pool = db::connect(&config).await?;
        db::migrate(&pool).await?;
        seed::seed(&config, &pool, count).await?;
        db::mark_seeded(&pool).await?;
        return Ok(());
    }

    let pool = db::connect(&config).await?;
    db::migrate(&pool).await?;

    let empty = db::count_images(&pool).await? == 0;
    if config.seed_demo && empty && !db::is_seeded(&pool).await? {
        seed::seed(&config, &pool, config.seed_count).await?;
    }
    if config.seed_demo {
        db::mark_seeded(&pool).await?;
    }

    tracing::info!(
        "admin login: user '{}' (password {})",
        config.admin_user,
        if config.admin_password_generated {
            "generated, see above"
        } else {
            "from ADMIN_PASSWORD"
        }
    );

    let state = AppState {
        pool,
        config: Arc::new(config),
    };

    let app = routes::router(state.clone());
    let listener = TcpListener::bind(state.config.bind).await?;
    tracing::info!("listening on http://{}", state.config.bind);
    tracing::info!("public gallery: /  |  admin dashboard: /admindash");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    Ok(())
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,tower_http=warn"));

    tracing_subscriber::registry()
        .with(filter)
        .with(tracing_subscriber::fmt::layer().with_target(false))
        .init();
}

fn seed_count_argument() -> Option<usize> {
    let arguments: Vec<String> = std::env::args().collect();
    let mut index = 0;
    while index < arguments.len() {
        if arguments[index] == "--count" {
            return arguments
                .get(index + 1)
                .and_then(|value| value.parse().ok());
        }
        index += 1;
    }
    None
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    tracing::info!("shutting down");
}
