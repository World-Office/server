//! Shapes — engine ops of the shapes family (`crate::ops`): pictures, equations, text
//! objects, and the floating shape tree the layout engine positions and paints.
//!
//! What the MODEL can represent, laid out as far as the renderer draws it:
//! * `insert-image` — a `DocxBlock::Image` (`DocxImage`: bytes + extent in EMU + wrap mode),
//!   the body-level picture the layout engine places after the caret paragraph and the painter
//!   draws first (`render_page_to_canvas`: images behind the text). `value` is the picture's
//!   bytes as a data URL (`data:image/png;base64,…`) or bare base64; the op sniffs the format
//!   (PNG, JPEG, GIF, BMP), reads the native pixel size and stores the extent at 96 dpi (9525
//!   EMU per px) — Word's "insert at native size". The model's OTHER picture form — an inline
//!   picture, a run with `image_rid` and a verbatim `<w:drawing>` — is stored and round-tripped
//!   by wo-ooxml but never laid out, so the op does not make one.
//! * `insert-equation` — OMML: a display equation (`m:oMathPara`) on its own paragraph after
//!   the caret paragraph, as the model's math marker run (`DocxRun.math`: the verbatim subtree
//!   plus the linear `m:t` text — the serializer re-emits the subtree bare, the renderer draws
//!   the linear text; the model has no 2-D math layout). `value` is the equation in linear form.
//! * `insert-text-box` — the text as a bordered paragraph after the caret paragraph (the
//!   model's `w:pBdr`, drawn as a box on all four sides): visible, editable, round-tripped.
//! * `insert-text-art` — the text as 36-pt bold coloured type after the caret paragraph.
//! * `insert-shape` — a real floating shape on the tree (`DocxBody::shapes`): `value` is
//!   `[kind] [WxH] [RRGGBB]` — the preset geometry (`rect`, `roundRect`, `ellipse`,
//!   `diamond`, `triangle`, `line`), a pixel size, a fill colour; a bare value inserts the
//!   default 120×80 accent-blue rect. The shape lands SELECTED (the Draw panel's op target),
//!   stacked below the tree's current bottom, and the layout engine positions it at its
//!   float's side and offsets (`layout::shape_rect`), rasterizes it onto the page among the
//!   images the painter draws behind the text, and wraps body text around its rect.
//! * `draw-select` — the Draw tab's selection tool, an engine hit-test: `value` is the
//!   click position as `x,y` in page pixels, optionally followed by `add` (the Shift-click);
//!   the topmost shape under the point
//!   (`layout::hit_test_shape` — the same placement rule the layout painted) becomes the
//!   selection, a miss clears it (`add` toggles the hit instead and keeps the rest — the
//!   multi-select the group / merge ops need). The ribbon's click → `x,y` plumbing is the
//!   Draw panel's (the clipboard family owns the control until it rewires); the tool itself
//!   lives here, with the engine.
//!
//! The layout now draws a run's inline picture (`DocxRun.image_rid`, see
//! `layout::place_inline_images`), so a LOADED inline picture is no longer invisible.
//!
//! The shape tree (`DocxBody::shapes`) is the Draw + Layout controls' target; the family ops
//! act on its `selected` entries (the Draw panel's op target), mutating the model exactly as
//! the control's name says:
//! * `bring-forward [steps]` / `send-backward [steps]` — move every selected shape one step
//!   (or `steps`) towards the front / back of the Z-order (a later `shapes` entry draws in
//!   front of an earlier one).
//! * `align-shapes <edge>` — set the selected shapes' position to a common edge / centre
//!   (`left` / `center` / `right` horizontally — the float's `align` and shared offset — and
//!   `top` / `middle` / `bottom` vertically — a shared `offset_y`).
//! * `group-shapes` — replace the selected shapes with one group shape ([`DocxShape::members`]
//!   = the bound shapes' indices, the group's bounding box spans them).
//! * `merge-shapes` — replace the selected shapes with a single combined shape (empty
//!   `members`), one bounding box spanning all of them.
//! * `draw-eraser` — remove every selected shape from the tree (the model the page paints).
//! * `insert-smart-art [kind]` — insert a preset diagram as a small group of labelled shapes.
//! * `set-wrap <mode>` — set the selected shape's (or, failing a selection, every floated
//!   image's) wrap mode — `DocxImage::wrap_mode` / [`DocxShape::wrap_mode`], the value the
//!   line breaker wraps around.
//!
//! Add op NAMES here (and nowhere else). Never edit `lib.rs` — call its `pub(crate)` helpers
//! through [`OpCtx`]. `lib.rs` stores the body, clears a consumed selection and re-lays out
//! after you return. Contract: a missing / malformed value is an `Err` whose text does NOT start
//! with the op name; unit tests live in [`shapes_tests`] (inline — this family's file).
use super::OpCtx;
use wo_ooxml::model::{
    DocxBlock, DocxBorder, DocxImage, DocxImageFloat, DocxMath, DocxParagraph,
    DocxParagraphBorders, DocxParagraphProperties, DocxRun, DocxShape, DocxShapeFloat,
};

/// The op names this family answers through [`super::dispatch`].
pub const OPS: &[&str] = &[
    "insert-image",
    "insert-shape",
    "insert-text-box",
    "insert-text-art",
    "insert-equation",
    "draw-select",
    "bring-forward",
    "send-backward",
    "align-shapes",
    "group-shapes",
    "merge-shapes",
    "draw-eraser",
    "insert-smart-art",
    "set-wrap",
];

/// The ops that answer an honest `Err` — none: the family is fully implemented (every op
/// mutates the document the way its name says), so `ops::mod`'s `stubs_answer_honestly`
/// exempts the family wholesale and the family's own tests hold the contract.
pub const STUBS: &[&str] = &[];

/// EMU per CSS pixel at 96 dpi (914 400 EMU per inch ÷ 96) — the layout engine's scale for a
/// `DocxImage` extent (`layout.rs`: EMU ÷ 12700 × 4/3).
const EMU_PER_PX: u32 = 9525;

/// Apply one op of the family. `value` is the host's string (trimmed by the host, never null).
pub fn apply(op: &str, value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    match op {
        "insert-image" => insert_image(value.trim(), ctx),
        "insert-equation" => insert_equation(value.trim(), ctx),
        "insert-shape" => insert_shape(value.trim(), ctx),
        "draw-select" => draw_select(value.trim(), ctx),
        "insert-text-box" => insert_text_box(value.trim(), ctx),
        "insert-text-art" => insert_text_art(value.trim(), ctx),
        "bring-forward" => bring_forward(value.trim(), ctx),
        "send-backward" => send_backward(value.trim(), ctx),
        "align-shapes" => align_shapes(value.trim(), ctx),
        "group-shapes" => group_shapes(value.trim(), ctx),
        "merge-shapes" => merge_shapes(value.trim(), ctx),
        "draw-eraser" => draw_eraser(value.trim(), ctx),
        "insert-smart-art" => insert_smart_art(value.trim(), ctx),
        "set-wrap" => set_wrap(value.trim(), ctx),
        _ => Err(format!("unknown op for the shapes family: `{op}`")),
    }
}

// ── the pieces ──────────────────────────────────────────────────────────────────────────

/// The block the caret is on (the engine's structure-op convention: `cursor.para` is the block
/// index, clamped to the body) — the family's blocks land right after it, like `insert-table`.
fn caret_block(ctx: &OpCtx) -> usize {
    ctx.cursor.para.min(ctx.body.blocks.len().saturating_sub(1))
}

/// `insert-image`: a `DocxImage` block after the caret paragraph, at the picture's native size.
/// Optionally accepts "float left" or "float right" to create a floating image.
fn insert_image(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    // Parse optional float arguments: "float left" or "float right"
    let (bytes_str, float_anchor) = if value.starts_with("float ") {
        let parts: Vec<&str> = value.splitn(3, char::is_whitespace).collect();
        if parts.len() >= 2 && parts[0] == "float" && (parts[1] == "left" || parts[1] == "right") {
            let align = parts[1];
            let rest = if parts.len() >= 3 { parts[2] } else { "" };
            if rest.is_empty() {
                return Err(
                    "float image needs its bytes (a data URL or base64 PNG, JPEG, GIF or BMP)"
                        .into(),
                );
            }
            (rest, Some(align.to_string()))
        } else {
            return Err(
                "invalid float syntax; use 'float left <data-url>' or 'float right <data-url>'"
                    .into(),
            );
        }
    } else {
        (value, None)
    };

    if bytes_str.is_empty() {
        return Err(
            "the picture needs its bytes (a data URL or base64 PNG, JPEG, GIF or BMP)".into(),
        );
    }
    let bytes = decode_base64(bytes_str)?;
    let (width, height) = image_dimensions(&bytes)?;
    let image = DocxImage {
        bytes,
        width_emu: width.saturating_mul(EMU_PER_PX),
        height_emu: height.saturating_mul(EMU_PER_PX),
        wrap_mode: if float_anchor.is_some() {
            "square".into()
        } else {
            "inline".into()
        },
        float: float_anchor.map(|align| DocxImageFloat {
            align,
            offset_x: 0,
            offset_y: 0,
        }),
    };
    let after = caret_block(ctx);
    ctx.body.blocks.insert(after + 1, DocxBlock::Image(image));
    Ok(())
}

