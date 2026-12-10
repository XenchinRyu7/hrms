use axum::{
    extract::{Query, State},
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
    models::{ApiResponse, AuditLog, ClockInRequest},
    store::Store,
};

#[derive(Debug, Deserialize)]
pub struct ClockInPayload {
    pub location: Option<String>,
    pub work_location: Option<String>,
    pub notes: Option<String>,
    pub photo_url: Option<String>,
    pub wifi_ssid: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
}

#[derive(Debug, Deserialize)]
pub struct AttendanceQuery {
    pub employee_id: Option<String>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
}

pub async fn get_today(auth: AuthUser, State(store): State<Arc<dyn Store>>) -> impl IntoResponse {
    let today = store.get_today_attendance(&auth.id).await;
    (
        StatusCode::OK,
        Json(ApiResponse {
            success: true,
            data: Some(today),
            message: None,
        }),
    )
}

pub async fn clock_in(
    auth: AuthUser,
    headers: axum::http::HeaderMap,
    State(store): State<Arc<dyn Store>>,
    Json(payload): Json<ClockInPayload>,
) -> Response {
    let client_ip = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(',').next())
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "127.0.0.1".to_string());

    let work_location = payload
        .work_location
        .clone()
        .or_else(|| payload.location.clone());

    if work_location.as_deref().unwrap_or("office") == "office" {
        if let Ok(allowed) = std::env::var("OFFICE_ALLOWED_IPS") {
            let list: Vec<&str> = allowed
                .split(',')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect();
            if !list.is_empty() && !list.contains(&client_ip.as_str()) {
                return (
                    StatusCode::FORBIDDEN,
                    Json(ApiResponse::err(format!(
                        "IP Anda ({}) tidak terdaftar di jaringan WiFi/IP kantor.",
                        client_ip
                    ))),
                )
                    .into_response();
            }
        }
    }

    let req = ClockInRequest {
        work_location: work_location.clone(),
        notes: payload.notes.clone(),
        photo_url: payload.photo_url.clone(),
        wifi_ssid: payload.wifi_ssid.clone(),
        latitude: payload.latitude,
        longitude: payload.longitude,
    };

    match store.clock_in(&auth.id, req, Some(&client_ip)).await {
        Ok(att) => {
            store
                .log_action(AuditLog {
                    id: id::gen_id("aud"),
                    user_id: auth.id.clone(),
                    user_name: Some(auth.name.clone()),
                    action: "ATTENDANCE_CLOCK_IN".into(),
                    entity: "attendance".into(),
                    entity_id: att.id.clone(),
                    details: serde_json::json!({
                        "location": work_location,
                        "notes": payload.notes,
                        "wifi_ssid": payload.wifi_ssid,
                        "has_photo": payload.photo_url.is_some(),
                        "latitude": payload.latitude,
                        "longitude": payload.longitude,
                    }),
                    ip_address: Some(client_ip),
                    created_at: Utc::now(),
                })
                .await;

            (
                StatusCode::OK,
                Json(ApiResponse {
                    success: true,
                    data: Some(att),
                    message: Some("Clock-in recorded successfully".into()),
                }),
            )
                .into_response()
        }
        Err(err) => (StatusCode::BAD_REQUEST, Json(ApiResponse::err(err))).into_response(),
    }
}

pub async fn clock_out(auth: AuthUser, State(store): State<Arc<dyn Store>>) -> Response {
    match store.clock_out(&auth.id).await {
        Ok(att) => {
            store
                .log_action(AuditLog {
                    id: id::gen_id("aud"),
                    user_id: auth.id.clone(),
                    user_name: Some(auth.name.clone()),
                    action: "ATTENDANCE_CLOCK_OUT".into(),
                    entity: "attendance".into(),
                    entity_id: att.id.clone(),
                    details: serde_json::json!({}),
                    ip_address: Some("127.0.0.1".into()),
                    created_at: Utc::now(),
                })
                .await;

            (
                StatusCode::OK,
                Json(ApiResponse {
                    success: true,
                    data: Some(att),
                    message: Some("Clock-out recorded successfully".into()),
                }),
            )
                .into_response()
        }
        Err(err) => (StatusCode::BAD_REQUEST, Json(ApiResponse::err(err))).into_response(),
    }
}

pub async fn list_attendance(
    auth: AuthUser,
    State(store): State<Arc<dyn Store>>,
    Query(query): Query<AttendanceQuery>,
) -> impl IntoResponse {
    let emp_id = match auth.role.as_str() {
        "admin" | "hr_manager" | "manager" => query.employee_id.as_deref(),
        _ => Some(auth.id.as_str()),
    };

    let records = store
        .list_attendance(
            emp_id,
            query.start_date.as_deref(),
            query.end_date.as_deref(),
        )
        .await;

    (
        StatusCode::OK,
        Json(ApiResponse {
            success: true,
            data: Some(records),
            message: None,
        }),
    )
}
