//! Hyphenation (R-HYPHENATION) — the break points the layout breaks overflowing words
//! at when the document's `w:autoHyphenation` is on (`set-hyphenation`, the lang family).
//!
//! Liang's algorithm over the repo's own en-US pattern asset (`assets/dictionaries/
//! en_US/hyph_en_US.dic` — the same TEX file the docserver serves), embedded here so the
//! WASM layout hyphenates with nothing loaded from the host. The matcher is THIS crate's
//! (wo-spell's `Hyphenator` misaligns the pattern weights — its `hyphenate("document")`
//! spells "docu-m-ent" where the dictionary and pyphen say "doc-u-ment" — and wo-spell
//! is not this task's file), pinned against pyphen's own output in the tests.
//! Other languages keep today's no-hyphenation behaviour until a per-language layout
//! dictionary exists — declared in the dialog golden, never hidden.
use std::collections::HashMap;
use std::sync::OnceLock;

use wo_ooxml::model::DocxSettings;

/// The embedded en-US TEX hyphenation patterns.
const EN_US_PATTERNS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../assets/dictionaries/en_US/hyph_en_US.dic"
));

/// One parsed pattern: its letter key with the gap weight before/after/between letters.
type Pattern = (Vec<char>, Vec<u8>);

/// The parsed pattern set: every pattern's letter key under its FIRST letter, so a
/// word's positions only try the handful of patterns that can match there.
struct Patterns {
    by_first: HashMap<char, Vec<Pattern>>,
    /// `LEFTHYPHENMIN` — no break leaves fewer than this many chars on the left.
    left_min: usize,
    /// `RIGHTHYPHENMIN` — …and on the right.
    right_min: usize,
}

static EN_US: OnceLock<Patterns> = OnceLock::new();

fn patterns() -> &'static Patterns {
    EN_US.get_or_init(|| parse_patterns(EN_US_PATTERNS))
}

/// Parse a TEX pattern file: directive lines (`UTF-8`, `LEFTHYPHENMIN n`, …) set the
/// minima; every other line is one pattern — letters (a leading/trailing `.` anchors to
/// the word edge) with single digits marking the weight of each letter GAP (weights[i]
/// is the gap BEFORE `letters[i]`, `weights[len]` the one after the last letter).
fn parse_patterns(input: &str) -> Patterns {
    let mut out = Patterns {
        by_first: HashMap::new(),
        left_min: 2,
        right_min: 3,
    };
    for line in input.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("LEFTHYPHENMIN") {
            out.left_min = rest.trim().parse().unwrap_or(out.left_min);
            continue;
        }
        if let Some(rest) = line.strip_prefix("RIGHTHYPHENMIN") {
            out.right_min = rest.trim().parse().unwrap_or(out.right_min);
            continue;
        }
        // COMPOUND*HYPHENMIN re-spell the same minima for compounds; the other
        // directives (UTF-8 / HYPHENATED exceptions / comments) carry no pattern.
        if line.starts_with("COMPOUND") || !line.chars().any(|c| c.is_ascii_digit()) {
            continue;
        }
        let mut letters = Vec::new();
        let mut weights: Vec<u8> = vec![0];
        for ch in line.chars() {
            match ch.to_digit(10) {
                Some(d) => {
                    let last = weights.len() - 1;
                    weights[last] = d as u8;
                }
                None => {
                    letters.push(ch);
                    weights.push(0);
                }
            }
        }
        out.by_first
            .entry(letters[0])
            .or_default()
            .push((letters, weights));
    }
    out
}

/// The character break points of `word` — char indices AFTER which a hyphen may stand —
/// Liang's algorithm: pad with `.` on both sides, slide every pattern, keep the ODD
/// weights at interior gaps, apply the file's left/right minima.
pub(crate) fn break_points(word: &str) -> Vec<usize> {
    let pats = patterns();
    let word: Vec<char> = word.to_lowercase().chars().collect();
    let n = word.len();
    if n == 0 {
        return Vec::new();
    }
    let mut padded: Vec<char> = Vec::with_capacity(n + 2);
    padded.push('.');
    padded.extend(word);
    padded.push('.');
    let plen = padded.len();
    let mut weight = vec![0u8; plen + 1];
    for at in 0..plen {
        let Some(bucket) = pats.by_first.get(&padded[at]) else {
            continue;
        };
        for (letters, ws) in bucket {
            let ll = letters.len();
            if at + ll > plen || padded[at..at + ll] != letters[..] {
                continue;
            }
            for (g, &w) in ws.iter().enumerate() {
                let pos = at + g;
                if w > weight[pos] {
                    weight[pos] = w;
                }
            }
        }
    }
    // Gap `weight[p]` sits between padded[p-1] and padded[p] — after the ORIGINAL char
    // p-2 (padded[0] is the leading dot). The minima: `left_min` chars before the hyphen,
    // `right_min` after it, counting the word's own chars.
    let mut out = Vec::new();
    // `weight` starts at the gap after the leading dot (index 0), so skip it — the loop
    // walks the gaps between the padded chars, the first REAL gap at index 1.
    for (p, &w) in weight.iter().enumerate().take(plen).skip(1) {
        if w % 2 != 1 || p < 2 {
            continue;
        }
        let after = p - 2;
        if after + 1 >= pats.left_min && n - (after + 1) >= pats.right_min {
            out.push(after);
        }
    }
    out
}

/// The layout's hyphenation policy, read from the document settings every layout run
/// (nothing caches it — the settings are the one truth).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Policy {
    /// OO's "Hyphenate words in CAPS": ALL-CAPS words break too when set.
    pub caps: bool,
}

