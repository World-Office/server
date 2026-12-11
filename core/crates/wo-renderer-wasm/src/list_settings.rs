//! List settings (DD-LIST, dialog D5 "List settings") over the EXISTING numbering model.
//!
//! The typed `word/numbering.xml` model (`wo_ooxml::model::DocxNumbering`: abstractNum
//! definitions with typed levels + concrete `w:num` instances) is what a docx carries;
//! this module is the ONLY writer of it from the editor side. One wasm export pair:
//!
//! * [`get_list_settings`] — the caret/selection's list state as JSON (num_id/ilvl plus
//!   every level property the model carries: numFmt, lvlText, start, lvlJc, suff, isLgl,
//!   ind). The dialog prefills from it.
//! * [`apply_list_settings`] — the dialog's OK: writes the level (patching the list's
//!   existing definition, or minting a fresh `w:abstractNum` + `w:num` instance — numIds
//!   1..=3 stay reserved for the renderer's legacy synthesis table) and stamps the
//!   paragraphs in the selection with `numPr`. Canonical mutate shape: push_history →
//!   extract_body → mutate → store_body → layout.
//!
//! The level the dialog edits is exactly what the layout draws (see
//! [`crate::layout`]'s marker path): numFmt/lvlText/start drive the marker text (a,b,c
//! …, i,ii,iii …, a `w:start` of 3 renders "c." for the first item), `w:ind` drives the
//! marker/text x. Nothing here invents a field the model would drop — font, size and
//! color of the number live in the level's `w:rPr`, which the model does not carry, so
//! the dialog declares them deferred instead of showing dead fields.

use wasm_bindgen::prelude::wasm_bindgen;
use wo_ooxml::model::{DocxAbstractNum, DocxBlock, DocxNum, DocxNumLevel, DocxNumbering};

use crate::{
    body_paragraphs_mut, extract_body, get_anchor, get_cursor, layout_document_and_return_json,
    push_history, selection_bounds, store_body,
};

/// The numIds the renderer synthesizes markers for WITHOUT any numbering.xml (the fixed
/// 1=bullet / 2=decimal / 3=task table in `layout`). A dialog-minted definition never
/// takes one of these ids — a bullet paragraph would start spelling "a.".
const LEGACY_NUM_IDS: u32 = 3;

/// A level property set as the layout and the dialog both read it — the model's level
/// fields, resolved for one (num_id, ilvl). `None` fields mean "the definition does not
/// carry it" (the layout keeps its legacy geometry, the dialog prefills its default).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ResolvedLevel {
    pub num_fmt: Option<String>,
    pub lvl_text: Option<String>,
    pub lvl_jc: Option<String>,
    pub suff: Option<String>,
    pub start: u32,
    pub is_lgl: bool,
    pub indent_left: Option<i32>,
    pub indent_hanging: Option<i32>,
    pub indent_first_line: Option<i32>,
}

impl ResolvedLevel {
    /// From the model's typed level.
    fn of(lvl: &DocxNumLevel) -> Self {
        ResolvedLevel {
            num_fmt: lvl.num_fmt.clone(),
            lvl_text: lvl.lvl_text.clone(),
            lvl_jc: lvl.lvl_jc.clone(),
            suff: lvl.suff.clone(),
            start: lvl.start.unwrap_or(1),
            is_lgl: lvl.is_lgl,
            indent_left: lvl.indent_left,
            indent_hanging: lvl.indent_hanging,
            indent_first_line: lvl.indent_first_line,
        }
    }
}

/// The level definition a paragraph at (num_id, ilvl) renders with — `Some` only when the
/// body really carries a definition for it (a plain `apply_structure_op` list on a fresh
/// document resolves to `None`, and the layout keeps its synthesized legacy marker).
pub(crate) fn resolved_level(
    numbering: Option<&DocxNumbering>,
    num_id: u32,
    ilvl: u8,
) -> Option<ResolvedLevel> {
    numbering
        .and_then(|n| n.level_for(num_id, ilvl as u32))
        .map(ResolvedLevel::of)
}

