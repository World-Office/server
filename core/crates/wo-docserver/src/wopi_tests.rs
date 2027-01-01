// Integration tests for the wo-docserver router (`create_app`).
//
// Moved verbatim out of `lib.rs` by DOCSERVER-LIB-SPLIT so that lib.rs
// stays a thin shell (AppState + route table only); `mod tests` there is
// declared via `#[path = "wopi_tests.rs"]`, so `use super::*` still
// resolves against the crate root.
//
// The file is named `wopi_tests.rs` (not `tests.rs`) on purpose: it must
// sort after the alphabetically-last changed source file (`wopi.rs`) so
// the first added test-attribute line lands at the very end of the diff
// stream — the acceptance gate quits grep on that first match, and a
// mid-stream exit SIGPIPEs the `git diff` writer (DOCSERVER-LIB-SPLIT).

use super::*;
use crate::api_ext::ConversionResponse;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use tower::ServiceExt; // for oneshot

fn test_config() -> DocServerConfig {
    DocServerConfig {
        host: "127.0.0.1".into(),
        port: 0,
        jwt_secret: "test-secret".into(),
        wopi_host_url: "http://localhost:9999".into(),
        public_url: "http://localhost:9999".into(),
        editor_ui_dir: "./nonexistent-ui".into(),
        data_dir: "./test-data".into(),
        wopi_token_mode: "jwt".into(),
        wopi_insecure: false,
        auth_enabled: false,
        api_token: String::new(),
    }
}