/// The policy for this document, or `None` when the layout must not hyphenate. Word's
/// default is off (`w:autoHyphenation` absent); `w:doNotHyphenateCaps` absent reads as
/// the unticked CAPS box (don't hyphenate caps).
pub(crate) fn policy(settings: Option<&DocxSettings>) -> Option<Policy> {
    let s = settings?;
    if s.auto_hyphenation != Some(true) {
        return None;
    }
    let caps = s.do_not_hyphenate_caps == Some(false);
    Some(Policy { caps })
}

#[cfg(test)]
mod hyphenation_tests {
    use super::*;

    /// The embedded patterns parse (over 4000 of them — the wo-spell real-dict test's
    /// own floor) and give the REAL breaks: pyphen's own output for the same file, the
    /// reference the matcher must reproduce word for word.
    #[test]
    fn the_embedded_dict_gives_pyphens_breaks() {
        assert!(patterns().by_first.values().map(Vec::len).sum::<usize>() > 4000);
        assert_eq!(patterns().left_min, 2);
        assert_eq!(patterns().right_min, 3);
        // (word, the break points AFTER which a hyphen may stand) — from pyphen's
        // `inserted()` on this very file with the file's OWN minima (`Pyphen(left=2,
        // right=3)` — pyphen's constructor defaults of 2/2 would ignore the file's
        // declared LEFTHYPHENMIN/RIGHTHYPHENMIN, which the engine honours: that is why
        // "computer" keeps only [2] — com-put|er would leave "er", 2 chars).
        let golden: &[(&str, &[usize])] = &[
            ("document", &[2, 3]),
            ("hyphenation", &[1, 5]),
            ("extraordinary", &[1, 4, 6, 8]),
            ("information", &[1, 4, 6]),
            ("language", &[2]),
            ("hyphenating", &[1, 5, 7]),
            ("paragraph", &[3]),
            ("computer", &[2]),
            ("development", &[1, 4, 6]),
            ("example", &[1, 3]),
            ("effective", &[1, 4]),
            ("object", &[1]),
            ("estimate", &[1, 3]),
            ("different", &[2, 5]),
            ("understand", &[1, 4]),
            ("sequence", &[1]),
            ("connector", &[2, 5]),
            ("bezier", &[]),
            ("table", &[1]),
            ("figure", &[2]),
            ("equation", &[3]),
            ("bookmark", &[3]),
            ("automatic", &[1, 3]),
            ("opportunity", &[1, 4, 6]),
            ("algorithm", &[1, 3]),
            ("vertical", &[2, 4]),
            ("horizontal", &[2, 3, 6]),
            // No break points at all: too short for the minima, or no pattern fits.
            ("cat", &[]),
            ("spline", &[]),
            ("width", &[]),
            ("height", &[]),
            ("style", &[]),
        ];
        for (word, want) in golden {
            assert_eq!(&break_points(word), want, "{word}");
        }
        // CASE-INSENSITIVE matching: the CAPS checkbox needs the points of the UPPER
        // word to equal the lowercase word's.
        assert_eq!(break_points("DOCUMENT"), break_points("document"));
        assert_eq!(break_points("Hyphenation"), break_points("hyphenation"));
    }

    /// The policy: off unless the typed setting says on; the CAPS flag follows
    /// `w:doNotHyphenateCaps` (absent = Word's unticked CAPS box = no caps breaks).
    #[test]
    fn the_policy_reads_the_settings() {
        use wo_ooxml::model::DocxSettings;
        assert!(policy(None).is_none());
        assert!(
            policy(Some(&DocxSettings::default())).is_none(),
            "off by default"
        );
        let mut s = DocxSettings {
            auto_hyphenation: Some(true),
            ..DocxSettings::default()
        };
        let p = policy(Some(&s)).expect("auto on");
        assert!(!p.caps, "absent doNotHyphenateCaps = the unticked CAPS box");
        s.do_not_hyphenate_caps = Some(false);
        assert!(
            policy(Some(&s)).expect("auto on").caps,
            "the ticked CAPS box hyphenates caps"
        );
        s.do_not_hyphenate_caps = Some(true);
        assert!(!policy(Some(&s)).expect("auto on").caps);
        s.auto_hyphenation = Some(false);
        assert!(policy(Some(&s)).is_none(), "explicit off");
    }
}

#[cfg(test)]
mod dbg_tmp2 {
    use super::*;
    #[test]
    fn print_weights() {
        let pats = patterns();
        let word: Vec<char> = "computer".chars().collect();
        let mut padded: Vec<char> = vec!['.'];
        padded.extend(word);
        padded.push('.');
        let plen = padded.len();
        let mut weight = vec![0u8; plen + 1];
        for at in 0..plen {
            let Some(bucket) = pats.by_first.get(&padded[at]) else {
                continue;
            };
            for (letters, ws) in bucket {
                let ll = letters.len();
                if at + ll > plen || padded[at..at + ll] != letters[..] {
                    continue;
                }
                for (g, &w) in ws.iter().enumerate() {
                    let pos = at + g;
                    if w > weight[pos] {
                        weight[pos] = w;
                    }
                }
            }
        }
        println!("padded={:?}", padded.iter().collect::<String>());
        println!("weight={:?}", weight);
        println!(
            "bucket p count={:?}",
            pats.by_first.get(&'p').map(|b| b.len())
        );
        for (letters, ws) in pats.by_first.get(&'p').into_iter().flatten() {
            if letters.starts_with(&['p', 'u']) || letters.starts_with(&['p', 'u', 't']) {
                println!("pat={:?} ws={:?}", letters.iter().collect::<String>(), ws);
            }
        }
    }
}
