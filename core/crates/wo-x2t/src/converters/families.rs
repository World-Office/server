//! ConvertService-format families — the cloud conversion matrix gaps.
//!
//! ONLYOFFICE's ConvertService accepts ~60 input formats; this module closes
//! the named missing families the parity spec calls out (csv, docm, dotx, mht,
//! htmlz) plus the rest of the OOXML/ODF variant families that ride the same
//! pipelines:
//!
//! * **CSV ↔ spreadsheet** — delimited text parsed into the frontend
//!   `WoSpreadsheet` JSON (RFC 4180 quoting, comma/semicolon/tab sniffing),
//!   and the reverse emission from that JSON. Every spreadsheet target
//!   (xlsx/ods/html/pdf/…) becomes reachable from csv through the existing
//!   `wo-spreadsheet` bridge, exactly like xlsx.
//! * **OOXML variant families** — `docm/dotx/dotm` → docx, `xlsm/xltx/xltm` →
//!   xlsx, `ppsx/ppsm/pptm/potx/potm` → pptx. These packages differ from the
//!   plain documents ONLY in the `[Content_Types].xml` main-part override (the
//!   macro-enabled/template content-type strings); the family normalizer
//!   rewrites that override to the plain-family one and re-emits the package,
//!   so every existing parser/converter of the family runs unmodified. This is
//!   the same treatment ConvertService applies (the variants share the family
//!   engine), and the output is a valid plain-family package.
//! * **MHTML** — the MIME (RFC 2557) wrapper Word/IE writes as `.mht`: locate
//!   the `text/html` part, decode its transfer encoding (quoted-printable or
//!   base64), and hand the HTML to the existing html pipeline.
//! * **HTMLZ** — a zip of HTML (Calibre's `.htmlz`): pull the html entry out
//!   of the container and hand it to the existing html pipeline.
//!
//! No new dependencies: the zip and base64 crates wo-x2t already links.

use std::io::Read;

use crate::converter::FormatConverter;
use crate::error::ConversionError;

use crate::spreadsheet_model::{WoCell, WoRow, WoSheet, WoSpreadsheet};

// ── CSV ─────────────────────────────────────────────────────────────────

/// Delimiter candidates, sniffed per document (first line, quote-aware).
const CSV_DELIMITERS: &[char] = &[',', ';', '\t'];

/// Converts delimited text (CSV/TSV/semicolon-separated) → frontend
/// `WoSpreadsheet` JSON. One sheet; values that parse as numbers become
/// numeric cells (`t: "n"`), everything else stays a string (`t: "s"`).
pub struct CsvToWoSpreadsheetConverter;

impl FormatConverter for CsvToWoSpreadsheetConverter {
    fn source_format(&self) -> &str {
        "csv"
    }
    fn target_format(&self) -> &str {
        "wo-spreadsheet"
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let text = std::str::from_utf8(data)
            .map_err(|e| ConversionError::Parse(format!("csv is not UTF-8: {e}")))?;
        let rows = parse_csv_rows(text);
        let sheet = WoSheet {
            id: "sheet-1".to_string(),
            name: "Sheet1".to_string(),
            row_count: rows.len() as u32,
            column_count: rows.iter().map(|r| r.len()).max().unwrap_or(0) as u32,
            rows: rows
                .into_iter()
                .enumerate()
                .map(|(i, fields)| csv_row(i as u32 + 1, &fields))
                .collect(),
            merges: Vec::new(),
        };
        let wo = WoSpreadsheet {
            version: 1,
            name: "Spreadsheet".to_string(),
            sheet_order: vec![sheet.id.clone()],
            sheets: vec![sheet],
            shared_strings: Vec::new(),
            extra_parts: Vec::new(),
        };
        serde_json::to_vec(&wo)
            .map_err(|e| ConversionError::Serialize(format!("WoSpreadsheet JSON: {e}")))
    }
}

/// Converts frontend `WoSpreadsheet` JSON → delimited text (RFC 4180 CSV).
/// The first sheet of the workbook is emitted; fields carrying a comma, a
/// quote, a newline, a leading/trailing space, or an empty look are quoted.
pub struct WoSpreadsheetToCsvConverter;

