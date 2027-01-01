// wo-renderer-wasm -- WASM bindings for World-Office rendering engine
//!
//! Provides JavaScript-callable functions for rendering documents
//! to HTML5 Canvas elements.
//!
//! This module exports canvas rendering functions that allow JavaScript
//! code to create and manipulate canvas instances, render shapes and text,
//! and retrieve pixel data.

/// The OMML equation surface (`wo-omml`), included by source path instead of
/// a dependency edge: the crate is zero-dependency and self-rooted (its own
/// workspace), so the server lockfile never churns for it — one OMML
/// parser/renderer, one source of truth, wired here (`insert-equation`),
/// in the ODT lane's byte-exact math carry, and in the app's equation
/// dialog (`wo_renderer_wasm::wo_omml`).
#[path = "../../wo-omml/src/lib.rs"]
pub mod wo_omml;

pub mod canvas_bridge;
pub mod events;
pub(crate) mod hyphenation;
pub mod layout;
pub mod list_settings;
pub mod odt_bridge;
pub mod ops;
pub mod props;
pub mod search;
pub mod session;
pub mod stub_model;
pub mod theme;
mod toc_pages;

// The wasm exports live in their feature modules; the root re-exports keep the one call
// shape (`wo_renderer_wasm::<name>` — engine.rs and the gates).
pub use list_settings::{apply_list_settings, get_list_settings};
pub use ops::text_to_table::text_to_table_shape;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::collections::HashMap;
use std::collections::HashSet;
use std::io::{Cursor, Read, Write};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::sync::OnceLock;
use wasm_bindgen::prelude::*;
use wo_common::op::EditableModel;
use wo_common::path::{Path, Range};
use wo_ooxml::model::{
    BookmarkMarker, CoreProperties, DocxBlock, DocxBody, DocxBookmark, DocxParagraph,
    DocxParagraphProperties, DocxRun, DocxTable, OoxmlDocument, OoxmlFormat, PptxPresentation,
    Relationship, SectPrGeometry, XlsxWorkbook,
};
use wo_ooxml::parser::OoxmlParser;
use wo_ooxml::serializer::OoxmlSerializer;
use wo_ooxml_ops::EditableDocxBody;
use wo_spell::dic::Dictionary;
use wo_spell::hyphenate::{HyphenationDict, Hyphenator};
use wo_spell::suggest::Suggester;

// Re-export canvas functions
pub use canvas_bridge::{create_canvas, flush_to_canvas, get_pixel_data, release_canvas};
pub use events::{emit_event, push, set_event_sink, WsEvent};
pub use layout::{
    compute_selection_rects, flat_paragraphs, BlockPath, LaidOutChar, LaidOutLine, LaidOutPage,
    LaidOutParagraph, LayoutEngine, PageGeometry, PageLayout, SelectionRect,
};
pub use props::{get_property, set_property};
pub use session::{
    get_doc_id, get_doc_info, get_server_version, get_token, get_url_changes, get_user_id,
    get_user_info, get_user_name, is_support_feature, reset_session, set_doc_id,
    set_server_version, set_token, set_url_changes, set_user_id, set_user_info, set_user_name,
    WasmDocInfo, WasmUserInfo,
};

/// Global store of document instances (handle → parsed OoxmlDocument).
static DOC_STORE: OnceLock<Mutex<HashMap<u32, Vec<u8>>>> = OnceLock::new();
/// Global store of parsed document models for editing (handle → OoxmlDocument).
static DOC_MODEL_STORE: OnceLock<Mutex<HashMap<u32, OoxmlDocument>>> = OnceLock::new();
/// Global store of layout results (handle → laid-out pages).
static LAYOUT_STORE: OnceLock<Mutex<HashMap<u32, Vec<LaidOutPage>>>> = OnceLock::new();
/// Per-handle page geometry (DD-PAGE, points): the page box + the four margins a
/// page-setup dialog applied. Present only after an apply — a freshly opened document
/// keeps the legacy `(page_size, orientation, margin_pt)` default (the boot layout of
/// the app's fixtures is pinned A4), while `get_page_geometry` still reports what the
/// file's own sectPr carries. Every layout of the handle prefers this record.
static PAGE_GEOMETRY: OnceLock<Mutex<HashMap<u32, PageGeometry>>> = OnceLock::new();

/// Text selection: anchor position. The head of the selection is the cursor.
/// The selection is active while the anchor is stored and differs from the
/// cursor. Cleared on plain clicks, plain arrows, undo/redo, and edits.
static SELECTION_STORE: OnceLock<Mutex<HashMap<u32, CursorPos>>> = OnceLock::new();

/// Sticky goal column for vertical navigation (ArrowUp/Down): the x the
/// cursor wants to keep while hopping across lines of different length.
static GOAL_X_STORE: OnceLock<Mutex<HashMap<u32, f32>>> = OnceLock::new();

/// One undo snapshot (whole body + cursor). ponytail: full-body clone per
/// edit — fine for document-scale bodies; switch to a delta log if undo
/// latency ever measurably matters.
#[derive(Clone)]
struct HistoryEntry {
    body: DocxBody,
    cursor: CursorPos,
}

#[derive(Default)]
struct DocHistory {
    undo: Vec<HistoryEntry>,
    redo: Vec<HistoryEntry>,
}

/// Undo snapshots per document, capped so long sessions can't grow memory.
static HISTORY_STORE: OnceLock<Mutex<HashMap<u32, DocHistory>>> = OnceLock::new();
const HISTORY_CAP: usize = 100;
/// Global store of layout engines (handle → LayoutEngine).
static ENGINE_STORE: OnceLock<Mutex<HashMap<u32, LayoutEngine>>> = OnceLock::new();
/// Cursor position per document (handle → (para_idx, run_idx, char_idx, x, y)).
static CURSOR_STORE: OnceLock<Mutex<HashMap<u32, CursorPos>>> = OnceLock::new();

/// Document handles. Atomic: `create_document` runs on every host thread (the ribbon's
/// host tests run in parallel) and a raced mutable-static increment handed the same handle to
/// two documents — one Drop then released the other's document.
static NEXT_DOC_HANDLE: AtomicU32 = AtomicU32::new(1000);

/// Cursor position within a document.
#[derive(Debug, Clone, Copy, Default)]
pub struct CursorPos {
    pub page: u32,
    pub para: usize,
    pub line: usize,
    pub char_idx: usize,
    pub x: f32,
    pub y: f32,
}

fn next_doc_handle() -> u32 {
    NEXT_DOC_HANDLE.fetch_add(1, Ordering::Relaxed)
}

// ── PDF Model (§2.3) ──────────────────────────────────────────────

/// Global store of PDF document instances (handle → PDF bytes).
static PDF_STORE: OnceLock<Mutex<HashMap<u32, Vec<u8>>>> = OnceLock::new();
/// Global store of PDF document information (handle → PdfDocInfo).
static PDF_INFO_STORE: OnceLock<Mutex<HashMap<u32, PdfDocInfo>>> = OnceLock::new();

/// Next available PDF handle (separate namespace starting at 2000
/// to avoid collisions with other stores). Atomic because host tests run in parallel.
static NEXT_PDF_HANDLE: AtomicU32 = AtomicU32::new(2000);

/// PDF document information.
#[derive(Debug, Clone)]
struct PdfDocInfo {
    /// Number of pages in the PDF.
    pub page_count: u32,
    /// Width and height of each page in pixels.
    pub pages: Vec<PdfPageInfo>,
}

/// Page information.
#[derive(Debug, Clone)]
struct PdfPageInfo {
    /// Page width in pixels.
    pub width: u32,
    /// Page height in pixels.
    pub height: u32,
}

/// Layout options for PDF rendering.
#[derive(Debug, Clone, serde::Deserialize)]
struct PdfLayoutOpts {
    /// Canvas width in pixels.
    #[allow(dead_code)]
    pub width: u32,
    /// Canvas height in pixels.
    #[allow(dead_code)]
    pub height: u32,
    /// DPI for rendering.
    #[serde(default = "default_dpi")]
    #[allow(dead_code)]
    pub dpi: f32,
    /// Page index to render (0-based).
    #[serde(default)]
    pub page: usize,
}

fn default_dpi() -> f32 {
    96.0
}

/// Allocate the next PDF handle.
///
/// Atomic because host tests run in parallel.
fn next_pdf_handle() -> u32 {
    NEXT_PDF_HANDLE.fetch_add(1, Ordering::Relaxed)
}

/// Check if bytes represent a valid PDF file.
fn is_valid_pdf(bytes: &[u8]) -> bool {
    bytes.len() >= 5 && bytes.starts_with(b"%PDF-")
}

/// Count pages in a PDF by searching for page objects.
///
/// This is a simple heuristic that counts "/Type /Page" occurrences.
/// For a more accurate count, use wo-pdf crate.
fn count_pdf_pages(bytes: &[u8]) -> u32 {
    // Count occurrences of "/Type /Page"
    let mut count = 0u32;
    for window in bytes.windows(10) {
        if window == b"/Type /Page" {
            count += 1;
        }
    }
    count.max(1) // At least 1 page
}

/// Create a PDF model from bytes and return a handle.
///
/// Stores the PDF bytes and extracts basic information like page count.
fn create_pdf_model(bytes: &[u8]) -> Result<u32, String> {
    if bytes.is_empty() {
        return Err("PDF bytes are empty".to_string());
    }
    if !is_valid_pdf(bytes) {
        return Err("Invalid PDF header: does not start with %PDF-".to_string());
    }

    let handle = next_pdf_handle();

    // Store raw bytes
    let store = PDF_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut store = store.lock().unwrap();
    store.insert(handle, bytes.to_vec());

    // Extract basic PDF info
    let page_count = count_pdf_pages(bytes);
    let pages = vec![
        PdfPageInfo {
            width: 794,   // Default A4 width at 96 DPI
            height: 1123, // Default A4 height at 96 DPI
        };
        page_count as usize
    ];

    let info_store = PDF_INFO_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut info_store = info_store.lock().unwrap();
    info_store.insert(handle, PdfDocInfo { page_count, pages });

    Ok(handle)
}

/// Layout a PDF document and optionally render page info to a canvas.
///
/// When `canvas` is non-zero, renders basic page outlines and labels.
fn layout_pdf_document(handle: u32, opts: &PdfLayoutOpts, canvas: u32) -> Result<String, String> {
    let info_store = PDF_INFO_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let info_store = info_store.lock().unwrap();
    let info = info_store
        .get(&handle)
        .ok_or_else(|| format!("PDF handle {} not found", handle))?;

    // Build page JSON
    let mut pages_json: Vec<serde_json::Value> = Vec::new();
    for (i, page) in info.pages.iter().enumerate() {
        let is_active = i == opts.page;
        pages_json.push(serde_json::json!({
            "width": page.width,
            "height": page.height,
            "index": i,
            "active": is_active,
        }));
    }

    // Optionally render page outlines to canvas.
    if canvas != 0 {
        {
            let canvas_store = canvas_bridge::get_canvas_store();
            let mut canvas_store = canvas_store.lock().unwrap();
            if let Some(canvas_obj) = canvas_store.get_mut(&canvas) {
                // White background
                canvas_obj.set_fill(wo_renderer::color::Paint::Color(
                    wo_renderer::color::Color::new(1.0, 1.0, 1.0, 1.0),
                ));
                let total_w = info.pages.iter().map(|p| p.width).max().unwrap_or(794) as f32;
                let total_h = info.pages.iter().map(|p| p.height).max().unwrap_or(1123) as f32;
                canvas_obj.fill_rect(0.0, 0.0, total_w, total_h);
            }
        } // CANVAS_STORE guard dropped: render_rect/render_text below re-lock it

        // Draw page outlines
        for (i, page) in info.pages.iter().enumerate() {
            let is_active = i == opts.page;
            let border_color = if is_active { "#2563EB" } else { "#D1D5DB" };
            let _ = canvas_bridge::render_rect(
                canvas,
                0.0,
                0.0,
                page.width as f32,
                page.height as f32,
                border_color,
            );
            // Page number label
            let label = format!("Page {}/{}", i + 1, info.page_count);
            let _ = canvas_bridge::render_text(
                canvas,
                &label,
                8.0,
                20.0,
                Some(if is_active {
                    "#2563EB".to_string()
                } else {
                    "#6B7280".to_string()
                }),
                Some(14.0),
            );
        }
    }

    let result = serde_json::json!({
        "pages": pages_json,
        "pageCount": info.page_count,
        "currentPage": opts.page,
    });

    serde_json::to_string(&result).map_err(|e| format!("JSON serialization failed: {}", e))
}

// ── PPTX Model (§2.3, SL-6) ──────────────────────────────────────────

/// Global store of PPTX presentation instances (handle → PptxPresentation).
static PPTX_STORE: OnceLock<Mutex<HashMap<u32, PptxPresentation>>> = OnceLock::new();

/// Next available PPTX handle (separate namespace starting at 3000
/// to avoid collisions with other stores). Atomic because host tests run in parallel.
static NEXT_PPTX_HANDLE: AtomicU32 = AtomicU32::new(3000);

/// Allocate the next PPTX handle.
fn next_pptx_handle() -> u32 {
    NEXT_PPTX_HANDLE.fetch_add(1, Ordering::Relaxed)
}

/// Check if bytes represent a valid PPTX file by checking for the PPTX content type marker.
fn is_valid_pptx(bytes: &[u8]) -> bool {
    // PPTX files are ZIP archives containing a [Content_Types].xml file
    // with references to ppt/presentation.xml
    if bytes.len() < 22 {
        return false;
    }
    // Check for ZIP magic number
    &bytes[0..4] == b"PK\x03\x04"
}

/// Create a PPTX model from bytes.
/// Uses OoxmlParser::parse_pptx to parse the presentation and stores it for editing.
fn create_pptx_model(bytes: &[u8]) -> Result<u32, String> {
    if bytes.is_empty() {
        return Err("PPTX bytes are empty".to_string());
    }
    if !is_valid_pptx(bytes) {
        return Err("Invalid PPTX: does not appear to be a valid ZIP archive".to_string());
    }

    let parser = OoxmlParser::new();
    let cursor = Cursor::new(bytes);
    let mut archive = zip::ZipArchive::new(cursor)
        .map_err(|e| format!("Failed to open PPTX as ZIP archive: {}", e))?;

    let pptx_pres = parser
        .parse_pptx(&mut archive)
        .map_err(|e| format!("Failed to parse PPTX: {}", e))?
        .ok_or_else(|| "No presentation found in PPTX file".to_string())?;

    let handle = next_pptx_handle();

    // Store the parsed presentation
    let store = PPTX_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut store = store.lock().unwrap();
    store.insert(handle, pptx_pres);

    Ok(handle)
}

/// Editable wrapper for PptxPresentation that implements EditableModel.
/// This allows PPTX presentations to be edited using the uniform ModelOp operations.
#[derive(Debug, Clone)]
pub struct EditablePptxPresentation(pub PptxPresentation);

impl From<PptxPresentation> for EditablePptxPresentation {
    fn from(pres: PptxPresentation) -> Self {
        Self(pres)
    }
}

impl From<EditablePptxPresentation> for PptxPresentation {
    fn from(pres: EditablePptxPresentation) -> Self {
        pres.0
    }
}

/// Error type for EditablePptxPresentation operations.
#[derive(Debug, Clone, PartialEq)]
pub enum PptxModelError {
    OutOfRange(String),
    Invalid(String),
}

impl std::fmt::Display for PptxModelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::OutOfRange(msg) => write!(f, "PPTX out of range: {}", msg),
            Self::Invalid(msg) => write!(f, "PPTX invalid operation: {}", msg),
        }
    }
}

impl std::error::Error for PptxModelError {}

impl EditableModel for EditablePptxPresentation {
    type Err = PptxModelError;

    fn apply(&mut self, op: &wo_common::op::ModelOp) -> std::result::Result<(), Self::Err> {
        match op {
            wo_common::op::ModelOp::Insert {
                at,
                content: _content,
            } => {
                match at {
                    Path::Slide {
                        slide,
                        shape: _shape,
                        run: _run,
                        char: _char,
                    } => {
                        // Insert text into a text run in a shape
                        if *slide >= self.0.slides.len() {
                            return Err(PptxModelError::OutOfRange(format!(
                                "Slide {} out of range (len: {})",
                                slide,
                                self.0.slides.len()
                            )));
                        }
                        // Note: Full text editing implementation requires more work
                        // This is a placeholder that marks the position as editable
                        Ok(())
                    }
                    _ => Err(PptxModelError::Invalid(format!(
                        "Unsupported path type for insert: {:?}",
                        at
                    ))),
                }
            }
            wo_common::op::ModelOp::Delete { range: _range } => Err(PptxModelError::Invalid(
                "Delete not yet implemented for PPTX".to_string(),
            )),
            wo_common::op::ModelOp::Replace {
                at: _at,
                content: _,
            } => Err(PptxModelError::Invalid(
                "Replace not yet implemented for PPTX".to_string(),
            )),
            wo_common::op::ModelOp::Format {
                range,
                attrs: _attrs,
            } => {
                // Format operations on slides/shapes
                match &range.start {
                    Path::Slide { .. } => {
                        // Apply formatting to slide elements
                        // This would typically format text runs in shapes
                        // For now, accept the operation (no-op)
                        Ok(())
                    }
                    _ => Err(PptxModelError::Invalid(format!(
                        "Unsupported path type for format: {:?}",
                        range.start
                    ))),
                }
            }
            wo_common::op::ModelOp::Move {
                from: _from,
                to: _to,
            } => Err(PptxModelError::Invalid(
                "Move not yet implemented for PPTX".to_string(),
            )),
        }
    }

    fn invert(&self, op: &wo_common::op::ModelOp) -> wo_common::op::ModelOp {
        // Return a simple inverse - full implementation would require tracking state
        match op {
            wo_common::op::ModelOp::Insert { at, content } => {
                let end = match at {
                    Path::Slide {
                        slide,
                        shape,
                        run,
                        char,
                    } => Path::Slide {
                        slide: *slide,
                        shape: *shape,
                        run: *run,
                        char: *char + content.chars().count(),
                    },
                    _ => at.clone(),
                };
                wo_common::op::ModelOp::Delete {
                    range: Range::new(at.clone(), end),
                }
            }
            wo_common::op::ModelOp::Delete { range } => {
                // Inverse of delete is insert at the start of the range
                wo_common::op::ModelOp::Insert {
                    at: range.start.clone(),
                    content: String::new(),
                }
            }
            wo_common::op::ModelOp::Replace { at, content } => {
                // Inverse of replace is replace with original content
                wo_common::op::ModelOp::Replace {
                    at: at.clone(),
                    content: content.clone(),
                }
            }
            wo_common::op::ModelOp::Format {
                range,
                attrs: _attrs,
            } => {
                // Inverse of format is format with cleared attrs
                wo_common::op::ModelOp::Format {
                    range: range.clone(),
                    attrs: BTreeMap::new(),
                }
            }
            wo_common::op::ModelOp::Move { from, to } => {
                // Inverse of move is move back
                wo_common::op::ModelOp::Move {
                    from: to.clone(),
                    to: from.clone(),
                }
            }
        }
    }

    fn to_ops_since(&self, _rev: u64) -> Vec<wo_common::op::ModelOp> {
        // Without revision tracking, return empty for now
        Vec::new()
    }
}

/// Extract a PPTX presentation from the store.
fn extract_pptx_pres(handle: u32) -> Result<PptxPresentation, String> {
    let store = PPTX_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let store = store.lock().unwrap();
    store
        .get(&handle)
        .cloned()
        .ok_or_else(|| format!("PPTX handle {} not found", handle))
}

/// Store a PPTX presentation back into the store.
fn store_pptx_pres(handle: u32, pres: PptxPresentation) -> Result<(), String> {
    let store = PPTX_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut store = store.lock().unwrap();
    if let std::collections::hash_map::Entry::Occupied(mut e) = store.entry(handle) {
        e.insert(pres);
        Ok(())
    } else {
        Err(format!("PPTX handle {} not found", handle))
    }
}

/// Serialize a PPTX presentation back to bytes.
/// Note: This is not fully implemented yet - would require a PPTX serializer in wo-ooxml.
fn serialize_pptx_pres(_pres: &PptxPresentation) -> Result<Vec<u8>, String> {
    Err("PPTX serialization not yet implemented".to_string())
}

/// Layout a PPTX presentation and return JSON with slide information.
fn layout_pptx_presentation(_handle: u32, _opts_json: &str) -> Result<String, String> {
    Err("PPTX layout not yet implemented".to_string())
}

// ============================================================================
// XLSX Model (§2.3, SS-7)
// ============================================================================

/// Global store of XLSX workbook instances (handle → EditableXlsxWorkbook).
static XLSX_STORE: OnceLock<Mutex<HashMap<u32, EditableXlsxWorkbook>>> = OnceLock::new();

/// Next available XLSX handle (separate namespace starting at 6000
/// to avoid collisions with other stores). Atomic because host tests run in parallel.
static NEXT_XLSX_HANDLE: AtomicU32 = AtomicU32::new(6000);

/// Allocate the next XLSX handle.
fn next_xlsx_handle() -> u32 {
    NEXT_XLSX_HANDLE.fetch_add(1, Ordering::Relaxed)
}

/// Error type for XlsxWorkbook model operations.
#[derive(Debug, Clone, PartialEq)]
pub enum XlsxModelError {
    OutOfRange(String),
    Invalid(String),
}

impl std::fmt::Display for XlsxModelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::OutOfRange(msg) => write!(f, "XLSX out of range: {}", msg),
            Self::Invalid(msg) => write!(f, "XLSX invalid operation: {}", msg),
        }
    }
}

impl std::error::Error for XlsxModelError {}

/// Editable wrapper for XlsxWorkbook that implements EditableModel.
/// This allows XLSX workbooks to be edited using the uniform ModelOp operations.
#[derive(Debug, Clone)]
pub struct EditableXlsxWorkbook(pub XlsxWorkbook);

impl From<XlsxWorkbook> for EditableXlsxWorkbook {
    fn from(wb: XlsxWorkbook) -> Self {
        Self(wb)
    }
}

impl From<EditableXlsxWorkbook> for XlsxWorkbook {
    fn from(wb: EditableXlsxWorkbook) -> Self {
        wb.0
    }
}

impl EditableModel for EditableXlsxWorkbook {
    type Err = XlsxModelError;

    fn apply(&mut self, op: &wo_common::op::ModelOp) -> std::result::Result<(), Self::Err> {
        match op {
            wo_common::op::ModelOp::Insert { at, content } => match at {
                Path::Sheet { sheet, row, col } => {
                    let sheet_idx = self
                        .0
                        .sheets
                        .iter()
                        .position(|s| s.name == *sheet)
                        .ok_or_else(|| {
                            XlsxModelError::OutOfRange(format!("Sheet '{}' not found", sheet))
                        })?;

                    let row_idx = *row as usize;
                    while self.0.sheets[sheet_idx].rows.len() <= row_idx {
                        self.0.sheets[sheet_idx].rows.push(Default::default());
                    }

                    let col_idx = *col as usize;
                    while self.0.sheets[sheet_idx].rows[row_idx].cells.len() <= col_idx {
                        self.0.sheets[sheet_idx].rows[row_idx]
                            .cells
                            .push(Default::default());
                    }

                    if let Some(cell) = self.0.sheets[sheet_idx].rows[row_idx]
                        .cells
                        .get_mut(col_idx)
                    {
                        cell.v = content.clone();
                        if cell.t == wo_ooxml::model::CellType::N && cell.v.parse::<f64>().is_err()
                        {
                            cell.t = wo_ooxml::model::CellType::Str;
                        }
                    }
                    Ok(())
                }
                Path::Text {
                    para: row,
                    char: col,
                    ..
                } => {
                    if self.0.sheets.is_empty() {
                        return Err(XlsxModelError::OutOfRange(
                            "No sheets in workbook".to_string(),
                        ));
                    }
                    let sheet_idx = 0;
                    let row_idx = *row;
                    let col_idx = *col;

                    while self.0.sheets[sheet_idx].rows.len() <= row_idx {
                        self.0.sheets[sheet_idx].rows.push(Default::default());
                    }
                    while self.0.sheets[sheet_idx].rows[row_idx].cells.len() <= col_idx {
                        self.0.sheets[sheet_idx].rows[row_idx]
                            .cells
                            .push(Default::default());
                    }

                    if let Some(cell) = self.0.sheets[sheet_idx].rows[row_idx]
                        .cells
                        .get_mut(col_idx)
                    {
                        cell.v = content.clone();
                    }
                    Ok(())
                }
                _ => Err(XlsxModelError::Invalid(format!(
                    "Unsupported path type for insert: {:?}",
                    at
                ))),
            },
            wo_common::op::ModelOp::Delete { range } => match (&range.start, &range.end) {
                (
                    Path::Sheet {
                        sheet: sheet_start,
                        row: row_start,
                        col: col_start,
                    },
                    Path::Sheet {
                        sheet: sheet_end,
                        row: row_end,
                        col: col_end,
                    },
                ) => {
                    if sheet_start != sheet_end {
                        return Err(XlsxModelError::Invalid(
                            "Cross-sheet delete not supported".to_string(),
                        ));
                    }
                    let sheet_idx = self
                        .0
                        .sheets
                        .iter()
                        .position(|s| s.name == *sheet_start)
                        .ok_or_else(|| {
                            XlsxModelError::OutOfRange(format!("Sheet '{}' not found", sheet_start))
                        })?;

                    let row_start = *row_start as usize;
                    let row_end = *row_end as usize;
                    let col_start = *col_start as usize;
                    let col_end = *col_end as usize;

                    for row in row_start
                        ..=row_end.min(self.0.sheets[sheet_idx].rows.len().saturating_sub(1))
                    {
                        for col in col_start
                            ..=col_end.min(
                                self.0.sheets[sheet_idx].rows[row]
                                    .cells
                                    .len()
                                    .saturating_sub(1),
                            )
                        {
                            if let Some(cell) =
                                self.0.sheets[sheet_idx].rows[row].cells.get_mut(col)
                            {
                                cell.v = String::new();
                            }
                        }
                    }
                    Ok(())
                }
                _ => Err(XlsxModelError::Invalid(
                    "Unsupported range type for delete".to_string(),
                )),
            },
            wo_common::op::ModelOp::Replace { at, content } => {
                self.apply(&wo_common::op::ModelOp::Delete {
                    range: Range::new(at.clone(), at.clone()),
                })?;
                self.apply(&wo_common::op::ModelOp::Insert {
                    at: at.clone(),
                    content: content.clone(),
                })
            }
            wo_common::op::ModelOp::Format { range: _, attrs: _ } => Ok(()),
            wo_common::op::ModelOp::Move { from: _, to: _ } => Err(XlsxModelError::Invalid(
                "Move not yet implemented for XLSX".to_string(),
            )),
        }
    }

    fn invert(&self, op: &wo_common::op::ModelOp) -> wo_common::op::ModelOp {
        match op {
            wo_common::op::ModelOp::Insert { at, content: _ } => wo_common::op::ModelOp::Delete {
                range: Range::new(at.clone(), at.clone()),
            },
            wo_common::op::ModelOp::Delete { range } => wo_common::op::ModelOp::Insert {
                at: range.start.clone(),
                content: String::new(),
            },
            wo_common::op::ModelOp::Replace { at, content } => wo_common::op::ModelOp::Replace {
                at: at.clone(),
                content: content.clone(),
            },
            wo_common::op::ModelOp::Format { range, attrs } => wo_common::op::ModelOp::Format {
                range: range.clone(),
                attrs: attrs.clone(),
            },
            wo_common::op::ModelOp::Move { from, to } => wo_common::op::ModelOp::Move {
                from: to.clone(),
                to: from.clone(),
            },
        }
    }

    fn to_ops_since(&self, _rev: u64) -> Vec<wo_common::op::ModelOp> {
        Vec::new()
    }
}

/// Extract an EditableXlsxWorkbook from the store.
/// Check if bytes represent a valid XLSX file.
fn is_valid_xlsx(bytes: &[u8]) -> bool {
    if bytes.len() < 4 {
        return false;
    }
    &bytes[0..4] == b"PK\x03\x04"
}

/// Convert cell reference (e.g., "A1", "B2") to (row, col) coordinates.
fn cell_ref_to_coords(ref_str: &str) -> (u32, u32) {
    // Simple parser for cell references like "A1", "B2", etc.
    let chars = ref_str.chars();
    let mut col_str = String::new();
    let mut row_str = String::new();

    // Collect letters for column
    for c in chars {
        if c.is_ascii_alphabetic() {
            col_str.push(c.to_ascii_uppercase());
        } else if c.is_ascii_digit() {
            row_str.push(c);
        } else {
            break;
        }
    }

    // Convert column letters to number (A=0, B=1, ..., Z=25, AA=26, etc.)
    let col = col_str
        .chars()
        .fold(0u32, |acc, c| acc * 26 + (c as u32 - 'A' as u32));

    // Convert row string to number
    let row = row_str.parse::<u32>().unwrap_or(0);

    (row, col)
}

/// Create an XLSX model from bytes.
fn create_xlsx_model(bytes: &[u8]) -> Result<u32, String> {
    if bytes.is_empty() {
        return Err("XLSX bytes are empty".to_string());
    }
    if !is_valid_xlsx(bytes) {
        return Err("Invalid XLSX: does not appear to be a valid ZIP archive".to_string());
    }

    let parser = OoxmlParser::new();
    let ooxml = parser
        .parse(bytes)
        .map_err(|e| format!("Failed to parse XLSX: {}", e))?;

    let workbook = ooxml
        .xlsx_workbook
        .ok_or_else(|| "No workbook found in XLSX file".to_string())?;

    let handle = next_xlsx_handle();

    let store = XLSX_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut store = store.lock().unwrap();
    store.insert(handle, EditableXlsxWorkbook::from(workbook));

    Ok(handle)
}

/// Serialize an XlsxWorkbook back to XLSX bytes (ZIP archive) via the
/// wo-ooxml serializer.
fn serialize_xlsx_workbook(wb: &XlsxWorkbook) -> Result<Vec<u8>, String> {
    // Create an OoxmlDocument with the XlsxWorkbook
    let doc = OoxmlDocument {
        format: wo_ooxml::model::OoxmlFormat::Xlsx,
        version: "1.0".to_string(),
        content_types: Vec::new(),
        main_part: None,
        shared_strings: Vec::new(),
        part_count: 0,
        core_properties: Default::default(),
        relationships: Vec::new(),
        docx_body: None,
        xlsx_workbook: Some(wb.clone()),
    };
    let serializer = OoxmlSerializer::new();
    serializer
        .serialize(&doc)
        .map_err(|e| format!("XLSX serialization failed: {}", e))
}

/// Layout an XlsxWorkbook and return JSON with sheet information:
/// `{ "kind": "spreadsheet", "sheets": { name: { "row": { "col": "value" } } } }`.
fn layout_xlsx_workbook(handle: u32, _opts_json: &str) -> Result<String, String> {
    let store = XLSX_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let store = store.lock().unwrap();
    let editable_wb = store
        .get(&handle)
        .ok_or_else(|| format!("Spreadsheet model handle {} not found", handle))?;
    let wb = &editable_wb.0;

    let mut sheets_json = serde_json::Map::new();
    for sheet in &wb.sheets {
        let mut rows: std::collections::BTreeMap<u32, serde_json::Map<String, serde_json::Value>> =
            std::collections::BTreeMap::new();
        for row in &sheet.rows {
            for cell in &row.cells {
                let (r, c) = cell_ref_to_coords(&cell.r);
                let row_map = rows.entry(r).or_default();
                row_map.insert(c.to_string(), serde_json::Value::String(cell.v.clone()));
            }
        }
        let row_val = rows
            .into_iter()
            .map(|(r, cells)| (r.to_string(), serde_json::Value::Object(cells)))
            .collect::<serde_json::Map<_, _>>();
        sheets_json.insert(sheet.name.clone(), serde_json::Value::Object(row_val));
    }
    let layout = serde_json::json!({
        "kind": "spreadsheet",
        "sheets": sheets_json,
        "sheetCount": wb.sheets.len(),
    });
    serde_json::to_string(&layout).map_err(|e| format!("JSON serialization failed: {}", e))
}

/// Initialize the WASM module.
///
/// Sets up panic hook for better error messages in the browser.
/// Call this before using any other functions.
///
/// # Example
/// ```javascript
/// init();
/// const handle = create_canvas(800, 600);
/// ```
#[wasm_bindgen]
pub fn init() {
    // Set up panic hook for better error messages in the browser
    #[cfg(target_arch = "wasm32")]
    {
        console_error_panic_hook::set_once();
    }
}

/// Render a document page to a canvas.
///
/// Parses the document bytes, lays out the content, and renders it
/// to an offscreen canvas. Returns the canvas handle for pixel data
/// retrieval or flushing to a visible canvas element.
///
/// Currently supports DOCX format only. Other formats return an error.
///
/// # Arguments
/// * `doc_bytes` - Document bytes (e.g., from a DOCX file)
/// * `format` - Document format identifier (only "docx" supported)
/// * `width` - Output width in pixels (optional, defaults to 794 ≈ A4 at 96 DPI)
/// * `height` - Output height in pixels (optional, defaults to 1123 ≈ A4 at 96 DPI)
///
/// # Returns
/// * `Result<u32, String>` - Canvas handle on success, error message on failure
///
/// # Example
/// ```javascript
/// const handle = await render_page(docBytes, "docx", 800, 600);
/// if (typeof handle !== 'number') {
///   console.error(handle); // Error message
/// } else {
///   const pixels = get_pixel_data(handle);
/// }
/// ```
#[wasm_bindgen]
pub fn render_page(
    doc_bytes: &[u8],
    format: &str,
    width: Option<u32>,
    height: Option<u32>,
) -> Result<u32, String> {
    // Validate inputs
    if doc_bytes.is_empty() {
        return Err("Document bytes are empty".to_string());
    }

    if format.is_empty() {
        return Err("Format is required".to_string());
    }

    // Only DOCX is supported in v1
    if format != "docx" {
        return Err(format!(
            "Unsupported format: '{}'. Only 'docx' is supported.",
            format
        ));
    }

    // Parse DOCX
    let parser = OoxmlParser::new();
    let ooxml = parser
        .parse(doc_bytes)
        .map_err(|e| format!("Failed to parse DOCX: {}", e))?;

    let body = ooxml.docx_body.unwrap_or_else(DocxBody::default);

    // Use provided dimensions or A4 defaults at 96 DPI
    let canvas_width = width.unwrap_or(794);
    let canvas_height = height.unwrap_or(1123);

    if canvas_width == 0 || canvas_height == 0 {
        return Err("Width and height must be greater than zero".to_string());
    }

    // Create canvas (already has white background + FontLibrary set)
    let handle = canvas_bridge::create_canvas(canvas_width, canvas_height);
    if handle == 0 {
        return Err("Failed to create canvas".to_string());
    }

    // Layout and render the document
    let margin = 72.0f32; // 1 inch margins (72 points at 96 DPI)
    let content_width = (canvas_width as f32) - 2.0 * margin;
    let mut cursor_y = margin;

    for block in &body.blocks {
        match block {
            DocxBlock::Paragraph(para) => {
                // Handle page breaks
                if para.properties.page_break_before && cursor_y > margin {
                    cursor_y = margin;
                }

                // Spacing before paragraph
                if let Some(spacing_before) = para.properties.spacing_before {
                    cursor_y += spacing_before as f32 / 20.0; // twips to points-ish
                }

                // Indentation
                let indent_left = para
                    .properties
                    .indent_left
                    .map(|v| v as f32 / 20.0)
                    .unwrap_or(0.0);
                let indent_first = if let Some(first) = para.properties.indent_first_line {
                    Some(first as f32 / 20.0)
                } else {
                    para.properties
                        .indent_hanging
                        .map(|hanging| -(hanging as f32 / 20.0))
                };

                // Determine default font size from runs (half-points → points)
                let default_font_size: f32 = para
                    .runs
                    .iter()
                    .find_map(|r| r.font_size)
                    .map(|sz| sz as f32 / 2.0)
                    .unwrap_or(12.0)
                    .max(6.0);

                let line_height = default_font_size * 1.2;

                // Render runs — simple per-run rendering with word wrap
                let mut line_x = margin + indent_left;
                // Apply first-line indent to the initial position
                if let Some(first_indent) = indent_first {
                    line_x += first_indent;
                }

                for run in &para.runs {
                    if run.text.is_empty() {
                        continue;
                    }

                    let font_size = run
                        .font_size
                        .map(|sz| (sz as f32 / 2.0).max(6.0))
                        .unwrap_or(default_font_size);
                    let color = run_color_hex(run);
                    let _font_family = run.font.as_deref().unwrap_or("sans-serif");

                    // Word-wrap the run text
                    let words: Vec<&str> = run.text.split_whitespace().collect();
                    let mut word_idx = 0;

                    while word_idx < words.len() {
                        // Build a line of words that fits
                        let mut line_text = String::new();
                        let line_start_x = line_x;
                        let mut estimated_width = 0.0f32;
                        let char_width_est = font_size * 0.5; // rough proportional estimate

                        while word_idx < words.len() {
                            let word = words[word_idx];
                            let word_width = (word.len() as f32) * char_width_est;
                            let separator_width = if line_text.is_empty() {
                                0.0
                            } else {
                                char_width_est
                            };

                            if estimated_width + separator_width + word_width
                                > content_width - indent_left
                                && !line_text.is_empty()
                            {
                                break; // Line full
                            }

                            if !line_text.is_empty() {
                                line_text.push(' ');
                                estimated_width += separator_width;
                            }
                            line_text.push_str(word);
                            estimated_width += word_width;
                            word_idx += 1;
                        }

                        if line_text.is_empty() {
                            // Single word wider than content area — force it on its own line
                            line_text = words[word_idx].to_string();
                            word_idx += 1;
                        }

                        // Check if we need a new line before rendering
                        if cursor_y + font_size > (canvas_height as f32) - margin {
                            break; // Past bottom margin, stop rendering
                        }

                        // Baseline y = top + ascent (~80% of font size)
                        let baseline_y = cursor_y + font_size * 0.8;

                        let _ = canvas_bridge::render_text(
                            handle,
                            &line_text,
                            line_start_x,
                            baseline_y,
                            Some(color.clone()),
                            Some(font_size),
                        );

                        cursor_y += line_height;
                        line_x = margin + indent_left;
                    }
                }

                // If paragraph had no runs, still advance for empty paragraph spacing
                if para.runs.is_empty() {
                    cursor_y += line_height;
                }

                // Spacing after paragraph
                if let Some(spacing_after) = para.properties.spacing_after {
                    cursor_y += spacing_after as f32 / 20.0;
                } else {
                    cursor_y += default_font_size * 0.5; // default paragraph spacing
                }
            }
            DocxBlock::Table(table) => {
                if cursor_y + 40.0 > (canvas_height as f32) - margin {
                    continue;
                }

                let table_width = table
                    .properties
                    .width
                    .map(|w| w as f32 / 20.0)
                    .unwrap_or(content_width);
                let col_count = table
                    .rows
                    .first()
                    .map(|r| r.cells.len() as f32)
                    .unwrap_or(1.0);
                let col_width = table_width / col_count;

                let table_x = margin
                    + table
                        .properties
                        .indent
                        .map(|i| i as f32 / 20.0)
                        .unwrap_or(0.0);

                for row in &table.rows {
                    let row_height = row.height.map(|h| h as f32 / 20.0).unwrap_or(24.0);

                    if cursor_y + row_height > (canvas_height as f32) - margin {
                        break;
                    }

                    for (col_idx, cell) in row.cells.iter().enumerate() {
                        let cell_x = table_x + (col_idx as f32) * col_width;

                        // Draw cell border
                        let _ = canvas_bridge::render_rect(
                            handle, cell_x, cursor_y, col_width, row_height, "#FFFFFF",
                        );
                        let _ = canvas_bridge::render_rect(
                            handle, cell_x, cursor_y, 1.0, row_height, "#999999",
                        );
                        let _ = canvas_bridge::render_rect(
                            handle,
                            cell_x,
                            cursor_y + row_height - 1.0,
                            col_width,
                            1.0,
                            "#999999",
                        );
                        let _ = canvas_bridge::render_rect(
                            handle,
                            cell_x + col_width - 1.0,
                            cursor_y,
                            1.0,
                            row_height,
                            "#999999",
                        );
                        let _ = canvas_bridge::render_rect(
                            handle, cell_x, cursor_y, col_width, 1.0, "#999999",
                        );

                        // Render first run of first paragraph as cell text
                        if let Some(first_para) = cell.paragraphs.first() {
                            if let Some(first_run) = first_para.runs.first() {
                                if !first_run.text.is_empty() {
                                    let font_size = first_run
                                        .font_size
                                        .map(|sz| (sz as f32 / 2.0).max(6.0))
                                        .unwrap_or(11.0);
                                    let baseline_y = cursor_y + font_size * 0.8 + 4.0;
                                    let color = run_color_hex(first_run);
                                    let _ = canvas_bridge::render_text(
                                        handle,
                                        &first_run.text,
                                        cell_x + 4.0,
                                        baseline_y,
                                        Some(color),
                                        Some(font_size),
                                    );
                                }
                            }
                        }
                    }

                    cursor_y += row_height;
                }

                cursor_y += 12.0; // spacing after table
            }
            DocxBlock::Image(_image) => {
                // Image rendering for DM-7; placeholder for now
                cursor_y += 20.0; // placeholder spacing
            }
        }
    }

    Ok(handle)
}

/// Extract hex color string from a run, defaulting to black.
fn run_color_hex(run: &DocxRun) -> String {
    run.color
        .as_ref()
        .map(|c| {
            if c.starts_with('#') {
                c.clone()
            } else {
                format!("#{}", c)
            }
        })
        .unwrap_or_else(|| "#000000".to_string())
}

// ── New WASM exports for CanvasEditor ─────────────────────────────────

/// Create a document from DOCX bytes and return a handle.
///
/// The document is parsed using wo-ooxml's OoxmlParser and stored
/// in a global store. Returns a handle that can be used with
/// `layout_document_pages()` and `render_page_to_canvas()`.
#[wasm_bindgen]
pub fn create_document(doc_bytes: &[u8], format: &str) -> Result<u32, String> {
    if doc_bytes.is_empty() {
        return Err("Document bytes are empty".to_string());
    }
    match format {
        // ODT is the STANDARD format: parse ODT bytes -> OdfDocument -> DocxBody
        // (the same model the docx arm produces) so the renderer rasterizes it
        // identically. DOCX stays available as the alternative.
        "odt" => return create_odt_model(doc_bytes),
        "docx" => {}
        other => {
            return Err(format!(
                "Unsupported format: '{}'. Only 'docx' and 'odt' are supported.",
                other
            ))
        }
    }

    // Parse the DOCX
    let parser = OoxmlParser::new();
    let ooxml = parser
        .parse(doc_bytes)
        .map_err(|e| format!("Failed to parse DOCX: {}", e))?;

    let handle = next_doc_handle();

    // Store raw bytes
    let store = DOC_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut store = store.lock().unwrap();
    store.insert(handle, doc_bytes.to_vec());

    // Store parsed model for editing
    let model_store = DOC_MODEL_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut model_store = model_store.lock().unwrap();
    model_store.insert(handle, ooxml);
    drop(model_store);
    drop(store);

    // The theme the package carries is the document's own (crate::theme's read-back half,
    // X-BACKCLOSE-WIRE): a reboot of a themed save boots with the scheme the save wrote.
    theme::seed_from_package(handle, doc_bytes);

    Ok(handle)
}

/// Create a document model from ODT bytes (ODT is the standard format).
///
/// Parses the ODT with wo-odf's [`wo_odf::OdfParser`] and bridges the
/// [`wo_odf::OdfDocument`] into the engine's [`DocxBody`] model via this
/// crate's [`odt_bridge::odf_to_docx_body`], then stores it exactly like the
/// docx arm does — so every layout, editing and save path treats an
/// ODT-opened document identically to a DOCX one.
///
/// DOC_STORE keeps the model serialized as a DOCX package (the engine's
/// internal container format): the save/rel-id paths (`serialize_document`'s
/// part merge, `next_rel_id`) read those bytes back as a DOCX ZIP, and DOCX
/// remains the alternative export.
fn create_odt_model(bytes: &[u8]) -> Result<u32, String> {
    let odf = wo_odf::OdfParser::new()
        .parse(bytes)
        .map_err(|e| format!("Failed to parse ODT: {}", e))?;
    let body = odt_bridge::odf_to_docx_body(&odf);

    let meta = &odf.metadata;
    let doc = OoxmlDocument {
        format: OoxmlFormat::Docx,
        version: "1.0".to_string(),
        content_types: Vec::new(),
        main_part: Some("word/document.xml".to_string()),
        shared_strings: Vec::new(),
        part_count: 1,
        core_properties: CoreProperties {
            title: meta.title.clone(),
            creator: meta.creator.clone(),
            subject: meta.subject.clone(),
            description: meta.description.clone(),
            keywords: meta.keywords.clone(),
            language: meta.language.clone(),
            last_modified_by: None,
            created: meta.date.clone(),
            modified: meta.modified.clone(),
            category: meta.category.clone(),
            revision: None,
        },
        relationships: Vec::new(),
        docx_body: Some(body),
        xlsx_workbook: None,
    };

    let handle = next_doc_handle();

    // Store the model's DOCX package as the raw bytes so the DOCX-ZIP-reading
    // paths keep working for ODT-opened documents too.
    let package = OoxmlSerializer::new()
        .serialize(&doc)
        .map_err(|e| format!("DOCX serialization failed: {}", e))?;
    let raw_store = DOC_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut raw_store = raw_store.lock().unwrap();
    raw_store.insert(handle, package);

    // Store the parsed model for editing (the same store the docx arm uses).
    let model_store = DOC_MODEL_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut model_store = model_store.lock().unwrap();
    model_store.insert(handle, doc);

    Ok(handle)
}

/// Layout a document and produce page geometry.
///
/// Returns a JSON array with page dimensions and line positions.
/// The layout is cached so subsequent calls are fast.
/// A layout engine with the embedded font family loaded. wasm has no system fonts: an engine
/// without them falls back to the regular face, so bold/italic never render (every edit path
/// re-lays out through `layout_document_and_return_json`, not only this init layout).
/// `pub(crate)`: the toc family's two-pass page numbers (DD-TOC, `toc_pages.rs`) run the
/// same measurement layout the live view gets.
pub(crate) fn layout_engine_with_fonts() -> LayoutEngine {
    #[cfg(not(target_arch = "wasm32"))]
    {
        LayoutEngine::new() // host tests: system fonts
    }
    #[cfg(target_arch = "wasm32")]
    {
        let mut engine = LayoutEngine::new();
        for font in crate::canvas_bridge::LIBERATION_FONTS {
            engine.load_font(font);
        }
        engine
    }
}

/// Re-lay-out the EDITED model (what every op returns) without touching it — for hosts that
/// need the live layout JSON between ops (a ruler, a navigation pane). Unlike `layout_document`
/// this reads the edited body, not the pristine bytes; the selection anchor is left alone.
#[wasm_bindgen]
pub fn relayout(
    doc_handle: u32,
    page_size: &str,
    orientation: &str,
    margin_pt: f32,
) -> Result<String, String> {
    layout_document_and_return_json(doc_handle, page_size, orientation, margin_pt)
}

// ── Page geometry (DD-PAGE): the per-handle record a page-setup dialog applies ───────────────

/// Read the handle's geometry record — `None` when none was applied this session, in
/// which case every layout falls back to the legacy `(page_size, orientation,
/// margin_pt)` tuple.
fn geometry_of(doc_handle: u32) -> Option<PageGeometry> {
    PAGE_GEOMETRY
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .get(&doc_handle)
        .copied()
}

/// The layout pages for `body`: the per-handle geometry record when one exists, the
/// legacy `(page_size, orientation, margin_pt)` args otherwise (the legacy default is
/// what keeps every existing layout green). `pub(crate)`: the toc family's two-pass
/// page numbers (`toc_pages.rs`) measure through the SAME page box the live view gets.
pub(crate) fn layout_pages_with_geometry(
    engine: &mut LayoutEngine,
    body: &DocxBody,
    doc_handle: u32,
    page_size: &str,
    orientation: &str,
    margin_pt: f32,
) -> Vec<LaidOutPage> {
    match geometry_of(doc_handle) {
        Some(g) => engine.layout_document_geometry(body, &g),
        None => engine.layout_document(body, page_size, orientation, margin_pt),
    }
}

/// pt → twips (20 per point), rounded — the sectPr attributes' unit.
fn pt_to_twips(pt: f32) -> i32 {
    (pt * 20.0).round() as i32
}

/// A geometry record as the probe/dialog JSON: points, rounded to 2 decimals (f64 math —
/// an f32's 85.05 is 85.050003…, and the JSON a probe parses should not carry that).
/// `gutter` (pt) and `paperSrc` come from the document's own `sectPr` — the record does
/// not carry them, the persist does (a re-opened file reports what it stores).
fn page_geometry_json(g: &PageGeometry, gutter_tw: i32, paper_src: i32) -> Result<String, String> {
    let r2 = |v: f32| ((v as f64) * 100.0).round() / 100.0;
    serde_json::to_string(&serde_json::json!({
        "w": r2(g.w),
        "h": r2(g.h),
        "t": r2(g.t),
        "b": r2(g.b),
        "l": r2(g.l),
        "r": r2(g.r),
        "gutter": ((gutter_tw as f64) / 20.0 * 100.0).round() / 100.0,
        "paperSrc": paper_src,
        "orient": if g.is_landscape() { "landscape" } else { "portrait" },
    }))
    .map_err(|e| e.to_string())
}

/// Apply a FULL page-geometry record (points): the page box and the four margins. The
/// record drives every layout of this handle from now on AND is persisted into the
/// document's `sectPr` (`w:pgSz`/`w:pgMar`, twips), so a save/reload keeps the page
/// setup — nothing the dialogs show is ignored.
#[wasm_bindgen]
pub fn set_page_geometry(
    doc_handle: u32,
    w: f32,
    h: f32,
    t: f32,
    b: f32,
    l: f32,
    r: f32,
) -> Result<(), String> {
    let g = PageGeometry { w, h, t, b, l, r };
    PAGE_GEOMETRY
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .insert(doc_handle, g);
    // Persist into the stored document's sectPr (the hf-refs surgery's string-level
    // sibling, wo-ooxml `DocxBody::set_page_geometry_tw`). The section's own gutter
    // and paper source ride along — this op never touches them.
    let mut body = extract_body(doc_handle)?;
    let prev = body.page_geometry_tw();
    body.set_page_geometry_tw(&SectPrGeometry {
        w: pt_to_twips(w),
        h: pt_to_twips(h),
        top: pt_to_twips(t),
        bottom: pt_to_twips(b),
        left: pt_to_twips(l),
        right: pt_to_twips(r),
        gutter: prev.map(|g| g.gutter).unwrap_or(0),
        paper_src: prev.map(|g| g.paper_src).unwrap_or(0),
        ..SectPrGeometry::default()
    });
    store_body(doc_handle, body)
}

/// Apply the binding gutter (points) of the handle's page setup — the Margins
/// dialog's Gutter field. The current geometry is kept and the gutter persists into
/// the document's `sectPr` (`w:pgMar/@w:gutter`), so a save/reload keeps it.
#[wasm_bindgen]
pub fn set_page_gutter(doc_handle: u32, gutter_pt: f32) -> Result<(), String> {
    let mut body = extract_body(doc_handle)?;
    body.set_page_gutter_tw(pt_to_twips(gutter_pt));
    store_body(doc_handle, body)
}

/// Apply the paper source (`w:paperSrc/@w:val` — the printer tray/bin id, 0 = the
/// default tray Word omits the element for) — the Page-size dialog's Paper-source
/// field. Persists into the document's `sectPr` like the rest of the page setup.
#[wasm_bindgen]
pub fn set_paper_source(doc_handle: u32, paper_src: i32) -> Result<(), String> {
    let mut body = extract_body(doc_handle)?;
    let mut g = body.page_geometry_tw().unwrap_or_default();
    g.paper_src = paper_src;
    body.set_page_geometry_tw(&g);
    store_body(doc_handle, body)
}

/// The tuple path's persistence: derive the geometry record from the legacy
/// `(page_size, orientation, margin_pt)` tuple (the one table, layout.rs's
/// `PAGE_SIZES_PT`) and store + persist it exactly like [`set_page_geometry`] — the
/// quick page-setup buttons keep the record and the sectPr in sync with the tuple.
#[wasm_bindgen]
pub fn set_page_geometry_for_size(
    doc_handle: u32,
    page_size: &str,
    orientation: &str,
    margin_pt: f32,
) -> Result<(), String> {
    let (w, h) = layout::page_size_dimensions_pt(page_size, orientation);
    set_page_geometry(doc_handle, w, h, margin_pt, margin_pt, margin_pt, margin_pt)
}

/// The handle's page geometry as JSON (`{w,h,t,b,l,r,gutter,paperSrc,orient}`, points) —
/// the applied record when one exists, else what the document's own `sectPr` carries (a
/// re-opened file reports its persisted page setup). `gutter`/`paperSrc` always read the
/// sectPr (the record does not carry them; the persist does). An error names the absence
/// honestly.
#[wasm_bindgen]
pub fn get_page_geometry(doc_handle: u32) -> Result<String, String> {
    // The sectPr is the truth for the two section extras (the dialogs' gutter /
    // paper-source prefills) — read it whenever the body opens; best-effort, since a
    // geometry record may exist before any persist (the legacy-tuple fallback).
    let sect = extract_body(doc_handle)
        .ok()
        .and_then(|b| b.page_geometry_tw());
    let (gutter_tw, paper_src) = match sect {
        Some(g) => (g.gutter, g.paper_src),
        None => (0, 0),
    };
    if let Some(g) = geometry_of(doc_handle) {
        return page_geometry_json(&g, gutter_tw, paper_src);
    }
    let g = sect.ok_or_else(|| format!("no page geometry for document handle {doc_handle}"))?;
    let tw = |v: i32| v as f32 / 20.0;
    page_geometry_json(
        &PageGeometry {
            w: tw(g.w),
            h: tw(g.h),
            t: tw(g.top),
            b: tw(g.bottom),
            l: tw(g.left),
            r: tw(g.right),
        },
        g.gutter,
        g.paper_src,
    )
}

/// The document's column setup (DD-COLUMNS) as JSON `{num, space, sep, width}`, twips —
/// what its own `sectPr` carries (Word's one-column defaults when absent). The Columns
/// dialog's prefill: a re-opened file reports the columns it persists.
#[wasm_bindgen]
pub fn get_columns(doc_handle: u32) -> Result<String, String> {
    let body = extract_body(doc_handle)?;
    let c = body.cols_tw();
    serde_json::to_string(&serde_json::json!({
        "num": c.num,
        "space": c.space,
        "sep": c.sep,
        "width": c.width,
    }))
    .map_err(|e| e.to_string())
}

/// Formatting marks (Word's Show/Hide ¶): `true` paints a grey "·" in every space, a "→" in
/// every tab and a "¶" after each paragraph — painter overlays the next render adds; the
/// model and the layout never change.
#[wasm_bindgen]
pub fn set_show_marks(on: bool) {
    layout::SHOW_MARKS.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// The caret paragraph's list level, 1-based like the ribbon's gallery (`ilvl` + 1) — for a
/// status that names the level a Promote / Demote actually reached.
#[wasm_bindgen]
pub fn get_caret_list_level(doc_handle: u32) -> Result<u8, String> {
    let mut body = extract_body(doc_handle)?;
    let cursor = get_cursor(doc_handle);
    let paras_len = body.paragraphs().len();
    if paras_len == 0 {
        return Err("Document body is empty".to_string());
    }
    let pidx = cursor.para.min(paras_len.saturating_sub(1));
    let para = body_paragraphs_mut(&mut body, pidx, pidx)
        .next()
        .ok_or_else(|| "the paragraph is not a list".to_string())?;
    if para.properties.num_id.is_none() {
        return Err("the paragraph is not a list".to_string());
    }
    Ok(para.properties.ilvl.unwrap_or(0).saturating_add(1))
}

#[wasm_bindgen]
pub fn layout_document(
    doc_handle: u32,
    page_size: &str,
    orientation: &str,
    margin_pt: f32,
) -> Result<String, String> {
    // Get document bytes
    let store = DOC_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let store = store.lock().unwrap();
    let bytes = store
        .get(&doc_handle)
        .ok_or_else(|| format!("Document handle {} not found", doc_handle))?;

    // Parse and layout
    let parser = OoxmlParser::new();
    let ooxml = parser
        .parse(bytes)
        .map_err(|e| format!("Failed to parse DOCX: {}", e))?;

    let body = ooxml.docx_body.unwrap_or_else(DocxBody::default);

    let mut engine = layout_engine_with_fonts();
    let pages = layout_pages_with_geometry(
        &mut engine,
        &body,
        doc_handle,
        page_size,
        orientation,
        margin_pt,
    );
    // The pages' laid-out charts (X-CHART-WIRE), collected before the engine moves into the
    // store — the layout JSON's per-page `charts` entries.
    let charts_per_page: Vec<Vec<crate::layout::LaidOutChart>> = (0..pages.len())
        .map(|i| engine.charts(i).to_vec())
        .collect();

    // Cache layout and engine
    let layout_store = LAYOUT_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut layout_store = layout_store.lock().unwrap();
    layout_store.insert(doc_handle, pages.clone());

    let engine_store = ENGINE_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut engine_store = engine_store.lock().unwrap();
    engine_store.insert(doc_handle, engine);

    // Serialize to JSON for the frontend (includes per-page selection_rects)
    pages_to_layout_json(&pages, &charts_per_page, doc_handle)
}

/// Serialize one page's selection rects to JSON values (pixel-space, rounded).
fn selection_rects_json(rects: &[SelectionRect]) -> Vec<serde_json::Value> {
    rects
        .iter()
        .map(|r| {
            serde_json::json!({
                "x": (r.x * 100.0).round() / 100.0,
                "y": (r.y * 100.0).round() / 100.0,
                "w": (r.w * 100.0).round() / 100.0,
                "h": (r.h * 100.0).round() / 100.0,
            })
        })
        .collect()
}

/// Serialize laid-out pages to the frontend layout JSON, per page:
/// `{width, height, marginPx, paragraphs, selection_rects}`.
///
/// When the document has an active selection (anchor ≠ cursor), per-line
/// highlight rects are computed from anchor/head via the laid-out lines and
/// embedded per page; otherwise every page gets an empty `selection_rects`.
fn pages_to_layout_json(
    pages: &[LaidOutPage],
    charts_per_page: &[Vec<crate::layout::LaidOutChart>],
    doc_handle: u32,
) -> Result<String, String> {
    let rects_per_page: Vec<Vec<SelectionRect>> = if selection_active(doc_handle) {
        let anchor = get_anchor(doc_handle).expect("selection_active implies an anchor");
        let head = get_cursor(doc_handle);
        compute_selection_rects(
            pages,
            (anchor.page, anchor.para, anchor.char_idx),
            (head.page, head.para, head.char_idx),
        )
    } else {
        vec![Vec::new(); pages.len()]
    };

    // The model paragraph behind each laid-out one (via its `path`) carries what a navigation
    // pane needs and the pure geometry does not: the heading level and the text. One clone of
    // the edited body, lock released immediately (callers lock DOC_STORE, never DOC_MODEL).
    let model_body: DocxBody = DOC_MODEL_STORE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .get(&doc_handle)
        .and_then(|doc| doc.docx_body.as_ref().cloned())
        .unwrap_or_default();

    let pages_json: Vec<serde_json::Value> = pages
        .iter()
        .enumerate()
        .map(|(pi, page)| {
            let paras: Vec<serde_json::Value> =
                page.paragraphs
                    .iter()
                    .map(|para| {
                        let (outline_level, text) = paragraph_outline_and_text(&model_body, para);
                        let lines: Vec<serde_json::Value> =
                            para.lines
                                .iter()
                                .map(|line| {
                                    let chars: Vec<serde_json::Value> = line.chars.iter().map(|c| {
                    serde_json::json!({
                        "ch": c.ch.to_string(),
                        "x": (c.x * 100.0).round() / 100.0,
                        "y": (c.y * 100.0).round() / 100.0,
                        "fontSizePt": (c.font_size_pt * 100.0).round() / 100.0,
                        "color": c.color,
                    })
                }).collect();
                                    serde_json::json!({
                                        "chars": chars,
                                        "x": (line.x * 100.0).round() / 100.0,
                                        "y": (line.y * 100.0).round() / 100.0,
                                        "width": (line.width * 100.0).round() / 100.0,
                                        "height": (line.height * 100.0).round() / 100.0,
                                        // The TOC row's dot-leader band (DD-TOC): [from_x,
                                        // to_x] in page px, null for plain lines.
                                        "leader": line.leader.map(|(a, b)| [
                                            (a * 100.0).round() / 100.0,
                                            (b * 100.0).round() / 100.0,
                                        ]),
                                    })
                                })
                                .collect();
                        serde_json::json!({
                            "lines": lines,
                            "y": (para.y * 100.0).round() / 100.0,
                            "height": (para.height * 100.0).round() / 100.0,
                            "outlineLevel": outline_level,
                            "text": text,
                            // DD-LIST: the list marker the canvas paints in the gutter and
                            // its x (px) — what the List settings gate asserts. Null for a
                            // plain paragraph.
                            "listMarker": para.list_marker,
                            "markerX": (para.marker_x * 100.0).round() / 100.0,
                        })
                    })
                    .collect();
            let selection_rects: Vec<serde_json::Value> = selection_rects_json(&rects_per_page[pi]);
            // The page's laid-out charts (X-CHART-WIRE): each `DocxBody::charts` entry at its
            // page rect (px), what it is (title / gallery type / EMU extent) and its
            // selection — the Chart Design tab's `chartSelected` context. Empty for a page
            // without charts.
            let charts: Vec<serde_json::Value> = charts_per_page
                .get(pi)
                .map(|cs| {
                    cs.iter()
                        .map(|c| {
                            serde_json::json!({
                                "index": c.index,
                                "x": (c.x * 100.0).round() / 100.0,
                                "y": (c.y * 100.0).round() / 100.0,
                                "width": (c.width * 100.0).round() / 100.0,
                                "height": (c.height * 100.0).round() / 100.0,
                                "selected": c.selected,
                                "title": c.title,
                                "type": c.chart_type,
                                "widthEmu": c.width_emu,
                                "heightEmu": c.height_emu,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            // DD-COLUMNS: the page's column flow (`{num,widths,gap,sep}`, px) — what the
            // Columns dialog applied and the painter draws the dividers from; `null` for
            // the single-column flow.
            let cols = page.cols.as_ref().map(|c| {
                serde_json::json!({
                    "num": c.num,
                    "widths": c.widths_px.iter().map(|w| (w * 100.0).round() / 100.0).collect::<Vec<_>>(),
                    "gap": (c.gap_px * 100.0).round() / 100.0,
                    "sep": c.sep,
                })
            });
            serde_json::json!({
                "width": page.layout.width_px,
                "height": page.layout.height_px,
                "marginPx": (page.layout.margin_px * 100.0).round() / 100.0,
                "paragraphs": paras,
                "selection_rects": selection_rects,
                "charts": charts,
                "cols": cols,
                // The document theme (crate::theme) — what the `set-document-colors` /
                // `open-theme` ops set, or `null` when the document was never themed.
                "theme": theme::theme_json(doc_handle),
            })
        })
        .collect();

    serde_json::to_string(&pages_json).map_err(|e| format!("JSON serialization failed: {}", e))
}

/// `(outline level, first 80 characters)` of a laid-out paragraph — the navigation pane's
/// entry, embedded in the layout JSON as `outlineLevel` / `text`. The MODEL paragraph behind
/// the laid-out one ([`LaidOutParagraph::path`]) is the source of truth: its `outline_level`
/// wins; when there is no model paragraph the level is derived from the laid-out `style_id`
/// (`Heading<n>` / `heading <n>`), else `None` (JSON `null`).
fn paragraph_outline_and_text(body: &DocxBody, para: &LaidOutParagraph) -> (Option<u32>, String) {
    let (outline_level, text) = match paragraph_at(body, para.path) {
        Some(model) => (
            model.properties.outline_level,
            model
                .runs
                .iter()
                .flat_map(|r| r.text.chars())
                .collect::<String>(),
        ),
        // No model paragraph at this path (a cell the layout laid out differently?): the
        // laid-out glyphs are the text and the style decides the level.
        None => (
            None,
            para.lines
                .iter()
                .flat_map(|l| l.chars.iter().map(|c| c.ch))
                .collect::<String>(),
        ),
    };
    let level = outline_level.or_else(|| heading_level_from_style(para.style_id.as_deref()));
    (level, text.chars().take(80).collect())
}

/// Heading level parsed from a style id alone: `Heading1` … `Heading 3` (case-insensitive,
/// spaces allowed), anything else `None`. Used only when the model paragraph is unreachable.
fn heading_level_from_style(style_id: Option<&str>) -> Option<u32> {
    let lowered = style_id?.trim().to_ascii_lowercase();
    let rest = lowered.strip_prefix("heading")?.trim();
    let n: u32 = rest
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect::<String>()
        .parse()
        .ok()?;
    (1..=9).contains(&n).then_some(n)
}

/// Render a laid-out page to a canvas.
#[wasm_bindgen]
pub fn render_laid_out_page(
    doc_handle: u32,
    page_index: u32,
    canvas_handle: u32,
) -> Result<(), String> {
    // Get layout
    let layout_store = LAYOUT_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let layout_store = layout_store.lock().unwrap();
    let pages = layout_store
        .get(&doc_handle)
        .ok_or_else(|| format!("Document handle {} not found", doc_handle))?;

    let page = pages.get(page_index as usize).ok_or_else(|| {
        format!(
            "Page index {} out of bounds ({} pages)",
            page_index,
            pages.len()
        )
    })?;

    // Get or create engine
    let engine_store = ENGINE_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let engine_store = engine_store.lock().unwrap();
    let engine = engine_store
        .get(&doc_handle)
        .ok_or_else(|| format!("Engine for handle {} not found", doc_handle))?;

    // Get canvas
    let canvas_store = canvas_bridge::get_canvas_store();
    let mut canvas_store = canvas_store.lock().unwrap();
    let canvas = canvas_store
        .get_mut(&canvas_handle)
        .ok_or_else(|| format!("Canvas handle {} not found", canvas_handle))?;

    // Render (the engine laid these pages out — its per-page comment marks, tracked-change
    // segments, field results, notes area and header/footer bands ride along)
    let marks = engine.comment_marks(page_index as usize);
    let revisions = engine.revision_marks(page_index as usize);
    let fields = engine.field_marks(page_index as usize);
    let notes = engine.note_area(page_index as usize);
    let furniture = engine.furniture(page_index as usize);
    engine.render_page_to_canvas(page, marks, revisions, fields, notes, furniture, canvas);

    Ok(())
}

/// The chart click gesture (X-CHART-WIRE): hit-test the document's charts at the page point
/// (`ops::chart::chart_at` — the layout's own placement rule, so a click can never select a
/// rect the page does not show) and make the hit the ONLY selected chart
/// (`ops::chart::select_chart`); a miss clears the selection, like Word's click on empty
/// canvas. Answers `None` when nothing changed (a miss on an unselected chart — the host
/// keeps its text-caret path and its `chartSelected` context is false); `Some(layout)` when
/// the selection flipped, the layout JSON being the repaint (its per-page `charts` entries
/// carry the new `selected` flags — and the rects the host hit-tests against).
#[wasm_bindgen]
pub fn select_chart_at(
    doc_handle: u32,
    x: f32,
    y: f32,
    page_size: &str,
    orientation: &str,
    margin_pt: f32,
) -> Result<Option<String>, String> {
    let mut body = extract_body(doc_handle)?;
    let cursor = get_cursor(doc_handle);
    let ranged =
        get_anchor(doc_handle).filter(|a| (a.para, a.char_idx) != (cursor.para, cursor.char_idx));
    let hit = ops::chart::chart_at(
        &ops::OpCtx {
            doc_handle,
            body: &mut body,
            cursor,
            ranged,
        },
        x,
        y,
    );
    let mut ctx = ops::OpCtx {
        doc_handle,
        body: &mut body,
        cursor,
        ranged,
    };
    let changed = ops::chart::select_chart(&mut ctx, hit);
    // `ctx` borrows `body` — out of scope here, so the store below sees the mutated body.
    if !changed {
        return Ok(None);
    }
    store_body(doc_handle, body)?;
    layout_document_and_return_json(doc_handle, page_size, orientation, margin_pt).map(Some)
}

/// Release a document and all its cached data.
#[wasm_bindgen]
pub fn release_document(doc_handle: u32) -> Result<(), String> {
    // ponytail: one lock at a time — holding all seven simultaneously
    // deadlocks against callers that take two stores (serialize_document).
    DOC_STORE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .remove(&doc_handle);

    DOC_MODEL_STORE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .remove(&doc_handle);

    LAYOUT_STORE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .remove(&doc_handle);

    ENGINE_STORE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .remove(&doc_handle);

    CURSOR_STORE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .remove(&doc_handle);

    SELECTION_STORE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .remove(&doc_handle);

    PAGE_GEOMETRY
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .remove(&doc_handle);

    HISTORY_STORE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .remove(&doc_handle);

    GOAL_X_STORE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .remove(&doc_handle);

    props::cleanup(doc_handle);

    theme::release(doc_handle);

    Ok(())
}

// ── Interactive Editing Exports ──────────────────────────────────────

/// Hit-test a coordinate against a laid-out page and return cursor position.
///
/// Returns JSON: `{para, line, char_idx, x, y, found}` or error string.
/// If no character is found at the coordinate, returns the nearest position.
fn hit_test_position(
    pages: &[LaidOutPage],
    page_index: u32,
    x: f32,
    y: f32,
) -> Result<(CursorPos, bool), String> {
    let page = pages
        .get(page_index as usize)
        .ok_or_else(|| format!("Page index {} out of bounds", page_index))?;

    // The caret sits BETWEEN glyphs, so the nearest glyph BOUNDARY wins: the left edge of every
    // glyph plus the line's end (where typing leaves the caret). The boundaries are the layout's
    // real advances, so clicking the caret's own x returns that same caret (idempotent). The
    // former nearest-CENTRE rule assumed 8 px glyphs and drifted up to half a glyph per click.
    let mut best_para = 0usize;
    let mut best_line = 0usize;
    let mut best_char = 0usize;
    let mut best_dist = f32::MAX;
    let mut best_x = 0.0f32;
    let mut best_y = 0.0f32;
    let mut found = false;

    for (pi, para) in page.paragraphs.iter().enumerate() {
        for (li, line) in para.lines.iter().enumerate() {
            for (ci, ch) in line.chars.iter().enumerate() {
                let dx = x - ch.x;
                let dy = y - (ch.y + ch.font_size_pt * 0.6);
                let dist = dx * dx + dy * dy;
                if dist < best_dist {
                    best_dist = dist;
                    best_para = pi;
                    best_line = li;
                    best_char = ci;
                    best_x = ch.x;
                    best_y = ch.y;
                    found = true;
                }
            }
            // The boundary AFTER the last glyph. A click at or beyond the line's right edge lands
            // here, so the end-of-line position (where typing leaves the caret) is reachable by
            // clicking the caret back — a "click the caret back" restore no longer lands short.
            if let Some(last) = line.chars.last() {
                let right = line.x + line.width; // the line's text extent = sum of the glyph advances
                let dx = x - right;
                let dy = y - (last.y + last.font_size_pt * 0.6);
                let dist = dx * dx + dy * dy;
                if dist < best_dist {
                    best_dist = dist;
                    best_para = pi;
                    best_line = li;
                    best_char = line.chars.len();
                    best_x = right;
                    best_y = last.y;
                    found = true;
                }
            }
        }
    }

    Ok((
        CursorPos {
            page: page_index,
            para: best_para,
            line: best_line,
            char_idx: best_char,
            x: best_x,
            y: best_y,
        },
        found,
    ))
}

/// Double-click: select the word under the pointer — anchor at its first character, caret
/// just after its last, the exact shape `delete_selection`/clipboard/copy expect (same as a
/// drag select, one gesture). Before 2026-12-16 a double-click was just two plain clicks:
/// a collapsed caret, so no more than ONE character could ever be grabbed by double-click.
/// A double-click ON whitespace or punctuation collapses to the caret (a plain click); `_`
/// binds so `user_name` selects whole.
#[wasm_bindgen]
pub fn select_word(
    doc_handle: u32,
    page_index: u32,
    x: f32,
    y: f32,
    page_size: &str,
    orientation: &str,
    margin_pt: f32,
) -> Result<String, String> {
    let (pos, _found) = {
        let layout_store = LAYOUT_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        let layout_store = layout_store.lock().unwrap();
        let pages = layout_store
            .get(&doc_handle)
            .ok_or_else(|| format!("Document handle {} not found", doc_handle))?;
        hit_test_position(pages, page_index, x, y)?
    };
    let text: Vec<char> = para_text(&extract_body(doc_handle)?, pos.para)
        .chars()
        .collect();
    let cx = pos.char_idx.min(text.len());
    let Some((start, end)) = word_range(&text, cx) else {
        // No word at the click (whitespace/punctuation): behave like a plain click.
        clear_goal_x(doc_handle);
        set_cursor(doc_handle, pos);
        set_anchor(doc_handle, pos);
        return layout_document_and_return_json(doc_handle, page_size, orientation, margin_pt);
    };
    set_anchor(
        doc_handle,
        CursorPos {
            page: page_index,
            para: pos.para,
            line: pos.line,
            char_idx: start,
            x: 0.0,
            y: 0.0,
        },
    );
    set_cursor(
        doc_handle,
        CursorPos {
            page: page_index,
            para: pos.para,
            line: pos.line,
            char_idx: end,
            x: 0.0,
            y: 0.0,
        },
    );
    layout_document_and_return_json(doc_handle, page_size, orientation, margin_pt)
}

/// The maximal `[start, end)` run of word characters containing `cx`, or `None` when `cx` is
/// not ON a word char (whitespace/punctuation). `_` binds to the word; punctuation does not
/// (a comma between words is its own "word", like Word). Pure: unit-tested directly.
pub(crate) fn word_range(text: &[char], cx: usize) -> Option<(usize, usize)> {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    if !text.get(cx).copied().map(is_word).unwrap_or(false) {
        return None;
    }
    let mut start = cx;
    while start > 0 && is_word(text[start - 1]) {
        start -= 1;
    }
    let mut end = cx;
    while end < text.len() && is_word(text[end]) {
        end += 1;
    }
    Some((start, end))
}

/// Mouse click: move the cursor and collapse the selection onto it.
///
/// Returns JSON: `{para, line, char_idx, x, y, found}` or error string.
#[wasm_bindgen]
pub fn handle_mouse_event(
    doc_handle: u32,
    page_index: u32,
    x: f32,
    y: f32,
) -> Result<String, String> {
    let (pos, found) = {
        let layout_store = LAYOUT_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        let layout_store = layout_store.lock().unwrap();
        let pages = layout_store
            .get(&doc_handle)
            .ok_or_else(|| format!("Document handle {} not found", doc_handle))?;
        hit_test_position(pages, page_index, x, y)?
    };

    // Plain click: move the cursor and collapse the selection onto it.
    clear_goal_x(doc_handle);
    set_cursor(doc_handle, pos);
    set_anchor(doc_handle, pos);

    serde_json::to_string(&serde_json::json!({
        "para": pos.para,
        "line": pos.line,
        "charIdx": pos.char_idx,
        "x": (pos.x * 100.0).round() / 100.0,
        "y": (pos.y * 100.0).round() / 100.0,
        "found": found,
    }))
    .map_err(|e| format!("JSON error: {}", e))
}

/// Mouse move while dragging: move the cursor but keep the selection anchor.
#[wasm_bindgen]
pub fn handle_mouse_drag(
    doc_handle: u32,
    page_index: u32,
    x: f32,
    y: f32,
) -> Result<String, String> {
    let (pos, found) = {
        let layout_store = LAYOUT_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        let layout_store = layout_store.lock().unwrap();
        let pages = layout_store
            .get(&doc_handle)
            .ok_or_else(|| format!("Document handle {} not found", doc_handle))?;
        hit_test_position(pages, page_index, x, y)?
    };

    clear_goal_x(doc_handle);
    set_cursor(doc_handle, pos);

    serde_json::to_string(&serde_json::json!({
        "para": pos.para,
        "line": pos.line,
        "charIdx": pos.char_idx,
        "x": (pos.x * 100.0).round() / 100.0,
        "y": (pos.y * 100.0).round() / 100.0,
        "found": found,
    }))
    .map_err(|e| format!("JSON error: {}", e))
}

/// Helper: extract body from doc model (clone it out to avoid borrow conflicts).
pub(crate) fn extract_body(doc_handle: u32) -> Result<DocxBody, String> {
    let model_store = DOC_MODEL_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let model_store = model_store.lock().unwrap();
    let doc = model_store
        .get(&doc_handle)
        .ok_or_else(|| format!("Document handle {} not found", doc_handle))?;
    Ok(doc.docx_body.clone().unwrap_or_else(DocxBody::default))
}

/// Helper: store modified body back into the doc model.
pub(crate) fn store_body(doc_handle: u32, body: DocxBody) -> Result<(), String> {
    let model_store = DOC_MODEL_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut model_store = model_store.lock().unwrap();
    let doc = model_store
        .get_mut(&doc_handle)
        .ok_or_else(|| format!("Document handle {} not found", doc_handle))?;
    doc.docx_body = Some(body);
    Ok(())
}

// ── Block-path resolution (layout ↔ model) ───────────────────────

fn table_at(body: &DocxBody, i: usize) -> Option<&DocxTable> {
    match body.blocks.get(i)? {
        DocxBlock::Table(t) => Some(t),
        _ => None,
    }
}

fn table_at_mut(body: &mut DocxBody, i: usize) -> Option<&mut DocxTable> {
    match body.blocks.get_mut(i)? {
        DocxBlock::Table(t) => Some(t),
        _ => None,
    }
}

/// Read-only paragraph lookup by block path.
pub(crate) fn paragraph_at(body: &DocxBody, path: BlockPath) -> Option<&DocxParagraph> {
    match path {
        BlockPath::BodyBlock(b) => match body.blocks.get(b)? {
            DocxBlock::Paragraph(p) => Some(p),
            _ => None,
        },
        BlockPath::TableCell {
            table,
            row,
            cell,
            para,
        } => table_at(body, table)?
            .rows
            .get(row)?
            .cells
            .get(cell)?
            .paragraphs
            .get(para),
    }
}

/// Mutable paragraph lookup by block path.
pub(crate) fn paragraph_at_mut(body: &mut DocxBody, path: BlockPath) -> Option<&mut DocxParagraph> {
    match path {
        BlockPath::BodyBlock(b) => match body.blocks.get_mut(b)? {
            DocxBlock::Paragraph(p) => Some(p),
            _ => None,
        },
        BlockPath::TableCell {
            table,
            row,
            cell,
            para,
        } => table_at_mut(body, table)?
            .rows
            .get_mut(row)?
            .cells
            .get_mut(cell)?
            .paragraphs
            .get_mut(para),
    }
}

/// Resolve a block path to the paragraph's runs — the edit surface.
fn resolve_block_path(body: &mut DocxBody, path: BlockPath) -> Option<&mut Vec<DocxRun>> {
    paragraph_at_mut(body, path).map(|p| &mut p.runs)
}

/// Path of the hit-tested paragraph: the LAYOUT_STORE entry at
/// (page, para) — exactly the entry `hit_test_position` indexed.
fn layout_paragraph_path(doc_handle: u32, cursor: &CursorPos) -> Option<BlockPath> {
    let store = LAYOUT_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let store = store.lock().ok()?;
    let pages = store.get(&doc_handle)?;
    let page = pages.get(cursor.page as usize)?;
    page.paragraphs.get(cursor.para).map(|p| p.path)
}

/// Resolve the cursor's paragraph path: prefer the hit-tested layout
/// paragraph; fall back to flat-paragraph order (hand-set cursors, documents
/// not yet laid out). Stale layouts that no longer resolve also fall through.
///
/// ponytail: trusts the cached layout between remote ops; re-hit-test if
/// concurrent structure edits ever misplace the cursor.
fn cursor_block_path(doc_handle: u32, body: &DocxBody, cursor: &CursorPos) -> Option<BlockPath> {
    if let Some(p) = layout_paragraph_path(doc_handle, cursor) {
        if paragraph_at(body, p).is_some() {
            return Some(p);
        }
    }
    let flat = flat_paragraphs(body);
    let idx = cursor.para.min(flat.len().saturating_sub(1));
    flat.get(idx)
        .copied()
        .filter(|&p| paragraph_at(body, p).is_some())
}

/// Helper: get cursor position.
fn get_cursor(doc_handle: u32) -> CursorPos {
    let cursor_store = CURSOR_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let cursor_store = cursor_store.lock().unwrap();
    cursor_store.get(&doc_handle).copied().unwrap_or_default()
}

/// Helper: set cursor position.
fn set_cursor(doc_handle: u32, cursor: CursorPos) {
    let cursor_store = CURSOR_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut cursor_store = cursor_store.lock().unwrap();
    cursor_store.insert(doc_handle, cursor);
}

/// The caret after a family op (`crate::ops`) put a run at the caret or at a selection's end:
/// flat paragraph `para`, char `char_idx` — right past the run. The anchor goes with it (a
/// collapsed one left behind would paint the new run as a selection; a ranged one was
/// consumed by the op), and the layout snap that follows re-derives `x` / `y`.
pub(crate) fn advance_cursor(doc_handle: u32, para: usize, char_idx: usize) {
    let cursor = get_cursor(doc_handle);
    set_cursor(
        doc_handle,
        CursorPos {
            para,
            char_idx,
            ..cursor
        },
    );
    clear_anchor(doc_handle);
}

// ── Navigation keys (INT-3) ──────────────────────────────────────────
//
// Vertical moves (ArrowUp/Down) work on the laid-out lines so wrapped
// lines and paragraph boundaries behave like a real editor; horizontal
// moves (arrows, word jumps, Ctrl+Home/End) work on the model text via
// BlockPath so they stay correct without a layout. Shift extends the
// selection from the pre-move position.

fn goal_x(doc_handle: u32) -> Option<f32> {
    GOAL_X_STORE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .get(&doc_handle)
        .copied()
}

fn set_goal_x(doc_handle: u32, x: f32) {
    GOAL_X_STORE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .insert(doc_handle, x);
}

fn clear_goal_x(doc_handle: u32) {
    GOAL_X_STORE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .remove(&doc_handle);
}

/// Concatenated run text of the flat paragraph at `flat_idx`.
pub(crate) fn para_text(body: &DocxBody, flat_idx: usize) -> String {
    flat_paragraphs(body)
        .get(flat_idx)
        .and_then(|&p| paragraph_at(body, p))
        .map(|p| p.runs.iter().flat_map(|r| r.text.chars()).collect())
        .unwrap_or_default()
}

/// Start of the previous word at/before `from` (whitespace-delimited).
fn word_left(text: &str, from: usize) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let mut i = from.min(chars.len());
    while i > 0 && chars[i - 1].is_whitespace() {
        i -= 1;
    }
    while i > 0 && !chars[i - 1].is_whitespace() {
        i -= 1;
    }
    i
}

/// Start of the next word at/after `from`, or the end of the text.
fn word_right(text: &str, from: usize) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let mut i = from.min(chars.len());
    while i < chars.len() && !chars[i].is_whitespace() {
        i += 1;
    }
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    i
}

/// ArrowLeft/ArrowRight by one char, crossing paragraph boundaries.
fn char_move(body: &DocxBody, cursor: CursorPos, right: bool) -> CursorPos {
    let flat = flat_paragraphs(body);
    if flat.is_empty() {
        return cursor;
    }
    let p = cursor.para.min(flat.len() - 1);
    let len = para_text(body, p).chars().count();
    let c = cursor.char_idx.min(len);
    if right {
        if c < len {
            CursorPos {
                char_idx: c + 1,
                ..cursor
            }
        } else if p + 1 < flat.len() {
            CursorPos {
                para: p + 1,
                line: 0,
                char_idx: 0,
                ..cursor
            }
        } else {
            cursor
        }
    } else if c > 0 {
        CursorPos {
            char_idx: c - 1,
            ..cursor
        }
    } else if p > 0 {
        CursorPos {
            para: p - 1,
            line: 0,
            char_idx: para_text(body, p - 1).chars().count(),
            ..cursor
        }
    } else {
        cursor
    }
}

/// Ctrl+ArrowLeft/ArrowRight: word-boundary jump, crossing paragraphs.
fn word_move(body: &DocxBody, cursor: CursorPos, right: bool) -> CursorPos {
    let flat = flat_paragraphs(body);
    if flat.is_empty() {
        return cursor;
    }
    let p = cursor.para.min(flat.len() - 1);
    let text = para_text(body, p);
    let c = cursor.char_idx.min(text.chars().count());
    if right {
        let to = word_right(&text, c);
        if to > c {
            CursorPos {
                char_idx: to,
                ..cursor
            }
        } else if p + 1 < flat.len() {
            CursorPos {
                para: p + 1,
                line: 0,
                char_idx: 0,
                ..cursor
            }
        } else {
            cursor
        }
    } else {
        let to = word_left(&text, c);
        if to < c {
            CursorPos {
                char_idx: to,
                ..cursor
            }
        } else if p > 0 {
            CursorPos {
                para: p - 1,
                line: 0,
                char_idx: para_text(body, p - 1).chars().count(),
                ..cursor
            }
        } else {
            cursor
        }
    }
}

/// One laid-out line, flattened across pages/paragraphs for vertical moves.
struct NavLine {
    page: u32,
    /// Paragraph index in the page's layout order (cursor.para convention).
    para: usize,
    line_in_para: usize,
    /// Char offset of the line's first char within the paragraph text.
    start: usize,
    x0: f32,
    end_x: f32,
    y: f32,
    /// Left-edge x of each char in the line.
    xs: Vec<f32>,
}

/// All laid-out lines in document order (None when no layout is cached).
fn layout_lines(doc_handle: u32) -> Option<Vec<NavLine>> {
    let store = LAYOUT_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let store = store.lock().ok()?;
    let pages = store.get(&doc_handle)?;
    let mut out = Vec::new();
    for (pi, page) in pages.iter().enumerate() {
        for (para_i, para) in page.paragraphs.iter().enumerate() {
            let mut acc = 0usize;
            for (li, line) in para.lines.iter().enumerate() {
                out.push(NavLine {
                    page: pi as u32,
                    para: para_i,
                    line_in_para: li,
                    start: acc,
                    x0: line.x,
                    end_x: line.x + line.width,
                    y: line.y,
                    xs: line.chars.iter().map(|c| c.x).collect(),
                });
                acc += line.chars.len();
            }
        }
    }
    Some(out)
}

/// Index of the line the cursor sits on: the line that owns `char_idx`
/// (a cursor at/after the paragraph end belongs to the last line).
/// When the stored `cursor.line` owns `char_idx` (end-inclusive) it is
/// trusted first — Home/End/vertical moves set it, so their end-of-line
/// tie-breaks stay stable (char N is both end of line k and start of k+1).
fn current_line_idx(lines: &[NavLine], cursor: &CursorPos) -> Option<usize> {
    let para_lines: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.page == cursor.page && l.para == cursor.para)
        .map(|(i, _)| i)
        .collect();
    let last = *para_lines.last()?;
    let para_len = lines[last].start + lines[last].xs.len();
    if cursor.char_idx >= para_len {
        return Some(last);
    }
    if let Some(&i) = para_lines
        .iter()
        .find(|&&i| lines[i].line_in_para == cursor.line)
    {
        let l = &lines[i];
        if cursor.char_idx >= l.start && cursor.char_idx <= l.start + l.xs.len() {
            return Some(i);
        }
    }
    para_lines.into_iter().find(|&i| {
        cursor.char_idx >= lines[i].start && cursor.char_idx < lines[i].start + lines[i].xs.len()
    })
}

/// Char offset within a line whose x is closest to `goal` (ties → first).
/// `xs.len()` means "past the last char" (goal at/after the line end).
fn closest_x(xs: &[f32], goal: f32, end_x: f32) -> usize {
    if xs.is_empty() || goal >= end_x {
        return xs.len();
    }
    let mut best = 0usize;
    let mut best_d = f32::MAX;
    for (i, &x) in xs.iter().enumerate() {
        let d = (x - goal).abs();
        if d < best_d {
            best_d = d;
            best = i;
        }
    }
    best
}

/// ArrowUp/ArrowDown: one laid-out line, keeping the sticky goal column.
/// Without a layout (or off it), hop whole paragraphs keeping the char index.
fn vertical_move(doc_handle: u32, cursor: CursorPos, down: bool) -> CursorPos {
    let goal = match goal_x(doc_handle) {
        Some(g) => g,
        None => {
            set_goal_x(doc_handle, cursor.x);
            cursor.x
        }
    };
    if let Some(lines) = layout_lines(doc_handle) {
        if let Some(idx) = current_line_idx(&lines, &cursor) {
            let target = if down {
                (idx + 1).min(lines.len() - 1)
            } else {
                idx.saturating_sub(1)
            };
            let l = &lines[target];
            let j = closest_x(&l.xs, goal, l.end_x);
            return CursorPos {
                page: l.page,
                para: l.para,
                line: l.line_in_para,
                char_idx: l.start + j,
                x: l.xs.get(j).copied().unwrap_or(l.end_x),
                y: l.y,
            };
        }
    }
    // paragraph-hop fallback: keep the char index, clamp to the target length
    let body = extract_body(doc_handle).unwrap_or_default();
    let flat = flat_paragraphs(&body);
    if flat.is_empty() {
        return cursor;
    }
    let p = cursor.para.min(flat.len() - 1);
    let target = if down {
        (p + 1).min(flat.len() - 1)
    } else {
        p.saturating_sub(1)
    };
    if target == p {
        return cursor;
    }
    let c = cursor
        .char_idx
        .min(para_text(&body, target).chars().count());
    CursorPos {
        para: target,
        char_idx: c,
        ..cursor
    }
}

/// Home/End: start/end of the current laid-out line (paragraph text bounds
/// without a layout).
fn line_home_end(doc_handle: u32, cursor: CursorPos, end: bool) -> CursorPos {
    if let Some(lines) = layout_lines(doc_handle) {
        if let Some(i) = current_line_idx(&lines, &cursor) {
            let l = &lines[i];
            return CursorPos {
                page: l.page,
                para: l.para,
                line: l.line_in_para,
                char_idx: if end { l.start + l.xs.len() } else { l.start },
                x: if end { l.end_x } else { l.x0 },
                y: l.y,
            };
        }
    }
    let body = extract_body(doc_handle).unwrap_or_default();
    let flat = flat_paragraphs(&body);
    let len = flat
        .get(cursor.para.min(flat.len().saturating_sub(1)))
        .and_then(|&p| paragraph_at(&body, p))
        .map(|p| p.runs.iter().map(|r| r.text.chars().count()).sum())
        .unwrap_or(0);
    CursorPos {
        char_idx: if end { len } else { 0 },
        ..cursor
    }
}

/// Ctrl+Home/End: document start/end. The end position comes from the last
/// BlockPath in the body so it is correct even without a layout.
fn doc_home_end(doc_handle: u32, body: &DocxBody, end: bool) -> CursorPos {
    let flat = flat_paragraphs(body);
    if flat.is_empty() {
        return CursorPos::default();
    }
    let lines = layout_lines(doc_handle);
    if !end {
        return match lines.as_ref().and_then(|l| l.first()) {
            Some(f) => CursorPos {
                page: f.page,
                para: f.para,
                line: 0,
                char_idx: 0,
                x: f.x0,
                y: f.y,
            },
            None => CursorPos::default(),
        };
    }
    let last_len: usize = paragraph_at(body, *flat.last().unwrap())
        .map(|p| p.runs.iter().map(|r| r.text.chars().count()).sum())
        .unwrap_or(0);
    match lines.as_ref().and_then(|l| l.last()) {
        Some(l) => CursorPos {
            page: l.page,
            para: l.para,
            line: l.line_in_para,
            char_idx: l.start + l.xs.len(),
            x: l.end_x,
            y: l.y,
        },
        None => CursorPos {
            para: flat.len() - 1,
            char_idx: last_len,
            ..Default::default()
        },
    }
}

/// Apply a navigation move: Shift extends the selection from the pre-move
/// position; plain moves collapse the selection onto the new cursor.
fn move_cursor_nav(doc_handle: u32, old: CursorPos, new_cursor: CursorPos, shift: bool) {
    if shift {
        if get_anchor(doc_handle).is_none() {
            set_anchor(doc_handle, old);
        }
    } else {
        set_anchor(doc_handle, new_cursor);
    }
    set_cursor(doc_handle, new_cursor);
}

/// Insert a character at the current cursor position, re-layout, and re-render.
///
/// Returns the updated layout JSON (same format as `layout_document`).
/// The cursor advances past the inserted character.
#[wasm_bindgen]
pub fn handle_key_event(
    doc_handle: u32,
    key: &str,
    _ctrl: bool,
    _shift: bool,
    page_size: &str,
    orientation: &str,
    margin_pt: f32,
) -> Result<String, String> {
    let mut body = extract_body(doc_handle)?;
    let cursor = get_cursor(doc_handle);

    // The vertical goal column only survives consecutive Up/Down moves.
    if key != "ArrowUp" && key != "ArrowDown" {
        clear_goal_x(doc_handle);
    }

    match key {
        "Enter" | "Return" => {
            push_history(doc_handle);
            let mut cursor = cursor;
            if let Some(c) = crate::ops::revisions::tracked_selection_delete(doc_handle, &mut body)
            {
                cursor = c;
            } else if let Some(c) = collapse_selection(doc_handle, &mut body) {
                cursor = c;
            }
            let path = cursor_block_path(doc_handle, &body, &cursor);
            let new_cursor = insert_paragraph_break(&mut body, cursor, path);
            store_body(doc_handle, body)?;
            set_cursor(doc_handle, new_cursor);
            layout_document_and_return_json(doc_handle, page_size, orientation, margin_pt)
        }
        "Backspace" => {
            if flat_paragraphs(&body).is_empty() {
                return Ok("{}".to_string());
            }
            push_history(doc_handle);
            // A selection delete replaces the char-delete path entirely; with tracking on it
            // is marked deleted instead of removed.
            if let Some(new_cursor) =
                crate::ops::revisions::tracked_selection_delete(doc_handle, &mut body)
                    .or_else(|| collapse_selection(doc_handle, &mut body))
            {
                store_body(doc_handle, body)?;
                set_cursor(doc_handle, new_cursor);
                return layout_document_and_return_json(
                    doc_handle,
                    page_size,
                    orientation,
                    margin_pt,
                );
            }
            let path = cursor_block_path(doc_handle, &body, &cursor);
            // A tracked delete marks the char (or the previous paragraph's mark) instead of
            // removing it; the caret stays put — or jumps over already-deleted text.
            let tracked = if cursor.char_idx == 0 {
                crate::ops::revisions::tracked_para_mark_delete(&mut body, path, true)
                    .then_some(cursor)
            } else {
                crate::ops::revisions::tracked_char_delete(
                    &mut body,
                    path,
                    (cursor.char_idx - 1, cursor.char_idx),
                    cursor,
                    false,
                )
            };
            if let Some(new_cursor) = tracked {
                store_body(doc_handle, body)?;
                set_cursor(doc_handle, new_cursor);
                return layout_document_and_return_json(
                    doc_handle,
                    page_size,
                    orientation,
                    margin_pt,
                );
            }
            let new_cursor = backspace_at_cursor(&mut body, cursor, path);
            set_cursor(doc_handle, new_cursor);
            store_body(doc_handle, body)?;
            layout_document_and_return_json(doc_handle, page_size, orientation, margin_pt)
        }
        "Delete" => {
            if flat_paragraphs(&body).is_empty() {
                return Ok("{}".to_string());
            }
            push_history(doc_handle);
            // A selection delete replaces the char-delete path entirely; with tracking on it
            // is marked deleted instead of removed.
            if let Some(new_cursor) =
                crate::ops::revisions::tracked_selection_delete(doc_handle, &mut body)
                    .or_else(|| collapse_selection(doc_handle, &mut body))
            {
                store_body(doc_handle, body)?;
                set_cursor(doc_handle, new_cursor);
                return layout_document_and_return_json(
                    doc_handle,
                    page_size,
                    orientation,
                    margin_pt,
                );
            }
            let path = cursor_block_path(doc_handle, &body, &cursor);
            // A tracked delete marks the char (or the paragraph's own end mark) instead of
            // removing it; the caret stays put — or jumps over already-deleted text.
            let at_end = para_text(&body, cursor.para).chars().count() == cursor.char_idx;
            let tracked = if at_end {
                crate::ops::revisions::tracked_para_mark_delete(&mut body, path, false)
                    .then_some(cursor)
            } else {
                crate::ops::revisions::tracked_char_delete(
                    &mut body,
                    path,
                    (cursor.char_idx, cursor.char_idx + 1),
                    cursor,
                    true,
                )
            };
            if let Some(new_cursor) = tracked {
                store_body(doc_handle, body)?;
                set_cursor(doc_handle, new_cursor);
                return layout_document_and_return_json(
                    doc_handle,
                    page_size,
                    orientation,
                    margin_pt,
                );
            }
            let new_cursor = delete_at_cursor(&mut body, cursor, path);
            set_cursor(doc_handle, new_cursor);
            store_body(doc_handle, body)?;
            layout_document_and_return_json(doc_handle, page_size, orientation, margin_pt)
        }
        "ArrowUp" | "ArrowDown" => {
            let new_cursor = vertical_move(doc_handle, cursor, key == "ArrowDown");
            move_cursor_nav(doc_handle, cursor, new_cursor, _shift);
            Ok("{}".to_string())
        }
        "ArrowLeft" | "ArrowRight" => {
            let new_cursor = if _ctrl {
                word_move(&body, cursor, key == "ArrowRight")
            } else {
                char_move(&body, cursor, key == "ArrowRight")
            };
            move_cursor_nav(doc_handle, cursor, new_cursor, _shift);
            Ok("{}".to_string())
        }
        "Home" | "End" => {
            let new_cursor = if _ctrl {
                doc_home_end(doc_handle, &body, key == "End")
            } else {
                line_home_end(doc_handle, cursor, key == "End")
            };
            move_cursor_nav(doc_handle, cursor, new_cursor, _shift);
            Ok("{}".to_string())
        }
        _ => {
            // Modifier combos: Ctrl+A select-all, Ctrl+Z/Ctrl+Y(+Shift+Z)
            // undo/redo, Ctrl+B/I/U toggle formatting at the cursor run or selection
            // (same apply_formatting path the ribbon buttons use via
            // word-commands.ts).
            if _ctrl && key.len() == 1 {
                let k = key.to_ascii_lowercase();
                match k.as_str() {
                    "a" => {
                        let body = extract_body(doc_handle)?;
                        let start = doc_home_end(doc_handle, &body, false);
                        let end = doc_home_end(doc_handle, &body, true);
                        set_anchor(doc_handle, start);
                        set_cursor(doc_handle, end);
                        return layout_document_and_return_json(
                            doc_handle,
                            page_size,
                            orientation,
                            margin_pt,
                        );
                    }
                    "z" | "y" => {
                        if k == "z" && !_shift {
                            return undo(doc_handle, page_size, orientation, margin_pt);
                        }
                        return redo(doc_handle, page_size, orientation, margin_pt);
                    }
                    "b" | "i" | "u" => {
                        let prop = match k.as_str() {
                            "b" => "bold",
                            "i" => "italic",
                            _ => "underline",
                        };
                        let cur =
                            get_run_formatting(doc_handle).unwrap_or_else(|_| "{}".to_string());
                        let cur_v: serde_json::Value =
                            serde_json::from_str(&cur).unwrap_or(serde_json::Value::Null);
                        let on = cur_v.get(prop).and_then(|x| x.as_bool()).unwrap_or(false);
                        let fmt = match (prop, on) {
                            ("underline", true) => r#"{"underline": "none"}"#.to_string(),
                            ("underline", false) => r#"{"underline": "single"}"#.to_string(),
                            (p, true) => format!(r#"{{"{}": false}}"#, p),
                            (p, false) => format!(r#"{{"{}": true}}"#, p),
                        };
                        push_history(doc_handle);
                        return apply_formatting(
                            doc_handle,
                            &fmt,
                            page_size,
                            orientation,
                            margin_pt,
                        );
                    }
                    _ => return Ok("{}".to_string()),
                }
            }
            // Insert printable character. Modifier combos (Ctrl+C/X/V/S …) must
            // never insert letters; clipboard paste goes through insert_text.
            if key.len() != 1 || _ctrl {
                return Ok("{}".to_string());
            }
            let ch = key.chars().next().unwrap();
            push_history(doc_handle);
            let mut cursor = cursor;
            if let Some(c) = crate::ops::revisions::tracked_selection_delete(doc_handle, &mut body)
            {
                cursor = c;
            } else if let Some(c) = collapse_selection(doc_handle, &mut body) {
                cursor = c;
            }
            let path = cursor_block_path(doc_handle, &body, &cursor);
            let new_cursor = insert_char_at_cursor(&mut body, cursor, path, ch);
            crate::ops::revisions::tracked_char_insert(
                &mut body,
                path,
                (cursor.char_idx, new_cursor.char_idx),
            );
            set_cursor(doc_handle, new_cursor);
            store_body(doc_handle, body)?;
            layout_document_and_return_json(doc_handle, page_size, orientation, margin_pt)
        }
    }
}

/// Insert a character into concatenated run text at `char_idx` (char index).
pub(crate) fn insert_char_into_runs(runs: &mut Vec<DocxRun>, char_idx: usize, ch: char) {
    // The run at an offset is THE run in `apply_formatting_at_cursor` / `get_run_formatting`:
    // the last run that starts at or before `char_idx` (zero-length runs before it do not own
    // the offset). Otherwise bold-then-type on a blank `["", ""]` bolds run 1 and types into 0.
    let mut global_c = 0usize;
    let mut target = runs.len().saturating_sub(1);
    for (ri, run) in runs.iter().enumerate() {
        if global_c + run.text.chars().count() > char_idx || ri == runs.len() - 1 {
            target = ri;
            break;
        }
        global_c += run.text.chars().count();
    }
    // A zero-width MARKER run (bookmark / comment / revision boundary) must never own the
    // offset — typing at it would put text inside the marker run and corrupt it. The char
    // goes into the neighbouring text run instead (the previous one: typing at a span's end
    // extends it, as in Word).
    let is_marker = |r: &DocxRun| {
        r.text.is_empty()
            && (r.bookmark.is_some()
                || r.comment_anchor.is_some()
                || r.revision.is_some()
                || r.field.is_some()
                || r.sdt.is_some())
    };
    if is_marker(&runs[target]) {
        let prev = runs[..target].iter().rposition(|r| !is_marker(r));
        let next = runs[target + 1..]
            .iter()
            .position(|r| !is_marker(r))
            .map(|i| i + target + 1);
        if let Some(tr) = prev.or(next) {
            // The previous run's end (typing at a span's end extends it, as in Word), or the
            // next run's start when there is nothing before the marker.
            let at_end = prev == Some(tr);
            let mut chars: Vec<char> = runs[tr].text.chars().collect();
            let insert_idx = if at_end { chars.len() } else { 0 };
            chars.insert(insert_idx, ch);
            runs[tr].text = chars.into_iter().collect();
        } else {
            runs.push(DocxRun {
                text: ch.to_string(),
                ..Default::default()
            });
        }
        return;
    }
    let offset = global_c;
    if let Some(run) = runs.get_mut(target) {
        {
            let insert_idx = char_idx - offset;
            let mut chars: Vec<char> = run.text.chars().collect();
            chars.insert(insert_idx.min(chars.len()), ch);
            run.text = chars.into_iter().collect();
            return;
        }
    }
    if runs.is_empty() {
        runs.push(DocxRun {
            text: ch.to_string(),
            ..Default::default()
        });
    } else if let Some(last) = runs.last_mut() {
        last.text.push(ch);
    }
}

/// Remove the character at `char_idx` (char index). False when no character
/// lives at that index (at/after end of text).
pub(crate) fn remove_char_at(runs: &mut [DocxRun], char_idx: usize) -> bool {
    let mut global_c = 0usize;
    for run in runs.iter_mut() {
        let run_len = run.text.chars().count();
        if global_c + run_len > char_idx {
            let remove_idx = char_idx - global_c;
            let mut chars: Vec<char> = run.text.chars().collect();
            if remove_idx < chars.len() {
                chars.remove(remove_idx);
                run.text = chars.into_iter().collect();
            }
            return true;
        }
        global_c += run_len;
    }
    false
}

/// Insert a single character at the cursor, advancing it. Returns the new cursor.
fn insert_char_at_cursor(
    body: &mut DocxBody,
    cursor: CursorPos,
    path: Option<BlockPath>,
    ch: char,
) -> CursorPos {
    if let Some(runs) = path.and_then(|p| resolve_block_path(body, p)) {
        insert_char_into_runs(runs, cursor.char_idx, ch);
        return CursorPos {
            char_idx: cursor.char_idx + 1,
            ..cursor
        };
    }
    // nothing to resolve into (no paragraphs anywhere) → create the first one
    body.blocks.push(DocxBlock::Paragraph(DocxParagraph {
        fields: Vec::new(),
        style_id: None,
        properties: DocxParagraphProperties::default(),
        raw_flds: Vec::new(),
        runs: vec![DocxRun {
            text: ch.to_string(),
            ..Default::default()
        }],
        section_properties: None,
        raw_ppr: None,
    }));
    CursorPos {
        char_idx: 1,
        ..cursor
    }
}

/// Start a new paragraph at the cursor (Enter key / newline in pasted text).
/// Inside a table cell, the new paragraph is added inside that cell.
/// The new paragraph takes the current one's style and properties, as in Word: Enter in a
/// list item continues the list, an indented or aligned paragraph keeps its indent and
/// alignment. (A blank default here ended the list at the first Enter.)
fn insert_paragraph_break(
    body: &mut DocxBody,
    cursor: CursorPos,
    path: Option<BlockPath>,
) -> CursorPos {
    let (style_id, properties) = path
        .and_then(|p| paragraph_at_mut(body, p))
        .map(|p| (p.style_id.clone(), p.properties.clone()))
        .unwrap_or_default();
    // While tracking, the new boundary (the first half's end mark) is an insertion.
    crate::ops::revisions::tracked_paragraph_split(body, path);
    let new_para = DocxParagraph {
        fields: Vec::new(),
        style_id,
        properties,
        raw_flds: Vec::new(),
        runs: vec![DocxRun::default()],
        section_properties: None,
        raw_ppr: None,
    };
    let new_cursor = |para: usize| CursorPos {
        page: cursor.page,
        para,
        line: 0,
        char_idx: 0,
        x: 0.0,
        y: cursor.y + 20.0,
    };
    match path {
        Some(BlockPath::TableCell {
            table,
            row,
            cell,
            para,
        }) => {
            let cell_paras = table_at_mut(body, table)
                .and_then(|t| t.rows.get_mut(row))
                .and_then(|r| r.cells.get_mut(cell))
                .map(|c| &mut c.paragraphs);
            if let Some(cell_paras) = cell_paras {
                let at = if cursor.char_idx == 0 && para > 0 {
                    para
                } else {
                    (para + 1).min(cell_paras.len())
                };
                cell_paras.insert(at, new_para);
                return new_cursor(cursor.para + 1);
            }
            cursor
        }
        path => {
            let bi = match path {
                Some(BlockPath::BodyBlock(b)) => b,
                _ => 0,
            };
            let at = if cursor.char_idx == 0 && bi > 0 {
                bi
            } else {
                bi + 1
            };
            let at = at.min(body.blocks.len());
            body.blocks.insert(at, DocxBlock::Paragraph(new_para));
            new_cursor(cursor.para + 1)
        }
    }
}

/// Backspace: delete the char before the cursor; at a paragraph start, merge
/// into the previous paragraph (body block or cell paragraph).
fn backspace_at_cursor(
    body: &mut DocxBody,
    cursor: CursorPos,
    path: Option<BlockPath>,
) -> CursorPos {
    if cursor.char_idx > 0 {
        if let Some(runs) = path.and_then(|p| resolve_block_path(body, p)) {
            remove_char_at(runs, cursor.char_idx - 1);
        }
        return cursor;
    }
    match path {
        Some(BlockPath::BodyBlock(bi)) if bi > 0 && bi < body.blocks.len() => {
            let mergeable = matches!(body.blocks.get(bi - 1), Some(DocxBlock::Paragraph(_)))
                && matches!(body.blocks.get(bi), Some(DocxBlock::Paragraph(_)));
            if !mergeable {
                return cursor;
            }
            let prev_len = match body.blocks.get(bi - 1) {
                Some(DocxBlock::Paragraph(p)) => {
                    p.runs.iter().map(|r| r.text.chars().count()).sum()
                }
                _ => 0,
            };
            let curr_runs = match body.blocks.get_mut(bi) {
                Some(DocxBlock::Paragraph(p)) => std::mem::take(&mut p.runs),
                _ => Vec::new(),
            };
            if let Some(DocxBlock::Paragraph(prev)) = body.blocks.get_mut(bi - 1) {
                prev.runs.extend(curr_runs);
            }
            body.blocks.remove(bi);
            CursorPos {
                para: cursor.para.saturating_sub(1),
                char_idx: prev_len,
                ..cursor
            }
        }
        Some(BlockPath::TableCell {
            table,
            row,
            cell,
            para,
        }) if para > 0 => {
            let cell_paras = table_at_mut(body, table)
                .and_then(|t| t.rows.get_mut(row))
                .and_then(|r| r.cells.get_mut(cell))
                .map(|c| &mut c.paragraphs);
            if let Some(paras) = cell_paras {
                let prev_len = paras
                    .get(para - 1)
                    .map(|p| p.runs.iter().map(|r| r.text.chars().count()).sum())
                    .unwrap_or(0);
                let curr_runs = std::mem::take(&mut paras[para].runs);
                paras[para - 1].runs.extend(curr_runs);
                paras.remove(para);
                return CursorPos {
                    para: cursor.para.saturating_sub(1),
                    char_idx: prev_len,
                    ..cursor
                };
            }
            cursor
        }
        _ => cursor, // start of body or first cell paragraph — nothing before
    }
}

/// Delete: remove the char at the cursor; at the end of a paragraph, pull the
/// next paragraph's runs up (body block or cell paragraph).
fn delete_at_cursor(body: &mut DocxBody, cursor: CursorPos, path: Option<BlockPath>) -> CursorPos {
    if let Some(runs) = path.and_then(|p| resolve_block_path(body, p)) {
        if remove_char_at(runs, cursor.char_idx) {
            return cursor;
        }
    }
    match path {
        Some(BlockPath::BodyBlock(bi)) => {
            let mergeable = matches!(body.blocks.get(bi), Some(DocxBlock::Paragraph(_)))
                && matches!(body.blocks.get(bi + 1), Some(DocxBlock::Paragraph(_)));
            if !mergeable {
                return cursor;
            }
            let next_runs = match body.blocks.get_mut(bi + 1) {
                Some(DocxBlock::Paragraph(p)) => std::mem::take(&mut p.runs),
                _ => Vec::new(),
            };
            if let Some(DocxBlock::Paragraph(curr)) = body.blocks.get_mut(bi) {
                curr.runs.extend(next_runs);
            }
            body.blocks.remove(bi + 1);
            cursor
        }
        Some(BlockPath::TableCell {
            table,
            row,
            cell,
            para,
        }) => {
            if let Some(paras) = table_at_mut(body, table)
                .and_then(|t| t.rows.get_mut(row))
                .and_then(|r| r.cells.get_mut(cell))
                .map(|c| &mut c.paragraphs)
            {
                if para + 1 < paras.len() {
                    let next_runs = std::mem::take(&mut paras[para + 1].runs);
                    paras[para].runs.extend(next_runs);
                    paras.remove(para + 1);
                }
            }
            cursor
        }
        None => cursor,
    }
}

/// Insert a whole string at the cursor (clipboard paste), one relayout at the end.
#[wasm_bindgen]
pub fn insert_text(
    doc_handle: u32,
    text: &str,
    page_size: &str,
    orientation: &str,
    margin_pt: f32,
) -> Result<String, String> {
    push_history(doc_handle);
    let mut body = extract_body(doc_handle)?;
    let mut cursor = get_cursor(doc_handle);
    let start = cursor;
    // pasting over a selection replaces it (one history entry for the whole paste); with
    // tracking on, the selection is marked deleted instead of removed.
    if let Some(c) = crate::ops::revisions::tracked_selection_delete(doc_handle, &mut body) {
        cursor = c;
    } else if let Some(c) = collapse_selection(doc_handle, &mut body) {
        cursor = c;
    }
    for ch in text.chars() {
        if ch == '\r' {
            continue;
        }
        let path = cursor_block_path(doc_handle, &body, &cursor);
        cursor = if ch == '\n' {
            insert_paragraph_break(&mut body, cursor, path)
        } else {
            insert_char_at_cursor(&mut body, cursor, path, ch)
        };
    }
    // While tracking, the inserted range is wrapped in insertion spans (per paragraph — an
    // OOXML span never crosses a paragraph boundary).
    crate::ops::revisions::tracked_text_inserted(&mut body, start, cursor);
    store_body(doc_handle, body)?;
    set_cursor(doc_handle, cursor);
    layout_document_and_return_json(doc_handle, page_size, orientation, margin_pt)
}

// ── Selection & undo/redo ─────────────────────────────────────────

pub(crate) fn selection_bounds(
    anchor: CursorPos,
    cursor: CursorPos,
) -> (usize, usize, usize, usize) {
    if (anchor.para, anchor.char_idx) <= (cursor.para, cursor.char_idx) {
        (anchor.para, anchor.char_idx, cursor.para, cursor.char_idx)
    } else {
        (cursor.para, cursor.char_idx, anchor.para, anchor.char_idx)
    }
}

pub(crate) fn get_selected_text_in(
    body: &DocxBody,
    anchor: CursorPos,
    cursor: CursorPos,
) -> String {
    let (sp, sc, ep, ec) = selection_bounds(anchor, cursor);
    if (sp, sc) == (ep, ec) {
        return String::new();
    }
    let flat = flat_paragraphs(body);
    let mut out = String::new();
    let last = ep.min(flat.len().saturating_sub(1));
    for pi in sp..=last {
        if let Some(p) = flat.get(pi).and_then(|&path| paragraph_at(body, path)) {
            let text: String = p.runs.iter().flat_map(|r| r.text.chars()).collect();
            if pi == sp && pi == ep {
                out.extend(text.chars().skip(sc).take(ec.saturating_sub(sc)));
            } else if pi == sp {
                out.extend(text.chars().skip(sc));
            } else if pi == ep {
                out.extend(text.chars().take(ec));
            } else {
                out.push_str(&text);
            }
        }
        if pi != ep {
            out.push('\n');
        }
    }
    out
}

/// Remove `[start, end)` from a paragraph's concatenated run text, keeping
/// run boundaries for surviving text. Empty runs are pruned; a fully-emptied
/// paragraph keeps one default run.
pub(crate) fn delete_range_in_para(para: &mut DocxParagraph, start: usize, end: usize) {
    let mut pos = 0usize;
    let mut result: Vec<DocxRun> = Vec::new();
    for mut run in para.runs.drain(..) {
        let chars: Vec<char> = run.text.chars().collect();
        let len = chars.len();
        let rs = pos;
        let re = pos + len;
        let cut_s = start.max(rs).min(re);
        let cut_e = end.min(re);
        let mut kept = String::new();
        if cut_s > rs {
            kept.extend(&chars[..cut_s - rs]);
        }
        if cut_e < re {
            kept.extend(&chars[cut_e - rs..]);
        }
        if !kept.is_empty() {
            run.text = kept;
            result.push(run);
        }
        pos = re;
    }
    if result.is_empty() {
        result.push(DocxRun::default());
    }
    para.runs = result;
}

/// Delete the selection anchor..cursor. Returns the collapsed cursor.
fn delete_selected(body: &mut DocxBody, anchor: CursorPos, cursor: CursorPos) -> CursorPos {
    let (sp, sc, ep, ec) = selection_bounds(anchor, cursor);
    if (sp, sc) == (ep, ec) {
        return cursor;
    }
    let flat = flat_paragraphs(body);
    if sp >= flat.len() {
        return cursor;
    }
    let last = ep.min(flat.len() - 1);
    if sp == last {
        if let Some(p) = paragraph_at_mut(body, flat[sp]) {
            delete_range_in_para(p, sc, ec);
        }
    } else {
        // Merge-removal is only safe when the whole span is consecutive body
        // paragraph blocks; across table cells we trim in place so the table
        // structure survives.
        let consecutive_body = matches!(
            (flat.get(sp), flat.get(last)),
            (Some(BlockPath::BodyBlock(a)), Some(BlockPath::BodyBlock(b)))
                if *b - *a == last - sp
        ) && (sp..=last)
            .all(|i| matches!(flat.get(i), Some(BlockPath::BodyBlock(_))));
        if consecutive_body {
            let (a, b) = match (flat[sp], flat[last]) {
                (BlockPath::BodyBlock(a), BlockPath::BodyBlock(b)) => (a, b),
                _ => unreachable!("checked above"),
            };
            // surviving tail of the end paragraph moves up to the start paragraph
            let tail: Vec<DocxRun> = {
                let p_end = paragraph_at_mut(body, flat[last]).unwrap();
                delete_range_in_para(p_end, 0, ec);
                std::mem::take(&mut p_end.runs)
                    .into_iter()
                    .filter(|r| !r.text.is_empty())
                    .collect()
            };
            let p_start = paragraph_at_mut(body, flat[sp]).unwrap();
            delete_range_in_para(p_start, sc, usize::MAX);
            p_start.runs.extend(tail);
            body.blocks.drain(a + 1..=b);
        } else {
            for (i, &para) in flat.iter().enumerate().take(last + 1).skip(sp) {
                let (s, e) = if i == sp {
                    (sc, usize::MAX)
                } else if i == last {
                    (0, ec)
                } else {
                    (0, usize::MAX)
                };
                if let Some(p) = paragraph_at_mut(body, para) {
                    delete_range_in_para(p, s, e);
                }
            }
        }
    }
    CursorPos {
        para: sp,
        char_idx: sc,
        ..cursor
    }
}

pub(crate) fn get_anchor(doc_handle: u32) -> Option<CursorPos> {
    let store = SELECTION_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let store = store.lock().unwrap();
    store.get(&doc_handle).copied()
}

pub(crate) fn set_anchor(doc_handle: u32, anchor: CursorPos) {
    SELECTION_STORE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .insert(doc_handle, anchor);
}

pub(crate) fn clear_anchor(doc_handle: u32) {
    SELECTION_STORE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .remove(&doc_handle);
}

/// A selection is active while an anchor is stored and differs from the cursor.
pub(crate) fn selection_active(doc_handle: u32) -> bool {
    let cursor = get_cursor(doc_handle);
    match get_anchor(doc_handle) {
        Some(a) => (a.para, a.char_idx) != (cursor.para, cursor.char_idx),
        None => false,
    }
}

/// Delete the active selection from `body`, returning the collapsed cursor.
/// Returns None when no selection is active.
pub(crate) fn collapse_selection(doc_handle: u32, body: &mut DocxBody) -> Option<CursorPos> {
    let cursor = get_cursor(doc_handle);
    let anchor = get_anchor(doc_handle)?;
    if (anchor.para, anchor.char_idx) == (cursor.para, cursor.char_idx) {
        // No active selection, but a stale anchor (e.g. from a click) must not
        // survive an edit: the cursor moves on insert and the anchor would
        // silently turn the last keystroke into a phantom selection that the
        // next keystroke deletes.
        clear_anchor(doc_handle);
        return None;
    }
    let collapsed = delete_selected(body, anchor, cursor);
    clear_anchor(doc_handle);
    Some(collapsed)
}

/// Set the selection anchor (start of the selection). The head is the cursor;
/// extend by moving the cursor (Shift+arrows / mouse drag).
#[wasm_bindgen]
pub fn set_selection_anchor(doc_handle: u32, para: u32, char_idx: u32) {
    let anchor = CursorPos {
        page: 0,
        para: para as usize,
        line: 0,
        char_idx: char_idx as usize,
        x: 0.0,
        y: 0.0,
    };
    set_anchor(doc_handle, anchor);
}

/// Selected text (paragraphs joined with \n). Empty when nothing is selected.
#[wasm_bindgen]
pub fn get_selected_text(doc_handle: u32) -> Result<String, String> {
    if !selection_active(doc_handle) {
        return Ok(String::new());
    }
    let body = extract_body(doc_handle)?;
    let cursor = get_cursor(doc_handle);
    let anchor = get_anchor(doc_handle).unwrap();
    Ok(get_selected_text_in(&body, anchor, cursor))
}

/// The image at the caret as a data URL (the ocr plugin's input). The caret's block when it
/// IS a picture, else the block right after it — where the `insert-image` op lands a picture
/// (an image block has no text, so the caret of a click "next to the picture" sits on the
/// neighbouring paragraph, and that pairing is the selection the plugin means).
/// `Err` names why there is no picture to read.
#[wasm_bindgen]
pub fn get_selected_image(doc_handle: u32) -> Result<String, String> {
    let body = extract_body(doc_handle)?;
    let cursor = get_cursor(doc_handle);
    let pick = [cursor.para, cursor.para.saturating_add(1)]
        .iter()
        .filter_map(|&i| body.blocks.get(i))
        .find_map(|b| match b {
            DocxBlock::Image(img) if !img.bytes.is_empty() => Some(img.bytes.clone()),
            _ => None,
        });
    let Some(bytes) = pick else {
        return Err("no image at the caret".into());
    };
    Ok(format!(
        "data:{};base64,{}",
        image_mime(&bytes),
        base64_encode(&bytes)
    ))
}

/// The bytes' image mime, sniffed from the magic bytes (the formats `insert-image` decodes:
/// PNG, JPEG, GIF, BMP). Anything else is `application/octet-stream` — the caller's honest
/// shape, never a fake png.
fn image_mime(b: &[u8]) -> &'static str {
    if b.starts_with(&[0x89, b'P', b'N', b'G']) {
        "image/png"
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "image/jpeg"
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        "image/gif"
    } else if b.starts_with(b"BM") {
        "image/bmp"
    } else {
        "application/octet-stream"
    }
}

/// Standard base64 (padding included) — the data-URL payload of [`get_selected_image`].
fn base64_encode(bytes: &[u8]) -> String {
    const AL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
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

/// Delete the active selection and re-layout.
#[wasm_bindgen]
pub fn delete_selection(
    doc_handle: u32,
    page_size: &str,
    orientation: &str,
    margin_pt: f32,
) -> Result<String, String> {
    if !selection_active(doc_handle) {
        return Ok("{}".to_string());
    }
    push_history(doc_handle);
    let mut body = extract_body(doc_handle)?;
    let new_cursor = collapse_selection(doc_handle, &mut body).unwrap();
    store_body(doc_handle, body)?;
    set_cursor(doc_handle, new_cursor);
    layout_document_and_return_json(doc_handle, page_size, orientation, margin_pt)
}

// ── Text search & replace (DD-SEARCH, dialog D1) ─────────────────────
//
// The caret's indexing unit everywhere: flat paragraph index + char offsets over the
// paragraph's concatenated run texts (`search::find_matches` is the one search).

/// All non-overlapping matches of `query` as JSON `{"matches":[{"para":p,"start":s,"end":e},…]}`.
#[wasm_bindgen]
pub fn search_document(
    doc_handle: u32,
    query: &str,
    case_sensitive: bool,
    whole_words: bool,
) -> Result<String, String> {
    let body = extract_body(doc_handle)?;
    let matches = search::find_matches(&body, query, case_sensitive, whole_words);
    let arr: Vec<serde_json::Value> = matches
        .iter()
        .map(|m| serde_json::json!({"para": m.para, "start": m.start, "end": m.end}))
        .collect();
    Ok(serde_json::json!({ "matches": arr }).to_string())
}

/// Make `[start, end)` of flat paragraph `para` the real selection (anchor at `start`, caret at
/// `end`) and re-layout — the find dialog's Next/Previous jump.
#[wasm_bindgen]
pub fn select_range(
    doc_handle: u32,
    para: u32,
    start: u32,
    end: u32,
    page_size: &str,
    orientation: &str,
    margin_pt: f32,
) -> Result<String, String> {
    let paras = flat_paragraphs(&extract_body(doc_handle)?).len();
    if para as usize >= paras {
        return Err(format!("no paragraph {para}"));
    }
    let cursor = get_cursor(doc_handle);
    set_anchor(
        doc_handle,
        CursorPos {
            page: 0,
            para: para as usize,
            line: 0,
            char_idx: start as usize,
            x: 0.0,
            y: 0.0,
        },
    );
    set_cursor(
        doc_handle,
        CursorPos {
            para: para as usize,
            char_idx: end as usize,
            ..cursor
        },
    );
    layout_document_and_return_json(doc_handle, page_size, orientation, margin_pt)
}

/// Selection-like highlight rectangles for an EXPLICIT range (a match), as per-page JSON
/// arrays of `{x,y,w,h}` — same shape as [`get_selection_rects`]. The find dialog draws them.
#[wasm_bindgen]
pub fn get_range_rects(doc_handle: u32, para: u32, start: u32, end: u32) -> Result<String, String> {
    let pages = {
        let layout_store = LAYOUT_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        let layout_store = layout_store.lock().unwrap();
        layout_store
            .get(&doc_handle)
            .cloned()
            .ok_or_else(|| format!("Document handle {} not found", doc_handle))?
    };
    let rects_per_page: Vec<Vec<SelectionRect>> = if pages.is_empty() {
        Vec::new()
    } else {
        compute_selection_rects(
            &pages,
            (0, para as usize, start as usize),
            (0, para as usize, end as usize),
        )
    };
    let json: Vec<serde_json::Value> = rects_per_page
        .iter()
        .map(|rects| serde_json::Value::Array(selection_rects_json(rects)))
        .collect();
    serde_json::to_string(&json).map_err(|e| format!("JSON serialization failed: {}", e))
}

/// Replace matches of `query` with `replacement`.
///
/// * `all = false` replaces the match that equals the CURRENT selection (anchor..caret); anything
///   else is the honest Err `"no match selected"`.
/// * `all = true` replaces every match, left-to-right, re-searching after each replacement and
///   resuming PAST the inserted text (a replacement containing the query cannot loop).
///
/// One undo step per call. The layout JSON comes back like every mutating call.
// The wasm boundary: the JS bridge calls this positionally (search dialog), so reshaping
// the signature into a params object churns bridge + probe callers for no gain.
#[allow(clippy::too_many_arguments)]
#[wasm_bindgen]
pub fn replace_matches(
    doc_handle: u32,
    query: &str,
    replacement: &str,
    case_sensitive: bool,
    whole_words: bool,
    all: bool,
    page_size: &str,
    orientation: &str,
    margin_pt: f32,
) -> Result<String, String> {
    let mut body = extract_body(doc_handle)?;
    let mut matches = search::find_matches(&body, query, case_sensitive, whole_words);
    if query.is_empty() || matches.is_empty() {
        return Err("no matches".to_string());
    }
    let rep_len = replacement.chars().count();

    // The caret lands past the (last) replacement — (flat paragraph, char offset) in the
    // coordinates of the body AFTER that replacement.
    let mut caret_to: Option<(usize, usize)> = None;

    if all {
        push_history(doc_handle);
        let mut resume: (usize, usize) = (0, 0); // (flat para, char offset) to search from
        while let Some(m) = matches
            .iter()
            .find(|m| (m.para, m.start as usize) >= resume)
            .copied()
        {
            search::replace_match_in_body(&mut body, m.para, m.start, m.end, replacement);
            resume = (m.para, m.start as usize + rep_len);
            caret_to = Some((m.para, m.start as usize + rep_len));
            matches = search::find_matches(&body, query, case_sensitive, whole_words);
        }
    } else {
        let cursor = get_cursor(doc_handle);
        let Some(anchor) = get_anchor(doc_handle) else {
            return Err("no match selected".to_string());
        };
        let (sp, sc, _ep, ec) = selection_bounds(anchor, cursor);
        let is_selected_match = matches
            .iter()
            .any(|m| m.para == sp && m.start == sc as u32 && m.end == ec as u32);
        if !is_selected_match {
            return Err("no match selected".to_string());
        }
        push_history(doc_handle);
        search::replace_match_in_body(&mut body, sp, sc as u32, ec as u32, replacement);
        caret_to = Some((sp, sc + rep_len));
    }

    store_body(doc_handle, body)?;
    if let Some((p, c)) = caret_to {
        advance_cursor(doc_handle, p, c);
    }
    layout_document_and_return_json(doc_handle, page_size, orientation, margin_pt)
}

/// Snapshot the current body+cursor onto the undo stack (call BEFORE a mutation).
pub(crate) fn push_history(doc_handle: u32) {
    let body = extract_body(doc_handle).unwrap_or_default();
    let cursor = get_cursor(doc_handle);
    let store = HISTORY_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut store = store.lock().unwrap();
    let entry = store.entry(doc_handle).or_default();
    entry.undo.push(HistoryEntry { body, cursor });
    if entry.undo.len() > HISTORY_CAP {
        entry.undo.remove(0);
    }
    entry.redo.clear();
}

fn apply_snapshot(
    doc_handle: u32,
    snap: HistoryEntry,
    page_size: &str,
    orientation: &str,
    margin_pt: f32,
) -> Result<String, String> {
    store_body(doc_handle, snap.body)?;
    set_cursor(doc_handle, snap.cursor);
    clear_anchor(doc_handle);
    layout_document_and_return_json(doc_handle, page_size, orientation, margin_pt)
}

/// Undo the last edit. Returns the new layout JSON, or "{}" when nothing to undo.
#[wasm_bindgen]
pub fn undo(
    doc_handle: u32,
    page_size: &str,
    orientation: &str,
    margin_pt: f32,
) -> Result<String, String> {
    let snap = {
        let store = HISTORY_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        let mut store = store.lock().unwrap();
        match store.get_mut(&doc_handle).and_then(|h| h.undo.pop()) {
            Some(s) => s,
            None => return Ok("{}".to_string()),
        }
    };
    let current = HistoryEntry {
        body: extract_body(doc_handle)?,
        cursor: get_cursor(doc_handle),
    };
    HISTORY_STORE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .entry(doc_handle)
        .or_default()
        .redo
        .push(current);
    apply_snapshot(doc_handle, snap, page_size, orientation, margin_pt)
}

/// Redo the last undone edit. Returns layout JSON, or "{}" when nothing to redo.
#[wasm_bindgen]
pub fn redo(
    doc_handle: u32,
    page_size: &str,
    orientation: &str,
    margin_pt: f32,
) -> Result<String, String> {
    let snap = {
        let store = HISTORY_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        let mut store = store.lock().unwrap();
        match store.get_mut(&doc_handle).and_then(|h| h.redo.pop()) {
            Some(s) => s,
            None => return Ok("{}".to_string()),
        }
    };
    let current = HistoryEntry {
        body: extract_body(doc_handle)?,
        cursor: get_cursor(doc_handle),
    };
    HISTORY_STORE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .entry(doc_handle)
        .or_default()
        .undo
        .push(current);
    apply_snapshot(doc_handle, snap, page_size, orientation, margin_pt)
}

/// Helper: layout document and return JSON (used by handle_key_event).
pub(crate) fn layout_document_and_return_json(
    doc_handle: u32,
    page_size: &str,
    orientation: &str,
    margin_pt: f32,
) -> Result<String, String> {
    let model_store = DOC_MODEL_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let model_store = model_store.lock().unwrap();
    let doc = model_store
        .get(&doc_handle)
        .ok_or_else(|| format!("Document handle {} not found", doc_handle))?;

    let body = doc
        .docx_body
        .as_ref()
        .cloned()
        .unwrap_or_else(DocxBody::default);
    drop(model_store);

    let mut engine = layout_engine_with_fonts();
    let pages = layout_pages_with_geometry(
        &mut engine,
        &body,
        doc_handle,
        page_size,
        orientation,
        margin_pt,
    );
    // The pages' laid-out charts (X-CHART-WIRE), collected before the engine moves into the
    // store — the layout JSON's per-page `charts` entries.
    let charts_per_page: Vec<Vec<crate::layout::LaidOutChart>> = (0..pages.len())
        .map(|i| engine.charts(i).to_vec())
        .collect();

    // Update layout cache
    let layout_store = LAYOUT_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut layout_store = layout_store.lock().unwrap();
    layout_store.insert(doc_handle, pages.clone());

    let engine_store = ENGINE_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut engine_store = engine_store.lock().unwrap();
    engine_store.insert(doc_handle, engine);
    drop(engine_store);
    drop(layout_store);

    // The fresh layout is the only thing that knows where the caret now is.
    snap_cursor_to_layout(doc_handle);

    // Serialize to JSON (includes per-page selection_rects)
    pages_to_layout_json(&pages, &charts_per_page, doc_handle)
}

/// Re-derive the caret's pixel position from the laid-out line that owns it. The
/// insert/delete helpers carry the old `x`/`y` forward, so after an edit the caret would
/// otherwise stay put while the text (and the user's typing) moves on.
fn snap_cursor_to_layout(doc_handle: u32) {
    let cursor = get_cursor(doc_handle);
    let lines = match layout_lines(doc_handle) {
        Some(l) => l,
        None => return,
    };
    let Some(i) = current_line_idx(&lines, &cursor) else {
        return;
    };
    let l = &lines[i];
    let x = cursor
        .char_idx
        .checked_sub(l.start)
        .and_then(|k| l.xs.get(k).copied())
        .unwrap_or(l.end_x);
    if cursor.x == x && cursor.y == l.y {
        return;
    }
    let snapped = CursorPos {
        x,
        y: l.y,
        ..cursor
    };
    set_cursor(doc_handle, snapped);
    // A collapsed selection (anchor == caret) must stay collapsed, or the next
    // `selection_rects()` would paint a stale range as a selection.
    if get_anchor(doc_handle).is_some_and(|a| {
        a.char_idx == cursor.char_idx
            && a.para == cursor.para
            && a.line == cursor.line
            && a.page == cursor.page
    }) {
        set_anchor(doc_handle, snapped);
    }
}

/// Serialize the document back to DOCX bytes.
///
/// Returns a `Uint8Array` of the complete DOCX file (ZIP of XML).
/// Call this before saving to get the modified document.
///
/// When the original file bytes are known (DOC_STORE, populated by
/// create_docx_model), the edited `word/document.xml` is merged into the
/// ORIGINAL package instead of emitting a minimal 6-part one: parts the
/// engine model cannot represent (theme, fonts, media, numbering, settings,
/// customXml, app.xml, thumbnail) survive edit+save cycles.
#[wasm_bindgen]
pub fn serialize_document(doc_handle: u32) -> Result<Vec<u8>, String> {
    // Original bytes first (lock released immediately): everywhere else in
    // this file takes DOC_STORE → DOC_MODEL in that order; mixing the two
    // orders deadlocks parallel callers.
    let original = DOC_STORE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .get(&doc_handle)
        .cloned();
    let model_store = DOC_MODEL_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let model_store = model_store.lock().unwrap();
    let doc = model_store
        .get(&doc_handle)
        .ok_or_else(|| format!("Document handle {} not found", doc_handle))?;

    let serializer = OoxmlSerializer::new();
    let minimal = serializer
        .serialize(doc)
        .map_err(|e| format!("Serialization failed: {}", e))?;
    drop(model_store);

    let bytes = match original {
        Some(original) => merge_document_xml(&original, &minimal).unwrap_or(minimal),
        None => minimal,
    };
    // A document the theme ops touched saves its theme: the package's stale
    // word/theme/theme1.xml is replaced by the one the ops set (crate::theme). An untouched
    // document keeps whatever theme part its package carried, byte-for-byte.
    if theme::has(doc_handle) {
        theme::inject_theme_part(doc_handle, bytes)
    } else {
        Ok(bytes)
    }
}

/// Serialize the document back to ODT bytes — the CANONICAL save format.
///
/// ODT is the standard document format (2026-12-06 directive): the edited
/// `DocxBody` is bridged to an [`wo_odf::OdfDocument`] through this crate's
/// [`odt_bridge::docx_body_to_odf`] (the save half of the ODT bridge) and
/// emitted by wo-odf's [`wo_odf::OdfSerializer`] as a real ODT package
/// (mimetype + content.xml + meta.xml + manifest). [`serialize_document`]
/// (DOCX) stays UNCHANGED as the alternative export.
#[wasm_bindgen]
pub fn serialize_document_to_odt(doc_handle: u32) -> Result<Vec<u8>, String> {
    // Clone the edited body + its metadata under one short lock (everywhere
    // else in this file takes the same care against parallel callers).
    let (body, meta) = {
        let model_store = DOC_MODEL_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        let model_store = model_store.lock().unwrap();
        let doc = model_store
            .get(&doc_handle)
            .ok_or_else(|| format!("Document handle {} not found", doc_handle))?;
        let meta = odt_metadata_of(&doc.core_properties);
        (doc.docx_body.clone().unwrap_or_default(), meta)
    };
    let odf = odt_bridge::docx_body_to_odf(&body, meta);
    wo_odf::OdfSerializer::new()
        .serialize(&odf)
        .map_err(|e| format!("ODT serialization failed: {}", e))
}

/// The engine's core properties as ODF Dublin-core metadata (title, creator,
/// subject, …) so an ODT save carries the document's meta.xml.
fn odt_metadata_of(cp: &CoreProperties) -> wo_odf::model::OdfMetadata {
    wo_odf::model::OdfMetadata {
        title: cp.title.clone(),
        creator: cp.creator.clone(),
        subject: cp.subject.clone(),
        description: cp.description.clone(),
        keywords: cp.keywords.clone(),
        language: cp.language.clone(),
        date: cp.created.clone(),
        modified: cp.modified.clone(),
        generator: None,
        category: cp.category.clone(),
    }
}

/// The parts of the minimal package the MODEL owns — the ones `wo_ooxml`'s serializer writes
/// from the body itself (`serializer/parts/{comments,headers,settings}.rs`, the footnotes leg
/// of `package.rs`): the comments catalogue and its extensions thread, the settings part the
/// typed switches rewrite into the verbatim capture, the page furniture, the footnotes part
/// the footnote op mints. Every one of them is the truth the saved package must carry, whether
/// the original also carried the part (a stale copy the session's edit changed — X-PERSIST's
/// lost rows: a resolved / deleted / new comment, Track Changes, the hyphenation switches) or
/// never did (a header on a document that had none, the first footnote, the commentsExtended
/// part the first resolve mints). Word/footer*.xml rides the same rule: the footer the model
/// parsed is the one the edit-footer / remove-footer ops write back.
fn is_model_owned_part(name: &str) -> bool {
    if matches!(
        name,
        "word/comments.xml"
            | "word/commentsExtended.xml"
            | "word/settings.xml"
            | "word/footnotes.xml"
    ) {
        return true;
    }
    // The page furniture: `word/header<N>.xml` / `word/footer<N>.xml` (the serializer writes
    // the default ones as header1.xml / footer1.xml; a carrier's numbered twins are the same
    // model's slots on re-parse).
    let Some(stem) = name
        .strip_prefix("word/")
        .and_then(|rest| rest.strip_suffix(".xml"))
    else {
        return false;
    };
    if stem.contains('/') {
        return false;
    }
    let number = stem
        .strip_prefix("header")
        .or_else(|| stem.strip_prefix("footer"));
    number.is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// Merge the freshly serialized minimal package into the ORIGINAL upload's package:
/// `word/document.xml` is replaced wholesale (the one part every edit reaches), the parts the
/// model owns follow the edit — the chart parts (X-CHART3-PROBE enabler: a gained
/// `word/charts/chartN.xml` is copied in with its relationship and [Content_Types] Override; a
/// carrier's stale part is replaced by the model's bytes) and the body's own parts
/// ([`is_model_owned_part`], X-BACKCLOSE-WIRE: the 17 X-PERSIST lost rows were all these,
/// written by the serializer and dropped here in favour of the original's stale copy) — a
/// minted `word/numbering.xml` rides (the DD-LIST case), and every other original part is
/// kept byte-for-byte in its original order.
fn merge_document_xml(original: &[u8], edited: &[u8]) -> Result<Vec<u8>, String> {
    let mut edited_zip = zip::ZipArchive::new(Cursor::new(edited.to_vec()))
        .map_err(|e| format!("edited zip: {e}"))?;
    let mut new_doc_xml = Vec::new();
    edited_zip
        .by_name("word/document.xml")
        .map_err(|e| format!("edited document.xml: {e}"))?
        .read_to_end(&mut new_doc_xml)
        .map_err(|e| e.to_string())?;
    // The edited package's relationships: the ones the edit added (a new hyperlink's) must
    // reach the saved package, whose own rels part is kept.
    let mut edited_rels = String::new();
    if let Ok(mut rels) = edited_zip.by_name("word/_rels/document.xml.rels") {
        rels.read_to_string(&mut edited_rels)
            .map_err(|e| e.to_string())?;
    }
    // The edited package's [Content_Types].xml: the Override a gained part needs is read off
    // it (the serializer declares every part it writes), never spelled a second time here.
    let mut edited_ctypes = String::new();
    if let Ok(mut ct) = edited_zip.by_name("[Content_Types].xml") {
        ct.read_to_string(&mut edited_ctypes)
            .map_err(|e| e.to_string())?;
    }

    let mut original_zip = zip::ZipArchive::new(Cursor::new(original.to_vec()))
        .map_err(|e| format!("original zip: {e}"))?;
    // Parts the EDIT gained and the original never carried — a minted word/numbering.xml
    // (DD-LIST: the List settings dialog creates the list's definition on a document that
    // had no numbering part) must reach the saved package, not vanish with the minimal
    // one. Each gained part needs its [Content_Types] Override patched in (the original's
    // is kept verbatim otherwise).
    let original_names: Vec<String> = (0..original_zip.len())
        .filter_map(|i| {
            original_zip
                .by_index(i)
                .ok()
                .and_then(|e| e.name().ok().map(|n| n.into_owned()))
        })
        .collect();
    let gained_numbering = !original_names.iter().any(|n| n == "word/numbering.xml")
        && edited_zip.by_name("word/numbering.xml").is_ok();
    // The parts the model owns (the charts' + [`is_model_owned_part`]): the serializer writes
    // the chart parts with freshly derived names (`word/charts/chartN.xml` per
    // `DocxBody::charts` entry), so a chart the session gained is a part the original never
    // carried, and a carrier's part is STALE (the model is the truth); the comments, settings,
    // furniture and footnotes parts are the same story (X-BACKCLOSE-WIRE). Either way the
    // edited package's bytes are what the saved package must carry — read them once here,
    // before the original loop.
    let mut edited_owned_parts: Vec<(String, Vec<u8>)> = Vec::new();
    for i in 0..edited_zip.len() {
        let mut f = match edited_zip.by_index(i) {
            Ok(f) => f,
            Err(_) => continue,
        };
        let Some(name) = f.name().ok().map(|n| n.into_owned()) else {
            continue;
        };
        if !(is_word_chart_part(&name) || is_model_owned_part(&name)) {
            continue;
        }
        let mut bytes = Vec::new();
        if f.read_to_end(&mut bytes).is_ok() {
            edited_owned_parts.push((name, bytes));
        }
    }
    let gained_owned_parts: Vec<String> = edited_owned_parts
        .iter()
        .map(|(n, _)| n.clone())
        .filter(|n| !original_names.iter().any(|o| o == n))
        .collect();
    let gained_any = gained_numbering || !gained_owned_parts.is_empty();

    let mut buf = Cursor::new(Vec::new());
    let mut out = zip::ZipWriter::new(&mut buf);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut original_has_rels = false;

    for i in 0..original_zip.len() {
        let mut entry = original_zip.by_index(i).map_err(|e| e.to_string())?;
        // zip 9 made entry names fallible: a raw name that is neither UTF-8
        // nor CP437-decodable fails the rebuild here instead of proceeding
        // under a lossily-decoded name (zip 2 behavior) — the stricter
        // decode is part of the advisory fix this migration lands.
        let name = entry
            .name()
            .map_err(|e| format!("zip entry name: {e}"))?
            .into_owned();
        if name == "word/document.xml" {
            out.start_file(&name, opts).map_err(|e| e.to_string())?;
            out.write_all(&new_doc_xml).map_err(|e| e.to_string())?;
        } else if name == "word/_rels/document.xml.rels" {
            original_has_rels = true;
            let mut original_rels = String::new();
            entry
                .read_to_string(&mut original_rels)
                .map_err(|e| e.to_string())?;
            drop(entry);
            let saved_part_names: Vec<String> =
                edited_owned_parts.iter().map(|(n, _)| n.clone()).collect();
            let merged = merge_rels(
                &original_rels,
                &edited_rels,
                &mut original_zip,
                &saved_part_names,
            );
            out.start_file(&name, opts).map_err(|e| e.to_string())?;
            out.write_all(merged.as_bytes())
                .map_err(|e| e.to_string())?;
        } else if name == "[Content_Types].xml" && gained_any {
            let mut xml = String::new();
            entry.read_to_string(&mut xml).map_err(|e| e.to_string())?;
            drop(entry);
            if gained_numbering && !xml.contains("numbering+xml") {
                const NUMBERING_OVERRIDE: &str = "\n  <Override PartName=\"/word/numbering.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml\"/>";
                if let Some(pos) = xml.rfind("</Types>") {
                    xml.insert_str(pos, NUMBERING_OVERRIDE);
                }
            }
            // … and the model-owned parts' Overrides (the charts' — X-CHART3-PROBE enabler;
            // the comments / furniture / footnotes — X-BACKCLOSE-WIRE): a gained part declares
            // itself with the content type the edited package declared it; a replaced one
            // keeps the original's declaration.
            for part in &gained_owned_parts {
                if xml.contains(&format!("PartName=\"/{}\"", part)) {
                    continue;
                }
                let decl = match override_for(&edited_ctypes, part) {
                    Some(d) => format!("\n  {d}"),
                    None => continue,
                };
                if let Some(pos) = xml.rfind("</Types>") {
                    xml.insert_str(pos, &decl);
                }
            }
            out.start_file(&name, opts).map_err(|e| e.to_string())?;
            out.write_all(xml.as_bytes()).map_err(|e| e.to_string())?;
        } else if let Some((_, bytes)) = edited_owned_parts.iter().find(|(n, _)| n == &name) {
            // A part the ORIGINAL carries is stale when the model still writes it (the session
            // edited the comment thread, flipped a settings switch, edited the footer, re-drew
            // the chart): the freshly serialized part is the truth — the model's bytes win.
            let bytes = bytes.clone();
            out.start_file(&name, opts).map_err(|e| e.to_string())?;
            out.write_all(&bytes).map_err(|e| e.to_string())?;
        } else {
            // copy_entry preserves compression metadata per part
            out.raw_copy_file(entry).map_err(|e| e.to_string())?;
        }
    }
    if gained_numbering {
        let mut numbering_xml = Vec::new();
        edited_zip
            .by_name("word/numbering.xml")
            .map_err(|e| format!("edited numbering.xml: {e}"))?
            .read_to_end(&mut numbering_xml)
            .map_err(|e| e.to_string())?;
        out.start_file("word/numbering.xml", opts)
            .map_err(|e| e.to_string())?;
        out.write_all(&numbering_xml).map_err(|e| e.to_string())?;
    }
    // … and the model-owned parts the edit GAINED (a fresh chart's word/charts/chartN.xml —
    // X-CHART3-PROBE enabler; the first header / footnote / commentsExtended part —
    // X-BACKCLOSE-WIRE; replaced parts were written inside the loop above).
    for (name, bytes) in &edited_owned_parts {
        if !gained_owned_parts.iter().any(|g| g == name) {
            continue;
        }
        out.start_file(name, opts).map_err(|e| e.to_string())?;
        out.write_all(bytes).map_err(|e| e.to_string())?;
    }
    if !original_has_rels && !edited_rels.is_empty() {
        out.start_file("word/_rels/document.xml.rels", opts)
            .map_err(|e| e.to_string())?;
        out.write_all(edited_rels.as_bytes())
            .map_err(|e| e.to_string())?;
    }
    out.finish().map_err(|e| e.to_string())?;
    Ok(buf.into_inner())
}

/// The `<Override PartName="/<part>" …/>` element a package's [Content_Types].xml declares for
/// `part` — the declaration the edited package carries, verbatim (none when it does not).
fn override_for(ctypes: &str, part: &str) -> Option<String> {
    let at = ctypes.find(&format!("PartName=\"/{part}\""))?;
    let start = ctypes[..at].rfind("<Override")?;
    let end = at + ctypes[at..].find("/>")? + 2;
    Some(ctypes[start..end].to_string())
}

/// A `word/charts/chartN.xml` part name — the chart parts the serializer writes from the
/// modeled `DocxBody::charts` (X-CHART3-PROBE enabler). The chart parts are the only gained
/// internal parts the save merge carries.
fn is_word_chart_part(name: &str) -> bool {
    match name
        .strip_prefix("word/charts/chart")
        .map(|rest| rest.strip_suffix(".xml"))
    {
        Some(Some(num)) => !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()),
        _ => false,
    }
}

/// The original rels part plus every relationship the edit added (a new hyperlink's, a
/// chart's — whose target part the merge now saves): the part is kept as written and gains
/// what the edited `document.xml` refers to. Other internal targets must exist in the
/// original package or be one of the model-owned parts the merge saves (`saved_part_names`:
/// a gained header1.xml / footnotes.xml / commentsExtended.xml brings its relationship —
/// X-BACKCLOSE-WIRE); a part only the minimal package carries otherwise stays unsaved, as
/// before.
fn attribute<'a>(element: &'a str, name: &str) -> &'a str {
    element
        .split(&format!("{name}=\""))
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap_or("")
}

fn merge_rels(
    original: &str,
    edited: &str,
    package: &mut zip::ZipArchive<Cursor<Vec<u8>>>,
    saved_part_names: &[String],
) -> String {
    let mut out = original.to_string();
    for chunk in edited.split("<Relationship ").skip(1) {
        let (element, _) = chunk.split_once("/>").unwrap_or((chunk, ""));
        let id = attribute(element, "Id");
        let external = element.contains("TargetMode=\"External\"");
        let target_full = format!("word/{}", attribute(element, "Target"));
        let present = external
            || package.by_name(&target_full).is_ok()
            || saved_part_names.iter().any(|p| p == &target_full);
        if !id.is_empty() && !original.contains(&format!("Id=\"{id}\"")) && present {
            let at = out.rfind("</Relationships>").unwrap_or(out.len());
            out.insert_str(at, &format!("<Relationship {element}/>"));
        }
    }
    out
}

/// Get the current selection highlight rectangles as JSON.
///
/// Returns a per-page array of `[{x,y,w,h}, ...]` in canvas pixel space
/// (empty per-page arrays when nothing is selected). The frontend calls this
/// after drag/selection changes to draw highlights without a full re-layout.
#[wasm_bindgen]
pub fn get_selection_rects(doc_handle: u32) -> Result<String, String> {
    let pages = {
        let layout_store = LAYOUT_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        let layout_store = layout_store.lock().unwrap();
        layout_store
            .get(&doc_handle)
            .cloned()
            .ok_or_else(|| format!("Document handle {} not found", doc_handle))?
    };

    let rects_per_page: Vec<Vec<SelectionRect>> = if selection_active(doc_handle) {
        let anchor = get_anchor(doc_handle).expect("selection_active implies an anchor");
        let head = get_cursor(doc_handle);
        compute_selection_rects(
            &pages,
            (anchor.page, anchor.para, anchor.char_idx),
            (head.page, head.para, head.char_idx),
        )
    } else {
        vec![Vec::new(); pages.len()]
    };

    let json: Vec<serde_json::Value> = rects_per_page
        .iter()
        .map(|rects| serde_json::Value::Array(selection_rects_json(rects)))
        .collect();
    serde_json::to_string(&json).map_err(|e| format!("JSON serialization failed: {}", e))
}

/// Get the current cursor position as JSON.
///
/// Returns `{para, line, charIdx, x, y}` or null if no cursor is set.
#[wasm_bindgen]
pub fn get_cursor_position(doc_handle: u32) -> String {
    let cursor_store = CURSOR_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let cursor_store = cursor_store.lock().unwrap();
    match cursor_store.get(&doc_handle) {
        Some(c) => serde_json::json!({
            "para": c.para,
            "line": c.line,
            "charIdx": c.char_idx,
            "x": (c.x * 100.0).round() / 100.0,
            "y": (c.y * 100.0).round() / 100.0,
        })
        .to_string(),
        None => "null".to_string(),
    }
}

/// Apply formatting to a single run based on the format JSON.
/// Returns true if run-level formatting keys are present.
pub(crate) fn apply_run_formatting(run: &mut DocxRun, format: &serde_json::Value) -> bool {
    const RUN_FMT_KEYS: [&str; 10] = [
        "bold",
        "italic",
        "underline",
        "strikethrough",
        "fontSize",
        "fontName",
        "textColor",
        "highlight",
        "clearFormatting",
        "verticalAlignment",
    ];

    let has_run_fmt = RUN_FMT_KEYS.iter().any(|k| format.get(*k).is_some());

    if has_run_fmt {
        run.raw_rpr = None;
    }

    if let Some(bold) = format.get("bold").and_then(|v| v.as_bool()) {
        run.bold = bold;
    }
    if let Some(italic) = format.get("italic").and_then(|v| v.as_bool()) {
        run.italic = italic;
    }
    if let Some(underline) = format.get("underline").and_then(|v| v.as_str()) {
        use wo_ooxml::model::UnderlineType;
        run.underline = Some(match underline {
            "single" => UnderlineType::Single,
            "double" => UnderlineType::Double,
            "thick" => UnderlineType::Thick,
            "dotted" => UnderlineType::Dotted,
            "dashed" => UnderlineType::Dashed,
            "wave" => UnderlineType::Wave,
            _ => UnderlineType::None,
        });
    }
    if let Some(strike) = format.get("strikethrough").and_then(|v| v.as_bool()) {
        run.strikethrough = strike;
    }
    if let Some(font_size) = format.get("fontSize").and_then(|v| v.as_u64()) {
        run.font_size = Some(font_size as u32); // half-points
    }
    if let Some(font_name) = format.get("fontName").and_then(|v| v.as_str()) {
        run.font = Some(font_name.to_string());
    }
    if let Some(color) = format.get("textColor").and_then(|v| v.as_str()) {
        let clean = color.trim_start_matches('#');
        run.color = Some(clean.to_string());
    }
    if let Some(highlight) = format.get("highlight").and_then(|v| v.as_str()) {
        let clean = highlight.trim_start_matches('#');
        run.highlight = Some(clean.to_string());
    }
    if let Some(clear) = format.get("clearFormatting").and_then(|v| v.as_bool()) {
        if clear {
            use wo_ooxml::model::UnderlineType;
            run.bold = false;
            run.italic = false;
            run.underline = Some(UnderlineType::None);
            run.strikethrough = false;
            run.font = None;
            run.font_size = None;
            run.color = None;
            run.highlight = None;
            run.vertical_alignment = None;
            run.small_caps = false;
            run.all_caps = false;
        }
    }
    if let Some(vert) = format.get("verticalAlignment").and_then(|v| v.as_str()) {
        use wo_ooxml::model::VerticalAlignment;
        run.vertical_alignment = Some(match vert {
            "subscript" => VerticalAlignment::Subscript,
            "superscript" => VerticalAlignment::Superscript,
            _ => VerticalAlignment::Baseline,
        });
    }

    has_run_fmt
}

/// Apply paragraph-level formatting based on the format JSON.
/// Returns true if paragraph-level formatting keys are present.
pub(crate) fn apply_para_formatting(para: &mut DocxParagraph, format: &serde_json::Value) -> bool {
    const PARA_FMT_KEYS: [&str; 18] = [
        "align",
        "heading",
        "lineSpacing",
        "spacingBefore",
        "spacingAfter",
        "shading",
        "borders",
        // DD-PARAGRAPH: the Paragraph dialog's keys. Indents and the keep
        // flags arrive as the MODEL's own twips/bools (the dialog converts
        // cm → twips on the ribbon side); `spacingRule` picks how
        // `lineSpacing` reads (the LineSpacingRule of `w:spacing/@lineRule`).
        "indLeft",
        "indRight",
        "firstLine",
        "hanging",
        "spacingRule",
        "keepNext",
        "keepLines",
        "widowControl",
        "contextualSpacing",
        "pageBreakBefore",
        // X4-WIRE: the Paragraph dialog's Tabs page — the model's own tab stops
        // ([{pos, kind, leader}], twips), replacing the paragraph's list wholesale.
        "tabs",
    ];

    let has_para_fmt = PARA_FMT_KEYS.iter().any(|k| format.get(*k).is_some());

    if has_para_fmt {
        para.raw_ppr = None;
    }

    if let Some(align) = format.get("align").and_then(|v| v.as_str()) {
        use wo_ooxml::model::TextAlignment;
        para.properties.alignment = Some(match align {
            "left" => TextAlignment::Left,
            "center" => TextAlignment::Center,
            "right" => TextAlignment::Right,
            "justify" => TextAlignment::Both,
            _ => TextAlignment::Left,
        });
    }
    if let Some(heading) = format.get("heading").and_then(|v| v.as_u64()) {
        para.properties.outline_level = Some(heading as u32);
    }
    if let Some(line_spacing) = format.get("lineSpacing").and_then(|v| v.as_i64()) {
        para.properties.spacing_line = Some(line_spacing as i32);
    }
    // The Line spacing rule (`w:spacing/@w:lineRule`): how `lineSpacing` reads —
    // "auto" (a 240ths factor), "exact" or "atLeast" (twips).
    if let Some(rule) = format.get("spacingRule").and_then(|v| v.as_str()) {
        use wo_ooxml::model::LineSpacingRule;
        para.properties.spacing_line_rule = Some(match rule {
            "exact" => LineSpacingRule::Exact,
            "atLeast" => LineSpacingRule::AtLeast,
            _ => LineSpacingRule::Auto,
        });
    }
    if let Some(spacing_before) = format.get("spacingBefore").and_then(|v| v.as_i64()) {
        para.properties.spacing_before = Some(spacing_before as i32);
    }
    if let Some(spacing_after) = format.get("spacingAfter").and_then(|v| v.as_i64()) {
        para.properties.spacing_after = Some(spacing_after as i32);
    }
    // DD-PARAGRAPH: indents (model twips), the special indent (`hanging` wins
    // over `firstLine` in OOXML, so only one is carried), the keep flags and
    // orphan/contextual control — the Paragraph dialog's fields.
    if let Some(v) = format.get("indLeft").and_then(|v| v.as_i64()) {
        para.properties.indent_left = Some(v as i32);
    }
    if let Some(v) = format.get("indRight").and_then(|v| v.as_i64()) {
        para.properties.indent_right = Some(v as i32);
    }
    if let Some(v) = format.get("firstLine").and_then(|v| v.as_i64()) {
        para.properties.indent_first_line = Some(v as i32);
        para.properties.indent_hanging = None;
    }
    if let Some(v) = format.get("hanging").and_then(|v| v.as_i64()) {
        para.properties.indent_hanging = Some(v as i32);
        para.properties.indent_first_line = None;
    }
    if let Some(v) = format.get("keepNext").and_then(|v| v.as_bool()) {
        para.properties.keep_next = v;
    }
    if let Some(v) = format.get("keepLines").and_then(|v| v.as_bool()) {
        para.properties.keep_lines = v;
    }
    if let Some(v) = format.get("widowControl").and_then(|v| v.as_bool()) {
        para.properties.widow_control = Some(v);
    }
    if let Some(v) = format.get("contextualSpacing").and_then(|v| v.as_bool()) {
        para.properties.contextual_spacing = v;
    }
    if let Some(v) = format.get("pageBreakBefore").and_then(|v| v.as_bool()) {
        para.properties.page_break_before = v;
    }
    // X4-WIRE: the Paragraph dialog's Tabs page — `tabs: [{pos, kind, leader}]` (twips)
    // replaces the paragraph's list wholesale; an empty array clears every stop.
    if let Some(tabs) = format.get("tabs").and_then(|v| v.as_array()) {
        use wo_ooxml::model::{TabStop, TabStopKind};
        para.properties.tab_stops = tabs
            .iter()
            .filter_map(|t| {
                let pos = t.get("pos")?.as_i64()? as i32;
                let kind = match t.get("kind").and_then(|v| v.as_str()).unwrap_or("left") {
                    "center" => TabStopKind::Center,
                    "right" => TabStopKind::Right,
                    "decimal" => TabStopKind::Decimal,
                    "bar" => TabStopKind::Bar,
                    _ => TabStopKind::Left,
                };
                let leader = t
                    .get("leader")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                Some(TabStop { pos, kind, leader })
            })
            .collect();
    }
    // Paragraph shading: `w:shd w:fill`, a hex colour with or without `#`, stored uppercase
    // without `#`; `none` removes it.
    if let Some(fill) = format.get("shading").and_then(|v| v.as_str()) {
        para.properties.shading = (fill != "none").then(|| {
            fill.trim_start_matches('#')
                .trim_start_matches(|c: char| c.is_ascii_whitespace())
                .to_ascii_uppercase()
        });
    }
    // Paragraph borders: the presets box / all / grid all draw the four sides here — the model
    // has no "between" bar (Word's All and Grid add one between paragraphs); `none` removes
    // them. Word's `w:pBdr`: single, size 8 (= 1 pt), black, 1 pt of space.
    if let Some(preset) = format.get("borders").and_then(|v| v.as_str()) {
        para.properties.borders = if preset == "none" {
            None
        } else {
            let side = || wo_ooxml::model::DocxBorder {
                style: "single".into(),
                size: Some(8),
                color: Some("000000".into()),
                space: Some(1),
            };
            Some(wo_ooxml::model::DocxParagraphBorders {
                top: Some(side()),
                right: Some(side()),
                bottom: Some(side()),
                left: Some(side()),
            })
        };
    }

    has_para_fmt
}

/// Apply run formatting to all runs in body that intersect with the character range
/// [start_para, start_char) to [end_para, end_char).
pub(crate) fn format_runs_in_range(
    body: &mut DocxBody,
    start_para: usize,
    start_char: usize,
    end_para: usize,
    end_char: usize,
    format: &serde_json::Value,
) {
    let flat = flat_paragraphs(body);
    if flat.is_empty() {
        return;
    }

    // Clamp the end to the last paragraph
    let last_para = flat.len().saturating_sub(1);
    let end_para = end_para.min(last_para);

    for pi in start_para..=end_para {
        if let Some(path) = flat.get(pi) {
            if let Some(para) = paragraph_at_mut(body, *path) {
                // Determine the character range within this paragraph
                let para_start_char = if pi == start_para { start_char } else { 0 };
                let para_end_char = if pi == end_para { end_char } else { usize::MAX };

                // Word formats exactly the selection: a run straddling an edge splits there
                // first, so the property lands on the selected chars only.
                if para_start_char > 0 {
                    split_run_at(para, para_start_char, false);
                }
                if para_end_char < usize::MAX {
                    split_run_at(para, para_end_char, false);
                }

                // Apply formatting to runs that intersect with [para_start_char, para_end_char)
                let mut global_pos = 0usize;
                for run in para.runs.iter_mut() {
                    let run_len = run.text.chars().count();
                    let run_start = global_pos;
                    let run_end = global_pos + run_len;

                    // Check if this run intersects with the selection
                    let intersects = run_start < para_end_char && run_end > para_start_char;

                    if intersects {
                        apply_run_formatting(run, format);
                    }

                    global_pos = run_end;
                }
            }
        }
    }
}

/// Apply paragraph formatting to all paragraphs in the range.
pub(crate) fn format_paragraphs_in_range(
    body: &mut DocxBody,
    start_para: usize,
    end_para: usize,
    format: &serde_json::Value,
) {
    let flat = flat_paragraphs(body);
    if flat.is_empty() {
        return;
    }

    let last_para = flat.len().saturating_sub(1);
    let end_para = end_para.min(last_para);

    for pi in start_para..=end_para {
        if let Some(path) = flat.get(pi) {
            if let Some(para) = paragraph_at_mut(body, *path) {
                apply_para_formatting(para, format);
            }
        }
    }
}

/// Apply formatting to the run at the current cursor position or to the selection range.
///
/// Takes a JSON string with formatting properties:
/// `{"bold": true, "italic": false, "underline": "single",
///   "strikethrough": false, "fontSize": 24, "fontName": "Arial",
///   "textColor": "FF0000", "highlight": "FFFF00"}`
///
/// When there is an active selection (anchor != cursor), formatting is applied to all runs
/// and paragraphs in the selection range. Otherwise, formatting is applied to the run and
/// paragraph at the cursor position.
///
/// Only properties present in the JSON are changed; omitted properties
/// are left as-is. Returns the updated layout JSON.
#[wasm_bindgen]
pub fn apply_formatting(
    doc_handle: u32,
    format_json: &str,
    page_size: &str,
    orientation: &str,
    margin_pt: f32,
) -> Result<String, String> {
    let format: serde_json::Value =
        serde_json::from_str(format_json).map_err(|e| format!("Invalid format JSON: {}", e))?;

    let mut body = extract_body(doc_handle)?;
    let cursor = get_cursor(doc_handle);

    if body.paragraphs().is_empty() {
        return Err("Document body is empty".to_string());
    }

    // Check if there's an active selection
    let anchor = get_anchor(doc_handle);
    let has_selection =
        anchor.is_some_and(|a| (a.para, a.char_idx) != (cursor.para, cursor.char_idx));

    if let Some(anchor_pos) = anchor {
        if has_selection {
            // We have an active selection - apply formatting to the range
            let (start_para, start_char, end_para, end_char) = selection_bounds(anchor_pos, cursor);

            // Apply run-level formatting to all runs in the selection
            format_runs_in_range(
                &mut body, start_para, start_char, end_para, end_char, &format,
            );

            // Apply paragraph-level formatting to all paragraphs in the selection
            // For paragraph formatting, we apply to all paragraphs that contain selected text
            format_paragraphs_in_range(&mut body, start_para, end_para, &format);

            // Clear the selection after applying formatting (like most editors do)
            clear_anchor(doc_handle);
        } else {
            // No selection - apply to current paragraph/runs at cursor
            // This is the original behavior
            apply_formatting_at_cursor(&mut body, cursor, &format);
        }
    } else {
        // No anchor set - apply to current paragraph/runs at cursor (original behavior)
        apply_formatting_at_cursor(&mut body, cursor, &format);
    }

    store_body(doc_handle, body)?;
    layout_document_and_return_json(doc_handle, page_size, orientation, margin_pt)
}

/// Apply formatting at the cursor position (no selection).
fn apply_formatting_at_cursor(body: &mut DocxBody, cursor: CursorPos, format: &serde_json::Value) {
    let pidx = cursor.para.min(body.paragraphs().len().saturating_sub(1));
    if let Some(DocxBlock::Paragraph(para)) = body.blocks.get_mut(pidx) {
        // Find or create the run at cursor position
        if para.runs.is_empty() {
            para.runs.push(DocxRun::default());
        }

        // Determine which run contains the cursor
        let mut global_c = 0usize;
        let mut target_run_idx = para.runs.len().saturating_sub(1);
        for (ri, run) in para.runs.iter().enumerate() {
            let run_len = run.text.chars().count();
            if global_c + run_len > cursor.char_idx || ri == para.runs.len() - 1 {
                target_run_idx = ri;
                break;
            }
            global_c += run_len;
        }

        // Apply formatting to the target run
        if let Some(run) = para.runs.get_mut(target_run_idx) {
            apply_run_formatting(run, format);
        }

        // Apply paragraph-level formatting
        apply_para_formatting(para, format);
    }
}

/// Get the formatting of the run at the current cursor position.
///
/// Returns JSON: `{"bold": true, "italic": false, ...}`
#[wasm_bindgen]
pub fn get_run_formatting(doc_handle: u32) -> Result<String, String> {
    let body = extract_body(doc_handle)?;
    let cursor = get_cursor(doc_handle);

    if body.paragraphs().is_empty() {
        return Ok("{}".to_string());
    }

    let pidx = cursor.para.min(body.paragraphs().len().saturating_sub(1));
    let para = match body.blocks.get(pidx) {
        Some(DocxBlock::Paragraph(p)) => p,
        _ => return Ok("{}".to_string()),
    };

    let mut global_c = 0usize;
    let mut target_run_idx = para.runs.len().saturating_sub(1);
    for (ri, run) in para.runs.iter().enumerate() {
        let run_len = run.text.chars().count();
        if global_c + run_len > cursor.char_idx || ri == para.runs.len() - 1 {
            target_run_idx = ri;
            break;
        }
        global_c += run_len;
    }
    // At a run boundary the caret is "in" the run that starts there — but right after typing
    // that is the empty "next char" run. Report the text the user can see: the run ending at
    // the caret, when the one at the caret is empty.
    if para.runs[target_run_idx].text.is_empty()
        && para
            .runs
            .get(target_run_idx.wrapping_sub(1))
            .is_some_and(|r| !r.text.is_empty())
    {
        target_run_idx -= 1;
    }

    let run = para.runs.get(target_run_idx);
    match run {
        Some(r) => {
            let underline_str = match r.underline {
                Some(wo_ooxml::model::UnderlineType::Single) => "single",
                Some(wo_ooxml::model::UnderlineType::Double) => "double",
                Some(wo_ooxml::model::UnderlineType::Thick) => "thick",
                Some(wo_ooxml::model::UnderlineType::Dotted) => "dotted",
                Some(wo_ooxml::model::UnderlineType::Dashed) => "dashed",
                Some(wo_ooxml::model::UnderlineType::Wave) => "wave",
                Some(wo_ooxml::model::UnderlineType::DashDot) => "dashDot",
                Some(wo_ooxml::model::UnderlineType::None) | None => "none",
            };
            serde_json::to_string(&serde_json::json!({
                "bold": r.bold,
                "italic": r.italic,
                "underline": underline_str,
                "strikethrough": r.strikethrough,
                "fontSize": r.font_size,
                "fontName": r.font,
                "textColor": r.color,
                "highlight": r.highlight,
            }))
            .map_err(|e| format!("JSON error: {}", e))
        }
        None => Ok("{}".to_string()),
    }
}

// ── Uniform WASM export convention (§2.3) ────────────────────────────
//
// Four identical-signature functions shared by every editable model.
// The stub model (Vec<String> paragraphs) demonstrates the convention;
// engine-specific models (DOCX, XLSX, …) replace the internal dispatch
// while keeping the same JS-callable signatures.

/// Create a model from bytes and return a handle.
/// Apply a structure operation (list, table, section break, horizontal rule,
/// page break, indent) at the current cursor paragraph. A selection spreads the
/// list and indent operations over every paragraph it touches, as in Word.
///
/// op is one of: "bullet-list" | "ordered-list" | "task-list" | "indent" |
/// "outdent" | "insert-table" | "insert-section-break" |
/// "insert-continuous-section-break" | "horizontal-rule" | "page-break"
#[wasm_bindgen]
pub fn apply_structure_op(
    doc_handle: u32,
    op: &str,
    page_size: &str,
    orientation: &str,
    margin_pt: f32,
) -> Result<String, String> {
    apply_structure_op_with_value(doc_handle, op, "", page_size, orientation, margin_pt)
}

/// [`apply_structure_op`] for the ops that take a value: `insert-hyperlink` (the address, or
/// the JSON `{address, anchor, display, tooltip}` link spec), `insert-bookmark` (the name)
/// and `remove-bookmark` (the name). Every other op ignores `value`.
#[wasm_bindgen]
pub fn apply_structure_op_with_value(
    doc_handle: u32,
    op: &str,
    value: &str,
    page_size: &str,
    orientation: &str,
    margin_pt: f32,
) -> Result<String, String> {
    let mut body = extract_body(doc_handle)?;
    let cursor = get_cursor(doc_handle);
    let paras_len = body.paragraphs().len();
    if paras_len == 0 {
        return Err("Document body is empty".to_string());
    }
    let pidx = cursor.para.min(paras_len.saturating_sub(1));
    let ranged =
        get_anchor(doc_handle).filter(|a| (a.para, a.char_idx) != (cursor.para, cursor.char_idx));
    let (first, last) = ranged
        .map(|a| selection_bounds(a, cursor))
        .map(|(sp, _, ep, _)| (sp.min(ep), sp.max(ep)))
        .unwrap_or((pidx, pidx));

    match op {
        "bullet-list" | "ordered-list" | "task-list" => {
            // num_id: 1 = bullet, 2 = decimal, 3 = task (checkbox style)
            let (num_id, level) = match op {
                "bullet-list" => (1u32, 0u8),
                "ordered-list" => (2u32, 0u8),
                _ => (3u32, 0u8),
            };
            for para in body_paragraphs_mut(&mut body, first, last) {
                para.properties.num_id = Some(num_id);
                para.properties.ilvl = Some(level);
            }
        }
        "indent" => {
            for para in body_paragraphs_mut(&mut body, first, last) {
                let cur = para.properties.ilvl.unwrap_or(0);
                para.properties.ilvl = Some(cur.saturating_add(1));
                if para.properties.num_id.is_none() {
                    para.properties.num_id = Some(1);
                }
            }
        }
        "outdent" => {
            for para in body_paragraphs_mut(&mut body, first, last) {
                let cur = para.properties.ilvl.unwrap_or(0);
                para.properties.ilvl = Some(cur.saturating_sub(1));
            }
        }
        "change-case-upper"
        | "change-case-lower"
        | "change-case-title"
        | "change-case-sentence"
        | "change-case-toggle" => {
            // Char-precise inside the runs — case is text, not formatting, so no run is
            // split. A selection transforms exactly its range; otherwise the caret's word
            // (the run text around the caret, bounded by whitespace).
            let kind = &op["change-case".len() + 1..];
            if let Some(a) = ranged {
                let (sp, sc, ep, ec) = selection_bounds(a, cursor);
                change_case_range(&mut body, sp, ep, sc, ec, kind);
            } else if let Some((ws, we)) = caret_word(&mut body, pidx, cursor.char_idx) {
                change_case_range(&mut body, pidx, pidx, ws, we, kind);
            } else {
                return Err("there is no word at the caret".to_string());
            }
        }
        "list-level-1" | "list-level-2" | "list-level-3" | "list-level-4" | "list-promote"
        | "list-demote" => {
            // The op signature carries only a name, so the level rides in it ("list-level-N",
            // 1-based like Word's gallery; the model's `ilvl` is 0-based). Promote / demote
            // step by one, saturating at 0..=8. Only list paragraphs move.
            let level = match op {
                "list-promote" | "list-demote" => None,
                _ => Some(
                    op["list-level-".len()..]
                        .parse::<u8>()
                        .map_err(|_| format!("Unknown structure op: {op}"))?
                        .saturating_sub(1),
                ),
            };
            let is_list = body_paragraphs_mut(&mut body, pidx, pidx)
                .next()
                .and_then(|p| p.properties.num_id)
                .is_some();
            if !is_list {
                return Err("the paragraph is not a list".to_string());
            }
            for para in body_paragraphs_mut(&mut body, first, last) {
                let cur = para.properties.ilvl.unwrap_or(0);
                para.properties.ilvl = Some(match (op, level) {
                    ("list-promote", _) => cur.saturating_sub(1),
                    ("list-demote", _) => cur.saturating_add(1).min(8),
                    (_, level) => level.unwrap_or(cur),
                });
            }
        }
        "insert-table" => {
            // Insert a 2x2 table after the cursor paragraph
            use wo_ooxml::model::{DocxTable, DocxTableCell, DocxTableProperties, DocxTableRow};
            let make_cell = || DocxTableCell {
                paragraphs: vec![DocxParagraph {
                    fields: Vec::new(),
                    style_id: None,
                    properties: DocxParagraphProperties::default(),
                    raw_flds: Vec::new(),
                    runs: vec![DocxRun::default()],
                    section_properties: None,
                    raw_ppr: None,
                }],
                column_span: 1,
                row_span: 1,
                width: None,
                shading: None,
                raw_tc_pr: None,
            };
            let rows = vec![
                DocxTableRow {
                    cells: vec![make_cell(), make_cell()],
                    height: None,
                    is_header: false,
                },
                DocxTableRow {
                    cells: vec![make_cell(), make_cell()],
                    height: None,
                    is_header: false,
                },
            ];
            let table = DocxTable {
                rows,
                properties: DocxTableProperties::default(),
                raw_tbl_pr: None,
                raw_tbl_grid: None,
            };
            let insert_at = (pidx + 1).min(body.blocks.len());
            body.blocks.insert(insert_at, DocxBlock::Table(table));
        }
        "insert-section-break" | "insert-continuous-section-break" => {
            let new_para = DocxParagraph {
                fields: Vec::new(),
                style_id: None,
                properties: DocxParagraphProperties {
                    page_break_before: true,
                    ..Default::default()
                },
                raw_flds: Vec::new(),
                runs: vec![DocxRun::default()],
                section_properties: None,
                raw_ppr: None,
            };
            let insert_at = (pidx + 1).min(body.blocks.len());
            body.blocks
                .insert(insert_at, DocxBlock::Paragraph(new_para));
        }
        "horizontal-rule" => {
            // Horizontal rule = paragraph with a bottom border rendered via
            // a paragraph of underscores fallback; use page_break_before-like
            // block with a border marker paragraph (renderer draws text only,
            // so we insert a full-width run of box-drawing chars).
            let rule_para = DocxParagraph {
                fields: Vec::new(),
                style_id: None,
                properties: DocxParagraphProperties::default(),
                raw_flds: Vec::new(),
                runs: vec![DocxRun {
                    text: "─".repeat(80),
                    ..Default::default()
                }],
                section_properties: None,
                raw_ppr: None,
            };
            let insert_at = (pidx + 1).min(body.blocks.len());
            body.blocks
                .insert(insert_at, DocxBlock::Paragraph(rule_para));
        }
        "page-break" => {
            let new_para = DocxParagraph {
                fields: Vec::new(),
                style_id: None,
                properties: DocxParagraphProperties {
                    page_break_before: true,
                    ..Default::default()
                },
                raw_flds: Vec::new(),
                runs: vec![DocxRun::default()],
                section_properties: None,
                raw_ppr: None,
            };
            let insert_at = (pidx + 1).min(body.blocks.len());
            body.blocks
                .insert(insert_at, DocxBlock::Paragraph(new_para));
        }
        "blockquote" => {
            if let Some(DocxBlock::Paragraph(para)) = body.blocks.get_mut(pidx) {
                // In OOXML, blockquote is a paragraph with: left indent (0.5 in),
                // spacing before/after, and optionally a left border.
                para.properties.indent_left = Some(720);
                para.properties.spacing_before = Some(120);
                para.properties.spacing_after = Some(120);
            }
        }
        "code-block" => {
            if let Some(DocxBlock::Paragraph(para)) = body.blocks.get_mut(pidx) {
                // codeBlock = paragraph with monospace font + light background
                for run in &mut para.runs {
                    run.font = Some("Consolas".to_string());
                    run.highlight = Some("#F5F5F5".to_string());
                }
                para.properties.spacing_before = Some(80);
                para.properties.spacing_after = Some(80);
            }
        }
        "insert-hyperlink" => insert_hyperlink(doc_handle, &mut body, ranged, cursor, value)?,
        "remove-hyperlink" => remove_hyperlink(doc_handle, &mut body, ranged, cursor)?,
        "insert-bookmark" => insert_bookmark(&mut body, ranged, cursor, value)?,
        "remove-bookmark" => remove_bookmark(&mut body, value)?,
        "set-text-direction-ltr" => {
            if let Some(DocxBlock::Paragraph(para)) = body.blocks.get_mut(pidx) {
                para.properties.bidi = false;
            }
        }
        "set-text-direction-rtl" => {
            if let Some(DocxBlock::Paragraph(para)) = body.blocks.get_mut(pidx) {
                para.properties.bidi = true;
            }
        }
        _ if ops::handles(op) => ops::dispatch(
            op,
            value,
            &mut ops::OpCtx {
                doc_handle,
                body: &mut body,
                cursor,
                ranged,
            },
        )?,
        _ => {
            return Err(format!("Unknown structure op: {}", op));
        }
    }

    store_body(doc_handle, body)?;
    // A ranged apply consumed the selection, exactly like a ranged character format — except
    // the two LINK ops, which are range-scoped like run formatting and leave the selection
    // on the (un)linked text: Word keeps the hyperlink selected, so Edit Hyperlink reopens
    // prefilled (the Link dialog's edit mode). And except the plugins family's lifecycle ops
    // (plugin-open/-toggle/-enable/-disable — they record/flip registry flags, they touch no
    // text): the panel a `plugin-open` opens acts on the selection the user brought — the
    // translator translates it, the thesaurus looks its word up — so opening a plugin panel
    // must not silently swallow it (X5-WIRE: the AI plugins read `selected_text` at run time).
    if ranged.is_some()
        && !matches!(op, "insert-hyperlink" | "remove-hyperlink")
        && !op.starts_with("plugin-")
    {
        clear_anchor(doc_handle);
    }
    layout_document_and_return_json(doc_handle, page_size, orientation, margin_pt)
}

/// Body paragraphs `first..=last`, by block index — the index `cursor.para` means while the
/// document has no tables.
/// `text` with its case changed — `kind` is one of the `change-case-*` suffixes. The first
/// letter rule (title, sentence) applies at the START of `text`, so callers pass exactly the
/// chars that should change.
pub(crate) fn change_case(text: &str, kind: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at_word_start = true;
    for ch in text.chars() {
        match kind {
            "upper" => out.extend(ch.to_uppercase()),
            "lower" => out.extend(ch.to_lowercase()),
            "toggle" => {
                if ch.is_uppercase() {
                    out.extend(ch.to_lowercase())
                } else {
                    out.extend(ch.to_uppercase())
                }
            }
            "title" => {
                if ch.is_whitespace() {
                    out.push(ch);
                    at_word_start = true;
                } else if at_word_start {
                    out.extend(ch.to_uppercase());
                    at_word_start = false;
                } else {
                    out.extend(ch.to_lowercase());
                    // Word's rule: a word also starts after a hyphen or any other symbol.
                    at_word_start = !ch.is_alphanumeric();
                }
            }
            "sentence" => {
                if ch.is_whitespace() && out.is_empty() {
                    out.push(ch);
                } else if at_word_start {
                    out.extend(ch.to_uppercase());
                    at_word_start = false;
                } else {
                    out.extend(ch.to_lowercase());
                }
            }
            _ => out.push(ch),
        }
    }
    out
}

/// One link's target and extras — the widened `insert-hyperlink` value. A plain string is
/// still an address (the old contract); the JSON form carries `{"address"?, "anchor"?,
/// "display"?, "tooltip"?}` — an address XOR a bookmark anchor (external vs place in
/// document), an optional ScreenTip, and an optional display text that replaces the linked
/// text.
#[derive(Debug, Default, Clone)]
struct LinkSpec {
    address: Option<String>,
    anchor: Option<String>,
    display: Option<String>,
    tooltip: Option<String>,
}

impl LinkSpec {
    /// Parse the op value. Empty strings mean absent — the dialog sends what its fields
    /// carry and an emptied target is the caller's explicit remove.
    fn parse(value: &str) -> Result<Self, String> {
        let t = value.trim();
        if !t.starts_with('{') {
            return Ok(Self {
                address: (!t.is_empty()).then(|| t.to_string()),
                ..Default::default()
            });
        }
        let v: serde_json::Value =
            serde_json::from_str(t).map_err(|_| "the link value is not valid JSON".to_string())?;
        let field = |k: &str| {
            v.get(k)
                .and_then(|x| x.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        };
        Ok(Self {
            address: field("address"),
            anchor: field("anchor"),
            display: field("display"),
            tooltip: field("tooltip"),
        })
    }
}

/// Mark the selected chars as a hyperlink — runs split at the selection edges, like run
/// formatting — and keep the relationship in `body.hyperlink_rels` (one per target). The
/// selection must be real: a bare caret has nothing to link. A plain-string value is the
/// old external-address contract; the JSON form adds internal anchors (bookmark targets),
/// a ScreenTip and a display text. Runs in the range take `hyperlink_rid` (external) or
/// `hyperlink_anchor` (internal) plus `hyperlink_tooltip`.
pub(crate) fn insert_hyperlink(
    doc_handle: u32,
    body: &mut DocxBody,
    ranged: Option<CursorPos>,
    cursor: CursorPos,
    value: &str,
) -> Result<(), String> {
    let Some(anchor_pos) = ranged else {
        return Err("select the text to link first".to_string());
    };
    let spec = LinkSpec::parse(value)?;
    if spec.address.is_none() && spec.anchor.is_none() {
        return Err("the link needs an address".to_string());
    }
    if spec.address.is_some() && spec.anchor.is_some() {
        return Err("a link goes to an address or a place in the document, not both".to_string());
    }
    // EXTERNAL: one relationship per target, deduped by target.
    let rid = match spec.address.as_deref() {
        None => None,
        Some(url) => match body.hyperlink_rels.iter().find(|r| r.target == url) {
            Some(rel) => Some(rel.id.clone()),
            None => {
                let id = format!("rId{}", next_rel_id(doc_handle, body));
                body.hyperlink_rels.push(Relationship {
                    id: id.clone(),
                    rel_type:
                        "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink"
                            .to_string(),
                    target: url.to_string(),
                    target_mode: Some("External".to_string()),
                });
                Some(id)
            }
        },
    };
    let (sp, sc, ep, ec) = selection_bounds(anchor_pos, cursor);
    let flat = flat_paragraphs(body);
    let last = ep.min(flat.len().saturating_sub(1));
    for (pi, path) in flat.iter().enumerate().take(last + 1).skip(sp) {
        let Some(para) = paragraph_at_mut(body, *path) else {
            continue;
        };
        let (rs, re) = (
            if pi == sp { sc } else { 0 },
            if pi == ep { ec } else { usize::MAX },
        );
        if rs > 0 {
            split_run_at(para, rs, false);
        }
        if re < usize::MAX {
            split_run_at(para, re, false);
        }
        let mut pos = 0usize;
        for run in para.runs.iter_mut() {
            let len = run.text.chars().count();
            if pos < re && pos + len > rs {
                run.hyperlink_rid = rid.clone();
                run.hyperlink_anchor = spec.anchor.clone();
                run.hyperlink_tooltip = spec.tooltip.clone();
            }
            pos += len;
        }
    }
    // The display text: when the caller carries one that differs from the linked text, the
    // first linked run takes it and the others go — they carried only the selection.
    if let Some(display) = spec.display.as_deref() {
        rewrite_link_display(body, sp, sc, ep, ec, display);
    }
    Ok(())
}

/// Replace the linked range's text with `display` (the dialog's Display field): the first
/// linked run takes the text, later linked runs are dropped unless they carry a marker
/// (bookmarks, fields, … survive with their text cleared).
fn rewrite_link_display(
    body: &mut DocxBody,
    sp: usize,
    sc: usize,
    ep: usize,
    ec: usize,
    display: &str,
) {
    let flat = flat_paragraphs(body);
    let last = ep.min(flat.len().saturating_sub(1));
    let mut placed = false;
    for (pi, path) in flat.iter().enumerate().take(last + 1).skip(sp) {
        let Some(para) = paragraph_at_mut(body, *path) else {
            continue;
        };
        let (rs, re) = (
            if pi == sp { sc } else { 0 },
            if pi == ep { ec } else { usize::MAX },
        );
        let mut pos = 0usize;
        let mut linked: Vec<usize> = Vec::new();
        let mut text = String::new();
        for (ri, run) in para.runs.iter().enumerate() {
            let len = run.text.chars().count();
            if pos < re && pos + len > rs {
                linked.push(ri);
                text.push_str(&run.text);
            }
            pos += len;
        }
        if text == display {
            continue; // nothing to rewrite
        }
        let mut dropped: Vec<usize> = Vec::new();
        for (k, ri) in linked.iter().enumerate() {
            if k == 0 {
                para.runs[*ri].text = display.to_string();
            } else if run_carries_marker(&para.runs[*ri]) {
                para.runs[*ri].text.clear();
            } else {
                dropped.push(*ri);
            }
        }
        if !dropped.is_empty() {
            let mut keep = Vec::with_capacity(para.runs.len() - dropped.len());
            for (ri, run) in para.runs.drain(..).enumerate() {
                if !dropped.contains(&ri) {
                    keep.push(run);
                }
            }
            para.runs = keep;
        }
        placed = true;
    }
    let _ = placed;
}

/// Does this run carry anything but text and formatting? Markers (bookmarks, fields,
/// comments, revisions, drawings, math, content controls) must survive a display rewrite.
fn run_carries_marker(run: &DocxRun) -> bool {
    run.drawing.is_some()
        || run.image_rid.is_some()
        || run.footnote_rid.is_some()
        || run.comment_anchor.is_some()
        || run.field.is_some()
        || run.bookmark.is_some()
        || run.sdt.is_some()
        || run.revision.is_some()
        || run.pict.is_some()
        || run.math.is_some()
}

/// Clear the link off the selected runs (rid, anchor and ScreenTip) and drop the
/// relationship when no run references it any more. The selection must be real.
pub(crate) fn remove_hyperlink(
    doc_handle: u32,
    body: &mut DocxBody,
    ranged: Option<CursorPos>,
    cursor: CursorPos,
) -> Result<(), String> {
    let Some(anchor_pos) = ranged else {
        return Err("select the linked text to remove its link".to_string());
    };
    let _ = doc_handle;
    let (sp, sc, ep, ec) = selection_bounds(anchor_pos, cursor);
    let flat = flat_paragraphs(body);
    let last = ep.min(flat.len().saturating_sub(1));
    for (pi, path) in flat.iter().enumerate().take(last + 1).skip(sp) {
        let Some(para) = paragraph_at_mut(body, *path) else {
            continue;
        };
        let (rs, re) = (
            if pi == sp { sc } else { 0 },
            if pi == ep { ec } else { usize::MAX },
        );
        if rs > 0 {
            split_run_at(para, rs, false);
        }
        if re < usize::MAX {
            split_run_at(para, re, false);
        }
        let mut pos = 0usize;
        for run in para.runs.iter_mut() {
            let len = run.text.chars().count();
            if pos < re && pos + len > rs {
                run.hyperlink_rid = None;
                run.hyperlink_anchor = None;
                run.hyperlink_tooltip = None;
            }
            pos += len;
        }
    }
    // A relationship no run references any more goes with the link.
    let referenced: std::collections::HashSet<String> = flat_paragraphs(body)
        .iter()
        .filter_map(|path| paragraph_at(body, *path))
        .flat_map(|para| para.runs.iter().filter_map(|r| r.hyperlink_rid.clone()))
        .collect();
    body.hyperlink_rels.retain(|r| referenced.contains(&r.id));
    Ok(())
}

/// The next free `rIdN` for a new relationship: one past the highest number anywhere — the
/// relationships the model keeps (links, images) and the original package's own rels part
/// (styles, settings, …), which the model does not keep.
pub(crate) fn next_rel_id(doc_handle: u32, body: &DocxBody) -> u32 {
    let num = |id: &str| {
        id.strip_prefix("rId")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0)
    };
    let mut max = body
        .hyperlink_rels
        .iter()
        .chain(&body.image_rels)
        .map(|r| num(&r.id))
        .max()
        .unwrap_or(0);
    let original = DOC_STORE
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap()
        .get(&doc_handle)
        .cloned();
    if let Some(bytes) = original {
        if let Ok(mut archive) = zip::ZipArchive::new(Cursor::new(bytes)) {
            if let Ok(mut rels) = archive.by_name("word/_rels/document.xml.rels") {
                let mut xml = String::new();
                if rels.read_to_string(&mut xml).is_ok() {
                    for (i, _) in xml.match_indices("Id=\"rId") {
                        let digits: String = xml[i + 7..]
                            .chars()
                            .take_while(char::is_ascii_digit)
                            .collect();
                        max = max.max(digits.parse().unwrap_or(0));
                    }
                }
            }
        }
    }
    max + 1
}

/// A bookmark named `value` spanning the selection (a point at a bare caret): marker runs at
/// the range boundaries — a run splits where a boundary falls inside it — plus the catalogue
/// entry. Word's name rules: a letter first, no spaces, at most 40 chars, unique per document.
pub(crate) fn insert_bookmark(
    body: &mut DocxBody,
    ranged: Option<CursorPos>,
    cursor: CursorPos,
    value: &str,
) -> Result<(), String> {
    let name = value.trim();
    if name.is_empty() {
        return Err("the bookmark needs a name".to_string());
    }
    if !name.chars().next().is_some_and(|c| c.is_alphabetic())
        || name.chars().any(|c| c.is_whitespace())
        || name.chars().count() > 40
    {
        return Err(
            "a bookmark name starts with a letter, has no spaces and at most 40 chars".to_string(),
        );
    }
    if body
        .bookmarks
        .iter()
        .any(|b| b.name.as_deref() == Some(name))
    {
        return Err(format!("a bookmark named `{name}` already exists"));
    }
    let id = (body
        .bookmarks
        .iter()
        .filter_map(|b| b.id.parse::<u32>().ok())
        .max()
        .unwrap_or(0)
        + 1)
    .to_string();
    let (sp, sc, ep, ec) = ranged.map(|a| selection_bounds(a, cursor)).unwrap_or((
        cursor.para,
        cursor.char_idx,
        cursor.para,
        cursor.char_idx,
    ));
    let flat = flat_paragraphs(body);
    // Start first: a point bookmark then reads start-before-end wherever the caret sits.
    insert_marker(
        body,
        &flat,
        sp,
        sc,
        BookmarkMarker::Start(DocxBookmark {
            id: id.clone(),
            name: Some(name.to_string()),
        }),
    );
    insert_marker(body, &flat, ep, ec, BookmarkMarker::End(id.clone()));
    body.bookmarks.push(DocxBookmark {
        id,
        name: Some(name.to_string()),
    });
    Ok(())
}

/// Drop the bookmark named `value`: its marker runs (Start/End, id-matched — the runs are
/// empty, so removal leaves the text intact) and its catalogue entry. An unknown name is an
/// honest Err. Save + reopen sees no trace of it (the serializer writes only live markers).
pub(crate) fn remove_bookmark(body: &mut DocxBody, value: &str) -> Result<(), String> {
    let name = value.trim();
    let Some(id) = body
        .bookmarks
        .iter()
        .find(|b| b.name.as_deref() == Some(name))
        .map(|b| b.id.clone())
    else {
        return Err(format!("there is no bookmark named `{name}`"));
    };
    let is_marker = |r: &DocxRun| {
        matches!(&r.bookmark, Some(BookmarkMarker::Start(b)) if b.id == id)
            || matches!(&r.bookmark, Some(BookmarkMarker::End(e)) if *e == id)
    };
    for path in flat_paragraphs(body) {
        if let Some(para) = paragraph_at_mut(body, path) {
            para.runs.retain(|r| !is_marker(r));
        }
    }
    body.bookmarks.retain(|b| b.id != id);
    Ok(())
}

/// Put `marker` into flat paragraph `pi` at char offset `off`, splitting the run that holds
/// the offset inside it (OOXML markers live between runs).
pub(crate) fn insert_marker(
    body: &mut DocxBody,
    flat: &[BlockPath],
    pi: usize,
    off: usize,
    marker: BookmarkMarker,
) {
    let Some(para) = flat.get(pi).and_then(|p| paragraph_at_mut(body, *p)) else {
        return;
    };
    let i = split_run_at(para, off, matches!(marker, BookmarkMarker::End(_)));
    para.runs.insert(
        i,
        DocxRun {
            bookmark: Some(marker),
            ..Default::default()
        },
    );
}

/// The run index where char offset `off` of the paragraph sits — splitting the run that holds
/// it inside (a boundary mid-run needs two runs). Marker runs have no text, so an offset never
/// falls inside one; a `past_markers` boundary (a bookmark's end) lands after the zero-width
/// runs already at the offset, past the end the index is the run count.
pub(crate) fn split_run_at(para: &mut DocxParagraph, off: usize, past_markers: bool) -> usize {
    let mut pos = 0usize;
    let mut split = None;
    for (i, run) in para.runs.iter_mut().enumerate() {
        let len = run.text.chars().count();
        if off == pos && !(past_markers && len == 0) {
            return i;
        }
        if off < pos + len {
            let byte = run
                .text
                .char_indices()
                .nth(off - pos)
                .map_or(run.text.len(), |(b, _)| b);
            let mut tail = run.clone();
            tail.text = run.text.split_off(byte);
            split = Some((i + 1, tail));
            break;
        }
        pos += len;
    }
    match split {
        Some((i, tail)) => {
            para.runs.insert(i, tail);
            i
        }
        None => para.runs.len(),
    }
}

/// The document's model (`DocxBody`) as JSON — the gates' model truth for comments, revisions,
/// fields, headers, footnotes … without one probe per feature (`window.woProbe("model")`).
#[wasm_bindgen]
pub fn dump_model(doc_handle: u32) -> Result<String, String> {
    let body = extract_body(doc_handle)?;
    let mut v = serde_json::to_value(&body).map_err(|e| e.to_string())?;
    // The document theme (crate::theme) rides the dump as an additive `theme` key — the
    // body's own keys are untouched, so existing readers keep working.
    if let serde_json::Value::Object(map) = &mut v {
        map.insert("theme".into(), theme::theme_json(doc_handle));
    }
    serde_json::to_string(&v).map_err(|e| e.to_string())
}

/// The document's bookmarks as JSON — one object per catalogue entry in catalogue order:
/// `{"id":"1","name":"bm1","para":0,"offset":4,"hidden":false}`. `para`/`offset` place the
/// bookmark's START marker in the caret's unit (flat paragraph index + char offset — where
/// "Go to" lands and the key the dialog's position sort orders by); `hidden` is Word's rule —
/// names starting with `_` (`_Toc…`, `_GoBack`) are the machinery's own bookmarks, which the
/// Bookmarks dialog hides until "Hidden bookmarks" is ticked.
#[wasm_bindgen]
pub fn get_bookmarks(doc_handle: u32) -> Result<String, String> {
    let body = extract_body(doc_handle)?;
    let flat = flat_paragraphs(&body);
    let list: Vec<BookmarkJson> = body
        .bookmarks
        .iter()
        .map(|b| {
            let (para, offset) = bookmark_start_pos(&body, &flat, &b.id);
            BookmarkJson {
                id: b.id.as_str(),
                name: b.name.as_deref(),
                para,
                offset,
                hidden: b
                    .name
                    .as_deref()
                    .map(|n| n.starts_with('_'))
                    .unwrap_or(false),
            }
        })
        .collect();
    serde_json::to_string(&list).map_err(|e| e.to_string())
}

/// One `get_bookmarks` entry (serde keeps the declaration order — the probe pins the shape).
#[derive(Serialize)]
struct BookmarkJson<'a> {
    id: &'a str,
    name: Option<&'a str>,
    para: usize,
    offset: usize,
    hidden: bool,
}

/// Where the bookmark's START marker sits: (flat paragraph index, char offset into that
/// paragraph). A catalogue entry with no marker left in the model (a corrupt document) reads
/// as paragraph 0 — the dialog still lists and removes it by name.
fn bookmark_start_pos(body: &DocxBody, flat: &[BlockPath], id: &str) -> (usize, usize) {
    for (para, path) in flat.iter().enumerate() {
        let Some(p) = paragraph_at(body, *path) else {
            continue;
        };
        let mut offset = 0usize;
        for run in &p.runs {
            if matches!(&run.bookmark, Some(BookmarkMarker::Start(b)) if b.id == id) {
                return (para, offset);
            }
            offset += run.text.chars().count();
        }
    }
    (0, 0)
}

/// The bookmark's range as the caret's unit — `(start para, start offset, end para, end
/// offset)` from the marker runs. An unknown name is an honest Err; markers the model lost
/// with (the same corrupt-document case) make the range the catalogue position can still
/// answer for — the START scan above — so a missing END collapses the range onto its start.
fn bookmark_range(body: &DocxBody, name: &str) -> Result<(usize, usize, usize, usize), String> {
    let name = name.trim();
    let Some(id) = body
        .bookmarks
        .iter()
        .find(|b| b.name.as_deref() == Some(name))
        .map(|b| b.id.clone())
    else {
        return Err(format!("there is no bookmark named `{name}`"));
    };
    let flat = flat_paragraphs(body);
    let mut start = None;
    let mut end = None;
    for (para, path) in flat.iter().enumerate() {
        let Some(p) = paragraph_at(body, *path) else {
            continue;
        };
        let mut offset = 0usize;
        for run in &p.runs {
            match &run.bookmark {
                Some(BookmarkMarker::Start(b)) if b.id == id => {
                    start = start.or(Some((para, offset)))
                }
                Some(BookmarkMarker::End(e)) if *e == id => end = end.or(Some((para, offset))),
                _ => {}
            }
            offset += run.text.chars().count();
        }
    }
    let Some((sp, sc)) = start else {
        return Err(format!("the bookmark `{name}` has no start marker"));
    };
    let (ep, ec) = end.unwrap_or((sp, sc));
    Ok((sp, sc, ep, ec))
}

/// Put the selection ON the bookmark named `name` — anchor at its start marker, caret at its
/// end marker (the whole range selected, [`select_range`]'s shape; a point bookmark collapses
/// the caret onto the marker) — and re-layout: the Bookmarks dialog's "Go to". The layout is
/// the same call the find dialog's Next/Previous jump scrolls from.
#[wasm_bindgen]
pub fn goto_bookmark(
    doc_handle: u32,
    name: &str,
    page_size: &str,
    orientation: &str,
    margin_pt: f32,
) -> Result<String, String> {
    let body = extract_body(doc_handle)?;
    let (sp, sc, ep, ec) = bookmark_range(&body, name)?;
    let cursor = get_cursor(doc_handle);
    set_anchor(
        doc_handle,
        CursorPos {
            page: 0,
            para: sp,
            line: 0,
            char_idx: sc,
            x: 0.0,
            y: 0.0,
        },
    );
    set_cursor(
        doc_handle,
        CursorPos {
            para: ep,
            char_idx: ec,
            ..cursor
        },
    );
    layout_document_and_return_json(doc_handle, page_size, orientation, margin_pt)
}

/// The hyperlink under the current selection — the Link dialog's read side (prefill and
/// edit mode). One JSON object: `{"kind":"external"|"anchor"|"none", "address"?, "anchor"?,
/// "display"?, "tooltip"?}`. The linked range's runs carry the model's fields; `display` is
/// the linked text (OO's "Selected text fragment").
#[wasm_bindgen]
pub fn get_selection_link(doc_handle: u32) -> Result<String, String> {
    let body = extract_body(doc_handle)?;
    let cursor = get_cursor(doc_handle);
    let Some(anchor_pos) =
        get_anchor(doc_handle).filter(|a| (a.para, a.char_idx) != (cursor.para, cursor.char_idx))
    else {
        return Ok(r#"{"kind":"none"}"#.to_string());
    };
    let (sp, sc, ep, ec) = selection_bounds(anchor_pos, cursor);
    let flat = flat_paragraphs(&body);
    let last = ep.min(flat.len().saturating_sub(1));
    let mut rid: Option<String> = None;
    let mut anchor_name: Option<String> = None;
    let mut tooltip: Option<String> = None;
    let mut display = String::new();
    for (pi, path) in flat.iter().enumerate().take(last + 1).skip(sp) {
        let Some(para) = paragraph_at(&body, *path) else {
            continue;
        };
        let (rs, re) = (
            if pi == sp { sc } else { 0 },
            if pi == ep { ec } else { usize::MAX },
        );
        let mut pos = 0usize;
        for run in &para.runs {
            let len = run.text.chars().count();
            if pos < re && pos + len > rs {
                if rid.is_none() {
                    rid = run.hyperlink_rid.clone();
                }
                if anchor_name.is_none() {
                    anchor_name = run.hyperlink_anchor.clone();
                }
                if tooltip.is_none() {
                    tooltip = run.hyperlink_tooltip.clone();
                }
                // The run may extend past the selection (runs only split when a link is
                // APPLIED) — the display is the selected slice of it.
                let (s, e) = (rs.max(pos), re.min(pos + len));
                display.extend(run.text.chars().skip(s - pos).take(e - s));
            }
            pos += len;
        }
    }
    let address = rid
        .as_deref()
        .and_then(|id| body.hyperlink_rels.iter().find(|r| r.id == id))
        .map(|r| r.target.clone());
    let kind = if rid.is_some() {
        "external"
    } else if anchor_name.is_some() {
        "anchor"
    } else {
        "none"
    };
    let mut out = serde_json::Map::new();
    out.insert("kind".into(), serde_json::json!(kind));
    if let Some(a) = address {
        out.insert("address".into(), serde_json::json!(a));
    }
    if let Some(a) = anchor_name {
        out.insert("anchor".into(), serde_json::json!(a));
    }
    out.insert("display".into(), serde_json::json!(display));
    if let Some(t) = tooltip {
        out.insert("tooltip".into(), serde_json::json!(t));
    }
    Ok(serde_json::Value::Object(out).to_string())
}

/// Change the case of chars `[start_char, end_char)` of paragraph `first` and up to the end
/// of `last` (the same range convention as `format_runs_in_range`), run by run, splitting
/// nothing: a run keeps its formatting, only its chars change case.
fn change_case_range(
    body: &mut DocxBody,
    first: usize,
    last: usize,
    start_char: usize,
    end_char: usize,
    kind: &str,
) {
    for pi in first..=last {
        let Some(para) = body_paragraphs_mut(body, pi, pi).next() else {
            continue;
        };
        let (rs, re) = (
            if pi == first { start_char } else { 0 },
            if pi == last { end_char } else { usize::MAX },
        );
        let mut pos = 0usize;
        for run in para.runs.iter_mut() {
            let len = run.text.chars().count();
            let (s, e) = (rs.max(pos), re.min(pos + len));
            if s < e {
                let mut out = String::with_capacity(run.text.len());
                let mut region = String::new();
                let mut in_region = false;
                for (i, ch) in run.text.chars().enumerate() {
                    let within = i + pos >= s && i + pos < e;
                    if within {
                        region.push(ch);
                    } else {
                        if in_region {
                            out.push_str(&change_case(&region, kind));
                            region.clear();
                        }
                        out.push(ch);
                    }
                    in_region = within;
                }
                if in_region {
                    out.push_str(&change_case(&region, kind));
                }
                run.text = out;
            }
            pos += len;
        }
    }
}

/// The word around the caret in flat paragraph `pidx`: `[start, end)` char bounds of the
/// whitespace-bounded run of non-space chars that holds the caret — or the one just LEFT of
/// the caret when it sits at a word end (end of text, or before a space). `None` when there is
/// no such word.
pub(crate) fn caret_word(
    body: &mut DocxBody,
    pidx: usize,
    char_idx: usize,
) -> Option<(usize, usize)> {
    let para = body_paragraphs_mut(body, pidx, pidx).next()?;
    let chars: Vec<char> = para.runs.iter().flat_map(|r| r.text.chars()).collect();
    let mut s = char_idx.min(chars.len());
    if s == chars.len() || chars[s].is_whitespace() {
        s = s.saturating_sub(1);
    }
    if chars.is_empty() || chars[s].is_whitespace() {
        return None;
    }
    while s > 0 && !chars[s - 1].is_whitespace() {
        s -= 1;
    }
    let mut e = s;
    while e < chars.len() && !chars[e].is_whitespace() {
        e += 1;
    }
    Some((s, e))
}

pub(crate) fn body_paragraphs_mut(
    body: &mut DocxBody,
    first: usize,
    last: usize,
) -> impl Iterator<Item = &mut DocxParagraph> + '_ {
    body.blocks
        .iter_mut()
        .enumerate()
        .filter(move |(i, _)| (first..=last).contains(i))
        .filter_map(|(_, b)| match b {
            DocxBlock::Paragraph(p) => Some(p),
            _ => None,
        })
}

///
/// For the stub model (`fmt = "stub"`), `bytes` must be a JSON array
/// of paragraph strings: `"[\"Hello\", \"World\"]"`.
///
/// Future engines will accept their own formats ("docx", "xlsx", …).
#[wasm_bindgen]
pub fn create_model(bytes: &[u8], fmt: &str) -> Result<u32, String> {
    if bytes.is_empty() {
        return Err("Model bytes are empty".to_string());
    }
    match fmt {
        "stub" => {
            let paragraphs: Vec<String> = serde_json::from_slice(bytes)
                .map_err(|e| format!("Invalid stub model JSON: {}", e))?;
            let model = stub_model::StubModel::new(paragraphs);
            let handle = stub_model::next_stub_handle();
            let store = stub_model::STUB_MODEL_STORE.get_or_init(|| Mutex::new(HashMap::new()));
            let mut store = store.lock().unwrap();
            store.insert(handle, model);
            Ok(handle)
        }
        "pdf" => create_pdf_model(bytes),
        "docx" => create_docx_model(bytes),
        "odt" => create_odt_model(bytes),
        "pptx" => create_pptx_model(bytes),
        "xlsx" => create_xlsx_model(bytes),
        other => Err(format!(
            "Unsupported format: '{}'. Supported: 'stub', 'pdf', 'docx', 'odt', 'pptx', 'xlsx'.",
            other
        )),
    }
}

/// Create a DOCX model from bytes (§2.3 convention).
/// Parses the DOCX using wo-ooxml and stores the full OoxmlDocument.
fn create_docx_model(bytes: &[u8]) -> Result<u32, String> {
    let parser = OoxmlParser::new();
    let ooxml = parser
        .parse(bytes)
        .map_err(|e| format!("Failed to parse DOCX: {}", e))?;

    let handle = next_doc_handle();

    // Store the raw bytes
    let raw_store = DOC_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut raw_store = raw_store.lock().unwrap();
    raw_store.insert(handle, bytes.to_vec());

    // Store the parsed OoxmlDocument (for compatibility with existing code)
    let model_store = DOC_MODEL_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut model_store = model_store.lock().unwrap();
    model_store.insert(handle, ooxml);

    Ok(handle)
}

/// Apply a [`ModelOp`] (JSON) to the model identified by `handle`.
///
/// Deserializes the JSON string into a [`wo_common::op::ModelOp`],
/// applies it via [`EditableModel::apply`](wo_common::op::EditableModel::apply),
/// and stores the result back.
///
/// For DOCX models, uses the extract_body/store_body pattern (§4).
#[wasm_bindgen]
pub fn apply_op(handle: u32, op_json: &str) -> Result<(), String> {
    apply_op_ordered(handle, op_json, false)
}

/// [`apply_op`] with the remote-op caret rule (#coa-same-position-diverges): the DOCX
/// caret moves with the applied text — an insert before it pushes it right, a delete
/// subtracts the characters it covered — so the next local keystroke still ships a path
/// naming the same logical spot. The `==` case is the merge comparator's call
/// (`caret_after_remote`: the local user's next op merges after the applied op). The
/// plain [`apply_op`] keeps the neutral rule (no shift on `==`) — every non-coedit
/// caller and every existing test is unaffected.
#[wasm_bindgen]
pub fn apply_op_ordered(
    handle: u32,
    op_json: &str,
    caret_after_remote: bool,
) -> Result<(), String> {
    // Remote ops mutate the body outside the local history stream: stale
    // undo snapshots would resurrect pre-collab text. Invalidate undo/redo
    // and any active selection for this document before applying.
    if let Some(hist) = HISTORY_STORE.get() {
        if let Ok(mut hist) = hist.lock() {
            if let Some(h) = hist.get_mut(&handle) {
                h.undo.clear();
                h.redo.clear();
            }
        }
    }
    if let Some(sel) = SELECTION_STORE.get() {
        if let Ok(mut sel) = sel.lock() {
            sel.remove(&handle);
        }
    }
    if op_json.is_empty() {
        return Err("op_json is empty".to_string());
    }
    // RUSTSEC-2026-0650 containment: op_json arrives over the JS/collab
    // boundary — untrusted. Parse through wo-common's size+depth gate so a
    // pathological payload is rejected before serde_json runs.
    let op: wo_common::op::ModelOp = wo_common::bounded_json::parse_str(op_json)
        .map_err(|e| format!("Invalid op JSON: {}", e))?;

    // Try stub model first
    {
        let store = stub_model::STUB_MODEL_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        let mut store = store.lock().unwrap();
        if let Some(model) = store.get_mut(&handle) {
            return model.apply(&op).map_err(|e| e.to_string());
        }
    }

    // Try DOCX model (§2.3) - use extract_body/store_body pattern
    {
        // Check if this is a DOCX document handle
        // We check DOC_MODEL_STORE which contains OoxmlDocument with optional docx_body
        let model_store = DOC_MODEL_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        let is_docx = model_store.lock().unwrap().contains_key(&handle);
        if is_docx {
            // Extract body, wrap in EditableDocxBody, apply, convert back, store
            // (extract_body/store_body re-lock DOC_MODEL_STORE, so the guard above
            // must be dropped first — recursive lock panics on wasm32)
            let body = extract_body(handle)?;
            let mut editable = EditableDocxBody::from(body);
            editable.apply(&op).map_err(|e| e.to_string())?;
            let modified_body: DocxBody = editable.into();
            store_body(handle, modified_body)?;
            move_cursor_for_remote_op(handle, &op, caret_after_remote);
            return Ok(());
        }
    }

    // Try PPTX model (§2.3, SL-6) - use extract/store pattern
    {
        let store = PPTX_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        let is_pptx = store.lock().unwrap().contains_key(&handle);
        if is_pptx {
            // Extract presentation, wrap in EditablePptxPresentation, apply, convert back, store
            // (extract_pptx_pres/store_pptx_pres re-lock PPTX_STORE — guard must be
            // dropped first, same as the DOCX branch above)
            let pres = extract_pptx_pres(handle)?;
            let mut editable = EditablePptxPresentation::from(pres);
            editable.apply(&op).map_err(|e| e.to_string())?;
            let modified_pres: PptxPresentation = editable.into();
            store_pptx_pres(handle, modified_pres)?;
            return Ok(());
        }
    }

    // Try XLSX / spreadsheet model (SS-7) — EditableXlsxWorkbook implements EditableModel
    {
        let store = XLSX_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        let mut store = store.lock().unwrap();
        if let Some(editable_wb) = store.get_mut(&handle) {
            editable_wb.apply(&op).map_err(|e| e.to_string())?;
            return Ok(());
        }
    }

    // Try PDF model - for now, PDF doesn't support operations, return error
    {
        let store = PDF_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        let store = store.lock().unwrap();
        if store.contains_key(&handle) {
            return Err(format!(
                "PDF model does not support operations yet: {}",
                op_json
            ));
        }
    }

    Err(format!("Model handle {} not found", handle))
}

/// Move the document caret for an APPLIED remote text op (#coa-same-position-diverges):
/// an insert at/before the caret pushes it right by the inserted length, a delete
/// subtracts the characters it covered and clamps a caret inside the deleted span to
/// the deletion point. A caret that was never set stays unset (a document nobody has
/// clicked or typed into has no caret to move). Table-cell text paths are skipped — the
/// flat caret does not carry cell coordinates. The `==` insert case is the merge
/// comparator's call: the remote text sits at the caret exactly when the local user's
/// NEXT op merges after the remote one, and then the caret (the next keystroke's path)
/// follows the remote text so both sites' next ops ship consistent positions.
fn move_cursor_for_remote_op(handle: u32, op: &wo_common::op::ModelOp, caret_after_remote: bool) {
    let (op_para, at_char, ins_len, del_hi) = match op {
        wo_common::op::ModelOp::Insert {
            at: wo_common::path::Path::Text { para, char, .. },
            content,
        } => (
            Some(*para),
            Some(*char),
            content.chars().count(),
            None::<usize>,
        ),
        wo_common::op::ModelOp::Insert { .. } => return,
        wo_common::op::ModelOp::Delete { range } => {
            let (start, end) = (&range.start, &range.end);
            let (sp, sc) = match start {
                wo_common::path::Path::Text { para, char, .. } => (*para, *char),
                _ => return,
            };
            let (ep, ec) = match end {
                wo_common::path::Path::Text { para, char, .. } => (*para, *char),
                _ => return,
            };
            if sp != ep {
                // Cross-paragraph deletes are refused at the op mapper, not applied.
                return;
            }
            (Some(sp), Some(sc), 0, Some(ec.max(sc)))
        }
        _ => return,
    };
    let Some(para) = op_para else { return };
    let store = CURSOR_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut store = store.lock().unwrap();
    let Some(cursor) = store.get_mut(&handle) else {
        return; // no caret yet — nothing to move
    };
    if cursor.para != para {
        return;
    }
    match (at_char, del_hi) {
        (Some(at), _) if ins_len > 0 => {
            if at < cursor.char_idx || (at == cursor.char_idx && caret_after_remote) {
                cursor.char_idx += ins_len;
            }
        }
        (_, Some(hi)) => {
            let removed_before = hi.min(cursor.char_idx).saturating_sub(at_char.unwrap_or(0));
            cursor.char_idx = cursor.char_idx.saturating_sub(removed_before);
        }
        _ => {}
    }
}

/// Serialize the model back to bytes.
///
/// For the stub model, returns a JSON array of paragraph strings.
/// For DOCX, serializes using the stored OoxmlDocument via wo-ooxml serializer (§2.3).
#[wasm_bindgen]
pub fn model_to_bytes(handle: u32) -> Result<Vec<u8>, String> {
    // Try stub model first
    {
        let store = stub_model::STUB_MODEL_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        let store = store.lock().unwrap();
        if let Some(model) = store.get(&handle) {
            return serde_json::to_vec(&model.paragraphs)
                .map_err(|e| format!("Serialization failed: {}", e));
        }
    }

    // Try DOCX model (§2.3) - use existing DOC_MODEL_STORE
    {
        let model_store = DOC_MODEL_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        let model_store = model_store.lock().unwrap();
        if let Some(doc) = model_store.get(&handle) {
            let serializer = OoxmlSerializer::new();
            return serializer
                .serialize(doc)
                .map_err(|e| format!("Serialization failed: {}", e));
        }
    }

    // Try PPTX model (§2.3, SL-6)
    {
        let store = PPTX_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        let store = store.lock().unwrap();
        if let Some(pres) = store.get(&handle) {
            return serialize_pptx_pres(pres);
        }
    }

    // Try XLSX / spreadsheet model (SS-7)
    {
        let store = XLSX_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        let store = store.lock().unwrap();
        if let Some(editable_wb) = store.get(&handle) {
            return serialize_xlsx_workbook(&editable_wb.0);
        }
    }

    // Try PDF model - return the raw bytes
    {
        let store = PDF_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        let store = store.lock().unwrap();
        if let Some(bytes) = store.get(&handle) {
            return Ok(bytes.clone());
        }
    }

    Err(format!("Model handle {} not found", handle))
}

/// Layout the model and optionally render to a canvas.
///
/// `opts_json` — layout options (see [`StubLayoutOpts`](stub_model::StubLayoutOpts)):
/// ```json
/// { "width": 794, "height": 1123, "fontSize": 12, "marginPt": 72 }
/// ```
///
/// `canvas` — canvas handle (0 = layout only, no rendering).
///
/// Returns layout JSON:
/// ```json
/// { "pages": [{ "width": 794, "height": 1123, "paragraphs": [...] }] }
/// ```
#[wasm_bindgen]
pub fn layout_and_render(handle: u32, opts_json: &str, canvas: u32) -> Result<String, String> {
    // Try XLSX / spreadsheet model first (handles start at 6000).
    if handle >= 6000 {
        return layout_xlsx_workbook(handle, opts_json);
    }

    // Try PPTX model first (handles start at 3000)
    if handle >= 3000 {
        return layout_pptx_presentation(handle, opts_json);
    }

    // Try PDF model first (handles start at 2000)
    if handle >= 2000 {
        let pdf_opts: PdfLayoutOpts =
            serde_json::from_str(opts_json).map_err(|e| format!("Invalid opts JSON: {}", e))?;
        let in_store = {
            let info_store = PDF_INFO_STORE.get_or_init(|| Mutex::new(HashMap::new()));
            let info_store = info_store.lock().unwrap();
            info_store.contains_key(&handle)
        };
        if in_store {
            // The guard above is dropped before the call: layout_pdf_document
            // locks the SAME PDF_INFO_STORE, and holding the guard here was a
            // self-deadlock (std Mutex blocks rather than panicking).
            return layout_pdf_document(handle, &pdf_opts, canvas);
        }
    }

    // Try stub model
    let opts: stub_model::StubLayoutOpts =
        serde_json::from_str(opts_json).map_err(|e| format!("Invalid opts JSON: {}", e))?;
    let store = stub_model::STUB_MODEL_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let store = store.lock().unwrap();
    let model = store
        .get(&handle)
        .ok_or_else(|| format!("Stub model handle {} not found", handle))?;

    let layout_json = stub_model::layout_stub_model(model, &opts);

    // Optionally render to canvas.
    if canvas != 0 {
        {
            let canvas_store = canvas_bridge::get_canvas_store();
            let mut canvas_store = canvas_store.lock().unwrap();
            if let Some(canvas_obj) = canvas_store.get_mut(&canvas) {
                // White background.
                canvas_obj.set_fill(wo_renderer::color::Paint::Color(
                    wo_renderer::color::Color::new(1.0, 1.0, 1.0, 1.0),
                ));
                canvas_obj.fill_rect(0.0, 0.0, opts.width as f32, opts.height as f32);
            }
        } // CANVAS_STORE guard dropped: render_text() below re-locks it (self-deadlock otherwise)
          // Render each paragraph as a line of text.
        let mut cursor_y = opts.margin_pt * stub_model::PT_TO_PX;
        for para_text in &model.paragraphs {
            let baseline_y = cursor_y + opts.font_size * 0.8;
            let _ = canvas_bridge::render_text(
                canvas,
                para_text,
                opts.margin_pt * stub_model::PT_TO_PX,
                baseline_y,
                None,
                Some(opts.font_size),
            );
            cursor_y += opts.font_size * 1.2;
        }
    }

    serde_json::to_string(&layout_json).map_err(|e| format!("JSON serialization failed: {}", e))
}

/// Release a stub model and free its resources.
#[wasm_bindgen]
pub fn release_stub_model(handle: u32) -> Result<(), String> {
    stub_model::StubModel::release(handle);
    Ok(())
}

/// Release a PDF model and free its resources.
#[wasm_bindgen]
pub fn release_pdf_model(handle: u32) -> Result<(), String> {
    let store = PDF_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut store = store.lock().unwrap();
    store.remove(&handle);

    let info_store = PDF_INFO_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut info_store = info_store.lock().unwrap();
    info_store.remove(&handle);

    Ok(())
}

// ── WASM Spellchecker exports (SP-4) ────────────────────────────────

/// Global store of loaded spellchecker dictionaries (lang → Dictionary + Suggester).
static SPELL_DICT_STORE: OnceLock<Mutex<HashMap<String, SpellDictEntry>>> = OnceLock::new();

/// Global store of hyphenation dictionaries (lang → Hyphenator).
static HYPHEN_STORE: OnceLock<Mutex<HashMap<String, Hyphenator>>> = OnceLock::new();

/// Global per-language user dictionaries (session-scoped, replaces localStorage).
static SPELL_USER_DICT_STORE: OnceLock<Mutex<HashMap<String, HashSet<String>>>> = OnceLock::new();

/// Internal entry: dictionary + pre-built suggester.
#[derive(Clone)]
struct SpellDictEntry {
    _dict: Dictionary,
    suggester: Suggester,
}

/// Load a Hunspell dictionary for a given language.
///
/// Parses the `.aff` and `.dic` bytes using `wo-spell`, builds the expanded
/// dictionary and suggestion engine, and stores them under `lang`.
///
/// # Arguments
/// * `aff_bytes` — Raw `.aff` file content (UTF-8).
/// * `dic_bytes` — Raw `.dic` file content (UTF-8).
/// * `lang` — Language tag (e.g. `"en-US", "de-DE"`).
///
/// # Returns
/// Ok on success, error string on parse failure.
///
/// # Example (JavaScript)
/// ```javascript
/// const aff = await fetch('/dictionaries/en-US.aff').then(r => r.arrayBuffer());
/// const dic = await fetch('/dictionaries/en-US.dic').then(r => r.arrayBuffer());
/// spell_load_dictionary(new Uint8Array(aff), new Uint8Array(dic), 'en-US');
/// ```
#[wasm_bindgen]
pub fn spell_load_dictionary(aff_bytes: &[u8], dic_bytes: &[u8], lang: &str) -> Result<(), String> {
    if aff_bytes.is_empty() {
        return Err("aff_bytes are empty".to_string());
    }
    if dic_bytes.is_empty() {
        return Err("dic_bytes are empty".to_string());
    }
    let aff_str = std::str::from_utf8(aff_bytes)
        .map_err(|e| format!("aff bytes are not valid UTF-8: {}", e))?;
    let dic_str = std::str::from_utf8(dic_bytes)
        .map_err(|e| format!("dic bytes are not valid UTF-8: {}", e))?;

    let dict = Dictionary::from_strs(aff_str, dic_str);
    let suggester = Suggester::new(dict.clone());

    let store = SPELL_DICT_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut store = store.lock().unwrap();
    store.insert(
        lang.to_string(),
        SpellDictEntry {
            _dict: dict,
            suggester,
        },
    );

    // Initialize empty user dict for this language.
    let user_store = SPELL_USER_DICT_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut user_store = user_store.lock().unwrap();
    user_store.entry(lang.to_string()).or_default();

    Ok(())
}

/// Check if a single word is correctly spelled.
///
/// Returns `true` if the word is in the dictionary (case-insensitive) or in
/// the per-language user dictionary. Returns `true` if no dictionary is loaded
/// (fail-open, never blocks typing).
///
/// # Example
/// ```javascript
/// spell_check_word('hello', 'en-US'); // true
/// spell_check_word('helo',  'en-US'); // false
/// ```
#[wasm_bindgen]
pub fn spell_check_word(word: &str, lang: &str) -> bool {
    let word_lower = word.to_ascii_lowercase();

    // Check user dictionary first.
    let user_store = SPELL_USER_DICT_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let user_store = user_store.lock().unwrap();
    if let Some(user_words) = user_store.get(lang) {
        if user_words.contains(&word_lower) {
            return true;
        }
    }
    drop(user_store);

    // Check main dictionary.
    let dict_store = SPELL_DICT_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let dict_store = dict_store.lock().unwrap();
    if let Some(entry) = dict_store.get(lang) {
        entry.suggester.is_correct(word)
    } else {
        true // fail-open: no dictionary loaded
    }
}

/// Get spelling suggestions for a misspelled word.
///
/// Returns a JSON array of suggestion strings (up to 8). Returns an empty
/// array if the word is correct or no dictionary is loaded.
///
/// # Example
/// ```javascript
/// const suggestions = spell_suggest('helo', 'en-US');
/// // => '["hello"]'
/// ```
#[wasm_bindgen]
pub fn spell_suggest(word: &str, lang: &str) -> String {
    let dict_store = SPELL_DICT_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let dict_store = dict_store.lock().unwrap();
    if let Some(entry) = dict_store.get(lang) {
        let suggestions = entry.suggester.suggest(word);
        serde_json::to_string(&suggestions).unwrap_or_else(|_| "[]".to_string())
    } else {
        "[]".to_string()
    }
}

/// OO `asc_onSpellCheckVariantsFound` (P3-E01): compute the correction
/// variants for `word` in `lang`, push the `WsEvent::SpellCheckVariants`
/// frame through the event sink (see `set_event_sink`), and return the
/// variants as a JSON array — the push frame and `spell_suggest`'s
/// pull-compatible return in one call.
///
/// The frame is pushed even for an empty variant list (correct word, or no
/// dictionary loaded — both fail open) so the UI can clear a stale
/// suggestion menu.
///
/// # Example
/// ```javascript
/// const variants = spell_check_variants('helo', 'en-US');
/// // => '["hello"]' plus one {"event":"spell_check_variants", ...} frame
/// ```
#[wasm_bindgen]
pub fn spell_check_variants(word: &str, lang: &str) -> String {
    let variants_json = spell_suggest(word, lang);
    let variants: Vec<String> = serde_json::from_str(&variants_json).unwrap_or_else(|_| Vec::new());
    let _ = push(WsEvent::SpellCheckVariants {
        word: word.to_string(),
        variants: variants.clone(),
        lang: lang.to_string(),
    });
    variants_json
}

/// Check a text segment and return all misspelled words with positions.
///
/// Scans `text` for word boundaries (ASCII letters + common accented Latin),
/// checks each word, and returns a JSON array of misspelling results:
/// ```json
/// [{"word":"helo","offset":5,"suggestions":["hello"]}]
/// ```
///
/// # Example
/// ```javascript
/// const results = spell_check_text('The quick brown fox jumped over the lazzy dog', 'en-US');
/// ```
#[wasm_bindgen]
pub fn spell_check_text(text: &str, lang: &str) -> String {
    let dict_store = SPELL_DICT_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let dict_store = dict_store.lock().unwrap();
    let entry = dict_store.get(lang).cloned();
    drop(dict_store);

    let entry = match entry {
        Some(e) => e,
        None => return "[]".to_string(),
    };

    // Check user dictionary.
    let user_store = SPELL_USER_DICT_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let user_store = user_store.lock().unwrap();
    let user_words: HashSet<String> = user_store.get(lang).cloned().unwrap_or_default();
    drop(user_store);

    // Word-boundary extraction: sequences of letters (Latin + accented).
    let mut results: Vec<serde_json::Value> = Vec::new();
    let mut word_start: Option<usize> = None;
    let mut byte_offset = 0usize;

    for ch in text.chars() {
        let is_word_char = ch.is_ascii_alphabetic()
            || matches!(ch, '\u{00C0}'..='\u{024F}' | '\u{1E00}'..='\u{1EFF}');

        if is_word_char {
            if word_start.is_none() {
                word_start = Some(byte_offset);
            }
        } else if let Some(start) = word_start.take() {
            let word: String = text[start..byte_offset].to_string();
            let word_lower = word.to_ascii_lowercase();
            if !user_words.contains(&word_lower) && !entry.suggester.is_correct(&word) {
                let suggestions = entry.suggester.suggest(&word);
                results.push(serde_json::json!({
                    "word": word,
                    "offset": start,
                    "suggestions": suggestions,
                }));
            }
        }
        byte_offset += ch.len_utf8();
    }
    // Flush trailing word.
    if let Some(start) = word_start {
        let word: String = text[start..].to_string();
        let word_lower = word.to_ascii_lowercase();
        if !user_words.contains(&word_lower) && !entry.suggester.is_correct(&word) {
            let suggestions = entry.suggester.suggest(&word);
            results.push(serde_json::json!({
                "word": word,
                "offset": start,
                "suggestions": suggestions,
            }));
        }
    }

    serde_json::to_string(&results).unwrap_or_else(|_| "[]".to_string())
}

/// Add a word to the per-language user dictionary.
///
/// Words added here are checked before the main dictionary.
/// This replaces the `localStorage`-backed user dict for WASM sessions.
#[wasm_bindgen]
pub fn spell_add_to_user_dict(word: &str, lang: &str) {
    let word_lower = word.to_ascii_lowercase();
    let user_store = SPELL_USER_DICT_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut user_store = user_store.lock().unwrap();
    user_store
        .entry(lang.to_string())
        .or_default()
        .insert(word_lower);
}

/// Load a hyphenation dictionary for a given language.
///
/// Parses TEX hyphenation pattern bytes and stores the hyphenator under `lang`.
/// After loading, call `spell_hyphenate` to find hyphenation points.
///
/// # Arguments
/// * `hyph_bytes` — Raw hyphenation pattern file content (UTF-8).
/// * `lang` — Language tag.
///
/// # Returns
/// Ok on success, error string on parse failure.
#[wasm_bindgen]
pub fn spell_load_hyphenation(hyph_bytes: &[u8], lang: &str) -> Result<(), String> {
    let hyph_str = std::str::from_utf8(hyph_bytes)
        .map_err(|e| format!("hyph bytes are not valid UTF-8: {}", e))?;
    let dict = HyphenationDict::from_str(hyph_str)
        .map_err(|errs| format!("hyphenation parse errors: {:?}", errs))?;
    let hyphenator = Hyphenator::new(dict);

    let store = HYPHEN_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut store = store.lock().unwrap();
    store.insert(lang.to_string(), hyphenator);
    Ok(())
}

/// Find hyphenation points in a word.
///
/// Returns a JSON array of character indices after which hyphens may be
/// inserted. E.g. `"project"` → `[4]` meaning `proj-ect`.
///
/// Requires `spell_load_hyphenation` to have been called for the language.
/// Returns an empty array if no hyphenation dict is loaded.
///
/// # Example
/// ```javascript
/// spell_hyphenate('project', 'en-US'); // => '[4]'
/// ```
#[wasm_bindgen]
pub fn spell_hyphenate(word: &str, lang: &str) -> String {
    let store = HYPHEN_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let store = store.lock().unwrap();
    if let Some(hyphenator) = store.get(lang) {
        let points = hyphenator.hyphenate(word);
        let indices: Vec<usize> = points.iter().map(|p| p.index).collect();
        serde_json::to_string(&indices).unwrap_or_else(|_| "[]".to_string())
    } else {
        "[]".to_string()
    }
}

/// Release a spellchecker dictionary and its user words.
///
/// Frees the dictionary, suggester, hyphenator, and user dict for the
/// given language. Call this when switching languages to free memory.
#[wasm_bindgen]
pub fn spell_release(lang: &str) -> Result<(), String> {
    let dict_store = SPELL_DICT_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut dict_store = dict_store.lock().unwrap();
    dict_store.remove(lang);

    let hyph_store = HYPHEN_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut hyph_store = hyph_store.lock().unwrap();
    hyph_store.remove(lang);

    let user_store = SPELL_USER_DICT_STORE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut user_store = user_store.lock().unwrap();
    user_store.remove(lang);

    Ok(())
}

// ── Collaboration & protection (Phase 4 item 4, ORM-01/03 collab rows) ─

/// OO `asc_CUserInfo` payload class (ORM-03 collab family): the identity
/// blob the word UI builds in `Main` and hands to the engine through the
/// `sendCommand` handshake. Field set is the P4-C01 contract
/// (`{id, name, initials, color}`); the session half of the identity
/// (docId/token/server handshake fields) stays on [`session::WasmUserInfo`]
/// via `setUserInfo`/`getUserInfo`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AscCUserInfo {
    /// User id as announced by the collaboration server.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Initials shown on foreign carets/chips.
    pub initials: String,
    /// Presence color, `"rrggbb"` / `"#rrggbb"` hex (same hex form the
    /// session `WasmUserInfo.color` serves).
    pub color: String,
}

/// One entry of the version-history (revision) list — the OO
/// `asc_CVersionHistory` payload class as the version-history dialog
/// renders it (one row per saved revision).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AscCVersionHistoryEntry {
    /// Revision id/version label as the server numbers it.
    pub version: String,
    /// Author display name of the revision.
    pub author: String,
    /// Revision date (ISO string; the wire does not pin a format).
    pub date: String,
    /// UI label (e.g. "Version 3 — before sign-off").
    pub label: String,
}

/// The version-history blob: one `setVersionHistory`/`getVersionHistory`
/// payload per document (the WO name of OO's `asc_CVersionHistory`
/// constructor + history push). ORM-03's planned `WasmVersionHistory`
/// struct, hosted here because props.rs was out of scope for P4-C01.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WasmVersionHistory {
    pub entries: Vec<AscCVersionHistoryEntry>,
}

/// Document-protection mode — OO `asc_setRestriction`'s restriction types,
/// served as the wire strings the UI already spells (`readOnly`,
/// `comment-only`, `fill-forms`, `track-changes`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RestrictionMode {
    /// Unprotected (default).
    #[default]
    #[serde(rename = "none")]
    None,
    #[serde(rename = "readOnly")]
    ReadOnly,
    #[serde(rename = "comment-only")]
    CommentOnly,
    #[serde(rename = "fill-forms")]
    FillForms,
    #[serde(rename = "track-changes")]
    TrackChanges,
}

impl RestrictionMode {
    /// The wire string (also the `WsEvent::RestrictionChange.mode` payload).
    pub fn as_str(self) -> &'static str {
        match self {
            RestrictionMode::None => "none",
            RestrictionMode::ReadOnly => "readOnly",
            RestrictionMode::CommentOnly => "comment-only",
            RestrictionMode::FillForms => "fill-forms",
            RestrictionMode::TrackChanges => "track-changes",
        }
    }

    /// Case-insensitive parse so UI callers can pass OO's spellings verbatim.
    fn parse(s: &str) -> Option<Self> {
        let norm = s.trim().to_ascii_lowercase();
        // Accept the wire strings plus the plain-word spellings the OO UI
        // also uses in controller code ("comments" ≙ comment-only, …).
        Some(match norm.as_str() {
            "none" | "" => RestrictionMode::None,
            "readonly" | "read-only" | "read" => RestrictionMode::ReadOnly,
            "comment-only" | "commentonly" | "comments" | "comment" => RestrictionMode::CommentOnly,
            "fill-forms" | "fillforms" | "fill-form" | "forms" => RestrictionMode::FillForms,
            "track-changes" | "trackchanges" | "review" => RestrictionMode::TrackChanges,
            _ => return None,
        })
    }
}

/// Per-document protection blob: `{ mode, allowPrint, allowCopy }` — the
/// `set_document_restriction`/`get_document_restriction` wire schema.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentRestriction {
    pub mode: RestrictionMode,
    /// Whether printing stays allowed under the restriction.
    pub allow_print: bool,
    /// Whether copying content stays allowed under the restriction.
    pub allow_copy: bool,
}

impl Default for DocumentRestriction {
    fn default() -> Self {
        DocumentRestriction {
            mode: RestrictionMode::None,
            allow_print: true,
            allow_copy: true,
        }
    }
}

/// Per-document restriction store (handle → blob) — the session.rs pattern:
/// one process-global `OnceLock<Mutex<HashMap<_>>>`; wasm is
/// single-threaded, the Mutex guards the slot, not real contention.
static RESTRICTION_STORE: OnceLock<Mutex<HashMap<u32, DocumentRestriction>>> = OnceLock::new();

fn restriction_store() -> &'static Mutex<HashMap<u32, DocumentRestriction>> {
    RESTRICTION_STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Per-document version-history store (handle → blob), same pattern.
static VERSION_HISTORY_STORE: OnceLock<Mutex<HashMap<u32, WasmVersionHistory>>> = OnceLock::new();

fn version_history_store() -> &'static Mutex<HashMap<u32, WasmVersionHistory>> {
    VERSION_HISTORY_STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Content-control role payload (`cc-role` kind): `{ id, role }` with
/// `role` one of `none | rich-text | plain-text | picture | date`.
///
/// props.rs carries no content-control kind (checked in P4-C01), so the
/// kind lives here on its own store until the props module grows one; the
/// JSON contract (`{id, role}`, camelCase) is exactly what a future
/// `set_property("cc-role", …)` kind would accept.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CcRole {
    /// Content-control sdt id the role applies to.
    pub id: String,
    /// `none | rich-text | plain-text | picture | date`.
    pub role: String,
}

/// The allowed `CcRole.role` values (OO sdt content types).
const CC_ROLES: &[&str] = &["none", "rich-text", "plain-text", "picture", "date"];

/// Per-(document, content-control) role store, same pattern as the
/// restriction store but keyed `(doc_handle, cc_id)`.
static CC_ROLE_STORE: OnceLock<Mutex<HashMap<(u32, String), CcRole>>> = OnceLock::new();

fn cc_role_store() -> &'static Mutex<HashMap<(u32, String), CcRole>> {
    CC_ROLE_STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Set the document-protection blob for a handle (`asc_setRestriction` /
/// `asc_setEditType` family, ORM-01 protection group). Accepts the
/// camelCase `DocumentRestriction` schema — `mode` one of
/// `none | readOnly | comment-only | fill-forms | track-changes` plus
/// `allowPrint` / `allowCopy` — stores it per document session and pushes
/// the `WsEvent::RestrictionChange` frame the protection UI listens for.
/// Returns the canonical stored JSON.
#[wasm_bindgen(js_name = setDocumentRestriction)]
pub fn set_document_restriction(doc_handle: u32, json: &str) -> Result<String, String> {
    // Parse permissively first (mode as raw string) so we can normalize the
    // OO spellings, then re-validate through the typed mode.
    let raw: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("Invalid restriction JSON: {e}"))?;
    let mode_str = raw
        .get("mode")
        .and_then(|m| m.as_str())
        .ok_or("restriction JSON needs a string `mode` field")?;
    let mode = RestrictionMode::parse(mode_str)
        .ok_or_else(|| format!("Unknown restriction mode: {mode_str:?}"))?;
    let restriction = DocumentRestriction {
        mode,
        allow_print: raw
            .get("allowPrint")
            .or_else(|| raw.get("allow_print"))
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
        allow_copy: raw
            .get("allowCopy")
            .or_else(|| raw.get("allow_copy"))
            .and_then(|v| v.as_bool())
            .unwrap_or(true),
    };
    restriction_store()
        .lock()
        .unwrap()
        .insert(doc_handle, restriction.clone());
    let _ = crate::events::push(WsEvent::RestrictionChange {
        mode: restriction.mode.as_str().to_string(),
        allow_print: restriction.allow_print,
        allow_copy: restriction.allow_copy,
    });
    serde_json::to_string(&restriction).map_err(|e| format!("JSON error: {e}"))
}

/// Read back the protection blob for a handle. Returns the unprotected
/// default (`{"mode":"none","allowPrint":true,"allowCopy":true}`) when
/// nothing was set — the OO unprotected state, not an error.
#[wasm_bindgen(js_name = getDocumentRestriction)]
pub fn get_document_restriction(doc_handle: u32) -> Result<String, String> {
    let restriction = restriction_store()
        .lock()
        .unwrap()
        .get(&doc_handle)
        .cloned()
        .unwrap_or_default();
    serde_json::to_string(&restriction).map_err(|e| format!("JSON error: {e}"))
}

/// Set the version-history blob for a handle (the `asc_CVersionHistory`
/// row, ORM-01/03). Accepts `{ entries: [{version, author, date, label}] }`
/// and returns the canonical stored JSON.
#[wasm_bindgen(js_name = setVersionHistory)]
pub fn set_version_history(doc_handle: u32, json: &str) -> Result<String, String> {
    let history: WasmVersionHistory =
        serde_json::from_str(json).map_err(|e| format!("Invalid version history JSON: {e}"))?;
    version_history_store()
        .lock()
        .unwrap()
        .insert(doc_handle, history.clone());
    serde_json::to_string(&history).map_err(|e| format!("JSON error: {e}"))
}

/// Read back the version-history blob (empty `entries` when nothing was
/// set).
#[wasm_bindgen(js_name = getVersionHistory)]
pub fn get_version_history(doc_handle: u32) -> Result<String, String> {
    let history = version_history_store()
        .lock()
        .unwrap()
        .get(&doc_handle)
        .cloned()
        .unwrap_or_default();
    serde_json::to_string(&history).map_err(|e| format!("JSON error: {e}"))
}

/// Set the `cc-role` kind blob for one content control
/// (`{id, role}`, camelCase — the contract a future
/// `set_property("cc-role", …)` kind shares). Returns the canonical stored
/// JSON; unknown roles are rejected.
#[wasm_bindgen(js_name = setCcRole)]
pub fn set_cc_role(doc_handle: u32, json: &str) -> Result<String, String> {
    let raw: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("Invalid cc-role JSON: {e}"))?;
    let id = raw
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or("cc-role JSON needs a string `id` field")?
        .to_string();
    let role = raw
        .get("role")
        .and_then(|v| v.as_str())
        .ok_or("cc-role JSON needs a string `role` field")?;
    if !CC_ROLES.contains(&role) {
        return Err(format!(
            "Unknown cc-role role: {role:?} (expected one of: {})",
            CC_ROLES.join(", ")
        ));
    }
    let cc_role = CcRole {
        id: id.clone(),
        role: role.to_string(),
    };
    cc_role_store()
        .lock()
        .unwrap()
        .insert((doc_handle, id), cc_role.clone());
    serde_json::to_string(&cc_role).map_err(|e| format!("JSON error: {e}"))
}

/// Read back the `cc-role` blob for one content control (`"null"` when
/// nothing was stored — same convention as props' store-backed kinds).
#[wasm_bindgen(js_name = getCcRole)]
pub fn get_cc_role(doc_handle: u32, cc_id: &str) -> Result<String, String> {
    let stored = cc_role_store()
        .lock()
        .unwrap()
        .get(&(doc_handle, cc_id.to_string()))
        .cloned();
    match stored {
        Some(cc_role) => serde_json::to_string(&cc_role).map_err(|e| format!("JSON error: {e}")),
        None => Ok("null".to_string()),
    }
}

// ── OForm roles / filling / signers (OO asc_addRole family) ──────────

/// One OForm fill role — the WO payload of OO's PDF-form role object
/// (`asc_addRole` / `asc_editRole` / `asc_getAllRoles`). A role is a named
/// bucket form fields belong to; the quick-fill UI walks one role at a
/// time and [`asc_can_fill_role`] gates who may fill it. Wire schema is
/// camelCase, same convention as the other `asc_C*` payloads in this
/// file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AscRole {
    /// Stable role id, engine-generated (`role-N`, never reused within a
    /// document).
    pub id: String,
    /// Display name; unique per document (the roles editor lists by name).
    pub name: String,
    /// Chip color, `"rrggbb"` hex without the leading `#` (OO palette
    /// form; same hex form the session `WasmUserInfo.color` serves).
    pub color: String,
    /// Collaborator the role is assigned to; `""` = open role any user may
    /// fill. Patched through `asc_edit_role`'s `user` field.
    pub user: String,
}

/// One recorded form-field entry: the write-behind registry
/// `asc_fill_field` keeps per document so [`asc_get_filling_status`] can
/// answer "how complete is this form". A field is *registered* by its
/// first `asc_fill_field` call (that call declares its required flag and
/// role); `value` empty means the field is known but currently unfilled.
/// camelCase wire, like the OO form-field blob it mirrors.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OFormFieldFill {
    /// The form field (sdt/annotation id) this entry belongs to.
    pub field_id: String,
    /// Role the field belongs to (re-registrable after role removal).
    pub role_id: String,
    /// Whether the field is required for the form to count complete.
    pub required: bool,
    /// The current value; `""` = registered but not (yet) filled.
    pub value: String,
    /// Who last filled it (session user id; `""` while unfilled).
    pub user_id: String,
}

/// Per-role slice of [`OFormFillingStatus`] — what the quick-fill role
/// list renders (progress per role).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OFormRoleStatus {
    pub role_id: String,
    pub name: String,
    /// Fields recorded under this role (required + optional).
    pub total_fields: u32,
    /// How many of those hold a value right now.
    pub filled_fields: u32,
    /// Required fields still empty.
    pub required_left: u32,
    /// `required_left == 0` (vacuously true when the role owns no fields).
    pub complete: bool,
}

/// The `asc_getFillingStatus` answer blob. `status` is
/// `"empty" | "filling" | "complete"`: nothing recorded yet → `"empty"`;
/// every required field filled (and at least one fill recorded) →
/// `"complete"`; otherwise `"filling"`. Field fills survive role removal
/// (document data outlives role bookkeeping), so `totalFields` may exceed
/// the sum over the per-role breakdown.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OFormFillingStatus {
    pub status: String,
    pub total_fields: u32,
    pub filled_fields: u32,
    /// Required fields still empty, document-wide.
    pub required_left: u32,
    /// Per-role breakdown, roles in insertion order.
    pub roles: Vec<OFormRoleStatus>,
}

/// OO `asc_CSigner` payload class: one signer of the OForm signature
/// flow, served as the `asc_setSigners`/`asc_getSigners` JSON list.
/// Fields default to `""` so the OO partial payloads (`{"id","name"}`)
/// parse verbatim.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AscSigner {
    /// Signer id; unique per document.
    pub id: String,
    /// Display name (the signature line label).
    pub name: String,
    /// Signing date, ISO string (the wire does not pin a format).
    pub date: String,
    /// Signature image, data-URL or resource id; `""` until signed.
    pub image: String,
}

/// Default role colors, in the roles-editor palette order; `asc_add_role`
/// takes the next free entry when the caller passes an empty color.
const ROLE_COLORS: &[&str] = &[
    "6C8EBF", "D79B00", "82B366", "B85450", "9673A6", "5085BD", "D6B656", "808080",
];

/// Per-document role list (handle → roles in insertion order), same
/// session.rs store pattern as the restriction store.
static FORM_ROLES_STORE: OnceLock<Mutex<HashMap<u32, Vec<AscRole>>>> = OnceLock::new();

fn form_roles_store() -> &'static Mutex<HashMap<u32, Vec<AscRole>>> {
    FORM_ROLES_STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Per-document field-fill records (handle → field id → fill).
static FORM_FILL_STORE: OnceLock<Mutex<HashMap<u32, BTreeMap<String, OFormFieldFill>>>> =
    OnceLock::new();

fn form_fill_store() -> &'static Mutex<HashMap<u32, BTreeMap<String, OFormFieldFill>>> {
    FORM_FILL_STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Per-document signer list (handle → signers), the `asc_setSigners` blob.
static FORM_SIGNERS_STORE: OnceLock<Mutex<HashMap<u32, Vec<AscSigner>>>> = OnceLock::new();

fn form_signers_store() -> &'static Mutex<HashMap<u32, Vec<AscSigner>>> {
    FORM_SIGNERS_STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Smallest unused `role-N` id for the given role list (`N` counts from
/// 1; ids of removed roles may be reused — they carry no state).
fn next_role_id(roles: &[AscRole]) -> String {
    let mut n = 1usize;
    while roles.iter().any(|r| r.id == format!("role-{n}")) {
        n += 1;
    }
    format!("role-{n}")
}

/// Validate a role name: non-empty after trimming.
fn validate_role_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Role name must not be empty".to_string());
    }
    Ok(name.to_string())
}

/// Validate a role color: non-empty after trimming (any string spelling
/// the UI paints; the palette supplies `""`).
fn validate_role_color(color: &str) -> Result<String, String> {
    let color = color.trim();
    if color.is_empty() {
        return Err("Role color must not be empty".to_string());
    }
    Ok(color.to_string())
}

/// Whether the document protection mode lets a user fill form fields:
/// `readOnly` and `comment-only` both seal the form; the dedicated
/// `fill-forms` mode (and everything less strict) allows filling. Reads
/// [`DocumentRestriction`] for the handle; unset → unprotected.
fn form_filling_allowed(doc_handle: u32) -> bool {
    let mode = restriction_store()
        .lock()
        .unwrap()
        .get(&doc_handle)
        .map(|r| r.mode)
        .unwrap_or(RestrictionMode::None);
    !matches!(
        mode,
        RestrictionMode::ReadOnly | RestrictionMode::CommentOnly
    )
}

/// Whether `user_id` may fill fields of `role`: the role exists, the
/// protection mode permits filling, and an assigned role is only fillable
/// by its assignee (empty `user_id` = unauthenticated caller, which may
/// fill open roles only).
fn role_fillable(role: &AscRole, user_id: &str, doc_handle: u32) -> bool {
    if !form_filling_allowed(doc_handle) {
        return false;
    }
    role.user.is_empty() || (!user_id.is_empty() && role.user == user_id)
}

/// Locate a role by id inside the per-document store (locked); returns
/// the position in the insertion-ordered list.
fn role_index(roles: &[AscRole], role_id: &str) -> Option<usize> {
    roles.iter().position(|r| r.id == role_id)
}

/// OO `asc_addRole(sRoleName, sColor)`: create a fill role for the
/// document. An empty `color` picks the next palette entry
/// ([`ROLE_COLORS`]); the id is engine-generated and the role starts
/// unassigned (`user: ""`). Duplicate names are rejected — the roles
/// editor addresses roles by name. Returns the canonical stored JSON.
#[wasm_bindgen(js_name = asc_addRole)]
pub fn asc_add_role(doc_handle: u32, name: &str, color: &str) -> Result<String, String> {
    let name = validate_role_name(name)?;
    let mut roles = form_roles_store().lock().unwrap();
    let list = roles.entry(doc_handle).or_default();
    if list.iter().any(|r| r.name == name) {
        return Err(format!("Role name already in use: {name:?}"));
    }
    let color = if color.trim().is_empty() {
        ROLE_COLORS[list.len() % ROLE_COLORS.len()].to_string()
    } else {
        validate_role_color(color)?
    };
    let role = AscRole {
        id: next_role_id(list),
        name,
        color,
        user: String::new(),
    };
    let json = serde_json::to_string(&role).map_err(|e| format!("JSON error: {e}"))?;
    list.push(role);
    Ok(json)
}

/// OO `asc_editRole(oRole, sName, sColor)`, WO flavor: patch one role by
/// id with a partial JSON blob `{"name"?, "color"?, "user"?}` (camelCase;
/// missing fields stay, `user: ""` unassigns, an empty patched color
/// falls back to the palette). Positional OO args cannot express a
/// partial patch, so — like the other store-backed setters in this file —
/// the payload rides JSON. Returns the canonical stored JSON.
#[wasm_bindgen(js_name = asc_editRole)]
pub fn asc_edit_role(doc_handle: u32, role_id: &str, json: &str) -> Result<String, String> {
    let raw: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("Invalid role patch JSON: {e}"))?;
    let mut roles = form_roles_store().lock().unwrap();
    let list = roles.entry(doc_handle).or_default();
    let idx = role_index(list, role_id).ok_or_else(|| format!("Unknown role id: {role_id:?}"))?;

    let name = match raw.get("name") {
        Some(v) => {
            let name = validate_role_name(v.as_str().ok_or("Role patch `name` must be a string")?)?;
            if list.iter().any(|r| r.name == name && r.id != role_id) {
                return Err(format!("Role name already in use: {name:?}"));
            }
            Some(name)
        }
        None => None,
    };
    let color = match raw.get("color") {
        Some(v) => {
            let color = v
                .as_str()
                .ok_or("Role patch `color` must be a string")?
                .trim();
            Some(if color.is_empty() {
                ROLE_COLORS[idx % ROLE_COLORS.len()].to_string()
            } else {
                validate_role_color(color)?
            })
        }
        None => None,
    };
    let user = match raw.get("user") {
        Some(v) => Some(
            v.as_str()
                .ok_or("Role patch `user` must be a string")?
                .trim()
                .to_string(),
        ),
        None => None,
    };

    let role = &mut list[idx];
    if let Some(name) = name {
        role.name = name;
    }
    if let Some(color) = color {
        role.color = color;
    }
    if let Some(user) = user {
        role.user = user;
    }
    serde_json::to_string(role).map_err(|e| format!("JSON error: {e}"))
}

/// OO `asc_removeRole(oRole)`: drop the role by id. Field fills recorded
/// under the role are kept (document data outlives role bookkeeping; the
/// status breakdown just stops listing the role). Returns the removed
/// role's canonical JSON so the UI can offer an undo.
#[wasm_bindgen(js_name = asc_removeRole)]
pub fn asc_remove_role(doc_handle: u32, role_id: &str) -> Result<String, String> {
    let mut roles = form_roles_store().lock().unwrap();
    let list = roles
        .get_mut(&doc_handle)
        .ok_or_else(|| format!("Unknown role id: {role_id:?} (document has no roles)"))?;
    let idx = role_index(list, role_id).ok_or_else(|| format!("Unknown role id: {role_id:?}"))?;
    let role = list.remove(idx);
    if list.is_empty() {
        roles.remove(&doc_handle);
    }
    serde_json::to_string(&role).map_err(|e| format!("JSON error: {e}"))
}

/// OO `asc_getAllRoles()`: every role of the document, insertion order.
/// Empty array `[]` when none — the OO default state, not an error.
#[wasm_bindgen(js_name = asc_getAllRoles)]
pub fn asc_get_all_roles(doc_handle: u32) -> Result<String, String> {
    let roles = form_roles_store()
        .lock()
        .unwrap()
        .get(&doc_handle)
        .cloned()
        .unwrap_or_default();
    serde_json::to_string(&roles).map_err(|e| format!("JSON error: {e}"))
}

/// OO `asc_canFillRole(oRole)`: may `user_id` fill the fields of `role_id`?
/// False (not an error) for unknown roles — a missing role is simply not
/// fillable. Gates: the protection mode must permit form filling
/// ([`form_filling_allowed`]) and an assigned role only fills for its
/// assignee; unassigned (open) roles fill for anyone.
#[wasm_bindgen(js_name = asc_canFillRole)]
pub fn asc_can_fill_role(doc_handle: u32, role_id: &str, user_id: &str) -> Result<bool, String> {
    let roles = form_roles_store().lock().unwrap();
    let role = roles
        .get(&doc_handle)
        .and_then(|list| list.iter().find(|r| r.id == role_id));
    match role {
        Some(role) => Ok(role_fillable(role, user_id, doc_handle)),
        None => Ok(false),
    }
}

/// Record one form-field fill — the write path behind
/// [`asc_get_filling_status`]. The first call for a `field_id` registers
/// it (with its `required` flag and `role_id`); later calls update the
/// value, the flag (last write wins), and the role. An empty `value`
/// clears the field's content while keeping the registration — that is
/// how a required field re-opens a completed form. Enforces the
/// [`asc_can_fill_role`] gates (unknown role / restricted document / role
/// assigned to someone else are errors, not silent accepts). Returns the
/// canonical stored blob.
#[wasm_bindgen(js_name = asc_fillField)]
pub fn asc_fill_field(
    doc_handle: u32,
    field_id: &str,
    role_id: &str,
    value: &str,
    required: bool,
    user_id: &str,
) -> Result<String, String> {
    if field_id.trim().is_empty() {
        return Err("Field id must not be empty".to_string());
    }
    // Gates: resolve the role under the same rules can_fill_role applies.
    let (role_exists, assigned_to) = {
        let roles = form_roles_store().lock().unwrap();
        roles
            .get(&doc_handle)
            .and_then(|list| list.iter().find(|r| r.id == role_id))
            .map(|role| (true, role.user.clone()))
            .unwrap_or((false, String::new()))
    };
    if !role_exists {
        return Err(format!("Unknown role id: {role_id:?}"));
    }
    if !form_filling_allowed(doc_handle) {
        return Err("Form filling is restricted for this document".to_string());
    }
    if !assigned_to.is_empty() && (user_id.is_empty() || assigned_to != user_id) {
        return Err(format!(
            "User {user_id:?} may not fill role {role_id:?} (assigned to {assigned_to:?})"
        ));
    }

    let field_id = field_id.trim().to_string();
    let mut fills = form_fill_store().lock().unwrap();
    let store = fills.entry(doc_handle).or_default();
    let fill = OFormFieldFill {
        field_id: field_id.clone(),
        role_id: role_id.to_string(),
        required,
        value: value.to_string(),
        user_id: if value.is_empty() {
            String::new()
        } else {
            user_id.to_string()
        },
    };
    let json = serde_json::to_string(&fill).map_err(|e| format!("JSON error: {e}"))?;
    store.insert(field_id, fill);
    Ok(json)
}

/// OO `asc_getFillingStatus()`: how complete the form is — the
/// [`OFormFillingStatus`] blob computed from the recorded field fills and
/// the current role list (see the struct docs for the `status` states).
#[wasm_bindgen(js_name = asc_getFillingStatus)]
pub fn asc_get_filling_status(doc_handle: u32) -> Result<String, String> {
    let roles = form_roles_store()
        .lock()
        .unwrap()
        .get(&doc_handle)
        .cloned()
        .unwrap_or_default();
    let fills = form_fill_store()
        .lock()
        .unwrap()
        .get(&doc_handle)
        .cloned()
        .unwrap_or_default();

    let total_fields = fills.len() as u32;
    let filled_fields = fills.values().filter(|f| !f.value.is_empty()).count() as u32;
    let required_left = fills
        .values()
        .filter(|f| f.required && f.value.is_empty())
        .count() as u32;

    let mut role_statuses = Vec::with_capacity(roles.len());
    for role in &roles {
        let under_role: Vec<&OFormFieldFill> =
            fills.values().filter(|f| f.role_id == role.id).collect();
        let filled = under_role.iter().filter(|f| !f.value.is_empty()).count() as u32;
        let required_left = under_role
            .iter()
            .filter(|f| f.required && f.value.is_empty())
            .count() as u32;
        role_statuses.push(OFormRoleStatus {
            role_id: role.id.clone(),
            name: role.name.clone(),
            total_fields: under_role.len() as u32,
            filled_fields: filled,
            required_left,
            complete: required_left == 0,
        });
    }

    let status = if filled_fields == 0 {
        "empty"
    } else if required_left == 0 {
        "complete"
    } else {
        "filling"
    };
    let answer = OFormFillingStatus {
        status: status.to_string(),
        total_fields,
        filled_fields,
        required_left,
        roles: role_statuses,
    };
    serde_json::to_string(&answer).map_err(|e| format!("JSON error: {e}"))
}

/// OO `asc_setSigners(aSigners)`: replace the document's signer list — a
/// camelCase `[{id, name, date, image}]` array ([`AscSigner`]). Ids must
/// be non-empty and unique; `date`/`image` default to `""`. Returns the
/// canonical stored JSON.
#[wasm_bindgen(js_name = asc_setSigners)]
pub fn asc_set_signers(doc_handle: u32, json: &str) -> Result<String, String> {
    let signers: Vec<AscSigner> =
        serde_json::from_str(json).map_err(|e| format!("Invalid signers JSON: {e}"))?;
    for signer in &signers {
        if signer.id.trim().is_empty() {
            return Err("Signer `id` must not be empty".to_string());
        }
        if signer.name.trim().is_empty() {
            return Err(format!("Signer {:?} needs a non-empty `name`", signer.id));
        }
    }
    let mut seen = HashSet::new();
    for signer in &signers {
        if !seen.insert(signer.id.clone()) {
            return Err(format!("Duplicate signer id: {:?}", signer.id));
        }
    }
    form_signers_store()
        .lock()
        .unwrap()
        .insert(doc_handle, signers.clone());
    serde_json::to_string(&signers).map_err(|e| format!("JSON error: {e}"))
}

/// OO `asc_getSigners()`: the stored signer list, `[]` when none was set.
#[wasm_bindgen(js_name = asc_getSigners)]
pub fn asc_get_signers(doc_handle: u32) -> Result<String, String> {
    let signers = form_signers_store()
        .lock()
        .unwrap()
        .get(&doc_handle)
        .cloned()
        .unwrap_or_default();
    serde_json::to_string(&signers).map_err(|e| format!("JSON error: {e}"))
}

// ── Tests ────────────────────────────────────────────────────────────

#[cfg(test)]
mod chart_wire_tests;
#[cfg(test)]
mod collab_tests;
#[cfg(test)]
mod events_tests;
#[cfg(test)]
mod image_render_tests;
#[cfg(test)]
mod links_dialog_tests;
#[cfg(test)]
mod links_tests;
#[cfg(test)]
mod navigation_tests;
#[cfg(test)]
mod odt_census_tests;
#[cfg(test)]
mod odt_fidelity_tests;
#[cfg(test)]
mod odt_open_tests;
#[cfg(test)]
mod odt_save_tests;
#[cfg(test)]
mod odt_styles_tests;
#[cfg(test)]
mod op_bound_tests;
#[cfg(test)]
mod page_geometry_tests;
#[cfg(test)]
mod plugin_selection_tests;
#[cfg(test)]
mod props_tests;
#[cfg(test)]
mod search_tests;
#[cfg(test)]
mod selection_rects_tests;
#[cfg(test)]
mod selection_undo_tests;
#[cfg(test)]
mod serialize_merge_tests;
#[cfg(test)]
mod session_tests;
#[cfg(test)]
mod spell_variants_tests;
#[cfg(test)]
mod table_interaction_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_and_release_document() {
        let doc_data = vec![
            0x50, 0x4B, 0x05, 0x06, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        // create_document should fail for empty/invalid DOCX
        let result = create_document(&doc_data, "docx");
        assert!(result.is_err());

        // Empty bytes should fail
        let result = create_document(&[], "docx");
        assert!(result.is_err());

        // Unsupported format should fail
        let result = create_document(&[0x50], "odt");
        assert!(result.is_err());
    }

    #[test]
    fn test_cursor_helpers() {
        // These test the helper logic without needing a real DOCX
        let doc_handle = 9999u32;
        set_cursor(
            doc_handle,
            CursorPos {
                page: 0,
                para: 1,
                line: 2,
                char_idx: 3,
                x: 100.0,
                y: 200.0,
            },
        );
        let c = get_cursor(doc_handle);
        assert_eq!(c.para, 1);
        assert_eq!(c.char_idx, 3);
        assert!((c.x - 100.0).abs() < 0.01);

        // Cleanup
        let cursor_store = CURSOR_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        let mut cs = cursor_store.lock().unwrap();
        cs.remove(&doc_handle);
    }

    /// One line, `chars.len()` glyphs of 8 px starting at the content edge, as the layout engine
    /// produces it (width = sum of the advances).
    fn one_line_page(chars: &str) -> Vec<LaidOutPage> {
        let n = chars.chars().count() as f32;
        vec![LaidOutPage {
            layout: PageLayout {
                width_px: 793,
                height_px: 1123,
                margin_px: 96.0,
                content_x: 96.0,
                content_y: 96.0,
                content_width: 601.0,
                content_height: 931.0,
            },
            cols: None,
            paragraphs: vec![LaidOutParagraph {
                shading: None,
                borders: None,
                lines: vec![LaidOutLine {
                    chars: chars
                        .chars()
                        .enumerate()
                        .map(|(i, ch)| LaidOutChar {
                            ch,
                            x: 96.0 + 8.0 * i as f32,
                            y: 96.0,
                            font_size_pt: 12.0,
                            color: String::new(),
                            bold: false,
                            italic: false,
                            underline: false,
                            highlight: None,
                            is_para_end: false,
                        })
                        .collect(),
                    x: 96.0,
                    y: 96.0,
                    width: 8.0 * n,
                    height: 18.0,
                    leader: None,
                }],
                y: 96.0,
                height: 18.0,
                style_id: None,
                path: BlockPath::default(),
                list_marker: None,
                marker_x: 0.0,
                marker_font_size_pt: 0.0,
            }],
            images: Vec::new(),
        }]
    }

    #[test]
    fn hit_test_click_at_the_line_end_lands_after_the_last_glyph() {
        let pages = one_line_page("hello world");
        let line_y = 96.0 + 12.0 * 1.2 * 0.5; // the glyphs' vertical centre
        let end = 96.0 + 8.0 * 11.0; // right edge of the 'd' — where typing leaves the caret

        // Before the last glyph: its left edge, as always.
        let (pos, found) = hit_test_position(&pages, 0, 96.0 + 8.0 * 4.0 + 1.0, line_y).unwrap();
        assert!(found);
        assert_eq!((pos.char_idx, pos.x), (4, 96.0 + 8.0 * 4.0));

        // At or beyond the line's right edge: AFTER the last glyph (the caret's own position
        // after typing must be reachable by clicking it back).
        for x in [end, end + 0.5, end + 40.0] {
            let (pos, found) = hit_test_position(&pages, 0, x, line_y).unwrap();
            assert!(found, "x={x}");
            assert_eq!(pos.char_idx, 11, "x={x}");
            assert!((pos.x - end).abs() < 0.01, "x={x}: caret x {}", pos.x);
        }
    }

    /// The rule is idempotent on REAL geometry: clicking the x of any caret position returns that
    /// position, whatever the glyph widths. The old nearest-centre rule assumed 8 px glyphs, so
    /// on a 12 px glyph it answered "the previous glyph" when its own left edge was clicked.
    #[test]
    fn hit_test_clicking_a_caret_position_returns_that_caret() {
        let mut pages = one_line_page("ab");
        let line = &mut pages[0].paragraphs[0].lines[0];
        line.chars[1].x = 108.0; // 'a' is 12 px wide, 'b' 3 px — as a real layout produces
        line.width = 15.0;
        let line_y = 96.0 + 12.0 * 1.2 * 0.5;

        for (ci, x) in [(0, 96.0), (1, 108.0), (2, 111.0)] {
            let (pos, found) = hit_test_position(&pages, 0, x, line_y).unwrap();
            assert!(found);
            assert_eq!(
                (pos.char_idx, pos.x),
                (ci, x),
                "clicking the caret's own x={x}"
            );
        }
        // The right half of a glyph puts the caret AFTER it (conventional), a tie goes left.
        let (pos, _) = hit_test_position(&pages, 0, 104.0, line_y).unwrap();
        assert_eq!((pos.char_idx, pos.x), (1, 108.0));
        let (pos, _) = hit_test_position(&pages, 0, 102.0, line_y).unwrap();
        assert_eq!((pos.char_idx, pos.x), (0, 96.0));
    }

    /// Enter keeps the paragraph's style and properties (Word semantics): a list item continues
    /// the list instead of ending it at the first Enter.
    #[test]
    fn enter_in_a_list_item_continues_the_list() {
        use wo_ooxml::model::{DocxBlock, DocxRun};

        let mut para = DocxParagraph {
            style_id: Some("ListParagraph".into()),
            ..DocxParagraph::default()
        };
        para.properties.num_id = Some(1);
        para.properties.ilvl = Some(2);
        para.runs.push(DocxRun {
            text: "a".into(),
            ..Default::default()
        });
        let mut body = DocxBody::default();
        body.blocks.push(DocxBlock::Paragraph(para));

        let cursor = insert_paragraph_break(
            &mut body,
            CursorPos {
                page: 0,
                para: 0,
                line: 0,
                char_idx: 1,
                x: 104.0,
                y: 96.0,
            },
            Some(BlockPath::BodyBlock(0)),
        );
        assert_eq!((cursor.para, cursor.char_idx), (1, 0));
        let DocxBlock::Paragraph(next) = &body.blocks[1] else {
            panic!("Enter must insert a paragraph after the current one");
        };
        assert_eq!(
            (
                next.properties.num_id,
                next.properties.ilvl,
                next.style_id.as_deref()
            ),
            (Some(1), Some(2), Some("ListParagraph")),
            "the new paragraph carries the list and the style"
        );
        assert!(
            next.runs.len() == 1 && next.runs[0].text.is_empty(),
            "and starts empty"
        );
        let DocxBlock::Paragraph(first) = &body.blocks[0] else {
            panic!("untouched")
        };
        assert_eq!(first.runs[0].text, "a");
    }

    /// A selection spreads a list or indent command over every paragraph it touches (Word),
    /// `shading` and `borders` are paragraph format keys: they land on the caret's paragraph
    /// (`w:shd` hex, `w:pBdr` sides), `none` removes them, and the layout carries both.
    #[test]
    fn shading_and_borders_keys_reach_the_caret_paragraph_and_the_layout() {
        use wo_ooxml::model::{DocxBlock, DocxRun, OoxmlDocument};

        let doc_handle = 4343u32;
        let mut para = DocxParagraph::default();
        para.runs.push(DocxRun {
            text: "abc def".into(),
            ..Default::default()
        });
        DOC_MODEL_STORE
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .unwrap()
            .insert(
                doc_handle,
                OoxmlDocument {
                    format: wo_ooxml::model::OoxmlFormat::Unknown,
                    version: "1.0".to_string(),
                    content_types: Vec::new(),
                    main_part: None,
                    shared_strings: Vec::new(),
                    part_count: 0,
                    core_properties: Default::default(),
                    relationships: Vec::new(),
                    docx_body: Some(DocxBody {
                        blocks: vec![DocxBlock::Paragraph(para)],
                        ..Default::default()
                    }),
                    xlsx_workbook: None,
                },
            );
        set_cursor(
            doc_handle,
            CursorPos {
                page: 0,
                para: 0,
                line: 0,
                char_idx: 2,
                x: 104.0,
                y: 96.0,
            },
        );

        apply_formatting(
            doc_handle,
            r##"{"shading":"#ffff00","borders":"box"}"##,
            "A4",
            "portrait",
            72.0,
        )
        .expect("layout json");
        let body = extract_body(doc_handle).expect("body");
        let DocxBlock::Paragraph(p) = &body.blocks[0] else {
            panic!("paragraph");
        };
        assert_eq!(p.properties.shading.as_deref(), Some("FFFF00"));
        let sides = p.properties.borders.as_ref().expect("borders");
        let top = sides.top.as_ref().expect("top");
        assert_eq!(
            (top.style.as_str(), top.size, top.color.as_deref()),
            ("single", Some(8), Some("000000"))
        );
        assert!(sides.right.is_some() && sides.bottom.is_some() && sides.left.is_some());

        // The layout carries both to the painter.
        let mut engine = LayoutEngine::new();
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        assert_eq!(
            pages[0].paragraphs[0].shading,
            Some(wo_renderer::color::Color::new(1.0, 1.0, 0.0, 1.0))
        );
        assert_eq!(pages[0].paragraphs[0].borders, Some([true; 4]));

        // `none` removes both.
        apply_formatting(
            doc_handle,
            r##"{"shading":"none","borders":"none"}"##,
            "A4",
            "portrait",
            72.0,
        )
        .expect("layout json");
        let body = extract_body(doc_handle).expect("body");
        let DocxBlock::Paragraph(p) = &body.blocks[0] else {
            panic!("paragraph");
        };
        assert!(p.properties.shading.is_none() && p.properties.borders.is_none());
        let pages = engine.layout_document(&body, "A4", "portrait", 72.0);
        let laid = &pages[0].paragraphs[0];
        assert!(laid.shading.is_none() && laid.borders.is_none());

        release_document(doc_handle).ok();
    }

    /// and the ranged apply consumes the selection like a ranged character format.
    #[test]
    fn list_command_on_a_selection_covers_every_selected_paragraph() {
        use wo_ooxml::model::{DocxBlock, DocxRun, OoxmlDocument};

        let doc_handle = 4242u32;
        let text_para = |t: &str| {
            let mut p = DocxParagraph::default();
            p.runs.push(DocxRun {
                text: t.into(),
                ..Default::default()
            });
            DocxBlock::Paragraph(p)
        };
        DOC_MODEL_STORE
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .unwrap()
            .insert(
                doc_handle,
                OoxmlDocument {
                    format: wo_ooxml::model::OoxmlFormat::Unknown,
                    version: "1.0".to_string(),
                    content_types: Vec::new(),
                    main_part: None,
                    shared_strings: Vec::new(),
                    part_count: 0,
                    core_properties: Default::default(),
                    relationships: Vec::new(),
                    docx_body: Some(DocxBody {
                        blocks: vec![
                            text_para("a"),
                            text_para("b"),
                            text_para("c"),
                            text_para("d"),
                        ],
                        ..Default::default()
                    }),
                    xlsx_workbook: None,
                },
            );
        let at = |para: usize| CursorPos {
            page: 0,
            para,
            line: 0,
            char_idx: 1,
            x: 104.0,
            y: 96.0,
        };
        set_cursor(doc_handle, at(2));
        set_anchor(doc_handle, at(0));

        apply_structure_op(doc_handle, "ordered-list", "A4", "portrait", 72.0)
            .expect("layout json");
        let body = extract_body(doc_handle).expect("body");
        let num_ids: Vec<_> = body
            .blocks
            .iter()
            .map(|b| match b {
                DocxBlock::Paragraph(p) => p.properties.num_id,
                _ => None,
            })
            .collect();
        assert_eq!(
            num_ids,
            [Some(2), Some(2), Some(2), None],
            "paragraphs 0..=2 become the ordered list; the fourth stays"
        );
        assert!(
            get_anchor(doc_handle).is_none(),
            "the ranged apply consumed the selection"
        );

        // Without a selection only the cursor's paragraph changes.
        set_cursor(doc_handle, at(3));
        apply_structure_op(doc_handle, "indent", "A4", "portrait", 72.0).expect("layout json");
        let body = extract_body(doc_handle).expect("body");
        let levels: Vec<_> = body
            .blocks
            .iter()
            .map(|b| match b {
                DocxBlock::Paragraph(p) => p.properties.ilvl,
                _ => None,
            })
            .collect();
        assert_eq!(levels, [Some(0), Some(0), Some(0), Some(1)]);

        release_document(doc_handle).ok();
    }

    #[test]
    fn navigation_outline_and_text_come_from_the_model_paragraph() {
        // The model: a heading paragraph (outline_level, as the Heading buttons set it) and a
        // plain one. The laid-out paragraphs point at them via their block paths.
        let mut body = DocxBody::default();
        body.blocks.push(DocxBlock::Paragraph(DocxParagraph {
            runs: vec![DocxRun {
                text: "Top".into(),
                ..Default::default()
            }],
            properties: DocxParagraphProperties {
                outline_level: Some(1),
                ..Default::default()
            },
            ..Default::default()
        }));
        body.blocks.push(DocxBlock::Paragraph(DocxParagraph {
            runs: vec![DocxRun {
                text: "a".repeat(120),
                ..Default::default()
            }],
            ..Default::default()
        }));
        let laid = |path: BlockPath, style_id: Option<&str>| LaidOutParagraph {
            shading: None,
            borders: None,
            lines: Vec::new(),
            y: 96.0,
            height: 18.0,
            style_id: style_id.map(str::to_string),
            path,
            list_marker: None,
            marker_x: 0.0,
            marker_font_size_pt: 0.0,
        };

        // outline_level wins, text is the model run text.
        let (level, text) =
            paragraph_outline_and_text(&body, &laid(BlockPath::BodyBlock(0), Some("Heading1")));
        assert_eq!(level, Some(1));
        assert_eq!(text, "Top");

        // No outline_level → style fallback; the text is truncated at 80 characters.
        let (level, text) =
            paragraph_outline_and_text(&body, &laid(BlockPath::BodyBlock(1), Some("Heading 2")));
        assert_eq!(level, Some(2));
        assert_eq!(text.chars().count(), 80);

        // Neither → null level (the JSON gets `null`), text still the run text.
        let (level, text) =
            paragraph_outline_and_text(&body, &laid(BlockPath::BodyBlock(1), Some("Normal")));
        assert_eq!(level, None);
        assert_eq!(text, "a".repeat(80));

        // No model paragraph at the path at all: level from the laid-out style, glyphs as text.
        let (level, text) =
            paragraph_outline_and_text(&body, &laid(BlockPath::BodyBlock(9), Some("heading3")));
        assert_eq!(level, Some(3));
        assert_eq!(text, "");
        let (level, _) = paragraph_outline_and_text(&body, &laid(BlockPath::BodyBlock(9), None));
        assert_eq!(level, None);
    }

    #[test]
    fn test_release_nonexistent_document() {
        // Should not panic
        let result = release_document(99999);
        assert!(result.is_ok());
    }

    /// Change case: a selection transforms exactly its chars (a run keeps its formatting),
    /// a bare caret takes its word — the one just left of an end-of-text caret — and every
    /// kind has Word's meaning.
    #[test]
    fn change_case_follows_the_selection_or_the_caret_word() {
        const BLANK: &[u8] = include_bytes!("../../../../assets/templates/new/de-DE/new.docx");
        let (sz, or, m) = ("A4", "portrait", 72.0);
        let h = create_document(BLANK, "docx").unwrap();
        insert_text(h, "hello world", sz, or, m).unwrap();
        let at = |char_idx: usize| CursorPos {
            page: 0,
            para: 0,
            line: 0,
            char_idx,
            x: 104.0,
            y: 96.0,
        };
        let text = || -> String {
            let body = extract_body(h).expect("body");
            body.blocks
                .iter()
                .flat_map(|b| match b {
                    DocxBlock::Paragraph(p) => {
                        p.runs.iter().map(|r| r.text.clone()).collect::<Vec<_>>()
                    }
                    _ => Vec::new(),
                })
                .collect()
        };
        // Ranged: chars 0..5 of the one run, then the anchor clears like any ranged apply.
        set_selection_anchor(h, 0, 0);
        set_cursor(h, at(5));
        apply_structure_op(h, "change-case-upper", sz, or, m).expect("layout json");
        assert_eq!(text(), "HELLO world");
        // A bare caret before the space takes the word to its LEFT.
        apply_structure_op(h, "change-case-lower", sz, or, m).expect("layout json");
        assert_eq!(text(), "hello world");
        // A bare caret at the end of "hello world" → the word to the left.
        set_cursor(h, at(11));
        // Bare caret at the end of "hello world" → the word to the left.
        apply_structure_op(h, "change-case-title", sz, or, m).expect("layout json");
        assert_eq!(text(), "hello World");
        apply_structure_op(h, "change-case-toggle", sz, or, m).expect("layout json");
        assert_eq!(text(), "hello wORLD");
        apply_structure_op(h, "change-case-sentence", sz, or, m).expect("layout json");
        assert_eq!(text(), "hello World");
        apply_structure_op(h, "change-case-lower", sz, or, m).expect("layout json");
        assert_eq!(text(), "hello world");
        assert_eq!(change_case("ab CD-ef gh", "title"), "Ab Cd-Ef Gh");
        assert_eq!(change_case(" ab cd", "sentence"), " Ab cd");
    }

    /// List levels: the gallery sets 1..4 (the model's `ilvl` is 0-based), promote / demote
    /// step and saturate, the level is readable for a status, and a plain paragraph refuses.
    #[test]
    fn list_levels_set_step_and_refuse_non_lists() {
        const BLANK: &[u8] = include_bytes!("../../../../assets/templates/new/de-DE/new.docx");
        let (sz, or, m) = ("A4", "portrait", 72.0);
        let h = create_document(BLANK, "docx").unwrap();
        insert_text(h, "item", sz, or, m).unwrap();
        let refuses = |op: &str| {
            let err = apply_structure_op(h, op, sz, or, m).expect_err("not a list");
            assert!(err.contains("not a list"), "{err:?}");
        };
        refuses("list-demote");
        assert!(get_caret_list_level(h).is_err());
        apply_structure_op(h, "bullet-list", sz, or, m).expect("layout json");
        assert_eq!(get_caret_list_level(h).unwrap(), 1);
        apply_structure_op(h, "list-demote", sz, or, m).expect("layout json");
        assert_eq!(get_caret_list_level(h).unwrap(), 2);
        apply_structure_op(h, "list-level-4", sz, or, m).expect("layout json");
        assert_eq!(get_caret_list_level(h).unwrap(), 4);
        apply_structure_op(h, "list-promote", sz, or, m).expect("layout json");
        assert_eq!(get_caret_list_level(h).unwrap(), 3);
        apply_structure_op(h, "list-promote", sz, or, m).expect("layout json");
        apply_structure_op(h, "list-promote", sz, or, m).expect("layout json");
        assert_eq!(get_caret_list_level(h).unwrap(), 1);
        apply_structure_op(h, "list-promote", sz, or, m).expect("layout json");
        assert_eq!(get_caret_list_level(h).unwrap(), 1, "saturates at level 1");
    }

    /// `get_run_formatting` at end-of-text: caret-only applies land on the run the caret is
    /// in, and right after typing that is the text run itself. Reports the run that ENDS at
    /// the caret when the one starting there is empty (the "next char" run after a split).
    /// (Host canvases have no fonts, so this is a model-state test; pixels are the gate's job.)
    #[test]
    fn run_formatting_at_end_of_text_reports_the_text_run() {
        const BLANK: &[u8] = include_bytes!("../../../../assets/templates/new/de-DE/new.docx");
        let (sz, or, m) = ("A4", "portrait", 72.0);
        let h = create_document(BLANK, "docx").unwrap();
        insert_text(h, "sample text", sz, or, m).unwrap();
        set_selection_anchor(h, 0, 0);
        apply_formatting(h, r#"{"fontSize":40}"#, sz, or, m).unwrap();
        let fmt = || -> serde_json::Value {
            serde_json::from_str(&get_run_formatting(h).unwrap()).unwrap()
        };
        assert_eq!(fmt()["fontSize"], 40, "ranged apply: the text run");
        // The ranged apply cleared the anchor (editor convention) — a second apply is
        // caret-only, and the caret at end-of-text is still in the text run.
        apply_formatting(h, r#"{"textColor":"ff0000"}"#, sz, or, m).unwrap();
        assert_eq!(fmt()["fontSize"], 40, "text run keeps its size");
        assert_eq!(
            fmt()["textColor"],
            "ff0000",
            "caret at end of text = still the text run"
        );
        release_document(h).ok();
    }

    /// The regression the step-back above must NOT cause: on a blank document (two empty runs)
    /// bold-then-type must still bold the typed character, and the probe must say so.
    #[test]
    fn bold_then_type_on_a_blank_document_is_reported_bold() {
        const BLANK: &[u8] = include_bytes!("../../../../assets/templates/new/de-DE/new.docx");
        let (sz, or, m) = ("A4", "portrait", 72.0);
        let h = create_document(BLANK, "docx").unwrap();
        let fmt = || -> serde_json::Value {
            serde_json::from_str(&get_run_formatting(h).unwrap()).unwrap()
        };
        assert_eq!(fmt()["bold"], false, "blank: nothing is bold");
        apply_formatting(h, r#"{"bold":true}"#, sz, or, m).unwrap();
        insert_text(h, "x", sz, or, m).unwrap();
        assert_eq!(
            fmt()["bold"],
            true,
            "the character typed after bold is bold"
        );
        release_document(h).ok();
    }

    /// One body, one paragraph, one run — the smallest document the dialog formats.
    fn body_with_paragraph() -> DocxBody {
        let mut body = DocxBody::default();
        let mut para = DocxParagraph::default();
        para.runs.push(DocxRun {
            text: "paragraph dialog fmt".to_string(),
            ..Default::default()
        });
        body.blocks.push(DocxBlock::Paragraph(para));
        body
    }

    /// DD-PARAGRAPH: the Paragraph dialog's fmt JSON lands on the model — indents
    /// (twips), the special indent, the keep flags, orphan/contextual control, the
    /// line rule — and clears the verbatim pPr capture so a serialize keeps them.
    #[test]
    fn paragraph_dialog_fmt_keys_land_on_the_model_and_survive_a_roundtrip() {
        let h = next_doc_handle();
        let doc = OoxmlDocument {
            format: wo_ooxml::model::OoxmlFormat::Unknown,
            version: "1.0".to_string(),
            content_types: Vec::new(),
            main_part: None,
            shared_strings: Vec::new(),
            part_count: 0,
            core_properties: Default::default(),
            relationships: Vec::new(),
            docx_body: Some(body_with_paragraph()),
            xlsx_workbook: None,
        };
        let model_store = DOC_MODEL_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        model_store.lock().unwrap().insert(h, doc);
        set_cursor(h, CursorPos::default());

        apply_formatting(
            h,
            r#"{"indLeft":1134,"indRight":567,"hanging":567,
                "spacingBefore":113,"spacingAfter":170,
                "lineSpacing":480,"spacingRule":"atLeast",
                "keepNext":true,"keepLines":true,"widowControl":true,
                "contextualSpacing":true,"pageBreakBefore":false,
                "align":"justify"}"#,
            "A4",
            "portrait",
            72.0,
        )
        .expect("apply");
        let body = extract_body(h).expect("body");
        let DocxBlock::Paragraph(p) = &body.blocks[0] else {
            panic!("paragraph block");
        };
        let pr = &p.properties;
        assert_eq!(pr.indent_left, Some(1134));
        assert_eq!(pr.indent_right, Some(567));
        assert_eq!(
            pr.indent_hanging,
            Some(567),
            "hanging wins, firstLine cleared"
        );
        assert_eq!(pr.indent_first_line, None);
        assert_eq!(pr.spacing_before, Some(113));
        assert_eq!(pr.spacing_after, Some(170));
        assert_eq!(pr.spacing_line, Some(480));
        assert_eq!(
            pr.spacing_line_rule,
            Some(wo_ooxml::model::LineSpacingRule::AtLeast)
        );
        assert!(pr.keep_next && pr.keep_lines);
        assert_eq!(pr.widow_control, Some(true));
        assert!(pr.contextual_spacing);
        assert_eq!(pr.alignment, Some(wo_ooxml::model::TextAlignment::Both));
        assert!(p.raw_ppr.is_none(), "a typed pPr edit clears the capture");

        // The serializer writes what the dialog set (raw_ppr is gone, typed wins):
        // a parse of the re-serialized bytes carries the same typed properties.
        let bytes = wo_ooxml::OoxmlSerializer::new()
            .serialize(&wo_ooxml::model::OoxmlDocument {
                format: wo_ooxml::model::OoxmlFormat::Unknown,
                version: "1.0".to_string(),
                content_types: Vec::new(),
                main_part: None,
                shared_strings: Vec::new(),
                part_count: 0,
                core_properties: Default::default(),
                relationships: Vec::new(),
                docx_body: Some(extract_body(h).unwrap()),
                xlsx_workbook: None,
            })
            .expect("serialize");
        let back = wo_ooxml::OoxmlParser::new()
            .parse(&bytes)
            .expect("re-parse");
        let pr2 = &back.docx_body.as_ref().expect("body").blocks[0];
        let DocxBlock::Paragraph(p2) = pr2 else {
            panic!("paragraph block");
        };
        let q = &p2.properties;
        assert_eq!(
            q.indent_right,
            Some(567),
            "the right indent survives a roundtrip"
        );
        assert_eq!(q.indent_hanging, Some(567), "the hanging indent survives");
        assert!(q.keep_next && q.keep_lines);
        assert_eq!(q.widow_control, Some(true));
        assert!(q.contextual_spacing);
        release_document(h).ok();
    }

    #[test]
    fn test_apply_formatting_empty_body() {
        // Apply formatting to a valid (but empty) body should fail
        let doc_handle = 8888u32;
        let doc = OoxmlDocument {
            format: wo_ooxml::model::OoxmlFormat::Unknown,
            version: "1.0".to_string(),
            content_types: Vec::new(),
            main_part: None,
            shared_strings: Vec::new(),
            part_count: 0,
            core_properties: Default::default(),
            relationships: Vec::new(),
            docx_body: Some(DocxBody::default()),
            xlsx_workbook: None,
        };
        let model_store = DOC_MODEL_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        let mut ms = model_store.lock().unwrap();
        ms.insert(doc_handle, doc);
        drop(ms);
        set_cursor(doc_handle, CursorPos::default());

        let result = apply_formatting(doc_handle, r##"{"bold": true}"##, "A4", "portrait", 72.0);
        assert!(result.is_err(), "Empty body should fail");

        // Cleanup
        release_document(doc_handle).ok();
    }

    #[test]
    fn test_congruence_fmt_edits_clear_raw_captures() {
        // Formatting edits must drop the verbatim rPr/pPr captures, otherwise
        // the raw XML would shadow the typed properties at save time.
        let doc_handle = 6666u32;
        let doc = OoxmlDocument {
            format: wo_ooxml::model::OoxmlFormat::Unknown,
            version: "1.0".to_string(),
            content_types: Vec::new(),
            main_part: None,
            shared_strings: Vec::new(),
            part_count: 0,
            core_properties: Default::default(),
            relationships: Vec::new(),
            docx_body: Some(DocxBody {
                blocks: vec![DocxBlock::Paragraph(DocxParagraph {
                    raw_ppr: Some(
                        "<w:pPr><w:numPr><w:ilvl w:val=\"0\"/><w:numId w:val=\"1\"/></w:numPr></w:pPr>"
                            .to_string(),
                    ),
                    runs: vec![DocxRun {
                        text: "hello".to_string(),
                        raw_rpr: Some(
                            "<w:rPr><w:rFonts w:ascii=\"Foo\"/><w:shd/></w:rPr>".to_string(),
                        ),
                        ..Default::default()
                    }],
                    ..Default::default()
                })],
                ..Default::default()
            }),
            xlsx_workbook: None,
        };
        let model_store = DOC_MODEL_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        model_store.lock().unwrap().insert(doc_handle, doc);
        set_cursor(doc_handle, CursorPos::default());

        apply_formatting(
            doc_handle,
            r##"{"bold": true, "align": "center"}"##,
            "A4",
            "portrait",
            72.0,
        )
        .expect("apply_formatting should succeed");

        let body = extract_body(doc_handle).expect("body present after edit");
        let para = body.paragraphs()[0];
        assert!(para.raw_ppr.is_none(), "paragraph edit must clear raw_ppr");
        assert_eq!(
            para.properties.alignment,
            Some(wo_ooxml::model::TextAlignment::Center)
        );
        let run = &para.runs[0];
        assert!(run.raw_rpr.is_none(), "run edit must clear raw_rpr");
        assert!(run.bold, "typed bold must be set");

        // Cleanup
        release_document(doc_handle).ok();
    }

    #[test]
    fn test_get_run_formatting_empty() {
        let doc_handle = 7777u32;
        let doc = OoxmlDocument {
            format: wo_ooxml::model::OoxmlFormat::Unknown,
            version: "1.0".to_string(),
            content_types: Vec::new(),
            main_part: None,
            shared_strings: Vec::new(),
            part_count: 0,
            core_properties: Default::default(),
            relationships: Vec::new(),
            docx_body: Some(DocxBody::default()),
            xlsx_workbook: None,
        };
        let model_store = DOC_MODEL_STORE.get_or_init(|| Mutex::new(HashMap::new()));
        let mut ms = model_store.lock().unwrap();
        ms.insert(doc_handle, doc);
        drop(ms);
        set_cursor(doc_handle, CursorPos::default());

        let result = get_run_formatting(doc_handle);
        assert!(result.is_ok());
        let json = result.unwrap();
        assert_eq!(json, "{}", "Empty body should return empty object");

        // Cleanup
        release_document(doc_handle).ok();
    }

    // ── Uniform WASM export convention (§2.3) tests ───────────────

    #[test]
    fn test_create_model_stub() {
        let bytes = br#"["Hello", "World"]"#;
        let handle = create_model(bytes, "stub").unwrap();
        assert!(
            handle < 2000,
            "stub handles live below the pdf range (>=2000)"
        );
        release_stub_model(handle).ok();
    }

    #[test]
    fn test_create_model_empty_bytes() {
        let result = create_model(&[], "stub");
        assert!(result.is_err());
    }

    #[test]
    fn test_create_model_unsupported_format() {
        let result = create_model(b"[]", "ods");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Unsupported format"));
    }

    #[test]
    fn test_apply_op_insert_and_read_back() {
        // Acceptance: JS inserts 1 op, reads back 1 paragraph.
        let bytes = br#"[""]"#;
        let handle = create_model(bytes, "stub").unwrap();

        // Insert "Hello" at para 0, char 0.
        let op =
            r#"{"op":"insert","at":{"kind":"text","para":0,"run":0,"char":0},"content":"Hello"}"#;
        apply_op(handle, op).unwrap();

        // Read back.
        let out = model_to_bytes(handle).unwrap();
        let paragraphs: Vec<String> = serde_json::from_slice(&out).unwrap();
        assert_eq!(paragraphs.len(), 1);
        assert_eq!(paragraphs[0], "Hello");

        release_stub_model(handle).ok();
    }

    #[test]
    fn test_apply_op_delete() {
        let bytes = br#"["ABCDE"]"#;
        let handle = create_model(bytes, "stub").unwrap();

        let op = r#"{"op":"delete","range":{"start":{"kind":"text","para":0,"run":0,"char":1},"end":{"kind":"text","para":0,"run":0,"char":3}}}"#;
        apply_op(handle, op).unwrap();

        let out = model_to_bytes(handle).unwrap();
        let paragraphs: Vec<String> = serde_json::from_slice(&out).unwrap();
        assert_eq!(paragraphs[0], "ADE");

        release_stub_model(handle).ok();
    }

    #[test]
    fn test_apply_op_replace() {
        let bytes = br#"["ABCD"]"#;
        let handle = create_model(bytes, "stub").unwrap();

        let op = r#"{"op":"replace","at":{"kind":"text","para":0,"run":0,"char":1},"content":"X"}"#;
        apply_op(handle, op).unwrap();

        let out = model_to_bytes(handle).unwrap();
        let paragraphs: Vec<String> = serde_json::from_slice(&out).unwrap();
        assert_eq!(paragraphs[0], "AXCD");

        release_stub_model(handle).ok();
    }

    #[test]
    fn test_apply_op_format_no_op() {
        let bytes = br#"["Hello"]"#;
        let handle = create_model(bytes, "stub").unwrap();

        let op = r#"{"op":"format","range":{"start":{"kind":"text","para":0,"run":0,"char":0},"end":{"kind":"text","para":0,"run":0,"char":5}},"attrs":{"bold":true}}"#;
        apply_op(handle, op).unwrap();

        let out = model_to_bytes(handle).unwrap();
        let paragraphs: Vec<String> = serde_json::from_slice(&out).unwrap();
        assert_eq!(paragraphs[0], "Hello"); // unchanged

        release_stub_model(handle).ok();
    }

    #[test]
    fn test_apply_op_invalid_json() {
        let bytes = br#"["A"]"#;
        let handle = create_model(bytes, "stub").unwrap();

        let result = apply_op(handle, "not json");
        assert!(result.is_err());

        release_stub_model(handle).ok();
    }

    #[test]
    fn test_apply_op_empty_json() {
        let bytes = br#"["A"]"#;
        let handle = create_model(bytes, "stub").unwrap();

        let result = apply_op(handle, "");
        assert!(result.is_err());

        release_stub_model(handle).ok();
    }

    #[test]
    fn test_model_to_bytes_nonexistent_handle() {
        let result = model_to_bytes(99999);
        assert!(result.is_err());
    }

    #[test]
    fn test_layout_and_render_layout_only() {
        let bytes = br#"["Hello world", "Second line"]"#;
        let handle = create_model(bytes, "stub").unwrap();

        let opts = r#"{"width":794,"height":1123,"fontSize":12,"marginPt":72}"#;
        let json = layout_and_render(handle, opts, 0).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();

        assert!(parsed["pages"].is_array());
        let pages = parsed["pages"].as_array().unwrap();
        assert_eq!(pages.len(), 1);
        assert_eq!(pages[0]["width"], 794);
        let paras = pages[0]["paragraphs"].as_array().unwrap();
        assert_eq!(paras.len(), 2);

        release_stub_model(handle).ok();
    }

    #[test]
    fn test_layout_and_render_with_canvas() {
        let bytes = br#"["Hello"]"#;
        let handle = create_model(bytes, "stub").unwrap();
        let canvas = create_canvas(100, 100);

        let opts = r#"{"width":100,"height":100,"fontSize":12,"marginPt":10}"#;
        let json = layout_and_render(handle, opts, canvas).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(parsed["pages"].is_array());

        // Verify canvas has content (white background was painted).
        let pixels = get_pixel_data(canvas).unwrap();
        assert_eq!(pixels.len(), 100 * 100 * 4);

        release_canvas(canvas).ok();
        release_stub_model(handle).ok();
    }

    #[test]
    fn test_layout_and_render_nonexistent_handle() {
        let opts = r#"{}"#;
        let result = layout_and_render(99999, opts, 0);
        assert!(result.is_err());
    }

    #[test]
    fn test_release_stub_model_nonexistent() {
        // Should not panic.
        assert!(release_stub_model(99999).is_ok());
    }

    #[test]
    fn test_full_roundtrip_create_apply_serialize() {
        // End-to-end: create → apply multiple ops → serialize → verify.
        let bytes = br#"[""]"#;
        let handle = create_model(bytes, "stub").unwrap();

        // Insert "Hello" at para 0.
        apply_op(
            handle,
            r#"{"op":"insert","at":{"kind":"text","para":0,"run":0,"char":0},"content":"Hello"}"#,
        )
        .unwrap();

        // Insert " world" at para 0, char 5.
        apply_op(
            handle,
            r#"{"op":"insert","at":{"kind":"text","para":0,"run":0,"char":5},"content":" world"}"#,
        )
        .unwrap();

        // Serialize and verify.
        let out = model_to_bytes(handle).unwrap();
        let paragraphs: Vec<String> = serde_json::from_slice(&out).unwrap();
        assert_eq!(paragraphs[0], "Hello world");

        // Layout and verify structure.
        let layout_json = layout_and_render(
            handle,
            r#"{"width":794,"height":1123,"fontSize":12,"marginPt":72}"#,
            0,
        )
        .unwrap();
        let layout: serde_json::Value = serde_json::from_str(&layout_json).unwrap();
        assert!(!layout["pages"].as_array().unwrap()[0]["paragraphs"]
            .as_array()
            .unwrap()[0]["lines"][0]["chars"]
            .as_array()
            .unwrap()
            .is_empty());

        release_stub_model(handle).ok();
    }

    #[test]
    fn test_create_model_invalid_json() {
        let result = create_model(b"not json", "stub");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Invalid stub model JSON"));
    }

    // ── WASM Spellchecker tests (SP-4) ─────────────────────────────

    fn mini_aff() -> &'static str {
        r#"
REP 1
REP ph f
TRY esianrtolcdugmphbyfvkwz
SFX N Y 1
SFX N e ness e
"#
    }

    fn mini_dic() -> &'static str {
        "5\nhello\nworld\nfine/N\nrun\nproject"
    }

    // The spell tests share the "test" dictionary in the global
    // SPELL_DICT_STORE / SPELL_USER_DICT_STORE and run on parallel threads;
    // spell_check_word fails open when a concurrent test releases the dict
    // mid-check. Serialize them.
    static SPELL_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn spell_lock() -> std::sync::MutexGuard<'static, ()> {
        SPELL_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn spell_test_load_dictionary() {
        let _lock = spell_lock();
        let aff = mini_aff();
        let dic = mini_dic();
        let result = spell_load_dictionary(aff.as_bytes(), dic.as_bytes(), "test");
        assert!(result.is_ok());
        // Cleanup.
        spell_release("test").ok();
    }

    #[test]
    fn spell_test_load_empty_aff_fails() {
        let _lock = spell_lock();
        let result = spell_load_dictionary(&[], b"hello", "test");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("aff_bytes are empty"));
    }

    #[test]
    fn spell_test_load_empty_dic_fails() {
        let _lock = spell_lock();
        let result = spell_load_dictionary(b"SET UTF-8", &[], "test");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("dic_bytes are empty"));
    }

    #[test]
    fn spell_test_check_word_correct() {
        let _lock = spell_lock();
        spell_load_dictionary(mini_aff().as_bytes(), mini_dic().as_bytes(), "test").unwrap();
        assert!(spell_check_word("hello", "test"));
        assert!(spell_check_word("Hello", "test")); // case-insensitive
        assert!(spell_check_word("world", "test"));
        spell_release("test").ok();
    }

    #[test]
    fn spell_test_check_word_misspelled() {
        let _lock = spell_lock();
        spell_load_dictionary(mini_aff().as_bytes(), mini_dic().as_bytes(), "test").unwrap();
        assert!(!spell_check_word("helo", "test"));
        assert!(!spell_check_word("xyzzy", "test"));
        spell_release("test").ok();
    }

    #[test]
    fn spell_test_check_word_no_dict_loaded() {
        let _lock = spell_lock();
        // Fail-open: returns true when no dictionary is loaded.
        assert!(spell_check_word("anything", "nonexistent-lang"));
    }

    #[test]
    fn spell_test_suggest() {
        let _lock = spell_lock();
        spell_load_dictionary(mini_aff().as_bytes(), mini_dic().as_bytes(), "test").unwrap();
        let suggestions_json = spell_suggest("helo", "test");
        let suggestions: Vec<String> = serde_json::from_str(&suggestions_json).expect("valid JSON");
        assert!(
            suggestions.contains(&String::from("hello")),
            "got: {suggestions:?}"
        );
        spell_release("test").ok();
    }

    #[test]
    fn spell_test_suggest_correct_word_empty() {
        let _lock = spell_lock();
        spell_load_dictionary(mini_aff().as_bytes(), mini_dic().as_bytes(), "test").unwrap();
        let suggestions_json = spell_suggest("hello", "test");
        let suggestions: Vec<String> = serde_json::from_str(&suggestions_json).expect("valid JSON");
        assert!(suggestions.is_empty());
        spell_release("test").ok();
    }

    #[test]
    fn spell_test_suggest_no_dict_loaded() {
        let _lock = spell_lock();
        let suggestions_json = spell_suggest("helo", "nonexistent-lang");
        let suggestions: Vec<String> = serde_json::from_str(&suggestions_json).expect("valid JSON");
        assert!(suggestions.is_empty());
    }

    #[test]
    fn spell_test_check_text() {
        let _lock = spell_lock();
        spell_load_dictionary(mini_aff().as_bytes(), mini_dic().as_bytes(), "test").unwrap();
        let results_json = spell_check_text("hello wrld foo", "test");
        let results: Vec<serde_json::Value> =
            serde_json::from_str(&results_json).expect("valid JSON");
        // "wrld" is misspelled, "hello" and "foo" are correct or unknown.
        let misspelled: Vec<&str> = results.iter().filter_map(|r| r["word"].as_str()).collect();
        assert!(misspelled.contains(&"wrld"), "got: {misspelled:?}");
        // "hello" should NOT be in the results.
        assert!(!misspelled.contains(&"hello"));
        spell_release("test").ok();
    }

    #[test]
    fn spell_test_user_dict_override() {
        let _lock = spell_lock();
        spell_load_dictionary(mini_aff().as_bytes(), mini_dic().as_bytes(), "test").unwrap();
        // "xyzzy" is not in the dictionary.
        assert!(!spell_check_word("xyzzy", "test"));
        // Add it to user dict.
        spell_add_to_user_dict("xyzzy", "test");
        // Now it should pass.
        assert!(spell_check_word("xyzzy", "test"));
        spell_release("test").ok();
    }

    #[test]
    fn spell_test_user_dict_case_insensitive() {
        let _lock = spell_lock();
        spell_load_dictionary(mini_aff().as_bytes(), mini_dic().as_bytes(), "test").unwrap();
        spell_add_to_user_dict("CustomWord", "test");
        assert!(spell_check_word("customword", "test"));
        assert!(spell_check_word("CUSTOMWORD", "test"));
        spell_release("test").ok();
    }

    #[test]
    fn spell_test_release_frees_resources() {
        let _lock = spell_lock();
        spell_load_dictionary(mini_aff().as_bytes(), mini_dic().as_bytes(), "test").unwrap();
        assert!(spell_check_word("hello", "test"));
        spell_release("test").unwrap();
        // After release, should fail-open.
        assert!(spell_check_word("hello", "test"));
    }

    #[test]
    fn spell_test_load_hyphenation() {
        let _lock = spell_lock();
        let patterns = "LEFTHYPHENMIN 2\nRIGHTHYPHENMIN 3\n.pr4o1j4e4c4t\n";
        let result = spell_load_hyphenation(patterns.as_bytes(), "test");
        assert!(result.is_ok());
        let points_json = spell_hyphenate("project", "test");
        let points: Vec<usize> = serde_json::from_str(&points_json).expect("valid JSON");
        assert_eq!(points, vec![4]); // proj-ect
        spell_release("test").ok();
    }

    #[test]
    fn spell_test_hyphenate_no_dict() {
        let _lock = spell_lock();
        let points_json = spell_hyphenate("project", "nonexistent");
        let points: Vec<usize> = serde_json::from_str(&points_json).expect("valid JSON");
        assert!(points.is_empty());
    }

    // ── Uniform WASM export convention (§2.3) tests for PDF ───────

    #[test]
    fn test_create_pdf_model_valid() {
        // Minimal valid PDF header
        let pdf_bytes = b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\nstartxref\n0\n%%EOF";
        let handle = create_model(pdf_bytes, "pdf").unwrap();
        assert!(handle >= 2000);
        release_pdf_model(handle).ok();
    }

    #[test]
    fn test_create_pdf_model_empty_bytes() {
        let result = create_model(&[], "pdf");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("empty"));
    }

    #[test]
    fn test_create_pdf_model_invalid_header() {
        let result = create_model(b"not a pdf", "pdf");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Invalid PDF header"));
    }

    #[test]
    fn test_create_pdf_model_empty_format() {
        let result = create_model(b"%PDF-1.4", "");
        assert!(result.is_err());
    }

    #[test]
    fn test_model_to_bytes_pdf() {
        let pdf_bytes = b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\nstartxref\n0\n%%EOF";
        let handle = create_model(pdf_bytes, "pdf").unwrap();
        let result = model_to_bytes(handle).unwrap();
        assert_eq!(result, pdf_bytes);
        release_pdf_model(handle).ok();
    }

    #[test]
    fn test_model_to_bytes_pdf_nonexistent() {
        let result = model_to_bytes(99999);
        assert!(result.is_err());
    }

    #[test]
    fn test_layout_and_render_pdf() {
        let pdf_bytes = b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\nstartxref\n0\n%%EOF";
        let handle = create_model(pdf_bytes, "pdf").unwrap();
        let opts = r#"{"width":794,"height":1123,"dpi":96,"page":0}"#;
        let json = layout_and_render(handle, opts, 0).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(parsed["pages"].is_array());
        assert!(parsed["pageCount"].is_number());
        release_pdf_model(handle).ok();
    }

    #[test]
    fn test_layout_and_render_pdf_nonexistent() {
        let opts = r#"{}"#;
        let result = layout_and_render(99999, opts, 0);
        assert!(result.is_err());
    }

    #[test]
    fn test_layout_and_render_pdf_with_canvas() {
        let pdf_bytes = b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\nstartxref\n0\n%%EOF";
        let handle = create_model(pdf_bytes, "pdf").unwrap();
        let c = create_canvas(800, 600);
        assert!(c > 0, "canvas creation should succeed");

        let opts = r#"{"width":800,"height":600,"dpi":96,"page":0}"#;
        let json = layout_and_render(handle, opts, c).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(parsed["pages"].is_array());
        assert!(parsed["pageCount"].is_number());

        // Verify canvas has pixel data (white background was painted)
        let pixels = get_pixel_data(c).unwrap();
        assert_eq!(pixels.len(), 800 * 600 * 4);

        release_canvas(c).ok();
        release_pdf_model(handle).ok();
    }

    #[test]
    fn test_release_pdf_model() {
        let pdf_bytes = b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\nstartxref\n0\n%%EOF";
        let handle = create_model(pdf_bytes, "pdf").unwrap();
        let result = release_pdf_model(handle);
        assert!(result.is_ok());
    }

    #[test]
    fn test_release_pdf_model_nonexistent() {
        let result = release_pdf_model(99999);
        assert!(result.is_ok()); // Should not panic
    }

    #[test]
    fn test_apply_op_pdf_not_supported() {
        let pdf_bytes = b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\ntrailer\n<<>>\nstartxref\n0\n%%EOF";
        let handle = create_model(pdf_bytes, "pdf").unwrap();
        let op =
            r#"{"op":"insert","at":{"kind":"text","para":0,"run":0,"char":0},"content":"test"}"#;
        let result = apply_op(handle, op);
        assert!(result.is_err());
        assert!(result
            .unwrap_err()
            .contains("PDF model does not support operations"));
        release_pdf_model(handle).ok();
    }

    #[test]
    fn test_create_model_pdf_with_pages() {
        // PDF with multiple page objects
        let pdf_bytes = b"%PDF-1.4\n1 0 obj\n<<>>\nendobj\n2 0 obj\n<<>>\nendobj\n/Type /Page\n3 0 obj\n/Type /Page\n4 0 obj\n/Type /Page\ntrailer\n<<>>\nstartxref\n0\n%%EOF";
        let handle = create_model(pdf_bytes, "pdf").unwrap();
        let json = layout_and_render(handle, r#"{"width":794,"height":1123,"page":0}"#, 0).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&json).unwrap();
        let page_count = parsed["pageCount"].as_u64().unwrap();
        assert!(page_count >= 1, "Should have at least 1 page");
        release_pdf_model(handle).ok();
    }

    #[test]
    fn test_create_model_unsupported_format_xlsx() {
        let result = create_model(b"[]", "ods");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Unsupported format"));
    }

    #[test]
    fn test_create_model_pptx_unsupported() {
        // PPTX format should be supported but fail with invalid data
        let result = create_model(b"not a zip", "pptx");
        assert!(result.is_err());
    }

    #[test]
    fn test_create_model_pptx_empty() {
        // Empty bytes should fail
        let result = create_model(b"", "pptx");
        assert!(result.is_err());
        // the global empty-bytes guard fires before the per-format message
        assert!(result.unwrap_err().contains("Model bytes are empty"));
    }

    #[test]
    fn test_create_model_format_message_includes_all_formats() {
        // Verify supported formats are listed in the error message
        let result = create_model(b"[]", "invalid");
        assert!(result.is_err());
        let err_msg = result.unwrap_err();
        assert!(err_msg.contains("stub"));
        assert!(err_msg.contains("pdf"));
        assert!(err_msg.contains("docx"));
        assert!(err_msg.contains("pptx"));
        assert!(err_msg.contains("xlsx"));
    }

    #[test]
    fn test_create_model_xlsx_valid() {
        // Test that XLSX format is now supported
        // For now, just test that it doesn't error on the format
        // A real test would need actual XLSX bytes
        let result = create_model(b"PK\x03\x04", "xlsx");
        // This will likely fail because b"PK\x03\x04" is not a valid XLSX
        // but it should at least recognize the format and try to parse it
        // The error should NOT be "Unsupported format"
        if let Err(err) = result {
            assert!(
                !err.contains("Unsupported format"),
                "XLSX should be a supported format, got error: {}",
                err
            );
        }
    }
}

#[cfg(test)]
mod clipboard_tests {
    use super::*;

    #[test]
    fn test_insert_char_at_cursor() {
        let mut body = DocxBody::default();
        // empty body → creates the first paragraph
        let c = insert_char_at_cursor(&mut body, CursorPos::default(), None, 'a');
        assert_eq!(body.paragraphs().len(), 1);
        assert_eq!(body.paragraphs()[0].runs[0].text, "a");
        assert_eq!(c.char_idx, 1);
        // append at the advanced cursor
        let c2 = insert_char_at_cursor(&mut body, c, Some(BlockPath::BodyBlock(0)), 'b');
        assert_eq!(body.paragraphs()[0].runs[0].text, "ab");
        assert_eq!(c2.char_idx, 2);
    }

    #[test]
    fn test_insert_char_mid_word() {
        let mut body = DocxBody::default();
        insert_char_at_cursor(&mut body, CursorPos::default(), None, 't');
        let mid = CursorPos {
            char_idx: 1,
            ..CursorPos::default()
        };
        // body has "t"; simulate cursor after first char of a 1-char para
        let c = insert_char_at_cursor(&mut body, mid, Some(BlockPath::BodyBlock(0)), 'e');
        let text = body.paragraphs()[0]
            .runs
            .iter()
            .map(|r| r.text.as_str())
            .collect::<String>();
        assert_eq!(text, "te");
        assert_eq!(c.char_idx, 2);
    }

    #[test]
    fn test_insert_paragraph_break() {
        let mut body = DocxBody::default();
        let c = insert_char_at_cursor(&mut body, CursorPos::default(), None, 'x');
        let c2 = insert_paragraph_break(&mut body, c, Some(BlockPath::BodyBlock(0)));
        assert_eq!(body.paragraphs().len(), 2);
        assert_eq!(c2.para, 1);
        assert_eq!(c2.char_idx, 0);
    }
}

/// Tests for the OForm role/fill/signer engine (`asc_addRole` family,
/// FX-R1). Inline because the task's file scope is lib.rs alone. Every
/// test uses its own document handles — the engine's stores are
/// process-global and the test threads share them.
#[cfg(test)]
mod oform_tests {
    use super::*;

    // ── serde wire contract (camelCase = OO asc_C* schema) ───────────

    #[test]
    fn asc_role_payload_round_trips_camel_case() {
        let role = AscRole {
            id: "role-1".to_string(),
            name: "Buyer".to_string(),
            color: "6C8EBF".to_string(),
            user: "uid-42".to_string(),
        };
        let s = serde_json::to_string(&role).expect("serialize");
        assert!(s.contains("\"id\":\"role-1\""), "wire: {s}");
        assert!(s.contains("\"name\":\"Buyer\""), "wire: {s}");
        assert!(s.contains("\"color\":\"6C8EBF\""), "wire: {s}");
        assert!(s.contains("\"user\":\"uid-42\""), "wire: {s}");
        assert!(
            !s.contains("role_id") && !s.contains("user_"),
            "no snake_case: {s}"
        );
        let back: AscRole = serde_json::from_str(&s).expect("deserialize");
        assert_eq!(back, role);
    }

    #[test]
    fn asc_signer_payload_round_trips_camel_case() {
        let signer = AscSigner {
            id: "signer-1".to_string(),
            name: "Ada Lovelace".to_string(),
            date: "2026-11-10T12:00:00Z".to_string(),
            image: "data:image/png;base64,AAA".to_string(),
        };
        let s = serde_json::to_string(&signer).expect("serialize");
        assert!(s.contains("\"id\":\"signer-1\""), "wire: {s}");
        assert!(s.contains("\"name\":\"Ada Lovelace\""), "wire: {s}");
        let back: AscSigner = serde_json::from_str(&s).expect("deserialize");
        assert_eq!(back, signer);
        assert!(s.contains("\"date\":\"2026-11-10T12:00:00Z\""), "wire: {s}");
    }

    #[test]
    fn field_fill_payload_uses_camel_case_wire() {
        let fill = OFormFieldFill {
            field_id: "field-1".to_string(),
            role_id: "role-1".to_string(),
            required: true,
            value: "Acme GmbH".to_string(),
            user_id: "uid-42".to_string(),
        };
        let s = serde_json::to_string(&fill).expect("serialize");
        assert!(s.contains("\"fieldId\":\"field-1\""), "wire: {s}");
        assert!(s.contains("\"roleId\":\"role-1\""), "wire: {s}");
        assert!(s.contains("\"userId\":\"uid-42\""), "wire: {s}");
    }

    // ── asc_addRole / asc_getAllRoles ────────────────────────────────

    #[test]
    fn add_role_assigns_ids_palette_colors_and_keeps_order() {
        const H: u32 = 4_010_001;
        let first = asc_add_role(H, " Buyer ", "").expect("first role");
        let first: AscRole = serde_json::from_str(&first).expect("canonical JSON");
        assert_eq!(first.id, "role-1");
        assert_eq!(first.name, "Buyer", "name is trimmed");
        assert_eq!(first.color, ROLE_COLORS[0], "empty color picks the palette");
        assert_eq!(first.user, "", "fresh roles start unassigned");

        let second = asc_add_role(H, "Seller", "FF7F00").expect("second role");
        let second: AscRole = serde_json::from_str(&second).expect("canonical JSON");
        assert_eq!(second.color, "FF7F00", "explicit color stored verbatim");

        let all = asc_get_all_roles(H).expect("roles list");
        let all: Vec<AscRole> = serde_json::from_str(&all).expect("array");
        assert_eq!(all, vec![first, second], "insertion order");
    }

    #[test]
    fn add_role_rejects_empty_and_duplicate_names() {
        const H: u32 = 4_020_001;
        asc_add_role(H, "Buyer", "").expect("seed");
        let dup = asc_add_role(H, "Buyer", "").unwrap_err();
        assert!(dup.contains("already in use"), "err: {dup}");
        let empty = asc_add_role(H, "   ", "").unwrap_err();
        assert!(empty.contains("must not be empty"), "err: {empty}");
        // A different document may reuse the name — uniqueness is per doc.
        asc_add_role(4_020_002, "Buyer", "").expect("other doc");
    }

    // ── asc_editRole / asc_removeRole ────────────────────────────────

    #[test]
    fn edit_role_patches_only_given_fields_and_validates() {
        const H: u32 = 4_030_001;
        let seeded = asc_add_role(H, "Buyer", "6C8EBF").expect("seed");
        let id: String = serde_json::from_str::<AscRole>(&seeded).expect("role").id;

        let patched = asc_edit_role(H, &id, r#"{"user":"uid-42"}"#).expect("patch user");
        let patched: AscRole = serde_json::from_str(&patched).expect("canonical JSON");
        assert_eq!(patched.user, "uid-42");
        assert_eq!(patched.name, "Buyer", "unpatched fields stay");
        assert_eq!(patched.color, "6C8EBF");

        let renamed = asc_edit_role(H, &id, r#"{"name":"  Seller  ","color":""}"#)
            .expect("rename + palette color");
        let renamed: AscRole = serde_json::from_str(&renamed).expect("canonical JSON");
        assert_eq!(renamed.name, "Seller");
        assert_eq!(renamed.color, ROLE_COLORS[0], "empty patch color → palette");
        assert_eq!(renamed.user, "uid-42", "still patched from before");

        assert!(asc_edit_role(H, "role-404", "{}").is_err(), "unknown id");
        let dup = asc_edit_role(H, &id, r#"{"user":""}"#);
        assert!(dup.is_ok(), "unassigning still works");
        asc_add_role(H, "Notary", "").expect("second role");
        let clash = asc_edit_role(H, &id, r#"{"name":"Notary"}"#).unwrap_err();
        assert!(clash.contains("already in use"), "err: {clash}");
    }

    #[test]
    fn remove_role_returns_payload_and_updates_list() {
        const H: u32 = 4_040_001;
        let seeded = asc_add_role(H, "Buyer", "").expect("seed");
        let id: String = serde_json::from_str::<AscRole>(&seeded).expect("role").id;

        let removed = asc_remove_role(H, &id).expect("remove");
        assert_eq!(
            serde_json::from_str::<AscRole>(&removed)
                .expect("json")
                .name,
            "Buyer"
        );

        assert_eq!(asc_get_all_roles(H).expect("list"), "[]");
        assert!(asc_remove_role(H, &id).is_err(), "second remove errors");
        assert!(
            asc_remove_role(4_040_002, &id).is_err(),
            "unknown doc errors"
        );
        // Freed ids may be reused: removing role-1 lets the next add take it.
        let again = asc_add_role(H, "Buyer", "").expect("re-add");
        assert_eq!(
            serde_json::from_str::<AscRole>(&again).expect("json").id,
            "role-1"
        );
    }

    // ── asc_canFillRole ──────────────────────────────────────────────

    #[test]
    fn can_fill_role_gates_on_assignment_and_protection() {
        const H: u32 = 4_050_001;
        let open = asc_add_role(H, "Open", "").expect("open role");
        let open: AscRole = serde_json::from_str(&open).expect("json");
        // Seed the assigned role through the public edit surface.
        let assigned = asc_add_role(H, "Closed", "").expect("assigned role");
        let assigned_id = serde_json::from_str::<AscRole>(&assigned).expect("json").id;
        asc_edit_role(H, &assigned_id, r#"{"user":"uid-42"}"#).expect("assign");

        assert!(
            asc_can_fill_role(H, &open.id, "uid-7").expect("bool"),
            "open role: anyone"
        );
        assert!(
            asc_can_fill_role(H, &open.id, "").expect("bool"),
            "open role: anonymous"
        );
        assert!(
            asc_can_fill_role(H, &assigned_id, "uid-42").expect("bool"),
            "assignee fills their role"
        );
        assert!(
            !asc_can_fill_role(H, &assigned_id, "uid-7").expect("bool"),
            "others cannot fill an assigned role"
        );
        assert!(
            !asc_can_fill_role(H, &assigned_id, "").expect("bool"),
            "anonymous cannot fill an assigned role"
        );
        assert!(
            !asc_can_fill_role(H, "role-404", "uid-42").expect("bool"),
            "unknown role is not fillable"
        );

        // Protection interplay: read-only and comment-only seal the form,
        // the dedicated fill-forms mode (and unsetting) reopens it.
        set_document_restriction(
            H,
            r#"{"mode":"readOnly","allowPrint":true,"allowCopy":true}"#,
        )
        .expect("restrict");
        assert!(
            !asc_can_fill_role(H, &open.id, "uid-7").expect("bool"),
            "readOnly seals every role"
        );
        set_document_restriction(H, r#"{"mode":"comment-only"}"#).expect("restrict");
        assert!(!asc_can_fill_role(H, &open.id, "uid-7").expect("bool"));
        set_document_restriction(H, r#"{"mode":"fill-forms"}"#).expect("restrict");
        assert!(
            asc_can_fill_role(H, &open.id, "uid-7").expect("bool"),
            "fill-forms mode exists for exactly this"
        );
        assert!(
            !asc_can_fill_role(H, &assigned_id, "uid-7").expect("bool"),
            "protection reopening does not bypass assignment"
        );
    }

    // ── asc_fillField / asc_getFillingStatus ─────────────────────────

    #[test]
    fn fill_field_enforces_gates_and_clears_on_empty_value() {
        const H: u32 = 4_060_001;
        let seeded = asc_add_role(H, "Buyer", "").expect("role");
        let id = serde_json::from_str::<AscRole>(&seeded).expect("json").id;

        let blob = asc_fill_field(H, "field-1", &id, "Acme GmbH", true, "uid-7")
            .expect("fill by anyone on an open role");
        let blob: OFormFieldFill = serde_json::from_str(&blob).expect("canonical JSON");
        assert_eq!(blob.value, "Acme GmbH");
        assert_eq!(blob.user_id, "uid-7");
        assert!(blob.required);

        assert!(
            asc_fill_field(H, "  ", &id, "x", false, "uid-7").is_err(),
            "blank field id rejected"
        );
        assert!(
            asc_fill_field(H, "field-1", "role-404", "x", false, "uid-7").is_err(),
            "unknown role rejected"
        );

        // Protection gating flows through the fill path too.
        set_document_restriction(H, r#"{"mode":"readOnly"}"#).expect("restrict");
        let denied = asc_fill_field(H, "field-1", &id, "sealed", true, "uid-7");
        assert!(denied.unwrap_err().contains("restricted"));
        set_document_restriction(H, r#"{"mode":"fill-forms"}"#).expect("reopen");

        // Assignment gating flows through the fill path too.
        let closed = asc_add_role(H, "Seller", "").expect("role");
        let closed_id = serde_json::from_str::<AscRole>(&closed).expect("json").id;
        asc_edit_role(H, &closed_id, r#"{"user":"uid-42"}"#).expect("assign");
        let denied = asc_fill_field(H, "field-2", &closed_id, "nope", false, "uid-7");
        let err = denied.unwrap_err();
        assert!(err.contains("may not fill"), "err: {err}");

        // An empty value clears the content but keeps the registration
        // (and forgets who filled it).
        asc_fill_field(H, "field-2", &closed_id, "signed", false, "uid-42").expect("assignee fill");
        let cleared: OFormFieldFill = serde_json::from_str(
            &asc_fill_field(H, "field-2", &closed_id, "", false, "uid-42").expect("clear"),
        )
        .expect("blob");
        assert_eq!(cleared.value, "");
        assert_eq!(cleared.user_id, "");
        assert_eq!(cleared.role_id, closed_id, "registration kept");
    }

    #[test]
    fn filling_status_transitions_empty_filling_complete() {
        const H: u32 = 4_070_001;
        // Role slice lookup, resolved against the status blob passed in —
        // never against a shadowed outer binding.
        fn role_status<'a>(st: &'a OFormFillingStatus, id: &str) -> &'a OFormRoleStatus {
            st.roles
                .iter()
                .find(|r| r.role_id == id)
                .expect("role in breakdown")
        }
        let buyer = asc_add_role(H, "Buyer", "").expect("role");
        let buyer = serde_json::from_str::<AscRole>(&buyer).expect("json");
        let seller = asc_add_role(H, "Seller", "").expect("role");
        let seller = serde_json::from_str::<AscRole>(&seller).expect("json");

        let st: OFormFillingStatus =
            serde_json::from_str(&asc_get_filling_status(H).expect("status")).expect("blob");
        assert_eq!(st.status, "empty");
        assert_eq!(st.total_fields, 0);
        assert!(
            st.roles.iter().all(|r| r.complete),
            "no fields → vacuously complete"
        );

        // Register the buyer's required field without filling it yet.
        asc_fill_field(H, "f-1", &buyer.id, "", true, "u").expect("register");
        let st: OFormFillingStatus =
            serde_json::from_str(&asc_get_filling_status(H).expect("status")).expect("blob");
        assert_eq!(st.status, "empty", "registered but nothing filled");
        assert_eq!(
            (st.total_fields, st.filled_fields, st.required_left),
            (1, 0, 1)
        );
        assert!(!role_status(&st, &buyer.id).complete);

        // Fill it → complete (the only required field is satisfied).
        asc_fill_field(H, "f-1", &buyer.id, "Acme", true, "u").expect("fill");
        asc_fill_field(H, "f-2", &seller.id, "addr", false, "u").expect("fill optional");
        let st: OFormFillingStatus =
            serde_json::from_str(&asc_get_filling_status(H).expect("status")).expect("blob");
        assert_eq!(st.status, "complete");
        assert_eq!(
            (st.total_fields, st.filled_fields, st.required_left),
            (2, 2, 0)
        );
        assert_eq!(
            (
                role_status(&st, &buyer.id).filled_fields,
                role_status(&st, &seller.id).filled_fields
            ),
            (1, 1)
        );

        // Clearing the required field re-opens the form → "filling".
        asc_fill_field(H, "f-1", &buyer.id, "", true, "u").expect("clear");
        let st: OFormFillingStatus =
            serde_json::from_str(&asc_get_filling_status(H).expect("status")).expect("blob");
        assert_eq!(st.status, "filling", "required field emptied again");
        assert_eq!((st.filled_fields, st.required_left), (1, 1));
        assert!(!role_status(&st, &buyer.id).complete);
        assert!(
            role_status(&st, &seller.id).complete,
            "optional-only role stays complete"
        );

        // Re-fill completes it again.
        asc_fill_field(H, "f-1", &buyer.id, "Acme GmbH", true, "u").expect("refill");
        let st: OFormFillingStatus =
            serde_json::from_str(&asc_get_filling_status(H).expect("status")).expect("blob");
        assert_eq!(st.status, "complete");
    }

    #[test]
    fn filling_status_survives_role_removal() {
        const H: u32 = 4_080_001;
        let seeded = asc_add_role(H, "Buyer", "").expect("role");
        let id = serde_json::from_str::<AscRole>(&seeded).expect("json").id;
        asc_fill_field(H, "f-1", &id, "keep", true, "u").expect("fill");
        asc_remove_role(H, &id).expect("remove");

        let st: OFormFillingStatus =
            serde_json::from_str(&asc_get_filling_status(H).expect("status")).expect("blob");
        assert_eq!(st.total_fields, 1, "fills outlive role bookkeeping");
        assert_eq!(st.status, "complete");
        assert!(st.roles.is_empty(), "no roles left to break down");
        // The orphaned field can be re-registered under a fresh role.
        let fresh = asc_add_role(H, "Buyer II", "").expect("role");
        let fresh = serde_json::from_str::<AscRole>(&fresh).expect("json");
        asc_fill_field(H, "f-1", &fresh.id, "moved", true, "u").expect("refill");
        let st: OFormFillingStatus =
            serde_json::from_str(&asc_get_filling_status(H).expect("status")).expect("blob");
        assert_eq!(st.roles.len(), 1);
        assert_eq!(
            st.roles[0].total_fields, 1,
            "field now tracked under the new role"
        );
    }

    // ── asc_setSigners / asc_getSigners ──────────────────────────────

    #[test]
    fn signers_round_trip_and_validate() {
        const H: u32 = 4_090_001;
        assert_eq!(
            asc_get_signers(H).expect("default"),
            "[]",
            "unset → empty list"
        );

        let json = r#"[
            {"id":"s-1","name":"Ada Lovelace","date":"2026-11-10","image":""},
            {"id":"s-2","name":"Grace Hopper","date":"2026-11-11",
             "image":"data:image/png;base64,AAA"}
        ]"#;
        let stored = asc_set_signers(H, json).expect("set");
        assert_eq!(
            asc_get_signers(H).expect("get"),
            stored,
            "canonical round trip"
        );
        let signers: Vec<AscSigner> = serde_json::from_str(&stored).expect("array");
        assert_eq!(signers.len(), 2);
        assert_eq!(signers[0].name, "Ada Lovelace");
        assert_eq!(signers[1].image, "data:image/png;base64,AAA");

        let dup =
            asc_set_signers(H, r#"[{"id":"s-1","name":"A"},{"id":"s-1","name":"B"}]"#).unwrap_err();
        assert!(dup.contains("Duplicate signer id"), "err: {dup}");
        let no_id = asc_set_signers(H, r#"[{"id":"  ","name":"A"}]"#).unwrap_err();
        assert!(no_id.contains("must not be empty"), "err: {no_id}");
        let no_name = asc_set_signers(H, r#"[{"id":"s-9"}]"#).unwrap_err();
        assert!(no_name.contains("name"), "err: {no_name}");
        // A failed set leaves the previous list untouched.
        assert_eq!(
            asc_get_signers(H)
                .expect("get")
                .matches("Ada Lovelace")
                .count(),
            1
        );
        // Replacing wholesale (not appending) is the OO contract.
        asc_set_signers(H, r#"[{"id":"s-3","name":"Only One"}]"#).expect("replace");
        let signers: Vec<AscSigner> =
            serde_json::from_str(&asc_get_signers(H).expect("get")).expect("array");
        assert_eq!(signers.len(), 1);
    }
}

/// X13-REGRESS: the engine half of the walk's three named regressions. The
/// converter half is pinned in wo-x2t; these pin the ENGINE's own model and
/// save/reload truth (the walk's `engine_docx_save` leg) for indent/outdent
/// and insertPageNumber.
#[cfg(test)]
mod x13_engine_regressions {
    use super::*;
    use wo_ooxml::model::{DocxBlock, DocxField, DocxRun, OoxmlDocument};

    fn seeded_handle(id: u32) -> u32 {
        let doc_handle = id;
        let text_para = |t: &str| {
            let mut p = DocxParagraph::default();
            p.runs.push(DocxRun {
                text: t.into(),
                ..Default::default()
            });
            DocxBlock::Paragraph(p)
        };
        DOC_MODEL_STORE
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .unwrap()
            .insert(
                doc_handle,
                OoxmlDocument {
                    format: wo_ooxml::model::OoxmlFormat::Unknown,
                    version: "1.0".to_string(),
                    content_types: Vec::new(),
                    main_part: None,
                    shared_strings: Vec::new(),
                    part_count: 0,
                    core_properties: Default::default(),
                    relationships: Vec::new(),
                    docx_body: Some(DocxBody {
                        blocks: vec![text_para("a"), text_para("b"), text_para("c")],
                        ..Default::default()
                    }),
                    xlsx_workbook: None,
                },
            );
        doc_handle
    }

    fn select_all(h: u32) {
        let at = |para: usize| CursorPos {
            page: 0,
            para,
            line: 0,
            char_idx: 1,
            x: 104.0,
            y: 96.0,
        };
        set_cursor(h, at(2));
        set_anchor(h, at(0));
    }

    fn ilvls(h: u32) -> Vec<Option<u8>> {
        extract_body(h)
            .expect("body")
            .blocks
            .iter()
            .filter_map(|b| match b {
                DocxBlock::Paragraph(p) => Some(p.properties.ilvl),
                _ => None,
            })
            .collect()
    }

    /// indent then outdent over the whole selection: the paragraphs end at
    /// level 0 and the engine's own DOCX save keeps them there — no level-1
    /// PARAGRAPH may reappear after a reload (the walk's outdent survive
    /// assertion; the numbering part's level DEFINITIONS are not paragraphs
    /// and may legitimately define levels 0..8).
    #[test]
    fn x13_indent_then_outdent_leaves_no_level_1_paragraph() {
        let h = seeded_handle(9131);
        select_all(h);

        apply_structure_op(h, "indent", "A4", "portrait", 72.0).expect("indent");
        assert_eq!(
            ilvls(h),
            [Some(1), Some(1), Some(1)],
            "the indent levels every selected paragraph"
        );
        // The engine's own DOCX save keeps the level (the walk's engine_docx_save).
        let saved = serialize_document(h).expect("save");
        let h2 = create_document(&saved, "docx").expect("reopen");
        assert_eq!(
            ilvls(h2),
            [Some(1), Some(1), Some(1)],
            "level 1 survives the save"
        );
        release_document(h2).ok();

        select_all(h);
        apply_structure_op(h, "outdent", "A4", "portrait", 72.0).expect("outdent");
        assert_eq!(
            ilvls(h),
            [Some(0), Some(0), Some(0)],
            "every paragraph is back at level 0"
        );
        let saved = serialize_document(h).expect("save");
        let h3 = create_document(&saved, "docx").expect("reopen");
        let levels = ilvls(h3);
        release_document(h3).ok();
        release_document(h).ok();
        assert!(
            levels.iter().all(|l| *l != Some(1)),
            "no level-1 paragraph may reappear after the outdent save/reload: {levels:?}"
        );
    }

    /// insertPageNumber's engine op ("insert-page-number") builds the
    /// "Page PAGE of NUMPAGES" header; the engine's own save/reload keeps the
    /// header part with both instructions — the fresh model the walk pins
    /// (`"instruction": "…PAGE`) reads exactly this.
    #[test]
    fn x13_page_number_header_survives_the_engine_save_reload() {
        let h = seeded_handle(9132);
        apply_structure_op_with_value(h, "insert-page-number", "", "A4", "portrait", 72.0)
            .expect("insert-page-number");
        let header = extract_body(h)
            .expect("body")
            .header
            .expect("the op creates the header");
        let instructions: Vec<String> = header
            .blocks
            .iter()
            .flat_map(|b| match b {
                DocxBlock::Paragraph(p) => p
                    .fields
                    .iter()
                    .map(|f: &DocxField| f.instruction.clone())
                    .collect::<Vec<_>>(),
                _ => vec![],
            })
            .collect();
        assert!(
            instructions.iter().any(|i| i.contains("PAGE")),
            "the PAGE field: {instructions:?}"
        );
        assert!(
            instructions.iter().any(|i| i.contains("NUMPAGES")),
            "the NUMPAGES half of `Page PAGE of NUMPAGES`: {instructions:?}"
        );

        let saved = serialize_document(h).expect("save");
        release_document(h).ok();
        let h2 = create_document(&saved, "docx").expect("reopen");
        let body = extract_body(h2).expect("body");
        release_document(h2).ok();
        let header = body.header.expect("the header survives the save/reload");
        let text: String = header
            .blocks
            .iter()
            .flat_map(|b| match b {
                DocxBlock::Paragraph(p) => p.runs.iter().map(|r| r.text.clone()).collect(),
                _ => vec![],
            })
            .collect();
        assert!(text.contains("Page "), "the visible line: {text:?}");
        let fields: Vec<&DocxField> = header
            .blocks
            .iter()
            .flat_map(|b| match b {
                DocxBlock::Paragraph(p) => p.fields.iter().collect(),
                _ => vec![],
            })
            .collect();
        assert!(
            fields.iter().any(|f| f.instruction.contains("PAGE")),
            "PAGE survives: {fields:?}"
        );
        assert!(
            fields.iter().any(|f| f.instruction.contains("NUMPAGES")),
            "NUMPAGES survives: {fields:?}"
        );
    }
}
