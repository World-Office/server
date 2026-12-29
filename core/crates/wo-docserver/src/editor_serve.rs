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

// ── Path containment (X24-F4/F5, closed by X25-TRAVERSAL) ───────────

/// Resolve `joined` under `root` and refuse anything that lands outside it.
///
/// X24-F4/F5: `Path::join` with an ABSOLUTE target (a percent-encoded
/// `%2fetc%2fhosts` reaches the handler already percent-decoded) DISCARDS
/// `root`, so a `..`-segment guard alone leaves an unauthenticated
/// arbitrary-file-read. The `..` guards stay (P4.1); this adds the
/// canonicalize + `starts_with(root)` containment the audit ledger calls
/// for: both sides are resolved through the filesystem (symlinks included)
/// and the resolved path must still be inside the canonical root.
///
/// * `Ok(path)`  — resolved INSIDE `root`;
/// * `Err(403)`  — resolved outside the root (traversal / absolute target);
/// * `Err(404)`  — root or target does not exist (the pre-existing miss).
pub(crate) fn contained_under(
    root: &std::path::Path,
    joined: &std::path::Path,
) -> Result<std::path::PathBuf, axum::http::StatusCode> {
    let canonical_root = root
        .canonicalize()
        .map_err(|_| axum::http::StatusCode::NOT_FOUND)?;
    let resolved = joined
        .canonicalize()
        .map_err(|_| axum::http::StatusCode::NOT_FOUND)?;
    if resolved.starts_with(&canonical_root) {
        Ok(resolved)
    } else {
        Err(axum::http::StatusCode::FORBIDDEN)
    }
}

/// Reject a request path that carries a `..` segment — raw (`../..`),
/// percent-encoded (`..%2f..`) or embedded (`en-US/../../../etc/hosts`).
/// Percent-encoded forms are already decoded by the `Path` extractor, so a
/// plain segment comparison sees every variant.
fn has_dotdot_segment(path: &str) -> bool {
    path.split('/').any(|seg| seg == "..")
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
    let dict_dir =
        std::env::var("DICTIONARIES_DIR").unwrap_or_else(|_| "/app/assets/dictionaries".into());
    serve_dictionary_from(std::path::Path::new(&dict_dir), &path).await
}

/// The dictionary leg's body, parameterized over the dictionaries root so
/// the audit pins exercise the EXACT production path against a hermetic
/// root (X24-F4 containment, `auth_audit::p4_dictionary_*`).
pub(crate) async fn serve_dictionary_from(
    dict_dir: &std::path::Path,
    path: &str,
) -> Result<(axum::http::StatusCode, axum::http::HeaderMap, Vec<u8>), axum::http::StatusCode> {
    if has_dotdot_segment(path) {
        return Err(axum::http::StatusCode::FORBIDDEN);
    }

    // Two accepted forms:
    //   1. Flat  "en-US.aff"  → dictionaries/en_US/en_US.aff   (locale.{ext})
    //   2. Subdir "en-US/hyph_en_US.dic" → dictionaries/en_US/hyph_en_US.dic
    //      (frontend hyphenation path, locale dir segment with a dash)
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let joined = if path.contains('/') {
        // Subdir form: normalize ONLY the locale directory segment
        // ("en-US/hyph_en_US.dic" → "en_US/hyph_en_US.dic").
        let mut segs: Vec<String> = path.split('/').map(String::from).collect();
        if let Some(first) = segs.first_mut() {
            *first = first.replace('-', "_");
        }
        dict_dir.join(segs.join("/"))
    } else {
        // Flat form: dictionaries/{locale}/{locale}.{ext}
        let file_stem = std::path::Path::new(path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(path);
        let locale_norm = file_stem.replace('-', "_");
        let file_name = if ext.is_empty() {
            locale_norm.clone()
        } else {
            format!("{locale_norm}.{ext}")
        };
        dict_dir.join(&locale_norm).join(&file_name)
    };

    // X24-F4 (X25-TRAVERSAL): an absolute target (`%2fetc%2fhosts`) makes
    // `join` DISCARD the dictionaries root — canonicalize + starts_with
    // containment decides AFTER the join, so the discarded root can no
    // longer serve filesystem paths outside it (403); a plain miss is 404.
    let file_path = contained_under(dict_dir, &joined)?;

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

// ── Precompressed serving (X17-COMPRESS gzip, X19-BRSERVE brotli) ───

/// A precompressed coding the server can serve from a staged sibling file.
/// Both variants are built ONCE by scripts/build-*-wasm.sh and served AS
/// STORED — there is no request-time compression anywhere in this server
/// (X17 measured a runtime compression layer at a 2.5x first-paint
/// REGRESSION; it must never come back).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PrecompressedCoding {
    /// brotli — the measured winner on the shipped word bundle: 2,211,570 B
    /// = 27.1% of raw, 29.7% fewer bytes than gzip, at ~19 s to ENCODE (a
    /// build-time cost only — never a request-path cost).
    Brotli,
    /// gzip — the universal fallback (measured 38.5% of raw).
    Gzip,
}

impl PrecompressedCoding {
    /// The `Content-Encoding` token for the wire.
    fn content_encoding(self) -> &'static str {
        match self {
            Self::Brotli => "br",
            Self::Gzip => "gzip",
        }
    }

    /// The staged sibling suffix the build emits for this coding.
    fn sibling_suffix(self) -> &'static str {
        match self {
            Self::Brotli => ".br",
            Self::Gzip => ".gz",
        }
    }
}

