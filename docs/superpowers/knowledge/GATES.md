# Gates — campaign knowledge (closer notes)

One short note per campaign closer: the gate result on the merged tree, the defect the
gate caught, the pattern that fixed it, the CI red it closes. The full ledger — every leg,
what was red and why, the honest limits — is `docs/knowledge/GATES.md`; the plan that
queued the campaign is `../plans/`.

## word-dom save-bridge (wo-dom-save-bridge) — WD-GATE

**Gate.** `bash apps/web/apps/word-dom/gate/accept.sh --all` on the merged tree
(leptos-port at 72d6f2c32): `ACCEPT --all: OK` — 22/22 flows, every check the manifests
name, none tolerated with `~`. fileio and roundtrip are green: the save-bridge regressed
no document-store or save path.

**The defects the gate caught (and the CI reds this closes).** The flows run
alphabetically and the gate stops at the first red; two runs found two, one defect class:
- run 1 read 21/22 at the `comments` flow — *"the new comment survives Save and reopening
  the downloaded document"*: the reopened document carried the fixture's two comments and the
  session's "Check this list." was gone;
- run 2 (comments fixed) read 21/22 at `track`, the last flow — *"the tracked changes
  survive Save and reopening the downloaded document"*: everything held but
  `settingsSwitch` — the saved `word/settings.xml` did not carry the `w:trackRevisions` the
  Review › Track changes switch had turned on.

The save-bridge (`word-dom` keeps the original upload as the save **carrier** and
`wo_ooxml::merge_package` merges the minimal package over it) let only `word/document.xml`
and the chart parts come from the edit; every other same-named carrier part rode
byte-for-byte — right for unmodeled parts, wrong for the parts the serializer writes from
the session's state. The carrier's two-comment `word/comments.xml` shadowed the edited
three-comment one, its switch-off `word/settings.xml` shadowed the edited switch-on one, and
the same shadow waited for `word/numbering.xml` (a list minted by `SetList` would never
reach a carrier that already carried a numbering part).

**The pattern.** The X-CHART3-WIRE merge pattern, hoisted by WD-BRIDGE into
`wo_ooxml::merge_package`, with its chart rule generalized: a MODEL-OWNED set
(`merge::is_model_owned_part` — comments, commentsExtended, numbering, settings,
`charts/chartN.xml`) where both packages carry the name and the edited bytes win; when the
model stops writing the part the carrier's stay, as for charts. Unmodeled parts and the
serializer's boilerplate (canned `styles.xml`, `core.xml`, page furniture) never replace the
carrier's. Proven by four unit tests in `wo-ooxml/src/merge_tests.rs` and two editor-path
regression tests in `word-dom/tests/model_roundtrip.rs`
(`a_comment_added_in_the_session_survives_the_save_bridge`,
`a_track_changes_switch_survives_the_save_bridge` — both RED on the base merge, GREEN with
it); `wo-ooxml` 150, `wo-ooxml-ops` 157, word-dom native `model_roundtrip` 6, `roundtrip`
4, `html_paste` 13.

**Changelog line** (the root `CHANGELOG.md` is outside the closer's file scope): *word-dom
save preserves unmodeled package parts via the original-carrier merge bridge
(`wo_ooxml::merge_package`, the X-CHART3-WIRE pattern hoisted); the carrier's modeled parts
(comments, numbering, settings, charts) no longer shadow the session's edits on save.*
