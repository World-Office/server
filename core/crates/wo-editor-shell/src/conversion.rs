//! The docserver conversion client: `POST /api/conversion/convert` (format in → format out,
//! via wo-x2t). What export/import and the sheet/presentation apps' open-anything paths ride
//! on. Same discipline as [`crate::docclient`]: explicit `base`, one `async fn`, `Result<_,
//! String>`, the injected mock transport for host tests.
//!
//! Wire contract (probed against `wo-docserver/src/api_ext.rs::conversion_convert`):
//! * request Json `{"source_format": "…", "target_format": "…", "data": "<base64 bytes>"}`;
//! * response Json `{"status": "Success"|"UnsupportedFormat"|"Failed", "data": "<base64>"?,
//!   "format": "…"?, "error": "…"?, "duration_ms": N}` — `Success` (and only `Success`)
//!   carries the converted bytes.
//! * `GET {base}/api/conversion/formats` → `{"formats": [["src","tgt"], …]}` for menus.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;

use crate::docclient;

/// Build the request body: the exact Json the docserver's `conversion_convert` deserializes —
/// `source_format`/`target_format` verbatim, the bytes base64. Separated from the fetch so the
/// request side is testable without any transport (this is the seam's other half: the mock
/// asserts the wire, this builds it).
pub fn convert_request_body(source_format: &str, target_format: &str, data: &[u8]) -> String {
    serde_json::json!({
        "source_format": source_format,
        "target_format": target_format,
        "data": BASE64.encode(data),
    })
    .to_string()
}

/// Parse a response body: `Success` → the converted bytes; any other status (or a body that
/// is not Json, or `Success` without decodable data) → `Err` carrying the status and the
/// server's error detail if it sent one.
pub fn decode_convert_response(body: &[u8]) -> Result<Vec<u8>, String> {
    let json: serde_json::Value = serde_json::from_slice(body)
        .map_err(|e| format!("convert: response is not Json ({e})"))?;
    let status = json
        .get("status")
        .and_then(|v| v.as_str())
        .unwrap_or_default();
    if status != "Success" {
        let detail = json
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("no detail");
        return Err(format!("convert: status {status} — {detail}"));
    }
    let data = json
        .get("data")
        .and_then(|v| v.as_str())
        .ok_or("convert: Success without data")?;
    BASE64
        .decode(data)
        .map_err(|e| format!("convert: response data is not base64 ({e})"))
}

/// Convert `data` from `source_format` to `target_format` on the docserver. A network-level
/// failure or a non-2xx status is the docclient's `Err`; a 2xx whose Json is not `Success`
/// (UnsupportedFormat / Failed) is `Err` from [`decode_convert_response`] — either way the
/// caller gets one sentence for the status line.
pub async fn convert(
    base: &str,
    source_format: &str,
    target_format: &str,
    data: &[u8],
) -> Result<Vec<u8>, String> {
    let url = format!("{base}/api/conversion/convert");
    let body = convert_request_body(source_format, target_format, data).into_bytes();
    let (status, resp) = docclient::send("POST", url.clone(), Some(body)).await?;
    docclient::ensure_ok(status, &url)?;
    decode_convert_response(&resp)
}

