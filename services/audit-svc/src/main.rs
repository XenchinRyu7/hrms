use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::get,
    Json, Router,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use shared_kernel::{
    auth::{check_roles, AuthUser},
    db::connect_pg_with_retry,
    events::{AuditDomainEvent, TOPIC_AUDIT_EVENTS},
    kafka::KafkaBus,
    response::ApiResponse,
};
use sqlx::{FromRow, PgPool};
use std::sync::Arc;
use tower_http::cors::{Any, CorsLayer};

#[derive(Clone)]
struct AppState {
    db: PgPool,
}

#[derive(Debug, Serialize, FromRow)]
struct AuditLogRow {
    id: String,
    service_name: String,
    actor_id: Option<String>,
    actor_name: Option<String>,
    action: String,
    entity_type: String,
    entity_id: Option<String>,
    details: Option<String>,
    created_at: DateTime<Utc>,
}

#[derive(Deserialize)]
struct AuditQuery {
    limit: Option<i64>,
}

async fn init_db(db: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS audit_logs (
            id TEXT PRIMARY KEY,
            service_name TEXT NOT NULL,
            actor_id TEXT,
            actor_name TEXT,
            action TEXT NOT NULL,
            entity_type TEXT NOT NULL,
            entity_id TEXT,
            details TEXT,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        )
        "#,
    )
    .execute(db)
    .await?;
    Ok(())
}

async fn health() -> impl IntoResponse {
    Json(json!({
        "status": "healthy",
        "service": "audit-svc",
        "architecture": "microservices",
        "timestamp": Utc::now().to_rfc3339()
    }))
}

async fn list_audit_logs(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Query(query): Query<AuditQuery>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    if let Err(resp) = check_roles(&auth, &["admin", "hr_manager"]) {
        return Ok(resp);
    }

    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let logs: Vec<AuditLogRow> = sqlx::query_as(
        "SELECT * FROM audit_logs ORDER BY created_at DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(&state.db)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;

    Ok((
        StatusCode::OK,
        Json(ApiResponse {
            success: true,
            data: Some(logs),
            message: None,
        }),
    )
        .into_response())
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "info".to_string()))
        .init();

    let db_url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://postgres:ethereal-lab-password@postgres-audit:5432/ethereal_audit?sslmode=disable".to_string());
    let db = connect_pg_with_retry(&db_url).await.expect("Failed to connect to postgres-audit");
    init_db(&db).await.expect("Failed to initialize audit_logs schema");

    let kafka = KafkaBus::from_env();
    let db_consumer = db.clone();
    kafka.spawn_consumer(TOPIC_AUDIT_EVENTS, move |bytes| {
        let pool = db_consumer.clone();
        async move {
            if let Ok(ev) = serde_json::from_slice::<AuditDomainEvent>(&bytes) {
                let _ = sqlx::query(
                    r#"
                    INSERT INTO audit_logs (id, service_name, actor_id, actor_name, action, entity_type, entity_id, details, created_at)
                    VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)
                    ON CONFLICT (id) DO NOTHING
                    "#,
                )
                .bind(&ev.id)
                .bind(&ev.service_name)
                .bind(&ev.actor_id)
                .bind(&ev.actor_name)
                .bind(&ev.action)
                .bind(&ev.entity_type)
                .bind(&ev.entity_id)
                .bind(&ev.details)
                .bind(ev.created_at)
                .execute(&pool)
                .await;
                tracing::info!("audit-svc recorded event {} from {}", ev.action, ev.service_name);
            }
        }
    });

    let state = Arc::new(AppState { db });
    let cors = CorsLayer::new().allow_origin(Any).allow_methods(Any).allow_headers(Any);

    let app = Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/audit/logs", get(list_audit_logs))
        .with_state(state)
        .layer(cors);

    let port = std::env::var("PORT").unwrap_or_else(|_| "8085".to_string());
    let addr = format!("0.0.0.0:{}", port);
    tracing::info!("audit-svc listening on {}", addr);
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