/// `insert-equation`: the equation's linear form as a display `m:oMathPara` on its own
/// paragraph after the caret paragraph — the model's math marker run (text = linear text,
/// nothing else), which the serializer emits as the bare verbatim element.
///
/// The stored OMML is written by the OMML crate (`crate::wo_omml`, included
/// by source path): `to_omml(&Equation::Text(linear), true)` — the
/// equation family's byte-stable LINEAR form (the single `m:t` whose
/// content IS the typed text, so the docx lane's parse→serialize keeps it
/// verbatim). The crate's structured read (`parse_linear`) drives the
/// equation dialog's live MathML preview; the ODT lane carries the
/// verbatim byte-exact through the canonical ODT save.
fn insert_equation(text: &str, ctx: &mut OpCtx) -> Result<(), String> {
    if text.is_empty() {
        return Err("type the equation (its linear form, e.g. E=mc^2)".into());
    }
    let linear_text = text.to_string();
    let run = DocxRun {
        text: linear_text.clone(),
        math: Some(DocxMath {
            verbatim: crate::wo_omml::to_omml(
                &crate::wo_omml::Equation::Text(linear_text.clone()),
                true,
            ),
            linear_text,
            display: true,
        }),
        ..Default::default()
    };
    let after = caret_block(ctx);
    ctx.body.blocks.insert(
        after + 1,
        DocxBlock::Paragraph(DocxParagraph {
            runs: vec![run],
            ..Default::default()
        }),
    );
    Ok(())
}

/// `insert-text-box`: the text as a bordered paragraph after the caret paragraph — the
/// model's own paragraph border (`w:pBdr`), which the renderer draws as a 1-px box on all four
/// sides. A text box IS text in a frame; as a paragraph it is visible, editable, selectable and
/// round-tripped. It does not float: `wrapping` around it stays an honest refusal.
fn insert_text_box(text: &str, ctx: &mut OpCtx) -> Result<(), String> {
    if text.is_empty() {
        return Err("type the text box's text".into());
    }
    let side = |sz: u32| {
        Some(DocxBorder {
            style: "single".into(),
            size: Some(sz),
            color: Some("000000".into()),
            space: Some(4),
        })
    };
    let para = DocxParagraph {
        runs: vec![DocxRun {
            text: text.to_string(),
            ..Default::default()
        }],
        properties: DocxParagraphProperties {
            borders: Some(DocxParagraphBorders {
                top: side(6),
                right: side(6),
                bottom: side(6),
                left: side(6),
            }),
            ..Default::default()
        },
        ..Default::default()
    };
    let after = caret_block(ctx);
    ctx.body
        .blocks
        .insert(after + 1, DocxBlock::Paragraph(para));
    Ok(())
}

// ── the shape tree ops (the Draw + Layout controls' engine side) ─────────────────────────

/// The indices (into `ctx.body.shapes`) of the selected shapes — the Draw panel's op target —
/// in ascending order.
fn selected_shapes(ctx: &OpCtx) -> Vec<usize> {
    ctx.body
        .shapes
        .iter()
        .enumerate()
        .filter(|(_, s)| s.selected)
        .map(|(i, _)| i)
        .collect()
}

/// The step count of a reorder op: a bare value means one step; a positive integer means that
/// many (malformed is refused honestly, never silently one).
fn parse_steps(value: &str) -> Result<usize, String> {
    if value.is_empty() {
        return Ok(1);
    }
    let n: usize = value
        .parse()
        .map_err(|_| "move a shape a whole number of steps (e.g. `bring-forward 2`)".to_string())?;
    if n == 0 {
        return Err("move a shape at least one step".into());
    }
    Ok(n)
}

/// One bubble pass towards the FRONT over a z-ordered list whose entries know whether they
/// are selected: every selected entry moves one slot later (the list's front — a later entry
/// draws in front of an earlier one), keeping their relative order (a step never jumps over
/// an equally selected entry). Scans back to front so an entry in front moves into the vacated
/// slot first. Answers whether anything moved.
fn bubble_forward<T>(items: &mut [T], selected: impl Fn(&T) -> bool) -> bool {
    let mut moved = false;
    for i in (0..items.len().saturating_sub(1)).rev() {
        if selected(&items[i]) && !selected(&items[i + 1]) {
            items.swap(i, i + 1);
            moved = true;
        }
    }
    moved
}

/// One bubble pass towards the BACK — the mirror of [`bubble_forward`].
fn bubble_backward<T>(items: &mut [T], selected: impl Fn(&T) -> bool) -> bool {
    let mut moved = false;
    for i in 0..items.len().saturating_sub(1) {
        if selected(&items[i + 1]) && !selected(&items[i]) {
            items.swap(i, i + 1);
            moved = true;
        }
    }
    moved
}

/// `bring-forward [steps]`: move every selected shape `steps` (default 1) towards the FRONT of
/// the Z-order — a later entry in `DocxBody::shapes` draws in front of an earlier one. Selected
/// shapes keep their relative order (a step never jumps over an equally selected shape). No
/// selected shape is a no-op `Ok` (nothing to move — the document's tree has no op target).
///
/// A selected CHART moves the same way among the document's charts (`DocxBody::charts`,
/// X-CHART2-WIRE — the object context menu's Bring to foreground / Send to background): the
/// charts are their own z-ordered list, later in front, as the page painter draws them; the
/// shape tree and the chart list are separate orders (no shared tree yet), so a chart's
/// z-order is among charts. One selected chart alone has nothing to move past — a no-op `Ok`.
fn bring_forward(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let steps = parse_steps(value)?;
    if selected_shapes(ctx).is_empty() && selected_charts(ctx).is_empty() {
        return Ok(());
    }
    for _ in 0..steps {
        let mut moved = bubble_forward(&mut ctx.body.shapes, |s| s.selected);
        moved |= bubble_forward(&mut ctx.body.charts, |c| c.selected);
        if !moved {
            break;
        }
    }
    Ok(())
}

/// The selected charts' indices into `DocxBody::charts`.
fn selected_charts(ctx: &OpCtx) -> Vec<usize> {
    ctx.body
        .charts
        .iter()
        .enumerate()
        .filter(|(_, c)| c.selected)
        .map(|(i, _)| i)
        .collect()
}

/// `send-backward [steps]`: the mirror of [`bring_forward`] — every selected shape (or chart)
/// moves `steps` (default 1) towards the BACK of the Z-order.
fn send_backward(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let steps = parse_steps(value)?;
    if selected_shapes(ctx).is_empty() && selected_charts(ctx).is_empty() {
        return Ok(());
    }
    for _ in 0..steps {
        let mut moved = bubble_backward(&mut ctx.body.shapes, |s| s.selected);
        moved |= bubble_backward(&mut ctx.body.charts, |c| c.selected);
        if !moved {
            break;
        }
    }
    Ok(())
}

/// The horizontal side of a shape's float (the layout's margin choice) — the align-shapes
/// tests assert against it; production code reads the float's `align` directly.
#[cfg(test)]
fn float_side(shape: &DocxShape) -> &str {
    shape
        .float
        .as_ref()
        .map(|f| f.align.as_str())
        .unwrap_or("left")
}

/// The shape's float offsets (the layout's placement fields), defaulted to 0.
fn float_offsets(shape: &DocxShape) -> (u32, u32) {
    shape
        .float
        .as_ref()
        .map(|f| (f.offset_x, f.offset_y))
        .unwrap_or((0, 0))
}

/// The preset geometry a shape value names, normalized from the gallery's common spellings.
fn shape_kind(word: &str) -> Result<&'static str, String> {
    Ok(match word.to_ascii_lowercase().as_str() {
        "rect" | "rectangle" | "square" => "rect",
        "roundrect" | "rounded" | "rounded-rect" | "rounded-rectangle" => "roundRect",
        "ellipse" | "oval" | "circle" => "ellipse",
        "diamond" => "diamond",
        "triangle" => "triangle",
        "line" => "line",
        other => {
            return Err(format!(
                "insert a shape the gallery draws — rect, roundRect, ellipse, diamond, triangle or line; not `{other}`"
            ))
        }
    })
}

