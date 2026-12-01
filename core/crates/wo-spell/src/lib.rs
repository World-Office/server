//! wo-spell: Hunspell .aff/.dic parser and spellcheck engine
//!
//! This crate provides parsing for Hunspell affinity files (.aff) and dictionary files (.dic),
//! supporting FLAG, PFX, SFX, and REP entries as defined in the Hunspell format specification.

pub mod aff;
pub mod dic;
pub mod error;
pub mod hyphenate;
pub mod minimal_dict;
pub mod suggest;

pub use aff::{AffixFile, Flag, Prefix, Replacement, Suffix};
pub use dic::{DicEntry, DicParseResult, Dictionary};
pub use error::AffParseError;
pub use hyphenate::{HyphenParseError, HyphenPoint, HyphenationDict, Hyphenator};
pub use minimal_dict::{minimal_en_us, minimal_en_us_dictionary, MINIMAL_AFF, MINIMAL_DIC};
pub use suggest::{MAX_SUGGESTIONS, Suggester, suggest};
