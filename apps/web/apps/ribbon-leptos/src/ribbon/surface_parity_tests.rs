//! The OO surfaces' parity tests — one `#[path]` module of `context_menu.rs` (the icons.rs
//! pattern), kept as the last `.rs` of the change set (see a89de959).
use crate::ribbon::context_menu::{
    chart_selected_in_model, clamp_to_viewport, items_for, menu_height, menu_height_of, CtxItem,
    ITEMS, MENU_WIDTH, OBJECT_ITEMS,
};
use crate::ribbon::control::Cmd;
use crate::ribbon::engine::Doc;
use crate::ribbon::ops::{comments, reason};
use crate::ribbon::sidebar::comment_rows;
use leptos::prelude::RwSignal;

/// The menu is the census's 11 OO items, in OO order, with OO's labels and separators, plus
/// the five X-CTX-WIRE rows (OO captions, see `docs/ctx-menu-wiring.md`): the align trio
/// right after the paragraph block, the z-order pair as its own group.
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
    assert_eq!(
        commands,
        [
            "cut",
            "copy",
            "paste",
            "printSelection",
            "pageBreak",
            "keepLines",
            "paragraphSettings",
            "alignLeft",
            "alignCenter",
            "alignRight",
            "bringForward",
            "sendBackward",
            "addComment",
            "link",
            "formattingAsStyle",
            "ai-assistant",
        ]
    );
    assert_eq!(
        labels,
        [
            "Cut",
            "Copy",
            "Paste",
            "Print selection",
            "Page break before",
            "Keep lines together",
            "Paragraph advanced settings",
            "Align left",
            "Align center",
            "Align right",
            "Bring forward",
            "Send backward",
            "Add comment",
            "Link",
            "Formatting as style",
            "AI",
        ]
    );
    // OO's separators: after the clipboard and paragraph blocks, between the tail rows.
    assert_eq!(
        shape,
        [
            "cmd", "cmd", "cmd", "cmd", "sep", "cmd", "cmd", "cmd", "sep", "cmd", "cmd", "cmd",
            "sep", "cmd", "cmd", "sep", "cmd", "sep", "cmd", "sep", "cmd", "sep", "cmd",
        ]
    );
}

