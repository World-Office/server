//! Minimal embedded en-US dictionary for basic spell-checking.
//!
//! This module provides a very small English dictionary embedded in the crate
//! to enable basic spell-checking functionality without requiring external
//! dictionary files.

use crate::dic::Dictionary;

/// Minimal Hunspell .aff file content for en-US (simplified).
/// This provides basic affix rules for common English word forms.
pub const MINIMAL_AFF: &str = r#"SET UTF-8
TRY 
* 
Y 1
SFX N 0 a .
SFX V 0 s .
SFX S 0 s .
SFX D 0 ed .
SFX G 0 ing .
SFX R 0 er .
SFX T 0 est .
SFX I 0 y .
SFX E 0 e .
SFX A 0 es .
SFX M 0 ly .
PFX A 0 un .
PFX I 0 in .
PFX D 0 dis .
PFX E 0 re .
NEEDAFFIX N
"#;

/// Minimal Hunspell .dic file content for en-US.
/// Contains a small set of common English words for basic spell-checking.
/// Word count line is included as it's part of the .dic format.
pub const MINIMAL_DIC: &str = r#"200
a
about
above
after
again
against
all
am
an
and
any
are
as
at
be
been
before
being
below
between
both
but
by
can
could
did
do
does
doing
down
during
each
few
for
from
further
had
has
have
having
he
her
here
him
himself
his
how
i
if
in
into
is
it
its
itself
let
me
more
most
my
myself
no
nor
not
of
off
on
once
only
or
other
ought
our
ours
ourselves
out
over
own
same
she
should
so
some
such
than
that
the
their
theirs
them
themselves
then
there
these
they
this
those
through
to
too
under
until
up
very
was
we
were
what
when
where
which
while
who
whom
why
will
with
would
you
your
yours
yourself
yourselves"#;

/// Get the minimal embedded en-US dictionary.
///
/// Returns a tuple of (aff_content, dic_content) that can be used to
/// create a Dictionary via `Dictionary::from_strs`.
pub fn minimal_en_us() -> (&'static str, &'static str) {
    (MINIMAL_AFF, MINIMAL_DIC)
}

/// Create a minimal embedded en-US Dictionary for basic spell-checking.
///
/// This function creates and returns a Dictionary using the embedded
/// minimal en-US dictionary. This is useful for enabling basic
/// spell-checking functionality without requiring external dictionary files.
pub fn minimal_en_us_dictionary() -> Dictionary {
    Dictionary::from_strs(MINIMAL_AFF, MINIMAL_DIC)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimal_dict_parses() {
        let (aff, dic) = minimal_en_us();
        let dict = Dictionary::from_strs(aff, dic);
        assert!(dict.entry_count() > 0);
        assert!(dict.expanded_count() > 0);
    }

    #[test]
    fn minimal_dict_contains_common_words() {
        let (aff, dic) = minimal_en_us();
        let dict = Dictionary::from_strs(aff, dic);
        
        // Test some basic words that are in the minimal dictionary
        assert!(dict.contains("the"));
        assert!(dict.contains("and"));
        assert!(dict.contains("be"));
        assert!(dict.contains("to"));
        assert!(dict.contains("of"));
    }

    #[test]
    fn minimal_en_us_dictionary_works() {
        let dict = minimal_en_us_dictionary();
        assert!(dict.entry_count() > 0);
        assert!(dict.contains("the"));
        assert!(dict.contains("and"));
    }
}
