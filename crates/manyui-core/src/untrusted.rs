//! Untrusted text (MUI-043, MUI-046): text from outside the product's
//! record, such as a run log or a note, escaped totally and visibly, the
//! same way in every adapter.

/// The Unicode version of [`FORMAT_RANGES`].
pub const UNTRUSTED_UNICODE_VERSION: &str = "15.0.0";

/// Characters of categories Cf, Zl and Zp in Unicode 15.0.0, as inclusive
/// ranges, plus U+E0000 (unassigned, among the tag characters). Generated
/// with Python's `unicodedata` 15.0.0.
const FORMAT_RANGES: [(u32, u32); 21] = [
    (0x00AD, 0x00AD),
    (0x0600, 0x0605),
    (0x061C, 0x061C),
    (0x06DD, 0x06DD),
    (0x070F, 0x070F),
    (0x0890, 0x0891),
    (0x08E2, 0x08E2),
    (0x180E, 0x180E),
    (0x200B, 0x200F),
    (0x2028, 0x202E),
    (0x2060, 0x2064),
    (0x2066, 0x206F),
    (0xFEFF, 0xFEFF),
    (0xFFF9, 0xFFFB),
    (0x110BD, 0x110BD),
    (0x110CD, 0x110CD),
    (0x13430, 0x1343F),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0000, 0xE0001),
    (0xE0020, 0xE007F),
];

/// Whether untrusted text shows `c` escaped: categories Cc (C0, DEL, C1),
/// Cf (format, including every bidirectional control and the zero-width
/// characters), Zl and Zp.
pub fn is_escaped_in_untrusted(c: char) -> bool {
    if c.is_control() {
        return true;
    }
    let code = u32::from(c);
    FORMAT_RANGES
        .iter()
        .any(|&(first, last)| (first..=last).contains(&code))
}

/// `text` with every character [`is_escaped_in_untrusted`] written
/// visibly: `<NUL>`, `<TAB>`, `<LF>`, `<CR>`, `<ESC>`, `<DEL>`, or
/// `<U+XXXX>`. A literal `<` is written `<<`, so that every `<NAME>` shown
/// comes from the escape.
pub fn escape_untrusted(text: &str) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '<' => out.push_str("<<"),
            '\0' => out.push_str("<NUL>"),
            '\t' => out.push_str("<TAB>"),
            '\n' => out.push_str("<LF>"),
            '\r' => out.push_str("<CR>"),
            '\u{1B}' => out.push_str("<ESC>"),
            '\u{7F}' => out.push_str("<DEL>"),
            c if is_escaped_in_untrusted(c) => {
                let _ = write!(out, "<U+{:04X}>", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_and_format_characters_are_escaped_visibly() {
        assert_eq!(escape_untrusted("a\u{1B}[2Jb"), "a<ESC>[2Jb");
        assert_eq!(
            escape_untrusted("\0\t\n\r\u{7F}\u{85}"),
            "<NUL><TAB><LF><CR><DEL><U+0085>"
        );
        assert_eq!(escape_untrusted("x\u{202E}y\u{2066}"), "x<U+202E>y<U+2066>");
        // Zero-width, BOM, line and paragraph separators, tags, soft hyphen.
        assert_eq!(
            escape_untrusted("\u{200B}\u{200D}\u{2060}\u{FEFF}\u{2028}\u{2029}\u{E0041}\u{AD}"),
            "<U+200B><U+200D><U+2060><U+FEFF><U+2028><U+2029><U+E0041><U+00AD>"
        );
        assert_eq!(escape_untrusted("Ready, éàü 日本 🙂"), "Ready, éàü 日本 🙂");
    }

    #[test]
    fn a_literal_escape_cannot_pass_for_one() {
        assert_eq!(escape_untrusted("<ESC>"), "<<ESC>");
        assert_ne!(escape_untrusted("<ESC>"), escape_untrusted("\u{1B}"));
        assert_eq!(escape_untrusted("a < b <<"), "a << b <<<<");
    }

    #[test]
    fn every_bidi_control_refused_in_canonical_text_is_escaped() {
        for code in 0..=0x10FFFF_u32 {
            let Some(c) = char::from_u32(code) else {
                continue;
            };
            if c.is_control() || crate::is_bidi_control(c) {
                assert!(is_escaped_in_untrusted(c), "U+{code:04X}");
            }
        }
    }

    #[test]
    fn the_table_is_sorted_and_disjoint() {
        for pair in FORMAT_RANGES.windows(2) {
            assert!(pair[0].0 <= pair[0].1 && pair[0].1 < pair[1].0);
        }
    }
}
