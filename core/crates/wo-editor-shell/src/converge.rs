//! converge.rs — the client-side convergence reference: interleaved co-edit ops, one text.
//!
//! The co-edit contract's convergence argument, made concrete and testable on the host:
//! the coauthoring service serialises every `document_op` through the session, so every
//! client that applies the ops IN THE SAME ORDER lands on the same document — no
//! transformation needed, arrival order IS the merge order. What can break that is a
//! GAP: a dropped socket or a slow reconnect means a client misses frames its peers
//! applied. [`crate::coedit`] implements the healing loop (watermark `last_rev` →
//! `ops_since(last_rev)` fetch → replay in received order, duplicates dropped by
//! `(user_id, revision)` receipts — [`coedit::has_op`]).
//!
//! This module is the reference model those tests run against:
//! * [`ConvergeText`] — the minimal path-addressed text projection (`insert` / `delete`
//!   ModelOp Json → paragraph strings). It stands in for the engine's `apply_op` so the
//!   convergence assertions can compare TEXT, not envelopes; the real editors apply the
//!   same op payloads through `wo_renderer_wasm::apply_op`.
//! * the tests below — two clients ([`coedit::CoEdit`] + [`ConvergeText`]) typing the
//!   same doc, interleaved inserts/deletes, one of them missing frames and catching up.

use crate::coedit::{self, CoEdit, Incoming};

/// The minimal text projection of the co-edit op stream: one plain string per
/// paragraph, addressed by the `Path::Text` coordinates the ops carry
/// (`{"kind":"text","para":…,"run":…,"char":…}`; the run index is projection-ignored —
/// the co-edit ops publish paragraph-flat coordinates, run 0).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConvergeText {
    paras: Vec<String>,
}

impl ConvergeText {
    pub fn new() -> Self {
        Self::default()
    }

    /// The document text, paragraphs joined by a newline.
    pub fn text(&self) -> String {
        self.paras.join("\n")
    }

    /// Paragraph count (the projection grows lazily as ops address new paragraphs).
    pub fn paras(&self) -> usize {
        self.paras.len()
    }

    /// Apply one op payload (the exact `apply_op` Json). Unknown ops (format, …) do not
    /// move the text; a malformed op is an `Err` sentence, never a panic.
    pub fn apply(&mut self, op_json: &str) -> Result<(), String> {
        let op: serde_json::Value =
            serde_json::from_str(op_json).map_err(|e| format!("op is not Json: {e}"))?;
        match op.get("op").and_then(|k| k.as_str()) {
            Some("insert") => {
                let (para, char) = self.text_at(op.get("at").ok_or("insert has no \"at\"")?)?;
                let content = op
                    .get("content")
                    .and_then(|c| c.as_str())
                    .ok_or("insert has no \"content\"")?;
                self.ensure(para);
                let line = &mut self.paras[para];
                let char = char.min(line.len());
                line.insert_str(char, content);
                Ok(())
            }
            Some("delete") => {
                let range = op.get("range").ok_or("delete has no \"range\"")?;
                let start = self.text_at(range.get("start").ok_or("range has no \"start\"")?)?;
                let end = self.text_at(range.get("end").ok_or("range has no \"end\"")?)?;
                if start.0 == end.0 {
                    self.ensure(start.0);
                    let line = &mut self.paras[start.0];
                    let lo = start.1.min(line.len());
                    let hi = end.1.clamp(lo, line.len());
                    line.replace_range(lo..hi, "");
                } else {
                    // Cross-paragraph delete: the start para keeps its prefix, the end
                    // para keeps its suffix from `end.char`, and the two merge — every
                    // paragraph in between is dropped.
                    self.ensure(end.0);
                    let (lo, hi) = (start.0, end.0);
                    let cut_start = start.1.min(self.paras[lo].len());
                    let cut_end = end.1.min(self.paras[hi].len());
                    let keep = self.paras[hi].split_off(cut_end);
                    self.paras[lo].truncate(cut_start);
                    self.paras[lo].push_str(&keep);
                    self.paras.drain(lo + 1..=hi);
                }
                Ok(())
            }
            // format/move/replace and anything else: the text is untouched.
            _ => Ok(()),
        }
    }

