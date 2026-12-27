//! The plugins lifecycle ops keep a live selection (registered via
//! `mod plugin_selection_tests;`) — X5-WIRE: the AI plugins' panels act on the selection the
//! user brought (the translator translates it, the thesaurus looks its word up), so the
//! `plugin-open` apply must not silently swallow the selection the way a text-touching op
//! does.

#[cfg(test)]
use super::*;

/// The apply's page triple (the value is irrelevant to the selection rule; any sane geometry).
const GEOM: (&str, &str, f32) = ("A4", "portrait", 90.0);

/// Inject a one-paragraph document with the caret parked at the text's end; returns the
/// handle (off the app's live 1000.. range — the store is global across tests).
fn doc_with_text(handle: u32, text: &str) -> u32 {
    let doc = OoxmlDocument {
        format: OoxmlFormat::Unknown,
        version: "1.0".to_string(),
        content_types: Vec::new(),
        main_part: None,
        shared_strings: Vec::new(),
        part_count: 0,
        core_properties: Default::default(),
        relationships: Vec::new(),
        docx_body: Some(DocxBody {
            blocks: vec![DocxBlock::Paragraph(DocxParagraph {
                runs: vec![DocxRun {
                    text: text.to_string(),
                    ..Default::default()
                }],
                ..Default::default()
            })],
            ..Default::default()
        }),
        xlsx_workbook: None,
    };
    DOC_MODEL_STORE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .insert(handle, doc);
    set_cursor(
        handle,
        CursorPos {
            page: 0,
            para: 0,
            line: 0,
            char_idx: text.chars().count(),
            x: 0.0,
            y: 0.0,
        },
    );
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

/// `plugin-open` (and the whole plugins lifecycle: toggle/enable/disable) leaves the live
/// selection alone — the opened panel's action reads it.
#[test]
fn plugin_open_keeps_the_selection_the_panel_acts_on() {
    let h = doc_with_text(911001, "alpha beta gamma");
    set_selection_anchor(h, 0, 0);
    assert_eq!(get_selected_text(h).as_deref(), Ok("alpha beta gamma"));

    // The panel open (the ribbon button's op) — the selection survives.
    apply_structure_op_with_value(h, "plugin-open", "translator", GEOM.0, GEOM.1, GEOM.2)
        .expect("plugin-open");
    assert_eq!(
        get_selected_text(h).as_deref(),
        Ok("alpha beta gamma"),
        "opening a plugin panel must not swallow the selection"
    );

    // The lifecycle twins behave the same.
    set_selection_anchor(h, 0, 0);
    apply_structure_op_with_value(h, "plugin-toggle", "translator", GEOM.0, GEOM.1, GEOM.2)
        .expect("plugin-toggle");
    assert_eq!(get_selected_text(h).as_deref(), Ok("alpha beta gamma"));
    apply_structure_op_with_value(h, "plugin-toggle", "translator", GEOM.0, GEOM.1, GEOM.2)
        .expect("plugin-toggle back");
}

/// A TEXT-touching ranged op still consumes the selection (the rule this carve-out narrows).
#[test]
fn a_text_op_still_consumes_the_selection() {
    let h = doc_with_text(911002, "alpha beta gamma");
    set_selection_anchor(h, 0, 0); // anchor at the start, caret at the end: the whole line
    assert_eq!(get_selected_text(h).as_deref(), Ok("alpha beta gamma"));
    apply_structure_op_with_value(h, "change-case-upper", "", GEOM.0, GEOM.1, GEOM.2)
        .expect("change-case-upper");
    assert_eq!(
        get_selected_text(h).unwrap_or_default(),
        "",
        "a text op consumed the selection, exactly like before the carve-out"
    );
}
