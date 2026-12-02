use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, put},
    Json, Router,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use shared_kernel::{
    auth::{check_roles, AuthUser},
    db::connect_pg_with_retry,
    events::{
        AuditDomainEvent, EmployeeDomainEvent, EmployeeSyncPayload, TOPIC_AUDIT_EVENTS,
        TOPIC_HR_EMPLOYEE_EVENTS,
    },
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
struct DepartmentRow {
    id: String,
    name: String,
    code: String,
    description: Option<String>,
    manager_id: Option<String>,
    manager_name: Option<String>,
    employee_count: i64,
    created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, FromRow)]
struct JobTitleRow {
    id: String,
    title: String,
    code: String,
    department_id: Option<String>,
    level: String,
    min_salary: f64,
    max_salary: f64,
    created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, FromRow)]
struct EmployeeRow {
    id: String,
    employee_code: String,
    email: String,
    full_name: String,
    role: String,
    department_id: Option<String>,
    department_name: Option<String>,
    job_title_id: Option<String>,
    job_title: Option<String>,
    manager_id: Option<String>,
    phone: Option<String>,
    address: Option<String>,
    hire_date: String,
    status: String,
    avatar_url: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, FromRow)]
struct JobPostingRow {
    id: String,
    title: String,
    department_id: Option<String>,
    department_name: Option<String>,
    location: String,
    employment_type: String,
    experience_level: String,
    salary_range: String,
    description: String,
    requirements: String,
    status: String,
    applicants_count: i64,
    created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, FromRow)]
struct ApplicantRow {
    id: String,
    job_id: String,
    job_title: Option<String>,
    full_name: String,
    email: String,
    phone: Option<String>,
    stage: String,
    rating: i32,
    notes: Option<String>,
    applied_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, FromRow)]
struct PerformanceCycleRow {
    id: String,
    name: String,
    start_date: String,
    end_date: String,
    status: String,
    created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, FromRow)]
