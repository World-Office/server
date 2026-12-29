//! The document theme — the named color scheme a DOCX carries as `word/theme/theme1.xml`
//! (`wo_renderer_wasm::theme`).
//!
//! The model: a [`DocumentTheme`] is a name plus one `#RRGGBB` color per OOXML `clrScheme`
//! slot (`dk1`, `lt1`, `dk2`, `lt2`, `accent1..6`, `hlink`, `folHlink`). Themes are per
//! document, keyed by doc handle like every other store in `lib.rs` — the body model has no
//! field for them (the theme is an unmanaged part), so the store lives here and the ops are
//! the only writers:
//!
//! - `open-theme` (the ribbon `openTheme` gallery pick) installs a [`GALLERY`] scheme;
//! - `set-document-colors` (the ribbon `documentColors` picker) sets slots on the current
//!   scheme — a customized scheme is renamed `Custom`, exactly like Word renames a theme
//!   whose colors were changed.
//!
//! Everything downstream honors what the ops set: the layout JSON embeds the theme on every
//! page, `dump_model` carries it (so a test can see what was set without unzipping), and
//! `serialize_document` replaces the package's stale `word/theme/theme1.xml` with the theme
//! the ops set (relationship + content type kept consistent). A document nobody themed keeps
//! its original theme part byte-for-byte.
//!
//! The read-back half (X-BACKCLOSE-WIRE, the page.colors row): the theme a package CARRIES —
//! `word/theme/theme1.xml`'s `a:clrScheme` — is seeded into the store at open
//! ([`seed_from_package`], called by `create_document`) as the document's own, unwritten
//! theme. The layout and the dump report it (a `?doc=` reboot of a themed save boots with the
//! scheme the save wrote), a later pick customizes IT (Word's behaviour) rather than the
//! gallery's Office, and the save still leaves the part byte-for-byte until an op writes.
//!
//! Slot spellings accept Word's aliases (`text1`/`background1`/`text2`/`background2`,
//! `hyperlink`/`followedHyperlink`); colors are `#RRGGBB` (or `#RGB`, expanded). A value may
//! be `slot=#RRGGBB` pairs or bare colors, which fill [`SLOTS`] in order.
use std::collections::HashMap;
use std::io::{Cursor, Read, Write};
use std::sync::{Mutex, OnceLock};

/// The 12 `a:clrScheme` slots, in scheme order — the order bare colors fill.
pub const SLOTS: [&str; 12] = [
    "dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6",
    "hlink", "folHlink",
];

/// The built-in schemes — the ribbon's Theme gallery picks one by name (case-insensitive).
pub const GALLERY: [&str; 5] = ["Office", "Grayscale", "Blueprint", "Forest", "Sunset"];

/// A named color scheme: `colors[i]` is the `#RRGGBB` of [`SLOTS`][i].
#[derive(Clone, Debug, PartialEq)]
pub struct DocumentTheme {
    pub name: String,
    pub colors: [String; SLOTS.len()],
}

/// The gallery scheme `name` (case-insensitive), or `None`.
pub fn gallery_theme(name: &str) -> Option<DocumentTheme> {
    let t = |colors: [&str; SLOTS.len()]| DocumentTheme {
        colors: colors.map(|c| format!("#{c}")),
        name: String::new(),
    };
    let lower = name.trim().to_ascii_lowercase();
    let mut t = match lower.as_str() {
        // Word's own default theme.
        "office" => t([
            "000000", "FFFFFF", "44546A", "E7E6E6", "4472C4", "ED7D31", "A5A5A5", "FFC000",
            "5B9BD5", "70AD47", "0563C1", "954F72",
        ]),
        "grayscale" => t([
            "000000", "FFFFFF", "404040", "E0E0E0", "595959", "737373", "8C8C8C", "A6A6A6",
            "BFBFBF", "D9D9D9", "404040", "737373",
        ]),
        "blueprint" => t([
            "10151D", "F4F7FB", "1E2A3C", "D6E1EE", "2E5C8A", "3F7FBF", "5E9ED6", "8FC1E3",
            "B8D8F0", "1F3A5F", "2E75B6", "6C8EBF",
        ]),
        "forest" => t([
            "142013", "F5FAF3", "24402A", "DCEBDA", "3D6B35", "548235", "70AD47", "94C973",
            "B7DFA8", "1E4620", "548235", "3D6B35",
        ]),
        "sunset" => t([
            "2B1A12", "FDF6F0", "7A3B1E", "F7DFCB", "C55A11", "ED7D31", "F4A460", "FFC000",
            "D98E6A", "843C0C", "C55A11", "843C0C",
        ]),
        _ => return None,
    };
    t.name = gallery_display_name(&lower)?.to_string();
    Some(t)
}

