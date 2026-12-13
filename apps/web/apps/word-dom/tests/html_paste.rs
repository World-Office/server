//! Rich paste, the HTML half — natively: what a web page and Word put on the clipboard, as
//! the paragraphs the engine pastes, and the ops that insert them. The browser half (the
//! paste event, one Undo step, the DOM) is gate/richpaste.cjs.
use wo_ooxml::model::{DocxBlock, DocxBody, DocxParagraph, DocxRun, TextAlignment, UnderlineType};
use wo_ooxml_ops::paste::{apply_plan, paste_ops};
use wo_ooxml_ops::{DocModel, DocOp, ListKind, RichPaste, RunAttrs};
use wo_word_dom::html_paste::{html_to_paste, normalize, rich_or_plain};

const WEB_SNIPPET: &str = "<b>Bold</b> and <a href=\"https://example.com/\">a link</a>.";

const WEB_PAGE: &str = "<!DOCTYPE html><html><body><!--StartFragment--><h2>Heading</h2>\n<p>Para with <a href=\"https://example.com\">link</a></p><ul><li>Item <b>one</b></li><li>two<ul><li>two.a</li></ul></li></ul><!--EndFragment--></body></html>";

/// What Word puts on the clipboard: unquoted attributes, revealed conditional comments,
/// `<o:p>` placeholders, lists as styled paragraphs whose kind is in the `@list` rules.
const WORD: &str = "<html xmlns:o=\"urn:schemas-microsoft-com:office:office\" xmlns:w=\"urn:schemas-microsoft-com:office:word\">\n<head><meta http-equiv=Content-Type content=\"text/html; charset=utf-8\">\n<style>\n@list l0:level1\n\t{mso-level-start-at:1;\n\tmso-level-number-format:bullet;\n\tmso-level-text:\\F0B7;}\n@list l1:level1\n\t{mso-level-start-at:1;\n\tmso-level-number-format:decimal;\n\tmso-level-text:\"%1.\";}\np.MsoNormal, li.MsoNormal, div.MsoNormal\n\t{margin:0cm;font-size:11pt;font-family:\"Calibri\",sans-serif;}\n</style></head>\n<body lang=EN-GB style='tab-interval:.5in'><div class=WordSection1>\n<p class=MsoNormal><b>Bold</b> and <i>italic</i><o:p></o:p></p>\n<p class=MsoListParagraph style='margin-top:0cm;margin-right:0cm;margin-bottom:0cm;margin-left:36.0pt;text-indent:-18.0pt;mso-list:l0 level1 lfo1'><![if !supportLists]><span style='font-family:Symbol;mso-fareast-font-family:Symbol;mso-bidi-font-family:Symbol'><span style='mso-list:Ignore'>·<span style='font:7.0pt \"Times New Roman\"'>&nbsp;&nbsp;&nbsp;</span></span></span><![endif]>Bullet item<o:p></o:p></p>\n<p class=MsoListParagraph style='margin-left:36.0pt;text-indent:-18.0pt;mso-list:l1 level1 lfo2'><![if !supportLists]><span style='mso-list:Ignore'>1.<span style='font:7.0pt \"Times New Roman\"'>&nbsp;&nbsp;&nbsp;</span></span><![endif]>Numbered item<o:p></o:p></p>\n<p class=MsoNormal><span style='font-family:\"Calibri\",sans-serif;color:#1F497D'>Third</span> <a href=\"https://example.com/page\">page</a> para<o:p></o:p></p>\n</div></body></html>";

