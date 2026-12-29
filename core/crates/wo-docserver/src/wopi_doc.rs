//! WOPI-backed document sessions — the seam that bridges the OpenCloud WOPI
//! hosting flow (`/hosting/wopi/{type}`: access_token + file_id from the
//! OCIS collaboration POST) into the editor's plain `/api/documents/{id}`
//! contract.
//!
//! The browser editors know ONLY the docserver document API (`?doc_id=`,
//! `GET/PUT /api/documents/{id}/contents`). They never read `access_token`
//! or `file_id`, so before this module a WOPI-opened file fell to the
//! blank-document boot branch and its saves went to the fs store (a doc_id
//! the OCIS file knows nothing about). Today the hosting entry mints a
//! real docserver `doc_id` (`wopi_<file_id>`) for every WOPI flow and
//! records the (file_id, access_token, host) triple here; the editor's
//! load/save/info endpoints then round-trip through the WOPI client to OCIS
//! whenever the id is registered — the editor contract stays unchanged.

use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

/// One WOPI-backed document session: the docserver-side mirror of an
/// OpenCloud file being edited by a browser editor behind a minted doc_id.
#[derive(Debug, Clone)]
pub struct WopiDocSession {
    /// OpenCloud file id (the OCIS drive item id, e.g. `space$file!ver`).
    pub file_id: String,
    /// WOPI access token minted by the OCIS collaboration service (TTL'ed;
    /// a long session needs the refresh path in `wopi.rs` before it 401s).
    pub access_token: String,
    /// WOPI host that owns the file (the OCIS collaboration service).
    pub host_url: String,
    /// Editor type that opened the file ("word", "sheet", "slide", …).
    pub editor_type: String,
    /// When the session was registered (unix millis).
    pub created_at: i64,
}

/// Registry bound: the maximum number of live WOPI-backed doc sessions.
/// The hosting entry (`/hosting/wopi/{*path}`) is deliberately public (see
/// the X24-F3 decision in `docs/auth-wopi-security-properties.md`), so this
/// cap is what turns its session mint from unauthenticated memory growth
/// into a bounded ring: beyond the cap the OLDEST session is evicted and
/// the map size can never grow past [`WopiDocStore::MAX_SESSIONS`].
pub const MAX_WOPI_DOC_SESSIONS: usize = 1024;

/// In-memory registry of WOPI-backed doc sessions, keyed by the minted
/// docserver doc_id (`wopi_<file_id>`). Lives on `AppState` (`Arc<RwLock>`)
/// so the sharing is cheap and every `/api/documents/{id}` handler can look
/// a WOPI session up in a few ns before falling through to the fs store.
#[derive(Clone, Default)]
pub struct WopiDocStore {
    sessions: Arc<RwLock<HashMap<String, WopiDocSession>>>,
}

impl WopiDocStore {
    /// A fresh (empty) WOPI-backed session registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Prefix that marks a doc_id as WOPI-backed (routes through the WOPI
    /// client to OCIS instead of the fs store).
    pub const DOC_ID_PREFIX: &'static str = "wopi_";

    /// True when `doc_id` routes through the WOPI backing.
    pub fn is_wopi_doc_id(doc_id: &str) -> bool {
        doc_id.starts_with(Self::DOC_ID_PREFIX)
    }

    /// Register (or refresh/re-register) the WOPI-backed session for a file
    /// and return the minted docserver doc_id. Deterministic per file_id so
    /// repeat hosting entries settle on the same editor id.
    ///
    /// Bounded (X24-F3): when the registry is full the oldest session is
    /// evicted first, so unauthenticated hosting entries can never grow the
    /// map past [`MAX_WOPI_DOC_SESSIONS`] entries.
    pub async fn register(
        &self,
        file_id: &str,
        access_token: &str,
        host_url: &str,
        editor_type: &str,
    ) -> String {
        let doc_id = mint_doc_id(file_id);
        let session = WopiDocSession {
            file_id: file_id.to_string(),
            access_token: access_token.to_string(),
            host_url: host_url.to_string(),
            editor_type: editor_type.to_string(),
            created_at: now_millis(),
        };
        let mut guard = self.sessions.write().await;
        if guard.len() >= MAX_WOPI_DOC_SESSIONS && !guard.contains_key(&doc_id) {
            if let Some(oldest) = guard
                .iter()
                .min_by_key(|(_, s)| s.created_at)
                .map(|(id, _)| id.clone())
            {
                guard.remove(&oldest);
            }
        }
        guard.insert(doc_id.clone(), session);
        doc_id
    }

