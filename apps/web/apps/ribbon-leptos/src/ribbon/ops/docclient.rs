//! The docserver client moved to the GENERIC editor substrate (`wo-editor-shell::docclient`)
//! so every format app (word here, then sheet/slide/visio/pdf) shares ONE implementation of
//! the `/api/documents` contract instead of five copies. The word app was its first
//! inhabitant (merged @ 5c3e3611, WASM-DOCC-CLIENT); the shell's copy is canonical and
//! carries the wire docs and the host-test seam (injectable transport).
//!
//! This file is now the re-export shim: every existing call site
//! (`ribbon::ops::docclient::base_url`, `file.rs`'s `use super::docclient`, the `?doc_id=`
//! boot in `lib.rs`) resolves exactly as before — behaviorally untouched.

pub use wo_editor_shell::docclient::*;
