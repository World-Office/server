//! wo-omml — the OMML equation surface: one crate that parses the linear
//! notation (the equation dialog's input), writes and reads the OMML the
//! document model stores, and renders the MathML the ODF lane embeds.
//!
//! Zero dependencies, deliberately: the OMML subset the editor writes and
//! reads (`m:oMathPara` / `m:oMath`, `m:r`/`m:t`, `m:f`, `m:sSub`, `m:sSup`,
//! `m:sSubSup`, `m:rad`, `m:m`, `m:nary`, `m:acc`, `m:limLow`) is small
//! enough to own outright — the strongest dependency pin there is, and the
//! crate stays usable from the wasm renderer, the server converters and the
//! host tests alike.
//!
//! Wire-up (P3, the equation bucket):
//! - the equation dialog parses the linear notation live (`parse_linear`)
//!   and renders the structured preview (`to_mathml`) — wo-ribbon-leptos
//!   reaches the crate through wo-renderer-wasm's `wo_omml` module;
//! - `wo-renderer-wasm`'s `insert-equation` op writes the OMML the model
//!   stores with `to_omml` — the equation family's byte-stable LINEAR form
//!   (`Equation::Text`), whose single `m:t` IS the typed text, so the docx
//!   lane's parse→serialize keeps it verbatim;
//! - the ODT lane (wo-odf `TextSpan::math` + both odf bridges) carries the
//!   OMML verbatim byte-exact in a `math:annotation encoding="WoOmml"`
//!   CDATA element (plus the linear form as `WoLinear`), so an equation
//!   survives the canonical ODT
//!   save→reboot byte-exact.

pub mod linear;
pub mod mathml;
pub mod model;
pub mod omml;

pub use linear::parse_linear;
pub use mathml::{mathml_linear, to_mathml};
pub use model::Equation;
pub use omml::{escape_xml, parse_omml, to_omml};

#[cfg(test)]
mod tests {
    use super::*;

    /// The equation family's own linear inputs (the insert-equation affordance
    /// the census drives for every math row) — each must parse to real
    /// structure, not a bare text run.
    #[test]
    fn linear_family_parses_to_structure() {
        let cases: Vec<(&str, Box<dyn Fn(&Equation) -> bool>)> = vec![
            ("(a+b)/(c-d)", Box::new(|e: &Equation| matches!(e, Equation::Frac(_, _)))),
            ("x^2_1", Box::new(|e: &Equation| matches!(e, Equation::SubSup(_, _, _)))),
            ("x^2", Box::new(|e: &Equation| matches!(e, Equation::Sup(_, _)))),
            ("E=mc^2", Box::new(|e: &Equation| matches!(e, Equation::Sup(_, _)))),
            (
                "sqrt(x+1)",
                Box::new(|e: &Equation| matches!(
                    e,
                    Equation::Radical { degree: None, .. }
                )),
            ),
            (
                "matrix(a,b;c,d)",
                Box::new(|e: &Equation| {
                    matches!(e, Equation::Matrix(rows) if rows.len() == 2 && rows[0].len() == 2)
                }),
            ),
            (
                "integral_0^1 x dx",
                Box::new(|e: &Equation| matches!(e, Equation::Nary { chr: '∫', .. })),
            ),
            (
                "sum_(i=1)^n i",
                Box::new(|e: &Equation| matches!(e, Equation::Nary { chr: '∑', .. })),
            ),
            (
                "hat x + bar y",
                Box::new(|e: &Equation| {
                    matches!(e, Equation::Group(parts) if parts.iter().any(|p| matches!(p, Equation::Accent { .. })))
                }),
            ),
            (
                "lim_(x to 0) x",
                // flat: the LimLow is a part of the equation (OMML has no
                // group element, so the canonical form never nests Groups)
                Box::new(|e: &Equation| {
                    matches!(e, Equation::Group(parts) if parts.iter().any(|p| matches!(p, Equation::LimLow(_, _))))
                }),
            ),
            (
                "a plus or minus b",
                Box::new(|e: &Equation| matches!(
                    e,
                    Equation::Text(s) if s.contains('±')
                )),
            ),
            (
                "sin(x)",
                Box::new(|e: &Equation| matches!(e, Equation::Text(s) if s == "sin(x)")),
            ),
            (
                "[a+b]",
                Box::new(|e: &Equation| matches!(e, Equation::Text(s) if s == "[a+b]")),
            ),
        ];
        for (input, is) in cases {
            let e = parse_linear(input);
            assert!(is(&e), "{input:?} did not parse to structure: {e:?}");
        }
    }

