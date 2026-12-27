// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! Row icons (MUI-071 §3): what an entry of a tree, table or tiles is, a
//! folder, an image, an archive, given by the host as a document mark by
//! widget and item ([`crate::Document::with_icon`]), so that no row gains a
//! field (GV-01). An icon is a name from a closed set, never a path, a URL,
//! a code point, a font name or image bytes (GV-02); it holds no sign of
//! trust or state (GV-04), and no renderer ever chooses one itself, from a
//! file name, an extension or contents (GV-05). Like a tone, an icon is
//! never the only cue: its word in [`crate::Labels`] is its text
//! equivalent, and a host says the kind in text where it matters (GV-03).

/// What an entry is (GV-02): twenty names, FileManager's list. `Document`
/// is a PDF or office document, `Computer` the root or the machine,
/// `Drive` a hard disk, `Removable` a removable drive and `Network` a
/// share or a server. A link takes `Link`: emblems over another icon are
/// not in this set (GV-04).
///
/// More icons may come: match with a wildcard arm.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Folder,
    File,
    Text,
    Document,
    Image,
    Audio,
    Video,
    Archive,
    Code,
    Executable,
    Link,
    Home,
    Desktop,
    Downloads,
    Computer,
    Drive,
    Removable,
    Network,
    Trash,
    Unknown,
}

impl Icon {
    /// Every icon, in the order of the set.
    pub const ALL: [Icon; 20] = [
        Icon::Folder,
        Icon::File,
        Icon::Text,
        Icon::Document,
        Icon::Image,
        Icon::Audio,
        Icon::Video,
        Icon::Archive,
        Icon::Code,
        Icon::Executable,
        Icon::Link,
        Icon::Home,
        Icon::Desktop,
        Icon::Downloads,
        Icon::Computer,
        Icon::Drive,
        Icon::Removable,
        Icon::Network,
        Icon::Trash,
        Icon::Unknown,
    ];

    /// The icon's name as `manyui-document/1` writes it, in kebab case:
    /// `"folder"`, `"executable"` (GV-02).
    pub const fn name(self) -> &'static str {
        match self {
            Icon::Folder => "folder",
            Icon::File => "file",
            Icon::Text => "text",
            Icon::Document => "document",
            Icon::Image => "image",
            Icon::Audio => "audio",
            Icon::Video => "video",
            Icon::Archive => "archive",
            Icon::Code => "code",
            Icon::Executable => "executable",
            Icon::Link => "link",
            Icon::Home => "home",
            Icon::Desktop => "desktop",
            Icon::Downloads => "downloads",
            Icon::Computer => "computer",
            Icon::Drive => "drive",
            Icon::Removable => "removable",
            Icon::Network => "network",
            Icon::Trash => "trash",
            Icon::Unknown => "unknown",
        }
    }

    /// The icon named `name` ([`Self::name`]), or `None` for a name this
    /// version does not know, which a decoder refuses rather than guess
    /// (GV-02).
    pub fn from_name(name: &str) -> Option<Icon> {
        Self::ALL.into_iter().find(|icon| icon.name() == name)
    }

    /// The one-character ASCII marker text renderers draw, with a space,
    /// before a row's first cell (GV-11), after Midnight Commander: `/` for
    /// a folder, `@` for a link, and a space for every other icon. An
    /// executable has no marker: `*` is the selection's mark (MUI-069
    /// MS-32), and every other sign already means something in these
    /// renderers; a host says it in text where it matters (GV-03).
    pub const fn text_marker(self) -> char {
        match self {
            Icon::Folder => '/',
            Icon::Link => '@',
            _ => ' ',
        }
    }
}

/// The words of the icons in [`crate::Labels::icons`], their text
/// equivalents for assistive technology (GV-03, GV-14): `"folder"` in
/// English.
///
/// Build them from [`IconLabels::english`] with the struct update syntax,
/// so that an icon added later takes its English word instead of breaking
/// the build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IconLabels<'a> {
    pub folder: &'a str,
    pub file: &'a str,
    pub text: &'a str,
    pub document: &'a str,
    pub image: &'a str,
    pub audio: &'a str,
    pub video: &'a str,
    pub archive: &'a str,
    pub code: &'a str,
    pub executable: &'a str,
    pub link: &'a str,
    pub home: &'a str,
    pub desktop: &'a str,
    pub downloads: &'a str,
    pub computer: &'a str,
    pub drive: &'a str,
    pub removable: &'a str,
    pub network: &'a str,
    pub trash: &'a str,
    pub unknown: &'a str,
}

impl<'a> IconLabels<'a> {
    /// The word of `icon`.
    pub const fn word(&self, icon: Icon) -> &'a str {
        match icon {
            Icon::Folder => self.folder,
            Icon::File => self.file,
            Icon::Text => self.text,
            Icon::Document => self.document,
            Icon::Image => self.image,
            Icon::Audio => self.audio,
            Icon::Video => self.video,
            Icon::Archive => self.archive,
            Icon::Code => self.code,
            Icon::Executable => self.executable,
            Icon::Link => self.link,
            Icon::Home => self.home,
            Icon::Desktop => self.desktop,
            Icon::Downloads => self.downloads,
            Icon::Computer => self.computer,
            Icon::Drive => self.drive,
            Icon::Removable => self.removable,
            Icon::Network => self.network,
            Icon::Trash => self.trash,
            Icon::Unknown => self.unknown,
        }
    }
}

impl IconLabels<'static> {
    pub const fn english() -> Self {
        Self {
            folder: "folder",
            file: "file",
            text: "text",
            document: "document",
            image: "image",
            audio: "audio",
            video: "video",
            archive: "archive",
            code: "code",
            executable: "executable",
            link: "link",
            home: "home",
            desktop: "desktop",
            downloads: "downloads",
            computer: "computer",
            drive: "drive",
            removable: "removable drive",
            network: "network",
            trash: "trash",
            unknown: "unknown",
        }
    }
}

/// Why icon marks were refused ([`crate::DocumentError::InvalidIcon`]).
///
/// More variants may come: match with a wildcard arm that fails closed.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IconProblem {
    /// The widget is not a tree, table or tiles of the body (GV-01): JSON
    /// code `icon.item`, as for an item.
    Widget,
    /// The widget does not hold the item (GV-01): `icon.item`.
    Item,
    /// The item already has an icon (GV-39): `icon.repeated`.
    Repeated,
}

#[cfg(test)]
mod tests;
