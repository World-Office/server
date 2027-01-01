//! The linear notation — what the equation dialog's input takes and what
//! the equation family renders (`x^2_1`, `sqrt(x+1)`, `(a+b)/(c-d)`,
//! `matrix(a,b;c,d)`, `integral_0^1 x dx`, `hat x + bar y`,
//! `lim_(x to 0) x`, `sum_(i=1)^n i`, `a plus or minus b`). One parser,
//! used by the dialog (live preview) and by the engine's `insert-equation`
//! op (the OMML the model stores).

use super::model::Equation;

/// Word-triggered structure, longest match first. A word only fires on a
/// word boundary (a letter/digit before or an identifier continuing after
/// keeps it text: `sin(x)` is text, `spi` is not pi).
const SYMBOL_WORDS: &[(&str, &str)] = &[
    ("plus or minus", "±"),
    ("infinity", "∞"),
    ("times", "×"),
    ("cdot", "·"),
    ("div", "÷"),
    ("alpha", "α"),
    ("beta", "β"),
    ("gamma", "γ"),
    ("delta", "δ"),
    ("epsilon", "ε"),
    ("theta", "θ"),
    ("lambda", "λ"),
    ("mu", "μ"),
    ("pi", "π"),
    ("phi", "φ"),
    ("omega", "ω"),
    ("ne", "≠"),
    ("le", "≤"),
    ("ge", "≥"),
    ("to", "→"),
];

/// Accent words: the word plus the combining mark that renders over the
/// next atom (`hat x`, `bar y`, `vec v`, `tilde n`, `dot m`, `ddot s`).
const ACCENT_WORDS: &[(&str, char)] = &[
    ("hat", '\u{302}'),
    ("bar", '\u{304}'),
    ("vec", '\u{20D7}'),
    ("tilde", '\u{303}'),
    ("dot", '\u{307}'),
    ("ddot", '\u{308}'),
];

struct Parser<'a> {
    s: &'a str,
    pos: usize,
}

/// Parse the linear notation into the equation tree. Total: anything the
/// grammar does not recognize stays the text it is (an input is never
/// refused — the equation family's surfaces all take the same linear form).
pub fn parse_linear(input: &str) -> Equation {
    if input.is_empty() {
        return Equation::Text(String::new());
    }
    let mut p = Parser { s: input, pos: 0 };
    let e = p.sequence(Stop::End);
    if p.pos < p.s.len() {
        // an unbalanced `)` — the rest stays text
        Equation::Group(vec![e, Equation::Text(p.s[p.pos..].to_string())])
    } else {
        e
    }
}

/// `sequence(stop)` reasons: `End` runs to the input's end; `Paren` stops
/// at a closing paren (the caller consumes it); `Cell` stops at the
/// matrix row/cell separators too.
#[derive(Clone, Copy, PartialEq)]
enum Stop {
    End,
    Paren,
    Cell,
}
use Stop::{Cell, Paren};

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

impl<'a> Parser<'a> {
    fn at(&self, word: &str) -> bool {
        self.s[self.pos..].starts_with(word)
            && (self.pos == 0 || !is_word_char(self.s[..self.pos].chars().last().unwrap()))
            && !self.s[self.pos + word.len()..]
                .chars()
                .next()
                .map_or(false, |c| c.is_ascii_alphabetic())
    }

    /// The equation inside a balanced group (the outer parens consumed).
    fn group(&mut self) -> Equation {
        self.pos += 1; // (
        let inner = self.sequence(Paren);
        self.pos += 1; // )
        inner
    }

    /// One script operand: a balanced group, or a maximal identifier token
    /// (digits/letters only — `_` and `^` are script triggers, not token
    /// characters, so `x^2_1` reads two scripts).
    fn operand(&mut self) -> Equation {
        if self.s[self.pos..].starts_with('(') {
            return self.group();
        }
        let rest = &self.s[self.pos..];
        let take: usize = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .map(char::len_utf8)
            .sum();
        self.pos += take.max(1); // a bare trigger (^ at eos) consumes nothing
        Equation::Text(rest[..take].to_string())
    }