/// What a legacy (synthesized) list at num_id/ilvl looks like — the layout's own fixed
/// table as level values, so the dialog prefills what the engine would KEEP drawing if
/// the user left every field alone (and an OK without "Restart list" mints a definition
/// that renders identically).
pub(crate) fn legacy_level(num_id: u32, ilvl: u8) -> Option<ResolvedLevel> {
    let (fmt, text) = match num_id {
        1 => (
            "bullet",
            match ilvl % 3 {
                0 => "\u{2022}", // •
                1 => "\u{25E6}", // ◦
                _ => "\u{25AA}", // ▪
            },
        ),
        2 => ("decimal", "%1."),
        3 => ("bullet", "\u{2610}"), // ☐
        _ => return None,
    };
    Some(ResolvedLevel {
        num_fmt: Some(fmt.into()),
        lvl_text: Some(text.into()),
        lvl_jc: Some("left".into()),
        suff: Some("tab".into()),
        start: 1,
        is_lgl: false,
        indent_left: Some(360 + 360 * ilvl as i32), // 18 pt + 18 pt per level
        indent_hanging: Some(360),
        indent_first_line: None,
    })
}

/// A counter as its numFmt spells it: decimal 3 → "3", lowerLetter 3 → "c"
/// (spreadsheet letters: 27 → "aa"), lowerRoman 9 → "ix", upper* the caps forms.
/// Unknown formats fall back to decimal — a definition Word cannot spell either.
pub(crate) fn format_counter(n: u32, num_fmt: &str) -> String {
    match num_fmt {
        "lowerLetter" => spreadsheet_letters(n, false),
        "upperLetter" => spreadsheet_letters(n, true),
        "lowerRoman" => roman(n).to_lowercase(),
        "upperRoman" => roman(n),
        _ => n.to_string(),
    }
}

/// 1→a … 26→z, 27→aa … (Excel column letters; n ≥ 1).
fn spreadsheet_letters(mut n: u32, upper: bool) -> String {
    let mut out = Vec::new();
    while n > 0 {
        let rem = ((n - 1) % 26) as u8;
        out.push(b'a' + rem);
        n = (n - 1) / 26;
    }
    out.reverse();
    let s = String::from_utf8(out).unwrap_or_default();
    if upper {
        s.to_uppercase()
    } else {
        s
    }
}

