//! Native format converters: RTF↔TXT, RTF↔HTML, HTML↔TXT, TXT↔HTML,
//! DOCX→TXT, DOCX→HTML, DOCX→ODT, ODT→TXT, ODT→HTML, ODT→DOCX,
//! TXT→RTF, HTML→RTF, RTF→DOCX,
//! EPUB→TXT, EPUB→HTML, EPUB→DOCX, FB2→TXT, FB2→DOCX, HWP→TXT,
//! TXT→DOCX, HTML→DOCX, TXT→ODT, HTML→ODT,
//! XPS→TXT, XPS→HTML, XPS→DOCX, OFD→TXT, OFD→HTML, OFD→DOCX,
//! DJVU→TXT, DJVU→DOCX, HWP→DOCX, DOCX→XPS,
//! TXT→EPUB, HTML→EPUB, DOCX→EPUB, TXT→FB2, HTML→FB2,
//! Word 2003 flat XML (WordML) → DOCX.
//!
//! Each converter implements the `FormatConverter` trait, going directly
//! from source native type to target native type (no intermediate document).
//!
//! Each format family lives in its own submodule under `src/converters/`.
//! This file is the module root: it declares the submodules and re-exports
//! the public converter surface, so every existing caller (`router.rs`,
//! integration tests) keeps compiling unchanged.

mod djvu;
mod docx;
mod epub;
mod fb2;
mod families;
mod helpers;
mod html;
mod hwp;
mod odt;
mod ofd;
mod pdf;
mod presentation;
mod rtf;
mod spreadsheet;
mod visio;
mod visio_render;
mod xps;

/// Bridge-visible run -> span mapping (full-fidelity DOCX run formatting).
pub(crate) use helpers::docx_runs_to_odf_spans;

#[cfg(test)]
mod families_tests;
#[cfg(test)]
mod tests;

pub use djvu::{DjvuToDocxConverter, DjvuToTxtConverter};
pub use docx::{
    DocxToHtmlConverter, DocxToTxtConverter, HtmlToDocxConverter, TxtToDocxConverter,
    Word2003XmlToDocxConverter,
};
pub use epub::{
    DocxToEpubConverter, EpubToDocxConverter, EpubToHtmlConverter, EpubToTxtConverter,
    HtmlToEpubConverter, TxtToEpubConverter,
};
pub use families::{
    CsvToWoSpreadsheetConverter, HtmlzToHtmlConverter, MhtToHtmlConverter, OpcFamilyConverter,
    WoSpreadsheetToCsvConverter,
};pub use fb2::{Fb2ToDocxConverter, Fb2ToTxtConverter, HtmlToFb2Converter, TxtToFb2Converter};
pub use html::{HtmlToTxtConverter, TxtToHtmlConverter};
pub use hwp::{HwpToDocxConverter, HwpToTxtConverter};
pub use odt::{
    DocxToOdtConverter, HtmlToOdtConverter, OdtToDocxConverter, OdtToHtmlConverter,
    OdtToTxtConverter, TxtToOdtConverter,
};
pub use ofd::{OfdToDocxConverter, OfdToHtmlConverter, OfdToTxtConverter};
pub use pdf::{PdfToWoPdfConverter, WoPdfToPdfConverter};
pub use presentation::{
    OdpToWoPresentationConverter, PptToWoPresentationConverter, PptxToWoPresentationConverter,
    WoPresentationToHtmlConverter, WoPresentationToOdpConverter, WoPresentationToPptxConverter,
};
pub use rtf::{
    HtmlToRtfConverter, RtfToDocxConverter, RtfToHtmlConverter, RtfToTxtConverter,
    TxtToRtfConverter,
};
pub use spreadsheet::{
    OdsToWoSpreadsheetConverter, WoSpreadsheetToHtmlConverter, WoSpreadsheetToOdsConverter,
    WoSpreadsheetToPdfConverter, WoSpreadsheetToXlsxConverter, XlsToWoSpreadsheetConverter,
    XlsbToWoSpreadsheetConverter, XlsxToWoSpreadsheetConverter,
};
pub use visio::{
    VsdmToVsdxConverter, VsdxToVsdmConverter, VsdxToWoDiagramConverter, WoDiagramToVsdxConverter,
};
pub use visio_render::{VsdxToPngConverter, VsdxToSvgConverter};
pub use xps::{
    DocxToPdfConverter, DocxToXpsConverter, XpsToDocxConverter, XpsToHtmlConverter,
    XpsToTxtConverter,
};

pub use visio::visio_connector_to_wo;

// Converter-local helpers that the test modules exercise directly.
#[allow(unused_imports)]
pub(crate) use epub::{docx_body_to_epub_chapters, docx_to_epub, epub_to_ooxml};
#[allow(unused_imports)]
pub(crate) use fb2::{fb2_formatting_to_docx_runs, fb2_section_to_docx_paragraphs, fb2_to_ooxml};

// Shared helpers stay crate-private; the per-format modules and the test
// modules pull them in via this glob.
#[allow(unused_imports)]
pub(crate) use helpers::*;

// The variant-family content-type rewrite tables the router registers the
// `OpcFamilyConverter` instances with (ConvertService matrix, P5).
pub(crate) use families::{
    DOC_FAMILY_REWRITES, SHEET_FAMILY_REWRITES, SLIDES_FAMILY_REWRITES,
};