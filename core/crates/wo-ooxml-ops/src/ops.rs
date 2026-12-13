//! Document operations and model for OOXML mutation

use serde::{Deserialize, Serialize};
use wo_ooxml::model::{
    Comment, DocxBlock, DocxBody, DocxParagraph, DocxParagraphProperties, DocxRevision, DocxRun,
    RevisionMarker, SectPrGeometry,
};

/// The page break as the model carries it: the character the parser maps `<w:br w:type="page"/>`
/// to and the serializer writes back as one. A run's text may hold it anywhere; a page break
/// at the end of a paragraph ends the page there.
pub const PAGE_BREAK: char = '\u{c}';

/// Wrap mode for images
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WrapMode {
    Inline,
    Square,
    Tight,
    Through,
    TopBottom,
    Behind,
    InFront,
}

impl WrapMode {
    /// The `w:drawing` wrap mode by the name `DocxImage::wrap_mode` carries (`"topBottom"`,
    /// `"inFront"`, …); anything unknown reads as inline.
    pub fn from_name(name: &str) -> Self {
        match name {
            "square" => Self::Square,
            "tight" => Self::Tight,
            "through" => Self::Through,
            "topBottom" => Self::TopBottom,
            "behind" => Self::Behind,
            "inFront" => Self::InFront,
            _ => Self::Inline,
        }
    }

    /// The name `DocxImage::wrap_mode` carries for this mode.
    pub fn as_name(self) -> &'static str {
        match self {
            Self::Inline => "inline",
            Self::Square => "square",
            Self::Tight => "tight",
            Self::Through => "through",
            Self::TopBottom => "topBottom",
            Self::Behind => "behind",
            Self::InFront => "inFront",
        }
    }
}

/// The two list kinds the ribbon's Paragraph group offers. `SetList` resolves the kind to a
/// numbering definition — an existing one of that kind, or one the engine creates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListKind {
    Bullet,
    Number,
}

/// The papers the Layout tab's Size offers, as `w:pgSz` carries them in portrait.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaperSize {
    /// 21 × 29.7 cm.
    A4,
    /// 8.5 × 11 in.
    Letter,
}

impl PaperSize {
    /// The page's width and height in portrait, in twips (`w:pgSz/@w:w`, `@w:h`).
    pub const fn twips(self) -> (i32, i32) {
        match self {
            Self::A4 => (11906, 16838),
            Self::Letter => (12240, 15840),
        }
    }

    /// The paper a geometry's page is: `None` for any other size. Orientation does not
    /// matter — the sides are compared small-to-large.
    pub fn of(geometry: &SectPrGeometry) -> Option<Self> {
        let sides = (geometry.w.min(geometry.h), geometry.w.max(geometry.h));
        [Self::A4, Self::Letter]
            .into_iter()
            .find(|s| s.twips() == sides)
    }
}

/// Which way the page reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Orientation {
    Portrait,
    Landscape,
}

impl Orientation {
    /// The orientation of a geometry (`w:pgSz/@w:orient` is a hint; width > height is
    /// the truth, as [`SectPrGeometry::is_landscape`] reads it).
    pub fn of(geometry: &SectPrGeometry) -> Self {
        if geometry.is_landscape() {
            Self::Landscape
        } else {
            Self::Portrait
        }
    }
}

/// Word's Margin presets (Layout › Margins): the same margin on every side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarginPreset {
    /// 2.54 cm (1") all round.
    Normal,
    /// 5.08 cm (2") all round.
    Wide,
}

impl MarginPreset {
    /// The margin on every side, in twips.
    pub const fn twips(self) -> i32 {
        match self {
            Self::Normal => 1440,
            Self::Wide => 2880,
        }
    }

    /// The preset a geometry's margins are: `None` when its four margins are not all
    /// one of the presets (another value, or different sides).
    pub fn of(geometry: &SectPrGeometry) -> Option<Self> {
        match (geometry.top, geometry.bottom, geometry.left, geometry.right) {
            (1440, 1440, 1440, 1440) => Some(Self::Normal),
            (2880, 2880, 2880, 2880) => Some(Self::Wide),
            _ => None,
        }
    }
}

/// One choice of the Layout tab — Margins, Orientation or Size — with the geometry it
/// makes of the current one: its own aspect is set, the other two stay as they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageSetup {
    Margins(MarginPreset),
    Orientation(Orientation),
    Size(PaperSize),
}

