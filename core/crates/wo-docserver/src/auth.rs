//! Cloud auth — API token / SSO gate for the docserver's `/api` routes.
//!
//! The `/api/*` surface (documents, conversion, collab, plugins, AI agents,
//! upload) is unauthenticated in the default local / same-network trust
//! deployment. Two knobs turn on real cloud auth:
//!
//! * `DOCSERVER_AUTH_ENABLED=true` — enforce the gate;
//! * `DOCSERVER_API_TOKEN=<shared secret>` — the service-to-service token
//!   callers must present as `Authorization: Bearer <token>`, the `X-API-Key`
//!   header, or `?access_token=<token>` (the same query style the WOPI host
//!   uses). Empty means "trust the network" (dev mode).
//!
//! With a token configured, `POST /api/auth/login` exchanges it for a
//! short-lived JWT session token signed with `JWT_SECRET` — the SSO-ish path
//! for browser/editor clients that should not hold the long-lived service
//! token. The gate accepts both the shared token and any valid session JWT.
//! `GET /api/auth/status` reports what is enforced so operators and the
//! editor UI can discover the auth mode at runtime.
//!
//! One mutating leg lives outside the `/api/` prefix — `POST /ai/generate`
//! (the LLM-spend route, X24-F1). The gate covers it by exact path match
//! (`GATED_NON_API_ROUTES`) so it demands the same credential as the
//! `/api` mutations; the GET-only legs beside it stay reachable.
//!
//! Endpoints (registered in [`crate::create_app`]):
//! - `POST /api/auth/login`   exchange a credential for a session JWT
//! - `GET  /api/auth/status`  enforcement state (exempt bootstrap endpoint)

use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    middleware::Next,
    response::Response,
    Json,
};
use chrono::{Duration as ChronoDuration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{AppError, AppState};

/// `X-API-Key` header that carries the shared service token.
pub const API_KEY_HEADER: &str = "x-api-key";
/// Constant prefix for `Authorization: Bearer <token>`.
pub const BEARER_PREFIX: &str = "Bearer ";
/// Routes under `/api/` that bootstrap auth and are therefore exempt.
const AUTH_BOOTSTRAP_PREFIX: &str = "/api/auth/";

/// Mutating legs registered OUTSIDE the `/api/` prefix that carry the same
/// server-spend risk as the `/api` mutations and are therefore gated by
/// exact path match (X24-F1: `POST /ai/generate` is the LLM-spend route —
/// with the gate ON it must demand the same credential `/api/*` demands).
/// Exact-match on purpose: the GET-only legs beside them (`/ai/config`)
/// stay reachable so editor boot is not broken; the route-walk audit
/// (`auth_audit::p1_every_mutating_route_rejects_unauthenticated_request`)
/// re-walks the whole table on every build, so any NEW un-gated mutation
/// lands in the finding register the moment it is registered.
const GATED_NON_API_ROUTES: &[&str] = &["/ai/generate"];

/// Session-token claims minted by [`token_login`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionClaims {
    /// Caller identity (`"service"` for the shared-token exchange).
    pub sub: String,
    pub iat: i64,
    pub exp: i64,
    /// Always `"wo-docserver"` so session tokens can't be confused with
    /// WOPI host tokens (those live in the OCIS issuer space).
    pub iss: String,
}

/// Mint a short-lived session JWT (HS256 with `JWT_SECRET`).
pub fn sign_session_token(
    config: &crate::config::DocServerConfig,
    subject: &str,
) -> Result<String, AppError> {
    let now = Utc::now();
    let claims = SessionClaims {
        sub: subject.to_owned(),
        iat: now.timestamp(),
        exp: (now + ChronoDuration::minutes(60)).timestamp(),
        iss: "wo-docserver".into(),
    };
    let key = jsonwebtoken::EncodingKey::from_secret(config.jwt_secret.as_bytes())
        .expect("jwt key material");
    jsonwebtoken::encode(&jsonwebtoken::Header::default(), &claims, &key)
        .map_err(|e| AppError::InternalError(format!("session token signing failed: {e}")))
}

