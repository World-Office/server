//! transform.rs — the concurrent-op position transform behind byte-identical convergence.
//!
//! THE DEFECT this module closes (#coa-same-position-diverges, measured by
//! gate/coedit-behav.cjs floor `concurrent-same-position`): two peers typing at the same
//! caret path publish the IDENTICAL path sequence over a fully serialized wire, yet their
//! models diverged. Each op's path is computed by its author against the author's OWN
//! view (own typed chars first at that path); a peer applying that path literally after
//! its own concurrent typing lands the text at the wrong spot — position-based ops are
//! order-dependent for same-position inserts, and each site applies its own ops at
//! generation, out of relay order.
//!
//! THE FIX: every op carries its author's per-user receive heads (`seen` — a small
//! vector stamp; the envelope flows verbatim through the service). A receiver transforms
//! an incoming op's positions against every op in ITS OWN history that is CONCURRENT
//! with the incoming one (neither saw the other — an exact vector-clock test on the
//! stamps). Concurrent same-position inserts are ordered by the deterministic comparator
//! `(author user id, revision)`, so both sites compute the SAME merged order regardless
//! of timing; causally ordered pairs are never transformed (the later op's path already
//! accounts for the earlier one). This is the classical OT contract (transform
//! concurrent pairs, never causal ones) with vector stamps for the missing causal
//! metadata.
//!
//! The math is pure (Values in, Values out) so the host tests below can run a two-site
//! simulation — randomized interleavings, byte-identical assertions — without an engine.
//! The real wiring: [`crate::coedit::CoEdit`] keeps the history (own ops stamped at ship
//! in `CoEdit::note_local_op`, applied remotes recorded by the app) and hands remotes
//! through [`TransformLog::transform_remote`] before the engine's `apply_op`.

use serde_json::Value;
use std::collections::BTreeMap;

/// Per-user receive heads at op generation: `seen[user]` = how many of `user`'s ops the
/// author had received when the op was generated. The causal stamp of the op.
pub type Seen = BTreeMap<String, u64>;

/// Had `author`'s op number `rev` been received when this stamp was taken?
fn covers(seen: &Seen, author: &str, rev: u64) -> bool {
    seen.get(author).copied().unwrap_or(0) >= rev
}

/// The deterministic merge key of an op: `(author user id, revision)` — revisions are
/// per-user generation counters, so the pair orders every op totally and identically at
/// every site.
fn op_key(author: &str, rev: u64) -> (String, u64) {
    (author.to_string(), rev)
}

/// Does `a` merge before `b`? Same-position concurrent inserts land in this order at
/// EVERY site — the tie-break that makes the wire interleaving irrelevant.
fn merges_before(a: (&str, u64), b: (&str, u64)) -> bool {
    op_key(a.0, a.1) < op_key(b.0, b.1)
}

/// Inverse of [`merges_before`] (readable at the caret call site).
fn merges_after(a: (&str, u64), b: (&str, u64)) -> bool {
    op_key(a.0, a.1) > op_key(b.0, b.1)
}

/// One op in a client's transform history: what was applied here, with its stamps and
/// its CURRENT form (own ops: the shipped form; remotes: the transformed form — the form
/// that actually produced this document).
#[derive(Debug, Clone)]
pub struct HistOp {
    /// Author (self for locally generated ops).
    pub author: String,
    /// Per-user generation number (the envelope `revision`).
    pub rev: u64,
    /// The author's receive heads at generation.
    pub seen: Seen,
    /// The op payload in this site's current coordinate space.
    pub op: Value,
    /// Does the op move text positions (`insert`/`delete`)? Formatting and unknown ops
    /// never shift a concurrent op's positions.
    pub moves: bool,
}

impl HistOp {
    /// `self` (as applied here) and the incoming op `(author, rev, seen)` are
    /// concurrent: neither op's author had received the other when it was generated.
    /// Causally ordered pairs are NEVER transformed — the later path already accounts
    /// for the earlier op.
    fn concurrent_with(&self, author: &str, rev: u64, seen: &Seen) -> bool {
        !(covers(&self.seen, author, rev) || covers(seen, &self.author, self.rev))
    }
}

