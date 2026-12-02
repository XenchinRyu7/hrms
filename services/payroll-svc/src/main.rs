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
struct EmployeeRefRow {
    id: String,
    full_name: String,
    email: String,
    role: String,
}

#[derive(Debug, Serialize, FromRow)]
struct SalaryStructureRow {
    id: String,
    employee_id: String,
    basic_salary: f64,
    housing_allowance: f64,
    transport_allowance: f64,
    meal_allowance: f64,
    tax_rate: f64,
    insurance_rate: f64,
    bank_name: Option<String>,
    bank_account_number: Option<String>,
    bank_account_holder: Option<String>,
    effective_date: String,
    created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, FromRow)]
struct PayrollPeriodRow {
    id: String,
    name: String,
    start_date: String,
    end_date: String,
    pay_date: String,
    status: String,
    total_disbursement: f64,
    processed_by: Option<String>,
    processed_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, FromRow)]
struct PayslipRow {
    id: String,
    period_id: String,
    period_name: Option<String>,
    employee_id: String,
    employee_name: Option<String>,
    basic_salary: f64,
    allowances: f64,
    overtime_pay: f64,
    gross_salary: f64,
    tax_deduction: f64,
    insurance_deduction: f64,
    other_deductions: f64,
    net_salary: f64,
    status: String,
    pay_date: String,
    created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, FromRow)]
struct ExpenseRow {
    id: String,
    employee_id: String,
    employee_name: Option<String>,
    title: String,
    category: String,
    amount: f64,
    expense_date: String,
    description: Option<String>,
    receipt_url: Option<String>,
    status: String,
    approver_id: Option<String>,
    approver_name: Option<String>,
    approved_at: Option<DateTime<Utc>>,
    rejection_reason: Option<String>,
    created_at: DateTime<Utc>,
}

#[derive(Deserialize)]
struct CreatePeriodInput {
    name: String,
    start_date: String,
    end_date: String,
    pay_date: Option<String>,
}

#[derive(Deserialize)]
struct PayslipQuery {
    period_id: Option<String>,
    employee_id: Option<String>,
}

#[derive(Deserialize)]
struct SaveSalaryInput {
    employee_id: String,
    basic_salary: f64,
    housing_allowance: Option<f64>,
    transport_allowance: Option<f64>,
    meal_allowance: Option<f64>,
    tax_rate: Option<f64>,
    insurance_rate: Option<f64>,
    bank_name: Option<String>,
    bank_account_number: Option<String>,
    bank_account_holder: Option<String>,
}

#[derive(Deserialize)]
struct CreateExpenseInput {
    title: String,
    category: String,
    amount: f64,
    expense_date: String,
    description: Option<String>,
}

#[derive(Deserialize)]
struct UpdateExpenseStatusInput {
    status: String,
    reason: Option<String>,
}

