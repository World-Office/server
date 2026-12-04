//! The OO surfaces' parity tests — one `#[path]` module of `context_menu.rs` (the icons.rs
//! pattern), kept as the last `.rs` of the change set (see a89de959).
use crate::ribbon::context_menu::{clamp_to_viewport, menu_height, CtxItem, ITEMS, MENU_WIDTH};
use crate::ribbon::engine::Doc;
use crate::ribbon::ops::{comments, reason};
use crate::ribbon::sidebar::comment_rows;

/// The menu is the OO text-doc menu: the census's 11 live-verified items, in OO order, with
/// OO's labels and OO's group separators (gate/oosurface/surfaces-oo.json `contextmenu.doc`).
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
    // OO's group separators: after the clipboard and paragraph blocks, between the tail rows.
    assert_eq!(shape, ["cmd", "cmd", "cmd", "cmd", "sep", "cmd", "cmd", "cmd", "sep", "cmd", "sep", "cmd", "sep", "cmd", "sep", "cmd"]);
}

/// Every item routes somewhere honest — an owning module, an engine op, or the UNAVAILABLE
/// register — never a dead dispatch. And the four commands OO owns but this editor has no
/// engine op for REALLY answer the honest `(not available — …)`.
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
                || crate::ribbon::commands::structure_op_for_command(c).is_some()
                || reason(c).is_some(),
            "`{c}` routes nowhere — own it, map it, or register it"
        );
    }
    for c in ["printSelection", "keepLines", "paragraphSettings", "formattingAsStyle"] {
        assert!(reason(c).is_some(), "`{c}` must answer `(not available — …)`");
    }
    assert!(comments::OWNED.contains(&"addComment"));
    assert!(crate::ribbon::ops::links::OWNED.contains(&"link"));
    assert!(crate::ribbon::ops::ai::OWNED.contains(&"ai-assistant"));
    assert!(crate::ribbon::ops::clipboard::OWNED.contains(&"cut"));
    assert!(crate::ribbon::commands::structure_op_for_command("pageBreak").is_some());
}

/// Geometry: the menu is OO's 210px popup and the height estimate covers every row and
/// separator (the viewport clamp reserves exactly it).
#[test]
fn menu_geometry_matches_oo() {
    assert_eq!(MENU_WIDTH, 210.0);
    let rows = ITEMS.iter().filter(|it| matches!(it, CtxItem::Cmd { .. })).count();
    let seps = ITEMS.iter().filter(|it| matches!(it, CtxItem::Sep)).count();
    assert_eq!((rows, seps), (11, 5));
    assert!((menu_height() - (11.0 * 26.0 + 5.0 * 9.0 + 8.0)).abs() < 1e-9);
}

/// Clamping keeps the popup inside the viewport (never negative, cursor wins away from edges).
#[test]
fn clamps_into_the_viewport() {
    let (x, y) = clamp_to_viewport(1200.0, 1000.0, MENU_WIDTH, menu_height(), 1280.0, 1024.0);
    assert_eq!(x, 1280.0 - MENU_WIDTH);
    assert_eq!(y, 1024.0 - menu_height());
    let (x, y) = clamp_to_viewport(200.0, 200.0, MENU_WIDTH, menu_height(), 1280.0, 1024.0);
    assert_eq!((x, y), (200.0, 200.0));
    let (x, y) = clamp_to_viewport(50.0, 50.0, MENU_WIDTH, menu_height(), 100.0, 100.0);
    assert_eq!((x, y), (0.0, 0.0));
}

/// The sidebar's comment list is the ENGINE's catalogue: a fresh document lists nothing, a
/// comment added through the engine appears with its author and text (and un-resolved).
#[test]
fn sidebar_lists_threads_from_the_engine_model() {
    // The leaked Doc releases its engine document on drop — it must outlive the test.
    let d = Box::leak(Box::new(
        Doc::open(crate::BLANK_DOCX).expect("open the blank document"),
    ));
    assert!(comment_rows(d).is_empty());
    // The engine anchors a comment to the selection: type a line, select it, comment it.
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