/// The canonical spelling of a gallery name, from its lowercase form.
fn gallery_display_name(lower: &str) -> Option<&'static str> {
    GALLERY
        .iter()
        .copied()
        .find(|g| g.to_ascii_lowercase() == lower)
}

/// One document's theme state: the scheme, and whether an OP wrote it — the save replaces the
/// package's theme part only then. A theme read off the package at open is the file's own
/// (unwritten): reported like any theme, kept byte-for-byte by the save until an op touches it.
#[derive(Clone, Debug)]
struct Stored {
    theme: DocumentTheme,
    written: bool,
}

/// The per-document themes, keyed by doc handle like every store in `lib.rs`.
static THEME_STORE: OnceLock<Mutex<HashMap<u32, Stored>>> = OnceLock::new();

fn store() -> &'static Mutex<HashMap<u32, Stored>> {
    THEME_STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The document's theme: the one an op set, or the one its package carried at open.
pub fn current(handle: u32) -> Option<DocumentTheme> {
    store()
        .lock()
        .unwrap()
        .get(&handle)
        .map(|s| s.theme.clone())
}

/// Whether an op WROTE a theme on this document (a save replaces the package's theme part).
pub fn has(handle: u32) -> bool {
    store()
        .lock()
        .unwrap()
        .get(&handle)
        .is_some_and(|s| s.written)
}

/// Seed the theme the document's package carries (`word/theme/theme1.xml`) as its own,
/// unwritten theme — `create_document`'s read-back half, so a `?doc=` reboot of a themed save
/// boots with the scheme the save wrote. A package without a parseable theme part seeds
/// nothing (the document stays unthemed, as before).
pub fn seed_from_package(handle: u32, package: &[u8]) {
    if let Some(theme) = read_package_theme(package) {
        store().lock().unwrap().insert(
            handle,
            Stored {
                theme,
                written: false,
            },
        );
    }
}

/// The theme as JSON — `{"name", "colors": {slot: "#RRGGBB"}}`, or `null` when no op set
/// one (the layout / the model dump embed this verbatim).
pub fn theme_json(handle: u32) -> serde_json::Value {
    match current(handle) {
        None => serde_json::Value::Null,
        Some(t) => {
            let colors: serde_json::Map<String, serde_json::Value> = SLOTS
                .iter()
                .zip(t.colors.iter())
                .map(|(slot, color)| (slot.to_string(), serde_json::json!(color)))
                .collect();
            serde_json::json!({ "name": t.name, "colors": colors })
        }
    }
}

/// `open-theme` — apply the gallery scheme `name` to the document.
pub fn open_theme(handle: u32, name: &str) -> Result<(), String> {
    let theme = gallery_theme(name).ok_or_else(|| {
        format!(
            "unknown theme `{name}` — the gallery is {}",
            GALLERY.join(", ")
        )
    })?;
    store().lock().unwrap().insert(
        handle,
        Stored {
            theme,
            written: true,
        },
    );
    Ok(())
}

/// `set-document-colors` — set scheme colors on the document's current theme (Office's when
/// none was applied yet). `value` is `slot=#RRGGBB` pairs and/or bare `#RRGGBB` colors
/// filling [`SLOTS`] in order. Any pick renames the scheme `Custom`, like Word does.
pub fn set_document_colors(handle: u32, value: &str) -> Result<(), String> {
    let mut picks: Vec<(usize, String)> = Vec::new();
    let mut bare = 0usize;
    for token in value.split([',', ' ', '\t']).filter(|t| !t.is_empty()) {
        match token.split_once('=') {
            Some((slot, color)) => picks.push((slot_index(slot)?, canonical_color(color)?)),
            None => {
                if bare >= SLOTS.len() {
                    return Err(format!(
                        "too many colors — the scheme has {} slots",
                        SLOTS.len()
                    ));
                }
                picks.push((bare, canonical_color(token)?));
                bare += 1;
            }
        }
    }
    if picks.is_empty() {
        return Err(
            "no colors in the value — pass `slot=#RRGGBB` pairs or bare #RRGGBB colors".into(),
        );
    }
    let mut store = store().lock().unwrap();
    // The base is the document's CURRENT scheme — the one an op set, or the one its package
    // carried at open (Word customizes the document's theme, not the gallery's default).
    let mut theme = store
        .get(&handle)
        .map(|s| s.theme.clone())
        .unwrap_or_else(|| gallery_theme("Office").expect("Office is in the gallery"));
    for (slot, color) in picks {
        theme.colors[slot] = color;
    }
    // A scheme whose colors were picked is no longer the gallery's — Word renames it Custom.
    theme.name = "Custom".to_string();
    store.insert(
        handle,
        Stored {
            theme,
            written: true,
        },
    );
    Ok(())
}

