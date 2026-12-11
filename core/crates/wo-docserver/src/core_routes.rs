// Core service routes — liveness probe and WOPI discovery proxy.

use axum::extract::State;

use crate::{AppError, AppState};

/// GET /health
pub(crate) async fn health_handler() -> &'static str {
    "ok"
}

/// GET /hosting/discovery — proxy to the WOPI host's discovery endpoint.
///
/// The OCIS WOPI host provides this endpoint which lists all supported WOPI
/// actions and URL templates. We proxy through the docserver so that E2E
/// health checks (which target the docserver) still pass when OCIS is available.
pub(crate) async fn discovery_handler(
    State(state): State<AppState>,
) -> Result<(axum::http::StatusCode, axum::http::HeaderMap, String), AppError> {
    let discovery = state
        .wopi_client
        .get_discovery()
        .await
        .map_err(AppError::Wopi)?;
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        axum::http::header::CONTENT_TYPE,
        axum::http::HeaderValue::from_static("application/xml; charset=utf-8"),
    );
    Ok((axum::http::StatusCode::OK, headers, discovery))
}
