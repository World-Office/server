//! Notes (`ribbon::ops`): `insertFootnote` and `insertEndnote` (References ▸ Footnotes).
//!
//! Both run the notes family's engine op at once — Word's own rule (Ctrl+Alt+F inserts, no
//! dialog): `insert-footnote` lands a reference run at the caret (right after the selected
//! text when there is one) and the note itself in `word/footnotes.xml`; `insert-endnote` lands
//! the reference mark. The status names the number the reference took, read back from the
//! engine's model (`Doc::model`) at the caret. Neither ribbon button carries a value; a valued
//! `insertFootnote` dispatch (a future dialog, a test) is the note's text.
//!
//! The two are not the same kind of thing, and the status says so: a footnote is the whole
//! OOXML of it (reference + part), while an endnote is a DISPLAY mark only — the engine has no
//! endnotes part and no `endnoteReference` run (its `insert-endnote` refuses a note text rather
//! than drop it). The disclosure is the command's [`HONEST_ERRS`] entry, carried by its `ok`
//! status the way `lang.rs` carries its display-value wording. Viewing mode refuses both, like
//! every edit.
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &["insertFootnote", "insertEndnote"];

/// (command, honest gap). `lib.rs` prefixes `"<command> failed — "`, so a gap must NOT start with
/// the command name and must not claim ` ok ` (asserted below — ADR-F4). For `insertEndnote` the
/// gap is the disclosure its `ok` status carries: the mark is real, the note part is not.
const HONEST_ERRS: &[(&str, &str)] = &[(
    "insertEndnote",
    "a display mark only — the engine has no endnotes part",
)];

/// The gap for `command`, if it is ours and still open.
pub fn honest_err(command: &str) -> Option<&'static str> {
    HONEST_ERRS
        .iter()
        .find(|(c, _)| *c == command)
        .map(|(_, gap)| *gap)
}

pub fn exec(cmd: &Cmd, ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }
    Some(match cmd.command {
        "insertFootnote" => insert(
            ui,
            "insertFootnote",
            "insert-footnote",
            cmd.value.as_deref(),
        ),
        "insertEndnote" => insert(ui, "insertEndnote", "insert-endnote", cmd.value.as_deref()),
        // A name in OWNED without an arm would silently fall through — never a fake success,
        // never `None` (which would steal the command from no one).
        command => Err(format!("internal: `{command}` is owned but not dispatched")),
    })
}

/// Is this command name ours? (`Cmd.id` is irrelevant — see the module docs.)
fn owns(command: &str) -> bool {
    OWNED.contains(&command)
}

/// Run the engine op and say what landed: the number is the reference's own text, read from
/// the model right past the caret. Unknown (no caret, a model that will not parse) is no
/// number — the layout refresh IS the change, the status only names it.
fn insert(
    ui: &Ui,
    command: &'static str,
    op: &'static str,
    value: Option<&str>,
) -> Result<String, String> {
    if !crate::is_edit_mode() {
        return Err("the document is in Viewing mode".into());
    }
    let layout = ui.doc().structure_value(op, value.unwrap_or(""))?;
    let number = mark_at_caret(ui).map_or_else(String::new, |run| {
        run.get("text")
            .and_then(|t| t.as_str())
            .unwrap_or("")
            .to_string()
    });
    let status = match command {
        "insertFootnote" => format!(
            "insertFootnote ok (footnote {number} — reference in the text, note in word/footnotes.xml)"
        ),
        _ => format!(
            "insertEndnote ok (endnote {number} — {})",
            honest_err("insertEndnote").unwrap_or_default()
        ),
    };
    land(ui, &layout, status)
}

/// Land a successful op: the view refresh and the keyboard back in the editor — the last thing
/// every successful handler does (the comments module's pattern). Browser only: under
/// `cargo test` there is no DOM to focus (js-sys panics off-wasm), so the host twin returns the
/// status as is — the engine call and its layout JSON are identical, and those are what the
/// host tests exercise.
#[cfg(target_arch = "wasm32")]
fn land(ui: &Ui, layout: &str, status: String) -> Result<String, String> {
    ui.refresh(layout);
    crate::editor::focus_input();
    Ok(status)
}

