// WOPI client — calls the OCIS WOPI host and validates JWT tokens.
//
// Production hardening: timeouts, retry with exponential backoff,
// and discovery response caching.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use axum::{
    extract::{Path, Query, State},
    http::HeaderMap,
    response::{IntoResponse, Json},
};
use jsonwebtoken::{decode, encode, DecodingKey, EncodingKey, Header, Validation};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::AppError;
use crate::AppState;

/// Issuer stamped into every WOPI access token this server mints and
/// required (strict-when-present, see [`WopiClient::validate_token`]) of
/// every token it verifies — the provider and the verifier sides of the
/// WOPI token space must agree on it.
pub const WOPI_TOKEN_ISSUER: &str = "wo-docserver";

/// JWT claims carried in access tokens issued by OCIS.
///
/// OCIS-signed WOPI tokens have the shape:
/// `{ "WopiContext": { "AccessToken": "...", ... }, "exp": <unix_ts> }`
/// and do NOT include `sub`/`iat`/`user_id`. Because wo-docserver only
/// validates the signature and forwards the token verbatim to the WOPI
/// host, every field except `exp` is optional and defaults if absent.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Claims {
    /// Subject — typically the user or file identifier.
    #[serde(default)]
    pub sub: String,
    /// Expiration time (Unix timestamp).
    pub exp: usize,
    /// Issued-at time (Unix timestamp).
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub iat: Option<usize>,
    /// User ID accessing the resource.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub user_id: Option<String>,
    /// Token issuer. Tokens minted by this server always carry
    /// [`WOPI_TOKEN_ISSUER`]. Real OCIS collaboration tokens historically
    /// omit the claim (same compatibility rule as `aud`: strict-when-present
    /// — a token that PRESENTS a foreign issuer is rejected, one that omits
    /// it still has to present the shared secret's signature).
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub iss: Option<String>,
}

/// Cached discovery XML with a fetch timestamp.
#[derive(Debug, Clone)]
struct CachedDiscovery {
    xml: String,
    fetched_at: Instant,
}

/// WOPI client that proxies requests to the upstream WOPI host (OCIS).
#[derive(Debug, Clone)]
pub struct WopiClient {
    http: Client,
    wopi_host_url: String,
    public_url: String,
    discovery_cache: std::sync::Arc<Mutex<Option<CachedDiscovery>>>,
}

/// Maximum number of retry attempts for transient WOPI host failures.
const MAX_RETRIES: u32 = 3;

/// Initial backoff duration (doubles each attempt).
const INITIAL_BACKOFF: Duration = Duration::from_millis(100);

/// Discovery XML cache TTL.
const DISCOVERY_CACHE_TTL: Duration = Duration::from_secs(60);

