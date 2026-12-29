// wo-common/src/bounded_json.rs — containment for RUSTSEC-2026-0650
//
// RUSTSEC-2026-0650 ("Parsing Value from untrusted input can overflow stack")
// bit serde_json 1.0.149, which was workspace-wide AND inside the wasm bundle
// (wo-renderer-wasm / wo-x2t-wasm), where a stack overflow on untrusted input
// actually crashes a browser tab. The lockfile now carries serde_json 1.0.157
// (fixed upstream), but the JS->wasm boundary still parses attacker-controlled
// strings, so this module keeps a hard bound IN FRONT of the parser:
//
//   1. SIZE — reject inputs over `MAX_JSON_BYTES` before touching the parser.
//   2. DEPTH — a LINEAR (non-recursive) scan over the input that tracks the
//      maximum nesting of `[` / `{` (string- and escape-aware) and rejects
//      anything deeper than `MAX_JSON_DEPTH` before the parser runs. The scan
//      itself allocates no stack proportional to input nesting, so it cannot
//      overflow on the pathological input it rejects.
//
// The depth bound is anchored to serde_json's own default recursion limit
// (serde_json-1.0.157/src/de.rs:63 — `remaining_depth: 128`, lifted only via
// `Deserializer::disable_recursion_limit`); measured semantics: serde_json
// errors "recursion limit exceeded" exactly when nesting depth 128 is
// reached, so the deepest input it accepts is 127 and this module's bound is
// pinned there. `MAX_JSON_BYTES`
// is POLICY set by this task (serde_json sets no size cap of its own — grep
// of its de.rs shows no size limit): 1 MiB is ~50x the largest op JSON seen
// in the wasm test corpus and blocks memory-exhaustion DoS at the boundary.
//
// NEVER call `disable_recursion_limit` on a deserializer fed from this
// boundary; if a call site genuinely needs deeper JSON than 128, that is a
// finding to record, not a reason to widen this bound silently.

use std::fmt;

/// Maximum accepted JSON input size, in bytes (policy, see module docs).
pub const MAX_JSON_BYTES: usize = 1024 * 1024;

/// Maximum accepted JSON nesting depth. Measured against serde_json
/// 1.0.157: its deserializer starts `remaining_depth` at 128 (de.rs:63) and
/// errors with "recursion limit exceeded" exactly when nesting depth 128 is
/// reached (test-verified), so the deepest input it accepts is 127. The
/// pre-scan bound is pinned to that same measured limit.
pub const MAX_JSON_DEPTH: usize = 127;

/// Why a bounded parse refused an input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BoundedJsonError {
    /// Input exceeded [`MAX_JSON_BYTES`].
    TooLarge { len: usize, max: usize },
    /// Input nests deeper than [`MAX_JSON_DEPTH`] (linear pre-scan).
    TooDeep { depth: usize, max: usize },
    /// Input is not valid JSON (passed to serde_json, which rejected it).
    Invalid(String),
}

impl fmt::Display for BoundedJsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BoundedJsonError::TooLarge { len, max } => {
                write!(f, "JSON input of {len} bytes exceeds the {max}-byte limit")
            }
            BoundedJsonError::TooDeep { depth, max } => {
                write!(
                    f,
                    "JSON nesting depth {depth} exceeds the {max}-level limit"
                )
            }
            BoundedJsonError::Invalid(msg) => write!(f, "invalid JSON: {msg}"),
        }
    }
}

impl std::error::Error for BoundedJsonError {}

