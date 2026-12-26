use backend::infrastructure::{
    configure_database, db_kind_from_url, ensure_sqlite_directory, run_migrations, AppConfig,
    DbKind,
};
use backend::{create_router, AppState};
use sqlx::any::AnyPoolOptions;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

fn env_usize(key: &str, default: usize, min: usize, max: usize) -> usize {
    std::env::var(key)
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(default)
        .clamp(min, max)
}

fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();

    let default_workers = std::thread::available_parallelism()
        .map(|n| n.get().clamp(1, 4))
        .unwrap_or(2);
    let worker_threads = env_usize("TOKIO_WORKER_THREADS", default_workers, 1, 64);

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .worker_threads(worker_threads)
        .build()?;

    runtime.block_on(async_main())
}

async fn async_main() -> anyhow::Result<()> {
    // Initialize tracing (default to info to reduce CPU/IO overhead on low-spec hosts)
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "backend=info,tower_http=info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let database_url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "sqlite:data/sqlite.db?mode=rwc".to_string());

    if database_url.starts_with("mysql") {
        anyhow::bail!("MySQL is not supported in this build; use sqlite or postgres.");
    }

    // Ensure directory exists for sqlite
    ensure_sqlite_directory(&database_url).ok();

    let db_kind = db_kind_from_url(&database_url);
    let default_max_connections = if db_kind == DbKind::Sqlite { 4 } else { 5 };
    let max_connections = env_usize("DB_MAX_CONNECTIONS", default_max_connections, 1, 64) as u32;

    sqlx::any::install_default_drivers();
    let pool = AnyPoolOptions::new()
        .max_connections(max_connections)
        .idle_timeout(Duration::from_secs(300))
        .acquire_timeout(Duration::from_secs(10))
        .connect(&database_url)
        .await?;

    configure_database(&pool, db_kind).await?;

    // Run migrations for the active database backend.
    run_migrations(&pool, db_kind).await?;

    let app_config = AppConfig::from_env()?;

    let state = Arc::new(AppState::new_with_config(pool, db_kind, app_config));

    // Periodically evict expired rate-limit buckets to keep memory bounded
    let limiter = state.rate_limiter.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(300));
        loop {
            interval.tick().await;
            limiter.prune_expired();
        }
    });

    // Build our application with routes
    let app = create_router(state);

    // Run it
    let addr = SocketAddr::from(([0, 0, 0, 0], 8080));
    tracing::info!("listening on {}", addr);
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;

    Ok(())
}
