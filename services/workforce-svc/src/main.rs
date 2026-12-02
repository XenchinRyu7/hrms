use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post, put},
    Json, Router,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use shared_kernel::{
    auth::{check_roles, AuthUser},
    db::connect_pg_with_retry,
    events::{AuditDomainEvent, EmployeeDomainEvent, TOPIC_AUDIT_EVENTS, TOPIC_HR_EMPLOYEE_EVENTS},
    id::gen_id,
    kafka::KafkaBus,
    response::ApiResponse,
};
use sqlx::{FromRow, PgPool};
use std::sync::Arc;
use tower_http::cors::{Any, CorsLayer};

#[derive(Clone)]
struct AppState {
    db: PgPool,
    kafka: KafkaBus,
}

#[derive(Debug, Serialize, FromRow)]
struct AttendanceRow {
    id: String,
    employee_id: String,
    employee_name: Option<String>,
    date: String,
    clock_in: Option<DateTime<Utc>>,
    clock_out: Option<DateTime<Utc>>,
    status: String,
    work_location: Option<String>,
    notes: Option<String>,
    created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, FromRow)]
struct LeaveTypeRow {
    id: String,
    name: String,
    code: String,
    max_days_per_year: i32,
    requires_attachment: bool,
    is_paid: bool,
    created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, FromRow)]
struct LeaveBalanceRow {
    id: String,
    employee_id: String,
    leave_type_id: String,
    leave_type_name: Option<String>,
    year: i32,
    total_days: i32,
    used_days: i32,
    pending_days: i32,
    remaining_days: i32,
    created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, FromRow)]
struct LeaveRequestRow {
    id: String,
    employee_id: String,
    employee_name: Option<String>,
    leave_type_id: String,
    leave_type_name: Option<String>,
    start_date: String,
    end_date: String,
    total_days: i32,
    reason: String,
    status: String,
    approver_id: Option<String>,
    approver_name: Option<String>,
    approved_at: Option<DateTime<Utc>>,
    rejection_reason: Option<String>,
    created_at: DateTime<Utc>,
}

#[derive(Deserialize)]
struct ClockInInput {
    work_location: Option<String>,
    notes: Option<String>,
}

#[derive(Deserialize)]
struct AttendanceQuery {
    employee_id: Option<String>,
}

#[derive(Deserialize)]
struct CreateLeaveInput {
    leave_type_id: String,
    start_date: String,
    end_date: String,
    total_days: Option<i32>,
    reason: String,
}

#[derive(Deserialize)]
struct UpdateLeaveStatusInput {
    status: String,
    reason: Option<String>,
}