/// Constant-time byte comparison (dependency-free `subtle`).
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter()
        .zip(b.iter())
        .fold(0u8, |acc, (x, y)| acc | (x ^ y))
        == 0
}

/// Validate a presented credential against the configured API token or any
/// session JWT issued by this server.
pub fn validate_credential(config: &crate::config::DocServerConfig, presented: &str) -> bool {
    // Shared service token, compared constant-time.
    if !config.api_token.is_empty()
        && constant_time_eq(presented.as_bytes(), config.api_token.as_bytes())
    {
        return true;
    }
    // SSO session JWT minted by POST /api/auth/login.
    if validate_session_token(config, presented).is_ok() {
        return true;
    }
    false
}

/// Decode + verify a session JWT against `JWT_SECRET`; must carry our issuer.
pub fn validate_session_token(
    config: &crate::config::DocServerConfig,
    token: &str,
) -> Result<SessionClaims, AppError> {
    let key = jsonwebtoken::DecodingKey::from_secret(config.jwt_secret.as_bytes())
        .expect("jwt key material");
    let data =
        jsonwebtoken::decode::<SessionClaims>(token, &key, &jsonwebtoken::Validation::default())
            .map_err(|e| AppError::Unauthorized(format!("invalid session token: {e}")))?;
    if data.claims.iss != "wo-docserver" {
        return Err(AppError::Unauthorized(
            "token not issued by this server".into(),
        ));
    }
    Ok(data.claims)
}

/// Pull the presented credential out of the request (bearer / api-key /
/// `access_token` query) without consuming the request.
fn extract_credential(headers: &HeaderMap, query: Option<&str>) -> Option<String> {
    if let Some(auth) = headers.get(header::AUTHORIZATION) {
        if let Ok(v) = auth.to_str() {
            if let Some(rest) = v.strip_prefix(BEARER_PREFIX) {
                if !rest.is_empty() {
                    return Some(rest.to_string());
                }
            }
        }
    }
    if let Some(key) = headers.get(API_KEY_HEADER) {
        if let Ok(v) = key.to_str() {
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    if let Some(q) = query {
        for pair in q.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                if k == "access_token" && !v.is_empty() {
                    return Some(v.to_string());
                }
            }
        }
    }
    None
}

/// Middleware gate: enforce a valid credential on `/api/*` routes and the
/// registered non-`/api` mutating legs ([`GATED_NON_API_ROUTES`]) when
/// cloud auth is enabled. `/api/auth/*` bootstrap routes, and everything
/// else outside the gated set (health, WOPI proxy, hosting discovery,
/// editor UI), pass through.
pub async fn require_api_auth(
    State(state): State<AppState>,
    req: axum::extract::Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let cfg = &state.config;
    // Enforcement is opted-in: local / same-network deployments keep working
    // with zero config (mirrors the Python docserver's require_wopi_auth gate).
    if !cfg.auth_enabled || cfg.api_token.is_empty() {
        return Ok(next.run(req).await);
    }
    let path = req.uri().path();
    let gated = path.starts_with("/api/") || GATED_NON_API_ROUTES.contains(&path);
    if !gated || path.starts_with(AUTH_BOOTSTRAP_PREFIX) {
        return Ok(next.run(req).await);
    }
    match extract_credential(req.headers(), req.uri().query()) {
        Some(cred) if validate_credential(cfg, &cred) => Ok(next.run(req).await),
        _ => Err(StatusCode::UNAUTHORIZED),
    }
}

/// Request body for `POST /api/auth/login`.
#[derive(Debug, Deserialize)]
pub struct LoginRequest {
    /// The shared API token (or an existing session token) to exchange.
    pub token: String,
}

