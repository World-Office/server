//! Rich paste, the HTML half: what a web page or Word put on the clipboard (`text/html`) as a
//! [`RichPaste`] for the engine — read with the in-repo HTML parser (`wo-html`), no JS library.
//!
//! Clipboard HTML is not the editor's own dialect. A selection copied from a browser is a
//! fragment whose inline elements sit loose in the body; Word's is a whole document with
//! unquoted attributes (`class=MsoNormal`), revealed conditional comments (`<![if
//! !supportLists]>`), `<o:p></o:p>` paragraph placeholders and lists written as styled
//! paragraphs rather than `<ul>`. `wo-html` reads XML, and keeps only the direct text of
//! inline content that sits in a `<span>`, a `<font>` or loose in a `<div>` or the body. So
//! the HTML goes through [`normalize`] first — a tag-level pass over the text that quotes
//! attributes, wraps loose inline runs in `<p>`, turns `<span style>` / `<font>` formatting
//! into elements `wo-html` keeps, and marks Word's lists — and the parsed model is then
//! walked into paragraphs.
//!
//! Whitespace is handled as the browser shows it: runs of blanks collapse to one space, a
//! blank at the edge of a paragraph goes, `&nbsp;` stays. A `<br>` starts a paragraph, as the
//! plain-text paste does. Tables arrive as one paragraph per row, cells separated by tabs.
//! Nested lists are hoisted level by level; a picture is not fetched (its text is nothing).

use std::collections::HashMap;

use wo_html::HtmlParser;
use wo_html::model::{BlockElement, InlineElement, ListItem};
use wo_ooxml::model::{DocxParagraphProperties, TextAlignment, UnderlineType};
use wo_ooxml_ops::{ListKind, PasteParagraph, PasteRun, RichPaste, RunAttrs};

/// Read pasted HTML as rich content. `None` when the HTML carries no text at all (a picture
/// only, an empty fragment): the caller then pastes the plain text instead.
pub fn html_to_paste(html: &str) -> Option<RichPaste> {
    let normalized = normalize(html);
    let doc = HtmlParser::new().parse(normalized.as_bytes()).ok()?;
    let mut walk = Walk::default();
    walk.blocks(&doc.body.elements, &ParaCtx::default());
    walk.finish()
}

/// What to paste: the HTML's content when it has any, else the plain text. The clipboard
/// carries both, and the HTML is the richer reading of the same copy.
pub fn rich_or_plain(html: Option<&str>, text: &str) -> RichPaste {
    html.and_then(html_to_paste)
        .unwrap_or_else(|| RichPaste::plain(&text.replace('\r', "")))
}

// ── pre-pass: clipboard HTML → XML the parser keeps the formatting of ───────────────────────

/// Elements whose loose inline content (text, inline elements directly inside) is wrapped in
/// a `<p>`, where `wo-html` reads its formatting. In a `<p>`, `<li>`, `<td>` or a heading the
/// inline content is read as it is.
const CONTAINERS: &[&str] = &[
    "body",
    "div",
    "blockquote",
    "section",
    "article",
    "main",
    "header",
    "footer",
    "nav",
    "aside",
    "figure",
    "figcaption",
    "details",
    "summary",
    "fieldset",
    "form",
    "center",
    "dl",
    "dd",
    "dt",
    "address",
    "noscript",
    "ul",
    "ol",
];

/// Block elements: one that starts ends a loose inline run before it (it never nests in it).
const BLOCKS: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "body",
    "caption",
    "center",
    "dd",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "head",
    "header",
    "hgroup",
    "hr",
    "html",
    "legend",
    "li",
    "main",
    "menu",
    "nav",
    "noscript",
    "ol",
    "p",
    "pre",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "title",
    "tr",
    "ul",
    "xml",
    "xmp",
];

/// Elements with no closing tag.
const VOID: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

/// An element the pre-pass opened and has to close.
struct Open {
    name: String,
    /// Word's list paragraph: a `<div class="wo-list-…">` was opened around it.
    word_list: bool,
    /// A list the pre-pass split (a nested one hoisted out of an item, or one re-opened after
    /// it): the level of the list to re-open, with a fresh item, when it closes.
    reopen: Option<u8>,
    /// Elements opened for a span's CSS (`<b><i><span …>`): closed with the span, inner first.
    owned: Vec<String>,
    /// Whether the element's tag is currently in the text: a span is closed around each child
    /// element (`wo-html` reads a span's direct text only) and re-opened after it.
    open: bool,
    /// A span's `style` value, to re-open it with.
    css: Option<String>,
}

/// A span tag waiting for its first content: the element to push, or the closed span at the
/// top of the stack to re-open.
enum Pending {
    Span(Vec<Attr>, Open),
    Reopen,
}