impl PageSetup {
    /// The geometry this choice makes of `geometry`: a paper keeps the orientation it
    /// had, a turn keeps its paper, a margin preset keeps both.
    pub fn apply(self, geometry: SectPrGeometry) -> SectPrGeometry {
        match self {
            Self::Size(paper) => {
                let (w, h) = paper.twips();
                let (w, h) = if geometry.is_landscape() {
                    (h, w)
                } else {
                    (w, h)
                };
                SectPrGeometry { w, h, ..geometry }
            }
            Self::Orientation(orientation) => {
                let (short, long) = (geometry.w.min(geometry.h), geometry.w.max(geometry.h));
                let (w, h) = match orientation {
                    Orientation::Portrait => (short, long),
                    Orientation::Landscape => (long, short),
                };
                SectPrGeometry { w, h, ..geometry }
            }
            Self::Margins(preset) => {
                let tw = preset.twips();
                SectPrGeometry {
                    top: tw,
                    bottom: tw,
                    left: tw,
                    right: tw,
                    ..geometry
                }
            }
        }
    }
}

/// Run formatting attributes
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunAttrs {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underline: Option<wo_ooxml::model::UnderlineType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strikethrough: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub highlight: Option<String>,
}

/// Document operation types
// allow: one variant (table ops) legitimately carries a Vec of full rows; the
// enum is serde-stable and small in the common cases.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DocOp {
    // Text operations
    InsertText {
        para: usize,
        char: usize,
        text: String,
    },
    DeleteText {
        para: usize,
        start_char: usize,
        end_char: usize,
    },
    SplitParagraph {
        para: usize,
        char: usize,
    },
    MergeWithPrevious {
        para: usize,
    },

    // Paragraph operations
    InsertParagraph {
        after: usize,
        para: DocxParagraph,
    },
    DeleteParagraph {
        para: usize,
    },
    SetParagraphProps {
        para: usize,
        props: DocxParagraphProperties,
    },
    /// Make `para` a paragraph of the style `style_id` names (`w:pStyle`). `None` is the
    /// document's default style — Word's "Normal" — which OOXML writes as no `w:pStyle` at
    /// all. The paragraph keeps its own properties (alignment, indents, numbering); the
    /// inverse names the style the paragraph had.
    SetParagraphStyle {
        para: usize,
        style_id: Option<String>,
    },
    FormatRun {
        para: usize,
        start_char: usize,
        end_char: usize,
        attrs: RunAttrs,
    },
    /// Word's Ctrl+Enter at `char` of paragraph `para`: a page break there. Inside the text
    /// the paragraph splits at `char` (as [`DocOp::SplitParagraph`]) and the half before the
    /// break ends with it; what follows — the rest of the paragraph, else the next block —
    /// starts on a new page. The break is the model's [`PAGE_BREAK`] (a `<w:br w:type="page"/>`
    /// in the file). The inverse is [`DocOp::RemovePageBreak`].
    InsertPageBreak {
        para: usize,
        char: usize,
    },
    /// [`DocOp::InsertPageBreak`]'s inverse: the page break at the end of `para` goes, and
    /// when that break had split the paragraph (`split`), the half after it rejoins. The
    /// inverse is the page break again.
    RemovePageBreak {
        para: usize,
        split: bool,
    },

    // Table operations
    /// A new table of `rows` × `cols` empty cells after block `after_para` — Word's Insert ›
    /// Table. The cells are one empty paragraph each, the columns share the text width, and
    /// the table carries single borders (Word's "Table Grid" look) so it shows as a grid
    /// where it is laid out. The inverse removes it again.
    InsertTable {
        after_para: usize,
        rows: u32,
        cols: u32,
    },
    /// Remove the table at block `table`. The inverse is an [`DocOp::InsertTable`] of the
    /// same size at the same place — an empty grid, as `DeleteTableRow`'s inverse is an empty
    /// row — so the text that was in the table is not carried back.
    DeleteTable {
        table: usize,
    },
    InsertTableRow {
        table: usize,
        after_row: usize,
    },
    DeleteTableRow {
        table: usize,
        row: usize,
    },
    InsertTableColumn {
        table: usize,
        after_col: usize,
    },
    DeleteTableColumn {
        table: usize,
        col: usize,
    },
    MergeCells {
        table: usize,
        r1: usize,
        c1: usize,
        r2: usize,
        c2: usize,
    },
    SplitCell {
        table: usize,
        row: usize,
        col: usize,
        horizontal: bool,
    },
    SetCellShading {
        table: usize,
        row: usize,
        col: usize,
        hex: String,
    },

    // Image operations
    InsertImage {
        after_para: usize,
        bytes: Vec<u8>,
        width_emu: u32,
        height_emu: u32,
        wrap: WrapMode,
    },

    // List and section operations
    SetListLevel {
        para: usize,
        level: u8,
        num_id: u32,
    },
    /// Make `para` an item of a `kind` list at `level`. The numbering definition comes from
    /// [`DocModel::ensure_numbering`] (found in the document, or created in
    /// `DocxBody::numbering`); `SetListLevel` stays the exact-id primitive whose `num_id: 0`
    /// ends the list.
    SetList {
        para: usize,
        list: ListKind,
        level: u8,
    },
    InsertSectionBreak {
        after_para: usize,
        cols: u8,
    },
    /// Word's Layout tab: the page setup of the body's section — `w:pgSz` + `w:pgMar` —
    /// written as one geometry (twips), the complete setup [`PageSetup::apply`] makes of
    /// the current one. The inverse is [`DocOp::SetPageLayout`] with the geometry that
    /// was, so Undo and Redo turn the page back and forth like any edit.
    SetPageLayout {
        geometry: SectPrGeometry,
    },

    // Comment operations
    /// Word's Review › New comment on `[start_char, end_char)` of paragraph `para`: a
    /// `w:commentRangeStart` before the text, a `w:commentRangeEnd` and its
    /// `w:commentReference` run after it — empty marker runs, as the parser reads them — and
    /// `comment`, the whole `word/comments.xml` entry (id included), in `DocxBody::comments`.
    /// The id must be free ([`crate::next_comment_id`] mints one); the engine never
    /// renumbers. The inverse is [`DocOp::DeleteComment`].
    AddComment {
        para: usize,
        start_char: usize,
        end_char: usize,
        comment: Comment,
    },
    /// [`DocOp::AddComment`]'s inverse: the anchor runs of comment `id` leave paragraph
    /// `para`, and its entry leaves `DocxBody::comments`. The inverse is the `AddComment`
    /// again, with the entry as it was and the range its anchors spanned.
    DeleteComment {
        para: usize,
        id: String,
    },
    /// Word's Insert › Link on `[start_char, end_char)` of paragraph `para`: the text runs
    /// of the range join one `<w:hyperlink r:id="…">` — the relationship `rid`, listed in
    /// `DocxBody::hyperlink_rels` as the external target `url` (listed when it is not yet;
    /// one that targets another address is an error) — and show `underline` and `color`,
    /// Word's hyperlink look. `rid: None` takes the link off: the runs point nowhere again
    /// and show `underline`/`color` (`None`: none of their own); an internal (`w:anchor`)
    /// link in the range goes with it. The inverse is the `SetLink` that gives the range
    /// back the link, underline and colour its first text run had.
    SetLink {
        para: usize,
        start_char: usize,
        end_char: usize,
        rid: Option<String>,
        url: String,
        underline: Option<wo_ooxml::model::UnderlineType>,
        color: Option<String>,
    },

    // Track changes (Review › Track changes, Accept, Reject). While `DocModel::track_changes`
    // is on, `InsertText` lands as an insertion span and `DeleteText` as a deletion span —
    // marker runs around the text, as the parser reads `w:ins` / `w:del` — and both return a
    // `RejectRevision` as their inverse, so Undo is exact whatever the switch is later.
    /// Word's Review › Accept on the revision `id` of paragraph `para`: an insertion loses
    /// its markers (its text stays, plain), a deletion goes with its text. The inverse is
    /// the op that brings the span back exactly: [`DocOp::WrapRevision`] for an insertion,
    /// [`DocOp::InsertRevision`] for a deletion.
    AcceptRevision {
        para: usize,
        id: String,
    },
    /// Word's Review › Reject on the revision `id` of paragraph `para`: an insertion goes
    /// with its text, a deletion loses its markers (its text comes back, plain). The inverse
    /// mirrors Accept's.
    RejectRevision {
        para: usize,
        id: String,
    },
    /// The text at `[start_char, end_char)` of paragraph `para` is the span `revision`
    /// again — what an insertion kept through Accept, a deletion through Reject. An id the
    /// document already uses takes a free one. The inverse is the op that unwraps it:
    /// [`DocOp::AcceptRevision`] for an insertion, [`DocOp::RejectRevision`] for a deletion.
    WrapRevision {
        para: usize,
        start_char: usize,
        end_char: usize,
        revision: DocxRevision,
    },
    /// `runs` land at `char` of paragraph `para` inside the span `revision` — the runs an
    /// Accept took away with their deletion, a Reject with their insertion. The id rule is
    /// [`DocOp::WrapRevision`]'s. The inverse is the op that takes the span away with its
    /// text: [`DocOp::RejectRevision`] for an insertion, [`DocOp::AcceptRevision`] for a
    /// deletion.
    InsertRevision {
        para: usize,
        char: usize,
        revision: DocxRevision,
        runs: Vec<DocxRun>,
    },

    /// Apply a paragraph/text/format op inside a table cell's `paragraphs` list.
    /// The inner op's `para` indexes `cell.paragraphs`; its inverse is wrapped in `InCell`.
    InCell {
        table: usize,
        row: usize,
        cell: usize,
        op: Box<DocOp>,
    },
}

