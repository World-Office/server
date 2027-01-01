//! MathML — what the ODF lane embeds (`math:math` inside `office:text`).
//! The ODT save leg writes real MathML so the file is a genuine math
//! document for any ODF consumer; the round trip itself carries the source
//! OMML verbatim alongside (see the `wo:omml` attribute the wo-odf
//! serializer emits — the lossless lane, the same house pattern as the
//! docx side's verbatim run capture).

use super::model::Equation;
use super::omml::escape_xml;

/// The MathML namespace prefix the ODF serializer declares.
pub const MATHML_PREFIX: &str = "math";

fn txt(s: &str, out: &mut String) {
    // an identifier-ish run: letters as math:mi, digits as math:mn,
    // everything else as math:mo — the pragmatic MathML three-way split.
    let mut token = String::new();
    let mut kind: u8 = 0; // 1 = letter, 2 = digit, 0 = other
    let flush = |token: &mut String, kind: &mut u8, out: &mut String| {
        if token.is_empty() {
            return;
        }
        let tag = match *kind {
            1 => "mi",
            2 => "mn",
            _ => "mo",
        };
        out.push_str(&format!(
            "<math:{}>{}</math:{}>",
            tag,
            escape_xml(token),
            tag
        ));
        token.clear();
        *kind = 0;
    };
    for c in s.chars() {
        let k: u8 = if c.is_alphabetic() {
            1
        } else if c.is_ascii_digit() {
            2
        } else {
            0
        };
        if k != kind && kind != 0 {
            flush(&mut token, &mut kind, out);
        }
        kind = k;
        token.push(c);
    }
    flush(&mut token, &mut kind, out);
}

/// MathML for one element (inside the `math:math` wrapper).
fn write_ml(e: &Equation, out: &mut String) {
    match e {
        Equation::Text(s) => txt(s, out),
        Equation::Group(parts) => {
            out.push_str("<math:mrow>");
            for p in parts {
                write_ml(p, out);
            }
            out.push_str("</math:mrow>");
        }
        Equation::Frac(a, b) => {
            out.push_str("<math:mfrac><math:mrow>");
            write_ml(a, out);
            out.push_str("</math:mrow><math:mrow>");
            write_ml(b, out);
            out.push_str("</math:mrow></math:mfrac>");
        }
        Equation::Sub(a, b) => {
            out.push_str("<math:msub><math:mrow>");
            write_ml(a, out);
            out.push_str("</math:mrow><math:mrow>");
            write_ml(b, out);
            out.push_str("</math:mrow></math:msub>");
        }
        Equation::Sup(a, b) => {
            out.push_str("<math:msup><math:mrow>");
            write_ml(a, out);
            out.push_str("</math:mrow><math:mrow>");
            write_ml(b, out);
            out.push_str("</math:mrow></math:msup>");
        }
        Equation::SubSup(a, b, c) => {
            out.push_str("<math:msubsup><math:mrow>");
            write_ml(a, out);
            out.push_str("</math:mrow><math:mrow>");
            write_ml(b, out);
            out.push_str("</math:mrow><math:mrow>");
            write_ml(c, out);
            out.push_str("</math:mrow></math:msubsup>");
        }
        Equation::Radical { degree, e } => match degree {
            None => {
                out.push_str("<math:msqrt><math:mrow>");
                write_ml(e, out);
                out.push_str("</math:mrow></math:msqrt>");
            }
            Some(d) => {
                out.push_str("<math:mroot><math:mrow>");
                write_ml(e, out);
                out.push_str("</math:mrow><math:mrow>");
                write_ml(d, out);
                out.push_str("</math:mrow></math:mroot>");
            }
        },
        Equation::Matrix(rows) => {
            out.push_str("<math:mtable>");
            for row in rows {
                out.push_str("<math:mtr>");
                for cell in row {
                    out.push_str("<math:mtd><math:mrow>");
                    write_ml(cell, out);
                    out.push_str("</math:mrow></math:mtd>");
                }
                out.push_str("</math:mtr>");
            }
            out.push_str("</math:mtable>");
        }
        Equation::Nary { chr, sub, sup, e } => {
            out.push_str("<math:mrow><math:mo>");
            out.push_str(&escape_xml(&chr.to_string()));
            out.push_str("</math:mo>");
            if let (Some(s), Some(p)) = (sub, sup) {
                out.push_str("<math:msubsup><math:mrow></math:mrow><math:mrow>");
                write_ml(s, out);
                out.push_str("</math:mrow><math:mrow>");
                write_ml(p, out);
                out.push_str("</math:mrow></math:msubsup>");
            }
            write_ml(e, out);
            out.push_str("</math:mrow>");
        }
        Equation::Accent { chr, e } => {
            out.push_str("<math:mover><math:mrow>");
            write_ml(e, out);
            out.push_str("</math:mrow><math:mo>");
            out.push_str(&escape_xml(&chr.to_string()));
            out.push_str("</math:mo></math:mover>");
        }
        Equation::LimLow(a, b) => {
            out.push_str("<math:munder><math:mrow>");
            write_ml(a, out);
            out.push_str("</math:mrow><math:mrow>");
            write_ml(b, out);
            out.push_str("</math:mrow></math:munder>");
        }
    }
}

/// The `math:math` element for an equation, namespace declared on the
/// element itself (no dependency on the document root's declarations).
pub fn to_mathml(e: &Equation, display: bool) -> String {
    let mut inner = String::new();
    write_ml(e, &mut inner);
    if display {
        format!(
            "<math:math xmlns:math=\"http://www.w3.org/1998/Math/MathML\" \
             math:display=\"block\">{inner}</math:math>"
        )
    } else {
        format!(
            "<math:math xmlns:math=\"http://www.w3.org/1998/Math/MathML\">{inner}</math:math>"
        )
    }
}

/// The characters of a `math:*` fragment (every element's text, in order,
/// with the fraction bar between an `math:mfrac`'s two children) — the
/// plain-text fallback for a foreign ODT whose math carries no `wo:omml`
/// source attribute.
pub fn mathml_linear(mathml: &str) -> String {
    let mut out = String::new();
    // one slot per open `math:mfrac`: has the bar between its children
    // been emitted yet?
    let mut fracs: Vec<bool> = Vec::new();
    let mut i = 0usize;
    let bytes = mathml.as_bytes();
    while i < bytes.len() {
        match mathml[i..].find('<') {
            None => break,
            Some(k) => {
                let open_start = i + k;
                let close = match mathml[open_start..].find('>') {
                    None => break,
                    Some(c) => open_start + c,
                };
                // text before the tag
                out.push_str(mathml[i..open_start].trim());
                if mathml[open_start..].starts_with("</") {
                    // a closing tag: pop the element it closes; a fraction
                    // whose first child just closed takes its bar here
                    let name = mathml[open_start + 2..close].trim();
                    if let Some(top) = fracs.last_mut() {
                        if name == "math:mrow" && !*top {
                            out.push('/');
                            *top = true;
                        } else if name == "math:mfrac" {
                            fracs.pop();
                        }
                    }
                    i = close + 1;
                    continue;
                }
                if mathml[open_start..close].ends_with('/') {
                    // self-closing: no children to track
                    i = close + 1;
                    continue;
                }
                if mathml[open_start + 1..close].trim() == "math:mfrac" {
                    fracs.push(false);
                }
                // skip the open tag; its content is visited by the loop
                i = close + 1;
            }
        }
    }
    out
}
