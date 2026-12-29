//! X24-AUDIT — pinned security properties for the auth/WOPI surface.
//!
//! Every test in this module pins ONE enumerated property from the committed
//! audit ledger (`docs/auth-wopi-security-properties.md`): property → test
//! name → verdict (HOLDS / FINDING). A FINDING test does not fail the build:
//! it pins the MEASURED behaviour that disproves the property and names the
//! finding id, so a gap can neither hide nor regress silently (audit rule:
//! nothing is skipped, nothing is fixed-and-forgotten).
//!
//! Legs covered (the 4,604-line auth/WOPI surface):
//! * P1 authentication required  — full mutating-route walk of `create_app`'s
//!   route table (parsed from lib.rs, not a sample);
//! * P2 token validation         — session JWTs (auth.rs) and WOPI access
//!   tokens (wopi.rs): signature, expiry, alg confusion, issuer/audience;
//! * P3 WOPI correctness         — lock lifecycle, stale locks, discovery
//!   payload shape;
//! * P4 path traversal           — every file-serving leg (`/dictionaries`,
//!   `/word/assets`, UI fallback);
//! * P5 identity/sessions lives with its code: `identity-service` bin tests
//!   (`audit_session_tests` inside `oidc_mod`).

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use tower::ServiceExt; // oneshot

use crate::auth::{sign_session_token, validate_session_token, SessionClaims};
use crate::config::DocServerConfig;
use crate::wopi::{Claims, LockOutcome, WopiClient, WopiLockStore};
use crate::{create_app, AppState};

// ── Shared fixtures ─────────────────────────────────────────────────────

fn audit_config() -> DocServerConfig {
    DocServerConfig {
        host: "127.0.0.1".into(),
        port: 0,
        jwt_secret: "audit-secret".into(),
        wopi_host_url: "http://127.0.0.1:9".into(), // closed port: any upstream call fails loudly
        public_url: "http://localhost:9999".into(),
        editor_ui_dir: "./nonexistent-ui".into(),
        data_dir: "./test-data-auth-audit".into(),
        wopi_token_mode: "jwt".into(),
        wopi_insecure: false,
        auth_enabled: false,
        api_token: String::new(),
    }
}

fn gated_config() -> DocServerConfig {
    DocServerConfig {
        auth_enabled: true,
        api_token: "audit-shared-token".into(),
        ..audit_config()
    }
}

/// base64url without padding, exactly as JWT segments are encoded.
fn b64url(data: &[u8]) -> String {
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use base64::Engine as _;
    URL_SAFE_NO_PAD.encode(data)
}

/// Hand-rolled JWT so tests can forge headers (`alg: none`, HS512, …) the
/// production encoders never produce.
fn hand_rolled_jwt(header: &Value, claims: &Value, signature: &str) -> String {
    format!(
        "{}.{}.{}",
        b64url(header.to_string().as_bytes()),
        b64url(claims.to_string().as_bytes()),
        signature
    )
}

fn session_claims_json(issuer: &str, exp_offset_secs: i64) -> Value {
    let now = chrono::Utc::now().timestamp();
    json!({
        "sub": "service",
        "iat": now,
        "exp": now + exp_offset_secs,
        "iss": issuer,
    })
}

// ── P1 — AUTHENTICATION REQUIRED (full mutating-route walk) ────────────

/// The route table as literally registered in lib.rs, parsed from source so
/// the walk can never go stale: new routes are audited the moment they are
/// added. Returns `(path, methods)` for every `.route("<literal>", …)`
/// registration (macro-generated `concat!` paths are skipped; they expand to
/// GET-only editor bundle routes).
fn parse_route_table(src: &str) -> Vec<(String, Vec<String>)> {
    let mut routes = Vec::new();
    let mut search_from = 0usize;
    let verbs = ["get", "post", "put", "delete", "patch", "any"];
    while let Some(rel) = src[search_from..].find(".route(") {
        let open = search_from + rel + ".route(".len();
        let rest = src[open..].trim_start();
        let path = match rest.strip_prefix('"') {
            Some(after_quote) => after_quote
                .find('"')
                .map(|end| after_quote[..end].to_string()),
            None => None,
        };
        let Some(path) = path else {
            // Not a plain literal (concat! in the editor_routes! macro) —
            // skip this registration entirely.
            search_from = open;
            continue;
        };
        let Some(close) = matching_paren(src, open - 1) else {
            break;
        };
        let args = &src[open..close];
        let mut methods = Vec::new();
        for verb in verbs {
            let mut from = 0usize;
            while let Some(pos) = args[from..].find(verb) {
                let at = from + pos;
                let before_ok = at == 0
                    || !args[..at]
                        .chars()
                        .next_back()
                        .is_some_and(|c| c.is_alphanumeric() || c == '_');
                let after = at + verb.len();
                let after_ok = args[after..].starts_with('(');
                if before_ok && after_ok && !methods.iter().any(|m: &String| m == verb) {
                    methods.push(verb.to_string());
                }
                from = after;
            }
        }
        routes.push((path, methods));
        search_from = close;
    }
    routes
}