async fn init_db(db: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(
        r#"
        CREATE TABLE IF NOT EXISTS employee_refs (
            id TEXT PRIMARY KEY,
            full_name TEXT NOT NULL,
            email TEXT NOT NULL,
            role TEXT NOT NULL,
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        );
        CREATE TABLE IF NOT EXISTS attendance (
            id TEXT PRIMARY KEY,
            employee_id TEXT NOT NULL,
            employee_name TEXT,
            date TEXT NOT NULL,
            clock_in TIMESTAMPTZ,
            clock_out TIMESTAMPTZ,
            status TEXT NOT NULL DEFAULT 'present',
            work_location TEXT,
            notes TEXT,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            UNIQUE(employee_id, date)
        );
        CREATE TABLE IF NOT EXISTS leave_types (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            code TEXT NOT NULL,
            max_days_per_year INT NOT NULL,
            requires_attachment BOOLEAN NOT NULL DEFAULT FALSE,
            is_paid BOOLEAN NOT NULL DEFAULT TRUE,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        );
        CREATE TABLE IF NOT EXISTS leave_balances (
            id TEXT PRIMARY KEY,
            employee_id TEXT NOT NULL,
            leave_type_id TEXT NOT NULL,
            leave_type_name TEXT,
            year INT NOT NULL,
            total_days INT NOT NULL,
            used_days INT NOT NULL DEFAULT 0,
            pending_days INT NOT NULL DEFAULT 0,
            remaining_days INT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            UNIQUE(employee_id, leave_type_id, year)
        );
        CREATE TABLE IF NOT EXISTS leave_requests (
            id TEXT PRIMARY KEY,
            employee_id TEXT NOT NULL,
            employee_name TEXT,
            leave_type_id TEXT NOT NULL,
            leave_type_name TEXT,
            start_date TEXT NOT NULL,
            end_date TEXT NOT NULL,
            total_days INT NOT NULL,
            reason TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'pending',
            approver_id TEXT,
            approver_name TEXT,
            approved_at TIMESTAMPTZ,
            rejection_reason TEXT,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        );
        "#,
    )
    .execute(db)
    .await?;

    let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM leave_types")
        .fetch_one(db)
        .await?;
    if count.0 == 0 {
        sqlx::raw_sql(
            r#"
            INSERT INTO leave_types (id, name, code, max_days_per_year, requires_attachment, is_paid) VALUES
            ('lt_annual', 'Cuti Tahunan (Annual Leave)', 'ANNUAL', 12, FALSE, TRUE),
            ('lt_sick', 'Cuti Sakit (Sick Leave)', 'SICK', 14, TRUE, TRUE)
            ON CONFLICT (id) DO NOTHING;

            INSERT INTO employee_refs (id, full_name, email, role) VALUES
            ('emp_admin', 'Alex Thorne', 'admin@ethereal.hr', 'admin'),
            ('emp_hr', 'Elena Rostova', 'hr@ethereal.hr', 'hr_manager'),
            ('emp_lead', 'Marcus Vance', 'devlead@ethereal.hr', 'manager'),
            ('emp_sarah', 'Sarah Jenkins', 'employee@ethereal.hr', 'employee'),
            ('emp_saeful', 'Saeful Rohman', 'saeful@ethereal.hr', 'manager')
            ON CONFLICT (id) DO NOTHING;

            INSERT INTO leave_balances (id, employee_id, leave_type_id, leave_type_name, year, total_days, used_days, pending_days, remaining_days) VALUES
            ('bal_emp_admin', 'emp_admin', 'lt_annual', 'Cuti Tahunan', 2026, 12, 0, 0, 12),
            ('bal_emp_hr', 'emp_hr', 'lt_annual', 'Cuti Tahunan', 2026, 12, 0, 0, 12),
            ('bal_emp_lead', 'emp_lead', 'lt_annual', 'Cuti Tahunan', 2026, 12, 0, 0, 12),
            ('bal_emp_sarah', 'emp_sarah', 'lt_annual', 'Cuti Tahunan', 2026, 12, 0, 0, 12),
            ('bal_emp_saeful', 'emp_saeful', 'lt_annual', 'Cuti Tahunan', 2026, 12, 0, 0, 12)
            ON CONFLICT (id) DO NOTHING;
            "#,
        )
        .execute(db)
        .await?;
    }
    Ok(())
}

async fn health() -> impl IntoResponse {
    Json(json!({
        "status": "healthy",
        "service": "workforce-svc",
        "architecture": "microservices",
        "timestamp": Utc::now().to_rfc3339()
    }))
}

async fn get_today(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let today = Utc::now().format("%Y-%m-%d").to_string();
    let row: Option<AttendanceRow> =
        sqlx::query_as("SELECT * FROM attendance WHERE employee_id = $1 AND date = $2")
            .bind(&auth.id)
            .bind(&today)
            .fetch_optional(&state.db)
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;

    Ok((StatusCode::OK, Json(ApiResponse { success: true, data: row, message: None })))
}

async fn clock_in(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(input): Json<ClockInInput>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let today = Utc::now().format("%Y-%m-%d").to_string();
    let id = gen_id("att");
    let loc = input.work_location.unwrap_or_else(|| "Office".to_string());

    let row: AttendanceRow = sqlx::query_as(
        r#"
        INSERT INTO attendance (id, employee_id, employee_name, date, clock_in, status, work_location, notes)
        VALUES ($1,$2,$3,$4,NOW(),'present',$5,$6)
        ON CONFLICT (employee_id, date) DO UPDATE SET
            clock_in = COALESCE(attendance.clock_in, NOW()),
            work_location = EXCLUDED.work_location
        RETURNING *
        "#,
    )
    .bind(&id)
    .bind(&auth.id)
    .bind(&auth.name)
    .bind(&today)
    .bind(&loc)
    .bind(&input.notes)
    .fetch_one(&state.db)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;

    let audit = AuditDomainEvent {
        id: gen_id("aud"),
        service_name: "workforce-svc".to_string(),
        actor_id: Some(auth.id.clone()),
        actor_name: Some(auth.name.clone()),
        action: "CLOCK_IN".to_string(),
        entity_type: "attendance".to_string(),
        entity_id: Some(row.id.clone()),
        details: Some(format!("Clock-in at {}", loc)),
        created_at: Utc::now(),
    };
    let kafka = state.kafka.clone();
    tokio::spawn(async move {
        kafka.publish(TOPIC_AUDIT_EVENTS, &audit.id, &audit).await;
    });

    Ok((StatusCode::OK, Json(ApiResponse { success: true, data: Some(row), message: Some("Clock-in recorded".to_string()) })))
}

