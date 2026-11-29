use crate::models::Claims;
use axum::{
    extract::FromRequestParts,
    http::{header, request::Parts, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use jsonwebtoken::{decode, DecodingKey, Validation};
use serde_json::json;

tokio::task_local! {
    pub static CURRENT_SANDBOX_ID: Option<String>;
}

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct AuthUser {
    pub id: String,
    pub email: String,
    pub name: String,
    pub role: String,
    pub env: Option<String>,
    pub sandbox_id: Option<String>,
}

impl<S> FromRequestParts<S> for AuthUser
where
    S: Send + Sync,
{
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let auth_header = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok());

        let token = match auth_header.and_then(|h| h.strip_prefix("Bearer ")) {
            Some(t) => t,
            None => {
                return Err((
                    StatusCode::UNAUTHORIZED,
                    Json(json!({ "error": "Missing or invalid authorization token" })),
                )
                    .into_response());
            }
        };

        let secret = std::env::var("JWT_SECRET")
            .unwrap_or_else(|_| "hrms-secret-key-for-ethereal-ui".to_string());

        let token_data = match decode::<Claims>(
            token,
            &DecodingKey::from_secret(secret.as_bytes()),
            &Validation::default(),
        ) {
            Ok(data) => data,
            Err(_) => {
                return Err((
                    StatusCode::UNAUTHORIZED,
                    Json(json!({ "error": "Invalid or expired authorization token" })),
                )
                    .into_response());
            }
        };

        Ok(AuthUser {
            id: token_data.claims.sub,
            email: token_data.claims.email,
            name: token_data.claims.name,
            role: token_data.claims.role,
            env: token_data.claims.env,
            sandbox_id: token_data.claims.sandbox_id,
        })
    }
}

#[derive(Clone, Debug)]
pub struct OptionalAuthUser(pub Option<AuthUser>);

impl<S> FromRequestParts<S> for OptionalAuthUser
where
    S: Send + Sync,
{
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        match AuthUser::from_request_parts(parts, state).await {
            Ok(user) => Ok(OptionalAuthUser(Some(user))),
            Err(_) => Ok(OptionalAuthUser(None)),
        }
    }
}

pub async fn sandbox_context_middleware(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let mut detected_sandbox_id = None;

    // 1. Check custom header X-Sandbox-Id
    if let Some(sbx_header) = req
        .headers()
        .get("X-Sandbox-Id")
        .and_then(|v| v.to_str().ok())
    {
        detected_sandbox_id = Some(sbx_header.to_string());
    }

    // 2. Check Authorization Bearer token claims
    if detected_sandbox_id.is_none() {
        if let Some(token) = req
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|h| h.strip_prefix("Bearer "))
        {
            let secret = std::env::var("JWT_SECRET")
                .unwrap_or_else(|_| "hrms-secret-key-for-ethereal-ui".to_string());
            if let Ok(token_data) = decode::<Claims>(
                token,
                &DecodingKey::from_secret(secret.as_bytes()),
                &Validation::default(),
            ) {
                if let Some(sbx_id) = token_data.claims.sandbox_id {
                    detected_sandbox_id = Some(sbx_id);
                }
            }
        }
    }

    // 3. Fallback for /sandbox path
    let path = req.uri().path();
    if detected_sandbox_id.is_none() && path.contains("/sandbox") {
        detected_sandbox_id = Some("sbx_default_guest".to_string());
    }

    CURRENT_SANDBOX_ID
        .scope(detected_sandbox_id, next.run(req))
        .await
}

#[allow(clippy::result_large_err)]
pub fn check_roles(user: &AuthUser, allowed_roles: &[&str]) -> Result<(), Response> {
    if allowed_roles.contains(&user.role.as_str()) {
        Ok(())
    } else {
        Err((
            StatusCode::FORBIDDEN,
            Json(json!({
                "success": false,
                "error": "Akses Ditolak: Peran akun Anda tidak memiliki izin untuk tindakan ini."
            })),
        )
            .into_response())
    }
}