    /// The `(paragraph, char)` of a text path Json.
    fn text_at(&self, path: &serde_json::Value) -> Result<(usize, usize), String> {
        if path.get("kind").and_then(|k| k.as_str()) != Some("text") {
            return Err("path is not a text path".to_string());
        }
        let para = path
            .get("para")
            .and_then(|v| v.as_u64())
            .ok_or("text path has no \"para\"")?;
        let char = path
            .get("char")
            .and_then(|v| v.as_u64())
            .ok_or("text path has no \"char\"")?;
        Ok((para as usize, char as usize))
    }

    fn ensure(&mut self, para: usize) {
        while self.paras.len() <= para {
            self.paras.push(String::new());
        }
    }
}

// ---------------------------------------------------------------------------
// Tests — two editors, one doc, interleaved ops, convergence
// ---------------------------------------------------------------------------


#[cfg(test)]
mod tests {
    use super::*;
    use crate::coedit::{text_path, CatchUp, ModelOpEnvelope};
    use crate::test_util::block_on_first_poll;
    use serde_json::json;

    /// One editor replica: the protocol state plus its text projection.
    struct Replica {
        client: CoEdit,
        doc: ConvergeText,
        /// The op payloads this replica took, in applied order (the audit trail).
        applied: Vec<String>,
    }

    impl Replica {
        fn new(user: &str) -> Self {
            Self {
                client: CoEdit::new("doc-1", user, user),
                doc: ConvergeText::new(),
                applied: Vec::new(),
            }
        }

        /// Type locally: apply to the own text AND publish the envelope the service
        /// would broadcast (next revision on the user's stream).
        fn type_op(&mut self, op_json: &str) -> ModelOpEnvelope {
            let wire = self
                .client
                .note_local_op(op_json)
                .expect("a joined replica publishes");
            self.doc.apply(op_json).expect("own op applies");
            let v: serde_json::Value = serde_json::from_str(&wire).unwrap();
            serde_json::from_value(v["envelope"].clone()).unwrap()
        }

        /// Receive one broadcast frame exactly as the socket delivers it (the envelope
        /// wrapped in the service's `document_op` message). The author's own broadcast
        /// comes back as the self-echo — receipt only, no re-apply.
        fn receive(&mut self, envelope: &ModelOpEnvelope) {
            let frame = envelope_frame(envelope);
            match self.client.handle_message(&frame) {
                Incoming::RemoteOp { op_json, .. } => {
                    self.doc.apply(&op_json).expect("remote op applies");
                    self.applied.push(op_json);
                }
                Incoming::SelfEcho => {}
                other => panic!("a document_op is an op, got {other:?}"),
            }
        }