/// The pre-pass: clipboard HTML → XML `wo-html` parses with the formatting kept.
pub fn normalize(html: &str) -> String {
    let lists = list_formats(html);
    let mut out = String::with_capacity(html.len() + 64);
    let mut stack: Vec<Open> = Vec::new();
    // A whole document keeps its own root (Word declares its `o:`/`w:` namespaces there); a
    // fragment gets one.
    let had_root = has_root(html);
    if !had_root {
        out.push_str("<html><body>");
        stack.push(open("html"));
        stack.push(open("body"));
    }
    // A synthetic <p> around loose inline content: the stack depth it was opened at (its
    // container is the entry below that depth).
    let mut loose: Option<usize> = None;
    let mut s = html;
    // A span's tag waits for its first content (its leading blank goes before it), and the
    // blank before its end waits for the tag after it: `wo-html` trims a span's direct text.
    let mut pending: Option<Pending> = None;
    let mut after_span: Option<String>;
    loop {
        let Some(lt) = s.find('<') else {
            loose_text(&mut out, &stack, &mut loose, s);
            break;
        };
        {
            let t = &s[..lt];
            // A held-back span's first content: its leading blank goes before the span.
            let lead = if pending.is_some() {
                &t[..t.len() - t.trim_start_matches(BLANKS).len()]
            } else {
                ""
            };
            loose_text(&mut out, &stack, &mut loose, lead);
            flush_pending(&mut out, &mut stack, &mut loose, &mut pending);
            let t = &t[lead.len()..];
            // A blank right before `</span>` — or before a child element, which the span
            // closes around — goes after the span, where the parser does not trim it.
            let next = &s[lt..];
            let child = starts_ci(next, "<")
                && !starts_ci(next, "</")
                && !starts_ci(next, "<!")
                && !starts_ci(next, "<?");
            let in_span = stack.last().is_some_and(|o| o.open && o.css.is_some());
            let tail = if starts_ci(next, "</span") || (child && in_span) {
                &t[t.trim_end_matches(BLANKS).len()..]
            } else {
                ""
            };
            loose_text(&mut out, &stack, &mut loose, &t[..t.len() - tail.len()]);
            after_span = None;
            if !tail.is_empty() {
                if starts_ci(next, "</span") {
                    after_span = Some(tail.to_string());
                } else {
                    close_top_span(&mut out, &mut stack);
                    loose_text(&mut out, &stack, &mut loose, tail);
                }
            }
        }
        s = &s[lt..];
        if s.starts_with("<!--") {
            s = after(&s[4..], "-->");
        } else if s.starts_with("<![") {
            // Word's revealed conditional comments: `<![if !supportLists]>`, `<![endif]>`.
            s = after(s, ">");
        } else if s.starts_with("<!") || s.starts_with("<?") {
            s = after(s, ">");
        } else {
            let Some(gt) = tag_end(s) else {
                loose_text(&mut out, &stack, &mut loose, s);
                break;
            };
            let tag = &s[1..gt];
            s = &s[gt + 1..];
            flush_pending(&mut out, &mut stack, &mut loose, &mut pending);
            if let Some(rest) = tag.strip_prefix('/') {
                let name = rest.trim_end_matches('/').trim().to_ascii_lowercase();
                if had_root || !matches!(name.as_str(), "html" | "body") {
                    close_element(&mut out, &mut stack, &mut loose, &mut pending, &name);
                }
                if name == "span"
                    && let Some(ws) = after_span.take()
                {
                    loose_text(&mut out, &stack, &mut loose, &ws);
                }
                continue;
            }
            let (name, attrs, self_closing) = parse_tag(tag);
            // The content of these is not markup: the parser drops it anyway.
            if matches!(
                name.as_str(),
                "script" | "style" | "xmp" | "textarea" | "listing"
            ) {
                s = after_ci(s, &format!("</{name}>"));
                continue;
            }
            if self_closing || VOID.contains(&name.as_str()) {
                match name.as_str() {
                    "br" | "img" => {
                        close_top_span(&mut out, &mut stack);
                        open_loose(&mut out, &stack, &mut loose);
                        out.push_str(&serialize_tag(&name, &attrs, true));
                        pending = (!stack.is_empty() && !stack.last().is_some_and(|o| o.open))
                            .then_some(Pending::Reopen);
                    }
                    "hr" | "col" | "input" | "embed" => {
                        close_loose(&mut out, &mut loose);
                        out.push_str(&serialize_tag(&name, &attrs, true));
                    }
                    _ => {}
                }
                continue;
            }
            // Word's placeholder elements carry nothing: their tags go, text inside stays.
            if name.starts_with("o:")
                || name.starts_with("w:")
                || name.starts_with("v:")
                || name == "xml"
            {
                continue;
            }
            let (name, attrs) = rewrite_attributes(&name, attrs);
            if BLOCKS.contains(&name.as_str()) {
                close_loose(&mut out, &mut loose);
            }
            let mut entry = open(&name);
            let attrs = if name == "ul" || name == "ol" {
                // A list nested in a list item: `wo-html` reads only the items of a list, so
                // the nested one cannot sit inside it. It is hoisted after the item, and the
                // lists around it are split: the item and its list close, the nested list
                // stands alone (its level rides in the id), and when it closes the list it
                // came out of re-opens with a fresh item for what follows in the old one.
                let depth = stack
                    .iter()
                    .filter(|o| o.name == "ul" || o.name == "ol")
                    .count();
                if let Some(li) = stack.iter().rposition(|o| o.name == "li") {
                    let lists_above = stack[li + 1..]
                        .iter()
                        .filter(|o| o.name == "ul" || o.name == "ol")
                        .count();
                    close_element(&mut out, &mut stack, &mut loose, &mut pending, "li");
                    for _ in 0..=lists_above {
                        let list = stack
                            .iter()
                            .rposition(|o| o.name == "ul" || o.name == "ol")
                            .expect("a list around the item");
                        let kind = stack[list].name.clone();
                        close_element(&mut out, &mut stack, &mut loose, &mut pending, &kind);
                    }
                    entry.reopen = depth.checked_sub(1).map(|d| d as u8);
                }
                vec![Attr {
                    name: "id".into(),
                    value: format!("wo-level-{depth}"),
                }]
            } else {
                attrs
            };
            if name == "p"
                && let Some((kind, level)) = word_list(&attrs, &lists, s)
            {
                entry.word_list = true;
                out.push_str(&format!(
                    "<div class=\"wo-list-{}-{level}\">",
                    list_word(kind)
                ));
            }
            if name == "span" {
                entry.css = attr_value(&attrs, "style");
                pending = Some(Pending::Span(attrs, entry));
                continue;
            }
            // A child element of a span: the span closes around it and re-opens after it.
            close_top_span(&mut out, &mut stack);
            // Inline elements land in the loose run of their container.
            if !BLOCKS.contains(&name.as_str()) {
                open_loose(&mut out, &stack, &mut loose);
            }
            out.push_str(&serialize_tag(&name, &attrs, false));
            stack.push(entry);
        }
    }
    flush_pending(&mut out, &mut stack, &mut loose, &mut pending);
    close_loose(&mut out, &mut loose);
    while let Some(o) = stack.pop() {
        if o.open {
            out.push_str("</");
            out.push_str(&o.name);
            out.push('>');
        }
        for n in o.owned {
            out.push_str("</");
            out.push_str(&n);
            out.push('>');
        }
        if o.word_list {
            out.push_str("</div>");
        }
    }
    out
}