impl WopiClient {
    /// Create a new WOPI client targeting the given host URL.
    ///
    /// Configures connect timeout (5s) and total request timeout (30s)
    /// to prevent hung connections when OCIS is unreachable.
    pub fn new(wopi_host_url: String, public_url: String, insecure: bool) -> Self {
        let mut builder = Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(30));
        if insecure {
            builder = builder.danger_accept_invalid_certs(true);
        }
        let http = builder.build().expect("valid reqwest client config");
        Self {
            http,
            wopi_host_url,
            public_url,
            discovery_cache: std::sync::Arc::new(Mutex::new(None)),
        }
    }

    /// GET CheckFileInfo from the WOPI host.
    pub async fn check_file_info(
        &self,
        file_id: &str,
        access_token: &str,
    ) -> Result<serde_json::Value> {
        let url = format!(
            "{}/wopi/files/{}?access_token={}",
            self.wopi_host_url, file_id, access_token
        );
        let http = self.http.clone();
        retry_with_backoff(|| async {
            let resp = http.get(&url).send().await?;
            if !resp.status().is_success() {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                return Err(anyhow::anyhow!(
                    "WOPI CheckFileInfo upstream {status}: {body}"
                ));
            }
            let body: serde_json::Value = resp.json().await?;
            Ok(body)
        })
        .await
        .context("check_file_info")
    }

    /// GET file contents from the WOPI host.
    pub async fn get_file(&self, file_id: &str, access_token: &str) -> Result<Vec<u8>> {
        let url = format!(
            "{}/wopi/files/{}/contents?access_token={}",
            self.wopi_host_url, file_id, access_token
        );
        let http = self.http.clone();
        retry_with_backoff(|| async {
            let resp = http.get(&url).send().await?;
            if !resp.status().is_success() {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                return Err(anyhow::anyhow!("WOPI GetFile upstream {status}: {body}"));
            }
            // Detect HTML error pages returned with 200 status (some proxies do this)
            let content_type = resp
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .to_string();
            if content_type.contains("text/html") {
                let status = resp.status();
                let body = resp.text().await.unwrap_or_default();
                return Err(anyhow::anyhow!(
                    "WOPI GetFile returned HTML instead of file content (status {status}, content-type: {content_type}): {body}"
                ));
            }
            let bytes = resp.bytes().await?;
            Ok(bytes.to_vec())
        })
        .await
        .context("get_file")
    }

    /// PUT file contents to the WOPI host.
    ///
    /// Implements the WOPI lock lifecycle around the upload:
    /// Lock → PutFile (with lock) → Unlock. The OpenCloud collaboration
    /// service rejects PutFile with "file must be locked first" unless the
    /// editing client holds the lock (contentconnector.go:256).
    pub async fn put_file(
        &self,
        file_id: &str,
        access_token: &str,
        data: Vec<u8>,
        wopi_override: Option<String>,
        wopi_lock: Option<String>,
        if_match: Option<String>,
    ) -> Result<()> {
        let base = format!("{}/wopi/files/{}", self.wopi_host_url, file_id);
        let contents_url = format!("{base}/contents?access_token={access_token}");
        let lock_url = format!("{base}?access_token={access_token}");
        // Stable per-proxy lock id: this docserver is the single WOPI client
        // proxying PutFile for all browser editors.
        let lock_id = "wo-docserver-lock".to_string();
        let http = self.http.clone();
        let _ = wopi_lock; // superseded by proxy-managed locking

        // ── 1. Acquire the lock (taking over a stale one if present) ──
        let acquire = |lid: String| {
            let http = http.clone();
            let url = lock_url.clone();
            async move {
                http.post(&url)
                    .header("X-WOPI-Override", "LOCK")
                    .header("X-WOPI-Lock", &lid)
                    .send()
                    .await
            }
        };
        match acquire(lock_id.clone()).await {
            Ok(resp) if resp.status().is_success() => {}
            // 409 Conflict: another holder owns the lock; its id comes back
            // in the X-WOPI-Lock response header. Take over, then re-lock.
            Ok(resp) if resp.status().as_u16() == 409 => {
                let existing = resp
                    .headers()
                    .get("x-wopi-lock")
                    .and_then(|v| v.to_str().ok())
                    .map(|s| s.to_string());
                if let Some(existing) = existing {
                    let unlock = http
                        .post(&lock_url)
                        .header("X-WOPI-Override", "UNLOCK")
                        .header("X-WOPI-Lock", &existing)
                        .send()
                        .await
                        .context("WOPI unlock request")?;
                    if !unlock.status().is_success() {
                        anyhow::bail!("WOPI unlock of stale lock failed: {}", unlock.status());
                    }
                }
                let resp = acquire(lock_id.clone())
                    .await
                    .context("WOPI re-lock request")?;
                if !resp.status().is_success() {
                    anyhow::bail!("WOPI lock failed after takeover: {}", resp.status());
                }
            }
            Ok(resp) => anyhow::bail!("WOPI lock failed: {}", resp.status()),
            Err(err) => return Err(err).context("WOPI lock request"),
        }

        // ── 2. Upload contents while holding the lock ──
        let mut req = http
            .post(&contents_url)
            .header("Content-Type", "application/octet-stream")
            .header("X-WOPI-Lock", &lock_id);
        if let Some(ref val) = wopi_override {
            req = req.header("X-WOPI-Override", val);
        }
        if let Some(ref val) = if_match {
            req = req.header("If-Match", val);
        }
        let resp = req.body(data).send().await.context("WOPI PutFile upload")?;
        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            // Best-effort release so the next autosave starts clean.
            let _ = http
                .post(&lock_url)
                .header("X-WOPI-Override", "UNLOCK")
                .header("X-WOPI-Lock", &lock_id)
                .send()
                .await;
            anyhow::bail!("WOPI PutFile upstream {status}: {body}");
        }

        // ── 3. Release the lock (best-effort) ──
        let _ = http
            .post(&lock_url)
            .header("X-WOPI-Override", "UNLOCK")
            .header("X-WOPI-Lock", &lock_id)
            .send()
            .await;

        Ok(())
    }

    /// User identity for a WOPI session, as the host's CheckFileInfo reports
    /// it (UserId / UserFriendlyName / IsAnonymousUser / OwnerId). The
    /// `GET /api/documents/{id}/user` endpoint serves these to the editor's
    /// info panel; when the host does not carry a field we say so honestly
    /// instead of fabricating one.
    pub async fn user_identity(
        &self,
        file_id: &str,
        access_token: &str,
    ) -> Result<serde_json::Value> {
        let info = self.check_file_info(file_id, access_token).await?;
        Ok(serde_json::json!({
            "wopi": true,
            "user_id": info.get("UserId").cloned().unwrap_or(serde_json::Value::Null),
            "user_name": info.get("UserFriendlyName").cloned().unwrap_or(serde_json::Value::Null),
            "is_anonymous": info.get("IsAnonymousUser").cloned().unwrap_or(serde_json::Value::Bool(false)),
            "owner_id": info.get("OwnerId").cloned().unwrap_or(serde_json::Value::Null),
            "base_file_name": info.get("BaseFileName").cloned().unwrap_or(serde_json::Value::Null),
        }))
    }

    /// Attempt to refresh a WOPI access token for a long-running session.
    ///
    /// The WOPI protocol does not define one universal renew endpoint —
    /// renewal is a host capability. We probe the WOPI host once with the
    /// standard `X-WOPI-Override: REFRESH_TOKEN` call against the file; a
    /// host that implements renewal answers `200` with the fresh token in
    /// the `X-WOPI-Token` response header.
    ///
    /// HONESTY: OpenCloud's collaboration service does NOT implement this
    /// refresh verb (verified in earlier campaigns) — it returns non-2xx and
    /// we return `Ok(None)` so the caller can tell the user "the session may
    /// expire when the token's TTL passes" instead of pretending the token
    /// was renewed. A transport error is still an `Err` (that is a real
    /// failure, not a missing capability).
    pub async fn refresh_token(&self, file_id: &str, access_token: &str) -> Result<Option<String>> {
        let url = format!(
            "{}/wopi/files/{}?access_token={}",
            self.wopi_host_url, file_id, access_token
        );
        let http = self.http.clone();
        let resp = http
            .post(&url)
            .header("X-WOPI-Override", "REFRESH_TOKEN")
            .send()
            .await
            .context("wopi token refresh request")?;
        if !resp.status().is_success() {
            // Non-2xx = host does not expose renewal (the honest answer).
            return Ok(None);
        }
        let refreshed = resp
            .headers()
            .get("x-wopi-token")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());
        Ok(refreshed)
    }

    /// Expiry (unix seconds) of an access token's `exp` claim, when it
    /// decodes against the shared secret. Returns `None` when the token is
    /// not a JWT we can read (e.g. passthrough mode or opaque tokens) —
    /// callers use this to report "expires at T" on the refresh path.
    pub fn token_expiry(access_token: &str, secret: &str) -> Option<usize> {
        WopiClient::validate_token(access_token, secret)
            .ok()
            .map(|claims| claims.exp)
    }

    /// Validate a JWT access token using the shared secret.
    ///
    /// Beyond signature + expiry this enforces the issuer agreement
    /// (X24-F2): a token that PRESENTS any issuer other than
    /// [`WOPI_TOKEN_ISSUER`] is rejected — a token minted for another
    /// purpose under the same shared secret can never be replayed here.
    /// Tokens that omit `iss` (the real OCIS collaboration shape, same
    /// strict-when-present rule as `aud`) still have to carry a valid
    /// signature, so trust never rests on more than secret possession
    /// plus issuer agreement.
    pub fn validate_token(token: &str, secret: &str) -> Result<Claims> {
        let key = DecodingKey::from_secret(secret.as_bytes()).expect("jwt key");
        let data = decode::<Claims>(token, &key, &Validation::default())?;
        if let Some(iss) = &data.claims.iss {
            if iss != WOPI_TOKEN_ISSUER {
                anyhow::bail!(
                    "WOPI token issuer mismatch: expected '{WOPI_TOKEN_ISSUER}', got '{iss}'"
                );
            }
        }
        Ok(data.claims)
    }

    /// Encode a JWT token with the given claims and secret.
    pub fn encode_token(claims: &Claims, secret: &str) -> Result<String> {
        let key = EncodingKey::from_secret(secret.as_bytes()).expect("jwt key");
        let token = encode(&Header::default(), claims, &key)?;
        Ok(token)
    }

    /// Returns WOPI discovery XML.
    ///
    /// Uses an in-memory cache with a 60-second TTL to avoid regenerating
    /// the XML on every request. The XML is built from the configured
    /// public URL — in production this should ideally proxy to the
    /// upstream WOPI host's real discovery endpoint.
    pub async fn get_discovery(&self) -> Result<String> {
        {
            let guard = self.discovery_cache.lock().unwrap();
            if let Some(cached) = guard.as_ref() {
                if cached.fetched_at.elapsed() < DISCOVERY_CACHE_TTL {
                    return Ok(cached.xml.clone());
                }
            }
        }

        let base = self.public_url.trim_end_matches('/');
        // Note: the urlsrc attributes intentionally do NOT include a WOPISrc query
        // parameter. OpenCloud's collaboration service (the WOPI app provider) fetches
        // this discovery XML, parses the urlsrc as a base URL, and appends WOPISrc
        // (plus optional lang/dchat params) itself via its addQueryToURL logic.
        // Including `?WOPISrc=<WOPISrc>` here would produce a malformed app_url with
        // a double WOPISrc parameter (`?WOPISrc=<WOPISrc>&WOPISrc=<actual>`).
        // The `<policy>` block declares the WOPI capabilities this app actually
        // implements (MS-WOPI discovery § policy elements), so the host can tell
        // that editing + locking + save-as are supported and enable the edit/save UI.
        //   Locks                  — put_file performs the Lock → PutFile → Unlock dance
        //   UserCanSave            — PutFile (save) is implemented
        //   SupportsRename         — PutRelativeFile rename is implemented
        //   SupportsSaveAs         — PutRelativeFile save-as is implemented
        //   ReadWrite              — both GetFile and PutFile are implemented
        // (UserCanNotWriteRelative was dropped: PutRelativeFile is implemented at
        //  POST /wopi/files/{id}/put_relative_file.)
        // (Deliberately NOT advertised: RefreshToken/GetFileVersion/ContainerLocks —
        //  those endpoints do not exist here.)
        // Edit actions carry requires="locks,update" so hosts know they must provide
        // WOPI Lock + PutFile (update) support for editing; view actions need neither.
        let xml = format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<wopi-discovery>
  <net-zone name="external-http">
    <app name="World Office Document Server" href="{base}">
      <!-- Word / Document -->
      <action name="edit" ext="docx" urlsrc="{base}/hosting/wopi/word/edit" requires="locks,update"/>
      <action name="edit" ext="odt" urlsrc="{base}/hosting/wopi/word/edit" requires="locks,update"/>
      <action name="edit" ext="fodt" urlsrc="{base}/hosting/wopi/word/edit" requires="locks,update"/>
      <action name="view" ext="ott" urlsrc="{base}/hosting/wopi/word/edit"/>
      <action name="edit" ext="rtf" urlsrc="{base}/hosting/wopi/word/edit" requires="locks,update"/>
      <!-- Spreadsheet -->
      <action name="edit" ext="xlsx" urlsrc="{base}/hosting/wopi/sheet/edit" requires="locks,update"/>
      <action name="edit" ext="ods" urlsrc="{base}/hosting/wopi/sheet/edit" requires="locks,update"/>
      <action name="edit" ext="fods" urlsrc="{base}/hosting/wopi/sheet/edit" requires="locks,update"/>
      <action name="view" ext="ots" urlsrc="{base}/hosting/wopi/sheet/edit"/>
      <!-- Presentation -->
      <action name="edit" ext="pptx" urlsrc="{base}/hosting/wopi/slide/edit" requires="locks,update"/>
      <action name="edit" ext="odp" urlsrc="{base}/hosting/wopi/slide/edit" requires="locks,update"/>
      <action name="edit" ext="fodp" urlsrc="{base}/hosting/wopi/slide/edit" requires="locks,update"/>
      <action name="view" ext="otp" urlsrc="{base}/hosting/wopi/slide/edit"/>
      <!-- Diagram / Visio -->
      <action name="edit" ext="vsdx" urlsrc="{base}/hosting/wopi/diagram/edit" requires="locks,update"/>
      <action name="view" ext="vssx" urlsrc="{base}/hosting/wopi/diagram/view"/>
      <action name="view" ext="vstx" urlsrc="{base}/hosting/wopi/diagram/view"/>
      <action name="view" ext="vsdm" urlsrc="{base}/hosting/wopi/diagram/view"/>
      <action name="view" ext="vssm" urlsrc="{base}/hosting/wopi/diagram/view"/>
      <action name="view" ext="vstm" urlsrc="{base}/hosting/wopi/diagram/view"/>
      <!-- PDF -->
      <action name="view" ext="pdf" urlsrc="{base}/hosting/wopi/pdf/view"/>
      <!-- Capabilities we honestly implement (see comment above the XML). -->
      <policy>
        <Locks/>
        <UserCanSave/>
        <SupportsRename/>
        <SupportsSaveAs/>
        <ReadWrite/>
      </policy>
    </app>
  </net-zone>
</wopi-discovery>
"#
        );

        {
            let mut guard = self.discovery_cache.lock().unwrap();
            *guard = Some(CachedDiscovery {
                xml: xml.clone(),
                fetched_at: Instant::now(),
            });
        }

        Ok(xml)
    }
}

/// Retry a fallible async operation with exponential backoff.
///
/// Only retries on transport-level errors (connection refused, DNS failure,
/// TLS handshake failure, timeouts). HTTP 4xx/5xx responses are NOT retried
/// because those indicate application-level issues.
///
/// Backoff sequence: 100ms, 200ms, 400ms, 800ms, 1600ms (capped at 5s).
async fn retry_with_backoff<F, Fut, T>(f: F) -> Result<T>
where
    F: Fn() -> Fut,
    Fut: std::future::Future<Output = Result<T>>,
{
    let mut attempt = 0u32;
    loop {
        match f().await {
            Ok(value) => return Ok(value),
            Err(err) => {
                if !is_transient_error(&err) {
                    return Err(err);
                }
                attempt += 1;
                if attempt > MAX_RETRIES {
                    return Err(
                        err.context(format!("WOPI host unreachable after {MAX_RETRIES} retries"))
                    );
                }
                let delay = INITIAL_BACKOFF
                    .checked_mul(2u32.pow(attempt - 1))
                    .unwrap_or(Duration::from_secs(5));
                tokio::time::sleep(delay).await;
            }
        }
    }
}

/// Returns true if the error looks like a transient transport failure.
fn is_transient_error(err: &anyhow::Error) -> bool {
    if let Some(reqwest_err) = err.downcast_ref::<reqwest::Error>() {
        return reqwest_err.is_connect() || reqwest_err.is_timeout() || reqwest_err.is_request();
    }
    false
}

/// A scripted upstream response served by [`mock_upstream::spawn`].
#[cfg(test)]
pub(crate) struct Script {
    /// Requests whose path ends with this suffix consume this script.
    pub path_suffix: &'static str,
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

#[cfg(test)]
impl Script {
    pub fn json(path_suffix: &'static str, status: u16, body: serde_json::Value) -> Self {
        Self {
            path_suffix,
            status,
            headers: vec![("content-type", "application/json".into())],
            body: body.to_string().into_bytes(),
        }
    }

    pub fn bytes(path_suffix: &'static str, status: u16, body: &[u8]) -> Self {
        Self {
            path_suffix,
            status,
            headers: vec![("content-type", "application/octet-stream".into())],
            body: body.to_vec(),
        }
    }
}

/// In-process scriptable fake of the OCIS WOPI host. Records every request
/// (method, path, query, selected headers, body) and serves the first script
/// matching the path suffix, popped in order; unmatched requests get 200 {}.
#[cfg(test)]
pub(crate) mod mock_upstream {
    use super::Script;
    use axum::body::Body;
    use axum::extract::{Request, State};
    use axum::http::Response;
    use axum::routing::any;
    use axum::Router;
    use std::collections::HashMap;
    use std::sync::Mutex;