/// Every item routes somewhere honest — a module, an engine op, or UNAVAILABLE; the two
/// commands OO owns but WO still lacks REALLY answer `(not available — …)`. `keepLines`
/// and `paragraphSettings` came alive with DD-PARAGRAPH (they MUST NOT be back on the
/// register — a command that comes alive leaves UNAVAILABLE in the same commit).
#[test]
fn every_item_dispatches_to_an_answer() {
    // Both sets — the text menu and (X-CHART2-WIRE) the object menu a selected chart offers.
    for it in ITEMS.iter().chain(OBJECT_ITEMS) {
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
                || crate::ribbon::ops::shapes::OWNED.contains(&c)
                || crate::ribbon::ops::chart::OWNED.contains(&c)
                || crate::ribbon::commands::structure_op_for_command(c).is_some()
                || crate::ribbon::commands::command_to_format(c, None).is_some()
                || reason(c).is_some(),
            "`{c}` routes nowhere — own it, map it, or register it"
        );
    }
    for c in ["printSelection", "formattingAsStyle"] {
        assert!(
            reason(c).is_some(),
            "`{c}` must answer `(not available — …)`"
        );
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

/// The X-CTX-WIRE rows ride the bus the ribbon already has — no new handler: the align trio
/// is the Home tab's paragraph alignment (an engine format op, the exact routing of
/// `#align-left` and Ctrl+L), the z-order pair is the Layout tab's Arrange controls
/// (`ops::shapes`, whose exec really answers here). None of them sits on UNAVAILABLE — a
/// row that cannot act must not ship as a no-op.
#[test]
fn the_wired_rows_ride_the_existing_bus() {
    use crate::ribbon::commands::command_to_format;
    for (c, fmt) in [
        ("alignLeft", r#"{"align":"left"}"#),
        ("alignCenter", r#"{"align":"center"}"#),
        ("alignRight", r#"{"align":"right"}"#),
    ] {
        assert_eq!(
            command_to_format(c, None).as_deref(),
            Some(fmt),
            "`{c}` must be the engine's paragraph alignment"
        );
        assert!(
            reason(c).is_none(),
            "`{c}` acts — it must not be on the UNAVAILABLE register"
        );
    }
    // The owning `Doc` releases its engine document on drop — it must outlive the `Ui`.
    let d = Box::leak(Box::new(
        Doc::open(crate::BLANK_DOCX).expect("open the blank document"),
    ));
    let ui = crate::ribbon::ops::Ui {
        doc: d.handle(),
        view: crate::editor::PageView::new(),
        pressed: Default::default(),
        status: RwSignal::new(String::new()),
    };
    for (c, moved) in [("bringForward", "forward"), ("sendBackward", "backward")] {
        let cmd = Cmd {
            id: c,
            command: c,
            value: None,
        };
        let text = crate::ribbon::ops::shapes::exec(&cmd, &ui)
            .unwrap_or_else(|| panic!("`{c}` must be owned by ops::shapes"))
            .unwrap_or_else(|e| panic!("`{c}` must answer ok, got: {e}"));
        assert!(
            text.starts_with(c) && text.contains(moved) && text.contains("z-order"),
            "`{c}` must be the Layout tab's z-order control: {text:?}"
        );
        assert!(reason(c).is_none(), "`{c}` acts — no UNAVAILABLE row");
    }
}

/// X-CHART2-WIRE — the OBJECT menu is OO's chart menu, item for item in OO's grouping: the
/// distribute quartet, a separator, the z-order pair, a separator, the chart's data table.
#[test]
fn the_object_menu_is_the_oo_chart_menu_in_order() {
    let (mut commands, mut labels, mut shape) = (Vec::new(), Vec::new(), Vec::new());
    for it in OBJECT_ITEMS {
        match it {
            CtxItem::Sep => shape.push("sep"),
            CtxItem::Cmd { label, command } => {
                commands.push(*command);
                labels.push(*label);
                shape.push("cmd");
            }
        }
    }
    assert_eq!(
        commands,
        [
            "distributeHorizontally",
            "distributeVertically",
            "distributeRows",
            "distributeColumns",
            "bringToForeground",
            "sendToBackground",
            "chartDataTable",
        ]
    );
    assert_eq!(
        labels,
        [
            "Distribute horizontally",
            "Distribute vertically",
            "Distribute rows",
            "Distribute columns",
            "Bring to foreground",
            "Send to background",
            "Chart data table",
        ]
    );
    assert_eq!(
        shape,
        ["cmd", "cmd", "cmd", "cmd", "sep", "cmd", "cmd", "sep", "cmd"]
    );
    // The ledger rows the campaign named, each answered by a command of this set.
    for (row, command) in [
        ("distribute-horizontally", "distributeHorizontally"),
        ("distribute-vertically", "distributeVertically"),
        ("distribute-rows", "distributeRows"),
        ("distribute-columns", "distributeColumns"),
        ("bring-to-foreground", "bringToForeground"),
        ("send-to-background", "sendToBackground"),
        ("chart.datatable", "chartDataTable"),
    ] {
        assert!(
            commands.contains(&command),
            "ledger row ctx.{row} has no object-menu item ({command})"
        );
    }
    assert_eq!(items_for(false), ITEMS, "no chart selected: the text menu");
    assert_eq!(
        items_for(true),
        OBJECT_ITEMS,
        "a chart selected: the object menu"
    );
    // Geometry follows the set: 7 rows, 2 separators.
    assert!((menu_height_of(OBJECT_ITEMS) - (7.0 * 26.0 + 2.0 * 9.0 + 8.0)).abs() < 1e-9);
}

/// The set is chosen by the ENGINE's selection, read from the model: a fresh document has no
/// selected chart (text menu); `insert-chart` selects its chart (object menu); a click on
/// empty canvas — `Doc::select_chart` — clears it (text menu again). The same truth the
/// Chart Design tab's `chartSelected` context follows.
#[test]
fn the_menu_set_follows_the_engine_selection() {
    let d = Box::leak(Box::new(
        Doc::open(crate::BLANK_DOCX).expect("open the blank document"),
    ));
    assert!(!chart_selected_in_model(&d.model().expect("model")));
    assert!(
        !chart_selected_in_model("not json"),
        "unreadable = no chart"
    );
    d.structure_value("insert-chart", "Chart").expect("insert");
    assert!(chart_selected_in_model(&d.model().expect("model")));
    // A click far from the chart (the chart sits at the top of the first page): a miss clears.
    assert!(
        d.select_chart(5.0, 900.0).is_some(),
        "the selection flipped"
    );
    assert!(!chart_selected_in_model(&d.model().expect("model")));
}

/// X-CHART2-WIRE — every object row acts or refuses HONESTLY on a real document with a
/// selected chart: the z-order pair really runs the engine's reorder and answers ok; Chart
/// data table answers with the chart's table read from the model; the four distribute rows
/// refuse — ONE selected object is not enough to distribute, said in so many words — and
/// never answer a no-op ok. The rows are owned by their modules, not parked on UNAVAILABLE.
#[test]
fn the_object_rows_act_or_refuse_honestly_on_a_selected_chart() {
    let d = Box::leak(Box::new(
        Doc::open(crate::BLANK_DOCX).expect("open the blank document"),
    ));
    let ui = crate::ribbon::ops::Ui {
        doc: d.handle(),
        view: crate::editor::PageView::new(),
        pressed: Default::default(),
        status: RwSignal::new(String::new()),
    };
    d.structure_value("insert-chart", "Chart").expect("insert");
    for c in [
        "bringToForeground",
        "sendToBackground",
        "distributeHorizontally",
        "chartDataTable",
    ] {
        assert!(
            reason(c).is_none(),
            "`{c}` is owned — not on the UNAVAILABLE register"
        );
    }
    // What the menu's dispatch writes to `#status` (the module's answer, formatted as
    // `context_menu::dispatch` formats it — without its DOM refresh).
    let status_of = |c: &'static str| match crate::ribbon::ops::exec(
        &Cmd {
            id: c,
            command: c,
            value: None,
        },
        &ui,
    ) {
        Some(Ok(s)) => s,
        Some(Err(e)) => format!("{c} failed — {e}"),
        None => panic!("`{c}` is owned by no module"),
    };
    for c in ["bringToForeground", "sendToBackground"] {
        let text = status_of(c);
        assert!(
            text.starts_with(c) && text.contains(" ok "),
            "`{c}`: {text}"
        );
    }
    let text = status_of("chartDataTable");
    assert!(
        text.starts_with("chartDataTable ok") && text.contains("Category 1"),
        "{text}"
    );
    for c in [
        "distributeHorizontally",
        "distributeVertically",
        "distributeRows",
        "distributeColumns",
    ] {
        let text = status_of(c);
        assert!(
            text.starts_with(&format!("{c} failed — ")),
            "`{c}` must refuse: {text}"
        );
        assert!(
            text.contains("at least two selected objects — 1 selected"),
            "{text}"
        );
        assert!(!text.contains(" ok "), "never a no-op ok: {text}");
    }
}

/// Geometry: OO's 210px popup; the height estimate covers every row and separator.
#[test]
fn menu_geometry_matches_oo() {
    assert_eq!(MENU_WIDTH, 210.0);
    assert!((menu_height() - (16.0 * 26.0 + 7.0 * 9.0 + 8.0)).abs() < 1e-9);
    assert!((menu_height_of(ITEMS) - menu_height()).abs() < 1e-9);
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
        assert!(
            comments::OWNED.contains(&c),
            "`{c}` is not the comments module's"
        );
    }
}
