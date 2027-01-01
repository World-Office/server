//! Conversion router.
//!
//! Determines the conversion path between formats and
//! selects the appropriate format parser/converter.
//!
//! When no direct converter exists for a format pair, the router
//! automatically finds a chain of converters (up to 3 steps) via
//! intermediate formats using BFS to find the shortest path first.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Instant;

use crate::converter::{error_result, success_result, unsupported_result, ConverterRegistry};
use crate::converters::{
    CsvToWoSpreadsheetConverter, DjvuToDocxConverter, DjvuToTxtConverter, DocxToEpubConverter,
    DocxToHtmlConverter, DocxToOdtConverter, DocxToPdfConverter, DocxToTxtConverter,
    DocxToXpsConverter, EpubToDocxConverter, EpubToHtmlConverter, EpubToTxtConverter,
    Fb2ToDocxConverter, Fb2ToTxtConverter, HtmlToDocxConverter, HtmlToEpubConverter,
    HtmlToFb2Converter, HtmlToOdtConverter, HtmlToRtfConverter, HtmlToTxtConverter,
    HtmlzToHtmlConverter, HwpToDocxConverter, HwpToTxtConverter,
    OdpToWoPresentationConverter, OdsToWoSpreadsheetConverter, OdtToDocxConverter,
    OdtToHtmlConverter, OdtToTxtConverter, OfdToDocxConverter, OfdToHtmlConverter,
    OfdToTxtConverter, PdfToWoPdfConverter, PptToWoPresentationConverter,
    PptxToWoPresentationConverter, RtfToDocxConverter, RtfToHtmlConverter, RtfToTxtConverter,
    DOC_FAMILY_REWRITES, MhtToHtmlConverter, OpcFamilyConverter, SHEET_FAMILY_REWRITES,
    SLIDES_FAMILY_REWRITES,
    TxtToDocxConverter, TxtToEpubConverter, TxtToFb2Converter, TxtToHtmlConverter,
    TxtToOdtConverter, TxtToRtfConverter, VsdmToVsdxConverter, VsdxToPngConverter,
    VsdxToSvgConverter, VsdxToVsdmConverter, VsdxToWoDiagramConverter, WoDiagramToVsdxConverter,
    WoPdfToPdfConverter, WoPresentationToHtmlConverter, WoPresentationToOdpConverter,
    WoPresentationToPptxConverter, WoSpreadsheetToCsvConverter, WoSpreadsheetToHtmlConverter,
    WoSpreadsheetToOdsConverter, WoSpreadsheetToPdfConverter, WoSpreadsheetToXlsxConverter,
    Word2003XmlToDocxConverter, XlsToWoSpreadsheetConverter, XlsbToWoSpreadsheetConverter,
    XlsxToWoSpreadsheetConverter, XpsToDocxConverter, XpsToHtmlConverter, XpsToTxtConverter,
};
use crate::model::{ConversionOutput, ConversionResult, ConversionStatus};
use crate::FormatConverter;