    #[derive(Clone)]
    pub(crate) struct Recorded {
        pub method: String,
        pub path: String,
        pub query: String,
        pub headers: HashMap<String, String>,
        pub body: Vec<u8>,
    }

    impl Recorded {
        pub fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .get(&name.to_ascii_lowercase())
                .map(|s| s.as_str())
        }
    }

    #[derive(Default)]
    pub(crate) struct MockState {
        pub requests: Mutex<Vec<Recorded>>,
        pub scripts: Mutex<Vec<Script>>,
    }

    /// Spawn the mock on 127.0.0.1:0. Returns its base URL and shared state.
    pub(crate) async fn spawn(scripts: Vec<Script>) -> (String, std::sync::Arc<MockState>) {
        let state = std::sync::Arc::new(MockState {
            requests: Mutex::new(Vec::new()),
            scripts: Mutex::new(scripts),
        });
        let app = Router::new()
            .route(
                "/{*path}",
                any(
                    |State(st): State<std::sync::Arc<MockState>>, req: Request| async move {
                        let (parts, body) = req.into_parts();
                        let body = axum::body::to_bytes(body, 16 * 1024 * 1024)
                            .await
                            .unwrap_or_default();
                        st.requests.lock().unwrap().push(Recorded {
                            method: parts.method.to_string(),
                            path: parts.uri.path().to_string(),
                            query: parts.uri.query().unwrap_or("").to_string(),
                            headers: parts
                                .headers
                                .iter()
                                .map(|(k, v)| {
                                    (
                                        k.as_str().to_ascii_lowercase(),
                                        v.to_str().unwrap_or("").to_string(),
                                    )
                                })
                                .collect(),
                            body: body.to_vec(),
                        });
                        let script = {
                            let mut scripts = st.scripts.lock().unwrap();
                            scripts
                                .iter()
                                .position(|s| parts.uri.path().ends_with(s.path_suffix))
                                .map(|idx| scripts.remove(idx))
                        };
                        let script = script.unwrap_or(Script {
                            path_suffix: "",
                            status: 200,
                            headers: vec![("content-type", "application/json".into())],
                            body: b"{}".to_vec(),
                        });
                        let mut builder = Response::builder().status(script.status);
                        for (k, v) in &script.headers {
                            builder = builder.header(*k, v);
                        }
                        builder.body(Body::from(script.body)).unwrap()
                    },
                ),
            )
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        (url, state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_discovery_uses_configured_public_url() {
        let client = WopiClient::new(
            "http://ocis:9200".into(),
            "https://editor.example.com".into(),
            false,
        );
        let xml = client.get_discovery().await.unwrap();
        assert!(xml.contains("href=\"https://editor.example.com\""));
        // urlsrc must NOT include a WOPISrc query param — OpenCloud adds it itself
        assert!(xml.contains("urlsrc=\"https://editor.example.com/hosting/wopi/word/edit\""));
        assert!(xml.contains("urlsrc=\"https://editor.example.com/hosting/wopi/sheet/edit\""));
        assert!(xml.contains("urlsrc=\"https://editor.example.com/hosting/wopi/slide/edit\""));
        assert!(xml.contains("urlsrc=\"https://editor.example.com/hosting/wopi/diagram/edit\""));
        assert!(xml.contains("urlsrc=\"https://editor.example.com/hosting/wopi/pdf/view\""));
        assert!(
            !xml.contains("WOPISrc="),
            "discovery urlsrc must not contain WOPISrc"
        );
        assert!(!xml.contains("localhost:8080"));
    }

    #[tokio::test]
    async fn test_discovery_advertises_policy_and_requires_contract() {
        // G3 (W2): the host (OpenCloud/MS/OO) reads the discovery's <policy> block
        // and the action requires="..." to know whether the app supports editing,
        // locking and saving. Both must be present or the host may never enable
        // the edit/save UI for our app.
        let client = WopiClient::new(
            "http://ocis:9200".into(),
            "https://editor.example.com".into(),
            false,
        );
        let xml = client.get_discovery().await.unwrap();

        // 1. A <policy> block declaring the capabilities we implement.
        assert!(
            xml.contains("<policy>"),
            "discovery must declare a <policy> block: {xml}"
        );
        // Only capabilities that actually exist (lock dance + save + rename/save-as + read/write).
        assert!(xml.contains("<Locks/>"), "policy must declare locks: {xml}");
        assert!(
            xml.contains("<UserCanSave/>"),
            "policy must declare save: {xml}"
        );
        assert!(
            xml.contains("<SupportsRename/>") && xml.contains("<SupportsSaveAs/>"),
            "policy must declare rename/save-as (PutRelativeFile is implemented): {xml}"
        );
        assert!(
            !xml.contains("UserCanNotWriteRelative"),
            "no-relative-save is obsolete — PutRelativeFile exists: {xml}"
        );
        assert!(
            xml.contains("<ReadWrite/>"),
            "policy must declare read-write: {xml}"
        );
        // RefreshToken is deliberately NOT declared — docserver has no RenewAccessToken.

        // 2. Every edit action requires locks + update so the host enables editing.
        let requires_edit = xml.matches("requires=\"locks,update\"").count();
        assert!(
            requires_edit >= 1,
            "discovery must carry requires=\"locks,update\" on edit actions: {xml}"
        );
        // ... and every one of the advertised edit actions carries it.
        let edit_actions = xml.matches("name=\"edit\"").count();
        assert_eq!(
            edit_actions, requires_edit,
            "every edit action must require lock+update (edit={edit_actions}, requires={requires_edit}): {xml}"
        );

        // 3. urlsrc values must be untouched — hosts append WOPISrc themselves.
        for ext in ["docx", "xlsx", "pptx", "vsdx"] {
            assert!(
                xml.contains(&format!("ext=\"{ext}\"")),
                "discovery must still advertise {ext}"
            );
        }
    }

    #[tokio::test]
    async fn test_discovery_cache_returns_cached_value() {
        let client = WopiClient::new(
            "http://ocis:9200".into(),
            "https://editor.example.com".into(),
            false,
        );
        let first = client.get_discovery().await.unwrap();
        let second = client.get_discovery().await.unwrap();
        assert_eq!(first, second);
    }

    #[test]
    fn test_jwt_roundtrip() {
        let secret = "test-secret-key";
        let claims = Claims {
            sub: "user-42".into(),
            exp: chrono::Utc::now().timestamp() as usize + 3600,
            iat: Some(chrono::Utc::now().timestamp() as usize),
            user_id: Some("alice".into()),
            // Provider/verifier agreement (X24-F2): the issuer we mint is
            // exactly the issuer the verifier accepts.
            iss: Some(WOPI_TOKEN_ISSUER.into()),
        };

        let token = WopiClient::encode_token(&claims, secret).unwrap();
        let decoded = WopiClient::validate_token(&token, secret).unwrap();

        assert_eq!(decoded.sub, "user-42");
        assert_eq!(decoded.user_id.as_deref(), Some("alice"));
    }

    #[test]
    fn test_jwt_invalid_secret_rejected() {
        let claims = Claims {
            sub: "user-42".into(),
            exp: chrono::Utc::now().timestamp() as usize + 3600,
            iat: None,
            user_id: None,
            iss: Some(WOPI_TOKEN_ISSUER.into()),
        };

        let token = WopiClient::encode_token(&claims, "correct-secret").unwrap();
        let result = WopiClient::validate_token(&token, "wrong-secret");
        assert!(result.is_err());
    }

    #[test]
    fn test_jwt_expired_token_rejected() {
        let claims = Claims {
            sub: "user-42".into(),
            exp: chrono::Utc::now().timestamp() as usize - 100,
            iat: None,
            user_id: None,
            iss: Some(WOPI_TOKEN_ISSUER.into()),
        };

        let token = WopiClient::encode_token(&claims, "secret").unwrap();
        let result = WopiClient::validate_token(&token, "secret");
        assert!(result.is_err());
    }

    // ── PutFile lock lifecycle (OpenCloud requires Lock → PutFile → Unlock) ──

    fn client_for(url: &str) -> WopiClient {
        WopiClient::new(url.into(), "https://editor.example.com".into(), false)
    }

    async fn requests(state: &mock_upstream::MockState) -> Vec<mock_upstream::Recorded> {
        state.requests.lock().unwrap().clone()
    }

    #[tokio::test]
    async fn test_put_file_happy_path_lock_upload_unlock() {
        let (url, state) = mock_upstream::spawn(vec![Script::bytes("/contents", 200, b"")]).await;
        client_for(&url)
            .put_file(
                "file-1",
                "tok-1",
                b"PK\x03\x04docx".to_vec(),
                Some("PUT".into()),
                None,
                Some("\"etag-7\"".into()),
            )
            .await
            .unwrap();
        let reqs = requests(&state).await;
        let ops: Vec<(&str, String)> = reqs
            .iter()
            .map(|r| {
                (
                    if r.path.ends_with("/contents") {
                        "contents"
                    } else {
                        r.header("x-wopi-override").unwrap_or("?")
                    },
                    r.header("x-wopi-lock").unwrap_or("").to_string(),
                )
            })
            .collect();
        assert_eq!(
            ops,
            vec![
                ("LOCK", "wo-docserver-lock".into()),
                ("contents", "wo-docserver-lock".into()),
                ("UNLOCK", "wo-docserver-lock".into()),
            ],
            "must Lock → PutFile → Unlock in order"
        );
        let upload = reqs.iter().find(|r| r.path.ends_with("/contents")).unwrap();
        assert_eq!(upload.method, "POST");
        assert_eq!(upload.body, b"PK\x03\x04docx");
        assert_eq!(
            upload.header("x-wopi-override"),
            Some("PUT"),
            "OpenCloud collaboration requires X-WOPI-Override: PUT on uploads"
        );
        assert_eq!(upload.header("if-match"), Some("\"etag-7\""));
        assert!(upload.query.contains("access_token=tok-1"));
    }

    #[tokio::test]
    async fn test_put_file_takes_over_stale_lock_on_409() {
        let (url, state) = mock_upstream::spawn(vec![
            Script {
                path_suffix: "/wopi/files/file-1",
                status: 409,
                headers: vec![("x-wopi-lock", "other-editor-lock".into())],
                body: b"{}".to_vec(),
            },
            Script::bytes("/contents", 200, b""),
        ])
        .await;
        client_for(&url)
            .put_file(
                "file-1",
                "tok",
                b"data".to_vec(),
                Some("PUT".into()),
                None,
                None,
            )
            .await
            .unwrap();
        let reqs = requests(&state).await;
        // First request is the rejected LOCK; the very next must UNLOCK the
        // foreign lock id from the 409's X-WOPI-Lock header, then re-lock.
        assert_eq!(reqs[0].header("x-wopi-override"), Some("LOCK"));
        assert_eq!(reqs[1].header("x-wopi-override"), Some("UNLOCK"));
        assert_eq!(reqs[1].header("x-wopi-lock"), Some("other-editor-lock"));
        assert_eq!(reqs[2].header("x-wopi-override"), Some("LOCK"));
        assert_eq!(reqs[2].header("x-wopi-lock"), Some("wo-docserver-lock"));
        assert!(reqs.iter().any(|r| r.path.ends_with("/contents")));
    }

    #[tokio::test]
    async fn test_put_file_releases_lock_after_upstream_failure() {
        let (url, state) =
            mock_upstream::spawn(vec![Script::bytes("/contents", 500, b"boom")]).await;
        let result = client_for(&url)
            .put_file(
                "file-1",
                "tok",
                b"data".to_vec(),
                Some("PUT".into()),
                None,
                None,
            )
            .await;
        assert!(result.is_err(), "upstream 500 must surface as an error");
        let reqs = requests(&state).await;
        let last = reqs.last().unwrap();
        assert_eq!(
            last.header("x-wopi-override"),
            Some("UNLOCK"),
            "lock must be released so the next autosave starts clean"
        );
        assert_eq!(last.header("x-wopi-lock"), Some("wo-docserver-lock"));
    }

    #[tokio::test]
    async fn test_put_file_aborts_when_lock_cannot_be_acquired() {
        let (url, state) = mock_upstream::spawn(vec![Script {
            path_suffix: "/wopi/files/file-1",
            status: 500,
            headers: vec![],
            body: b"no lock service".to_vec(),
        }])
        .await;
        let result = client_for(&url)
            .put_file(
                "file-1",
                "tok",
                b"data".to_vec(),
                Some("PUT".into()),
                None,
                None,
            )
            .await;
        assert!(result.is_err());
        let reqs = requests(&state).await;
        assert!(
            !reqs.iter().any(|r| r.path.ends_with("/contents")),
            "must never upload without holding the lock"
        );
    }

    // ── GetFile / CheckFileInfo proxying ──

    #[tokio::test]
    async fn test_get_file_returns_content_bytes() {
        let payload = b"PK\x03\x04real-bytes";
        let (url, state) =
            mock_upstream::spawn(vec![Script::bytes("/contents", 200, payload)]).await;
        let data = client_for(&url).get_file("f", "tok-9").await.unwrap();
        assert_eq!(data, payload);
        let req = &requests(&state).await[0];
        assert!(req.query.contains("access_token=tok-9"));
    }

    #[tokio::test]
    async fn test_get_file_rejects_html_error_page_with_200() {
        let (url, _state) = mock_upstream::spawn(vec![Script {
            path_suffix: "/contents",
            status: 200,
            headers: vec![("content-type", "text/html".into())],
            body: b"<html>please log in</html>".to_vec(),
        }])
        .await;
        let err = client_for(&url).get_file("f", "tok").await.unwrap_err();
        assert!(format!("{err:#}").contains("HTML"), "got: {err:#}");
    }

    #[tokio::test]
    async fn test_get_file_maps_upstream_error_status() {
        let (url, _state) =
            mock_upstream::spawn(vec![Script::bytes("/contents", 404, b"nope")]).await;
        let err = client_for(&url).get_file("f", "tok").await.unwrap_err();
        assert!(format!("{err:#}").contains("404"), "got: {err:#}");
    }

    #[tokio::test]
    async fn test_check_file_info_parses_upstream_json() {
        let (url, state) = mock_upstream::spawn(vec![Script::json(
            "/wopi/files/doc",
            200,
            serde_json::json!({"BaseFileName": "parity.docx", "UserId": "alice"}),
        )])
        .await;
        let info = client_for(&url).check_file_info("doc", "tk").await.unwrap();
        assert_eq!(info["BaseFileName"], "parity.docx");
        let req = &requests(&state).await[0];
        assert!(req.path.ends_with("/wopi/files/doc"));
        assert!(req.query.contains("access_token=tk"));
    }

    #[tokio::test]
    async fn test_transient_connect_failures_are_retried_then_reported() {
        // Port 1 is reserved and refuses connections — forces the retry path.
        let client = client_for("http://127.0.0.1:1");
        let err = client.get_file("f", "tok").await.unwrap_err();
        assert!(
            format!("{err:#}").contains("after 3 retries"),
            "expected retry exhaustion, got: {err:#}"
        );
    }
}

#[cfg(test)]
mod lock_tests {
    //! Unit tests for the proxy-managed lock lifecycle in [`WopiClient::put_file`].
    //!
    //! Spins up a mock WOPI host (raw TCP, tokio only) that records every
    //! request so the exact LOCK → PutFile → UNLOCK dance can be asserted.

    use super::WopiClient;
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::Mutex;

    #[derive(Debug, Clone)]
    struct RecordedReq {
        path: String,
        wopi_override: Option<String>,
        wopi_lock: Option<String>,
        body_len: usize,
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Script {
        /// LOCK 200 → PUT 200 → UNLOCK 200
        Happy,
        /// LOCK 409 (stale-lock) → UNLOCK(stale) 200 → LOCK 200 → PUT 200 → UNLOCK 200
        Takeover,
        /// LOCK 200 → PUT 500 → best-effort UNLOCK; put_file must error
        UploadFails,
        /// LOCK 500 → error, no PutFile may be attempted
        LockFails,
    }

    struct MockHost {
        url: String,
        log: Arc<Mutex<Vec<RecordedReq>>>,
    }

    async fn spawn_mock(script: Script) -> MockHost {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let log: Arc<Mutex<Vec<RecordedReq>>> = Arc::new(Mutex::new(Vec::new()));
        let log_task = log.clone();
        tokio::spawn(async move {
            loop {
                let (mut sock, _) = match listener.accept().await {
                    Ok(v) => v,
                    Err(_) => return,
                };
                let log_conn = log_task.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    // read until end of headers
                    let mut chunk = [0u8; 4096];
                    let header_end;
                    loop {
                        let n = match sock.read(&mut chunk).await {
                            Ok(0) => return,
                            Ok(n) => n,
                            Err(_) => return,
                        };
                        buf.extend_from_slice(&chunk[..n]);
                        if let Some(pos) = find_subsequence(&buf, b"\r\n\r\n") {
                            header_end = pos + 4;
                            break;
                        }
                    }
                    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
                    let mut lines = head.split("\r\n");
                    let request_line = lines.next().unwrap_or("");
                    let path = request_line
                        .split_whitespace()
                        .nth(1)
                        .unwrap_or("")
                        .to_string();
                    let mut content_length = 0usize;
                    let mut wopi_override = None;
                    let mut wopi_lock = None;
                    for line in lines {
                        let (name, value) = match line.split_once(':') {
                            Some(v) => v,
                            None => continue,
                        };
                        let name = name.trim().to_ascii_lowercase();
                        let value = value.trim();
                        match name.as_str() {
                            "content-length" => content_length = value.parse().unwrap_or(0),
                            "x-wopi-override" => wopi_override = Some(value.to_string()),
                            "x-wopi-lock" => wopi_lock = Some(value.to_string()),
                            _ => {}
                        }
                    }
                    // read remaining body bytes
                    while buf.len() < header_end + content_length {
                        let n = match sock.read(&mut chunk).await {
                            Ok(0) => break,
                            Ok(n) => n,
                            Err(_) => break,
                        };
                        buf.extend_from_slice(&chunk[..n]);
                    }
                    let body_len = buf.len().saturating_sub(header_end).min(content_length);

                    // decide the response
                    let (status, extra) = if path.contains("/contents") {
                        log_conn.lock().await.push(RecordedReq {
                            path: path.clone(),
                            wopi_override: wopi_override.clone(),
                            wopi_lock: wopi_lock.clone(),
                            body_len,
                        });
                        let status = if script == Script::UploadFails {
                            500
                        } else {
                            200
                        };
                        (status, String::new())
                    } else {
                        let mut log_guard = log_conn.lock().await;
                        let n = log_guard.len() + 1;
                        log_guard.push(RecordedReq {
                            path: path.clone(),
                            wopi_override: wopi_override.clone(),
                            wopi_lock: wopi_lock.clone(),
                            body_len,
                        });
                        drop(log_guard);
                        if script == Script::Takeover && n == 1 {
                            (409, "x-wopi-lock: stale-lock\r\n".to_string())
                        } else if script == Script::LockFails {
                            (500, String::new())
                        } else {
                            (200, String::new())
                        }
                    };

                    let resp = format!(
                        "HTTP/1.1 {status} MOCK\r\ncontent-length: 2\r\n{extra}connection: close\r\n\r\nok"
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });
        MockHost {
            url: format!("http://{addr}"),
            log,
        }
    }

    fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
        haystack.windows(needle.len()).position(|w| w == needle)
    }

    async fn recorded(log: &Arc<Mutex<Vec<RecordedReq>>>) -> Vec<RecordedReq> {
        log.lock().await.clone()
    }

    // F-001: Save / autosave to WOPI - tests the LOCK->PUT->UNLOCK dance for saving
    #[tokio::test]
    async fn put_file_lock_dance_happy_path() {
        let host = spawn_mock(Script::Happy).await;
        let client = WopiClient::new(host.url.clone(), "https://public.example".into(), false);
        client
            .put_file("doc1", "tok", b"payload".to_vec(), None, None, None)
            .await
            .expect("put_file must succeed");

        let reqs = recorded(&host.log).await;
        assert!(reqs.len() >= 3, "expected LOCK+PUT+UNLOCK, got {:?}", reqs);
        assert_eq!(reqs[0].wopi_override.as_deref(), Some("LOCK"));
        assert_eq!(reqs[0].wopi_lock.as_deref(), Some("wo-docserver-lock"));
        assert!(reqs[1]
            .path
            .split('?')
            .next()
            .unwrap()
            .ends_with("/contents"));
        assert_eq!(reqs[1].wopi_lock.as_deref(), Some("wo-docserver-lock"));
        assert_eq!(reqs[1].body_len, 7, "payload must be forwarded");
        let last = reqs.last().unwrap();
        assert_eq!(last.wopi_override.as_deref(), Some("UNLOCK"));
    }

    // F-001: Save / autosave to WOPI - tests stale lock takeover scenarios
    #[tokio::test]
    async fn put_file_takes_over_stale_lock_on_409() {
        let host = spawn_mock(Script::Takeover).await;
        let client = WopiClient::new(host.url.clone(), "https://public.example".into(), false);
        client
            .put_file("doc2", "tok", b"xyz".to_vec(), None, None, None)
            .await
            .expect("put_file must take over the stale lock and succeed");

        let reqs = recorded(&host.log).await;
        // 1: LOCK → 409; 2: UNLOCK with stale id; 3: re-LOCK; 4: PUT; 5: UNLOCK
        assert!(reqs.len() >= 5, "expected takeover dance, got {:?}", reqs);
        assert_eq!(reqs[1].wopi_override.as_deref(), Some("UNLOCK"));
        assert_eq!(
            reqs[1].wopi_lock.as_deref(),
            Some("stale-lock"),
            "must unlock the STALE lock id"
        );
        assert_eq!(reqs[2].wopi_override.as_deref(), Some("LOCK"));
        assert_eq!(reqs[2].wopi_lock.as_deref(), Some("wo-docserver-lock"));
        assert!(reqs[3]
            .path
            .split('?')
            .next()
            .unwrap()
            .ends_with("/contents"));
    }

    // F-001: Save / autosave to WOPI - tests error handling when upload fails
    #[tokio::test]
    async fn put_file_failed_upload_releases_lock() {
        let host = spawn_mock(Script::UploadFails).await;
        let client = WopiClient::new(host.url.clone(), "https://public.example".into(), false);
        let result = client
            .put_file("doc3", "tok", b"abc".to_vec(), None, None, None)
            .await;
        assert!(result.is_err(), "upload failure must surface as error");

        let reqs = recorded(&host.log).await;
        let last = reqs.last().unwrap();
        assert_eq!(
            last.wopi_override.as_deref(),
            Some("UNLOCK"),
            "lock must be released best-effort after failed upload"
        );
    }

    // F-001: Save / autosave to WOPI - tests lock failure scenario
    #[tokio::test]
    async fn put_file_lock_failure_blocks_upload() {
        let host = spawn_mock(Script::LockFails).await;
        let client = WopiClient::new(host.url.clone(), "https://public.example".into(), false);
        let result = client
            .put_file("doc4", "tok", b"abc".to_vec(), None, None, None)
            .await;
        assert!(result.is_err(), "lock failure must surface as error");

        let reqs = recorded(&host.log).await;
        assert!(
            reqs.iter()
                .all(|r| !r.path.split('?').next().unwrap().ends_with("/contents")),
            "no PutFile attempt may be made when the lock cannot be acquired"
        );
    }
}

// ── Browser-facing WOPI proxy routes ────────────────────────────────────

// ── Query parameter types ───────────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub(crate) struct TokenQuery {
    access_token: String,
}

/// GET /wopi/files/:file_id  →  proxy CheckFileInfo to OCIS
///
/// Besides the host's answer, the proxy injects the docserver's own
/// capabilities (see [`inject_lock_capabilities`]) and the concurrent-
/// session visibility contract (see [`inject_concurrency_read_only`]):
/// when another session currently holds the file's WOPI lock, this
/// caller sees the MS-WOPI read-only contract instead of a writable one.
pub(crate) async fn wopi_check_file_info(
    State(state): State<AppState>,
    Path(file_id): Path<String>,
    Query(params): Query<TokenQuery>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, AppError> {
    if !state.config.is_passthrough_mode() {
        let _claims = WopiClient::validate_token(&params.access_token, &state.config.jwt_secret)
            .map_err(|e| AppError::Unauthorized(e.to_string()))?;
    }

    let mut info = state
        .wopi_client
        .check_file_info(&file_id, &params.access_token)
        .await?;
    inject_lock_capabilities(&mut info);
    let presented_lock = header_value(&headers, "x-wopi-lock");
    inject_concurrency_read_only(&state, &file_id, &presented_lock, &mut info);
    Ok(Json(info))
}

/// Advertise this docserver's capabilities in the CheckFileInfo payload we
/// hand back to the WOPI client (MS-WOPI CheckFileInfo contract).
///
/// The upstream host's answer describes the HOST's capabilities; the verbs
/// below are implemented by THIS docserver, so we always claim them
/// regardless of what the host reported:
///   * `SupportsLocks` gates the editor's save flow, `SupportsGetLock` the
///     lock probe, and `SupportsExtendedLocks` (+ the `SupportsExtendedLock`
///     alias seen in the wild) the RefreshLock extension.
///   * `SupportsRename` / `SupportsSaveAs` and a false
///     `UserCanNotWriteRelative` advertise the PutRelativeFile endpoint
///     (`POST /wopi/files/{id}/put_relative_file`): editors may offer
///     rename / save-as against this host.
fn inject_lock_capabilities(info: &mut serde_json::Value) {
    if let Some(obj) = info.as_object_mut() {
        for key in [
            "SupportsLocks",
            "SupportsGetLock",
            "SupportsExtendedLocks",
            "SupportsExtendedLock",
            "SupportsRename",
            "SupportsSaveAs",
        ] {
            obj.insert(key.to_string(), serde_json::Value::Bool(true));
        }
        // We DO implement PutRelativeFile now — clear the host's "no
        // write-relative" flag if it set one.
        obj.insert(
            "UserCanNotWriteRelative".to_string(),
            serde_json::Value::Bool(false),
        );
    }
}

/// Concurrent sessions on one file — read-only vs 409 (WH-CONCURRENCY).
///
/// THE CHOICE (WOPI-spec behaviour, not "either/or"): MS-WOPI handles the
/// two-editors-one-file case with BOTH a view-level signal and a bytes-level
/// enforcement, and we implement the pair because the spec's lock contract
/// only works when they agree:
///
///   1. *Read-only view* (CheckFileInfo, this function): the proxy always
///      advertises `SupportsReadOnly: true`. When the file is currently
///      held by a LIVE lock in [`WopiLockStore`] and the caller is NOT that
///      holder, the CheckFileInfo payload flips to the MS-WOPI read-only
///      contract — `ReadOnly: true`, `UserCanWrite: false`,
///      `UserCanNotWriteRelative: true` — so the second session's editor
///      renders a read-only view from the start instead of a doomed
///      writable one.
///   2. *409 Conflict* (PutFile, see [`wopi_put_file`]): enforcement stays
///      at the bytes level regardless of what the client believed — an
///      upload without the holder's `X-WOPI-Lock` is answered `409` with
///      the current holder id in `X-WOPI-Lock` and a human reason in
///      `X-WOPI-LockFailureReason` (MS-WOPI PutFile/Lock conflict
///      semantics). The read-only signal is advisory; the 409 is the law.
///
/// On `UNLOCK` by the holder the file is writable again: the next
/// CheckFileInfo carries no read-only flags and the second session can
/// LOCK and save (unit-tested as both sessions' full lifecycle in
/// `wopi_tests.rs`).
///
/// Holder identification: CheckFileInfo carries no lock header per spec,
/// so by default ANY caller sees read-only while the file is locked —
/// including a holder that re-checks mid-session (harmless: the editor's
/// writes are gated by the lock, not by CheckFileInfo, and the holder's
/// `LOCK`/`REFRESH_LOCK` with its id keeps succeeding). For callers that
/// want an exact answer, the proxy honours an OPTIONAL `X-WOPI-Lock`
/// request header: a caller presenting the holder's id is recognized and
/// stays `UserCanWrite: true`.
fn inject_concurrency_read_only(
    state: &AppState,
    file_id: &str,
    presented_lock: &str,
    info: &mut serde_json::Value,
) {
    if let Some(obj) = info.as_object_mut() {
        obj.insert(
            "SupportsReadOnly".to_string(),
            serde_json::Value::Bool(true),
        );
    }
    // No live lock → everybody sees the file as the host described it.
    let Some(holder) = state.wopi_locks.current(file_id) else {
        return;
    };
    // The lock holder re-checking its own file stays writable.
    if !presented_lock.is_empty() && presented_lock == holder {
        return;
    }
    if let Some(obj) = info.as_object_mut() {
        obj.insert("ReadOnly".to_string(), serde_json::Value::Bool(true));
        obj.insert("UserCanWrite".to_string(), serde_json::Value::Bool(false));
        obj.insert(
            "UserCanNotWriteRelative".to_string(),
            serde_json::Value::Bool(true),
        );
    }
}

/// GET /wopi/files/:file_id/contents  →  proxy GetFile to OCIS
pub(crate) async fn wopi_get_file(
    State(state): State<AppState>,
    Path(file_id): Path<String>,
    Query(params): Query<TokenQuery>,
) -> Result<axum::body::Bytes, AppError> {
    if !state.config.is_passthrough_mode() {
        let _claims = WopiClient::validate_token(&params.access_token, &state.config.jwt_secret)
            .map_err(|e| AppError::Unauthorized(e.to_string()))?;
    }

    let data = state
        .wopi_client
        .get_file(&file_id, &params.access_token)
        .await?;
    Ok(axum::body::Bytes::from(data))
}

/// POST /wopi/files/:file_id/contents  →  proxy PutFile to OCIS
///
/// Spec-shaped per MS-WOPI PutFile:
///   * When THIS docserver holds a lock for the file (we are the lock
///     authority — see `WopiLockStore`), the upload MUST present the
///     matching `X-WOPI-Lock`; anything else is rejected with
///     `409 Conflict` + `X-WOPI-Lock` (current holder) +
///     `X-WOPI-LockFailureReason`. Unlocked files accept the save without
///     a lock header, matching the pre-lock-proxy behaviour.
///   * On success the response is `200 OK` carrying the new file size in
///     `X-WOPI-FileSize` and a strong `ETag` over the saved bytes, plus a
///     small JSON body (`Size` / `ETag`) so browser callers can read the
///     result without sniffing headers.
///
/// Forwards WOPI headers (X-WOPI-Override, If-Match) from the browser
/// request to the upstream OCIS collaboration service. OpenCloud's
/// collaboration server requires X-WOPI-Override: PUT to identify this as
/// a WOPI PutFile operation rather than a plain POST.
pub(crate) async fn wopi_put_file(
    State(state): State<AppState>,
    Path(file_id): Path<String>,
    Query(params): Query<TokenQuery>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<axum::response::Response, AppError> {
    if !state.config.is_passthrough_mode() {
        let _claims = WopiClient::validate_token(&params.access_token, &state.config.jwt_secret)
            .map_err(|e| AppError::Unauthorized(e.to_string()))?;
    }

    // Extract WOPI-relevant headers from the incoming browser request
    let wopi_override = headers
        .get("x-wopi-override")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let wopi_lock = header_value(&headers, "x-wopi-lock");
    let if_match = headers
        .get("if-match")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());

    // ── Lock validation against the local authority (MS-WOPI PutFile) ──
    if let Some(holder) = state.wopi_locks.current(&file_id) {
        if wopi_lock != holder {
            return Ok(axum::http::Response::builder()
                .status(axum::http::StatusCode::CONFLICT)
                .header("X-WOPI-Lock", holder)
                .header(
                    "X-WOPI-LockFailureReason",
                    "lock mismatch: the presented X-WOPI-Lock does not hold the file",
                )
                .body(axum::body::Body::empty())
                .unwrap());
        }
    }

    let size = body.len();
    state
        .wopi_client
        .put_file(
            &file_id,
            &params.access_token,
            body.to_vec(),
            wopi_override,
            Some(wopi_lock),
            if_match,
        )
        .await?;

    // ── 200 + the new size/etag contract ──
    let etag = content_etag(&body);
    Ok(axum::http::Response::builder()
        .status(axum::http::StatusCode::OK)
        .header("X-WOPI-FileSize", size.to_string())
        .header(axum::http::header::ETAG, etag.clone())
        .header(axum::http::header::CONTENT_TYPE, "application/json")
        .body(axum::body::Body::from(
            serde_json::json!({ "Size": size, "ETag": etag }).to_string(),
        ))
        .unwrap())
}

/// Strong etag over saved file bytes (sha256, hex, quoted).
fn content_etag(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(data);
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!("\"{hex}\"")
}

/// POST /wopi/files/:file_id/put_relative_file  →  WOPI PutRelativeFile
/// (save-as / rename target, MS-WOPI §PutRelativeFile).
///
/// Stores the uploaded bytes under `X-WOPI-FileName` in this docserver's
/// local document store (colliding ids get a numeric suffix — the response
/// reports the FINAL name) and returns the MS-WOPI PutRelativeFile payload:
/// `Name`, `Url` / `HostEditUrl` / `HostViewUrl` plus a freshly minted
/// `AccessToken`/`AccessTokenTtl` so the editor can immediately open the
/// new file through the WOPI routes above.
///
/// Unsafe names are rejected with 400 (MS-WOPI §2.3 name rules): empty,
/// path separators (`/` or `\`), traversal components (`.` / `..`),
/// control characters, and Windows-reserved characters — a file can never
/// escape the store's docs directory through this endpoint.
pub(crate) async fn wopi_put_relative_file(
    State(state): State<AppState>,
    Path(file_id): Path<String>,
    Query(params): Query<TokenQuery>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Result<(axum::http::StatusCode, axum::response::Response), AppError> {
    if !state.config.is_passthrough_mode() {
        let _claims = WopiClient::validate_token(&params.access_token, &state.config.jwt_secret)
            .map_err(|e| AppError::Unauthorized(e.to_string()))?;
    }
    let _ = file_id; // the new file is anchored beside the source in the store

    let requested = headers
        .get("x-wopi-file-name")
        .and_then(|v| v.to_str().ok());
    let name =
        sanitize_relative_file_name(requested.unwrap_or_default()).map_err(AppError::BadRequest)?;

    // Derive a filesystem-safe, unique doc id from the vetted name.
    let doc_id = unique_doc_id(&state.store, &name).await?;
    state.store.init(&doc_id, &name).await?;
    state.store.put_content(&doc_id, &body).await?;
    let size = body.len();

    // Mint a real access token for the new file (1 hour TTL) so the
    // returned URLs are directly usable through the WOPI proxy routes.
    let exp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as usize + 3600)
        .unwrap_or(0);
    let token = WopiClient::encode_token(
        &Claims {
            sub: doc_id.clone(),
            exp,
            iat: None,
            user_id: None,
            // Provider side of the issuer agreement (X24-F2): tokens this
            // server hands out always name their issuer, so the verifier
            // (validate_token) accepts exactly what the provider mints.
            iss: Some(WOPI_TOKEN_ISSUER.into()),
        },
        &state.config.jwt_secret,
    )?;
    let base = state.config.public_url.trim_end_matches('/');
    let url = format!("{base}/wopi/files/{doc_id}");
    let payload = serde_json::json!({
        "Name": name,
        "BaseFileName": name,
        "Size": size,
        "Url": url,
        "HostEditUrl": url,
        "HostViewUrl": url,
        "AccessToken": token,
        "AccessTokenTtl": exp as u128 * 1000, // unix ms per MS-WOPI
    });
    Ok((
        axum::http::StatusCode::OK,
        axum::response::IntoResponse::into_response((
            [("X-WOPI-FileSize", size.to_string())],
            axum::Json(payload),
        )),
    ))
}

/// Vet a client-supplied `X-WOPI-FileName` for PutRelativeFile.
///
/// Returns the trimmed file name, or a rejection reason. Anything that
/// could escape the store (separators, traversal components, control or
/// Windows-reserved characters) or that is empty is refused.
fn sanitize_relative_file_name(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err("X-WOPI-FileName is required for PutRelativeFile".into());
    }
    if name.contains('/') || name.contains('\\') {
        return Err(format!(
            "X-WOPI-FileName must not contain path separators: {raw:?}"
        ));
    }
    if name == "." || name == ".." {
        return Err(format!(
            "X-WOPI-FileName must not be a traversal path: {raw:?}"
        ));
    }
    if name.chars().any(|c| c.is_control()) {
        return Err(format!(
            "X-WOPI-FileName must not contain control characters: {raw:?}"
        ));
    }
    const WINDOWS_RESERVED: [char; 7] = ['<', '>', ':', '"', '|', '?', '*'];
    if name.chars().any(|c| WINDOWS_RESERVED.contains(&c)) {
        return Err(format!(
            "X-WOPI-FileName contains a reserved character: {raw:?}"
        ));
    }
    Ok(name.to_string())
}

/// Derive a filesystem-safe doc id for `name`, appending `-2`, `-3`, …
/// before the extension until the id is free in the store.
async fn unique_doc_id(store: &crate::store::DocStore, name: &str) -> Result<String, AppError> {
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '_' // spaces and everything else exotic become path-safe
            }
        })
        .collect();
    let (stem, ext) = match safe.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem.to_string(), format!(".{ext}")),
        _ => (safe.clone(), String::new()),
    };
    let mut candidate = safe.clone();
    let mut n = 1;
    while store.get(&candidate).await?.is_some() || store.has_content(&candidate).await {
        n += 1;
        candidate = format!("{stem}-{n}{ext}");
    }
    Ok(candidate)
}

