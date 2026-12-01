use sqlx::{postgres::PgPoolOptions, PgPool};
use std::time::Duration;

pub async fn connect_pg_with_retry(database_url: &str) -> Result<PgPool, sqlx::Error> {
    let mut last_err = None;
    for attempt in 1..=15 {
        match PgPoolOptions::new()
            .max_connections(10)
            .acquire_timeout(Duration::from_secs(5))
            .connect(database_url)
            .await
        {
            Ok(pool) => {
                tracing::info!("Connected to PostgreSQL on attempt {}", attempt);
                return Ok(pool);
            }
            Err(err) => {
                tracing::warn!(
                    "PostgreSQL connection attempt {} failed: {}. Retrying in 2s...",
                    attempt,
                    err
                );
                last_err = Some(err);
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        }
    }
    Err(last_err.unwrap())
}