impl FormatConverter for WoSpreadsheetToCsvConverter {
    fn source_format(&self) -> &str {
        "wo-spreadsheet"
    }
    fn target_format(&self) -> &str {
        "csv"
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let wo: WoSpreadsheet = serde_json::from_slice(data)
            .map_err(|e| ConversionError::Parse(format!("Invalid WoSpreadsheet JSON: {e}")))?;
        let sheet = wo
            .sheets
            .first()
            .ok_or_else(|| ConversionError::Parse("workbook has no sheets".to_string()))?;
        // Grid the cells by their A1 refs so gaps become empty fields.
        let mut grid: Vec<Vec<String>> = vec![
            Vec::new();
            (sheet.row_count as usize).max(
                sheet
                    .rows
                    .iter()
                    .map(|r| r.r as usize)
                    .max()
                    .unwrap_or(0),
            )
        ];
        for row in &sheet.rows {
            let ri = (row.r as usize).checked_sub(1).ok_or_else(|| {
                ConversionError::Parse(format!("row number {} is not 1-based", row.r))
            })?;
            if ri >= grid.len() {
                grid.resize(ri + 1, Vec::new());
            }
            let width = row
                .cells
                .iter()
                .map(|c| cell_column_index(&c.r))
                .max()
                .unwrap_or(0);
            if grid[ri].len() < width {
                grid[ri].resize(width, String::new());
            }
            for cell in &row.cells {
                let ci = cell_column_index(&cell.r);
                if ci >= 1 && ci <= grid[ri].len() {
                    grid[ri][ci - 1] = cell.v.clone();
                }
            }
        }
        let mut out = String::new();
        for row in &grid {
            let mut first = true;
            for field in row {
                if !first {
                    out.push(',');
                }
                first = false;
                csv_quote_into(&mut out, field);
            }
            out.push_str("\r\n");
        }
        Ok(out.into_bytes())
    }
}

/// Quote `field` into `out` only when the CSV grammar forces it (RFC 4180).
fn csv_quote_into(out: &mut String, field: &str) {
    let needs_quotes = field.is_empty()
        || field.starts_with(' ')
        || field.ends_with(' ')
        || field.contains(',')
        || field.contains('"')
        || field.contains('\n')
        || field.contains('\r');
    if !needs_quotes {
        out.push_str(field);
        return;
    }
    out.push('"');
    for c in field.chars() {
        if c == '"' {
            out.push('"');
        }
        out.push(c);
    }
    out.push('"');
}