/// The blanks that collapse.
const BLANKS: &[char] = &[' ', '\t', '\n', '\r', '\u{b}', '\u{c}'];

/// Whether `s` opens with `prefix`, either letter case.
fn starts_ci(s: &str, prefix: &str) -> bool {
    s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix)
}

/// Emit a held-back span: in the loose run of its container, with the elements its CSS calls
/// for around it — or re-open the span a child element closed.
fn flush_pending(
    out: &mut String,
    stack: &mut Vec<Open>,
    loose: &mut Option<usize>,
    pending: &mut Option<Pending>,
) {
    match pending.take() {
        None => {}
        Some(Pending::Reopen) => {
            if let Some(top) = stack.last_mut()
                && !top.open
                && let Some(css) = top.css.clone()
            {
                out.push_str(&serialize_tag(
                    "span",
                    &[Attr {
                        name: "style".into(),
                        value: css,
                    }],
                    false,
                ));
                top.open = true;
            }
        }
        Some(Pending::Span(attrs, mut entry)) => {
            close_top_span(out, stack);
            open_loose(out, stack, loose);
            // A span whose CSS says bold / italic / underline / strike-through: those elements
            // around it keep its formatting for its children too.
            let css = attr_value(&attrs, "style").unwrap_or_default();
            for n in structural_elements(&css) {
                out.push('<');
                out.push_str(n);
                out.push('>');
                entry.owned.insert(0, n.to_string());
            }
            out.push_str(&serialize_tag("span", &attrs, false));
            stack.push(entry);
        }
    }
}

fn open(name: &str) -> Open {
    Open {
        name: name.to_string(),
        word_list: false,
        reopen: None,
        owned: vec![],
        open: true,
        css: None,
    }
}

/// Close the tag of the span at the top of the stack, if one is open: a child element (or a
/// `<br>`) cannot be inside it — `wo-html` would drop it.
fn close_top_span(out: &mut String, stack: &mut [Open]) {
    if let Some(top) = stack.last_mut()
        && top.open
        && top.css.is_some()
    {
        out.push_str("</span>");
        top.open = false;
    }
}

/// The text after the next `marker` (gone when there is none).
fn after<'a>(s: &'a str, marker: &str) -> &'a str {
    s.find(marker).map(|i| &s[i + marker.len()..]).unwrap_or("")
}

/// `after`, matching either letter case (Word's `<P CLASS=…>`).
fn after_ci<'a>(s: &'a str, marker: &str) -> &'a str {
    let lower = s.to_ascii_lowercase();
    let marker = marker.to_ascii_lowercase();
    lower
        .find(marker.as_str())
        .map(|i| &s[i + marker.len()..])
        .unwrap_or("")
}

/// Whether the HTML opens a document of its own (`<html` after what may precede it).
fn has_root(html: &str) -> bool {
    let mut s = html.trim_start();
    loop {
        if s.starts_with("<!--") {
            s = s.find("-->").map(|i| s[i + 3..].trim_start()).unwrap_or("");
        } else if s.starts_with("<!") || s.starts_with("<?") {
            s = s.find('>').map(|i| s[i + 1..].trim_start()).unwrap_or("");
        } else {
            return s.trim_start().starts_with("<html");
        }
    }
}

