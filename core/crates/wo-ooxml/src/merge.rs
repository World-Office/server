// The package merge-bridge (X-CHART3-WIRE pattern, hoisted from wo-renderer-wasm's private
// `merge_document_xml` and generalized): a fresh minimal serialization merged into the
// ORIGINAL upload's package, so every part the editor model does not represent survives the
// save instead of vanishing with the minimal one.
//!
//! The contract (the proven pattern, unchanged in spirit):
//! * `word/document.xml` — the one part every edit reaches — comes from the edited package;
//! * every other part the ORIGINAL carries is kept byte-for-byte, in its original order,
//!   except the MODEL-OWNED parts ([`is_model_owned_part`]: the chart parts, the comments,
//!   the numbering definitions, the settings — the parts the serializer writes from the
//!   session's state): there the edited package's bytes replace the carrier's stale ones — the
//!   X-CHART3-PROBE rule, generalized (WD-GATE: a comment added in the session must not
//!   vanish behind the carrier's older `word/comments.xml`, nor a Track changes switch behind
//!   the carrier's `word/settings.xml`);
//! * the edited rels are MERGED into the original's: a relationship the edit added rides
//!   when its target the package actually carries (an external target, a part the original
//!   has, or a part the merge saves below);
//! * GAINED parts — anything the edited package carries and the original does not, whatever
//!   it is (a minted `word/numbering.xml`, a fresh `word/charts/chartN.xml`, a comments or
//!   foobar part a future serializer learns to write) — are copied in, each with the
//!   [Content_Types] declaration the edited package gives it (an Override, or the extension's
//!   Default) patched in when the original lacks it. The X-CHART3 special cases (numbering,
//!   charts) are instances of that general rule, not hardcoded lists.

use std::io::{Cursor, Read, Write};
use zip::ZipArchive;

/// Merge the freshly serialized `edited` package into the `original` upload's package.
/// Errors name what could not be read or written; the caller falls back to the minimal
/// package and says so — never a silent drop.
pub fn merge_package(original: &[u8], edited: &[u8]) -> Result<Vec<u8>, String> {
    let mut edited_zip =
        ZipArchive::new(Cursor::new(edited.to_vec())).map_err(|e| format!("edited zip: {e}"))?;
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

    let mut original_zip = ZipArchive::new(Cursor::new(original.to_vec()))
        .map_err(|e| format!("original zip: {e}"))?;
    // Parts the EDIT gained and the original never carried — the general rule any future
    // modeled part rides by. Each gained part needs its [Content_Types] declaration patched
    // in (the original's is kept verbatim otherwise), read off the edited package's own
    // content types.
    let original_names: Vec<String> = (0..original_zip.len())
        .filter_map(|i| {
            original_zip
                .by_index(i)
                .ok()
                .and_then(|e| e.name().ok().map(|n| n.into_owned()))
        })
        .collect();
    let mut edited_names: Vec<String> = Vec::new();
    for i in 0..edited_zip.len() {
        if let Ok(f) = edited_zip.by_index(i) {
            if let Ok(n) = f.name() {
                edited_names.push(n.into_owned());
            }
        }
    }
    let gained_parts: Vec<String> = edited_names
        .into_iter()
        .filter(|n| !n.ends_with('/'))
        .filter(|n| !original_names.iter().any(|o| o == n))
        .collect();
    let declarations = content_type_declarations(&mut edited_zip, &gained_parts);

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
            let merged = merge_rels(
                &original_rels,
                &edited_rels,
                &mut original_zip,
                &gained_parts,
            );
            out.start_file(&name, opts).map_err(|e| e.to_string())?;
            out.write_all(merged.as_bytes())
                .map_err(|e| e.to_string())?;
        } else if name == "[Content_Types].xml" && !gained_parts.is_empty() {
            let mut xml = String::new();
            entry.read_to_string(&mut xml).map_err(|e| e.to_string())?;
            drop(entry);
            for (part, declaration) in &declarations {
                if xml.contains(&format!("PartName=\"/{}\"", part)) {
                    continue;
                }
                if let Some(pos) = xml.rfind("</Types>") {
                    xml.insert_str(pos, &format!("\n  {declaration}"));
                }
            }
            out.start_file(&name, opts).map_err(|e| e.to_string())?;
            out.write_all(xml.as_bytes()).map_err(|e| e.to_string())?;
        } else if is_model_owned_part(&name) {
            // A part the MODEL owns that the ORIGINAL also carries is stale when the session
            // touched what it says (edited the chart, added a comment, minted a list): the
            // freshly serialized part — the model's bytes — is the truth (X-CHART3-PROBE
            // enabler, generalized to every modeled part by WD-GATE).
            let bytes = match edited_zip.by_name(&name) {
                Ok(mut f) => {
                    let mut bytes = Vec::new();
                    f.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
                    bytes
                }
                // The model no longer writes this part (the session deleted the chart, or
                // the last comment; the carrier named its chart differently): keep the
                // original's bytes — a merge never invents a loss.
                Err(_) => {
                    let mut bytes = Vec::new();
                    entry.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
                    bytes
                }
            };
            out.start_file(&name, opts).map_err(|e| e.to_string())?;
            out.write_all(&bytes).map_err(|e| e.to_string())?;
        } else {
            // copy_entry preserves compression metadata per part
            out.raw_copy_file(entry).map_err(|e| e.to_string())?;
        }
    }
    // … and every other part the edit GAINED (a minted numbering.xml, a fresh chart part the
    // original never carried, whatever the serializer learns to write next).
    for name in &gained_parts {
        let mut bytes = Vec::new();
        edited_zip
            .by_name(name)
            .map_err(|e| format!("edited {name}: {e}"))?
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        out.start_file(name, opts).map_err(|e| e.to_string())?;
        out.write_all(&bytes).map_err(|e| e.to_string())?;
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

/// The parts the MODEL owns: the ones the serializer writes from the session's state, so a
/// carrier's same-named bytes are stale the moment the session touches what they say and the
/// edited package's bytes replace them.
///
/// * `word/charts/chartN.xml` — the chart parts the serializer writes from the modeled
///   `DocxBody::charts` (X-CHART3-PROBE enabler);
/// * `word/comments.xml` and `word/commentsExtended.xml` — from `DocxBody::comments` (WD-GATE:
///   the carrier kept its older part over the session's new comment, which vanished on save);
/// * `word/numbering.xml` — from `DocxBody::numbering` (the parsed definitions re-emitted plus
///   the ones `SetList` minted in the session — the carrier's part never knows those);
/// * `word/settings.xml` — from `DocxBody::settings` (the raw capture plus the typed edits:
///   Review › Track changes writes `w:trackRevisions` into both halves, so the saved file keeps
///   the switch — the carrier's part still says it is off).
///
/// Everything else the original carries is either unmodeled (kept byte-for-byte) or boilerplate
/// the serializer writes without looking at the opened document — `word/styles.xml` (the canned
/// stylesheet), `docProps/core.xml` (the bridge caller has no properties to state), the page
/// furniture (the model's header/footer re-serialization drops pictures) — where the carrier's
/// part is the truth, not the model's.
fn is_model_owned_part(name: &str) -> bool {
    matches!(
        name,
        "word/comments.xml"
            | "word/commentsExtended.xml"
            | "word/numbering.xml"
            | "word/settings.xml"
    ) || is_word_chart_part(name)
}

/// A `word/charts/chartN.xml` part name — the chart parts the serializer writes from the
/// modeled `DocxBody::charts` (X-CHART3-PROBE enabler). Chart parts are model-owned (a
/// carrier's stale bytes are replaced).
fn is_word_chart_part(name: &str) -> bool {
    match name
        .strip_prefix("word/charts/chart")
        .map(|rest| rest.strip_suffix(".xml"))
    {
        Some(Some(num)) => !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()),
        _ => false,
    }
}

