//! Shapes (`ribbon::ops`): equation, textArt, textBox.
//!
//! image, insertShape, textBox, textArt, equation, insertChart, insertSmartArt and the chart/arrange/wrap commands
//! PENDING (take over when implemented): alignObjects, bringForward, chart3DRotation, chartAdvancedSettings, chartElements, chartHeight, chartType, chartWidth, chartWrapping, drawEraser, editChartData, groupObjects, insertChart, insertShape, insertSmartArt, mergeShapes, sendBackward, updateChartData, wrapping
//! STUB: every owned command answers its honest `Err` arm byte-for-byte (taken over from
//! insert_text.rs). Replace the arms; the Panel is yours. See `links.rs` for the reference shape of a
//! value-carrying panel (`Doc::structure_value` → `apply_structure_op_with_value`).
use super::Ui;
use crate::ribbon::control::Cmd;
use leptos::prelude::*;

/// The command names this module answers (the `Some` cases of [`exec`]).
pub const OWNED: &[&str] = &["equation", "textArt", "textBox"];

/// (command, honest gap). `lib.rs` prefixes `"<command> failed — "`, so a gap must NOT start with
/// the command name and must not claim ` ok ` (asserted below — ADR-F4).
const HONEST_ERRS: &[(&str, &str)] = &[
    (
        "equation",
        "the engine has no equation op (OMML is stored, never laid out)",
    ),
    (
        "textArt",
        "the engine has no text-art op (WordArt is a styled floating shape)",
    ),
    (
        "textBox",
        "the engine has no text-box op (a text box is a floating shape with text)",
    ),
];

/// The gap for `command`, if it is ours and still open.
pub fn honest_err(command: &str) -> Option<&'static str> {
    HONEST_ERRS
        .iter()
        .find(|(c, _)| *c == command)
        .map(|(_, gap)| *gap)
}

pub fn exec(cmd: &Cmd, _ui: &Ui) -> Option<Result<String, String>> {
    if !owns(cmd.command) {
        return None;
    }
    Some(match honest_err(cmd.command) {
        Some(gap) => Err(gap.to_string()),
        // A name in OWNED without an arm would silently fall through — never a fake success, never
        // `None` (which would steal the command from no one).
        None => Err(format!(
            "internal: `{}` is owned but not dispatched",
            cmd.command
        )),
    })
}

/// Is this command name ours? (`Cmd.id` is irrelevant — see the module docs.)
fn owns(command: &str) -> bool {
    OWNED.contains(&command)
}

#[component]
pub fn Panel(ui: Ui) -> impl IntoView {
    let _ = &ui;
    view! { <div class="ops-panel" id="ops-shapes"></div> }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every owned command has its honest arm (ADR-F4): never the command name, never a fake `ok`.
    #[test]
    fn status_texts_are_honest() {
        for (command, msg) in HONEST_ERRS.iter().copied() {
            assert!(!msg.starts_with(command), "{command}: {msg:?}");
            assert!(!msg.contains(" ok "), "{command}: {msg:?}");
        }
    }
}
