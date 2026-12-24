//! Colours, light and dark schemes, and the contrast check.

/// An sRGB colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// As an XRGB8888 pixel value.
    pub const fn value(self) -> u32 {
        ((self.0 as u32) << 16) | ((self.1 as u32) << 8) | (self.2 as u32)
    }

    /// WCAG 2 relative luminance.
    pub fn luminance(self) -> f64 {
        fn channel(c: u8) -> f64 {
            let c = f64::from(c) / 255.0;
            if c <= 0.039_28 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * channel(self.0) + 0.7152 * channel(self.1) + 0.0722 * channel(self.2)
    }

    /// WCAG 2 contrast ratio, from 1 to 21.
    pub fn contrast(self, other: Rgb) -> f64 {
        let (a, b) = (self.luminance(), other.luminance());
        let (light, dark) = if a > b { (a, b) } else { (b, a) };
        (light + 0.05) / (dark + 0.05)
    }
}

/// Least contrast of text with its background (WCAG 2, AA).
pub const TEXT_CONTRAST: f64 = 4.5;
/// Least contrast of the focus ring, borders and marks (WCAG 2, AA).
pub const MARK_CONTRAST: f64 = 3.0;

/// The colours of one scheme (UI-007..UI-010).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scheme {
    pub background: Rgb,
    /// Header, footer, boxes and unfocused buttons.
    pub surface: Rgb,
    pub text: Rgb,
    pub muted: Rgb,
    /// Focused rows and buttons, selection marks, checks, progress: a
    /// colour for fills and marks, checked at [`MARK_CONTRAST`] against
    /// the background and the surface (WCAG 2, 1.4.11). Never text.
    pub accent: Rgb,
    /// Links: text, checked at [`TEXT_CONTRAST`] against the background
    /// and the surface.
    pub link: Rgb,
    /// Text on the accent.
    pub on_accent: Rgb,
    /// The focus ring.
    pub focus: Rgb,
    pub warning: Rgb,
    pub error: Rgb,
}

impl Scheme {
    /// The built-in light scheme; every pair passes.
    pub const fn light() -> Self {
        Self {
            background: Rgb(250, 250, 250),
            surface: Rgb(236, 238, 241),
            text: Rgb(28, 30, 33),
            muted: Rgb(84, 89, 95),
            accent: Rgb(0, 90, 158),
            link: Rgb(0, 90, 158),
            on_accent: Rgb(255, 255, 255),
            focus: Rgb(0, 90, 158),
            warning: Rgb(176, 80, 0),
            error: Rgb(180, 30, 30),
        }
    }

    /// The built-in dark scheme; every pair passes.
    pub const fn dark() -> Self {
        Self {
            background: Rgb(24, 26, 29),
            surface: Rgb(36, 39, 43),
            text: Rgb(236, 238, 241),
            muted: Rgb(170, 176, 184),
            accent: Rgb(110, 170, 240),
            link: Rgb(110, 170, 240),
            on_accent: Rgb(16, 20, 24),
            focus: Rgb(110, 170, 240),
            warning: Rgb(240, 170, 60),
            error: Rgb(240, 110, 110),
        }
    }

    /// Whether every pair the renderer draws passes its threshold.
    pub fn passes(&self) -> bool {
        self.failures() == 0
    }

    fn failures(&self) -> u32 {
        let text = |fg: Rgb, bg: Rgb| u32::from(fg.contrast(bg) < TEXT_CONTRAST);
        let mark = |fg: Rgb, bg: Rgb| u32::from(fg.contrast(bg) < MARK_CONTRAST);
        text(self.text, self.background)
            + text(self.text, self.surface)
            + text(self.muted, self.background)
            + text(self.muted, self.surface)
            + text(self.on_accent, self.accent)
            + text(self.link, self.background)
            + text(self.link, self.surface)
            + mark(self.focus, self.background)
            // Fills and marks, in the content and in the footer.
            + mark(self.accent, self.background)
            + mark(self.accent, self.surface)
            + mark(self.warning, self.background)
            + mark(self.warning, self.surface)
            + mark(self.error, self.background)
            + mark(self.error, self.surface)
            + mark(self.muted, self.background)
    }