/// `GET {base}/api/conversion/formats` → the registered `(source, target)` pairs, for a
/// file-menu that only offers what the docserver can actually convert.
pub async fn formats(base: &str) -> Result<Vec<(String, String)>, String> {
    let url = format!("{base}/api/conversion/formats");
    let (status, body) = docclient::send("GET", url.clone(), None).await?;
    docclient::ensure_ok(status, &url)?;
    let json: serde_json::Value =
        serde_json::from_slice(&body).map_err(|e| format!("{url}: response is not Json ({e})"))?;
    let mut pairs = Vec::new();
    for pair in json
        .get("formats")
        .and_then(|v| v.as_array())
        .ok_or_else(|| format!("{url}: Json has no \"formats\""))?
    {
        let src = pair
            .get(0)
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("{url}: format pair without a source"))?;
        let tgt = pair
            .get(1)
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("{url}: format pair without a target"))?;
        pairs.push((src.to_string(), tgt.to_string()));
    }
    Ok(pairs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::docclient::mock;
    use crate::test_util::block_on_first_poll;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[test]
    fn request_body_is_the_contract_json_with_base64_data() {
        // "abc" → base64 YWJj. serde_json's object is a sorted map, so the field order is
        // deterministic and the exact wire bytes are assertable.
        assert_eq!(
            convert_request_body("docx", "pdf", b"abc"),
            r#"{"data":"YWJj","source_format":"docx","target_format":"pdf"}"#
        );
        // Empty input is legal and stays decodable (a blank sheet → blank pdf).
        assert_eq!(
            convert_request_body("ods", "xlsx", b""),
            r#"{"data":"","source_format":"ods","target_format":"xlsx"}"#
        );
    }

    #[test]
    fn decode_returns_the_bytes_on_success() {
        let body = br#"{"status":"Success","data":"YWJj","format":"pdf","duration_ms":9}"#;
        assert_eq!(decode_convert_response(body), Ok(b"abc".to_vec()));
    }

    #[test]
    fn decode_carries_the_server_status_and_detail_on_refusal() {
        let body = br#"{"status":"UnsupportedFormat","error":"docx to xyz is not registered","duration_ms":1}"#;
        let e = decode_convert_response(body).unwrap_err();
        assert!(e.contains("UnsupportedFormat"), "{e}");
        assert!(e.contains("docx to xyz"), "{e}");
        let body = br#"{"status":"Failed","duration_ms":2}"#;
        let e = decode_convert_response(body).unwrap_err();
        assert!(e.contains("Failed"), "{e}");
        assert!(e.contains("no detail"), "a refusal without detail says so: {e}");
    }

    #[test]
    fn decode_refuses_bodies_that_are_not_the_contract() {
        assert!(decode_convert_response(b"not json").unwrap_err().contains("not Json"));
        // Success without data is a contract breach, never an empty success.
        assert!(decode_convert_response(br#"{"status":"Success"}"#)
            .unwrap_err()
            .contains("without data"));
        // "Success" with undecodable base64 is refused, not silently truncated.
        assert!(decode_convert_response(br#"{"status":"Success","data":"!!"}"#)
            .unwrap_err()
            .contains("base64"));
    }

    /// Serve one canned reply and capture the request it answered (same helper as docclient).
    fn serve(reply: Result<(u16, Vec<u8>), String>) -> Rc<RefCell<(String, String, Option<Vec<u8>>)>> {
        let seen = Rc::new(RefCell::new((
            String::new(),
            String::new(),
            None::<Vec<u8>>,
        )));
        let seen2 = seen.clone();
        mock(move |method, url, body| {
            *seen2.borrow_mut() = (
                method.to_string(),
                url.to_string(),
                body.map(<[u8]>::to_vec),
            );
            reply.clone()
        });
        seen
    }

    #[test]
    fn convert_posts_the_request_and_returns_the_converted_bytes() {
        let seen = serve(Ok((
            200,
            br#"{"status":"Success","data":"UERY","duration_ms":5}"#.to_vec(), // "PDX"
        )));
        let out = block_on_first_poll(convert("http://doc", "ods", "pdf", b"sheet"));
        assert_eq!(out, Ok(b"PDX".to_vec()));
        let (method, url, body) = seen.borrow().clone();
        assert_eq!(method, "POST");
        assert_eq!(url, "http://doc/api/conversion/convert");
        assert_eq!(
            body.as_deref(),
            Some(
                r#"{"data":"c2hlZXQ=","source_format":"ods","target_format":"pdf"}"#.as_bytes()
            )
        );
    }

    #[test]
    fn convert_refuses_a_non_2xx_with_the_status() {
        serve(Ok((413, b"too large".to_vec())));
        let e = block_on_first_poll(convert("", "docx", "pdf", b"x")).unwrap_err();
        assert!(e.contains("413"), "{e}");
    }

    #[test]
    fn convert_refuses_a_2xx_that_is_not_success() {
        serve(Ok((200, br#"{"status":"Failed","error":"boom"}"#.to_vec())));
        let e = block_on_first_poll(convert("", "docx", "pdf", b"x")).unwrap_err();
        assert!(e.contains("boom"), "{e}");
    }

    #[test]
    fn formats_lists_the_registered_pairs() {
        serve(Ok((
            200,
            br#"{"formats":[["docx","pdf"],["ods","xlsx"]]}"#.to_vec(),
        )));
        let pairs = block_on_first_poll(formats("http://doc"));
        assert_eq!(
            pairs,
            Ok(vec![
                ("docx".to_string(), "pdf".to_string()),
                ("ods".to_string(), "xlsx".to_string())
            ])
        );
    }

    #[test]
    fn the_transport_without_a_mock_is_an_honest_host_err() {
        // Separate thread, no mock: the shell must refuse on the host, never fake success.
        let e = block_on_first_poll(convert("http://doc", "docx", "pdf", b"x")).unwrap_err();
        assert!(e.contains("no browser fetch"), "{e}");
    }
}
