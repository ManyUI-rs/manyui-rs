//! Untrusted text (MUI-043, MUI-046): text from outside the product's
//! record, such as a run log or a note, escaped totally and visibly, the
//! same way in every adapter.

/// The Unicode version of the Cf, Zl and Zp ranges that untrusted text
/// escapes.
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

/// `prefix`, a prefix of `escaped` (text from [`escape_untrusted`]),
/// shortened so that it never ends inside an escape: if it ends within
/// `<…>` or `<<`, it ends before that escape instead, so that an escape is
/// shown whole or not at all. Empty if `prefix` is not a prefix of
/// `escaped`; it never panics.
pub fn whole_escapes<'a>(escaped: &str, prefix: &'a str) -> &'a str {
    if !escaped.starts_with(prefix) {
        return "";
    }
    let end = prefix.len();
    let bytes = escaped.as_bytes();
    let mut at = 0;
    while at < end && at < bytes.len() {
        let next = if bytes[at] == b'<' {
            if bytes.get(at + 1) == Some(&b'<') {
                at + 2
            } else {
                escaped[at..]
                    .find('>')
                    .map_or(bytes.len(), |close| at + close + 1)
            }
        } else {
            at + escaped[at..].chars().next().map_or(1, char::len_utf8)
        };
        if next > end {
            return &prefix[..at];
        }
        at = next;
    }
    prefix
}

/// The pieces of escaped text: each escape (`<…>` or `<<`) whole, marked
/// `true`, and the text between escapes, marked `false`.
pub(crate) fn escaped_pieces(escaped: &str) -> Vec<(&str, bool)> {
    let mut pieces = Vec::new();
    let mut rest = escaped;
    while !rest.is_empty() {
        let (size, escape) = match rest.find('<') {
            Some(0) if rest.starts_with("<<") => (2, true),
            Some(0) => (rest.find('>').map_or(rest.len(), |close| close + 1), true),
            Some(open) => (open, false),
            None => (rest.len(), false),
        };
        pieces.push((&rest[..size], escape));
        rest = &rest[size..];
    }
    pieces
}

/// `escaped` cut to at most `room` wide as `width` measures it, never
/// inside an escape: escapes are kept whole or dropped, and the text
/// between them is cut with `cut`, which may also transliterate it (the
/// console font) as it does for any cell.
pub(crate) fn cut_escaped(
    escaped: &str,
    room: usize,
    width: fn(&str) -> usize,
    cut: fn(&str, usize) -> String,
) -> String {
    let mut out = String::new();
    let mut used = 0;
    for (piece, escape) in escaped_pieces(escaped) {
        let size = width(piece);
        if used + size <= room {
            out.push_str(piece);
            used += size;
            continue;
        }
        if !escape {
            out.push_str(&cut(piece, room - used));
        }
        break;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_escapes_is_total() {
        assert_eq!(whole_escapes("ab<ESC>", "?"), "");
        assert_eq!(whole_escapes("日<ESC>", "?<E"), "");
        assert_eq!(whole_escapes("é<ESC>", "é<E"), "é");
    }

    #[test]
    fn cut_escaped_never_splits_an_escape_whatever_the_cut_does() {
        fn chars(text: &str) -> usize {
            text.chars().count()
        }
        // A cut that transliterates, as the console font does: byte
        // lengths change, the result is no prefix of the input.
        fn ascii(text: &str, room: usize) -> String {
            text.chars()
                .map(|c| if c.is_ascii() { c } else { '?' })
                .take(room)
                .collect()
        }
        let escaped = escape_untrusted("日日é\u{1B}éé<x\u{202E}y");
        assert_eq!(escaped, "日日é<ESC>éé<<x<U+202E>y");
        for room in 0..=escaped.chars().count() + 2 {
            let cut = cut_escaped(&escaped, room, chars, ascii);
            assert!(chars(&cut) <= room, "{room}: {cut}");
            // Every escape left is whole.
            for (piece, escape) in escaped_pieces(&cut) {
                assert!(
                    !escape || piece == "<<" || piece.ends_with('>'),
                    "{room}: {cut}"
                );
            }
        }
        assert_eq!(cut_escaped(&escaped, 5, chars, ascii), "日日é");
        assert_eq!(cut_escaped(&escaped, 2, chars, ascii), "??");
        assert_eq!(cut_escaped(&escaped, 8, chars, ascii), "日日é<ESC>");
    }

    #[test]
    fn a_cut_never_falls_inside_an_escape() {
        let escaped = escape_untrusted("ab\u{202E}c<d");
        assert_eq!(escaped, "ab<U+202E>c<<d");
        let cut = |n: usize| whole_escapes(&escaped, &escaped[..n]);
        assert_eq!(cut(2), "ab");
        for inside in 3..10 {
            assert_eq!(cut(inside), "ab", "{inside}");
        }
        assert_eq!(cut(10), "ab<U+202E>");
        assert_eq!(cut(11), "ab<U+202E>c");
        assert_eq!(cut(12), "ab<U+202E>c");
        assert_eq!(cut(13), "ab<U+202E>c<<");
        assert_eq!(cut(escaped.len()), escaped);
        let wide = escape_untrusted("日本\u{1B}語");
        assert_eq!(whole_escapes(&wide, &wide[..8]), "日本");
    }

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