/// The (para, char) of a text path Value, if it is one.
pub fn text_at(path: &Value) -> Option<(u64, u64)> {
    if path.get("kind").and_then(|k| k.as_str()) != Some("text") {
        return None;
    }
    let para = path.get("para")?.as_u64()?;
    let char = path.get("char")?.as_u64()?;
    Some((para, char))
}

/// Where a history op's text effect sits: `(para, lo, hi, len)` — `hi == lo` for an
/// insert (`len` chars go IN at that spot), `hi > lo` for a delete (those chars go
/// away). `None` when the op does not move text (`format`, unknown ops, non-text paths).
fn text_span(op: &Value) -> Option<(u64, u64, u64, usize)> {
    let kind = op.get("op").and_then(|k| k.as_str())?;
    match kind {
        "insert" => {
            let (para, char) = text_at(op.get("at")?)?;
            let len = op.get("content")?.as_str()?.chars().count();
            Some((para, char, char, len))
        }
        "delete" => {
            let range = op.get("range")?;
            let (para, lo) = text_at(range.get("start")?)?;
            let (_, hi) = text_at(range.get("end")?)?;
            Some((para, lo, hi.max(lo), 0))
        }
        // format/move/replace/anything else: no text movement.
        _ => None,
    }
}

/// Shift one position (in `para`) for a concurrent INSERT of `len` chars at
/// `(o_para, o_char)`. `other_first`: the OTHER op merges before THIS one (comparator) —
/// its length pushes this position right.
fn shift_pos(pos_para: u64, pos_char: u64, o_para: u64, o_char: u64, o_len: usize, other_first: bool) -> u64 {
    if pos_para != o_para {
        return pos_char;
    }
    if o_char < pos_char || (o_char == pos_char && other_first) {
        pos_char + o_len as u64
    } else {
        pos_char
    }
}

/// Shift one position for a concurrent DELETE of `[o_lo, o_hi)` in the same para:
/// positions after the deleted span move left by its length; a position inside the span
/// clamps to its start (the text it pointed at is gone).
fn shift_pos_over_delete(pos_para: u64, pos_char: u64, o_para: u64, o_lo: u64, o_hi: u64) -> u64 {
    if pos_para != o_para {
        return pos_char;
    }
    let removed_before = o_hi.min(pos_char).saturating_sub(o_lo);
    pos_char.saturating_sub(removed_before)
}

/// Rebase one position against an op just APPLIED to the document (insert): the
/// applied text lands at/before any position at or after its insertion point, so
/// `==` shifts here — unlike [`shift_pos`], whose tie is the merge comparator's call.
/// This is plain document bookkeeping: the applied op's position already encodes the
/// comparator's decision; these spans only track where text now sits.
fn rebase_pos(pos_para: u64, pos_char: u64, a_para: u64, a_lo: u64, a_len: usize) -> u64 {
    if pos_para != a_para {
        return pos_char;
    }
    if a_lo <= pos_char {
        pos_char + a_len as u64
    } else {
        pos_char
    }
}