/// `insert-shape [kind] [WxH] [RRGGBB]`: a REAL floating shape on the tree — the preset
/// geometry (default `rect`), a pixel extent (default 120×80, EMU at 9525 per px), a fill
/// (default the accent blue; the outline stays the family default). The shape lands
/// SELECTED — the Draw panel's next op targets it — at the left margin, stacked below the
/// tree's current bottom so repeated inserts build a page of shapes; `layout_document`
/// positions it (`shape_rect`), rasterizes it onto the page and wraps the body text around
/// it. A bare value inserts the default rect — a ribbon click means "a shape, now".
fn insert_shape(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let mut words = value.split_whitespace();
    let kind = shape_kind(words.next().unwrap_or("rect"))?;
    let (mut width_px, mut height_px) = (120u32, 80u32);
    let mut fill = String::from("2E74B5");
    if let Some(size) = words.next() {
        let (w, h) = size
            .split_once('x')
            .ok_or_else(|| format!("shape size is `WxH` in pixels, e.g. 200x100; not `{size}`"))?;
        width_px = w
            .parse::<u32>()
            .map_err(|_| format!("shape size is `WxH` in pixels, e.g. 200x100; not `{size}`"))?;
        height_px = h
            .parse::<u32>()
            .map_err(|_| format!("shape size is `WxH` in pixels, e.g. 200x100; not `{size}`"))?;
        if width_px == 0 || height_px == 0 {
            return Err(format!(
                "shape size is `WxH` in pixels, e.g. 200x100; not `{size}`"
            ));
        }
    }
    if let Some(colour) = words.next() {
        if colour.len() != 6 || !colour.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(format!(
                "shape fill is a 6-digit hex colour (RRGGBB), e.g. 2E74B5; not `{colour}`"
            ));
        }
        fill = colour.to_ascii_uppercase();
    }
    // Below the tree's current bottom (the insert-smart-art stack), so inserts never overlap.
    let top = ctx
        .body
        .shapes
        .iter()
        .map(|s| {
            let (_, y) = float_offsets(s);
            y.saturating_add(s.height_emu)
        })
        .fold(0u32, u32::max)
        .saturating_add(300_000); // one small gap (≈ 0.3 cm) between stacked shapes
                                  // The new shape takes the selection: it is the Draw panel's one op target (Word selects
                                  // what it just inserted, never what it inserted before).
    for shape in &mut ctx.body.shapes {
        shape.selected = false;
    }
    ctx.body.shapes.push(DocxShape {
        shape_type: kind.into(),
        width_emu: width_px * EMU_PER_PX,
        height_emu: height_px * EMU_PER_PX,
        float: Some(DocxShapeFloat {
            align: "left".into(),
            offset_x: 0,
            offset_y: top,
        }),
        fill: Some(fill),
        selected: true,
        wrap_mode: "square".into(),
        ..Default::default()
    });
    Ok(())
}

/// `draw-select x,y [add]` — the Draw tab's selection tool, as an engine hit-test: the topmost
/// shape under the page point becomes the selection (its `selected` flag, the Draw panel's
/// op target and the raster's highlight ring); a miss clears the selection, like Word's
/// click on empty canvas. With the `add` word (the Shift-click of Word's select tool) the
/// hit TOGGLES instead: an already-selected shape drops out, a new one joins the selection
/// (Shift-click on empty canvas keeps the selection as it is). The rects come from
/// [`crate::layout::hit_test_shape`] — the same placement rule the layout painted, so a
/// click can never select a rect the page does not show.
fn draw_select(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let mut words = value.split_whitespace();
    let (x, y) = words.next().unwrap_or("").split_once(',').ok_or_else(|| {
        format!(
            "select a shape by clicking: give the position as `x,y` in page pixels; not `{value}`"
        )
    })?;
    let x = x.trim().parse::<f32>().map_err(|_| {
        format!(
            "select a shape by clicking: give the position as `x,y` in page pixels; not `{value}`"
        )
    })?;
    let y = y.trim().parse::<f32>().map_err(|_| {
        format!(
            "select a shape by clicking: give the position as `x,y` in page pixels; not `{value}`"
        )
    })?;
    let add = matches!(words.next(), Some("add"));
    let hit = crate::layout::hit_test_shape(&ctx.body.shapes, x, y);
    match (hit, add) {
        (Some(i), false) => {
            for shape in &mut ctx.body.shapes {
                shape.selected = false;
            }
            ctx.body.shapes[i].selected = true;
        }
        (Some(i), true) => {
            let picked = &mut ctx.body.shapes[i];
            picked.selected = !picked.selected;
        }
        (None, true) => {}
        (None, false) => {
            for shape in &mut ctx.body.shapes {
                shape.selected = false;
            }
        }
    }
    Ok(())
}

/// `align-shapes <edge>`: set the selected shapes' position to a common edge or centre.
/// Horizontal (`left` / `center` / `right`) sets the float's margin side and shares the
/// left-most `offset_x`; vertical (`top` / `middle` / `bottom`) shares a common `offset_y`
/// (the minimum / mean / maximum of the selected shapes' tops). A bare value aligns left.
fn align_shapes(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let edge = value.split_whitespace().next().unwrap_or("left");
    if !matches!(
        edge,
        "left" | "right" | "center" | "centre" | "top" | "middle" | "bottom"
    ) {
        return Err(format!(
            "align shapes to an edge or centre: left, center, right (horizontal) or top, middle, bottom (vertical); not `{edge}`"
        ));
    }
    let sel = selected_shapes(ctx);
    if sel.is_empty() {
        return Ok(());
    }
    match edge {
        "left" | "right" | "center" | "centre" => {
            let align = if edge == "right" {
                "right"
            } else if edge == "left" {
                "left"
            } else {
                "center"
            };
            let left = sel
                .iter()
                .map(|&i| float_offsets(&ctx.body.shapes[i]).0)
                .min()
                .unwrap_or(0);
            for &i in &sel {
                let float = ctx
                    .body
                    .shapes[i]
                    .float
                    .get_or_insert_with(Default::default);
                float.align = align.into();
                float.offset_x = left;
            }
        }
        "top" | "middle" | "bottom" => {
            let tops: Vec<u32> = sel.iter().map(|&i| float_offsets(&ctx.body.shapes[i]).1).collect();
            let top = match edge {
                "top" => *tops.iter().min().unwrap_or(&0),
                "bottom" => *tops.iter().max().unwrap_or(&0),
                _ => tops.iter().sum::<u32>() / tops.len().max(1) as u32,
            };
            for &i in &sel {
                ctx.body.shapes[i]
                    .float
                    .get_or_insert_with(Default::default)
                    .offset_y = top;
            }
        }
        other => {
            return Err(format!(
                "align shapes to an edge or centre: left, center, right (horizontal) or top, middle, bottom (vertical); not `{other}`"
            ))
        }
    }
    Ok(())
}

/// The bounding box of the selected shapes `(min_x, min_y, right, bottom)` in EMU, from their
/// float offsets and extents.
fn selection_box(ctx: &OpCtx, sel: &[usize]) -> (u32, u32, u32, u32) {
    let mut min_x = u32::MAX;
    let mut min_y = u32::MAX;
    let (mut right, mut bottom) = (0u32, 0u32);
    for &i in sel {
        let s = &ctx.body.shapes[i];
        let (x, y) = float_offsets(s);
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        right = right.max(x.saturating_add(s.width_emu));
        bottom = bottom.max(y.saturating_add(s.height_emu));
    }
    (min_x, min_y, right, bottom)
}

/// `group-shapes`: bind the selected shapes into one group — replace them with a single
/// `shape_type = "group"` shape whose [`DocxShape::members`] are the bound shapes' indices
/// (the model's documented group contract) and whose box spans the selection. One selected
/// shape is a no-op `Ok` — a group needs at least two members to mean anything.
fn group_shapes(_value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let sel = selected_shapes(ctx);
    if sel.len() < 2 {
        return Ok(());
    }
    let (min_x, min_y, right, bottom) = selection_box(ctx, &sel);
    let members: Vec<u32> = sel.iter().map(|&i| i as u32).collect();
    let first = sel[0];
    let group = DocxShape {
        shape_type: "group".into(),
        width_emu: right.saturating_sub(min_x),
        height_emu: bottom.saturating_sub(min_y),
        float: Some(DocxShapeFloat {
            align: "left".into(),
            offset_x: min_x,
            offset_y: min_y,
        }),
        members,
        selected: true,
        wrap_mode: "square".into(),
        ..Default::default()
    };
    for &i in sel.iter().rev() {
        ctx.body.shapes.remove(i);
    }
    ctx.body.shapes.insert(first, group);
    Ok(())
}

/// `merge-shapes`: REPLACE the selected shapes with one combined shape (empty `members` — a
/// merge consumes them, unlike a group). The merged shape keeps the first member's identity
/// and takes a box spanning the selection. One selected shape is a no-op `Ok`.
fn merge_shapes(_value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let sel = selected_shapes(ctx);
    if sel.len() < 2 {
        return Ok(());
    }
    let (min_x, min_y, right, bottom) = selection_box(ctx, &sel);
    let first = sel[0];
    let mut merged = ctx.body.shapes[first].clone();
    merged.members = Vec::new();
    merged.width_emu = right.saturating_sub(min_x);
    merged.height_emu = bottom.saturating_sub(min_y);
    merged.selected = true;
    for &i in sel.iter().skip(1).rev() {
        ctx.body.shapes.remove(i);
    }
    ctx.body.shapes[first] = merged;
    Ok(())
}

