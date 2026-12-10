use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use chrono::Utc;
use serde::Deserialize;
use std::sync::Arc;

use crate::{
    id,
    middleware::AuthUser,
    models::{
        ApiResponse, AuditLog, CreateOvertimeRequestInput, CreateSalaryAdvanceInput,
        CreateWfhRequestInput, OvertimeRequest, SalaryAdvance, UpdateApprovalStatusInput,
        WfhRequest,
    },
    store::Store,
};

#[derive(Debug, Deserialize)]
pub struct RequestFilterQuery {
    pub employee_id: Option<String>,
    pub status: Option<String>,
}

fn can_approve(role: &str) -> bool {
    matches!(role, "admin" | "hr_manager" | "manager")
}

// ---------- WFH REQUESTS ----------

pub async fn list_wfh_requests(
    auth: AuthUser,
    State(store): State<Arc<dyn Store>>,
    Query(query): Query<RequestFilterQuery>,
) -> impl IntoResponse {
    let emp_id = if can_approve(&auth.role) {
        query.employee_id.as_deref()
    } else {
        Some(auth.id.as_str())
    };
    let items = store
        .list_wfh_requests(emp_id, query.status.as_deref())
        .await;
    (StatusCode::OK, Json(ApiResponse::ok(items)))
}

pub async fn create_wfh_request(
    auth: AuthUser,
    State(store): State<Arc<dyn Store>>,
    Json(input): Json<CreateWfhRequestInput>,
) -> Response {
    if input.date.trim().is_empty() || input.reason.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::err("Date and reason are required")),
        )
            .into_response();
    }

    let req = WfhRequest {
        id: id::gen_id("wfh"),
        employee_id: auth.id.clone(),
        employee_name: Some(auth.name.clone()),
        date: input.date,
        reason: input.reason,
        status: "pending".to_string(),
        approver_id: None,
        approver_name: None,
        approved_at: None,
        rejection_reason: None,
        created_at: Utc::now(),
    };

    match store.create_wfh_request(req).await {
        Ok(created) => {
            store
                .log_action(AuditLog {
                    id: id::gen_id("aud"),
                    user_id: auth.id,
                    user_name: Some(auth.name),
                    action: "WFH_REQUEST_CREATE".into(),
                    entity: "wfh_requests".into(),
                    entity_id: created.id.clone(),
                    details: serde_json::json!({ "date": created.date }),
                    ip_address: None,
                    created_at: Utc::now(),
                })
                .await;
            (
                StatusCode::CREATED,
                Json(ApiResponse::ok_msg(created, "WFH request submitted")),
            )
                .into_response()
        }
        Err(e) => (StatusCode::BAD_REQUEST, Json(ApiResponse::err(e))).into_response(),
    }
}

pub async fn update_wfh_status(
    auth: AuthUser,
    State(store): State<Arc<dyn Store>>,
    Path(req_id): Path<String>,
    Json(input): Json<UpdateApprovalStatusInput>,
) -> Response {
    if !can_approve(&auth.role) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::err("Only managers or HR can approve WFH requests")),
        )
            .into_response();
    }

    match store
        .update_wfh_request_status(&req_id, &input.status, &auth.id, input.reason.as_deref())
        .await
    {
        Ok(updated) => (
            StatusCode::OK,
            Json(ApiResponse::ok_msg(updated, "WFH request status updated")),
        )
            .into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(ApiResponse::err(e))).into_response(),
    }
}

// ---------- OVERTIME REQUESTS ----------

pub async fn list_overtime_requests(
    auth: AuthUser,
    State(store): State<Arc<dyn Store>>,
    Query(query): Query<RequestFilterQuery>,
) -> impl IntoResponse {
    let emp_id = if can_approve(&auth.role) {
        query.employee_id.as_deref()
    } else {
        Some(auth.id.as_str())
    };
    let items = store
        .list_overtime_requests(emp_id, query.status.as_deref())
        .await;
    (StatusCode::OK, Json(ApiResponse::ok(items)))
}

