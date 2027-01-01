// wo-docserver — World-Office Document Server library.
//
// Serves the React editor UI and proxies WOPI requests to OCIS.
//
// This file is the router shell only: it defines [`AppState`], the shared
// [`AppError`] type, and [`create_app`] (the route table). All request
// handlers live in their domain modules (`wopi`, `api_ext`, `core_routes`,
// `hosting`, `editor_serve`, `demo`, `ai`, `editor_docs`, `render`, …).

pub mod ai;
pub mod api_ext;
pub mod auth;
/// X24-AUDIT — the pinned security-property suite for the auth/WOPI surface.
/// Test-only (dev-dependency users like `tower::ServiceExt` live here); the
/// committed ledger it implements: docs/auth-wopi-security-properties.md.
#[cfg(test)]
mod auth_audit;
pub mod collab;
pub mod config;
pub mod core_routes;
pub mod demo;
pub mod docx_util;
pub mod editor_docs;
pub mod editor_serve;
pub mod hosting;
pub mod pdf_png;
pub mod plugins;
pub mod render;
pub mod static_files;
pub mod store;
pub mod wopi;
pub mod wopi_doc;

#[cfg(test)]
#[path = "wopi_tests.rs"]
mod tests;

use std::net::SocketAddr;
use std::sync::Arc;

use axum::{
    extract::{Path, State},
    response::{IntoResponse, Redirect},
    routing::{any, get, post, put},
    Router,
};
use metrics_exporter_prometheus::PrometheusBuilder;

use wo_x2t::ConversionRouter;
use wopi::WopiClient;

use api_ext::{conversion_convert, conversion_formats};
use core_routes::{discovery_handler, health_handler};
use demo::{demo_document_handler, demo_info_handler};
use editor_serve::{serve_dictionary, serve_editor_assets, serve_editor_index, serve_ui_fallback};
use hosting::hosting_wopi_handler;
use wopi::{
    wopi_check_file_info, wopi_file_lock, wopi_get_file, wopi_put_file, wopi_put_relative_file,
};

use crate::config::DocServerConfig;
use crate::store::DocStore;

/// Demo docx bytes for the render/editor modules (`crate::demo_document_bytes`).
pub(crate) use demo::demo_document_bytes;

#[derive(Clone)]
pub struct AppState {
    pub config: DocServerConfig,
    pub wopi_client: WopiClient,
    pub conversion_router: Arc<ConversionRouter>,
    /// Local document store (content + meta + versions + locks).
    pub store: DocStore,
    /// In-memory collaboration hub (ops log + presence per doc).
    pub collab: Arc<collab::CollabHub>,
    /// In-memory agent-run audit (E20).
    pub agent_runs: Arc<api_ext::AgentRunStore>,
    /// Cloud plugin store (installed bundles under `{data_dir}/plugins`).
    pub plugins: Arc<plugins::PluginStore>,
    /// WOPI-backed document sessions (minted doc_id -> OpenCloud session),
    /// so the editor's `/api/documents/{id}` contract round-trips to OCIS.
    pub wopi_docs: wopi_doc::WopiDocStore,
    /// In-memory WOPI lock registry backing the Lock/Unlock/RefreshLock
    /// endpoints on `/wopi/files/{id}` (this docserver is the lock authority).
    pub wopi_locks: wopi::WopiLockStore,
}

impl AppState {
    /// Build application state from configuration.
    pub fn new(config: DocServerConfig) -> Self {
        let wopi_client = WopiClient::new(
            config.wopi_host_url.clone(),
            config.public_url.clone(),
            config.wopi_insecure,
        );
        Self {
            store: DocStore::new(&config.data_dir),
            collab: Arc::new(collab::CollabHub::with_data_dir(&config.data_dir)),
            agent_runs: Arc::new(api_ext::AgentRunStore::new()),
            plugins: Arc::new(plugins::PluginStore::new(std::path::Path::new(
                &config.data_dir,
            ))),
            wopi_docs: wopi_doc::WopiDocStore::new(),
            wopi_locks: wopi::WopiLockStore::new(),
            config,
            wopi_client,
            conversion_router: {
                // G-RASTER: the docserver is the native conversion service;
                // register the pdfium-backed pdf→png pair on top of the
                // built-in registry so /api/conversion/formats lists it and
                // POST /api/conversion/convert serves a real PNG. The
                // pdfium runtime itself is vendored into this image by the
                // Dockerfile (PDFIUM_BINDINGS_LIBRARY_PATH) — a converter
                // that cannot dlopen pdfium in prod would be a fake.
                let mut router = ConversionRouter::new();
                router.register(pdf_png::PdfToPngConverter);
                Arc::new(router)
            },
        }
    }
}