/// Rebase the POSITIONS of one stored history op against an applied op (insert or
/// delete). Keeps every entry's span equal to where its text sits in the CURRENT
/// document — the invariant `transform_remote` accumulates against.
fn rebase_positions(op: &mut Value, a_para: u64, a_lo: u64, a_hi: u64, a_len: usize) {
    let Some(kind) = op.get("op").and_then(|k| k.as_str()).map(str::to_string) else {
        return;
    };
    match kind.as_str() {
        "insert" => {
            let Some(at) = op.get_mut("at") else { return };
            let Some((para, char)) = text_at(at) else { return };
            let new_char = if a_len > 0 {
                rebase_pos(para, char, a_para, a_lo, a_len)
            } else {
                shift_pos_over_delete(para, char, a_para, a_lo, a_hi)
            };
            if let Some(obj) = at.as_object_mut() {
                obj.insert("char".to_string(), Value::from(new_char));
            }
        }
        "delete" | "format" => {
            let Some(range) = op.get_mut("range") else { return };
            let Some((spara, slo)) = range.get("start").and_then(text_at) else { return };
            let Some((epara, ehi)) = range.get("end").and_then(text_at) else { return };
            let new_lo = if a_len > 0 {
                rebase_pos(spara, slo, a_para, a_lo, a_len)
            } else {
                shift_pos_over_delete(spara, slo, a_para, a_lo, a_hi)
            };
            let new_hi = if a_len > 0 {
                rebase_pos(epara, ehi, a_para, a_lo, a_len)
            } else {
                shift_pos_over_delete(epara, ehi, a_para, a_lo, a_hi)
            };
            for (which, v) in [("start", new_lo), ("end", new_hi.max(new_lo))] {
                if let Some(obj) = range.get_mut(which).and_then(|sl| sl.as_object_mut()) {
                    obj.insert("char".to_string(), Value::from(v));
                }
            }
        }
        _ => {}
    }
}

/// Transform the POSITIONS of one ModelOp Json against a concurrent history op.
/// `incoming` is the incoming op's merge key (used only for the insert-insert tie).
fn transform_positions(op: &mut Value, against: &HistOp, incoming_key: (&str, u64)) {
    let Some((o_para, o_lo, o_hi, o_len)) = text_span(&against.op) else {
        return;
    };
    let other_first = merges_before((against.author.as_str(), against.rev), incoming_key);
    let Some(kind) = op.get("op").and_then(|k| k.as_str()).map(str::to_string) else {
        return;
    };
    match kind.as_str() {
        "insert" => {
            let Some(at) = op.get_mut("at") else { return };
            let Some((para, char)) = text_at(at) else { return };
            let new_char = if o_len > 0 {
                shift_pos(para, char, o_para, o_lo, o_len, other_first)
            } else {
                shift_pos_over_delete(para, char, o_para, o_lo, o_hi)
            };
            if let Some(obj) = at.as_object_mut() {
                obj.insert("char".to_string(), Value::from(new_char));
            }
        }
        "delete" | "format" => {
            let Some(range) = op.get_mut("range") else { return };
            let Some(start_char) = range.get("start").and_then(text_at) else { return };
            let Some(end_char) = range.get("end").and_then(text_at) else { return };
            let (spara, slo) = start_char;
            let (_, ehi) = end_char;
            let (new_lo, new_hi) = if o_len > 0 {
                // A concurrent insert INSIDE a deleted/formatted range extends it (the
                // delete wins over concurrently typed text — deterministic on both
                // sites, unlike a range split which this op grammar cannot express).
                let extend_inside = slo < o_lo && o_lo < ehi;
                let lo = shift_pos(spara, slo, o_para, o_lo, o_len, other_first);
                let hi = if extend_inside {
                    ehi + o_len as u64
                } else {
                    shift_pos(spara, ehi, o_para, o_lo, o_len, other_first)
                };
                (lo, hi.max(lo))
            } else {
                (
                    shift_pos_over_delete(spara, slo, o_para, o_lo, o_hi),
                    shift_pos_over_delete(spara, ehi, o_para, o_lo, o_hi),
                )
            };
            for (which, v) in [("start", new_lo), ("end", new_hi)] {
                if let Some(obj) = range.get_mut(which).and_then(|s| s.as_object_mut()) {
                    obj.insert("char".to_string(), Value::from(v));
                }
            }
        }
        _ => {}
    }
}

/// A site's transform history + the transform entry point. Lives in the client state
/// machine so own ops are stamped at ship and remotes transform against everything this
/// site has applied.
#[derive(Debug, Clone, Default)]
pub struct TransformLog {
    history: Vec<HistOp>,
}

