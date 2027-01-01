//! OMML — the `m:` namespace OOXML carries math in. One writer (the
//! canonical form the editor stores and re-emits) and one reader (the
//! same subset, so an equation parses back out of the bytes it wrote).
//! No dependencies: the subset is small enough to own (the crate's whole
//! point — one OMML surface, pinned by the tests below).

use super::model::Equation;

/// Escape XML text content (`&`, `<`, `>`) — attributes additionally
/// escape the quote (the ODT foreign attribute carries the verbatim).
pub fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

fn t(s: &str) -> String {
    format!("<m:r><m:t xml:space=\"preserve\">{}</m:t></m:r>", escape_xml(s))
}

/// Serialize one equation element (the inside of `m:oMath`).
fn write_el(e: &Equation, out: &mut String) {
    match e {
        Equation::Text(s) => out.push_str(&t(s)),
        Equation::Group(parts) => {
            for p in parts {
                write_el(p, out);
            }
        }
        Equation::Frac(a, b) => {
            out.push_str("<m:f><m:num>");
            write_el(a, out);
            out.push_str("</m:num><m:den>");
            write_el(b, out);
            out.push_str("</m:den></m:f>");
        }
        Equation::Sub(a, b) => {
            out.push_str("<m:sSub><m:e>");
            write_el(a, out);
            out.push_str("</m:e><m:sub>");
            write_el(b, out);
            out.push_str("</m:sub></m:sSub>");
        }
        Equation::Sup(a, b) => {
            out.push_str("<m:sSup><m:e>");
            write_el(a, out);
            out.push_str("</m:e><m:sup>");
            write_el(b, out);
            out.push_str("</m:sup></m:sSup>");
        }
        Equation::SubSup(a, b, c) => {
            out.push_str("<m:sSubSup><m:e>");
            write_el(a, out);
            out.push_str("</m:e><m:sub>");
            write_el(b, out);
            out.push_str("</m:sub><m:sup>");
            write_el(c, out);
            out.push_str("</m:sup></m:sSubSup>");
        }
        Equation::Radical { degree, e } => match degree {
            None => {
                out.push_str(
                    "<m:rad><m:radPr><m:degHide m:val=\"1\"/></m:radPr><m:deg/><m:e>",
                );
                write_el(e, out);
                out.push_str("</m:e></m:rad>");
            }
            Some(d) => {
                out.push_str("<m:rad><m:deg>");
                write_el(d, out);
                out.push_str("</m:deg><m:e>");
                write_el(e, out);
                out.push_str("</m:e></m:rad>");
            }
        },
        Equation::Matrix(rows) => {
            let cols = rows.first().map(Vec::len).unwrap_or(0);
            out.push_str(&format!(
                "<m:m><m:mPr><m:mcs><m:mc><m:mcPr><m:count m:val=\"{}\"/>\
                 <m:mcJc m:val=\"center\"/></m:mcPr></m:mc></m:mcs></m:mPr>",
                cols
            ));
            for row in rows {
                out.push_str("<m:mr>");
                for cell in row {
                    out.push_str("<m:e>");
                    write_el(cell, out);
                    out.push_str("</m:e>");
                }
                out.push_str("</m:mr>");
            }
            out.push_str("</m:m>");
        }
        Equation::Nary { chr, sub, sup, e } => {
            out.push_str(&format!(
                "<m:nary><m:naryPr><m:chr m:val=\"{}\"/>\
                 <m:limLoc m:val=\"subSup\"/><m:subHide m:val=\"{}\"/>\
                 <m:supHide m:val=\"{}\"/></m:naryPr>",
                escape_xml(&chr.to_string()),
                if sub.is_some() { "0" } else { "1" },
                if sup.is_some() { "0" } else { "1" },
            ));
            if let Some(s) = sub {
                out.push_str("<m:sub>");
                write_el(s, out);
                out.push_str("</m:sub>");
            }
            if let Some(s) = sup {
                out.push_str("<m:sup>");
                write_el(s, out);
                out.push_str("</m:sup>");
            }
            out.push_str("<m:e>");
            write_el(e, out);
            out.push_str("</m:e></m:nary>");
        }
        Equation::Accent { chr, e } => {
            out.push_str(&format!(
                "<m:acc><m:accPr><m:chr m:val=\"{}\"/></m:accPr><m:e>",
                escape_xml(&chr.to_string())
            ));
            write_el(e, out);
            out.push_str("</m:e></m:acc>");
        }
        Equation::LimLow(a, b) => {
            out.push_str("<m:limLow><m:e>");
            write_el(a, out);
            out.push_str("</m:e><m:lim>");
            write_el(b, out);
            out.push_str("</m:lim></m:limLow>");
        }
    }
}