// ── Error type ──────────────────────────────────────────────────────────

/// Top-level error type for document server handlers.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("Bad request: {0}")]
    BadRequest(String),
    #[error("Unauthorized: {0}")]
    Unauthorized(String),
    #[error("Forbidden: {0}")]
    Forbidden(String),
    #[error("Not found: {0}")]
    NotFound(String),
    #[error("Conversion error: {0}")]
    Conversion(String),
    #[error("Unprocessable: {0}")]
    Unprocessable(String),
    #[error("Internal error: {0}")]
    InternalError(String),
    #[error("Service unavailable: {0}")]
    ServiceUnavailable(String),
    #[error("WOPI proxy error: {0}")]
    Wopi(#[from] anyhow::Error),
}

impl IntoResponse for AppError {
    fn into_response(self) -> axum::response::Response {
        let (status, message) = match &self {
            AppError::BadRequest(msg) => (axum::http::StatusCode::BAD_REQUEST, msg.clone()),
            AppError::Unauthorized(msg) => (axum::http::StatusCode::UNAUTHORIZED, msg.clone()),
            AppError::Forbidden(msg) => (axum::http::StatusCode::FORBIDDEN, msg.clone()),
            AppError::NotFound(msg) => (axum::http::StatusCode::NOT_FOUND, msg.clone()),
            AppError::InternalError(msg) => {
                (axum::http::StatusCode::INTERNAL_SERVER_ERROR, msg.clone())
            }
            AppError::ServiceUnavailable(msg) => {
                (axum::http::StatusCode::SERVICE_UNAVAILABLE, msg.clone())
            }
            AppError::Conversion(msg) => {
                (axum::http::StatusCode::INTERNAL_SERVER_ERROR, msg.clone())
            }
            AppError::Unprocessable(msg) => {
                (axum::http::StatusCode::UNPROCESSABLE_ENTITY, msg.clone())
            }
            AppError::Wopi(e) => {
                tracing::error!("WOPI proxy error: {e}");
                (
                    axum::http::StatusCode::BAD_GATEWAY,
                    "Upstream WOPI host error".into(),
                )
            }
        };
        (status, message).into_response()
    }
}

/// Register the direct editor paths the frontend actually uses (vite base:
/// `/word/`): for every `$app` name this expands to the two route
/// registrations `/{app}/` and `/{app}/assets/{*asset_path}` plus the two
/// tiny closures that bake the app name into the shared cache-aware
/// `serve_editor_index` / `serve_editor_assets` pair. One expansion point
/// replaces the former ten handwritten `serve_{word,sheet,slide,diagram,pdf}_
/// {index,assets}` wrappers; adding an editor app is now a single literal.
macro_rules! editor_routes {
    ($router:expr $(, $app:literal)+ $(,)?) => {{
        let router = $router;
        $(
            let router = router
                .route(
                    concat!("/", $app, "/"),
                    get(|State(state): State<AppState>| async move {
                        serve_editor_index(Path($app.to_string()), axum::extract::State(state))
                            .await
                    }),
                )
                .route(
                    concat!("/", $app, "/assets/{*asset_path}"),
                    get(|Path(asset_path): Path<String>, headers: axum::http::HeaderMap, State(state): State<AppState>| async move {
                        serve_editor_assets(
                            Path(($app.to_string(), format!("assets/{asset_path}"))),
                            headers,
                            axum::extract::State(state),
                        )
                        .await
                    }),
                );
        )+
        router
    }};
}

fn init_metrics() {
    let metrics_addr: SocketAddr = "0.0.0.0:9091"
        .parse()
        .unwrap_or_else(|_| SocketAddr::from(([0, 0, 0, 0], 9091)));
    if let Err(e) = PrometheusBuilder::new()
        .with_http_listener(metrics_addr)
        .install()
    {
        tracing::warn!(
            "Failed to install Prometheus HTTP listener (metrics will be unavailable): {e}"
        );
    }
}

