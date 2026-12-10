//! Fields — engine ops of the fields family (`crate::ops`).
//!
//! Scope: `FieldMarker` Begin/Instruction/Separate/End runs (wo-ooxml parses and serializes
//! them) and the typed `DocxField` catalogue. `insert-field` puts a complex field at the caret
//! (Word's field dialog inserts a named field; the cached result — the field name — is what
//! renders until the consumer recalculates). `insert-page-number` puts "Page PAGE of NUMPAGES"
//! into the default header, creating it when the document has none (`body.header` serializes as
//! `word/header1.xml` with the sectPr reference). `insert-caption` lands a caption paragraph
//! after the caret's block — label, `SEQ` field numbered by the table-of-figures engine
//! (`toc::number_captions`), text: "Figure 1: Results". `insert-cross-reference` lands a
//! `REF` field at the caret whose cached result is the target bookmark's text (what renders
//! until a consumer updates it); a name no bookmark carries is refused. Bookmarks are made by
//! `insert-bookmark` (lib.rs, selection-aware) — it existed before this family touched it.
//! Add op NAMES here (and nowhere else). Never edit `lib.rs` — call its `pub(crate)` helpers
//! (`paragraph_at_mut`, `split_run_at`, …) through [`OpCtx`]. `lib.rs` stores the body, clears a
//! consumed selection and re-lays out after you return.
//! Contract: an empty/invalid value is an `Err` whose text does NOT start with the op name;
//! unit tests live in [`fields_tests`] (`#[cfg(test)] mod fields_tests;` in THIS file).
use super::OpCtx;
use crate::{flat_paragraphs, paragraph_at_mut, split_run_at};
use wo_ooxml::model::{
    BookmarkMarker, DocxBlock, DocxBody, DocxField, DocxParagraph, DocxRun, FieldMarker,
    HeaderFooter,
};

/// The op names this family answers through [`super::dispatch`].
pub const OPS: &[&str] = &[
    "insert-field",
    "insert-page-number",
    "insert-cross-reference",
    "insert-caption",
    "insert-date-time",
];

/// The ops that still answer an honest `Err` (no engine behaviour yet) — `ops::mod`'s
/// `stubs_answer_honestly` test exempts exactly these, the family's own tests cover the rest.
pub const STUBS: &[&str] = &[];

/// Apply one op of the family. `value` is the host's string (trimmed by the host, never null).
pub fn apply(op: &str, value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    match op {
        "insert-field" => insert_field(value, ctx),
        "insert-page-number" => insert_page_number(ctx),
        "insert-cross-reference" => insert_cross_reference(value, ctx),
        "insert-caption" => insert_caption(value, ctx),
        "insert-date-time" => insert_date_time(value, ctx),
        _ => Err(format!("unknown op for the fields family: `{op}`")),
    }
}

/// A typed field `instruction` with the cached result `shown` (what renders until updated).
fn make_field(instruction: &str, shown: &str) -> DocxField {
    DocxField {
        cached_result: Some(shown.to_string()),
        complex: true,
        ..DocxField::new(instruction)
    }
}

/// The complex-field runs of `field`: begin / instruction / separate / cached result / end.
/// Marker runs carry no text (field plumbing never leaks into rendered output); only the
/// cached-result run between `separate` and `end` renders.
fn field_runs(field: &DocxField) -> Vec<DocxRun> {
    let mut runs = vec![
        DocxRun {
            field: Some(FieldMarker::Begin {
                dirty: field.dirty,
                locked: field.locked,
            }),
            ..Default::default()
        },
        DocxRun {
            field: Some(FieldMarker::Instruction(field.instruction.clone())),
            ..Default::default()
        },
    ];
    if let Some(result) = &field.cached_result {
        if !result.is_empty() {
            runs.push(DocxRun {
                field: Some(FieldMarker::Separate),
                ..Default::default()
            });
            runs.push(DocxRun {
                text: result.clone(),
                ..Default::default()
            });
        }
    }
    runs.push(DocxRun {
        field: Some(FieldMarker::End),
        ..Default::default()
    });
    runs
}

/// The field name the op carries, normalized the way Word writes instructions: trimmed and
/// uppercased (field names and switches are upper case).
fn field_name(value: &str) -> Result<String, String> {
    let name = value.trim().to_ascii_uppercase();
    if name.is_empty() {
        return Err("type a field name (PAGE, NUMPAGES, DATE …)".into());
    }
    let well_formed = name.chars().next().is_some_and(|c| c.is_alphanumeric())
        && name.chars().all(|c| {
            c.is_alphanumeric() || matches!(c, ' ' | '\\' | '*' | '-' | '@' | '#' | '\'' | '"')
        })
        && name.chars().count() <= 60;
    if !well_formed {
        return Err("a field name is letters and digits, with switches after a backslash (PAGE, NUMPAGES, DATE …)".into());
    }
    Ok(name)
}

/// A complex field for `instruction` at the caret (the field dialog's insert): the runs split
/// the run that holds the caret, like OOXML markers do, and the typed catalogue gains the field.
fn insert_field(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let name = field_name(value)?;
    let instruction = format!(" {name} ");
    let field = make_field(&instruction, &name);
    let flat = flat_paragraphs(ctx.body);
    let Some(path) = flat.get(ctx.cursor.para).copied() else {
        return Err("there is no paragraph at the caret".into());
    };
    let Some(para) = paragraph_at_mut(ctx.body, path) else {
        return Err("there is no paragraph at the caret".into());
    };
    let at = split_run_at(para, ctx.cursor.char_idx, false);
    let runs = field_runs(&field);
    para.runs.splice(at..at, runs);
    para.fields.push(field);
    Ok(())
}

/// OO's Date & time format list, English (US) — `Asc.c_oAscDateTimeFormat[0x0409]` in the
/// documenteditor's sdk (the DateTimeDialog's picker renders these for every language it
/// cannot localize; the WO dialog offers exactly this list, so what the picker shows is what
/// the engine honours). Date pictures carry `d`/`y`; time pictures do not — that is also how
/// the field kind (` DATE ` vs ` TIME `) is picked.
pub const DATE_TIME_FORMATS: &[&str] = &[
    "M/d/yyyy",
    "dddd, MMMM d, yyyy",
    "MMMM d, yyyy",
    "M/d/yy",
    "yyyy-MM-dd",
    "d-MMM-yy",
    "M.d.yyyy",
    "MMM. d, yy",
    "d MMMM yyyy",
    "MMMM yy",
    "MMM-yy",
    "M/d/yyyy h:mm AM/PM",
    "M/d/yyyy h:mm:ss AM/PM",
    "h:mm AM/PM",
    "h:mm:ss AM/PM",
    "HH:mm",
    "HH:mm:ss",
];

/// `insert-date-time`: the Date & time dialog's FIELD at the caret (R-DATETIME). `value` is
/// the dialog's JSON `{format?, updateAutomatically?}` — `format` is one of
/// [`DATE_TIME_FORMATS`] (OO's own picker list; anything else is an honest Err, the engine
/// never guesses a picture), `updateAutomatically` is OO's "Update automatically" — Word's
/// `w:dirty="true"`, the flag that tells a consumer to recalculate the field when the
/// document is opened. The op emits ` DATE \@ "<format>" ` (or ` TIME \@ … ` for the
/// time-only pictures, which carry no `d`/`y`) whose CACHED RESULT is the current date/time
/// formatted in that picture — what renders until a consumer updates the field.
fn insert_date_time(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let (format, update) = date_time_spec(value)?;
    let instruction = format!(" {} \\@ \"{}\" ", date_time_field_name(&format), format);
    let cached = format_date_time_now(format)?;
    let mut field = make_field(&instruction, &cached);
    field.dirty = update;
    // `field_runs` (not toc's `FieldResult::runs_of`, which pins the Begin marker clean) so
    // the serialized `w:fldChar` carries the dirty flag the model stores.
    super::toc::insert_field_runs_at_caret(ctx, field.clone(), field_runs(&field), false)
}

/// The dialog's JSON (`{format?, updateAutomatically?}`) — `(format, update)`. A bare format
/// string is accepted too (`insert-date-time "d MMMM yyyy"`), an unknown picture is refused.
fn date_time_spec(value: &str) -> Result<(&'static str, bool), String> {
    let value = value.trim();
    if value.is_empty() {
        return Ok((DATE_TIME_FORMATS[0], false));
    }
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(value) {
        if let Some(obj) = v.as_object() {
            let format = match obj.get("format") {
                Some(serde_json::Value::String(s)) => date_time_format(s)?,
                None | Some(serde_json::Value::Null) => DATE_TIME_FORMATS[0],
                Some(other) => {
                    return Err(format!(
                        "the date/time format must be a string, got {other}"
                    ))
                }
            };
            let update = match obj.get("updateAutomatically") {
                Some(serde_json::Value::Bool(b)) => *b,
                None | Some(serde_json::Value::Null) => false,
                Some(other) => {
                    return Err(format!(
                        "updateAutomatically must be a boolean, got {other}"
                    ))
                }
            };
            return Ok((format, update));
        }
        return Err("the date/time value must be a JSON object ({format, updateAutomatically})"
            .into());
    }
    // Not JSON: a bare format picture (the panel's plain-string form).
    Ok((date_time_format(value)?, false))
}