/// History cap: old entries are causally behind any live peer's stamps (the concurrency
/// check skips them anyway), so a cap costs nothing but memory. Generous — a long
/// session's text ops.
const HISTORY_CAP: usize = 4096;

impl TransformLog {
    pub fn new() -> Self {
        Self::default()
    }

    /// A locally generated op joins the history (the shipped form, with the stamp the
    /// envelope carries). The op is already applied to the document — every stored
    /// entry is rebased against it first, so all spans stay current-document.
    pub fn note_own(&mut self, author: &str, rev: u64, seen: Seen, op: Value) {
        self.rebase_all(&op);
        self.push(HistOp {
            author: author.to_string(),
            rev,
            seen,
            moves: text_span(&op).is_some(),
            op,
        });
    }

    /// An applied remote op joins the history in its TRANSFORMED form (the form that
    /// produced this document — later transforms chain against it). Every stored entry
    /// is rebased against the applied form first, so all spans stay current-document.
    pub fn note_remote_applied(&mut self, author: &str, rev: u64, seen: Seen, op: Value) {
        self.rebase_all(&op);
        self.push(HistOp {
            author: author.to_string(),
            rev,
            seen,
            moves: text_span(&op).is_some(),
            op,
        });
    }

    /// Rebase every stored entry against an op that was just applied to the document.
    fn rebase_all(&mut self, applied: &Value) {
        let Some((a_para, a_lo, a_hi, a_len)) = text_span(applied) else {
            return;
        };
        for entry in &mut self.history {
            rebase_positions(&mut entry.op, a_para, a_lo, a_hi, a_len);
        }
    }

    fn push(&mut self, entry: HistOp) {
        self.history.push(entry);
        if self.history.len() > HISTORY_CAP {
            let excess = self.history.len() - HISTORY_CAP;
            self.history.drain(0..excess);
        }
    }

    /// History depth (diagnostics/tests).
    pub fn history_len(&self) -> usize {
        self.history.len()
    }

    /// Transform one incoming remote op's positions against every history entry
    /// CONCURRENT with it (chained, in application order, against each entry's current
    /// form). Causally ordered entries are skipped — their effect is already in the
    /// incoming path. The result is what the engine's `apply_op` should receive.
    pub fn transform_remote(&self, author: &str, rev: u64, seen: &Seen, op: &Value) -> Value {
        let mut transformed = op.clone();
        for entry in &self.history {
            if !entry.moves || !entry.concurrent_with(author, rev, seen) {
                continue;
            }
            transform_positions(&mut transformed, entry, (author, rev));
        }
        transformed
    }

    /// Whether the LOCAL user's next op merges AFTER the remote op `(author, rev)` —
    /// the comparator answer the engine's caret needs when a remote insert lands
    /// exactly ON the caret (`(self, next_gen)` vs the remote key).
    pub fn self_merges_after(&self, self_user: &str, self_next_rev: u64, author: &str, rev: u64) -> bool {
        merges_after((self_user, self_next_rev), (author, rev))
    }
}