#[derive(Deserialize)]
struct ExpenseQuery {
    employee_id: Option<String>,
    status: Option<String>,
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
        CREATE TABLE IF NOT EXISTS salary_structures (
            id TEXT PRIMARY KEY,
            employee_id TEXT UNIQUE NOT NULL,
            basic_salary DOUBLE PRECISION NOT NULL,
            housing_allowance DOUBLE PRECISION NOT NULL DEFAULT 0,
            transport_allowance DOUBLE PRECISION NOT NULL DEFAULT 0,
            meal_allowance DOUBLE PRECISION NOT NULL DEFAULT 0,
            tax_rate DOUBLE PRECISION NOT NULL DEFAULT 5.0,
            insurance_rate DOUBLE PRECISION NOT NULL DEFAULT 4.0,
            bank_name TEXT,
            bank_account_number TEXT,
            bank_account_holder TEXT,
            effective_date TEXT NOT NULL DEFAULT '2026-01-01',
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        );
        CREATE TABLE IF NOT EXISTS payroll_periods (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            start_date TEXT NOT NULL,
            end_date TEXT NOT NULL,
            pay_date TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'draft',
            total_disbursement DOUBLE PRECISION NOT NULL DEFAULT 0,
            processed_by TEXT,
            processed_at TIMESTAMPTZ,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        );
        CREATE TABLE IF NOT EXISTS payslips (
            id TEXT PRIMARY KEY,
            period_id TEXT NOT NULL,
            period_name TEXT,
            employee_id TEXT NOT NULL,
            employee_name TEXT,
            basic_salary DOUBLE PRECISION NOT NULL,
            allowances DOUBLE PRECISION NOT NULL DEFAULT 0,
            overtime_pay DOUBLE PRECISION NOT NULL DEFAULT 0,
            gross_salary DOUBLE PRECISION NOT NULL,
            tax_deduction DOUBLE PRECISION NOT NULL,
            insurance_deduction DOUBLE PRECISION NOT NULL,
            other_deductions DOUBLE PRECISION NOT NULL DEFAULT 0,
            net_salary DOUBLE PRECISION NOT NULL,
            status TEXT NOT NULL DEFAULT 'paid',
            pay_date TEXT NOT NULL,
            created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
        );
        CREATE TABLE IF NOT EXISTS expenses (
            id TEXT PRIMARY KEY,
            employee_id TEXT NOT NULL,
            employee_name TEXT,
            title TEXT NOT NULL,
            category TEXT NOT NULL,
            amount DOUBLE PRECISION NOT NULL,
            expense_date TEXT NOT NULL,
            description TEXT,
            receipt_url TEXT,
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

    let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM employee_refs")
        .fetch_one(db)
        .await?;
    if count.0 == 0 {
        sqlx::raw_sql(
            r#"
            INSERT INTO employee_refs (id, full_name, email, role) VALUES
            ('emp_admin', 'Alex Thorne', 'admin@ethereal.hr', 'admin'),
            ('emp_hr', 'Elena Rostova', 'hr@ethereal.hr', 'hr_manager'),
            ('emp_lead', 'Marcus Vance', 'devlead@ethereal.hr', 'manager'),
            ('emp_sarah', 'Sarah Jenkins', 'employee@ethereal.hr', 'employee'),
            ('emp_saeful', 'Saeful Rohman', 'saeful@ethereal.hr', 'manager')
            ON CONFLICT (id) DO NOTHING;

            INSERT INTO salary_structures (id, employee_id, basic_salary, bank_name, bank_account_holder) VALUES
            ('sal_emp_admin', 'emp_admin', 35000000, 'BCA', 'Alex Thorne'),
            ('sal_emp_hr', 'emp_hr', 25000000, 'BCA', 'Elena Rostova'),
            ('sal_emp_lead', 'emp_lead', 24000000, 'BCA', 'Marcus Vance'),
            ('sal_emp_sarah', 'emp_sarah', 15000000, 'BCA', 'Sarah Jenkins'),
            ('sal_emp_saeful', 'emp_saeful', 24000000, 'BCA', 'Saeful Rohman')
            ON CONFLICT (employee_id) DO NOTHING;

            INSERT INTO payroll_periods (id, name, start_date, end_date, pay_date, status) VALUES
            ('per_2026_11', 'November 2026 Payroll', '2026-11-01', '2026-11-30', '2026-11-28', 'draft')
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
        "service": "payroll-svc",
        "architecture": "microservices",
        "timestamp": Utc::now().to_rfc3339()
    }))
}