/// Text between tags: wrapped where the container holds blocks. Blanks between two blocks
/// are nothing (the source's indentation); inside a paragraph — loose or real — they are
/// the space between two words.
fn loose_text(out: &mut String, stack: &[Open], loose: &mut Option<usize>, t: &str) {
    let between_blocks = loose.is_none()
        && stack
            .last()
            .map(|o| CONTAINERS.contains(&o.name.as_str()))
            .unwrap_or(true);
    if between_blocks
        && t.chars()
            .all(|c| matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{b}' | '\u{c}'))
    {
        return;
    }
    open_loose(out, stack, loose);
    out.push_str(t);
}

/// Open the synthetic `<p>` around loose inline content when the container is one that holds
/// blocks.
fn open_loose(out: &mut String, stack: &[Open], loose: &mut Option<usize>) {
    if loose.is_some() {
        return;
    }
    // Before the document's root there is nowhere to put anything.
    if let Some(container) = stack.last().map(|o| o.name.as_str())
        && CONTAINERS.contains(&container)
    {
        out.push_str("<p>");
        *loose = Some(stack.len());
    }
}

fn close_loose(out: &mut String, loose: &mut Option<usize>) {
    if loose.take().is_some() {
        out.push_str("</p>");
    }
}

/// `</name>`: closes whatever was left open inside it, then the element itself — and what the
/// pre-pass opened with it (a span's structural elements, a Word list paragraph's `<div>`, the
/// item a hoisted list interrupted). A tag whose element is not open closes nothing.
fn close_element(
    out: &mut String,
    stack: &mut Vec<Open>,
    loose: &mut Option<usize>,
    pending: &mut Option<Pending>,
    name: &str,
) {
    let Some(depth) = stack.iter().rposition(|o| o.name == name) else {
        return;
    };
    // The loose run ends with its container, not with an inline element inside it.
    if loose.is_some_and(|at| depth < at) {
        close_loose(out, loose);
    }
    while stack.len() > depth {
        let o = stack.pop().expect("checked");
        if o.open {
            out.push_str("</");
            out.push_str(&o.name);
            out.push('>');
        }
        for n in o.owned {
            out.push_str("</");
            out.push_str(&n);
            out.push('>');
        }
        if o.word_list {
            out.push_str("</div>");
        }
        // A split list closes: the list it came out of goes on where it stopped, with a
        // fresh item for the rest of the old one.
        if let Some(level) = o.reopen
            && stack.len() == depth
        {
            let mut again = open(&o.name);
            again.reopen = level.checked_sub(1);
            out.push_str(&format!("<{} id=\"wo-level-{level}\"><li>", o.name));
            stack.push(again);
            stack.push(open("li"));
            return;
        }
    }
    // A child of a span closed: the span goes on (its tag waits for the next content).
    if stack.last().is_some_and(|o| !o.open && o.css.is_some()) {
        *pending = Some(Pending::Reopen);
    }
}

/// A tag's end: the `>` that closes it, skipping the ones inside quoted attribute values.
fn tag_end(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut quote = 0u8;
    for (i, &b) in bytes.iter().enumerate().skip(1) {
        if quote != 0 {
            if b == quote {
                quote = 0;
            }
        } else if b == b'"' || b == b'\'' {
            quote = b;
        } else if b == b'>' {
            return Some(i);
        }
    }
    None
}

/// One parsed attribute.
struct Attr {
    name: String,
    value: String,
}

/// `<name a=b c="d" …>`: the lowercased name, the attributes (values quoted or not), and
/// whether the tag closes itself.
fn parse_tag(tag: &str) -> (String, Vec<Attr>, bool) {
    let tag = tag.trim_end();
    let self_closing = tag.ends_with('/');
    let tag = tag.trim_end_matches('/').trim_end();
    let name_end = tag.find(char::is_whitespace).unwrap_or(tag.len());
    let name = tag[..name_end].to_ascii_lowercase();
    let mut attrs = Vec::new();
    let mut rest = tag[name_end..].trim_start();
    while !rest.is_empty() {
        let stop = rest
            .find(['=', ' ', '\t', '\n', '\r'])
            .unwrap_or(rest.len());
        let attr = rest[..stop].to_ascii_lowercase();
        rest = &rest[stop..];
        let mut value = String::new();
        if let Some(r) = rest.strip_prefix('=') {
            rest = r.trim_start();
            let first = rest.chars().next().unwrap_or(' ');
            if first == '"' || first == '\'' {
                let end = rest[1..].find(first).map(|i| i + 2).unwrap_or(rest.len());
                value = rest[1..end.saturating_sub(1).max(1)].to_string();
                rest = &rest[end..];
            } else {
                let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                value = rest[..end].to_string();
                rest = &rest[end..];
            }
        }
        if !attr.is_empty() {
            attrs.push(Attr { name: attr, value });
        }
        rest = rest.trim_start();
    }
    (name, attrs, self_closing)
}

fn attr_value(attrs: &[Attr], name: &str) -> Option<String> {
    attrs
        .iter()
        .find(|a| a.name == name)
        .map(|a| a.value.clone())
}

/// What the element says in HTML 3.2 attributes, said in CSS instead: `<font color size
/// face>`, `<mark>`, `<big>/<small>`, and `align` on a paragraph.
fn rewrite_attributes(name: &str, mut attrs: Vec<Attr>) -> (String, Vec<Attr>) {
    match name {
        "font" | "mark" | "big" | "small" => {
            let mut css = attr_value(&attrs, "style").unwrap_or_default();
            if let Some(c) = attr_value(&attrs, "color") {
                css.push_str(&format!("color:{};", css_color(&c).unwrap_or(c)));
            }
            if let Some(sz) = attr_value(&attrs, "size").and_then(|s| html_size_pt(&s)) {
                css.push_str(&format!("font-size:{sz}pt;"));
            }
            if let Some(f) = attr_value(&attrs, "face") {
                css.push_str(&format!("font-family:{};", f.trim_matches('"')));
            }
            match name {
                "mark" => css.push_str("background-color:#ffff00;"),
                "big" => css.push_str("font-size:larger;"),
                "small" => css.push_str("font-size:smaller;"),
                _ => {}
            }
            (
                "span".into(),
                vec![Attr {
                    name: "style".into(),
                    value: css,
                }],
            )
        }
        _ => {
            if let Some(a) = attr_value(&attrs, "align") {
                if let Some(style) = attrs.iter_mut().find(|a| a.name == "style") {
                    style.value.push_str(&format!(";text-align:{a};"));
                } else {
                    attrs.push(Attr {
                        name: "style".into(),
                        value: format!("text-align:{a};"),
                    });
                }
            }
            (name.to_string(), attrs)
        }
    }
}

fn serialize_tag(name: &str, attrs: &[Attr], self_closing: bool) -> String {
    let mut out = String::new();
    out.push('<');
    out.push_str(name);
    for a in attrs {
        out.push(' ');
        out.push_str(&a.name);
        out.push_str("=\"");
        for c in a.value.chars() {
            match c {
                '"' => out.push_str("&quot;"),
                '<' => out.push_str("&lt;"),
                _ => out.push(c),
            }
        }
        out.push('"');
    }
    out.push_str(if self_closing { " />" } else { ">" });
    out
}

/// Which of `<b>` `<i>` `<u>` `<s>` a span's CSS calls for.
fn structural_elements(css: &str) -> Vec<&'static str> {
    let mut out = Vec::new();
    for (prop, value) in css_declarations(css) {
        let v = value.trim().to_ascii_lowercase();
        match prop.trim().to_ascii_lowercase().as_str() {
            "font-weight" if is_bold(&v) => out.push("b"),
            "font-style" if v == "italic" || v == "oblique" => out.push("i"),
            "text-decoration" | "text-decoration-line" => {
                if v.contains("underline") {
                    out.push("u");
                }
                if v.contains("line-through") || v.contains("strike") {
                    out.push("s");
                }
            }
            _ => {}
        }
    }
    out
}

