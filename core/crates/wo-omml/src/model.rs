//! The equation tree — the typed model one OMML equation parses to and
//! every renderer serializes from. The editor's model stores the verbatim
//! OMML string (`wo-ooxml`'s `DocxMath`); this tree is what builds and
//! reads that string.

/// One equation, in the tree shape OMML's namespace actually has (the
/// subset the editor writes and reads — the equation family's surface:
/// fractions, scripts, radicals, matrices, n-ary operators, accents,
/// limit-below constructs and plain runs).
#[derive(Debug, Clone, PartialEq)]
pub enum Equation {
    /// A plain run: the characters as typed (`m:r` / `m:t`).
    Text(String),
    /// `a/b` — `m:f` with numerator and denominator.
    Frac(Box<Equation>, Box<Equation>),
    /// `x_i` — `m:sSub`.
    Sub(Box<Equation>, Box<Equation>),
    /// `x^i` — `m:sSup`.
    Sup(Box<Equation>, Box<Equation>),
    /// `x_i^j` — `m:sSubSup`.
    SubSup(Box<Equation>, Box<Equation>, Box<Equation>),
    /// `sqrt(x)` (degree `None`) or `root(n)(x)` — `m:rad`.
    Radical {
        degree: Option<Box<Equation>>,
        e: Box<Equation>,
    },
    /// `matrix(a,b;c,d)` — `m:m` with rows of cells.
    Matrix(Vec<Vec<Equation>>),
    /// `integral_a^b e` / `sum_(i=1)^n e` — `m:nary` (chr, sub, sup, body).
    Nary {
        chr: char,
        sub: Option<Box<Equation>>,
        sup: Option<Box<Equation>>,
        e: Box<Equation>,
    },
    /// `hat x` / `bar y` — `m:acc` (combining mark over the body).
    Accent { chr: char, e: Box<Equation> },
    /// `lim_(x to 0) x` — `m:limLow` (limit below the base).
    LimLow(Box<Equation>, Box<Equation>),
    /// A run sequence — the equation's top level (and grouping).
    Group(Vec<Equation>),
}

impl Equation {
    /// The flattened characters of the equation, in document order (what a
    /// consumer without OMML layout renders — the linear text).
    pub fn linear(&self) -> String {
        let mut out = String::new();
        self.write_linear(&mut out);
        out
    }

    fn write_linear(&self, out: &mut String) {
        match self {
            Equation::Text(s) => out.push_str(s),
            Equation::Frac(a, b) => {
                out.push_str(&a.linear());
                out.push('/');
                out.push_str(&b.linear());
            }
            Equation::Sub(a, b) => {
                out.push_str(&a.linear());
                out.push('_');
                out.push_str(&b.linear());
            }
            Equation::Sup(a, b) => {
                out.push_str(&a.linear());
                out.push('^');
                out.push_str(&b.linear());
            }
            Equation::SubSup(a, b, c) => {
                out.push_str(&a.linear());
                out.push('_');
                out.push_str(&b.linear());
                out.push('^');
                out.push_str(&c.linear());
            }
            Equation::Radical { e, .. } => {
                out.push_str("sqrt(");
                out.push_str(&e.linear());
                out.push(')');
            }
            Equation::Matrix(rows) => {
                out.push_str("matrix(");
                for (i, row) in rows.iter().enumerate() {
                    if i > 0 {
                        out.push(';');
                    }
                    for (j, cell) in row.iter().enumerate() {
                        if j > 0 {
                            out.push(',');
                        }
                        out.push_str(&cell.linear());
                    }
                }
                out.push(')');
            }
            Equation::Nary { chr, sub, sup, e } => {
                out.push(*chr);
                if let Some(s) = sub {
                    out.push('_');
                    out.push_str(&s.linear());
                }
                if let Some(s) = sup {
                    out.push('^');
                    out.push_str(&s.linear());
                }
                out.push(' ');
                out.push_str(&e.linear());
            }
            Equation::Accent { chr, e } => {
                // the combining mark reads after the body in plain text
                out.push_str(&e.linear());
                out.push(*chr);
            }
            Equation::LimLow(a, b) => {
                out.push_str(&a.linear());
                out.push('_');
                out.push_str(&b.linear());
                out.push(' ');
                out.push_str(&b.linear());
            }
            Equation::Group(parts) => {
                for p in parts {
                    p.write_linear(out);
                }
            }
        }
    }

    /// True when the equation carries no visible content (an empty input).
    pub fn is_empty(&self) -> bool {
        match self {
            Equation::Text(s) => s.is_empty(),
            Equation::Group(parts) => parts.iter().all(Equation::is_empty),
            _ => false,
        }
    }
}
