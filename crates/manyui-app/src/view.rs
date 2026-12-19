//! Routes and the views an engine shows (MUI-040).

use std::fmt;

use manyui_core::{is_bidi_control, Document};

/// The longest route, in bytes.
pub const ROUTE_BYTES: usize = 2048;

/// The most navigation entries a view holds.
pub const NAV_ENTRIES: usize = 64;

/// Why a route was refused. Names no content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteError {
    /// Empty or longer than 2048 bytes (`ROUTE_BYTES`).
    Length,
    /// A control or bidirectional formatting character, a space, a
    /// backslash or `#`.
    Character,
    /// A leading `/` (a route is relative to the console's base), or a
    /// `.` or `..` segment, or an encoded slash, backslash or percent, in
    /// its path: a route can never lead a link off the console.
    Shape,
}

impl fmt::Display for RouteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Length => "route is empty or too long",
            Self::Character => "route holds a character it may not",
            Self::Shape => "route is absolute or holds a dot segment or encoded separator",
        })
    }
}

impl std::error::Error for RouteError {}

fn plain(text: &str) -> bool {
    !text.chars().any(|c| c.is_control() || is_bidi_control(c))
}

/// A view's name, as the engine defines it: an opaque string such as
/// `nodes?label=gpu` or `nodes/n1`, relative to the console's base. Routes
/// come from product data and from URLs anyone can craft: engines treat
/// them as untrusted input, and hosts check them again. `web` maps it to the page's URL (deep
/// links, reload, back and forward); a native host keeps it in its
/// [`crate::History`]; `cli` takes it as an argument. It is never a URL an
/// adapter opens.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Route(String);

impl Route {
    /// Check `route`.
    ///
    /// # Errors
    ///
    /// See [`RouteError`].
    pub fn new(route: &str) -> Result<Self, RouteError> {
        if route.is_empty() || route.len() > ROUTE_BYTES {
            return Err(RouteError::Length);
        }
        if !plain(route)
            || route
                .chars()
                .any(|c| c.is_whitespace() || matches!(c, '\\' | '#'))
        {
            return Err(RouteError::Character);
        }
        // Routes often hold product data (names, IDs): checked so that a
        // link built from one stays under the console's base (MUI-040).
        let path = route.split('?').next().unwrap_or("");
        if path.starts_with('/') {
            return Err(RouteError::Shape);
        }
        for segment in path.split('/') {
            let lower = segment.to_ascii_lowercase();
            if lower.contains("%2f") || lower.contains("%5c") || lower.contains("%25") {
                return Err(RouteError::Shape);
            }
            if matches!(lower.replace("%2e", ".").as_str(), "." | "..") {
                return Err(RouteError::Shape);
            }
        }
        Ok(Self(route.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One entry of a view's navigation: a section of the console.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavEntry {
    pub route: Route,
    /// Public text (MUI-018).
    pub label: String,
    /// Whether the view shown belongs to this section.
    pub current: bool,
}

/// Why a view was refused. Names no content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewError {
    /// A navigation label is empty or holds a control or bidirectional
    /// formatting character.
    Label,
    /// More than 64 entries (`NAV_ENTRIES`), or more than one current.
    Navigation,
}

impl fmt::Display for ViewError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Label => "navigation label is empty or holds a control character",
            Self::Navigation => "too many navigation entries, or several current",
        })
    }
}

impl std::error::Error for ViewError {}

/// What an engine shows: a route and a public document, with the console's
/// navigation. The document is the same on every device; each adapter fits
/// the view to its width class (MUI-044).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    route: Route,
    document: Document,
    navigation: Vec<NavEntry>,
    stale_after_ms: Option<u32>,
}

impl View {
    /// A view of `route` showing `document`, already validated by
    /// `manyui-core`.
    ///
    /// # Errors
    ///
    /// See [`ViewError`].
    pub fn new(
        route: Route,
        document: Document,
        navigation: Vec<NavEntry>,
    ) -> Result<Self, ViewError> {
        if navigation.len() > NAV_ENTRIES
            || navigation.iter().filter(|entry| entry.current).count() > 1
        {
            return Err(ViewError::Navigation);
        }
        if navigation
            .iter()
            .any(|entry| entry.label.trim().is_empty() || !plain(&entry.label))
        {
            return Err(ViewError::Label);
        }
        Ok(Self {
            route,
            document,
            navigation,
            stale_after_ms: None,
        })
    }

    /// Say how old the view's data may get before the adapter says, in
    /// words, that it is out of date (MUI-041).
    #[must_use]
    pub fn with_stale_after(mut self, ms: u32) -> Self {
        self.stale_after_ms = Some(ms);
        self
    }

    pub fn route(&self) -> &Route {
        &self.route
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    pub fn navigation(&self) -> &[NavEntry] {
        &self.navigation
    }

    pub fn stale_after_ms(&self) -> Option<u32> {
        self.stale_after_ms
    }
}