fn is_bold(v: &str) -> bool {
    v == "bold"
        || v == "bolder"
        || (v.len() == 3 && v.chars().all(|c| c.is_ascii_digit()) && v >= "600")
}

/// Word's list paragraph: `style='…mso-list:l0 level1 lfo1'` → the kind and the level.
fn word_list(
    attrs: &[Attr],
    lists: &HashMap<(String, u8), Option<ListKind>>,
    rest: &str,
) -> Option<(ListKind, u8)> {
    let style = attr_value(attrs, "style")?;
    let (id, level) = mso_list_key(&style)?;
    let kind = lists.get(&(id, level)).copied().flatten().or_else(|| {
        // No `@list` rule at hand (a fragment): the marker's glyph says.
        let end = rest.to_ascii_lowercase().find("</p>").unwrap_or(rest.len());
        mso_glyph_kind(&rest[..end])
    })?;
    Some((kind, level))
}

/// `mso-list:l0 level2 lfo1` → `(l0, 1)`: the key the `@list` rules are indexed by.
fn mso_list_key(style: &str) -> Option<(String, u8)> {
    let at = style.find("mso-list:")?;
    let rest = &style[at + 9..];
    let rest = rest.split([';', '"', '\'']).next().unwrap_or(rest);
    let mut words = rest.split_whitespace();
    let id = words.next()?.trim().to_string();
    let level = words
        .find_map(|w| w.strip_prefix("level").and_then(|d| d.parse::<u8>().ok()))
        .unwrap_or(1);
    Some((id, level.saturating_sub(1)))
}

/// The kind of a Word list when no `@list` rule says: the glyph of its marker span — a digit
/// numbers, anything else is a bullet.
fn mso_glyph_kind(paragraph: &str) -> Option<ListKind> {
    let at = paragraph.find("mso-list:Ignore")?;
    let rest = &paragraph[at..];
    let gt = rest.find('>')?;
    let text = rest[gt + 1..].split('<').next().unwrap_or("");
    Some(if text.chars().any(|c| c.is_ascii_digit()) {
        ListKind::Number
    } else {
        ListKind::Bullet
    })
}

fn list_word(kind: ListKind) -> &'static str {
    match kind {
        ListKind::Bullet => "bullet",
        ListKind::Number => "number",
    }
}

/// Word's list definitions: `@list l0:level1 {mso-level-number-format:bullet; …}` → the kind
/// of each `(list, level)`; `None` where the format is `none` (no marker at all).
fn list_formats(html: &str) -> HashMap<(String, u8), Option<ListKind>> {
    let mut out = HashMap::new();
    let mut rest = html;
    while let Some(at) = rest.find("@list ") {
        let after = &rest[at + 6..];
        let Some((open, body)) = after
            .find('{')
            .and_then(|o| after[o..].find('}').map(|c| (o, &after[o + 1..o + c])))
        else {
            break;
        };
        let head = after[..open].trim();
        if let Some((id, level)) = head.split_once(':') {
            let level = level
                .trim()
                .strip_prefix("level")
                .and_then(|d| d.parse::<u8>().ok())
                .unwrap_or(1);
            let kind = css_declarations(body)
                .into_iter()
                .find(|(p, _)| p.trim().eq_ignore_ascii_case("mso-level-number-format"))
                .map(|(_, v)| match v.trim().to_ascii_lowercase().as_str() {
                    "bullet" => Some(ListKind::Bullet),
                    "none" | "" => None,
                    _ => Some(ListKind::Number),
                })
                .unwrap_or(Some(ListKind::Bullet));
            out.insert((id.trim().to_string(), level.saturating_sub(1)), kind);
        }
        rest = &after[open + body.len() + 1..];
    }
    out
}

// ── CSS ─────────────────────────────────────────────────────────────────────────────────────

/// `a: b; c: d` → the declarations.
fn css_declarations(css: &str) -> Vec<(&str, &str)> {
    css.split(';')
        .filter_map(|d| d.split_once(':'))
        .map(|(p, v)| (p.trim(), v.trim()))
        .collect()
}