    /// Look up the WOPI-backed session behind a minted doc_id.
    pub async fn get(&self, doc_id: &str) -> Option<WopiDocSession> {
        self.sessions.read().await.get(doc_id).cloned()
    }

    /// Number of live sessions (the X24-F3 bound is
    /// [`MAX_WOPI_DOC_SESSIONS`]; the audit pin asserts it directly).
    pub async fn len(&self) -> usize {
        self.sessions.read().await.len()
    }

    /// True when no session is registered.
    pub async fn is_empty(&self) -> bool {
        self.sessions.read().await.is_empty()
    }

    /// Swap in a refreshed access token for a session (see
    /// [`crate::wopi::WopiClient::refresh_token`]). Returns false when the
    /// doc_id is not a registered WOPI session.
    pub async fn refresh_token(&self, doc_id: &str, new_token: &str) -> bool {
        let mut guard = self.sessions.write().await;
        match guard.get_mut(doc_id) {
            Some(session) => {
                session.access_token = new_token.to_string();
                true
            }
            None => false,
        }
    }
}

/// Mint the docserver doc_id for an OpenCloud `file_id`, keeping it inside
/// the editor contract's strict id allowlist (`[A-Za-z0-9._\-$!]`, see
/// `editor_docs::valid_doc_id`) — it becomes a URL segment and a map key,
/// never a file name, so path traversal is impossible by construction.
fn mint_doc_id(file_id: &str) -> String {
    let mut safe = String::with_capacity(WopiDocStore::DOC_ID_PREFIX.len() + file_id.len());
    safe.push_str(WopiDocStore::DOC_ID_PREFIX);
    for ch in file_id.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-' | '$' | '!') {
            safe.push(ch);
        } else {
            // '$' is allowlisted; use it as the escape marker + hex so a
            // foreign char can never inject a path/query delimiter.
            safe.push('$');
            for byte in ch.to_string().as_bytes() {
                safe.push_str(&format!("{:02X}", byte));
            }
        }
    }
    safe
}

/// Process-wide monotonic millisecond clock: guarantees every registration
/// observes a STRICTLY larger `created_at` than the previous one (within one
/// millisecond the counter advances instead of tying). The X24-F3 eviction
/// pin relies on this — "oldest session" must mean exactly "first
/// registered", not an arbitrary tie.
fn now_millis() -> i64 {
    use std::sync::atomic::{AtomicI64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    static LAST: AtomicI64 = AtomicI64::new(0);
    let wall = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let mut candidate = wall;
    let mut last = LAST.load(Ordering::Relaxed);
    loop {
        if candidate <= last {
            candidate = last + 1;
        }
        match LAST.compare_exchange_weak(last, candidate, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return candidate,
            Err(actual) => last = actual,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn register_mints_valid_doc_id_and_round_trips() {
        let store = WopiDocStore::new();
        let doc_id = store
            .register("spaceId$fileId!v1", "tok-1", "http://ocis:9200", "word")
            .await;
        assert!(doc_id.starts_with("wopi_"), "prefix marks WOPI-backing");
        assert!(WopiDocStore::is_wopi_doc_id(&doc_id));
        let session = store.get(&doc_id).await.expect("session must exist");
        assert_eq!(session.file_id, "spaceId$fileId!v1");
        assert_eq!(session.access_token, "tok-1");
        assert_eq!(session.editor_type, "word");
    }

    #[tokio::test]
    async fn refresh_token_updates_only_registered_session() {
        let store = WopiDocStore::new();
        let doc_id = store
            .register("f-1", "old", "http://ocis:9200", "sheet")
            .await;
        assert!(store.refresh_token(&doc_id, "new-token").await);
        assert_eq!(store.get(&doc_id).await.unwrap().access_token, "new-token");
        assert!(!store.refresh_token("wopi_nope", "x").await);
    }

    #[test]
    fn mint_doc_id_escapes_foreign_chars() {
        // A '/' in a file_id must never reach a URL/file path.
        let doc_id = mint_doc_id("a/b:c");
        assert!(WopiDocStore::is_wopi_doc_id(&doc_id));
        for ch in doc_id.chars() {
            assert!(
                ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-' | '$' | '!'),
                "doc_id char {ch:?} escapes the allowlist"
            );
        }
    }
}
