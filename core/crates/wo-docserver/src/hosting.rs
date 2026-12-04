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

/// GET /hosting/wopi/{editor_type}/{action}
///
/// The OCIS collaboration service POSTs a form here with `access_token`
/// (and optionally `file_id`) in the body and `WOPISrc` (and UI locale)
/// in the query string. We accept both methods and respond with an HTML
/// shell that redirects the browser to the matching React editor with
/// the token now in the query string so the editor can read it without
/// needing to parse the original form body.
///
/// For supported editor types (word/document, sheet/spreadsheet,
/// slide/presentation) the redirect points to the local `/editors/{type}/`
/// route (WOPI-first bridge).  Other types (diagram, pdf) still redirect
/// to the external URL resolved by [`editor_base_url`].
pub(crate) async fn hosting_wopi_handler(
    State(state): State<AppState>,
    Path(path): Path<String>,
    request: axum::http::Request<axum::body::Body>,
) -> axum::response::Response {
    let editor_type = path.split('/').next().unwrap_or(&path);
    let method = request.method().clone();

    let redirect_base = if let Some(local) = wopi_type_to_local_route(editor_type) {
        local.to_string()
    } else {
        match editor_base_url(editor_type, &state) {
            Some(url) => url,
            None => {
                return (axum::http::StatusCode::NOT_FOUND, editor_type.to_string())
                    .into_response();
            }
        }
    };

    let redirect_url = build_editor_redirect_url(&redirect_base, &method, request).await;

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>World Office – {editor}</title>
  <script>
    (function() {{
      var params = new URLSearchParams(location.search);
      var token = params.get('access_token');
      var fileId = params.get('file_id');
      if (token && fileId) {{
        window.__WORLD_OFFICE_CONFIG__ = {{
          wopiAccessToken: token,
          wopiFileId: fileId
        }};
      }}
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

/// Build the editor redirect URL from the base path, HTTP method, and
/// request, carrying through the access_token, file_id, and embedded
/// parameters so the editor can authenticate its WOPI requests.
async fn build_editor_redirect_url(
    base: &str,
    method: &axum::http::Method,
    request: axum::http::Request<axum::body::Body>,
) -> String {
    let clean_base = base.trim_end_matches('/');

    // Extract query string BEFORE consuming the body (borrow-checker)
    let original_query = request.uri().query().unwrap_or("").to_string();

    if method == axum::http::Method::POST {
        // POST: read access_token / file_id / embedded / WOPISrc from form body
        let bytes = axum::body::to_bytes(request.into_body(), 64 * 1024)
            .await
            .unwrap_or_default();
        let body = String::from_utf8_lossy(&bytes);

        let mut qs_parts: Vec<String> = Vec::new();
        let access_token = parse_form_field(&body, "access_token");
        if !access_token.is_empty() {
            qs_parts.push(format!("access_token={}", urlencoding(&access_token)));
        }

        // OCIS collaboration may not send file_id in the form body,
        // so extract it from the WOPISrc URL if missing.
        let file_id = parse_form_field(&body, "file_id");
        if !file_id.is_empty() {
            qs_parts.push(format!("file_id={}", urlencoding(&file_id)));
        } else {
            // file_id not in form — extract it from the real WOPISrc (last occurrence)
            let real_wopi_src = extract_last_query_param(&original_query, "WOPISrc");
            if !real_wopi_src.is_empty() {
                let fid = file_id_from_wopi_src(&real_wopi_src);
                if !fid.is_empty() {
                    qs_parts.push(format!("file_id={}", urlencoding(&fid)));
                }
            }
        }

        let embedded = parse_form_field(&body, "embedded");
        if !embedded.is_empty() {
            qs_parts.push(format!("embedded={}", urlencoding(&embedded)));
        }

        // Also forward WOPISrc if it was in the original query string
        // (OCIS collaboration service sends WOPISrc in the POST URL)
        let wopi_src = extract_last_query_param(&original_query, "WOPISrc");
        if !wopi_src.is_empty() {
            qs_parts.push(format!("WOPISrc={}", urlencoding(&wopi_src)));
        }

        if qs_parts.is_empty() {
            format!("{}/", clean_base)
        } else {
            format!("{}/?{}", clean_base, qs_parts.join("&"))
        }
    } else {
        // GET: preserve all existing query parameters as-is
        let query = request.uri().query().unwrap_or("");
        if query.is_empty() {
            format!("{}/", clean_base)
        } else {
            format!("{}/?{}", clean_base, query)
        }
    }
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