/// Error type for document operations
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum DocOpError {
    #[error("path out of range: {0}")]
    OutOfRange(String),
    #[error("invalid op: {0}")]
    Invalid(String),
    #[error("cannot merge paragraph 0")]
    EmptyMerge,
    #[error("cannot delete the last paragraph")]
    EmptyBody,
    #[error("index out of range: table {0}, row {1}, col {2}")]
    TableIndexOutOfRange(usize, usize, usize),
    #[error("cannot merge non-adjacent cells")]
    NonAdjacentMerge,
    #[error("cannot split unmerged cell")]
    UnmergedCellSplit,
}

/// Document model for applying operations
pub struct DocModel<'a> {
    pub body: &'a mut DocxBody,
}

/// Every numeric revision id the document uses, outside the cell `skip` (whose paragraphs
/// were away while the inner op ran).
fn revision_ids_in_use(body: &DocxBody, skip: (usize, usize, usize)) -> Vec<u32> {
    let mut used: Vec<u32> = Vec::new();
    for (i, block) in body.blocks.iter().enumerate() {
        match block {
            DocxBlock::Paragraph(p) => collect_ids(p, &mut used),
            DocxBlock::Table(t) => {
                for (r, row) in t.rows.iter().enumerate() {
                    for (c, cell) in row.cells.iter().enumerate() {
                        if (i, r, c) == skip {
                            continue;
                        }
                        for p in &cell.paragraphs {
                            collect_ids(p, &mut used);
                        }
                    }
                }
            }
            DocxBlock::Image(_) => {}
        }
    }
    used
}

