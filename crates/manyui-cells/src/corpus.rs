//! The characters every embedded size and weight must draw, and the
//! sequences that must be refused. Coverage is tested, not assumed.

use super::*;
use ratatui::buffer::Cell;
use ratatui::layout::Rect;
use ratatui::style::Style;

fn range(from: u32, to: u32) -> impl Iterator<Item = char> {
    (from..=to).filter_map(char::from_u32)
}

/// French, Latin-1 and Latin Extended-A text, the TUI's frames and blocks.
fn required() -> Vec<char> {
    let mut chars: Vec<char> = range(0x20, 0x7E).collect();
    // Latin-1 Supplement, except U+00AD SOFT HYPHEN: zero cells wide, so
    // ratatui never puts it in a cell (checked below).
    chars.extend(range(0xA0, 0xFF).filter(|c| *c != '\u{AD}'));
    chars.extend(range(0x100, 0x17F));
    // French typography: quotes, dashes, ellipsis, euro, narrow no-break
    // space, minus, bullets.
    chars.extend("‘’‚“”„‹›‐‑–—…€\u{202F}\u{2009}−•·".chars());
    // Frames: plain (manyui-tui), rounded, double and thick, with junctions.
    chars.extend("─│┌┐└┘├┤┬┴┼╭╮╯╰═║╔╗╚╝━┃┏┓┗┛".chars());
    // Blocks (half-block QR rows and bars) and marks.
    chars.extend("█▀▄▌▐░▒▓▲▼◀▶✓✗←↑→↓\u{FFFD}".chars());
    chars
}

fn cell(symbol: &str, modifier: Modifier) -> Cell {
    let mut cell = Cell::default();
    cell.set_symbol(symbol);
    cell.set_style(Style::default().add_modifier(modifier));
    cell
}

#[test]
fn every_size_and_weight_draws_the_required_corpus() {
    let palette = Palette::vga();
    for size in TerminusSize::ALL {
        let font = CellFont::terminus(size);
        for weight in [Modifier::empty(), Modifier::BOLD] {
            let missing: Vec<String> = required()
                .into_iter()
                .filter(|c| plan_cell(&cell(&c.to_string(), weight), &font, &palette).is_err())
                .map(|c| format!("U+{:04X}", u32::from(c)))
                .collect();
            assert!(missing.is_empty(), "{size:?} {weight:?}: {missing:?}");
        }
    }
}

#[test]
fn the_soft_hyphen_never_reaches_a_cell() {
    let mut buffer = Buffer::empty(Rect::new(0, 0, 4, 1));
    buffer.set_string(0, 0, "a\u{AD}b", Style::default());
    assert_eq!(buffer[(0, 0)].symbol(), "a");
    assert_eq!(buffer[(1, 0)].symbol(), "b");
}

#[test]
fn inkless_spaces_are_blank_in_the_font_too() {
    for size in TerminusSize::ALL {
        let font = CellFont::terminus(size);
        for weight in [Weight::Regular, Weight::Bold] {
            for c in INKLESS_SPACES {
                assert_eq!(c.width(), Some(1));
                if let Some(glyph) = font.glyph(c, weight) {
                    assert!(!glyph.has_ink(), "{size:?} U+{:04X}", u32::from(c));
                }
            }
        }
    }
    // The one Terminus lacks, which the rule covers.
    let font = CellFont::terminus(TerminusSize::Cell8x16);
    assert!(!font.has_glyph('\u{202F}', Weight::Regular));
}

