//! Engine layer: owns the document handle and routes a ribbon `Cmd` to the engine crate.
//! Every call is a plain Rust function call into `wo_renderer_wasm` — same wasm module.
//!
//! The page setup (ADR-F6: size / orientation / margin_pt) is a PER-DOCUMENT value the Doc
//! carries — default A4/portrait/72 pt (1"). Every layout-returning engine call reads it
//! through [`Doc::page`]; the page-setup module (`ribbon::ops::page_setup`) changes it via
//! [`Doc::set_page_setup`].
//!
//! # Phase 0 Ledger Awareness
//! 
//! This engine module is the gateway for multiple Phase 0 L0 ledger items:
//! 
//! 1. **Item**: `insert.insert-spreadsheet`
//!    - **Description**: Embed spreadsheet object into document
//!    - **Host crate**: `ribbon-leptos`
//!    - **Host file**: N/A (not implemented)
//!    - **Ribbon op file**: N/A (awaits spreadsheet engine op "insert-spreadsheet")
//!    - **Acceptance criteria**: Insert > Spreadsheet opens DIALOG_IDS["InsertSpreadsheet"];
//!      engine op returns embedded XLSX body part and layout update.
//! 
//! 2. **Item**: `file.home` (Backstage section)
//!    - **Description**: OO File-screen Home section in backstage left rail
//!    - **Host crate**: `ribbon-leptos`
//!    - **Host file**: N/A (backstage chrome, not engine)
//!    - **Ribbon op file**: N/A (backstage module owns this)
//!    - **Acceptance criteria**: Backstage displays Info/Home/Layout/References/Collaboration
//!      rail OR divergence declared in ledger with `divergence: OO sectioned backstage`.
//! 
//! 3. **Item**: `file.layout` (Backstage section)
//!    - **Description**: OO File-screen Layout section in backstage left rail
//!    - **Same acceptance pattern as file.home**
//! 
//! 4. **Item**: `file.references` (Backstage section)
//!    - **Description**: OO File-screen References section in backstage left rail
//!    - **Same acceptance pattern as file.home**
//! 
//! 5. **Item**: `file.collaboration` (Backstage section)
//!    - **Description**: OO File-screen Collaboration section in backstage left rail
//!    - **Same acceptance pattern as file.home**
//! 
//! 6. **Item**: `plugins.plugin-manager`
//!    - **Description**: Plugin manager UI on top of the existing plugin-sdk package
//!    - **Host crate**: `ribbon-leptos`
//!    - **Host file**: `src/ribbon/ops/tools.rs`
//!    - **Ribbon op file**: `src/ribbon/ops/tools.rs`
//!    - **Acceptance criteria**: Plugins > Plugin Manager opens DIALOG_IDS["PluginManager"]
//!      listing available plugins with enable/disable controls.

use crate::ribbon::commands::{command_to_format, structure_op_for_command};
use crate::ribbon::control::Cmd;
use crate::ribbon::control::Pressed;

/// Page setup shared by every layout-returning engine call (ADR-F6). `size`/`orientation` are
/// `&'static str` on purpose: every value comes from the page-setup module's static preset
/// tables (A4/A3/Letter/Legal, portrait/landscape), so per-call reads are copies, not
/// allocations — the engine's `page_dimensions_pt` falls back to A4 for unknown names anyway.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageSetup {
    pub size: &'static str,
    pub orientation: &'static str,
    pub margin_pt: f32,
}

impl Default for PageSetup {
    fn default() -> Self {
        Self {
            size: "A4",
            orientation: "portrait",
            margin_pt: 72.0, // 1"
        }
    }
}