fn para(text: &str) -> DocxParagraph {
    DocxParagraph {
        runs: vec![DocxRun {
            text: text.to_string(),
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn body_of(paras: Vec<DocxParagraph>) -> DocxBody {
    let mut body = DocxBody::new();
    body.blocks = paras.into_iter().map(DocxBlock::Paragraph).collect();
    body
}

fn texts(body: &DocxBody) -> Vec<String> {
    body.blocks
        .iter()
        .map(|b| match b {
            DocxBlock::Paragraph(p) => p.runs.iter().map(|r| r.text.as_str()).collect(),
            _ => String::new(),
        })
        .collect()
}

fn paras(body: &DocxBody) -> Vec<&DocxParagraph> {
    body.blocks
        .iter()
        .map(|b| match b {
            DocxBlock::Paragraph(p) => p,
            _ => panic!("expected a paragraph"),
        })
        .collect()
}

#[test]
fn a_web_snippet_keeps_its_bold_and_its_link() {
    let paste = html_to_paste(WEB_SNIPPET).expect("text");
    assert_eq!(paste.text(), "Bold and a link.");
    let runs = &paste.paragraphs[0].runs;
    assert_eq!(
        runs.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(),
        ["Bold", " and ", "a link", "."]
    );
    assert_eq!(
        runs[0].attrs,
        RunAttrs {
            bold: Some(true),
            ..Default::default()
        }
    );
    assert_eq!(runs[1].attrs, RunAttrs::default());
    assert_eq!(runs[2].link.as_deref(), Some("https://example.com/"));
    assert_eq!(
        runs[2].attrs,
        RunAttrs::default(),
        "the link's look is the engine's (SetLink)"
    );
    // Inline content only: no paragraph formatting of its own.
    assert!(!paste.paragraphs[0].formatted());
}

#[test]
fn a_web_page_keeps_its_heading_and_its_list_items() {
    let paste = html_to_paste(WEB_PAGE).expect("text");
    let texts: Vec<String> = paste.paragraphs.iter().map(|p| p.text()).collect();
    assert_eq!(
        texts,
        ["Heading", "Para with link", "Item one", "two", "two.a"]
    );
    assert_eq!(paste.paragraphs[0].style_id.as_deref(), Some("Heading2"));
    assert_eq!(
        paste.paragraphs[1].runs[1].link.as_deref(),
        Some("https://example.com")
    );
    assert_eq!(paste.paragraphs[2].list, Some((ListKind::Bullet, 0)));
    assert_eq!(
        paste.paragraphs[2].runs[1].attrs.bold,
        Some(true),
        "Item <b>one</b>"
    );
    assert_eq!(paste.paragraphs[3].list, Some((ListKind::Bullet, 0)));
    assert_eq!(
        paste.paragraphs[4].list,
        Some((ListKind::Bullet, 1)),
        "the nested list is one level down"
    );
    assert!(paste.paragraphs[4].formatted());
}

#[test]
fn a_numbered_web_list_is_a_numbered_list() {
    let paste = html_to_paste("<ol start=\"3\"><li>third</li><li>fourth</li></ol>").expect("text");
    assert_eq!(paste.paragraphs.len(), 2);
    assert!(
        paste
            .paragraphs
            .iter()
            .all(|p| p.list == Some((ListKind::Number, 0)))
    );
}

#[test]
fn word_html_keeps_bold_italic_the_lists_and_the_paragraphs() {
    let paste = html_to_paste(WORD).expect("text");
    let texts: Vec<String> = paste.paragraphs.iter().map(|p| p.text()).collect();
    assert_eq!(
        texts,
        [
            "Bold and italic",
            "Bullet item",
            "Numbered item",
            "Third page para"
        ]
    );
    // Bold and italic as their own runs.
    let first = &paste.paragraphs[0].runs;
    assert_eq!(first[0].text, "Bold");
    assert_eq!(first[0].attrs.bold, Some(true));
    assert_eq!(first[1].text, " and ");
    assert_eq!(first[1].attrs, RunAttrs::default());
    assert_eq!(first[2].text, "italic");
    assert_eq!(first[2].attrs.italic, Some(true));
    // The marker glyphs are not text; the lists are lists, by the `@list` rules.
    assert_eq!(paste.paragraphs[1].list, Some((ListKind::Bullet, 0)));
    assert_eq!(paste.paragraphs[2].list, Some((ListKind::Number, 0)));
    // Word's span CSS: the font and colour; the link is a link.
    let third = &paste.paragraphs[3].runs;
    assert_eq!(third[0].text, "Third");
    assert_eq!(third[0].attrs.font.as_deref(), Some("Calibri"));
    assert_eq!(third[0].attrs.color.as_deref(), Some("1F497D"));
    assert_eq!(third[2].link.as_deref(), Some("https://example.com/page"));
}

#[test]
fn a_word_list_without_its_stylesheet_reads_its_marker_glyph() {
    let bullet = "<p class=MsoListParagraph style='mso-list:l0 level1 lfo1'><![if !supportLists]><span style='mso-list:Ignore'>·<span style='font:7.0pt \"Times New Roman\"'>&nbsp;</span></span><![endif]>dot</p>";
    let number = "<p class=MsoListParagraph style='mso-list:l1 level2 lfo2'><![if !supportLists]><span style='mso-list:Ignore'>a)<span style='font:7.0pt \"Times New Roman\"'>&nbsp;</span></span><![endif]>letter</p>";
    let paste = html_to_paste(&format!("{bullet}{number}")).expect("text");
    assert_eq!(paste.paragraphs[0].text(), "dot");
    assert_eq!(paste.paragraphs[0].list, Some((ListKind::Bullet, 0)));
    assert_eq!(paste.paragraphs[1].text(), "letter");
    // A letter is not a digit: the glyph rule reads a bullet (the stylesheet would say).
    assert_eq!(paste.paragraphs[1].list, Some((ListKind::Bullet, 1)));
}

#[test]
fn loose_inline_content_keeps_its_formatting() {
    // Chrome and old pages put inline elements straight into a <div> or the body.
    let paste = html_to_paste(
        "<div><b>bold</b> and <a href=\"/x\">link</a></div><div>second <i>line</i></div>",
    )
    .expect("text");
    let texts: Vec<String> = paste.paragraphs.iter().map(|p| p.text()).collect();
    assert_eq!(texts, ["bold and link", "second line"]);
    assert_eq!(paste.paragraphs[0].runs[0].attrs.bold, Some(true));
    assert_eq!(paste.paragraphs[0].runs[2].link.as_deref(), Some("/x"));
    let second = &paste.paragraphs[1].runs;
    assert_eq!(
        second.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(),
        ["second ", "line"]
    );
    assert_eq!(second[1].attrs.italic, Some(true));
}

#[test]
fn spans_carry_their_css_and_keep_their_blanks() {
    let html = "<p><span style=\"font-family:Arial;font-size:14pt;font-weight:700\">Bold</span> <span style=\"font-style:italic\">it</span> <span style=\"text-decoration:underline\">u</span> <span style=\"color:#ff0000\">red</span> <span style=\"font-size:24px\">big</span> <span style=\"font-weight:bold\">bold <a href=\"/x\">link</a></span> <font color=\"blue\" size=\"6\" face=\"Courier New\">font</font> <span style=\"background-color: #ffff00\">mark</span></p>";
    let paste = html_to_paste(html).expect("text");
    let p = &paste.paragraphs[0];
    assert_eq!(p.text(), "Bold it u red big bold link font mark");
    let run = |t: &str| {
        p.runs
            .iter()
            .find(|r| r.text == t)
            .unwrap_or_else(|| panic!("run {t}"))
    };
    assert_eq!(
        run("Bold").attrs,
        RunAttrs {
            bold: Some(true),
            font: Some("Arial".into()),
            font_size: Some(28),
            ..Default::default()
        }
    );
    assert_eq!(run("it").attrs.italic, Some(true));
    assert_eq!(run("u").attrs.underline, Some(UnderlineType::Single));
    assert_eq!(run("red").attrs.color.as_deref(), Some("FF0000"));
    assert_eq!(
        run("big").attrs.font_size,
        Some(36),
        "24px = 18pt = 36 half-points"
    );
    // The nested link inside a bold span survives (the span became a <b>).
    assert_eq!(run("link").attrs.bold, Some(true));
    assert_eq!(run("link").link.as_deref(), Some("/x"));
    assert_eq!(
        run("font").attrs,
        RunAttrs {
            font: Some("Courier New".into()),
            font_size: Some(48),
            color: Some("0000FF".into()),
            ..Default::default()
        }
    );
    assert_eq!(run("mark").attrs.highlight.as_deref(), Some("FFFF00"));
    // A span whose text starts with a blank (Google Docs and friends): the blank stays.
    let google = "<span style=\"font-family: Arial; font-size: 14pt; font-weight: 700;\">Hello</span><span style=\"font-family: Arial; font-size: 14pt;\"> world</span>";
    assert_eq!(html_to_paste(google).unwrap().text(), "Hello world");
}

#[test]
fn whitespace_collapses_as_the_browser_shows_it_and_nbsp_stays() {
    let paste = html_to_paste("<p>\n  a&nbsp;b  and   c\n</p><p>   </p><p>next</p>").expect("text");
    let texts: Vec<String> = paste.paragraphs.iter().map(|p| p.text()).collect();
    assert_eq!(
        texts,
        ["a\u{a0}b and c", "next"],
        "blanks collapse, edge blanks go, a blank paragraph between blocks is none"
    );
    assert_eq!(html_to_paste("<p>a<br>b</p>").unwrap().text(), "a\nb");
    assert_eq!(
        html_to_paste("<pre>line  one\n  line two</pre>")
            .unwrap()
            .text(),
        "line  one\n  line two"
    );
}

#[test]
fn tables_become_one_paragraph_per_row() {
    let paste = html_to_paste("<table><thead><tr><th>H1</th><th>H2</th></tr></thead><tbody><tr><td>a<br>b</td><td><i>c</i></td></tr></tbody></table>").expect("text");
    let texts: Vec<String> = paste.paragraphs.iter().map(|p| p.text()).collect();
    assert_eq!(texts, ["H1\tH2", "a b\tc"]);
    assert_eq!(
        paste.paragraphs[0].runs[0].attrs.bold,
        Some(true),
        "a header row is bold"
    );
    let c = paste.paragraphs[1]
        .runs
        .iter()
        .find(|r| r.text == "c")
        .expect("cell c");
    assert_eq!(c.attrs.italic, Some(true));
}

#[test]
fn paragraph_formatting_comes_from_the_style_or_the_align_attribute() {
    let paste = html_to_paste("<p align=center>centered</p><blockquote><p style=\"text-align: right\">quoted</p></blockquote><h1>Title</h1>").expect("text");
    let p = &paste.paragraphs;
    assert_eq!(p[0].props.alignment, Some(TextAlignment::Center));
    assert_eq!(p[1].props.alignment, Some(TextAlignment::Right));
    assert_eq!(
        p[1].props.indent_left,
        Some(720),
        "a blockquote is indented"
    );
    assert_eq!(p[2].style_id.as_deref(), Some("Heading1"));
    assert!(p[2].formatted());
}

#[test]
fn html_without_text_is_no_paste_and_the_plain_text_takes_over() {
    assert!(html_to_paste("<p><img src=\"x.png\" alt=\"\"></p>").is_none());
    assert!(html_to_paste("").is_none());
    assert!(html_to_paste("<p>   </p>").is_none());
    let paste = rich_or_plain(Some("<p><img src=\"x.png\"></p>"), "a\nb");
    assert_eq!(paste, RichPaste::plain("a\nb"));
    assert_eq!(rich_or_plain(None, "x").text(), "x");
    assert_eq!(
        rich_or_plain(Some(WEB_SNIPPET), "Bold and a link.").text(),
        "Bold and a link."
    );
    assert!(
        rich_or_plain(Some(WEB_SNIPPET), "").paragraphs[0].runs[0]
            .attrs
            .bold
            .is_some()
    );
}

#[test]
fn the_pre_pass_makes_clipboard_html_xml() {
    let n = normalize(WEB_SNIPPET);
    assert_eq!(
        n,
        "<html><body><p><b>Bold</b> and <a href=\"https://example.com/\">a link</a>.</p></body></html>"
    );
    let n = normalize(WORD);
    assert!(
        n.starts_with("<html xmlns:o="),
        "the document keeps its root and namespaces"
    );
    assert!(
        n.contains("<body lang=\"EN-GB\""),
        "unquoted attributes are quoted"
    );
    assert!(!n.contains("<![if"), "revealed conditional comments go");
    assert!(!n.contains("o:p"), "Word's paragraph placeholders go");
    assert!(
        !n.contains("@list"),
        "the stylesheet's text goes (its list rules were read)"
    );
    assert!(
        n.contains("<div class=\"wo-list-bullet-0\"><p class=\"MsoListParagraph\""),
        "Word's list paragraph is marked"
    );
    assert!(n.contains("<div class=\"wo-list-number-0\"><p class=\"MsoListParagraph\""));
    assert!(
        n.ends_with("</div></body></html>"),
        "everything the document left open is closed: {n}"
    );
    let n = normalize("<div>a</div>\n<div>b</div>");
    assert!(
        n.contains("</div><div>"),
        "blanks between blocks are nothing"
    );
}

#[test]
fn a_pasted_web_page_lands_through_the_engine_and_undoes_in_one_step() {
    // The whole path the editor drives: HTML → paragraphs → ops → model, the inverses back.
    let paste = rich_or_plain(Some(WEB_PAGE), "whatever the plain text says");
    let mut body = body_of(vec![para("Notes:")]);
    let plan = paste_ops(paras(&body)[0], 0, 6, &paste, &body.hyperlink_rels).expect("plan");
    let inverses = apply_plan(&mut body, &plan).expect("applies");
    assert_eq!(
        texts(&body),
        [
            "Notes:",
            "Heading",
            "Para with link",
            "Item one",
            "two",
            "two.a"
        ]
    );
    assert_eq!(paras(&body)[1].style_id.as_deref(), Some("Heading2"));
    assert!(paras(&body)[3].properties.num_id.is_some(), "a list item");
    assert!(
        paras(&body)[2].runs[1].hyperlink_rid.is_some(),
        "the link is a hyperlink"
    );
    assert_eq!(plan.caret, (5, 5));
    // One history entry: the inverses back to front give the document as it was.
    let mut model = DocModel { body: &mut body };
    for op in inverses.iter().rev() {
        model.apply(op).expect("undo applies");
    }
    assert_eq!(texts(&body), ["Notes:"]);
    assert_eq!(paras(&body)[0].properties.num_id, None);
    assert!(paras(&body)[0].style_id.is_none());
    assert!(body.blocks.len() == 1);
    let _ = DocOp::InsertText {
        para: 0,
        char: 0,
        text: String::new(),
    };
}
