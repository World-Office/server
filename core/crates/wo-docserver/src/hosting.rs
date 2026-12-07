// Hosting/WOPI bridge — the `/hosting/wopi/{*path}` entry point that lands
// the OCIS collaboration flow in the right editor with the access token
// moved into the query string.

use axum::extract::{Path, State};
use axum::response::IntoResponse;

use crate::AppState;

/// Resolve the public base URL for a given editor type.
///
/// Precedence: per-editor env var (e.g. EDITOR_URL_WORD) > shared
/// EDITOR_HOST/<type> > dev defaults. The shared host must be set in
/// production deployments; otherwise the redirect goes to localhost.
fn editor_base_url(editor_type: &str, state: &AppState) -> Option<String> {
    let env_key = match editor_type {
        "word" => "EDITOR_URL_WORD",
        "sheet" => "EDITOR_URL_SHEET",
        "slide" => "EDITOR_URL_SLIDE",
        "diagram" => "EDITOR_URL_DIAGRAM",
        "pdf" => "EDITOR_URL_PDF",
        _ => return None,
    };
    if let Ok(url) = std::env::var(env_key) {
        return Some(url);
    }
    if let Ok(host) = std::env::var("EDITOR_HOST") {
        return Some(format!("{}/{}", host.trim_end_matches('/'), editor_type));
    }
    let _ = state;
    match editor_type {
        "word" => Some("http://localhost:3006".into()),
        "sheet" => Some("http://localhost:3007".into()),
        "slide" => Some("http://localhost:3005".into()),
        "diagram" => Some("http://localhost:3003".into()),
        "pdf" => Some("http://localhost:3004".into()),
        _ => None,
    }
}

/// GET|POST /hosting/wopi/{editor_type}/{action}
///
/// The OCIS collaboration service POSTs an urlencoded form here with the
/// REAL `access_token` (+ optionally `file_id`) in the body and `WOPISrc`
/// in the query string; we accept GET too. We respond with an HTML shell
/// that redirects the browser to the matching editor.
///
/// THIS IS THE SEAM THAT WAS BROKEN: the browser editors (ribbon/shell)
/// read ONLY `?doc` / `?doc_id` — they NEVER read `access_token`/`file_id` —
/// so redirecting with those raw params made every WOPI-opened doc fall to
/// the blank-mount branch and its saves go to a docserver doc_id the OpenCloud
/// file knows nothing about.
///
/// FIX (the WOPI-backed doc session): we mint a REAL docserver doc_id
/// (`wopi_<file_id>`, registered in [`crate::wopi_doc`]) and redirect the
/// editor to `/editors/{type}/?doc_id=<minted>`. The editor boots exactly as
/// it does for a docserver-native doc, and every load/save/info call on that
/// id round-trips through the docserver's WOPI client to OCIS. The editor
/// contract is untouched — all 5 apps stay green.
///
/// For supported editor types (word/document, sheet/spreadsheet,
/// slide/presentation, plus pdf/diagram) the redirect points to the local
/// `/editors/{type}/` route; other types use the external URL from
/// [`editor_base_url`].
pub(crate) async fn hosting_wopi_handler(
    State(state): State<AppState>,
    Path(path): Path<String>,
    request: axum::http::Request<axum::body::Body>,
) -> axum::response::Response {
    let editor_type = path.split('/').next().unwrap_or(&path).to_string();
    let method = request.method().clone();

    let redirect_base = if let Some(local) = wopi_type_to_local_route(&editor_type) {
        local.to_string()
    } else {
        match editor_base_url(&editor_type, &state) {
            Some(url) => url,
            None => {
                return (axum::http::StatusCode::NOT_FOUND, editor_type).into_response();
            }
        }
    };

    // Pull the OpenCloud flow params out of the form body (POST) or query (GET).
    let flow = parse_wopi_flow_params(&method, request).await;

    // Mint the WOPI-backed doc session and hand the editor a REAL doc_id.
    let redirect_url = match (flow.file_id.as_deref(), flow.access_token.as_deref()) {
        (Some(file_id), Some(access_token)) if !file_id.is_empty() && !access_token.is_empty() => {
            let host_url = state.config.wopi_host_url.clone();
            let doc_id = state
                .wopi_docs
                .register(file_id, access_token, &host_url, &editor_type)
                .await;
            // The editor boots on ?doc_id=<minted-id> (a real docserver id —
            // NOT the raw access_token+file_id the editors never read). The
            // invariant every WOPI doc must satisfy is `doc_id=?…` — the
            // docserver's /api/documents/{id} contract below it.
            let clean_base = redirect_base.trim_end_matches('/');
            let mut url = format!("{clean_base}/?doc_id={}", urlencoding(&doc_id));
            if let Some(embedded) = flow.embedded {
                url.push_str(&format!("&embedded={}", urlencoding(&embedded)));
            }
            url
        }
        // Nothing to mint (bare GET or missing token): keep the legacy
        // pass-through (raw token/file_id in the query) so nothing that
        // depended on the raw params regresses.
        _ => build_legacy_redirect_url(&redirect_base, &flow),
    };

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>World Office – {editor}</title>
  <script>
    (function() {{
      window.location.replace('{redirect_url}');
    }})();
  </script>
</head>
<body>
  <p>Redirecting to {editor} editor…</p>
</body>
</html>"#,
        editor = editor_type,
        redirect_url = redirect_url,
    );
    axum::response::Html(html).into_response()
}

