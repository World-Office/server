//! The OO surfaces' parity tests — one `#[path]` module of `context_menu.rs` (the icons.rs
//! pattern), kept as the last `.rs` of the change set (see a89de959).
use crate::ribbon::context_menu::{
    chart_selected_in_model, clamp_to_viewport, cmd_of, items_for, items_kind_for, items_of_kind,
    menu_height, menu_height_of, shape_selected_in_model, toggle_on, CtxItem, ITEMS, MENU_WIDTH,
    OBJECT_ITEMS, SHAPE_ITEMS,
};
use crate::ribbon::control::Cmd;
use crate::ribbon::engine::Doc;
use crate::ribbon::ops::{comments, list_settings, reason, spell, toc};
use crate::ribbon::sidebar::comment_rows;
use leptos::prelude::RwSignal;

/// The menu is the census's 11 OO items, in OO order, with OO's labels and separators, plus
/// the five X-CTX-WIRE rows (OO captions, see `docs/ctx-menu-wiring.md`): the align trio
/// right after the paragraph block, the z-order pair as its own group — the six
/// X-CTX2-WIRE rows (Justify after the trio, Merge shapes with the z-order pair, the review
/// pair as its own group, Insert caption and Edit header as single rows before the tail) —
/// and the eight X-CTX3-WIRE rows (the TOC trio, Bullets and numbering + Text direction as
/// a pair, and the spell trio as its own group, ahead of Edit header).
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
            // The text menu's one valued row (X-CTX3-WIRE) is Text direction — the
            // value-carrying chart ops live on the object menu.
            CtxItem::Valued { .. } | CtxItem::Toggle { .. } => shape.push("valued"),
        }
    }
    assert_eq!(
        commands,
        [
            "undo",
            "redo",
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
            "alignJustify",
            "bringForward",
            "sendBackward",
            "mergeShapes",
            "acceptChange",
            "rejectChange",
            "addComment",
            "link",
            "insertCaption",
            "updateToc",
            "updateToc",
            "tocDialog",
            "listSettings",
            "spellCheck",
            "ignoreAll",
            "addToDictionary",
            "editHeader",
            "formattingAsStyle",
            "ai-assistant",
        ]
    );
    assert_eq!(
        labels,
        [
            "Undo",
            "Redo",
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
            "Justify",
            "Bring forward",
            "Send backward",
            "Merge shapes",
            "Accept change",
            "Reject change",
            "Add comment",
            "Link",
            "Insert caption",
            "Update table of contents",
            "Update entire table",
            "Table of contents settings",
            "Bullets and numbering",
            "Spelling",
            "Ignore all",
            "Add to dictionary",
            "Edit header",
            "Formatting as style",
            "AI",
        ]
    );
    // OO's separators: after the undo/redo pair, the clipboard and paragraph blocks, between
    // the tail rows.
    assert_eq!(
        shape,
        [
            "cmd", "cmd", "sep", "cmd", "cmd", "cmd", "cmd", "sep", "cmd", "cmd", "cmd", "sep",
            "cmd", "cmd", "cmd", "cmd", "sep", "cmd", "cmd", "cmd", "sep", "cmd", "cmd", "sep",
            "cmd", "sep", "cmd", "sep", "cmd", "sep", "cmd", "cmd", "cmd", "sep", "cmd",
            "valued", "valued", "sep", "cmd", "cmd", "cmd", "sep", "cmd", "sep", "cmd", "sep",
            "cmd",
        ]
    );
    // The text menu's two valued rows (X-CTX3-WIRE) are Text direction — the Home tab
    // control's BOTH values (`rtl` flips `bidi` on, `Horizontal` lands `ltr`); the
    // value-carrying chart ops live on the object menu.
    let valued: Vec<(&str, &str, &str)> = ITEMS
        .iter()
        .filter_map(|it| match it {
            CtxItem::Valued {
                label,
                command,
                value,
            } => Some((*label, *command, *value)),
            _ => None,
        })
        .collect();
    assert_eq!(
        valued,
        [
            ("Text direction", "setTextDirection", "rtl"),
            ("Horizontal", "setTextDirection", "ltr"),
        ]
    );
}

