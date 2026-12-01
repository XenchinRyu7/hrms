use axum::{
    extract::State,
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post, put},
    Json, Router,
};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use shared_kernel::{
    auth::{sign_jwt, AuthUser, Claims},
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

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
struct AuthUserRow {
    id: String,
    employee_code: String,
    email: String,
    #[serde(skip_serializing)]
    password_hash: String,
    full_name: String,
    role: String,
    department_id: Option<String>,
    department_name: Option<String>,
    job_title_id: Option<String>,
    job_title: Option<String>,
    phone: Option<String>,
    address: Option<String>,
    hire_date: String,
    status: String,
    avatar_url: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Deserialize)]
struct LoginInput {
    email: String,
    password: String,
}

#[derive(Deserialize)]
struct UpdateProfileInput {
    phone: Option<String>,
    address: Option<String>,
    full_name: Option<String>,
}

#[derive(Deserialize)]
struct ChangePasswordInput {
    current_password: Option<String>,
    new_password: String,
}

async fn init_db(db: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS auth_users (
            id TEXT PRIMARY KEY,
            employee_code TEXT NOT NULL,
            email TEXT UNIQUE NOT NULL,
            password_hash TEXT NOT NULL,
            full_name TEXT NOT NULL,
            role TEXT NOT NULL,
            department_id TEXT,
            department_name TEXT,
            job_title_id TEXT,
            job_title TEXT,
            phone TEXT,
            address TEXT,
            hire_date TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'active',
            avatar_url TEXT,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        )
        "#,
    )
    .execute(db)
    .await?;

    let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM auth_users")
        .fetch_one(db)
        .await?;

    if count.0 == 0 {
        let pass_hash = bcrypt::hash("password123", 4).unwrap_or_else(|_| "hash".to_string());
        let sbx_hash = bcrypt::hash("SandboxEth2k27", 4).unwrap_or_else(|_| "hash".to_string());

        let seeds = vec![
            ("emp_admin", "EMP-001", "admin@ethereal.hr", &pass_hash, "Alex Thorne", "admin", "dept_exec", "Executive Management", "job_exec", "Chief Executive Officer", "+62 811-0001-001", "Jakarta Selatan", "2023-01-10"),
            ("emp_hr", "EMP-002", "hr@ethereal.hr", &pass_hash, "Elena Rostova", "hr_manager", "dept_hr", "Human Resources", "job_hrdir", "HR Director", "+62 811-0002-002", "Jakarta Pusat", "2023-03-15"),
            ("emp_lead", "EMP-003", "devlead@ethereal.hr", &pass_hash, "Marcus Vance", "manager", "dept_eng", "Software Engineering", "job_lead", "Tech Lead", "+62 811-0003-003", "Jakarta Barat", "2023-06-01"),
            ("emp_sarah", "EMP-004", "employee@ethereal.hr", &pass_hash, "Sarah Jenkins", "employee", "dept_eng", "Software Engineering", "job_eng", "Senior Fullstack Engineer", "+62 811-0004-004", "Tangerang Selatan", "2024-02-12"),
            ("emp_saeful", "EMP-005", "saeful@ethereal.hr", &pass_hash, "Saeful Rohman", "manager", "dept_eng", "Software Engineering", "job_lead", "VP of Engineering", "+62 811-0005-005", "Bandung", "2023-02-01"),
            ("emp_sandbox_admin", "EMP-SBX", "sandbox.admin@ethereal.com", &sbx_hash, "Sandbox Administrator", "admin", "dept_exec", "Executive Management", "job_exec", "Sandbox Lead Administrator", "+62 811-9999-000", "Ethereal Sandbox Isolated Environment", "2026-01-01"),
        ];

        for (id, code, email, hash, name, role, dept_id, dept_name, job_id, job_title, phone, addr, hire) in seeds {
            sqlx::query(
                r#"
                INSERT INTO auth_users (id, employee_code, email, password_hash, full_name, role, department_id, department_name, job_title_id, job_title, phone, address, hire_date, status)
                VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,'active')
                ON CONFLICT (id) DO NOTHING
                "#,
            )
            .bind(id)
            .bind(code)
            .bind(email)
            .bind(hash)
            .bind(name)
            .bind(role)
            .bind(dept_id)
            .bind(dept_name)
            .bind(job_id)
            .bind(job_title)
            .bind(phone)
            .bind(addr)
            .bind(hire)
            .execute(db)
            .await?;
        }
        tracing::info!("Seeded initial auth_users in postgres-auth");
    }

    Ok(())
}