/// Parse delimited text into rows of raw string fields (RFC 4180: a field
/// may be quoted; `""` inside quotes is a literal quote; a record ends at a
/// line break outside quotes; the trailing record carries no separator).
fn parse_csv_rows(text: &str) -> Vec<Vec<String>> {
    let delim = sniff_delimiter(text);
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut chars = text.chars().peekable();
    let mut in_quotes = false;
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' if field.is_empty() => in_quotes = true,
            _ if c == delim => {
                row.push(std::mem::take(&mut field));
            }
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            '\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// Quote-aware delimiter sniff: the candidate that splits the first line
/// most often wins (a semicolon-separated European export must not collapse
/// into one comma-column).
fn sniff_delimiter(text: &str) -> char {
    let first_line = text.lines().next().unwrap_or("");
    let mut best = ',';
    let mut best_count = 0usize;
    for &d in CSV_DELIMITERS {
        let count = count_outside_quotes(first_line, d);
        if count > best_count {
            best = d;
            best_count = count;
        }
    }
    best
}

fn count_outside_quotes(line: &str, delim: char) -> usize {
    let mut count = 0usize;
    let mut in_quotes = false;
    for c in line.chars() {
        match c {
            '"' => in_quotes = !in_quotes,
            _ if c == delim && !in_quotes => count += 1,
            _ => {}
        }
    }
    count
}

/// One WoRow out of raw CSV fields: numeric-looking fields become `t: "n"`.
fn csv_row(r: u32, fields: &[String]) -> WoRow {
    WoRow {
        r,
        cells: fields
            .iter()
            .enumerate()
            .map(|(ci, v)| {
                let t = if is_numeric(v) { "n" } else { "s" };
                WoCell {
                    r: cell_ref(r, ci as u32 + 1),
                    t: t.to_string(),
                    v: v.clone(),
                    s: None,
                    f: None,
                }
            })
            .collect(),
    }
}

/// `A1`-style cell reference for a 1-based row/column pair.
fn cell_ref(row: u32, column: u32) -> String {
    let mut col = column;
    let mut letters = Vec::new();
    while col > 0 {
        letters.push((b'A' + ((col - 1) % 26) as u8) as char);
        col = (col - 1) / 26;
    }
    letters.reverse();
    format!("{}{row}", letters.into_iter().collect::<String>())
}

/// 1-based column index of an `A1` reference (0 for a malformed one).
fn cell_column_index(cell_ref: &str) -> usize {
    let mut idx = 0usize;
    for c in cell_ref.chars() {
        if c.is_ascii_uppercase() {
            idx = idx * 26 + (c as usize - 'A' as usize + 1);
        } else {
            break;
        }
    }
    idx
}

/// A bare finite number parses as a spreadsheet numeric value (a bare "." or
/// "1.2.3" must not).
fn is_numeric(v: &str) -> bool {
    !v.trim().is_empty() && v.trim().parse::<f64>().is_ok()
}

// ── OOXML variant families ──────────────────────────────────────────────

const DOCX_MAIN: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
const XLSX_MAIN: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml";
const PPTX_MAIN: &str =
    "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml";

/// The main-part content types the docm/dotx/dotm variants use, mapped onto
/// the plain-docx one. (Both the ECMA `ms-word.*` names Word writes and the
/// long `wordprocessingml.*` spellings seen in the wild.)
pub(crate) const DOC_FAMILY_REWRITES: &[(&str, &str)] = &[
    ("application/vnd.ms-word.document.macroEnabled.12", DOCX_MAIN),
    ("application/vnd.ms-word.template.macroEnabled.12", DOCX_MAIN),
    (
        "application/vnd.openxmlformats-officedocument.wordprocessingml.template.main+xml",
        DOCX_MAIN,
    ),
    (
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document.macroEnabled.main+xml",
        DOCX_MAIN,
    ),
];

/// The xlsm/xltx/xltm main-part content types, mapped onto plain xlsx.
pub(crate) const SHEET_FAMILY_REWRITES: &[(&str, &str)] = &[
    ("application/vnd.ms-excel.sheet.macroEnabled.12", XLSX_MAIN),
    ("application/vnd.ms-excel.template.macroEnabled.12", XLSX_MAIN),
    (
        "application/vnd.openxmlformats-officedocument.spreadsheetml.template.main+xml",
        XLSX_MAIN,
    ),
    (
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.macroEnabled.main+xml",
        XLSX_MAIN,
    ),
];

/// The ppsx/ppsm/pptm/potx/potm main-part content types, mapped onto pptx.
pub(crate) const SLIDES_FAMILY_REWRITES: &[(&str, &str)] = &[
    (
        "application/vnd.ms-powerpoint.presentation.macroEnabled.12",
        PPTX_MAIN,
    ),
    ("application/vnd.ms-powerpoint.template.macroEnabled.12", PPTX_MAIN),
    ("application/vnd.ms-powerpoint.slideshow.macroEnabled.12", PPTX_MAIN),
    (
        "application/vnd.openxmlformats-officedocument.presentationml.slideshow.main+xml",
        PPTX_MAIN,
    ),
    (
        "application/vnd.openxmlformats-officedocument.presentationml.template.main+xml",
        PPTX_MAIN,
    ),
    (
        "application/vnd.openxmlformats-officedocument.presentationml.presentation.macroEnabled.main+xml",
        PPTX_MAIN,
    ),
];

/// An OOXML variant-family package normalizer: rewrite the
/// `[Content_Types].xml` main-part override to the plain family's content
/// type and re-emit the package. Everything else (document.xml, styles,
/// media, rels) travels through untouched, so the plain-family pipeline
/// parses the result like any native document.
pub struct OpcFamilyConverter {
    /// Declared source family (e.g. "docm").
    pub source: &'static str,
    /// The plain family the package normalizes to (e.g. "docx").
    pub target: &'static str,
    /// main-part content-type rewrites applied to `[Content_Types].xml`.
    pub rewrites: &'static [(&'static str, &'static str)],
}

const CONTENT_TYPES_PART: &str = "[Content_Types].xml";

impl FormatConverter for OpcFamilyConverter {
    fn source_format(&self) -> &str {
        self.source
    }
    fn target_format(&self) -> &str {
        self.target
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data))
            .map_err(|e| ConversionError::Parse(format!("not a zip package: {e}")))?;
        let content_types = {
            let mut part = String::new();
            zip.by_name(CONTENT_TYPES_PART)
                .map_err(|_| {
                    ConversionError::Parse(format!(
                        "{} has no {CONTENT_TYPES_PART} — not an OOXML package",
                        self.source
                    ))
                })?
                .read_to_string(&mut part)
                .map_err(|e| ConversionError::Parse(format!("{CONTENT_TYPES_PART}: {e}")))?;
            let mut rewritten = part.clone();
            for (from, to) in self.rewrites {
                if rewritten.contains(from) {
                    rewritten = rewritten.replace(from, to);
                }
            }
            rewritten
        };
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for i in 0..zip.len() {
            let mut entry = zip
                .by_index(i)
                .map_err(|e| ConversionError::Parse(format!("package entry {i} unreadable: {e}")))?;
            let name = entry
                .name()
                .map_err(|e| ConversionError::Parse(format!("package entry {i} name: {e}")))?
                .into_owned();
            out.start_file(name.as_str(), options)
                .map_err(|e| ConversionError::Serialize(format!("{name}: {e}")))?;
            if name == CONTENT_TYPES_PART {
                std::io::Write::write_all(&mut out, content_types.as_bytes())
                    .map_err(|e| ConversionError::Serialize(format!("{name}: {e}")))?;
            } else {
                std::io::copy(&mut entry, &mut out)
                    .map_err(|e| ConversionError::Serialize(format!("{name}: {e}")))?;
            }
        }
        let cursor = out
            .finish()
            .map_err(|e| ConversionError::Serialize(format!("package rewrite: {e}")))?;
        Ok(cursor.into_inner())
    }
}

