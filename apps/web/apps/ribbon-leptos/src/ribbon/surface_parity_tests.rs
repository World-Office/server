//! The OO surfaces' parity tests — one `#[path]` module of `context_menu.rs` (the icons.rs
//! pattern), kept as the last `.rs` of the change set (see a89de959).
use crate::ribbon::context_menu::{clamp_to_viewport, menu_height, CtxItem, ITEMS, MENU_WIDTH};
use crate::ribbon::engine::Doc;
use crate::ribbon::ops::{comments, reason};
use crate::ribbon::sidebar::comment_rows;

/// The menu is the census's 11 OO items, in OO order, with OO's labels and separators.
#[test]
fn items_are_the_oo_text_menu_in_oo_order() {
    let (mut commands, mut labels, mut shape) = (Vec::new(), Vec::new(), Vec::new());
    for it in ITEMS {
        match it {
            CtxItem::Sep => shape.push("sep"),
            CtxItem::Cmd { label, command } => {
                commands.push(*command);
                labels.push(*label);
                shape.push("cmd");
            }
        }
    }
    assert_eq!(commands, ["cut", "copy", "paste", "printSelection", "pageBreak", "keepLines", "paragraphSettings", "addComment", "link", "formattingAsStyle", "ai-assistant"]);
    assert_eq!(labels, ["Cut", "Copy", "Paste", "Print selection", "Page break before", "Keep lines together", "Paragraph advanced settings", "Add comment", "Link", "Formatting as style", "AI"]);
    // OO's separators: after the clipboard and paragraph blocks, between the tail rows.
    assert_eq!(shape, ["cmd", "cmd", "cmd", "cmd", "sep", "cmd", "cmd", "cmd", "sep", "cmd", "sep", "cmd", "sep", "cmd", "sep", "cmd"]);
}

/// Every item routes somewhere honest — a module, an engine op, or UNAVAILABLE; the two
/// commands OO owns but WO still lacks REALLY answer `(not available — …)`. `keepLines`
/// and `paragraphSettings` came alive with DD-PARAGRAPH (they MUST NOT be back on the
/// register — a command that comes alive leaves UNAVAILABLE in the same commit).
#[test]
fn every_item_dispatches_to_an_answer() {
    for it in ITEMS {
        let CtxItem::Cmd { command, .. } = it else {
            continue;
        };
        let c = *command;
        assert!(
            comments::OWNED.contains(&c)
                || crate::ribbon::ops::clipboard::OWNED.contains(&c)
                || crate::ribbon::ops::links::OWNED.contains(&c)
                || crate::ribbon::ops::ai::OWNED.contains(&c)
                || crate::ribbon::ops::paragraph::OWNED.contains(&c)
                || crate::ribbon::commands::structure_op_for_command(c).is_some()
                || reason(c).is_some(),
            "`{c}` routes nowhere — own it, map it, or register it"
        );
    }
    for c in ["printSelection", "formattingAsStyle"] {
        assert!(reason(c).is_some(), "`{c}` must answer `(not available — …)`");
    }
    for c in ["keepLines", "paragraphSettings"] {
        assert!(
            crate::ribbon::ops::paragraph::OWNED.contains(&c),
            "`{c}` came alive with DD-PARAGRAPH — it is owned by ops::paragraph"
        );
        assert!(
            reason(c).is_none(),
            "`{c}` must NOT sit on the UNAVAILABLE register any more"
        );
    }
}

/// Geometry: OO's 210px popup; the height estimate covers every row and separator.
#[test]
fn menu_geometry_matches_oo() {
    assert_eq!(MENU_WIDTH, 210.0);
    assert!((menu_height() - (11.0 * 26.0 + 5.0 * 9.0 + 8.0)).abs() < 1e-9);
}

/// Clamping keeps the popup inside the viewport (cursor wins away from the edges).
#[test]
fn clamps_into_the_viewport() {
    let (x, y) = clamp_to_viewport(1200.0, 1000.0, MENU_WIDTH, menu_height(), 1280.0, 1024.0);
    assert_eq!(x, 1280.0 - MENU_WIDTH);
    assert_eq!(y, 1024.0 - menu_height());
    let (x, y) = clamp_to_viewport(200.0, 200.0, MENU_WIDTH, menu_height(), 1280.0, 1024.0);
    assert_eq!((x, y), (200.0, 200.0));
    // A viewport smaller than the menu never goes negative.
    let (x, y) = clamp_to_viewport(50.0, 50.0, MENU_WIDTH, menu_height(), 100.0, 100.0);
    assert_eq!((x, y), (0.0, 0.0));
}

/// The sidebar's comment list is the ENGINE's catalogue: fresh = empty, a comment added
/// through the engine appears with its author and text (un-resolved).
#[test]
fn sidebar_lists_threads_from_the_engine_model() {
    let d = Box::leak(Box::new(
        Doc::open(crate::BLANK_DOCX).expect("open the blank document"),
    ));
    assert!(comment_rows(d).is_empty());
    // The engine anchors a comment to the selection: type, select, comment.
    d.insert_text("abc def").expect("type");
    d.key("End", false, false).expect("end");
    d.key("Home", false, true).expect("select all");
    assert_eq!(d.selected_text(), "abc def");
    d.structure_value("insert-comment", "parity probe")
        .expect("insert a comment into the model");
    let rows = comment_rows(d);
    assert_eq!(rows.len(), 1, "the sidebar must list the engine's threads");
    assert_eq!(rows[0].text, "parity probe");
    assert!(!rows[0].resolved);
    assert!(!rows[0].author.is_empty(), "the thread carries its author");
}

/// The sidebar buttons route through the ribbon's bus to commands an owner answers.
#[test]
fn sidebar_buttons_route_to_owned_commands() {
    for c in ["addComment", "toggleComment"] {
        assert!(comments::OWNED.contains(&c), "`{c}` is not the comments module's");
    }
}