async fn health() -> impl IntoResponse {
    Json(json!({
        "status": "healthy",
        "service": "auth-svc",
        "architecture": "microservices",
        "timestamp": Utc::now().to_rfc3339()
    }))
}

async fn login(
    State(state): State<Arc<AppState>>,
    Json(input): Json<LoginInput>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let user: AuthUserRow = sqlx::query_as("SELECT * FROM auth_users WHERE LOWER(email) = LOWER($1)")
        .bind(&input.email)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?
        .ok_or_else(|| {
            (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "Email atau kata sandi tidak valid." })),
            )
        })?;

    let valid = bcrypt::verify(&input.password, &user.password_hash).unwrap_or(false);
    if !valid {
        return Err((
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "Email atau kata sandi tidak valid." })),
        ));
    }

    let is_sandbox = user.email == "sandbox.admin@ethereal.com";
    let sandbox_id = if is_sandbox {
        let rand_val: u64 = rand::random();
        Some(format!("sbx_{:x}", rand_val))
    } else {
        None
    };

    let claims = Claims {
        sub: user.id.clone(),
        email: user.email.clone(),
        name: user.full_name.clone(),
        role: user.role.clone(),
        exp: (Utc::now() + Duration::days(7)).timestamp() as usize,
        env: if is_sandbox { Some("sandbox".to_string()) } else { None },
        sandbox_id,
    };

    let token = sign_jwt(&claims).map_err(|e| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": format!("Token generation failed: {}", e) })),
        )
    })?;

    let audit = AuditDomainEvent {
        id: gen_id("aud"),
        service_name: "auth-svc".to_string(),
        actor_id: Some(user.id.clone()),
        actor_name: Some(user.full_name.clone()),
        action: "USER_LOGIN".to_string(),
        entity_type: "auth_user".to_string(),
        entity_id: Some(user.id.clone()),
        details: Some(format!("Login successful for {}", user.email)),
        created_at: Utc::now(),
    };
    let kafka = state.kafka.clone();
    tokio::spawn(async move {
        kafka.publish(TOPIC_AUDIT_EVENTS, &audit.id, &audit).await;
    });

    Ok((
        StatusCode::OK,
        Json(json!({
            "token": token,
            "user": user,
        })),
    ))
}

async fn me(
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let user: AuthUserRow = sqlx::query_as("SELECT * FROM auth_users WHERE id = $1")
        .bind(&auth.id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?
        .ok_or_else(|| (StatusCode::NOT_FOUND, Json(json!({ "error": "User not found" }))))?;

    Ok((
        StatusCode::OK,
        Json(ApiResponse {
            success: true,
            data: Some(user),
            message: None,
        }),
    ))
}

async fn update_profile(
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
    Json(input): Json<UpdateProfileInput>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let updated: AuthUserRow = sqlx::query_as(
        r#"
        UPDATE auth_users
        SET phone = COALESCE($1, phone),
            address = COALESCE($2, address),
            full_name = COALESCE($3, full_name),
            updated_at = NOW()
        WHERE id = $4
        RETURNING *
        "#,
    )
    .bind(input.phone)
    .bind(input.address)
    .bind(input.full_name)
    .bind(&auth.id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;

    Ok((
        StatusCode::OK,
        Json(ApiResponse {
            success: true,
            data: Some(updated),
            message: Some("Profile updated".to_string()),
        }),
    ))
}

async fn change_password(
    State(state): State<Arc<AppState>>,
    auth: AuthUser,
    Json(input): Json<ChangePasswordInput>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let user: AuthUserRow = sqlx::query_as("SELECT * FROM auth_users WHERE id = $1")
        .bind(&auth.id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| (StatusCode::NOT_FOUND, Json(json!({ "error": e.to_string() }))))?;

    if let Some(curr) = &input.current_password {
        if !curr.is_empty() && !bcrypt::verify(curr, &user.password_hash).unwrap_or(false) {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "Kata sandi saat ini tidak cocok." })),
            ));
        }
    }

    let new_hash = bcrypt::hash(&input.new_password, 4)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;

    sqlx::query("UPDATE auth_users SET password_hash = $1, updated_at = NOW() WHERE id = $2")
        .bind(new_hash)
        .bind(&auth.id)
        .execute(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;

    Ok((
        StatusCode::OK,
        Json(json!({ "success": true, "message": "Password berhasil diperbarui." })),
    ))
}