/// Linear (iterative) scan for maximum `[`/`{` nesting depth.
///
/// String-aware (`"…"` contents never open a bracket) and escape-aware
/// (`\"` inside a string does not close it). Never recurses, so it is safe
/// on inputs of arbitrary nesting — exactly the inputs it exists to reject.
fn scan_max_depth(s: &str) -> usize {
    let bytes = s.as_bytes();
    let mut depth: usize = 0;
    let mut max: usize = 0;
    let mut in_string = false;
    let mut escaped = false;
    for &b in bytes {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'[' | b'{' => {
                depth += 1;
                if depth > max {
                    max = depth;
                }
            }
            b']' | b'}' => {
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
    }
    max
}

/// Parse untrusted JSON into `T`, enforcing the size and depth bounds BEFORE
/// serde_json sees the input.
///
/// This is the containment point for RUSTSEC-2026-0650: the depth pre-scan
/// rejects pathological nesting without ever running a stack-proportional
/// parser pass on it.
pub fn parse_str<T: serde::de::DeserializeOwned>(s: &str) -> Result<T, BoundedJsonError> {
    check_bounds(s)?;
    serde_json::from_str(s).map_err(|e| BoundedJsonError::Invalid(e.to_string()))
}

/// Parse untrusted JSON into a [`serde_json::Value`] with the same bounds.
pub fn parse_value(s: &str) -> Result<serde_json::Value, BoundedJsonError> {
    parse_str(s)
}

/// Enforce the size and depth bounds without parsing (used by callers that
/// hand the input to serde_json themselves and only need the gate).
pub fn check_bounds(s: &str) -> Result<(), BoundedJsonError> {
    let len = s.len();
    if len > MAX_JSON_BYTES {
        return Err(BoundedJsonError::TooLarge {
            len,
            max: MAX_JSON_BYTES,
        });
    }
    let depth = scan_max_depth(s);
    if depth > MAX_JSON_DEPTH {
        return Err(BoundedJsonError::TooDeep {
            depth,
            max: MAX_JSON_DEPTH,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The pathological input for RUSTSEC-2026-0650: 100k nested arrays.
    /// Must be rejected by the linear pre-scan; the scanner itself is
    /// iterative, so building/running this test cannot overflow the stack.
    #[test]
    fn deep_nesting_is_rejected_before_the_parser_runs() {
        let pathological = format!("{}1{}", "[".repeat(100_000), "]".repeat(100_000));
        let err = parse_value(&pathological).unwrap_err();
        match &err {
            BoundedJsonError::TooDeep { depth, max } => {
                assert_eq!(*max, MAX_JSON_DEPTH);
                assert!(*depth > MAX_JSON_DEPTH, "measured depth {depth}");
            }
            other => panic!("expected TooDeep, got {other:?}"),
        }
    }

    /// Same pathological shape arriving as a map, and inside a transport
    /// envelope (a string field) — the scanner must not be fooled by
    /// brackets hidden in string literals.
    #[test]
    fn deep_nesting_in_maps_and_strings_is_rejected() {
        let as_map = format!("{{\"a\":{}1{}}}", "[".repeat(200), "]".repeat(200));
        assert!(matches!(
            parse_value(&as_map),
            Err(BoundedJsonError::TooDeep { .. })
        ));

        let in_string = format!("{{\"k\":\"{}\"}}", "[".repeat(500));
        // Brackets inside a string literal are data, not nesting: the scan
        // must see depth 1, so this parses.
        let v = parse_value(&in_string).expect("string-literal brackets are not nesting");
        assert_eq!(v["k"].as_str().map(str::len), Some(500));

        let escaped_quote = "{\"k\":\"a\\\"[[[{\"}";
        let v = parse_value(escaped_quote).expect("escaped quote stays in-string");
        assert_eq!(v["k"], "a\"[[[{");
    }

    /// Oversize input is rejected before parsing, with measured sizes in the
    /// error.
    #[test]
    fn oversize_input_is_rejected() {
        let big = " ".repeat(MAX_JSON_BYTES + 1);
        match parse_value(&big) {
            Err(BoundedJsonError::TooLarge { len, max }) => {
                assert_eq!(len, MAX_JSON_BYTES + 1);
                assert_eq!(max, MAX_JSON_BYTES);
            }
            other => panic!("expected TooLarge, got {other:?}"),
        }
    }

    /// Legitimate wire traffic still passes: the ModelOp wire format from
    /// wo-common/src/op.rs, at depths well under the bound.
    #[test]
    fn legitimate_ops_still_parse() {
        let op = json!({
            "op": "insert",
            "at": {"kind": "text", "para": 3, "run": 1, "char": 14},
            "content": "Hello"
        });
        let s = serde_json::to_string(&op).unwrap();
        let parsed: serde_json::Value = parse_str(&s).expect("legit op parses");
        assert_eq!(parsed["op"], "insert");

        // Deep-but-legal nesting exactly at the bound still parses, and the
        // first rejected depth is exactly one past it (measured: serde_json
        // 1.0.157 accepts nesting depth 127, errors at 128).
        let at_limit = format!(
            "{}1{}",
            "[".repeat(MAX_JSON_DEPTH),
            "]".repeat(MAX_JSON_DEPTH)
        );
        parse_value(&at_limit).expect("depth exactly at the bound parses");
        let one_past = format!(
            "{}1{}",
            "[".repeat(MAX_JSON_DEPTH + 1),
            "]".repeat(MAX_JSON_DEPTH + 1)
        );
        assert!(matches!(
            parse_value(&one_past),
            Err(BoundedJsonError::TooDeep { .. })
        ));
    }

    /// Malformed JSON that passes both bounds surfaces serde_json's own
    /// error, unchanged in kind.
    #[test]
    fn malformed_json_reports_invalid() {
        assert!(matches!(
            parse_value("{\"a\":"),
            Err(BoundedJsonError::Invalid(_))
        ));
    }
}
