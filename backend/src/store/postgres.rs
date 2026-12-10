use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::{
    postgres::{PgConnectOptions, PgPoolOptions, PgRow},
    PgPool, Row,
};
use std::str::FromStr;
use std::time::Duration;
use uuid::Uuid;

use crate::models::*;
use crate::store::Store;

#[derive(Clone)]
pub struct PostgresStore {
    pool: PgPool,
}

impl PostgresStore {
    pub async fn connect(database_url: &str) -> Result<Self, String> {
        let opts = PgConnectOptions::from_str(database_url)
            .map_err(|e| format!("Invalid DATABASE_URL: {}", e))?
            .statement_cache_capacity(0);

        let pool = PgPoolOptions::new()
            .max_connections(5)
            .acquire_timeout(Duration::from_secs(10))
            .connect_with(opts)
            .await
            .map_err(|e| format!("Failed to connect to PostgreSQL: {}", e))?;

        Ok(Self { pool })
    }

    #[allow(dead_code)]
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }
}

fn parse_uuid(s: &str) -> Option<Uuid> {
    Uuid::parse_str(s.trim()).ok()
}

fn parse_opt_uuid(s: &Option<String>) -> Option<Uuid> {
    s.as_deref().and_then(parse_uuid)
}

fn parse_or_new_uuid(s: &str) -> Uuid {
    parse_uuid(s).unwrap_or_else(Uuid::new_v4)
}

fn parse_quarter(q: &str) -> i32 {
    q.trim()
        .trim_start_matches(['Q', 'q'])
        .parse::<i32>()
        .unwrap_or(1)
}

fn compute_attendance_hours(total_hours: f64) -> (f64, f64, f64, f64) {
    let break_hours = if total_hours > 5.0 { 1.0 } else { 0.0 };
    let work_hours = (total_hours - break_hours).max(0.0);
    let overtime_hours = (work_hours - 8.0).max(0.0);
    let overtime_pay = overtime_hours * 50_000.0;
    (break_hours, work_hours, overtime_hours, overtime_pay)
}

fn row_to_employee(r: &PgRow) -> Employee {
    Employee {
        id: r.try_get("id").unwrap_or_default(),
        employee_code: r.try_get("employee_code").unwrap_or_default(),
        email: r.try_get("email").unwrap_or_default(),
        password_hash: r.try_get("password_hash").unwrap_or_default(),
        full_name: r.try_get("full_name").unwrap_or_default(),
        role: r.try_get("role").unwrap_or_else(|_| ROLE_EMPLOYEE.to_string()),
        department_id: r.try_get("department_id").ok().flatten(),
        department_name: r.try_get("department_name").ok().flatten(),
        job_title_id: r.try_get("job_title_id").ok().flatten(),
        job_title: r.try_get("job_title").ok().flatten(),
        manager_id: r.try_get("manager_id").ok().flatten(),
        phone: r.try_get("phone").ok().flatten(),
        address: r.try_get("address").ok().flatten(),
        hire_date: r.try_get("hire_date").unwrap_or_default(),
        status: r
            .try_get::<Option<String>, _>("status")
            .ok()
            .flatten()
            .unwrap_or_else(|| "active".to_string()),
        avatar_url: r.try_get("avatar_url").ok().flatten(),
        created_at: r
            .try_get::<Option<DateTime<Utc>>, _>("created_at")
            .ok()
            .flatten()
            .unwrap_or_else(Utc::now),
        updated_at: r
            .try_get::<Option<DateTime<Utc>>, _>("updated_at")
            .ok()
            .flatten()
            .unwrap_or_else(Utc::now),
    }
}

fn row_to_attendance(r: &PgRow) -> Attendance {
    let total_hours: f64 = r
        .try_get::<Option<f64>, _>("total_hours")
        .ok()
        .flatten()
        .unwrap_or(0.0);
    let (break_hours, work_hours, overtime_hours, overtime_pay) =
        compute_attendance_hours(total_hours);

    Attendance {
        id: r.try_get("id").unwrap_or_default(),
        employee_id: r.try_get("employee_id").unwrap_or_default(),
        employee_name: r.try_get("employee_name").ok().flatten(),
        date: r.try_get("date").unwrap_or_default(),
        clock_in: r.try_get("clock_in").ok().flatten(),
        clock_out: r.try_get("clock_out").ok().flatten(),
        total_hours,
        break_hours,
        work_hours,
        overtime_hours,
        overtime_pay,
        status: r
            .try_get::<Option<String>, _>("status")
            .ok()
            .flatten()
            .unwrap_or_else(|| "present".to_string()),
        work_location: r
            .try_get::<Option<String>, _>("work_location")
            .ok()
            .flatten()
            .unwrap_or_else(|| "office".to_string()),
        ip_address: r.try_get("ip_address").ok().flatten(),
        photo_url: r.try_get("photo_url").ok().flatten(),
        wifi_ssid: r.try_get("wifi_ssid").ok().flatten(),
        latitude: r.try_get("latitude").ok().flatten(),
        longitude: r.try_get("longitude").ok().flatten(),
        notes: r.try_get("notes").ok().flatten(),
        created_at: r
            .try_get::<Option<DateTime<Utc>>, _>("created_at")
            .ok()
            .flatten()
            .unwrap_or_else(Utc::now),
        updated_at: r
            .try_get::<Option<DateTime<Utc>>, _>("updated_at")
            .ok()
            .flatten()
            .unwrap_or_else(Utc::now),
    }
}

const EMPLOYEE_SELECT: &str = r#"
    SELECT
        e.id::text AS id,
        e.employee_code,
        e.email,
        e.password_hash,
        e.full_name,
        e.role,
        e.department_id::text AS department_id,
        d.name AS department_name,
        e.job_title_id::text AS job_title_id,
        jt.title AS job_title,
        e.manager_id::text AS manager_id,
        e.phone,
        e.address,
        e.hire_date::text AS hire_date,
        e.status,
        e.avatar_url,
        e.created_at,
        e.updated_at
    FROM employees e
    LEFT JOIN departments d ON d.id = e.department_id
    LEFT JOIN job_titles jt ON jt.id = e.job_title_id
"#;

#[async_trait]
impl Store for PostgresStore {
    async fn get_employee_by_email(&self, email: &str) -> Option<Employee> {
        let sql = format!("{} WHERE LOWER(e.email) = LOWER($1) LIMIT 1", EMPLOYEE_SELECT);
        sqlx::query(&sql)
            .bind(email)
            .fetch_optional(&self.pool)
            .await
            .ok()
            .flatten()
            .map(|r| row_to_employee(&r))
    }

    async fn get_employee_by_id(&self, id: &str) -> Option<Employee> {
        let uid = parse_uuid(id)?;
        let sql = format!("{} WHERE e.id = $1 LIMIT 1", EMPLOYEE_SELECT);
        sqlx::query(&sql)
            .bind(uid)
            .fetch_optional(&self.pool)
            .await
            .ok()
            .flatten()
            .map(|r| row_to_employee(&r))
    }

    async fn list_employees(
        &self,
        role: Option<&str>,
        department_id: Option<&str>,
        search: Option<&str>,
    ) -> Vec<Employee> {
        let dept_uuid = department_id.and_then(parse_uuid);
        let search_pat = search
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", s.to_lowercase()));

        let sql = format!(
            "{} WHERE ($1::text IS NULL OR e.role = $1)
               AND ($2::uuid IS NULL OR e.department_id = $2)
               AND ($3::text IS NULL OR LOWER(e.full_name) LIKE $3 OR LOWER(e.email) LIKE $3 OR LOWER(e.employee_code) LIKE $3)
             ORDER BY e.created_at DESC",
            EMPLOYEE_SELECT
        );

        sqlx::query(&sql)
            .bind(role)
            .bind(dept_uuid)
            .bind(search_pat)
            .fetch_all(&self.pool)
            .await
            .unwrap_or_default()
            .iter()
            .map(row_to_employee)
            .collect()
    }

    async fn create_employee(&self, emp: Employee) -> Result<Employee, String> {
        let uid = parse_or_new_uuid(&emp.id);
        let dept_id = parse_opt_uuid(&emp.department_id);
        let jt_id = parse_opt_uuid(&emp.job_title_id);
        let mgr_id = parse_opt_uuid(&emp.manager_id);

        sqlx::query(
            r#"
            INSERT INTO employees (
                id, employee_code, email, password_hash, full_name, role,
                department_id, job_title_id, manager_id, phone, address,
                hire_date, status, avatar_url, created_at, updated_at
            )
            VALUES (
                $1, $2, $3, $4, $5, $6,
                $7, $8, $9, $10, $11,
                $12::date, $13, $14, NOW(), NOW()
            )
            "#,
        )
        .bind(uid)
        .bind(&emp.employee_code)
        .bind(&emp.email)
        .bind(&emp.password_hash)
        .bind(&emp.full_name)
        .bind(&emp.role)
        .bind(dept_id)
        .bind(jt_id)
        .bind(mgr_id)
        .bind(&emp.phone)
        .bind(&emp.address)
        .bind(&emp.hire_date)
        .bind(&emp.status)
        .bind(&emp.avatar_url)
        .execute(&self.pool)
        .await
        .map_err(|e| format!("Failed to create employee: {}", e))?;

        self.get_employee_by_id(&uid.to_string())
            .await
            .ok_or_else(|| "Employee created but could not be reloaded".to_string())
    }