fn collect_ids(p: &DocxParagraph, used: &mut Vec<u32>) {
    for run in &p.runs {
        if let Some(RevisionMarker::Start(rev)) = &run.revision {
            if let Ok(n) = rev.id.as_deref().unwrap_or_default().parse::<u32>() {
                used.push(n);
            }
        }
    }
}

/// Revision ids the cell's paragraphs share with the rest of the document take the next
/// free one, in place: the `(old, new)` pairs.
fn rename_taken_ids(used: &mut Vec<u32>, paras: &mut [DocxParagraph]) -> Vec<(String, String)> {
    let mut renamed = Vec::new();
    for p in paras {
        for run in &mut p.runs {
            let Some(RevisionMarker::Start(rev)) = &mut run.revision else {
                continue;
            };
            let Some(n) = rev.id.as_deref().and_then(|id| id.parse::<u32>().ok()) else {
                continue;
            };
            if used.contains(&n) {
                let free = used.iter().copied().max().unwrap_or(0) + 1;
                used.push(free);
                let old = rev.id.clone().unwrap_or_default();
                rev.id = Some(free.to_string());
                renamed.push((old, free.to_string()));
            } else {
                used.push(n);
            }
        }
    }
    renamed
}

/// A revision op's id, renamed (`old` → `new`) in place — the inverse of a cell op whose
/// span was renumbered after the inner apply returned.
fn retag_revision(op: &mut DocOp, old: &str, new: &str) {
    let retag = |id: &mut String| {
        if id == old {
            *id = new.to_string();
        }
    };
    match op {
        DocOp::AcceptRevision { id, .. } | DocOp::RejectRevision { id, .. } => retag(id),
        DocOp::WrapRevision { revision, .. } | DocOp::InsertRevision { revision, .. } => {
            if revision.id.as_deref() == Some(old) {
                revision.id = Some(new.to_string());
            }
        }
        DocOp::InCell { op, .. } => retag_revision(op, old, new),
        _ => {}
    }
}