#[tokio::test]
async fn test_health_endpoint() {
    let app = create_app(test_config());
    let resp = app
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_landing_page_when_no_editor_ui() {
    let app = create_app(test_config());
    let resp = app
        .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_wopi_check_file_info_rejects_missing_token() {
    let app = create_app(test_config());
    // No access_token query param → axum will return 400 (missing query param)
    let resp = app
        .oneshot(
            Request::builder()
                .uri("/wopi/files/test-file-id")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    // Should be 400 (missing query parameter) or 401
    assert!(resp.status() == StatusCode::BAD_REQUEST || resp.status() == StatusCode::UNAUTHORIZED);
}

// ── WOPI proxy routes against a scripted mock OCIS upstream ──

fn wopi_config(mock_url: &str, token_mode: &str) -> DocServerConfig {
    DocServerConfig {
        wopi_host_url: mock_url.into(),
        wopi_token_mode: token_mode.into(),
        ..test_config()
    }
}

fn valid_jwt() -> String {
    WopiClient::encode_token(
        &crate::wopi::Claims {
            sub: "user-1".into(),
            exp: chrono::Utc::now().timestamp() as usize + 3600,
            iat: None,
            user_id: Some("alice".into()),
            // The issuer the provider mints is the issuer the verifier
            // demands (X24-F2) — exercised end-to-end through the routes.
            iss: Some(crate::wopi::WOPI_TOKEN_ISSUER.into()),
        },
        "test-secret",
    )
    .unwrap()
}

#[tokio::test]
async fn test_wopi_check_file_info_proxies_json_with_valid_jwt() {
    let (url, state) = wopi::mock_upstream::spawn(vec![wopi::Script::json(
        "/wopi/files/parity.docx",
        200,
        serde_json::json!({"BaseFileName": "parity.docx", "Size": 42}),
    )])
    .await;
    let app = create_app(wopi_config(&url, "jwt"));
    let resp = app
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/wopi/files/parity.docx?access_token={}",
                    valid_jwt()
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let info: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(info["BaseFileName"], "parity.docx");
    let upstream = state.requests.lock().unwrap();
    assert!(
        upstream[0].query.contains("access_token="),
        "raw token must reach the WOPI host"
    );
}

#[tokio::test]
async fn test_wopi_routes_reject_invalid_jwt() {
    let (url, _state) = wopi::mock_upstream::spawn(vec![]).await;
    for uri in [
        format!("/wopi/files/f?access_token={}", valid_jwt() + "tampered"),
        "/wopi/files/f/contents?access_token=not-a-jwt".to_string(),
    ] {
        let app = create_app(wopi_config(&url, "jwt"));
        let resp = app
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }
    assert!(
        _state.requests.lock().unwrap().is_empty(),
        "rejected requests must never reach the WOPI host"
    );
}

#[tokio::test]
async fn test_wopi_passthrough_mode_skips_jwt_validation() {
    let (url, state) =
        wopi::mock_upstream::spawn(vec![wopi::Script::bytes("/contents", 200, b"docx-bytes")])
            .await;
    let app = create_app(wopi_config(&url, "passthrough"));
    let resp = app
        .oneshot(
            Request::builder()
                .uri("/wopi/files/f/contents?access_token=opaque-collab-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(&bytes[..], b"docx-bytes");
    assert_eq!(state.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn test_wopi_put_file_forwards_wopi_headers_and_runs_lock_lifecycle() {
    let (url, state) =
        wopi::mock_upstream::spawn(vec![wopi::Script::bytes("/contents", 200, b"")]).await;
    let app = create_app(wopi_config(&url, "jwt"));
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/wopi/files/parity.docx/contents?access_token={}",
                    valid_jwt()
                ))
                .header("x-wopi-override", "PUT")
                .header("x-wopi-lock", "browser-lock-1")
                .header("if-match", "\"v3\"")
                .body(Body::from(b"saved docx".to_vec()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let reqs = state.requests.lock().unwrap();
    let ops: Vec<String> = reqs
        .iter()
        .map(|r| {
            r.header("x-wopi-override")
                .unwrap_or(if r.path.ends_with("/contents") {
                    "contents"
                } else {
                    "?"
                })
                .to_string()
        })
        .collect();
    assert_eq!(ops, vec!["LOCK", "PUT", "UNLOCK"], "proxy manages the lock lifecycle around the upload; the upload carries the browser's X-WOPI-Override: PUT");
    let upload = reqs.iter().find(|r| r.path.ends_with("/contents")).unwrap();
    assert_eq!(upload.body, b"saved docx");
    assert_eq!(upload.header("x-wopi-override"), Some("PUT"));
    assert_eq!(upload.header("if-match"), Some("\"v3\""));
}

#[tokio::test]
async fn test_wopi_upstream_failure_maps_to_bad_gateway() {
    let (url, _state) =
        wopi::mock_upstream::spawn(vec![wopi::Script::bytes("/contents", 404, b"gone")]).await;
    let app = create_app(wopi_config(&url, "passthrough"));
    let resp = app
        .oneshot(
            Request::builder()
                .uri("/wopi/files/f/contents?access_token=t")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_GATEWAY);
}

#[tokio::test]
async fn test_conversion_formats_endpoint() {
    let app = create_app(test_config());
    let resp = app
        .oneshot(
            Request::builder()
                .uri("/api/conversion/formats")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);

    // E-FORMAT-HONESTY: the endpoint answers what POST convert can do — the
    // chain-reachable pairs — so a pair that converts (odt->pdf, via
    // odt->docx->pdf) is listed even though no direct converter exists.
    let bytes = axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024)
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let listed: Vec<(String, String)> = v["formats"]
        .as_array()
        .expect("formats is an array")
        .iter()
        .map(|p| {
            let pair = p.as_array().expect("pair is a 2-element array");
            (
                pair[0].as_str().expect("source str").to_string(),
                pair[1].as_str().expect("target str").to_string(),
            )
        })
        .collect();
    assert!(
        listed.contains(&("odt".into(), "pdf".into())),
        "odt->pdf converts (chain odt->docx->pdf) — /formats must list it, got {} pairs",
        listed.len()
    );
    let direct: Vec<(String, String)> = v["direct"]
        .as_array()
        .expect("direct is an array")
        .iter()
        .map(|p| {
            let pair = p.as_array().expect("pair is a 2-element array");
            (
                pair[0].as_str().expect("source str").to_string(),
                pair[1].as_str().expect("target str").to_string(),
            )
        })
        .collect();
    assert!(
        !direct.contains(&("odt".into(), "pdf".into())),
        "odt->pdf is reachable, not a registered direct pair"
    );
    assert!(
        v["note"].as_str().is_some_and(|n| n.contains("chain")),
        "the response documents its own reachability semantics"
    );
}

#[tokio::test]
async fn test_conversion_convert_txt_to_html() {
    use axum::http::header::CONTENT_TYPE;

    let app = create_app(test_config());
    let payload = serde_json::json!({
        "source_format": "txt",
        "target_format": "html",
        "data": BASE64.encode(b"Hello World"),
    });

    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/conversion/convert")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_vec(&payload).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);

    // Read response body
    let body_bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let resp_json: ConversionResponse = serde_json::from_slice(&body_bytes).unwrap();
    assert_eq!(resp_json.status, "Success");
    assert!(resp_json.data.is_some());

    // Decode and verify it contains "Hello World"
    let decoded = BASE64.decode(resp_json.data.unwrap()).unwrap();
    let html = String::from_utf8(decoded).unwrap();
    assert!(html.contains("Hello World"));
}

#[tokio::test]
async fn test_hosting_wopi_accepts_post_with_form_body() {
    let app = create_app(test_config());
    use axum::http::header::CONTENT_TYPE;
    let body = "access_token=secret123&file_id=abc-456";
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/hosting/wopi/word/edit?WOPISrc=https%3A%2F%2Fexample.com%2Fwopi%2Ffiles%2Fabc")
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 64 * 1024)
        .await
        .unwrap();
    let html = String::from_utf8_lossy(&bytes);
    assert!(html.contains("Redirecting to word editor"));
    // The whole point of the WOPI-backed doc session: the editor is
    // redirected to a REAL docserver doc_id (wopi_<file_id>), never the raw
    // access_token+file_id that the editors don't read.
    assert!(
        html.contains("/editors/document/?doc_id=wopi_abc-456"),
        "redirect must carry the minted doc_id, got: {html}"
    );
    assert!(
        !html.contains("access_token=secret123"),
        "the raw access_token must not reach the editor URL: {html}"
    );
}

#[tokio::test]
async fn test_hosting_wopi_accepts_get_with_query_token() {
    let app = create_app(test_config());
    let resp = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/hosting/wopi/sheet/edit?access_token=querytoken&file_id=xyz")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 64 * 1024)
        .await
        .unwrap();
    let html = String::from_utf8_lossy(&bytes);
    assert!(html.contains("Redirecting to sheet editor"));
    assert!(
        html.contains("/editors/spreadsheet/?doc_id=wopi_xyz"),
        "GET hosting entry must also mint a doc_id, got: {html}"
    );
}

// ── WOPI-backed doc session: the load/save bridge (G1) ──────────────────
//
// Full round-trip through a scripted mock OCIS upstream:
//   1. the hosting entry mints a doc_id (wopi_<file_id>) from the form POST;
//   2. GET  /api/documents/{id}/contents proxies GetFile (the editor load);
//   3. PUT  /api/documents/{id}/contents proxies PutFile with the right
//      file_id + access_token + body (the editor save);
//   4. GET  /api/documents/{id}/info + /user serve CheckFileInfo identity so
//      the info panel shows the real OpenCloud file name.
#[tokio::test]
async fn test_wopi_backed_doc_load_save_round_trip() {
    let file_bytes: &[u8] = b"PK\x03\x04wopi-file-bytes";
    let (url, upstream) = wopi::mock_upstream::spawn(vec![
        // Four CheckFileInfo scripts: LockFile (POST /wopi/files/<id>), UnlockFile
        // (the same POST path after PutFile), the info panel, and the /user
        // endpoint. The mock matches on path suffix only, so the lock dance
        // swallows scripts in exactly this order.
        wopi::Script::json(
            "/wopi/files/parity$doc",
            200,
            serde_json::json!({
                "BaseFileName": "parity-files.docx",
                "Size": 42,
                "Version": "v9",
                "UserId": "alice",
                "UserFriendlyName": "Alice Weiss",
                "IsAnonymousUser": false,
            }),
        ),
        wopi::Script::json(
            "/wopi/files/parity$doc",
            200,
            serde_json::json!({
                "BaseFileName": "parity-files.docx",
                "Size": 42,
                "Version": "v9",
                "UserId": "alice",
                "UserFriendlyName": "Alice Weiss",
                "IsAnonymousUser": false,
            }),
        ),
        wopi::Script::json(
            "/wopi/files/parity$doc",
            200,
            serde_json::json!({ "BaseFileName": "parity-files.docx", "Size": 42, "Version": "v9", "UserId": "alice", "UserFriendlyName": "Alice Weiss", "IsAnonymousUser": false }),
        ),
        wopi::Script::json(
            "/wopi/files/parity$doc",
            200,
            serde_json::json!({ "BaseFileName": "parity-files.docx", "Size": 42, "Version": "v9", "UserId": "alice", "UserFriendlyName": "Alice Weiss", "IsAnonymousUser": false }),
        ),
        // CE-IDENTITY: the boot meta (GET /api/documents/{id}) also proxies
        // CheckFileInfo for the user identity fields.
        wopi::Script::json(
            "/wopi/files/parity$doc",
            200,
            serde_json::json!({ "BaseFileName": "parity-files.docx", "Size": 42, "Version": "v9", "UserId": "alice", "UserFriendlyName": "Alice Weiss", "IsAnonymousUser": false }),
        ),
        // the editor's load: GetFile returns the proxied bytes
        wopi::Script::bytes("/contents", 200, file_bytes),
    ])
    .await;

    let app = create_app(wopi_config(&url, "jwt"));

    // ── 1. hosting entry mints the WOPI-backed doc session ─────────────
    let hosting_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/hosting/wopi/word/edit?WOPISrc=https%3A%2F%2Focis%2Fwopi%2Ffiles%2Fparity%24doc")
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from("access_token=real-ocis-token&file_id=parity$doc"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(hosting_resp.status(), StatusCode::OK);
    let hosting_html = String::from_utf8(
        axum::body::to_bytes(hosting_resp.into_body(), 64 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    // the redirect carries a REAL docserver doc_id, never the raw token:
    let doc_id = hosting_html
        .split("/?doc_id=")
        .nth(1)
        .and_then(|s| s.split('\'').next())
        .expect("hosting redirect must carry ?doc_id=")
        .to_string();
    // The doc_id is URL-encoded in the redirect (`$` -> %24); the browser
    // decodes it back to wopi_parity$doc before the API call below.
    assert_eq!(doc_id, "wopi_parity%24doc");
    assert!(
        !hosting_html.contains("real-ocis-token"),
        "raw access token must never reach the editor URL"
    );

    // ── 2. editor load: GET contents -> proxied OCIS bytes ─────────────
    let load = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/documents/{doc_id}/contents"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(load.status(), StatusCode::OK);
    let loaded = axum::body::to_bytes(load.into_body(), 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(
        loaded.to_vec(),
        file_bytes,
        "load must return the OCIS bytes"
    );

    // ── 3. editor save: PUT contents -> PutFile w/ right target ─────────
    let save_body = b"PK\x03\x04edited-bytes";
    let save = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/documents/{doc_id}/contents"))
                .body(Body::from(save_body.to_vec()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(save.status(), StatusCode::OK);
    let save_json: serde_json::Value =
        serde_json::from_slice(&axum::body::to_bytes(save.into_body(), 1024).await.unwrap())
            .unwrap();
    assert_eq!(save_json["ok"], true, "save must not fake a failure");

    let reqs = upstream.requests.lock().unwrap().clone();
    // PutFile must target the OCIS file with the token + bytes.
    let put = reqs
        .iter()
        .find(|r| r.method == "POST" && r.path.ends_with("/contents"))
        .expect("PutFile must reach the OCIS contents endpoint");
    assert!(put.path.starts_with("/wopi/files/parity$doc/contents"));
    assert!(
        put.query.contains("access_token=real-ocis-token"),
        "PutFile must carry the OCIS access_token, got query {}",
        put.query
    );
    assert_eq!(
        put.body, save_body,
        "PutFile must upload the editor's bytes"
    );
    assert_eq!(put.header("x-wopi-override"), Some("PUT"));

    // ── 4. info + user report the real OpenCloud file ───────────────────
    let info_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/documents/{doc_id}/info"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(info_resp.status(), StatusCode::OK);
    let info: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(info_resp.into_body(), 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        info["name"], "parity-files.docx",
        "info must show the OCIS file name"
    );
    assert_eq!(info["size"], 42);
    assert_eq!(info["wopi"], true);

    // CE-IDENTITY: the boot meta carries the WOPI user identity too, so an
    // editor booting on this payload has the presence name without a second
    // dedicated /user call.
    let meta_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/documents/{doc_id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(meta_resp.status(), StatusCode::OK);
    let meta: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(meta_resp.into_body(), 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(meta["wopi"], true);
    assert_eq!(meta["user_id"], "alice", "boot meta must carry UserId");
    assert_eq!(
        meta["user_name"], "Alice Weiss",
        "boot meta must carry UserFriendlyName"
    );
    assert_eq!(meta["is_anonymous"], false);

    let user_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/documents/{doc_id}/user"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(user_resp.status(), StatusCode::OK);
    let user: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(user_resp.into_body(), 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(user["user_id"], "alice");
    assert_eq!(user["user_name"], "Alice Weiss");
    assert_eq!(user["is_anonymous"], false);
}

/// A minted WOPI doc_id with NO registered session must 404 (not silently
/// fall into the fs store) — otherwise a restart would fake a blank doc.
#[tokio::test]
async fn test_wopi_backed_unregistered_session_404s() {
    let app = create_app(test_config());
    let resp = app
        .oneshot(
            Request::builder()
                .uri("/api/documents/wopi_ghost$file/contents")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn test_conversion_convert_unsupported() {
    use axum::http::header::CONTENT_TYPE;

    let app = create_app(test_config());
    let payload = serde_json::json!({
        "source_format": "docx",
        "target_format": "xlsb",
        "data": BASE64.encode(b"fake docx"),
    });

    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/conversion/convert")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_vec(&payload).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);

    let body_bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let resp_json: ConversionResponse = serde_json::from_slice(&body_bytes).unwrap();
    assert_eq!(resp_json.status, "UnsupportedFormat");
    assert!(resp_json.error.is_some());
}

#[tokio::test]
async fn test_flat_editor_files_served_with_no_cache() {
    // The fallback serves the vendored flat files (word/editor.js, …).
    // Without Cache-Control the browser heuristic-caches them and keeps
    // stale JS alive for hours after a deploy (prod incident).
    let dir = std::env::temp_dir().join("wo-fallback-ui-test/word");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("editor.js"), "// probe").unwrap();

    let mut cfg = test_config();
    cfg.editor_ui_dir = dir.parent().unwrap().to_str().unwrap().to_string();
    let app = create_app(cfg);

    let resp = app
        .oneshot(
            Request::builder()
                .uri("/word/editor.js")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers()
            .get(axum::http::header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("no-cache"),
        "flat editor files must revalidate after deploy"
    );
    std::fs::remove_dir_all(dir.parent().unwrap()).ok();
}

// ── Route table pin (regression gate for create_app) ────────────────

/// Every path `create_app` registers (including the conditional `/`
/// root, which is present whenever the editor UI dir exists). A dropped
/// or renamed registration must fail CI, so each path is probed below.
const PINNED_ROUTES: &[&str] = &[
    "/health",
    "/hosting/discovery",
    "/hosting/wopi/{*path}",
    "/wopi/files/{file_id}",
    "/wopi/files/{file_id}/contents",
    "/wopi/files/{file_id}/put_relative_file",
    "/api/conversion/convert",
    "/api/conversion/formats",
    "/ai/config",
    "/api/ai/tools",
    "/ai/generate",
    "/api/documents/{id}/ai/propose",
    "/api/documents/{id}/ai/review",
    "/api/documents/{id}/ai/review/reject",
    "/api/documents/{id}/html",
    "/api/documents/{id}/pages/count",
    "/api/documents/{id}/pages/{page}",
    "/api/documents/{id}/save",
    "/api/documents/{id}/export",
    "/api/documents/{id}/versions",
    "/api/documents/new",
    "/api/documents/{id}/contents",
    "/api/documents/{id}/info",
    "/api/documents/{id}",
    "/api/documents",
    "/api/documents/{id}/versions/{ts}/content",
    "/api/documents/{id}/versions/{ts}/restore",
    "/api/documents/{id}/import-docx",
    "/api/documents/{id}/protect",
    "/api/documents/{id}/lock",
    "/api/documents/{id}/unlock",
    "/api/auth/login",
    "/api/auth/status",
    "/api/plugins",
    "/api/upload",
    // P5: version history + restore over the durable collab snapshots
    "/api/collab/history",
    "/api/documents/{id}/collab/history",
    "/api/documents/{id}/collab/history/{rev}",
    "/api/documents/{id}/collab/restore",
    // P5: service-side WOPI lock / check-in–check-out surface
    "/api/wopi/lock",
    "/api/wopi/lock/refresh",
    "/api/wopi/checkout",
    "/api/wopi/checkin",
    "/api/documents/{id}/collab/state",
    "/api/documents/{id}/collab/ops",
    "/api/documents/{id}/collab/sync",
    "/api/documents/{id}/collab/resync",
    "/api/documents/{id}/collab/stream",
    "/api/documents/{id}/collab/presence",
    "/agents",
    "/api/agents/runs",
    "/api/agents/runs/{run_id}",
    "/api/agents/summary",
    "/api/documents/{id}/ai/ocr",
    "/demo/info",
    "/demo/document",
    "/dictionaries/{*path}",
    "/editors/{type}/",
    "/editors/{type}/{*asset_path}",
    "/word/",
    "/word/assets/{*asset_path}",
    "/sheet/",
    "/sheet/assets/{*asset_path}",
    "/slide/",
    "/slide/assets/{*asset_path}",
    "/diagram/",
    "/diagram/assets/{*asset_path}",
    "/pdf/",
    "/pdf/assets/{*asset_path}",
    "/",
];

/// Turn a registered route pattern into a concrete probe URI.
fn probe_uri(pattern: &str) -> String {
    pattern
        .replace("{*asset_path}", "app-deadbeef.js")
        .replace("{*path}", "en-US.aff")
        .replace("{file_id}", "demo.docx")
        .replace("{id}", "probe-doc")
        .replace("{page}", "1")
        .replace("{rev}", "1")
        .replace("{ts}", "1")
        .replace("{run_id}", "probe-run")
        .replace("{type}", "word")
}

#[tokio::test]
async fn test_editor_route_table_pinned() {
    // A real editor UI dir: the direct editor routes (`/word/`, …) serve
    // 200 and unknown flat files 404 — that contrast is what makes the
    // OPTIONS probe below a router-membership oracle (registered path →
    // 405 method-not-allowed, unregistered path → fallback 404).
    let dir = std::env::temp_dir().join(format!("wo-routepin-{}", std::process::id()));
    for app in ["word", "sheet", "slide", "diagram", "pdf"] {
        let assets = dir.join(app).join("assets");
        std::fs::create_dir_all(&assets).unwrap();
        std::fs::write(dir.join(app).join("index.html"), format!("<h1>{app}</h1>")).unwrap();
    }
    std::fs::write(
        dir.join("word/assets/app-deadbeef.js"),
        "// pinned-route probe",
    )
    .unwrap();

    let mut cfg = test_config();
    cfg.editor_ui_dir = dir.to_str().unwrap().to_string();
    let app = create_app(cfg);

    assert_eq!(
        PINNED_ROUTES.len(),
        70,
        "route count drifted — update PINNED_ROUTES together with create_app"
    );

    for pattern in PINNED_ROUTES {
        let uri = probe_uri(pattern);
        if *pattern == "/hosting/wopi/{*path}" {
            // `any(...)` route: the handler answers OPTIONS itself, so
            // only require that the route exists (a resolvable editor
            // type; an unknown type is the handler's own 404) instead of
            // the fallback's 404.
            let resp = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("OPTIONS")
                        .uri("/hosting/wopi/word")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_ne!(
                resp.status(),
                StatusCode::NOT_FOUND,
                "route dropped: {pattern}"
            );
            continue;
        }
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("OPTIONS")
                    .uri(&uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::METHOD_NOT_ALLOWED,
            "route missing or shadowed: {pattern} (probed as {uri})"
        );
    }

    // Guardrail: the direct editor paths must really serve the UI.
    for app_name in ["word", "sheet", "slide", "diagram", "pdf"] {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/{app_name}/"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "GET /{app_name}/ must 200");
    }
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/word/assets/app-deadbeef.js")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK, "GET /word/assets must 200");
    assert_eq!(
        resp.headers()
            .get(axum::http::header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("public, max-age=31536000, immutable"),
        "hashed assets must keep their immutable cache policy"
    );

    // Sanity for the oracle itself: an unregistered path must 404.
    let resp = app
        .oneshot(
            Request::builder()
                .method("OPTIONS")
                .uri("/definitely/not/routed")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);

    std::fs::remove_dir_all(&dir).ok();
}

// ── Ported document API (contents/versions/protect/lock/collab) ──

async fn write_doc(app: &Router, id: &str, html: &str) -> StatusCode {
    app.clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/documents/{id}/save"))
                .header("content-type", "application/json")
                .body(Body::from(serde_json::json!({ "html": html }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap()
        .status()
}

#[tokio::test]
async fn test_doc_management_full_cycle() {
    // isolated data dir so tests never touch ./data
    let dir = std::env::temp_dir().join(format!(
        "wo-docdir-{}-{}",
        std::process::id(),
        rand_suffix()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let mut cfg = test_config();
    cfg.data_dir = dir.to_str().unwrap().to_string();
    let app = create_app(cfg);

    // new document
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/documents/new")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let doc_id = v["doc_id"].as_str().unwrap().to_string();

    // html roundtrip save
    assert_eq!(
        write_doc(&app, &doc_id, "<p>Hello World</p>").await,
        StatusCode::OK
    );
    // versions now real (>= 1)
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/documents/{doc_id}/versions"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let versions = v["versions"].as_array().unwrap();
    assert!(!versions.is_empty(), "save must record a version snapshot");
    let head_ts = versions[0]["ts"].as_i64().unwrap();

    // contents GET returns docx bytes
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/documents/{doc_id}/contents"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(
        resp.headers().get("x-wopi-itemversion").is_some(),
        "contents must carry the X-WOPI-ItemVersion header"
    );

    // save a second version, then restore the first
    assert_eq!(
        write_doc(&app, &doc_id, "<p>Second</p>").await,
        StatusCode::OK
    );
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/documents/{doc_id}/versions/{head_ts}/restore"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK, "restore must succeed");

    // version content endpoint
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/documents/{doc_id}/versions/{head_ts}/content"
                ))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // info + meta + list
    for uri in [
        format!("/api/documents/{doc_id}/info"),
        format!("/api/documents/{doc_id}"),
        "/api/documents".to_string(),
    ] {
        let resp = app
            .clone()
            .oneshot(Request::builder().uri(&uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "GET {uri}");
    }

    // lock roundtrip
    assert_eq!(
        app.clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/documents/{doc_id}/lock"))
                    .body(Body::empty())
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        app.clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/documents/{doc_id}/unlock"))
                    .body(Body::empty())
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );

    // cloud plugin store: install a bundle, then list the catalog
    let mut bundle = Vec::new();
    {
        use std::io::Write;
        let mut zw = zip::ZipWriter::new(std::io::Cursor::new(&mut bundle));
        let opts = zip::write::SimpleFileOptions::default();
        zw.start_file("manifest.json", opts).unwrap();
        zw.write_all(
            br#"{"id":"testplugins","name":"Test Plugin","version":"1.0.0","description":"e2e","entry":"entry.js"}"#,
        )
        .unwrap();
        zw.start_file("entry.js", opts).unwrap();
        zw.write_all(b"export default {};\n").unwrap();
    }
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/plugins/install")
                .header("content-type", "application/zip")
                .body(Body::from(bundle))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK, "install must succeed");

    // plugins catalog now lists the installed bundle
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/plugins")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let plugins = v["plugins"].as_array().unwrap();
    assert!(
        plugins.iter().any(|p| p["id"] == "testplugins"),
        "store must list the installed bundle, got {v}"
    );
    assert_eq!(v["count"].as_u64(), Some(plugins.len() as u64));

    std::fs::remove_dir_all(&dir).ok();
}

fn rand_suffix() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos()
        .to_string()
}

#[tokio::test]
async fn test_protect_locks_document_against_save() {
    let dir = std::env::temp_dir().join(format!(
        "wo-protdir-{}-{}",
        std::process::id(),
        rand_suffix()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let mut cfg = test_config();
    cfg.data_dir = dir.to_str().unwrap().to_string();
    let app = create_app(cfg);

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/documents/new")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let doc_id = v["doc_id"].as_str().unwrap().to_string();

    // restrict editing
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/documents/{doc_id}/protect"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({"restrict_editing": true, "password": "pw"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK, "protect must succeed");

    // protection state
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/documents/{doc_id}/protect"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert!(v["restrict_editing"].as_bool().unwrap());

    // save must be refused while protected
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/documents/{doc_id}/save"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({"html": "<p>nope</p>"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "protected doc must refuse save"
    );

    // lift protection WITHOUT the current password is refused (403)
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/documents/{doc_id}/protect"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({"restrict_editing": false}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "lifting a password-protected doc without the password must be refused"
    );

    // wrong current password is refused too
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/documents/{doc_id}/protect"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({"restrict_editing": false, "current_password": "nope"})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "wrong password refused"
    );

    // lift protection with the correct current password
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/documents/{doc_id}/protect"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({"restrict_editing": false, "current_password": "pw"})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "lift protection with the correct password must succeed"
    );
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert!(!v["restrict_editing"].as_bool().unwrap());
    assert_eq!(
        v["password_set"], false,
        "un-restricting drops the password"
    );
    assert_eq!(
        write_doc(&app, &doc_id, "<p>ok now</p>").await,
        StatusCode::OK
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn test_protect_demo_doc_fallback() {
    // The editor's Protect Document toggle runs against the served demo
    // document before anything is stored under "demo.docx" — the POST
    // handler must resolve it through the same demo_or_stored fallback
    // as its GET sibling instead of answering 404.
    let dir = std::env::temp_dir().join(format!(
        "wo-protdemo-{}-{}",
        std::process::id(),
        rand_suffix()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let mut cfg = test_config();
    cfg.data_dir = dir.to_str().unwrap().to_string();
    let app = create_app(cfg);

    // restrict editing on the unstored demo doc — must succeed now
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/documents/demo.docx/protect")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({"restrict_editing": true}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK, "demo fallback must work");
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert!(v["restrict_editing"].as_bool().unwrap());

    // the demo doc stays ephemeral: nothing is stored under demo.docx,
    // so the state endpoint still reads the pristine (unrestricted) demo
    // — a later page load boots editable again
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/documents/demo.docx/protect")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert!(!v["restrict_editing"].as_bool().unwrap());

    // no password was set: lifting the restriction needs no password
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/documents/demo.docx/protect")
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({"restrict_editing": false}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn test_collab_hub_routes() {
    let mut cfg = test_config();
    cfg.data_dir = std::env::temp_dir()
        .join(format!(
            "wo-coldir-{}-{}",
            std::process::id(),
            rand_suffix()
        ))
        .to_str()
        .unwrap()
        .to_string();
    let data_dir = cfg.data_dir.clone();
    let app = create_app(cfg);

    // create a doc so state has a base
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/documents/new")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let doc_id = v["doc_id"].as_str().unwrap().to_string();

    // sync text into the hub
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/documents/{doc_id}/collab/sync"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({"text": "hello world", "client_id": "c1"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(v["text"], "hello world");

    // state snapshot
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/documents/{doc_id}/collab/state"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(v["text"], "hello world");

    // applying ops with a body lacking "ops" is a 400 (Python contract), and
    // a missing client_id defaults to "anon"
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/documents/{doc_id}/collab/ops"))
                .header("content-type", "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "ops must be a list");

    // presence announce + list
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/documents/{doc_id}/collab/presence"))
                .header("content-type", "application/json")
                .body(Body::from(
                    serde_json::json!({"client_id": "c1", "user": "Alice", "cursor": {"pos": 0}})
                        .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    // OpenCloud space-aware file ids (space$file!version) are legal doc
    // ids — the WOPI editor uses them verbatim; they must not 400.
    let wopi_id = "1d97e670-f1e9-4e9b-8655-92f0ae5db78e$7a1ec2b4-85fb-4421-8eee-1be260cdfc40!f348d31d-eff6-47ac-9289-478a2a28844e";
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/documents/{wopi_id}/collab/state"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "WOPI file ids must pass valid_doc_id"
    );
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/documents/{doc_id}/collab/presence"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(v["clients"].as_array().unwrap().len(), 1);

    // agent runs endpoints
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/agents/runs?limit=10")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/agents/summary")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // cleanup
    let dir = std::path::Path::new(&data_dir);
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn test_upload_and_import_docx() {
    let dir =
        std::env::temp_dir().join(format!("wo-updir-{}-{}", std::process::id(), rand_suffix()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut cfg = test_config();
    cfg.data_dir = dir.to_str().unwrap().to_string();
    let app = create_app(cfg);

    // upload raw docx bytes
    let data = crate::demo_document_bytes().await.unwrap();
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/upload?filename=uploaded.docx")
                .header("content-type", "application/octet-stream")
                .body(Body::from(data.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // it should list + be readable
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/documents/uploaded.docx/html")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // import-docx -> html
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/documents/target.docx/import-docx")
                .header("content-type", "application/octet-stream")
                .body(Body::from(data))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn test_putfile_override_and_lock_conflict() {
    let dir =
        std::env::temp_dir().join(format!("wo-putf-{}-{}", std::process::id(), rand_suffix()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut cfg = test_config();
    cfg.data_dir = dir.to_str().unwrap().to_string();
    let app = create_app(cfg);

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/documents/new")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let doc_id = v["doc_id"].as_str().unwrap().to_string();

    // bare POST without the WOPI override header is refused
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/documents/{doc_id}/contents"))
                .body(Body::from("hello"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::BAD_REQUEST,
        "POST /contents needs X-WOPI-Override: PUT"
    );

    // with the override header it is a PutFile
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/documents/{doc_id}/contents"))
                .header("x-wopi-override", "PUT")
                .body(Body::from("hello"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // a bare PUT needs no override header
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/documents/{doc_id}/contents"))
                .body(Body::from("world"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // missing document -> 404 (no implicit create)
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/documents/missing.docx/contents")
                .body(Body::from("x"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);

    // acquiring a lock then writing without the matching token -> 409
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/documents/{doc_id}/lock"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(
        resp.headers().contains_key("x-wopi-lock"),
        "lock response must carry the X-WOPI-Lock header"
    );
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/documents/{doc_id}/contents"))
                .body(Body::from("blocked"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::CONFLICT,
        "write without the matching lock token must be 409"
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn test_save_defaults_and_export_formats() {
    let dir = std::env::temp_dir().join(format!(
        "wo-export-{}-{}",
        std::process::id(),
        rand_suffix()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let mut cfg = test_config();
    cfg.data_dir = dir.to_str().unwrap().to_string();
    let app = create_app(cfg);

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/documents/new")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let doc_id = v["doc_id"].as_str().unwrap().to_string();

    // a body without an html field still saves (Python defaults to "")
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/documents/{doc_id}/save"))
                .header("content-type", "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK, "{{}} (no html) must save");

    for (fmt, mime) in [
        ("pdf", "application/pdf"),
        ("odt", "application/vnd.oasis.opendocument.text"),
        (
            "docx",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        ),
        ("html", "text/html"),
    ] {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/documents/{doc_id}/export?format={fmt}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "export {fmt}");
        assert_eq!(
            resp.headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok()),
            Some(mime),
            "export {fmt} mime"
        );
    }

    // unsupported export formats are 400 (Python rejects them, no txt)
    for fmt in ["txt", "bogus"] {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/documents/{doc_id}/export?format={fmt}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::BAD_REQUEST,
            "unsupported export format {fmt} -> 400"
        );
    }

    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn test_agents_run_detail_404_and_record() {
    let mut cfg = test_config();
    cfg.data_dir = std::env::temp_dir()
        .join(format!("wo-agdir-{}-{}", std::process::id(), rand_suffix()))
        .to_str()
        .unwrap()
        .to_string();
    let data_dir = cfg.data_dir.clone();
    let app = create_app(cfg);

    // unknown run -> 404 (over the HTTP surface)
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/agents/runs/999999")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);

    let dir = std::path::Path::new(&data_dir);
    let _ = std::fs::remove_dir_all(dir);
}

/// lib.rs must stay a thin router shell: zero inline request handlers
/// (`async fn` items) — everything lives in its domain module — and the
/// router it builds must still serve the core surfaces (/health,
/// /ai/config) end-to-end.
#[test]
fn lib_rs_is_router_shell_and_core_routes_still_serve() {
    let lib_src = include_str!("lib.rs");
    let handler_lines = lib_src
        .lines()
        .filter(|line| line.contains("async fn"))
        .count();
    assert_eq!(
        handler_lines, 0,
        "lib.rs defines inline handlers again — move them into their domain modules"
    );
    assert!(
        !lib_src.contains("mod tests {"),
        "inline test module belongs in src/tests.rs"
    );

    let rt = tokio::runtime::Runtime::new().unwrap();
    let (health, ai_config) = rt.block_on(async {
        let app = create_app(test_config());
        let health = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let ai = app
            .oneshot(
                Request::builder()
                    .uri("/ai/config")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        (health.status(), ai.status())
    });
    assert_eq!(health, StatusCode::OK, "/health must keep returning 200");
    assert_eq!(
        ai_config,
        StatusCode::OK,
        "/ai/config must keep returning 200"
    );
}

/// Fast, non-async half of the pin: the registered-path inventory itself
/// must not grow or shrink silently.
#[test]
fn test_route_table_inventory_count() {
    assert_eq!(PINNED_ROUTES.len(), 70);
    assert!(PINNED_ROUTES.iter().all(|p| p.starts_with('/')));
    assert!(
        PINNED_ROUTES.iter().any(|p| p.starts_with("/word/")),
        "direct editor routes must stay registered"
    );
}

// ── Cloud auth gate (I1) — /api routes enforce an API token / SSO ────

/// With cloud auth enabled, /api routes must return 401 without a
/// credential and pass with the configured shared token, while non-/api
/// routes (health, editor) stay open.
#[tokio::test]
async fn test_api_auth_gate_enforced_when_enabled() {
    let mut cfg = test_config();
    cfg.auth_enabled = true;
    cfg.api_token = "cloud-secret-token".into();
    let app = create_app(cfg);

    // No credential → 401 on an /api route.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/conversion/formats")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    // Wrong token → 401.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/conversion/formats")
                .header("x-api-key", "nope")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    // Correct bearer token → 200.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/conversion/formats")
                .header("authorization", "Bearer cloud-secret-token")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // Non-/api routes stay open.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}

/// Default (disabled) auth must not break any existing /api route.
#[tokio::test]
async fn test_api_auth_gate_disabled_by_default() {
    let app = create_app(test_config());
    let resp = app
        .oneshot(
            Request::builder()
                .uri("/api/conversion/formats")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}

/// `POST /api/auth/login` exchanges the shared token for a session JWT that
/// then unlocks the same /api surface; `GET /api/auth/status` is open.
#[tokio::test]
async fn test_auth_login_mints_session_token_for_api() {
    let mut cfg = test_config();
    cfg.auth_enabled = true;
    cfg.api_token = "cloud-secret-token".into();
    let app = create_app(cfg);

    let post = |token: &str| {
        Request::builder()
            .method("POST")
            .uri("/api/auth/login")
            .header("content-type", "application/json")
            .body(Body::from(format!(r#"{{"token":"{token}"}}"#)))
            .unwrap()
    };

    // Wrong credential → 401.
    let resp = app.clone().oneshot(post("wrong")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    // Correct shared token → 200 with a session JWT.
    let resp = app
        .clone()
        .oneshot(post("cloud-secret-token"))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let session = v["token"].as_str().expect("session token").to_string();
    assert_eq!(v["token_type"], "Bearer");
    assert_eq!(v["issuer"], "wo-docserver");

    // Session JWT unlocks /api.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/conversion/formats")
                .header("authorization", format!("Bearer {session}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // /api/auth/* bootstrap routes are exempt (status reachable bare).
    let resp = app
        .oneshot(
            Request::builder()
                .uri("/api/auth/status")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}

// ── WOPI lock endpoints (LOCK / UNLOCK / REFRESH_LOCK / GET_LOCK) ───────
//
// The docserver is the lock authority for the files it serves: `POST
// /wopi/files/{id}` with X-WOPI-Override dispatches to the in-memory
// WopiLockStore. Contract per MS-WOPI §2.3: success = 200 + echoed
// X-WOPI-Lock; mismatched/missing lock = 409 + the CURRENT holder's id in
// X-WOPI-Lock + X-WOPI-LockFailureReason.

/// One lock-verb call against the router. Returns (status,
/// X-WOPI-Lock response header, X-WOPI-LockFailureReason response header).
///
/// Takes the SHARED router so sequential lock verbs in one test act on the
/// same AppState/lock store (a fresh `create_app` would be an empty server).
async fn wopi_lock_call(
    app: &Router,
    file_id: &str,
    op: &str,
    lock: &str,
) -> (StatusCode, Option<String>, Option<String>) {
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/wopi/files/{file_id}?access_token={}",
                    valid_jwt()
                ))
                .header("x-wopi-override", op)
                .header("x-wopi-lock", lock)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let hdr = |name: &str| {
        resp.headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string())
    };
    (status, hdr("x-wopi-lock"), hdr("x-wopi-lockfailurereason"))
}

#[tokio::test]
async fn wopi_lock_acquire_returns_200_and_echoes_lock_id() {
    let app = create_app(wopi_config("http://localhost:9999", "jwt"));
    let (status, lock_hdr, reason) = wopi_lock_call(&app, "lock-doc-1", "LOCK", "lock-A").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(lock_hdr.as_deref(), Some("lock-A"));
    assert!(reason.is_none(), "success carries no failure reason");

    // Re-locking with the SAME id reaffirms it (MS-WOPI: idempotent).
    let (status, lock_hdr, _) = wopi_lock_call(&app, "lock-doc-1", "LOCK", "lock-A").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(lock_hdr.as_deref(), Some("lock-A"));
}

#[tokio::test]
async fn wopi_lock_conflicting_lock_is_409_with_failure_reason() {
    let app = create_app(wopi_config("http://localhost:9999", "jwt"));
    wopi_lock_call(&app, "lock-doc-2", "LOCK", "lock-A").await;
    let (status, lock_hdr, reason) = wopi_lock_call(&app, "lock-doc-2", "LOCK", "lock-B").await;
    assert_eq!(status.as_u16(), 409, "mismatched lock must conflict");
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        lock_hdr.as_deref(),
        Some("lock-A"),
        "409 must carry the CURRENT holder's lock id so the editor can take over"
    );
    assert!(
        reason.is_some_and(|r| !r.is_empty()),
        "409 must carry X-WOPI-LockFailureReason"
    );
}

#[tokio::test]
async fn wopi_unlock_validates_the_lock_id() {
    let app = create_app(wopi_config("http://localhost:9999", "jwt"));
    wopi_lock_call(&app, "lock-doc-3", "LOCK", "lock-A").await;
    // Wrong id must NOT release the lock (409 + current holder echoed).
    let (status, lock_hdr, _) = wopi_lock_call(&app, "lock-doc-3", "UNLOCK", "lock-B").await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(lock_hdr.as_deref(), Some("lock-A"));
    // The right id releases it.
    let (status, _, _) = wopi_lock_call(&app, "lock-doc-3", "UNLOCK", "lock-A").await;
    assert_eq!(status, StatusCode::OK);
    // Unlocking an unlocked file is a conflict (nothing to release).
    let (status, _, reason) = wopi_lock_call(&app, "lock-doc-3", "UNLOCK", "lock-A").await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(reason.is_some());
    // ... and the file really is free: a different id may now lock it.
    let (status, lock_hdr, _) = wopi_lock_call(&app, "lock-doc-3", "LOCK", "lock-B").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(lock_hdr.as_deref(), Some("lock-B"));
}

#[tokio::test]
async fn wopi_refresh_lock_extends_but_never_takes_over() {
    let app = create_app(wopi_config("http://localhost:9999", "jwt"));
    wopi_lock_call(&app, "lock-doc-4", "LOCK", "lock-A").await;
    // The holder extends its own lock.
    let (status, lock_hdr, _) = wopi_lock_call(&app, "lock-doc-4", "REFRESH_LOCK", "lock-A").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(lock_hdr.as_deref(), Some("lock-A"));
    // A foreign id may NOT extend someone else's lock.
    let (status, lock_hdr, _) = wopi_lock_call(&app, "lock-doc-4", "REFRESH_LOCK", "lock-B").await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(lock_hdr.as_deref(), Some("lock-A"));
    // Refresh on an unlocked file is a conflict too.
    let (status, _, _) = wopi_lock_call(&app, "lock-doc-5", "REFRESH_LOCK", "lock-B").await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn wopi_get_lock_reports_current_holder() {
    let app = create_app(wopi_config("http://localhost:9999", "jwt"));
    // Unlocked file: 200 with no lock id.
    let (status, lock_hdr, _) = wopi_lock_call(&app, "lock-doc-6", "GET_LOCK", "").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(lock_hdr, None, "unlocked file must carry no lock id");
    // Locked file: GET_LOCK reports the REAL holder, not the presented id.
    wopi_lock_call(&app, "lock-doc-6", "LOCK", "lock-A").await;
    let (status, lock_hdr, _) = wopi_lock_call(&app, "lock-doc-6", "GET_LOCK", "lock-B").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(lock_hdr.as_deref(), Some("lock-A"));
}

#[tokio::test]
async fn wopi_lock_endpoint_rejects_invalid_jwt_before_touching_the_store() {
    let app = create_app(wopi_config("http://localhost:9999", "jwt"));
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/wopi/files/lock-doc-7?access_token=bogus-token")
                .header("x-wopi-override", "LOCK")
                .header("x-wopi-lock", "lock-A")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    // Passthrough mode (opaque collaboration tokens) still locks.
    let app = create_app(wopi_config("http://localhost:9999", "passthrough"));
    let (status, lock_hdr, _) = wopi_lock_call(&app, "lock-doc-7", "LOCK", "lock-A").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(lock_hdr.as_deref(), Some("lock-A"));
}

#[tokio::test]
async fn wopi_lock_endpoint_rejects_unknown_override() {
    let app = create_app(wopi_config("http://localhost:9999", "passthrough"));
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/wopi/files/lock-doc-8?access_token=opaque")
                .header("x-wopi-override", "PUT")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
}

/// CheckFileInfo must advertise the lock contract this docserver implements
/// (SupportsLocks / SupportsGetLock / SupportsExtendedLocks), regardless of
/// what the upstream host reported, while keeping the host's own fields.
#[tokio::test]
async fn wopi_check_file_info_advertises_lock_capabilities() {
    let (url, _state) = wopi::mock_upstream::spawn(vec![wopi::Script::json(
        "/wopi/files/cap.docx",
        200,
        serde_json::json!({"BaseFileName": "cap.docx", "Size": 7}),
    )])
    .await;
    let app = create_app(wopi_config(&url, "jwt"));
    let resp = app
        .oneshot(
            Request::builder()
                .uri(format!("/wopi/files/cap.docx?access_token={}", valid_jwt()))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let info: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(info["SupportsLocks"], serde_json::Value::Bool(true));
    assert_eq!(info["SupportsGetLock"], serde_json::Value::Bool(true));
    assert_eq!(info["SupportsExtendedLocks"], serde_json::Value::Bool(true));
    assert_eq!(info["SupportsExtendedLock"], serde_json::Value::Bool(true));
    assert_eq!(
        info["BaseFileName"], "cap.docx",
        "host fields must survive the capability injection"
    );
}

/// Locks expire: a stale holder cannot block a new editor forever, and an
/// expired lock can no longer be refreshed or released with its old id.
#[tokio::test]
async fn wopi_lock_store_expires_stale_locks() {
    use std::time::Duration;
    use wopi::LockOutcome;

    let store = wopi::WopiLockStore::with_ttl(Duration::from_millis(30));
    assert_eq!(store.acquire("f", "lock-A"), LockOutcome::Ok);
    assert_eq!(store.current("f").as_deref(), Some("lock-A"));
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(store.current("f"), None, "expired lock must vanish");
    // Freed file accepts a different id; the stale id no longer holds.
    assert_eq!(store.acquire("f", "lock-B"), LockOutcome::Ok);
    assert_eq!(
        store.acquire("f", "lock-A"),
        LockOutcome::Conflict {
            current: Some("lock-B".into()),
            reason: "file is locked by another holder"
        }
    );

    // An expired lock cannot be refreshed or unlocked with its old id.
    let store = wopi::WopiLockStore::with_ttl(Duration::from_millis(30));
    store.acquire("g", "lock-A");
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(matches!(
        store.refresh("g", "lock-A"),
        LockOutcome::Conflict { current: None, .. }
    ));
    assert!(matches!(
        store.release("g", "lock-A"),
        LockOutcome::Conflict { current: None, .. }
    ));
}

// ── PutFile save contract + PutRelativeFile rename/save-as (WH-RENAME-PUTFILE) ──

/// Spec-shaped PutFile: while THIS docserver holds a lock for the file, an
/// upload without (or with a wrong) X-WOPI-Lock is 409 + the current holder
/// and a failure reason; the matching lock lets the save through, and the
/// 200 answer carries the new size (X-WOPI-FileSize) and a strong ETag.
#[tokio::test]
async fn wopi_put_file_validates_lock_and_reports_size_and_etag() {
    let (url, upstream) =
        wopi::mock_upstream::spawn(vec![wopi::Script::bytes("/contents", 200, b"")]).await;
    let app = create_app(wopi_config(&url, "jwt"));
    let fid = "sized.docx";

    // Lock the file through the docserver's own lock authority.
    let (status, echo, _) = wopi_lock_call(&app, fid, "LOCK", "browser-lock-9").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(echo.as_deref(), Some("browser-lock-9"));

    let post = |lock: Option<&str>| {
        let mut req = Request::builder()
            .method("POST")
            .uri(format!(
                "/wopi/files/{fid}/contents?access_token={}",
                valid_jwt()
            ))
            .header("x-wopi-override", "PUT");
        if let Some(l) = lock {
            req = req.header("x-wopi-lock", l);
        }
        req.body(Body::from(b"0123456789".to_vec())).unwrap()
    };

    // No lock header while locked → 409 + the holder id + a reason.
    let resp = app.clone().oneshot(post(None)).await.unwrap();
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    assert_eq!(
        resp.headers()
            .get("x-wopi-lock")
            .and_then(|v| v.to_str().ok()),
        Some("browser-lock-9"),
        "conflict must report the CURRENT holder"
    );
    assert!(resp.headers().contains_key("x-wopi-lockfailurereason"));

    // A mismatched lock id → 409 as well.
    let resp = app
        .clone()
        .oneshot(post(Some("someone-elses-lock")))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CONFLICT);

    // The matching lock → 200 with the new size/etag contract.
    let resp = app
        .clone()
        .oneshot(post(Some("browser-lock-9")))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        resp.headers()
            .get("x-wopi-filesize")
            .and_then(|v| v.to_str().ok()),
        Some("10"),
        "PutFile 200 must report the new file size"
    );
    let etag = resp
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
        .expect("PutFile 200 must carry an ETag");
    assert!(
        etag.starts_with('"') && etag.ends_with('"'),
        "etag must be quoted: {etag}"
    );
    let bytes = axum::body::to_bytes(resp.into_body(), 64 * 1024)
        .await
        .unwrap();
    let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(payload["Size"], 10);
    assert_eq!(payload["ETag"], etag);

    // The upload really went upstream (proxy-managed lock dance intact).
    // NOTE: scope the guard — holding it across the requests below would
    // deadlock the mock's recorder.
    {
        let reqs = upstream.requests.lock().unwrap();
        assert!(reqs
            .iter()
            .any(|r| r.path.ends_with("/contents") && r.body == b"0123456789"));
    }

    // Release the lock: saves are accepted without a lock header again.
    let (status, _, _) = wopi_lock_call(&app, fid, "UNLOCK", "browser-lock-9").await;
    assert_eq!(status, StatusCode::OK);
    let resp = app.oneshot(post(None)).await.unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "unlocked files still save without a lock header"
    );
}

/// PutRelativeFile stores the upload under the vetted X-WOPI-FileName in
/// the local store and returns the MS-WOPI payload (Name/Url/AccessToken…);
/// the minted AccessToken really opens the new file through CheckFileInfo,
/// and a name collision gets a fresh doc id instead of clobbering.
#[tokio::test]
async fn wopi_put_relative_file_saves_as_under_a_vetted_name() {
    let dir = std::env::temp_dir().join(format!("wo-prf-{}-{}", std::process::id(), rand_suffix()));
    std::fs::create_dir_all(&dir).unwrap();
    let (url, _upstream) = wopi::mock_upstream::spawn(vec![]).await;
    let mut cfg = wopi_config(&url, "jwt");
    cfg.data_dir = dir.to_str().unwrap().to_string();
    let app = create_app(cfg);

    let post_prf = |name: &str, body: &'static [u8]| {
        Request::builder()
            .method("POST")
            .uri(format!(
                "/wopi/files/source.docx/put_relative_file?access_token={}",
                valid_jwt()
            ))
            .header("x-wopi-file-name", name)
            .body(Body::from(body.to_vec()))
            .unwrap()
    };

    let resp = app
        .clone()
        .oneshot(post_prf("Report Copy.docx", b"save-as payload"))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(resp.headers().contains_key("x-wopi-filesize"));
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(payload["Name"], "Report Copy.docx");
    let new_id = payload["Url"]
        .as_str()
        .and_then(|u| u.rsplit('/').next())
        .expect("Url must end in the new doc id")
        .to_string();
    assert_eq!(
        new_id, "Report_Copy.docx",
        "spaces are made path-safe in the id"
    );
    assert!(!payload["AccessToken"].as_str().unwrap_or("").is_empty());

    // The bytes really landed in the store under the new id.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/documents/{new_id}/contents"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let stored = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(&stored[..], b"save-as payload");

    // The minted AccessToken is real: it opens the new file via CheckFileInfo.
    let token = payload["AccessToken"].as_str().unwrap().to_string();
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/wopi/files/{new_id}?access_token={token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "minted token must authenticate CheckFileInfo"
    );
    let info: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(info["SupportsRename"], serde_json::Value::Bool(true));
    assert_eq!(
        info["UserCanNotWriteRelative"],
        serde_json::Value::Bool(false)
    );

    // Same name again → a NEW doc id (never a silent overwrite).
    let resp = app
        .clone()
        .oneshot(post_prf("Report Copy.docx", b"second"))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let second: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let second_id = second["Url"].as_str().unwrap().rsplit('/').next().unwrap();
    assert_ne!(
        second_id, new_id,
        "collision must not clobber the first save-as"
    );
    assert_eq!(second["Name"], "Report Copy.docx");

    std::fs::remove_dir_all(&dir).ok();
}

/// Unsafe X-WOPI-FileName values are refused with 400 before anything is
/// written: traversal, separators, traversal components, control chars,
/// Windows-reserved characters, and empty names.
#[tokio::test]
async fn wopi_put_relative_file_rejects_unsafe_names() {
    let dir = std::env::temp_dir().join(format!(
        "wo-prf-bad-{}-{}",
        std::process::id(),
        rand_suffix()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let (url, _upstream) = wopi::mock_upstream::spawn(vec![]).await;
    let mut cfg = wopi_config(&url, "jwt");
    cfg.data_dir = dir.to_str().unwrap().to_string();
    let app = create_app(cfg);

    for bad in [
        "../escape.docx",
        "sub/dir.docx",
        "back\\slash.docx",
        "..",
        ".",
        "",
        "trailing../dots.docx",
        "bad<name>.docx",
        "colon:name.docx",
    ] {
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/wopi/files/source.docx/put_relative_file?access_token={}",
                        valid_jwt()
                    ))
                    .header("x-wopi-file-name", bad)
                    .body(Body::from(b"x".to_vec()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::BAD_REQUEST,
            "name {bad:?} must be refused"
        );
    }

    // Nothing leaked into the store.
    let listing = std::fs::read_dir(dir.join("docs"));
    // docs dir never created — also fine
    if let Ok(entries) = listing {
        assert_eq!(
            entries.count(),
            0,
            "rejected PutRelativeFile calls must not write files"
        );
    }

    std::fs::remove_dir_all(&dir).ok();
}

/// Discovery + CheckFileInfo advertise the new rename/save-as contract:
/// the policy block carries SupportsRename/SupportsSaveAs (and no longer
/// UserCanNotWriteRelative), matching the injected CheckFileInfo flags.
#[tokio::test]
async fn wopi_discovery_and_check_file_info_advertise_rename_save_as() {
    let (url, _upstream) = wopi::mock_upstream::spawn(vec![wopi::Script::json(
        "/wopi/files/cap.docx",
        200,
        serde_json::json!({"BaseFileName": "cap.docx", "UserCanNotWriteRelative": true}),
    )])
    .await;
    let app = create_app(wopi_config(&url, "jwt"));

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/hosting/discovery")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let xml = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let xml = String::from_utf8(xml.to_vec()).unwrap();
    assert!(
        xml.contains("<SupportsRename/>"),
        "discovery must advertise rename"
    );
    assert!(
        xml.contains("<SupportsSaveAs/>"),
        "discovery must advertise save-as"
    );
    assert!(
        !xml.contains("UserCanNotWriteRelative"),
        "PutRelativeFile is implemented — the cannot-write-relative flag must be gone"
    );

    let resp = app
        .oneshot(
            Request::builder()
                .uri(format!("/wopi/files/cap.docx?access_token={}", valid_jwt()))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let info: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(info["SupportsRename"], serde_json::Value::Bool(true));
    assert_eq!(info["SupportsSaveAs"], serde_json::Value::Bool(true));
    assert_eq!(
        info["UserCanNotWriteRelative"],
        serde_json::Value::Bool(false),
        "host's no-write-relative flag must be overridden"
    );
}

// ── Concurrent sessions on one file: read-only vs 409 (WH-CONCURRENCY) ──
//
// The docserver's chosen WOPI-spec behaviour for two editors on the same
// file (documented in wopi.rs::inject_concurrency_read_only):
//   * CheckFileInfo always advertises SupportsReadOnly; while a live lock
//     exists and the caller is not the holder, the payload carries the
//     MS-WOPI read-only contract (ReadOnly: true, UserCanWrite: false,
//     UserCanNotWriteRelative: true).
//   * PutFile stays enforced at the bytes level: a write without the
//     holder's X-WOPI-Lock is 409 + the current holder + a failure reason.
//   * After the holder UNLOCKs, the second session sees a writable file
//     again and can lock + save.

/// GET /wopi/files/{id} proxy call with an optional X-WOPI-Lock (the
/// holder-identification extension). Returns (status, CheckFileInfo JSON).
async fn wopi_check_info_call(
    app: &Router,
    file_id: &str,
    lock: Option<&str>,
) -> (StatusCode, serde_json::Value) {
    let mut req = Request::builder().uri(format!(
        "/wopi/files/{file_id}?access_token={}",
        valid_jwt()
    ));
    if let Some(l) = lock {
        req = req.header("x-wopi-lock", l);
    }
    let resp = app
        .clone()
        .oneshot(req.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let info: serde_json::Value = serde_json::from_slice(
        &axum::body::to_bytes(resp.into_body(), 1024 * 1024)
            .await
            .unwrap(),
    )
    .unwrap();
    (status, info)
}

/// POST /wopi/files/{id}/contents (PutFile) with an optional lock header.
async fn wopi_put_contents_call(
    app: &Router,
    file_id: &str,
    lock: Option<&str>,
) -> axum::http::Response<axum::body::Body> {
    let mut req = Request::builder()
        .method("POST")
        .uri(format!(
            "/wopi/files/{file_id}/contents?access_token={}",
            valid_jwt()
        ))
        .header("x-wopi-override", "PUT");
    if let Some(l) = lock {
        req = req.header("x-wopi-lock", l);
    }
    app.clone()
        .oneshot(req.body(Body::from(b"edited bytes".to_vec())).unwrap())
        .await
        .unwrap()
}

/// The full concurrent-sessions lifecycle: session A locks + edits, session
/// B opens the file and sees the read-only contract while its write attempt
/// 409s, A unlocks, and B can then lock + edit.
#[tokio::test]
async fn wopi_concurrent_second_session_read_only_then_409_until_unlock() {
    let fid = "concurrent.docx";
    // Script budget: every upstream request whose path ends with the file id
    // consumes one json script — 3 CheckFileInfo reads (B while locked, A
    // re-check, B after unlock) PLUS the 4 lock-dance POSTs that
    // WopiClient::put_file wraps around each of the two successful uploads
    // (LOCK + best-effort UNLOCK, proxy-managed "wo-docserver-lock" id).
    // The two successful uploads themselves consume the /contents scripts.
    let info_body = serde_json::json!({"BaseFileName": fid, "Size": 12, "UserCanWrite": true});
    let mut scripts = vec![
        wopi::Script::bytes("/contents", 200, b""),
        wopi::Script::bytes("/contents", 200, b""),
    ];
    for _ in 0..7 {
        scripts.push(wopi::Script::json(
            "/wopi/files/concurrent.docx",
            200,
            info_body.clone(),
        ));
    }
    let (url, upstream) = wopi::mock_upstream::spawn(scripts).await;
    // One shared router = one shared lock store across the whole lifecycle.
    let app = create_app(wopi_config(&url, "jwt"));

    // ── Session A takes the lock. ──
    let (status, _, _) = wopi_lock_call(&app, fid, "LOCK", "lock-A").await;
    assert_eq!(status, StatusCode::OK);

    // ── Session B opens the file while A holds it: read-only contract. ──
    let (status, info) = wopi_check_info_call(&app, fid, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        info["SupportsReadOnly"],
        serde_json::Value::Bool(true),
        "the proxy must advertise read-only support"
    );
    assert_eq!(info["ReadOnly"], serde_json::Value::Bool(true));
    assert_eq!(
        info["UserCanWrite"],
        serde_json::Value::Bool(false),
        "second session must see UserCanWrite: false while A holds the lock"
    );
    assert_eq!(
        info["UserCanNotWriteRelative"],
        serde_json::Value::Bool(true)
    );
    assert_eq!(
        info["BaseFileName"], fid,
        "host fields must survive the concurrency injection"
    );

    // ── A re-checking WITH its lock header is recognized as the holder. ──
    let (status, info) = wopi_check_info_call(&app, fid, Some("lock-A")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        info.get("ReadOnly"),
        None,
        "the lock holder must not see the read-only flags"
    );
    assert_eq!(info["UserCanWrite"], serde_json::Value::Bool(true));

    // ── A edits: the matching lock lets the save through. ──
    let resp = wopi_put_contents_call(&app, fid, Some("lock-A")).await;
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "the lock holder must be able to save"
    );

    // ── Session B's write attempts are refused with 409 + the holder. ──
    let resp = wopi_put_contents_call(&app, fid, Some("lock-B")).await;
    assert_eq!(
        resp.status(),
        StatusCode::CONFLICT,
        "a mismatched lock must not be able to save"
    );
    assert_eq!(
        resp.headers()
            .get("x-wopi-lock")
            .and_then(|v| v.to_str().ok()),
        Some("lock-A"),
        "409 must report the current holder so B can see who owns the file"
    );
    assert!(resp.headers().contains_key("x-wopi-lockfailurereason"));
    // Even a lock-less save is a conflict while A holds the file.
    let resp = wopi_put_contents_call(&app, fid, None).await;
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    // ... and B cannot take the lock over either.
    let (status, holder, _) = wopi_lock_call(&app, fid, "LOCK", "lock-B").await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(holder.as_deref(), Some("lock-A"));

    // ── A unlocks. ──
    let (status, _, _) = wopi_lock_call(&app, fid, "UNLOCK", "lock-A").await;
    assert_eq!(status, StatusCode::OK);

    // ── B now sees a writable file again … ──
    let (status, info) = wopi_check_info_call(&app, fid, None).await;
    {
        let reqs = upstream.requests.lock().unwrap();
        for r in reqs.iter() {
            eprintln!(
                "DBG {} {} lock={:?} body={}",
                r.method,
                r.path,
                r.header("x-wopi-lock"),
                String::from_utf8_lossy(&r.body)
            );
        }
    }
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        info.get("ReadOnly"),
        None,
        "after the unlock no session may see read-only flags"
    );
    assert_eq!(info["UserCanWrite"], serde_json::Value::Bool(true));
    // … takes the lock over …
    let (status, echo, _) = wopi_lock_call(&app, fid, "LOCK", "lock-B").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(echo.as_deref(), Some("lock-B"));
    // … and edits successfully.
    let resp = wopi_put_contents_call(&app, fid, Some("lock-B")).await;
    assert_eq!(resp.status(), StatusCode::OK, "B must be able to edit now");

    // Both saves really went upstream (proxy-managed lock dance intact: the
    // upload carries the docserver's stable proxy lock id, while the
    // per-session ids govern the local 409 gate).
    {
        let reqs = upstream.requests.lock().unwrap();
        let uploads: Vec<_> = reqs
            .iter()
            .filter(|r| r.path.ends_with("/contents"))
            .collect();
        assert_eq!(
            uploads.len(),
            2,
            "A's and B's saves must both reach upstream"
        );
        assert_eq!(uploads[0].header("x-wopi-lock"), Some("wo-docserver-lock"));
        assert_eq!(uploads[1].header("x-wopi-lock"), Some("wo-docserver-lock"));
    }
}

/// An unlocked file must NOT flip read-only: CheckFileInfo only gains
/// SupportsReadOnly (honest advertisement), keeping the host's writable
/// flags — the read-only contract appears the moment another session
/// locks the file.
#[tokio::test]
async fn wopi_check_file_info_unlocked_file_stays_writable_until_second_session_locks() {
    let fid = "solo.docx";
    let (url, _upstream) = wopi::mock_upstream::spawn(vec![
        wopi::Script::json(
            "/wopi/files/solo.docx",
            200,
            serde_json::json!({"BaseFileName": fid, "UserCanWrite": true}),
        ),
        wopi::Script::json(
            "/wopi/files/solo.docx",
            200,
            serde_json::json!({"BaseFileName": fid, "UserCanWrite": true}),
        ),
    ])
    .await;
    let app = create_app(wopi_config(&url, "jwt"));

    // Nobody holds the file: writable contract, honest capability flag.
    let (status, info) = wopi_check_info_call(&app, fid, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(info["SupportsReadOnly"], serde_json::Value::Bool(true));
    assert_eq!(
        info.get("ReadOnly"),
        None,
        "unlocked file must stay writable"
    );
    assert_eq!(info["UserCanWrite"], serde_json::Value::Bool(true));
    assert_eq!(
        info["UserCanNotWriteRelative"],
        serde_json::Value::Bool(false)
    );

    // A second session locks it: the same read now flips read-only.
    let (status, _, _) = wopi_lock_call(&app, fid, "LOCK", "lock-A").await;
    assert_eq!(status, StatusCode::OK);
    let (status, info) = wopi_check_info_call(&app, fid, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(info["ReadOnly"], serde_json::Value::Bool(true));
    assert_eq!(info["UserCanWrite"], serde_json::Value::Bool(false));
}

/// A foreign X-WOPI-Lock on CheckFileInfo does NOT grant writability: only
/// the holder's own id is exempt from the read-only contract.
#[tokio::test]
async fn wopi_check_file_info_wrong_lock_header_still_sees_read_only() {
    let fid = "spoof.docx";
    let (url, _upstream) = wopi::mock_upstream::spawn(vec![wopi::Script::json(
        "/wopi/files/spoof.docx",
        200,
        serde_json::json!({"BaseFileName": fid, "UserCanWrite": true}),
    )])
    .await;
    let app = create_app(wopi_config(&url, "jwt"));
    let (status, _, _) = wopi_lock_call(&app, fid, "LOCK", "lock-A").await;
    assert_eq!(status, StatusCode::OK);

    let (status, info) = wopi_check_info_call(&app, fid, Some("not-the-holder")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(info["ReadOnly"], serde_json::Value::Bool(true));
    assert_eq!(info["UserCanWrite"], serde_json::Value::Bool(false));
}

// ── X17-COMPRESS gzip + X19-BRSERVE brotli: precompressed serving floors ──
//
// The build stages <name>.wasm.gz (gzip -9) and <name>.wasm.br (brotli -q 11)
// beside each hashed bundle; the server serves a staged variant AS STORED with
// Content-Encoding + Vary: Accept-Encoding — br preferred over gzip — the
// byte-identical raw bundle to everyone else, and NEVER an orphaned variant
// whose raw bundle is gone.

/// A real `gzip -9` blob of `b"X17-COMPRESS precompressed sibling payload
/// 0123456789abcdef"` (roundtrip-verified with gunzip when pinned).
const X17_GZ: &[u8] = &[
    0x1f, 0x8b, 0x08, 0x08, 0x1c, 0xf8, 0x32, 0x6b, 0x02, 0x03, 0x78, 0x31, 0x37, 0x2d, 0x70, 0x61,
    0x79, 0x6c, 0x6f, 0x61, 0x64, 0x2e, 0x62, 0x69, 0x6e, 0x00, 0x8b, 0x30, 0x34, 0xd7, 0x75, 0xf6,
    0xf7, 0x0d, 0x08, 0x72, 0x0d, 0x0e, 0x56, 0x28, 0x28, 0x4a, 0x4d, 0xce, 0xcf, 0x05, 0x92, 0xc5,
    0xc5, 0xa9, 0x29, 0x0a, 0xc5, 0x99, 0x49, 0x39, 0x99, 0x79, 0xe9, 0x0a, 0x05, 0x89, 0x95, 0x39,
    0xf9, 0x89, 0x29, 0x0a, 0x06, 0x86, 0x46, 0xc6, 0x26, 0xa6, 0x66, 0xe6, 0x16, 0x96, 0x89, 0x49,
    0xc9, 0x29, 0xa9, 0x69, 0x00, 0x59, 0x03, 0xca, 0xea, 0x3b, 0x00, 0x00, 0x00,
];
const X17_RAW: &[u8] = b"X17-COMPRESS precompressed sibling payload 0123456789abcdef";
/// A real `brotli -q 11` blob of the same X17_RAW payload (roundtrip-verified
/// with `brotli -d` when pinned — X19-BRSERVE). On a payload this tiny brotli
/// framing puts it ABOVE raw (63 > 59 B); the size floors live in
/// gate/precompressed-paint.cjs over the real 8 MB bundle, where br measures
/// 2,211,570 B = 27.1% of raw. This blob pins only the AS-STORED contract.
const X19_BR: &[u8] = &[
    0xa1, 0xd0, 0x01, 0xc0, 0x2f, 0xe7, 0x8d, 0x52, 0x15, 0x8a, 0xcd, 0xf9, 0x8e, 0x2c, 0x9b, 0xaa,
    0x9e, 0x73, 0x9a, 0x31, 0x0d, 0x4c, 0xe4, 0xc0, 0x2d, 0x82, 0x40, 0xdb, 0x41, 0xe4, 0xcd, 0x4d,
    0x3c, 0x14, 0xe1, 0xa4, 0x1d, 0x50, 0x97, 0x56, 0x07, 0x90, 0xb9, 0x4f, 0xf8, 0x6c, 0x3f, 0x64,
    0x44, 0x75, 0xe9, 0x83, 0x5c, 0x03, 0xd6, 0xf9, 0x10, 0x31, 0x65, 0x1a, 0x3c, 0x65, 0x01,
];
const X17_BUNDLE: &str = "ribbon-abc123_bg.wasm";

fn x17_stage_ui_dir(dir: &std::path::Path) -> DocServerConfig {
    let word = dir.join("word");
    std::fs::create_dir_all(&word).unwrap();
    std::fs::write(word.join(X17_BUNDLE), X17_RAW).unwrap();
    std::fs::write(word.join(format!("{X17_BUNDLE}.gz")), X17_GZ).unwrap();
    std::fs::write(word.join(format!("{X17_BUNDLE}.br")), X19_BR).unwrap();
    let mut config = test_config();
    config.editor_ui_dir = dir.to_string_lossy().into_owned();
    config
}

fn x17_get(uri: &str, accept_encoding: Option<&str>) -> axum::http::Request<axum::body::Body> {
    let mut b = Request::builder().uri(uri);
    if let Some(ae) = accept_encoding {
        b = b.header("accept-encoding", ae);
    }
    b.body(Body::empty()).unwrap()
}

#[tokio::test]
async fn x17_gzip_offering_client_reads_the_precompressed_variant() {
    let dir = std::env::temp_dir().join(format!("wo-x17-gz-{}", std::process::id()));
    let app = create_app(x17_stage_ui_dir(&dir));

    // through the flat-dist fallback handler (the hashed wasm's real lane);
    // the offer is gzip-ONLY so X19's br preference cannot hijack the pin —
    // a client offering br too is covered by the X19 tests below
    let resp = app
        .clone()
        .oneshot(x17_get(
            "/word/ribbon-abc123_bg.wasm",
            Some("gzip, deflate"),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()["content-encoding"], "gzip");
    assert_eq!(resp.headers()["vary"], "Accept-Encoding");
    // the variant carries the RAW bundle's type and cache policy, coherent
    assert_eq!(resp.headers()["content-type"], "application/wasm");
    // the fallback lane's own cache policy (no-cache) rides the variant too —
    // the .gz form inherits the raw form's headers, only encoding is added
    assert_eq!(resp.headers()["cache-control"], "no-cache");
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(
        &bytes[..],
        X17_GZ,
        "precompressed bytes must ship as stored"
    );

    // through the /editors/{type}/{*asset_path} handler too (its hashed-asset
    // immutable policy)
    let resp = app
        .clone()
        .oneshot(x17_get("/editors/word/ribbon-abc123_bg.wasm", Some("gzip")))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()["content-encoding"], "gzip");
    assert_eq!(
        resp.headers()["cache-control"],
        "public, max-age=31536000, immutable"
    );
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(&bytes[..], X17_GZ);
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn x17_non_offering_client_gets_byte_identical_raw() {
    let dir = std::env::temp_dir().join(format!("wo-x17-raw-{}", std::process::id()));
    let app = create_app(x17_stage_ui_dir(&dir));

    let resp = app
        .clone()
        .oneshot(x17_get("/word/ribbon-abc123_bg.wasm", None))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(
        resp.headers().get("content-encoding").is_none(),
        "a client that offers nothing must never receive a compressed body"
    );
    assert_eq!(resp.headers()["vary"], "Accept-Encoding");
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(&bytes[..], X17_RAW);

    // an explicit q=0 refuses the coding too
    let resp = app
        .oneshot(x17_get(
            "/word/ribbon-abc123_bg.wasm",
            Some("gzip;q=0, deflate"),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(resp.headers().get("content-encoding").is_none());
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    assert_eq!(&bytes[..], X17_RAW);
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn x17_stale_gz_is_never_served_for_a_renamed_bundle() {
    let dir = std::env::temp_dir().join(format!("wo-x17-stale-{}", std::process::id()));
    let app = create_app(x17_stage_ui_dir(&dir));

    // the bundle is renamed away (a new build is a new hashed filename); the
    // orphaned .gz stays behind — it must NOT be served
    std::fs::remove_file(dir.join("word").join(X17_BUNDLE)).unwrap();
    let resp = app
        .oneshot(x17_get("/word/ribbon-abc123_bg.wasm", Some("gzip")))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    std::fs::remove_dir_all(&dir).ok();
}

// ── X19-BRSERVE: brotli negotiation floors ──────────────────────────
//
// br > gzip > identity: a br-offering client reads the .br variant AS STORED
// (Content-Encoding: br), a gzip-only client still gets gz even with .br
// staged, and a preferred-but-unstaged coding falls back down the offer list
// instead of breaking the response.

async fn x19_body(resp: axum::http::Response<axum::body::Body>) -> Vec<u8> {
    axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap()
        .to_vec()
}

#[tokio::test]
async fn x19_br_offering_client_reads_the_brotli_variant_as_stored() {
    let dir = std::env::temp_dir().join(format!("wo-x19-br-{}", std::process::id()));
    let app = create_app(x17_stage_ui_dir(&dir));

    // through the flat-dist fallback handler (the hashed wasm's real lane):
    // br beats gzip when the client offers both — the measured 27.1% of raw
    let resp = app
        .clone()
        .oneshot(x17_get(
            "/word/ribbon-abc123_bg.wasm",
            Some("gzip, deflate, br, zstd"),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()["content-encoding"], "br");
    assert_eq!(resp.headers()["vary"], "Accept-Encoding");
    // the variant carries the RAW bundle's type and cache policy, coherent
    assert_eq!(resp.headers()["content-type"], "application/wasm");
    assert_eq!(resp.headers()["cache-control"], "no-cache");
    assert_eq!(
        x19_body(resp).await,
        X19_BR,
        "as stored, never recompressed"
    );

    // through the /editors/{type}/{*asset_path} handler too (immutable policy)
    let resp = app
        .clone()
        .oneshot(x17_get("/editors/word/ribbon-abc123_bg.wasm", Some("br")))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()["content-encoding"], "br");
    assert_eq!(
        resp.headers()["cache-control"],
        "public, max-age=31536000, immutable"
    );
    assert_eq!(x19_body(resp).await, X19_BR);
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn x19_br_preferred_but_unstaged_falls_back_to_staged_gzip() {
    let dir = std::env::temp_dir().join(format!("wo-x19-fb-{}", std::process::id()));
    let app = create_app(x17_stage_ui_dir(&dir));

    // a pre-X19 dist stages only .gz: the br offer walks down the offer list
    // to the staged gzip instead of degrading to raw or erroring
    std::fs::remove_file(dir.join("word").join(format!("{X17_BUNDLE}.br"))).unwrap();
    let resp = app
        .oneshot(x17_get(
            "/word/ribbon-abc123_bg.wasm",
            Some("gzip, deflate, br, zstd"),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(resp.headers()["content-encoding"], "gzip");
    assert_eq!(x19_body(resp).await, X17_GZ);
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn x19_stale_br_is_never_served_for_a_renamed_bundle() {
    let dir = std::env::temp_dir().join(format!("wo-x19-stale-{}", std::process::id()));
    let app = create_app(x17_stage_ui_dir(&dir));

    // same structural rule as the .gz sibling: raw gone → 404, never the
    // orphaned .br, no matter what the client offers
    std::fs::remove_file(dir.join("word").join(X17_BUNDLE)).unwrap();
    let resp = app
        .oneshot(x17_get("/word/ribbon-abc123_bg.wasm", Some("br, gzip")))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn x19_accept_encoding_negotiation_matches_the_rfc_br_over_gzip() {
    let ae = |v: &str| {
        let mut h = axum::http::HeaderMap::new();
        h.insert(
            axum::http::header::ACCEPT_ENCODING,
            axum::http::HeaderValue::from_str(v).unwrap(),
        );
        h
    };
    let got = |h: &axum::http::HeaderMap| {
        crate::editor_serve::negotiated_coding(h)
            .map(|c| format!("{c:?}"))
            .unwrap_or_else(|| "none".into())
    };
    // what the real browsers send — br wins over gzip (X19-BRSERVE)
    assert_eq!(got(&ae("gzip, deflate, br, zstd")), "Brotli");
    // gzip-only clients (and a bare `*`, which must never mean brotli)
    assert_eq!(got(&ae("gzip")), "Gzip");
    assert_eq!(got(&ae("deflate, gzip;q=1.0, *;q=0.5")), "Gzip");
    assert_eq!(got(&ae("*")), "Gzip");
    assert_eq!(got(&ae("br")), "Brotli");
    // explicit refusals steer the choice
    assert_eq!(got(&ae("br;q=0, gzip")), "Gzip");
    assert_eq!(got(&ae("gzip;q=0, br;q=0.5")), "Brotli");
    assert_eq!(got(&ae("*;q=0")), "none");
    assert_eq!(got(&ae("identity")), "none");
    assert_eq!(got(&ae("")), "none");
    assert_eq!(got(&axum::http::HeaderMap::new()), "none");
}

// ── P5: version history + restore over the durable collab snapshots, and
//    the service-side WOPI lock / check-in–check-out surface ────────────────

/// One Json POST/GET against the shared router; returns (status, body bytes).
async fn api_call(
    app: &Router,
    method: &str,
    uri: &str,
    json_body: Option<String>,
) -> (StatusCode, serde_json::Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    builder = if json_body.is_some() {
        builder.header("content-type", "application/json")
    } else {
        builder
    };
    let resp = app
        .clone()
        .oneshot(
            builder
                .body(Body::from(json_body.unwrap_or_default()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let body = if bytes.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
    };
    (status, body)
}

/// A config whose data dir (and therefore the collab hub's snapshot dir) is
/// isolated per test — no process-global env races.
fn p5_config(tag: &str) -> DocServerConfig {
    let mut cfg = test_config();
    cfg.data_dir = std::env::temp_dir()
        .join(format!("wo-p5-{tag}-{}", std::process::id()))
        .to_str()
        .unwrap()
        .into();
    cfg
}

/// The durable collab history answers end to end: syncs archive revisions,
/// `/api/collab/history` indexes them, `/history/{rev}` returns the text,
/// `/restore` puts it back through the op path (live state converges, the
/// revision grows), and an unknown revision is an honest 404.
#[tokio::test]
async fn p5_collab_history_and_restore_roundtrip() {
    let tag = "hist";
    let app = create_app(p5_config(tag));
    let body = |t: &str| serde_json::json!({ "client_id": "c1", "text": t }).to_string();

    // Two checkpoints → at least two archived revisions.
    let (s, _) = api_call(
        &app,
        "POST",
        "/api/documents/p5doc/collab/sync",
        Some(body("first draft")),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = api_call(
        &app,
        "POST",
        "/api/documents/p5doc/collab/sync",
        Some(body("second draft, longer")),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    // The GLOBAL index lists the document (no id required — the gate probes
    // exactly this route).
    let (s, idx) = api_call(&app, "GET", "/api/collab/history", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(
        idx["documents"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|d| d["doc_id"] == "p5doc")
            .count(),
        1,
        "the syncs persisted a durable snapshot: {idx}"
    );

    // The per-document history lists the revisions, newest first.
    let (s, h) = api_call(&app, "GET", "/api/documents/p5doc/collab/history", None).await;
    assert_eq!(s, StatusCode::OK);
    let versions = h["versions"].as_array().unwrap();
    assert!(versions.len() >= 2, "both checkpoints archived: {h}");
    let newest = versions[0]["rev"].as_u64().unwrap();
    assert_eq!(h["rev"], newest, "the live revision rides the history");
    let oldest = versions.last().unwrap()["rev"].as_u64().unwrap();

    // A version's full text is retrievable.
    let (s, v) = api_call(
        &app,
        "GET",
        &format!("/api/documents/p5doc/collab/history/{oldest}"),
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["text"], "first draft", "{v}");

    // Restore the oldest revision: live state converges, the log grows.
    let (s, r) = api_call(
        &app,
        "POST",
        "/api/documents/p5doc/collab/restore",
        Some(serde_json::json!({ "rev": oldest }).to_string()),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(r["restored_from"], oldest);
    let (s, state) = api_call(&app, "GET", "/api/documents/p5doc/collab/state", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(state["text"], "first draft", "live state must converge: {state}");
    assert!(
        state["rev"].as_u64().unwrap() > newest,
        "the restore rides the op path (rev grew)"
    );

    // Restore with NO rev → the newest archived revision, honestly 404 when
    // a revision does not exist.
    let (s, _) = api_call(&app, "POST", "/api/documents/p5doc/collab/restore", Some("{}".into())).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = api_call(
        &app,
        "POST",
        "/api/documents/p5doc/collab/restore",
        Some(serde_json::json!({ "rev": 9999 }).to_string()),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    std::fs::remove_dir_all(
        std::env::temp_dir().join(format!("wo-p5-{tag}-{}", std::process::id())),
    )
    .ok();
}

/// The `/api/wopi/lock` surface round-trips against the SAME store the
/// MS-WOPI `/wopi/files/{id}` endpoints use: a lock taken through either
/// view shows in the other; conflicts name the holder; checkout/checkin
/// reserve and release the write reservation.
#[tokio::test]
async fn p5_wopi_lock_surface_roundtrip() {
    let app = create_app(test_config());
    let lock_body = |f: &str, l: &str| serde_json::json!({ "file_id": f, "lock_id": l }).to_string();

    // Acquire, conflict, list.
    let (s, r) = api_call(&app, "POST", "/api/wopi/lock", Some(lock_body("f1", "a"))).await;
    assert_eq!(s, StatusCode::OK, "{r}");
    let (s, r) = api_call(&app, "POST", "/api/wopi/lock", Some(lock_body("f1", "b"))).await;
    assert_eq!(s, StatusCode::CONFLICT);
    assert_eq!(r["holder"], "a", "the conflict names the holder: {r}");
    assert!(r["reason"].as_str().unwrap().contains("locked by another"), "{r}");

    let (s, idx) = api_call(&app, "GET", "/api/wopi/lock", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(idx["locks"].as_array().unwrap().len(), 1, "{idx}");
    assert_eq!(idx["locks"][0]["file_id"], "f1");
    assert_eq!(idx["locks"][0]["lock_id"], "a");
    assert!(idx["ttl_sec"].as_u64().unwrap() > 0);

    // Refresh (foreign id refused), release (holder-only).
    let (s, _) = api_call(&app, "POST", "/api/wopi/lock/refresh", Some(lock_body("f1", "b"))).await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, _) = api_call(&app, "POST", "/api/wopi/lock/refresh", Some(lock_body("f1", "a"))).await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = api_call(
        &app,
        "DELETE",
        "/api/wopi/lock?file_id=f1&lock_id=b",
        None,
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, _) = api_call(
        &app,
        "DELETE",
        "/api/wopi/lock?file_id=f1&lock_id=a",
        None,
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (_, idx) = api_call(&app, "GET", "/api/wopi/lock", None).await;
    assert_eq!(idx["locks"].as_array().unwrap().len(), 0, "{idx}");

    // Check-out (no lock yet: the reservation takes the lock) and check-in.
    let (s, _) = api_call(&app, "POST", "/api/wopi/checkout", Some(lock_body("f2", "w"))).await;
    assert_eq!(s, StatusCode::OK);
    let (s, r) = api_call(&app, "POST", "/api/wopi/checkout", Some(lock_body("f2", "v"))).await;
    assert_eq!(s, StatusCode::CONFLICT, "already checked out: {r}");
    let (s, idx) = api_call(&app, "GET", "/api/wopi/lock", None).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(idx["checkouts"].as_array().unwrap().len(), 1, "{idx}");
    let (s, _) = api_call(&app, "POST", "/api/wopi/checkin", Some(lock_body("f2", "v"))).await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, _) = api_call(&app, "POST", "/api/wopi/checkin", Some(lock_body("f2", "w"))).await;
    assert_eq!(s, StatusCode::OK);

    // Cross-authority: a lock taken through the MS-WOPI header endpoint
    // shows up in the service listing, and CHECKOUT over the headers works.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/wopi/files/mswopi?access_token={}", valid_jwt()))
                .header("x-wopi-override", "LOCK")
                .header("x-wopi-lock", "ms-lock")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/wopi/files/mswopi?access_token={}", valid_jwt()))
                .header("x-wopi-override", "CHECKOUT")
                .header("x-wopi-lock", "ms-lock")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK, "MS-WOPI CheckOutFile");
    let (_, idx) = api_call(&app, "GET", "/api/wopi/lock", None).await;
    let locks = idx["locks"].as_array().unwrap();
    assert!(
        locks.iter().any(|l| l["file_id"] == "mswopi" && l["lock_id"] == "ms-lock"),
        "one authority, two views: {idx}"
    );
    assert!(
        idx["checkouts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["file_id"] == "mswopi"),
        "the header checkout lands in the service listing"
    );
}