/// The slot index of a slot spelling — the 12 slot names plus Word's aliases.
fn slot_index(name: &str) -> Result<usize, String> {
    let lower = name.trim().to_ascii_lowercase();
    let slot = match lower.as_str() {
        "text1" => "dk1",
        "background1" => "lt1",
        "text2" => "dk2",
        "background2" => "lt2",
        "hyperlink" => "hlink",
        "followedhyperlink" => "folHlink",
        other => other,
    };
    SLOTS.iter()
        .position(|s| *s == slot)
        .ok_or_else(|| format!("unknown theme color slot `{name}` — the slots are {} (text1/background1 alias dk1/lt1)", SLOTS.join(", ")))
}

/// `#RRGGBB` (uppercase, `#` kept) from `#RRGGBB`, `RRGGBB` or `#RGB`.
fn canonical_color(token: &str) -> Result<String, String> {
    let raw: String = token
        .trim()
        .trim_start_matches('#')
        .chars()
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let hex = match raw.len() {
        6 => raw,
        3 => raw.chars().flat_map(|c| [c, c]).collect(),
        _ => return Err(format!("not a color: `{token}` — use #RRGGBB")),
    };
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("not a color: `{token}` — use #RRGGBB"));
    }
    Ok(format!("#{hex}"))
}

/// The theme as `word/theme/theme1.xml` — an `a:theme` whose `a:clrScheme` is exactly what
/// the ops set (srgbClr everywhere). The name is gallery-controlled (a gallery name or
/// `Custom`), so it needs no XML escaping.
pub fn theme_xml(t: &DocumentTheme) -> String {
    let mut s = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n\
         <a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" \
         name=\"{}\"><a:clrScheme name=\"{}\">",
        t.name, t.name
    );
    for (slot, color) in SLOTS.iter().zip(t.colors.iter()) {
        s.push_str(&format!(
            "<a:{slot}><a:srgbClr val=\"{}\"/></a:{slot}>",
            color.trim_start_matches('#')
        ));
    }
    s.push_str("</a:clrScheme><a:objectDefaults/><a:extraClrSchemeLst/></a:theme>");
    s
}

/// The theme a package carries: `word/theme/theme1.xml`'s `a:theme/@name` and the twelve
/// `a:clrScheme` slots (`a:srgbClr/@val`, or `a:sysClr/@lastClr` — Word's default theme
/// spells dk1/lt1 as window text/window) — the state [`theme_xml`] writes and a `?doc=` reboot
/// reads back. `None` without the part, or without a full scheme (a part the model cannot
/// read is left to the package, never half-modeled). A small scanner, not an XML parser: the
/// part is the serializer's own shape or Word's, both flat.
pub fn read_package_theme(package: &[u8]) -> Option<DocumentTheme> {
    let mut zip = zip::ZipArchive::new(Cursor::new(package)).ok()?;
    let mut xml = String::new();
    zip.by_name("word/theme/theme1.xml")
        .ok()?
        .read_to_string(&mut xml)
        .ok()?;
    parse_theme_xml(&xml)
}

/// [`read_package_theme`]'s XML half — the scheme of a `word/theme/theme1.xml` document.
fn parse_theme_xml(xml: &str) -> Option<DocumentTheme> {
    let theme_open = xml.find("<a:theme")?;
    let theme_tag = &xml[theme_open..theme_open + xml[theme_open..].find('>')?];
    let name = attribute(theme_tag, "name").unwrap_or("").to_string();
    let scheme_open = xml.find("<a:clrScheme")?;
    let scheme = &xml[scheme_open..scheme_open + xml[scheme_open..].find("</a:clrScheme>")?];
    let mut colors: [String; SLOTS.len()] = Default::default();
    for (slot, color) in SLOTS.iter().zip(colors.iter_mut()) {
        let open = scheme.find(&format!("<a:{slot}>"))?;
        let body = &scheme[open..open + scheme[open..].find(&format!("</a:{slot}>"))?];
        *color = slot_color(body)?;
    }
    Some(DocumentTheme { name, colors })
}