impl<'a> DocModel<'a> {
    /// Apply an operation and return the inverse operation for undo
    pub fn apply(&mut self, op: &DocOp) -> Result<DocOp, DocOpError> {
        match op {
            DocOp::InsertText { para, char, text } => {
                self.apply_insert_text(*para, *char, text.clone())
            }
            DocOp::DeleteText {
                para,
                start_char,
                end_char,
            } => self.apply_delete_text(*para, *start_char, *end_char),
            DocOp::SplitParagraph { para, char } => self.apply_split_paragraph(*para, *char),
            DocOp::MergeWithPrevious { para } => self.apply_merge_with_previous(*para),
            DocOp::InsertParagraph { after, para } => {
                self.apply_insert_paragraph(*after, para.clone())
            }
            DocOp::DeleteParagraph { para } => self.apply_delete_paragraph(*para),
            DocOp::SetParagraphProps { para, props } => {
                self.apply_set_paragraph_props(*para, props.clone())
            }
            DocOp::SetParagraphStyle { para, style_id } => {
                self.apply_set_paragraph_style(*para, style_id.clone())
            }
            DocOp::FormatRun {
                para,
                start_char,
                end_char,
                attrs,
            } => self.apply_format_run(*para, *start_char, *end_char, attrs.clone()),
            DocOp::SetLink {
                para,
                start_char,
                end_char,
                rid,
                url,
                underline,
                color,
            } => self.link_apply_set_link(
                *para,
                *start_char,
                *end_char,
                rid.as_deref(),
                url,
                *underline,
                color.as_deref(),
            ),
            DocOp::InsertPageBreak { para, char } => self.apply_insert_page_break(*para, *char),
            DocOp::RemovePageBreak { para, split } => self.apply_remove_page_break(*para, *split),
            DocOp::InsertTable {
                after_para,
                rows,
                cols,
            } => self.table_apply_insert_table(*after_para, *rows, *cols),
            DocOp::DeleteTable { table } => self.table_apply_delete_table(*table),
            DocOp::InsertTableRow { table, after_row } => {
                self.table_apply_insert_row(*table, *after_row)
            }
            DocOp::DeleteTableRow { table, row } => self.table_apply_delete_row(*table, *row),
            DocOp::InsertTableColumn { table, after_col } => {
                self.table_apply_insert_column(*table, *after_col)
            }
            DocOp::DeleteTableColumn { table, col } => self.table_apply_delete_column(*table, *col),
            DocOp::MergeCells {
                table,
                r1,
                c1,
                r2,
                c2,
            } => self.table_apply_merge_cells(*table, *r1, *c1, *r2, *c2),
            DocOp::SplitCell {
                table,
                row,
                col,
                horizontal,
            } => self.table_apply_split_cell(*table, *row, *col, *horizontal),
            DocOp::SetCellShading {
                table,
                row,
                col,
                hex,
            } => self.table_apply_set_cell_shading(*table, *row, *col, hex.clone()),
            DocOp::InsertImage {
                after_para,
                bytes,
                width_emu,
                height_emu,
                wrap,
            } => {
                self.image_apply_insert(*after_para, bytes.clone(), *width_emu, *height_emu, *wrap)
            }
            DocOp::SetListLevel {
                para,
                level,
                num_id,
            } => self.list_apply_set_level(*para, *level, *num_id),
            DocOp::SetList { para, list, level } => self.list_apply_set(*para, *list, *level),
            DocOp::InsertSectionBreak { after_para, cols } => {
                self.section_apply_insert_break(*after_para, *cols)
            }
            DocOp::SetPageLayout { geometry } => self.section_apply_set_page_layout(*geometry),
            DocOp::AddComment {
                para,
                start_char,
                end_char,
                comment,
            } => self.comment_apply_add(*para, *start_char, *end_char, comment.clone()),
            DocOp::DeleteComment { para, id } => self.comment_apply_delete(*para, id),
            DocOp::AcceptRevision { para, id } => self.revision_apply_accept(*para, id),
            DocOp::RejectRevision { para, id } => self.revision_apply_reject(*para, id),
            DocOp::WrapRevision {
                para,
                start_char,
                end_char,
                revision,
            } => self.revision_apply_wrap(*para, *start_char, *end_char, revision.clone()),
            DocOp::InsertRevision {
                para,
                char,
                revision,
                runs,
            } => self.revision_apply_insert(*para, *char, revision.clone(), runs.clone()),
            DocOp::InCell {
                table,
                row,
                cell,
                op,
            } => self.apply_in_cell(*table, *row, *cell, op),
        }
    }