/// Index of the `)` matching the `(` at `open` (string-literal aware).
fn matching_paren(src: &str, open: usize) -> Option<usize> {
    let bytes = src.as_bytes();
    debug_assert_eq!(bytes[open], b'(');
    let mut depth = 0i32;
    let mut i = open;
    let mut in_string = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            if b == b'\\' {
                i += 1; // skip the escaped character
            } else if b == b'"' {
                in_string = false;
            }
        } else {
            match b {
                b'"' => in_string = true,
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

/// Mutating verb to send for a route whose registered methods are `methods`
/// (UPPERCASE — `http::Method` compares case-sensitively against the router).
fn mutating_verb(methods: &[String]) -> &'static str {
    if methods.iter().any(|m| m == "post") {
        "POST"
    } else if methods.iter().any(|m| m == "put") {
        "PUT"
    } else if methods.iter().any(|m| m == "delete") {
        "DELETE"
    } else if methods.iter().any(|m| m == "patch") {
        "PATCH"
    } else {
        "POST" // `any` routes
    }
}

/// Turn a registered path template into a concrete request target.
fn concrete_target(path: &str) -> String {
    let mut target = path
        .replace("{id}", "audit-doc")
        .replace("{file_id}", "audit-file")
        .replace("{run_id}", "audit-run")
        .replace("{ts}", "1700000000")
        .replace("{page}", "1")
        .replace("{*path}", "audit/probe")
        .replace("{*asset_path}", "audit.js");
    if target.starts_with("/wopi/") {
        // Present a syntactically valid but cryptographically INVALID token:
        // the unauthenticated caller knows the parameter shape only.
        target.push_str("?access_token=forged.invalid.token");
    }
    target
}

/// Routes where the unauthenticated-mutation property is KNOWN NOT to hold,
/// by recorded decision (X24-F3, below — the WOPI landing leg is the
/// browser-facing entry of the OCIS collaboration flow and cannot demand
/// the service bearer). Each entry must stay pinned by its own test and
/// carry its finding id in `docs/auth-wopi-security-properties.md`. If this
/// test ever fails because one of these routes now returns 401, the
/// property HOLDS again — fix the register, the doc and drop the entry.
/// (X24-F1 `/ai/generate` left this register in X26-AUTHGAPS: the leg is
/// gated now, and the walk above is what forced it to 401.)
const UNAUTHENTICATED_MUTATION_FINDINGS: &[(&str, &str)] = &[("/hosting/wopi/{*path}", "X24-F3")];

/// By-design PUBLIC bootstrap route (auth.rs `AUTH_BOOTSTRAP_PREFIX`): a
/// login endpoint cannot demand a credential — its own security property is
/// "a wrong credential is rejected", pinned by
/// [`p1_login_rejects_invalid_credentials`].
const BOOTSTRAP_EXEMPTIONS: &[&str] = &["/api/auth/login"];

#[tokio::test]
async fn p1_every_mutating_route_rejects_unauthenticated_request() {
    let table = parse_route_table(include_str!("lib.rs"));

    // The walk must see the real table, not a fragment of it.
    assert!(
        table.len() >= 40,
        "route-table parse regressed: only {} routes found",
        table.len()
    );
    let mutating: Vec<(String, Vec<String>)> = table
        .into_iter()
        .filter(|(_, methods)| methods.iter().any(|m| m != "get"))
        .collect();
    // Sanity: the known mutating legs are all present in the walk.
    for expected in [
        "/api/upload",
        "/api/documents/{id}/save",
        "/api/documents/{id}/unlock",
        "/api/plugins/{id}",
        "/wopi/files/{file_id}",
        "/wopi/files/{file_id}/contents",
        "/wopi/files/{file_id}/put_relative_file",
        "/ai/generate",
        "/hosting/wopi/{*path}",
    ] {
        assert!(
            mutating.iter().any(|(p, _)| p == expected),
            "route walk missed mutating route {expected}"
        );
    }

    let mut accepted = Vec::new();
    for (path, methods) in &mutating {
        if BOOTSTRAP_EXEMPTIONS.iter().any(|b| path.starts_with(b)) {
            continue;
        }
        let target = concrete_target(path);
        let app = create_app(gated_config());
        let resp = app
            .oneshot(
                Request::builder()
                    .method(mutating_verb(methods))
                    .uri(&target)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = resp.status();
        if status != StatusCode::UNAUTHORIZED {
            accepted.push(format!("{path} -> {status}"));
        }
    }

    // The property: NO unauthenticated mutation is processed. Every route
    // that answers anything other than 401 must be a registered finding.
    let unexpected: Vec<&String> = accepted
        .iter()
        .filter(|a| {
            !UNAUTHENTICATED_MUTATION_FINDINGS
                .iter()
                .any(|(p, _)| a.starts_with(*p))
        })
        .collect();
    assert!(
        unexpected.is_empty(),
        "P1 VIOLATION — unauthenticated mutations processed outside the finding register: {unexpected:?}"
    );
    // …and the register must not rot: each finding route must still be
    // observable as unauthenticated, otherwise the finding is stale.
    for (route, id) in UNAUTHENTICATED_MUTATION_FINDINGS {
        assert!(
            accepted.iter().any(|a| a.starts_with(route)),
            "finding {id} for {route} no longer reproduces (route now rejects unauthenticated callers) — update the register + doc"
        );
    }
}

#[tokio::test]
async fn p1_login_rejects_invalid_credentials() {
    // The bootstrap exemption's own property: POST /api/auth/login with a
    // WRONG shared token (or no token field at all) is 401 — the exempt
    // route never mints a session for an unverified caller.
    for body in [r#"{"token":"wrong-token"}"#, r#"{}"#] {
        let app = create_app(gated_config());
        let resp = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/auth/login")
                    .header("content-type", "application/json")
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::UNAUTHORIZED,
            "login with body {body} must not mint a session"
        );
    }
}

#[tokio::test]
async fn p1_ai_generate_sits_under_the_auth_gate() {
    // X24-F1 — CLOSED (X26-AUTHGAPS): `POST /ai/generate` (the LLM-spend
    // route) is now covered by `require_api_auth` by exact path match
    // (`auth::GATED_NON_API_ROUTES`), so with the gate fully ON an
    // unauthenticated POST is answered 401 BEFORE the route is reached —
    // the pre-fix behaviour this test used to pin was 415 from the Json
    // extractor, i.e. the request was processed without any credential.
    let app = create_app(gated_config());
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/ai/generate")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "X24-F1 closed: /ai/generate must demand a credential when the gate is ON"
    );

    // The gate is the ONLY thing standing there: with the presented
    // credential the request passes the gate and reaches the handler (the
    // Json extractor answers 415 on the empty body — same measured answer
    // as the audit recorded, now only WITH a credential).
    let app = create_app(gated_config());
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/ai/generate")
                .header(
                    axum::http::header::AUTHORIZATION,
                    "Bearer audit-shared-token",
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_ne!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "the valid shared token must pass the gate on /ai/generate"
    );

    // Enforcement stays opt-in (the dev contract): with the gate OFF the
    // leg is reachable without a credential, exactly as for /api/*.
    let app = create_app(audit_config());
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/ai/generate")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_ne!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "gate-off (dev) mode must keep /ai/generate reachable"
    );
}

