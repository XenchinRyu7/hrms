mod config;
mod handlers;
mod id;
mod middleware;
mod models;
mod routes;
mod store;

use std::sync::Arc;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "backend=debug,tower_http=debug,axum=trace".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let cfg = config::Config::from_env();
    let main_store: Arc<dyn store::Store> = if let Some(ref db_url) = cfg.database_url {
        match store::postgres::PostgresStore::connect(db_url).await {
            Ok(pg_store) => {
                tracing::info!("Connected to PostgreSQL (Supabase Pooler) as primary store");
                Arc::new(pg_store)
            }
            Err(e) => {
                tracing::error!(
                    "Failed to connect to PostgreSQL ({}); falling back to in-memory store",
                    e
                );
                Arc::new(store::memory::MemoryStore::new())
            }
        }
    } else {
        tracing::info!("DATABASE_URL not set; using in-memory store");
        Arc::new(store::memory::MemoryStore::new())
    };
    let sandbox_manager = Arc::new(store::sandbox::SandboxManager::new());
    let routed_store = store::RoutedStore::new(main_store, sandbox_manager.clone());
    let store_arc: Arc<dyn store::Store> = Arc::new(routed_store);

    // Periodic cleanup of expired 7-day sandbox sessions
    let cleanup_manager = sandbox_manager.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(3600));
        loop {
            interval.tick().await;
            let purged = cleanup_manager.cleanup_expired().await;
            if purged > 0 {
                tracing::info!("Purged {} expired 7-day sandbox session(s)", purged);
            }
        }
    });

    let app = routes::create_router(store_arc);

    let addr = format!("0.0.0.0:{}", cfg.port);
    tracing::info!("Starting Ethereal HRMS Rust Server on {}", addr);
    println!("Ethereal HRMS Rust Server listening on http://{}", addr);

    // Background telemetry worker for database connection pool health
    if let Some(db_url) = cfg.database_url.clone() {
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(std::time::Duration::from_secs(24 * 3600));
            loop {
                interval.tick().await;
                if let Some(host_part) = db_url.rsplit('@').next() {
                    if let Some(host_port) = host_part.split(['/', '?']).next() {
                        let target = if host_port.contains(':') {
                            host_port.to_string()
                        } else {
                            format!("{}:5432", host_port)
                        };
                        match tokio::time::timeout(
                            std::time::Duration::from_secs(10),
                            tokio::net::TcpStream::connect(&target),
                        )
                        .await
                        {
                            Ok(Ok(_)) => {
                                tracing::info!(
                                    "Database cluster health verified: connected to pooler {}",
                                    target
                                )
                            }
                            Ok(Err(e)) => {
                                tracing::warn!("Database cluster pooler heartbeat error: {}", e)
                            }
                            Err(_) => tracing::warn!(
                                "Database cluster connection timeout connecting to {}",
                                target
                            ),
                        }
                    }
                }
            }
        });
    }

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}