    fn apply_in_cell(
        &mut self,
        table: usize,
        row: usize,
        cell: usize,
        op: &DocOp,
    ) -> Result<DocOp, DocOpError> {
        let allowed = matches!(
            op,
            DocOp::InsertText { .. }
                | DocOp::DeleteText { .. }
                | DocOp::SplitParagraph { .. }
                | DocOp::MergeWithPrevious { .. }
                | DocOp::InsertParagraph { .. }
                | DocOp::DeleteParagraph { .. }
                | DocOp::SetParagraphProps { .. }
                | DocOp::SetParagraphStyle { .. }
                | DocOp::FormatRun { .. }
                | DocOp::SetListLevel { .. }
                | DocOp::SetList { .. }
                | DocOp::AddComment { .. }
                | DocOp::DeleteComment { .. }
                | DocOp::SetLink { .. }
                | DocOp::AcceptRevision { .. }
                | DocOp::RejectRevision { .. }
                | DocOp::WrapRevision { .. }
                | DocOp::InsertRevision { .. }
        );
        if !allowed {
            return Err(DocOpError::Invalid(
                "only paragraph/text/format ops are valid inside a table cell".into(),
            ));
        }
        let tc = match self.body.blocks.get_mut(table) {
            Some(DocxBlock::Table(t)) => t
                .rows
                .get_mut(row)
                .and_then(|r| r.cells.get_mut(cell))
                .ok_or(DocOpError::TableIndexOutOfRange(table, row, cell))?,
            _ => return Err(DocOpError::TableIndexOutOfRange(table, row, cell)),
        };
        // The inner model sees the document's numbering definitions (a SetList inside a cell
        // may create one); whatever it leaves behind is the document's afterwards.
        let mut numbering = self.body.numbering.clone();
        let mut tmp = DocxBody::new();
        tmp.numbering = numbering.take();
        // The document's comment entries ride along the same way: a comment on text inside
        // a cell is anchored here and listed in word/comments.xml with all the others.
        tmp.comments = self.body.comments.clone();
        // A link on text inside a cell names a relationship of the document, listed in
        // word/_rels/document.xml.rels with all the others.
        tmp.hyperlink_rels = std::mem::take(&mut self.body.hyperlink_rels);
        // The Track changes switch lives in the settings: a typed letter inside a cell is
        // tracked exactly like one in the body.
        tmp.settings = self.body.settings.clone();
        tmp.blocks = std::mem::take(&mut tc.paragraphs)
            .into_iter()
            .map(DocxBlock::Paragraph)
            .collect();
        let res = DocModel { body: &mut tmp }.apply(op);
        tc.paragraphs = tmp
            .blocks
            .into_iter()
            .filter_map(|b| match b {
                DocxBlock::Paragraph(p) => Some(p),
                _ => None,
            })
            .collect();
        self.body.numbering = tmp.numbering;
        self.body.comments = tmp.comments;
        self.body.hyperlink_rels = tmp.hyperlink_rels;
        let mut inverse = res?;
        // A revision the inner op minted took the next id free in the CELL alone — the rest
        // of the document was not in view. An id the document already uses elsewhere gets
        // the next free one, in the span and in the inverse that names it.
        let mut used = revision_ids_in_use(self.body, (table, row, cell));
        if let Some(DocxBlock::Table(t)) = self.body.blocks.get_mut(table) {
            let paras = t
                .rows
                .get_mut(row)
                .and_then(|r| r.cells.get_mut(cell))
                .map(|c| &mut c.paragraphs);
            if let Some(paras) = paras {
                for (old, new) in rename_taken_ids(&mut used, paras) {
                    retag_revision(&mut inverse, &old, &new);
                }
            }
        }
        Ok(DocOp::InCell {
            table,
            row,
            cell,
            op: Box::new(inverse),
        })
    }

    /// Typed `w:textDirection/@w:val` of a table cell (e.g. `"tbRl"`,
    /// `"btLr"` for RTL / rotated cells). Surfaced so ops consumers can keep
    /// RTL table cells intact across docx -> model -> docx round trips; the
    /// OO default (`lrTb`, omitted by Word) is reported as `None`.
    pub fn table_cell_text_direction(
        &self,
        table: usize,
        row: usize,
        col: usize,
    ) -> Result<Option<&str>, DocOpError> {
        let block = self
            .body
            .blocks
            .get(table)
            .ok_or(DocOpError::TableIndexOutOfRange(table, row, col))?;
        let table_block = match block {
            DocxBlock::Table(t) => t,
            _ => return Err(DocOpError::TableIndexOutOfRange(table, row, col)),
        };
        let cell = table_block
            .rows
            .get(row)
            .and_then(|r| r.cells.get(col))
            .ok_or(DocOpError::TableIndexOutOfRange(table, row, col))?;
        Ok(cell.text_direction())
    }
}