/// The canonical OMML string of an equation: display math wrapped in
/// `m:oMathPara` (the shape `insert-equation` has always written), inline
/// math as the bare `m:oMath`.
pub fn to_omml(e: &Equation, display: bool) -> String {
    let mut inner = String::new();
    write_el(e, &mut inner);
    if display {
        format!("<m:oMathPara><m:oMath>{inner}</m:oMath></m:oMathPara>")
    } else {
        format!("<m:oMath>{inner}</m:oMath>")
    }
}

// ── the reader ──────────────────────────────────────────────────────────

/// One well-formed element in the byte range [start, end): its local name,
/// `m:val` attribute when present, and its inner byte range.
struct El<'a> {
    name: &'a str,
    val: Option<&'a str>,
    inner: (usize, usize),
    after: usize,
}

/// Scan the next `m:*` element starting at or after `from`. Answers None
/// at the end of the string (or on a stray non-element). The subset has no
/// self-closing children that carry content; `<m:deg/>`, `<m:chr m:val=…/>`
/// and friends are matched here too.
fn scan_el(s: &str, from: usize) -> Option<El<'_>> {
    let bytes = s.as_bytes();
    let mut i = from;
    while i < bytes.len() && bytes[i] != b'<' {
        i += 1;
    }
    if i >= bytes.len() {
        return None;
    }
    let open_start = i;
    let open_end = s[open_start..].find('>')? + open_start;
    let open = &s[open_start + 1..open_end];
    if let Some(stripped) = open.strip_suffix('/') {
        // self-closing: <m:chr m:val="∫"/>
        let name = tag_name(stripped);
        return Some(El {
            name,
            val: attr_val(stripped),
            inner: (open_start + 1, open_start + 1),
            after: open_end + 1,
        });
    }
    let name = tag_name(open);
    let val = attr_val(open);
    // find the matching close of the SAME name (no nesting of equal names
    // in the subset except m:e/m:r — count depth by name)
    let needle_open = format!("<m:{name}");
    let needle_close = format!("</m:{name}>");
    let mut depth = 1usize;
    let mut j = open_end + 1;
    loop {
        let next_open = s[j..].find(&needle_open).map(|k| j + k);
        let next_close = s[j..].find(&needle_close).map(|k| j + k);
        match (next_open, next_close) {
            (Some(o), Some(c)) if o < c => {
                // an opener counts only when it is the same element start
                // (`<m:e` also prefixes `<m:ePr>`-less names — the subset
                // has none of those except m:e itself, and `<m:eqArr` is
                // not written); require the opener to be a full tag start
                let after = s[o + needle_open.len()..].chars().next();
                if matches!(after, Some('>') | Some('/') | Some(' ')) {
                    depth += 1;
                }
                j = o + needle_open.len();
            }
            (Some(o), None) => {
                let after = s[o + needle_open.len()..].chars().next();
                if matches!(after, Some('>') | Some('/') | Some(' ')) {
                    depth += 1;
                }
                j = o + needle_open.len();
            }
            (_, Some(c)) => {
                depth -= 1;
                if depth == 0 {
                    return Some(El {
                        name,
                        val,
                        inner: (open_end + 1, c),
                        after: c + needle_close.len(),
                    });
                }
                j = c + needle_close.len();
            }
            (None, None) => return None, // malformed — the reader stays total
        }
    }
}

/// The local name of an `m:`-namespaced open tag ("m:num" -> "num").
fn tag_name(open: &str) -> &str {
    let raw: &str = open
        .split(|c: char| c == ' ' || c == '/' || c == '>')
        .next()
        .unwrap_or("");
    raw.strip_prefix("m:").unwrap_or(raw)
}

fn attr_val(open: &str) -> Option<&str> {
    let k = open.find("m:val=\"")? + "m:val=\"".len();
    let end = open[k..].find('"')? + k;
    Some(&open[k..end])
}

fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&amp;", "&")
}

/// Text of every `m:t` inside the range, concatenated in document order
/// (the linear text the converters render).
fn linear_of_range(s: &str, range: (usize, usize)) -> String {
    let mut out = String::new();
    let mut i = range.0;
    while let Some(el) = scan_el(s, i) {
        if el.after > range.1 {
            break;
        }
        if el.name == "t" {
            out.push_str(&unescape(&s[el.inner.0..el.inner.1]));
        }
        i = el.after;
    }
    out
}