    /// Attach a script (`_`/`^`) to the previous part, upgrading an
    /// existing script to `SubSup` when the other kind follows.
    fn script(&mut self, parts: &mut Vec<Equation>, sup: bool) {
        let sub_e = self.operand();
        let base = parts.pop().unwrap_or(Equation::Text(String::new()));
        let merged = match base {
            Equation::Sub(b, _) if !sup => Equation::Sub(b, Box::new(sub_e)),
            Equation::Sup(b, _) if sup => Equation::Sup(b, Box::new(sub_e)),
            Equation::Sub(b, old_sup) => {
                if sup {
                    Equation::SubSup(b, old_sup, Box::new(sub_e))
                } else {
                    Equation::Sub(b, Box::new(sub_e))
                }
            }
            Equation::Sup(b, old_sub) => {
                if sup {
                    Equation::Sup(b, Box::new(sub_e))
                } else {
                    Equation::SubSup(b, Box::new(sub_e), old_sub)
                }
            }
            other => {
                let b = Box::new(other);
                if sup {
                    Equation::Sup(b, Box::new(sub_e))
                } else {
                    Equation::Sub(b, Box::new(sub_e))
                }
            }
        };
        parts.push(merged);
    }

    /// Split a trailing balanced paren group off a text atom (the fraction's
    /// left operand): `"(a+b)" -> "a+b"`. Answers None when the text does
    /// not end in a balanced group.
    fn strip_trailing_group(text: &str) -> Option<&str> {
        let bytes = text.as_bytes();
        if bytes.last() != Some(&b')') || !text.contains('(') {
            return None;
        }
        let mut depth = 0usize;
        for (i, &b) in bytes.iter().enumerate().rev() {
            match b {
                b')' => depth += 1,
                b'(' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(&text[i + 1..text.len() - 1]);
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn sequence(&mut self, stop: Stop) -> Equation {
        let mut parts: Vec<Equation> = Vec::new();
        let mut text = String::new();
        macro_rules! flush {
            () => {
                if !text.is_empty() {
                    parts.push(Equation::Text(std::mem::take(&mut text)));
                }
            };
        }
        while self.pos < self.s.len() {
            let rest = &self.s[self.pos..];
            let first = rest.chars().next().unwrap();
            match stop {
                Paren if first == ')' => break,
                Cell if first == ')' || first == ',' || first == ';' => break,
                _ => {}
            }
            // ── word-triggered structure ────────────────────────────────
            if self.at("matrix") && self.s[self.pos + 6..].starts_with('(') {
                flush!();
                self.pos += 7; // matrix(
                let rows = self.matrix_rows();
                parts.push(Equation::Matrix(rows));
                continue;
            }
            if self.at("sqrt") && self.s[self.pos + 4..].starts_with('(') {
                flush!();
                self.pos += 5; // sqrt(
                let e = self.sequence(Paren);
                self.pos += 1; // )
                parts.push(Equation::Radical {
                    degree: None,
                    e: Box::new(e),
                });
                continue;
            }
            if self.at("integral") || self.at("sum") || self.at("product") {
                flush!();
                let chr = if rest.starts_with("integral") {
                    self.pos += "integral".len();
                    '∫'
                } else if rest.starts_with("product") {
                    self.pos += "product".len();
                    '∏'
                } else {
                    self.pos += 3; // sum
                    '∑'
                };
                let mut sub = None;
                let mut sup = None;
                if self.s[self.pos..].starts_with('_') {
                    self.pos += 1;
                    sub = Some(Box::new(self.operand()));
                }
                if self.s[self.pos..].starts_with('^') {
                    self.pos += 1;
                    sup = Some(Box::new(self.operand()));
                }
                let e = self.sequence(stop);
                parts.push(Equation::Nary {
                    chr,
                    sub,
                    sup,
                    e: Box::new(e),
                });
                // the nary owns the rest — a lone nary is the equation, not
                // a group around it (the same unwrap sequence's tail does)
                if parts.len() == 1 {
                    return parts.pop().unwrap();
                }
                return Equation::Group(parts);
            }
            if self.at("lim") && self.s[self.pos + 3..].starts_with('_') {
                flush!();
                self.pos += 4; // lim_
                let lim = self.operand();
                let rest_e = self.sequence(stop);
                // flat: LimLow is a part like any other (OMML has no group
                // element, so a nested Group would not survive the round
                // trip — the reader answers the same flat shape)
                parts.push(Equation::LimLow(
                    Box::new(Equation::Text("lim".into())),
                    Box::new(lim),
                ));
                parts.push(rest_e);
                if parts.len() == 1 {
                    return parts.pop().unwrap();
                }
                return Equation::Group(parts);
            }
            let accent = ACCENT_WORDS.iter().find(|(w, _)| self.at(w));
            if let Some((w, chr)) = accent {
                flush!();
                self.pos += w.len();
                if self.s[self.pos..].starts_with('(') {
                    let e = self.group();
                    parts.push(Equation::Accent {
                        chr: *chr,
                        e: Box::new(e),
                    });
                } else {
                    // the mark takes the next single atom: skip one space,
                    // then one identifier char or group
                    if self.s[self.pos..].starts_with(' ') {
                        self.pos += 1;
                    }
                    let e = if self.s[self.pos..].starts_with('(') {
                        self.group()
                    } else {
                        let take = self.s[self.pos..]
                            .chars()
                            .take_while(|c| c.is_alphanumeric())
                            .map(char::len_utf8)
                            .sum::<usize>()
                            .max(1);
                        let t = self.s[self.pos..self.pos + take].to_string();
                        self.pos += take;
                        Equation::Text(t)
                    };
                    parts.push(Equation::Accent {
                        chr: *chr,
                        e: Box::new(e),
                    });
                }
                continue;
            }
            let sym = SYMBOL_WORDS.iter().find(|(w, _)| self.at(w));
            if let Some((w, sym)) = sym {
                text.push_str(sym);
                self.pos += w.len();
                continue;
            }
            // ── character-level structure ────────────────────────────────
            let c = rest.chars().next().unwrap();
            match c {
                '(' => {
                    text.push(c);
                    self.pos += 1;
                }
                ')' => {
                    text.push(c);
                    self.pos += 1;
                }
                '^' => {
                    flush!();
                    self.pos += 1;
                    self.script(&mut parts, true);
                }
                '_' => {
                    flush!();
                    self.pos += 1;
                    self.script(&mut parts, false);
                }
                '/' => {
                    flush!();
                    self.pos += 1;
                    // left operand: the previous part, minus one trailing
                    // paren group; right operand: one group or token.
                    let left = match parts.pop() {
                        Some(Equation::Text(t)) => {
                            Self::strip_trailing_group(&t)
                                .map(|inner| Equation::Text(inner.to_string()))
                                .unwrap_or(Equation::Text(t))
                        }
                        Some(other) => other,
                        None => Equation::Text(String::new()),
                    };
                    let right = self.operand();
                    parts.push(Equation::Frac(Box::new(left), Box::new(right)));
                }
                _ => {
                    text.push(c);
                    self.pos += c.len_utf8();
                }
            }
        }
        flush!();
        if parts.len() == 1 {
            parts.pop().unwrap()
        } else {
            Equation::Group(parts)
        }
    }

    /// The `a,b;c,d` inside `matrix(` — rows on `;`, cells on `,`, each
    /// cell parsed with the full grammar. Consumes through `)`.
    fn matrix_rows(&mut self) -> Vec<Vec<Equation>> {
        let mut rows: Vec<Vec<Equation>> = Vec::new();
        let mut row: Vec<Equation> = Vec::new();
        loop {
            let cell = self.sequence(Cell);
            row.push(cell);
            if self.pos >= self.s.len() {
                break;
            }
            let c = self.s[self.pos..].chars().next().unwrap();
            match c {
                ',' => {
                    self.pos += 1;
                }
                ';' => {
                    self.pos += 1;
                    rows.push(std::mem::take(&mut row));
                }
                _ => break, // the closing ')'
            }
        }
        rows.push(row);
        self.pos += 1; // the closing ')'
        rows
    }
}