#[cfg(test)]
mod in_cell_tests {
    use super::*;
    use wo_ooxml::model::{DocxRun, DocxTable, DocxTableCell, DocxTableProperties, DocxTableRow};

    fn body_with_table() -> DocxBody {
        let cell = |t: &str| DocxTableCell {
            paragraphs: vec![DocxParagraph {
                runs: vec![DocxRun {
                    text: t.into(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            column_span: 1,
            row_span: 1,
            width: None,
            shading: None,
            raw_tc_pr: None,
        };
        let mut body = DocxBody::new();
        body.push_paragraph(DocxParagraph {
            runs: vec![DocxRun {
                text: "lead".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        body.blocks.push(DocxBlock::Table(DocxTable {
            rows: vec![DocxTableRow {
                cells: vec![cell("alpha"), cell("beta")],
                height: None,
                is_header: false,
            }],
            properties: DocxTableProperties::default(),
            raw_tbl_pr: None,
            raw_tbl_grid: None,
        }));
        body
    }

    fn cell_paras(body: &DocxBody, row: usize, col: usize) -> Vec<String> {
        let DocxBlock::Table(t) = &body.blocks[1] else {
            panic!("expected table");
        };
        t.rows[row].cells[col]
            .paragraphs
            .iter()
            .map(|p| p.runs.iter().map(|r| r.text.as_str()).collect())
            .collect()
    }

    #[test]
    fn in_cell_split_merge_and_undo_roundtrip() {
        let mut body = body_with_table();
        let inv1 = DocModel { body: &mut body }
            .apply(&DocOp::InCell {
                table: 1,
                row: 0,
                cell: 1,
                op: Box::new(DocOp::InsertText {
                    para: 0,
                    char: 4,
                    text: " gamma".into(),
                }),
            })
            .unwrap();
        assert_eq!(cell_paras(&body, 0, 1), vec!["beta gamma"]);

        let inv2 = DocModel { body: &mut body }
            .apply(&DocOp::InCell {
                table: 1,
                row: 0,
                cell: 1,
                op: Box::new(DocOp::SplitParagraph { para: 0, char: 4 }),
            })
            .unwrap();
        assert_eq!(cell_paras(&body, 0, 1), vec!["beta", " gamma"]);

        // Undo split (MergeWithPrevious inside cell), then undo insert.
        DocModel { body: &mut body }.apply(&inv2).unwrap();
        assert_eq!(cell_paras(&body, 0, 1), vec!["beta gamma"]);
        DocModel { body: &mut body }.apply(&inv1).unwrap();
        assert_eq!(cell_paras(&body, 0, 1), vec!["beta"]);
    }

    #[test]
    fn in_cell_set_list_creates_the_definition_in_the_document() {
        let mut body = body_with_table();
        let inverse = DocModel { body: &mut body }
            .apply(&DocOp::InCell {
                table: 1,
                row: 0,
                cell: 0,
                op: Box::new(DocOp::SetList {
                    para: 0,
                    list: ListKind::Bullet,
                    level: 0,
                }),
            })
            .unwrap();
        assert_eq!(
            inverse,
            DocOp::InCell {
                table: 1,
                row: 0,
                cell: 0,
                op: Box::new(DocOp::SetListLevel {
                    para: 0,
                    level: 0,
                    num_id: 0,
                }),
            }
        );
        let numbering = body
            .numbering
            .as_ref()
            .expect("the definition lives in the document");
        assert_eq!(numbering.nums.len(), 1);
        assert_eq!(list_props(&body, 1, 0, 0), (Some(1), Some(0)));
        // The body paragraph outside the cell is untouched.
        assert_eq!(list_props(&body, 0, 0, 0), (None, None));

        // Undo ends the list inside the cell; the definition stays (nothing depends on it).
        DocModel { body: &mut body }.apply(&inverse).unwrap();
        assert_eq!(list_props(&body, 1, 0, 0), (None, None));
        assert_eq!(body.numbering.as_ref().unwrap().nums.len(), 1);
    }

    /// `(numId, ilvl)` of a paragraph: body (`cell` is `None`) or `[table, row, column]`.
    fn list_props(
        body: &DocxBody,
        block: usize,
        row: usize,
        col: usize,
    ) -> (Option<u32>, Option<u8>) {
        let para = match &body.blocks[block] {
            DocxBlock::Table(t) => &t.rows[row].cells[col].paragraphs[0],
            DocxBlock::Paragraph(p) => p,
            _ => panic!("expected a paragraph"),
        };
        (para.properties.num_id, para.properties.ilvl)
    }

    #[test]
    fn in_cell_error_preserves_cell_and_rejects_disallowed_inner_ops() {
        let mut body = body_with_table();
        // Inner op fails (char 99 out of range) — cell must stay intact.
        let err = DocModel { body: &mut body }.apply(&DocOp::InCell {
            table: 1,
            row: 0,
            cell: 0,
            op: Box::new(DocOp::InsertText {
                para: 0,
                char: 99,
                text: "x".into(),
            }),
        });
        assert!(err.is_err());
        assert_eq!(cell_paras(&body, 0, 0), vec!["alpha"]);

        // Non-table block index returns TableIndexOutOfRange.
        assert_eq!(
            DocModel { body: &mut body }.apply(&DocOp::InCell {
                table: 0,
                row: 0,
                cell: 0,
                op: Box::new(DocOp::InsertText {
                    para: 0,
                    char: 0,
                    text: "x".into(),
                }),
            }),
            Err(DocOpError::TableIndexOutOfRange(0, 0, 0))
        );

        // Nested InCell is rejected cleanly.
        assert!(matches!(
            DocModel { body: &mut body }.apply(&DocOp::InCell {
                table: 1,
                row: 0,
                cell: 0,
                op: Box::new(DocOp::InCell {
                    table: 1,
                    row: 0,
                    cell: 0,
                    op: Box::new(DocOp::InsertText {
                        para: 0,
                        char: 0,
                        text: "x".into(),
                    }),
                }),
            }),
            Err(DocOpError::Invalid(_))
        ));
    }

    #[test]
    fn in_cell_set_paragraph_style_roundtrip() {
        let mut body = body_with_table();
        let mut styled = DocxParagraph {
            runs: vec![DocxRun {
                text: "cell".into(),
                ..Default::default()
            }],
            style_id: Some("Heading2".into()),
            ..Default::default()
        };
        styled.raw_ppr =
            Some("<w:pPr><w:pStyle w:val=\"Heading2\"/><w:jc w:val=\"left\"/></w:pPr>".into());
        let DocxBlock::Table(t) = &mut body.blocks[1] else {
            panic!("expected table");
        };
        t.rows[0].cells[0].paragraphs[0] = styled;
        let inverse = DocModel { body: &mut body }
            .apply(&DocOp::InCell {
                table: 1,
                row: 0,
                cell: 0,
                op: Box::new(DocOp::SetParagraphStyle {
                    para: 0,
                    style_id: None,
                }),
            })
            .unwrap();
        assert_eq!(
            inverse,
            DocOp::InCell {
                table: 1,
                row: 0,
                cell: 0,
                op: Box::new(DocOp::SetParagraphStyle {
                    para: 0,
                    style_id: Some("Heading2".into()),
                }),
            }
        );
        let cell_style = |body: &DocxBody| match &body.blocks[1] {
            DocxBlock::Table(t) => (
                t.rows[0].cells[0].paragraphs[0].style_id.clone(),
                t.rows[0].cells[0].paragraphs[0].raw_ppr.clone(),
            ),
            _ => panic!("expected table"),
        };
        // Normal inside the cell: the verbatim pPr lost only its w:pStyle; the other cell
        // and the body paragraph are untouched.
        assert_eq!(
            cell_style(&body),
            (None, Some("<w:pPr><w:jc w:val=\"left\"/></w:pPr>".into()))
        );
        assert_eq!(cell_paras(&body, 0, 1), vec!["beta"]);
        assert_eq!(style_of_body(&body, 0), None);
        // Undo brings the style (and its w:pStyle) back.
        DocModel { body: &mut body }.apply(&inverse).unwrap();
        assert_eq!(cell_style(&body).0.as_deref(), Some("Heading2"));
        assert!(cell_style(&body)
            .1
            .unwrap()
            .contains("<w:pStyle w:val=\"Heading2\"/>"));
    }

    fn style_of_body(body: &DocxBody, block: usize) -> Option<String> {
        match &body.blocks[block] {
            DocxBlock::Paragraph(p) => p.style_id.clone(),
            _ => panic!("expected a paragraph"),
        }
    }
}