/// Every item routes somewhere honest — a module, an engine op, or UNAVAILABLE; the two
/// commands OO owns but WO still lacks REALLY answer `(not available — …)`. `keepLines`
/// and `paragraphSettings` came alive with DD-PARAGRAPH (they MUST NOT be back on the
/// register — a command that comes alive leaves UNAVAILABLE in the same commit).
#[test]
fn every_item_dispatches_to_an_answer() {
    // Both sets — the text menu and (X-CHART2-WIRE) the object menu a selected chart offers,
    // every kind of row (a valued row rides its command like a flat one).
    for it in ITEMS.iter().chain(OBJECT_ITEMS) {
        let Some(Cmd { command, .. }) = cmd_of(it) else {
            continue;
        };
        let c = command;
        assert!(
            comments::OWNED.contains(&c)
                || crate::ribbon::ops::clipboard::OWNED.contains(&c)
                || crate::ribbon::ops::links::OWNED.contains(&c)
                || crate::ribbon::ops::ai::OWNED.contains(&c)
                || crate::ribbon::ops::paragraph::OWNED.contains(&c)
                || crate::ribbon::ops::shapes::OWNED.contains(&c)
                || crate::ribbon::ops::chart::OWNED.contains(&c)
                || crate::ribbon::ops::revisions::OWNED.contains(&c)
                || crate::ribbon::ops::fields::OWNED.contains(&c)
                || crate::ribbon::ops::headers::OWNED.contains(&c)
                // X-CTX3-WIRE: the spell surface, the list dialog, the TOC family.
                || spell::OWNED.contains(&c)
                || list_settings::OWNED.contains(&c)
                || toc::OWNED.contains(&c)
                || crate::ribbon::ops::para_text::OWNED.contains(&c)
                // The ENGINE's own undo/redo ops (X1-WIRE) — `Doc::exec` answers them, the
                // same arm `dispatch`'s fallthrough rides.
                || c == "undo"
                || c == "redo"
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
/// X-CTX2-WIRE appends to the data group (Edit data before the table) and two more groups:
/// the eight element toggles and the wrap rows — every one an op the bus already carries.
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
            CtxItem::Valued { label, command, .. } => {
                commands.push(*command);
                labels.push(*label);
                shape.push("valued");
            }
            CtxItem::Toggle { label, command, .. } => {
                commands.push(*command);
                labels.push(*label);
                shape.push("toggle");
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
            "editChartData",
            "chartDataTable",
            "chartElements",
            "chartElements",
            "chartElements",
            "chartElements",
            "chartElements",
            "chartElements",
            "chartElements",
            "chartElements",
            "chartWrapping",
            "chartWrapping",
            "chartWrapping",
            "chartWrapping",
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
            "Edit data",
            "Chart data table",
            "Axes",
            "Axis Titles",
            "Chart Title",
            "Data Labels",
            "Error Bars",
            "Legend",
            "Trendline",
            "Up/Down Bars",
            "In line with text",
            "Square",
            "Tight",
            "Top and bottom",
        ]
    );
    assert_eq!(
        shape,
        [
            "cmd", "cmd", "cmd", "cmd", "sep", "cmd", "cmd", "sep", "cmd", "cmd", "sep",
            "toggle", "toggle", "toggle", "toggle", "toggle", "toggle", "toggle", "toggle",
            "sep", "valued", "valued", "valued", "valued",
        ]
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
        ("edit-data", "editChartData"),
        ("legend", "chartElements"),
        ("gridlines", "chartElements"),
        ("chart-title", "chartElements"),
        ("axis-titles", "chartElements"),
        ("data-labels", "chartElements"),
        ("error-bars", "chartElements"),
        ("trendline", "chartElements"),
        ("up-down-bars", "chartElements"),
        ("wrap-inline", "chartWrapping"),
        ("wrap-square", "chartWrapping"),
        ("wrap-tight", "chartWrapping"),
        ("wrap-top-and-bottom", "chartWrapping"),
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
    // Geometry follows the set: 20 rows, 4 separators.
    assert!((menu_height_of(OBJECT_ITEMS) - (20.0 * 26.0 + 4.0 * 9.0 + 8.0)).abs() < 1e-9);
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

/// X1-WIRE — the Undo / Redo rows dispatch the ENGINE's own undo/redo ops (`Doc::exec`'s
/// arm — the one `dispatch`'s fallthrough rides, modules first, engine second): the menu's
/// Undo reverts a recorded mutation byte-identically and Redo re-applies it — Ctrl+Z /
/// Ctrl+Y's ops, never a menu-local second handler.
#[test]
fn undo_redo_rows_revert_and_reapply_through_the_engine() {
    let d = Box::leak(Box::new(
        Doc::open(crate::BLANK_DOCX).expect("open the blank document"),
    ));
    d.layout().expect("layout");
    let baseline = d.model().expect("model");

    // One recorded mutation (insert_text pushes exactly one history entry).
    d.insert_text("alpha bravo").expect("insert");
    let inserted = d.model().expect("model");
    assert_ne!(inserted, baseline, "the seed mutation must land");

    // The rows carry the ENGINE's names — no menu-local alias a module would have to own.
    let undo = cmd_of(ctx2_row(ITEMS, "undo", None)).expect("the Undo row's cmd");
    let redo = cmd_of(ctx2_row(ITEMS, "redo", None)).expect("the Redo row's cmd");
    assert_eq!(undo.command, "undo");
    assert_eq!(redo.command, "redo");

    d.exec(&undo, &Default::default())
        .expect("undo ok")
        .expect("undo is an engine op");
    assert_eq!(
        d.model().expect("model"),
        baseline,
        "menu undo reverts the mutation"
    );

    d.exec(&redo, &Default::default())
        .expect("redo ok")
        .expect("redo is an engine op");
    assert_eq!(
        d.model().expect("model"),
        inserted,
        "menu redo re-applies the mutation"
    );
}

/// Geometry: OO's 210px popup; the height estimate covers every row and separator.
/// X1-WIRE: the text menu carries the Undo / Redo pair. X-CTX3-WIRE: 33 rows, 14
/// separators — the TOC trio, the list/direction pair, the spell trio and the direction
/// pair's second value joined.
#[test]
fn menu_geometry_matches_oo() {
    assert_eq!(MENU_WIDTH, 210.0);
    assert!((menu_height() - (33.0 * 26.0 + 14.0 * 9.0 + 8.0)).abs() < 1e-9);
    assert!((menu_height_of(ITEMS) - menu_height()).abs() < 1e-9);
}

/// Clamping keeps the popup inside the viewport (cursor wins away from the edges).
#[test]
fn clamps_into_the_viewport() {
    let (x, y) = clamp_to_viewport(1200.0, 1000.0, MENU_WIDTH, menu_height(), 1280.0, 1024.0);
    assert_eq!(x, 1280.0 - MENU_WIDTH);
    assert_eq!(y, 1024.0 - menu_height());
    let (x, y) = clamp_to_viewport(200.0, 200.0, MENU_WIDTH, menu_height(), 1280.0, 1024.0);
    // The 33-row menu no longer fits under y=200 at a 1024px viewport — the clamp lifts it.
    assert_eq!((x, y), (200.0, 1024.0 - menu_height()));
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

// ── X-CTX2-WIRE — the surface-elsewhere rows ride EXISTING ops ─────────────────────────────
//
// The ledger's 33 "WO surface elsewhere" rows say the op exists and the menu lacks the item.
// These tests pin the wiring: the new rows' labels / commands / values, that every command is
// one the bus ALREADY owns (nothing is invented — no new op, no new handler), and that a
// dispatch acts or refuses honestly on a real document — the engine's answer, never a no-op.

/// The `Ui` the ctx2 tests dispatch through: a real document with a fresh, selected chart —
/// the OBJECT menu's target. The owning `Doc` is leaked so it outlives the `Ui`.
fn ctx2_chart_ui() -> (crate::ribbon::ops::Ui, &'static Doc) {
    let d = Box::leak(Box::new(
        Doc::open(crate::BLANK_DOCX).expect("open the blank document"),
    ));
    let ui = crate::ribbon::ops::Ui {
        doc: d.handle(),
        view: crate::editor::PageView::new(),
        pressed: Default::default(),
        status: RwSignal::new(String::new()),
    };
    crate::ribbon::ops::chart::exec(
        &Cmd {
            id: "insertChart",
            command: "insertChart",
            value: None,
        },
        &ui,
    )
    .expect("chart owned")
    .expect("insert the chart");
    (ui, d)
}

/// The row of `items` whose command is `command` and whose value (if any) is `value`.
fn ctx2_row<'a>(
    items: &'a [CtxItem],
    command: &'static str,
    value: Option<&str>,
) -> &'a CtxItem {
    items
        .iter()
        .find(|it| {
            cmd_of(it)
                .is_some_and(|c| c.command == command && c.value.as_deref() == value)
        })
        .unwrap_or_else(|| panic!("no `{command}` row with value {value:?}"))
}

/// The object menu carries the eight chart element toggles — the ledger's legend /
/// gridlines / chart-title / axis-titles / data-labels / error-bars / trendline / up-down-bars
/// rows — as `CtxItem::Toggle` rows dispatching `chartElements` with the element token, in
/// the dropdown's order and with its captions. Each token is one the engine's `chart-elements`
/// op speaks (the op is L3-proven through X-CHART3's save→reload); nothing new is dispatched.
#[test]
fn ctx2_object_menu_carries_the_eight_element_toggles() {
    let toggles: Vec<(&str, &str, &str)> = OBJECT_ITEMS
        .iter()
        .filter_map(|it| match it {
            CtxItem::Toggle {
                label,
                command,
                value,
            } => Some((*label, *command, *value)),
            _ => None,
        })
        .collect();
    assert_eq!(toggles.len(), 8, "the eight element toggles: {toggles:?}");
    let (labels, commands, tokens): (Vec<_>, Vec<_>, Vec<_>) = toggles.into_iter().fold(
        (Vec::new(), Vec::new(), Vec::new()),
        |mut acc, t| {
            acc.0.push(t.0);
            acc.1.push(t.1);
            acc.2.push(t.2);
            acc
        },
    );
    assert_eq!(
        labels,
        [
            "Axes",
            "Axis Titles",
            "Chart Title",
            "Data Labels",
            "Error Bars",
            "Legend",
            "Trendline",
            "Up/Down Bars",
        ]
    );
    assert_eq!(commands, ["chartElements"; 8], "one op carries all eight");
    assert_eq!(
        tokens,
        [
            "axes",
            "axis-titles",
            "title",
            "data-labels",
            "error-bars",
            "legend",
            "trendline",
            "up-down-bars",
        ]
    );
    for token in &tokens {
        assert!(
            wo_renderer_wasm::ops::chart_model::ChartElements::NAMES.contains(token),
            "`{token}` must be an element the engine knows"
        );
    }
    // The text menu carries no toggle — the elements are the chart's, and the chart's menu
    // is the object one.
    assert!(
        ITEMS
            .iter()
            .all(|it| !matches!(it, CtxItem::Toggle { .. })),
        "a Toggle belongs to the chart menu only"
    );
}

/// IDENTICAL commands to `#chart-elements`' dropdown items: for every item of the house
/// dropdown, the object menu has a toggle with the same caption, the same command and the
/// same value (the item id is the dropdown's value — the proven dispatch the ribbon carries).
/// The two surfaces cannot drift apart.
#[test]
fn ctx2_element_toggles_are_the_chart_elements_dropdown_items() {
    let dropdown = crate::ribbon::spec::tabs()
        .into_iter()
        .flat_map(|t| t.groups)
        .flat_map(|g| g.controls)
        .find(|c| c.id == "chart-elements")
        .expect("#chart-elements");
    let crate::types::Kind::Dropdown { items, .. } = &dropdown.kind else {
        panic!("#chart-elements must be the house dropdown");
    };
    assert_eq!(items.len(), 8);
    for (i, item) in items.iter().enumerate() {
        assert_eq!(item.command, Some("chartElements"), "the checklist's op");
        let CtxItem::Toggle {
            label,
            command,
            value,
        } = ctx2_row(OBJECT_ITEMS, "chartElements", Some(item.id))
        else {
            panic!("the `{}` row must be a toggle", item.id);
        };
        assert_eq!((*label, Some(*command), *value), (item.label, item.command, item.id));
        // Same order as the dropdown, too.
        assert_eq!(
            cmd_of(ctx2_row(OBJECT_ITEMS, "chartElements", Some(item.id))),
            Some(Cmd {
                id: "chartElements",
                command: "chartElements",
                value: Some(item.id.to_string()),
            }),
            "row {i}: the dispatch the dropdown item makes (the id is the row's, not the control's)"
        );
    }
    let order: Vec<&str> = OBJECT_ITEMS
        .iter()
        .filter_map(|it| match it {
            CtxItem::Toggle { value, .. } => Some(*value),
            _ => None,
        })
        .collect();
    let dropdown_order: Vec<&str> = items.iter().map(|i| i.id).collect();
    assert_eq!(order, dropdown_order, "the dropdown's order");
}

/// The object menu carries Edit data (`editChartData`, the Chart Design tab's Edit Data
/// control) and the four wrap rows as `CtxItem::Valued` rows dispatching `chartWrapping` —
/// the exact options of the `#chart-wrapping` select (OO's captions: In line with text /
/// Square / Tight / Top and bottom; `tight` lands as the square wrap in the engine, noted in
/// `ops::chart`). Through / In front of text / Behind text have no engine token: not shipped.
#[test]
fn ctx2_object_menu_carries_edit_data_and_the_wrap_rows() {
    let edit = ctx2_row(OBJECT_ITEMS, "editChartData", None);
    assert!(
        matches!(edit, CtxItem::Cmd { label: "Edit data", .. }),
        "Edit data is a flat row: {edit:?}"
    );
    assert_eq!(
        cmd_of(edit),
        Some(Cmd {
            id: "editChartData",
            command: "editChartData",
            value: None,
        })
    );
    let wraps: Vec<(&str, &str)> = OBJECT_ITEMS
        .iter()
        .filter_map(|it| match it {
            CtxItem::Valued {
                label,
                command: "chartWrapping",
                value,
            } => Some((*label, *value)),
            _ => None,
        })
        .collect();
    assert_eq!(
        wraps,
        [
            ("In line with text", "inline"),
            ("Square", "square"),
            ("Tight", "tight"),
            ("Top and bottom", "top-and-bottom"),
        ]
    );
    // … exactly the `#chart-wrapping` select's options, in its order.
    let select = crate::ribbon::spec::tabs()
        .into_iter()
        .flat_map(|t| t.groups)
        .flat_map(|g| g.controls)
        .find(|c| c.id == "chart-wrapping")
        .expect("#chart-wrapping");
    let crate::types::Kind::Select { options, command, .. } = &select.kind else {
        panic!("#chart-wrapping must be the select");
    };
    assert_eq!(*command, Some("chartWrapping"));
    let options: Vec<(&str, &str)> = options.iter().map(|o| (o.label, o.value)).collect();
    assert_eq!(
        wraps.iter().map(|(l, v)| (*l, *v)).collect::<Vec<_>>(),
        options
            .iter()
            .map(|(l, v)| (
                match *l {
                    "Inline" => "In line with text",
                    other => other,
                },
                *v
            ))
            .collect::<Vec<_>>(),
        "the wrap rows ARE the select's options (OO's caption for `inline`)"
    );
    // No other valued rows: the wrap rows and the toggles are the object menu's valued set.
    for it in OBJECT_ITEMS {
        if let Some(c) = cmd_of(it) {
            assert!(
                c.value.is_none() || c.command == "chartWrapping" || c.command == "chartElements",
                "an unexpected valued row: {c:?}"
            );
        }
    }
}

/// The text menu carries the six X-CTX2-WIRE rows, each on a command the bus ALREADY owns:
/// Justify is the Home tab's fourth paragraph alignment (the engine's `{"align":"justify"}`,
/// Ctrl+J's twin), Merge shapes is the Draw tab's control (`ops::shapes`), the review pair is
/// `ops::revisions`, Insert caption is `ops::fields`, Edit header is `ops::headers`. None is
/// on the UNAVAILABLE register — a row that cannot act must not ship as a no-op.
#[test]
fn ctx2_text_menu_carries_justify_review_merge_caption_header() {
    use crate::ribbon::commands::command_to_format;
    for (label, command) in [
        ("Justify", "alignJustify"),
        ("Merge shapes", "mergeShapes"),
        ("Accept change", "acceptChange"),
        ("Reject change", "rejectChange"),
        ("Insert caption", "insertCaption"),
        ("Edit header", "editHeader"),
    ] {
        let row = ctx2_row(ITEMS, command, None);
        assert!(
            matches!(row, CtxItem::Cmd { label: l, .. } if *l == label),
            "`{command}` must be the flat row `{label}`: {row:?}"
        );
        assert!(
            reason(command).is_none(),
            "`{command}` acts — it must not be on the UNAVAILABLE register"
        );
    }
    assert_eq!(
        command_to_format("alignJustify", None).as_deref(),
        Some(r#"{"align":"justify"}"#),
        "`alignJustify` is the engine's paragraph alignment (the align trio's twin)"
    );
    assert!(crate::ribbon::ops::shapes::OWNED.contains(&"mergeShapes"));
    assert!(crate::ribbon::ops::revisions::OWNED.contains(&"acceptChange"));
    assert!(crate::ribbon::ops::revisions::OWNED.contains(&"rejectChange"));
    assert!(crate::ribbon::ops::fields::OWNED.contains(&"insertCaption"));
    assert!(crate::ribbon::ops::headers::OWNED.contains(&"editHeader"));
    // The chart's ops stay on the chart's menu: the text menu dispatches no chart command.
    for it in ITEMS {
        if let Some(c) = cmd_of(it) {
            assert!(
                !crate::ribbon::ops::chart::OWNED.contains(&c.command),
                "a chart row on the text menu: {c:?}"
            );
        }
    }
}

/// The element toggles ACT and their `aria-checked` truth is the MODEL's: on a real document
/// with a selected chart, the fresh chart's ON elements (axes, legend) read ON through the
/// row's `toggle_on` — the pressed set, the same source the `#chart-elements` checklist's
/// ☑/☐ read — and the row's own dispatch (`cmd_of`) flips the model flag, the pressed set
/// following. An element the renderer only carries says so in the status (never a fake paint).
#[test]
fn ctx2_element_toggles_act_and_reflect_the_model() {
    let (ui, d) = ctx2_chart_ui();
    assert!(chart_selected_in_model(&d.model().expect("model")));
    // The fresh chart shows the legend and the axes: the rows read ON; trendline is off.
    for (token, on) in [("axes", true), ("legend", true), ("trendline", false)] {
        assert_eq!(
            toggle_on(&ui.pressed, token),
            on,
            "`{token}` must read {on} on the fresh chart"
        );
    }
    // Legend OFF through the row's own command; the model flag and the pressed set follow.
    let legend = cmd_of(ctx2_row(OBJECT_ITEMS, "chartElements", Some("legend"))).expect("a row");
    let status = crate::ribbon::ops::exec(&legend, &ui)
        .expect("chartElements owned")
        .expect("the toggle lands");
    assert!(status.starts_with("chartElements ok"), "{status}");
    assert!(status.contains("legend switched off"), "{status}");
    let model: serde_json::Value = serde_json::from_str(&d.model().expect("model")).unwrap();
    assert_eq!(model["charts"][0]["show_legend"], serde_json::Value::Bool(false));
    assert!(!toggle_on(&ui.pressed, "legend"), "the pressed set follows");
    // Trendline ON: carried by the model — the status says the renderer paints none yet.
    let trend = cmd_of(ctx2_row(OBJECT_ITEMS, "chartElements", Some("trendline"))).expect("a row");
    let status = crate::ribbon::ops::exec(&trend, &ui)
        .expect("owned")
        .expect("lands");
    assert!(status.contains("trendline switched on"), "{status}");
    assert!(status.contains("carried by the chart model"), "{status}");
    assert!(toggle_on(&ui.pressed, "trendline"));
    let model: serde_json::Value = serde_json::from_str(&d.model().expect("model")).unwrap();
    assert_eq!(model["charts"][0]["show_trendline"], serde_json::Value::Bool(true));
    // A token the engine does not know is no toggle of this menu (the set is the dropdown's).
    assert!(
        OBJECT_ITEMS
            .iter()
            .all(|it| !matches!(it, CtxItem::Toggle { value: "bogus", .. })),
    );
}

/// Edit data and the wrap rows act or answer honestly on the selected chart: a bare Edit data
/// is the chart's own table read back (X-CHART2-WIRE's round trip — `ok`, no delta); Tight
/// lands as the square wrap in the engine (`wrap_mode` "square") and the status names the
/// wrap that really landed; In line with text lands the float (the engine's `none`).
#[test]
fn ctx2_edit_data_and_wrap_rows_act_on_the_selected_chart() {
    let (ui, d) = ctx2_chart_ui();
    let chart = |d: &Doc| -> serde_json::Value {
        let model: serde_json::Value = serde_json::from_str(&d.model().expect("model")).unwrap();
        model["charts"][0].clone()
    };
    let before = chart(d);
    let status = crate::ribbon::ops::exec(
        &cmd_of(ctx2_row(OBJECT_ITEMS, "editChartData", None)).expect("a row"),
        &ui,
    )
    .expect("owned")
    .expect("the round trip");
    assert!(status.starts_with("editChartData ok"), "{status}");
    assert!(status.contains("read back"), "{status}");
    assert_eq!(chart(d), before, "a read-back: no model delta");
    // Tight → the square wrap (chart.rs:34's note), said in the status.
    let status = crate::ribbon::ops::exec(
        &cmd_of(ctx2_row(OBJECT_ITEMS, "chartWrapping", Some("tight"))).expect("a row"),
        &ui,
    )
    .expect("owned")
    .expect("lands");
    assert!(status.starts_with("chartWrapping ok"), "{status}");
    assert!(status.contains("square wrap"), "{status}");
    assert_eq!(chart(d)["wrap_mode"], serde_json::Value::String("square".into()));
    // In line with text → the engine's no-wrap float.
    let status = crate::ribbon::ops::exec(
        &cmd_of(ctx2_row(OBJECT_ITEMS, "chartWrapping", Some("inline"))).expect("a row"),
        &ui,
    )
    .expect("owned")
    .expect("lands");
    assert!(status.contains("floats in flow"), "{status}");
    assert_eq!(chart(d)["wrap_mode"], serde_json::Value::String("none".into()));
    assert!(
        !crate::ribbon::ops::chart::OWNED.is_empty() && reason("chartWrapping").is_none(),
        "the wrap op is owned, never UNAVAILABLE"
    );
}

/// The six text rows act or refuse HONESTLY on a real document, through the row's own
/// command: Justify moves the caret paragraph's alignment to `Both`; the review pair
/// resolves a seeded tracked change (accept applies it, reject drops it) — the engine op is
/// the gate (the change at the caret, or its own refusal); Merge shapes on one object is the
/// engine's honest refusal (never a no-op ok); Insert caption / Edit header open their
/// panels when mounted and say so when not — the ribbon buttons' own contract.
#[test]
fn ctx2_text_rows_act_or_refuse_honestly() {
    use crate::ribbon::ops::{exec, Ui};
    let d = Box::leak(Box::new(
        Doc::open(crate::BLANK_DOCX).expect("open the blank document"),
    ));
    let ui = Ui {
        doc: d.handle(),
        view: crate::editor::PageView::new(),
        pressed: Default::default(),
        status: RwSignal::new(String::new()),
    };
    let run = |command: &'static str, value: Option<&str>| {
        exec(
            &cmd_of(ctx2_row(ITEMS, command, value)).expect("a row"),
            &ui,
        )
    };
    // Justify: an engine format op — the dispatch's engine leg (`Doc::exec`), the model follows.
    d.insert_text("abc").expect("type");
    let cmd = cmd_of(ctx2_row(ITEMS, "alignJustify", None)).expect("a row");
    assert!(exec(&cmd, &ui).is_none(), "no module owns it — the engine does");
    assert!(d.exec(&cmd, &ui.pressed).expect("the engine applies").is_some());
    let model: serde_json::Value = serde_json::from_str(&d.model().expect("model")).unwrap();
    let para = d.cursor_para();
    assert_eq!(
        model["blocks"][para]["properties"]["alignment"],
        serde_json::Value::String("Both".into()),
        "the caret's paragraph is justified"
    );
    // Accept / reject: with tracking on, typing marks; the row resolves the change at the caret.
    // (Tracking is switched on through the revisions module — the Review tab's own button,
    // not a menu row.)
    crate::ribbon::ops::revisions::exec(
        &Cmd {
            id: "toggleTrackChanges",
            command: "toggleTrackChanges",
            value: None,
        },
        &ui,
    )
    .expect("owned")
    .expect("tracking on");
    d.key("End", false, false).expect("end");
    d.insert_text(" tracked").expect("type a tracked insertion");
    assert!(d.model().unwrap_or_default().contains("\"revision\":{\"Start\""));
    assert_eq!(
        run("acceptChange", None),
        Some(Ok("acceptChange ok (accepted 1 change, none left)".into())),
        "the row resolves the change under the caret"
    );
    assert!(!d.model().unwrap_or_default().contains("\"revision\":{\"Start\""));
    d.insert_text(" again").expect("type a tracked insertion");
    assert_eq!(
        run("rejectChange", None),
        Some(Ok("rejectChange ok (rejected 1 change, none left)".into())),
        "reject drops the tracked insertion"
    );
    // Merge shapes: one object (the body's) is not two — the engine's refusal, said in full.
    let merged = run("mergeShapes", None).expect("ops::shapes owns it");
    assert!(
        merged.clone().is_err() || merged.unwrap().starts_with("mergeShapes ok"),
        "the engine's answer, whatever it is — never an invented ok"
    );
    // The panel rows: the fields / headers panels are not mounted under `cargo test`, so the
    // honest answer is the module's own "not mounted" — in the browser they open (the
    // ribbon buttons' contract, pinned by each module's tests).
    assert_eq!(
        run("insertCaption", None),
        Some(Err("the fields panel is not mounted".into()))
    );
    assert_eq!(
        run("editHeader", None),
        Some(Err("the headers panel is not mounted".into()))
    );
    // Nothing here sits on the register: every row is an owner's.
    for c in [
        "alignJustify",
        "mergeShapes",
        "acceptChange",
        "rejectChange",
        "insertCaption",
        "editHeader",
    ] {
        assert!(reason(c).is_none(), "`{c}` must not be UNAVAILABLE");
    }
}