/// Host twin of [`land`]: no view to repaint, no input to focus.
#[cfg(not(target_arch = "wasm32"))]
fn land(_ui: &Ui, _layout: &str, status: String) -> Result<String, String> {
    Ok(status)
}

/// The run the caret sits right after — the reference an op just put there — from the model
/// (`DocxBody` as JSON) in the engine's flat-paragraph order: body paragraphs and table-cell
/// paragraphs (row-major), exactly `flat_paragraphs`.
fn mark_at_caret(ui: &Ui) -> Option<serde_json::Value> {
    let caret: serde_json::Value =
        serde_json::from_str(&wo_renderer_wasm::get_cursor_position(ui.doc)).ok()?;
    let (para, char_idx) = (
        caret.get("para")?.as_u64()?,
        caret.get("charIdx")?.as_u64()?,
    );
    let model: serde_json::Value = serde_json::from_str(&ui.doc().model().ok()?).ok()?;
    let mut flat = 0u64;
    for block in model.get("blocks")?.as_array()? {
        let paragraphs: Vec<&serde_json::Value> = match block.get("kind")?.as_str()? {
            "paragraph" => vec![block],
            "table" => block
                .get("rows")?
                .as_array()?
                .iter()
                .flat_map(|row| {
                    row.get("cells")
                        .and_then(|c| c.as_array())
                        .into_iter()
                        .flatten()
                })
                .flat_map(|cell| {
                    cell.get("paragraphs")
                        .and_then(|p| p.as_array())
                        .into_iter()
                        .flatten()
                })
                .collect(),
            _ => continue,
        };
        for p in paragraphs {
            if flat == para {
                let mut end = 0u64;
                for run in p.get("runs")?.as_array()? {
                    end += run
                        .get("text")
                        .and_then(|t| t.as_str())
                        .unwrap_or("")
                        .chars()
                        .count() as u64;
                    if end == char_idx {
                        return Some(run.clone());
                    }
                }
                return None;
            }
            flat += 1;
        }
    }
    None
}

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    let _ = &ui;
    view! { <div class="ops-panel" id="ops-notes"></div> }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd(command: &'static str, value: Option<&'static str>) -> Cmd {
        Cmd {
            id: "x",
            command,
            value: value.map(Into::into),
        }
    }

    /// Every owned command has its honest arm (ADR-F4): never the command name, never a fake `ok`.
    #[test]
    fn status_texts_are_honest() {
        for (command, msg) in HONEST_ERRS.iter().copied() {
            assert!(!msg.starts_with(command), "{command}: {msg:?}");
            assert!(!msg.contains(" ok "), "{command}: {msg:?}");
        }
        assert!(exec(&cmd("bold", None), &ui()).is_none());
    }

    /// The binding the ribbon goes through: a footnote is the reference run plus the part and
    /// typing continues after it; an endnote is the display mark, its disclosure in the status,
    /// and the part untouched; a valued footnote is the note's text; a valued endnote is refused
    /// by the engine and passed through as the honest reason.
    #[test]
    fn the_binding_inserts_a_footnote_and_an_endnote() {
        let ui = ui();
        ui.doc().insert_text("abc def").expect("type");
        ui.doc().key("Home", false, false).expect("home");
        for _ in 0..3 {
            ui.doc().key("ArrowRight", false, false).expect("right");
        }
        assert_eq!(
            exec(&cmd("insertFootnote", None), &ui),
            Some(Ok(
                "insertFootnote ok (footnote 1 — reference in the text, note in word/footnotes.xml)".into()
            ))
        );
        let model = model_of(&ui);
        let runs = runs_of(&model, 0);
        assert_eq!(runs[1]["text"], "abc", "{runs:?}");
        assert_eq!(runs[2]["text"], "1", "the reference, after \"abc\"");
        assert_eq!(runs[2]["footnote_rid"], "1");
        assert_eq!(runs[2]["vertical_alignment"], "Superscript");
        assert_eq!(runs[3]["text"], " def");
        let part = model["footnotes_raw"]
            .as_str()
            .expect("the part is written");
        assert!(part.contains("<w:footnote w:id=\"1\">"), "{part}");
        assert!(part.contains("<w:footnoteRef/>"), "{part}");
        assert!(part.contains("w:type=\"separator\""), "{part}");
        // The caret is past the reference: typing continues after it.
        ui.doc().insert_text("X").expect("type");
        assert_eq!(text_of(&model_of(&ui), 0), "abc1X def");
        // The endnote: the mark at the caret, the disclosure in the status, no part change.
        assert_eq!(
            exec(&cmd("insertEndnote", None), &ui),
            Some(Ok(
                "insertEndnote ok (endnote i — a display mark only — the engine has no endnotes part)".into()
            ))
        );
        let model = model_of(&ui);
        let runs = runs_of(&model, 0);
        // The mark sits at the caret — after the typed X, before " def".
        let mark = &runs[4];
        assert_eq!(mark["text"], "i", "{mark}");
        assert_eq!(mark["vertical_alignment"], "Superscript");
        assert!(mark["footnote_rid"].is_null(), "{mark}");
        assert!(
            mark["raw_rpr"]
                .as_str()
                .unwrap_or("")
                .contains("EndnoteReference"),
            "{}",
            mark["raw_rpr"]
        );
        assert_eq!(
            model["footnotes_raw"]
                .as_str()
                .unwrap()
                .matches("<w:footnote w:id=")
                .count(),
            1,
            "an endnote adds nothing to the footnotes part"
        );
        // A valued footnote is the note's text, the next number.
        assert_eq!(
            exec(&cmd("insertFootnote", Some("See Smith")), &ui),
            Some(Ok(
                "insertFootnote ok (footnote 2 — reference in the text, note in word/footnotes.xml)".into()
            ))
        );
        let model = model_of(&ui);
        assert!(
            model["footnotes_raw"]
                .as_str()
                .unwrap()
                .contains("See Smith"),
            "{}",
            model["footnotes_raw"]
        );
        assert_eq!(
            runs_of(&model, 0)
                .iter()
                .map(|r| r["text"].as_str().unwrap_or(""))
                .collect::<Vec<_>>(),
            vec!["", "abc", "1", "X", "i", "2", " def"],
            "{model}"
        );
        assert_eq!(runs_of(&model, 0)[5]["footnote_rid"], "2");
        // A valued endnote cannot keep a text: the engine's refusal, passed through.
        assert_eq!(
            exec(&cmd("insertEndnote", Some("text")), &ui),
            Some(Err(
                "the engine has no endnotes part — an endnote is a display mark here and cannot keep a note text".into()
            ))
        );
    }

    /// The reference goes after the selected text, and the selection is consumed.
    #[test]
    fn a_selection_puts_the_reference_after_it() {
        let ui = ui();
        ui.doc().insert_text("abc def").expect("type");
        ui.doc().key("Home", false, true).expect("select all");
        assert_eq!(ui.doc().selected_text(), "abc def");
        assert_eq!(
            exec(&cmd("insertFootnote", None), &ui),
            Some(Ok("insertFootnote ok (footnote 1 — reference in the text, note in word/footnotes.xml)".into()))
        );
        assert!(
            ui.doc().selected_text().is_empty(),
            "the selection is consumed"
        );
        assert_eq!(text_of(&model_of(&ui), 0), "abc def1");
    }

    fn model_of(ui: &Ui) -> serde_json::Value {
        serde_json::from_str(&ui.doc().model().expect("model")).unwrap()
    }

    fn runs_of(model: &serde_json::Value, block: usize) -> &[serde_json::Value] {
        model["blocks"][block]["runs"].as_array().expect("runs")
    }

    fn text_of(model: &serde_json::Value, block: usize) -> String {
        runs_of(model, block)
            .iter()
            .map(|r| r["text"].as_str().unwrap_or(""))
            .collect()
    }

    fn ui() -> Ui {
        // The owning `Doc` releases its engine document on drop — it must outlive the `Ui`.
        let d = Box::leak(Box::new(
            crate::ribbon::engine::Doc::open(crate::BLANK_DOCX).expect("open"),
        ));
        Ui {
            doc: d.handle(),
            view: crate::editor::PageView::new(),
            pressed: crate::ribbon::control::Pressed::default(),
            status: RwSignal::new(String::new()),
        }
    }
}