/// 1→I, 4→IV, 9→IX, 14→XIV, 40→XL, 90→XC, 400→CD, 900→CM (subtractive; n ≥ 1).
fn roman(mut n: u32) -> String {
    const PAIRS: [(u32, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut out = String::new();
    for (v, sym) in PAIRS {
        while n >= v {
            out.push_str(sym);
            n -= v;
        }
    }
    out
}

/// The marker text for a list line: `counters[ilvl]` must already hold THIS line's value
/// (the layout seeds it with the level's start). The level's `w:lvlText` is the mask —
/// `%1`..`%9` name the counters of levels 1..9 (an upper level with no line yet falls
/// back to this line's own counter, the well-formed document's only case), a mask
/// without `%` is the whole marker, no mask spells the bare counter. `w:isLgl` renders
/// the counter in arabic regardless of the level's numFmt (Word's legal numbering);
/// `bullet` / `none` render the glyph (`none` = no marker at all).
pub(crate) fn marker_text(
    level: &ResolvedLevel,
    counters: &[u32; 9],
    ilvl: usize,
) -> Option<String> {
    let fmt = if level.is_lgl {
        "decimal"
    } else {
        level.num_fmt.as_deref().unwrap_or("decimal")
    };
    if fmt == "none" {
        return None;
    }
    if fmt == "bullet" {
        return Some(level.lvl_text.clone().unwrap_or_else(|| "\u{2022}".into()));
    }
    let own = counters.get(ilvl).copied().unwrap_or(1).max(1);
    let spelled = |k: usize| -> String {
        let v = counters.get(k).copied().unwrap_or(0);
        format_counter(if v == 0 { own } else { v }, fmt)
    };
    match level.lvl_text.as_deref() {
        Some(mask) if mask.contains('%') => {
            let mut out = String::new();
            let mut chars = mask.chars().peekable();
            while let Some(c) = chars.next() {
                if c == '%' {
                    // %1..%9 → the counters of levels 1..9 (ilvl 0-based + 1).
                    let digit = chars.peek().and_then(|d| d.to_digit(10));
                    match digit {
                        Some(d) if (1..=9).contains(&d) => {
                            let _ = chars.next();
                            out.push_str(&spelled((d - 1) as usize));
                        }
                        _ => out.push('%'),
                    }
                } else {
                    out.push(c);
                }
            }
            Some(out)
        }
        Some(mask) => Some(mask.to_string()),
        None => Some(format_counter(own, fmt)),
    }
}

// ── the apply spec (the dialog's composed JSON) ─────────────────────────────────────────────

/// The dialog's OK payload, parsed from the ribbon's JSON. All engine units: `level`
/// 0-based ilvl, `start` ≥ 1, `indent`/`at` twips, `num_fmt`/`lvl_text` the raw OOXML
/// values (the ribbon owns the "1, 2, 3…" ⇄ `decimal` family mapping — one place).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ListSpec {
    pub num_fmt: String,
    pub lvl_text: String,
    pub level: u32,
    pub start: u32,
    pub indent: i32,
    pub at: Option<i32>,
    pub align: String,
    pub follow: String,
    pub include_level: bool,
    pub restart: bool,
}

impl ListSpec {
    fn from_json(v: &serde_json::Value) -> Result<Self, String> {
        let s = |k: &str| {
            v[k].as_str()
                .ok_or_else(|| format!("list settings: \"{k}\" missing"))
        };
        Ok(ListSpec {
            num_fmt: s("numFmt")?.to_string(),
            lvl_text: s("lvlText")?.to_string(),
            level: v["level"].as_u64().unwrap_or(0).min(8) as u32,
            start: v["start"].as_u64().unwrap_or(1).max(1) as u32,
            indent: v["indent"]
                .as_i64()
                .unwrap_or(360)
                .clamp(0, i32::MAX as i64) as i32,
            at: v["at"].as_i64().map(|x| x as i32),
            align: v["align"].as_str().unwrap_or("left").to_string(),
            follow: v["follow"].as_str().unwrap_or("tab").to_string(),
            include_level: v["includeLevel"].as_bool().unwrap_or(false),
            restart: v["restart"].as_bool().unwrap_or(false),
        })
    }

    /// The edited level's `w:ind`: `w:left` is the TEXT position ("Text indent"), the
    /// number sits `w:hanging` to its left ("Aligned at" = left − hanging). An "Aligned
    /// at" deeper than the text posits a `w:firstLine` instead; equal or empty falls to
    /// the engine's 18 pt gutter (360 twips) — the one hanging the canvas renders
    /// without the marker overlapping the text.
    fn level_indents(&self) -> (Option<i32>, Option<i32>, Option<i32>) {
        let left = Some(self.indent);
        match self.at {
            Some(at) if at < self.indent => (left, Some((self.indent - at).max(1)), None),
            Some(at) if at > self.indent => (left, None, Some(at - self.indent)),
            _ => (left, Some(360.min(self.indent.max(0))), None),
        }
    }

    /// The edited level as the model carries it (`w:start` defaults to 1 — the parser
    /// canonicalizes an explicit 1 to None, so the omission is the round-trip's own).
    fn level(&self) -> DocxNumLevel {
        let (indent_left, indent_hanging, indent_first_line) = self.level_indents();
        DocxNumLevel {
            ilvl: self.level,
            start: if self.start == 1 {
                None
            } else {
                Some(self.start)
            },
            num_fmt: Some(self.num_fmt.clone()),
            lvl_text: Some(self.lvl_text.clone()),
            lvl_jc: Some(self.align.clone()),
            lvl_restart: None,
            p_style: None,
            suff: Some(self.follow.clone()),
            is_lgl: self.include_level,
            indent_left,
            indent_hanging,
            indent_first_line,
        }
    }
}

/// The `w:num` this apply writes onto the paragraphs: reuse the caret list's instance
/// (its definition is patched — the ONE Word behavior of editing an existing list)
/// unless "Restart list" asks for a fresh instance, or the paragraph sits on a list
/// whose definition the model does not carry (a legacy synthesized list — the dialog
/// takes ownership by minting a definition it can actually write). New ids skip the
/// renderer's legacy synthesis table.
fn resolve_num_id(
    numbering: &mut DocxNumbering,
    body_num_ids: impl Iterator<Item = u32>,
    spec: &ListSpec,
    caret_num: Option<u32>,
    prev_num: Option<u32>,
) -> (u32, bool /* minted */) {
    if !spec.restart {
        // Reuse the caret paragraph's instance, or — when the caret is plain but the
        // range starts right under a list — that list's instance (continue numbering).
        if let Some(n) = caret_num.or(prev_num) {
            if numbering.num(n).is_some() {
                return (n, false);
            }
        }
    }
    let next_num = numbering
        .nums
        .iter()
        .map(|n| n.num_id)
        .chain(body_num_ids)
        .max()
        .unwrap_or(LEGACY_NUM_IDS)
        .max(LEGACY_NUM_IDS)
        + 1;
    let next_abstract = numbering
        .abstract_nums
        .iter()
        .map(|a| a.abstract_num_id)
        .max()
        .unwrap_or(LEGACY_NUM_IDS)
        .max(LEGACY_NUM_IDS)
        + 1;
    let levels = (0..=8)
        .map(|lvl| {
            let mut l = spec.level();
            l.ilvl = lvl;
            if lvl != spec.level {
                // The sibling levels of a minted definition keep the format family and
                // step 18 pt (360 twips) per level — the engine's own list geometry.
                l.start = None;
                l.indent_left = Some((spec.indent + 360 * (lvl as i32 - spec.level as i32)).max(0));
            }
            l
        })
        .collect::<Vec<_>>();
    numbering.abstract_nums.push(DocxAbstractNum {
        abstract_num_id: next_abstract,
        multi_level_type: Some("hybridMultilevel".into()),
        name: Some("List settings".into()),
        style_link: None,
        num_style_link: None,
        levels,
    });
    numbering.nums.push(DocxNum {
        num_id: next_num,
        abstract_num_id: next_abstract,
        level_overrides: Vec::new(),
    });
    (next_num, true)
}

/// The dialog's OK, as a pure body mutation (the export wraps it in the canonical
/// extract → mutate → store shape). Returns the (num_id, ilvl) the paragraphs now carry.
pub(crate) fn apply_spec(
    body: &mut wo_ooxml::model::DocxBody,
    first: usize,
    last: usize,
    spec: &ListSpec,
) -> Result<(u32, u8), String> {
    let caret_num = body
        .blocks
        .get(first)
        .and_then(|b| match b {
            DocxBlock::Paragraph(p) => Some(p.properties.num_id),
            _ => None,
        })
        .flatten();
    // The list instance the paragraph immediately ABOVE the range carries: an apply on a
    // plain paragraph right under an existing list JOINS it (Word's continue-previous-list)
    // instead of minting a sibling instance that would restart the count.
    let prev_num = if first > 0 {
        match body.blocks.get(first - 1) {
            Some(DocxBlock::Paragraph(p)) => p.properties.num_id,
            _ => None,
        }
    } else {
        None
    };
    let body_num_ids: Vec<u32> = body
        .paragraphs()
        .iter()
        .filter_map(|p| p.properties.num_id)
        .collect();
    let (num_id, minted) = match body.numbering.as_mut() {
        Some(numbering) => resolve_num_id(
            numbering,
            body_num_ids.iter().copied(),
            spec,
            caret_num,
            prev_num,
        ),
        None => {
            let mut numbering = DocxNumbering::default();
            let (id, minted) = resolve_num_id(
                &mut numbering,
                body_num_ids.iter().copied(),
                spec,
                caret_num,
                prev_num,
            );
            body.numbering = Some(numbering);
            (id, minted)
        }
    };
    if !minted {
        // Patch the reused definition's level in place — an upsert: a level above the
        // last defined one may not exist yet.
        let abstract_id = body
            .numbering
            .as_ref()
            .and_then(|n| n.num(num_id))
            .map(|n| n.abstract_num_id)
            .ok_or("list settings: the list instance vanished")?;
        let numbering = body.numbering.as_mut().expect("checked above");
        if let Some(abstract_num) = numbering
            .abstract_nums
            .iter_mut()
            .find(|a| a.abstract_num_id == abstract_id)
        {
            match abstract_num
                .levels
                .iter_mut()
                .find(|l| l.ilvl == spec.level)
            {
                Some(l) => *l = spec.level(),
                None => abstract_num.levels.push(spec.level()),
            }
            abstract_num.levels.sort_by_key(|l| l.ilvl);
        }
    }
    let level = spec.level.min(8) as u8;
    for para in body_paragraphs_mut(body, first, last) {
        para.properties.num_id = Some(num_id);
        para.properties.ilvl = Some(level);
    }
    Ok((num_id, level))
}

/// The caret/selection paragraph range the apply (and the prefill) talk about —
/// `apply_structure_op`'s semantics (a ranged selection spans its paragraphs).
fn target_range(
    doc_handle: u32,
    body: &wo_ooxml::model::DocxBody,
) -> Result<(usize, usize, usize), String> {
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
    Ok((pidx, first, last))
}

/// The caret paragraph's `DocxParagraph` view of `body` (block index).
fn caret_para(
    body: &wo_ooxml::model::DocxBody,
    pidx: usize,
) -> Option<&wo_ooxml::model::DocxParagraph> {
    match body.blocks.get(pidx)? {
        DocxBlock::Paragraph(p) => Some(p),
        _ => None,
    }
}

/// The current paragraph's list state as JSON — the dialog's prefill. The level values
/// come from the document's own definition when it has one, from the renderer's legacy
/// synthesis table for a fresh `apply_structure_op` list, and are nulls for a plain
/// paragraph.
#[wasm_bindgen]
pub fn get_list_settings(doc_handle: u32) -> Result<String, String> {
    let body = extract_body(doc_handle)?;
    let (pidx, first, last) = target_range(doc_handle, &body)?;
    let para = caret_para(&body, pidx).ok_or("the caret paragraph is missing")?;
    let num_id = para.properties.num_id;
    let ilvl = para.properties.ilvl.unwrap_or(0);
    let level = num_id
        .and_then(|n| resolved_level(body.numbering.as_ref(), n, ilvl))
        .or_else(|| num_id.and_then(|n| legacy_level(n, ilvl)));
    let count = body
        .blocks
        .iter()
        .enumerate()
        .skip(first)
        .take(last + 1 - first)
        .filter(|(_, b)| matches!(b, DocxBlock::Paragraph(_)))
        .count();
    let opt = |v: Option<String>| v.map_or(serde_json::Value::Null, serde_json::Value::String);
    let num = |v: Option<i32>| v.map_or(serde_json::Value::Null, |x| serde_json::json!(x));
    let json = serde_json::json!({
        "para": pidx,
        "count": count,
        "num_id": num_id,
        "ilvl": ilvl,
        "in_list": num_id.is_some(),
        "num_fmt": opt(level.as_ref().and_then(|l| l.num_fmt.clone())),
        "lvl_text": opt(level.as_ref().and_then(|l| l.lvl_text.clone())),
        "lvl_jc": opt(level.as_ref().and_then(|l| l.lvl_jc.clone())),
        "suff": opt(level.as_ref().and_then(|l| l.suff.clone())),
        "start": level.as_ref().map_or(serde_json::Value::Null, |l| serde_json::json!(l.start)),
        "is_lgl": level.as_ref().is_some_and(|l| l.is_lgl),
        "indent_left": num(level.as_ref().and_then(|l| l.indent_left)),
        "indent_hanging": num(level.as_ref().and_then(|l| l.indent_hanging)),
        "indent_first_line": num(level.as_ref().and_then(|l| l.indent_first_line)),
    });
    serde_json::to_string(&json).map_err(|e| e.to_string())
}

/// The dialog's OK: write the spec (see [`ListSpec`]) onto the selection's paragraphs and
/// their list definition. One undo step, one layout — the canonical mutate shape.
#[wasm_bindgen]
pub fn apply_list_settings(
    doc_handle: u32,
    json: &str,
    page_size: &str,
    orientation: &str,
    margin_pt: f32,
) -> Result<String, String> {
    let v: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("Invalid list settings JSON: {e}"))?;
    let spec = ListSpec::from_json(&v)?;
    push_history(doc_handle);
    let mut body = extract_body(doc_handle)?;
    let (_, first, last) = target_range(doc_handle, &body)?;
    apply_spec(&mut body, first, last, &spec)?;
    store_body(doc_handle, body)?;
    layout_document_and_return_json(doc_handle, page_size, orientation, margin_pt)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{create_document, dump_model, insert_text, layout_document, set_cursor, CursorPos};

    const GEOM: (&str, &str, f32) = ("A4", "portrait", 72.0);
    const BLANK: &[u8] = include_bytes!("../../../../assets/templates/new/en-US/new.docx");

    fn cursor_at(para: usize) -> CursorPos {
        CursorPos {
            page: 0,
            para,
            line: 0,
            char_idx: 0,
            x: 0.0,
            y: 0.0,
        }
    }

    /// A three-paragraph document with the caret parked in paragraph `p`.
    fn three_paras(p: usize) -> u32 {
        let h = create_document(BLANK, "docx").unwrap();
        insert_text(h, "alpha\nbeta\ngamma", GEOM.0, GEOM.1, GEOM.2).unwrap();
        set_cursor(h, cursor_at(p));
        h
    }

    fn alpha_start3(indent: i32) -> String {
        serde_json::json!({
            "numFmt": "lowerLetter", "lvlText": "%1.", "level": 0,
            "start": 3, "indent": indent, "at": null,
            "align": "left", "follow": "tab",
            "includeLevel": false, "restart": false
        })
        .to_string()
    }

    fn model(h: u32) -> serde_json::Value {
        serde_json::from_str(&dump_model(h).unwrap()).unwrap()
    }

    #[test]
    fn counters_spell_every_family() {
        assert_eq!(format_counter(3, "decimal"), "3");
        assert_eq!(format_counter(3, "lowerLetter"), "c");
        assert_eq!(format_counter(26, "lowerLetter"), "z");
        assert_eq!(format_counter(27, "lowerLetter"), "aa");
        assert_eq!(format_counter(3, "upperLetter"), "C");
        assert_eq!(format_counter(9, "lowerRoman"), "ix");
        assert_eq!(format_counter(40, "upperRoman"), "XL");
    }

    #[test]
    fn the_mask_substitutes_and_the_glyph_is_whole() {
        let lvl = ResolvedLevel {
            num_fmt: Some("lowerLetter".into()),
            lvl_text: Some("%1-%2)".into()),
            lvl_jc: None,
            suff: None,
            start: 1,
            is_lgl: false,
            indent_left: None,
            indent_hanging: None,
            indent_first_line: None,
        };
        let counters = [1, 2, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(marker_text(&lvl, &counters, 1).unwrap(), "a-b)");
        let glyph = ResolvedLevel {
            num_fmt: Some("bullet".into()),
            lvl_text: Some("\u{2022}".into()),
            ..lvl.clone()
        };
        assert_eq!(marker_text(&glyph, &counters, 0).unwrap(), "\u{2022}");
        let legal = ResolvedLevel {
            is_lgl: true,
            ..lvl.clone()
        };
        assert_eq!(marker_text(&legal, &counters, 1).unwrap(), "1-2)");
        let none = ResolvedLevel {
            num_fmt: Some("none".into()),
            ..lvl.clone()
        };
        assert_eq!(marker_text(&none, &counters, 0), None);
    }

    #[test]
    fn apply_mints_the_definition_and_stamps_the_paragraph() {
        let h = three_paras(0);
        apply_list_settings(h, &alpha_start3(567), GEOM.0, GEOM.1, GEOM.2).unwrap();
        let m = model(h);
        let numbering = &m["numbering"];
        assert_eq!(
            numbering["abstract_nums"].as_array().unwrap().len(),
            1,
            "one minted definition"
        );
        let lvl = &numbering["abstract_nums"][0]["levels"][0];
        assert_eq!(lvl["num_fmt"], serde_json::json!("lowerLetter"));
        assert_eq!(
            lvl["start"],
            serde_json::json!(3),
            "the edited level carries the start"
        );
        assert_eq!(
            lvl["indent_left"],
            serde_json::json!(567),
            "1 cm = 567 twips"
        );
        assert_eq!(
            lvl["indent_hanging"],
            serde_json::json!(360),
            "the default 18 pt gutter"
        );
        assert_eq!(lvl["suff"], serde_json::json!("tab"));
        // numId 4: 1..=3 stay reserved for the renderer's legacy synthesis.
        assert_eq!(m["blocks"][0]["properties"]["num_id"], serde_json::json!(4));
        assert_eq!(m["blocks"][0]["properties"]["ilvl"], serde_json::json!(0));
        assert!(
            m["blocks"][1]["properties"]["num_id"].is_null(),
            "only the caret paragraph"
        );
    }

    #[test]
    fn start_renders_c_and_the_indent_moves_the_text() {
        let h = three_paras(0);
        let layout = apply_list_settings(h, &alpha_start3(567), GEOM.0, GEOM.1, GEOM.2).unwrap();
        eprintln!(
            "DBG layout[0..600]={}",
            layout.chars().take(600).collect::<String>()
        );
        let pages: serde_json::Value = serde_json::from_str(&layout).unwrap();
        let paras = &pages[0]["paragraphs"];
        // Start at 3 + a,b,c → the FIRST item renders "c.".
        assert_eq!(paras[0]["listMarker"], serde_json::json!("c."));
        assert!(
            paras[1]["listMarker"].is_null(),
            "the untouched paragraph stays plain"
        );
        // 567 twips = 28.35 pt = 37.8 px; the marker hangs 360 twips (18 pt = 24 px) left.
        let x = paras[0]["lines"][0]["x"].as_f64().unwrap();
        assert!(
            (x - (96.0 + 567.0 / 20.0 * (96.0 / 72.0))).abs() < 0.5,
            "text at the level indent, got {x}"
        );
        let mx = paras[0]["markerX"].as_f64().unwrap();
        assert!(
            (mx - (96.0 + (567.0 - 360.0) / 20.0 * (96.0 / 72.0))).abs() < 0.5,
            "marker in the gutter, got {mx}"
        );
    }

    #[test]
    fn decimal_lists_count_and_restart_mints_a_fresh_instance() {
        let h = three_paras(0);
        let spec = serde_json::json!({
            "numFmt": "decimal", "lvlText": "%1.", "level": 0,
            "start": 1, "indent": 360, "at": null,
            "align": "left", "follow": "tab",
            "includeLevel": false, "restart": false
        })
        .to_string();
        apply_list_settings(h, &spec, GEOM.0, GEOM.1, GEOM.2).unwrap();
        // Move the caret to paragraph 1 and apply again — no restart → the SAME instance
        // (the definition is patched, not duplicated), and the counter continues.
        set_cursor(h, cursor_at(1));
        let layout = apply_list_settings(h, &spec, GEOM.0, GEOM.1, GEOM.2).unwrap();
        let m = model(h);
        assert_eq!(
            m["numbering"]["abstract_nums"].as_array().unwrap().len(),
            1,
            "patched, not duplicated"
        );
        assert_eq!(m["blocks"][0]["properties"]["num_id"], serde_json::json!(4));
        assert_eq!(m["blocks"][1]["properties"]["num_id"], serde_json::json!(4));
        let pages: serde_json::Value = serde_json::from_str(&layout).unwrap();
        let paras = &pages[0]["paragraphs"];
        assert_eq!(paras[0]["listMarker"], serde_json::json!("1."));
        assert_eq!(paras[1]["listMarker"], serde_json::json!("2."));
        // Restart → a fresh instance (numId 5) with its own start.
        let restart = serde_json::json!({
            "numFmt": "decimal", "lvlText": "%1.", "level": 0,
            "start": 5, "indent": 360, "at": null,
            "align": "left", "follow": "tab",
            "includeLevel": false, "restart": true
        })
        .to_string();
        let layout = apply_list_settings(h, &restart, GEOM.0, GEOM.1, GEOM.2).unwrap();
        let m = model(h);
        assert_eq!(
            m["blocks"][1]["properties"]["num_id"],
            serde_json::json!(5),
            "fresh instance"
        );
        let pages: serde_json::Value = serde_json::from_str(&layout).unwrap();
        assert_eq!(
            pages[0]["paragraphs"][1]["listMarker"],
            serde_json::json!("5.")
        );
    }

    #[test]
    fn get_reports_the_caret_level_for_prefill() {
        let h = three_paras(1);
        let before: serde_json::Value =
            serde_json::from_str(&get_list_settings(h).unwrap()).unwrap();
        assert_eq!(before["in_list"], serde_json::json!(false));
        assert!(
            before["num_id"].is_null(),
            "a plain paragraph carries no list"
        );
        apply_list_settings(h, &alpha_start3(567), GEOM.0, GEOM.1, GEOM.2).unwrap();
        let after: serde_json::Value =
            serde_json::from_str(&get_list_settings(h).unwrap()).unwrap();
        assert_eq!(after["in_list"], serde_json::json!(true));
        assert_eq!(after["num_fmt"], serde_json::json!("lowerLetter"));
        assert_eq!(after["start"], serde_json::json!(3));
        assert_eq!(after["indent_left"], serde_json::json!(567));
        assert_eq!(after["lvl_text"], serde_json::json!("%1."));
    }

    #[test]
    fn legacy_lists_prefill_from_the_synthesis_table() {
        // numId 1 on a fresh document: no definition in the model — the legacy bullet.
        let h = three_paras(0);
        crate::apply_structure_op(h, "bullet-list", GEOM.0, GEOM.1, GEOM.2).unwrap();
        let s: serde_json::Value = serde_json::from_str(&get_list_settings(h).unwrap()).unwrap();
        assert_eq!(s["in_list"], serde_json::json!(true));
        assert_eq!(s["num_fmt"], serde_json::json!("bullet"));
        assert_eq!(s["lvl_text"], serde_json::json!("\u{2022}"));
        assert_eq!(
            s["indent_left"],
            serde_json::json!(360),
            "the legacy 18 pt indent"
        );
    }

    #[test]
    fn the_browser_sequence_round_trips() {
        // The contract probe's exact sequence: type two paragraphs (the caret ends in the
        // SECOND), apply on the caret, then save → re-open and check the re-parsed model.
        let h = create_document(BLANK, "docx").unwrap();
        insert_text(h, "the cat and the hat", GEOM.0, GEOM.1, GEOM.2).unwrap();
        insert_text(h, "\n", GEOM.0, GEOM.1, GEOM.2).unwrap();
        insert_text(h, "The end", GEOM.0, GEOM.1, GEOM.2).unwrap();
        apply_list_settings(h, &alpha_start3(567), GEOM.0, GEOM.1, GEOM.2).unwrap();
        let bytes = crate::serialize_document(h).unwrap();
        let h2 = create_document(&bytes, "docx").unwrap();
        let m: serde_json::Value = serde_json::from_str(&dump_model(h2).unwrap()).unwrap();
        let lvl = m["numbering"]["abstract_nums"]
            .as_array()
            .and_then(|a| {
                a.iter()
                    .flat_map(|x| x["levels"].as_array().cloned().unwrap_or_default())
                    .find(|l| l["num_fmt"] == serde_json::json!("lowerLetter"))
            })
            .expect("the minted level survives the round trip");
        assert_eq!(lvl["start"], serde_json::json!(3));
        assert_eq!(lvl["indent_left"], serde_json::json!(567));
        let blocks = m["blocks"].as_array().unwrap();
        let stamps: Vec<usize> = blocks
            .iter()
            .enumerate()
            .filter(|(_, b)| !b["properties"]["num_id"].is_null())
            .map(|(i, _)| i)
            .collect();
        assert_eq!(
            stamps,
            vec![1],
            "exactly the caret paragraph (the second) carries the list"
        );
        assert_eq!(blocks[1]["properties"]["num_id"], serde_json::json!(4));
    }

    #[test]
    fn the_settings_survive_the_doc_round_trip() {
        let h = three_paras(0);
        apply_list_settings(h, &alpha_start3(567), GEOM.0, GEOM.1, GEOM.2).unwrap();
        let bytes = crate::serialize_document(h).unwrap();
        let h2 = create_document(&bytes, "docx").unwrap();
        let s: serde_json::Value = serde_json::from_str(&get_list_settings(h2).unwrap()).unwrap();
        eprintln!("DBG settings={s}");
        let m: serde_json::Value = serde_json::from_str(&crate::dump_model(h2).unwrap()).unwrap();
        eprintln!("DBG numbering={}", m["numbering"]);
        eprintln!("DBG props={}", m["blocks"][0]["properties"]);
        assert_eq!(
            s["num_fmt"],
            serde_json::json!("lowerLetter"),
            "numbering.xml round trip"
        );
        assert_eq!(s["start"], serde_json::json!(3));
        assert_eq!(s["indent_left"], serde_json::json!(567));
        let pages: serde_json::Value =
            serde_json::from_str(&layout_document(h2, GEOM.0, GEOM.1, GEOM.2).unwrap()).unwrap();
        assert_eq!(
            pages[0]["paragraphs"][0]["listMarker"],
            serde_json::json!("c."),
            "renders the same after reload"
        );
    }
}