async fn clock_out(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let today = Utc::now().format("%Y-%m-%d").to_string();
    let row: AttendanceRow = sqlx::query_as(
        "UPDATE attendance SET clock_out = NOW() WHERE employee_id = $1 AND date = $2 RETURNING *",
    )
    .bind(&auth.id)
    .bind(&today)
    .fetch_one(&state.db)
    .await
    .map_err(|e| (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))))?;

    Ok((StatusCode::OK, Json(ApiResponse { success: true, data: Some(row), message: Some("Clock-out recorded".to_string()) })))
}

async fn list_attendance(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Query(q): Query<AttendanceQuery>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let mut rows: Vec<AttendanceRow> = sqlx::query_as("SELECT * FROM attendance ORDER BY date DESC, created_at DESC")
        .fetch_all(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;

    if auth.role == "employee" {
        rows.retain(|a| a.employee_id == auth.id);
    } else if let Some(eid) = q.employee_id.filter(|s| !s.is_empty()) {
        rows.retain(|a| a.employee_id == eid);
    }
    Ok((StatusCode::OK, Json(ApiResponse { success: true, data: Some(rows), message: None })))
}

async fn list_leave_types(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let rows: Vec<LeaveTypeRow> = sqlx::query_as("SELECT * FROM leave_types")
        .fetch_all(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;
    Ok((StatusCode::OK, Json(ApiResponse { success: true, data: Some(rows), message: None })))
}

async fn get_leave_balances(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let rows: Vec<LeaveBalanceRow> = sqlx::query_as("SELECT * FROM leave_balances WHERE employee_id = $1")
        .bind(&auth.id)
        .fetch_all(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;
    Ok((StatusCode::OK, Json(ApiResponse { success: true, data: Some(rows), message: None })))
}

async fn list_leave_requests(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let mut rows: Vec<LeaveRequestRow> = sqlx::query_as("SELECT * FROM leave_requests ORDER BY created_at DESC")
        .fetch_all(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;
    if auth.role == "employee" {
        rows.retain(|r| r.employee_id == auth.id);
    }
    Ok((StatusCode::OK, Json(ApiResponse { success: true, data: Some(rows), message: None })))
}

async fn create_leave_request(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(input): Json<CreateLeaveInput>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let id = gen_id("lv");
    let row: LeaveRequestRow = sqlx::query_as(
        r#"
        INSERT INTO leave_requests (id, employee_id, employee_name, leave_type_id, start_date, end_date, total_days, reason, status)
        VALUES ($1,$2,$3,$4,$5,$6,$7,$8,'pending')
        RETURNING *
        "#,
    )
    .bind(&id)
    .bind(&auth.id)
    .bind(&auth.name)
    .bind(&input.leave_type_id)
    .bind(&input.start_date)
    .bind(&input.end_date)
    .bind(input.total_days.unwrap_or(1))
    .bind(&input.reason)
    .fetch_one(&state.db)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;

    Ok((StatusCode::CREATED, Json(ApiResponse { success: true, data: Some(row), message: None })))
}

async fn update_leave_status(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(input): Json<UpdateLeaveStatusInput>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    if let Err(resp) = check_roles(&auth, &["admin", "hr_manager", "manager"]) {
        return Ok(resp);
    }

    let row: LeaveRequestRow = sqlx::query_as(
        r#"
        UPDATE leave_requests
        SET status = $1,
            approver_id = $2,
            approver_name = $3,
            approved_at = NOW(),
            rejection_reason = $4
        WHERE id = $5
        RETURNING *
        "#,
    )
    .bind(&input.status)
    .bind(&auth.id)
    .bind(&auth.name)
    .bind(&input.reason)
    .bind(&id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| (StatusCode::NOT_FOUND, Json(json!({ "error": e.to_string() }))))?;

    let audit = AuditDomainEvent {
        id: gen_id("aud"),
        service_name: "workforce-svc".to_string(),
        actor_id: Some(auth.id.clone()),
        actor_name: Some(auth.name.clone()),
        action: format!("LEAVE_{}", input.status.to_uppercase()),
        entity_type: "leave_request".to_string(),
        entity_id: Some(row.id.clone()),
        details: Some(format!("Leave request {} updated to {}", row.id, input.status)),
        created_at: Utc::now(),
    };
    let kafka = state.kafka.clone();
    tokio::spawn(async move {
        kafka.publish(TOPIC_AUDIT_EVENTS, &audit.id, &audit).await;
    });

    Ok((StatusCode::OK, Json(ApiResponse { success: true, data: Some(row), message: None })).into_response())
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "info".to_string()))
        .init();

    let db_url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://postgres:ethereal-lab-password@postgres-workforce:5432/ethereal_workforce?sslmode=disable".to_string());
    let db = connect_pg_with_retry(&db_url).await.expect("Failed to connect to postgres-workforce");
    init_db(&db).await.expect("Failed to initialize workforce schema");

    let kafka = KafkaBus::from_env();
    let db_consumer = db.clone();
    kafka.spawn_consumer(TOPIC_HR_EMPLOYEE_EVENTS, move |bytes| {
        let pool = db_consumer.clone();
        async move {
            if let Ok(event) = serde_json::from_slice::<EmployeeDomainEvent>(&bytes) {
                match event {
                    EmployeeDomainEvent::Created(emp) | EmployeeDomainEvent::Updated(emp) => {
                        let _ = sqlx::query(
                            r#"
                            INSERT INTO employee_refs (id, full_name, email, role)
                            VALUES ($1,$2,$3,$4)
                            ON CONFLICT (id) DO UPDATE SET full_name = EXCLUDED.full_name, email = EXCLUDED.email, role = EXCLUDED.role, updated_at = NOW()
                            "#,
                        )
                        .bind(&emp.id)
                        .bind(&emp.full_name)
                        .bind(&emp.email)
                        .bind(&emp.role)
                        .execute(&pool)
                        .await;

                        let _ = sqlx::query(
                            r#"
                            INSERT INTO leave_balances (id, employee_id, leave_type_id, leave_type_name, year, total_days, used_days, pending_days, remaining_days)
                            VALUES ($1,$2,'lt_annual','Cuti Tahunan',2026,12,0,0,12)
                            ON CONFLICT (employee_id, leave_type_id, year) DO NOTHING
                            "#,
                        )
                        .bind(format!("bal_{}", emp.id))
                        .bind(&emp.id)
                        .execute(&pool)
                        .await;
                        tracing::info!("workforce-svc synced employee {} + leave balance", emp.id);
                    }
                    EmployeeDomainEvent::Deleted { id } => {
                        let _ = sqlx::query("DELETE FROM employee_refs WHERE id = $1").bind(&id).execute(&pool).await;
                    }
                }
            }
        }
    });

    let state = Arc::new(AppState { db, kafka });
    let cors = CorsLayer::new().allow_origin(Any).allow_methods(Any).allow_headers(Any);

    let app = Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/attendance/today", get(get_today))
        .route("/api/v1/attendance/clock-in", post(clock_in))
        .route("/api/v1/attendance/clock-out", post(clock_out))
        .route("/api/v1/attendance", get(list_attendance))
        .route("/api/v1/attendance/history", get(list_attendance))
        .route("/api/v1/leave/types", get(list_leave_types))
        .route("/api/v1/leave/balances", get(get_leave_balances))
        .route("/api/v1/leave/requests", get(list_leave_requests).post(create_leave_request))
        .route("/api/v1/leave/requests/{id}/status", put(update_leave_status).patch(update_leave_status))
        .with_state(state)
        .layer(cors);

    let port = std::env::var("PORT").unwrap_or_else(|_| "8083".to_string());
    let addr = format!("0.0.0.0:{}", port);
    tracing::info!("workforce-svc listening on {}", addr);
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