    /// OMML idempotence: what the writer emits, the reader parses back to
    /// the same tree (one canonical form, no drift between save and reload).
    #[test]
    fn omml_round_trips() {
        let inputs = [
            "(a+b)/(c-d)",
            "x^2_1",
            "sqrt(x+1)",
            "matrix(a,b;c,d)",
            "integral_0^1 x dx",
            "sum_(i=1)^n i",
            "hat x + bar y",
            "lim_(x to 0) x",
            "E=mc^2",
        ];
        for input in inputs {
            let e = parse_linear(input);
            let omml = to_omml(&e, true);
            let back = parse_omml(&omml);
            assert_eq!(e, back, "{input:?}: omml round trip drifted\n{omml}");
        }
    }

    /// The display wrapper matches the docx seed's shape exactly (the form
    /// `insert-equation` has always written) so a re-save stays byte-equal.
    #[test]
    fn display_wrapper_is_canonical() {
        let omml = to_omml(&Equation::Text("E=mc^2".into()), true);
        assert_eq!(
            omml,
            "<m:oMathPara><m:oMath><m:r><m:t xml:space=\"preserve\">E=mc^2</m:t></m:r></m:oMath></m:oMathPara>"
        );
        let inline = to_omml(&Equation::Text("a".into()), false);
        assert_eq!(inline, "<m:oMath><m:r><m:t xml:space=\"preserve\">a</m:t></m:r></m:oMath>");
    }

    /// MathML: the ODF lane's content is real MathML with the namespace on
    /// the element, and its text is the equation's characters.
    #[test]
    fn mathml_embeds_the_equation() {
        let e = parse_linear("(a+b)/(c-d)");
        let ml = to_mathml(&e, true);
        assert!(ml.starts_with("<math:math xmlns:math=\"http://www.w3.org/1998/Math/MathML\""));
        assert!(ml.contains("<math:mfrac>"));
        assert_eq!(mathml_linear(&ml), "a+b/c-d");
        let f = parse_linear("x^2_1");
        assert!(to_mathml(&f, false).contains("<math:msubsup>"));
    }

    /// The reader is total: malformed OMML degrades to its linear text,
    /// never a panic, never a refused insert.
    #[test]
    fn malformed_omml_degrades_to_text() {
        assert_eq!(
            parse_omml("<m:oMath><m:r><m:t>x</m:t></m:r>"),
            Equation::Text("x".into())
        );
        assert_eq!(parse_omml("not math"), Equation::Text("not math".into()));
        // escaping holds both ways
        let e = parse_linear("a<b & c");
        let back = parse_omml(&to_omml(&e, false));
        assert_eq!(e, back);
    }

    /// The engine seam: exactly the OMML the census seeds read back
    /// (structure in, canonical display wrapper out, linear text kept).
    #[test]
    fn insert_equation_shape_is_stable() {
        for input in ["sqrt(x+1)", "matrix(a,b;c,d)"] {
            let e = parse_linear(input);
            let omml = to_omml(&e, true);
            assert!(omml.starts_with("<m:oMathPara><m:oMath>"));
            assert!(omml.ends_with("</m:oMath></m:oMathPara>"));
            assert_eq!(e.linear().replace(' ', ""), input.replace(' ', ""));
        }
    }
}
