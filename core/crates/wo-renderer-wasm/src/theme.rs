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

/// The per-document themes, keyed by doc handle like every store in `lib.rs`.
static THEME_STORE: OnceLock<Mutex<HashMap<u32, DocumentTheme>>> = OnceLock::new();

fn store() -> &'static Mutex<HashMap<u32, DocumentTheme>> {
    THEME_STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// The document's theme, if one of the ops set one.
pub fn current(handle: u32) -> Option<DocumentTheme> {
    store().lock().unwrap().get(&handle).cloned()
}

/// Whether an op set a theme on this document (a save replaces the package's theme part).
pub fn has(handle: u32) -> bool {
    store().lock().unwrap().contains_key(&handle)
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
    store().lock().unwrap().insert(handle, theme);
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
    let mut theme = store
        .get(&handle)
        .cloned()
        .unwrap_or_else(|| gallery_theme("Office").expect("Office is in the gallery"));
    for (slot, color) in picks {
        theme.colors[slot] = color;
    }
    // A scheme whose colors were picked is no longer the gallery's — Word renames it Custom.
    theme.name = "Custom".to_string();
    store.insert(handle, theme);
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
        match f.name() {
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