/// Build the application router.
pub fn create_app(config: DocServerConfig) -> Router {
    let state = AppState::new(config.clone());
    // State-applied fallback router for the flat vendored editor files
    // (word/editor.js, word/wo-bridge.js, …) — built before `state` is
    // consumed by the main router's with_state below.
    let ui_fallback = axum::Router::new()
        .fallback(serve_ui_fallback)
        .with_state(state.clone());

    // Initialize metrics
    init_metrics();

    let router = Router::new()
        .route("/health", get(health_handler))
        .route("/hosting/discovery", get(discovery_handler))
        .route("/hosting/wopi/{*path}", any(hosting_wopi_handler))
        .route(
            "/wopi/files/{file_id}",
            get(wopi_check_file_info).post(wopi_file_lock),
        )
        .route(
            "/wopi/files/{file_id}/contents",
            get(wopi_get_file).post(wopi_put_file),
        )
        .route(
            "/wopi/files/{file_id}/put_relative_file",
            post(wopi_put_relative_file),
        )
        .route("/api/conversion/convert", post(conversion_convert))
        .route("/api/conversion/formats", get(conversion_formats))
        // ── AI provider gateway (F-148..F-152) ────────────────────────
        .route("/ai/config", get(ai::ai_config))
        .route("/api/ai/tools", get(ai::ai_tools))
        .route("/ai/generate", post(ai::ai_generate))
        .route("/api/documents/{id}/ai/propose", post(ai::ai_propose))
        .route("/api/documents/{id}/ai/review", get(ai::ai_review))
        .route(
            "/api/documents/{id}/ai/review/reject",
            post(ai::ai_review_reject),
        )
        .route("/api/documents/{id}/html", get(editor_docs::document_html))
        // Page-render API (wo-docx-renderer): the external contract is
        // GET /api/documents/{id}/pages/{n}.png (1-based n) plus
        // GET /api/documents/{id}/pages/count. axum 0.8's router does not
        // support dynamic suffixes (`{n}.png`), so the page route is
        // registered as `/pages/{page}` and the handler strips a trailing
        // `.png` — both `/pages/3` and `/pages/3.png` resolve.
        .route("/api/documents/{id}/pages/count", get(render::page_count))
        .route("/api/documents/{id}/pages/{page}", get(render::page_png))
        .route("/api/documents/{id}/save", post(editor_docs::save_document))
        .route(
            "/api/documents/{id}/export",
            post(editor_docs::export_document),
        )
        .route(
            "/api/documents/{id}/versions",
            get(editor_docs::document_versions),
        )
        // ── Extended document API (ported from the Python docserver) ──
        .route("/api/documents/new", post(editor_docs::new_document))
        .route(
            "/api/documents/{id}/contents",
            get(editor_docs::document_contents),
        )
        .route(
            "/api/documents/{id}/contents",
            put(editor_docs::put_document_contents).post(editor_docs::put_document_contents),
        )
        .route("/api/documents/{id}/info", get(editor_docs::document_info))
        .route("/api/documents/{id}/user", get(editor_docs::document_user))
        .route(
            "/api/documents/{id}/token-refresh",
            post(editor_docs::refresh_wopi_token),
        )
        .route("/api/documents/{id}", get(editor_docs::document_meta))
        .route("/api/documents", get(editor_docs::document_list))
        .route(
            "/api/documents/{id}/versions/{ts}/content",
            get(editor_docs::version_content),
        )
        .route(
            "/api/documents/{id}/versions/{ts}/restore",
            post(editor_docs::restore_version),
        )
        .route(
            "/api/documents/{id}/import-docx",
            post(editor_docs::import_docx),
        )
        .route(
            "/api/documents/{id}/protect",
            get(editor_docs::document_protect_state).post(editor_docs::document_protect),
        )
        .route("/api/documents/{id}/lock", post(editor_docs::acquire_lock))
        .route(
            "/api/documents/{id}/unlock",
            post(editor_docs::release_lock),
        )
        // ── Cloud auth (API token / SSO gate) ──────────────────────────
        .route("/api/auth/login", post(auth::token_login))
        .route("/api/auth/status", get(auth::auth_status))
        .route("/api/plugins", get(plugins::list))
        .route("/api/plugins/install", post(plugins::install_bundle))
        .route("/api/plugins/{id}/enable", post(plugins::enable))
        .route("/api/plugins/{id}/disable", post(plugins::disable))
        .route("/api/plugins/{id}/asset/{*path}", get(plugins::asset))
        .route(
            "/api/plugins/{id}",
            axum::routing::delete(plugins::uninstall),
        )
        // upload (octet-stream, filename via query)
        .route("/api/upload", post(editor_docs::upload_document))
        // ── P5: version history + restore over the durable collab snapshots ──
        .route("/api/collab/history", get(api_ext::collab_history_index))
        .route(
            "/api/documents/{id}/collab/history",
            get(api_ext::collab_history),
        )
        .route(
            "/api/documents/{id}/collab/history/{rev}",
            get(api_ext::collab_version),
        )
        .route(
            "/api/documents/{id}/collab/restore",
            post(api_ext::collab_restore),
        )
        // ── P5: service-side WOPI lock / check-in–check-out surface ──
        .route(
            "/api/wopi/lock",
            get(wopi::api_wopi_lock_index)
                .post(wopi::api_wopi_lock_acquire)
                .delete(wopi::api_wopi_lock_release),
        )
        .route("/api/wopi/lock/refresh", post(wopi::api_wopi_lock_refresh))
        .route("/api/wopi/checkout", post(wopi::api_wopi_checkout))
        .route("/api/wopi/checkin", post(wopi::api_wopi_checkin))
        // ── Collaboration (CRDT hub, SSE) ──
        .route(
            "/api/documents/{id}/collab/state",
            get(api_ext::collab_state),
        )
        .route(
            "/api/documents/{id}/collab/ops",
            get(api_ext::collab_ops).post(api_ext::collab_apply_ops),
        )
        .route(
            "/api/documents/{id}/collab/sync",
            post(api_ext::collab_sync),
        )
        .route(
            "/api/documents/{id}/collab/resync",
            post(api_ext::collab_resync),
        )
        .route(
            "/api/documents/{id}/collab/stream",
            get(api_ext::collab_stream),
        )
        .route(
            "/api/documents/{id}/collab/presence",
            get(api_ext::collab_presence_list).post(api_ext::collab_presence),
        )
        // ── Agents + AI OCR ──
        .route("/agents", get(api_ext::agents_dashboard))
        .route("/api/agents/runs", get(api_ext::agent_runs))
        .route("/api/agents/runs/{run_id}", get(api_ext::agent_run_detail))
        .route("/api/agents/summary", get(api_ext::agent_summary))
        .route("/api/documents/{id}/ai/ocr", post(api_ext::ai_ocr))
        .route("/demo/info", get(demo_info_handler))
        .route("/demo/document", get(demo_document_handler))
        // Dictionary files for frontend spellchecker
        .route("/dictionaries/{*path}", get(serve_dictionary))
        // Editor bundle routes (WOPI-first bridge) — before fallback ServeDir
        .route("/editors/{type}/", get(serve_editor_index))
        .route("/editors/{type}/{*asset_path}", get(serve_editor_assets));

    // Direct editor paths the frontend actually uses (vite base: /word/).
    // These must hit the cache-aware handlers, NOT the ServeDir fallback,
    // so hashed assets get immutable caching and index.html revalidates.
    // One `editor_routes!` call registers all twelve of them (previously
    // ten handwritten serve_{word,sheet,slide,diagram,pdf}_{index,assets}
    // wrappers).
    let api_auth = axum::middleware::from_fn_with_state(state.clone(), auth::require_api_auth);
    // Kept as its own one-line `let` so the literal list stays grep-able.
    // stays grep-able and rustfmt-stable; a single chained statement with
    // all six literals would exceed max_width and get rewrapped.
    let app = editor_routes!(router, "word", "sheet", "slide", "diagram", "pdf");
    let mut app = app.layer(api_auth).with_state(state);

    // Serve editor UI if the directory exists, otherwise fall back to landing page
    if static_files::editor_ui_service(&config.editor_ui_dir).is_some() {
        // Redirect root to the word editor; the fallback serves the flat
        // vendored editor files (word/editor.js, …) with no-cache headers.
        app = app
            .route("/", get(|| async { Redirect::permanent("/word/") }))
            .fallback_service(ui_fallback);
    } else {
        app = app.route("/", get(static_files::landing_page_handler));
    }

    app
}
