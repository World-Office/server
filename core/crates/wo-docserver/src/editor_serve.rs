// Editor UI serving — index/assets for the React editor bundles, the
// flat-file UI fallback (no-cache) and Hunspell dictionary files.

use axum::extract::{Path, State};

use crate::AppState;

// ── Editor bundle helpers ───────────────────────────────────────────

/// Map an editor type key (from URL path) to a directory name inside editor_ui_dir.
fn resolve_editor_dir(type_key: &str) -> Option<&'static str> {
    match type_key {
        "document" | "word" => Some("word"),
        "spreadsheet" | "cell" | "sheet" => Some("sheet"),
        "presentation" | "slide" => Some("slide"),
        "pdf" => Some("pdf"),
        "diagram" => Some("diagram"),
        "word-dom" => Some("word-dom"),
        _ => None,
    }
}

/// Determine MIME type for a file based on its extension.
fn mime_for_filename(path: &std::path::Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("js") | Some("mjs") => "application/javascript",
        Some("css") => "text/css",
        Some("wasm") => "application/wasm",
        Some("html") | Some("htm") => "text/html; charset=utf-8",
        Some("png") => "image/png",
        Some("svg") => "image/svg+xml",
        Some("json") => "application/json",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("ttf") => "font/ttf",
        Some("otf") => "font/otf",
        Some("ico") => "image/x-icon",
        Some("map") => "application/json",
        Some("txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

// ── Dictionary serving ──────────────────────────────────────────────

/// GET /dictionaries/{*path}
///
/// Serves Hunspell dictionary files (.aff, .dic) for the spellchecker.
/// The frontend requests files like `/dictionaries/en-US.aff` but the
/// on-disk layout is `en_US/en_US.aff` (locale subdirectory). This handler
/// normalizes hyphens to underscores and maps `{locale}.{ext}` →
/// `{locale}/{locale}.{ext}`.
pub(crate) async fn serve_dictionary(
    Path(path): Path<String>,
) -> Result<(axum::http::StatusCode, axum::http::HeaderMap, Vec<u8>), axum::http::StatusCode> {
    if path.split('/').any(|seg| seg == "..") {
        return Err(axum::http::StatusCode::FORBIDDEN);
    }

    let dict_dir =
        std::env::var("DICTIONARIES_DIR").unwrap_or_else(|_| "/app/assets/dictionaries".into());

    // Two accepted forms:
    //   1. Flat  "en-US.aff"  → dictionaries/en_US/en_US.aff   (locale.{ext})
    //   2. Subdir "en-US/hyph_en_US.dic" → dictionaries/en_US/hyph_en_US.dic
    //      (frontend hyphenation path, locale dir segment with a dash)
    let ext = std::path::Path::new(&path)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let file_path = if path.contains('/') {
        // Subdir form: normalize ONLY the locale directory segment
        // ("en-US/hyph_en_US.dic" → "en_US/hyph_en_US.dic").
        let mut segs: Vec<String> = path.split('/').map(String::from).collect();
        if let Some(first) = segs.first_mut() {
            *first = first.replace('-', "_");
        }
        std::path::Path::new(&dict_dir).join(segs.join("/"))
    } else {
        // Flat form: dictionaries/{locale}/{locale}.{ext}
        let file_stem = std::path::Path::new(&path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&path);
        let locale_norm = file_stem.replace('-', "_");
        let file_name = if ext.is_empty() {
            locale_norm.clone()
        } else {
            format!("{locale_norm}.{ext}")
        };
        std::path::Path::new(&dict_dir)
            .join(&locale_norm)
            .join(&file_name)
    };

    let data = tokio::fs::read(&file_path)
        .await
        .map_err(|_| axum::http::StatusCode::NOT_FOUND)?;

    let content_type = match ext {
        "aff" => "text/plain; charset=utf-8",
        "dic" => "application/octet-stream",
        _ => "application/octet-stream",
    };

    let mut headers = axum::http::HeaderMap::new();
    if let Ok(v) = axum::http::HeaderValue::from_str(content_type) {
        headers.insert(axum::http::header::CONTENT_TYPE, v);
    }
    Ok((axum::http::StatusCode::OK, headers, data))
}

// ── Editor bundle serving handlers ──────────────────────────────────

/// GET /editors/{type}/
///
/// Serves the React editor's `index.html` from `editor_ui_dir/{dir}/`.
/// This is the entry point for the WOPI-first bridge flow.
pub(crate) async fn serve_editor_index(
    Path(type_path): Path<String>,
    State(state): State<AppState>,
) -> Result<(axum::http::StatusCode, axum::http::HeaderMap, Vec<u8>), axum::http::StatusCode> {
    let dir_name = resolve_editor_dir(&type_path).ok_or(axum::http::StatusCode::NOT_FOUND)?;
    let index_path = std::path::Path::new(&state.config.editor_ui_dir)
        .join(dir_name)
        .join("index.html");

    let data = tokio::fs::read(&index_path)
        .await
        .map_err(|_| axum::http::StatusCode::NOT_FOUND)?;

    let mut headers = axum::http::HeaderMap::new();
    headers.insert(
        axum::http::header::CONTENT_TYPE,
        axum::http::HeaderValue::from_static("text/html; charset=utf-8"),
    );
    headers.insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-cache, no-store, must-revalidate"),
    );
    Ok((axum::http::StatusCode::OK, headers, data))
}

/// GET /editors/{type}/{*asset_path}
///
/// Serves static assets (JS, CSS, WASM, fonts, images) from the editor
/// build directory.  Used by the editor index.html to load its resources.
pub(crate) async fn serve_editor_assets(
    Path((type_path, asset_path)): Path<(String, String)>,
    State(state): State<AppState>,
) -> Result<(axum::http::StatusCode, axum::http::HeaderMap, Vec<u8>), axum::http::StatusCode> {
    let dir_name = resolve_editor_dir(&type_path).ok_or(axum::http::StatusCode::NOT_FOUND)?;

    // Prevent directory traversal
    if asset_path.split('/').any(|seg| seg == "..") {
        return Err(axum::http::StatusCode::FORBIDDEN);
    }

    let file_path = std::path::Path::new(&state.config.editor_ui_dir)
        .join(dir_name)
        .join(&asset_path);

    let data = tokio::fs::read(&file_path)
        .await
        .map_err(|_| axum::http::StatusCode::NOT_FOUND)?;

    let content_type = mime_for_filename(&file_path);

    // Cache policy: hashed build assets (index-XXXX.js, vendor-XXXX.js, *.wasm)
    // are immutable — cache aggressively. Everything else (index.html) must
    // revalidate so fresh builds are picked up immediately.
    let is_hashed = asset_path
        .rsplit('/')
        .next()
        .map(|f| {
            f.contains("-") && (f.ends_with(".js") || f.ends_with(".css") || f.ends_with(".wasm"))
        })
        .unwrap_or(false);
    let cache_header = if is_hashed {
        "public, max-age=31536000, immutable".to_string()
    } else {
        "no-cache, no-store, must-revalidate".to_string()
    };

    let mut headers = axum::http::HeaderMap::new();
    if let Ok(v) = axum::http::HeaderValue::from_str(content_type) {
        headers.insert(axum::http::header::CONTENT_TYPE, v);
    }
    if let Ok(v) = axum::http::HeaderValue::from_str(&cache_header) {
        headers.insert(axum::http::header::CACHE_CONTROL, v);
    }
    Ok((axum::http::StatusCode::OK, headers, data))
}

/// Fallback for flat editor-UI files (word/editor.js, word/wo-bridge.js,…)
/// that the explicit routes don't cover. Serves with `Cache-Control:
/// no-cache` — ServeDir's headerless responses let browsers keep stale JS
/// for hours after a deploy (the prod "old editor.js" incident).
pub(crate) async fn serve_ui_fallback(
    uri: axum::http::Uri,
    State(state): State<AppState>,
) -> Result<(axum::http::StatusCode, axum::http::HeaderMap, Vec<u8>), axum::http::StatusCode> {
    let rel = uri.path().trim_start_matches('/');
    if rel.is_empty() || rel.split('/').any(|seg| seg == "..") {
        return Err(axum::http::StatusCode::NOT_FOUND);
    }
    let file_path = std::path::Path::new(&state.config.editor_ui_dir).join(rel);
    let data = tokio::fs::read(&file_path)
        .await
        .map_err(|_| axum::http::StatusCode::NOT_FOUND)?;

    let mut headers = axum::http::HeaderMap::new();
    if let Ok(v) = axum::http::HeaderValue::from_str(mime_for_filename(&file_path)) {
        headers.insert(axum::http::header::CONTENT_TYPE, v);
    }
    headers.insert(
        axum::http::header::CACHE_CONTROL,
        axum::http::HeaderValue::from_static("no-cache"),
    );
    Ok((axum::http::StatusCode::OK, headers, data))
}