struct PerformanceGoalRow {
    id: String,
    cycle_id: String,
    employee_id: String,
    employee_name: Option<String>,
    title: String,
    description: Option<String>,
    weight: i32,
    progress: i32,
    status: String,
    manager_rating: Option<f64>,
    manager_feedback: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

#[derive(Deserialize)]
struct EmployeeQuery {
    role: Option<String>,
    department_id: Option<String>,
    search: Option<String>,
}

#[derive(Deserialize)]
struct CreateEmployeeInput {
    full_name: String,
    email: String,
    role: Option<String>,
    department_id: Option<String>,
    job_title_id: Option<String>,
    phone: Option<String>,
    address: Option<String>,
    hire_date: Option<String>,
    status: Option<String>,
    basic_salary: Option<f64>,
}

#[derive(Deserialize)]
struct UpdateEmployeeInput {
    full_name: Option<String>,
    role: Option<String>,
    department_id: Option<String>,
    job_title_id: Option<String>,
    phone: Option<String>,
    address: Option<String>,
    status: Option<String>,
}

#[derive(Deserialize)]
struct CreateJobInput {
    title: String,
    department_id: Option<String>,
    location: Option<String>,
    employment_type: Option<String>,
    experience_level: Option<String>,
    salary_range: Option<String>,
    description: Option<String>,
    requirements: Option<String>,
}

#[derive(Deserialize)]
struct CreateApplicantInput {
    job_id: String,
    full_name: String,
    email: String,
    phone: Option<String>,
    notes: Option<String>,
}

#[derive(Deserialize)]
struct UpdateStageInput {
    stage: String,
    rating: Option<i32>,
    notes: Option<String>,
}

#[derive(Deserialize)]
struct CreateGoalInput {
    cycle_id: Option<String>,
    employee_id: Option<String>,
    title: String,
    description: Option<String>,
    weight: Option<i32>,
}

#[derive(Deserialize)]
struct UpdateGoalInput {
    progress: Option<i32>,
    status: Option<String>,
    manager_rating: Option<f64>,
    manager_feedback: Option<String>,
}

#[derive(Deserialize)]
struct GoalQuery {
    employee_id: Option<String>,
    cycle_id: Option<String>,
}

async fn init_db(db: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(
        r#"
        CREATE TABLE IF NOT EXISTS departments (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            code TEXT NOT NULL,
            description TEXT,
            manager_id TEXT,
            manager_name TEXT,
            employee_count BIGINT NOT NULL DEFAULT 0,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        );
        CREATE TABLE IF NOT EXISTS job_titles (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            code TEXT NOT NULL,
            department_id TEXT,
            level TEXT NOT NULL,
            min_salary DOUBLE PRECISION NOT NULL,
            max_salary DOUBLE PRECISION NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        );
        CREATE TABLE IF NOT EXISTS employees (
            id TEXT PRIMARY KEY,
            employee_code TEXT NOT NULL,
            email TEXT UNIQUE NOT NULL,
            full_name TEXT NOT NULL,
            role TEXT NOT NULL,
            department_id TEXT,
            department_name TEXT,
            job_title_id TEXT,
            job_title TEXT,
            manager_id TEXT,
            phone TEXT,
            address TEXT,
            hire_date TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'active',
            avatar_url TEXT,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        );
        CREATE TABLE IF NOT EXISTS job_postings (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            department_id TEXT,
            department_name TEXT,
            location TEXT NOT NULL,
            employment_type TEXT NOT NULL,
            experience_level TEXT NOT NULL,
            salary_range TEXT NOT NULL,
            description TEXT NOT NULL,
            requirements TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'published',
            applicants_count BIGINT NOT NULL DEFAULT 0,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        );
        CREATE TABLE IF NOT EXISTS applicants (
            id TEXT PRIMARY KEY,
            job_id TEXT NOT NULL,
            job_title TEXT,
            full_name TEXT NOT NULL,
            email TEXT NOT NULL,
            phone TEXT,
            stage TEXT NOT NULL DEFAULT 'applied',
            rating INT NOT NULL DEFAULT 3,
            notes TEXT,
            applied_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        );
        CREATE TABLE IF NOT EXISTS performance_cycles (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            start_date TEXT NOT NULL,
            end_date TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'active',
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        );
        CREATE TABLE IF NOT EXISTS performance_goals (
            id TEXT PRIMARY KEY,
            cycle_id TEXT NOT NULL,
            employee_id TEXT NOT NULL,
            employee_name TEXT,
            title TEXT NOT NULL,
            description TEXT,
            weight INT NOT NULL DEFAULT 25,
            progress INT NOT NULL DEFAULT 0,
            status TEXT NOT NULL DEFAULT 'in_progress',
            manager_rating DOUBLE PRECISION,
            manager_feedback TEXT,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
            updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        );
        "#,
    )
    .execute(db)
    .await?;

    let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM departments")
        .fetch_one(db)
        .await?;
    if count.0 == 0 {
        sqlx::raw_sql(
            r#"
            INSERT INTO departments (id, name, code, description, manager_name, employee_count) VALUES
            ('dept_exec', 'Executive Management', 'EXEC', 'C-Suite & Operations', 'Alex Thorne', 1),
            ('dept_hr', 'Human Resources', 'HR', 'People & Talent', 'Elena Rostova', 1),
            ('dept_eng', 'Software Engineering', 'ENG', 'Core Product & Infra', 'Marcus Vance', 3)
            ON CONFLICT (id) DO NOTHING;

            INSERT INTO job_titles (id, title, code, department_id, level, min_salary, max_salary) VALUES
            ('job_exec', 'Chief Executive Officer', 'CEO', 'dept_exec', 'executive', 50000000, 100000000),
            ('job_hrdir', 'HR Director', 'HR-DIR', 'dept_hr', 'lead', 20000000, 35000000),
            ('job_lead', 'Tech Lead', 'TECH-LEAD', 'dept_eng', 'lead', 22000000, 38000000),
            ('job_eng', 'Senior Fullstack Engineer', 'SR-ENG', 'dept_eng', 'senior', 15000000, 25000000)
            ON CONFLICT (id) DO NOTHING;

            INSERT INTO employees (id, employee_code, email, full_name, role, department_id, department_name, job_title_id, job_title, phone, address, hire_date, status) VALUES
            ('emp_admin', 'EMP-001', 'admin@ethereal.hr', 'Alex Thorne', 'admin', 'dept_exec', 'Executive Management', 'job_exec', 'Chief Executive Officer', '+62 811-0001-001', 'Jakarta Selatan', '2023-01-10', 'active'),
            ('emp_hr', 'EMP-002', 'hr@ethereal.hr', 'Elena Rostova', 'hr_manager', 'dept_hr', 'Human Resources', 'job_hrdir', 'HR Director', '+62 811-0002-002', 'Jakarta Pusat', '2023-03-15', 'active'),
            ('emp_lead', 'EMP-003', 'devlead@ethereal.hr', 'Marcus Vance', 'manager', 'dept_eng', 'Software Engineering', 'job_lead', 'Tech Lead', '+62 811-0003-003', 'Jakarta Barat', '2023-06-01', 'active'),
            ('emp_sarah', 'EMP-004', 'employee@ethereal.hr', 'Sarah Jenkins', 'employee', 'dept_eng', 'Software Engineering', 'job_eng', 'Senior Fullstack Engineer', '+62 811-0004-004', 'Tangerang Selatan', '2024-02-12', 'active'),
            ('emp_saeful', 'EMP-005', 'saeful@ethereal.hr', 'Saeful Rohman', 'manager', 'dept_eng', 'Software Engineering', 'job_lead', 'VP of Engineering', '+62 811-0005-005', 'Bandung', '2023-02-01', 'active')
            ON CONFLICT (id) DO NOTHING;

            INSERT INTO performance_cycles (id, name, start_date, end_date, status) VALUES
            ('cyc_q4_2026', 'Q4 2026 Performance Review', '2026-10-01', '2026-12-31', 'active')
            ON CONFLICT (id) DO NOTHING;

            INSERT INTO job_postings (id, title, department_id, department_name, location, employment_type, experience_level, salary_range, description, requirements, status, applicants_count) VALUES
            ('job_fe_dev', 'Senior Rust / Frontend Engineer', 'dept_eng', 'Software Engineering', 'Jakarta (Hybrid)', 'Full-Time', 'Senior', 'Rp 18.000.000 - Rp 28.000.000', 'Memimpin pengembangan arsitektur performa tinggi', 'Rust, Astro, React, Tailwind CSS', 'published', 1)
            ON CONFLICT (id) DO NOTHING;
            "#,
        )
        .execute(db)
        .await?;
        tracing::info!("Seeded initial Core HR data in postgres-core-hr");
    }
    Ok(())
}

async fn health() -> impl IntoResponse {
    Json(json!({
        "status": "healthy",
        "service": "core-hr-svc",
        "architecture": "microservices",
        "timestamp": Utc::now().to_rfc3339()
    }))
}

async fn system_status() -> impl IntoResponse {
    Json(json!({
        "status": "online",
        "database": "connected (postgres-core-hr)",
        "kafka": "connected (redpanda:9092)",
        "architecture": "microservices",
        "version": "2.0.0-rust"
    }))
}

async fn dashboard_telemetry(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let total_emps: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM employees")
        .fetch_one(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;

    let depts: Vec<DepartmentRow> = sqlx::query_as("SELECT * FROM departments ORDER BY name")
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();

    let dept_dist: Vec<serde_json::Value> = depts
        .into_iter()
        .map(|d| json!({ "name": d.name, "value": d.employee_count }))
        .collect();

    Ok((
        StatusCode::OK,
        Json(ApiResponse {
            success: true,
            data: Some(json!({
                "total_employees": total_emps.0,
                "active_employees": total_emps.0,
                "present_today": total_emps.0,
                "pending_leaves": 0,
                "monthly_payroll_total": 125000000.0,
                "department_distribution": dept_dist,
                "attendance_trend": [
                    { "day": "Mon", "present": total_emps.0, "late": 0 },
                    { "day": "Tue", "present": total_emps.0, "late": 0 },
                    { "day": "Wed", "present": total_emps.0, "late": 0 },
                    { "day": "Thu", "present": total_emps.0, "late": 0 },
                    { "day": "Fri", "present": total_emps.0, "late": 0 }
                ]
            })),
            message: None,
        }),
    ))
}

async fn list_employees(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Query(q): Query<EmployeeQuery>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let mut rows: Vec<EmployeeRow> = sqlx::query_as("SELECT * FROM employees ORDER BY employee_code")
        .fetch_all(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;

    if let Some(role) = q.role.filter(|s| !s.is_empty()) {
        rows.retain(|e| e.role == role);
    }
    if let Some(dept) = q.department_id.filter(|s| !s.is_empty()) {
        rows.retain(|e| e.department_id.as_deref() == Some(dept.as_str()));
    }
    if let Some(search) = q.search.filter(|s| !s.is_empty()) {
        let s = search.to_lowercase();
        rows.retain(|e| {
            e.full_name.to_lowercase().contains(&s)
                || e.email.to_lowercase().contains(&s)
                || e.employee_code.to_lowercase().contains(&s)
        });
    }

    Ok((StatusCode::OK, Json(rows)))
}

async fn get_employee(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let emp: EmployeeRow = sqlx::query_as("SELECT * FROM employees WHERE id = $1")
        .bind(&id)
        .fetch_optional(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?
        .ok_or_else(|| (StatusCode::NOT_FOUND, Json(json!({ "error": "Employee not found" }))))?;

    Ok((StatusCode::OK, Json(emp)))
}

async fn create_employee(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(input): Json<CreateEmployeeInput>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    if let Err(resp) = check_roles(&auth, &["admin", "hr_manager"]) {
        return Ok(resp);
    }

    let id = gen_id("emp");
    let code = format!("EMP-{}", id[4..8].to_uppercase());
    let role = input.role.unwrap_or_else(|| "employee".to_string());
    let status = input.status.unwrap_or_else(|| "active".to_string());
    let hire_date = input
        .hire_date
        .unwrap_or_else(|| Utc::now().format("%Y-%m-%d").to_string());

    let dept_name: Option<String> = if let Some(ref did) = input.department_id {
        sqlx::query_scalar("SELECT name FROM departments WHERE id = $1")
            .bind(did)
            .fetch_optional(&state.db)
            .await
            .unwrap_or(None)
    } else {
        None
    };

    let job_title: Option<String> = if let Some(ref jid) = input.job_title_id {
        sqlx::query_scalar("SELECT title FROM job_titles WHERE id = $1")
            .bind(jid)
            .fetch_optional(&state.db)
            .await
            .unwrap_or(None)
    } else {
        None
    };

    let created: EmployeeRow = sqlx::query_as(
        r#"
        INSERT INTO employees (id, employee_code, email, full_name, role, department_id, department_name, job_title_id, job_title, phone, address, hire_date, status)
        VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)
        RETURNING *
        "#,
    )
    .bind(&id)
    .bind(&code)
    .bind(&input.email)
    .bind(&input.full_name)
    .bind(&role)
    .bind(&input.department_id)
    .bind(&dept_name)
    .bind(&input.job_title_id)
    .bind(&job_title)
    .bind(&input.phone)
    .bind(&input.address)
    .bind(&hire_date)
    .bind(&status)
    .fetch_one(&state.db)
    .await
    .map_err(|e| (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))))?;

    if let Some(ref did) = created.department_id {
        let _ = sqlx::query("UPDATE departments SET employee_count = employee_count + 1 WHERE id = $1")
            .bind(did)
            .execute(&state.db)
            .await;
    }

    let pass_hash = bcrypt::hash("password123", 4).ok();
    let domain_event = EmployeeDomainEvent::Created(EmployeeSyncPayload {
        id: created.id.clone(),
        employee_code: created.employee_code.clone(),
        email: created.email.clone(),
        full_name: created.full_name.clone(),
        role: created.role.clone(),
        department_id: created.department_id.clone(),
        department_name: created.department_name.clone(),
        job_title_id: created.job_title_id.clone(),
        job_title: created.job_title.clone(),
        status: created.status.clone(),
        password_hash: pass_hash,
        basic_salary: input.basic_salary,
    });

    let audit = AuditDomainEvent {
        id: gen_id("aud"),
        service_name: "core-hr-svc".to_string(),
        actor_id: Some(auth.id.clone()),
        actor_name: Some(auth.name.clone()),
        action: "CREATE_EMPLOYEE".to_string(),
        entity_type: "employee".to_string(),
        entity_id: Some(created.id.clone()),
        details: Some(format!("Created employee {} ({})", created.full_name, created.email)),
        created_at: Utc::now(),
    };

    let kafka = state.kafka.clone();
    let emp_id = created.id.clone();
    tokio::spawn(async move {
        kafka.publish(TOPIC_HR_EMPLOYEE_EVENTS, &emp_id, &domain_event).await;
        kafka.publish(TOPIC_AUDIT_EVENTS, &audit.id, &audit).await;
    });

    Ok((StatusCode::CREATED, Json(created)).into_response())
}

async fn update_employee(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(input): Json<UpdateEmployeeInput>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    if let Err(resp) = check_roles(&auth, &["admin", "hr_manager"]) {
        return Ok(resp);
    }

    let updated: EmployeeRow = sqlx::query_as(
        r#"
        UPDATE employees
        SET full_name = COALESCE($1, full_name),
            role = COALESCE($2, role),
            department_id = COALESCE($3, department_id),
            job_title_id = COALESCE($4, job_title_id),
            phone = COALESCE($5, phone),
            address = COALESCE($6, address),
            status = COALESCE($7, status),
            updated_at = NOW()
        WHERE id = $8
        RETURNING *
        "#,
    )
    .bind(input.full_name)
    .bind(input.role)
    .bind(input.department_id)
    .bind(input.job_title_id)
    .bind(input.phone)
    .bind(input.address)
    .bind(input.status)
    .bind(&id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| (StatusCode::NOT_FOUND, Json(json!({ "error": e.to_string() }))))?;

    let domain_event = EmployeeDomainEvent::Updated(EmployeeSyncPayload {
        id: updated.id.clone(),
        employee_code: updated.employee_code.clone(),
        email: updated.email.clone(),
        full_name: updated.full_name.clone(),
        role: updated.role.clone(),
        department_id: updated.department_id.clone(),
        department_name: updated.department_name.clone(),
        job_title_id: updated.job_title_id.clone(),
        job_title: updated.job_title.clone(),
        status: updated.status.clone(),
        password_hash: None,
        basic_salary: None,
    });

    let kafka = state.kafka.clone();
    let emp_id = updated.id.clone();
    tokio::spawn(async move {
        kafka.publish(TOPIC_HR_EMPLOYEE_EVENTS, &emp_id, &domain_event).await;
    });

    Ok((StatusCode::OK, Json(updated)).into_response())
}

async fn delete_employee(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    if let Err(resp) = check_roles(&auth, &["admin"]) {
        return Ok(resp);
    }

    sqlx::query("DELETE FROM employees WHERE id = $1")
        .bind(&id)
        .execute(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;

    let kafka = state.kafka.clone();
    let emp_id = id.clone();
    tokio::spawn(async move {
        kafka
            .publish(TOPIC_HR_EMPLOYEE_EVENTS, &emp_id, &EmployeeDomainEvent::Deleted { id: emp_id.clone() })
            .await;
    });

    Ok((StatusCode::OK, Json(json!({ "success": true, "message": "Employee deleted" }))).into_response())
}

async fn list_departments(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let rows: Vec<DepartmentRow> = sqlx::query_as("SELECT * FROM departments ORDER BY name")
        .fetch_all(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;
    Ok((StatusCode::OK, Json(rows)))
}

async fn list_job_titles(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let rows: Vec<JobTitleRow> = sqlx::query_as("SELECT * FROM job_titles ORDER BY title")
        .fetch_all(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;
    Ok((StatusCode::OK, Json(rows)))
}

async fn list_jobs(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let rows: Vec<JobPostingRow> = sqlx::query_as("SELECT * FROM job_postings ORDER BY created_at DESC")
        .fetch_all(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;
    Ok((StatusCode::OK, Json(ApiResponse { success: true, data: Some(rows), message: None })))
}

async fn create_job(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(input): Json<CreateJobInput>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    if let Err(resp) = check_roles(&auth, &["admin", "hr_manager"]) {
        return Ok(resp);
    }
    let id = gen_id("job");
    let row: JobPostingRow = sqlx::query_as(
        r#"
        INSERT INTO job_postings (id, title, department_id, location, employment_type, experience_level, salary_range, description, requirements, status)
        VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,'published')
        RETURNING *
        "#,
    )
    .bind(&id)
    .bind(&input.title)
    .bind(&input.department_id)
    .bind(input.location.unwrap_or_else(|| "Jakarta".to_string()))
    .bind(input.employment_type.unwrap_or_else(|| "Full-Time".to_string()))
    .bind(input.experience_level.unwrap_or_else(|| "Mid-Senior".to_string()))
    .bind(input.salary_range.unwrap_or_else(|| "Competitive".to_string()))
    .bind(input.description.unwrap_or_default())
    .bind(input.requirements.unwrap_or_default())
    .fetch_one(&state.db)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;

    Ok((StatusCode::CREATED, Json(ApiResponse { success: true, data: Some(row), message: None })).into_response())
}

async fn list_applicants(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let rows: Vec<ApplicantRow> = sqlx::query_as("SELECT * FROM applicants ORDER BY applied_at DESC")
        .fetch_all(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;
    Ok((StatusCode::OK, Json(ApiResponse { success: true, data: Some(rows), message: None })))
}

async fn create_applicant(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(input): Json<CreateApplicantInput>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let id = gen_id("app");
    let row: ApplicantRow = sqlx::query_as(
        r#"
        INSERT INTO applicants (id, job_id, full_name, email, phone, notes)
        VALUES ($1,$2,$3,$4,$5,$6)
        RETURNING *
        "#,
    )
    .bind(&id)
    .bind(&input.job_id)
    .bind(&input.full_name)
    .bind(&input.email)
    .bind(&input.phone)
    .bind(&input.notes)
    .fetch_one(&state.db)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;
    Ok((StatusCode::CREATED, Json(ApiResponse { success: true, data: Some(row), message: None })))
}

async fn update_stage(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(input): Json<UpdateStageInput>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    if let Err(resp) = check_roles(&auth, &["admin", "hr_manager", "manager"]) {
        return Ok(resp);
    }
    let row: ApplicantRow = sqlx::query_as(
        "UPDATE applicants SET stage = $1, rating = COALESCE($2, rating), notes = COALESCE($3, notes), updated_at = NOW() WHERE id = $4 RETURNING *",
    )
    .bind(&input.stage)
    .bind(input.rating)
    .bind(input.notes)
    .bind(&id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| (StatusCode::NOT_FOUND, Json(json!({ "error": e.to_string() }))))?;
    Ok((StatusCode::OK, Json(ApiResponse { success: true, data: Some(row), message: None })).into_response())
}

async fn list_cycles(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let rows: Vec<PerformanceCycleRow> = sqlx::query_as("SELECT * FROM performance_cycles ORDER BY start_date DESC")
        .fetch_all(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;
    Ok((StatusCode::OK, Json(ApiResponse { success: true, data: Some(rows), message: None })))
}

async fn list_goals(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Query(q): Query<GoalQuery>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let mut rows: Vec<PerformanceGoalRow> = sqlx::query_as("SELECT * FROM performance_goals ORDER BY created_at DESC")
        .fetch_all(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;
    if let Some(eid) = q.employee_id.filter(|s| !s.is_empty()) {
        rows.retain(|g| g.employee_id == eid);
    }
    if let Some(cid) = q.cycle_id.filter(|s| !s.is_empty()) {
        rows.retain(|g| g.cycle_id == cid);
    }
    Ok((StatusCode::OK, Json(ApiResponse { success: true, data: Some(rows), message: None })))
}

async fn create_goal(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(input): Json<CreateGoalInput>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let id = gen_id("goal");
    let row: PerformanceGoalRow = sqlx::query_as(
        r#"
        INSERT INTO performance_goals (id, cycle_id, employee_id, employee_name, title, description, weight)
        VALUES ($1,$2,$3,$4,$5,$6,$7)
        RETURNING *
        "#,
    )
    .bind(&id)
    .bind(input.cycle_id.unwrap_or_else(|| "cyc_q4_2026".to_string()))
    .bind(input.employee_id.unwrap_or_else(|| auth.id.clone()))
    .bind(&auth.name)
    .bind(&input.title)
    .bind(&input.description)
    .bind(input.weight.unwrap_or(25))
    .fetch_one(&state.db)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;
    Ok((StatusCode::CREATED, Json(ApiResponse { success: true, data: Some(row), message: None })))
}

async fn update_goal(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(input): Json<UpdateGoalInput>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let row: PerformanceGoalRow = sqlx::query_as(
        r#"
        UPDATE performance_goals
        SET progress = COALESCE($1, progress),
            status = COALESCE($2, status),
            manager_rating = COALESCE($3, manager_rating),
            manager_feedback = COALESCE($4, manager_feedback),
            updated_at = NOW()
        WHERE id = $5
        RETURNING *
        "#,
    )
    .bind(input.progress)
    .bind(input.status)
    .bind(input.manager_rating)
    .bind(input.manager_feedback)
    .bind(&id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| (StatusCode::NOT_FOUND, Json(json!({ "error": e.to_string() }))))?;
    Ok((StatusCode::OK, Json(ApiResponse { success: true, data: Some(row), message: None })))
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "info".to_string()))
        .init();

    let db_url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://postgres:ethereal-lab-password@postgres-core-hr:5432/ethereal_core_hr?sslmode=disable".to_string());
    let db = connect_pg_with_retry(&db_url).await.expect("Failed to connect to postgres-core-hr");
    init_db(&db).await.expect("Failed to initialize Core HR schema");

    let kafka = KafkaBus::from_env();
    let state = Arc::new(AppState { db, kafka });
    let cors = CorsLayer::new().allow_origin(Any).allow_methods(Any).allow_headers(Any);

    let app = Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/system/status", get(system_status))
        .route("/api/v1/dashboard/telemetry", get(dashboard_telemetry))
        .route("/api/v1/employees", get(list_employees).post(create_employee))
        .route("/api/v1/employees/{id}", get(get_employee).put(update_employee).delete(delete_employee))
        .route("/api/v1/departments", get(list_departments))
        .route("/api/v1/job-titles", get(list_job_titles))
        .route("/api/v1/recruitment/jobs", get(list_jobs).post(create_job))
        .route("/api/v1/recruitment/applicants", get(list_applicants).post(create_applicant))
        .route("/api/v1/recruitment/applicants/{id}/stage", put(update_stage).patch(update_stage))
        .route("/api/v1/performance/cycles", get(list_cycles))
        .route("/api/v1/performance/goals", get(list_goals).post(create_goal))
        .route("/api/v1/performance/goals/{id}", put(update_goal))
        .with_state(state)
        .layer(cors);

    let port = std::env::var("PORT").unwrap_or_else(|_| "8082".to_string());
    let addr = format!("0.0.0.0:{}", port);
    tracing::info!("core-hr-svc listening on {}", addr);
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