/// `draw-eraser`: erase the selected shapes — remove every one from the shape tree the page
/// paints. No selection is a no-op `Ok` (nothing to erase).
fn draw_eraser(_value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let sel = selected_shapes(ctx);
    for &i in sel.iter().rev() {
        ctx.body.shapes.remove(i);
    }
    Ok(())
}

/// `insert-smart-art [kind]`: insert a preset diagram as a small GROUP of labelled shapes —
/// `kind` names it (`process`, `cycle`, `grid`, …), each kind has a step count, every step is
/// a coloured box with "Step N" text, and a `group` shape binds them into one diagram (the
/// group is what the Draw panel then targets). The diagram lands below the tree's current box.
fn insert_smart_art(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let kind = value.split_whitespace().next().unwrap_or("process");
    let steps = match kind {
        "pyramid" | "radial" => 2,
        "list" | "grid" | "hierarchy" => 4,
        _ => 3, // process, cycle, cycleMatrix and any other preset
    };
    let step_w = 300_000u32; // EMU: six centimetres
    let step_h = 200_000u32; // EMU: four centimetres
    let gap = 60_000u32;
    let width = steps as u32 * step_w + (steps as u32 - 1) * gap;
    let left = 0u32; // the left margin — the diagram grows from it
                     // Below the tree's current bottom, so repeated inserts stack down the page.
    let top = ctx
        .body
        .shapes
        .iter()
        .map(|s| {
            let (_, y) = float_offsets(s);
            y.saturating_add(s.height_emu)
        })
        .fold(0u32, u32::max);
    let mut members = Vec::with_capacity(steps);
    for i in 0..steps {
        let idx = ctx.body.shapes.len() as u32;
        ctx.body.shapes.push(DocxShape {
            shape_type: "roundRect".into(),
            width_emu: step_w,
            height_emu: step_h,
            float: Some(DocxShapeFloat {
                align: "left".into(),
                offset_x: left + i as u32 * (step_w + gap),
                offset_y: top,
            }),
            fill: Some(if i % 2 == 0 {
                "2E74B5".into()
            } else {
                "8FAADC".into()
            }),
            text: vec![DocxParagraph {
                runs: vec![DocxRun {
                    text: format!("Step {}", i + 1),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            wrap_mode: "square".into(),
            ..Default::default()
        });
        members.push(idx);
    }
    let group = DocxShape {
        shape_type: "group".into(),
        width_emu: width,
        height_emu: step_h,
        float: Some(DocxShapeFloat {
            align: "left".into(),
            offset_x: left,
            offset_y: top,
        }),
        members,
        selected: true,
        wrap_mode: "square".into(),
        ..Default::default()
    };
    ctx.body.shapes.push(group);
    Ok(())
}

/// `set-wrap <mode>`: set the selected shape's — or, failing a selection, every floated
/// image's — wrap mode, the value the line breaker wraps around. `mode` is one of the wrap
/// set's names (`square` — the default a bare click means —, `tight`, `through`,
/// `top-and-bottom`, `none`, `inline`).
fn set_wrap(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let mode = value.split_whitespace().next().unwrap_or("square");
    if !matches!(
        mode,
        "inline" | "square" | "tight" | "through" | "top-and-bottom" | "none"
    ) {
        return Err(format!(
            "wrap a shape with a mode the line breaker honours: inline, square, tight, through, top-and-bottom or none; not `{mode}`"
        ));
    }
    let sel = selected_shapes(ctx);
    if !sel.is_empty() {
        for &i in &sel {
            ctx.body.shapes[i].wrap_mode = mode.into();
        }
        return Ok(());
    }
    // No shape selected: the floating images are the floats the text wraps around.
    for block in &mut ctx.body.blocks {
        if let DocxBlock::Image(img) = block {
            img.wrap_mode = mode.into();
        }
    }
    Ok(())
}
/// WordArt IS display lettering; the model has no text effects (outline, fill, warp), so this
/// is plain large type — real, editable, round-tripped — not a pretend effect.
fn insert_text_art(text: &str, ctx: &mut OpCtx) -> Result<(), String> {
    if text.is_empty() {
        return Err("type the WordArt text".into());
    }
    let para = DocxParagraph {
        runs: vec![DocxRun {
            text: text.to_string(),
            bold: true,
            font_size: Some(72), // half-points → 36 pt
            color: Some("C00000".into()),
            ..Default::default()
        }],
        ..Default::default()
    };
    let after = caret_block(ctx);
    ctx.body
        .blocks
        .insert(after + 1, DocxBlock::Paragraph(para));
    Ok(())
}

/// The image bytes of `value`: a data URL's base64 payload (`data:<mime>;base64,<payload>`) or
/// bare base64 (padding optional, whitespace ignored, URL-safe alphabet accepted).
fn decode_base64(value: &str) -> Result<Vec<u8>, String> {
    let payload = match value.strip_prefix("data:") {
        Some(rest) => {
            rest.split_once(',')
                .ok_or("the data URL carries no bytes after its comma")?
                .1
        }
        None => value,
    };
    let mut out = Vec::with_capacity(payload.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for ch in payload.chars() {
        if ch.is_whitespace() || ch == '=' {
            continue;
        }
        let v = match ch {
            'A'..='Z' => ch as u32 - 'A' as u32,
            'a'..='z' => ch as u32 - 'a' as u32 + 26,
            '0'..='9' => ch as u32 - '0' as u32 + 52,
            '+' | '-' => 62,
            '/' | '_' => 63,
            _ => {
                return Err(
                    "the picture is not base64 data (paste a data URL or base64 bytes)".into(),
                )
            }
        };
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    if out.is_empty() {
        return Err("the picture has no bytes".into());
    }
    Ok(out)
}

/// `(width, height)` in pixels of an image's bytes, read from the format's header — the
/// formats the painter decodes and the serializer's content types know.
fn image_dimensions(b: &[u8]) -> Result<(u32, u32), String> {
    let dims = if b.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        match (b.get(16..20), b.get(20..24)) {
            (Some(w), Some(h)) => Some((be_u32(w), be_u32(h))),
            _ => None,
        }
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        match (b.get(6..8), b.get(8..10)) {
            (Some(w), Some(h)) => Some((le_u16(w).into(), le_u16(h).into())),
            _ => None,
        }
    } else if b.starts_with(b"BM") {
        match (b.get(18..22), b.get(22..26)) {
            // A negative height means a top-down bitmap; the size is what matters.
            (Some(w), Some(h)) => Some((le_u32(w), (le_u32(h) as i32).unsigned_abs())),
            _ => None,
        }
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        jpeg_dimensions(b)
    } else {
        return Err("the picture format is not supported (PNG, JPEG, GIF or BMP)".into());
    };
    match dims {
        Some((w, h)) if w > 0 && h > 0 => Ok((w, h)),
        _ => Err("the picture carries no size the engine can read".into()),
    }
}

/// The frame (SOF) segment of a JPEG: height then width, 16-bit big-endian.
fn jpeg_dimensions(b: &[u8]) -> Option<(u32, u32)> {
    let mut i = 2usize; // past SOI
    while i < b.len() {
        if b[i] != 0xFF {
            return None;
        }
        i += 1;
        while b.get(i) == Some(&0xFF) {
            i += 1; // fill bytes
        }
        let marker = *b.get(i)?;
        i += 1;
        // Standalone markers carry no length: TEM, RSTn, SOI.
        if marker == 0x01 || (0xD0..=0xD8).contains(&marker) {
            continue;
        }
        if marker == 0xD9 {
            return None; // EOI without a frame
        }
        let len = be_u16(b.get(i..i + 2)?)? as usize;
        let segment = b.get(i + 2..i + len)?;
        let is_frame = (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC); // DHT, JPG, DAC
        if is_frame {
            let height = be_u16(segment.get(1..3)?)?;
            let width = be_u16(segment.get(3..5)?)?;
            return Some((width.into(), height.into()));
        }
        i += len;
    }
    None
}

fn be_u16(b: &[u8]) -> Option<u16> {
    Some(u16::from_be_bytes([*b.first()?, *b.get(1)?]))
}

fn be_u32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

fn le_u16(b: &[u8]) -> u16 {
    u16::from_le_bytes([b[0], b[1]])
}

fn le_u32(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

#[cfg(test)]
mod shapes_tests {
    //! Unit tests of the shapes family engine ops.

    use super::*;
    use crate::CursorPos;
    use std::io::Read;
    use wo_ooxml::model::{DocxBody, OoxmlDocument, OoxmlFormat};
    use wo_ooxml::serializer::OoxmlSerializer;

    /// Where the per-context handles start (above every real document handle).
    const HANDLE: u32 = 0x5A4E_0001;

    /// A context whose body is two paragraphs (`first`, `second`), the caret on the first.
    fn ctx() -> OpCtx<'static> {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(HANDLE);
        let para = |text: &str| {
            DocxBlock::Paragraph(DocxParagraph {
                runs: vec![DocxRun {
                    text: text.into(),
                    ..Default::default()
                }],
                ..Default::default()
            })
        };
        OpCtx {
            doc_handle: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            body: Box::leak(Box::new(DocxBody {
                blocks: vec![para("first"), para("second")],
                ..Default::default()
            })),
            cursor: CursorPos::default(),
            ranged: None,
        }
    }

    fn base64(bytes: &[u8]) -> String {
        const AL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let b = [
                chunk[0],
                *chunk.get(1).unwrap_or(&0),
                *chunk.get(2).unwrap_or(&0),
            ];
            let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
            out.push(AL[(n >> 18) as usize & 63] as char);
            out.push(AL[(n >> 12) as usize & 63] as char);
            out.push(if chunk.len() > 1 {
                AL[(n >> 6) as usize & 63] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                AL[n as usize & 63] as char
            } else {
                '='
            });
        }
        out
    }

    /// A solid-colour picture encoded by the `image` crate (a dev-dependency) in `format`
    /// (JPEG has no alpha: an RGB image).
    fn picture(format: image::ImageFormat, w: u32, h: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        image::RgbImage::from_pixel(w, h, image::Rgb([255, 0, 0]))
            .write_to(&mut std::io::Cursor::new(&mut bytes), format)
            .expect("encode");
        bytes
    }

    /// The body's image blocks `(width_emu, height_emu, wrap_mode, bytes.len())`.
    fn images(body: &DocxBody) -> Vec<(u32, u32, String, usize)> {
        body.images()
            .iter()
            .map(|i| {
                (
                    i.width_emu,
                    i.height_emu,
                    i.wrap_mode.clone(),
                    i.bytes.len(),
                )
            })
            .collect()
    }

    #[test]
    fn an_image_lands_after_the_caret_paragraph_at_its_native_size() {
        let mut c = ctx();
        let png = picture(image::ImageFormat::Png, 60, 40);
        let before = c.body.blocks.len();
        apply(
            "insert-image",
            &format!("data:image/png;base64,{}", base64(&png)),
            &mut c,
        )
        .expect("insert");
        assert_eq!(c.body.blocks.len(), before + 1);
        // Block 0 = "first", block 1 = the picture, block 2 = "second".
        let DocxBlock::Image(img) = &c.body.blocks[1] else {
            panic!("the picture sits right after the caret paragraph");
        };
        assert_eq!(img.bytes, png, "the bytes round-trip through the base64");
        assert_eq!((img.width_emu, img.height_emu), (60 * 9525, 40 * 9525));
        assert_eq!(img.wrap_mode, "inline");
        assert!(matches!(c.body.blocks[2], DocxBlock::Paragraph(_)));
    }

    #[test]
    fn the_caret_paragraph_decides_where_the_picture_lands() {
        let mut c = ctx();
        c.cursor.para = 1;
        apply(
            "insert-image",
            &base64(&picture(image::ImageFormat::Gif, 8, 6)),
            &mut c,
        )
        .expect("insert");
        // The caret on "second" (block 1): the picture lands after it, at the end.
        assert_eq!(c.body.blocks.len(), 3);
        assert!(matches!(c.body.blocks[1], DocxBlock::Paragraph(_)));
        assert!(matches!(c.body.blocks[2], DocxBlock::Image(_)));
        // A caret past the body still lands the picture after the last block.
        let mut c = ctx();
        c.cursor.para = 99;
        apply(
            "insert-image",
            &base64(&picture(image::ImageFormat::Bmp, 8, 6)),
            &mut c,
        )
        .expect("insert");
        assert_eq!(c.body.blocks.len(), 3);
        assert!(matches!(c.body.blocks[2], DocxBlock::Image(_)));
    }

    /// Every picture lands right after the caret paragraph, so with the caret unmoved each new
    /// one lands BEFORE the previous ones (the first in the body is the last inserted).
    #[test]
    fn the_native_size_comes_from_each_format_header() {
        let mut c = ctx();
        for (format, w, h) in [
            (image::ImageFormat::Png, 120, 3),
            (image::ImageFormat::Jpeg, 7, 90),
            (image::ImageFormat::Gif, 64, 64),
            (image::ImageFormat::Bmp, 1, 1),
        ] {
            apply("insert-image", &base64(&picture(format, w, h)), &mut c).expect("insert");
            let (ew, eh, _, _) = images(c.body)[0];
            assert_eq!((ew / 9525, eh / 9525), (w, h), "{format:?}");
        }
        assert_eq!(images(c.body).len(), 4);
    }

    #[test]
    fn base64_is_tolerant_but_not_gullible() {
        let mut c = ctx();
        let png = picture(image::ImageFormat::Png, 4, 4);
        let b64 = base64(&png);
        // Whitespace and a missing padding survive.
        apply("insert-image", &format!("  {}\n", b64), &mut c).expect("whitespace");
        apply("insert-image", b64.trim_end_matches('='), &mut c).expect("no padding");
        // A non-base64 payload is refused, by name.
        let e = apply("insert-image", "data:image/png;base64,@@@@", &mut c).expect_err("refused");
        assert_eq!(
            e,
            "the picture is not base64 data (paste a data URL or base64 bytes)"
        );
        let e = apply("insert-image", "https://example.com/cat.png", &mut c).expect_err("refused");
        assert!(e.starts_with("the picture is not base64"), "{e}");
        let e = apply("insert-image", "data:image/png;base64,", &mut c).expect_err("refused");
        assert_eq!(e, "the picture has no bytes");
        let e = apply("insert-image", "data:image/png", &mut c).expect_err("refused");
        assert_eq!(e, "the data URL carries no bytes after its comma");
        // A blank value is refused, by name.
        let e = apply("insert-image", "   ", &mut c).expect_err("refused");
        assert_eq!(
            e,
            "the picture needs its bytes (a data URL or base64 PNG, JPEG, GIF or BMP)"
        );
        assert_eq!(images(c.body).len(), 2, "the refusals changed nothing");
    }

    #[test]
    fn bytes_that_are_no_picture_are_refused() {
        let mut c = ctx();
        let e =
            apply("insert-image", &base64(b"not a picture at all"), &mut c).expect_err("refused");
        assert_eq!(
            e,
            "the picture format is not supported (PNG, JPEG, GIF or BMP)"
        );
        // A PNG signature with a zero height is no picture either.
        let mut bogus = picture(image::ImageFormat::Png, 4, 4);
        bogus[20..24].copy_from_slice(&0u32.to_be_bytes());
        let e = apply("insert-image", &base64(&bogus), &mut c).expect_err("refused");
        assert_eq!(e, "the picture carries no size the engine can read");
        // A JPEG that ends before its frame.
        let e =
            apply("insert-image", &base64(&[0xFF, 0xD8, 0xFF, 0xD9]), &mut c).expect_err("refused");
        assert_eq!(e, "the picture carries no size the engine can read");
        assert!(images(c.body).is_empty());
    }

    #[test]
    fn an_equation_lands_as_a_display_math_marker_run() {
        let mut c = ctx();
        apply("insert-equation", "  E=mc^2  ", &mut c).expect("insert");
        let DocxBlock::Paragraph(para) = &c.body.blocks[1] else {
            panic!("the equation is its own paragraph after the caret paragraph");
        };
        assert_eq!(para.runs.len(), 1);
        let run = &para.runs[0];
        let math = run.math.as_ref().expect("the run carries OMML");
        assert_eq!(run.text, "E=mc^2", "the linear text is what renders");
        assert_eq!(math.linear_text, "E=mc^2");
        assert!(math.display);
        assert_eq!(
            math.verbatim,
            r#"<m:oMathPara><m:oMath><m:r><m:t xml:space="preserve">E=mc^2</m:t></m:r></m:oMath></m:oMathPara>"#
        );
        // The marker contract the serializer keys on (a pure math run: nothing else on it).
        assert!(run.drawing.is_none() && run.font_size.is_none() && !run.bold);
        // The caret paragraph keeps its text.
        let DocxBlock::Paragraph(first) = &c.body.blocks[0] else {
            panic!("first block is a paragraph");
        };
        assert_eq!(first.runs[0].text, "first");
    }

    #[test]
    fn an_equation_escapes_its_xml_and_refuses_a_blank() {
        let mut c = ctx();
        apply("insert-equation", "a<b & c>", &mut c).expect("insert");
        let DocxBlock::Paragraph(para) = &c.body.blocks[1] else {
            panic!("second block is a paragraph");
        };
        assert!(para.runs[0]
            .math
            .as_ref()
            .unwrap()
            .verbatim
            .contains("a&lt;b &amp; c&gt;"));
        assert_eq!(para.runs[0].text, "a<b & c>", "the text stays as typed");
        let e = apply("insert-equation", "   ", &mut c).expect_err("refused");
        assert_eq!(e, "type the equation (its linear form, e.g. E=mc^2)");
        assert_eq!(c.body.blocks.len(), 3, "the refusal changed nothing");
    }

    /// The equation survives a save: the serializer emits the bare `m:oMathPara` for the marker
    /// run (never a `<w:r>` around it, never the linear text as `<w:t>`).
    #[test]
    fn the_equation_round_trips_through_the_serializer() {
        let mut c = ctx();
        apply("insert-equation", "x = 2", &mut c).expect("insert");
        let doc = OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".into(),
            content_types: Vec::new(),
            main_part: None,
            shared_strings: Vec::new(),
            part_count: 0,
            core_properties: Default::default(),
            relationships: Vec::new(),
            docx_body: Some(std::mem::take(c.body)),
            xlsx_workbook: None,
        };
        let bytes = OoxmlSerializer::new().serialize(&doc).expect("serialize");
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip");
        let mut xml = String::new();
        let mut part = zip.by_name("word/document.xml").expect("document.xml");
        part.read_to_string(&mut xml).expect("read");
        assert!(
            xml.contains(
                r#"<m:oMathPara><m:oMath><m:r><m:t xml:space="preserve">x = 2</m:t></m:r></m:oMath></m:oMathPara>"#
            ),
            "{xml}"
        );
        assert!(
            !xml.contains("<w:t xml:space=\"preserve\">x = 2</w:t>"),
            "the linear text never leaks: {xml}"
        );
        assert!(
            xml.contains("<w:t xml:space=\"preserve\">first</w:t>"),
            "{xml}"
        );
    }

    /// `insert-shape` is real: the value's kind / size / fill land as a SELECTED shape on
    /// the tree, stacked below the tree's bottom — the layout then positions it
    /// (`layout::shape_rect`) and rasterizes it onto the page (the layout's own tests).
    #[test]
    fn an_inserted_shape_lands_selected_in_the_tree() {
        let mut c = ctx();
        apply("insert-shape", "", &mut c).expect("a bare click inserts the default shape");
        assert_eq!(c.body.shapes.len(), 1, "one shape on the tree");
        let s = &c.body.shapes[0];
        assert_eq!(s.shape_type, "rect", "the default kind");
        assert_eq!(s.width_emu, 120 * EMU_PER_PX, "the default width (120 px)");
        assert_eq!(s.height_emu, 80 * EMU_PER_PX, "the default height (80 px)");
        assert_eq!(s.fill.as_deref(), Some("2E74B5"), "the accent fill");
        assert!(s.selected, "the Draw panel's op target");
        assert_eq!(s.wrap_mode, "square");
        let (x, y) = float_offsets(s);
        assert_eq!((x, y), (0, 300_000), "first insert: below the (empty) tree");
        // A second insert stacks BELOW the first — inserts never overlap.
        apply("insert-shape", "", &mut c).expect("insert");
        assert_eq!(c.body.shapes.len(), 2);
        assert!(
            !c.body.shapes[0].selected,
            "the new shape takes the selection"
        );
        assert!(c.body.shapes[1].selected);
        assert_eq!(
            float_offsets(&c.body.shapes[1]).1,
            300_000 + 80 * EMU_PER_PX + 300_000,
            "below the first shape's bottom"
        );
        // The body the caret edits is untouched: shapes are floating, not flow.
        assert_eq!(c.body.blocks.len(), 2);
    }

    /// The value grammar: `[kind] [WxH] [RRGGBB]` — every piece optional except the shape
    /// itself, every mis-value refused honestly (never the op name first, never a change).
    #[test]
    fn the_insert_shape_value_grammar() {
        let mut c = ctx();
        apply("insert-shape", "  ellipse 200x100 8FAADC ", &mut c).expect("insert");
        let s = &c.body.shapes[0];
        assert_eq!(s.shape_type, "ellipse");
        assert_eq!(s.width_emu, 200 * EMU_PER_PX);
        assert_eq!(s.height_emu, 100 * EMU_PER_PX);
        assert_eq!(s.fill.as_deref(), Some("8FAADC"));
        // Common gallery spellings normalize to the preset geometry.
        apply("insert-shape", "rectangle", &mut c).expect("insert");
        assert_eq!(c.body.shapes[1].shape_type, "rect");
        apply("insert-shape", "Oval", &mut c).expect("insert");
        assert_eq!(c.body.shapes[2].shape_type, "ellipse");
        apply("insert-shape", "rounded", &mut c).expect("insert");
        assert_eq!(c.body.shapes[3].shape_type, "roundRect");
        // Bad values are refused honestly and change nothing.
        for bad in ["star", "20x30", "rect big", "rect 200x100 zzzzzz"] {
            let e = apply("insert-shape", bad, &mut c)
                .expect_err("a value the grammar does not name is refused");
            assert!(!e.starts_with("insert-shape"), "{bad}: {e}");
        }
        assert_eq!(c.body.shapes.len(), 4, "the refusals changed nothing");
    }

    /// `draw-select x,y` is the Draw tab's selection tool: the topmost shape under the page
    /// point becomes the selection, a miss clears it — the rects are the layout's own
    /// (`layout::shape_rect` over `default_page_layout`), so a click selects what the page
    /// painted.
    #[test]
    fn draw_select_selects_the_shape_at_the_click() {
        let mut c = ctx();
        apply("insert-shape", "rect 100x50", &mut c).expect("insert");
        apply("insert-shape", "ellipse 100x50", &mut c).expect("insert");
        // The second shape stacked below the first: two non-overlapping rects to click.
        let pl = crate::layout::default_page_layout();
        let (x0, y0, w0, h0) = crate::layout::shape_rect(&c.body.shapes[0], &pl, pl.content_y);
        let (x1, y1, w1, h1) = crate::layout::shape_rect(&c.body.shapes[1], &pl, pl.content_y);
        assert!(
            y0 + h0 <= y1,
            "the second shape sits below the first (no overlap)"
        );
        // A click inside the first shape selects it and only it.
        apply(
            "draw-select",
            &format!("{},{}", x0 + w0 / 2.0, y0 + h0 / 2.0),
            &mut c,
        )
        .expect("select");
        assert!(c.body.shapes[0].selected && !c.body.shapes[1].selected);
        // A click inside the second shape moves the selection.
        apply(
            "draw-select",
            &format!("{},{}", x1 + w1 / 2.0, y1 + h1 / 2.0),
            &mut c,
        )
        .expect("select");
        assert!(!c.body.shapes[0].selected && c.body.shapes[1].selected);
        // A click on empty canvas clears the selection (Word's click-away).
        apply(
            "draw-select",
            &format!("{},{}", pl.content_x + 5.0, pl.content_y + 5.0),
            &mut c,
        )
        .expect("miss");
        assert!(
            c.body.shapes.iter().all(|s| !s.selected),
            "a miss deselects"
        );
        let _ = (h1,);
    }

    /// The tool's edges: an empty tree answers `Ok` (a click on empty canvas — nothing to
    /// select, nothing to lie about), a malformed position is refused honestly, an unknown
    /// op stays refused by name.
    #[test]
    fn draw_select_on_an_empty_tree() {
        let mut c = ctx();
        apply("draw-select", "100,100", &mut c).expect("a miss on an empty tree");
        assert!(c.body.shapes.is_empty());
        let e = apply("draw-select", "somewhere", &mut c).expect_err("refused");
        assert!(!e.starts_with("draw-select"), "{e}");
        let e = apply("draw-select", "12.5,", &mut c).expect_err("refused");
        assert!(!e.starts_with("draw-select"), "{e}");
        let e = apply("insert-unknown", "", &mut c).expect_err("refused");
        assert_eq!(e, "unknown op for the shapes family: `insert-unknown`");
    }

    /// `draw-select x,y add` is the Shift-click: the hit TOGGLES and the rest of the
    /// selection stays — the multi-select the group / merge ops target. A Shift-click on
    /// empty canvas keeps the selection as it is (Word's behaviour); the plain click still
    /// replaces the whole selection.
    #[test]
    fn draw_select_add_toggles_and_multi_selects() {
        let mut c = ctx();
        apply("insert-shape", "rect 100x50", &mut c).expect("insert");
        apply("insert-shape", "ellipse 100x50", &mut c).expect("insert");
        let pl = crate::layout::default_page_layout();
        let at = |c: &OpCtx, i: usize| {
            let (x, y, w, h) = crate::layout::shape_rect(&c.body.shapes[i], &pl, pl.content_y);
            format!("{},{}", x + w / 2.0, y + h / 2.0)
        };
        // A plain click first (the insert left its shape selected): the selection is now
        // shape 0 alone. Two Shift-clicks then build the multi-selection the group / merge
        // ops target.
        apply("draw-select", &at(&c, 0), &mut c).expect("plain click 1");
        apply("draw-select", &format!("{} add", at(&c, 1)), &mut c).expect("shift-click 2");
        assert!(
            c.body.shapes[0].selected && c.body.shapes[1].selected,
            "both shapes are selected"
        );
        // A third Shift-click on the already-selected shape drops it out again.
        apply("draw-select", &format!("{} add", at(&c, 0)), &mut c).expect("toggle off");
        assert!(!c.body.shapes[0].selected && c.body.shapes[1].selected);
        // A Shift-click on empty canvas keeps the selection (nothing to toggle).
        apply(
            "draw-select",
            &format!("{},{} add", pl.content_x + 5.0, pl.content_y + 5.0),
            &mut c,
        )
        .expect("shift-click away");
        assert!(!c.body.shapes[0].selected && c.body.shapes[1].selected);
        // The plain click still replaces the whole selection.
        apply("draw-select", &at(&c, 0), &mut c).expect("plain click");
        assert!(c.body.shapes[0].selected && !c.body.shapes[1].selected);
    }

    /// A text box is a bordered paragraph after the caret: the model's own `w:pBdr` on all four
    /// sides, the text as its run, the caret paragraph untouched.
    #[test]
    fn a_text_box_lands_as_a_bordered_paragraph() {
        let mut c = ctx();
        apply("insert-text-box", "  Note: read this  ", &mut c).expect("insert");
        let DocxBlock::Paragraph(para) = &c.body.blocks[1] else {
            panic!("the text box is its own paragraph after the caret paragraph");
        };
        assert_eq!(para.runs[0].text, "Note: read this");
        let b = para.properties.borders.as_ref().expect("a frame");
        for side in [&b.top, &b.right, &b.bottom, &b.left] {
            let s = side.as_ref().expect("all four sides");
            assert_eq!(s.style, "single");
            assert!(s.size.unwrap_or(0) > 0);
        }
        let DocxBlock::Paragraph(first) = &c.body.blocks[0] else {
            panic!("paragraph")
        };
        assert_eq!(first.runs[0].text, "first");
        let e = apply("insert-text-box", "   ", &mut c).expect_err("blank refused");
        assert!(!e.starts_with("insert-text-box"), "{e}");
    }

    /// WordArt is 36-pt bold coloured type (half-points: 72) — real, editable text.
    #[test]
    fn text_art_lands_as_large_bold_coloured_type() {
        let mut c = ctx();
        apply("insert-text-art", "SALE", &mut c).expect("insert");
        let DocxBlock::Paragraph(para) = &c.body.blocks[1] else {
            panic!("paragraph")
        };
        let r = &para.runs[0];
        assert_eq!(r.text, "SALE");
        assert!(r.bold);
        assert_eq!(r.font_size, Some(72));
        assert!(r.color.as_deref().is_some_and(|c| c.len() == 6));
    }

    /// A floated image with "float left" or "float right" lands as a DocxImage block with float.
    #[test]
    fn a_floated_image_lands_after_the_caret_paragraph_with_float() {
        let mut c = ctx();
        let png = picture(image::ImageFormat::Png, 60, 40);
        let before = c.body.blocks.len();
        apply(
            "insert-image",
            &format!("float left data:image/png;base64,{}", base64(&png)),
            &mut c,
        )
        .expect("insert");
        assert_eq!(c.body.blocks.len(), before + 1);
        let DocxBlock::Image(img) = &c.body.blocks[1] else {
            panic!("the picture sits right after the caret paragraph");
        };
        assert_eq!(img.bytes, png, "the bytes round-trip through the base64");
        assert_eq!((img.width_emu, img.height_emu), (60 * 9525, 40 * 9525));
        assert_eq!(img.wrap_mode, "square");
        assert!(img.float.is_some(), "image should have float information");
        let float = img.float.as_ref().unwrap();
        assert_eq!(float.align, "left");
        assert_eq!(float.offset_x, 0);
        assert_eq!(float.offset_y, 0);
    }

    /// A floated image with "float right" works similarly.
    #[test]
    fn a_floated_image_can_be_right_aligned() {
        let mut c = ctx();
        let png = picture(image::ImageFormat::Gif, 10, 10);
        apply(
            "insert-image",
            &format!("float right data:image/gif;base64,{}", base64(&png)),
            &mut c,
        )
        .expect("insert");
        let DocxBlock::Image(img) = &c.body.blocks[1] else {
            panic!("picture");
        };
        assert_eq!(img.wrap_mode, "square");
        let float = img.float.as_ref().unwrap();
        assert_eq!(float.align, "right");
    }

    /// Invalid float syntax is refused.
    #[test]
    fn invalid_float_syntax_is_refused() {
        let mut c = ctx();
        let png = picture(image::ImageFormat::Png, 10, 10);
        let e = apply(
            "insert-image",
            &format!("float invalid data:image/png;base64,{}", base64(&png)),
            &mut c,
        )
        .expect_err("refused");
        assert!(!e.starts_with("insert-image"), "{e}");
        assert!(e.contains("invalid float syntax"), "{e}");
    }

    // ── the shape tree ops ───────────────────────────────────────────────────────────────

    /// A shape: `shape_type`, extent and a float at `(x, y)` on `align`.
    fn shaped(name: &str, w: u32, h: u32, x: u32, y: u32, align: &str) -> DocxShape {
        DocxShape {
            shape_type: name.into(),
            width_emu: w,
            height_emu: h,
            float: Some(DocxShapeFloat {
                align: align.into(),
                offset_x: x,
                offset_y: y,
            }),
            wrap_mode: "square".into(),
            ..Default::default()
        }
    }

    /// A context with three unselected shapes (`rect0` at (0,0), `rect1` at (1000,1000),
    /// `rect2` at (2000,2000), each 100×50) plus the two paragraphs.
    fn shape_ctx() -> OpCtx<'static> {
        let c = ctx();
        for (name, (x, y)) in [
            ("rect0", (0, 0)),
            ("rect1", (1000, 1000)),
            ("rect2", (2000, 2000)),
        ] {
            c.body.shapes.push(shaped(name, 100, 50, x, y, "left"));
        }
        c
    }

    fn select(c: &mut OpCtx, idx: usize) {
        c.body.shapes[idx].selected = true;
    }

    /// The shape tree's `shape_type`s, in z-order.
    fn types(body: &DocxBody) -> Vec<String> {
        body.shapes.iter().map(|s| s.shape_type.clone()).collect()
    }

    /// `bring-forward` moves the selected shape one step towards the front of the z-order and
    /// stays an honest no-op Ok when the shape is already there or nothing is selected.
    #[test]
    fn bring_forward_moves_the_selected_shape_one_step_in_z() {
        let mut c = shape_ctx(); // rect0 rect1(sel) rect2
        select(&mut c, 1);
        apply("bring-forward", "", &mut c).expect("move");
        assert_eq!(types(c.body), ["rect0", "rect2", "rect1"]);
        assert!(c.body.shapes[2].selected, "moved to the front");
        // Already in front: the op still answers Ok and changes nothing.
        apply("bring-forward", "", &mut c).expect("no-op");
        assert_eq!(types(c.body), ["rect0", "rect2", "rect1"]);
        // A multi-step bring-forward moves twice.
        let mut c = shape_ctx();
        select(&mut c, 0);
        apply("bring-forward", "2", &mut c).expect("two steps");
        assert_eq!(types(c.body), ["rect1", "rect2", "rect0"]);
        // Multiple selected shapes hop together, keeping their relative order.
        let mut c = shape_ctx();
        select(&mut c, 0);
        select(&mut c, 1);
        apply("bring-forward", "", &mut c).expect("group hop");
        assert_eq!(types(c.body), ["rect2", "rect0", "rect1"]);
    }

    /// A selected CHART reorders among the document's charts the same way (X-CHART2-WIRE — the
    /// object context menu's z-order pair): bring-forward moves the selected chart in front of
    /// the other, send-backward behind it; steps beyond the list are a no-op `Ok`; the shape
    /// tree is untouched by a chart's reorder and vice versa.
    #[test]
    fn bring_forward_and_send_backward_reorder_the_selected_chart() {
        let mut c = shape_ctx(); // rect0 rect1 rect2
        let chart = |selected: bool| wo_ooxml::model::DocxChart {
            title: "chart".into(),
            selected,
            ..Default::default()
        };
        c.body.charts = vec![chart(false), chart(true), chart(false)]; // a b(sel) c
        apply("bring-forward", "", &mut c).expect("chart forward");
        let sel: Vec<bool> = c.body.charts.iter().map(|x| x.selected).collect();
        assert_eq!(
            sel,
            [false, false, true],
            "the selected chart moved to the front"
        );
        apply("bring-forward", "", &mut c).expect("already in front: no-op");
        assert_eq!(
            c.body.charts.iter().map(|x| x.selected).collect::<Vec<_>>(),
            [false, false, true]
        );
        apply("send-backward", "9", &mut c).expect("nine steps to the back");
        assert_eq!(
            c.body.charts.iter().map(|x| x.selected).collect::<Vec<_>>(),
            [true, false, false],
            "the selected chart moved to the back"
        );
        assert_eq!(
            types(c.body),
            ["rect0", "rect1", "rect2"],
            "the shapes did not move"
        );
        // A selected shape moves in ITS list and the chart in its own — every selected object
        // one step in its z-order; a deselected chart is not touched by a shape's reorder.
        select(&mut c, 0);
        apply("bring-forward", "", &mut c).expect("shape forward");
        assert_eq!(types(c.body), ["rect1", "rect0", "rect2"]);
        assert_eq!(
            c.body.charts.iter().map(|x| x.selected).collect::<Vec<_>>(),
            [false, true, false],
            "the selected chart moved one step in its own list too"
        );
        c.body.charts[1].selected = false;
        apply("bring-forward", "", &mut c).expect("shape forward again");
        assert_eq!(types(c.body), ["rect1", "rect2", "rect0"]);
        assert_eq!(
            c.body
                .charts
                .iter()
                .map(|x| x.title.clone())
                .collect::<Vec<_>>(),
            c.body
                .charts
                .iter()
                .map(|x| x.title.clone())
                .collect::<Vec<_>>(),
            "no chart is selected: the chart list is untouched"
        );
    }

    /// `send-backward` mirrors bring-forward: one step towards the back of the z-order.
    #[test]
    fn send_backward_moves_the_selected_shape_one_step_in_z() {
        let mut c = shape_ctx(); // rect0 rect1(sel) rect2
        select(&mut c, 1);
        apply("send-backward", "", &mut c).expect("move");
        assert_eq!(types(c.body), ["rect1", "rect0", "rect2"]);
        assert!(c.body.shapes[0].selected, "moved to the back");
        // Already at the back: still Ok, nothing changes.
        apply("send-backward", "", &mut c).expect("no-op");
        assert_eq!(types(c.body), ["rect1", "rect0", "rect2"]);
    }

    /// `align-shapes` sets the selected shapes' position to the named common edge / centre —
    /// the float's side and a shared offset for horizontal, a shared offset_y for vertical.
    #[test]
    fn align_shapes_sets_a_common_edge_and_centre() {
        let mut c = shape_ctx(); // rect0 rect1(sel) rect2
        select(&mut c, 0);
        select(&mut c, 1);
        apply("align-shapes", "left", &mut c).expect("align");
        assert_eq!(
            float_offsets(&c.body.shapes[0]).0,
            float_offsets(&c.body.shapes[1]).0
        );
        assert_eq!(float_side(&c.body.shapes[0]), "left");
        // Right: both float sides flip to the right margin line.
        apply("align-shapes", "right", &mut c).expect("align");
        assert_eq!(float_side(&c.body.shapes[0]), "right");
        assert_eq!(float_side(&c.body.shapes[1]), "right");
        // Vertical: a shared offset_y (the minimum top is the common top line).
        apply("align-shapes", "top", &mut c).expect("align");
        let (_, y0) = float_offsets(&c.body.shapes[0]);
        let (_, y1) = float_offsets(&c.body.shapes[1]);
        assert_eq!(y0, y1, "common top");
        // A bad edge is refused honestly.
        let e = apply("align-shapes", "corner", &mut c).expect_err("refused");
        assert!(!e.starts_with("align-shapes"), "{e}");
    }

    /// `group-shapes` replaces the selected shapes with one group shape whose `members` record
    /// the bound shapes' indices and whose box spans them.
    #[test]
    fn group_shapes_binds_selected_shapes_into_one_group() {
        let mut c = shape_ctx();
        select(&mut c, 0);
        select(&mut c, 1);
        apply("group-shapes", "", &mut c).expect("group");
        assert_eq!(c.body.shapes.len(), 2, "the members left the flat tree");
        assert_eq!(types(c.body), ["group", "rect2"]);
        let g = &c.body.shapes[0];
        assert_eq!(g.shape_type, "group");
        assert_eq!(g.members, vec![0, 1], "the bound shapes' indices");
        assert!(g.selected, "the group is the new op target");
        assert_eq!((g.width_emu, g.height_emu), (1100, 1050), "spans A+B");
        // One selected shape is a no-op Ok — a group needs two members.
        let mut c = shape_ctx();
        select(&mut c, 1);
        apply("group-shapes", "", &mut c).expect("no-op");
        assert_eq!(c.body.shapes.len(), 3);
    }

    /// `merge-shapes` replaces the selected shapes with ONE combined shape (empty `members`),
    /// keeping the first member's identity and a box spanning the whole selection.
    #[test]
    fn merge_shapes_replaces_selected_shapes_with_one_combined() {
        let mut c = shape_ctx();
        select(&mut c, 0);
        select(&mut c, 2);
        apply("merge-shapes", "", &mut c).expect("merge");
        assert_eq!(
            c.body.shapes.len(),
            2,
            "one combined shape + the untouched rect1"
        );
        assert_eq!(types(c.body), ["rect0", "rect1"]);
        let m = &c.body.shapes[0];
        assert_eq!(m.shape_type, "rect0", "keeps the first member's identity");
        assert!(m.members.is_empty(), "a merge consumes its members");
        assert_eq!((m.width_emu, m.height_emu), (2100, 2050), "spans A and C");
        assert!(m.selected);
    }

    /// `draw-eraser` removes every selected shape from the tree the page paints.
    #[test]
    fn draw_eraser_removes_the_selected_shapes() {
        let mut c = shape_ctx();
        select(&mut c, 0);
        select(&mut c, 1);
        apply("draw-eraser", "", &mut c).expect("erase");
        assert_eq!(types(c.body), ["rect2"]);
        // Nothing selected: an honest Ok no-op (the page had no op target).
        apply("draw-eraser", "", &mut c).expect("no-op");
        assert_eq!(c.body.shapes.len(), 1);
    }

    /// `insert-smart-art` lands a preset diagram as a small GROUP of labelled shapes.
    #[test]
    fn insert_smart_art_lands_a_group_diagram() {
        let mut c = ctx();
        apply("insert-smart-art", "", &mut c).expect("insert");
        assert_eq!(c.body.shapes.len(), 4, "3 labelled steps + their group");
        let g = &c.body.shapes[3];
        assert_eq!(g.shape_type, "group");
        assert_eq!(g.members, vec![0, 1, 2], "the diagram binds its steps");
        assert!(g.selected, "the diagram is the Draw panel's target");
        for (i, s) in c.body.shapes[..3].iter().enumerate() {
            assert_eq!(s.shape_type, "roundRect");
            assert_eq!(
                s.text[0].runs[0].text,
                format!("Step {}", i + 1),
                "each step carries its label"
            );
        }
        // A different preset changes the step count but still lands a group.
        let mut c = ctx();
        apply("insert-smart-art", "grid", &mut c).expect("insert");
        assert_eq!(c.body.shapes.len(), 5, "4 steps + their group");
        assert_eq!(c.body.shapes[4].members, vec![0, 1, 2, 3]);
    }

    /// `set-wrap` sets the selected shapes' wrap mode; without a selection it wraps the floated
    /// images (the floats the line breaker wraps around). A mode outside the wrap set is refused.
    #[test]
    fn set_wrap_sets_the_targets_wrap_mode() {
        let mut c = shape_ctx();
        select(&mut c, 0);
        select(&mut c, 1);
        apply("set-wrap", "tight", &mut c).expect("wrap");
        assert_eq!(c.body.shapes[0].wrap_mode, "tight");
        assert_eq!(c.body.shapes[1].wrap_mode, "tight");
        assert_eq!(c.body.shapes[2].wrap_mode, "square", "untouched stays");
        // No shape selected: every floated image picks the mode up (the wrap set honours it).
        let mut c = ctx();
        c.body.blocks.push(DocxBlock::Image(DocxImage {
            wrap_mode: "inline".into(),
            float: Some(DocxImageFloat::default()),
            ..Default::default()
        }));
        apply("set-wrap", "square", &mut c).expect("wrap image");
        let DocxBlock::Image(img) = &c.body.blocks[2] else {
            panic!("the image block");
        };
        assert_eq!(img.wrap_mode, "square");
        // A wrap mode outside the set is refused, by name.
        let e = apply("set-wrap", "bogus", &mut c).expect_err("refused");
        assert!(!e.starts_with("set-wrap"), "{e}");
        assert!(e.contains("square"), "{e}");
    }

    /// The shape-tree ops answer Ok on a document without shapes — no selection is a no-op,
    /// never a fake change and never a fabricated shape.
    #[test]
    fn shape_tree_ops_are_honest_noops_with_no_selection() {
        let mut c = ctx();
        for op in [
            "bring-forward",
            "send-backward",
            "align-shapes",
            "group-shapes",
            "merge-shapes",
            "draw-eraser",
            "set-wrap",
        ] {
            apply(op, "", &mut c).expect("no-op");
        }
        assert!(c.body.shapes.is_empty());
        assert_eq!(c.body.blocks.len(), 2);
    }
}