/// A CSS colour as the model's hex (`FF0000`).
fn css_color(value: &str) -> Option<String> {
    let v = value.trim().to_ascii_lowercase();
    // The pre-pass writes `<font color>` as a bare hex.
    if v.len() == 6 && v.chars().all(|c| c.is_ascii_hexdigit()) {
        return Some(v.to_ascii_uppercase());
    }
    if let Some(hex) = v.strip_prefix('#') {
        let hex = match hex.len() {
            3 => hex.chars().flat_map(|c| [c, c]).collect::<String>(),
            6 => hex.to_string(),
            8 => hex[2..].to_string(), // #AARRGGBB (Office's `mso-` colours)
            _ => return None,
        };
        return hex
            .chars()
            .all(|c| c.is_ascii_hexdigit())
            .then(|| hex.to_ascii_uppercase());
    }
    if let Some(rest) = v.strip_prefix("rgb(").or_else(|| v.strip_prefix("rgba(")) {
        let parts: Vec<&str> = rest
            .trim_end_matches(')')
            .split(',')
            .map(|p| p.trim())
            .collect();
        let n = |p: &str| {
            p.trim_end_matches('%')
                .parse::<u32>()
                .ok()
                .filter(|&x| x <= 255)
        };
        if let (Some(r), Some(g), Some(b)) = (
            parts.first().and_then(|p| n(p)),
            parts.get(1).and_then(|p| n(p)),
            parts.get(2).and_then(|p| n(p)),
        ) {
            return Some(format!("{r:02X}{g:02X}{b:02X}"));
        }
        return None;
    }
    let named = match v.as_str() {
        "black" => "000000",
        "silver" => "C0C0C0",
        "gray" | "grey" => "808080",
        "white" => "FFFFFF",
        "maroon" => "800000",
        "red" => "FF0000",
        "purple" => "800080",
        "fuchsia" | "magenta" => "FF00FF",
        "green" => "008000",
        "lime" => "00FF00",
        "olive" => "808000",
        "yellow" => "FFFF00",
        "navy" => "000080",
        "blue" => "0000FF",
        "teal" => "008080",
        "aqua" | "cyan" => "00FFFF",
        "orange" => "FFA500",
        _ => return None,
    };
    Some(named.to_string())
}

/// A CSS font size as points: `12pt`, `16px`, `1.5em`, `120%`, a keyword (`large`), `larger`.
fn css_pt(value: &str, base: Option<u32>) -> Option<f32> {
    let v = value.trim().to_ascii_lowercase();
    let split = v
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(v.len());
    let (digits, unit) = v.split_at(split);
    if let Ok(n) = digits.trim().parse::<f32>() {
        let pt = match unit.trim() {
            "pt" => n,
            "px" | "" => n * 0.75,
            "em" | "rem" | "pc" => n * 12.0,
            "%" => n * 0.12,
            "ex" => n * 6.0,
            _ => f32::NAN,
        };
        if pt.is_finite() && pt > 0.0 && pt < 1000.0 {
            return Some(pt);
        }
    }
    Some(match v.as_str() {
        "xx-small" | "x-small" | "small" => 10.0,
        "medium" => 12.0,
        "large" => 14.0,
        "x-large" => 18.0,
        "xx-large" => 24.0,
        "xxx-large" => 36.0,
        "larger" => base.map(|h| h as f32 * 1.2).unwrap_or(14.0),
        "smaller" => base.map(|h| h as f32 / 1.2).unwrap_or(10.0),
        _ => return None,
    })
}

/// HTML's `<font size=1..7>` in points.
fn html_size_pt(size: &str) -> Option<f32> {
    Some(match size.trim().parse::<i32>().ok()? {
        1 => 8.0,
        2 => 10.0,
        3 => 12.0,
        4 => 14.0,
        5 => 18.0,
        6 => 24.0,
        7 => 36.0,
        _ => return None,
    })
}

// ── the walk: wo-html's model → paragraphs ──────────────────────────────────────────────────

/// The inline formatting in effect.
#[derive(Clone, Default, PartialEq)]
struct Fmt {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    attrs: RunAttrs,
    link: Option<String>,
}

impl Fmt {
    /// The model's attributes: what is set, set explicitly.
    fn attrs(&self) -> RunAttrs {
        RunAttrs {
            bold: self.bold.then_some(true),
            italic: self.italic.then_some(true),
            underline: self.underline.then_some(UnderlineType::Single),
            strikethrough: self.strike.then_some(true),
            font: self.attrs.font.clone(),
            font_size: self.attrs.font_size,
            color: self.attrs.color.clone(),
            highlight: self.attrs.highlight.clone(),
        }
    }
}

/// The paragraph formatting in effect while walking.
#[derive(Clone, Default)]
struct ParaCtx {
    style_id: Option<String>,
    list: Option<(ListKind, u8)>,
    indent: i32,
    props: DocxParagraphProperties,
}

/// A paragraph found: a block of the paste, or nothing (whitespace-only loose content).
struct Draft {
    block: PasteParagraph,
    loose: bool,
}

#[derive(Default)]
struct Walk {
    out: Vec<Draft>,
    /// The paragraph being built.
    cur: Option<(ParaCtx, PasteParagraph, Vec<PasteRun>)>,
}

impl Walk {
    fn finish(mut self) -> Option<RichPaste> {
        self.end();
        let paragraphs: Vec<PasteParagraph> = self
            .out
            .into_iter()
            .filter(|d| !d.loose)
            .map(|d| d.block)
            .collect();
        (!paragraphs.is_empty() && !paragraphs.iter().all(PasteParagraph::is_empty))
            .then_some(RichPaste { paragraphs })
    }