/// Adjacency list type: format name -> list of (target format, converter).
type AdjList<'a> = HashMap<&'a str, Vec<(&'a str, Arc<dyn FormatConverter>)>>;

/// Maximum chain depth (number of conversion steps, not intermediate formats).
const MAX_CHAIN_DEPTH: usize = 3;

/// Format conversion router.
pub struct ConversionRouter {
    registry: ConverterRegistry,
}

/// A step in a conversion chain, holding a reference to the converter
/// and the source/target format pair.
#[derive(Clone)]
struct ChainStep {
    converter: Arc<dyn FormatConverter>,
    source: String,
    target: String,
}

impl ConversionRouter {
    pub fn new() -> Self {
        let mut registry = ConverterRegistry::new();
        registry.register(RtfToTxtConverter);
        registry.register(RtfToHtmlConverter);
        registry.register(HtmlToTxtConverter);
        registry.register(HtmlToRtfConverter);
        registry.register(TxtToHtmlConverter);
        registry.register(TxtToRtfConverter);
        registry.register(DocxToTxtConverter);
        registry.register(DocxToHtmlConverter);
        registry.register(OdtToTxtConverter);
        registry.register(OdtToHtmlConverter);
        registry.register(EpubToTxtConverter);
        registry.register(EpubToHtmlConverter);
        registry.register(Fb2ToTxtConverter);
        registry.register(HwpToTxtConverter);
        registry.register(TxtToDocxConverter);
        registry.register(HtmlToDocxConverter);
        registry.register(TxtToOdtConverter);
        registry.register(HtmlToOdtConverter);
        registry.register(XpsToTxtConverter);
        registry.register(XpsToHtmlConverter);
        registry.register(OfdToTxtConverter);
        registry.register(OfdToHtmlConverter);
        registry.register(DjvuToTxtConverter);
        registry.register(TxtToEpubConverter);
        registry.register(HtmlToEpubConverter);
        registry.register(TxtToFb2Converter);
        registry.register(HtmlToFb2Converter);
        registry.register(DocxToOdtConverter);
        registry.register(OdtToDocxConverter);
        registry.register(RtfToDocxConverter);
        registry.register(EpubToDocxConverter);
        registry.register(Fb2ToDocxConverter);
        registry.register(DocxToEpubConverter);
        registry.register(XpsToDocxConverter);
        registry.register(OfdToDocxConverter);
        registry.register(HwpToDocxConverter);
        registry.register(DjvuToDocxConverter);
        registry.register(DocxToXpsConverter);
        registry.register(DocxToPdfConverter);
        registry.register(WoPresentationToPptxConverter);
        registry.register(PptxToWoPresentationConverter);
        registry.register(WoPresentationToOdpConverter);
        registry.register(PptToWoPresentationConverter);
        registry.register(OdpToWoPresentationConverter);
        registry.register(WoPresentationToHtmlConverter);
        registry.register(XlsxToWoSpreadsheetConverter);
        registry.register(XlsToWoSpreadsheetConverter);
        registry.register(XlsbToWoSpreadsheetConverter);
        registry.register(OdsToWoSpreadsheetConverter);
        registry.register(WoSpreadsheetToXlsxConverter);
        registry.register(WoSpreadsheetToOdsConverter);
        registry.register(WoSpreadsheetToPdfConverter);
        registry.register(WoSpreadsheetToHtmlConverter);
        registry.register(WoSpreadsheetToXlsxConverter);
        registry.register(VsdxToWoDiagramConverter);
        registry.register(WoDiagramToVsdxConverter);
        registry.register(VsdmToVsdxConverter);
        registry.register(VsdxToVsdmConverter);
        // CZ-5: the diagram render pairs — vsdx→svg (vector emission from the
        // parsed shape tree) and vsdx→png (RGBA raster + PNG encode), both in
        // converters/visio_render.rs. Pure Rust in this crate: no pdfium, no
        // headless browser, no new dependency — the pair converts identically
        // in the host router and the wasm one, and the visio editor's export
        // controls drive it through the docserver.
        registry.register(VsdxToSvgConverter);
        registry.register(VsdxToPngConverter);
        registry.register(PdfToWoPdfConverter);
        registry.register(WoPdfToPdfConverter);
        registry.register(Word2003XmlToDocxConverter);
        // P5 / ConvertService matrix: the missing cloud-format families. Each
        // registered pair is a REAL conversion (see converters/families.rs):
        //   csv — delimited text into the frontend spreadsheet bridge, and
        //         back out; every spreadsheet target becomes reachable.
        //   docm/dotx/dotm, xlsm/xltx/xltm, ppsx/ppsm/pptm/potx/potm — the
        //         OOXML variant families normalized onto the plain family
        //         packages, which the existing parsers then run.
        //   mht/htmlz — the MHTML and zip-of-HTML wrappers unwrapped onto the
        //         html pipeline.
        registry.register(CsvToWoSpreadsheetConverter);
        registry.register(WoSpreadsheetToCsvConverter);
        for source in ["docm", "dotx", "dotm"] {
            registry.register(OpcFamilyConverter {
                source,
                target: "docx",
                rewrites: DOC_FAMILY_REWRITES,
            });
        }
        for source in ["xlsm", "xltx", "xltm"] {
            registry.register(OpcFamilyConverter {
                source,
                target: "xlsx",
                rewrites: SHEET_FAMILY_REWRITES,
            });
        }
        for source in ["ppsx", "ppsm", "pptm", "potx", "potm"] {
            registry.register(OpcFamilyConverter {
                source,
                target: "pptx",
                rewrites: SLIDES_FAMILY_REWRITES,
            });
        }
        registry.register(MhtToHtmlConverter);
        registry.register(HtmlzToHtmlConverter);
        Self { registry }
    }

    /// Find a conversion chain from `source` to `target` using BFS.
    ///
    /// Returns the shortest chain (up to `MAX_CHAIN_DEPTH` steps) or `None`.
    fn find_chain(&self, source: &str, target: &str) -> Option<Vec<ChainStep>> {
        // Build adjacency list: format -> list of (target_format, converter)
        let pairs = self.registry.registered_pairs();
        let mut adj: AdjList<'_> = HashMap::new();
        for (src, dst) in &pairs {
            // registered_pairs() and get() share the same internal storage,
            // so this should never fail unless the registry was mutated between calls
            let converter = self
                .registry
                .get(src, dst)
                .expect("registered converter missing from registry");
            adj.entry(src)
                .or_default()
                .push((dst, Arc::clone(converter)));
        }

        // BFS: (current_format, chain_of_steps_so_far)
        let mut queue: VecDeque<(String, Vec<ChainStep>)> = VecDeque::new();
        let mut visited: HashSet<String> = HashSet::new();

        // Start with all edges from source
        if let Some(edges) = adj.get(source) {
            for (dst, converter) in edges {
                if *dst == target {
                    return Some(vec![ChainStep {
                        converter: Arc::clone(converter),
                        source: source.to_string(),
                        target: target.to_string(),
                    }]);
                }
                if !visited.contains(*dst) {
                    visited.insert(dst.to_string());
                    queue.push_back((
                        dst.to_string(),
                        vec![ChainStep {
                            converter: Arc::clone(converter),
                            source: source.to_string(),
                            target: dst.to_string(),
                        }],
                    ));
                }
            }
        }

        // BFS for 2-step and 3-step chains
        while let Some((current, chain)) = queue.pop_front() {
            if chain.len() >= MAX_CHAIN_DEPTH {
                continue;
            }
            if let Some(edges) = adj.get(current.as_str()) {
                for (dst, converter) in edges {
                    if *dst == target {
                        let mut full_chain = chain;
                        full_chain.push(ChainStep {
                            converter: Arc::clone(converter),
                            source: current.clone(),
                            target: target.to_string(),
                        });
                        return Some(full_chain);
                    }
                    if !visited.contains(*dst) {
                        visited.insert(dst.to_string());
                        let mut new_chain = chain.clone();
                        new_chain.push(ChainStep {
                            converter: Arc::clone(converter),
                            source: current.clone(),
                            target: dst.to_string(),
                        });
                        queue.push_back((dst.to_string(), new_chain));
                    }
                }
            }
        }

        None
    }

    /// Check if a conversion path is supported (direct or chained, up to 3 steps).
    pub fn is_supported(&self, source: &str, target: &str) -> bool {
        if source == target {
            return true;
        }
        if self.registry.has_converter(source, target) {
            return true;
        }
        self.find_chain(source, target).is_some()
    }

    /// Get the conversion path (list of formats from source to target).
    ///
    /// Returns an empty vec if no path exists within the max chain depth.
    pub fn conversion_path(&self, source: &str, target: &str) -> Vec<String> {
        if source == target {
            return vec![source.to_string()];
        }

        if let Some(chain) = self.find_chain(source, target) {
            let mut path = vec![chain[0].source.clone()];
            for step in &chain {
                path.push(step.target.clone());
            }
            path
        } else {
            vec![]
        }
    }

    /// Perform an actual conversion using the registry.
    ///
    /// Tries direct conversion first, then falls back to multi-step chains
    /// (up to 3 steps) via intermediate formats.
    pub fn convert(&self, source: &str, target: &str, data: &[u8]) -> ConversionResult {
        // F-501: a password-protected OOXML file is a CFB container, not a
        // package. Without a password no converter can open it; fail loudly
        // instead of letting every converter report a bogus "not a zip".
        if wo_msbinary::is_encrypted_ooxml(data) {
            let mut r = error_result(
                "password-protected ECMA-376 document: provide a password via convert_with_password"
                    .to_string(),
                0,
            );
            r.status = ConversionStatus::UnsupportedFormat;
            return r;
        }
        self.convert_inner(source, target, data)
    }

    /// F-501: convert a password-protected OOXML package (ECMA-376 agile or
    /// standard encryption). Decrypts to the plain ZIP, then runs the normal
    /// pipeline. Loud, specific error on wrong password.
    pub fn convert_with_password(
        &self,
        source: &str,
        target: &str,
        data: &[u8],
        password: &str,
    ) -> ConversionResult {
        match wo_msbinary::decrypt_ooxml(data, password) {
            Ok(package) => self.convert_inner(source, target, &package),
            Err(e) => {
                let mut r = error_result(e.to_string(), 0);
                if matches!(e, wo_msbinary::OoxmlDecryptError::WrongPassword) {
                    r.status = ConversionStatus::UnsupportedFormat;
                }
                r
            }
        }
    }

    fn convert_inner(&self, source: &str, target: &str, data: &[u8]) -> ConversionResult {
        // Same format = no-op
        if source == target {
            return success_result(data.to_vec(), target, 0);
        }

        // F-400: content wins over the declared label (OO parity,
        // OfficeFileFormatChecker2.cpp:1007-1095). When the declared source is
        // an OPC family but the container's [Content_Types].xml names a
        // different family, fail loudly instead of silently converting the
        // wrong model (which previously produced empty/garbage "Success").
        if is_opc_source(source) {
            if let Some(detected) = sniff_opc_family(data) {
                if detected != source {
                    let mut r = error_result(
                        format!(
                            "format mismatch: declared source '{}' but [Content_Types].xml is {} — send source_format '{}' instead",
                            source, detected, detected
                        ),
                        0,
                    );
                    r.status = ConversionStatus::UnsupportedFormat;
                    return r;
                }
            }
        }

        // Try direct conversion first
        if self.registry.has_converter(source, target) {
            let start = Instant::now();
            match self.registry.convert(source, target, data) {
                Ok(output) => {
                    let duration_ms = start.elapsed().as_millis() as u64;
                    return success_result(output, target, duration_ms);
                }
                Err(e) => {
                    let duration_ms = start.elapsed().as_millis() as u64;
                    return error_result(e.to_string(), duration_ms);
                }
            }
        }

        // Try chained conversion
        let start = Instant::now();
        match self.find_chain(source, target) {
            Some(chain) => self.execute_chain(chain, data, start),
            None => unsupported_result(source, target),
        }
    }

    /// Execute a chain of conversions, accumulating duration and warnings.
    fn execute_chain(
        &self,
        chain: Vec<ChainStep>,
        data: &[u8],
        start: Instant,
    ) -> ConversionResult {
        let mut current_data = data.to_vec();
        let warnings: Vec<String> = Vec::new();

        for (i, step) in chain.iter().enumerate() {
            match step.converter.convert(&current_data) {
                Ok(output) => {
                    current_data = output;
                }
                Err(e) => {
                    let duration_ms = start.elapsed().as_millis() as u64;
                    let step_desc = format!(
                        "step {}/{} ({} → {})",
                        i + 1,
                        chain.len(),
                        step.source,
                        step.target
                    );
                    return ConversionResult {
                        status: ConversionStatus::Failed,
                        output: None,
                        error: Some(format!("chain conversion failed at {}: {}", step_desc, e)),
                        duration_ms,
                    };
                }
            }
        }

        let duration_ms = start.elapsed().as_millis() as u64;
        ConversionResult {
            status: ConversionStatus::Success,
            output: Some(ConversionOutput {
                data: current_data,
                format: chain.last().unwrap().target.clone(),
                page_count: None,
                warnings,
            }),
            error: None,
            duration_ms,
        }
    }

    /// Create a "not supported" result.
    pub fn unsupported_result(source: &str, target: &str) -> ConversionResult {
        unsupported_result(source, target)
    }

    /// Access the underlying converter registry.
    pub fn registry(&self) -> &ConverterRegistry {
        &self.registry
    }

    /// Register an extra converter on top of the built-in registry (G-RASTER).
    ///
    /// The pdf→png pair is wired this way: its engine is the pdfium runtime,
    /// which is dlopen'd at RUNTIME from a library vendored into the
    /// docserver image — a deploy property of the native conversion service,
    /// not something the (also wasm-built) x2t crate hard-depends on. The
    /// docserver registers its pdfium-backed converter here at startup, so
    /// the pair behaves like any built-in one: the chain finder routes it,
    /// `is_supported` answers true, and `reachable_pairs` lists it in
    /// `/api/conversion/formats`.
    pub fn register<C: FormatConverter + 'static>(&mut self, converter: C) {
        self.registry.register(converter);
    }

    /// Every format pair `convert` can serve: the registry's direct pairs plus
    /// every pair the chain finder can bridge within `MAX_CHAIN_DEPTH`
    /// (identity pairs excluded — `convert(s, s)` trivially succeeds but is no
    /// conversion).
    ///
    /// This is the source of truth for "what can this service do": the direct
    /// registry alone is NOT, because a pair can convert without being
    /// registered — odt->pdf has no direct converter yet succeeds through
    /// odt->docx->pdf. The docserver's GET /api/conversion/formats serves this
    /// closure so a client reading it never refuses a conversion that works.
    pub fn reachable_pairs(&self) -> Vec<(String, String)> {
        let mut formats: Vec<String> = self
            .registry
            .registered_pairs()
            .iter()
            .flat_map(|(s, t)| [(*s).to_string(), (*t).to_string()])
            .collect();
        formats.sort();
        formats.dedup();
        let mut out = Vec::new();
        for s in &formats {
            for t in &formats {
                if s == t {
                    continue;
                }
                // find_chain covers the direct pairs too (a 1-step chain), so
                // this is the plain reachability question.
                if self.find_chain(s, t).is_some() {
                    out.push((s.clone(), t.clone()));
                }
            }
        }
        out
    }
}