pub async fn create_overtime_request(
    auth: AuthUser,
    State(store): State<Arc<dyn Store>>,
    Json(input): Json<CreateOvertimeRequestInput>,
) -> Response {
    if input.date.trim().is_empty() || input.hours <= 0.0 {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::err("Valid date and positive hours are required")),
        )
            .into_response();
    }

    let req = OvertimeRequest {
        id: id::gen_id("ot"),
        employee_id: auth.id.clone(),
        employee_name: Some(auth.name.clone()),
        date: input.date,
        start_time: input.start_time,
        end_time: input.end_time,
        hours: input.hours,
        reason: input.reason,
        status: "pending".to_string(),
        approver_id: None,
        approver_name: None,
        approved_at: None,
        rejection_reason: None,
        created_at: Utc::now(),
    };

    match store.create_overtime_request(req).await {
        Ok(created) => (
            StatusCode::CREATED,
            Json(ApiResponse::ok_msg(created, "Overtime request submitted")),
        )
            .into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(ApiResponse::err(e))).into_response(),
    }
}

pub async fn update_overtime_status(
    auth: AuthUser,
    State(store): State<Arc<dyn Store>>,
    Path(req_id): Path<String>,
    Json(input): Json<UpdateApprovalStatusInput>,
) -> Response {
    if !can_approve(&auth.role) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::err("Only managers or HR can approve overtime requests")),
        )
            .into_response();
    }

    match store
        .update_overtime_request_status(&req_id, &input.status, &auth.id, input.reason.as_deref())
        .await
    {
        Ok(updated) => (
            StatusCode::OK,
            Json(ApiResponse::ok_msg(updated, "Overtime request status updated")),
        )
            .into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(ApiResponse::err(e))).into_response(),
    }
}

// ---------- SALARY ADVANCES (KASBON) ----------

pub async fn list_salary_advances(
    auth: AuthUser,
    State(store): State<Arc<dyn Store>>,
    Query(query): Query<RequestFilterQuery>,
) -> impl IntoResponse {
    let emp_id = if can_approve(&auth.role) {
        query.employee_id.as_deref()
    } else {
        Some(auth.id.as_str())
    };
    let items = store
        .list_salary_advances(emp_id, query.status.as_deref())
        .await;
    (StatusCode::OK, Json(ApiResponse::ok(items)))
}

pub async fn create_salary_advance(
    auth: AuthUser,
    State(store): State<Arc<dyn Store>>,
    Json(input): Json<CreateSalaryAdvanceInput>,
) -> Response {
    if input.amount <= 0.0 || input.reason.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::err("Positive amount and reason are required")),
        )
            .into_response();
    }

    let req = SalaryAdvance {
        id: id::gen_id("adv"),
        employee_id: auth.id.clone(),
        employee_name: Some(auth.name.clone()),
        amount: input.amount,
        reason: input.reason,
        repayment_months: input.repayment_months.unwrap_or(1).max(1),
        status: "pending".to_string(),
        approver_id: None,
        approver_name: None,
        approved_at: None,
        rejection_reason: None,
        created_at: Utc::now(),
    };

    match store.create_salary_advance(req).await {
        Ok(created) => (
            StatusCode::CREATED,
            Json(ApiResponse::ok_msg(created, "Salary advance request submitted")),
        )
            .into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(ApiResponse::err(e))).into_response(),
    }
}

pub async fn update_salary_advance_status(
    auth: AuthUser,
    State(store): State<Arc<dyn Store>>,
    Path(req_id): Path<String>,
    Json(input): Json<UpdateApprovalStatusInput>,
) -> Response {
    if !can_approve(&auth.role) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::err("Only managers or HR can approve salary advances")),
        )
            .into_response();
    }

    match store
        .update_salary_advance_status(&req_id, &input.status, &auth.id, input.reason.as_deref())
        .await
    {
        Ok(updated) => (
            StatusCode::OK,
            Json(ApiResponse::ok_msg(updated, "Salary advance status updated")),
        )
            .into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(ApiResponse::err(e))).into_response(),
    }
}
