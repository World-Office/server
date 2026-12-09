//! The ONE place a World-Office editor talks to the docserver (`core/crates/wo-docserver`)
//! over its `/api/documents` editor contract (`editor_docs.rs`). Nothing else in an app knows
//! the URLs, the JSON shapes or the fetch plumbing, so the docserver can change its wire
//! format here and nowhere else — and an editor can stay standalone (no docserver) without
//! dead code paths.
//!
//! GENERIC: the contract carries opaque document bytes — a `.docx` for the word app, a
//! `.ods`/`.vsdx`/`.pdf` for the others; none of this module knows or cares which.
//! Moved verbatim from the word app (`apps/web/apps/ribbon-leptos/src/ribbon/ops/docclient.rs`,
//! merged @ 5c3e3611), which now re-exports this module — the shell's copy is canonical.
//!
//! Every function takes an explicit `base` url (the tests inject a mock server, the app passes
//! [`base_url`]), is `async` and returns `Result<_, String>`: the docserver is a *service*, a
//! failed round-trip is a user-visible status-line sentence, never a panic. The transport is one
//! web-sys fetch (the ONE-wasm-module, no-JS-glue rule); on the host (non-wasm32, i.e.
//! `cargo test`) there is no browser, so the mock seam under `#[cfg(test)]` stands in — which
//! is how these tests exercise the contract without a server. The same seam serves
//! `conversion.rs` (crate-private).
//!
//! Wire contract (probed against `editor_docs.rs` / `lib.rs` of wo-docserver):
//! * `POST {base}/api/documents/new` → `200 Json {"doc_id": "…", "url": "…", "name": "…"}`.
//!   The route is registered `post(...)` in wo-docserver/src/lib.rs — a GET would be answered
//!   405 Method Not Allowed, so the client speaks the server's actual verb.
//! * `GET {base}/api/documents/{id}/contents` → `200` raw document bytes (WOPI GetFile).
//! * `PUT {base}/api/documents/{id}/contents` body = raw bytes → `200 Json {"ok": true, …}`
//!   (WOPI PutFile; a POST would additionally need `X-WOPI-Override: PUT` — PUT is the plain call).
//! * anything non-2xx is `Err` carrying the status number.

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::JsCast;

/// Where the docserver lives: `window.location.origin` — the editor and the docserver are
/// same-origin in prod and in the gates (the docserver serves the trunk build). On the host
/// (non-wasm32) there is no window, so this is the empty string; host tests never call the
/// network (they inject the mock), and a standalone wasm editor passes an explicit base or
/// keeps to its embedded document — see the boot path in the app's `lib.rs`.
pub fn base_url() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .map(|w| w.location().origin().unwrap_or_default())
            .unwrap_or_default()
    }
    #[cfg(not(target_arch = "wasm32"))]
    String::new()
}

/// `POST {base}/api/documents/new` → the fresh document's id (`doc_id` from the Json). The
/// docserver created and stored a blank document under that id (format decided by the
/// docserver's default); pair it with [`load_contents`] / [`save_contents`] to edit it.
pub async fn new_document(base: &str) -> Result<String, String> {
    let url = format!("{base}/api/documents/new");
    let (status, body) = send("POST", url.clone(), None).await?;
    ensure_ok(status, &url)?;
    let json: serde_json::Value = serde_json::from_slice(&body)
        .map_err(|e| format!("{url}: response is not Json ({e})"))?;
    json.get("doc_id")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .ok_or_else(|| format!("{url}: Json has no \"doc_id\""))
}

/// `GET {base}/api/documents/{id}/contents` → the document's raw bytes (whatever package the
/// session document is — the consumer's engine decides). Any non-2xx (404 unknown id, 400 bad
/// id, 500 store failure) is `Err` with the status.
pub async fn load_contents(base: &str, id: &str) -> Result<Vec<u8>, String> {
    let url = format!("{base}/api/documents/{id}/contents");
    let (status, body) = send("GET", url.clone(), None).await?;
    ensure_ok(status, &url)?;
    Ok(body)
}