#[test]
fn refuses_sequences_wide_characters_missing_glyphs_and_braille() {
    let font = CellFont::terminus(TerminusSize::Cell8x16);
    let palette = Palette::vga();
    let issue = |symbol: &str, modifier| plan_cell(&cell(symbol, modifier), &font, &palette).err();
    let plain = Modifier::empty();
    // Decomposed é: refused, never normalized to the precomposed glyph.
    assert_eq!(issue("e\u{301}", plain), Some(CellIssue::Sequence));
    assert_eq!(issue("é", plain), None);
    // Emoji with a variation selector, and a ZWJ sequence.
    assert_eq!(issue("\u{263A}\u{FE0F}", plain), Some(CellIssue::Sequence));
    assert_eq!(issue("👩\u{200D}💻", plain), Some(CellIssue::Sequence));
    // Two cells wide; zero cells wide.
    assert_eq!(issue("日", plain), Some(CellIssue::Width));
    assert_eq!(issue("\u{301}", plain), Some(CellIssue::Width));
    // Devanagari: no glyph, no fallback.
    assert_eq!(issue("\u{915}", plain), Some(CellIssue::NoGlyph));
    // Terminus has glyphs in U+2800–U+28FF but disclaims Braille support.
    assert!(font.has_glyph('\u{2801}', Weight::Regular));
    assert_eq!(issue("\u{2801}", plain), Some(CellIssue::NoGlyph));
    // Only bold, dim and reversed are drawn.
    assert_eq!(issue("a", Modifier::ITALIC), Some(CellIssue::Modifier));
    assert_eq!(issue("a", Modifier::UNDERLINED), Some(CellIssue::Modifier));
    assert_eq!(issue("a", Modifier::HIDDEN), Some(CellIssue::Modifier));
    assert_eq!(
        issue("a", Modifier::BOLD | Modifier::DIM | Modifier::REVERSED),
        None
    );
}

#[test]
fn bold_is_the_bold_font_not_the_regular_one() {
    let font = CellFont::terminus(TerminusSize::Cell8x16);
    assert_ne!(
        font.glyph('a', Weight::Regular),
        font.glyph('a', Weight::Bold)
    );
}

#[test]
fn draws_glyph_pixels_exactly_with_reverse_and_dim() {
    let font = CellFont::terminus(TerminusSize::Cell8x16);
    let palette = Palette::vga();
    let mut buffer = Buffer::empty(Rect::new(0, 0, 2, 1));
    buffer.set_string(0, 0, "é", Style::default().fg(Color::White).bg(Color::Blue));
    buffer.set_string(
        1,
        0,
        "A",
        Style::default().add_modifier(Modifier::REVERSED | Modifier::DIM),
    );
    // 2 × 1 cells in a 20 × 18 target: margins of 2 and 1 pixels.
    let mut image = PublicImage::new(20, 18, 1000).unwrap();
    image.fill_rect(0, 0, 20, 18, Rgb(1, 2, 3)).unwrap();
    draw_buffer(&buffer, &font, &palette, (20, 18), &mut image, || {}).unwrap();

    let white = Rgb(0xff, 0xff, 0xff).value();
    let blue = Rgb(0, 0, 0xaa).value();
    let e = font.glyph('é', Weight::Regular).unwrap();
    for (y, mask) in e.rows().iter().enumerate() {
        for x in 0..8 {
            let expected = if mask >> (7 - x) & 1 == 1 {
                white
            } else {
                blue
            };
            assert_eq!(
                image.pixel(2 + x, 1 + y as u32),
                Some(expected),
                "é {x},{y}"
            );
        }
    }
    // Reversed: background is the default foreground; dim: ink halfway.
    let gray = Rgb(0xaa, 0xaa, 0xaa);
    let ink = Rgb(0, 0, 0).halfway(gray).value();
    let a = font.glyph('A', Weight::Regular).unwrap();
    for (y, mask) in a.rows().iter().enumerate() {
        for x in 0..8 {
            let expected = if mask >> (7 - x) & 1 == 1 {
                ink
            } else {
                gray.value()
            };
            assert_eq!(
                image.pixel(10 + x, 1 + y as u32),
                Some(expected),
                "A {x},{y}"
            );
        }
    }
    // The margin is the palette background, all around.
    let black = palette.background.value();
    for (x, y) in [(0, 0), (19, 17), (1, 8), (18, 8), (10, 0), (10, 17)] {
        assert_eq!(image.pixel(x, y), Some(black), "margin {x},{y}");
    }
}

#[test]
fn a_refused_cell_leaves_the_target_untouched() {
    let font = CellFont::terminus(TerminusSize::Cell8x16);
    let mut buffer = Buffer::empty(Rect::new(0, 0, 3, 2));
    buffer.set_string(0, 0, "ab", Style::default());
    buffer.set_string(1, 1, "e\u{301}", Style::default());
    let mut image = PublicImage::new(24, 32, 1000).unwrap();
    let before = image.clone();
    assert_eq!(
        draw_buffer(&buffer, &font, &Palette::vga(), (24, 32), &mut image, || {}),
        Err(DrawError::Cell {
            column: 1,
            row: 1,
            issue: CellIssue::Sequence
        })
    );
    assert_eq!(image, before);
}