thread_local! {
    /// Page setup PER DOCUMENT HANDLE. `Doc` is re-wrapped around the live handle all over the
    /// app (`ui.doc()` builds a fresh wrapper per call), so the value cannot live in the
    /// wrapper — it is keyed by the stable engine handle. Entries of released handles are not
    /// cleaned (bounded by the handful of documents opened per page load).
    static PAGE_SETUPS: std::cell::RefCell<std::collections::HashMap<u32, PageSetup>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// Sniff the package format from the head bytes: an ODF zip writes `mimetype` as its
/// FIRST entry, uncompressed, so both the entry name and its `application/vnd.oasis…`
/// content sit inside the package head (measured: name at byte 30, type at 38). A plain
/// `PK\x03\x04` package whose head carries neither string is DOCX. Mirrors
/// `ops::file::is_odt_bytes` (the same measured signature) without a dependency on the
/// ops layer — this is the engine's own open seam.
fn sniff_is_odt(data: &[u8]) -> bool {
    let head = &data[..data.len().min(200)];
    data.len() > 38
        && data[0] == 0x50
        && data[1] == 0x4B
        && head.windows(8).any(|w| w == b"mimetype")
        && head.windows(21).any(|w| w == b"application/vnd.oasis")
}

/// A live document in the engine. Dropping it releases the engine-side model.
pub struct Doc(u32, bool /* release_on_drop */);

impl Doc {
    /// Create from document bytes. The package format is SNIFFED from the head bytes (the
    /// ponytail rule: one open seam for every caller — boot, openFile, the tests): an ODT
    /// zip stores `mimetype` as its FIRST entry, uncompressed, so the name and its
    /// `application/vnd.oasis…` type both sit inside the first ~200 bytes; a plain
    /// `PK\x03\x04` + `word/` layout is DOCX. Both arms produce the same `DocxBody` model,
    /// so every layout, edit and save path is identical from here on.
    pub fn open(bytes: &[u8]) -> Result<Self, String> {
        let format = if sniff_is_odt(bytes) { "odt" } else { "docx" };
        wo_renderer_wasm::create_document(bytes, format).map(|h| Self(h, true))
    }

    /// The edited document as DOCX bytes (layer 3a save): the engine's `serialize_document`.
    #[allow(dead_code)] // the File menu's Save (layer 3a) is the caller
    pub fn to_docx(&self) -> Result<Vec<u8>, String> {
        wo_renderer_wasm::serialize_document(self.handle())
    }

    /// The engine's model (`DocxBody`) as JSON — the gates' model truth via `woProbe("model")`.
    pub fn model(&self) -> Result<String, String> {
        wo_renderer_wasm::dump_model(self.handle())
    }

    /// The engine's document handle.
    pub fn handle(&self) -> u32 {
        self.0
    }

    /// Re-wrap a live handle (one created by `open`, whose `Doc` was dropped via `forget`).
    /// Does NOT release on drop — the original owner does.
    pub fn from_handle(h: u32) -> Self {
        Self(h, false)
    }

    /// Initial layout of the PRISTINE file bytes (the engine's public `layout_document` reads
    /// DOC_STORE, not the edited model). Init only: calling it after an edit re-lays out the
    /// blank original and clobbers the engine's layout cache — the view goes white.
    pub fn layout(&self) -> Result<String, String> {
        let (s, o, m) = self.page();
        wo_renderer_wasm::layout_document(self.0, s, o, m)
    }

    /// Live layout JSON of the EDITED model (what every op returns), without changing anything:
    /// for modules that need the layout between ops (ruler markers, the navigation pane). The
    /// selection is kept. Use this — never `layout()` — once the document has been edited.
    #[allow(dead_code)] // called by the ruler / navigation / marks modules
    pub fn relayout(&self) -> Result<String, String> {
        let (s, o, m) = self.page();
        wo_renderer_wasm::relayout(self.0, s, o, m)
    }

    /// Execute a ribbon command against the document. Returns the new layout JSON on success.
    /// Commands the engine cannot execute (panels, store, UI) are `Ok(None)` — handled upstream.
    pub fn exec(&self, cmd: &Cmd, pressed: &Pressed) -> Result<Option<String>, String> {
        let (s, o, m) = self.page();
        let h = self.0;
        let v = cmd.value.as_deref();
        // Viewing mode (Review > Display Mode): the editing engine commands refuse before they
        // touch the document; the status line composes "<command> failed — …".
        let edits = command_to_format(cmd.command, v).is_some()
            || structure_op_for_command(cmd.command).is_some()
            || matches!(cmd.command, "undo" | "redo");
        if edits && !crate::is_edit_mode() {
            return Err("the document is in Viewing mode".into());
        }
        let layout = if let Some(fmt) = command_to_format(cmd.command, v) {
            // Toggle semantics: applying "bold" to an already-bold run must un-bold it.
            let fmt = toggle_off_if_pressed(cmd, fmt, pressed);
            let layout = wo_renderer_wasm::apply_formatting(h, &fmt, s, o, m)?;
            // CE-CLIENT: the formatting is a local model op — ship it to the session
            // (format over the caret path, same attrs; a no-op when not in a session).
            super::ops::coedit::publish_format(h, &fmt);
            layout
        } else if let Some(op) = structure_op_for_command(cmd.command) {
            let layout = wo_renderer_wasm::apply_structure_op(h, op, s, o, m)?;
            record_macro_step(op, v);
            layout
        } else {
            match cmd.command {
                "undo" => wo_renderer_wasm::undo(h, s, o, m)?,
                "redo" => wo_renderer_wasm::redo(h, s, o, m)?,
                // Everything else (cut/copy/paste, panels, view toggles, plugins, ai) is not an
                // engine op. Ok(None) tells the caller the command is still unhandled.
                _ => return Ok(None),
            }
        };
        Ok(Some(layout))
    }

    // ── Page setup (ADR-F6): the per-document value the Layout tab's Page Setup group edits ──

    /// The page setup this document is laid out with (default A4/portrait/72 pt).
    pub fn page_setup(&self) -> PageSetup {
        PAGE_SETUPS
            .with(|m| m.borrow().get(&self.0).copied())
            .unwrap_or_default()
    }

    /// `(size, orientation, margin_pt)` — the tuple every layout-returning engine call wants.
    fn page(&self) -> (&'static str, &'static str, f32) {
        let p = self.page_setup();
        (p.size, p.orientation, p.margin_pt)
    }

    /// Change the page setup — partial: `None` keeps the current value. Stores it under the
    /// handle and RE-LAYS OUT the edited model with the new geometry, returning the layout JSON
    /// like every mutating call. The re-layout goes through a no-op `apply_formatting("{}")`
    /// because the public `layout_document` reads the PRISTINE `DOC_STORE` bytes, not the
    /// edited model (see [`Self::layout`]); an empty format object changes no run, so the
    /// model is untouched. Like every formatting call it collapses a selection.
    pub fn set_page_setup(
        &self,
        size: Option<&'static str>,
        orientation: Option<&'static str>,
        margin_pt: Option<f32>,
    ) -> Result<String, String> {
        let cur = self.page_setup();
        let next = PageSetup {
            size: size.unwrap_or(cur.size),
            orientation: orientation.unwrap_or(cur.orientation),
            margin_pt: margin_pt.unwrap_or(cur.margin_pt),
        };
        PAGE_SETUPS.with(|m| m.borrow_mut().insert(self.0, next));
        // DD-PAGE: the tuple stays the LEGACY fallback, but the per-handle geometry
        // record + the document's sectPr must never go stale behind it — a REAL change
        // derives the record from the same engine table (one truth for "Letter"). A no-op
        // re-layout (all-`None`, the canvas readers) persists nothing: a custom record the
        // dialogs applied must not be clobbered by the fallback it shadows.
        if next != cur {
            wo_renderer_wasm::set_page_geometry_for_size(self.0, next.size, next.orientation, next.margin_pt)?;
        }
        wo_renderer_wasm::apply_formatting(
            self.0,
            "{}",
            next.size,
            next.orientation,
            next.margin_pt,
        )
    }

    /// Apply a FULL page-geometry record (points) — the page-setup dialogs' OK (DD-PAGE):
    /// the engine stores it per handle (every layout prefers it), persists it into the
    /// document's `sectPr` (`w:pgSz`/`w:pgMar`), and [`PAGE_SETUPS`] is re-derived so the
    /// legacy tuple and the record tell the same story. Returns the new layout JSON like
    /// every mutating call.
    pub fn set_page_geometry(
        &self,
        w: f32,
        h: f32,
        t: f32,
        b: f32,
        l: f32,
        r: f32,
    ) -> Result<String, String> {
        wo_renderer_wasm::set_page_geometry(self.0, w, h, t, b, l, r)?;
        let next = super::ops::page_setup::page_setup_for(w, h, l, self.page_setup());
        PAGE_SETUPS.with(|m| m.borrow_mut().insert(self.0, next));
        wo_renderer_wasm::apply_formatting(self.0, "{}", next.size, next.orientation, next.margin_pt)
    }

    /// The handle's page geometry as JSON (`{w,h,t,b,l,r,orient}`, points) — the applied
    /// record, else what the document's own sectPr carries (a re-opened file's persisted
    /// page setup). The dialogs' prefill and the `woProbe("geometry")` gate hook.
    pub fn page_geometry(&self) -> Result<String, String> {
        wo_renderer_wasm::get_page_geometry(self.0)
    }

    /// The page setup's binding gutter (points) — the Margins dialog's Gutter field
    /// (X4-WIRE). Persists into the document's `sectPr` (`w:pgMar/@w:gutter`); no layout
    /// reflow of its own (the gutter is binding furniture, the caller's geometry apply
    /// already re-laid the pages).
    pub fn set_page_gutter(&self, gutter_pt: f32) -> Result<(), String> {
        wo_renderer_wasm::set_page_gutter(self.0, gutter_pt)
    }

    /// The page setup's paper source (`w:paperSrc/@w:val`, the printer tray/bin id,
    /// 0 = the default tray) — the Page-size dialog's Paper-source field (X4-WIRE).
    /// Persists into the document's `sectPr` like the rest of the page setup.
    pub fn set_paper_source(&self, paper_src: i32) -> Result<(), String> {
        wo_renderer_wasm::set_paper_source(self.0, paper_src)
    }

    /// The document's column setup (DD-COLUMNS) as JSON `{num,space,sep,width}` (twips,
    /// from its own sectPr — Word's one-column defaults when absent). The Columns
    /// dialog's prefill.
    pub fn columns(&self) -> Result<String, String> {
        wo_renderer_wasm::get_columns(self.0)
    }

    /// The caret/selection's list state as JSON (DD-LIST prefill): num_id/ilvl plus every
    /// level property the model carries (num_fmt/lvl_text/start/lvl_jc/suff/is_lgl/ind),
    /// resolved from the document's own numbering definition or the renderer's legacy
    /// synthesis for a list with no definition.
    pub fn get_list_settings(&self) -> Result<String, String> {
        wo_renderer_wasm::get_list_settings(self.0)
    }

    /// The List settings dialog's OK (DD-LIST): the composed spec JSON onto the
    /// selection's paragraphs and their list definition — one engine mutate, one layout,
    /// the viewing-mode refusal of every edit.
    pub fn apply_list_settings(&self, json: &str) -> Result<String, String> {
        if !crate::is_edit_mode() {
            return Err("the document is in Viewing mode".into());
        }
        let (s, o, m) = self.page();
        wo_renderer_wasm::apply_list_settings(self.0, json, s, o, m)
    }

    /// Run formatting at the cursor, as the engine reports it (drives the toggled buttons).
    pub fn run_formatting(&self) -> Result<serde_json::Value, String> {
        wo_renderer_wasm::get_run_formatting(self.0)
            .and_then(|j| serde_json::from_str(&j).map_err(|e| e.to_string()))
    }

    /// A COMPOSED paragraph-format JSON (the Paragraph dialog's OK): the same path
    /// `exec` takes for command formats — one `apply_formatting` call, one undo step,
    /// the selection semantics included — with the coedit publish and the viewing-mode
    /// refusal of every edit.
    pub fn apply_format_raw(&self, fmt_json: &str) -> Result<String, String> {
        if !crate::is_edit_mode() {
            return Err("the document is in Viewing mode".into());
        }
        let (s, o, m) = self.page();
        let layout = wo_renderer_wasm::apply_formatting(self.0, fmt_json, s, o, m)?;
        super::ops::coedit::publish_format(self.0, fmt_json);
        Ok(layout)
    }

    /// The paragraph index the caret sits in (the model's flat paragraph sequence —
    /// `dump_model`'s paragraph `blocks` for a plain body). The Paragraph dialog prefills
    /// from it and `keepLines` toggles on it.
    pub fn cursor_para(&self) -> usize {
        serde_json::from_str::<serde_json::Value>(&wo_renderer_wasm::get_cursor_position(self.0))
            .ok()
            .and_then(|v| v["para"].as_u64())
            .unwrap_or(0) as usize
    }

    /// A structure op by its ENGINE name (`apply_structure_op`): "bullet-list", "ordered-list",
    /// "task-list", "insert-table", "page-break", "horizontal-rule", … (see the engine's op
    /// list). Returns the new layout JSON like every mutating call. The engine-mapped ribbon
    /// commands go through `exec`; this is the direct path for modules that own a command the
    /// engine maps under a DIFFERENT name (`structure.rs` owns `insertTable` → "insert-table").
    pub fn structure(&self, op: &str) -> Result<String, String> {
        let (s, o, m) = self.page();
        wo_renderer_wasm::apply_structure_op(self.0, op, s, o, m)
    }

    /// [`Self::structure`] for the ops that take a value — `insert-hyperlink`'s address,
    /// `insert-bookmark`'s name.
    pub fn structure_value(&self, op: &str, value: &str) -> Result<String, String> {
        let (s, o, m) = self.page();
        wo_renderer_wasm::apply_structure_op_with_value(self.0, op, value, s, o, m)
    }

    /// The Convert Text to Table dialog's preview (ops::text_to_table): the table shape
    /// `{"rows","cols","paragraphs"}` the `convert-text-to-table` op WOULD build from the
    /// current selection with the dialog's JSON — the engine's own parser and plan, read
    /// only. Its Err is the engine's reason the selection cannot convert.
    pub fn text_to_table_shape(&self, json: &str) -> Result<String, String> {
        wo_renderer_wasm::text_to_table_shape(self.0, json)
    }

    // ── Editing: the canvas host's input path (same flow as the React CanvasEditor) ────────

    /// A navigation/edit key: arrows, Home/End, Enter, Backspace, Delete — and Ctrl+A/Z/Y/B/I/U,
    /// which the engine interprets itself. Typed TEXT goes through [`Self::insert_text`]:
    /// `handle_key_event` only inserts single-BYTE keys, which silently drops "ü"/"é".
    pub fn key(&self, key: &str, ctrl: bool, shift: bool) -> Result<String, String> {
        let (s, o, m) = self.page();
        wo_renderer_wasm::handle_key_event(self.0, key, ctrl, shift, s, o, m)
    }

    /// Insert text at the cursor — the path for typed characters AND IME commits. '\n' breaks
    /// the paragraph. Pushes undo history.
    pub fn insert_text(&self, text: &str) -> Result<String, String> {
        let (s, o, m) = self.page();
        wo_renderer_wasm::insert_text(self.0, text, s, o, m)
    }

    /// Click on a page (canvas px) → the caret goes there.
    pub fn click(&self, page: u32, x: f32, y: f32) -> Result<Caret, String> {
        wo_renderer_wasm::handle_mouse_event(self.0, page, x, y)
            .and_then(|raw| serde_json::from_str::<Caret>(&raw).map_err(|e| e.to_string()))
    }

    /// Double-click on a page (canvas px) → select the word under the pointer (anchor at its
    /// first char, caret after its last). The engine re-layouts, so the selection
    /// highlight repaints in the same gesture.
    pub fn select_word(&self, page: u32, x: f32, y: f32) -> Result<String, String> {
        let (s, o, m) = self.page();
        wo_renderer_wasm::select_word(self.0, page, x, y, s, o, m)
    }

    /// Extend the selection to `x,y` on `page` (mouse drag).
    pub fn drag(&self, page: u32, x: f32, y: f32) -> Result<(), String> {
        wo_renderer_wasm::handle_mouse_drag(self.0, page, x, y).map(|_| ())
    }

    /// Caret position in canvas px, or None before the first edit/click. ponytail: the engine's
    /// cursor JSON has no `page` field, so the host keeps the page of the last click; a
    /// one-line engine addition (`"page": c.page`) would fix multi-page caret placement.
    /// The select tool's hit-test: `draw-select` at `(page, x, y)` — the engine's own
    /// shape-at-point op. `add` (a Shift-click) toggles the hit and keeps the rest of the
    /// selection, so two shapes can be selected for the group / merge ops. `None` when the
    /// engine had no answer (no shape there) so the caller can keep the text-click path;
    /// `Some(layout)` repaints with the selection.
    pub fn draw_select(&self, x: f32, y: f32, add: bool) -> Option<String> {
        let value = if add {
            format!("{x},{y} add")
        } else {
            format!("{x},{y}")
        };
        self.structure_value("draw-select", &value).ok()
    }

    /// The chart click gesture (X-CHART-WIRE): the engine's `select_chart_at` hit-test — the
    /// chart whose painted rect holds the page point becomes the only selected chart; a miss
    /// clears the selection, like Word's click on empty canvas. `None` when nothing changed
    /// (a miss on an unselected chart): the caller keeps its text-caret path and the
    /// `chartSelected` context stays false. `Some(layout)` is the repaint — its per-page
    /// `charts` entries carry the new `selected` flags.
    pub fn select_chart(&self, x: f32, y: f32) -> Option<String> {
        let (s, o, m) = self.page();
        wo_renderer_wasm::select_chart_at(self.0, x, y, s, o, m)
            .ok()
            .flatten()
    }

    pub fn caret_xy(&self) -> Option<(f32, f32)> {
        serde_json::from_str::<Caret>(&wo_renderer_wasm::get_cursor_position(self.0))
            .ok()
            .map(|c| (c.x, c.y))
    }

    /// The caret as a co-edit path (`{"kind":"text","para":…,"run":…,"char":…}`) — the
    /// `wo_common::Path` Json that ops and cursor events are addressed by. The engine's
    /// cursor JSON carries no run, so run is 0 (best-effort: the remote engine locates
    /// the run from the char offset itself). `None` before the first click/edit.
    pub fn cursor_path_json(&self) -> Option<String> {
        let v: serde_json::Value =
            serde_json::from_str(&wo_renderer_wasm::get_cursor_position(self.0)).ok()?;
        let para = v["para"].as_u64()?;
        let char = v["charIdx"].as_u64()?;
        Some(crate::ribbon::ops::coedit::coedit_path(para, char).to_string())
    }

    /// Selection highlight rectangles, per page.
    pub fn selection_rects(&self) -> Vec<Vec<Rect>> {
        wo_renderer_wasm::get_selection_rects(self.0)
            .ok()
            .and_then(|j| serde_json::from_str(&j).ok())
            .unwrap_or_default()
    }

    /// The selected text (clipboard). Empty when nothing is selected.
    pub fn selected_text(&self) -> String {
        wo_renderer_wasm::get_selected_text(self.0).unwrap_or_default()
    }

    /// The image at the caret as a data URL (the ocr plugin's input) — the engine's
    /// `get_selected_image` (caret block, else the picture right after it). `Err` is the
    /// engine's honest "no image at the caret".
    pub fn selected_image(&self) -> Result<String, String> {
        wo_renderer_wasm::get_selected_image(self.0)
    }

    /// Delete the selection (cut, without the clipboard part).
    pub fn delete_selection(&self) -> Result<String, String> {
        let (s, o, m) = self.page();
        wo_renderer_wasm::delete_selection(self.0, s, o, m)
    }

    // ── Text search & replace (DD-SEARCH, dialog D1) ────────────────────────────────────────

    /// All non-overlapping matches of `query` (flat paragraph + char offsets). Pure: the
    /// document, the caret and the pixels are untouched.
    pub fn search_document(
        &self,
        query: &str,
        case_sensitive: bool,
        whole_words: bool,
    ) -> Result<Vec<SearchMatch>, String> {
        let j = wo_renderer_wasm::search_document(self.0, query, case_sensitive, whole_words)?;
        let v: serde_json::Value = serde_json::from_str(&j).map_err(|e| e.to_string())?;
        let empty = Vec::new();
        Ok(v["matches"]
            .as_array()
            .unwrap_or(&empty)
            .iter()
            .filter_map(|m| serde_json::from_value(m.clone()).ok())
            .collect())
    }

    /// Make `[start, end)` of flat paragraph `para` the real selection and re-layout. The
    /// layout JSON comes back like every mutating call.
    pub fn select_range(&self, para: usize, start: u32, end: u32) -> Result<String, String> {
        let (s, o, m) = self.page();
        wo_renderer_wasm::select_range(self.0, para as u32, start, end, s, o, m)
    }

    /// The Bookmarks dialog's Go to: select the bookmark's range (anchor at its start marker,
    /// caret at its end — [`Self::select_range`]'s shape) and re-layout. An unknown name is
    /// the engine's honest Err.
    pub fn goto_bookmark(&self, name: &str) -> Result<String, String> {
        let (s, o, m) = self.page();
        wo_renderer_wasm::goto_bookmark(self.0, name, s, o, m)
    }

    /// Highlight rectangles for an explicit range (a match), per page — what the find dialog
    /// draws when Highlight results is on.
    pub fn range_rects(&self, para: usize, start: u32, end: u32) -> Vec<Vec<Rect>> {
        wo_renderer_wasm::get_range_rects(self.0, para as u32, start, end)
            .ok()
            .and_then(|j| serde_json::from_str(&j).ok())
            .unwrap_or_default()
    }

    /// Replace matches of `query` with `replacement`. `all = false` replaces the match that
    /// equals the CURRENT selection; `all = true` replaces every match. One undo step. The
    /// engine's Err ("no match selected" / "no matches") surfaces verbatim.
    pub fn replace_matches(
        &self,
        query: &str,
        replacement: &str,
        case_sensitive: bool,
        whole_words: bool,
        all: bool,
    ) -> Result<String, String> {
        let (s, o, m) = self.page();
        wo_renderer_wasm::replace_matches(
            self.0, query, replacement, case_sensitive, whole_words, all, s, o, m,
        )
    }

    /// Collapse the active selection to its head (the caret stays where the match ended) —
    /// the find dialog's Escape. Visual only: no text is deleted (the crate-internal
    /// `collapse_selection` of the EDIT path is a different animal).
    pub fn collapse_selection(&self) {
        wo_renderer_wasm::search::collapse_selection(self.0);
    }

    /// Rasterize page `i` at `w×h` px as RGBA bytes. Runs on the host too (fonts only load
    /// under wasm32), so the pixel path is unit-tested without a browser.
    pub fn page_rgba(&self, i: u32, w: u32, h: u32) -> Result<Vec<u8>, String> {
        let ch = wo_renderer_wasm::create_canvas(w, h);
        if ch == 0 {
            return Err(format!("create_canvas({w}, {h}) failed"));
        }
        let px = wo_renderer_wasm::render_laid_out_page(self.0, i, ch)
            .and_then(|_| wo_renderer_wasm::get_pixel_data(ch));
        let _ = wo_renderer_wasm::release_canvas(ch);
        px
    }
}

/// Caret as the engine reports it after a click: `{para, line, charIdx, x, y, found}`. Only the
/// geometry and `found` matter to the host.
#[derive(Clone, Copy, Debug, Default, serde::Deserialize)]
pub struct Caret {
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    #[serde(default)]
    pub found: bool,
}

/// A selection highlight rectangle on a page (canvas px).
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Deserialize)]
pub struct Rect {
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    #[serde(default)]
    pub w: f32,
    #[serde(default)]
    pub h: f32,
}