/// An attribute value of a flat tag (`name="…"`), the text between the quotes.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let at = tag.find(&format!("{name}=\""))?;
    let rest = &tag[at + name.len() + 2..];
    rest.split('"').next()
}

/// A clrScheme slot body's `#RRGGBB`: `a:srgbClr val`, else `a:sysClr`'s `lastClr` (falling
/// back to the two system colours every default theme spells).
fn slot_color(body: &str) -> Option<String> {
    if let Some(at) = body.find("<a:srgbClr") {
        let tag = &body[at..at + body[at..].find("/>")?];
        return canonical_color(attribute(tag, "val")?).ok();
    }
    let at = body.find("<a:sysClr")?;
    let tag = &body[at..at + body[at..].find("/>")?];
    let val = attribute(tag, "lastClr").or_else(|| {
        attribute(tag, "val").map(|v| match v {
            "windowText" => "000000",
            "window" => "FFFFFF",
            _ => v,
        })
    })?;
    canonical_color(val).ok()
}

/// The saved package with its `word/theme/theme1.xml` replaced by the document's theme —
/// the stale part is dropped (a document that never had one gains it), the document rels
/// gain the theme relationship, `[Content_Types].xml` the Override. Every other part is
/// copied through untouched.
pub fn inject_theme_part(handle: u32, package: Vec<u8>) -> Result<Vec<u8>, String> {
    let theme = current(handle).ok_or("no theme to inject")?;
    let xml = theme_xml(&theme);
    let mut in_zip =
        zip::ZipArchive::new(Cursor::new(&package[..])).map_err(|e| format!("theme zip: {e}"))?;
    let mut buf = Cursor::new(Vec::new());
    let mut out = zip::ZipWriter::new(&mut buf);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut rels: Option<String> = None;
    let mut ctypes: Option<String> = None;
    for i in 0..in_zip.len() {
        let mut f = in_zip
            .by_index(i)
            .map_err(|e| format!("theme zip entry: {e}"))?;
        let Ok(name) = f.name().map(|n| n.into_owned()) else {
            // zip 9: an undecodable raw name cannot be routed against part
            // names — copy it verbatim (same as any unmanaged part) instead
            // of lossy-matching it.
            out.raw_copy_file(f).map_err(|e| e.to_string())?;
            continue;
        };
        match name.as_str() {
            // The part itself is re-added below; a stale one (or its absence) is the same.
            "word/theme/theme1.xml" => {}
            "word/_rels/document.xml.rels" => {
                let mut s = String::new();
                f.read_to_string(&mut s).map_err(|e| e.to_string())?;
                rels = Some(ensure_theme_rel(&s));
            }
            "[Content_Types].xml" => {
                let mut s = String::new();
                f.read_to_string(&mut s).map_err(|e| e.to_string())?;
                ctypes = Some(ensure_theme_type(&s));
            }
            _ => out.raw_copy_file(f).map_err(|e| e.to_string())?,
        }
    }
    out.start_file("word/theme/theme1.xml", opts)
        .map_err(|e| e.to_string())?;
    out.write_all(xml.as_bytes()).map_err(|e| e.to_string())?;
    // A real docx always carries both, but a theme must never produce an unopenable package
    // if one is missing: write the smallest part that declares the theme.
    let rels = rels.unwrap_or_else(|| {
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"></Relationships>".to_string()
    });
    out.start_file("word/_rels/document.xml.rels", opts)
        .map_err(|e| e.to_string())?;
    out.write_all(ensure_theme_rel(&rels).as_bytes())
        .map_err(|e| e.to_string())?;
    let ctypes = ctypes.unwrap_or_else(|| {
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/></Types>".to_string()
    });
    out.start_file("[Content_Types].xml", opts)
        .map_err(|e| e.to_string())?;
    out.write_all(ensure_theme_type(&ctypes).as_bytes())
        .map_err(|e| e.to_string())?;
    out.finish().map_err(|e| e.to_string())?;
    Ok(buf.into_inner())
}