async fn list_periods(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let rows: Vec<PayrollPeriodRow> = sqlx::query_as("SELECT * FROM payroll_periods ORDER BY start_date DESC")
        .fetch_all(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;
    Ok((StatusCode::OK, Json(ApiResponse { success: true, data: Some(rows), message: None })))
}

async fn create_period(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(input): Json<CreatePeriodInput>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    if let Err(resp) = check_roles(&auth, &["admin", "hr_manager"]) {
        return Ok(resp);
    }
    let id = gen_id("per");
    let pay_date = input.pay_date.unwrap_or_else(|| input.end_date.clone());
    let row: PayrollPeriodRow = sqlx::query_as(
        "INSERT INTO payroll_periods (id, name, start_date, end_date, pay_date) VALUES ($1,$2,$3,$4,$5) RETURNING *",
    )
    .bind(&id)
    .bind(&input.name)
    .bind(&input.start_date)
    .bind(&input.end_date)
    .bind(&pay_date)
    .fetch_one(&state.db)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;
    Ok((StatusCode::CREATED, Json(ApiResponse { success: true, data: Some(row), message: None })).into_response())
}

async fn generate_payslips(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(period_id): Path<String>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    if let Err(resp) = check_roles(&auth, &["admin", "hr_manager"]) {
        return Ok(resp);
    }
    let period: PayrollPeriodRow = sqlx::query_as("SELECT * FROM payroll_periods WHERE id = $1")
        .bind(&period_id)
        .fetch_one(&state.db)
        .await
        .map_err(|e| (StatusCode::NOT_FOUND, Json(json!({ "error": e.to_string() }))))?;

    let refs: Vec<EmployeeRefRow> = sqlx::query_as("SELECT id, full_name, email, role FROM employee_refs")
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();

    let mut total = 0.0;
    let mut created_slips = Vec::new();
    for emp in refs {
        let sal: Option<SalaryStructureRow> =
            sqlx::query_as("SELECT * FROM salary_structures WHERE employee_id = $1")
                .bind(&emp.id)
                .fetch_optional(&state.db)
                .await
                .unwrap_or(None);

        let basic = sal.as_ref().map(|s| s.basic_salary).unwrap_or(15_000_000.0);
        let allowances = sal.as_ref().map(|s| s.housing_allowance + s.transport_allowance + s.meal_allowance).unwrap_or(0.0);
        let gross = basic + allowances;
        let tax = gross * (sal.as_ref().map(|s| s.tax_rate).unwrap_or(5.0) / 100.0);
        let ins = gross * (sal.as_ref().map(|s| s.insurance_rate).unwrap_or(4.0) / 100.0);
        let net = gross - tax - ins;
        total += net;

        let slip: PayslipRow = sqlx::query_as(
            r#"
            INSERT INTO payslips (id, period_id, period_name, employee_id, employee_name, basic_salary, allowances, gross_salary, tax_deduction, insurance_deduction, net_salary, pay_date)
            VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)
            RETURNING *
            "#,
        )
        .bind(gen_id("slip"))
        .bind(&period.id)
        .bind(&period.name)
        .bind(&emp.id)
        .bind(&emp.full_name)
        .bind(basic)
        .bind(allowances)
        .bind(gross)
        .bind(tax)
        .bind(ins)
        .bind(net)
        .bind(&period.pay_date)
        .fetch_one(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;
        created_slips.push(slip);
    }

    let _ = sqlx::query(
        "UPDATE payroll_periods SET status = 'completed', total_disbursement = $1, processed_by = $2, processed_at = NOW() WHERE id = $3",
    )
    .bind(total)
    .bind(&auth.name)
    .bind(&period_id)
    .execute(&state.db)
    .await;

    let audit = AuditDomainEvent {
        id: gen_id("aud"),
        service_name: "payroll-svc".to_string(),
        actor_id: Some(auth.id.clone()),
        actor_name: Some(auth.name.clone()),
        action: "GENERATE_PAYSLIPS".to_string(),
        entity_type: "payroll_period".to_string(),
        entity_id: Some(period_id),
        details: Some(format!("Generated {} payslips totaling {}", created_slips.len(), total)),
        created_at: Utc::now(),
    };
    let kafka = state.kafka.clone();
    tokio::spawn(async move {
        kafka.publish(TOPIC_AUDIT_EVENTS, &audit.id, &audit).await;
    });

    Ok((StatusCode::OK, Json(ApiResponse { success: true, data: Some(created_slips), message: None })).into_response())
}

async fn list_payslips(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Query(q): Query<PayslipQuery>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let mut rows: Vec<PayslipRow> = sqlx::query_as("SELECT * FROM payslips ORDER BY created_at DESC")
        .fetch_all(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;

    if auth.role == "employee" {
        rows.retain(|p| p.employee_id == auth.id);
    } else if let Some(eid) = q.employee_id.filter(|s| !s.is_empty()) {
        rows.retain(|p| p.employee_id == eid);
    }
    if let Some(pid) = q.period_id.filter(|s| !s.is_empty()) {
        rows.retain(|p| p.period_id == pid);
    }
    Ok((StatusCode::OK, Json(ApiResponse { success: true, data: Some(rows), message: None })))
}

async fn get_salary_structure(
    _auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(employee_id): Path<String>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let row: Option<SalaryStructureRow> =
        sqlx::query_as("SELECT * FROM salary_structures WHERE employee_id = $1")
            .bind(&employee_id)
            .fetch_optional(&state.db)
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;
    Ok((StatusCode::OK, Json(ApiResponse { success: true, data: row, message: None })))
}

async fn save_salary_structure(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(input): Json<SaveSalaryInput>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    if let Err(resp) = check_roles(&auth, &["admin", "hr_manager"]) {
        return Ok(resp);
    }
    let row: SalaryStructureRow = sqlx::query_as(
        r#"
        INSERT INTO salary_structures (id, employee_id, basic_salary, housing_allowance, transport_allowance, meal_allowance, tax_rate, insurance_rate, bank_name, bank_account_number, bank_account_holder)
        VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)
        ON CONFLICT (employee_id) DO UPDATE SET
            basic_salary = EXCLUDED.basic_salary,
            housing_allowance = EXCLUDED.housing_allowance,
            transport_allowance = EXCLUDED.transport_allowance,
            meal_allowance = EXCLUDED.meal_allowance,
            tax_rate = EXCLUDED.tax_rate,
            insurance_rate = EXCLUDED.insurance_rate,
            bank_name = COALESCE(EXCLUDED.bank_name, salary_structures.bank_name),
            bank_account_number = COALESCE(EXCLUDED.bank_account_number, salary_structures.bank_account_number),
            bank_account_holder = COALESCE(EXCLUDED.bank_account_holder, salary_structures.bank_account_holder)
        RETURNING *
        "#,
    )
    .bind(format!("sal_{}", input.employee_id))
    .bind(&input.employee_id)
    .bind(input.basic_salary)
    .bind(input.housing_allowance.unwrap_or(0.0))
    .bind(input.transport_allowance.unwrap_or(0.0))
    .bind(input.meal_allowance.unwrap_or(0.0))
    .bind(input.tax_rate.unwrap_or(5.0))
    .bind(input.insurance_rate.unwrap_or(4.0))
    .bind(&input.bank_name)
    .bind(&input.bank_account_number)
    .bind(&input.bank_account_holder)
    .fetch_one(&state.db)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;

    Ok((StatusCode::OK, Json(ApiResponse { success: true, data: Some(row), message: None })).into_response())
}

async fn list_expenses(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Query(q): Query<ExpenseQuery>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let mut rows: Vec<ExpenseRow> = sqlx::query_as("SELECT * FROM expenses ORDER BY created_at DESC")
        .fetch_all(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;

    if auth.role == "employee" {
        rows.retain(|x| x.employee_id == auth.id);
    } else if let Some(eid) = q.employee_id.filter(|s| !s.is_empty()) {
        rows.retain(|x| x.employee_id == eid);
    }
    if let Some(st) = q.status.filter(|s| !s.is_empty()) {
        rows.retain(|x| x.status == st);
    }
    Ok((StatusCode::OK, Json(ApiResponse { success: true, data: Some(rows), message: None })))
}

async fn create_expense(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Json(input): Json<CreateExpenseInput>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    let row: ExpenseRow = sqlx::query_as(
        r#"
        INSERT INTO expenses (id, employee_id, employee_name, title, category, amount, expense_date, description)
        VALUES ($1,$2,$3,$4,$5,$6,$7,$8)
        RETURNING *
        "#,
    )
    .bind(gen_id("exp"))
    .bind(&auth.id)
    .bind(&auth.name)
    .bind(&input.title)
    .bind(&input.category)
    .bind(input.amount)
    .bind(&input.expense_date)
    .bind(&input.description)
    .fetch_one(&state.db)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))))?;
    Ok((StatusCode::CREATED, Json(ApiResponse { success: true, data: Some(row), message: None })))
}