#[tokio::test]
async fn p1_hosting_wopi_stays_public_by_decision_and_is_state_bounded() {
    // X24-F3 — decision + closure (X26-AUTHGAPS). Two halves:
    //
    // 1. THE DECISION (recorded in the ledger): `/hosting/wopi/{*path}`
    //    stays DELIBERATELY PUBLIC. It is the browser-facing landing leg of
    //    the OpenCloud collaboration flow: the browser POST arrives from the
    //    OCIS Web UI carrying the WOPI access_token in the form body, and a
    //    browser holds no service bearer / API key — the `/api` credential
    //    gate cannot apply here without breaking the flow. The handler
    //    exposes nothing server-side: the response is an HTML redirect shell
    //    whose every value (editor route, minted doc_id, echoed query) is
    //    caller input or a fixed route table; the WOPI access_token it
    //    carries is validated where the resource is served (the
    //    `/wopi/files/*` proxy legs, jwt mode, and by OCIS upstream). With
    //    the gate fully ON an unauthenticated POST therefore STILL answers
    //    200 (the redirect shell):
    let app = create_app(gated_config());
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/hosting/wopi/word/edit")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "/hosting/wopi is public by recorded decision (X24-F3) — if this flips, re-audit"
    );
    //
    // 2. THE CLOSURE (the finding's real tooth, fixed not waived): the leg
    //    used to mint `wopi_docs.register` entries from wholly unvalidated
    //    caller input — unauthenticated memory/state growth. The store is
    //    now bounded: beyond `MAX_WOPI_DOC_SESSIONS` the oldest session is
    //    evicted, so an unauthenticated flood of distinct file_ids can
    //    never grow the registry past the cap. Proven at MAX + 25:
    let store = crate::wopi_doc::WopiDocStore::new();
    let overflow = crate::wopi_doc::MAX_WOPI_DOC_SESSIONS + 25;
    let first_doc_id = store
        .register("audit-first", "t", "http://ocis", "word")
        .await;
    for i in 1..overflow {
        store
            .register(&format!("audit-flood-{i}"), "t", "http://ocis", "word")
            .await;
    }
    let last_doc_id = store
        .register("audit-last", "t", "http://ocis", "word")
        .await;
    assert_eq!(
        store.len().await,
        crate::wopi_doc::MAX_WOPI_DOC_SESSIONS,
        "the registry must stay pinned at the cap under an unauthenticated flood"
    );
    assert!(
        store.get(&first_doc_id).await.is_none(),
        "the first-registered session must have been evicted (oldest-first)"
    );
    assert!(
        store.get(&last_doc_id).await.is_some(),
        "the freshest session must survive the eviction"
    );
}