// ── WOPI lock store + Lock / Unlock / RefreshLock / GetLock endpoints ───

/// How long a WOPI lock lives before it expires (MS-WOPI leaves the TTL to
/// the host; editors renew via RefreshLock long before this passes).
const WOPI_LOCK_TTL: Duration = Duration::from_secs(15 * 60);

/// A held WOPI lock: the lock id plus its expiry.
#[derive(Debug, Clone)]
struct WopiLock {
    lock_id: String,
    expires_at: Instant,
}

/// A held check-out (MS-WOPI CheckOutFile): the lock id that holds the write
/// reservation and when it was taken. A checkout lives exactly as long as
/// its lock — an expired/dropped lock silently releases the checkout (the
/// file becomes writable for a new editor again, and a later check-in
/// answers honestly that nothing is checked out).
#[derive(Debug, Clone)]
struct WopiCheckout {
    by: String,
    since: Instant,
}

/// Outcome of a lock operation against [`WopiLockStore`].
#[derive(Debug, PartialEq)]
pub(crate) enum LockOutcome {
    /// Succeeded (acquired / reaffirmed / released / refreshed).
    Ok,
    /// 409 Conflict. `current` is the live lock id the file is held by
    /// (`None` when the file is not locked) — it goes into the X-WOPI-Lock
    /// response header so the editor can take the lock over; `reason` goes
    /// into X-WOPI-LockFailureReason.
    Conflict {
        current: Option<String>,
        reason: &'static str,
    },
}