    /// This scheme with every failing pair replaced by the built-in
    /// scheme's colours (light or dark, as the background): never a pair
    /// that fails. UI-008 makes the engine check the scheme already; this
    /// is a second line of defence.
    pub fn accessible(self) -> Self {
        let fallback = if self.background.luminance() > 0.18 {
            Self::light()
        } else {
            Self::dark()
        };
        let mut s = self;
        if s.text.contrast(s.background) < TEXT_CONTRAST
            || s.text.contrast(s.surface) < TEXT_CONTRAST
        {
            s.text = fallback.text;
            if s.text.contrast(s.background) < TEXT_CONTRAST
                || s.text.contrast(s.surface) < TEXT_CONTRAST
            {
                s.background = fallback.background;
                s.surface = fallback.surface;
            }
        }
        if s.muted.contrast(s.background) < TEXT_CONTRAST
            || s.muted.contrast(s.surface) < TEXT_CONTRAST
        {
            s.muted = fallback.muted;
            if s.muted.contrast(s.background) < TEXT_CONTRAST
                || s.muted.contrast(s.surface) < TEXT_CONTRAST
            {
                s.muted = s.text;
            }
        }
        if s.on_accent.contrast(s.accent) < TEXT_CONTRAST
            || s.accent.contrast(s.background) < MARK_CONTRAST
            || s.accent.contrast(s.surface) < MARK_CONTRAST
        {
            s.accent = fallback.accent;
            s.on_accent = fallback.on_accent;
        }
        if s.link.contrast(s.background) < TEXT_CONTRAST
            || s.link.contrast(s.surface) < TEXT_CONTRAST
        {
            s.link = fallback.link;
            if s.link.contrast(s.background) < TEXT_CONTRAST
                || s.link.contrast(s.surface) < TEXT_CONTRAST
            {
                s.link = s.text;
            }
        }
        if s.focus.contrast(s.background) < MARK_CONTRAST {
            s.focus = fallback.focus;
        }
        if s.warning.contrast(s.background) < MARK_CONTRAST
            || s.warning.contrast(s.surface) < MARK_CONTRAST
        {
            s.warning = fallback.warning;
        }
        if s.error.contrast(s.background) < MARK_CONTRAST
            || s.error.contrast(s.surface) < MARK_CONTRAST
        {
            s.error = fallback.error;
        }
        if s.passes() {
            s
        } else {
            fallback
        }
    }
}

/// What the renderer draws a document with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Style {
    /// The chosen scheme; failing pairs are replaced when the renderer is
    /// made ([`Scheme::accessible`]).
    pub scheme: Scheme,
    /// The product name shown in the header, if any. Public text.
    pub product: Option<String>,
    /// The product's logo as SVG, shown in the header, if any; at most
    /// [`crate::MAX_LOGO_BYTES`]. Nothing it refers to is loaded.
    pub logo_svg: Option<Vec<u8>>,
}

impl Style {
    pub fn light() -> Self {
        Self {
            scheme: Scheme::light(),
            product: None,
            logo_svg: None,
        }
    }

    pub fn dark() -> Self {
        Self {
            scheme: Scheme::dark(),
            product: None,
            logo_svg: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_schemes_pass() {
        assert!(Scheme::light().passes());
        assert!(Scheme::dark().passes());
        assert_eq!(Scheme::light().accessible(), Scheme::light());
        assert_eq!(Scheme::dark().accessible(), Scheme::dark());
    }

    #[test]
    fn failing_pairs_are_replaced_and_passing_ones_kept() {
        let mut scheme = Scheme::light();
        scheme.text = Rgb(200, 200, 200);
        scheme.accent = Rgb(120, 0, 120);
        let fixed = scheme.accessible();
        assert!(fixed.passes());
        assert_eq!(fixed.text, Scheme::light().text);
        // A brand accent that passes is kept.
        assert_eq!(fixed.accent, Rgb(120, 0, 120));
    }

    #[test]
    fn an_accent_is_a_mark_and_a_link_is_text() {
        // KmsConsole's dark scheme: the teal accent is 3.44:1 on the
        // background, enough for fills and marks, and is kept.
        let mut scheme = Scheme::dark();
        scheme.background = Rgb(0x0e, 0x1b, 0x1d);
        scheme.surface = Rgb(0x0e, 0x1b, 0x1d);
        scheme.accent = Rgb(0x06, 0x7b, 0x77);
        scheme.on_accent = Rgb(255, 255, 255);
        scheme.link = Rgb(0x6f, 0xd8, 0xcd);
        let contrast = scheme.accent.contrast(scheme.background);
        assert!(
            (MARK_CONTRAST..TEXT_CONTRAST).contains(&contrast),
            "{contrast}"
        );
        assert!(scheme.passes());
        assert_eq!(scheme.accessible(), scheme);
        // The same colour as a link is too light for text: only the link
        // is replaced.
        scheme.link = scheme.accent;
        assert!(!scheme.passes());
        let fixed = scheme.accessible();
        assert!(fixed.passes());
        assert_eq!(fixed.accent, Rgb(0x06, 0x7b, 0x77));
        assert_eq!(fixed.link, Scheme::dark().link);
    }

    #[test]
    fn an_accent_below_three_to_one_is_replaced() {
        let mut scheme = Scheme::light();
        scheme.accent = Rgb(150, 190, 230);
        scheme.on_accent = Rgb(0, 0, 0);
        assert!(scheme.accent.contrast(scheme.background) < MARK_CONTRAST);
        let fixed = scheme.accessible();
        assert!(fixed.passes());
        assert_eq!(fixed.accent, Scheme::light().accent);
        assert_eq!(fixed.link, Scheme::light().link);
    }

    #[test]
    fn a_scheme_failing_everywhere_becomes_the_built_in_one() {
        let grey = Rgb(128, 128, 128);
        let scheme = Scheme {
            background: grey,
            surface: grey,
            text: grey,
            muted: grey,
            accent: grey,
            link: grey,
            on_accent: grey,
            focus: grey,
            warning: grey,
            error: grey,
        };
        assert!(scheme.accessible().passes());
    }

    #[test]
    fn contrast_is_symmetric_and_bounded() {
        let black = Rgb(0, 0, 0);
        let white = Rgb(255, 255, 255);
        assert!((black.contrast(white) - 21.0).abs() < 1e-9);
        assert!((white.contrast(black) - 21.0).abs() < 1e-9);
        assert!((white.contrast(white) - 1.0).abs() < 1e-9);
    }
}