#[tokio::test]
async fn p1_api_gate_exempts_only_the_bootstrap_prefix() {
    // Supporting pin for P1: with the gate ON, an /api/ route rejects an
    // unauthenticated caller while the bootstrap endpoint `/api/auth/status`
    // stays reachable (documented exemption, auth.rs AUTH_BOOTSTRAP_PREFIX).
    for (uri, expected) in [
        ("/api/documents", StatusCode::UNAUTHORIZED),
        ("/api/upload", StatusCode::UNAUTHORIZED),
        ("/api/auth/status", StatusCode::OK),
    ] {
        let app = create_app(gated_config());
        let resp = app
            .oneshot(
                Request::builder()
                    .uri(uri)
                    .header(axum::http::header::AUTHORIZATION, "Bearer wrong-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), expected, "gate behaviour changed for {uri}");
    }
    // The presented credential that the gate DOES accept still works.
    let app = create_app(gated_config());
    let resp = app
        .oneshot(
            Request::builder()
                .uri("/api/documents")
                .header(
                    axum::http::header::AUTHORIZATION,
                    "Bearer audit-shared-token",
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}

// ── P2 — TOKEN VALIDATION (session JWTs + WOPI access tokens) ──────────

#[test]
fn p2_session_token_expired_is_rejected() {
    let config = gated_config();
    let past = chrono::Utc::now() - chrono::Duration::hours(1);
    let claims = SessionClaims {
        sub: "service".into(),
        iat: (past - chrono::Duration::hours(1)).timestamp(),
        exp: past.timestamp(),
        iss: "wo-docserver".into(),
    };
    let key = jsonwebtoken::EncodingKey::from_secret(config.jwt_secret.as_bytes()).unwrap();
    let token = jsonwebtoken::encode(&jsonwebtoken::Header::default(), &claims, &key).unwrap();
    let err = validate_session_token(&config, &token).unwrap_err();
    assert!(
        err.to_string().contains("ExpiredSignature") || err.to_string().contains("expired"),
        "expired session token must be rejected as expired, got: {err}"
    );
}

#[test]
fn p2_session_token_wrong_signature_is_rejected() {
    let config = gated_config();
    let attacker_key = jsonwebtoken::EncodingKey::from_secret(b"attacker-secret").unwrap();
    let claims = SessionClaims {
        sub: "service".into(),
        iat: chrono::Utc::now().timestamp(),
        exp: (chrono::Utc::now() + chrono::Duration::hours(1)).timestamp(),
        iss: "wo-docserver".into(),
    };
    let token =
        jsonwebtoken::encode(&jsonwebtoken::Header::default(), &claims, &attacker_key).unwrap();
    assert!(
        validate_session_token(&config, &token).is_err(),
        "session token signed with a foreign secret must be rejected"
    );
}

#[test]
fn p2_session_token_tampered_payload_is_rejected() {
    let config = gated_config();
    let token = sign_session_token(&config, "service").unwrap();
    let mut parts: Vec<String> = token.split('.').map(String::from).collect();
    // Flip the payload: privilege-escalate the subject, keep the signature.
    let forged_claims = session_claims_json("wo-docserver", 3600);
    parts[1] = b64url(forged_claims.to_string().as_bytes());
    assert!(
        validate_session_token(&config, &parts.join(".")).is_err(),
        "tampered payload must fail signature verification"
    );
}

#[test]
fn p2_session_token_alg_none_is_rejected() {
    // `alg: none` — the classic unsigned-JWT bypass. The validation set is
    // pinned to HS256, so an unsigned token must never decode.
    let config = gated_config();
    let token = hand_rolled_jwt(
        &json!({"alg": "none", "typ": "JWT"}),
        &session_claims_json("wo-docserver", 3600),
        "",
    );
    assert!(
        validate_session_token(&config, &token).is_err(),
        "alg:none token must be rejected"
    );
}

#[test]
fn p2_session_token_alg_confusion_hs512_is_rejected() {
    // Algorithm confusion: even a CORRECTLY signed HS512 token (attacker's
    // hope: a weaker/alternative digest path) must be rejected because the
    // accepted algorithm list is exactly [HS256].
    let config = gated_config();
    let key = jsonwebtoken::EncodingKey::from_secret(config.jwt_secret.as_bytes()).unwrap();
    let header = jsonwebtoken::Header::new(jsonwebtoken::Algorithm::HS512);
    let claims = SessionClaims {
        sub: "service".into(),
        iat: chrono::Utc::now().timestamp(),
        exp: (chrono::Utc::now() + chrono::Duration::hours(1)).timestamp(),
        iss: "wo-docserver".into(),
    };
    let token = jsonwebtoken::encode(&header, &claims, &key).unwrap();
    assert!(
        validate_session_token(&config, &token).is_err(),
        "validly-signed HS512 token must be rejected (algorithm confusion)"
    );
}

#[test]
fn p2_session_token_foreign_issuer_is_rejected() {
    // Issuer pin: a token signed with OUR secret but claiming a foreign
    // issuer is rejected by the explicit iss check in validate_session_token.
    let config = gated_config();
    let key = jsonwebtoken::EncodingKey::from_secret(config.jwt_secret.as_bytes()).unwrap();
    let claims = SessionClaims {
        sub: "service".into(),
        iat: chrono::Utc::now().timestamp(),
        exp: (chrono::Utc::now() + chrono::Duration::hours(1)).timestamp(),
        iss: "not-our-server".into(),
    };
    let token = jsonwebtoken::encode(&jsonwebtoken::Header::default(), &claims, &key).unwrap();
    let err = validate_session_token(&config, &token).unwrap_err();
    assert!(
        err.to_string().contains("not issued by this server"),
        "foreign issuer must be rejected by the issuer check, got: {err}"
    );
}

#[test]
fn p2_session_token_foreign_audience_claim_is_rejected() {
    // Audience pin (jsonwebtoken 12 semantics with Validation::default()):
    // we mint tokens with NO aud claim and expect exactly that — a token
    // that PRESENTS any audience is rejected as invalid-audience, so a token
    // minted for another service can never be replayed here.
    let config = gated_config();
    let key = jsonwebtoken::EncodingKey::from_secret(config.jwt_secret.as_bytes()).unwrap();
    let mut claims = session_claims_json("wo-docserver", 3600);
    claims["aud"] = json!("some-other-app");
    let token = jsonwebtoken::encode(&jsonwebtoken::Header::default(), &claims, &key).unwrap();
    let err = validate_session_token(&config, &token).unwrap_err();
    assert!(
        err.to_string().to_lowercase().contains("audience"),
        "foreign aud claim must be rejected as invalid audience, got: {err}"
    );
}

#[test]
fn p2_wopi_token_foreign_issuer_is_rejected() {
    // X24-F2 — CLOSED (X26-AUTHGAPS): `Claims` now carries `iss` and
    // `validate_token` enforces the provider/verifier agreement on it. A
    // token minted under the SAME secret by a foreign issuer is rejected
    // instead of silently accepted (the pre-fix behaviour this test used to
    // pin — measured: validate_token returned Ok for `"iss":
    // "https://attacker.example"`).
    let secret = "audit-secret";
    let key = jsonwebtoken::EncodingKey::from_secret(secret.as_bytes()).unwrap();

    // 1. The disproving case, now rejected: our secret, foreign issuer.
    let foreign = jsonwebtoken::encode(
        &jsonwebtoken::Header::default(),
        &json!({
            "sub": "audit-file",
            "exp": chrono::Utc::now().timestamp() + 3600,
            "iss": "https://attacker.example",
        }),
        &key,
    )
    .unwrap();
    let err = WopiClient::validate_token(&foreign, secret).unwrap_err();
    assert!(
        err.to_string().contains("issuer mismatch"),
        "a foreign-issuer WOPI token must be rejected by the issuer check, got: {err}"
    );

    // 2. Positive control: the issuer the provider mints is accepted.
    let ours = jsonwebtoken::encode(
        &jsonwebtoken::Header::default(),
        &json!({
            "sub": "audit-file",
            "exp": chrono::Utc::now().timestamp() + 3600,
            "iss": crate::wopi::WOPI_TOKEN_ISSUER,
        }),
        &key,
    )
    .unwrap();
    let claims = WopiClient::validate_token(&ours, secret).unwrap();
    assert_eq!(claims.iss.as_deref(), Some(crate::wopi::WOPI_TOKEN_ISSUER));

    // 3. Provider/verifier agreement end-to-end: `encode_token` (the mint
    // path `put_relative_file` uses) produces a token the verifier accepts.
    let minted = WopiClient::encode_token(
        &Claims {
            sub: "audit-file".into(),
            exp: (chrono::Utc::now() + chrono::Duration::hours(1)).timestamp() as usize,
            iat: None,
            user_id: None,
            iss: Some(crate::wopi::WOPI_TOKEN_ISSUER.into()),
        },
        secret,
    )
    .unwrap();
    assert!(WopiClient::validate_token(&minted, secret).is_ok());

    // 4. Compatibility control (same rule as the aud pin): real OCIS
    // collaboration tokens omit `iss` entirely — they still authenticate on
    // the signature, and stay subject to expiry + secret possession.
    let ocis = jsonwebtoken::encode(
        &jsonwebtoken::Header::default(),
        &json!({
            "sub": "audit-file",
            "exp": chrono::Utc::now().timestamp() + 3600,
        }),
        &key,
    )
    .unwrap();
    assert!(
        WopiClient::validate_token(&ocis, secret).is_ok(),
        "an issuer-less OCIS-shaped token with a valid signature stays valid"
    );
}

#[test]
fn p2_wopi_token_foreign_audience_claim_is_rejected() {
    // Audience pin for the WOPI leg (jsonwebtoken 12, Validation::default()):
    // OCIS tokens carry no aud claim; a token that PRESENTS one is rejected
    // (invalid audience), so foreign-service tokens cannot be replayed here.
    let secret = "audit-secret";
    let key = jsonwebtoken::EncodingKey::from_secret(secret.as_bytes()).unwrap();
    let claims = json!({
        "sub": "audit-file",
        "exp": chrono::Utc::now().timestamp() + 3600,
        "aud": "some-other-service",
    });
    let token = jsonwebtoken::encode(&jsonwebtoken::Header::default(), &claims, &key).unwrap();
    assert!(
        WopiClient::validate_token(&token, secret).is_err(),
        "WOPI token presenting a foreign aud claim must be rejected"
    );
}

#[test]
fn p2_wopi_token_expired_is_rejected() {
    let claims = Claims {
        sub: "audit-file".into(),
        exp: (chrono::Utc::now() - chrono::Duration::hours(1)).timestamp() as usize,
        iat: None,
        user_id: None,
        iss: Some(crate::wopi::WOPI_TOKEN_ISSUER.into()),
    };
    let token = WopiClient::encode_token(&claims, "audit-secret").unwrap();
    assert!(
        WopiClient::validate_token(&token, "audit-secret").is_err(),
        "expired WOPI access token must be rejected"
    );
}

#[test]
fn p2_wopi_token_wrong_secret_is_rejected() {
    let claims = Claims {
        sub: "audit-file".into(),
        exp: (chrono::Utc::now() + chrono::Duration::hours(1)).timestamp() as usize,
        iat: None,
        user_id: None,
        iss: Some(crate::wopi::WOPI_TOKEN_ISSUER.into()),
    };
    let token = WopiClient::encode_token(&claims, "issuer-secret").unwrap();
    assert!(
        WopiClient::validate_token(&token, "docserver-secret").is_err(),
        "WOPI token signed with a different secret must be rejected"
    );
}

#[test]
fn p2_wopi_token_alg_none_is_rejected() {
    let token = hand_rolled_jwt(
        &json!({"alg": "none", "typ": "JWT"}),
        &json!({
            "sub": "audit-file",
            "exp": chrono::Utc::now().timestamp() + 3600,
        }),
        "",
    );
    assert!(
        WopiClient::validate_token(&token, "audit-secret").is_err(),
        "alg:none WOPI token must be rejected"
    );
}

// ── P3 — WOPI CORRECTNESS (locks, stale locks, discovery shape) ────────

#[test]
fn p3_conflicting_holder_cannot_lock_unlock_or_refresh() {
    let store = WopiLockStore::new();
    assert_eq!(store.acquire("f", "holder-A"), LockOutcome::Ok);
    // A different live id never takes the lock over on any verb:
    assert_eq!(
        store.acquire("f", "holder-B"),
        LockOutcome::Conflict {
            current: Some("holder-A".into()),
            reason: "file is locked by another holder",
        }
    );
    assert_eq!(
        store.release("f", "holder-B"),
        LockOutcome::Conflict {
            current: Some("holder-A".into()),
            reason: "lock mismatch: presented id does not hold the lock",
        }
    );
    assert_eq!(
        store.refresh("f", "holder-B"),
        LockOutcome::Conflict {
            current: Some("holder-A".into()),
            reason: "lock mismatch: presented id does not hold the lock",
        }
    );
    assert_eq!(store.current("f").as_deref(), Some("holder-A"));
}

#[test]
fn p3_release_requires_the_holder_and_frees_the_file() {
    let store = WopiLockStore::new();
    let _ = store.acquire("f", "holder-A");
    // Unlock with no lock held at all is a conflict, never a silent success:
    assert_eq!(
        store.release("fresh", "holder-A"),
        LockOutcome::Conflict {
            current: None,
            reason: "file is not locked",
        }
    );
    assert_eq!(store.release("f", "holder-A"), LockOutcome::Ok);
    assert_eq!(store.current("f"), None);
    // Freed file can be locked again by the former challenger:
    assert_eq!(store.acquire("f", "holder-B"), LockOutcome::Ok);
}

#[test]
fn p3_stale_lock_expires_and_stops_binding_the_file() {
    // Stale-lock contract: while LIVE the lock binds every verb (P3 above);
    // once EXPIRED it cannot block a new editor forever — takeover by a
    // fresh holder succeeds without any UNLOCK dance.
    let store = WopiLockStore::with_ttl(std::time::Duration::from_millis(60));
    assert_eq!(store.acquire("f", "stale-holder"), LockOutcome::Ok);
    assert_eq!(store.current("f").as_deref(), Some("stale-holder"));
    std::thread::sleep(std::time::Duration::from_millis(120));
    assert_eq!(
        store.current("f"),
        None,
        "expired lock must be dropped lazily"
    );
    assert_eq!(store.acquire("f", "new-holder"), LockOutcome::Ok);
}

#[test]
fn p3_reacquire_by_same_holder_refreshes_the_expiry() {
    let store = WopiLockStore::with_ttl(std::time::Duration::from_millis(120));
    assert_eq!(store.acquire("f", "holder-A"), LockOutcome::Ok);
    std::thread::sleep(std::time::Duration::from_millis(80));
    // Reaffirm (MS-WOPI LOCK idempotency): same id → Ok, expiry reset.
    assert_eq!(store.acquire("f", "holder-A"), LockOutcome::Ok);
    std::thread::sleep(std::time::Duration::from_millis(80));
    // 160ms total > the 120ms TTL — only live because of the reaffirm.
    assert_eq!(
        store.current("f").as_deref(),
        Some("holder-A"),
        "reaffirming LOCK must extend the holder's expiry"
    );
}

#[tokio::test]
async fn p3_putfile_under_a_live_lock_requires_the_holder_lock() {
    // Bytes-level stale/foreign-lock enforcement (MS-WOPI PutFile): with a
    // live lock held by holder-A, an upload presenting holder-B's id is
    // rejected 409 + X-WOPI-Lock BEFORE any upstream write is attempted
    // (the configured upstream is a closed port, so a proxy attempt would
    // surface as 502 — anything but 409 proves the check was skipped).
    let config = audit_config();
    let state = AppState::new(config);
    assert_eq!(
        state.wopi_locks.acquire("audit-file", "holder-A"),
        LockOutcome::Ok
    );

    let app = axum::Router::new()
        .route(
            "/wopi/files/{file_id}/contents",
            axum::routing::post(crate::wopi::wopi_put_file),
        )
        .with_state(state);
    let valid_jwt = {
        let claims = Claims {
            sub: "audit-file".into(),
            exp: (chrono::Utc::now() + chrono::Duration::hours(1)).timestamp() as usize,
            iat: None,
            user_id: None,
            iss: Some(crate::wopi::WOPI_TOKEN_ISSUER.into()),
        };
        WopiClient::encode_token(&claims, "audit-secret").unwrap()
    };
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/wopi/files/audit-file/contents?access_token={valid_jwt}"
                ))
                .header("x-wopi-lock", "holder-B")
                .body(Body::from("attacker bytes"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    assert_eq!(
        resp.headers().get("x-wopi-lock").unwrap(),
        "holder-A",
        "409 must name the live holder"
    );
    assert!(
        resp.headers()
            .get("x-wopi-lockfailurereason")
            .is_some_and(|v| !v.is_empty()),
        "409 must carry a failure reason"
    );
}

#[tokio::test]
async fn p3_discovery_payload_shape_declares_policy_locks_and_update_requirements() {
    // Discovery contract: the payload must be well-formed XML rooted at
    // wopi-discovery, carry a <policy> block with <Locks/>, point every
    // urlsrc at the configured public URL, and require locks+update on EVERY
    // edit action (a host that reads only one action must not enable an
    // un-locked editor).
    let client = WopiClient::new(
        "http://127.0.0.1:9".into(),
        "https://editor.example.com".into(),
        false,
    );
    let xml = client.get_discovery().await.unwrap();
    let doc = roxmltree::Document::parse(&xml).expect("discovery must be well-formed XML");
    let root = doc.root_element();
    assert_eq!(
        root.tag_name().name(),
        "wopi-discovery",
        "discovery root must be wopi-discovery"
    );
    let policy = root
        .descendants()
        .find(|n| n.tag_name().name() == "policy")
        .expect("discovery must declare a <policy> block");
    assert!(
        policy.children().any(|n| n.tag_name().name() == "Locks"),
        "policy must declare locks support"
    );
    let mut edit_actions = 0;
    for node in root
        .descendants()
        .filter(|n| n.tag_name().name() == "action")
    {
        if node.attribute("name") != Some("edit") {
            continue;
        }
        edit_actions += 1;
        let requires = node.attribute("requires").unwrap_or_default();
        assert!(
            requires.contains("locks") && requires.contains("update"),
            "edit action ext={} must require locks,update (got requires={requires:?})",
            node.attribute("ext").unwrap_or("?")
        );
        let urlsrc = node.attribute("urlsrc").unwrap_or_default();
        assert!(
            urlsrc.starts_with("https://editor.example.com/"),
            "urlsrc must be anchored at the configured public URL, got {urlsrc}"
        );
        assert!(
            !urlsrc.contains("WOPISrc="),
            "urlsrc must not embed a WOPISrc query"
        );
    }
    assert!(
        edit_actions >= 5,
        "discovery must keep advertising the edit actions ({edit_actions} found)"
    );
}

// ── P4 — PATH TRAVERSAL (every file-serving leg) ────────────────────────

#[tokio::test]
async fn p4_dictionary_rejects_dotdot_traversal() {
    let app = create_app(audit_config());
    for uri in [
        "/dictionaries/../../etc/hosts",
        "/dictionaries/..%2f..%2fetc%2fhosts",
        "/dictionaries/en-US/../../../etc/hosts",
    ] {
        let resp = app
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::FORBIDDEN,
            "dictionary leg must reject traversal attempt {uri}"
        );
    }
}

#[tokio::test]
#[serial_test::serial]
async fn p4_dictionary_absolute_targets_are_contained_in_the_root() {
    // X24-F4 (CLOSED by X25-TRAVERSAL): serve_dictionary used to `Path::join`
    // the raw capture after only the `..` guard, so an ABSOLUTE target
    // (`%2fetc%2fhosts` → the capture arrives percent-decoded) made `join`
    // DISCARD the dictionaries root and served filesystem paths verbatim
    // (measured by X24: GET /dictionaries/%2fetc%2fhosts → 200 with the
    // exact /etc/hosts bytes). The leg now canonicalizes and refuses
    // anything that resolves outside the root: absolute targets answer 403,
    // plain misses stay 404, and real in-root dictionaries still serve 200.
    let dict_root = std::env::temp_dir().join(format!("wo-audit-dict-root-{}", std::process::id()));
    std::fs::create_dir_all(dict_root.join("en_US")).unwrap();
    let dict_bytes = b"TRY aff#\nhermetic dictionary bytes\n".to_vec();
    std::fs::write(dict_root.join("en_US").join("en_US.aff"), &dict_bytes).unwrap();
    // A REAL file outside the dictionaries root (hermetic stand-in for
    // /etc/hosts — the pin must not depend on the host's filesystem shape).
    let escape = std::env::temp_dir().join(format!("wo-audit-dict-escape-{}", std::process::id()));
    std::fs::write(&escape, b"outside-the-dictionaries-root").unwrap();

    // Route the production handler at the hermetic root (the env read is the
    // only thing between the axum handler and `serve_dictionary_from`).
    let previous = std::env::var("DICTIONARIES_DIR").ok();
    std::env::set_var("DICTIONARIES_DIR", &dict_root);
    let app = create_app(audit_config());
    let outcome = async {
        // Control: a real in-root dictionary still serves 200, exact bytes —
        // containment must not brick the spellchecker leg.
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/dictionaries/en-US.aff")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = resp.status();
        let body = axum::body::to_bytes(resp.into_body(), 1 << 20)
            .await
            .unwrap()
            .to_vec();
        assert_eq!(
            status,
            StatusCode::OK,
            "control: an in-root dictionary must still serve (got body {:?})",
            String::from_utf8_lossy(&body)
        );
        assert_eq!(body, dict_bytes, "control: exact in-root bytes");

        // The literal X24-F4 probe: /etc/hosts must NOT be served.
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/dictionaries/%2fetc%2fhosts")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = resp.status();
        let body = axum::body::to_bytes(resp.into_body(), 1 << 20)
            .await
            .unwrap()
            .to_vec();
        assert_ne!(
            status,
            StatusCode::OK,
            "X24-F4 regression: /dictionaries/%2fetc%2fhosts served a body of {:?}",
            String::from_utf8_lossy(&body)
        );
        assert_ne!(
            body,
            std::fs::read("/etc/hosts").unwrap_or_default(),
            "X24-F4 regression: the absolute target leaked /etc/hosts bytes"
        );

        // Hermetic absolute target: an EXISTING file outside the root — the
        // canonicalize + starts_with containment resolves it and refuses it.
        let uri = format!(
            "/dictionaries/%2F{}",
            escape.to_string_lossy().replace('/', "%2F")
        );
        let resp = app
            .oneshot(Request::builder().uri(&uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::FORBIDDEN,
            "an absolute target must be contained (403), not served"
        );
    }
    .await;
    if let Some(v) = previous {
        std::env::set_var("DICTIONARIES_DIR", v);
    } else {
        std::env::remove_var("DICTIONARIES_DIR");
    }
    let _ = std::fs::remove_dir_all(&dict_root);
    let _ = std::fs::remove_file(&escape);
    outcome
}

#[tokio::test]
async fn p4_editor_assets_absolute_targets_are_contained_in_the_ui_root() {
    // X24-F5 (CLOSED by X25-TRAVERSAL): same join-without-canonicalization
    // class in serve_editor_assets on the `/editors/{type}/{*asset_path}`
    // leg — the capture is percent-decoded by the Path extractor, the `..`
    // guard passed an absolute target untouched, and
    // `editor_ui_dir/word.join("/etc/hosts")` resolved to /etc/hosts
    // (measured by X24: GET /editors/word/%2fetc%2fhosts → 200). The leg
    // now canonicalizes and refuses anything that resolves outside the
    // app's UI directory. (The `/word/assets/{*asset_path}` leg prepends
    // "assets/", which keeps the join relative — pinned here too.)
    let ui_root = std::env::temp_dir().join(format!("wo-audit-ui-word-{}", std::process::id()));
    std::fs::create_dir_all(ui_root.join("word")).unwrap();
    std::fs::write(
        ui_root.join("word").join("index.html"),
        b"<html>audit</html>",
    )
    .unwrap();
    std::fs::write(
        ui_root.join("word").join("probe.js"),
        b"console.log('audit');",
    )
    .unwrap();
    // A REAL file outside the UI root (hermetic stand-in for /etc/hosts).
    let escape = std::env::temp_dir().join(format!("wo-audit-ui-escape-{}", std::process::id()));
    std::fs::write(&escape, b"outside-the-ui-root").unwrap();

    let config = DocServerConfig {
        editor_ui_dir: ui_root.to_string_lossy().into_owned(),
        ..audit_config()
    };
    let app = create_app(config);
    let escape_uri = format!(
        "/editors/word/%2F{}",
        escape.to_string_lossy().replace('/', "%2F")
    );
    let outcome = async {
        // Control: the editor index and a real in-root asset still serve 200
        // — containment must not brick the editor-asset legs.
        for (uri, expected) in [
            ("/editors/word/", "<html>audit</html>".as_bytes()),
            ("/editors/word/probe.js", "console.log('audit');".as_bytes()),
        ] {
            let resp = app
                .clone()
                .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            let status = resp.status();
            let body = axum::body::to_bytes(resp.into_body(), 1 << 20)
                .await
                .unwrap()
                .to_vec();
            assert_eq!(
                status,
                StatusCode::OK,
                "control: {uri} must still serve (got body {:?})",
                String::from_utf8_lossy(&body)
            );
            assert_eq!(body, expected, "control: exact in-root bytes for {uri}");
        }

        // Absolute targets must never be served: the literal X24-F5 probe
        // (/etc/hosts), an existing out-of-root file (403), and the
        // `assets/`-prefixed sibling leg X24 measured as neutral.
        for uri in [
            "/editors/word/%2fetc%2fhosts",
            "/editors/word//etc/hosts",
            escape_uri.as_str(),
            "/word/assets/%2fetc%2fhosts",
        ] {
            let resp = app
                .clone()
                .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            let status = resp.status();
            let body = axum::body::to_bytes(resp.into_body(), 1 << 20)
                .await
                .unwrap();
            assert_ne!(
                status,
                StatusCode::OK,
                "editor-asset leg must never serve {uri} (got the body {:?})",
                String::from_utf8_lossy(&body)
            );
        }
        // And the existing out-of-root file is refused outright.
        let resp = app
            .oneshot(
                Request::builder()
                    .uri(escape_uri.as_str())
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::FORBIDDEN,
            "an absolute target must be contained (403), not served"
        );
    }
    .await;
    let _ = std::fs::remove_dir_all(&ui_root);
    let _ = std::fs::remove_file(&escape);
    outcome
}

#[tokio::test]
async fn p4_ui_fallback_rejects_traversal_and_absolute_targets() {
    // The ServeDir-replacement fallback (only mounted when a real UI dir
    // exists): `..` segments are rejected and the leading-slash strip means
    // an absolute target degrades to a miss INSIDE the root, never an
    // absolute read. Property HOLDS — pinned so it stays that way.
    let ui_root = std::env::temp_dir().join(format!("wo-audit-ui-root-{}", std::process::id()));
    std::fs::create_dir_all(&ui_root).unwrap();
    std::fs::write(ui_root.join("probe.js"), b"console.log('audit');").unwrap();

    let config = DocServerConfig {
        editor_ui_dir: ui_root.to_string_lossy().into_owned(),
        ..audit_config()
    };
    let app = create_app(config);
    let outcome = async {
        // Control: the fallback serves real files from inside the root.
        let resp = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/probe.js")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::OK,
            "control: fallback must serve in-root files"
        );
        for uri in [
            "/../etc/hosts",
            "/..%2fetc%2fhosts",
            "//etc/hosts",
            "/%2fetc%2fhosts",
        ] {
            let resp = app
                .clone()
                .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            let status = resp.status();
            let body = axum::body::to_bytes(resp.into_body(), 1 << 20)
                .await
                .unwrap();
            assert_ne!(
                status,
                StatusCode::OK,
                "ui fallback must never serve {uri} (got the body {:?})",
                String::from_utf8_lossy(&body)
            );
        }
    }
    .await;
    let _ = std::fs::remove_dir_all(&ui_root);
    outcome
}

// ── Route-table parser self-test (keeps the P1 walk honest) ────────────

#[test]
fn p1_route_table_parser_handles_macros_and_method_chains() {
    let src = r#"
        let router = Router::new()
            .route("/health", get(health_handler))
            .route("/wopi/files/{file_id}", get(info).post(lock))
            .route(
                "/api/long/path",
                put(handler_a).post(handler_b),
            )
            .route("/api/plugins/{id}", axum::routing::delete(uninstall))
            .route("/hosting/wopi/{*path}", any(hosting_handler))
            .route(concat!("/", $app, "/"), get(idx))
            ;
    "#;
    let table = parse_route_table(src);
    let find = |p: &str| table.iter().find(|(path, _)| path == p).unwrap();
    assert_eq!(table.len(), 5, "concat! route must be skipped");
    let (_, m) = find("/health");
    assert_eq!(m, &["get".to_string()]);
    let (_, m) = find("/wopi/files/{file_id}");
    assert!(m.iter().any(|x| x == "get") && m.iter().any(|x| x == "post"));
    let (_, m) = find("/api/long/path");
    assert!(m.iter().any(|x| x == "put") && m.iter().any(|x| x == "post"));
    let (_, m) = find("/api/plugins/{id}");
    assert_eq!(m, &["delete".to_string()]);
    let (_, m) = find("/hosting/wopi/{*path}");
    assert_eq!(m, &["any".to_string()]);
    assert_eq!(mutating_verb(&find("/api/plugins/{id}").1), "DELETE");
    assert_eq!(mutating_verb(&find("/hosting/wopi/{*path}").1), "POST");
}