/// The rels part with exactly one theme relationship targeting `theme/theme1.xml` — any
/// stale theme rel (a package may point at `theme/theme2.xml`) is dropped, the fresh one
/// gets an Id no other relationship claims.
fn ensure_theme_rel(rels: &str) -> String {
    let head = rels.split("<Relationship ").next().unwrap_or(rels);
    let mut body = String::new();
    for chunk in rels.split("<Relationship ").skip(1) {
        let (element, _) = chunk.split_once("/>").unwrap_or((chunk, ""));
        if element.contains("relationships/theme\"") {
            continue; // the stale theme rel goes; ours replaces it below
        }
        body.push_str("<Relationship ");
        body.push_str(element);
        body.push_str("/>");
    }
    let mut n = 1usize;
    while rels.contains(&format!("Id=\"rIdTheme{n}\"")) {
        n += 1;
    }
    body.push_str(&format!(
        "<Relationship Id=\"rIdTheme{n}\" \
         Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme\" \
         Target=\"theme/theme1.xml\"/>"
    ));
    body.push_str("</Relationships>");
    format!("{head}{body}")
}

/// `[Content_Types].xml` with the theme Override — present means done (kept verbatim).
fn ensure_theme_type(types: &str) -> String {
    if types.contains("PartName=\"/word/theme/theme1.xml\"") {
        return types.to_string();
    }
    match types.rfind("</Types>") {
        Some(at) => format!(
            "{}<Override PartName=\"/word/theme/theme1.xml\" \
             ContentType=\"application/vnd.openxmlformats-officedocument.theme+xml\"/>{}",
            &types[..at],
            &types[at..]
        ),
        None => types.to_string(),
    }
}

/// The document's theme goes with the document (`release_document`).
pub(crate) fn release(handle: u32) {
    store().lock().unwrap().remove(&handle);
}

#[cfg(test)]
// The tests read a few-KiB XML parts straight out of an in-memory zip (`Cursor` over a
// `Vec`); a BufReader would wrap memory with memory — clippy::unbuffered_bytes is noise here.
mod tests {
    #![allow(clippy::unbuffered_bytes)]
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A minimal-but-real docx: one paragraph, the serializer's own parts (no theme part).
    fn one_paragraph_doc() -> wo_ooxml::model::OoxmlDocument {
        wo_ooxml::model::OoxmlDocument {
            format: wo_ooxml::model::OoxmlFormat::Docx,
            version: String::new(),
            content_types: Vec::new(),
            main_part: None,
            shared_strings: Vec::new(),
            part_count: 0,
            core_properties: Default::default(),
            relationships: Vec::new(),
            docx_body: Some(wo_ooxml::model::DocxBody {
                blocks: vec![wo_ooxml::model::DocxBlock::Paragraph(
                    wo_ooxml::model::DocxParagraph {
                        runs: vec![wo_ooxml::model::DocxRun {
                            text: "hello".into(),
                            ..Default::default()
                        }],
                        ..Default::default()
                    },
                )],
                ..Default::default()
            }),
            xlsx_workbook: None,
        }
    }

    /// Handles unique per test — the theme store is global and the tests run in parallel.
    fn handle() -> u32 {
        static NEXT: AtomicU32 = AtomicU32::new(0x7_1E_00_01);
        NEXT.fetch_add(1, Ordering::Relaxed)
    }