/// The WOPI hosting params OpenCloud's collaboration service hands us: the
/// file id + access token that back a WOPI session, plus the forward-able
/// extras (embedded flag, WOPISrc).
struct WopiFlowParams {
    file_id: Option<String>,
    access_token: Option<String>,
    embedded: Option<String>,
    wopi_src: Option<String>,
}

/// Parse the WOPI flow params from the form body (POST — the OCIS
/// collaboration convention) or the query string (GET).
async fn parse_wopi_flow_params(
    method: &axum::http::Method,
    request: axum::http::Request<axum::body::Body>,
) -> WopiFlowParams {
    // Extract query string BEFORE consuming the body (borrow-checker)
    let original_query = request.uri().query().unwrap_or("").to_string();

    if method == axum::http::Method::POST {
        let bytes = axum::body::to_bytes(request.into_body(), 64 * 1024)
            .await
            .unwrap_or_default();
        let body = String::from_utf8_lossy(&bytes);

        let nonempty = |s: String| (!s.is_empty()).then_some(s);
        let access_token = nonempty(parse_form_field(&body, "access_token"));
        let embedded = nonempty(parse_form_field(&body, "embedded"));

        // OCIS collaboration may not send file_id in the form body,
        // so extract it from the WOPISrc URL if missing.
        let file_id = nonempty(parse_form_field(&body, "file_id")).or_else(|| {
            let real_wopi_src = extract_last_query_param(&original_query, "WOPISrc");
            let fid = file_id_from_wopi_src(&real_wopi_src);
            (!fid.is_empty()).then_some(fid)
        });

        let wopi_src = nonempty(extract_last_query_param(&original_query, "WOPISrc"));

        WopiFlowParams {
            file_id,
            access_token,
            embedded,
            wopi_src,
        }
    } else {
        // GET: read access_token / file_id / embedded / WOPISrc from query
        let nonempty = |s: String| (!s.is_empty()).then_some(s);
        WopiFlowParams {
            file_id: nonempty(query_param(&original_query, "file_id")),
            access_token: nonempty(query_param(&original_query, "access_token")),
            embedded: nonempty(query_param(&original_query, "embedded")),
            wopi_src: nonempty(query_param(&original_query, "WOPISrc")),
        }
    }
}

/// Fallback redirect that carries the raw access_token + file_id through the
/// query string (the legacy pass-through for hosting entries with nothing to
/// mint into a doc session). The real WOPI flow always mints and uses
/// `?doc_id=` instead.
fn build_legacy_redirect_url(base: &str, flow: &WopiFlowParams) -> String {
    let clean_base = base.trim_end_matches('/');
    let mut qs: Vec<String> = Vec::new();
    if let Some(tok) = &flow.access_token {
        qs.push(format!("access_token={}", urlencoding(tok)));
    }
    if let Some(fid) = &flow.file_id {
        qs.push(format!("file_id={}", urlencoding(fid)));
    }
    if let Some(embedded) = &flow.embedded {
        qs.push(format!("embedded={}", urlencoding(embedded)));
    }
    if let Some(src) = &flow.wopi_src {
        qs.push(format!("WOPISrc={}", urlencoding(src)));
    }
    if qs.is_empty() {
        format!("{clean_base}/")
    } else {
        format!("{clean_base}/?{}", qs.join("&"))
    }
}

/// Read a single query parameter from a raw query string.
fn query_param(query: &str, name: &str) -> String {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == name {
                return url_decode(v);
            }
        }
    }
    String::new()
}

/// Extract a single form field from an `application/x-www-form-urlencoded`
/// body. Returns an empty string if the body is empty or the field is
/// missing.
fn parse_form_field(body: &str, field: &str) -> String {
    for pair in body.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == field {
                return url_decode(v);
            }
        }
    }
    String::new()
}

/// Extract the value of the LAST occurrence of a query parameter.
/// Used for WOPISrc where the real URL (not the template placeholder)
/// is always the last occurrence.
fn extract_last_query_param(query: &str, name: &str) -> String {
    let mut last = String::new();
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == name {
                last = url_decode(v);
            }
        }
    }
    last
}

/// Extract the file_id from a WOPISrc URL of the form:
/// `https://host/wopi/files/{file_id}`
fn file_id_from_wopi_src(wopi_src: &str) -> String {
    if let Some(pos) = wopi_src.find("/wopi/files/") {
        let after = &wopi_src[pos + "/wopi/files/".len()..];
        after
            .split(&['/', '?', '&', '#'][..])
            .next()
            .unwrap_or("")
            .to_string()
    } else {
        String::new()
    }
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(b) = u8::from_str_radix(
                std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("00"),
                16,
            ) {
                out.push(b);
                i += 3;
            } else {
                out.push(bytes[i]);
                i += 1;
            }
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Minimal URL component encoder for the access_token path.
fn urlencoding(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{:02X}", b),
        })
        .collect()
}

/// Map a WOPI editor type to the local editor route path (bridge flow).
/// Returns `None` for types that should keep using external editor URLs.
fn wopi_type_to_local_route(editor_type: &str) -> Option<&'static str> {
    match editor_type {
        "word" | "document" => Some("/editors/document/"),
        "sheet" | "spreadsheet" => Some("/editors/spreadsheet/"),
        "slide" | "presentation" => Some("/editors/presentation/"),
        "pdf" => Some("/editors/pdf/"),
        "diagram" => Some("/editors/diagram/"),
        _ => None,
    }
}
