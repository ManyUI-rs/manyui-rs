// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! Text in both directions (MUI-057): a screen's base direction and
//! language, and the direction of one text field.
//!
//! Public text holds any Unicode scalar value, right-to-left letters and
//! bidirectional formatting characters included. Renderers draw each field
//! as a bidirectional isolate, in the direction [`text_direction`] gives
//! it, and draw controls as [`crate::escape_controls`] writes them.

/// A text's direction: a screen's base direction, set by the document, or
/// a field's, found by [`text_direction`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Direction {
    /// Left to right, the base direction of a document that sets none.
    #[default]
    Ltr,
    /// Right to left.
    Rtl,
}

/// The most bytes of a document's language tag ([`crate::Document::with_lang`]):
/// the longest well-formed BCP 47 tag that RFC 5646 asks implementations
/// to accept.
pub const MAX_LANG_BYTES: usize = 35;

/// The direction of one text field by the first-strong rule of UAX #9 (P2
/// and P3): that of its first character of class L, R or AL, outside any
/// isolate it holds, read across line and paragraph separators. `base`,
/// the screen's base direction, when it has none, such as an empty text or
/// one of digits and punctuation only.
pub fn text_direction(text: &str, base: Direction) -> Direction {
    match unicode_bidi::get_base_direction_full(text) {
        unicode_bidi::Direction::Ltr => Direction::Ltr,
        unicode_bidi::Direction::Rtl => Direction::Rtl,
        // Meaning neutral: no strong character.
        unicode_bidi::Direction::Mixed => base,
    }
}

/// Whether `tag` reads as a BCP 47 language tag, by a conservative syntax
/// check only: at most [`MAX_LANG_BYTES`], subtags of 1 to 8 ASCII letters
/// or digits joined by single hyphens, the first of letters only. Whether
/// the subtags are registered is not checked.
pub(crate) fn valid_lang(tag: &str) -> bool {
    if tag.is_empty() || tag.len() > MAX_LANG_BYTES {
        return false;
    }
    tag.split('-')
        .enumerate()
        .all(|(index, subtag)| valid_subtag(index, subtag))
}

/// Subtag `index` of a language tag: 1 to 8 ASCII letters, or letters and
/// digits after the first.
fn valid_subtag(index: usize, subtag: &str) -> bool {
    let allowed = |b: u8| b.is_ascii_alphabetic() || (index > 0 && b.is_ascii_digit());
    (1..=8).contains(&subtag.len()) && subtag.bytes().all(allowed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_strong_character_decides() {
        use Direction::{Ltr, Rtl};
        for (text, base, expected) in [
            ("Disk", Rtl, Ltr),
            ("\u{5E9}\u{5DC}\u{5D5}\u{5DD}", Ltr, Rtl),
            ("\u{627}\u{644}\u{642}\u{631}\u{635} 2", Ltr, Rtl),
            // Neutral first, then strong.
            ("12 - \u{5D0}", Ltr, Rtl),
            ("(\u{201C}Disk\u{201D})", Rtl, Ltr),
            // No strong character: the base direction.
            ("", Ltr, Ltr),
            ("", Rtl, Rtl),
            ("42 %", Rtl, Rtl),
            ("\u{1F600}", Ltr, Ltr),
            // A strong character inside an isolate is skipped (P2).
            ("\u{2067}\u{5D0}\u{2069}abc", Rtl, Ltr),
            // Marks count as strong characters.
            ("\u{200F}abc", Ltr, Rtl),
            // Read across a paragraph separator.
            ("12\u{2029}\u{5D0}", Ltr, Rtl),
        ] {
            assert_eq!(text_direction(text, base), expected, "{text:?}");
        }
    }

    #[test]
    fn language_tags_are_checked_by_syntax() {
        let long = format!("en{}", "-a".repeat(17));
        for tag in [
            "ar",
            "he",
            "fr-FR",
            "zh-Hant-TW",
            "sr-Latn-RS",
            "es-419",
            "x-private",
            "de-CH-1996",
        ] {
            assert!(valid_lang(tag), "{tag}");
        }
        for tag in [
            "",
            "-ar",
            "ar-",
            "ar--EG",
            "12",
            "ar_EG",
            "ar EG",
            "toolongsub",
            "fr-\u{C9}",
            "a\u{202E}r",
            long.as_str(),
        ] {
            assert!(!valid_lang(tag), "{tag:?}");
        }
        let longest = format!("en{}", "-ab".repeat(11));
        assert_eq!(longest.len(), MAX_LANG_BYTES);
        assert!(valid_lang(&longest));
    }
}