/// The [Content_Types] declarations the EDITED package gives each gained part — its
/// `<Override PartName="/…" ContentType="…"/>` verbatim, or, when the part rides a Default
/// (a `word/media/*.png`, say), that Default — so the saved package declares what it now
/// carries.
fn content_type_declarations(
    edited_zip: &mut ZipArchive<Cursor<Vec<u8>>>,
    gained_parts: &[String],
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if gained_parts.is_empty() {
        return out;
    }
    let Ok(mut types) = edited_zip.by_name("[Content_Types].xml") else {
        return out;
    };
    let mut xml = String::new();
    if types.read_to_string(&mut xml).is_err() {
        return out;
    }
    let defaults: Vec<(String, String)> = tags_of(&xml, "Default")
        .into_iter()
        .map(|d| {
            (
                attribute(&d, "Extension").to_string(),
                attribute(&d, "ContentType").to_string(),
            )
        })
        .collect();
    for part in gained_parts {
        if let Some(tag) = tags_of(&xml, "Override")
            .into_iter()
            .find(|t| attribute(t, "PartName") == format!("/{}", part))
        {
            out.push((part.clone(), format!("<Override {tag}/>")));
            continue;
        }
        let extension = part.rsplit('.').next().unwrap_or_default().to_lowercase();
        if let Some((_, content_type)) = defaults.iter().find(|(e, _)| *e == extension) {
            out.push((
                part.clone(),
                format!("<Default Extension=\"{extension}\" ContentType=\"{content_type}\"/>"),
            ));
        }
        // No declaration in the edited package either: the part rides undeclared, as the
        // minimal package would have carried it.
    }
    out
}

/// Every `<tag …>` element of an XML document, as the raw attribute text between the tag
/// name and `>` (or `/>`).
fn tags_of(xml: &str, tag: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(at) = rest.find(&format!("<{tag} ")) {
        rest = &rest[at..];
        let end = match rest.find('>') {
            Some(e) => e,
            None => break,
        };
        let body = rest[format!("<{tag} ").len()..end].trim_end_matches('/');
        out.push(body.trim().to_string());
        rest = &rest[end + 1..];
    }
    out
}

fn attribute<'a>(element: &'a str, name: &str) -> &'a str {
    element
        .split(&format!("{name}=\""))
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap_or("")
}

/// The original rels part plus every relationship the edit added whose target the saved
/// package actually carries: an external target, a part the original has, or a part the
/// merge saves (any gained part). A target only the minimal package carries but the merge
/// drops (the edited package declares a part the gained rule does not save — there is no
/// such part today) stays unsaved, as before.
fn merge_rels(
    original: &str,
    edited: &str,
    package: &mut ZipArchive<Cursor<Vec<u8>>>,
    saved_parts: &[String],
) -> String {
    let mut out = original.to_string();
    for chunk in edited.split("<Relationship ").skip(1) {
        let (element, _) = chunk.split_once("/>").unwrap_or((chunk, ""));
        let id = attribute(element, "Id");
        let external = element.contains("TargetMode=\"External\"");
        let target_full = format!("word/{}", attribute(element, "Target"));
        let present = external
            || package.by_name(&target_full).is_ok()
            || saved_parts.iter().any(|p| p == &target_full);
        if !id.is_empty() && !original.contains(&format!("Id=\"{id}\"")) && present {
            let at = out.rfind("</Relationships>").unwrap_or(out.len());
            out.insert_str(at, &format!("<Relationship {element}/>"));
        }
    }
    out
}
