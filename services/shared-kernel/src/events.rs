use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub const TOPIC_HR_EMPLOYEE_EVENTS: &str = "hr.employee.events";
pub const TOPIC_AUDIT_EVENTS: &str = "audit.events";

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct EmployeeSyncPayload {
    pub id: String,
    pub employee_code: String,
    pub email: String,
    pub full_name: String,
    pub role: String,
    pub department_id: Option<String>,
    pub department_name: Option<String>,
    pub job_title_id: Option<String>,
    pub job_title: Option<String>,
    pub status: String,
    #[serde(default)]
    pub password_hash: Option<String>,
    #[serde(default)]
    pub basic_salary: Option<f64>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(tag = "event_type", content = "payload")]
pub enum EmployeeDomainEvent {
    #[serde(rename = "employee.created")]
    Created(EmployeeSyncPayload),
    #[serde(rename = "employee.updated")]
    Updated(EmployeeSyncPayload),
    #[serde(rename = "employee.deleted")]
    Deleted { id: String },
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AuditDomainEvent {
    pub id: String,
    pub service_name: String,
    pub actor_id: Option<String>,
    pub actor_name: Option<String>,
    pub action: String,
    pub entity_type: String,
    pub entity_id: Option<String>,
    pub details: Option<String>,
    pub created_at: DateTime<Utc>,
}