/// A picture of [`DATE_TIME_FORMATS`] — the engine never invents a format it cannot format.
fn date_time_format(format: &str) -> Result<&'static str, String> {
    DATE_TIME_FORMATS
        .iter()
        .find(|f| **f == format)
        .copied()
        .ok_or_else(|| {
            format!(
                "unknown date/time format `{format}` — pick one of the Date & time dialog's formats"
            )
        })
}

/// ` DATE ` for the date pictures (they carry a `d` or a `y`), ` TIME ` for the time-only
/// ones — Word's own split. The dialog's OK status names the field it inserted.
pub fn date_time_field_name(format: &str) -> &'static str {
    if format.chars().any(|c| c == 'd' || c == 'D' || c == 'y' || c == 'Y') {
        "DATE"
    } else {
        "TIME"
    }
}

/// Now, formatted in `format` — the field's cached result. The engine-side twin of the
/// dialog's examples (same clock, same picture rules).
pub fn format_date_time_now(format: &str) -> Result<String, String> {
    Ok(format_date_time(date_time_format(format)?, &now_parts()))
}

/// The clock the cached result formats. Under wasm the JS clock's LOCAL accessors (the
/// browser's timezone — what the user sees in the dialog); on the host the system clock in
/// UTC (deterministic for the tests). Mirror of `comments::now_iso`'s split.
fn now_parts() -> DateTimeParts {
    #[cfg(target_arch = "wasm32")]
    {
        let d = js_sys::Date::new_0();
        DateTimeParts {
            year: d.get_full_year() as i32,
            month: d.get_month() + 1,
            day: d.get_date(),
            weekday0: d.get_day(),
            hour: d.get_hours(),
            minute: d.get_minutes(),
            second: d.get_seconds(),
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        epoch_to_parts(secs)
    }
}

/// Local wall-clock parts (month 1-based, `weekday0` = Sunday).
pub struct DateTimeParts {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub weekday0: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

/// Epoch seconds → UTC civil parts — the host twin of the JS clock (the civil-from-days
/// algorithm `comments::epoch_to_iso` uses; 1970-01-01 was a Thursday).
fn epoch_to_parts(secs: i64) -> DateTimeParts {
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = era * 400 + yoe + i64::from(month <= 2);
    DateTimeParts {
        year: year as i32,
        month: month as u32,
        day: day as u32,
        weekday0: (days + 4).rem_euclid(7) as u32,
        hour: (rem / 3600) as u32,
        minute: (rem % 3600 / 60) as u32,
        second: (rem % 60) as u32,
    }
}

/// The month and weekday names OO's pictures spell (`c_oAscDateTimeFormat` is the English
/// list, the picker localizes by language — WO offers the English one).
const DT_MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const DT_WEEKDAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// Format `p` in the OO picture `format` — the tokens the [`DATE_TIME_FORMATS`] list uses:
/// `dddd`/`ddd` (weekday), `MMMM`/`MMM`/`MM`/`M` (month), `yyyy`/`yy` (year), `d`/`dd`
/// (day), `hh`/`h` (12-hour), `HH`/`H` (24-hour), `mm`/`m` (minute), `ss`/`s` (second) and
/// the `AM/PM` marker. Everything else is literal (the pictures are ASCII).
fn format_date_time(format: &str, p: &DateTimeParts) -> String {
    let mut out = String::new();
    let b = format.as_bytes();
    let mut i = 0;
    // A padded numeric token: push the text, advance past the picture token.
    macro_rules! lit {
        ($n:expr, $text:expr) => {{
            out.push_str(&$text);
            i += $n;
        }};
    }
    while i < b.len() {
        let s = &format[i..];
        if s.starts_with("dddd") {
            out.push_str(weekday_name(p.weekday0));
            i += 4;
        } else if s.starts_with("ddd") {
            out.push_str(&weekday_name(p.weekday0)[..3]);
            i += 3;
        } else if s.starts_with("MMMM") {
            out.push_str(month_name(p.month));
            i += 4;
        } else if s.starts_with("MMM") {
            out.push_str(&month_name(p.month)[..3]);
            i += 3;
        } else if s.starts_with("MM") {
            lit!(2, format!("{:02}", p.month));
        } else if b[i] == b'M' {
            lit!(1, p.month.to_string());
        } else if s.starts_with("yyyy") {
            lit!(4, format!("{:04}", p.year));
        } else if s.starts_with("yy") {
            lit!(2, format!("{:02}", p.year.rem_euclid(100)));
        } else if s.starts_with("dd") {
            lit!(2, format!("{:02}", p.day));
        } else if b[i] == b'd' {
            lit!(1, p.day.to_string());
        } else if s.starts_with("hh") {
            lit!(2, format!("{:02}", hour12(p.hour)));
        } else if b[i] == b'h' {
            lit!(1, hour12(p.hour).to_string());
        } else if s.starts_with("HH") {
            lit!(2, format!("{:02}", p.hour));
        } else if b[i] == b'H' {
            lit!(1, p.hour.to_string());
        } else if s.starts_with("mm") {
            lit!(2, format!("{:02}", p.minute));
        } else if b[i] == b'm' {
            lit!(1, p.minute.to_string());
        } else if s.starts_with("ss") {
            lit!(2, format!("{:02}", p.second));
        } else if b[i] == b's' {
            lit!(1, p.second.to_string());
        } else if s.starts_with("AM/PM") {
            out.push_str(if p.hour >= 12 { "PM" } else { "AM" });
            i += 5;
        } else {
            out.push(b[i] as char);
            i += 1;
        }
    }
    out
}

/// The weekday's name for a 0-based Sunday index.
fn weekday_name(weekday0: u32) -> &'static str {
    DT_WEEKDAYS
        .get(weekday0 as usize)
        .copied()
        .unwrap_or("Unknown")
}

/// The month's name for a 1-based month.
fn month_name(month: u32) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "Unknown",
    }
}

/// The 12-hour clock: 0 → 12 AM, 13 → 1 PM.
fn hour12(hour: u32) -> u32 {
    let h = hour % 12;
    if h == 0 {
        12
    } else {
        h
    }
}

/// `Page <PAGE> of <NUMPAGES>` in the default header, creating it when the document has none —
/// the React insertPageNumber visible contract (`Page 1 of 1`), in complex-field form.
fn insert_page_number(ctx: &mut OpCtx) -> Result<(), String> {
    let page = make_field(" PAGE ", "1");
    let pages = make_field(" NUMPAGES ", "1");
    let mut runs = vec![DocxRun {
        text: "Page ".into(),
        ..Default::default()
    }];
    runs.extend(field_runs(&page));
    runs.push(DocxRun {
        text: " of ".into(),
        ..Default::default()
    });
    runs.extend(field_runs(&pages));
    ctx.body
        .header
        .get_or_insert_with(HeaderFooter::new)
        .blocks
        .push(DocxBlock::Paragraph(DocxParagraph {
            runs,
            fields: vec![page, pages],
            ..Default::default()
        }));
    Ok(())
}