/// `PUT {base}/api/documents/{id}/contents` with `bytes` as the body (WOPI PutFile: the plain
/// PUT, no override header needed). A 2xx — the docserver answers 200 — means the store took
/// the write; anything else (403 protected document, 409 lock mismatch, 404 unknown id) is
/// `Err` with the status, so the caller can tell the user *why* the save did not land.
pub async fn save_contents(base: &str, id: &str, bytes: &[u8]) -> Result<(), String> {
    let url = format!("{base}/api/documents/{id}/contents");
    let (status, _) = send("PUT", url.clone(), Some(bytes.to_vec())).await?;
    ensure_ok(status, &url)?;
    Ok(())
}

/// `Err` unless `status` is 2xx, with the status number in the sentence (the caller puts it on
/// the status line; a bare number is what it can act on).
pub(crate) fn ensure_ok(status: u16, url: &str) -> Result<(), String> {
    if (200..300).contains(&status) {
        Ok(())
    } else {
        Err(format!("{url}: status {status}"))
    }
}

/// One HTTP exchange on the docserver contract: `(method, url, body) -> (status, body bytes)`.
/// `Err` is the network-level failure (DNS, refused, aborted) — a completed exchange with a
/// non-2xx status is `Ok((status, bytes))` so the caller can phrase the refusal. Crate-shared
/// with `conversion.rs` (the one transport of the shell).
pub(crate) async fn send(
    method: &str,
    url: String,
    body: Option<Vec<u8>>,
) -> Result<(u16, Vec<u8>), String> {
    send_typed(method, url, body, None).await
}

/// One HTTP exchange carrying an explicit `Content-Type` — the Json posts (the co-edit
/// join flow): the receiving axum `Json` extractor refuses a body without the header
/// (415 Unsupported Media Type), so the co-edit session calls must speak it.
pub(crate) async fn send_json(
    method: &str,
    url: String,
    body: Vec<u8>,
) -> Result<(u16, Vec<u8>), String> {
    send_typed(method, url, Some(body), Some("application/json")).await
}

async fn send_typed(
    method: &str,
    url: String,
    body: Option<Vec<u8>>,
    content_type: Option<&str>,
) -> Result<(u16, Vec<u8>), String> {
    // Host-test seam: `cargo test` runs without a browser, so the tests stand in for the
    // network. Never set on a wasm32 build (the cfg makes it not exist there).
    #[cfg(test)]
    {
        let served = MOCK.with(|slot| {
            slot.borrow()
                .as_ref()
                .map(|mock| mock(method, &url, body.as_deref()))
        });
        if let Some(reply) = served {
            return reply;
        }
    }
    browser_fetch(method, &url, body, content_type).await
}