/// Is `coding` offered (q > 0) in a raw `Accept-Encoding` value? A bare `*`
/// counts as an offer; an explicit `;q=0` on the coding refuses it; no
/// matching entry → no offer.
fn coding_offered(accept_encoding: &str, coding: &str) -> bool {
    for part in accept_encoding.split(',') {
        let mut segs = part.split(';');
        let name = segs.next().unwrap_or("").trim();
        if !name.eq_ignore_ascii_case(coding) {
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

/// The client's acceptable precompressed codings in preference order —
/// br > gzip > identity:
/// - brotli ONLY on an explicit `br` offer: a bare `*` says "anything you
///   like", it does not say "I can decode brotli", so `*` offers gzip (the
///   coding every HTTP/1.1 client decompresses);
/// - gzip on an explicit `gzip` offer or via `*`;
/// - an empty slice → identity: the caller serves the raw bytes unchanged.
fn offered_codings(headers: &axum::http::HeaderMap) -> &'static [PrecompressedCoding] {
    let Some(v) = headers
        .get(axum::http::header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
    else {
        return &[];
    };
    let br = coding_offered(v, "br");
    let gzip = coding_offered(v, "gzip") || coding_offered(v, "*");
    match (br, gzip) {
        (true, true) => &[PrecompressedCoding::Brotli, PrecompressedCoding::Gzip],
        (true, false) => &[PrecompressedCoding::Brotli],
        (false, true) => &[PrecompressedCoding::Gzip],
        (false, false) => &[],
    }
}

/// The single coding the client prefers (the head of [`offered_codings`]).
/// Test-facing accessor — the serving path walks [`offered_codings`] directly
/// so a preferred-but-unstaged variant can fall back down the offer list.
#[cfg(test)]
pub(crate) fn negotiated_coding(headers: &axum::http::HeaderMap) -> Option<PrecompressedCoding> {
    offered_codings(headers).first().copied()
}

/// The staged precompressed sibling for the best coding the build actually
/// staged, read from disk and served AS STORED. Preference is br > gzip;
/// when no sibling exists for a preferred coding (a pre-X19 dist), the next
/// offered coding is tried before falling back to raw (`None`).
async fn precompressed_variant(
    file_path: &std::path::Path,
    headers: &axum::http::HeaderMap,
) -> Option<(PrecompressedCoding, Vec<u8>)> {
    for coding in offered_codings(headers) {
        let mut sibling = file_path.as_os_str().to_os_string();
        sibling.push(coding.sibling_suffix());
        if let Ok(bytes) = tokio::fs::read(std::path::Path::new(&sibling)).await {
            return Some((*coding, bytes));
        }
    }
    None
}

/// Response headers for an asset variant. The compressed and the raw form
/// carry the IDENTICAL content type and cache policy — the compressed form
/// adds only `Content-Encoding` — and BOTH carry `Vary: Accept-Encoding` so
/// shared caches key the variants apart and never hand a compressed body to
/// a client that did not offer that coding.
fn variant_headers(
    file_path: &std::path::Path,
    cache_control: &str,
    coding: Option<PrecompressedCoding>,
) -> axum::http::HeaderMap {
    let mut headers = axum::http::HeaderMap::new();
    if let Ok(v) = axum::http::HeaderValue::from_str(mime_for_filename(file_path)) {
        headers.insert(axum::http::header::CONTENT_TYPE, v);
    }
    if let Ok(v) = axum::http::HeaderValue::from_str(cache_control) {
        headers.insert(axum::http::header::CACHE_CONTROL, v);
    }
    if let Some(coding) = coding {
        if let Ok(v) = axum::http::HeaderValue::from_str(coding.content_encoding()) {
            headers.insert(axum::http::header::CONTENT_ENCODING, v);
        }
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
    let app_dir = std::path::Path::new(&state.config.editor_ui_dir).join(dir_name);
    // X24-F5 (X25-TRAVERSAL): the same canonicalize + starts_with
    // containment as the asset leg (defense in depth — `dir_name` is a
    // whitelist entry, so this leg has no caller-controlled join).
    let index_path = contained_under(&app_dir, &app_dir.join("index.html"))?;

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

    // Prevent directory traversal (P4.1 pattern — kept, raw + encoded + embedded)
    if has_dotdot_segment(&asset_path) {
        return Err(axum::http::StatusCode::FORBIDDEN);
    }

    let app_dir = std::path::Path::new(&state.config.editor_ui_dir).join(dir_name);
    let joined = app_dir.join(&asset_path);

    // X24-F5 (X25-TRAVERSAL): the percent-decoded capture can carry an
    // ABSOLUTE target (`/editors/word/%2fetc%2fhosts` decodes to
    // `/etc/hosts`), and `join` with an absolute path DISCARDS the UI root.
    // Canonicalize + starts_with containment decides AFTER the join: an
    // absolute target resolves outside the root and answers 403, a plain
    // miss stays 404 (the raw-first read below is unchanged).
    let file_path = contained_under(&app_dir, &joined)?;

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

    // X17-COMPRESS + X19-BRSERVE: the br/gzip-offering client reads the
    // PRECOMPRESSED sibling (gzip -9 / brotli -q 11 at build time — zero
    // request-time compression CPU), br preferred over gzip; everyone else
    // gets the byte-identical raw bundle.
    if let Some((coding, bytes)) = precompressed_variant(&file_path, &headers).await {
        return Ok((
            axum::http::StatusCode::OK,
            variant_headers(&file_path, &cache_header, Some(coding)),
            bytes,
        ));
    }
    Ok((
        axum::http::StatusCode::OK,
        variant_headers(&file_path, &cache_header, None),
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

    // X17-COMPRESS + X19-BRSERVE: precompressed variant for the br/gzip-
    // offering client (br preferred), same content type + no-cache policy as
    // the raw form (the flat dist's hashed wasm rides this handler).
    if let Some((coding, bytes)) = precompressed_variant(&file_path, &headers).await {
        return Ok((
            axum::http::StatusCode::OK,
            variant_headers(&file_path, "no-cache", Some(coding)),
            bytes,
        ));
    }
    Ok((
        axum::http::StatusCode::OK,
        variant_headers(&file_path, "no-cache", None),
        data,
    ))
}
