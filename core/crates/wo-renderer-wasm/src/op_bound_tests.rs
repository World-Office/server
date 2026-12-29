//! X23-CONTAIN — RUSTSEC-2026-0650 containment at the `apply_op` boundary.
//!
//! `op_json` arrives over the JS/collab channel — untrusted input into the
//! wasm bundle, exactly where a parser stack overflow crashes a browser tab.
//! The parse now goes through `wo_common::bounded_json` (size + linear
//! depth pre-scan) so pathological payloads are rejected BEFORE serde_json
//! runs. These tests prove the gate on the exported boundary itself.
//! Registered via `#[cfg(test)] mod op_bound_tests;`.

#[cfg(test)]
use super::*;

/// The pathological shape: 100k nested arrays. Must be refused by the
/// pre-scan (depth message), never by serde_json's own recursion guard
/// ("recursion limit" would mean the parser ran past our gate).
#[test]
fn apply_op_rejects_deeply_nested_op_json_before_the_parser() {
    let pathological = format!("{}1{}", "[".repeat(100_000), "]".repeat(100_000));
    let err = apply_op(9_100_001, &pathological).unwrap_err();
    assert!(
        err.contains("nesting depth"),
        "expected the bounded_json depth gate, got: {err}"
    );
    assert!(
        !err.contains("recursion limit"),
        "serde_json ran past the containment gate: {err}"
    );
}

/// Oversize payloads are refused on size before parsing.
#[test]
fn apply_op_rejects_oversize_op_json() {
    let big = format!(
        "{{\"pad\":\"{}\"}}",
        "x".repeat(wo_common::bounded_json::MAX_JSON_BYTES + 1)
    );
    let err = apply_op(9_100_002, &big).unwrap_err();
    assert!(
        err.contains("exceeds the"),
        "expected the bounded_json size gate, got: {err}"
    );
}

/// Legitimate wire traffic still gets through the gate: a well-formed
/// ModelOp parses (the failure — if any — is downstream of the parse, so
/// the error must NOT be the parse error).
#[test]
fn apply_op_still_admits_legitimate_ops() {
    let op = r#"{"op":"delete","range":{"start":{"kind":"text","para":0,"run":0,"char":0},"end":{"kind":"text","para":0,"run":0,"char":1}}}"#;
    if let Err(err) = apply_op(9_100_003, op) {
        assert!(
            !err.contains("Invalid op JSON"),
            "legitimate op must pass the containment gate, got: {err}"
        );
    }
}