// ---------------------------------------------------------------------------
// Tests — the transform contract, then the two-site convergence simulation
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn seen_of(pairs: &[(&str, u64)]) -> Seen {
        pairs.iter().map(|(u, r)| (u.to_string(), *r)).collect()
    }

    fn insert_op(para: u64, char: u64, text: &str) -> Value {
        json!({"op": "insert", "at": {"kind": "text", "para": para, "run": 0, "char": char}, "content": text})
    }

    fn delete_op(para: u64, lo: u64, hi: u64) -> Value {
        json!({"op": "delete", "range": {"start": {"kind": "text", "para": para, "run": 0, "char": lo}, "end": {"kind": "text", "para": para, "run": 0, "char": hi}}})
    }

    /// Apply an insert Value to a plain string (paragraph-flat projection, like
    /// converge.rs's ConvergeText).
    fn apply_insert(doc: &mut String, op: &Value) {
        let char = op["at"]["char"].as_u64().unwrap_or(0) as usize;
        let text = op["content"].as_str().unwrap_or("");
        let char = char.min(doc.chars().count());
        let idx = doc
            .char_indices()
            .nth(char)
            .map(|(i, _)| i)
            .unwrap_or(doc.len());
        doc.insert_str(idx, text);
    }

    fn apply_delete(doc: &mut String, op: &Value) {
        let lo = op["range"]["start"]["char"].as_u64().unwrap_or(0) as usize;
        let hi = op["range"]["end"]["char"].as_u64().unwrap_or(0) as usize;
        let len = doc.chars().count();
        let lo = lo.min(len);
        let hi = hi.clamp(lo, len);
        let start = doc
            .char_indices()
            .nth(lo)
            .map(|(i, _)| i)
            .unwrap_or(doc.len());
        let end = doc
            .char_indices()
            .nth(hi)
            .map(|(i, _)| i)
            .unwrap_or(doc.len());
        doc.replace_range(start..end, "");
    }

    fn apply_op(doc: &mut String, op: &Value) {
        match op.get("op").and_then(|k| k.as_str()) {
            Some("insert") => apply_insert(doc, op),
            Some("delete") => apply_delete(doc, op),
            _ => {}
        }
    }

    #[test]
    fn causal_pairs_are_never_transformed() {
        let mut log = TransformLog::new();
        // Own op rev 1, generated having seen nothing.
        log.note_own("me", 1, Seen::new(), insert_op(0, 4, "A"));
        // A remote that SAW my rev 1 (its stamp covers it) is causally after it —
        // its path must pass through untouched.
        let remote = insert_op(0, 5, "B");
        let seen = seen_of(&[("me", 1)]);
        let t = log.transform_remote("peer", 1, &seen, &remote);
        assert_eq!(t, remote, "causally-after op: no transform");
    }

    #[test]
    fn concurrent_same_position_orders_by_author_key() {
        let mut log = TransformLog::new();
        // "me" < "peer" lexicographically → my op merges first; the peer's concurrent
        // insert at the same spot shifts past my length.
        log.note_own("me", 1, Seen::new(), insert_op(0, 4, "AA"));
        let seen = Seen::new();
        let t = log.transform_remote("peer", 1, &seen, &insert_op(0, 4, "B"));
        assert_eq!(t["at"]["char"], 6, "peer merges after me: shifted by my length");
        // The mirror image: the same pair from the peer's side keeps my op in place —
        // both sites converge on [AA][B].
        let mut peer_log = TransformLog::new();
        peer_log.note_own("peer", 1, Seen::new(), insert_op(0, 4, "B"));
        let t2 = peer_log.transform_remote("me", 1, &Seen::new(), &insert_op(0, 4, "AA"));
        assert_eq!(t2["at"]["char"], 4, "I merge first: my path stays");
    }

    #[test]
    fn concurrent_insert_shifts_only_same_para() {
        let mut log = TransformLog::new();
        log.note_own("me", 1, Seen::new(), insert_op(0, 10, "X"));
        // ("me",1) < ("peer",1): my X merges first everywhere.
        let t = log.transform_remote("peer", 1, &Seen::new(), &insert_op(0, 4, "YY"));
        assert_eq!(t["at"]["char"], 4, "peer typed before my spot: their op unaffected");
        let t2 = log.transform_remote("peer", 1, &Seen::new(), &insert_op(0, 12, "YY"));
        assert_eq!(t2["at"]["char"], 13, "peer typed after my spot: my X pushes them right");
        let t3 = log.transform_remote("peer", 1, &Seen::new(), &insert_op(1, 0, "YY"));
        assert_eq!(t3["at"]["char"], 0, "another paragraph: untouched");
    }

    #[test]
    fn concurrent_delete_shifts_and_clamps() {
        let mut log = TransformLog::new();
        // A concurrent delete of [4, 8) — my insert at 12 moves left by 4.
        log.note_own("peer", 1, Seen::new(), delete_op(0, 4, 8));
        let t = log.transform_remote("me", 1, &Seen::new(), &insert_op(0, 12, "Z"));
        assert_eq!(t["at"]["char"], 8);
        // My insert INSIDE their deleted range clamps to the deletion point.
        let t2 = log.transform_remote("me", 2, &Seen::new(), &insert_op(0, 6, "Z"));
        assert_eq!(t2["at"]["char"], 4);
    }

    #[test]
    fn format_positions_follow_the_text() {
        let mut log = TransformLog::new();
        log.note_own("peer", 1, Seen::new(), insert_op(0, 2, "hi"));
        let fmt = json!({"op": "format", "range": {"start": {"kind": "text", "para": 0, "run": 0, "char": 5}, "end": {"kind": "text", "para": 0, "run": 0, "char": 9}}, "attrs": {"bold": true}});
        let t = log.transform_remote("me", 1, &Seen::new(), &fmt);
        assert_eq!(t["range"]["start"]["char"], 7);
        assert_eq!(t["range"]["end"]["char"], 11);
    }

    // ── The two-site simulation: random interleavings must converge byte-identically ──

    /// One simulated editor. Faithful to the real client: own ops are applied at
    /// generation with the caret as their path and stamp their author's heads; received
    /// envelopes carry the author's heads; per-user receive heads advance on receipt —
    /// exactly `CoEdit` + `TransformLog` + the engine caret rule.
    struct Site {
        user: String,
        doc: String,
        caret: usize,
        gen_no: u64,
        heads: Seen,
        log: TransformLog,
        typed: String,
        trace: Vec<String>,
    }

    impl Site {
        fn new(user: &str) -> Self {
            Self {
                user: user.to_string(),
                doc: "abcd".to_string(),
                caret: 4,
                gen_no: 0,
                heads: Seen::new(),
                log: TransformLog::new(),
                typed: String::new(),
                trace: Vec::new(),
            }
        }

        /// A local keystroke: insert at the caret, stamp (heads include the op's own
        /// slot — `CoEdit::note_local_op` takes the receipt at ship), ship.
        fn type_char(&mut self, c: char) -> (String, u64, Seen, Value) {
            self.gen_no += 1;
            self.heads.insert(self.user.clone(), self.gen_no);
            let shipped = insert_op(0, self.caret as u64, &c.to_string());
            self.trace.push(format!("TYPE {} rev{} at {} heads{:?}", self.user, self.gen_no, self.caret, self.heads));
            self.log
                .note_own(&self.user, self.gen_no, self.heads.clone(), shipped.clone());
            apply_insert(&mut self.doc, &shipped);
            self.caret += 1;
            self.typed.push(c);
            (self.user.clone(), self.gen_no, self.heads.clone(), shipped)
        }

        /// Receive one envelope (author's echo included): transform, apply, move the
        /// caret by the engine rule, record + advance the received heads.
        fn receive(&mut self, author: &str, rev: u64, seen: &Seen, op: &Value) {
            let transformed = self.log.transform_remote(author, rev, seen, op);
            let (para, pos) = text_at(transformed.get("at").unwrap_or(&Value::Null))
                .unwrap_or((0, 0));
            let orig = text_at(op.get("at").unwrap_or(&Value::Null)).unwrap_or((0, 0));
            self.trace.push(format!("RECV {} rev{} ship@{} -> at {} (heads-before {:?})", author, rev, orig.1, pos, self.heads));
            let len = transformed["content"].as_str().unwrap_or("").chars().count();
            apply_op(&mut self.doc, &transformed);
            if para == 0 && len > 0 {
                // The engine caret rule for an insert: shift when it lands before the
                // caret; AT the caret, shift iff the local user's NEXT op merges after
                // the remote one (the same comparator the op transforms use).
                let after = self
                    .log
                    .self_merges_after(&self.user, self.gen_no + 1, author, rev);
                if pos < self.caret as u64 || (pos == self.caret as u64 && after) {
                    self.caret += len;
                }
            }
            self.log
                .note_remote_applied(author, rev, seen.clone(), transformed);
            let slot = self.heads.entry(author.to_string()).or_insert(0);
            *slot = (*slot).max(rev);
        }
    }

    /// A tiny deterministic PRNG (xorshift64) — no deps, reproducible seeds.
    struct Rng(u64);
    impl Rng {
        fn new(seed: u64) -> Self {
            Self(seed | 1)
        }
        fn below(&mut self, n: u64) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x % n
        }
    }

    /// Drive two sites: each types its share of a marker; a relay records ship order and
    /// delivers each site its frames IN SHIP ORDER with arbitrary (randomized) lag —
    /// every schedule the serialized transport can produce. Both sites must converge
    /// byte-identically, preserve each site's typed sequence exactly once, and keep the
    /// shared base text.
    fn simulate(seed: u64, a_chars: usize, b_chars: usize) {
        let mut rng = Rng::new(seed);
        let mut a = Site::new("alice");
        let mut b = Site::new("bob");
        let marker_a = "AbCdEfGhIjKlMnOpQrStUvWxYz0123456789";
        let marker_b = "ZyXwVuTsRqPoNmLkJiHgFeDcBa9876543210";
        let mut a_left = a_chars;
        let mut b_left = b_chars;
        let mut wire: Vec<(String, u64, Seen, Value)> = Vec::new();
        let (mut cur_a, mut cur_b) = (0usize, 0usize);

        loop {
            let typed_out = a_left == 0 && b_left == 0;
            let drained = cur_a >= wire.len() && cur_b >= wire.len();
            if typed_out && drained {
                break;
            }
            match rng.below(4) {
                0 if a_left > 0 => {
                    let c = marker_a[(a_chars - a_left) % marker_a.len()..]
                        .chars()
                        .next()
                        .unwrap();
                    wire.push(a.type_char(c));
                    a_left -= 1;
                }
                1 if b_left > 0 => {
                    let c = marker_b[(b_chars - b_left) % marker_b.len()..]
                        .chars()
                        .next()
                        .unwrap();
                    wire.push(b.type_char(c));
                    b_left -= 1;
                }
                2 if cur_a < wire.len() => {
                    let (u, r, s, o) = wire[cur_a].clone();
                    if u != a.user {
                        a.receive(&u, r, &s, &o); // self-echo filtered, like handle_message
                    }
                    cur_a += 1;
                }
                3 if cur_b < wire.len() => {
                    let (u, r, s, o) = wire[cur_b].clone();
                    if u != b.user {
                        b.receive(&u, r, &s, &o); // self-echo filtered, like handle_message
                    }
                    cur_b += 1;
                }
                _ => {}
            }
        }

        assert_eq!(a.doc, b.doc, "seed {seed}: sites diverged\nALICE:\n{}\nBOB:\n{}", a.trace.join("\n"), b.trace.join("\n"));
        // The shared base survives and every site's typing survives exactly once, in
        // order (length check catches loss/duplication; the ordered-find check catches
        // reordering within a site's own stream).
        assert_eq!(
            a.doc.chars().count(),
            4 + a_chars + b_chars,
            "seed {seed}: doc length wrong (loss or duplication)"
        );
        for site in [&a, &b] {
            let mut rest: Vec<char> = site.doc.chars().skip(4).collect();
            for expect in site.typed.chars() {
                let hit = rest.iter().position(|c| *c == expect).expect("typed char missing");
                rest.drain(..hit + 1);
            }
        }
    }

    #[test]
    fn two_sites_converge_over_random_interleavings() {
        for seed in 1..=300u64 {
            simulate(seed, 10, 10);
        }
    }

    #[test]
    fn two_sites_converge_with_uneven_runs() {
        // Long bursts on one side while the other lags, tiny runs, and identical
        // same-position starts — the suite's shape and its neighbors.
        for seed in 1..=40u64 {
            simulate(seed, 15, 15);
            simulate(seed + 100, 15, 2);
            simulate(seed + 200, 1, 15);
            simulate(seed + 300, 30, 30);
        }
    }
}
