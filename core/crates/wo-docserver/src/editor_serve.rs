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

// ── Precompressed serving (X17-COMPRESS) ────────────────────────────

/// Does the client offer gzip in `Accept-Encoding`? A bare `*` counts; an
/// explicit `;q=0` on the coding refuses it; no header at all → no offer, so
/// the caller serves the raw bytes unchanged.
pub(crate) fn client_accepts_gzip(headers: &axum::http::HeaderMap) -> bool {
    let Some(v) = headers
        .get(axum::http::header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
    else {
        return false;
    };
    for part in v.split(',') {
        let mut segs = part.split(';');
        let coding = segs.next().unwrap_or("").trim();
        if !(coding.eq_ignore_ascii_case("gzip") || coding.eq_ignore_ascii_case("*")) {
            continue;
        }
        // an explicit q=0 on this coding refuses it; any other/absent q accepts
        let offered = segs.all(|p| {
            let p = p.trim();
            p.rsplit_once('=')
                .filter(|(k, _)| k.eq_ignore_ascii_case("q"))
                .and_then(|(_, q)| q.trim().parse::<f32>().ok())
                .map(|q| q > 0.0)
                .unwrap_or(true)
        });
        if offered {
            return true;
        }
    }
    false
}

/// The precompressed sibling `<file>.gz` for a gzip-offering client, if the
/// build staged one (scripts/build-*-wasm.sh emit it with gzip -9 beside each
/// hashed bundle). `None` → the caller serves the raw bytes.
async fn precompressed_variant(
    file_path: &std::path::Path,
    headers: &axum::http::HeaderMap,
) -> Option<Vec<u8>> {
    if !client_accepts_gzip(headers) {
        return None;
    }
    let mut gz_path = file_path.as_os_str().to_os_string();
    gz_path.push(".gz");
    tokio::fs::read(std::path::Path::new(&gz_path)).await.ok()
}

/// Response headers for an asset variant. The compressed and the raw form
/// carry the IDENTICAL content type and cache policy — the compressed form
/// adds only `Content-Encoding: gzip` — and BOTH carry `Vary:
/// Accept-Encoding` so shared caches key the two variants apart and never
/// hand a compressed body to a client that did not offer gzip.
fn variant_headers(
    file_path: &std::path::Path,
    cache_control: &str,
    gz: bool,
) -> axum::http::HeaderMap {
    let mut headers = axum::http::HeaderMap::new();
    if let Ok(v) = axum::http::HeaderValue::from_str(mime_for_filename(file_path)) {
        headers.insert(axum::http::header::CONTENT_TYPE, v);
    }
    if let Ok(v) = axum::http::HeaderValue::from_str(cache_control) {
        headers.insert(axum::http::header::CACHE_CONTROL, v);
    }
    if gz {
        headers.insert(
            axum::http::header::CONTENT_ENCODING,
            axum::http::HeaderValue::from_static("gzip"),
        );
    }
    headers.insert(
        axum::http::header::VARY,
        axum::http::HeaderValue::from_static("Accept-Encoding"),
    );
    headers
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
    headers: axum::http::HeaderMap,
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

    // The raw file is the source of truth: it is read FIRST, so a raw that is
    // gone is a 404 even when an orphaned .gz exists — a stale .gz is never
    // served for a renamed bundle (hashed names: a new build is a new name).
    let data = tokio::fs::read(&file_path)
        .await
        .map_err(|_| axum::http::StatusCode::NOT_FOUND)?;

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

    // X17-COMPRESS: the gzip-offering client reads the PRECOMPRESSED sibling
    // (gzip -9 at build time — zero request-time compression CPU); everyone
    // else gets the byte-identical raw bundle.
    if let Some(gz) = precompressed_variant(&file_path, &headers).await {
        return Ok((
            axum::http::StatusCode::OK,
            variant_headers(&file_path, &cache_header, true),
            gz,
        ));
    }
    Ok((
        axum::http::StatusCode::OK,
        variant_headers(&file_path, &cache_header, false),
        data,
    ))
}

/// Fallback for flat editor-UI files (word/editor.js, word/wo-bridge.js,…)
/// that the explicit routes don't cover. Serves with `Cache-Control:
/// no-cache` — ServeDir's headerless responses let browsers keep stale JS
/// for hours after a deploy (the prod "old editor.js" incident).
pub(crate) async fn serve_ui_fallback(
    uri: axum::http::Uri,
    headers: axum::http::HeaderMap,
    State(state): State<AppState>,
) -> Result<(axum::http::StatusCode, axum::http::HeaderMap, Vec<u8>), axum::http::StatusCode> {
    let rel = uri.path().trim_start_matches('/');
    if rel.is_empty() || rel.split('/').any(|seg| seg == "..") {
        return Err(axum::http::StatusCode::NOT_FOUND);
    }
    let file_path = std::path::Path::new(&state.config.editor_ui_dir).join(rel);
    // Raw first (see serve_editor_assets): an orphaned .gz can never be served
    // for a raw bundle that is gone.
    let data = tokio::fs::read(&file_path)
        .await
        .map_err(|_| axum::http::StatusCode::NOT_FOUND)?;

    // X17-COMPRESS: precompressed variant for the gzip-offering client, same
    // content type + no-cache policy as the raw form (the flat dist's hashed
    // wasm rides this handler).
    if let Some(gz) = precompressed_variant(&file_path, &headers).await {
        return Ok((
            axum::http::StatusCode::OK,
            variant_headers(&file_path, "no-cache", true),
            gz,
        ));
    }
    Ok((
        axum::http::StatusCode::OK,
        variant_headers(&file_path, "no-cache", false),
        data,
    ))
}
