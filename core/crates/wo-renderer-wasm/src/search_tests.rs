//! Text search + replace tests (DD-SEARCH). Registered via `mod search_tests;`.
//!
//! The indexing unit everywhere is the caret's: flat paragraph index + char offsets over the
//! paragraph's CONCATENATED run texts. `find_matches_counts_across_runs` proves that unit on
//! a 3-run paragraph before anything builds on it (fixture pattern of selection_undo_tests).
#[cfg(test)]
use super::*;

/// Body with one paragraph per text; each paragraph split into the given runs so the
/// concatenated-text indexing can be proven across run boundaries.
fn body_with_runs(runs_per_para: &[&[&str]]) -> DocxBody {
    let mut body = DocxBody::default();
    for runs in runs_per_para {
        body.blocks.push(DocxBlock::Paragraph(DocxParagraph {
            fields: Vec::new(),
            style_id: None,
            properties: DocxParagraphProperties::default(),
            runs: runs
                .iter()
                .map(|t| DocxRun {
                    text: t.to_string(),
                    ..Default::default()
                })
                .collect(),
            section_properties: None,
            raw_ppr: None,
            raw_flds: Vec::new(),
        }));
    }
    body
}

fn matches_of(body: &DocxBody, q: &str, case: bool, whole: bool) -> Vec<(usize, u32, u32)> {
    search::find_matches(body, q, case, whole)
        .into_iter()
        .map(|m| (m.para, m.start, m.end))
        .collect()
}

/// char_idx counts chars over the paragraph's CONCATENATED run texts: a 3-run paragraph
/// "the " + "cat and " + "the hat" is searched as one text, and a query spanning a run
/// boundary (" cat") is found at the concatenated offsets.
#[test]
fn find_matches_counts_across_runs() {
    let body = body_with_runs(&[&["the ", "cat and ", "the hat"]]);
    assert_eq!(
        matches_of(&body, "the", false, false),
        vec![(0, 0, 3), (0, 12, 15)],
        "'the' in the 3-run paragraph, concatenated char offsets"
    );
    assert_eq!(
        matches_of(&body, " cat", false, false),
        vec![(0, 3, 7)],
        "a query spanning the run1/run2 boundary lands on concatenated offsets"
    );
    assert_eq!(
        matches_of(&body, "cat and the", false, false),
        vec![(0, 4, 15)],
        "a query spanning TWO boundaries (run2 into run3)"
    );
    // non-overlapping, left-to-right
    let body = body_with_runs(&[&["aaaa"]]);
    assert_eq!(
        matches_of(&body, "aa", false, false),
        vec![(0, 0, 2), (0, 2, 4)]
    );
    // empty query never matches
    assert!(matches_of(&body, "", false, false).is_empty());
}

/// Case sensitivity and the whole-word rule (both neighbours non-alphanumeric).
#[test]
fn find_matches_respects_case_and_whole_words() {
    let body = body_with_runs(&[&["the theory The the"]]);
    assert_eq!(
        matches_of(&body, "the", true, false).len(),
        3,
        "lowercase only"
    );
    assert_eq!(
        matches_of(&body, "the", false, false).len(),
        4,
        "case-folded"
    );
    assert_eq!(
        matches_of(&body, "the", false, true),
        vec![(0, 0, 3), (0, 11, 14), (0, 15, 18)],
        "whole words: 'theory' (and the 'the' inside it) is excluded"
    );
    let body = body_with_runs(&[&["the-the"]]);
    assert_eq!(
        matches_of(&body, "the", false, true).len(),
        2,
        "'-' is not alphanumeric: both sides count as words"
    );
    let body = body_with_runs(&[&["（the）"]]);
    assert_eq!(
        matches_of(&body, "the", false, true).len(),
        1,
        "brackets are not alphanumeric either"
    );
}

/// select_range turns a match into the real engine selection (get_selected_text == the match).
#[test]
fn select_range_makes_the_match_the_selection() {
    let body = body_with_runs(&[&["the ", "cat and ", "the hat"]]);
    let handle = seed_model(body);
    set_cursor(
        handle,
        CursorPos {
            page: 0,
            para: 0,
            line: 0,
            char_idx: 0,
            x: 0.0,
            y: 0.0,
        },
    );
    select_range(handle, 0, 4, 15, "A4", "portrait", 72.0).expect("select_range");
    assert_eq!(get_selected_text(handle).unwrap(), "cat and the");
    // a second call moves the selection
    select_range(handle, 0, 0, 3, "A4", "portrait", 72.0).expect("select_range 2");
    assert_eq!(get_selected_text(handle).unwrap(), "the");
}