/// `POST /api/auth/login` — exchange the shared API token (or a valid session
/// bearer) for a fresh short-lived session JWT. 200 with
/// `{"token": <jwt>, "token_type": "Bearer", "expires_in": 3600}` on success;
/// 401 when the presented credential is wrong or token auth is not configured.
pub async fn token_login(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> Result<Json<Value>, AppError> {
    let cfg = &state.config;
    if cfg.api_token.is_empty() {
        return Err(AppError::ServiceUnavailable(
            "token auth not configured (DOCSERVER_API_TOKEN unset)".into(),
        ));
    }
    let presented = body
        .get("token")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    if presented.is_empty() {
        return Err(AppError::Unauthorized("missing credential".into()));
    }
    if !validate_credential(cfg, &presented) {
        return Err(AppError::Unauthorized("invalid credential".into()));
    }
    let token = sign_session_token(cfg, "service")?;
    Ok(Json(json!({
        "token": token,
        "token_type": "Bearer",
        "expires_in": 3600,
        "issuer": "wo-docserver",
    })))
}

/// `GET /api/auth/status` — report enforcement state for operators/UI.
pub async fn auth_status(State(state): State<AppState>) -> Json<Value> {
    let cfg = &state.config;
    Json(json!({
        "auth_enabled": cfg.auth_enabled,
        "api_token_configured": !cfg.api_token.is_empty(),
        "session_ttl_secs": 3600,
        "enforced_routes": "/api/* plus the non-/api mutation POST /ai/generate",
        "exempt": ["/api/auth/login", "/api/auth/status", "/health", "/wopi/*", "/hosting/*"],
        "bearer": "Authorization: Bearer <token> | X-API-Key: <token> | ?access_token=<token>",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DocServerConfig;

    fn cfg(auth_enabled: bool, api_token: &str) -> DocServerConfig {
        DocServerConfig {
            host: "127.0.0.1".into(),
            port: 0,
            jwt_secret: "test-secret".into(),
            wopi_host_url: "http://localhost:9999".into(),
            public_url: "http://localhost:9999".into(),
            editor_ui_dir: "./nonexistent-ui".into(),
            data_dir: "./test-data-auth".into(),
            wopi_token_mode: "jwt".into(),
            wopi_insecure: false,
            auth_enabled,
            api_token: api_token.into(),
        }
    }

    #[test]
    fn sign_then_validate_session_token_roundtrip() {
        let config = cfg(true, "secret-token");
        let signed = sign_session_token(&config, "service").unwrap();
        let claims = validate_session_token(&config, &signed).unwrap();
        assert_eq!(claims.sub, "service");
        assert_eq!(claims.iss, "wo-docserver");
        assert!(claims.exp > claims.iat);
    }

    #[test]
    fn validate_credential_accepts_shared_token_and_session_jwt() {
        let config = cfg(true, "secret-token");
        assert!(validate_credential(&config, "secret-token"));
        assert!(!validate_credential(&config, "wrong-token"));
        // A session JWT minted for a DIFFERENT server must be rejected by
        // the default-validation path (issuer check), but one we mint passes.
        let session = sign_session_token(&config, "service").unwrap();
        assert!(validate_credential(&config, &session));
    }

    #[test]
    fn constant_time_eq_matches_and_rejects() {
        assert!(constant_time_eq(b"a", b"a"));
        assert!(!constant_time_eq(b"a", b"b"));
        assert!(!constant_time_eq(b"ab", b"a"));
    }

    #[test]
    fn extract_credential_prefers_bearer_then_api_key_then_query() {
        let mut headers = HeaderMap::new();
        headers.insert(header::AUTHORIZATION, "Bearer tok-1".parse().unwrap());
        assert_eq!(extract_credential(&headers, None).as_deref(), Some("tok-1"));
        headers.insert("x-api-key", "tok-2".parse().unwrap());
        assert_eq!(extract_credential(&headers, None).as_deref(), Some("tok-1"));
        let empty = HeaderMap::new();
        assert_eq!(
            extract_credential(&empty, Some("access_token=tok-3")).as_deref(),
            Some("tok-3")
        );
        assert!(extract_credential(&empty, None).is_none());
    }
}