/// A caption: a new paragraph after the caret's block — the label, a `SEQ <label>` field
/// whose cached result is the caption's number, a separator and the text — exactly Word's
/// own caption line ("Figure 1: Results"). `value` is the panel's plain string
/// `<label>: <text>` / `<text>` (label defaults to `Figure`), or the caption dialog's JSON
/// `{label?, text?, numbering?, includeChapter?, chapterStyle?, separator?, excludeLabel?}`:
/// `numbering` is the SEQ ` \* ` format (ARABIC / alphabetic / ALPHABETIC / roman / ROMAN,
/// default ARABIC), `separator` is the text between the number and the caption text
/// (default `": "`), `excludeLabel` drops the visible label run, and `includeChapter` +
/// `chapterStyle` compose Word's chapter-numbered ` SEQ <label> \r <n> \* <fmt> ` form —
/// `n` is the 1-based position of the caret's block among the document's `chapterStyle`
/// paragraphs, and a style that resolves to nothing is an honest Err rather than a field
/// that renders nothing. The number is computed by the table-of-figures engine
/// (`toc::number_captions`), so every earlier caption of the same label stays numbered.
fn insert_caption(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    let value = value.trim();
    // The dialog's structured form — taken ONLY when the whole value is a JSON object, so a
    // plain caption text that happens to start with `{` stays text (the panel's string form
    // keeps working byte-for-byte).
    let spec = parse_caption_spec(value);
    let (label, text, instruction, separator, exclude_label) = match &spec {
        Some(spec) => {
            let label = spec.label.as_deref().unwrap_or("Figure").trim();
            if label.is_empty() {
                return Err("the caption label must not be empty".into());
            }
            let text = spec.text.as_deref().unwrap_or_default().trim();
            if text.is_empty() {
                return Err("type the caption text (or \"Table: the text\" for another label)"
                    .into());
            }
            let fmt = spec.numbering.as_deref().unwrap_or("ARABIC");
            if !matches!(
                fmt,
                "ARABIC" | "alphabetic" | "ALPHABETIC" | "roman" | "ROMAN"
            ) {
                return Err(format!(
                    "`{fmt}` is not a caption numbering (ARABIC, alphabetic, ALPHABETIC, roman, ROMAN)"
                ));
            }
            // The chapter-numbered form: ` SEQ <label> \r <n> \* <fmt> ` — n counts the
            // document's `chapterStyle` paragraphs up to (and including) the caret's block.
            let instruction = if spec.include_chapter.unwrap_or(false) {
                let style = spec.chapter_style.as_deref().unwrap_or_default().trim();
                if style.is_empty() {
                    return Err(
                        "pick the chapter style to number by (\"Chapter starts with style\")"
                            .into(),
                    );
                }
                let block = ctx.cursor.para.min(ctx.body.blocks.len().saturating_sub(1));
                let n = chapter_number(ctx.body, block, style);
                match n {
                    Some(n) => format!(" SEQ {label} \\r {n} \\* {fmt} "),
                    None => {
                        return Err(format!(
                            "cannot resolve the chapter number — no `{style}` paragraph at or above the caret"
                        ))
                    }
                }
            } else {
                format!(" SEQ {label} \\* {fmt} ")
            };
            (
                label.to_string(),
                text.to_string(),
                instruction,
                spec.separator
                    .clone()
                    .unwrap_or_else(|| DEFAULT_CAPTION_SEPARATOR.into()),
                spec.exclude_label.unwrap_or(false),
            )
        }
        // The panel's plain `Label: text` / `text` string — today's shape, untouched.
        None => {
            let (label, text) = match value.split_once(':') {
                // "Table: Prices" — a label (one word) before the colon; the rest is the text.
                Some((l, t))
                    if !l.is_empty() && !l.contains(char::is_whitespace) && !t.trim().is_empty() =>
                {
                    (l, t.trim())
                }
                // "Note: a thing: with colons" is text that happens to contain a colon — all of it is the text.
                Some(_) => ("Figure", value),
                _ if !value.is_empty() => ("Figure", value),
                _ => {
                    return Err(
                        "type the caption text (or \"Table: the text\" for another label)".into()
                    )
                }
            };
            (
                label.to_string(),
                text.to_string(),
                format!(" SEQ {label} \\* ARABIC "),
                DEFAULT_CAPTION_SEPARATOR.into(),
                false,
            )
        }
    };
    let block = ctx.cursor.para.min(ctx.body.blocks.len().saturating_sub(1));
    let field = make_field(&instruction, "");
    let mut runs = Vec::new();
    if !exclude_label {
        runs.push(DocxRun {
            text: format!("{label} "),
            ..Default::default()
        });
    }
    runs.extend(field_runs(&field));
    runs.push(DocxRun {
        text: format!("{separator}{text}"),
        ..Default::default()
    });
    ctx.body.blocks.insert(
        block + 1,
        DocxBlock::Paragraph(DocxParagraph {
            runs,
            fields: vec![field],
            ..Default::default()
        }),
    );
    super::toc::number_captions(ctx.body, &label);
    Ok(())
}

/// The text between a caption's number and its text — today's plain-path shape, the dialog's
/// prefill and the JSON default (Word's own "Figure 1: Results" colon).
const DEFAULT_CAPTION_SEPARATOR: &str = ": ";

/// The caption dialog's structured value, when `value` IS one: a JSON object carrying any of
/// `label` / `text` / `numbering` / `includeChapter` / `chapterStyle` / `separator` /
/// `excludeLabel` (unknown keys ignored). Anything else — including a plain string that
/// merely starts with `{` — is `None` and the plain parse takes it.
fn parse_caption_spec(value: &str) -> Option<CaptionSpec> {
    let v: serde_json::Value = serde_json::from_str(value).ok()?;
    let o = v.as_object()?;
    let str_of = |k: &str| o.get(k).and_then(|x| x.as_str()).map(Into::into);
    Some(CaptionSpec {
        label: str_of("label"),
        text: str_of("text"),
        numbering: str_of("numbering"),
        include_chapter: o.get("includeChapter").and_then(|x| x.as_bool()),
        chapter_style: str_of("chapterStyle"),
        separator: str_of("separator"),
        exclude_label: o.get("excludeLabel").and_then(|x| x.as_bool()),
    })
}

/// The caption dialog's fields (see [`parse_caption_spec`] for the wire keys).
struct CaptionSpec {
    label: Option<String>,
    text: Option<String>,
    numbering: Option<String>,
    include_chapter: Option<bool>,
    chapter_style: Option<String>,
    separator: Option<String>,
    exclude_label: Option<bool>,
}

/// Word's chapter number for a caption inserted at `block`: the 1-based count of the
/// document's `style` paragraphs up to and including that block. `None` when the style
/// resolves to nothing — a ` \r ` of 0 would render a caption numbered 0.
fn chapter_number(body: &DocxBody, block: usize, style: &str) -> Option<usize> {
    let mut n = 0usize;
    for (bi, b) in body.blocks.iter().enumerate() {
        if bi > block {
            break;
        }
        let DocxBlock::Paragraph(p) = b else { continue };
        if p.style_id
            .as_deref()
            .is_some_and(|s| s.eq_ignore_ascii_case(style))
        {
            n += 1;
        }
    }
    (n > 0).then_some(n)
}

/// A cross-reference to a bookmark: a `REF <bookmark>` field at the caret whose cached
/// result is the bookmark's text (what renders until a consumer updates it). `value` is the
/// bookmark's name — or, since the cross-reference dialog (R-CROSSREF), that dialog's JSON
/// `{target, referenceTo, asLink, includeAboveBelow, separateNumbers}`: `referenceTo` picks
/// what the field resolves to — bookmark text (` REF `), the target's paragraph number
/// (` \n `, or ` \w ` full context with `separateNumbers` — a numbered item is the ` \w `
/// form) or a heading, matched by its text and outline level as ` STYLEREF "Heading N" `;
/// `asLink` adds ` \h ` and `includeAboveBelow` ` \p `, whose cached result becomes Word's
/// above/below wording (computable from the bookmark's block against the caret's). The plain
/// name keeps working and means `{"target": name, "asLink": true}` — today's shape. Blank is
/// refused, and so is a name no bookmark in this document carries — a reference to nothing
/// would render nothing and pretend to work. Bookmarks are made by `insert-bookmark`
/// (lib.rs, selection-aware); this reads what it writes.
fn insert_cross_reference(value: &str, ctx: &mut OpCtx) -> Result<(), String> {
    if let Some(spec) = parse_cross_reference_spec(value) {
        return cross_reference(&spec, ctx);
    }
    // The panel's plain bookmark-name string — today's shape, which pre-links (` \h `) the
    // way the dialog's checkbox defaults on.
    cross_reference(
        &CrossRefSpec {
            target: Some(value.to_string()),
            as_link: Some(true),
            ..CrossRefSpec::default()
        },
        ctx,
    )
}

/// The cross-reference dialog's structured value (see [`insert_cross_reference`]).
struct CrossRefSpec {
    target: Option<String>,
    reference_to: Option<String>,
    as_link: Option<bool>,
    include_above_below: Option<bool>,
    separate_numbers: Option<bool>,
}

impl Default for CrossRefSpec {
    fn default() -> Self {
        Self {
            target: None,
            reference_to: None,
            as_link: None,
            include_above_below: None,
            separate_numbers: None,
        }
    }
}

/// The dialog JSON, when `value` IS one: a JSON object carrying any of `target` /
/// `referenceTo` / `asLink` / `includeAboveBelow` / `separateNumbers` (unknown keys ignored).
/// Anything else — including a plain name that merely starts with `{` — is `None` and the
/// plain parse takes it.
fn parse_cross_reference_spec(value: &str) -> Option<CrossRefSpec> {
    let v: serde_json::Value = serde_json::from_str(value).ok()?;
    let o = v.as_object()?;
    let str_of = |k: &str| o.get(k).and_then(|x| x.as_str()).map(Into::into);
    Some(CrossRefSpec {
        target: str_of("target"),
        reference_to: str_of("referenceTo"),
        as_link: o.get("asLink").and_then(|x| x.as_bool()),
        include_above_below: o.get("includeAboveBelow").and_then(|x| x.as_bool()),
        separate_numbers: o.get("separateNumbers").and_then(|x| x.as_bool()),
    })
}