fn parse_range(s: &str, range: (usize, usize)) -> Equation {
    let mut parts: Vec<Equation> = Vec::new();
    let mut i = range.0;
    while i < range.1 {
        // loose text between elements stays (whitespace runs in m:t only —
        // the writer never emits bare text outside m:r)
        if !s[i..].starts_with('<') {
            let k = s[i..range.1].find('<').map(|k| i + k).unwrap_or(range.1);
            let loose = s[i..k].trim();
            if !loose.is_empty() {
                parts.push(Equation::Text(loose.to_string()));
            }
            i = k;
            continue;
        }
        let el = match scan_el(s, i) {
            Some(el) if el.after <= range.1 => el,
            _ => break,
        };
        let body = |r: (usize, usize)| parse_range(s, r);
        let e = match el.name {
            "t" | "r" => Equation::Text(linear_of_range(s, el.inner)),
            "f" => {
                let (a, b) = two_named(s, el.inner, ("num", "den"));
                Equation::Frac(
                    Box::new(a.map(|r| body(r)).unwrap_or(Equation::Text(String::new()))),
                    Box::new(b.map(|r| body(r)).unwrap_or(Equation::Text(String::new()))),
                )
            }
            "sSub" => {
                let (a, b) = two_named(s, el.inner, ("e", "sub"));
                Equation::Sub(
                    Box::new(a.map(|r| body(r)).unwrap_or(Equation::Text(String::new()))),
                    Box::new(b.map(|r| body(r)).unwrap_or(Equation::Text(String::new()))),
                )
            }
            "sSup" => {
                let (a, b) = two_named(s, el.inner, ("e", "sup"));
                Equation::Sup(
                    Box::new(a.map(|r| body(r)).unwrap_or(Equation::Text(String::new()))),
                    Box::new(b.map(|r| body(r)).unwrap_or(Equation::Text(String::new()))),
                )
            }
            "sSubSup" => {
                let (a, b, c) = three_named(s, el.inner, ("e", "sub", "sup"));
                Equation::SubSup(
                    Box::new(a.map(|r| body(r)).unwrap_or(Equation::Text(String::new()))),
                    Box::new(b.map(|r| body(r)).unwrap_or(Equation::Text(String::new()))),
                    Box::new(c.map(|r| body(r)).unwrap_or(Equation::Text(String::new()))),
                )
            }
            "rad" => {
                let (deg, e) = two_named(s, el.inner, ("deg", "e"));
                Equation::Radical {
                    // `<m:deg/>` (or empty) is the degree-less radical
                    degree: deg.filter(|r| r.1 > r.0).map(|r| Box::new(body(r))),
                    e: Box::new(e.map(|r| body(r)).unwrap_or(Equation::Text(String::new()))),
                }
            }
            "m" => {
                let mut rows: Vec<Vec<Equation>> = Vec::new();
                let mut j = el.inner.0;
                while let Some(mr) = scan_el(s, j) {
                    if mr.after > el.inner.1 {
                        break;
                    }
                    // m:mPr (and any other property child) is skipped —
                    // the rows are the m:mr children
                    if mr.name != "mr" {
                        j = mr.after;
                        continue;
                    }
                    let mut cells = Vec::new();
                    let mut k = mr.inner.0;
                    while let Some(cell) = scan_el(s, k) {
                        if cell.name != "e" || cell.after > mr.inner.1 {
                            break;
                        }
                        cells.push(body(cell.inner));
                        k = cell.after;
                    }
                    rows.push(cells);
                    j = mr.after;
                }
                Equation::Matrix(rows)
            }
            "nary" => {
                // the operator character lives on the naryPr child
                let chr = two_named(s, el.inner, ("naryPr", ""))
                    .0
                    .and_then(|pr| scan_child_val(s, pr, "chr"))
                    .unwrap_or_else(|| "∫".to_string());
                let (sub, sup, e) = three_named(s, el.inner, ("sub", "sup", "e"));
                Equation::Nary {
                    chr: chr.chars().next().unwrap_or('∫'),
                    sub: sub.map(|r| Box::new(body(r))),
                    sup: sup.map(|r| Box::new(body(r))),
                    e: Box::new(e.map(|r| body(r)).unwrap_or(Equation::Text(String::new()))),
                }
            }
            "acc" => {
                // the operator character lives on the accPr child (the
                // naryPr shape): scan INSIDE it — a top-level scan of the
                // m:acc inner never sees the nested m:chr
                let chr = two_named(s, el.inner, ("accPr", ""))
                    .0
                    .and_then(|pr| scan_child_val(s, pr, "chr"))
                    .unwrap_or_else(|| "\u{302}".to_string());
                let (e, _) = two_named(s, el.inner, ("e", "accPr"));
                Equation::Accent {
                    chr: chr.chars().next().unwrap_or('\u{302}'),
                    e: Box::new(e.map(|r| body(r)).unwrap_or(Equation::Text(String::new()))),
                }
            }
            "limLow" => {
                let (a, b) = two_named(s, el.inner, ("e", "lim"));
                Equation::LimLow(
                    Box::new(a.map(|r| body(r)).unwrap_or(Equation::Text(String::new()))),
                    Box::new(b.map(|r| body(r)).unwrap_or(Equation::Text(String::new()))),
                )
            }
            _ => Equation::Group(vec![body(el.inner)]),
        };
        parts.push(e);
        i = el.after;
    }
    if parts.len() == 1 {
        parts.pop().unwrap()
    } else {
        Equation::Group(parts)
    }
}