#[cfg(test)]
thread_local! {
    /// The mock transport of the current test thread: (method, url, body) → reply. Tests own
    /// it — set [`mock`], read the captured request, drop the thread when done. Tests run on
    /// separate threads, so each starts with no mock.
    static MOCK: std::cell::RefCell<Option<MockFetch>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
type MockFetch = Box<dyn Fn(&str, &str, Option<&[u8]>) -> Result<(u16, Vec<u8>), String>>;

/// Stand the mock transport in for the browser fetch on this test thread. A test that never
/// mocks and still hits the transport gets the honest host `Err` (no network in `cargo test`).
/// Crate-shared with `conversion.rs`'s tests (the same seam, the same thread-local).
#[cfg(test)]
pub(crate) fn mock(f: impl Fn(&str, &str, Option<&[u8]>) -> Result<(u16, Vec<u8>), String> + 'static) {
    MOCK.with(|slot| *slot.borrow_mut() = Some(Box::new(f)));
}

/// The real transport: one web-sys fetch, bytes both ways (the ONE-wasm-module rule — no JS
/// glue, same plumbing as the apps' boot fetch, generalized to method + body).
#[cfg(target_arch = "wasm32")]
async fn browser_fetch(
    method: &str,
    url: &str,
    body: Option<Vec<u8>>,
    content_type: Option<&str>,
) -> Result<(u16, Vec<u8>), String> {
    let win = web_sys::window().ok_or("no window")?;
    let mut init = web_sys::RequestInit::new();
    init.set_method(method);
    if let Some(ct) = content_type {
        let headers = web_sys::Headers::new().map_err(|_| "{url}: headers rejected".to_string())?;
        headers
            .set("Content-Type", ct)
            .map_err(|_| "{url}: content-type rejected".to_string())?;
        init.headers(&headers.into());
    }
    if let Some(bytes) = &body {
        init.set_body(&js_sys::Uint8Array::from(bytes.as_slice()).into());
    }
    let req = web_sys::Request::new_with_str_and_init(url, &init)
        .map_err(|_| format!("{url}: request rejected"))?;
    let resp = wasm_bindgen_futures::JsFuture::from(win.fetch_with_request(&req))
        .await
        .map_err(|_| format!("{url}: network error"))?;
    let resp: web_sys::Response = resp
        .dyn_into()
        .map_err(|_| format!("{url}: fetch returned no response"))?;
    // Read the body BEFORE checking the status: the docserver's errors carry Json detail too,
    // and a 2xx and a refusal go through the same bytes read.
    let buf = wasm_bindgen_futures::JsFuture::from(
        resp.array_buffer()
            .map_err(|_| format!("{url}: body is not bytes"))?,
    )
    .await
    .map_err(|_| format!("{url}: body read failed"))?;
    Ok((resp.status(), js_sys::Uint8Array::new(&buf).to_vec()))
}

/// Host twin: `cargo test` has no browser and the tests mock [`send`]; if a test reaches the
/// real transport anyway it must NOT look like success — no network on the host.
#[cfg(not(target_arch = "wasm32"))]
async fn browser_fetch(
    method: &str,
    url: &str,
    body: Option<Vec<u8>>,
    content_type: Option<&str>,
) -> Result<(u16, Vec<u8>), String> {
    let _ = (method, body, content_type);
    Err(format!(
        "{url}: no browser fetch on the host — the docserver client only ships in the wasm build"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::block_on_first_poll;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// What the mock saw, so tests can assert the REQUEST side (verb, url, body), not just the
    /// parsed answer — the contract is the wire, both directions.
    #[derive(Default, Clone)]
    struct Request {
        method: String,
        url: String,
        body: Option<Vec<u8>>,
    }

    /// Serve one canned reply and capture the request it answered.
    fn serve(reply: Result<(u16, Vec<u8>), String>) -> Rc<RefCell<Request>> {
        let seen = Rc::new(RefCell::new(Request::default()));
        let seen2 = seen.clone();
        mock(move |method, url, body| {
            *seen2.borrow_mut() = Request {
                method: method.to_string(),
                url: url.to_string(),
                body: body.map(<[u8]>::to_vec),
            };
            reply.clone()
        });
        seen
    }

    #[test]
    fn base_url_is_empty_on_the_host() {
        // Host twin of `window.location.origin` (no window here): empty, and NOT a panic —
        // callers decide standalone vs client from this, so it must always answer.
        assert_eq!(base_url(), "");
    }

    #[test]
    fn new_document_parses_doc_id_from_the_json() {
        let seen = serve(Ok((
            200,
            br#"{"doc_id":"new-1700000000000","url":"/editor/new-1700000000000","name":"untitled.docx"}"#
                .to_vec(),
        )));
        let id = block_on_first_poll(new_document("http://doc:8080"));
        assert_eq!(id, Ok("new-1700000000000".to_string()));
        let req = seen.borrow().clone();
        // The docserver registers the route as POST (a GET would be 405) — the client speaks
        // the server's verb, against the exact new-document path.
        assert_eq!(req.method, "POST");
        assert_eq!(req.url, "http://doc:8080/api/documents/new");
        assert_eq!(req.body, None);
    }

    #[test]
    fn new_document_errs_on_a_non_2xx_status() {
        serve(Ok((405, b"method not allowed".to_vec())));
        let r = block_on_first_poll(new_document(""));
        assert!(r.is_err());
        let e = r.unwrap_err();
        assert!(e.contains("405"), "the status must be in the refusal: {e}");
    }

    #[test]
    fn new_document_errs_when_the_json_has_no_doc_id() {
        serve(Ok((200, br#"{"url":"/editor/x"}"#.to_vec())));
        let r = block_on_first_poll(new_document("http://doc"));
        assert!(
            r.unwrap_err().contains("doc_id"),
            "a Json without doc_id is a contract breach, not a success"
        );
    }

    #[test]
    fn load_contents_returns_the_raw_bytes() {
        let pkg = b"PK\x03\x04 contents-of-the-package".to_vec();
        let seen = serve(Ok((200, pkg.clone())));
        let bytes = block_on_first_poll(load_contents("http://doc", "demo.docx"));
        assert_eq!(bytes, Ok(pkg));
        let req = seen.borrow().clone();
        assert_eq!(req.method, "GET");
        assert_eq!(req.url, "http://doc/api/documents/demo.docx/contents");
        assert_eq!(req.body, None);
    }

    #[test]
    fn load_contents_errs_with_the_status_when_not_2xx() {
        serve(Ok((404, b"not found".to_vec())));
        let r = block_on_first_poll(load_contents("http://doc", "gone.docx"));
        assert!(r.is_err());
        let e = r.unwrap_err();
        assert!(e.contains("404"), "the status must be in the refusal: {e}");
        assert!(e.contains("gone.docx"), "the url says which load failed: {e}");
    }

    #[test]
    fn save_contents_puts_the_bytes_and_counts_200_ok() {
        let seen = serve(Ok((200, br#"{"ok":true,"size":3}"#.to_vec())));
        let r = block_on_first_poll(save_contents("http://doc", "demo.docx", b"abc"));
        assert_eq!(r, Ok(()));
        let req = seen.borrow().clone();
        // WOPI PutFile: the PLAIN PUT carries the bytes, no override header needed (a POST
        // would need X-WOPI-Override: PUT — we do not POST).
        assert_eq!(req.method, "PUT");
        assert_eq!(req.url, "http://doc/api/documents/demo.docx/contents");
        assert_eq!(req.body.as_deref(), Some(b"abc".as_slice()));
    }

    #[test]
    fn save_contents_errs_with_the_status_when_refused() {
        serve(Ok((409, br#"{"error":"lock mismatch"}"#.to_vec())));
        let r = block_on_first_poll(save_contents("http://doc", "locked.docx", b"abc"));
        assert!(r.is_err());
        let e = r.unwrap_err();
        assert!(
            e.contains("409"),
            "a refused save must carry the status (409 lock, 403 protected): {e}"
        );
    }

    #[test]
    fn a_network_level_failure_is_an_err_not_a_panic() {
        serve(Err("http://doc/api/documents/x/contents: network error".to_string()));
        let r = block_on_first_poll(load_contents("http://doc", "x"));
        assert!(r.unwrap_err().contains("network error"));
    }

    #[test]
    fn the_transport_without_a_mock_is_an_honest_host_err() {
        // No mock: the host twin must refuse (there is no network in cargo test), never fake a
        // success — this is also the guard that keeps the wasm-only path wasm-only.
        let r = block_on_first_poll(load_contents("http://doc", "demo.docx"));
        let e = r.unwrap_err();
        assert!(e.contains("no browser fetch"), "honest refusal: {e}");
    }
}