    /// The theme part round-trips through a package the way a save does: `serialize_document`
    /// of a document themed through the REAL ribbon op path (`apply_structure_op_with_value`
    /// → `set-document-colors` / `open-theme`) replaces the package's theme part, and the
    /// layout + dump carry what was set. This is the whole flow the ribbon's Colors / Theme
    /// controls ride.
    #[test]
    fn a_themed_document_lays_out_dumps_and_saves_the_theme() {
        // A minimal-but-real docx: one paragraph, the serializer's own parts.
        let doc = wo_ooxml::model::OoxmlDocument {
            format: wo_ooxml::model::OoxmlFormat::Docx,
            version: String::new(),
            content_types: Vec::new(),
            main_part: None,
            shared_strings: Vec::new(),
            part_count: 0,
            core_properties: Default::default(),
            relationships: Vec::new(),
            docx_body: Some(wo_ooxml::model::DocxBody {
                blocks: vec![wo_ooxml::model::DocxBlock::Paragraph(
                    wo_ooxml::model::DocxParagraph {
                        runs: vec![wo_ooxml::model::DocxRun {
                            text: "hello".into(),
                            ..Default::default()
                        }],
                        ..Default::default()
                    },
                )],
                ..Default::default()
            }),
            xlsx_workbook: None,
        };
        let bytes = wo_ooxml::serializer::OoxmlSerializer::new()
            .serialize(&doc)
            .expect("serialize");
        let h = crate::create_document(&bytes, "docx").expect("create");

        // Unthemed: the layout's theme is null and a save does not add a theme part.
        let before =
            crate::layout_document_and_return_json(h, "A4", "portrait", 72.0).expect("layout");
        let before: serde_json::Value = serde_json::from_str(&before).expect("json");
        assert!(before[0]["theme"].is_null(), "{before}");

        // The ribbon op path: apply a gallery scheme, then pick a color — each call returns
        // the re-laid-out JSON, whose pages now carry the theme.
        let layout = crate::apply_structure_op_with_value(
            h,
            "open-theme",
            "Blueprint",
            "A4",
            "portrait",
            72.0,
        )
        .expect("open-theme");
        let pages: serde_json::Value = serde_json::from_str(&layout).expect("json");
        assert_eq!(pages[0]["theme"]["name"], "Blueprint");
        assert_eq!(pages[0]["theme"]["colors"]["accent2"], "#3F7FBF");

        let layout = crate::apply_structure_op_with_value(
            h,
            "set-document-colors",
            "accent1=#112233",
            "A4",
            "portrait",
            72.0,
        )
        .expect("set-document-colors");
        let pages: serde_json::Value = serde_json::from_str(&layout).expect("json");
        assert_eq!(pages[0]["theme"]["name"], "Custom");
        assert_eq!(pages[0]["theme"]["colors"]["accent1"], "#112233");
        assert_ne!(layout, before, "the layout result changes with the theme");

        // The dump carries the same thing (the ribbon's panel reads the dump).
        let dump: serde_json::Value =
            serde_json::from_str(&crate::dump_model(h).expect("dump")).expect("json");
        assert_eq!(dump["theme"]["name"], "Custom");
        assert_eq!(dump["theme"]["colors"]["accent1"], "#112233");

        // The save: the package's theme part is what the ops set, with the rels and the
        // content type consistent.
        let package = crate::serialize_document(h).expect("serialize");
        let mut zip = zip::ZipArchive::new(Cursor::new(&package[..])).expect("zip");
        let xml: String = zip
            .by_name("word/theme/theme1.xml")
            .expect("theme part saved")
            .bytes()
            .map(|b| b.unwrap() as char)
            .collect();
        assert!(xml.contains("name=\"Custom\""), "{xml}");
        assert!(xml.contains("val=\"112233\""), "{xml}");
        assert!(
            xml.contains("val=\"1E2A3C\""),
            "Blueprint's dk2 rides along"
        );
        let ctypes: String = zip
            .by_name("[Content_Types].xml")
            .expect("content types")
            .bytes()
            .map(|b| b.unwrap() as char)
            .collect();
        assert!(ctypes.contains("application/vnd.openxmlformats-officedocument.theme+xml"));

        // Re-parsed, the document still edits (the themed package is a working docx).
        let h2 = crate::create_document(&package, "docx").expect("re-open");
        crate::apply_structure_op_with_value(h2, "open-theme", "Sunset", "A4", "portrait", 72.0)
            .expect("edit a re-opened themed document");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&crate::dump_model(h2).expect("dump"))
                .expect("json")["theme"]["name"],
            "Sunset"
        );
        // Release drops the theme with its document — each document's own.
        crate::release_document(h2).expect("release");
        assert!(theme_json(h2).is_null(), "release drops the theme");
        assert!(
            !theme_json(h).is_null(),
            "another document's release is no concern of ours"
        );
        release(h);
    }

    /// X-BACKCLOSE-WIRE (the page.colors row): the theme a package carries reads back at open
    /// — the scheme a save wrote, and Word's own default shape (sysClr dk1/lt1). The seeded
    /// theme is the document's own but UNWRITTEN: a save keeps the part byte-for-byte, and a
    /// later pick customizes the seeded scheme (not the gallery's Office).
    #[test]
    fn the_theme_a_package_carries_reads_back_at_open() {
        // The reader against the writer: what theme_xml writes is what a reboot reads.
        let t = DocumentTheme {
            name: "Blueprint".into(),
            colors: gallery_theme("Blueprint").expect("gallery").colors,
        };
        let back = parse_theme_xml(&theme_xml(&t)).expect("the written theme parses back");
        assert_eq!(back, t);

        // Word's default theme: dk1/lt1 are system colours, read through lastClr.
        let word = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Office Theme"><a:themeElements><a:clrScheme name="Office"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="44546A"/></a:dk2><a:lt2><a:srgbClr val="E7E6E6"/></a:lt2><a:accent1><a:srgbClr val="4472C4"/></a:accent1><a:accent2><a:srgbClr val="ED7D31"/></a:accent2><a:accent3><a:srgbClr val="A5A5A5"/></a:accent3><a:accent4><a:srgbClr val="FFC000"/></a:accent4><a:accent5><a:srgbClr val="5B9BD5"/></a:accent5><a:accent6><a:srgbClr val="70AD47"/></a:accent6><a:hlink><a:srgbClr val="0563C1"/></a:hlink><a:folHlink><a:srgbClr val="954F72"/></a:folHlink></a:clrScheme><a:fontScheme name="Office"><a:majorFont><a:latin typeface="Calibri Light"/></a:majorFont><a:minorFont><a:latin typeface="Calibri"/></a:minorFont></a:fontScheme></a:themeElements></a:theme>"#;
        let back = parse_theme_xml(word).expect("Word's theme parses");
        assert_eq!(back.name, "Office Theme");
        assert_eq!(back.colors[0], "#000000", "dk1 through lastClr");
        assert_eq!(back.colors[1], "#FFFFFF", "lt1 through lastClr");
        assert_eq!(back.colors[4], "#4472C4", "accent1");
        // A scheme missing a slot is nobody's half-model.
        assert!(parse_theme_xml("<a:theme name=\"x\"><a:clrScheme><a:dk1><a:srgbClr val=\"000000\"/></a:dk1></a:clrScheme></a:theme>").is_none());
        // The whole flow: a themed package opens with its scheme, unwritten; a save keeps the
        // part byte-for-byte; a pick customizes it.
        let base = wo_ooxml::serializer::OoxmlSerializer::new()
            .serialize(&one_paragraph_doc())
            .expect("serialize");
        // A package without the part seeds nothing.
        assert!(
            read_package_theme(&base).is_none(),
            "no theme part, no theme"
        );
        let h0 = handle();
        open_theme(h0, "Blueprint").expect("theme");
        let themed = inject_theme_part(h0, base).expect("inject");
        release(h0);
        let h = crate::create_document(&themed, "docx").expect("open the themed package");
        let t = theme_json(h);
        assert_eq!(
            t["name"], "Blueprint",
            "the package's theme reads back at open: {t}"
        );
        assert_eq!(t["colors"]["accent1"], "#2E5C8A");
        assert!(!has(h), "read off the file, so unwritten");
        // The dump carries it (the ribbon's panel reads the dump).
        let dump: serde_json::Value =
            serde_json::from_str(&crate::dump_model(h).expect("dump")).expect("json");
        assert_eq!(dump["theme"]["name"], "Blueprint");
        // An unwritten theme keeps the package's part byte-for-byte: the saved bytes carry
        // the very theme part the package came with, and nothing re-spelled it.
        let saved = crate::serialize_document(h).expect("serialize");
        let part = |pkg: &[u8]| -> String {
            let mut zip = zip::ZipArchive::new(Cursor::new(pkg)).expect("zip");
            let mut s = String::new();
            zip.by_name("word/theme/theme1.xml")
                .expect("theme part")
                .read_to_string(&mut s)
                .expect("read");
            s
        };
        assert_eq!(
            part(&saved),
            part(&themed),
            "an untouched theme part is kept verbatim"
        );
        // A pick customizes the document's own scheme — Blueprint's dk2 stays, the picked
        // slot changes, the save now replaces the part.
        set_document_colors(h, "accent1=#112233").expect("pick");
        let t = theme_json(h);
        assert_eq!(t["name"], "Custom");
        assert_eq!(
            t["colors"]["dk2"], "#1E2A3C",
            "the file's scheme was the base"
        );
        assert_eq!(t["colors"]["accent1"], "#112233");
        assert!(has(h), "an op wrote it");
        let saved = crate::serialize_document(h).expect("serialize");
        assert!(part(&saved).contains("val=\"112233\""));
        // And the re-opened package boots with THAT.
        let h2 = crate::create_document(&saved, "docx").expect("re-open");
        assert_eq!(theme_json(h2)["colors"]["accent1"], "#112233");
        crate::release_document(h).expect("release");
        crate::release_document(h2).expect("release");
    }

    #[test]
    fn the_gallery_carries_the_named_schemes() {
        for name in GALLERY {
            let t = gallery_theme(name).unwrap_or_else(|| panic!("{name} is in the gallery"));
            assert_eq!(t.name, name);
            for (slot, color) in SLOTS.iter().zip(t.colors.iter()) {
                assert_eq!(color.len(), 7, "{name} {slot}: {color}");
                assert!(
                    color.starts_with('#') && color[1..].chars().all(|c| c.is_ascii_hexdigit())
                );
            }
        }
        assert!(gallery_theme("nope").is_none());
        assert_eq!(
            gallery_theme("BLUEPRINT").map(|t| t.name).as_deref(),
            Some("Blueprint"),
            "the gallery is case-insensitive and keeps the canonical spelling"
        );
    }

    #[test]
    fn open_theme_installs_the_scheme() {
        let h = handle();
        open_theme(h, "Forest").expect("theme");
        let t = theme_json(h);
        assert_eq!(t["name"], "Forest");
        assert_eq!(t["colors"]["dk1"], "#142013");
        assert_eq!(t["colors"]["accent1"], "#3D6B35");
        assert_ne!(
            t["colors"]["accent1"], "#4472C4",
            "the scheme is not Office's"
        );
        release(h);
        assert!(theme_json(h).is_null(), "release drops the theme");
    }

    #[test]
    fn set_document_colors_takes_pairs_and_bare_lists() {
        let h = handle();
        set_document_colors(h, "accent1=#112233, hlink=#00FF00").expect("pairs");
        let t = theme_json(h);
        assert_eq!(
            t["name"], "Custom",
            "a picked scheme is Custom, like Word's"
        );
        assert_eq!(t["colors"]["accent1"], "#112233");
        assert_eq!(t["colors"]["hlink"], "#00FF00");
        assert_eq!(
            t["colors"]["dk1"], "#000000",
            "untouched slots keep the base scheme"
        );
        // Bare colors fill SLOTS in order; aliases and #RGB land too.
        set_document_colors(h, "text1=#ABC background1=#edc accent2=FF0").expect("bare + aliases");
        let t = theme_json(h);
        assert_eq!(t["colors"]["dk1"], "#AABBCC");
        assert_eq!(t["colors"]["lt1"], "#EEDDCC");
        assert_eq!(t["colors"]["accent2"], "#FFFF00");
        release(h);
    }

    #[test]
    fn set_document_colors_refuses_bad_values_honestly() {
        let h = handle();
        for bad in ["", "accent9=#112233", "accent1=zzz", "#GGGGGG"] {
            let err = set_document_colors(h, bad).expect_err("refused");
            assert!(!err.contains(" ok "), "{bad}: {err}");
        }
        assert!(theme_json(h).is_null(), "a refused pick sets nothing");
        release(h);
    }

    #[test]
    fn the_theme_part_round_trips_through_a_package() {
        let h = handle();
        open_theme(h, "Blueprint").expect("theme");
        set_document_colors(h, "accent1=#112233").expect("color");
        // A minimal-but-real package: one paragraph, the serializer's own parts.
        let doc = wo_ooxml::model::OoxmlDocument {
            format: wo_ooxml::model::OoxmlFormat::Docx,
            version: String::new(),
            content_types: Vec::new(),
            main_part: None,
            shared_strings: Vec::new(),
            part_count: 0,
            core_properties: Default::default(),
            relationships: Vec::new(),
            docx_body: Some(Default::default()),
            xlsx_workbook: None,
        };
        let package = wo_ooxml::serializer::OoxmlSerializer::new()
            .serialize(&doc)
            .expect("serialize");
        let out = inject_theme_part(h, package).expect("inject");
        let mut zip = zip::ZipArchive::new(Cursor::new(&out[..])).expect("zip");
        let xml = zip
            .by_name("word/theme/theme1.xml")
            .expect("theme part")
            .bytes()
            .map(|b| b.unwrap() as char)
            .collect::<String>();
        assert!(xml.contains("name=\"Custom\""), "{xml}");
        assert!(xml.contains("val=\"112233\""), "{xml}");
        assert!(
            xml.contains("val=\"10151D\""),
            "the base scheme's dk1 rides along"
        );
        let rels = zip
            .by_name("word/_rels/document.xml.rels")
            .expect("rels")
            .bytes()
            .map(|b| b.unwrap() as char)
            .collect::<String>();
        assert!(rels.contains(
            "Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme\""
        ));
        assert!(rels.contains("Target=\"theme/theme1.xml\""));
        let ctypes = zip
            .by_name("[Content_Types].xml")
            .expect("content types")
            .bytes()
            .map(|b| b.unwrap() as char)
            .collect::<String>();
        assert!(ctypes.contains("application/vnd.openxmlformats-officedocument.theme+xml"));
        // The parser reads the package back without complaint (the part is well-formed XML
        // the parser skips as unmanaged).
        wo_ooxml::parser::OoxmlParser::new()
            .parse(&out)
            .expect("the themed package parses back");
        release(h);
    }
}