    fn blocks(&mut self, elements: &[BlockElement], ctx: &ParaCtx) {
        for el in elements {
            match el {
                BlockElement::Heading { level, content, .. } => {
                    let mut ctx = ctx.clone();
                    ctx.style_id = Some(format!("Heading{level}"));
                    ctx.list = None;
                    self.start(&ctx);
                    self.inline(content, &Fmt::default());
                    self.end();
                }
                BlockElement::Paragraph { content, align, .. } => {
                    let mut ctx = ctx.clone();
                    if let Some(a) = align.as_deref().and_then(text_align) {
                        ctx.props.alignment = Some(a);
                    }
                    self.start(&ctx);
                    self.inline(content, &Fmt::default());
                    // Whitespace-only loose content between two blocks is not a paragraph.
                    self.end_marked(is_loose(content));
                }
                BlockElement::Div {
                    elements, class, ..
                } => {
                    let mut ctx = ctx.clone();
                    if let Some(list) = class.as_deref().and_then(word_list_class) {
                        ctx.list = Some(list);
                    }
                    self.blocks(elements, &ctx);
                }
                BlockElement::UnorderedList { items, id, .. } => {
                    self.list(items, ListKind::Bullet, id, ctx)
                }
                BlockElement::OrderedList { items, id, .. } => {
                    self.list(items, ListKind::Number, id, ctx)
                }
                BlockElement::Blockquote { elements, .. } => {
                    let mut ctx = ctx.clone();
                    ctx.indent += 720;
                    ctx.props.indent_left = Some(ctx.indent);
                    self.blocks(elements, &ctx);
                }
                BlockElement::Pre { content, .. } => {
                    // Preformatted: one paragraph per line, whitespace kept.
                    for line in content.trim_matches('\n').split('\n') {
                        self.start(ctx);
                        self.push(
                            line.to_string(),
                            &Fmt {
                                attrs: RunAttrs {
                                    font: Some("Courier New".into()),
                                    ..Default::default()
                                },
                                ..Default::default()
                            },
                        );
                        self.end();
                    }
                }
                BlockElement::Table { rows, .. } => {
                    for row in rows {
                        let mut ctx = ctx.clone();
                        ctx.list = None;
                        ctx.style_id = None;
                        self.start(&ctx);
                        for (i, cell) in row.cells.iter().enumerate() {
                            if i > 0 {
                                self.push("\t".to_string(), &Fmt::default());
                            }
                            self.cell(
                                &cell.content,
                                &Fmt {
                                    bold: row.is_header,
                                    ..Default::default()
                                },
                            );
                        }
                        self.end();
                    }
                }
                BlockElement::HorizontalRule => {}
                BlockElement::RawHtml { tag, content } => {
                    // What the parser did not recognise: its text, as a paragraph — Office's
                    // namespaced elements (shapes, the document settings block) are nothing.
                    if tag.contains(':')
                        || matches!(
                            tag.as_str(),
                            "xml"
                                | "noscript"
                                | "script"
                                | "style"
                                | "head"
                                | "title"
                                | "iframe"
                                | "object"
                                | "embed"
                                | "applet"
                                | "svg"
                                | "math"
                                | "select"
                                | "textarea"
                                | "button"
                                | "canvas"
                                | "video"
                                | "audio"
                                | "frame"
                                | "frameset"
                                | "colgroup"
                                | "xmp"
                                | "form"
                        )
                    {
                        continue;
                    }
                    self.start(ctx);
                    self.text(content, &Fmt::default());
                    self.end();
                }
            }
        }
    }

    fn list(&mut self, items: &[ListItem], kind: ListKind, id: &Option<String>, ctx: &ParaCtx) {
        // A hoisted nested list carries its level in the id the pre-pass gave it.
        let level = id
            .as_deref()
            .and_then(|i| i.strip_prefix("wo-level-"))
            .and_then(|d| d.parse::<u8>().ok())
            .unwrap_or(0);
        for item in items {
            let mut ctx = ctx.clone();
            ctx.style_id = None;
            ctx.list = Some((kind, level));
            self.start(&ctx);
            self.inline(&item.content, &Fmt::default());
            // An item without text is none (the empty one a split list re-opens with).
            self.end_marked(!item.content.iter().any(|el| match el {
                InlineElement::Text { text, .. } => {
                    !text.chars().all(|c| matches!(c, ' ' | '\t' | '\n' | '\r'))
                }
                _ => true,
            }));
        }
    }

    /// A table cell's inline content, flattened: a `<br>` inside is a space.
    fn cell(&mut self, content: &[InlineElement], fmt: &Fmt) {
        for el in content {
            match el {
                InlineElement::LineBreak => self.push(" ".to_string(), fmt),
                InlineElement::Image { .. } => {}
                other => self.inline(std::slice::from_ref(other), fmt),
            }
        }
    }

    fn inline(&mut self, elements: &[InlineElement], fmt: &Fmt) {
        for el in elements {
            match el {
                InlineElement::Text { text, style } => {
                    let Some(style) = style else {
                        self.text(text, fmt);
                        continue;
                    };
                    if style.contains("mso-list:Ignore") {
                        // Word's list marker glyph: the list itself says it.
                        continue;
                    }
                    let mut fmt = fmt.clone();
                    apply_css(&mut fmt, style);
                    if style.contains("mso-spacerun:yes") || style.contains("mso-tab-nbsp") {
                        // Word's way of writing a blank that must not collapse.
                        self.push(text.replace(' ', "\u{a0}"), &fmt);
                    } else {
                        self.text(text, &fmt);
                    }
                }
                InlineElement::Bold { content } => self.inline(
                    content,
                    &Fmt {
                        bold: true,
                        ..fmt.clone()
                    },
                ),
                InlineElement::Italic { content } => self.inline(
                    content,
                    &Fmt {
                        italic: true,
                        ..fmt.clone()
                    },
                ),
                InlineElement::Underline { content } => self.inline(
                    content,
                    &Fmt {
                        underline: true,
                        ..fmt.clone()
                    },
                ),
                InlineElement::Strikethrough { content } => self.inline(
                    content,
                    &Fmt {
                        strike: true,
                        ..fmt.clone()
                    },
                ),
                // The model's run attributes carry no script position; the text stays.
                InlineElement::Subscript { content } | InlineElement::Superscript { content } => {
                    self.inline(content, fmt)
                }
                InlineElement::Code { content } => self.push(
                    content.clone(),
                    &Fmt {
                        attrs: RunAttrs {
                            font: Some("Courier New".into()),
                            ..Default::default()
                        },
                        ..fmt.clone()
                    },
                ),
                InlineElement::Link { href, content, .. } => {
                    let href = href.trim();
                    let link = (!href.is_empty()
                        && !href.starts_with('#')
                        && !href
                            .split(':')
                            .next()
                            .unwrap_or("")
                            .eq_ignore_ascii_case("javascript"))
                    .then(|| href.to_string());
                    self.inline(
                        content,
                        &Fmt {
                            link,
                            ..fmt.clone()
                        },
                    );
                }
                InlineElement::Image { .. } => {}
                InlineElement::LineBreak => {
                    // A line break starts a paragraph with the same formatting, as the
                    // plain-text paste does.
                    let ctx = self
                        .cur
                        .as_ref()
                        .map(|(c, _, _)| c.clone())
                        .unwrap_or_default();
                    self.end();
                    self.start(&ctx);
                }
                InlineElement::Comment { content, .. }
                | InlineElement::ContentControl { content, .. } => self.inline(content, fmt),
                InlineElement::Field { .. } => {}
            }
        }
    }