/// In-memory WOPI lock registry, keyed by file id, with expiry.
///
/// This docserver acts as the lock authority for the files it serves: the
/// editor's Lock/Unlock/RefreshLock calls land here instead of round-tripping
/// to the OCIS collaboration service (which only knows the proxy's own
/// PutFile lock dance). Expired locks are dropped lazily on every access, so
/// a stale holder cannot block a new editor forever.
///
/// P5: the same registry carries the check-in / check-out state
/// ([`WopiCheckout`]) — a checkout is a lock that survives the editing
/// session's own lock churn and names who holds the write reservation, and
/// the `/api/wopi/*` service surface (plus the MS-WOPI
/// CheckOutFile/CheckInFile operations) reads and writes it here.
#[derive(Clone)]
pub struct WopiLockStore {
    locks: Arc<Mutex<HashMap<String, WopiLock>>>,
    ttl: Duration,
    checkouts: Arc<Mutex<HashMap<String, WopiCheckout>>>,
}

impl Default for WopiLockStore {
    fn default() -> Self {
        Self::new()
    }
}

impl WopiLockStore {
    /// A fresh lock registry with the default 15-minute TTL.
    pub fn new() -> Self {
        Self::with_ttl(WOPI_LOCK_TTL)
    }

    /// A registry with a custom TTL (unit tests use a tiny one to exercise
    /// expiry without sleeping minutes).
    pub(crate) fn with_ttl(ttl: Duration) -> Self {
        Self {
            locks: Arc::new(Mutex::new(HashMap::new())),
            ttl,
            checkouts: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// The registry's TTL, seconds — the service surface reports it so a
    /// client knows how often to refresh.
    pub fn ttl_secs(&self) -> u64 {
        self.ttl.as_secs()
    }

    /// Every live lock: (file id, lock id, seconds until expiry).
    pub(crate) fn list(&self) -> Vec<(String, String, u64)> {
        let mut guard = self.locks.lock().unwrap();
        guard.retain(|_, lock| lock.expires_at > Instant::now());
        let now = Instant::now();
        let mut rows: Vec<_> = guard
            .iter()
            .map(|(id, lock)| {
                (
                    id.clone(),
                    lock.lock_id.clone(),
                    lock.expires_at.saturating_duration_since(now).as_secs(),
                )
            })
            .collect();
        rows.sort();
        rows
    }

    /// Drop expired locks, then return the live lock for `file_id` if any.
    fn live(&self, file_id: &str) -> Option<WopiLock> {
        let mut guard = self.locks.lock().unwrap();
        guard.retain(|_, lock| lock.expires_at > Instant::now());
        guard.get(file_id).cloned()
    }

    /// POST X-WOPI-Override: LOCK — acquire the lock, or reaffirm it when
    /// the same id already holds it. A different live id → conflict.
    pub(crate) fn acquire(&self, file_id: &str, lock_id: &str) -> LockOutcome {
        let existing = self.live(file_id);
        let mut guard = self.locks.lock().unwrap();
        match existing {
            Some(lock) if lock.lock_id == lock_id => {
                guard.insert(file_id.to_string(), self.fresh_lock(lock_id));
                LockOutcome::Ok
            }
            Some(lock) => LockOutcome::Conflict {
                current: Some(lock.lock_id),
                reason: "file is locked by another holder",
            },
            None => {
                guard.insert(file_id.to_string(), self.fresh_lock(lock_id));
                LockOutcome::Ok
            }
        }
    }

    /// POST X-WOPI-Override: UNLOCK — release the lock, but only when the
    /// presented id is the holder. Unlocking an unlocked file is a conflict.
    /// Releasing the lock also releases THAT HOLDER's checkout (an unlocked
    /// file has no editing session left to reserve; an orphan checkout could
    /// never be checked in).
    pub(crate) fn release(&self, file_id: &str, lock_id: &str) -> LockOutcome {
        match self.live(file_id) {
            Some(lock) if lock.lock_id == lock_id => {
                self.locks.lock().unwrap().remove(file_id);
                self.checkouts.lock().unwrap().remove(file_id);
                LockOutcome::Ok
            }
            Some(lock) => LockOutcome::Conflict {
                current: Some(lock.lock_id),
                reason: "lock mismatch: presented id does not hold the lock",
            },
            None => LockOutcome::Conflict {
                current: None,
                reason: "file is not locked",
            },
        }
    }

    /// POST X-WOPI-Override: REFRESH_LOCK — extend the expiry of the lock,
    /// but only for the current holder (extended-lock semantics: unlike
    /// LOCK, a stale/expired or foreign id never takes the lock over).
    pub(crate) fn refresh(&self, file_id: &str, lock_id: &str) -> LockOutcome {
        match self.live(file_id) {
            Some(lock) if lock.lock_id == lock_id => {
                self.locks
                    .lock()
                    .unwrap()
                    .insert(file_id.to_string(), self.fresh_lock(lock_id));
                LockOutcome::Ok
            }
            Some(lock) => LockOutcome::Conflict {
                current: Some(lock.lock_id),
                reason: "lock mismatch: presented id does not hold the lock",
            },
            None => LockOutcome::Conflict {
                current: None,
                reason: "file is not locked",
            },
        }
    }

    /// The live lock id for `file_id`, if any (`GET_LOCK` reports it).
    pub(crate) fn current(&self, file_id: &str) -> Option<String> {
        self.live(file_id).map(|lock| lock.lock_id)
    }

    // ── Check-in / check-out (MS-WOPI CheckOutFile / CheckInFile) ─────────

    /// Check the file out: only the holder of the live lock may hold the
    /// write reservation, so the presented id must match the live lock (a
    /// file with NO live lock takes the presented id as its lock first — the
    /// editor's Lock → CheckOut sequence collapses into one atomic call on
    /// the same authority). A checkout by a different holder answers the
    /// conflict with that holder's id.
    pub(crate) fn checkout(&self, file_id: &str, lock_id: &str) -> LockOutcome {
        match self.acquire(file_id, lock_id) {
            LockOutcome::Ok => {}
            conflict => return conflict,
        }
        let mut guard = self.checkouts.lock().unwrap();
        if let Some(existing) = guard.get(file_id) {
            if existing.by != lock_id {
                return LockOutcome::Conflict {
                    current: Some(existing.by.clone()),
                    reason: "file is already checked out",
                };
            }
            return LockOutcome::Ok; // same holder: reaffirm
        }
        guard.insert(
            file_id.to_string(),
            WopiCheckout {
                by: lock_id.to_string(),
                since: Instant::now(),
            },
        );
        LockOutcome::Ok
    }

    /// Check the file back in: only the checkout's holder may release it.
    /// Nothing checked out (or the checkout's lock expired underneath) is an
    /// honest conflict, never a fake success.
    pub(crate) fn checkin(&self, file_id: &str, lock_id: &str) -> LockOutcome {
        self.drop_stale_checkout(file_id);
        let mut guard = self.checkouts.lock().unwrap();
        match guard.get(file_id) {
            Some(existing) if existing.by == lock_id => {
                guard.remove(file_id);
                LockOutcome::Ok
            }
            Some(existing) => LockOutcome::Conflict {
                current: Some(existing.by.clone()),
                reason: "file is checked out by another holder",
            },
            None => LockOutcome::Conflict {
                current: self.current(file_id),
                reason: "file is not checked out",
            },
        }
    }

    /// The live checkout of `file_id`: (holder lock id, seconds held).
    pub(crate) fn checkout_of(&self, file_id: &str) -> Option<(String, u64)> {
        self.drop_stale_checkout(file_id);
        let guard = self.checkouts.lock().unwrap();
        guard.get(file_id).map(|co| {
            (
                co.by.clone(),
                Instant::now().saturating_duration_since(co.since).as_secs(),
            )
        })
    }

    /// Every live checkout: (file id, holder, seconds held).
    pub(crate) fn list_checkouts(&self) -> Vec<(String, String, u64)> {
        let files: Vec<String> = {
            let guard = self.checkouts.lock().unwrap();
            guard.keys().cloned().collect()
        };
        let mut rows: Vec<_> = files
            .into_iter()
            .filter_map(|f| self.checkout_of(&f).map(|(by, secs)| (f, by, secs)))
            .collect();
        rows.sort();
        rows
    }

    /// A checkout whose lock is gone (expired or released) is stale: drop it
    /// so the file is writable again and check-in answers honestly.
    fn drop_stale_checkout(&self, file_id: &str) {
        let mut checkouts = self.checkouts.lock().unwrap();
        let Some(co) = checkouts.get(file_id) else {
            return;
        };
        let live = self.current(file_id);
        if live.as_deref() != Some(co.by.as_str()) {
            checkouts.remove(file_id);
        }
    }

    fn fresh_lock(&self, lock_id: &str) -> WopiLock {
        WopiLock {
            lock_id: lock_id.to_string(),
            expires_at: Instant::now() + self.ttl,
        }
    }
}

/// POST /wopi/files/:file_id  →  WOPI lock operations (MS-WOPI §2.3)
///
/// Dispatches on `X-WOPI-Override`:
///   LOCK         → acquire/reaffirm (200 + echo X-WOPI-Lock)
///   UNLOCK       → release (validates the presented lock id; releases that
///                  holder's checkout too)
///   REFRESH_LOCK → extend expiry (validates the presented lock id)
///   GET_LOCK     → report the current lock id in X-WOPI-Lock (always 200)
///   CHECKOUT     → MS-WOPI CheckOutFile: take the write reservation
///   CHECKIN      → MS-WOPI CheckInFile: release the write reservation
///
/// A mismatched or missing lock on LOCK/UNLOCK/REFRESH_LOCK/CHECKOUT/CHECKIN
/// answers `409 Conflict` with the CURRENT lock id in `X-WOPI-Lock` and a
/// human-readable `X-WOPI-LockFailureReason`.
pub(crate) async fn wopi_file_lock(
    State(state): State<AppState>,
    Path(file_id): Path<String>,
    Query(params): Query<TokenQuery>,
    headers: HeaderMap,
) -> Result<axum::response::Response, AppError> {
    if !state.config.is_passthrough_mode() {
        let _claims = WopiClient::validate_token(&params.access_token, &state.config.jwt_secret)
            .map_err(|e| AppError::Unauthorized(e.to_string()))?;
    }

    let override_op = headers
        .get("x-wopi-override")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_default();
    let presented = header_value(&headers, "x-wopi-lock");

    match override_op.as_str() {
        "LOCK" => {
            if presented.is_empty() {
                return Err(AppError::BadRequest(
                    "X-WOPI-Lock header is required for LOCK".into(),
                ));
            }
            Ok(lock_response(
                state.wopi_locks.acquire(&file_id, &presented),
                &presented,
            ))
        }
        "UNLOCK" => Ok(lock_response(
            state.wopi_locks.release(&file_id, &presented),
            &presented,
        )),
        "REFRESH_LOCK" => Ok(lock_response(
            state.wopi_locks.refresh(&file_id, &presented),
            &presented,
        )),
        "CHECKOUT" | "CHECKIN" => {
            if presented.is_empty() {
                return Err(AppError::BadRequest(format!(
                    "X-WOPI-Lock header is required for {override_op}"
                )));
            }
            let outcome = if override_op == "CHECKOUT" {
                state.wopi_locks.checkout(&file_id, &presented)
            } else {
                state.wopi_locks.checkin(&file_id, &presented)
            };
            Ok(lock_response(outcome, &presented))
        }
        "GET_LOCK" => {
            let current = state.wopi_locks.current(&file_id).unwrap_or_default();
            Ok(lock_response(
                LockOutcome::Ok,
                // Report what ACTUALLY holds the file, never what the caller asked.
                &current,
            ))
        }
        other => Err(AppError::BadRequest(format!(
            "unsupported X-WOPI-Override for the lock endpoint: {other:?}"
        ))),
    }
}

/// Build the WOPI lock response: 200 on success, 409 on conflict, always
/// carrying `X-WOPI-Lock` (the live holder on conflict, the echoed id on
/// success) and `X-WOPI-LockFailureReason` on conflict.
fn lock_response(outcome: LockOutcome, presented: &str) -> axum::response::Response {
    match outcome {
        LockOutcome::Ok => {
            let mut builder = axum::http::Response::builder().status(axum::http::StatusCode::OK);
            // Echo the lock id on Lock/Unlock/RefreshLock; GET_LOCK on an
            // unlocked file legitimately has nothing to echo (empty header).
            if !presented.is_empty() {
                builder = builder.header("X-WOPI-Lock", presented);
            }
            builder.body(axum::body::Body::empty()).unwrap()
        }
        LockOutcome::Conflict { current, reason } => axum::http::Response::builder()
            .status(axum::http::StatusCode::CONFLICT)
            // The live holder's id (empty when the file is not locked) so
            // the editor can take the lock over per MS-WOPI §2.3.
            .header("X-WOPI-Lock", current.as_deref().unwrap_or(""))
            .header("X-WOPI-LockFailureReason", reason)
            .body(axum::body::Body::empty())
            .unwrap(),
    }
}

/// Read a header value (ASCII), defaulting to "".
fn header_value(headers: &HeaderMap, name: &str) -> String {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string()
}

// ── Service-side WOPI lock / check-in–check-out surface (P5) ─────────────
//
// The MS-WOPI endpoints above speak headers (X-WOPI-Override / X-WOPI-Lock);
// the service's OWN api speaks Json. The `/api/wopi/*` routes share the SAME
// [`WopiLockStore`] authority — a lock taken over `/wopi/files/{id}` shows up
// in `/api/wopi/lock` and vice versa — so hosts, agents and the editor's
// cloud tab get one honest view of who holds which file, and can lock /
// check-out / check-in without re-implementing the header dance.

/// The Json body of the `/api/wopi/*` POST operations.
#[derive(Debug, Deserialize)]
pub struct WopiLockReq {
    pub file_id: String,
    pub lock_id: String,
}

/// Validate the request ids: both are required, and a file id must be
/// file-shaped (the same guard the document API applies).
fn valid_wopi_ids(req: &WopiLockReq) -> Result<(), AppError> {
    if req.file_id.is_empty() {
        return Err(AppError::BadRequest("file_id is required".into()));
    }
    if req.lock_id.is_empty() {
        return Err(AppError::BadRequest("lock_id is required".into()));
    }
    if req.file_id.len() > 255 || req.file_id.contains('/') {
        return Err(AppError::BadRequest("invalid file_id".into()));
    }
    Ok(())
}

/// GET /api/wopi/lock — the whole surface status: every live lock and every
/// held checkout this docserver is the authority for, plus the lock TTL.
pub async fn api_wopi_lock_index(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    let locks: Vec<Value> = state
        .wopi_locks
        .list()
        .into_iter()
        .map(|(file_id, lock_id, expires_in)| {
            json!({ "file_id": file_id, "lock_id": lock_id, "expires_in_sec": expires_in })
        })
        .collect();
    let checkouts: Vec<Value> = state
        .wopi_locks
        .list_checkouts()
        .into_iter()
        .map(|(file_id, by, held)| {
            json!({ "file_id": file_id, "lock_id": by, "held_sec": held })
        })
        .collect();
    Ok(Json(json!({
        "locks": locks,
        "checkouts": checkouts,
        "ttl_sec": state.wopi_locks.ttl_secs(),
    })))
}

/// Build the Json reply for one lock-store outcome: 200 `{ok:true, …}` or
/// 409 `{ok:false, holder, reason}` — the header dance's honest Json twin.
fn api_lock_reply(op: &str, file_id: &str, outcome: LockOutcome, lock_id: &str) -> axum::response::Response {
    match outcome {
        LockOutcome::Ok => (
            axum::http::StatusCode::OK,
            Json(json!({ "ok": true, "op": op, "file_id": file_id, "lock_id": lock_id })),
        )
            .into_response(),
        LockOutcome::Conflict { current, reason } => (
            axum::http::StatusCode::CONFLICT,
            Json(json!({
                "ok": false,
                "op": op,
                "file_id": file_id,
                "holder": current,
                "reason": reason,
            })),
        )
            .into_response(),
    }
}

/// POST /api/wopi/lock — acquire (or reaffirm) a lock. Json in, Json out;
/// the MS-WOPI LOCK operation's service twin.
pub async fn api_wopi_lock_acquire(
    State(state): State<AppState>,
    Json(req): Json<WopiLockReq>,
) -> Result<axum::response::Response, AppError> {
    valid_wopi_ids(&req)?;
    Ok(api_lock_reply(
        "LOCK",
        &req.file_id,
        state.wopi_locks.acquire(&req.file_id, &req.lock_id),
        &req.lock_id,
    ))
}

/// DELETE /api/wopi/lock?file_id=…&lock_id=… — release a lock (the holder's
/// checkout releases with it).
pub async fn api_wopi_lock_release(
    State(state): State<AppState>,
    Query(params): Query<std::collections::HashMap<String, String>>,
) -> Result<axum::response::Response, AppError> {
    let file_id = params.get("file_id").cloned().unwrap_or_default();
    let lock_id = params.get("lock_id").cloned().unwrap_or_default();
    if file_id.is_empty() || lock_id.is_empty() {
        return Err(AppError::BadRequest("file_id and lock_id are required".into()));
    }
    Ok(api_lock_reply(
        "UNLOCK",
        &file_id,
        state.wopi_locks.release(&file_id, &lock_id),
        &lock_id,
    ))
}

/// POST /api/wopi/lock/refresh — extend the holder's expiry (the editor's
/// renewal beat; a stale or foreign id never takes the lock over).
pub async fn api_wopi_lock_refresh(
    State(state): State<AppState>,
    Json(req): Json<WopiLockReq>,
) -> Result<axum::response::Response, AppError> {
    valid_wopi_ids(&req)?;
    Ok(api_lock_reply(
        "REFRESH_LOCK",
        &req.file_id,
        state.wopi_locks.refresh(&req.file_id, &req.lock_id),
        &req.lock_id,
    ))
}

/// POST /api/wopi/checkout — MS-WOPI CheckOutFile: take the write
/// reservation (takes the lock first when the file is unlocked).
pub async fn api_wopi_checkout(
    State(state): State<AppState>,
    Json(req): Json<WopiLockReq>,
) -> Result<axum::response::Response, AppError> {
    valid_wopi_ids(&req)?;
    Ok(api_lock_reply(
        "CHECKOUT",
        &req.file_id,
        state.wopi_locks.checkout(&req.file_id, &req.lock_id),
        &req.lock_id,
    ))
}

/// POST /api/wopi/checkin — MS-WOPI CheckInFile: the holder releases the
/// write reservation (the lock itself stays until UNLOCK).
pub async fn api_wopi_checkin(
    State(state): State<AppState>,
    Json(req): Json<WopiLockReq>,
) -> Result<axum::response::Response, AppError> {
    valid_wopi_ids(&req)?;
    Ok(api_lock_reply(
        "CHECKIN",
        &req.file_id,
        state.wopi_locks.checkin(&req.file_id, &req.lock_id),
        &req.lock_id,
    ))
}

#[cfg(test)]
mod lock_surface_tests {
    use super::*;

    /// Check-out/check-in lifecycle: only the lock holder can check out, a
    /// second holder conflicts with the first's id, check-in releases, and
    /// an unlock sweeps the checkout with it.
    #[test]
    fn checkout_lifecycle_is_holder_only() {
        let store = WopiLockStore::new();
        assert_eq!(store.acquire("f1", "a"), LockOutcome::Ok);
        // b does not hold the lock: no checkout, honest conflict naming a.
        assert_eq!(
            store.checkout("f1", "b"),
            LockOutcome::Conflict {
                current: Some("a".into()),
                reason: "file is locked by another holder",
            }
        );
        assert_eq!(store.checkout("f1", "a"), LockOutcome::Ok);
        assert_eq!(store.checkout_of("f1"), Some(("a".into(), 0)));
        // b cannot check a's checkout in; a can.
        assert!(matches!(store.checkin("f1", "b"), LockOutcome::Conflict { .. }));
        assert_eq!(store.checkin("f1", "a"), LockOutcome::Ok);
        assert_eq!(store.checkout_of("f1"), None, "checked in");
        // A checkout survives an UNRELATED unlock attempt, then dies with its
        // holder's unlock.
        assert_eq!(store.checkout("f2", "x"), LockOutcome::Ok);
        assert!(matches!(
            store.release("f2", "wrong"),
            LockOutcome::Conflict { .. }
        ));
        assert!(store.checkout_of("f2").is_some());
        assert_eq!(store.release("f2", "x"), LockOutcome::Ok);
        assert!(store.checkout_of("f2").is_none(), "unlock sweeps the checkout");
    }

    /// A checkout whose lock expired underneath is stale: dropped lazily, the
    /// file writable again, check-in honest about nothing being checked out.
    #[test]
    fn stale_checkout_dies_with_its_lock() {
        let store = WopiLockStore::with_ttl(Duration::from_millis(30));
        assert_eq!(store.checkout("s1", "a"), LockOutcome::Ok);
        std::thread::sleep(Duration::from_millis(60));
        assert!(store.checkout_of("s1").is_none(), "lock expired → checkout gone");
        assert_eq!(
            store.checkin("s1", "a"),
            LockOutcome::Conflict {
                current: None,
                reason: "file is not checked out",
            }
        );
    }

    /// The surface listing reports both registries (locks with their
    /// remaining TTL, checkouts with their holder).
    #[test]
    fn the_surface_lists_locks_and_checkouts() {
        let store = WopiLockStore::new();
        assert_eq!(store.acquire("doc1", "l1"), LockOutcome::Ok);
        assert_eq!(store.checkout("doc2", "l2"), LockOutcome::Ok);
        let locks = store.list();
        assert_eq!(locks.len(), 2, "the checkout's auto-lock is a real lock");
        assert!(
            locks.iter().any(|(f, l, _)| f == "doc1" && l == "l1"),
            "{locks:?}"
        );
        let checkouts = store.list_checkouts();
        assert_eq!(checkouts, vec![("doc2".into(), "l2".into(), 0)]);
        assert_eq!(store.ttl_secs(), 15 * 60);
    }
}