/// The two named children of an element's range, in the given order.
fn two_named(
    s: &str,
    range: (usize, usize),
    names: (&str, &str),
) -> (Option<(usize, usize)>, Option<(usize, usize)>) {
    let mut out: [Option<(usize, usize)>; 2] = [None, None];
    let mut i = range.0;
    while i < range.1 {
        let el = match scan_el(s, i) {
            Some(el) if el.after <= range.1 => el,
            _ => break,
        };
        if el.name == names.0 && out[0].is_none() {
            out[0] = Some(el.inner);
        } else if el.name == names.1 && out[1].is_none() {
            out[1] = Some(el.inner);
        }
        i = el.after;
    }
    (out[0], out[1])
}

fn three_named(
    s: &str,
    range: (usize, usize),
    names: (&str, &str, &str),
) -> (
    Option<(usize, usize)>,
    Option<(usize, usize)>,
    Option<(usize, usize)>,
) {
    let mut out: [Option<(usize, usize)>; 3] = [None, None, None];
    let mut i = range.0;
    while i < range.1 {
        let el = match scan_el(s, i) {
            Some(el) if el.after <= range.1 => el,
            _ => break,
        };
        if el.name == names.0 && out[0].is_none() {
            out[0] = Some(el.inner);
        } else if el.name == names.1 && out[1].is_none() {
            out[1] = Some(el.inner);
        } else if el.name == names.2 && out[2].is_none() {
            out[2] = Some(el.inner);
        }
        i = el.after;
    }
    (out[0], out[1], out[2])
}

/// The `m:val` of a named self-closing child (`m:chr m:val="̂"`).
fn scan_child_val(s: &str, range: (usize, usize), name: &str) -> Option<String> {
    let mut i = range.0;
    while i < range.1 {
        let el = scan_el(s, i)?;
        if el.after > range.1 {
            return None;
        }
        if el.name == name {
            return el.val.map(unescape);
        }
        i = el.after;
    }
    None
}

/// Parse the canonical OMML (or any OMML subset in the writer's shape):
/// the whole string, with an `m:oMathPara` / `m:oMath` wrapper stripped.
/// Malformed input answers the linear text it can salvage — the reader is
/// total, never a parse error surfaced to a user.
pub fn parse_omml(s: &str) -> Equation {
    parse_omml_inner(s)
}

fn parse_omml_inner(s: &str) -> Equation {
    // locate m:oMath (inside the oMathPara wrapper when present)
    let open = match s.find("<m:oMath>") {
        Some(k) => k + "<m:oMath>".len(),
        None => return Equation::Text(linear_text_fallback(s)),
    };
    let close = match s[open..].find("</m:oMath>") {
        Some(k) => open + k,
        None => return Equation::Text(linear_text_fallback(s)),
    };
    parse_range(s, (open, close))
}

/// Every `m:t` chunk of a malformed/unparsed OMML string, concatenated.
/// Total: an unclosed wrapper (`<m:oMath>` with no close) still answers its
/// `m:t` texts — the reader never loses the text it can salvage.
fn linear_text_fallback(s: &str) -> String {
    let mut out = String::new();
    let mut i = 0usize;
    while let Some(k) = s[i..].find("<m:t") {
        let open = i + k;
        // the tag's end — or the string's end on a truncated tag
        let gt = s[open..].find('>').map(|k| open + k);
        let Some(gt) = gt else { break };
        let content_from = gt + 1;
        // the chunk ends at `</m:t>` or at the next `<` (an unclosed chunk
        // at the tail of a malformed string still counts)
        let end = match s[content_from..].find("</m:t>") {
            Some(k) => content_from + k,
            None => s[content_from..]
                .find('<')
                .map(|k| content_from + k)
                .unwrap_or(s.len()),
        };
        out.push_str(&unescape(&s[content_from..end]));
        i = end;
    }
    if out.is_empty() {
        // no m:t chunks at all (a bare fragment, not even OMML): the text
        // it can salvage is the string minus its tags
        return strip_tags(s);
    }
    out
}

/// The text between tags, entities resolved — the last resort of the
/// total reader ("not math" stays "not math").
fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    let mut i = 0usize;
    while let Some(k) = s[i..].find('<') {
        out.push_str(s[i..i + k].trim());
        let Some(c) = s[i + k..].find('>') else { break };
        i = i + k + c + 1;
    }
    out.push_str(s[i..].trim());
    unescape(&out)
}