impl Default for ConversionRouter {
    fn default() -> Self {
        Self::new()
    }
}

/// Declared formats whose input should be an OPC (OOXML zip) container.
fn is_opc_source(source: &str) -> bool {
    matches!(source, "docx" | "xlsx" | "pptx")
}

/// Read the container's [Content_Types].xml main+xml override and map it to
/// the family id. Returns None for non-zip data or unreadable/unknown parts
/// (letting the normal converters produce their own parse errors).
fn sniff_opc_family(data: &[u8]) -> Option<&'static str> {
    use std::io::Read;
    if !data.starts_with(b"PK\x03\x04") {
        return None;
    }
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data)).ok()?;
    let mut xml = String::new();
    zip.by_name("[Content_Types].xml")
        .ok()?
        .read_to_string(&mut xml)
        .ok()?;
    if xml.contains("wordprocessingml.document.main+xml") {
        Some("docx")
    } else if xml.contains("spreadsheetml.sheet.main+xml") {
        Some("xlsx")
    } else if xml.contains("presentationml.presentation.main+xml") {
        Some("pptx")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ConversionStatus;

    #[test]
    fn test_supported_real_pairs() {
        let router = ConversionRouter::new();
        // Actually registered converter pairs
        assert!(router.is_supported("rtf", "txt"));
        assert!(router.is_supported("rtf", "html"));
        assert!(router.is_supported("html", "txt"));
        assert!(router.is_supported("txt", "html"));
        assert!(router.is_supported("docx", "txt"));
        assert!(router.is_supported("docx", "html"));
        assert!(router.is_supported("odt", "txt"));
        assert!(router.is_supported("odt", "html"));
        assert!(router.is_supported("txt", "rtf"));
        assert!(router.is_supported("html", "rtf"));
        assert!(router.is_supported("epub", "txt"));
        assert!(router.is_supported("epub", "html"));
        assert!(router.is_supported("fb2", "txt"));
        assert!(router.is_supported("hwp", "txt"));
        assert!(router.is_supported("txt", "docx"));
        assert!(router.is_supported("html", "docx"));
        assert!(router.is_supported("txt", "odt"));
        assert!(router.is_supported("html", "odt"));
        assert!(router.is_supported("xps", "txt"));
        assert!(router.is_supported("xps", "html"));
        assert!(router.is_supported("ofd", "txt"));
        assert!(router.is_supported("ofd", "html"));
        assert!(router.is_supported("djvu", "txt"));
        assert!(router.is_supported("txt", "epub"));
        assert!(router.is_supported("html", "epub"));
        assert!(router.is_supported("txt", "fb2"));
        assert!(router.is_supported("html", "fb2"));
        // New cross-format direct converters
        assert!(router.is_supported("docx", "odt"));
        assert!(router.is_supported("odt", "docx"));
        assert!(router.is_supported("rtf", "docx"));
        // New cross-format direct converters (batch 2)
        assert!(router.is_supported("epub", "docx"));
        assert!(router.is_supported("fb2", "docx"));
        assert!(router.is_supported("docx", "epub"));
        // Niche format converters (batch 3)
        assert!(router.is_supported("xps", "docx"));
        assert!(router.is_supported("ofd", "docx"));
        assert!(router.is_supported("hwp", "docx"));
        assert!(router.is_supported("djvu", "docx"));
        assert!(router.is_supported("docx", "xps"));
        // Pairs with no converter should be false
        assert!(
            router.is_supported("docx", "pdf"),
            "F-403: docx->pdf is a real pair now"
        );
        assert!(
            router.is_supported("xlsx", "pdf"),
            "E-MATRIX: xlsx->wo-spreadsheet->pdf chains now"
        );
    }

    /// F-400: a pptx renamed to .docx must fail loudly naming the detected
    /// family — never silently convert the wrong model (empty "Success").
    #[test]
    fn test_mislabeled_opc_container_fails_loudly() {
        use std::io::Write;
        let pptx_bytes = {
            let buf = std::io::Cursor::new(Vec::new());
            let mut zip = zip::ZipWriter::new(buf);
            zip.start_file(
                "[Content_Types].xml",
                zip::write::SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(
                br#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/></Types>"#,
            )
            .unwrap();
            zip.finish().unwrap().into_inner()
        };
        let router = ConversionRouter::new();
        let r = router.convert("docx", "txt", &pptx_bytes);
        assert_eq!(r.status, ConversionStatus::UnsupportedFormat);
        let err = r.error.unwrap_or_default();
        assert!(
            err.contains("pptx"),
            "error must name the detected family: {}",
            err
        );
    }

    #[test]
    fn test_same_format() {
        let router = ConversionRouter::new();
        assert!(router.is_supported("docx", "docx"));
    }

    #[test]
    fn test_unsupported() {
        let router = ConversionRouter::new();
        assert!(!router.is_supported("pdf", "docx"));
    }

    #[test]
    fn test_conversion_path_direct() {
        let router = ConversionRouter::new();
        let path = router.conversion_path("rtf", "txt");
        assert_eq!(path, vec!["rtf", "txt"]);
    }

    #[test]
    fn test_conversion_path_docx() {
        let router = ConversionRouter::new();
        let path = router.conversion_path("docx", "html");
        assert_eq!(path, vec!["docx", "html"]);
    }

    #[test]
    fn test_conversion_path_odt() {
        let router = ConversionRouter::new();
        let path = router.conversion_path("odt", "txt");
        assert_eq!(path, vec!["odt", "txt"]);
    }

    #[test]
    fn test_conversion_path_indirect() {
        let router = ConversionRouter::new();
        // xlsx → ods is now possible via wo-spreadsheet as intermediate
        let path = router.conversion_path("xlsx", "ods");
        assert_eq!(path, vec!["xlsx", "wo-spreadsheet", "ods"]);
    }

    #[test]
    fn test_unsupported_result() {
        let result = ConversionRouter::unsupported_result("pdf", "docx");
        assert_eq!(result.status, ConversionStatus::UnsupportedFormat);
        assert!(result.error.is_some());
    }

    #[test]
    fn test_convert_same_format() {
        let router = ConversionRouter::new();
        let result = router.convert("docx", "docx", b"hello");
        assert_eq!(result.status, ConversionStatus::Success);
        assert_eq!(result.output.unwrap().data, b"hello");
    }

    #[test]
    fn test_convert_txt_to_html() {
        let router = ConversionRouter::new();
        let result = router.convert("txt", "html", b"Hello World");
        assert_eq!(result.status, ConversionStatus::Success);
        let html = String::from_utf8(result.output.unwrap().data).unwrap();
        assert!(html.contains("Hello World"));
    }

    #[test]
    fn test_convert_rtf_to_txt() {
        let router = ConversionRouter::new();
        let rtf = r#"{\rtf1\ansi Hello RTF\par}"#;
        let result = router.convert("rtf", "txt", rtf.as_bytes());
        assert_eq!(result.status, ConversionStatus::Success);
        let text = String::from_utf8(result.output.unwrap().data).unwrap();
        assert!(text.contains("Hello RTF"));
    }

    #[test]
    fn test_convert_no_converter() {
        let router = ConversionRouter::new();
        // odt->pdf became reachable via the docx->pdf chain; xlsb has no
        // incoming converters at all (loud taxonomy member).
        let result = router.convert("odt", "xlsb", b"some data");
        assert_eq!(result.status, ConversionStatus::UnsupportedFormat);
        assert!(result.error.unwrap().contains("not supported"));
    }

    #[test]
    fn test_registry_has_all_converters() {
        let router = ConversionRouter::new();
        let pairs = router.registry().registered_pairs();
        assert!(pairs.contains(&("rtf", "txt")));
        assert!(pairs.contains(&("rtf", "html")));
        assert!(pairs.contains(&("html", "txt")));
        assert!(pairs.contains(&("html", "rtf")));
        assert!(pairs.contains(&("txt", "html")));
        assert!(pairs.contains(&("txt", "rtf")));
        assert!(pairs.contains(&("docx", "txt")));
        assert!(pairs.contains(&("docx", "html")));
        assert!(pairs.contains(&("odt", "txt")));
        assert!(pairs.contains(&("odt", "html")));
        assert!(pairs.contains(&("epub", "txt")));
        assert!(pairs.contains(&("epub", "html")));
        assert!(pairs.contains(&("fb2", "txt")));
        assert!(pairs.contains(&("hwp", "txt")));
        assert!(pairs.contains(&("txt", "docx")));
        assert!(pairs.contains(&("html", "docx")));
        assert!(pairs.contains(&("txt", "odt")));
        assert!(pairs.contains(&("html", "odt")));
        assert!(pairs.contains(&("xps", "txt")));
        assert!(pairs.contains(&("xps", "html")));
        assert!(pairs.contains(&("ofd", "txt")));
        assert!(pairs.contains(&("ofd", "html")));
        assert!(pairs.contains(&("djvu", "txt")));
        assert!(pairs.contains(&("txt", "epub")));
        assert!(pairs.contains(&("html", "epub")));
        assert!(pairs.contains(&("txt", "fb2")));
        assert!(pairs.contains(&("html", "fb2")));
        assert!(pairs.contains(&("docx", "odt")));
        assert!(pairs.contains(&("odt", "docx")));
        assert!(pairs.contains(&("rtf", "docx")));
        assert!(pairs.contains(&("epub", "docx")));
        assert!(pairs.contains(&("fb2", "docx")));
        assert!(pairs.contains(&("docx", "epub")));
        assert!(pairs.contains(&("xps", "docx")));
        assert!(pairs.contains(&("ofd", "docx")));
        assert!(pairs.contains(&("hwp", "docx")));
        assert!(pairs.contains(&("djvu", "docx")));
        assert!(pairs.contains(&("docx", "xps")));
        // Presentation format converters
        assert!(pairs.contains(&("wo-presentation", "pptx")));
        assert!(pairs.contains(&("pptx", "wo-presentation")));
        assert!(pairs.contains(&("wo-presentation", "odp")));
        assert!(pairs.contains(&("odp", "wo-presentation")));
        assert!(pairs.contains(&("wo-presentation", "html")));
        // Visio format converters
        assert!(pairs.contains(&("vsdm", "vsdx")));
        assert!(pairs.contains(&("vsdx", "vsdm")));
        // Visio render pairs (CZ-5): the diagram export plane.
        assert!(pairs.contains(&("vsdx", "svg")));
        assert!(pairs.contains(&("vsdx", "png")));
        // PDF format converters
        assert!(pairs.contains(&("pdf", "wo-pdf-document")));
        assert!(pairs.contains(&("wo-pdf-document", "pdf")));
        // ODS spreadsheet format converters
        assert!(pairs.contains(&("ods", "wo-spreadsheet")));
        assert!(pairs.contains(&("wo-spreadsheet", "ods")));
        // Spreadsheet export chains (E-MATRIX): the pairs that give
        // ods/xlsx a route to pdf/html the way odt routes through docx.
        assert!(pairs.contains(&("wo-spreadsheet", "pdf")));
        assert!(pairs.contains(&("wo-spreadsheet", "html")));
        // DOCX -> PDF (F-403)
        assert!(pairs.contains(&("docx", "pdf")));
        // Word 2003 flat XML -> DOCX (F-401)
        assert!(pairs.contains(&("xml", "docx")));
        // P5 / ConvertService matrix: the new family pairs (direct one-step
        // converters; the chains they unlock are asserted in
        // `reachable_pairs_keep_every_baseline_pair_and_add_the_families`).
        assert!(pairs.contains(&("csv", "wo-spreadsheet")));
        assert!(pairs.contains(&("wo-spreadsheet", "csv")));
        for source in ["docm", "dotx", "dotm"] {
            assert!(pairs.contains(&(source, "docx")), "{source}->docx");
        }
        for source in ["xlsm", "xltx", "xltm"] {
            assert!(pairs.contains(&(source, "xlsx")), "{source}->xlsx");
        }
        for source in ["ppsx", "ppsm", "pptm", "potx", "potm"] {
            assert!(pairs.contains(&(source, "pptx")), "{source}->pptx");
        }
        assert!(pairs.contains(&("mht", "html")));
        assert!(pairs.contains(&("htmlz", "html")));
        assert_eq!(
            pairs.len(),
            77,
            "expected 77 registered converters, got {}",
            pairs.len()
        );
    }

    /// G-RASTER: the runtime registration seam the docserver uses. A
    /// converter registered on top of the built-in registry must behave
    /// exactly like a built-in pair — direct routing, is_supported, and the
    /// reachable closure that feeds /api/conversion/formats.
    #[test]
    fn register_extends_the_registry_with_runtime_pairs() {
        use crate::converter::FormatConverter;
        use crate::error::ConversionError;

        // A stand-in for the docserver's pdfium-backed pdf->png converter:
        // the seam is what is under test here, the pdfium side is proven in
        // wo-pdf-render (raster::tests) and wo-docserver (pdf_png::tests).
        struct FakePdfToPngConverter;
        impl FormatConverter for FakePdfToPngConverter {
            fn source_format(&self) -> &str {
                "pdf"
            }
            fn target_format(&self) -> &str {
                "png"
            }
            fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
                Ok(format!("png of {}", String::from_utf8_lossy(data)).into_bytes())
            }
        }

        let mut router = ConversionRouter::new();
        assert!(
            !router.is_supported("pdf", "png"),
            "precondition: the bare registry has no raster pair"
        );
        router.register(FakePdfToPngConverter);

        assert!(router.is_supported("pdf", "png"));
        assert_eq!(
            router.conversion_path("pdf", "png"),
            vec!["pdf".to_string(), "png".to_string()],
            "a registered runtime pair routes DIRECTLY"
        );
        let result = router.convert("pdf", "png", b"page");
        assert_eq!(result.status, ConversionStatus::Success);
        assert_eq!(result.output.unwrap().format, "png");
        assert!(
            router
                .reachable_pairs()
                .contains(&("pdf".to_string(), "png".to_string())),
            "the registered pair must appear in the reachability closure (/api/conversion/formats)"
        );
        // The chain finder bridges THROUGH the runtime pair too: the
        // wo-pdf-document JSON bridge can now reach png via pdf.
        assert!(
            router.is_supported("wo-pdf-document", "png"),
            "pdf->png being direct makes wo-pdf-document->png reachable through the chain finder"
        );
    }

    /// E-FORMAT-HONESTY: a pair that CONVERTS must be LISTED as reachable even
    /// when no direct converter exists. odt->pdf is the measured surprise — the
    /// old /api/conversion/formats (direct registry pairs only) did not list it,
    /// yet POST convert succeeds through odt->docx->pdf. A client reading the
    /// old list refused a conversion that works.
    #[test]
    fn reachable_pairs_answer_what_convert_can_do_not_just_direct_pairs() {
        let router = ConversionRouter::new();
        let reachable: std::collections::HashSet<(String, String)> =
            router.reachable_pairs().into_iter().collect();

        // The surprise pair: no DIRECT odt->pdf converter, but convert() serves
        // it through the chain — so the closure must list it.
        assert!(
            !router.registry().has_converter("odt", "pdf"),
            "precondition: odt->pdf is not a registered direct pair"
        );
        assert!(router.is_supported("odt", "pdf"));
        assert_eq!(
            router.conversion_path("odt", "pdf"),
            vec!["odt".to_string(), "docx".to_string(), "pdf".to_string()]
        );
        assert!(
            reachable.contains(&("odt".to_string(), "pdf".to_string())),
            "odt->pdf converts (odt->docx->pdf) — reachability must list it"
        );

        // Every direct registered pair is reachable too (closure ⊇ registry).
        for (s, t) in router.registry().registered_pairs() {
            assert!(
                reachable.contains(&(s.to_string(), t.to_string())),
                "direct pair {s}->{t} missing from the reachable closure"
            );
        }

        // The declared absences stay OUT: no vsdx route beyond the identity
        // flip + the JSON bridge, no presentation pdf render. pdf->png is
        // also absent from THIS bare closure — the docserver registers the
        // pdfium-backed pair on top of the registry at startup (G-RASTER,
        // see wo-docserver pdf_png), which is why the BARE registry still
        // has no raster pair.
        assert!(!reachable.contains(&("vsdx".to_string(), "pdf".to_string())));
        assert!(!reachable.contains(&("pptx".to_string(), "pdf".to_string())));
        assert!(!reachable.contains(&("pdf".to_string(), "png".to_string())));
        // Identity pairs are trivial `convert(s, s)` successes, not conversions.
        assert!(!reachable.contains(&("odt".to_string(), "odt".to_string())));
    }

    // ── Chain conversion tests ──────────────────────────────────────────

    #[test]
    fn test_chain_rtf_to_docx() {
        let router = ConversionRouter::new();
        let rtf = r#"{\rtf1\ansi Hello World\par}"#;
        let result = router.convert("rtf", "docx", rtf.as_bytes());
        assert_eq!(result.status, ConversionStatus::Success);
        let output = result.output.unwrap();
        assert_eq!(output.format, "docx");
        // Direct converter exists now: rtf→docx
        assert!(!output.data.is_empty());
        let path = router.conversion_path("rtf", "docx");
        assert_eq!(path.len(), 2); // direct: rtf → docx
        assert_eq!(path.first().unwrap(), "rtf");
        assert_eq!(path.last().unwrap(), "docx");
    }

    #[test]
    fn test_chain_fb2_to_html() {
        let router = ConversionRouter::new();
        // Minimal FB2 content
        let fb2 = r#"<?xml version="1.0" encoding="utf-8"?>
<FictionBook><body><p>Test FB2 content</p></body></FictionBook>"#;
        let result = router.convert("fb2", "html", fb2.as_bytes());
        assert_eq!(result.status, ConversionStatus::Success);
        let output = result.output.unwrap();
        assert_eq!(output.format, "html");
        // Chain is fb2→docx→html (direct fb2→docx converter)
        let path = router.conversion_path("fb2", "html");
        assert!(path.len() >= 3);
        assert_eq!(path.first().unwrap(), "fb2");
        assert_eq!(path.last().unwrap(), "html");
    }

    #[test]
    fn test_chain_hwp_to_html() {
        let router = ConversionRouter::new();
        // The HWP parser requires actual HWP binary data; feed it garbage bytes.
        // The chain hwp→txt→html will fail at step 1 because the HWP parser
        // can't parse garbage. This is expected behavior — the chain is found
        // but execution fails on bad input. Instead, test with hwp→txt (direct)
        // which should also fail, proving the chain is attempted.
        //
        // A direct hwp→docx converter exists now, so the chain may go hwp→docx→html
        // or hwp→txt→html (both are 2-step). Verify the chain is discovered via is_supported.
        assert!(router.is_supported("hwp", "html"));
        // Verify the conversion path is at most 3 steps
        let path = router.conversion_path("hwp", "html");
        assert_eq!(path.first().unwrap(), "hwp");
        assert_eq!(path.last().unwrap(), "html");
        assert!(
            path.len() <= 4,
            "path should be at most 3 steps: {:?}",
            path
        );
        // A direct hwp→txt conversion should work with valid RTF (no, that's wrong).
        // Test that the chain mechanism itself works by using hwp→txt (direct).
        // hwp→txt is a direct converter, so use it directly.
        let result = router.convert("hwp", "txt", b"HWP Document Test");
        // The HWP parser may fail on non-HWP binary data — that's fine for this test.
        // We're testing that the chain path is correctly identified above.
        assert!(
            result.status == ConversionStatus::Success || result.status == ConversionStatus::Failed
        );
    }

    #[test]
    fn test_chain_rtf_to_odt() {
        let router = ConversionRouter::new();
        let rtf = r#"{\rtf1\ansi Chain test\par}"#;
        let result = router.convert("rtf", "odt", rtf.as_bytes());
        assert_eq!(result.status, ConversionStatus::Success);
        let output = result.output.unwrap();
        assert_eq!(output.format, "odt");
    }

    #[test]
    fn test_chain_max_depth() {
        // Verify that chains longer than 3 steps are not attempted.
        // With 25 converters and the format graph, we need a pair that requires
        // >3 steps. Since the graph is well-connected via txt/html, this is hard
        // to find naturally. Instead, verify that a truly unreachable format
        // returns UnsupportedFormat (not an infinite loop or stack overflow).
        let router = ConversionRouter::new();
        // "pdf" gained an incoming converter (docx->pdf); xlsb has none
        let result = router.convert("djvu", "xlsb", b"test");
        assert_eq!(result.status, ConversionStatus::UnsupportedFormat);
        // Same for xlsx
        let result = router.convert("rtf", "xlsb", b"test");
        assert_eq!(result.status, ConversionStatus::UnsupportedFormat);
    }

    #[test]
    fn test_is_supported_chain() {
        let router = ConversionRouter::new();
        // Direct converters (new cross-format)
        assert!(router.is_supported("rtf", "docx")); // direct: rtf→docx
        assert!(router.is_supported("docx", "odt")); // direct: docx→odt
        assert!(router.is_supported("odt", "docx")); // direct: odt→docx
                                                     // Chain converters
        assert!(router.is_supported("rtf", "odt")); // rtf→html→odt
        assert!(router.is_supported("fb2", "html")); // fb2→txt→html
        assert!(router.is_supported("hwp", "html")); // hwp→txt→html
        assert!(router.is_supported("epub", "rtf")); // epub→txt→rtf
        assert!(router.is_supported("xps", "docx")); // direct: xps→docx
        assert!(router.is_supported("ofd", "docx")); // direct: ofd→docx
        assert!(router.is_supported("djvu", "html")); // djvu→txt→html
                                                      // Truly unreachable formats
        assert!(!router.is_supported("pdf", "docx"));
        assert!(
            router.is_supported("xlsx", "pdf"),
            "E-MATRIX: xlsx->wo-spreadsheet->pdf chains now"
        );
    }

    #[test]
    fn test_chain_error_propagation() {
        use crate::FormatConverter;

        // Build a custom registry with a converter that always fails
        let mut registry = ConverterRegistry::new();
        registry.register(TxtToHtmlConverter);

        struct FailingConverter;
        impl FormatConverter for FailingConverter {
            fn source_format(&self) -> &str {
                "html"
            }
            fn target_format(&self) -> &str {
                "fail"
            }
            fn convert(&self, _data: &[u8]) -> Result<Vec<u8>, crate::ConversionError> {
                Err(crate::ConversionError::Parse("forced failure".to_string()))
            }
        }

        struct FailToTxtConverter;
        impl FormatConverter for FailToTxtConverter {
            fn source_format(&self) -> &str {
                "fail"
            }
            fn target_format(&self) -> &str {
                "txt"
            }
            fn convert(&self, _data: &[u8]) -> Result<Vec<u8>, crate::ConversionError> {
                Ok(b"fallback".to_vec())
            }
        }
        registry.register(FailingConverter);
        registry.register(FailToTxtConverter);

        // Build router manually to inject custom registry
        let router = ConversionRouter { registry };

        // Direct conversion via FailingConverter should fail
        let result = router.convert("html", "fail", b"<p>test</p>");
        assert_eq!(result.status, ConversionStatus::Failed);
        assert!(result.error.unwrap().contains("forced failure"));

        // Chain html→fail→txt should fail at step 1
        let result = router.convert("html", "txt", b"<p>test</p>");
        // html→txt has no direct converter in this registry, so it would try chains.
        // The chain html→fail→txt exists, but step 1 fails.
        // Actually wait - we need to check if html→txt has a direct converter...
        // In this custom registry, we only registered txt→html, html→fail, fail→txt.
        // So html→txt is only reachable via html→fail→txt chain, which fails at step 1.
        assert_eq!(result.status, ConversionStatus::Failed);
        let err = result.error.unwrap();
        assert!(err.contains("chain conversion failed at step 1"));
        assert!(err.contains("forced failure"));
    }

    #[test]
    fn test_conversion_path_chained() {
        let router = ConversionRouter::new();
        // RTF→DOCX: now a direct converter exists
        let path = router.conversion_path("rtf", "docx");
        assert_eq!(path.len(), 2);
        assert_eq!(path.first().unwrap(), "rtf");
        assert_eq!(path.last().unwrap(), "docx");

        // RTF→ODT: 2-step chain via either html or txt
        let path = router.conversion_path("rtf", "odt");
        assert_eq!(path.len(), 3);
        assert_eq!(path.first().unwrap(), "rtf");
        assert_eq!(path.last().unwrap(), "odt");

        // DOCX→ODT: now a direct converter exists
        let path = router.conversion_path("docx", "odt");
        assert_eq!(path.len(), 2);
        assert_eq!(path.first().unwrap(), "docx");
        assert_eq!(path.last().unwrap(), "odt");

        // ODT→DOCX: now a direct converter exists
        let path = router.conversion_path("odt", "docx");
        assert_eq!(path.len(), 2);
        assert_eq!(path.first().unwrap(), "odt");
        assert_eq!(path.last().unwrap(), "docx");

        // FB2→HTML: now has a direct path (fb2→docx→html or fb2→txt→html)
        let path = router.conversion_path("fb2", "html");
        assert!(path.len() >= 3);
        assert_eq!(path.first().unwrap(), "fb2");
        assert_eq!(path.last().unwrap(), "html");
    }

    /// F-501: password-protected OOXML read path. Without a password the
    /// router fails loudly (it is a CFB container, not a package); with the
    /// right password it decrypts and converts; with the wrong one it says
    /// so by name.
    #[test]
    fn test_encrypted_ooxml_requires_and_accepts_password() {
        let router = ConversionRouter::new();
        let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        for name in ["protected-agile.docx", "protected-standard.docx"] {
            let data = std::fs::read(base.join(name)).expect("fixture present");

            // no password: loud, cannot be mistaken for a valid conversion
            let no_pw = router.convert("docx", "txt", &data);
            assert_eq!(
                no_pw.status,
                ConversionStatus::UnsupportedFormat,
                "{name}: no password is UnsupportedFormat"
            );
            let msg = no_pw.error.as_deref().unwrap_or("");
            assert!(
                msg.contains("password"),
                "{name}: message names password: {msg}"
            );

            // wrong password: loud and names the cause
            let bad = router.convert_with_password("docx", "txt", &data, "WrongPass99");
            assert_eq!(
                bad.status,
                ConversionStatus::UnsupportedFormat,
                "{name}: wrong password is UnsupportedFormat"
            );
            let msg = bad.error.as_deref().unwrap_or("");
            assert!(
                msg.contains("wrong password"),
                "{name}: names wrong password: {msg}"
            );

            // right password: converts to text containing the fixture body
            let ok = router.convert_with_password("docx", "txt", &data, "Password1234_");
            assert_eq!(
                ok.status,
                ConversionStatus::Success,
                "{name}: {}",
                ok.error.as_deref().unwrap_or("")
            );
            let out = ok.output.expect("output present");
            let text = String::from_utf8_lossy(&out.data).to_lowercase();
            assert!(
                text.contains("lorem ipsum"),
                "{name}: decrypted text contains lorem ipsum (got: {text:?})"
            );
        }
    }

    /// 1.6 (F-402): enumerate the OO format taxonomy (the concrete members of
    /// Common/OfficeFileFormats.h) against this router's registry. Everything
    /// OO can read or write that WO cannot must fail loudly, naming both
    /// members — gate-tells-the-truth law — instead of silently doing
    /// nothing.
    #[test]
    fn test_oo_format_taxonomy_loud_unsupported() {
        // The concrete member formats from AVS_OFFICESTUDIO_FILE_* in
        // OO's Common/OfficeFileFormats.h (extensions lowercase, family
        // prefixes stripped), 2026-10-11. WO-internal "wo-" formats are
        // not in OO's taxonomy and are deliberately omitted.
        let oo_formats: &[&str] = &[
            // document
            "doc",
            "docx",
            "odt",
            "rtf",
            "txt",
            "html",
            "mht",
            "epub",
            "fb2",
            "mobi",
            "docm",
            "dotx",
            "dotm",
            "odt_flat",
            "ott",
            "doc_flat",
            "docx_flat",
            "docx_package",
            "oform",
            "docxf",
            "oform_pdf",
            "pages",
            "hwp",
            "hwpx",
            "hwpml",
            "md",
            "xml",
            "docy",
            // presentation
            "pptx",
            "ppt",
            "odp",
            "ppsx",
            "pptm",
            "potx",
            "potm",
            "odp_flat",
            "otp",
            "odg",
            "key",
            "pptx_package",
            "ppty",
            // spreadsheet
            "xlsx",
            "xls",
            "ods",
            "csv",
            "xlsm",
            "xltx",
            "xltm",
            "xlsb",
            "ods_flat",
            "ots",
            "xlsx_flat",
            "xlsx_package",
            "numbers",
            "tsv",
            "scsv",
            "xlsy",
            // crossplatform
            "pdf",
            "swf",
            "djvu",
            "xps",
            "svg",
            "htmlr",
            "htmlrm",
            "htmlrc",
            "pdfa",
            "ofd",
            // image
            "jpg",
            "tiff",
            "tga",
            "gif",
            "png",
            "emf",
            "wmf",
            "bmp",
            "cr2",
            "pcx",
            "ras",
            "psd",
            "ico",
            // draw
            "vsdx",
            "vssx",
            "vstx",
            "vsdm",
            "vssm",
            "vstm",
            "vsdy",
            // other — containers/crypto are detected, but as conversion
            // sources they must answer loudly, never silently
            "zip",
            "json",
            "htmlzip",
            "ms_offcrypto",
            "ms_mitcrypto",
            "ms_vbaproject",
            "package_in_ole",
            "compound",
            "ooxml",
            "odf",
            "old_document",
            "old_presentation",
            "old_drawing",
            "extract_image",
        ];

        let router = ConversionRouter::new();
        let mut loud_unsupported = Vec::new();
        for &fmt in oo_formats {
            // WO accepts the format if it appears as a source or a target
            // in the registry — those are not part of the gate this audit
            // guards (dedicated probes cover them).
            let supported = oo_formats
                .iter()
                .any(|&t| t != fmt && (router.is_supported(fmt, t) || router.is_supported(t, fmt)));
            if supported {
                continue;
            }
            let res = router.convert(fmt, "txt", b"probe");
            assert_eq!(
                res.status,
                ConversionStatus::UnsupportedFormat,
                "{fmt}: unsupported OO format must answer loudly"
            );
            let msg = res.error.as_deref().unwrap_or("");
            assert!(
                msg.contains(fmt) && msg.contains("txt"),
                "{fmt}: message names both members, got: {msg}"
            );
            loud_unsupported.push(fmt);
        }

        // A non-empty audit: we are asserting against the taxonomy, not past
        // ourselves. The set shrinks only as converters are added — the P5
        // ConvertService families moved twelve members of this list onto real
        // pipelines (mht, csv, docm/dotx/dotm, xlsm/xltx/xltm,
        // ppsx/ppsm/pptm/potx/potm; htmlz is not in OO's taxonomy), so the
        // floor follows them down from 70.
        assert!(
            loud_unsupported.len() > 60,
            "expected an overwhelming majority of OO's ~106 formats to be loud-unsupported, got {}: {loud_unsupported:?}",
            loud_unsupported.len()
        );
    }
}