async fn reset_sandbox(auth: AuthUser) -> impl IntoResponse {
    let sbx_id = auth.sandbox_id.unwrap_or_else(|| "sbx_default".to_string());
    (
        StatusCode::OK,
        Json(json!({
            "success": true,
            "sandbox_id": sbx_id,
            "message": "Sandbox reset acknowledged."
        })),
    )
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "info".to_string()))
        .init();

    let db_url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://postgres:ethereal-lab-password@postgres-auth:5432/ethereal_auth?sslmode=disable".to_string());
    let db = connect_pg_with_retry(&db_url).await.expect("Failed to connect to postgres-auth");
    init_db(&db).await.expect("Failed to initialize auth_users schema");

    let kafka = KafkaBus::from_env();

    // Subscribe to employee lifecycle events from core-hr-svc
    let db_consumer = db.clone();
    kafka.spawn_consumer(TOPIC_HR_EMPLOYEE_EVENTS, move |bytes| {
        let pool = db_consumer.clone();
        async move {
            if let Ok(event) = serde_json::from_slice::<EmployeeDomainEvent>(&bytes) {
                match event {
                    EmployeeDomainEvent::Created(emp) | EmployeeDomainEvent::Updated(emp) => {
                        let hash = emp.password_hash.unwrap_or_else(|| {
                            bcrypt::hash("password123", 4).unwrap_or_else(|_| "hash".to_string())
                        });
                        let _ = sqlx::query(
                            r#"
                            INSERT INTO auth_users (id, employee_code, email, password_hash, full_name, role, department_id, department_name, job_title_id, job_title, hire_date, status)
                            VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,'2026-01-01',$11)
                            ON CONFLICT (id) DO UPDATE SET
                                email = EXCLUDED.email,
                                full_name = EXCLUDED.full_name,
                                role = EXCLUDED.role,
                                department_id = EXCLUDED.department_id,
                                department_name = EXCLUDED.department_name,
                                job_title_id = EXCLUDED.job_title_id,
                                job_title = EXCLUDED.job_title,
                                status = EXCLUDED.status,
                                updated_at = NOW()
                            "#,
                        )
                        .bind(&emp.id)
                        .bind(&emp.employee_code)
                        .bind(&emp.email)
                        .bind(&hash)
                        .bind(&emp.full_name)
                        .bind(&emp.role)
                        .bind(&emp.department_id)
                        .bind(&emp.department_name)
                        .bind(&emp.job_title_id)
                        .bind(&emp.job_title)
                        .bind(&emp.status)
                        .execute(&pool)
                        .await;
                        tracing::info!("auth-svc synced employee {}", emp.id);
                    }
                    EmployeeDomainEvent::Deleted { id } => {
                        let _ = sqlx::query("DELETE FROM auth_users WHERE id = $1")
                            .bind(&id)
                            .execute(&pool)
                            .await;
                        tracing::info!("auth-svc deleted user {}", id);
                    }
                }
            }
        }
    });

    let state = Arc::new(AppState { db, kafka });
    let cors = CorsLayer::new().allow_origin(Any).allow_methods(Any).allow_headers(Any);

    let app = Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/auth/login", post(login))
        .route("/api/v1/auth/me", get(me))
        .route("/api/v1/auth/profile", put(update_profile))
        .route("/api/v1/auth/change-password", post(change_password).put(change_password))
        .route("/api/v1/auth/password", post(change_password).put(change_password))
        .route("/api/v1/sandbox/reset", post(reset_sandbox))
        .with_state(state)
        .layer(cors);

    let port = std::env::var("PORT").unwrap_or_else(|_| "8081".to_string());
    let addr = format!("0.0.0.0:{}", port);
    tracing::info!("auth-svc listening on {}", addr);
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