    async fn update_employee(&self, id: &str, emp: Employee) -> Result<Employee, String> {
        let uid = parse_uuid(id).ok_or_else(|| "Invalid employee ID".to_string())?;
        let dept_id = parse_opt_uuid(&emp.department_id);
        let jt_id = parse_opt_uuid(&emp.job_title_id);
        let mgr_id = parse_opt_uuid(&emp.manager_id);

        let res = sqlx::query(
            r#"
            UPDATE employees SET
                employee_code = $2,
                email = $3,
                password_hash = $4,
                full_name = $5,
                role = $6,
                department_id = $7,
                job_title_id = $8,
                manager_id = $9,
                phone = $10,
                address = $11,
                hire_date = $12::date,
                status = $13,
                avatar_url = $14,
                updated_at = NOW()
            WHERE id = $1
            "#,
        )
        .bind(uid)
        .bind(&emp.employee_code)
        .bind(&emp.email)
        .bind(&emp.password_hash)
        .bind(&emp.full_name)
        .bind(&emp.role)
        .bind(dept_id)
        .bind(jt_id)
        .bind(mgr_id)
        .bind(&emp.phone)
        .bind(&emp.address)
        .bind(&emp.hire_date)
        .bind(&emp.status)
        .bind(&emp.avatar_url)
        .execute(&self.pool)
        .await
        .map_err(|e| format!("Failed to update employee: {}", e))?;

        if res.rows_affected() == 0 {
            return Err("Employee not found".to_string());
        }

        self.get_employee_by_id(id)
            .await
            .ok_or_else(|| "Employee not found".to_string())
    }

    async fn delete_employee(&self, id: &str) -> Result<(), String> {
        let uid = parse_uuid(id).ok_or_else(|| "Invalid employee ID".to_string())?;
        let res = sqlx::query("DELETE FROM employees WHERE id = $1")
            .bind(uid)
            .execute(&self.pool)
            .await
            .map_err(|e| format!("Failed to delete employee: {}", e))?;

        if res.rows_affected() == 0 {
            return Err("Employee not found".to_string());
        }
        Ok(())
    }