// ── MHTML ───────────────────────────────────────────────────────────────

/// Converts an `.mht` / `.mhtml` (RFC 2557 MHTML) document → the HTML it
/// wraps: split the MIME structure, take the `text/html` part (falling back
/// to the first text part) and undo its transfer encoding.
pub struct MhtToHtmlConverter;

impl FormatConverter for MhtToHtmlConverter {
    fn source_format(&self) -> &str {
        "mht"
    }
    fn target_format(&self) -> &str {
        "html"
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let text = String::from_utf8_lossy(data);
        let (root_headers, body) = split_headers_body(&text);
        let content_type = header_value_ci(&root_headers, "content-type").unwrap_or_default();

        if let Some(boundary) = mime_boundary(&content_type) {
            let marker = format!("--{boundary}");
            let mut fallback: Option<Vec<u8>> = None;
            for part in body.split(&marker) {
                // A delimiter line runs to the line end; the real content
                // starts after it. `split` also yields the epilogue after
                // the closing `--boundary--`, whose "headers" are prose.
                let (headers, part_body) = split_headers_body(part);
                let part_type = header_value_ci(&headers, "content-type").unwrap_or_default();
                if !part_type.starts_with("text/") {
                    continue;
                }
                let encoding =
                    header_value_ci(&headers, "content-transfer-encoding").unwrap_or_default();
                let decoded = decode_transfer_encoding(trim_lead_newline(part_body), &encoding);
                if part_type.starts_with("text/html") {
                    return Ok(decoded);
                }
                if fallback.is_none() {
                    fallback = Some(decoded);
                }
            }
            fallback.ok_or_else(|| {
                ConversionError::Parse("mht carries no text part to extract".to_string())
            })
        } else {
            // Single-part MHTML: the body IS the (encoded) html document.
            if !content_type.is_empty() && !content_type.starts_with("text/") {
                return Err(ConversionError::Parse(format!(
                    "mht root part is {content_type:?}, not text"
                )));
            }
            let encoding = header_value_ci(&root_headers, "content-transfer-encoding")
                .unwrap_or_default();
            Ok(decode_transfer_encoding(body.trim_start_matches(['\r', '\n']), &encoding))
        }
    }
}

/// Split a MIME entity into (header block, body) at the first blank line.
/// Leading CR/LF (what a delimiter split leaves at the part head) is
/// skipped so the part's own headers parse.
fn split_headers_body(text: &str) -> (Vec<(String, String)>, &str) {
    let text = text.trim_start_matches(['\r', '\n']);
    let mut lines = text.split_inclusive('\n');
    let mut headers: Vec<(String, String)> = Vec::new();
    let mut rest_len = 0usize;
    for line in lines.by_ref() {
        rest_len += line.len();
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        // RFC 5322 folded continuation lines start with whitespace.
        if trimmed.starts_with(' ') || trimmed.starts_with('\t') {
            if let Some(last) = headers.last_mut() {
                last.1.push(' ');
                last.1.push_str(trimmed.trim());
            }
            continue;
        }
        if let Some((name, value)) = trimmed.split_once(':') {
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
        }
    }
    (headers, &text[rest_len.min(text.len())..])
}