    /// Text as the browser shows it: runs of blanks as one space, none at a paragraph's edge.
    fn text(&mut self, text: &str, fmt: &Fmt) {
        let mut pending = false;
        for c in text.chars() {
            if matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{b}' | '\u{c}') {
                pending = true;
                continue;
            }
            if pending {
                self.space(fmt);
                pending = false;
            }
            self.push(c.to_string(), fmt);
        }
        if pending {
            self.space(fmt);
        }
    }

    /// A collapsible blank: kept only after text of the paragraph (the next char shows
    /// whether one follows).
    fn space(&mut self, fmt: &Fmt) {
        if let Some((_, _, runs)) = &self.cur
            && !runs.is_empty()
        {
            self.push(" ".to_string(), fmt);
        }
    }

    /// Text verbatim; a run that matches the last one continues it.
    fn push(&mut self, text: String, fmt: &Fmt) {
        let Some((_, _, runs)) = &mut self.cur else {
            return;
        };
        if let Some(last) = runs.last_mut()
            && last.attrs == fmt.attrs()
            && last.link == fmt.link
        {
            last.text.push_str(&text);
            return;
        }
        runs.push(PasteRun {
            text,
            attrs: fmt.attrs(),
            link: fmt.link.clone(),
        });
    }

    fn start(&mut self, ctx: &ParaCtx) {
        self.end();
        self.cur = Some((
            ctx.clone(),
            PasteParagraph {
                style_id: ctx.style_id.clone(),
                props: ctx.props.clone(),
                list: ctx.list,
                runs: Vec::new(),
            },
            Vec::new(),
        ));
    }

    fn end(&mut self) {
        self.end_marked(false);
    }

    /// The paragraph closes: a blank at its end goes, with a run emptied by it.
    fn end_marked(&mut self, loose: bool) {
        let Some((_, mut block, mut runs)) = self.cur.take() else {
            return;
        };
        if let Some(last) = runs.last_mut() {
            last.text = last.text.trim_end_matches(' ').to_string();
        }
        runs.retain(|r| !r.text.is_empty());
        block.runs = runs;
        self.out.push(Draft { block, loose });
    }
}

fn is_loose(content: &[InlineElement]) -> bool {
    !content.is_empty()
        && content.iter().all(|el| matches!(el, InlineElement::Text { text, .. } if text.chars().all(|c| matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{b}' | '\u{c}'))))
}

fn text_align(value: &str) -> Option<TextAlignment> {
    Some(match value.trim().to_ascii_lowercase().as_str() {
        "left" | "start" => TextAlignment::Left,
        "center" => TextAlignment::Center,
        "right" | "end" => TextAlignment::Right,
        "justify" => TextAlignment::Both,
        _ => return None,
    })
}

/// The pre-pass's marker of a Word list paragraph: `wo-list-bullet-1`.
fn word_list_class(class: &str) -> Option<(ListKind, u8)> {
    let word = class
        .split_whitespace()
        .find(|w| w.starts_with("wo-list-"))?;
    let mut parts = word.trim_start_matches("wo-list-").split('-');
    let kind = match parts.next()? {
        "bullet" => ListKind::Bullet,
        "number" => ListKind::Number,
        _ => return None,
    };
    Some((kind, parts.next()?.parse::<u8>().ok()?))
}

/// A `style` attribute over the inline formatting in effect.
fn apply_css(fmt: &mut Fmt, css: &str) {
    for (prop, value) in css_declarations(css) {
        let v = value.trim().to_ascii_lowercase();
        match prop.trim().to_ascii_lowercase().as_str() {
            "font-weight" => fmt.bold = is_bold(&v) || fmt.bold && v != "normal" && v != "lighter",
            "font-style" => {
                fmt.italic = (v == "italic" || v == "oblique") || fmt.italic && v != "normal"
            }
            "text-decoration" | "text-decoration-line" => {
                if v.contains("underline") {
                    fmt.underline = true;
                }
                if v.contains("line-through") || v.contains("strike") {
                    fmt.strike = true;
                }
            }
            "font-size" => {
                if let Some(pt) = css_pt(&v, fmt.attrs.font_size) {
                    fmt.attrs.font_size = Some((pt * 2.0).round().max(2.0) as u32);
                }
            }
            "font-family" => {
                if let Some(first) = value.split(',').next() {
                    let family = first.trim().trim_matches(['"', '\'']).trim();
                    if !family.is_empty() && !family.eq_ignore_ascii_case("inherit") {
                        fmt.attrs.font = Some(family.to_string());
                    }
                }
            }
            "color" => fmt.attrs.color = css_color(&v),
            "background" | "background-color" => {
                fmt.attrs.highlight = css_color(&v).filter(|c| c != "FFFFFF");
            }
            _ => {}
        }
    }
}