/// all=false replaces exactly the match that equals the current selection; anything else is
/// the honest Err — and neighbouring paragraphs are untouched.
#[test]
fn replace_one_replaces_only_the_selected_match() {
    let body = body_with_runs(&[&["the cat ", "and ", "the hat"], &["The end"]]);
    let handle = seed_model(body);
    let h = handle; // the same handle under its short name for the later calls
    set_cursor(handle, CursorPos::default());

    // no selection → the honest Err
    let e = replace_matches(
        handle, "the", "a", false, false, false, "A4", "portrait", 72.0,
    )
    .expect_err("no match selected without a selection");
    assert_eq!(e, "no match selected");

    // the selected match is replaced, and ONLY it
    select_range(handle, 0, 0, 3, "A4", "portrait", 72.0).expect("select the first 'the'");
    replace_matches(
        handle, "the", "a", false, false, false, "A4", "portrait", 72.0,
    )
    .expect("replace the selected match");
    assert_eq!(
        search::para_texts(&body_of(h)),
        ["a cat and the hat", "The end"],
        "one hit gone, the rest of the document untouched"
    );
    assert_eq!(
        get_selected_text(h).unwrap(),
        "",
        "caret collapsed past the replacement"
    );

    // undo puts the text back
    undo(h, "A4", "portrait", 72.0).expect("undo");
    assert_eq!(
        search::para_texts(&body_of(h)),
        ["the cat and the hat", "The end"]
    );

    // a selection that is NOT a match → Err, document unchanged ('The' ≠ 'the' here)
    select_range(h, 1, 0, 3, "A4", "portrait", 72.0).expect("select 'The'");
    let e = replace_matches(h, "the", "a", true, false, false, "A4", "portrait", 72.0)
        .expect_err("'The' is not 'the' case-sensitively");
    assert_eq!(e, "no match selected");
    assert_eq!(
        search::para_texts(&body_of(h)),
        ["the cat and the hat", "The end"]
    );
}

/// all=true rewrites every match and undoes in ONE step; a replacement containing the query
/// cannot loop (the search resumes past the inserted text).
#[test]
fn replace_all_rewrites_every_match_and_undoes_in_one_step() {
    let body = body_with_runs(&[&["the cat and ", "the hat"], &["The end"]]);
    let handle = seed_model(body);
    set_cursor(handle, CursorPos::default());

    replace_matches(
        handle, "the", "a", false, false, true, "A4", "portrait", 72.0,
    )
    .expect("replace all");
    assert_eq!(
        search::para_texts(&body_of(handle)),
        ["a cat and a hat", "a end"],
        "case-folded: all three hits gone"
    );

    // exactly ONE undo step: the first undo restores everything, the second has nothing.
    undo(handle, "A4", "portrait", 72.0).expect("undo");
    assert_eq!(
        search::para_texts(&body_of(handle)),
        ["the cat and the hat", "The end"]
    );
    let second = undo(handle, "A4", "portrait", 72.0).expect("undo again");
    assert_eq!(second, "{}", "one push_history per replace_matches call");

    // a replacement containing the query must not loop forever
    replace_matches(
        handle, "the", "the x", false, false, true, "A4", "portrait", 72.0,
    )
    .expect("self-containing replacement terminates");
    assert_eq!(
        search::para_texts(&body_of(handle)),
        ["the x cat and the x hat", "the x end"],
        "inserted text is never re-searched"
    );
}

/// Replacement never merges paragraphs: three stay three (and run formats survive).
#[test]
fn replace_all_keeps_paragraphs_intact() {
    let body = body_with_runs(&[&["the ", "cat"], &["and ", "the ", "hat"], &["The end"]]);
    let handle = seed_model(body);
    set_cursor(handle, CursorPos::default());
    replace_matches(
        handle, "the", "a", false, false, true, "A4", "portrait", 72.0,
    )
    .expect("replace all");
    let body = body_of(handle);
    assert_eq!(body.blocks.len(), 3, "three paragraphs in, three out");
    let texts: Vec<String> = search::para_texts(&body);
    assert_eq!(texts, ["a cat", "and a hat", "a end"]);
    let run_texts: Vec<&str> = match &body.blocks[1] {
        DocxBlock::Paragraph(p) => p.runs.iter().map(|r| r.text.as_str()).collect(),
        _ => panic!("paragraph 1 missing"),
    };
    assert_eq!(
        run_texts,
        ["and ", "a ", "hat"],
        "the run boundaries survive: replacement + kept tail share one run, the rest keep theirs"
    );
}

// ── shared helpers (same shape as selection_undo_tests) ─────────────────────────────────────

fn seed_model(body: DocxBody) -> u32 {
    let handle = next_doc_handle();
    let doc = OoxmlDocument {
        format: wo_ooxml::model::OoxmlFormat::Unknown,
        version: "1.0".to_string(),
        content_types: Vec::new(),
        main_part: None,
        shared_strings: Vec::new(),
        part_count: 0,
        core_properties: Default::default(),
        relationships: Vec::new(),
        docx_body: Some(body),
        xlsx_workbook: None,
    };
    DOC_MODEL_STORE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .insert(handle, doc);
    set_cursor(handle, CursorPos::default());
    SELECTION_STORE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .remove(&handle);
    HISTORY_STORE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .remove(&handle);
    handle
}

fn body_of(handle: u32) -> DocxBody {
    extract_body(handle).unwrap()
}