/// Lowercase-name header lookup.
fn header_value_ci(headers: &[(String, String)], name: &str) -> Option<String> {
    headers
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.clone())
}

/// The `boundary` parameter of a multipart Content-Type, unquoted.
fn mime_boundary(content_type: &str) -> Option<String> {
    let idx = content_type.to_ascii_lowercase().find("boundary=")?;
    let rest = content_type[idx + "boundary=".len()..].trim_start();
    let value = match rest.strip_prefix('"') {
        Some(q) => q.split('"').next()?.to_string(),
        None => rest
            .split([';', ' ', '\t'])
            .next()
            .unwrap_or_default()
            .to_string(),
    };
    if value.is_empty() {
        None
    } else {
        Some(value)
    }
}

/// Drop the newline that a delimiter split leaves at the part head.
fn trim_lead_newline(s: &str) -> &str {
    s.trim_start_matches(['\r', '\n'])
}

/// quoted-printable / base64 / 7bit-8bit transfer decoding.
fn decode_transfer_encoding(body: &str, encoding: &str) -> Vec<u8> {
    match encoding.trim().to_ascii_lowercase().as_str() {
        "quoted-printable" => decode_quoted_printable(body),
        "base64" => {
            use base64::Engine;
            let compact: String = body.chars().filter(|c| !c.is_whitespace()).collect();
            base64::engine::general_purpose::STANDARD
                .decode(compact.as_bytes())
                .unwrap_or_else(|_| body.as_bytes().to_vec())
        }
        // 7bit / 8bit / binary / unknown: the bytes are the content.
        _ => body.as_bytes().to_vec(),
    }
}

/// RFC 2045 quoted-printable: `=XX` hex escapes plus `=\r\n` soft breaks.
fn decode_quoted_printable(body: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len());
    let bytes = body.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'=' if i + 1 < bytes.len() && bytes[i + 1] == b'\n' => {
                i += 2; // soft line break (`=\n`)
            }
            b'=' if i + 2 < bytes.len() && bytes[i + 1] == b'\r' && bytes[i + 2] == b'\n' => {
                i += 3;
            }
            b'=' if i + 2 < bytes.len() => {
                let hex = &body[i + 1..i + 3];
                match u8::from_str_radix(hex, 16) {
                    Ok(v) => {
                        out.push(v);
                        i += 3;
                    }
                    Err(_) => {
                        out.push(b'=');
                        i += 1;
                    }
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    out
}

// ── HTMLZ ───────────────────────────────────────────────────────────────

/// Converts an `.htmlz` (zip-of-html, Calibre) container → its html document:
/// `index.html` when present, else the first `*.html`/`*.xhtml` entry.
pub struct HtmlzToHtmlConverter;

impl FormatConverter for HtmlzToHtmlConverter {
    fn source_format(&self) -> &str {
        "htmlz"
    }
    fn target_format(&self) -> &str {
        "html"
    }
    fn convert(&self, data: &[u8]) -> Result<Vec<u8>, ConversionError> {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data))
            .map_err(|e| ConversionError::Parse(format!("not a zip container: {e}")))?;
        let mut names: Vec<String> = (0..zip.len())
            .filter_map(|i| {
                zip.by_index(i).ok().and_then(|e| {
                    e.name().ok().map(|n| n.into_owned())
                })
            })
            .collect();
        names.sort_by_key(|n| {
            (
                !n.eq_ignore_ascii_case("index.html"),
                !n.to_ascii_lowercase().ends_with(".xhtml"),
            )
        });
        for name in &names {
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".html") || lower.ends_with(".xhtml") {
                let mut entry = zip
                    .by_name(name)
                    .map_err(|e| ConversionError::Parse(format!("{name}: {e}")))?;
                let mut out = Vec::with_capacity(entry.size() as usize);
                std::io::copy(&mut entry, &mut out)
                    .map_err(|e| ConversionError::Serialize(format!("{name}: {e}")))?;
                return Ok(out);
            }
        }
        Err(ConversionError::Parse(
            "htmlz carries no html entry".to_string(),
        ))
    }
}
