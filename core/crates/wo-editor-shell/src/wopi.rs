//! The WOPI boot contract shared by every leptos editor (the word app's identity and
//! detection layer, hoisted CE-CONTEXT so word and sheet pin ONE contract, not twins).
//!
//! Two pure pieces travel with it:
//! - [`from_query`] — is this query string a WOPI boot? (the docserver's hosting bridge
//!   shapes, see below);
//! - [`user_display_name`] — the presence name out of `GET /api/documents/{id}/user`
//!   (the WOPI host's CheckFileInfo fields, see the docserver's `editor_docs.rs`).

use serde_json::Value;

/// The default presence name: an anonymous (public-link), demo or offline boot has no
/// named WOPI user — say so instead of inventing one.
pub const DEMO_USER: &str = "Demo User";

/// True when this query string is a WOPI session. Pure so every app's host
/// `cargo test --lib` can pin it. Two shapes exist (the wo-docserver hosting bridge):
/// (a) the WOPI-backed doc session — hosting.rs mints the doc id `wopi_<file_id>` and
///     lands the editor on `?doc_id=wopi_…`; the `wopi_` prefix is the docserver's own
///     WOPI flag (`wopi_doc::DOC_ID_PREFIX`);
/// (b) the legacy hosting pass-through, which keeps the raw `access_token`/`file_id`
///     in the query. A plain boot (`?doc=…` fixture, plain `?doc_id=…`, bare index.html)
///     matches none of these.
/// Own inner `get`, not a shared `param`: the loop must tolerate a malformed pair
/// (no `=`) mid-query instead of aborting the whole scan.
pub fn from_query(q: &str) -> bool {
    let get = |name: &str| -> Option<String> {
        for pair in q.trim_start_matches('?').split('&') {
            if let Some((k, v)) = pair.split_once('=')
                && k == name
            {
                return Some(v.to_string());
            }
        }
        None
    };
    get("doc_id").is_some_and(|d| d.starts_with("wopi_"))
        || get("access_token").is_some()
        || get("file_id").is_some()
}

/// The display name out of the docserver's `/api/documents/{id}/user` Json (the WOPI
/// host's CheckFileInfo fields, see the docserver's `editor_docs.rs`). `user_name`
/// (UserFriendlyName) wins, the raw `user_id` is the fallback, and an anonymous boot or
/// a missing/blank name is the demo boot. Pure so the host tests pin every branch.
pub fn user_display_name(identity: &Value) -> String {
    let field = |k: &str| {
        identity
            .get(k)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    if identity
        .get("is_anonymous")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return DEMO_USER.to_string();
    }
    field("user_name")
        .or_else(|| field("user_id"))
        .unwrap_or_else(|| DEMO_USER.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// CR-CONTEXT: the WOPI detection contract — the docserver's WOPI-backed doc session
    /// (`wopi_`-prefixed doc_id, hosting.rs) and the legacy token/file_id pass-through
    /// are WOPI boots; every plain boot is not. The ONE home of the contract — both
    /// editors pin the same sentences through their own wrappers.
    #[test]
    fn wopi_detection_matches_the_docserver_contract() {
        assert!(from_query("?doc_id=wopi_28"), "minted WOPI doc session");
        assert!(from_query("?doc_id=wopi_28&embedded=1"));
        assert!(from_query("?doc_id=d1&access_token=t"), "legacy token pass-through");
        assert!(from_query("?file_id=42"));
        assert!(!from_query(""));
        assert!(!from_query("?doc=tests/fixture/rich-fixture.docx"));
        assert!(!from_query("?doc_id=doc-abc"));
        assert!(!from_query("?doc_id=doc-abc&embedded=1"));
    }

    /// A malformed pair mid-query is tolerated (no `=`), not a whole-scan abort —
    /// a WOPI host may append non-`k=v` junk; detection must survive it.
    #[test]
    fn a_malformed_pair_mid_query_does_not_abort_the_scan() {
        assert!(from_query("?junk&wopi_doc_id=ignored&doc_id=wopi_9"));
        assert!(!from_query("?junk&doc=fixture.docx"));
    }

    /// CE-IDENTITY: the boot's display name — the WOPI host's UserFriendlyName wins,
    /// the raw UserId is the fallback, an anonymous (public link) or unnamed boot is
    /// "Demo User". Every branch, pinned pure.
    #[test]
    fn user_display_name_prefers_the_wopi_friendly_name() {
        let alice = json!({
            "wopi": true,
            "user_id": "alice",
            "user_name": "Alice Weiss",
            "is_anonymous": false,
        });
        assert_eq!(user_display_name(&alice), "Alice Weiss");
        let id_only = json!({
            "wopi": true,
            "user_id": "u-42",
            "user_name": Value::Null,
            "is_anonymous": false,
        });
        assert_eq!(user_display_name(&id_only), "u-42");
        let blank = json!({ "user_name": "   ", "user_id": "u9" });
        assert_eq!(user_display_name(&blank), "u9");
        let anon = json!({
            "wopi": true,
            "user_id": "anon",
            "user_name": "Anon",
            "is_anonymous": true,
        });
        assert_eq!(user_display_name(&anon), "Demo User");
        assert_eq!(user_display_name(&json!({})), "Demo User");
    }
}