        /// Run the catch-up loop against an `ops_since` store served by the mock
        /// transport, applying what comes back through the same apply path.
        fn catch_up_with(
            &mut self,
            fetch: impl Fn(u64) -> Vec<ModelOpEnvelope> + 'static,
        ) -> CatchUp {
            crate::docclient::mock(move |_method, url, _body| {
                let since = url
                    .rsplit('=')
                    .next()
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0);
                let batch: Vec<serde_json::Value> = fetch(since)
                    .iter()
                    .map(|e| {
                        serde_json::from_str::<serde_json::Value>(&envelope_frame(e)).unwrap()
                            ["envelope"]
                            .clone()
                    })
                    .collect();
                Ok((
                    200,
                    serde_json::json!({ "ops": batch, "rev": since })
                        .to_string()
                        .into_bytes(),
                ))
            });
            let session = self.client.session_id().unwrap_or("s").to_string();
            let out = block_on_first_poll(coedit::converge_once(
                "",
                &session,
                &mut self.client,
            ))
            .expect("the catch-up fetch lands");
            for op in &out.ops {
                self.doc.apply(op).expect("replayed op applies");
                self.applied.push(op.clone());
            }
            out
        }
    }

    /// The service's `document_op` wire frame for an envelope.
    fn envelope_frame(e: &ModelOpEnvelope) -> String {
        serde_json::json!({ "type": "document_op", "envelope": e }).to_string()
    }

    fn joined(user: &str) -> Replica {
        let mut r = Replica::new(user);
        r.client.joined("s-1", vec![]);
        r
    }

    fn insert(at_char: u64, content: &str) -> String {
        coedit::insert_op_json(text_path(0, 0, at_char), content)
    }

    fn delete(from: u64, to: u64) -> String {
        coedit::delete_op_json(text_path(0, 0, from), text_path(0, 0, to))
    }

    /// The session delivers each broadcast to both editors the MOMENT it lands — live,
    /// not in a batch (the app applies remote frames as the socket delivers them).
    fn broadcast(alice: &mut Replica, bob: &mut Replica, e: &ModelOpEnvelope) {
        alice.receive(e);
        bob.receive(e);
    }

    /// THE convergence property: two editors typing the same doc, ops interleaved on
    /// the session, end on the same text. The service serialises the order, both
    /// replicas apply it, arrival order is the merge order — including a delete that
    /// cuts across what the other user typed into.
    #[test]
    fn two_users_typing_interleaved_converge_to_one_text() {
        let mut alice = joined("alice");
        let mut bob = joined("bob");

        // The session's serialised order: alice and bob typing over each other, inserts
        // at live positions, then alice deletes the stretch bob typed into.
        let e = alice.type_op(&insert(0, "Hello")); // → "Hello"
        broadcast(&mut alice, &mut bob, &e);
        let e = bob.type_op(&insert(5, " co-edited")); // → "Hello co-edited"
        broadcast(&mut alice, &mut bob, &e);
        let e = alice.type_op(&insert(15, " world")); // → "Hello co-edited world"
        broadcast(&mut alice, &mut bob, &e);
        let e = bob.type_op(&insert(5, " now")); // → "Hello now co-edited world"
        broadcast(&mut alice, &mut bob, &e);
        let e = alice.type_op(&delete(5, 9)); // cut " now" → "Hello co-edited world"
        broadcast(&mut alice, &mut bob, &e);
        let e = bob.type_op(&insert(21, "!")); // → "Hello co-edited world!"
        broadcast(&mut alice, &mut bob, &e);

        assert_eq!(
            alice.doc.text(),
            "Hello co-edited world!",
            "alice lands on the serialised text"
        );
        assert_eq!(bob.doc.text(), alice.doc.text(), "the two editors converge");
        assert_eq!(alice.client.last_rev(), 3, "the watermark covers both streams");
        assert!(alice.client.has_op("bob", 2), "receipts keyed per (user, revision)");
        assert!(
            !alice.client.has_op("bob", 4),
            "a revision bob never sent is not a receipt"
        );
        assert!(
            !alice.client.missed("bob", 3),
            "bob's next op is contiguous — no gap"
        );
    }

    /// The gap path: bob drops frames while his socket is down, reconnects, and the
    /// convergence loop fetches `ops_since(last_rev)` and replays the missing ops in
    /// order — both editors land on the same text again.
    #[test]
    fn a_missed_stretch_catches_up_and_converges() {
        let mut alice = joined("alice");
        let mut bob = joined("bob");

        // Live phase — both online: alice opens, the frame lands, bob appends.
        let a1 = alice.type_op(&insert(0, "Hello"));
        bob.receive(&a1);
        let b1 = bob.type_op(&insert(5, ", world"));
        alice.receive(&b1);
        bob.receive(&b1); // the service echoes the author too
        assert_eq!(alice.doc.text(), "Hello, world");
        assert_eq!(bob.doc.text(), "Hello, world");

        // Bob's socket drops. Alice keeps typing — and cuts straight through the
        // stretch she can see, while bob accumulates the whole missed stretch.
        let a2 = alice.type_op(&insert(12, " dear")); // → "Hello, world dear"
        let a3 = alice.type_op(&delete(5, 12));       // → "Hello dear"
        let a4 = alice.type_op(&insert(10, "!"));     // → "Hello dear!"
        assert_eq!(alice.doc.text(), "Hello dear!");

        // Bob is behind: his head on alice's stream is rev 1, so rev 2 is contiguous
        // (the next op he'd expect) but rev 4 arriving live would prove the gap.
        assert_eq!(bob.client.last_rev(), 1);
        assert!(!bob.client.missed("alice", 2), "rev 2 is exactly the next expected");
        assert!(bob.client.missed("alice", 4), "rev 4 past the next expected: a gap");

        // Reconnect: fetch ops_since(1). The store honours the window; the batch is
        // a2, a3, a4 in causal order (a1 is below the watermark, b1 is bob's own).
        let store = vec![a1.clone(), a2, a3, a4];
        let out = bob.catch_up_with(move |since| {
            store
                .iter()
                .filter(|e| e.revision > since && e.user_id != "bob")
                .cloned()
                .collect()
        });
        assert_eq!(out.duplicates, 0, "the window returns nothing bob already has");
        assert_eq!(out.ops.len(), 3, "a2 a3 a4 replayed, in causal order");
        assert_eq!(out.head, 4, "the watermark jumps to alice's head");
        assert_eq!(bob.client.last_rev(), 4);
        assert!(!bob.client.missed("alice", 4), "the gap is healed");
        assert!(bob.client.has_op("alice", 4));

        // …and the texts converge: bob applied exactly what alice applied.
        assert_eq!(bob.doc.text(), alice.doc.text());
        assert_eq!(bob.doc.text(), "Hello dear!");
    }

    /// A duplicate (the same `(user, revision)` delivered twice — a reconnect fetch
    /// overlapping the live stream) is applied ONCE: the second copy is a no-op, the
    /// text does not double the insert. Dedup keys on the PAIR, never revision alone.
    #[test]
    fn duplicate_ops_are_deduplicated_by_user_and_revision() {
        let mut alice = joined("alice");
        let mut bob = joined("bob");

        let a1 = alice.type_op(&insert(0, "once"));
        bob.receive(&a1);
        assert_eq!(bob.doc.text(), "once");

        // The same envelope again (a lagging batch overlapping the live op — the store
        // answers sloppily, ignoring the window).
        let store = vec![a1.clone()];
        let out = bob.catch_up_with(move |_| store.clone());
        assert_eq!(out.duplicates, 1, "the receipt drops the replay");
        assert!(out.is_empty());
        assert_eq!(bob.doc.text(), "once", "no double insert");
        assert_eq!(bob.client.last_rev(), 1);

        // A DIFFERENT user's op at the same revision slot is NOT dropped.
        let carol1 = ModelOpEnvelope::build("s-1", "carol", 1, &insert(4, "!")).unwrap();
        bob.receive(&carol1);
        assert_eq!(bob.doc.text(), "once!");
        assert!(bob.client.has_op("carol", 1));
    }

    /// The `ops_since` payload parser: the service's bare envelope array AND the
    /// docserver-style `{"ops": […]}` object both parse; garbage is a sentence.
    #[test]
    fn ops_since_payloads_parse_in_both_wire_shapes() {
        let envelope = r#"{"version":1,"session_id":"s","user_id":"alice","revision":3,"timestamp":"t","op":"insert","at":{"kind":"text","para":0,"run":0,"char":2},"content":"xy"}"#;
        let bare = format!("[{envelope}]");
        let ops = coedit::parse_ops_since(bare.as_bytes()).expect("bare array parses");
        assert_eq!(ops.len(), 1);
        assert_eq!(ops[0].user_id, "alice");
        assert_eq!(ops[0].revision, 3);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&ops[0].op_json()).unwrap(),
            json!({"op":"insert","at":{"kind":"text","para":0,"run":0,"char":2},"content":"xy"}),
            "op_json re-emits the exact apply_op payload"
        );

        let wrapped = format!(r#"{{"rev":7,"ops":[{envelope}]}}"#);
        let ops = coedit::parse_ops_since(wrapped.as_bytes()).expect("object shape parses");
        assert_eq!(ops.len(), 1);

        assert!(
            coedit::parse_ops_since(br#"{"rev":1}"#).is_err(),
            "no ops key"
        );
        assert!(coedit::parse_ops_since(b"not json").is_err());
        assert!(
            coedit::parse_ops_since(br#"[{"user_id":"a"}]"#).is_err(),
            "not an envelope"
        );
    }

    /// The fetch half of the loop: the GET is `ops?since=<watermark>`, the body parses,
    /// and a non-2xx is a sentence (the degrade contract), not a panic.
    #[test]
    fn the_catch_up_fetch_asks_for_ops_since_the_watermark() {
        let envelope = r#"{"version":1,"session_id":"s-1","user_id":"alice","revision":9,"timestamp":"t","op":"insert","at":{"kind":"text","para":0,"run":0,"char":0},"content":"z"}"#;
        crate::docclient::mock(move |_m, url, _b| {
            assert_eq!(url, "/sessions/s-1/ops?since=8", "the watermark is the since");
            Ok((200, format!(r#"{{"ops":[{envelope}],"rev":9}}"#).into_bytes()))
        });
        let batch = block_on_first_poll(coedit::fetch_ops_since("", "s-1", 8)).expect("fetched");
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].revision, 9);

        crate::docclient::mock(move |_m, _url, _b| {
            Ok((404, br#"{"error":"no such session"}"#.to_vec()))
        });
        let err = block_on_first_poll(coedit::fetch_ops_since("", "s-1", 8)).unwrap_err();
        assert!(err.contains("404"), "the status is in the sentence: {err}");
    }
}