async fn update_expense_status(
    auth: AuthUser,
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(input): Json<UpdateExpenseStatusInput>,
) -> Result<impl IntoResponse, (StatusCode, Json<serde_json::Value>)> {
    if let Err(resp) = check_roles(&auth, &["admin", "hr_manager", "manager"]) {
        return Ok(resp);
    }
    let row: ExpenseRow = sqlx::query_as(
        "UPDATE expenses SET status = $1, approver_id = $2, approver_name = $3, approved_at = NOW(), rejection_reason = $4 WHERE id = $5 RETURNING *",
    )
    .bind(&input.status)
    .bind(&auth.id)
    .bind(&auth.name)
    .bind(&input.reason)
    .bind(&id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| (StatusCode::NOT_FOUND, Json(json!({ "error": e.to_string() }))))?;
    Ok((StatusCode::OK, Json(ApiResponse { success: true, data: Some(row), message: None })).into_response())
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "info".to_string()))
        .init();

    let db_url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://postgres:ethereal-lab-password@postgres-payroll:5432/ethereal_payroll?sslmode=disable".to_string());
    let db = connect_pg_with_retry(&db_url).await.expect("Failed to connect to postgres-payroll");
    init_db(&db).await.expect("Failed to initialize payroll schema");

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

                        let basic = emp.basic_salary.unwrap_or(15_000_000.0);
                        let _ = sqlx::query(
                            r#"
                            INSERT INTO salary_structures (id, employee_id, basic_salary, bank_name, bank_account_holder)
                            VALUES ($1,$2,$3,'BCA',$4)
                            ON CONFLICT (employee_id) DO NOTHING
                            "#,
                        )
                        .bind(format!("sal_{}", emp.id))
                        .bind(&emp.id)
                        .bind(basic)
                        .bind(&emp.full_name)
                        .execute(&pool)
                        .await;
                        tracing::info!("payroll-svc synced employee {} + salary structure", emp.id);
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
        .route("/api/v1/payroll/periods", get(list_periods).post(create_period))
        .route("/api/v1/payroll/periods/{id}/generate", post(generate_payslips))
        .route("/api/v1/payroll/payslips", get(list_payslips))
        .route("/api/v1/payroll/salary-structure/{employee_id}", get(get_salary_structure))
        .route("/api/v1/payroll/salary-structure", post(save_salary_structure))
        .route("/api/v1/expenses", get(list_expenses).post(create_expense))
        .route("/api/v1/expenses/{id}/status", put(update_expense_status).patch(update_expense_status))
        .with_state(state)
        .layer(cors);

    let port = std::env::var("PORT").unwrap_or_else(|_| "8084".to_string());
    let addr = format!("0.0.0.0:{}", port);
    tracing::info!("payroll-svc listening on {}", addr);
    let listener = tokio::net::TcpListener::bind(&addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}