/// One text-search hit: flat paragraph + char offsets (the caret's indexing unit).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct SearchMatch {
    pub para: usize,
    pub start: u32,
    pub end: u32,
}

/** `(width, height)` in canvas px of every page, from the layout JSON every mutating engine
/// call returns: a top-level array of `{width, height, marginPx, paragraphs, selection_rects}`.
/// Empty on malformed input: an unparseable layout must not become a crash. */
pub fn pages_of(layout: &str) -> Vec<(u32, u32)> {
    let v: serde_json::Value = serde_json::from_str(layout).unwrap_or(serde_json::Value::Null);
    v.as_array()
        .map(|a| {
            a.iter()
                .map(|p| {
                    (
                        p["width"].as_f64().unwrap_or(0.0).round() as u32,
                        p["height"].as_f64().unwrap_or(0.0).round() as u32,
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

impl Drop for Doc {
    fn drop(&mut self) {
        if self.1 {
            let _ = wo_renderer_wasm::release_document(self.0);
        }
    }
}

/// Bold/italic/… are toggles in OO. The engine's `apply_formatting` only sets, so a pressed
/// button must send `false`. The pressed set comes from the engine's own run formatting, so this
/// reflects the document, not the click count.
fn toggle_off_if_pressed(cmd: &Cmd, fmt: String, pressed: &Pressed) -> String {
    let Some(key) = toggle_key(cmd.command) else {
        return fmt;
    };
    if pressed.with(|p| p.contains(&cmd.id)) {
        if key == "verticalAlignment" {
            // The surprising flip: sub/superscript clear via a PROPERTY value, not a bool.
            return r#"{"verticalAlignment":"baseline"}"#.to_string();
        }
        format!(r#"{{"{}":false}}"#, key)
    } else {
        fmt
    }
}

/// Feed the engine's macro recorder (while its capture window is open): the structure op the
/// command just applied, with the command's value — the engine replays steps through the very
/// same `apply_structure_op_with_value` arms, so a formatting command or undo/redo is NOT
/// recorded (it could only ever replay as failed). The engine's own rules decide kept vs
/// dropped (a paused window drops, a closed window ignores); the recorder's errors are
/// irrelevant here — a refused capture must never fail the command that landed.
fn record_macro_step(op: &str, value: Option<&str>) {
    let open = serde_json::from_str::<serde_json::Value>(
        &wo_renderer_wasm::session::macro_status(),
    )
    .unwrap_or_default()
    .get("recording")
    .and_then(|r| r.as_bool())
    .unwrap_or(false);
    if open {
        let _ = wo_renderer_wasm::session::macro_record_op(op, value.unwrap_or(""));
    }
}

/// Commands whose format JSON is a single boolean we can flip.
fn toggle_key(command: &str) -> Option<&'static str> {
    match command {
        "bold" => Some("bold"),
        "italic" => Some("italic"),
        "strike" | "strikethrough" => Some("strikethrough"),
        "subscript" | "superscript" => Some("verticalAlignment"),
        _ => None,
    }
}

/// Which control ids are "on" for a run with this formatting — the bridge between the engine's
/// `get_run_formatting` JSON and the ribbon's `pressed` ids. Keys mirror the engine's output.
pub fn pressed_from_formatting(f: &serde_json::Value) -> Vec<&'static str> {
    let b = |k: &str| f.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let mut v = Vec::new();
    if b("bold") {
        v.push("bold");
    }
    if b("italic") {
        v.push("italic");
    }
    if b("strikethrough") {
        // The CONTROL id (spec.rs `id: "strikethrough"`) — `toggle_off_if_pressed` matches
        // `cmd.id`, so the pushed id must be the same string or the second click can never
        // send the `false` flip (the toggle was stuck ON; found by gate/strikethrough.cjs).
        v.push("strikethrough");
    }
    if f.get("underline")
        .and_then(|u| u.as_str())
        .is_some_and(|u| u != "none")
    {
        v.push("underline");
    }
    match f.get("verticalAlignment").and_then(|a| a.as_str()) {
        Some("subscript") => v.push("subscript"),
        Some("superscript") => v.push("superscript"),
        _ => {}
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pressed_ids_follow_run_formatting() {
        assert_eq!(
            pressed_from_formatting(&json!({"bold": true, "italic": false})),
            vec!["bold"]
        );
        // The strikethrough push is the CONTROL id — a mismatch here stuck the toggle on
        // (the second click never sent `{"strikethrough":false}`).
        assert_eq!(
            pressed_from_formatting(&json!({"strikethrough": true})),
            vec!["strikethrough"]
        );
        assert_eq!(
            pressed_from_formatting(
                &json!({"bold": true, "underline": "single", "verticalAlignment": "superscript"})
            ),
            vec!["bold", "underline", "superscript"]
        );
        assert!(pressed_from_formatting(&json!({"underline": "none"})).is_empty());
        assert!(pressed_from_formatting(&json!({})).is_empty());
    }

    #[test]
    fn toggle_flips_only_boolean_formats() {
        let pressed = Pressed::new(vec![]);
        let cmd = Cmd {
            id: "bold",
            command: "bold",
            value: None,
        };
        assert_eq!(
            toggle_off_if_pressed(&cmd, r#"{"bold":true}"#.into(), &pressed),
            r#"{"bold":true}"#
        );
        pressed.set(vec!["bold"]);
        assert_eq!(
            toggle_off_if_pressed(&cmd, r#"{"bold":true}"#.into(), &pressed),
            r#"{"bold":false}"#
        );
        // not a toggle: untouched even if pressed
        let cmd = Cmd {
            id: "heading1",
            command: "heading1",
            value: None,
        };
        assert_eq!(
            toggle_off_if_pressed(&cmd, r#"{"heading":1}"#.into(), &pressed),
            r#"{"heading":1}"#
        );
        // sub/superscript clear via the verticalAlignment property, not a bool (2026-12-16)
        let cmd = Cmd {
            id: "subscript",
            command: "subscript",
            value: None,
        };
        let pressed2 = Pressed::new(vec!["subscript"]);
        assert_eq!(
            toggle_off_if_pressed(
                &cmd,
                r#"{"verticalAlignment":"subscript"}"#.into(),
                &pressed2,
            ),
            r#"{"verticalAlignment":"baseline"}"#
        );
        let cmd = Cmd {
            id: "superscript",
            command: "superscript",
            value: None,
        };
        let pressed3 = Pressed::new(vec!["superscript"]);
        assert_eq!(
            toggle_off_if_pressed(
                &cmd,
                r#"{"verticalAlignment":"superscript"}"#.into(),
                &pressed3,
            ),
            r#"{"verticalAlignment":"baseline"}"#
        );
    }
}

#[cfg(test)]
mod engine_roundtrip_tests {
    use super::*;
    use crate::ribbon::control::{Cmd, Pressed};

    use crate::BLANK_DOCX;

    /// The whole chain on the real engine, no browser: ribbon Cmd → apply_formatting → the
    /// engine's own run formatting says bold → pressed set contains "bold" → clicking again
    /// sends bold:false → unpressed. This is the contract the UI depends on.
    #[test]
    fn bold_toggles_through_the_real_engine() {
        let d = Doc::open(crate::BLANK_DOCX).expect("open");
        d.layout().expect("layout");
        let pressed = Pressed::default();
        let cmd = Cmd {
            id: "bold",
            command: "bold",
            value: None,
        };

        let out = d.exec(&cmd, &pressed).expect("bold");
        assert!(out.is_some(), "bold must be an engine op");
        let f = d.run_formatting().expect("run formatting");
        assert_eq!(
            pressed_from_formatting(&f),
            vec!["bold"],
            "engine must report bold after apply"
        );

        pressed.set(pressed_from_formatting(&f));
        d.exec(&cmd, &pressed).expect("bold again");
        let f = d.run_formatting().expect("run formatting");
        assert!(
            pressed_from_formatting(&f).is_empty(),
            "second click must un-bold"
        );
    }

    #[test]
    fn non_engine_commands_are_reported_unhandled_not_errors() {
        let d = Doc::open(crate::BLANK_DOCX).expect("open");
        d.layout().expect("layout");
        let pressed = Pressed::default();
        let cut = Cmd {
            id: "cut",
            command: "cut",
            value: None,
        };
        assert!(
            d.exec(&cut, &pressed).expect("no error").is_none(),
            "cut is not an engine op"
        );
        let heading = Cmd {
            id: "heading1",
            command: "heading1",
            value: None,
        };
        assert!(d.exec(&heading, &pressed).expect("heading").is_some());
    }
}

/// The canvas host's input path, on the real engine. `page_rgba` renders with no fonts on the
/// host (they load under wasm32 only), so these prove geometry and state, not glyphs.
#[cfg(test)]
mod host_tests {
    use super::*;
    use serde_json::json;

    fn doc() -> Doc {
        let d = Doc::open(crate::BLANK_DOCX).expect("open");
        d.layout().expect("layout");
        d
    }

    #[test]
    fn layout_json_gives_page_geometry() {
        let d = doc();
        let pages = pages_of(&d.layout().expect("layout"));
        assert_eq!(
            pages,
            vec![(793, 1123)],
            "engine's A4 at 96 dpi (793, not 794), one page"
        );
        assert!(
            pages_of("not json").is_empty(),
            "garbage in → no pages, no panic"
        );
    }

    #[test]
    fn page_rasterizes_to_an_opaque_white_page() {
        let d = doc();
        let px = d.page_rgba(0, 794, 1123).expect("rasterize");
        assert_eq!(px.len(), 794 * 1123 * 4, "RGBA, one page");
        assert_eq!(
            &px[..4],
            &[255, 255, 255, 255],
            "page corner is white, opaque"
        );
        assert!(
            d.page_rgba(0, 0, 0).is_err(),
            "a 0×0 canvas is an error, not a silent blank"
        );
    }

    #[test]
    fn typing_then_clicking_moves_the_caret() {
        let d = doc();
        assert!(d.caret_xy().is_none(), "no caret before the first edit");
        d.insert_text("Hello").expect("insert");
        assert!(d.caret_xy().is_some(), "caret exists after typing");
        let c = d.click(0, 100.0, 100.0).expect("click is routed");
        assert!(c.found, "a click on the first text line finds a position");
        assert!(d.drag(0, 200.0, 100.0).is_ok());
    }

    #[test]
    fn concurrent_create_document_never_hands_out_the_same_handle() {
        // Two threads racing on the handle counter would share a DOC_STORE entry and one
        // Drop would release the other's document ("Document handle 1004 not found").
        let handles: std::collections::HashSet<u32> = std::thread::scope(|s| {
            let docs: Vec<_> = (0..16)
                .map(|_| {
                    s.spawn(|| {
                        wo_renderer_wasm::create_document(crate::BLANK_DOCX, "docx").expect("open")
                    })
                })
                .collect();
            docs.into_iter().map(|j| j.join().unwrap()).collect()
        });
        assert_eq!(
            handles.len(),
            16,
            "every concurrent document gets its own handle"
        );
    }

    #[test]
    fn odt_save_boots_back_through_doc_open() {
        // The CANONICAL save (serialize_document_to_odt) must produce bytes the editor's
        // own open seam can boot: create → type → save ODT → Doc::open → dump_model
        // carries the word. RED on the base (open hardcoded "docx" — the ODT bytes died
        // with "Failed to parse DOCX: Missing [Content_Types].xml").
        let d = doc();
        d.insert_text("odt-lane-word").expect("insert");
        let odt = wo_renderer_wasm::serialize_document_to_odt(d.handle()).expect("odt save");
        assert!(sniff_is_odt(&odt), "the canonical save sniffs as ODT");
        let reopened = Doc::open(&odt).expect("the editor boots its own ODT save");
        let model = reopened.model().expect("model");
        assert!(
            model.contains("odt-lane-word"),
            "the reloaded model carries the word"
        );
        // The format sniff is honest in BOTH directions: the blank DOCX package must not
        // read as ODT (the docx lane stays exactly where it was).
        assert!(!sniff_is_odt(crate::BLANK_DOCX), "BLANK_DOCX is a docx package");
        assert!(!sniff_is_odt(b"<p>not a zip at all</p>"), "non-zip bytes are not ODT");
    }

    #[test]
    fn the_caret_follows_typing_and_a_click_on_it_keeps_its_position() {
        let d = doc();
        d.insert_text("Hello").expect("insert");
        let (x0, y0) = d.caret_xy().expect("caret after the insert");
        // the caret after an insert sits after the last glyph, so clicking right on it keeps it
        let c = d.click(0, x0, y0 + 8.0).expect("click");
        assert!(c.found);
        assert!(
            (c.x - x0).abs() < 0.01,
            "click at the caret x: {} vs {x0}",
            c.x
        );
        // the key path and the paste path both advance the caret along the line
        d.key("a", false, false).expect("key a");
        let (x1, y1) = d.caret_xy().expect("caret after key a");
        assert!(x1 > x0, "key: the caret follows the typing {x0} → {x1}");
        assert!((y1 - y0).abs() < 0.01, "key: same line {y0} → {y1}");
        d.insert_text("bc").expect("insert bc");
        let (x2, y2) = d.caret_xy().expect("caret after insert bc");
        assert!(x2 > x1, "insert: the caret follows the typing {x1} → {x2}");
        assert!((y2 - y1).abs() < 0.01, "insert: same line {y1} → {y2}");
        assert!(
            d.selected_text().is_empty(),
            "no stray selection after typing"
        );
    }

    #[test]
    fn select_all_selects_the_typed_text() {
        let d = doc();
        d.insert_text("Hello").expect("insert");
        d.key("a", true, false).expect("ctrl+a");
        assert!(d.selected_text().contains("Hello"));
        assert!(
            !d.selection_rects().is_empty(),
            "the engine reports highlight rects for the selection"
        );
        d.delete_selection().expect("delete selection");
        assert!(!d.selected_text().contains("Hello"));
    }

    #[test]
    fn undo_restores_deleted_text() {
        let d = doc();
        d.insert_text("Hello").expect("insert");
        d.key("Backspace", false, false).expect("backspace");
        d.key("z", true, false).expect("ctrl+z");
        d.key("a", true, false).expect("select all");
        assert!(
            d.selected_text().contains("Hell"),
            "undo brought the 'o' back"
        );
    }

    /// The rich fixture the parity sweep boots with (`?doc=`): the engine reads all three
    /// document states back — the comment thread, the running footer and the TOC field —
    /// and the fixture's ops do their job on them.
    #[test]
    fn the_rich_sweep_fixture_opens_with_footer_toc_and_comment() {
        let d = Doc::open(crate::FIXTURE_DOCX).expect("open");
        d.layout().expect("layout");

        // the comments: catalogue entries + the anchored threads the panel lists
        let ts = crate::ribbon::ops::comments::threads(&d);
        assert_eq!(ts.len(), 2, "{ts:?}");
        assert_eq!(ts[0].id, "1");
        assert_eq!(ts[0].author, "Ada Lovelace");
        assert_eq!(ts[0].text, "Rewrite this opening.");
        assert_eq!(ts[0].anchor, "alpha beta gamma");
        let second = ts.iter().find(|t| t.id == "2").expect("thread 2");
        assert_eq!(second.author, "Grace Hopper");
        assert_eq!(second.text, "Tighten this sentence.");

        // the TOC: update-toc rewrites the stale field result from the outline levels
        let model = || -> serde_json::Value {
            serde_json::from_str(&d.model().expect("model")).expect("model JSON")
        };
        assert_eq!(
            model()["blocks"][1]["fields"][0]["cached_result"],
            json!("First chapter"),
            "the baked-in result is stale (Second chapter is missing)"
        );
        d.structure_value("update-toc", "").expect("update");
        assert_eq!(
            model()["blocks"][1]["fields"][0]["cached_result"],
            json!("First chapter\nSecond chapter"),
            "{:#?}",
            model()["blocks"][1]["fields"]
        );

        // the footer: remove-footer clears the region the sectPr reference resolved
        assert!(model()["footer"].is_object(), "{:#?}", model()["footer"]);
        d.structure_value("remove-footer", "").expect("remove footer");
        assert!(model()["footer"].is_null(), "{:#?}", model()["footer"]);
    }

    /// A structure op applied while the macro recorder's window is open is captured as a
    /// replayable step (the browser's dispatch path now feeds the recorder; before this the
    /// engine recorded nothing and every real playback refused "no macro recorded").
    #[test]
    fn a_structure_op_while_recording_is_captured_and_replays() {
        let d = Doc::open(crate::BLANK_DOCX).expect("open");
        d.layout().expect("layout");
        d.insert_text("alpha").expect("type");

        wo_renderer_wasm::session::macro_record_start().expect("start");
        let out = d.exec(
            &Cmd {
                id: "bullet-list",
                command: "bulletList",
                value: None,
            },
            &Pressed::default(),
        );
        assert!(matches!(out, Ok(Some(_))), "the op lands: {out:?}");
        assert_eq!(
            wo_renderer_wasm::session::macro_record_stop().expect("stop"),
            "macro recorded (1 ops)"
        );

        let st: serde_json::Value =
            serde_json::from_str(&wo_renderer_wasm::session::macro_status()).unwrap();
        assert_eq!(st["ops"], json!(["bullet-list"]));
        let summary = wo_renderer_wasm::session::macro_playback(
            d.handle(),
            d.page_setup().size,
            d.page_setup().orientation,
            d.page_setup().margin_pt,
        )
        .expect("replay");
        let v: serde_json::Value = serde_json::from_str(&summary).unwrap();
        assert_eq!(v["applied"], json!(1), "{summary}");
        assert_eq!(v["failed"], json!(0), "{summary}");
    }

    /// Nothing is captured outside a capture window, and a formatting command is never
    /// recorded: the recorder replays through the engine's structure-op arms only, so a
    /// formatting step could only ever replay as failed.
    #[test]
    fn nothing_is_captured_outside_a_window_and_formatting_is_never_recorded() {
        let d = Doc::open(crate::BLANK_DOCX).expect("open");
        d.layout().expect("layout");
        d.insert_text("alpha").expect("type");

        d.exec(
            &Cmd {
                id: "bullet-list",
                command: "bulletList",
                value: None,
            },
            &Pressed::default(),
        )
        .expect("lands");
        let st: serde_json::Value =
            serde_json::from_str(&wo_renderer_wasm::session::macro_status()).unwrap();
        assert_eq!(st["steps"], json!(0), "a closed window records nothing");

        wo_renderer_wasm::session::macro_record_start().expect("start");
        d.exec(
            &Cmd {
                id: "bold",
                command: "bold",
                value: None,
            },
            &Pressed::default(),
        )
        .expect("lands");
        assert_eq!(
            wo_renderer_wasm::session::macro_record_stop().expect("stop"),
            "macro recorded (0 ops)",
            "formatting is not a replayable step"
        );
    }
}