/// Resolve and land one cross-reference (the JSON body; the plain string funnels here).
fn cross_reference(spec: &CrossRefSpec, ctx: &mut OpCtx) -> Result<(), String> {
    let target = spec.target.as_deref().unwrap_or("").trim();
    if target.is_empty() {
        return Err("name the bookmark to reference (Insert > Bookmark creates one)".into());
    }
    let as_link = spec.as_link.unwrap_or(false);
    let above_below = spec.include_above_below.unwrap_or(false);
    let separate = spec.separate_numbers.unwrap_or(false);

    // A heading resolves by its text: ` STYLEREF "Heading <level>" ` picks the level's
    // nearest paragraph up wherever it sits, no bookmark needed. A bookmark that happens to
    // share the heading's name never enters this arm — the heading is the target here.
    if spec.reference_to.as_deref().map(str::trim) == Some("heading") {
        if above_below {
            return Err(
                "the STYLEREF field has no above/below switch — leave \"Include above/below\" off"
                    .into(),
            );
        }
        if separate {
            return Err(
                "separate numbers needs a paragraph-number reference, not a heading".into(),
            );
        }
        for block in ctx.body.blocks.iter() {
            let DocxBlock::Paragraph(p) = block else {
                continue;
            };
            let Some(level) = p.properties.outline_level else {
                continue;
            };
            let text = p.runs.iter().map(|r| r.text.as_str()).collect::<String>();
            if text.trim() != target {
                continue;
            }
            let mut instruction = format!(" STYLEREF \"Heading {level}\" ");
            if as_link {
                instruction.push_str("\\h ");
            }
            let shown = text.trim().to_string();
            let field = make_field(&instruction, &shown);
            return super::toc::insert_field_at_caret(
                ctx,
                field,
                super::toc::FieldResult::Text(&shown),
                false,
            );
        }
        return Err(format!(
            "no heading `{target}` in this document — the Heading buttons set the outline levels"
        ));
    }

    // The REF family: `referenceTo` picks the number switches of Word's field syntax
    // (` \n ` bare paragraph number, ` \w ` full context — what `separateNumbers` asks for).
    let number_switch = match spec.reference_to.as_deref().map(str::trim) {
        None | Some("bookmark text") => None,
        Some("paragraph number") => Some(if separate { "\\w" } else { "\\n" }),
        Some("numbered item") => Some("\\w"),
        Some(other) => {
            return Err(format!(
                "unknown referenceTo `{other}` — bookmark text, numbered item, paragraph number or heading"
            ))
        }
    };
    if separate && number_switch.is_none() {
        return Err(
            "`separateNumbers` needs a paragraph-number reference — it is the ` \\w ` switch of a REF"
                .into(),
        );
    }
    let Some((block, shown)) = bookmark_text_at(ctx.body, target) else {
        return Err(format!(
            "no bookmark named `{target}` in this document — Insert > Bookmark creates one"
        ));
    };
    let mut instruction = format!(" REF {target} ");
    if above_below {
        instruction.push_str("\\p ");
    }
    if let Some(sw) = number_switch {
        instruction.push_str(sw);
        instruction.push(' ');
    }
    if as_link {
        instruction.push_str("\\h ");
    }
    // Word's ` \p ` renders the target's position as the word "above" or "below" — where the
    // bookmark sits against the caret's block decides it, so the cached result says which
    // until a consumer updates the field. Any other form caches the bookmark's text.
    let cached = if above_below && block > ctx.cursor.para {
        "below".to_string()
    } else if above_below {
        "above".to_string()
    } else {
        shown.clone()
    };
    let field = make_field(&instruction, &cached);
    super::toc::insert_field_at_caret(ctx, field, super::toc::FieldResult::Text(&cached), false)
}

/// The text between a bookmark's Start and End markers (runs in flow order), or `None` when
/// no bookmark of that name exists. Reads the model the parser fills
/// (`collect_bookmarks`) and `insert-bookmark` writes.
fn bookmark_text(body: &DocxBody, name: &str) -> Option<String> {
    bookmark_text_at(body, name).map(|(_, text)| text)
}

/// [`bookmark_text`] with the Start marker's block index — the ` \p ` switch's above/below
/// compares it against the caret's block. An unclosed bookmark still yields what it wraps.
fn bookmark_text_at(body: &DocxBody, name: &str) -> Option<(usize, String)> {
    let mut started: Option<usize> = None;
    let mut text = String::new();
    for (bi, block) in body.blocks.iter().enumerate() {
        let DocxBlock::Paragraph(para) = block else {
            continue;
        };
        for run in &para.runs {
            match &run.bookmark {
                Some(BookmarkMarker::Start(b)) if b.name.as_deref() == Some(name) => {
                    started = Some(bi)
                }
                Some(BookmarkMarker::End(_)) if started.is_some() => {
                    return Some((started.unwrap_or_default(), text))
                }
                _ => {}
            }
            if started.is_some() {
                text.push_str(&run.text);
            }
        }
    }
    started.map(|bi| (bi, text))
}

#[cfg(test)]
mod fields_tests {
    //! Unit tests of the fields family engine ops.

    use super::*;
    use crate::CursorPos;
    use wo_ooxml::model::{DocxBody, OoxmlDocument, OoxmlFormat};
    use wo_ooxml::serializer::OoxmlSerializer;