    async fn list_departments(&self) -> Vec<Department> {
        sqlx::query(
            r#"
            SELECT
                d.id::text AS id,
                d.name,
                d.code,
                d.description,
                d.manager_id::text AS manager_id,
                m.full_name AS manager_name,
                COALESCE(COUNT(e.id), 0)::int4 AS employee_count,
                d.created_at
            FROM departments d
            LEFT JOIN employees m ON m.id = d.manager_id
            LEFT JOIN employees e ON e.department_id = d.id
            GROUP BY d.id, m.full_name
            ORDER BY d.name ASC
            "#,
        )
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|r| Department {
            id: r.try_get("id").unwrap_or_default(),
            name: r.try_get("name").unwrap_or_default(),
            code: r.try_get("code").unwrap_or_default(),
            description: r.try_get("description").ok().flatten(),
            manager_id: r.try_get("manager_id").ok().flatten(),
            manager_name: r.try_get("manager_name").ok().flatten(),
            employee_count: r.try_get("employee_count").unwrap_or(0),
            created_at: r
                .try_get::<Option<DateTime<Utc>>, _>("created_at")
                .ok()
                .flatten()
                .unwrap_or_else(Utc::now),
        })
        .collect()
    }

    async fn list_job_titles(&self) -> Vec<JobTitle> {
        sqlx::query(
            r#"
            SELECT
                id::text AS id,
                title,
                code,
                department_id::text AS department_id,
                level,
                min_salary::float8 AS min_salary,
                max_salary::float8 AS max_salary,
                created_at
            FROM job_titles
            ORDER BY title ASC
            "#,
        )
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|r| JobTitle {
            id: r.try_get("id").unwrap_or_default(),
            title: r.try_get("title").unwrap_or_default(),
            code: r.try_get("code").unwrap_or_default(),
            department_id: r.try_get("department_id").ok().flatten(),
            level: r
                .try_get::<Option<String>, _>("level")
                .ok()
                .flatten()
                .unwrap_or_default(),
            min_salary: r
                .try_get::<Option<f64>, _>("min_salary")
                .ok()
                .flatten()
                .unwrap_or(0.0),
            max_salary: r
                .try_get::<Option<f64>, _>("max_salary")
                .ok()
                .flatten()
                .unwrap_or(0.0),
            created_at: r
                .try_get::<Option<DateTime<Utc>>, _>("created_at")
                .ok()
                .flatten()
                .unwrap_or_else(Utc::now),
        })
        .collect()
    }

    async fn get_today_attendance(&self, employee_id: &str) -> Option<Attendance> {
        let emp_uid = parse_uuid(employee_id)?;
        let today = Utc::now().format("%Y-%m-%d").to_string();

        sqlx::query(
            r#"
            SELECT
                a.id::text AS id,
                a.employee_id::text AS employee_id,
                e.full_name AS employee_name,
                a.date::text AS date,
                a.clock_in,
                a.clock_out,
                a.total_hours::float8 AS total_hours,
                a.status,
                a.work_location,
                a.ip_address,
                a.photo_url,
                a.wifi_ssid,
                a.latitude,
                a.longitude,
                a.notes,
                a.created_at,
                a.updated_at
            FROM attendance a
            LEFT JOIN employees e ON e.id = a.employee_id
            WHERE a.employee_id = $1 AND a.date = $2::date
            LIMIT 1
            "#,
        )
        .bind(emp_uid)
        .bind(&today)
        .fetch_optional(&self.pool)
        .await
        .ok()
        .flatten()
        .map(|r| row_to_attendance(&r))
    }

    async fn clock_in(
        &self,
        employee_id: &str,
        req: ClockInRequest,
        ip: Option<&str>,
    ) -> Result<Attendance, String> {
        let emp_uid = parse_uuid(employee_id).ok_or_else(|| "Invalid employee ID".to_string())?;
        let today = Utc::now().format("%Y-%m-%d").to_string();

        if self.get_today_attendance(employee_id).await.is_some() {
            return Err("Already clocked in today".to_string());
        }

        let uid = Uuid::new_v4();
        let loc = req.work_location.as_deref().unwrap_or("office");

        sqlx::query(
            r#"
            INSERT INTO attendance (
                id, employee_id, date, clock_in, total_hours, status,
                work_location, ip_address, photo_url, wifi_ssid, latitude, longitude,
                notes, created_at, updated_at
            )
            VALUES ($1, $2, $3::date, NOW(), 0, 'present', $4, $5, $6, $7, $8, $9, $10, NOW(), NOW())
            "#,
        )
        .bind(uid)
        .bind(emp_uid)
        .bind(&today)
        .bind(loc)
        .bind(ip)
        .bind(&req.photo_url)
        .bind(&req.wifi_ssid)
        .bind(req.latitude)
        .bind(req.longitude)
        .bind(&req.notes)
        .execute(&self.pool)
        .await
        .map_err(|e| format!("Failed to clock in: {}", e))?;

        self.get_today_attendance(employee_id)
            .await
            .ok_or_else(|| "Clock-in saved but could not be reloaded".to_string())
    }

    async fn clock_out(&self, employee_id: &str) -> Result<Attendance, String> {
        let emp_uid = parse_uuid(employee_id).ok_or_else(|| "Invalid employee ID".to_string())?;
        let existing = self
            .get_today_attendance(employee_id)
            .await
            .ok_or_else(|| "No active clock-in record found for today".to_string())?;

        if existing.clock_out.is_some() {
            return Err("Already clocked out today".to_string());
        }

        let now = Utc::now();
        let total_hours = existing
            .clock_in
            .map(|ci| ((now - ci).num_seconds().max(0) as f64) / 3600.0)
            .unwrap_or(0.0);
        let rounded_hours = (total_hours * 100.0).round() / 100.0;
        let att_uid = parse_uuid(&existing.id).ok_or_else(|| "Invalid attendance ID".to_string())?;

        sqlx::query(
            r#"
            UPDATE attendance
            SET clock_out = $2, total_hours = $3::float8::numeric, updated_at = NOW()
            WHERE id = $1 AND employee_id = $4
            "#,
        )
        .bind(att_uid)
        .bind(now)
        .bind(rounded_hours)
        .bind(emp_uid)
        .execute(&self.pool)
        .await
        .map_err(|e| format!("Failed to clock out: {}", e))?;

        self.get_today_attendance(employee_id)
            .await
            .ok_or_else(|| "Clock-out saved but could not be reloaded".to_string())
    }

    async fn list_attendance(
        &self,
        employee_id: Option<&str>,
        start_date: Option<&str>,
        end_date: Option<&str>,
    ) -> Vec<Attendance> {
        let emp_uid = employee_id.and_then(parse_uuid);
        sqlx::query(
            r#"
            SELECT
                a.id::text AS id,
                a.employee_id::text AS employee_id,
                e.full_name AS employee_name,
                a.date::text AS date,
                a.clock_in,
                a.clock_out,
                a.total_hours::float8 AS total_hours,
                a.status,
                a.work_location,
                a.ip_address,
                a.photo_url,
                a.wifi_ssid,
                a.latitude,
                a.longitude,
                a.notes,
                a.created_at,
                a.updated_at
            FROM attendance a
            LEFT JOIN employees e ON e.id = a.employee_id
            WHERE ($1::uuid IS NULL OR a.employee_id = $1)
              AND ($2::text IS NULL OR a.date >= $2::date)
              AND ($3::text IS NULL OR a.date <= $3::date)
            ORDER BY a.date DESC, a.clock_in DESC
            "#,
        )
        .bind(emp_uid)
        .bind(start_date)
        .bind(end_date)
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default()
        .iter()
        .map(row_to_attendance)
        .collect()
    }

    async fn list_leave_types(&self) -> Vec<LeaveType> {
        sqlx::query(
            r#"
            SELECT
                id::text AS id,
                name,
                code,
                max_days_per_year,
                COALESCE(requires_attachment, false) AS requires_attachment,
                COALESCE(is_paid, true) AS is_paid,
                created_at
            FROM leave_types
            ORDER BY name ASC
            "#,
        )
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|r| LeaveType {
            id: r.try_get("id").unwrap_or_default(),
            name: r.try_get("name").unwrap_or_default(),
            code: r.try_get("code").unwrap_or_default(),
            max_days_per_year: r.try_get("max_days_per_year").unwrap_or(0),
            requires_attachment: r.try_get("requires_attachment").unwrap_or(false),
            is_paid: r.try_get("is_paid").unwrap_or(true),
            created_at: r
                .try_get::<Option<DateTime<Utc>>, _>("created_at")
                .ok()
                .flatten()
                .unwrap_or_else(Utc::now),
        })
        .collect()
    }

    async fn get_leave_balances(&self, employee_id: &str, year: i32) -> Vec<LeaveBalance> {
        let Some(emp_uid) = parse_uuid(employee_id) else {
            return Vec::new();
        };

        sqlx::query(
            r#"
            SELECT
                lb.id::text AS id,
                lb.employee_id::text AS employee_id,
                lb.leave_type_id::text AS leave_type_id,
                lt.name AS leave_type_name,
                lb.year,
                lb.total_days,
                lb.used_days,
                lb.pending_days,
                COALESCE(lb.carried_over_days, 0) AS carried_over_days,
                lb.expires_at::text AS expires_at,
                lb.created_at
            FROM leave_balances lb
            LEFT JOIN leave_types lt ON lt.id = lb.leave_type_id
            WHERE lb.employee_id = $1 AND lb.year = $2
            ORDER BY lt.name ASC
            "#,
        )
        .bind(emp_uid)
        .bind(year)
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|r| {
            let total: i32 = r.try_get("total_days").unwrap_or(0);
            let used: i32 = r.try_get("used_days").unwrap_or(0);
            let pending: i32 = r.try_get("pending_days").unwrap_or(0);
            LeaveBalance {
                id: r.try_get("id").unwrap_or_default(),
                employee_id: r.try_get("employee_id").unwrap_or_default(),
                leave_type_id: r.try_get("leave_type_id").unwrap_or_default(),
                leave_type_name: r.try_get("leave_type_name").ok().flatten(),
                year: r.try_get("year").unwrap_or(year),
                total_days: total,
                used_days: used,
                pending_days: pending,
                remaining_days: (total - used - pending).max(0),
                carried_over_days: r.try_get("carried_over_days").unwrap_or(0),
                expires_at: r.try_get("expires_at").ok().flatten(),
                created_at: r
                    .try_get::<Option<DateTime<Utc>>, _>("created_at")
                    .ok()
                    .flatten()
                    .unwrap_or_else(Utc::now),
            }
        })
        .collect()
    }

    async fn list_leave_requests(
        &self,
        employee_id: Option<&str>,
        status: Option<&str>,
    ) -> Vec<LeaveRequest> {
        let emp_uid = employee_id.and_then(parse_uuid);
        sqlx::query(
            r#"
            SELECT
                lr.id::text AS id,
                lr.employee_id::text AS employee_id,
                e.full_name AS employee_name,
                d.name AS department_name,
                lr.leave_type_id::text AS leave_type_id,
                lt.name AS leave_type_name,
                lr.start_date::text AS start_date,
                lr.end_date::text AS end_date,
                lr.total_days,
                lr.reason,
                lr.attachment_url,
                lr.status,
                lr.approver_id::text AS approver_id,
                ap.full_name AS approver_name,
                lr.approved_at,
                lr.rejection_reason,
                lr.created_at
            FROM leave_requests lr
            LEFT JOIN employees e ON e.id = lr.employee_id
            LEFT JOIN departments d ON d.id = e.department_id
            LEFT JOIN leave_types lt ON lt.id = lr.leave_type_id
            LEFT JOIN employees ap ON ap.id = lr.approver_id
            WHERE ($1::uuid IS NULL OR lr.employee_id = $1)
              AND ($2::text IS NULL OR lr.status = $2)
            ORDER BY lr.created_at DESC
            "#,
        )
        .bind(emp_uid)
        .bind(status)
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|r| LeaveRequest {
            id: r.try_get("id").unwrap_or_default(),
            employee_id: r.try_get("employee_id").unwrap_or_default(),
            employee_name: r.try_get("employee_name").ok().flatten(),
            department_name: r.try_get("department_name").ok().flatten(),
            leave_type_id: r.try_get("leave_type_id").unwrap_or_default(),
            leave_type_name: r.try_get("leave_type_name").ok().flatten(),
            start_date: r.try_get("start_date").unwrap_or_default(),
            end_date: r.try_get("end_date").unwrap_or_default(),
            total_days: r.try_get("total_days").unwrap_or(0),
            reason: r.try_get("reason").unwrap_or_default(),
            attachment_url: r.try_get("attachment_url").ok().flatten(),
            status: r
                .try_get::<Option<String>, _>("status")
                .ok()
                .flatten()
                .unwrap_or_else(|| "pending".to_string()),
            approver_id: r.try_get("approver_id").ok().flatten(),
            approver_name: r.try_get("approver_name").ok().flatten(),
            approved_at: r.try_get("approved_at").ok().flatten(),
            rejection_reason: r.try_get("rejection_reason").ok().flatten(),
            created_at: r
                .try_get::<Option<DateTime<Utc>>, _>("created_at")
                .ok()
                .flatten()
                .unwrap_or_else(Utc::now),
        })
        .collect()
    }

    async fn get_leave_request_by_id(&self, id: &str) -> Option<LeaveRequest> {
        let uid = parse_uuid(id)?;
        sqlx::query(
            r#"
            SELECT
                lr.id::text AS id,
                lr.employee_id::text AS employee_id,
                e.full_name AS employee_name,
                d.name AS department_name,
                lr.leave_type_id::text AS leave_type_id,
                lt.name AS leave_type_name,
                lr.start_date::text AS start_date,
                lr.end_date::text AS end_date,
                lr.total_days,
                lr.reason,
                lr.attachment_url,
                lr.status,
                lr.approver_id::text AS approver_id,
                ap.full_name AS approver_name,
                lr.approved_at,
                lr.rejection_reason,
                lr.created_at
            FROM leave_requests lr
            LEFT JOIN employees e ON e.id = lr.employee_id
            LEFT JOIN departments d ON d.id = e.department_id
            LEFT JOIN leave_types lt ON lt.id = lr.leave_type_id
            LEFT JOIN employees ap ON ap.id = lr.approver_id
            WHERE lr.id = $1
            LIMIT 1
            "#,
        )
        .bind(uid)
        .fetch_optional(&self.pool)
        .await
        .ok()
        .flatten()
        .map(|r| LeaveRequest {
            id: r.try_get("id").unwrap_or_default(),
            employee_id: r.try_get("employee_id").unwrap_or_default(),
            employee_name: r.try_get("employee_name").ok().flatten(),
            department_name: r.try_get("department_name").ok().flatten(),
            leave_type_id: r.try_get("leave_type_id").unwrap_or_default(),
            leave_type_name: r.try_get("leave_type_name").ok().flatten(),
            start_date: r.try_get("start_date").unwrap_or_default(),
            end_date: r.try_get("end_date").unwrap_or_default(),
            total_days: r.try_get("total_days").unwrap_or(0),
            reason: r.try_get("reason").unwrap_or_default(),
            attachment_url: r.try_get("attachment_url").ok().flatten(),
            status: r
                .try_get::<Option<String>, _>("status")
                .ok()
                .flatten()
                .unwrap_or_else(|| "pending".to_string()),
            approver_id: r.try_get("approver_id").ok().flatten(),
            approver_name: r.try_get("approver_name").ok().flatten(),
            approved_at: r.try_get("approved_at").ok().flatten(),
            rejection_reason: r.try_get("rejection_reason").ok().flatten(),
            created_at: r
                .try_get::<Option<DateTime<Utc>>, _>("created_at")
                .ok()
                .flatten()
                .unwrap_or_else(Utc::now),
        })
    }

    async fn create_leave_request(&self, req: LeaveRequest) -> Result<LeaveRequest, String> {
        let uid = parse_or_new_uuid(&req.id);
        let emp_uid =
            parse_uuid(&req.employee_id).ok_or_else(|| "Invalid employee ID".to_string())?;
        let lt_uid =
            parse_uuid(&req.leave_type_id).ok_or_else(|| "Invalid leave type ID".to_string())?;

        sqlx::query(
            r#"
            INSERT INTO leave_requests (
                id, employee_id, leave_type_id, start_date, end_date,
                total_days, reason, attachment_url, status, created_at, updated_at
            )
            VALUES ($1, $2, $3, $4::date, $5::date, $6, $7, $8, 'pending', NOW(), NOW())
            "#,
        )
        .bind(uid)
        .bind(emp_uid)
        .bind(lt_uid)
        .bind(&req.start_date)
        .bind(&req.end_date)
        .bind(req.total_days)
        .bind(&req.reason)
        .bind(&req.attachment_url)
        .execute(&self.pool)
        .await
        .map_err(|e| format!("Failed to create leave request: {}", e))?;

        self.get_leave_request_by_id(&uid.to_string())
            .await
            .ok_or_else(|| "Leave request created but could not be reloaded".to_string())
    }

    async fn update_leave_request_status(
        &self,
        id: &str,
        status: &str,
        approver_id: &str,
        reason: Option<&str>,
    ) -> Result<LeaveRequest, String> {
        let uid = parse_uuid(id).ok_or_else(|| "Invalid leave request ID".to_string())?;
        let approver_uid = parse_uuid(approver_id);

        let res = sqlx::query(
            r#"
            UPDATE leave_requests
            SET status = $2,
                approver_id = $3,
                approved_at = NOW(),
                rejection_reason = $4,
                updated_at = NOW()
            WHERE id = $1
            "#,
        )
        .bind(uid)
        .bind(status)
        .bind(approver_uid)
        .bind(reason)
        .execute(&self.pool)
        .await
        .map_err(|e| format!("Failed to update leave request: {}", e))?;

        if res.rows_affected() == 0 {
            return Err("Leave request not found".to_string());
        }

        self.get_leave_request_by_id(id)
            .await
            .ok_or_else(|| "Leave request not found".to_string())
    }

    async fn list_payroll_periods(&self) -> Vec<PayrollPeriod> {
        sqlx::query(
            r#"
            SELECT
                id::text AS id,
                name,
                start_date::text AS start_date,
                end_date::text AS end_date,
                pay_date::text AS pay_date,
                status,
                total_disbursement::float8 AS total_disbursement,
                processed_by::text AS processed_by,
                processed_at,
                created_at
            FROM payroll_periods
            ORDER BY start_date DESC
            "#,
        )
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|r| PayrollPeriod {
            id: r.try_get("id").unwrap_or_default(),
            name: r.try_get("name").unwrap_or_default(),
            start_date: r.try_get("start_date").unwrap_or_default(),
            end_date: r.try_get("end_date").unwrap_or_default(),
            pay_date: r.try_get("pay_date").unwrap_or_default(),
            status: r
                .try_get::<Option<String>, _>("status")
                .ok()
                .flatten()
                .unwrap_or_else(|| "draft".to_string()),
            total_disbursement: r
                .try_get::<Option<f64>, _>("total_disbursement")
                .ok()
                .flatten()
                .unwrap_or(0.0),
            processed_by: r.try_get("processed_by").ok().flatten(),
            processed_at: r.try_get("processed_at").ok().flatten(),
            created_at: r
                .try_get::<Option<DateTime<Utc>>, _>("created_at")
                .ok()
                .flatten()
                .unwrap_or_else(Utc::now),
        })
        .collect()
    }

    async fn create_payroll_period(&self, period: PayrollPeriod) -> Result<PayrollPeriod, String> {
        let uid = parse_or_new_uuid(&period.id);
        sqlx::query(
            r#"
            INSERT INTO payroll_periods (
                id, name, start_date, end_date, pay_date, status, total_disbursement, created_at
            )
            VALUES ($1, $2, $3::date, $4::date, $5::date, $6, $7::float8::numeric, NOW())
            "#,
        )
        .bind(uid)
        .bind(&period.name)
        .bind(&period.start_date)
        .bind(&period.end_date)
        .bind(&period.pay_date)
        .bind(&period.status)
        .bind(period.total_disbursement)
        .execute(&self.pool)
        .await
        .map_err(|e| format!("Failed to create payroll period: {}", e))?;

        let mut out = period;
        out.id = uid.to_string();
        Ok(out)
    }

    async fn list_payslips(
        &self,
        period_id: Option<&str>,
        employee_id: Option<&str>,
    ) -> Vec<Payslip> {
        let p_uid = period_id.and_then(parse_uuid);
        let e_uid = employee_id.and_then(parse_uuid);

        sqlx::query(
            r#"
            SELECT
                ps.id::text AS id,
                ps.period_id::text AS period_id,
                pp.name AS period_name,
                ps.employee_id::text AS employee_id,
                COALESCE(e.employee_code, '') AS employee_code,
                COALESCE(e.full_name, '') AS employee_name,
                COALESCE(d.name, '') AS department_name,
                COALESCE(jt.title, '') AS job_title,
                ps.basic_salary::float8 AS basic_salary,
                ps.total_allowances::float8 AS total_allowances,
                ps.total_deductions::float8 AS total_deductions,
                ps.net_salary::float8 AS net_salary,
                COALESCE(ps.breakdown, '{}'::jsonb) AS breakdown,
                ps.status,
                ps.created_at
            FROM payslips ps
            LEFT JOIN payroll_periods pp ON pp.id = ps.period_id
            LEFT JOIN employees e ON e.id = ps.employee_id
            LEFT JOIN departments d ON d.id = e.department_id
            LEFT JOIN job_titles jt ON jt.id = e.job_title_id
            WHERE ($1::uuid IS NULL OR ps.period_id = $1)
              AND ($2::uuid IS NULL OR ps.employee_id = $2)
            ORDER BY ps.created_at DESC
            "#,
        )
        .bind(p_uid)
        .bind(e_uid)
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|r| Payslip {
            id: r.try_get("id").unwrap_or_default(),
            period_id: r.try_get("period_id").unwrap_or_default(),
            period_name: r.try_get("period_name").ok().flatten(),
            employee_id: r.try_get("employee_id").unwrap_or_default(),
            employee_code: r.try_get("employee_code").unwrap_or_default(),
            employee_name: r.try_get("employee_name").unwrap_or_default(),
            department_name: r.try_get("department_name").unwrap_or_default(),
            job_title: r.try_get("job_title").unwrap_or_default(),
            basic_salary: r.try_get("basic_salary").unwrap_or(0.0),
            total_allowances: r.try_get("total_allowances").unwrap_or(0.0),
            total_deductions: r.try_get("total_deductions").unwrap_or(0.0),
            net_salary: r.try_get("net_salary").unwrap_or(0.0),
            breakdown: r
                .try_get("breakdown")
                .unwrap_or_else(|_| serde_json::json!({})),
            status: r
                .try_get::<Option<String>, _>("status")
                .ok()
                .flatten()
                .unwrap_or_else(|| "paid".to_string()),
            created_at: r
                .try_get::<Option<DateTime<Utc>>, _>("created_at")
                .ok()
                .flatten()
                .unwrap_or_else(Utc::now),
        })
        .collect()
    }

    async fn generate_payslips_for_period(
        &self,
        period_id: &str,
        processed_by: &str,
    ) -> Result<(), String> {
        let p_uid = parse_uuid(period_id).ok_or_else(|| "Invalid period ID".to_string())?;
        let proc_uid = parse_uuid(processed_by);

        let rows = sqlx::query(
            r#"
            SELECT
                s.employee_id,
                s.basic_salary::float8 AS basic_salary,
                COALESCE(s.housing_allowance, 0)::float8 AS housing_allowance,
                COALESCE(s.transport_allowance, 0)::float8 AS transport_allowance,
                COALESCE(s.meal_allowance, 0)::float8 AS meal_allowance,
                COALESCE(s.tax_rate, 0)::float8 AS tax_rate,
                COALESCE(s.insurance_rate, 0)::float8 AS insurance_rate
            FROM salary_structures s
            JOIN employees e ON e.id = s.employee_id
            WHERE COALESCE(e.status, 'active') = 'active'
            "#,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| format!("Failed to load salary structures: {}", e))?;

        let mut total_disbursement = 0.0;
        for r in rows {
            let emp_uid: Uuid = r.try_get("employee_id").map_err(|e| e.to_string())?;
            let basic: f64 = r.try_get("basic_salary").unwrap_or(0.0);
            let housing: f64 = r.try_get("housing_allowance").unwrap_or(0.0);
            let transport: f64 = r.try_get("transport_allowance").unwrap_or(0.0);
            let meal: f64 = r.try_get("meal_allowance").unwrap_or(0.0);
            let tax_rate: f64 = r.try_get("tax_rate").unwrap_or(0.0);
            let ins_rate: f64 = r.try_get("insurance_rate").unwrap_or(0.0);

            let overtime_hours: f64 = sqlx::query_scalar(
                "SELECT COALESCE(SUM(hours), 0)::float8 FROM overtime_requests WHERE employee_id = $1 AND status = 'approved'",
            )
            .bind(emp_uid)
            .fetch_one(&self.pool)
            .await
            .unwrap_or(0.0);
            let overtime_pay = (overtime_hours * 50_000.0).round();

            let advance_deduction: f64 = sqlx::query_scalar::<_, f64>(
                "SELECT COALESCE(SUM(amount / GREATEST(repayment_months, 1)), 0)::float8 FROM salary_advances WHERE employee_id = $1 AND status = 'approved'",
            )
            .bind(emp_uid)
            .fetch_one(&self.pool)
            .await
            .unwrap_or(0.0)
            .round();

            let allowances = housing + transport + meal + overtime_pay;
            let gross = basic + allowances;
            let tax = (gross * tax_rate / 100.0).round();
            let insurance = (gross * ins_rate / 100.0).round();
            let deductions = tax + insurance + advance_deduction;
            let net = (gross - deductions).max(0.0);
            total_disbursement += net;

            let breakdown = serde_json::json!({
                "allowances": {
                    "housing": housing,
                    "transport": transport,
                    "meal": meal,
                    "overtime_pay": overtime_pay,
                },
                "deductions": {
                    "tax": tax,
                    "insurance": insurance,
                    "salary_advance": advance_deduction,
                }
            });

            sqlx::query(
                r#"
                INSERT INTO payslips (
                    id, period_id, employee_id, basic_salary, total_allowances,
                    total_deductions, net_salary, breakdown, status, paid_at, created_at
                )
                VALUES (
                    $1, $2, $3, $4::float8::numeric, $5::float8::numeric,
                    $6::float8::numeric, $7::float8::numeric, $8, 'paid', NOW(), NOW()
                )
                "#,
            )
            .bind(Uuid::new_v4())
            .bind(p_uid)
            .bind(emp_uid)
            .bind(basic)
            .bind(allowances)
            .bind(deductions)
            .bind(net)
            .bind(breakdown)
            .execute(&self.pool)
            .await
            .map_err(|e| format!("Failed to insert payslip: {}", e))?;
        }

        sqlx::query(
            r#"
            UPDATE payroll_periods
            SET status = 'completed',
                total_disbursement = $2::float8::numeric,
                processed_by = $3,
                processed_at = NOW()
            WHERE id = $1
            "#,
        )
        .bind(p_uid)
        .bind(total_disbursement)
        .bind(proc_uid)
        .execute(&self.pool)
        .await
        .map_err(|e| format!("Failed to update payroll period: {}", e))?;

        Ok(())
    }

    async fn get_salary_structure(&self, employee_id: &str) -> Option<SalaryStructure> {
        let emp_uid = parse_uuid(employee_id)?;
        sqlx::query(
            r#"
            SELECT
                id::text AS id,
                employee_id::text AS employee_id,
                basic_salary::float8 AS basic_salary,
                COALESCE(housing_allowance, 0)::float8 AS housing_allowance,
                COALESCE(transport_allowance, 0)::float8 AS transport_allowance,
                COALESCE(meal_allowance, 0)::float8 AS meal_allowance,
                COALESCE(tax_rate, 0)::float8 AS tax_rate,
                COALESCE(insurance_rate, 0)::float8 AS insurance_rate,
                bank_name,
                bank_account_number,
                bank_account_holder,
                COALESCE(effective_date::text, '') AS effective_date,
                created_at
            FROM salary_structures
            WHERE employee_id = $1
            ORDER BY created_at DESC
            LIMIT 1
            "#,
        )
        .bind(emp_uid)
        .fetch_optional(&self.pool)
        .await
        .ok()
        .flatten()
        .map(|r| SalaryStructure {
            id: r.try_get("id").unwrap_or_default(),
            employee_id: r.try_get("employee_id").unwrap_or_default(),
            basic_salary: r.try_get("basic_salary").unwrap_or(0.0),
            housing_allowance: r.try_get("housing_allowance").unwrap_or(0.0),
            transport_allowance: r.try_get("transport_allowance").unwrap_or(0.0),
            meal_allowance: r.try_get("meal_allowance").unwrap_or(0.0),
            tax_rate: r.try_get("tax_rate").unwrap_or(0.0),
            insurance_rate: r.try_get("insurance_rate").unwrap_or(0.0),
            bank_name: r.try_get("bank_name").ok().flatten(),
            bank_account_number: r.try_get("bank_account_number").ok().flatten(),
            bank_account_holder: r.try_get("bank_account_holder").ok().flatten(),
            effective_date: r.try_get("effective_date").unwrap_or_default(),
            created_at: r
                .try_get::<Option<DateTime<Utc>>, _>("created_at")
                .ok()
                .flatten()
                .unwrap_or_else(Utc::now),
        })
    }

    async fn save_salary_structure(&self, st: SalaryStructure) -> Result<SalaryStructure, String> {
        let emp_uid =
            parse_uuid(&st.employee_id).ok_or_else(|| "Invalid employee ID".to_string())?;
        let existing = self.get_salary_structure(&st.employee_id).await;

        if let Some(ex) = existing {
            let ex_uid = parse_uuid(&ex.id).unwrap_or_else(Uuid::new_v4);
            sqlx::query(
                r#"
                UPDATE salary_structures SET
                    basic_salary = $2::float8::numeric,
                    housing_allowance = $3::float8::numeric,
                    transport_allowance = $4::float8::numeric,
                    meal_allowance = $5::float8::numeric,
                    tax_rate = $6::float8::numeric,
                    insurance_rate = $7::float8::numeric,
                    bank_name = $8,
                    bank_account_number = $9,
                    bank_account_holder = $10,
                    effective_date = NULLIF($11, '')::date,
                    updated_at = NOW()
                WHERE id = $1
                "#,
            )
            .bind(ex_uid)
            .bind(st.basic_salary)
            .bind(st.housing_allowance)
            .bind(st.transport_allowance)
            .bind(st.meal_allowance)
            .bind(st.tax_rate)
            .bind(st.insurance_rate)
            .bind(&st.bank_name)
            .bind(&st.bank_account_number)
            .bind(&st.bank_account_holder)
            .bind(&st.effective_date)
            .execute(&self.pool)
            .await
            .map_err(|e| format!("Failed to update salary structure: {}", e))?;
        } else {
            let uid = parse_or_new_uuid(&st.id);
            sqlx::query(
                r#"
                INSERT INTO salary_structures (
                    id, employee_id, basic_salary, housing_allowance, transport_allowance,
                    meal_allowance, tax_rate, insurance_rate, bank_name, bank_account_number,
                    bank_account_holder, effective_date, created_at, updated_at
                )
                VALUES (
                    $1, $2, $3::float8::numeric, $4::float8::numeric, $5::float8::numeric,
                    $6::float8::numeric, $7::float8::numeric, $8::float8::numeric,
                    $9, $10, $11, NULLIF($12, '')::date, NOW(), NOW()
                )
                "#,
            )
            .bind(uid)
            .bind(emp_uid)
            .bind(st.basic_salary)
            .bind(st.housing_allowance)
            .bind(st.transport_allowance)
            .bind(st.meal_allowance)
            .bind(st.tax_rate)
            .bind(st.insurance_rate)
            .bind(&st.bank_name)
            .bind(&st.bank_account_number)
            .bind(&st.bank_account_holder)
            .bind(&st.effective_date)
            .execute(&self.pool)
            .await
            .map_err(|e| format!("Failed to insert salary structure: {}", e))?;
        }

        self.get_salary_structure(&st.employee_id)
            .await
            .ok_or_else(|| "Salary structure saved but could not be reloaded".to_string())
    }

    async fn list_expenses(
        &self,
        employee_id: Option<&str>,
        status: Option<&str>,
    ) -> Vec<Expense> {
        let emp_uid = employee_id.and_then(parse_uuid);
        sqlx::query(
            r#"
            SELECT
                ex.id::text AS id,
                ex.employee_id::text AS employee_id,
                e.full_name AS employee_name,
                ex.title,
                ex.category,
                ex.amount::float8 AS amount,
                ex.expense_date::text AS expense_date,
                ex.description,
                ex.receipt_url,
                ex.status,
                ex.approver_id::text AS approver_id,
                ap.full_name AS approver_name,
                ex.approved_at,
                ex.rejection_reason,
                ex.created_at
            FROM expenses ex
            LEFT JOIN employees e ON e.id = ex.employee_id
            LEFT JOIN employees ap ON ap.id = ex.approver_id
            WHERE ($1::uuid IS NULL OR ex.employee_id = $1)
              AND ($2::text IS NULL OR ex.status = $2)
            ORDER BY ex.created_at DESC
            "#,
        )
        .bind(emp_uid)
        .bind(status)
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|r| Expense {
            id: r.try_get("id").unwrap_or_default(),
            employee_id: r.try_get("employee_id").unwrap_or_default(),
            employee_name: r.try_get("employee_name").ok().flatten(),
            title: r.try_get("title").unwrap_or_default(),
            category: r.try_get("category").unwrap_or_default(),
            amount: r.try_get("amount").unwrap_or(0.0),
            expense_date: r.try_get("expense_date").unwrap_or_default(),
            description: r.try_get("description").ok().flatten(),
            receipt_url: r.try_get("receipt_url").ok().flatten(),
            status: r
                .try_get::<Option<String>, _>("status")
                .ok()
                .flatten()
                .unwrap_or_else(|| "pending".to_string()),
            approver_id: r.try_get("approver_id").ok().flatten(),
            approver_name: r.try_get("approver_name").ok().flatten(),
            approved_at: r.try_get("approved_at").ok().flatten(),
            rejection_reason: r.try_get("rejection_reason").ok().flatten(),
            created_at: r
                .try_get::<Option<DateTime<Utc>>, _>("created_at")
                .ok()
                .flatten()
                .unwrap_or_else(Utc::now),
        })
        .collect()
    }

    async fn get_expense_by_id(&self, id: &str) -> Option<Expense> {
        let uid = parse_uuid(id)?;
        sqlx::query(
            r#"
            SELECT
                ex.id::text AS id,
                ex.employee_id::text AS employee_id,
                e.full_name AS employee_name,
                ex.title,
                ex.category,
                ex.amount::float8 AS amount,
                ex.expense_date::text AS expense_date,
                ex.description,
                ex.receipt_url,
                ex.status,
                ex.approver_id::text AS approver_id,
                ap.full_name AS approver_name,
                ex.approved_at,
                ex.rejection_reason,
                ex.created_at
            FROM expenses ex
            LEFT JOIN employees e ON e.id = ex.employee_id
            LEFT JOIN employees ap ON ap.id = ex.approver_id
            WHERE ex.id = $1
            LIMIT 1
            "#,
        )
        .bind(uid)
        .fetch_optional(&self.pool)
        .await
        .ok()
        .flatten()
        .map(|r| Expense {
            id: r.try_get("id").unwrap_or_default(),
            employee_id: r.try_get("employee_id").unwrap_or_default(),
            employee_name: r.try_get("employee_name").ok().flatten(),
            title: r.try_get("title").unwrap_or_default(),
            category: r.try_get("category").unwrap_or_default(),
            amount: r.try_get("amount").unwrap_or(0.0),
            expense_date: r.try_get("expense_date").unwrap_or_default(),
            description: r.try_get("description").ok().flatten(),
            receipt_url: r.try_get("receipt_url").ok().flatten(),
            status: r
                .try_get::<Option<String>, _>("status")
                .ok()
                .flatten()
                .unwrap_or_else(|| "pending".to_string()),
            approver_id: r.try_get("approver_id").ok().flatten(),
            approver_name: r.try_get("approver_name").ok().flatten(),
            approved_at: r.try_get("approved_at").ok().flatten(),
            rejection_reason: r.try_get("rejection_reason").ok().flatten(),
            created_at: r
                .try_get::<Option<DateTime<Utc>>, _>("created_at")
                .ok()
                .flatten()
                .unwrap_or_else(Utc::now),
        })
    }

    async fn create_expense(&self, exp: Expense) -> Result<Expense, String> {
        let uid = parse_or_new_uuid(&exp.id);
        let emp_uid =
            parse_uuid(&exp.employee_id).ok_or_else(|| "Invalid employee ID".to_string())?;

        sqlx::query(
            r#"
            INSERT INTO expenses (
                id, employee_id, title, category, amount, expense_date,
                description, receipt_url, status, created_at, updated_at
            )
            VALUES (
                $1, $2, $3, $4, $5::float8::numeric, $6::date,
                $7, $8, 'pending', NOW(), NOW()
            )
            "#,
        )
        .bind(uid)
        .bind(emp_uid)
        .bind(&exp.title)
        .bind(&exp.category)
        .bind(exp.amount)
        .bind(&exp.expense_date)
        .bind(&exp.description)
        .bind(&exp.receipt_url)
        .execute(&self.pool)
        .await
        .map_err(|e| format!("Failed to create expense: {}", e))?;

        self.get_expense_by_id(&uid.to_string())
            .await
            .ok_or_else(|| "Expense created but could not be reloaded".to_string())
    }

    async fn update_expense_status(
        &self,
        id: &str,
        status: &str,
        approver_id: &str,
        reason: Option<&str>,
    ) -> Result<Expense, String> {
        let uid = parse_uuid(id).ok_or_else(|| "Invalid expense ID".to_string())?;
        let approver_uid = parse_uuid(approver_id);

        let res = sqlx::query(
            r#"
            UPDATE expenses
            SET status = $2,
                approver_id = $3,
                approved_at = NOW(),
                rejection_reason = $4,
                updated_at = NOW()
            WHERE id = $1
            "#,
        )
        .bind(uid)
        .bind(status)
        .bind(approver_uid)
        .bind(reason)
        .execute(&self.pool)
        .await
        .map_err(|e| format!("Failed to update expense: {}", e))?;

        if res.rows_affected() == 0 {
            return Err("Expense not found".to_string());
        }

        self.get_expense_by_id(id)
            .await
            .ok_or_else(|| "Expense not found".to_string())
    }

    async fn list_jobs(&self) -> Vec<JobPosting> {
        sqlx::query(
            r#"
            SELECT
                jp.id::text AS id,
                jp.title,
                jp.department_id::text AS department_id,
                d.name AS department_name,
                COALESCE(jp.location, '') AS location,
                COALESCE(jp.employment_type, '') AS employment_type,
                COALESCE(jp.experience_level, '') AS experience_level,
                COALESCE(jp.salary_range, '') AS salary_range,
                COALESCE(jp.description, '') AS description,
                COALESCE(jp.requirements, '') AS requirements,
                COALESCE(jp.status, 'open') AS status,
                COALESCE(COUNT(a.id), 0)::int4 AS applicants_count,
                jp.created_at
            FROM job_postings jp
            LEFT JOIN departments d ON d.id = jp.department_id
            LEFT JOIN applicants a ON a.job_id = jp.id
            GROUP BY jp.id, d.name
            ORDER BY jp.created_at DESC
            "#,
        )
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|r| JobPosting {
            id: r.try_get("id").unwrap_or_default(),
            title: r.try_get("title").unwrap_or_default(),
            department_id: r.try_get("department_id").ok().flatten(),
            department_name: r.try_get("department_name").ok().flatten(),
            location: r.try_get("location").unwrap_or_default(),
            employment_type: r.try_get("employment_type").unwrap_or_default(),
            experience_level: r.try_get("experience_level").unwrap_or_default(),
            salary_range: r.try_get("salary_range").unwrap_or_default(),
            description: r.try_get("description").unwrap_or_default(),
            requirements: r.try_get("requirements").unwrap_or_default(),
            status: r.try_get("status").unwrap_or_else(|_| "open".to_string()),
            applicants_count: r.try_get("applicants_count").unwrap_or(0),
            created_at: r
                .try_get::<Option<DateTime<Utc>>, _>("created_at")
                .ok()
                .flatten()
                .unwrap_or_else(Utc::now),
        })
        .collect()
    }

    async fn create_job(&self, job: JobPosting) -> Result<JobPosting, String> {
        let uid = parse_or_new_uuid(&job.id);
        let dept_uid = parse_opt_uuid(&job.department_id);

        sqlx::query(
            r#"
            INSERT INTO job_postings (
                id, title, department_id, location, employment_type, experience_level,
                salary_range, description, requirements, status, created_at, updated_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, NOW(), NOW())
            "#,
        )
        .bind(uid)
        .bind(&job.title)
        .bind(dept_uid)
        .bind(&job.location)
        .bind(&job.employment_type)
        .bind(&job.experience_level)
        .bind(&job.salary_range)
        .bind(&job.description)
        .bind(&job.requirements)
        .bind(&job.status)
        .execute(&self.pool)
        .await
        .map_err(|e| format!("Failed to create job posting: {}", e))?;

        let mut out = job;
        out.id = uid.to_string();
        Ok(out)
    }

    async fn list_applicants(&self, job_id: Option<&str>, stage: Option<&str>) -> Vec<Applicant> {
        let j_uid = job_id.and_then(parse_uuid);
        sqlx::query(
            r#"
            SELECT
                a.id::text AS id,
                a.job_id::text AS job_posting_id,
                jp.title AS job_title,
                a.full_name,
                a.email,
                COALESCE(a.phone, '') AS phone,
                a.resume_url,
                COALESCE(a.stage, 'applied') AS stage,
                COALESCE(a.rating, 0) AS rating,
                a.notes,
                a.created_at
            FROM applicants a
            LEFT JOIN job_postings jp ON jp.id = a.job_id
            WHERE ($1::uuid IS NULL OR a.job_id = $1)
              AND ($2::text IS NULL OR a.stage = $2)
            ORDER BY a.created_at DESC
            "#,
        )
        .bind(j_uid)
        .bind(stage)
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|r| Applicant {
            id: r.try_get("id").unwrap_or_default(),
            job_posting_id: r.try_get("job_posting_id").unwrap_or_default(),
            job_title: r.try_get("job_title").ok().flatten(),
            full_name: r.try_get("full_name").unwrap_or_default(),
            email: r.try_get("email").unwrap_or_default(),
            phone: r.try_get("phone").unwrap_or_default(),
            resume_url: r.try_get("resume_url").ok().flatten(),
            stage: r.try_get("stage").unwrap_or_else(|_| "applied".to_string()),
            rating: r.try_get("rating").unwrap_or(0),
            notes: r.try_get("notes").ok().flatten(),
            created_at: r
                .try_get::<Option<DateTime<Utc>>, _>("created_at")
                .ok()
                .flatten()
                .unwrap_or_else(Utc::now),
        })
        .collect()
    }

    async fn create_applicant(&self, app: Applicant) -> Result<Applicant, String> {
        let uid = parse_or_new_uuid(&app.id);
        let job_uid =
            parse_uuid(&app.job_posting_id).ok_or_else(|| "Invalid job posting ID".to_string())?;

        sqlx::query(
            r#"
            INSERT INTO applicants (
                id, job_id, full_name, email, phone, resume_url, stage, rating, notes, created_at, updated_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, NOW(), NOW())
            "#,
        )
        .bind(uid)
        .bind(job_uid)
        .bind(&app.full_name)
        .bind(&app.email)
        .bind(&app.phone)
        .bind(&app.resume_url)
        .bind(&app.stage)
        .bind(app.rating)
        .bind(&app.notes)
        .execute(&self.pool)
        .await
        .map_err(|e| format!("Failed to create applicant: {}", e))?;

        let mut out = app;
        out.id = uid.to_string();
        Ok(out)
    }

    async fn update_applicant_stage(&self, id: &str, stage: &str) -> Result<Applicant, String> {
        let uid = parse_uuid(id).ok_or_else(|| "Invalid applicant ID".to_string())?;
        let res = sqlx::query(
            "UPDATE applicants SET stage = $2, updated_at = NOW() WHERE id = $1",
        )
        .bind(uid)
        .bind(stage)
        .execute(&self.pool)
        .await
        .map_err(|e| format!("Failed to update applicant stage: {}", e))?;

        if res.rows_affected() == 0 {
            return Err("Applicant not found".to_string());
        }

        self.list_applicants(None, None)
            .await
            .into_iter()
            .find(|a| a.id == id)
            .ok_or_else(|| "Applicant not found".to_string())
    }

    async fn list_cycles(&self) -> Vec<PerformanceCycle> {
        sqlx::query(
            r#"
            SELECT
                id::text AS id,
                title AS name,
                year,
                quarter,
                start_date::text AS start_date,
                end_date::text AS end_date,
                COALESCE(status, 'active') AS status,
                created_at
            FROM performance_cycles
            ORDER BY year DESC, start_date DESC
            "#,
        )
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|r| {
            let q_str: String = r.try_get("quarter").unwrap_or_else(|_| "Q1".to_string());
            PerformanceCycle {
                id: r.try_get("id").unwrap_or_default(),
                name: r.try_get("name").unwrap_or_default(),
                year: r.try_get("year").unwrap_or(2026),
                quarter: parse_quarter(&q_str),
                start_date: r.try_get("start_date").unwrap_or_default(),
                end_date: r.try_get("end_date").unwrap_or_default(),
                status: r.try_get("status").unwrap_or_else(|_| "active".to_string()),
                created_at: r
                    .try_get::<Option<DateTime<Utc>>, _>("created_at")
                    .ok()
                    .flatten()
                    .unwrap_or_else(Utc::now),
            }
        })
        .collect()
    }

    async fn list_goals(
        &self,
        employee_id: Option<&str>,
        cycle_id: Option<&str>,
    ) -> Vec<PerformanceGoal> {
        let e_uid = employee_id.and_then(parse_uuid);
        let c_uid = cycle_id.and_then(parse_uuid);

        sqlx::query(
            r#"
            SELECT
                id::text AS id,
                employee_id::text AS employee_id,
                cycle_id::text AS cycle_id,
                title,
                COALESCE(description, '') AS description,
                COALESCE(category, 'okr') AS category,
                COALESCE(weight, 0) AS weight,
                COALESCE(target_value, 100)::float8 AS target_value,
                COALESCE(current_value, 0)::float8 AS current_value,
                COALESCE(metric_type, '%') AS metric_unit,
                COALESCE(status, 'in_progress') AS status,
                created_at,
                updated_at
            FROM performance_goals
            WHERE ($1::uuid IS NULL OR employee_id = $1)
              AND ($2::uuid IS NULL OR cycle_id = $2)
            ORDER BY created_at DESC
            "#,
        )
        .bind(e_uid)
        .bind(c_uid)
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|r| PerformanceGoal {
            id: r.try_get("id").unwrap_or_default(),
            employee_id: r.try_get("employee_id").unwrap_or_default(),
            cycle_id: r.try_get("cycle_id").unwrap_or_default(),
            title: r.try_get("title").unwrap_or_default(),
            description: r.try_get("description").unwrap_or_default(),
            category: r.try_get("category").unwrap_or_default(),
            weight: r.try_get("weight").unwrap_or(0),
            target_value: r.try_get("target_value").unwrap_or(100.0),
            current_value: r.try_get("current_value").unwrap_or(0.0),
            metric_unit: r.try_get("metric_unit").unwrap_or_else(|_| "%".to_string()),
            status: r
                .try_get("status")
                .unwrap_or_else(|_| "in_progress".to_string()),
            created_at: r
                .try_get::<Option<DateTime<Utc>>, _>("created_at")
                .ok()
                .flatten()
                .unwrap_or_else(Utc::now),
            updated_at: r
                .try_get::<Option<DateTime<Utc>>, _>("updated_at")
                .ok()
                .flatten()
                .unwrap_or_else(Utc::now),
        })
        .collect()
    }

    async fn create_goal(&self, goal: PerformanceGoal) -> Result<PerformanceGoal, String> {
        let uid = parse_or_new_uuid(&goal.id);
        let emp_uid =
            parse_uuid(&goal.employee_id).ok_or_else(|| "Invalid employee ID".to_string())?;
        let cyc_uid =
            parse_uuid(&goal.cycle_id).ok_or_else(|| "Invalid cycle ID".to_string())?;

        sqlx::query(
            r#"
            INSERT INTO performance_goals (
                id, cycle_id, employee_id, title, description, category,
                metric_type, target_value, current_value, weight, status, created_at, updated_at
            )
            VALUES (
                $1, $2, $3, $4, $5, $6,
                $7, $8::float8::numeric, $9::float8::numeric, $10, $11, NOW(), NOW()
            )
            "#,
        )
        .bind(uid)
        .bind(cyc_uid)
        .bind(emp_uid)
        .bind(&goal.title)
        .bind(&goal.description)
        .bind(&goal.category)
        .bind(&goal.metric_unit)
        .bind(goal.target_value)
        .bind(goal.current_value)
        .bind(goal.weight)
        .bind(&goal.status)
        .execute(&self.pool)
        .await
        .map_err(|e| format!("Failed to create performance goal: {}", e))?;

        let mut out = goal;
        out.id = uid.to_string();
        Ok(out)
    }

    async fn update_goal(
        &self,
        id: &str,
        goal: PerformanceGoal,
    ) -> Result<PerformanceGoal, String> {
        let uid = parse_uuid(id).ok_or_else(|| "Invalid goal ID".to_string())?;
        let res = sqlx::query(
            r#"
            UPDATE performance_goals SET
                title = $2,
                description = $3,
                category = $4,
                metric_type = $5,
                target_value = $6::float8::numeric,
                current_value = $7::float8::numeric,
                weight = $8,
                status = $9,
                updated_at = NOW()
            WHERE id = $1
            "#,
        )
        .bind(uid)
        .bind(&goal.title)
        .bind(&goal.description)
        .bind(&goal.category)
        .bind(&goal.metric_unit)
        .bind(goal.target_value)
        .bind(goal.current_value)
        .bind(goal.weight)
        .bind(&goal.status)
        .execute(&self.pool)
        .await
        .map_err(|e| format!("Failed to update performance goal: {}", e))?;

        if res.rows_affected() == 0 {
            return Err("Performance goal not found".to_string());
        }

        let mut out = goal;
        out.id = id.to_string();
        out.updated_at = Utc::now();
        Ok(out)
    }

    async fn log_action(&self, log: AuditLog) {
        let uid = parse_or_new_uuid(&log.id);
        let user_uid = parse_uuid(&log.user_id);
        let _ = sqlx::query(
            r#"
            INSERT INTO audit_logs (id, user_id, action, entity, entity_id, details, ip_address, created_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, NOW())
            "#,
        )
        .bind(uid)
        .bind(user_uid)
        .bind(&log.action)
        .bind(&log.entity)
        .bind(&log.entity_id)
        .bind(&log.details)
        .bind(&log.ip_address)
        .execute(&self.pool)
        .await;
    }

    async fn list_audit_logs(&self, limit: usize) -> Vec<AuditLog> {
        sqlx::query(
            r#"
            SELECT
                al.id::text AS id,
                COALESCE(al.user_id::text, '') AS user_id,
                e.full_name AS user_name,
                al.action,
                al.entity,
                COALESCE(al.entity_id, '') AS entity_id,
                COALESCE(al.details, '{}'::jsonb) AS details,
                al.ip_address,
                al.created_at
            FROM audit_logs al
            LEFT JOIN employees e ON e.id = al.user_id
            ORDER BY al.created_at DESC
            LIMIT $1
            "#,
        )
        .bind(limit as i64)
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|r| AuditLog {
            id: r.try_get("id").unwrap_or_default(),
            user_id: r.try_get("user_id").unwrap_or_default(),
            user_name: r.try_get("user_name").ok().flatten(),
            action: r.try_get("action").unwrap_or_default(),
            entity: r.try_get("entity").unwrap_or_default(),
            entity_id: r.try_get("entity_id").unwrap_or_default(),
            details: r
                .try_get("details")
                .unwrap_or_else(|_| serde_json::json!({})),
            ip_address: r.try_get("ip_address").ok().flatten(),
            created_at: r
                .try_get::<Option<DateTime<Utc>>, _>("created_at")
                .ok()
                .flatten()
                .unwrap_or_else(Utc::now),
        })
        .collect()
    }

    async fn get_dashboard_telemetry(&self) -> DashboardTelemetry {
        let today = Utc::now().format("%Y-%m-%d").to_string();

        let total_employees: i32 = sqlx::query_scalar("SELECT COUNT(*)::int4 FROM employees")
            .fetch_one(&self.pool)
            .await
            .unwrap_or(0);

        let active_today: i32 =
            sqlx::query_scalar("SELECT COUNT(*)::int4 FROM attendance WHERE date = $1::date")
                .bind(&today)
                .fetch_one(&self.pool)
                .await
                .unwrap_or(0);

        let on_leave_today: i32 = sqlx::query_scalar(
            "SELECT COUNT(*)::int4 FROM leave_requests WHERE status = 'approved' AND start_date <= $1::date AND end_date >= $1::date",
        )
        .bind(&today)
        .fetch_one(&self.pool)
        .await
        .unwrap_or(0);

        let pending_leave_requests: i32 =
            sqlx::query_scalar("SELECT COUNT(*)::int4 FROM leave_requests WHERE status = 'pending'")
                .fetch_one(&self.pool)
                .await
                .unwrap_or(0);

        let pending_expenses: i32 =
            sqlx::query_scalar("SELECT COUNT(*)::int4 FROM expenses WHERE status = 'pending'")
                .fetch_one(&self.pool)
                .await
                .unwrap_or(0);

        let monthly_payroll_total: f64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(basic_salary + COALESCE(housing_allowance,0) + COALESCE(transport_allowance,0) + COALESCE(meal_allowance,0)), 0)::float8 FROM salary_structures",
        )
        .fetch_one(&self.pool)
        .await
        .unwrap_or(0.0);

        let open_jobs: i32 =
            sqlx::query_scalar("SELECT COUNT(*)::int4 FROM job_postings WHERE status = 'open'")
                .fetch_one(&self.pool)
                .await
                .unwrap_or(0);

        let active_applicants: i32 = sqlx::query_scalar(
            "SELECT COUNT(*)::int4 FROM applicants WHERE stage NOT IN ('hired', 'rejected')",
        )
        .fetch_one(&self.pool)
        .await
        .unwrap_or(0);

        let attendance_rate = if total_employees > 0 {
            ((active_today as f64 / total_employees as f64) * 100.0).min(100.0)
        } else {
            0.0
        };

        DashboardTelemetry {
            total_employees,
            active_today,
            on_leave_today,
            pending_leave_requests,
            pending_expenses,
            monthly_payroll_total,
            attendance_rate,
            open_jobs,
            active_applicants,
        }
    }

    async fn reset_sandbox(&self, _sandbox_id: &str) -> Result<(), String> {
        Err("Cannot reset sandbox on primary PostgreSQL store".to_string())
    }

    async fn list_wfh_requests(
        &self,
        employee_id: Option<&str>,
        status: Option<&str>,
    ) -> Vec<WfhRequest> {
        let emp_uid = employee_id.and_then(parse_uuid);
        sqlx::query(
            r#"
            SELECT
                w.id::text AS id,
                w.employee_id::text AS employee_id,
                e.full_name AS employee_name,
                w.date::text AS date,
                w.reason,
                w.status,
                w.approver_id::text AS approver_id,
                ap.full_name AS approver_name,
                w.approved_at,
                w.rejection_reason,
                w.created_at
            FROM wfh_requests w
            LEFT JOIN employees e ON e.id = w.employee_id
            LEFT JOIN employees ap ON ap.id = w.approver_id
            WHERE ($1::uuid IS NULL OR w.employee_id = $1)
              AND ($2::text IS NULL OR w.status = $2)
            ORDER BY w.created_at DESC
            "#,
        )
        .bind(emp_uid)
        .bind(status)
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|r| WfhRequest {
            id: r.try_get("id").unwrap_or_default(),
            employee_id: r.try_get("employee_id").unwrap_or_default(),
            employee_name: r.try_get("employee_name").ok().flatten(),
            date: r.try_get("date").unwrap_or_default(),
            reason: r.try_get("reason").unwrap_or_default(),
            status: r.try_get("status").unwrap_or_else(|_| "pending".to_string()),
            approver_id: r.try_get("approver_id").ok().flatten(),
            approver_name: r.try_get("approver_name").ok().flatten(),
            approved_at: r.try_get("approved_at").ok().flatten(),
            rejection_reason: r.try_get("rejection_reason").ok().flatten(),
            created_at: r
                .try_get::<Option<DateTime<Utc>>, _>("created_at")
                .ok()
                .flatten()
                .unwrap_or_else(Utc::now),
        })
        .collect()
    }

    async fn create_wfh_request(&self, req: WfhRequest) -> Result<WfhRequest, String> {
        let uid = parse_or_new_uuid(&req.id);
        let emp_uid =
            parse_uuid(&req.employee_id).ok_or_else(|| "Invalid employee ID".to_string())?;

        sqlx::query(
            r#"
            INSERT INTO wfh_requests (id, employee_id, date, reason, status, created_at, updated_at)
            VALUES ($1, $2, $3::date, $4, 'pending', NOW(), NOW())
            "#,
        )
        .bind(uid)
        .bind(emp_uid)
        .bind(&req.date)
        .bind(&req.reason)
        .execute(&self.pool)
        .await
        .map_err(|e| format!("Failed to create WFH request: {}", e))?;

        let mut out = req;
        out.id = uid.to_string();
        out.status = "pending".to_string();
        Ok(out)
    }

    async fn update_wfh_request_status(
        &self,
        id: &str,
        status: &str,
        approver_id: &str,
        reason: Option<&str>,
    ) -> Result<WfhRequest, String> {
        let uid = parse_uuid(id).ok_or_else(|| "Invalid WFH request ID".to_string())?;
        let approver_uid = parse_uuid(approver_id);

        let res = sqlx::query(
            r#"
            UPDATE wfh_requests
            SET status = $2, approver_id = $3, approved_at = NOW(), rejection_reason = $4, updated_at = NOW()
            WHERE id = $1
            "#,
        )
        .bind(uid)
        .bind(status)
        .bind(approver_uid)
        .bind(reason)
        .execute(&self.pool)
        .await
        .map_err(|e| format!("Failed to update WFH request: {}", e))?;

        if res.rows_affected() == 0 {
            return Err("WFH request not found".to_string());
        }

        self.list_wfh_requests(None, None)
            .await
            .into_iter()
            .find(|w| w.id == id)
            .ok_or_else(|| "WFH request not found".to_string())
    }

    async fn list_overtime_requests(
        &self,
        employee_id: Option<&str>,
        status: Option<&str>,
    ) -> Vec<OvertimeRequest> {
        let emp_uid = employee_id.and_then(parse_uuid);
        sqlx::query(
            r#"
            SELECT
                o.id::text AS id,
                o.employee_id::text AS employee_id,
                e.full_name AS employee_name,
                o.date::text AS date,
                o.start_time,
                o.end_time,
                o.hours::float8 AS hours,
                o.reason,
                o.status,
                o.approver_id::text AS approver_id,
                ap.full_name AS approver_name,
                o.approved_at,
                o.rejection_reason,
                o.created_at
            FROM overtime_requests o
            LEFT JOIN employees e ON e.id = o.employee_id
            LEFT JOIN employees ap ON ap.id = o.approver_id
            WHERE ($1::uuid IS NULL OR o.employee_id = $1)
              AND ($2::text IS NULL OR o.status = $2)
            ORDER BY o.created_at DESC
            "#,
        )
        .bind(emp_uid)
        .bind(status)
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|r| OvertimeRequest {
            id: r.try_get("id").unwrap_or_default(),
            employee_id: r.try_get("employee_id").unwrap_or_default(),
            employee_name: r.try_get("employee_name").ok().flatten(),
            date: r.try_get("date").unwrap_or_default(),
            start_time: r.try_get("start_time").unwrap_or_default(),
            end_time: r.try_get("end_time").unwrap_or_default(),
            hours: r.try_get("hours").unwrap_or(0.0),
            reason: r.try_get("reason").unwrap_or_default(),
            status: r.try_get("status").unwrap_or_else(|_| "pending".to_string()),
            approver_id: r.try_get("approver_id").ok().flatten(),
            approver_name: r.try_get("approver_name").ok().flatten(),
            approved_at: r.try_get("approved_at").ok().flatten(),
            rejection_reason: r.try_get("rejection_reason").ok().flatten(),
            created_at: r
                .try_get::<Option<DateTime<Utc>>, _>("created_at")
                .ok()
                .flatten()
                .unwrap_or_else(Utc::now),
        })
        .collect()
    }

    async fn create_overtime_request(
        &self,
        req: OvertimeRequest,
    ) -> Result<OvertimeRequest, String> {
        let uid = parse_or_new_uuid(&req.id);
        let emp_uid =
            parse_uuid(&req.employee_id).ok_or_else(|| "Invalid employee ID".to_string())?;

        sqlx::query(
            r#"
            INSERT INTO overtime_requests (
                id, employee_id, date, start_time, end_time, hours, reason, status, created_at, updated_at
            )
            VALUES ($1, $2, $3::date, $4, $5, $6::float8::numeric, $7, 'pending', NOW(), NOW())
            "#,
        )
        .bind(uid)
        .bind(emp_uid)
        .bind(&req.date)
        .bind(&req.start_time)
        .bind(&req.end_time)
        .bind(req.hours)
        .bind(&req.reason)
        .execute(&self.pool)
        .await
        .map_err(|e| format!("Failed to create overtime request: {}", e))?;

        let mut out = req;
        out.id = uid.to_string();
        out.status = "pending".to_string();
        Ok(out)
    }

    async fn update_overtime_request_status(
        &self,
        id: &str,
        status: &str,
        approver_id: &str,
        reason: Option<&str>,
    ) -> Result<OvertimeRequest, String> {
        let uid = parse_uuid(id).ok_or_else(|| "Invalid overtime request ID".to_string())?;
        let approver_uid = parse_uuid(approver_id);

        let res = sqlx::query(
            r#"
            UPDATE overtime_requests
            SET status = $2, approver_id = $3, approved_at = NOW(), rejection_reason = $4, updated_at = NOW()
            WHERE id = $1
            "#,
        )
        .bind(uid)
        .bind(status)
        .bind(approver_uid)
        .bind(reason)
        .execute(&self.pool)
        .await
        .map_err(|e| format!("Failed to update overtime request: {}", e))?;

        if res.rows_affected() == 0 {
            return Err("Overtime request not found".to_string());
        }

        self.list_overtime_requests(None, None)
            .await
            .into_iter()
            .find(|o| o.id == id)
            .ok_or_else(|| "Overtime request not found".to_string())
    }

    async fn list_salary_advances(
        &self,
        employee_id: Option<&str>,
        status: Option<&str>,
    ) -> Vec<SalaryAdvance> {
        let emp_uid = employee_id.and_then(parse_uuid);
        sqlx::query(
            r#"
            SELECT
                sa.id::text AS id,
                sa.employee_id::text AS employee_id,
                e.full_name AS employee_name,
                sa.amount::float8 AS amount,
                sa.reason,
                sa.repayment_months,
                sa.status,
                sa.approver_id::text AS approver_id,
                ap.full_name AS approver_name,
                sa.approved_at,
                sa.rejection_reason,
                sa.created_at
            FROM salary_advances sa
            LEFT JOIN employees e ON e.id = sa.employee_id
            LEFT JOIN employees ap ON ap.id = sa.approver_id
            WHERE ($1::uuid IS NULL OR sa.employee_id = $1)
              AND ($2::text IS NULL OR sa.status = $2)
            ORDER BY sa.created_at DESC
            "#,
        )
        .bind(emp_uid)
        .bind(status)
        .fetch_all(&self.pool)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|r| SalaryAdvance {
            id: r.try_get("id").unwrap_or_default(),
            employee_id: r.try_get("employee_id").unwrap_or_default(),
            employee_name: r.try_get("employee_name").ok().flatten(),
            amount: r.try_get("amount").unwrap_or(0.0),
            reason: r.try_get("reason").unwrap_or_default(),
            repayment_months: r.try_get("repayment_months").unwrap_or(1),
            status: r.try_get("status").unwrap_or_else(|_| "pending".to_string()),
            approver_id: r.try_get("approver_id").ok().flatten(),
            approver_name: r.try_get("approver_name").ok().flatten(),
            approved_at: r.try_get("approved_at").ok().flatten(),
            rejection_reason: r.try_get("rejection_reason").ok().flatten(),
            created_at: r
                .try_get::<Option<DateTime<Utc>>, _>("created_at")
                .ok()
                .flatten()
                .unwrap_or_else(Utc::now),
        })
        .collect()
    }

    async fn create_salary_advance(&self, req: SalaryAdvance) -> Result<SalaryAdvance, String> {
        let uid = parse_or_new_uuid(&req.id);
        let emp_uid =
            parse_uuid(&req.employee_id).ok_or_else(|| "Invalid employee ID".to_string())?;

        sqlx::query(
            r#"
            INSERT INTO salary_advances (
                id, employee_id, amount, reason, repayment_months, status, created_at, updated_at
            )
            VALUES ($1, $2, $3::float8::numeric, $4, $5, 'pending', NOW(), NOW())
            "#,
        )
        .bind(uid)
        .bind(emp_uid)
        .bind(req.amount)
        .bind(&req.reason)
        .bind(req.repayment_months.max(1))
        .execute(&self.pool)
        .await
        .map_err(|e| format!("Failed to create salary advance: {}", e))?;

        let mut out = req;
        out.id = uid.to_string();
        out.status = "pending".to_string();
        Ok(out)
    }

    async fn update_salary_advance_status(
        &self,
        id: &str,
        status: &str,
        approver_id: &str,
        reason: Option<&str>,
    ) -> Result<SalaryAdvance, String> {
        let uid = parse_uuid(id).ok_or_else(|| "Invalid salary advance ID".to_string())?;
        let approver_uid = parse_uuid(approver_id);

        let res = sqlx::query(
            r#"
            UPDATE salary_advances
            SET status = $2, approver_id = $3, approved_at = NOW(), rejection_reason = $4, updated_at = NOW()
            WHERE id = $1
            "#,
        )
        .bind(uid)
        .bind(status)
        .bind(approver_uid)
        .bind(reason)
        .execute(&self.pool)
        .await
        .map_err(|e| format!("Failed to update salary advance: {}", e))?;

        if res.rows_affected() == 0 {
            return Err("Salary advance not found".to_string());
        }

        self.list_salary_advances(None, None)
            .await
            .into_iter()
            .find(|s| s.id == id)
            .ok_or_else(|| "Salary advance not found".to_string())
    }
}