    /// A body with one paragraph carrying `text`, the op context's caret at `char_idx`.
    fn ctx_with(text: &'static str, char_idx: usize) -> OpCtx<'static> {
        OpCtx {
            doc_handle: u32::MAX,
            body: Box::leak(Box::new(DocxBody {
                blocks: vec![DocxBlock::Paragraph(DocxParagraph {
                    runs: vec![DocxRun {
                        text: text.into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                })],
                ..Default::default()
            })),
            cursor: CursorPos {
                para: 0,
                char_idx,
                ..Default::default()
            },
            ranged: None,
        }
    }

    /// The first block as a paragraph.
    fn para(body: &DocxBody) -> &DocxParagraph {
        match &body.blocks[0] {
            DocxBlock::Paragraph(p) => p,
            _ => panic!("first block is a paragraph"),
        }
    }

    /// The docx bytes of `body`, unzipped: (word/document.xml, word/header1.xml or None).
    /// What the painter draws: every laid-out line's text, in flow order — the honest "does
    /// the user see it" check (only a field's cached result renders, plumbing never does).
    fn rendered(body: &DocxBody) -> String {
        crate::LayoutEngine::new()
            .layout_document(body, "A4", "portrait", 72.0)
            .iter()
            .flat_map(|p| {
                p.paragraphs.iter().flat_map(|para| {
                    para.lines
                        .iter()
                        .map(|l| l.chars.iter().map(|c| c.ch).collect::<String>())
                })
            })
            .collect::<Vec<_>>()
            .join(" | ")
    }

    fn serialized(body: &DocxBody) -> (String, Option<String>) {
        let doc = OoxmlDocument {
            format: OoxmlFormat::Docx,
            version: "1.0".into(),
            content_types: Vec::new(),
            main_part: None,
            shared_strings: Vec::new(),
            part_count: 0,
            core_properties: Default::default(),
            relationships: Vec::new(),
            docx_body: Some(body.clone()),
            xlsx_workbook: None,
        };
        let bytes = OoxmlSerializer::new().serialize(&doc).expect("serialize");
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip");
        let mut read = |name: &str| -> Option<String> {
            zip.by_name(name).ok().map(|mut f| {
                use std::io::Read;
                let mut s = String::new();
                f.read_to_string(&mut s).expect("utf-8");
                s
            })
        };
        (
            read("word/document.xml").expect("document.xml"),
            read("word/header1.xml"),
        )
    }

    #[test]
    fn a_blank_name_is_refused() {
        let mut ctx = ctx_with("abc", 3);
        let e = apply("insert-field", "   ", &mut ctx).expect_err("blank is refused");
        assert!(e.contains("type a field name"), "{e}");
        assert!(!e.starts_with("insert-field"), "{e}");
    }

    #[test]
    fn a_bad_name_is_refused() {
        let mut ctx = ctx_with("abc", 3);
        let e = apply("insert-field", "PA=GE", &mut ctx).expect_err("punctuation is refused");
        assert!(e.contains("field name"), "{e}");
        assert!(para(ctx.body).fields.is_empty(), "nothing landed");
        let mut ctx = ctx_with("abc", 3);
        let e = apply("insert-field", &"P".repeat(61), &mut ctx).expect_err("60 chars max");
        assert!(e.contains("field name"), "{e}");
    }

    #[test]
    fn the_field_lands_at_the_caret() {
        let mut ctx = ctx_with("abc", 3);
        apply("insert-field", " numpages ", &mut ctx).expect("insert");
        let p = para(ctx.body);
        // Runs: "abc" split at the caret, then begin / instruction / separate / result / end.
        let texts: Vec<&str> = p.runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, vec!["abc", "", "", "", "NUMPAGES", ""], "{texts:?}");
        let markers: Vec<&FieldMarker> = p.runs[1..]
            .iter()
            .filter_map(|r| r.field.as_ref())
            .collect();
        assert_eq!(
            markers,
            vec![
                &FieldMarker::Begin {
                    dirty: false,
                    locked: false
                },
                &FieldMarker::Instruction(" NUMPAGES ".into()),
                &FieldMarker::Separate,
                &FieldMarker::End,
            ],
            "{markers:?}"
        );
        // The typed catalogue knows the field (kind from the instruction's first token).
        assert_eq!(p.fields.len(), 1);
        assert_eq!(p.fields[0].instruction, " NUMPAGES ");
        assert_eq!(p.fields[0].kind, wo_ooxml::model::FieldKind::NumPages);
        assert_eq!(p.fields[0].cached_result.as_deref(), Some("NUMPAGES"));
        assert!(p.fields[0].complex);
    }

    #[test]
    fn the_field_serializes_as_the_complex_form() {
        let mut ctx = ctx_with("abc", 0);
        apply("insert-field", "PAGE", &mut ctx).expect("insert");
        // Marker runs serialize verbatim; the typed catalogue is skipped (already materialized).
        let (xml, _) = serialized(ctx.body);
        assert!(
            xml.contains("<w:fldChar w:fldCharType=\"begin\"/>"),
            "{xml}"
        );
        assert!(
            xml.contains("<w:instrText xml:space=\"preserve\"> PAGE </w:instrText>"),
            "{xml}"
        );
        assert!(
            xml.contains("<w:fldChar w:fldCharType=\"separate\"/>"),
            "{xml}"
        );
        assert!(
            xml.contains("<w:t xml:space=\"preserve\">PAGE</w:t>"),
            "{xml}"
        );
        assert!(xml.contains("<w:fldChar w:fldCharType=\"end\"/>"), "{xml}");
        assert_eq!(
            xml.matches("w:fldChar ").count(),
            3,
            "one field only: {xml}"
        );
    }

    #[test]
    fn page_number_lands_in_a_header() {
        let mut ctx = ctx_with("abc", 0);
        apply("insert-page-number", "", &mut ctx).expect("insert");
        let header = ctx.body.header.as_ref().expect("the header is created");
        assert_eq!(header.blocks.len(), 1);
        let DocxBlock::Paragraph(p) = &header.blocks[0] else {
            panic!("a header paragraph");
        };
        let texts: String = p.runs.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, "Page 1 of 1", "{texts:?}");
        assert_eq!(p.fields.len(), 2, "PAGE and NUMPAGES");
        assert_eq!(p.fields[0].instruction, " PAGE ");
        assert_eq!(p.fields[0].kind, wo_ooxml::model::FieldKind::Page);
        assert_eq!(p.fields[0].cached_result.as_deref(), Some("1"));
        assert_eq!(p.fields[1].instruction, " NUMPAGES ");
        // The body is untouched.
        assert_eq!(para(ctx.body).runs[0].text, "abc");
        // The header survives serialization as word/header1.xml with the PAGE field and the
        // sectPr reference that names it.
        let (doc_xml, header_xml) = serialized(ctx.body);
        let hdr = header_xml.expect("word/header1.xml written");
        assert!(hdr.contains("instrText"), "{hdr}");
        assert!(hdr.contains(" PAGE "), "{hdr}");
        assert!(
            doc_xml.contains("<w:headerReference w:type=\"default\" r:id=\"rIdHdr\"/>"),
            "{doc_xml}"
        );
    }

    #[test]
    fn a_second_page_number_appends() {
        let mut ctx = ctx_with("abc", 0);
        apply("insert-page-number", "", &mut ctx).expect("first");
        apply("insert-page-number", "", &mut ctx).expect("second");
        assert_eq!(ctx.body.header.as_ref().unwrap().blocks.len(), 2);
    }

    /// A REF to a name no bookmark carries is refused — honestly, by name — and lands nothing.
    #[test]
    fn a_cross_reference_to_no_bookmark_is_refused() {
        let mut ctx = ctx_with("abc", 3);
        let e =
            apply("insert-cross-reference", "my bookmark", &mut ctx).expect_err("no such bookmark");
        assert!(!e.starts_with("insert-cross-reference"), "{e}");
        assert!(e.contains("no bookmark named `my bookmark`"), "{e}");
        assert!(para(ctx.body).runs.len() == 1, "nothing landed");
        let e = apply("insert-cross-reference", "", &mut ctx).expect_err("blank");
        assert!(e.contains("name the bookmark"), "{e}");
        // The JSON shape refuses exactly the same way — one honest voice.
        let e = apply(
            "insert-cross-reference",
            r#"{"target":"my bookmark"}"#,
            &mut ctx,
        )
        .expect_err("no such bookmark (json)");
        assert!(e.contains("no bookmark named `my bookmark`"), "{e}");
        let e = apply(
            "insert-cross-reference",
            r#"{"target":"  ","asLink":true}"#,
            &mut ctx,
        )
        .expect_err("blank (json)");
        assert!(e.contains("name the bookmark"), "{e}");
    }

    /// The cross-reference dialog's JSON widens the op: `asLink` spells the plain string's
    /// field byte-for-byte, `referenceTo` picks the number switches, and the unknown or
    /// impossible combinations are honest `Err`s naming what is wrong.
    #[test]
    fn the_dialog_json_widens_the_reference() {
        let mut ctx = ctx_with("one two three", 7);
        ctx.ranged = Some(CursorPos {
            char_idx: 4,
            ..ctx.cursor
        });
        crate::insert_bookmark(ctx.body, ctx.ranged, ctx.cursor, "target").expect("bookmark");

        // `{"target": t, "asLink": true}` is the plain string, byte-for-byte.
        apply(
            "insert-cross-reference",
            r#"{"target":"target","asLink":true}"#,
            &mut ctx,
        )
        .expect("asLink");
        let r = para(ctx.body)
            .fields
            .iter()
            .find(|f| f.instruction.starts_with(" REF "))
            .expect("the REF field");
        assert_eq!(r.instruction, " REF target \\h ");
        assert_eq!(r.cached_result.as_deref(), Some("two"));

        // `referenceTo` picks what the field resolves to: the bare paragraph number
        // (` \n `), the same one with separate numbers as Word's full context (` \w `),
        // and a numbered item outright (` \w ` — the numbered item's number is the
        // full-context form). The FIRST REF (the asLink insert above) stays ` \h `.
        for (json, switch) in [
            (
                r#"{"target":"target","referenceTo":"paragraph number"}"#,
                " REF target \\n ",
            ),
            (
                r#"{"target":"target","referenceTo":"paragraph number","separateNumbers":true}"#,
                " REF target \\w ",
            ),
            (
                r#"{"target":"target","referenceTo":"numbered item"}"#,
                " REF target \\w ",
            ),
        ] {
            apply("insert-cross-reference", json, &mut ctx).expect("referenceTo");
            let r = para(ctx.body)
                .fields
                .last()
                .expect("the REF field just inserted");
            assert_eq!(r.instruction, switch, "{json}");
            // The cached result is the bookmark's text until a consumer updates the field —
            // never empty.
            assert_eq!(r.cached_result.as_deref(), Some("two"));
        }
        // The asLink REF from the top is untouched.
        assert_eq!(para(ctx.body).fields[0].instruction, " REF target \\h ");

        // The impossible combinations are honest errors naming the piece that cannot work.
        let e = apply(
            "insert-cross-reference",
            r#"{"target":"target","referenceTo":"page number"}"#,
            &mut ctx,
        )
        .expect_err("unknown referenceTo");
        assert!(e.contains("unknown referenceTo `page number`"), "{e}");
        let e = apply(
            "insert-cross-reference",
            r#"{"target":"target","separateNumbers":true}"#,
            &mut ctx,
        )
        .expect_err("separate without a number form");
        assert!(e.contains("paragraph-number reference"), "{e}");
        // Nothing of that landed beyond the two REF fields above.
        assert_eq!(para(ctx.body).fields.len(), 4);
    }

    /// `includeAboveBelow` is Word's ` \p ` switch: the instruction carries it and the cached
    /// result becomes the word "above" or "below" — decided by where the bookmark sits
    /// against the caret's block.
    #[test]
    fn include_above_below_says_which_way() {
        let mut ctx = ctx_with("first", 0);
        // A plain middle paragraph (the caret's) between a bookmarked "first" ABOVE and a
        // bookmarked "after" BELOW.
        let marked = |id: &str, name: &str, text: &str| {
            DocxBlock::Paragraph(DocxParagraph {
                runs: vec![
                    DocxRun {
                        bookmark: Some(BookmarkMarker::Start(wo_ooxml::model::DocxBookmark {
                            id: id.into(),
                            name: Some(name.into()),
                        })),
                        ..Default::default()
                    },
                    DocxRun {
                        text: text.into(),
                        ..Default::default()
                    },
                    DocxRun {
                        bookmark: Some(BookmarkMarker::End(id.into())),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            })
        };
        ctx.body.blocks = vec![
            marked("2", "early", "first"),
            DocxBlock::Paragraph(DocxParagraph {
                runs: vec![DocxRun {
                    text: "middle".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }),
            marked("1", "later", "after"),
        ];
        ctx.cursor.para = 1;
        // The bookmark BELOW the caret reads "below".
        apply(
            "insert-cross-reference",
            r#"{"target":"later","includeAboveBelow":true}"#,
            &mut ctx,
        )
        .expect("below");
        let DocxBlock::Paragraph(p) = &ctx.body.blocks[1] else {
            panic!("the caret paragraph")
        };
        assert_eq!(p.fields[0].instruction, " REF later \\p ");
        assert_eq!(p.fields[0].cached_result.as_deref(), Some("below"));
        let shown: String = rendered(ctx.body);
        assert!(shown.contains("below"), "{shown}");

        // The bookmark ABOVE the caret reads "above"; `asLink` rides along.
        apply(
            "insert-cross-reference",
            r#"{"target":"early","includeAboveBelow":true,"asLink":true}"#,
            &mut ctx,
        )
        .expect("above");
        let DocxBlock::Paragraph(p) = &ctx.body.blocks[1] else {
            panic!("the caret paragraph")
        };
        assert_eq!(p.fields[1].instruction, " REF early \\p \\h ");
        assert_eq!(p.fields[1].cached_result.as_deref(), Some("above"));
    }

    /// A heading reference resolves the heading by its text and outline level into
    /// ` STYLEREF "Heading <level>" ` — no bookmark involved. A heading the document does
    /// not carry is refused by name; the switches STYLEREF cannot carry are honest errors.
    #[test]
    fn a_heading_reference_is_a_styleref_field() {
        let mut ctx = ctx_with("intro", 5);
        ctx.body.blocks.push(DocxBlock::Paragraph(DocxParagraph {
            runs: vec![DocxRun {
                text: "Related work".into(),
                ..Default::default()
            }],
            properties: wo_ooxml::model::DocxParagraphProperties {
                outline_level: Some(2),
                ..Default::default()
            },
            ..Default::default()
        }));
        apply(
            "insert-cross-reference",
            r#"{"target":"Related work","referenceTo":"heading","asLink":true}"#,
            &mut ctx,
        )
        .expect("styleref");
        let r = para(ctx.body)
            .fields
            .iter()
            .find(|f| f.instruction.starts_with(" STYLEREF "))
            .expect("the STYLEREF field");
        assert_eq!(r.instruction, " STYLEREF \"Heading 2\" \\h ");
        assert_eq!(r.cached_result.as_deref(), Some("Related work"));

        // A heading without the outline level is not a heading: `Heading1` text alone
        // resolves to nothing and the op refuses — the honest voice.
        let e = apply(
            "insert-cross-reference",
            r#"{"target":"intro","referenceTo":"heading"}"#,
            &mut ctx,
        )
        .expect_err("no such heading");
        assert!(e.contains("no heading `intro`"), "{e}");
        // The switches STYLEREF cannot carry are named.
        let e = apply(
            "insert-cross-reference",
            r#"{"target":"Related work","referenceTo":"heading","includeAboveBelow":true}"#,
            &mut ctx,
        )
        .expect_err("above/below on STYLEREF");
        assert!(e.contains("no above/below switch"), "{e}");
        let e = apply(
            "insert-cross-reference",
            r#"{"target":"Related work","referenceTo":"heading","separateNumbers":true}"#,
            &mut ctx,
        )
        .expect_err("separate on STYLEREF");
        assert!(e.contains("paragraph-number reference"), "{e}");
        // Only the STYLEREF landed.
        assert_eq!(para(ctx.body).fields.len(), 1);
    }

    /// insert-bookmark wraps the caret's word in Start/End markers, registers it on the body,
    /// and a cross-reference to it lands a REF field whose cached result is that word — what
    /// renders, and what a consumer updates.
    #[test]
    fn a_bookmark_anchors_a_cross_reference() {
        // The real `insert-bookmark` op (lib.rs) wraps the SELECTION — anchor in `ranged`
        // (char 4) to the cursor (char 7) spans "two"; its markers go through the shared
        // `insert_marker`. A caret alone makes a point bookmark, honestly empty.
        let mut ctx = ctx_with("one two three", 7);
        ctx.ranged = Some(CursorPos {
            char_idx: 4,
            ..ctx.cursor
        });
        crate::insert_bookmark(ctx.body, ctx.ranged, ctx.cursor, "target").expect("bookmark");
        assert_eq!(ctx.body.bookmarks.len(), 1);
        assert_eq!(ctx.body.bookmarks[0].name.as_deref(), Some("target"));
        let xml = serialized(ctx.body).0;
        assert!(
            xml.contains("<w:bookmarkStart") && xml.contains("w:name=\"target\""),
            "{xml}"
        );
        apply("insert-cross-reference", "target", &mut ctx).expect("ref");
        let p = para(ctx.body);
        let r = p
            .fields
            .iter()
            .find(|f| f.instruction.trim_start().starts_with("REF"))
            .expect("a REF field");
        assert_eq!(r.instruction, " REF target \\h ");
        assert_eq!(r.cached_result.as_deref(), Some("two"));
        let rendered: String = rendered(ctx.body);
        assert!(rendered.contains("two"), "{rendered}");
        // A duplicate name is refused; a malformed one too; both without landing anything.
        assert_eq!(ctx.body.bookmarks.len(), 1);
        let e = crate::insert_bookmark(ctx.body, None, ctx.cursor, "target").expect_err("dup");
        assert!(e.contains("already exists"), "{e}");
        let e = crate::insert_bookmark(ctx.body, None, ctx.cursor, "1bad").expect_err("malformed");
        assert!(e.contains("starts with a letter"), "{e}");
        assert_eq!(ctx.body.bookmarks.len(), 1);
    }

    /// A caption is its own paragraph after the caret's block: "Figure " + a SEQ field whose
    /// cached result is the caption's number + ": text". The user's text is kept — a bare SEQ
    /// field that renders only "1" is not a caption.
    #[test]
    fn a_caption_is_a_numbered_paragraph_after_the_caret() {
        let mut ctx = ctx_with("abc", 1);
        apply("insert-caption", "Results", &mut ctx).expect("caption");
        assert_eq!(ctx.body.blocks.len(), 2, "the caret paragraph is untouched");
        let DocxBlock::Paragraph(p) = &ctx.body.blocks[1] else {
            panic!("a paragraph")
        };
        assert_eq!(p.fields.len(), 1);
        assert_eq!(p.fields[0].instruction, " SEQ Figure \\* ARABIC ");
        assert_eq!(p.fields[0].kind, wo_ooxml::model::FieldKind::Seq);
        assert_eq!(p.fields[0].cached_result.as_deref(), Some("1"));
        let shown: String = rendered(ctx.body);
        assert!(shown.contains("Figure 1: Results"), "{shown}");
        // A second caption of the same label is number 2; a different label restarts at 1.
        apply("insert-caption", "More", &mut ctx).expect("caption 2");
        // The caret stays on its paragraph: each new caption lands right after it, so the
        // newest is always blocks[1] and the earlier ones move down.
        let DocxBlock::Paragraph(p2) = &ctx.body.blocks[1] else {
            panic!("a paragraph")
        };
        assert_eq!(
            p2.fields[0].cached_result.as_deref(),
            Some("1"),
            "numbering follows document order: the newest sits above"
        );
        let DocxBlock::Paragraph(p1) = &ctx.body.blocks[2] else {
            panic!("a paragraph")
        };
        assert_eq!(
            p1.fields[0].cached_result.as_deref(),
            Some("2"),
            "the older caption is renumbered"
        );
        apply("insert-caption", "Table: Prices", &mut ctx).expect("table");
        let DocxBlock::Paragraph(p3) = &ctx.body.blocks[1] else {
            panic!("a paragraph")
        };
        assert_eq!(p3.fields[0].instruction, " SEQ Table \\* ARABIC ");
        assert_eq!(
            p3.fields[0].cached_result.as_deref(),
            Some("1"),
            "a new label starts at 1"
        );
        let DocxBlock::Paragraph(p1) = &ctx.body.blocks[3] else {
            panic!("a paragraph")
        };
        assert_eq!(
            p1.fields[0].cached_result.as_deref(),
            Some("2"),
            "Figure numbering is untouched by a Table caption"
        );
        let shown: String = rendered(ctx.body);
        assert!(shown.contains("Table 1: Prices"), "{shown}");
        // Blank is refused, by name; nothing lands.
        let n = ctx.body.blocks.len();
        let e = apply("insert-caption", "   ", &mut ctx).expect_err("blank");
        assert!(!e.starts_with("insert-caption"), "{e}");
        assert!(e.contains("type the caption text"), "{e}");
        assert_eq!(ctx.body.blocks.len(), n);
    }

    /// The caption and the bookmarked REF serialize as the complex form — round-tripped, the
    /// markers in place, the user's text kept.
    #[test]
    fn caption_and_bookmark_serialize() {
        let mut ctx = ctx_with("abc", 1);
        crate::insert_bookmark(ctx.body, None, ctx.cursor, "bm").expect("bookmark");
        apply("insert-caption", "Figure: Overview", &mut ctx).expect("caption");
        let xml = serialized(ctx.body).0;
        assert!(
            xml.contains(
                "<w:instrText xml:space=\"preserve\"> SEQ Figure \\* ARABIC </w:instrText>"
            ),
            "{xml}"
        );
        assert!(xml.contains(": Overview"), "{xml}");
        assert!(
            xml.contains("<w:bookmarkStart") && xml.contains("<w:bookmarkEnd"),
            "{xml}"
        );
        assert_eq!(xml.matches("w:fldChar ").count(), 3, "one field: {xml}");
    }

    /// The caption dialog's structured JSON: label / text / numbering / separator /
    /// excludeLabel compose the same caption paragraph the panel's plain string does, with
    /// the ` \* ` format the dialog picked, the chosen separator and no label run when the
    /// label is excluded. The plain path's tests above are the regression baseline.
    #[test]
    fn a_json_caption_carries_the_dialog_spec() {
        let mut ctx = ctx_with("abc", 1);
        apply(
            "insert-caption",
            r#"{"label":"Table","text":"Prices"}"#,
            &mut ctx,
        )
        .expect("caption");
        let DocxBlock::Paragraph(p) = &ctx.body.blocks[1] else {
            panic!("a paragraph")
        };
        assert_eq!(p.fields[0].instruction, " SEQ Table \\* ARABIC ");
        assert_eq!(p.fields[0].cached_result.as_deref(), Some("1"));
        let shown: String = rendered(ctx.body);
        assert!(shown.contains("Table 1: Prices"), "{shown}");

        // numbering → the ` \* ` switch, and number_captions spells it: the newest roman
        // caption is "i" (document order), the earlier ARABIC one renumbers to "2".
        apply(
            "insert-caption",
            r#"{"text":"Prices","numbering":"roman"}"#,
            &mut ctx,
        )
        .expect("roman");
        let DocxBlock::Paragraph(p) = &ctx.body.blocks[1] else {
            panic!("a paragraph")
        };
        assert_eq!(p.fields[0].instruction, " SEQ Figure \\* roman ");
        assert_eq!(
            p.fields[0].cached_result.as_deref(),
            Some("i"),
            "the newest caption is number 1, in roman"
        );
        let DocxBlock::Paragraph(p) = &ctx.body.blocks[2] else {
            panic!("a paragraph")
        };
        assert_eq!(
            p.fields[0].cached_result.as_deref(),
            Some("1"),
            "another label's numbering is untouched (Figure ≠ Table)"
        );
        let shown: String = rendered(ctx.body);
        assert!(shown.contains("Figure i: Prices"), "{shown}");

        // The separator is the text between the number and the text (verbatim); an
        // excluded label leaves no "Table " run behind.
        apply(
            "insert-caption",
            r#"{"label":"Table","text":"Costs","numbering":"ROMAN","separator":". ","excludeLabel":true}"#,
            &mut ctx,
        )
        .expect("excluded");
        let DocxBlock::Paragraph(p) = &ctx.body.blocks[1] else {
            panic!("a paragraph")
        };
        assert_eq!(p.fields[0].instruction, " SEQ Table \\* ROMAN ");
        assert_eq!(p.fields[0].cached_result.as_deref(), Some("I"));
        let texts: Vec<&str> = p.runs.iter().map(|r| r.text.as_str()).collect();
        assert!(
            !texts.iter().any(|t| t.starts_with("Table ")),
            "no label run: {texts:?}"
        );
        assert!(texts.contains(&". Costs"), "{texts:?}");
        // The older caption OF THE SAME LABEL renumbers up: document order wins.
        let DocxBlock::Paragraph(p) = &ctx.body.blocks[3] else {
            panic!("a paragraph")
        };
        assert_eq!(
            p.fields[0].cached_result.as_deref(),
            Some("2"),
            "the older Table caption is renumbered"
        );
        let shown: String = rendered(ctx.body);
        assert!(shown.contains("I. Costs"), "{shown}");
    }

    /// A chapter-numbered caption: `includeChapter` + `chapterStyle` compose
    /// ` SEQ <label> \r <n> ` — n is the caret block's 1-based position among the
    /// document's `chapterStyle` paragraphs (style ids case-insensitively). A style that
    /// resolves to nothing is an honest Err — nothing lands.
    #[test]
    fn a_chapter_caption_composes_the_r_switch_from_the_document_styles() {
        let body = Box::leak(Box::new(DocxBody {
            blocks: vec![
                DocxBlock::Paragraph(DocxParagraph {
                    runs: vec![DocxRun {
                        text: "Intro".into(),
                        ..Default::default()
                    }],
                    style_id: Some("Heading1".into()),
                    ..Default::default()
                }),
                DocxBlock::Paragraph(DocxParagraph {
                    runs: vec![DocxRun {
                        text: "abc".into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }),
                DocxBlock::Paragraph(DocxParagraph {
                    runs: vec![DocxRun {
                        text: "Next".into(),
                        ..Default::default()
                    }],
                    style_id: Some("heading1".into()),
                    ..Default::default()
                }),
            ],
            ..Default::default()
        }));
        let mut ctx = OpCtx {
            doc_handle: u32::MAX,
            body,
            cursor: CursorPos {
                para: 2,
                char_idx: 0,
                ..Default::default()
            },
            ranged: None,
        };
        apply(
            "insert-caption",
            r#"{"label":"Table","text":"Prices","includeChapter":true,"chapterStyle":"Heading1"}"#,
            &mut ctx,
        )
        .expect("chapter caption");
        let DocxBlock::Paragraph(p) = &ctx.body.blocks[3] else {
            panic!("a paragraph")
        };
        assert_eq!(p.fields[0].instruction, " SEQ Table \\r 2 \\* ARABIC ");
        assert_eq!(p.fields[0].cached_result.as_deref(), Some("2"));
        let shown: String = rendered(ctx.body);
        assert!(shown.contains("Table 2: Prices"), "{shown}");
        // The instruction round-trips (the complex form, `\r` switch included).
        let xml = serialized(ctx.body).0;
        assert!(
            xml.contains("<w:instrText xml:space=\"preserve\"> SEQ Table \\r 2 \\* ARABIC </w:instrText>"),
            "{xml}"
        );

        // An unresolvable chapter style is refused by name; nothing lands.
        let n = ctx.body.blocks.len();
        let e = apply(
            "insert-caption",
            r#"{"text":"Prices","includeChapter":true,"chapterStyle":"Caption"}"#,
            &mut ctx,
        )
        .expect_err("no such style");
        assert!(!e.starts_with("insert-caption"), "{e}");
        assert!(e.contains("cannot resolve the chapter number"), "{e}");
        assert_eq!(ctx.body.blocks.len(), n);
        // Without includeChapter the style is irrelevant (the plain numbered form) — the
        // label defaults apply like any other JSON caption.
        apply(
            "insert-caption",
            r#"{"label":"Table","text":"Costs","chapterStyle":"Caption"}"#,
            &mut ctx,
        )
        .expect("no chapter switch");
        let DocxBlock::Paragraph(p) = &ctx.body.blocks[3] else {
            panic!("a paragraph")
        };
        assert_eq!(p.fields[0].instruction, " SEQ Table \\* ARABIC ");
    }

    /// The dialog's honest refusals: an unknown numbering format, a blank caption text, an
    /// empty label — each by name, nothing landed. A value that merely OPENS with `{` (or
    /// is any other JSON shape) is not a spec: the plain parse takes it.
    #[test]
    fn a_json_caption_refuses_what_it_cannot_spell() {
        let mut ctx = ctx_with("abc", 1);
        let n = ctx.body.blocks.len();
        let e = apply(
            "insert-caption",
            r#"{"text":"Prices","numbering":"bogus"}"#,
            &mut ctx,
        )
        .expect_err("numbering");
        assert!(!e.starts_with("insert-caption"), "{e}");
        assert!(e.contains("is not a caption numbering"), "{e}");
        assert_eq!(ctx.body.blocks.len(), n);
        let e = apply("insert-caption", r#"{"label":"Table"}"#, &mut ctx)
            .expect_err("no text");
        assert!(e.contains("type the caption text"), "{e}");
        let e = apply(
            "insert-caption",
            r#"{"label":"  ","text":"x"}"#,
            &mut ctx,
        )
        .expect_err("blank label");
        assert!(e.contains("label must not be empty"), "{e}");
        assert_eq!(ctx.body.blocks.len(), n);

        // `{oops` is a caption text that starts with a brace — the plain shape, untouched.
        apply("insert-caption", "{oops", &mut ctx).expect("text");
        let DocxBlock::Paragraph(p) = &ctx.body.blocks[1] else {
            panic!("a paragraph")
        };
        assert_eq!(p.fields[0].instruction, " SEQ Figure \\* ARABIC ");
        let shown: String = rendered(ctx.body);
        assert!(shown.contains("Figure 1: {oops"), "{shown}");
        // Any other JSON shape is no spec either (an array parses, but is not an object).
        apply("insert-caption", "[1,2]", &mut ctx).expect("array");
        let DocxBlock::Paragraph(p) = &ctx.body.blocks[1] else {
            panic!("a paragraph")
        };
        assert_eq!(p.fields[0].instruction, " SEQ Figure \\* ARABIC ");
    }

    fn the_pending_ops_stay_honest() {
        for op in STUBS {
            let mut ctx = ctx_with("abc", 0);
            let e = apply(op, "", &mut ctx).expect_err("no model yet");
            assert!(!e.starts_with(op), "{op}: {e}");
            assert!(!e.contains(" ok "), "{op}: {e}");
        }
    }

    /// 2026-11-28 is a Saturday; 09:05:07 is morning, 18:05 is evening.
    const DT: DateTimeParts = DateTimeParts {
        year: 2026,
        month: 11,
        day: 28,
        weekday0: 6,
        hour: 9,
        minute: 5,
        second: 7,
    };

    #[test]
    fn the_pictures_format_the_oo_examples() {
        assert_eq!(format_date_time("M/d/yyyy", &DT), "11/28/2026");
        assert_eq!(
            format_date_time("dddd, MMMM d, yyyy", &DT),
            "Saturday, November 28, 2026"
        );
        assert_eq!(format_date_time("MMMM d, yyyy", &DT), "November 28, 2026");
        assert_eq!(format_date_time("M/d/yy", &DT), "11/28/26");
        assert_eq!(format_date_time("yyyy-MM-dd", &DT), "2026-11-28");
        assert_eq!(format_date_time("d-MMM-yy", &DT), "28-Nov-26");
        assert_eq!(format_date_time("M.d.yyyy", &DT), "11.28.2026");
        assert_eq!(format_date_time("MMM. d, yy", &DT), "Nov. 28, 26");
        assert_eq!(format_date_time("d MMMM yyyy", &DT), "28 November 2026");
        assert_eq!(format_date_time("MMMM yy", &DT), "November 26");
        assert_eq!(format_date_time("MMM-yy", &DT), "Nov-26");
        assert_eq!(format_date_time("M/d/yyyy h:mm AM/PM", &DT), "11/28/2026 9:05 AM");
        assert_eq!(format_date_time("HH:mm", &DT), "09:05");
        assert_eq!(format_date_time("h:mm:ss AM/PM", &DT), "9:05:07 AM");
        // Single-token hours/minutes spell unpadded, 12 o'clock is 12 (never 0).
        let noon = DateTimeParts { hour: 12, minute: 3, second: 0, ..DT };
        assert_eq!(format_date_time("h:mm AM/PM", &noon), "12:03 PM");
        let midnight = DateTimeParts { hour: 0, ..DT };
        assert_eq!(format_date_time("H:mm", &midnight), "0:05");
        assert_eq!(format_date_time("h:mm AM/PM", &midnight), "12:05 AM");
        let evening = DateTimeParts { hour: 18, ..DT };
        assert_eq!(format_date_time("hh:mm:ss AM/PM", &evening), "06:05:07 PM");
    }

    #[test]
    fn every_offered_format_formats_without_guessing() {
        // The dialog's picker offers exactly OO's list; the engine can format every picture
        // it offers (a picture the formatter cannot honour must never reach the picker).
        for f in DATE_TIME_FORMATS {
            let out = format_date_time(f, &DT);
            assert!(!out.is_empty(), "{f}");
            assert!(!out.contains('M') || f.contains("AM/PM"), "{f}: {out}");
            let want = if f.contains('d') || f.contains('y') { "DATE" } else { "TIME" };
            assert_eq!(date_time_field_name(f), want, "{f}");
        }
        assert_eq!(DATE_TIME_FORMATS.len(), 17, "OO's en-US list");
    }

    #[test]
    fn an_unknown_format_is_refused() {
        let mut ctx = ctx_with("abc", 3);
        let e = apply("insert-date-time", "{\"format\": \"QQ/YYYY\"}", &mut ctx)
            .expect_err("not one of the dialog's formats");
        assert!(e.contains("unknown date/time format"), "{e}");
        assert!(!e.starts_with("insert-date-time"), "{e}");
        assert_eq!(ctx.body.blocks.len(), 1, "nothing inserted");
        let e = apply("insert-date-time", "{\"updateAutomatically\": \"yes\"}", &mut ctx)
            .expect_err("a non-boolean flag");
        assert!(e.contains("boolean"), "{e}");
    }

    #[test]
    fn the_field_lands_at_the_caret_with_the_formatted_today() {
        let mut ctx = ctx_with("abc", 3);
        apply(
            "insert-date-time",
            "{\"format\": \"d MMMM yyyy\", \"updateAutomatically\": true}",
            &mut ctx,
        )
        .expect("insert");
        let p = para(ctx.body);
        let f = &p.fields[0];
        assert_eq!(f.instruction, " DATE \\@ \"d MMMM yyyy\" ");
        assert_eq!(f.kind, wo_ooxml::model::FieldKind::Date);
        assert!(f.dirty, "Update automatically = w:dirty");
        // The cached result is today in that picture (same clock as the dialog's examples).
        assert_eq!(f.cached_result.as_deref(), Some(&format_date_time("d MMMM yyyy", &now_parts())[..]));
        // The Begin marker run carries the dirty flag too — the serialized w:fldChar.
        assert!(p.runs.iter().any(|r| matches!(
            r.field,
            Some(FieldMarker::Begin { dirty: true, .. })
        )));
        // The renders: the cached result, never the instruction.
        let shown = rendered(ctx.body);
        assert!(shown.contains(f.cached_result.as_deref().unwrap_or("")), "{shown}");
        assert!(!shown.contains("DATE"), "{shown}");
    }

    #[test]
    fn a_time_picture_is_a_time_field() {
        let mut ctx = ctx_with("abc", 3);
        apply("insert-date-time", "{\"format\": \"HH:mm\"}", &mut ctx).expect("insert");
        let f = &para(ctx.body).fields[0];
        assert_eq!(f.instruction, " TIME \\@ \"HH:mm\" ");
        assert_eq!(f.kind, wo_ooxml::model::FieldKind::Time);
        assert!(!f.dirty, "the default is not dirty");
    }

    #[test]
    fn defaults_and_a_bare_picture() {
        // The empty value and the empty object both mean OO's first format, not dirty.
        let mut ctx = ctx_with("abc", 3);
        apply("insert-date-time", "", &mut ctx).expect("blank");
        let f = &para(ctx.body).fields[0];
        assert_eq!(f.instruction, " DATE \\@ \"M/d/yyyy\" ");
        assert!(!f.dirty);
        let mut ctx = ctx_with("abc", 3);
        apply("insert-date-time", "{}", &mut ctx).expect("empty object");
        assert_eq!(para(ctx.body).fields[0].instruction, " DATE \\@ \"M/d/yyyy\" ");
        // A bare picture string (the panel's plain shape).
        let mut ctx = ctx_with("abc", 3);
        apply("insert-date-time", "yyyy-MM-dd", &mut ctx).expect("bare");
        assert_eq!(para(ctx.body).fields[0].instruction, " DATE \\@ \"yyyy-MM-dd\" ");
    }

    #[test]
    fn the_dirty_flag_serializes_into_the_docx() {
        let mut ctx = ctx_with("abc", 3);
        apply(
            "insert-date-time",
            "{\"format\": \"M/d/yyyy\", \"updateAutomatically\": true}",
            &mut ctx,
        )
        .expect("insert");
        let (doc, _) = serialized(ctx.body);
        assert!(doc.contains("w:dirty=\"true\""), "{doc}");
        assert!(doc.contains("DATE"), "{doc}");

        let mut ctx = ctx_with("abc", 3);
        apply("insert-date-time", "", &mut ctx).expect("insert");
        let (doc, _) = serialized(ctx.body);
        assert!(!doc.contains("w:dirty"), "{doc}");
    }

    #[test]
    fn the_host_epoch_converts_to_utc_civil_parts() {
        let p = epoch_to_parts(0);
        assert_eq!((p.year, p.month, p.day, p.weekday0), (1970, 1, 1, 4), "Thursday");
        assert_eq!((p.hour, p.minute, p.second), (0, 0, 0));
        let p = epoch_to_parts(951_782_400);
        assert_eq!((p.year, p.month, p.day), (2000, 2, 29), "leap day");
        let p = epoch_to_parts(1_767_225_599);
        assert_eq!((p.year, p.month, p.day, p.hour, p.minute, p.second), (2025, 12, 31, 23, 59, 59));
        // Now is a sane wall clock on the host too.
        let p = now_parts();
        assert!((2020..2100).contains(&p.year), "{}", p.year);
    }
}
