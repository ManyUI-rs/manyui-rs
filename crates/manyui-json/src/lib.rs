//! `manyui-document/1`: public ManyUI documents as JSON, for hosts outside
//! Rust such as a page's JavaScript (MUI-033).
//!
//! [`decode`] reads a document and validates it with `manyui-core` before
//! anything can draw it; an invalid one is refused whole, with a stable
//! [`JsonError::code`] and the widget or item ID concerned, never with the
//! document's text. [`encode`] writes a document a Rust host built. The
//! format is published as a JSON Schema (draft 2020-12), [`SCHEMA`], so that
//! hosts can check their output in CI.
//!
//! What the adapter gives back, a choice made or an action on an item, is
//! `manyui-intent/1`: [`encode_event`], [`decode_event`] and
//! [`INTENT_SCHEMA`].
//!
//! On-screen-only content is never serialized (MUI-018): a `slot` is refused
//! both ways. Integers stay within what a JavaScript number holds exactly
//! ([`MAX_SAFE_INTEGER`]), and groups nest at most [`GROUP_DEPTH`] deep, so
//! that every document [`encode`] writes, [`decode`] reads back.
//!
//! Arrays and objects nest at most [`MAX_JSON_DEPTH`] deep in a valid
//! document, and [`decode`] refuses deeper JSON (`json.depth`) with
//! [`check_depth`], a scan without recursion, before anything parses it:
//! the decoder's recursion, and so its stack, is bounded by that depth
//! whatever the input. A firmware can run the same scan on its own buffer.
//!
//! `no_std` with `alloc`, as `manyui-core` is: the default `std` feature
//! only turns on serde's and serde_json's own, so that without it the crate
//! builds for microcontrollers without an operating system, such as
//! `riscv32imafc-unknown-none-elf`. Only its own unit tests link `std`, for
//! the test harness.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

use alloc::{
    borrow::ToOwned,
    string::{String, ToString},
    vec::Vec,
};

use manyui_core::{
    Align, AreaProblem, CheckState, Choice, Column, CommandProblem, CommandSetProblem,
    ControlProblem, Direction, Document, DocumentError, DrawingProblem, EntryProblem, FieldValue,
    FilterOption, IconProblem, InitialFocusProblem, InstrumentKind, InstrumentProblem, LinkTarget,
    NonFinite, PresentationProblem, Range, RangeRole, RegionProblem, RegionRole, SecretRepeat,
    Shading, ShortcutProblem, Sort, SortDirection, SplitProblem, StandardProblem, StatusTone,
    StepState, Stroke, StrokePoint, TableRow, TextMark, Tile, Tone, TraitValue, TreeRow, Widget,
    Window,
};
use serde::{Deserialize, Serialize};

use command::{
    command_from, command_to, shortcut_from, shortcut_to, standard_decl_from, standard_decl_to,
    ItemCommandJson, Keyed, ShortcutJson, StandardDeclJson,
};
use region::{region_from, region_to, split_from, split_to, RegionJson, SplitJson};
use view::{icon_from, icon_to, presentation_from, presentation_to, PresentationJson};

/// The format's version, the value of its `version` member.
pub const VERSION: &str = "manyui-document/1";

/// The JSON Schema (draft 2020-12) of `manyui-document/1`.
pub const SCHEMA: &str = include_str!("../schema/manyui-document-1.schema.json");

/// The largest integer a JavaScript number holds exactly (2^53 − 1).
pub const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

/// How deep groups may nest, counting the root.
pub const GROUP_DEPTH: usize = 32;

/// How deep arrays and objects nest in a valid `manyui-document/1`
/// document, each `{` and `[` counting one level, the document's own
/// object the first: 70.
///
/// A contract of this crate: no valid document is deeper, and [`decode`]
/// refuses deeper JSON as `json.depth` before anything parses it, so that
/// its recursion is bounded by this depth, whatever the input. There is no
/// margin: the deepest valid document is exactly this deep. A later
/// version of the format may raise it; its changelog will say so. Since
/// the depth is checked before the version, a later version's document
/// nested deeper is refused by this one as `json.depth`, not `version`.
/// [`check_depth_within`] checks a lower depth of the caller's choice.
///
/// The deepest document is a drawing in the innermost of [`GROUP_DEPTH`]
/// nested groups of the root:
///
/// - 1: the document, `{`;
/// - 2 to 65: each of the 32 groups, its object and its `children` array;
/// - 66: the drawing, `{`; 67: `strokes`, `[`; 68: a stroke, `{`; 69: its
///   `points`, `[`; 70: a point, `[x, y, width]`.
///
/// Every other leaf there is shallower: a tree, table or tiles reaches 69
/// (`rows`, a row, its `cells`; `tiles`, a tile, its `{"category": n}`
/// tone), an instrument 68 (its `traits`, then a trait's array, which
/// holds no array: [`manyui_core::MAX_TRAIT_DEPTH`] is 1; its `ranges` no
/// deeper), a filter's options and a text area's marks 68 (its `marks`,
/// then a mark), a field's `{"known": …}`, a link's target or an untrusted
/// widget's lines 67. The footer starts one level deeper, at its `[`, but
/// holds no drawing, instrument, collection, control, untrusted widget or
/// text area: its deepest leaf is a field in 32 groups, 68. The marks are
/// shallow: `item_commands` and
/// `standard_commands` reach 5 (a command's `shortcut`), the others 4 at
/// most.
///
/// As an indication only, not a guarantee: the reference integration
/// measured `decode`'s stack on an emulated ESP32-S31 (`riscv32imafc`,
/// a release build, before this bound) for nested groups at 6,112 bytes
/// plus 424 bytes per JSON level (each `{` or `[`, so 848 bytes a
/// group), within 32 bytes from 8 to 126 levels: 19,680 bytes at 32
/// levels, 34,064 bytes for 32 groups (66 levels), 59,536 bytes for 62
/// groups (126 levels), which only serde_json's limit refused, after
/// parsing them all, and which is now refused before parsing. That puts
/// this depth at about 35.8 KB; a drawing's last five levels are typed
/// and were not measured, and groups bound them from above. An unknown
/// member of a widget costs about 240 bytes per level of arrays and 144
/// per level of objects. The stack depends on the target, the compiler,
/// its options and the input: measure your own.
pub const MAX_JSON_DEPTH: usize = 1 + 2 * GROUP_DEPTH + 5;

// serde_json refuses JSON nested 128 levels deep on its own (as
// `json.syntax`); the scan refuses it first, by name.
const _: () = assert!(MAX_JSON_DEPTH < 128 && intent::MAX_INTENT_DEPTH < 128);

/// Why a document was refused. Names no document text: only a stable code,
/// the IDs concerned (public, MUI-018) and, for malformed JSON, a position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsonError {
    code: &'static str,
    widget: Option<String>,
    item: Option<String>,
    trait_name: Option<String>,
    position: Option<(usize, usize)>,
}

impl JsonError {
    fn new(code: &'static str) -> Self {
        Self {
            code,
            widget: None,
            item: None,
            trait_name: None,
            position: None,
        }
    }

    fn widget(code: &'static str, widget: &str) -> Self {
        Self {
            widget: Some(widget.to_owned()),
            ..Self::new(code)
        }
    }

    /// A stable code, such as `json.syntax`, `json.depth`, `version`,
    /// `on-screen-only` or `collection.duplicate-item-id`; the schema's
    /// description lists them.
    /// More may come: a host treats an unknown code as a refusal.
    pub fn code(&self) -> &'static str {
        self.code
    }

    /// The widget concerned, when one is known.
    pub fn widget_id(&self) -> Option<&str> {
        self.widget.as_deref()
    }

    /// The item concerned in a tree, table or tiles widget, when one is.
    pub fn item_id(&self) -> Option<&str> {
        self.item.as_deref()
    }

    /// The instrument trait concerned (MUI-056), when one is: a name of
    /// the contract or the one the document gave, public as IDs are.
    pub fn trait_name(&self) -> Option<&str> {
        self.trait_name.as_deref()
    }

    /// The line and column, from 1, where malformed JSON was found; for
    /// `json.depth`, those of the `[` or `{` one level too deep, the column
    /// in bytes.
    pub fn position(&self) -> Option<(usize, usize)> {
        self.position
    }
}

impl core::fmt::Display for JsonError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.code)?;
        if let Some((line, column)) = self.position {
            write!(f, " at line {line}, column {column}")?;
        }
        Ok(())
    }
}

impl core::error::Error for JsonError {}

impl From<DocumentError> for JsonError {
    fn from(error: DocumentError) -> Self {
        use manyui_core::CollectionProblem as P;
        match error {
            DocumentError::EmptyScreenId => Self::new("empty-screen-id"),
            DocumentError::EmptyWidgetId => Self::new("empty-widget-id"),
            DocumentError::DuplicateWidgetId => Self::new("duplicate-widget-id"),
            DocumentError::ChoiceInFooter => Self::new("choice-in-footer"),
            DocumentError::CollectionInFooter => Self::new("collection-in-footer"),
            DocumentError::RevisionBackwards => Self::new("revision-backwards"),
            DocumentError::ControlInFooter => Self::new("control-in-footer"),
            DocumentError::UntrustedInFooter => Self::new("untrusted-in-footer"),
            DocumentError::InvalidLink { widget } => Self::widget("link", &widget),
            DocumentError::InvalidControl { widget, problem } => Self::widget(
                match problem {
                    ControlProblem::AppliesTo => "control.applies-to",
                    ControlProblem::OptionId => "control.option-id",
                    ControlProblem::Selection => "control.selection",
                },
                &widget,
            ),
            DocumentError::UntrustedColumn { widget, .. } => {
                Self::widget("untrusted-column", &widget)
            }
            DocumentError::ActionNotChoice { widget } => Self::widget("action", &widget),
            DocumentError::InvalidLang => Self::new("lang"),
            DocumentError::LiteralWidget { widget } => Self::widget("literal", &widget),
            DocumentError::LiteralColumn { widget, .. } => Self::widget("literal-column", &widget),
            DocumentError::FullViewWindow { widget } => Self::widget("full-view.window", &widget),
            DocumentError::FullViewPager { widget } => Self::widget("full-view.pager", &widget),
            DocumentError::InvalidCommand { widget, problem } => Self::widget(
                match problem {
                    CommandProblem::Widget => "command.widget",
                    CommandProblem::Repeated => "command.repeated",
                    CommandProblem::Id => "command.id",
                    CommandProblem::Duplicate => "command.duplicate",
                    CommandProblem::Label => "command.label",
                    CommandProblem::TooMany => "command.too-many",
                    _ => "command.invalid",
                },
                &widget,
            ),
            DocumentError::InvalidCommandSet {
                widget, problem, ..
            } => Self::widget(
                match problem {
                    CommandSetProblem::Widget => "command.widget",
                    CommandSetProblem::Item => "command.item",
                    CommandSetProblem::Unknown => "command.unknown",
                    CommandSetProblem::Duplicate => "command.set-duplicate",
                    CommandSetProblem::Repeated => "command.set-repeated",
                    _ => "command.invalid",
                },
                &widget,
            ),
            DocumentError::InvalidStandard { widget, problem } => Self::widget(
                match problem {
                    StandardProblem::Widget => "standard.widget",
                    StandardProblem::Repeated => "standard.repeated",
                    StandardProblem::Duplicate => "standard.duplicate",
                    StandardProblem::SelectAll => "standard.select-all",
                    _ => "standard.invalid",
                },
                &widget,
            ),
            DocumentError::InvalidShortcut { widget, problem } => Self::widget(
                match problem {
                    ShortcutProblem::Key => "shortcut.key",
                    ShortcutProblem::Case => "shortcut.case",
                    ShortcutProblem::Duplicate => "shortcut.duplicate",
                    ShortcutProblem::Target => "shortcut.target",
                    ShortcutProblem::BareDestructive => "shortcut.bare-destructive",
                    ShortcutProblem::FocusKey => "shortcut.focus-key",
                    _ => "shortcut.invalid",
                },
                &widget,
            ),
            DocumentError::ReservedShortcut { widget } => {
                Self::widget("shortcut.reserved", &widget)
            }
            DocumentError::ShortcutWithSecretEntry => Self::new("shortcut.secret-entry"),
            DocumentError::CommandWithSecretEntry => Self::new("command.secret-entry"),
            DocumentError::InvalidRegion { widget, problem } => Self::widget(
                match problem {
                    RegionProblem::Place => "region.place",
                    RegionProblem::Main => "region.main",
                    RegionProblem::Duplicate => "region.duplicate",
                    RegionProblem::Label => "region.label",
                    RegionProblem::Repeated => "region.repeated",
                    RegionProblem::FullView => "region.full-view",
                    RegionProblem::Secret => "region.secret",
                    _ => "region.invalid",
                },
                &widget,
            ),
            DocumentError::InvalidSplit { widget, problem } => Self::widget(
                match problem {
                    SplitProblem::Region => "split.region",
                    SplitProblem::Extent => "split.extent",
                    SplitProblem::Repeated => "split.repeated",
                    _ => "split.invalid",
                },
                &widget,
            ),
            DocumentError::InvalidIcon {
                widget,
                item,
                problem,
            } => Self {
                item: Some(item),
                ..Self::widget(
                    match problem {
                        // GV-01: a widget of another kind, as an item not
                        // held, is `icon.item`.
                        IconProblem::Widget | IconProblem::Item => "icon.item",
                        IconProblem::Repeated => "icon.repeated",
                        _ => "icon.invalid",
                    },
                    &widget,
                )
            },
            DocumentError::InvalidPresentation { widget, problem } => Self::widget(
                match problem {
                    PresentationProblem::Widget => "presentation.widget",
                    PresentationProblem::Column => "presentation.column",
                    PresentationProblem::Repeated => "presentation.repeated",
                    _ => "presentation.invalid",
                },
                &widget,
            ),
            DocumentError::InitialFocus { widget, problem } => Self::widget(
                match problem {
                    InitialFocusProblem::Widget => "initial-focus.widget",
                    InitialFocusProblem::Disabled => "initial-focus.disabled",
                    InitialFocusProblem::Collapsed => "initial-focus.collapsed",
                    _ => "initial-focus.invalid",
                },
                &widget,
            ),
            DocumentError::DrawingInFooter => Self::new("drawing-in-footer"),
            DocumentError::InvalidDrawing { widget, problem } => Self::widget(
                match problem {
                    DrawingProblem::Name => "drawing.name",
                    DrawingProblem::Text => "drawing.text",
                    DrawingProblem::EmptyStroke => "drawing.empty-stroke",
                    DrawingProblem::TooManyStrokes => "drawing.too-many-strokes",
                    DrawingProblem::TooManyPoints => "drawing.too-many-points",
                    DrawingProblem::Point => "drawing.point",
                    _ => "drawing.invalid",
                },
                &widget,
            ),
            DocumentError::InstrumentInFooter => Self::new("instrument-in-footer"),
            DocumentError::EntriesInFooter => Self::new("entries-in-footer"),
            DocumentError::AreaInFooter => Self::new("area-in-footer"),
            DocumentError::InvalidArea { widget, problem } => Self::widget(
                match problem {
                    AreaProblem::Label => "area.label",
                    AreaProblem::Value => "area.value",
                    AreaProblem::TooLong => "area.too-long",
                    AreaProblem::TooManyLines => "area.too-many-lines",
                    AreaProblem::MaxLength => "area.max-length",
                    AreaProblem::MaxLines => "area.max-lines",
                    AreaProblem::Caret => "area.caret",
                    AreaProblem::Selection => "area.selection",
                    AreaProblem::Error => "area.error",
                    AreaProblem::Mark => "area.mark",
                    _ => "area.invalid",
                },
                &widget,
            ),
            DocumentError::InvalidEntry { widget, problem } => Self::widget(
                match problem {
                    EntryProblem::Label => "entry.label",
                    EntryProblem::Value => "entry.value",
                    EntryProblem::Direction => "entry.direction",
                    EntryProblem::TooLong => "entry.too-long",
                    EntryProblem::MaxLength => "entry.max-length",
                    EntryProblem::Caret => "entry.caret",
                    EntryProblem::Error => "entry.error",
                    _ => "entry.invalid",
                },
                &widget,
            ),
            DocumentError::InvalidInstrument { widget, problem } => {
                let (code, trait_name) = match problem {
                    InstrumentProblem::Kind => ("instrument.kind", None),
                    InstrumentProblem::Name => ("instrument.name", None),
                    InstrumentProblem::Text => ("instrument.text", None),
                    InstrumentProblem::Display => ("instrument.display", None),
                    InstrumentProblem::Trait { name } => ("instrument.trait", Some(name)),
                    InstrumentProblem::Value { name } => ("instrument.value", Some(name)),
                    InstrumentProblem::Writer { name } => ("instrument.writer", Some(name)),
                    InstrumentProblem::Mode => ("instrument.mode", Some("mode".to_owned())),
                    InstrumentProblem::Range => ("instrument.range", None),
                    InstrumentProblem::TooLarge => ("instrument.too-large", None),
                    _ => ("instrument.invalid", None),
                };
                Self {
                    widget: Some(widget),
                    trait_name,
                    ..Self::new(code)
                }
            }
            DocumentError::InvalidCollection {
                widget,
                item,
                problem,
            } => {
                let code = match problem {
                    P::EmptyItemId => "collection.empty-item-id",
                    P::ItemIdTooLong => "collection.item-id-too-long",
                    P::DuplicateItemId => "collection.duplicate-item-id",
                    P::CellCount => "collection.cell-count",
                    P::Depth => "collection.depth",
                    P::Window => "collection.window",
                    P::SortColumn => "collection.sort-column",
                    P::TileGeometry => "collection.tile-geometry",
                    P::TileNesting => "collection.tile-nesting",
                    P::TooManyTiles => "collection.too-many-tiles",
                    P::Tone => "collection.tone",
                    P::Selection => "collection.selection",
                    P::Equivalent => "collection.equivalent",
                    P::Align => "column.align",
                    _ => "collection.invalid",
                };
                Self {
                    widget: Some(widget),
                    item: (!item.is_empty()).then_some(item),
                    ..Self::new(code)
                }
            }
            _ => Self::new("invalid"),
        }
    }
}

fn json_error(error: serde_json::Error) -> JsonError {
    use serde_json::error::Category;
    let code = match error.classify() {
        Category::Data => "json.shape",
        Category::Syntax | Category::Eof | Category::Io => "json.syntax",
    };
    JsonError {
        position: Some((error.line(), error.column())),
        ..JsonError::new(code)
    }
}

/// Read and validate a `manyui-document/1` document.
///
/// The JSON must match the schema exactly: unknown members are refused, so
/// that a misspelt optional member is never silently dropped. JSON whose
/// arrays and objects nest deeper than [`MAX_JSON_DEPTH`], anywhere, an
/// unknown member included, is refused as `json.depth` by [`check_depth`]
/// before anything parses it, so that decoding recurses at most that deep.
pub fn decode(json: &str) -> Result<Document, JsonError> {
    check_depth(json.as_bytes())?;
    // The version before the shape, so that a later version is named as
    // such rather than as a shape this one does not know; only the depth
    // comes before it, so that a later version nested deeper than
    // `MAX_JSON_DEPTH` is `json.depth`.
    #[derive(Deserialize)]
    struct Probe {
        version: Option<String>,
    }
    let probe: Probe = serde_json::from_str(json).map_err(json_error)?;
    if probe.version.as_deref() != Some(VERSION) {
        return Err(JsonError::new("version"));
    }
    let document: DocumentJson = serde_json::from_str(json).map_err(json_error)?;
    let root = widget_from(document.root, 1)?;
    let footer = document
        .footer
        .into_iter()
        .map(|widget| widget_from(widget, 1))
        .collect::<Result<Vec<_>, _>>()?;
    let mut built = Document::new(document.screen_id, document.title, root)?;
    if !footer.is_empty() {
        built = built.with_footer(footer)?;
    }
    if let Some(revision) = document.revision {
        built = built.with_revision(safe(revision, None)?);
    }
    for mark in document.untrusted_columns {
        let column = count(mark.column, &mark.widget)?;
        built = built.with_untrusted_column(&mark.widget, column)?;
    }
    for action in document.actions {
        // A repeated mark is refused, so that decoding then encoding gives
        // back the same bytes.
        if built.is_action(&action) {
            return Err(JsonError::widget("action", &action));
        }
        built = built.with_action(&action)?;
    }
    // Present only as `true`, as the schema says, so that decoding then
    // encoding gives back the same bytes.
    if document.ok == Some(false) || document.back == Some(false) {
        return Err(JsonError::new("json.shape"));
    }
    if document.ok == Some(true) {
        built = built.with_ok();
    }
    if document.back == Some(true) {
        built = built.with_back();
    }
    match document.dir.as_deref() {
        None => {}
        Some("ltr") => built = built.with_dir(Direction::Ltr),
        Some("rtl") => built = built.with_dir(Direction::Rtl),
        Some(_) => return Err(JsonError::new("dir")),
    }
    if let Some(lang) = &document.lang {
        built = built.with_lang(lang)?;
    }
    // A repeated literal mark is refused, as a repeated action is.
    for widget in document.literal {
        if built.is_literal(&widget) {
            return Err(JsonError::widget("literal", &widget));
        }
        built = built.with_literal(&widget)?;
    }
    for mark in document.literal_columns {
        let column = count(mark.column, &mark.widget)?;
        let repeated = built
            .literal_columns()
            .iter()
            .any(|(widget, marked)| *widget == mark.widget && *marked == column);
        if repeated {
            return Err(JsonError::widget("literal-column", &mark.widget));
        }
        built = built.with_literal_column(&mark.widget, column)?;
    }
    // Present only as `true`, as `ok` and `back` are (FV-02).
    match document.requires_full_view {
        None => {}
        Some(true) => built = built.with_requires_full_view()?,
        Some(false) => return Err(JsonError::new("json.shape")),
    }
    // Present only when not empty, so that decoding then encoding gives
    // back the same bytes (MUI-061, MUI-068 §8).
    for (widget, commands) in present(document.item_commands, Vec::is_empty)? {
        let commands = commands
            .into_iter()
            .map(|command| command_from(command, &widget))
            .collect::<Result<Vec<_>, _>>()?;
        built = built.with_item_commands(&widget, commands)?;
    }
    for (choice, shortcut) in present(document.shortcuts, |_| false)? {
        built = built.with_shortcut(&choice, shortcut_from(shortcut, &choice)?)?;
    }
    for (widget, declarations) in present(document.standard_commands, Vec::is_empty)? {
        let declarations = declarations
            .into_iter()
            .map(|declared| standard_decl_from(declared, &widget))
            .collect::<Result<Vec<_>, _>>()?;
        built = built.with_standard_commands(&widget, declarations)?;
    }
    // A widget's sets are one member, and each item's set one member of it
    // (MUI-061 IA-02); an empty list is kept, since it means that no
    // command applies.
    for (widget, Keyed(sets)) in present(document.item_command_sets, |sets| sets.0.is_empty())? {
        let repeated = built
            .item_command_set_marks()
            .iter()
            .any(|(marked, _)| *marked == widget);
        if repeated {
            return Err(JsonError::widget("command.set-repeated", &widget));
        }
        for (item, commands) in sets {
            let commands: Vec<&str> = commands.iter().map(String::as_str).collect();
            built = built.with_item_command_set(&widget, &item, &commands)?;
        }
    }
    // Every region at once, since together they cover the root group's
    // children (MUI-070 LR-05); a repeated member is kept for the core to
    // refuse it by name (`region.repeated`).
    let regions: Vec<(String, RegionRole)> = present(document.regions, |_| false)?
        .into_iter()
        .map(|(group, region)| (group, region_from(region)))
        .collect();
    let marks: Vec<(&str, RegionRole)> = regions
        .iter()
        .map(|(group, role)| (group.as_str(), *role))
        .collect();
    built = built.with_regions(&marks)?;
    for (group, hint) in present(document.splits, |_| false)? {
        built = built.with_split_hint(&group, split_from(hint))?;
    }
    // A widget's icons are one member, each item's icon one member of it
    // (MUI-071 GV-02); a widget given twice is refused, as an item given
    // twice is by the core, so that decoding then encoding gives back the
    // same bytes.
    for (widget, Keyed(items)) in present(document.icons, |items| items.0.is_empty())? {
        if !built.icons(&widget).is_empty() {
            return Err(JsonError {
                item: items.first().map(|(item, _)| item.clone()),
                ..JsonError::widget("icon.repeated", &widget)
            });
        }
        let icons = items
            .iter()
            .map(|(item, name)| Ok((item.as_str(), icon_from(name, &widget, item)?)))
            .collect::<Result<Vec<_>, JsonError>>()?;
        built = built.with_icons(&widget, &icons)?;
    }
    for (widget, presentation) in present(document.presentations, |_| false)? {
        built = built.with_presentation(&widget, presentation_from(presentation, &widget)?)?;
    }
    // Focus shortcuts by widget ID (MUI-061 IA-18), apart from the
    // actions' `shortcuts` by choice ID, so that a widget ID is never read
    // as a choice ID; checked against every other shortcut (IA-12).
    for (widget, shortcut) in present(document.focus_shortcuts, |_| false)? {
        built = built.with_focus_shortcut(&widget, shortcut_from(shortcut, &widget)?)?;
    }
    // Last, once every widget, region and split hint is in place (MUI-075
    // IF-09); present only when set, never as an empty string, so that
    // decoding then encoding gives back the same bytes.
    if let Some(widget) = &document.initial_focus {
        if widget.is_empty() {
            return Err(JsonError::new("json.shape"));
        }
        built = built.with_initial_focus(widget)?;
    }
    // What no builder checks alone (MK-07c-2): `ok` is applied before the
    // shortcuts, whatever the order of the members, so this refuses nothing
    // the builders let through today; it keeps the two rules one.
    built.validate()?;
    Ok(built)
}

/// The members of an optional object of marks by widget or choice ID,
/// refusing an empty object, or a member that `empty` says is an empty
/// list (`json.shape`): each is absent when empty.
fn present<V>(
    object: Option<Keyed<V>>,
    empty: fn(&V) -> bool,
) -> Result<Vec<(String, V)>, JsonError> {
    let Some(Keyed(members)) = object else {
        return Ok(Vec::new());
    };
    if members.is_empty() || members.iter().any(|(_, mark)| empty(mark)) {
        return Err(JsonError::new("json.shape"));
    }
    Ok(members)
}

/// An object of marks by widget or choice ID, absent when there are none.
fn keyed<M, V>(
    marks: &[(String, M)],
    mut to: impl FnMut(&M, &str) -> Result<V, JsonError>,
) -> Result<Option<Keyed<V>>, JsonError> {
    let members = marks
        .iter()
        .map(|(id, mark)| Ok((id.clone(), to(mark, id)?)))
        .collect::<Result<Vec<_>, JsonError>>()?;
    Ok((!members.is_empty()).then_some(Keyed(members)))
}

/// Write a document as `manyui-document/1`, compact.
///
/// Refuses a document that [`Document::validate`] refuses, such as an
/// action's Primary+Enter on a screen marked OK (`shortcut.reserved`,
/// MUI-068 MK-07c-2), a document holding a slot (`on-screen-only`), an
/// integer beyond [`MAX_SAFE_INTEGER`] (`unsafe-integer`) or groups nested
/// beyond [`GROUP_DEPTH`] (`too-deep`).
pub fn encode(document: &Document) -> Result<String, JsonError> {
    // A document that `decode` would refuse is not written: a screen
    // marked OK after an action took Primary+Enter (MK-07c-2).
    document.validate()?;
    let json = DocumentJson {
        version: VERSION.to_owned(),
        screen_id: document.screen_id().to_owned(),
        title: document.title().to_owned(),
        revision: document.revision().map(|r| safe(r, None)).transpose()?,
        root: widget_to(document.root(), 1)?,
        footer: document
            .footer()
            .iter()
            .map(|widget| widget_to(widget, 1))
            .collect::<Result<_, _>>()?,
        untrusted_columns: document
            .untrusted_columns()
            .iter()
            .map(|(widget, column)| {
                Ok(UntrustedColumnJson {
                    column: narrow(*column, widget)?,
                    widget: widget.clone(),
                })
            })
            .collect::<Result<_, JsonError>>()?,
        actions: document.actions().to_vec(),
        ok: document.has_ok().then_some(true),
        back: document.has_back().then_some(true),
        dir: document.dir().map(|dir| dir_name(dir).to_owned()),
        lang: document.lang().map(str::to_owned),
        literal: document.literals().to_vec(),
        literal_columns: document
            .literal_columns()
            .iter()
            .map(|(widget, column)| {
                Ok(UntrustedColumnJson {
                    column: narrow(*column, widget)?,
                    widget: widget.clone(),
                })
            })
            .collect::<Result<_, JsonError>>()?,
        requires_full_view: document.requires_full_view().then_some(true),
        item_commands: keyed(document.item_command_marks(), |commands, widget| {
            commands
                .iter()
                .map(|command| command_to(command, widget))
                .collect::<Result<Vec<_>, _>>()
        })?,
        shortcuts: keyed(document.shortcuts(), shortcut_to)?,
        standard_commands: keyed(document.standard_command_marks(), |declarations, widget| {
            declarations
                .iter()
                .map(|declared| standard_decl_to(declared, widget))
                .collect::<Result<Vec<_>, _>>()
        })?,
        item_command_sets: keyed(document.item_command_set_marks(), |sets, _| {
            let sets: Vec<(String, Vec<String>)> = sets
                .iter()
                .map(|set| (set.item.clone(), set.commands.clone()))
                .collect();
            Ok(Keyed(sets))
        })?,
        regions: keyed(document.regions(), |role, group| region_to(*role, group))?,
        splits: keyed(document.split_hints(), |hint, _| Ok(split_to(hint)))?,
        icons: keyed(document.icon_marks(), |icons, widget| {
            let icons = icons
                .iter()
                .map(|(item, icon)| Ok((item.clone(), icon_to(*icon, widget)?)))
                .collect::<Result<Vec<_>, JsonError>>()?;
            Ok(Keyed(icons))
        })?,
        presentations: keyed(document.presentations(), presentation_to)?,
        initial_focus: document.initial_focus().map(str::to_owned),
        focus_shortcuts: keyed(document.focus_shortcuts(), shortcut_to)?,
    };
    serde_json::to_string(&json).map_err(json_error)
}

/// A base direction as `manyui-document/1` names it.
fn dir_name(dir: Direction) -> &'static str {
    match dir {
        Direction::Ltr => "ltr",
        Direction::Rtl => "rtl",
    }
}

fn safe(value: u64, widget: Option<&str>) -> Result<u64, JsonError> {
    if value <= MAX_SAFE_INTEGER {
        Ok(value)
    } else {
        Err(JsonError {
            widget: widget.map(str::to_owned),
            ..JsonError::new("unsafe-integer")
        })
    }
}

// The wire shapes. Kept apart from the core types, so that the format
// changes only by a new version, never by a change in `manyui-core`.

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct DocumentJson {
    version: String,
    screen_id: String,
    title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    revision: Option<u64>,
    root: WidgetJson,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    footer: Vec<WidgetJson>,
    /// Untrusted columns (MUI-046), absent when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    untrusted_columns: Vec<UntrustedColumnJson>,
    /// Choices that are actions (MUI-051), absent when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    actions: Vec<String>,
    /// Enter answers this screen (MUI-052): `true`, absent when not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ok: Option<bool>,
    /// Escape goes back on this screen (MUI-052): `true`, absent when not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    back: Option<bool>,
    /// The base direction (MUI-057), `ltr` or `rtl`, absent when not set.
    /// Read as a string, so that another value has its own code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dir: Option<String>,
    /// The language, a BCP 47 tag (MUI-057), absent when not set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    lang: Option<String>,
    /// Widgets whose text is literal (MUI-057), absent when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    literal: Vec<String>,
    /// Literal columns (MUI-057), absent when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    literal_columns: Vec<UntrustedColumnJson>,
    /// The screen must be seen whole (MUI-072, FV-02): `true`, absent when
    /// not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    requires_full_view: Option<bool>,
    /// Item commands by tree, table or tiles ID (MUI-061), absent when
    /// there are none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    item_commands: Option<Keyed<Vec<ItemCommandJson>>>,
    /// Shortcuts of actions by choice ID (MUI-061), absent when there are
    /// none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    shortcuts: Option<Keyed<ShortcutJson>>,
    /// Standard commands by tree, table or tiles ID (MUI-068), absent when
    /// there are none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    standard_commands: Option<Keyed<Vec<StandardDeclJson>>>,
    /// Item command sets by tree, table or tiles ID, then by item ID
    /// (MUI-061 IA-02), absent when there are none. An empty list is
    /// written: no command applies to that item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    item_command_sets: Option<Keyed<Keyed<Vec<String>>>>,
    /// Layout regions by group ID (MUI-070 LR-08), absent when there are
    /// none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    regions: Option<Keyed<RegionJson>>,
    /// Split hints by region group ID (MUI-070 LR-08), absent when there
    /// are none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    splits: Option<Keyed<SplitJson>>,
    /// Row icons by tree, table or tiles ID, then by item ID (MUI-071
    /// GV-02), each a name, absent when there are none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    icons: Option<Keyed<Keyed<String>>>,
    /// Presentations by widget ID (MUI-071 GV-28), absent when there are
    /// none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    presentations: Option<Keyed<PresentationJson>>,
    /// The focus zone a new screen starts in, by widget ID (MUI-075
    /// IF-09), absent when not set; never empty, and never `null`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_string"
    )]
    initial_focus: Option<String>,
    /// Focus shortcuts by text entry, text area, tree, table or tiles ID
    /// (MUI-061 IA-18), absent when there are none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    focus_shortcuts: Option<Keyed<ShortcutJson>>,
}

/// A member that is a string when present: `null` is refused as any other
/// non-string is (`json.shape`), rather than read as absent, so that
/// decoding then encoding gives back the same bytes.
fn present_string<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct UntrustedColumnJson {
    widget: String,
    column: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum WidgetJson {
    Group {
        id: String,
        label: String,
        children: Vec<WidgetJson>,
    },
    Text {
        id: String,
        text: String,
    },
    Muted {
        id: String,
        text: String,
    },
    Warning {
        id: String,
        text: String,
    },
    Field {
        id: String,
        label: String,
        value: FieldValueJson,
    },
    Check {
        id: String,
        label: String,
        state: CheckStateJson,
    },
    Choice {
        id: String,
        label: String,
        enabled: bool,
    },
    /// Read only to be refused by name.
    Slot {
        id: String,
    },
    Progress {
        id: String,
        label: String,
        done: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unit: Option<String>,
    },
    Step {
        id: String,
        label: String,
        state: StepStateJson,
    },
    Elapsed {
        id: String,
        label: String,
        seconds: u64,
        running: bool,
        frame: u8,
    },
    Tree {
        id: String,
        columns: Vec<ColumnJson>,
        rows: Vec<TreeRowJson>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        window: Option<WindowJson>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        ancestors: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        focused: Option<String>,
    },
    Table {
        id: String,
        columns: Vec<ColumnJson>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sort: Option<SortJson>,
        rows: Vec<TableRowJson>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        window: Option<WindowJson>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        focused: Option<String>,
    },
    Tiles {
        id: String,
        equivalent: String,
        tiles: Vec<TileJson>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selected: Option<String>,
        #[serde(default, skip_serializing_if = "ShadingJson::is_flat")]
        shading: ShadingJson,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        fallback: String,
    },
    Link {
        id: String,
        label: String,
        target: LinkTargetJson,
    },
    Status {
        id: String,
        label: String,
        value: String,
        tone: StatusToneJson,
    },
    Filter {
        id: String,
        applies_to: String,
        label: String,
        options: Vec<FilterOptionJson>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selected: Option<String>,
    },
    Pager {
        id: String,
        applies_to: String,
        label: String,
        previous: bool,
        next: bool,
    },
    Untrusted {
        id: String,
        label: String,
        lines: Vec<String>,
    },
    /// A masked field (MUI-047): a count, never a character.
    SecretEntry {
        id: String,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        repeat: Option<SecretRepeatJson>,
        length: u32,
        cursor: bool,
    },
    /// A public text entry (MUI-048): the host's value and caret.
    TextEntry {
        id: String,
        label: String,
        value: String,
        caret: u32,
        max_length: u32,
        enabled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// A public text area (MUI-059): the host's value and caret; the
    /// anchor only when it differs from the caret, the marks only when
    /// there are some (TA-59).
    TextArea {
        id: String,
        label: String,
        value: String,
        caret: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        anchor: Option<u32>,
        max_length: u32,
        max_lines: u32,
        enabled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        marks: Vec<MarkJson>,
    },
    /// A drawing area (MUI-055): public strokes the host owns.
    Drawing {
        id: String,
        name: String,
        text: String,
        strokes: Vec<StrokeJson>,
    },
    /// An instrument (MUI-056): the contract's traits, display only.
    Instrument {
        id: String,
        kind: String,
        name: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        display: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        ranges: Vec<RangeJson>,
        traits: TraitsJson,
    },
}

/// A text area's mark (TA-40): `{"start": 3, "end": 6, "kind":
/// "spelling", "note": "Unknown word"}`, the note only when present.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MarkJson {
    start: u32,
    end: u32,
    kind: MarkKindJson,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    note: Option<String>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum MarkKindJson {
    Spelling,
    Grammar,
    Other,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RangeJson {
    #[serde(serialize_with = "number")]
    from: f64,
    #[serde(serialize_with = "number")]
    to: f64,
    role: RangeRoleJson,
}

/// Whether `value` is a whole number within [`MAX_SAFE_INTEGER`]: what
/// `value.fract() == 0.0 && value.abs() <= MAX_SAFE_INTEGER as f64` gives,
/// without `fract`, which `core` lacks. Within the bound the cast to `i64`
/// truncates exactly and casting back is exact, so the round trip changes
/// `value` only when it has a fraction; NaN and the infinities fail the
/// bound, and `-0.0` passes, as before.
fn is_safe_whole(value: f64) -> bool {
    let max = MAX_SAFE_INTEGER as f64;
    (-max..=max).contains(&value) && (value as i64) as f64 == value
}

/// A number as JSON: a whole one within [`MAX_SAFE_INTEGER`] as an
/// integer (`5`, not `5.0`), so that an instrument read back re-encodes
/// to the same bytes whichever way a host wrote it; `-0.0` stays a float,
/// so its sign survives (Installer's review).
fn number<S: serde::Serializer>(value: &f64, serializer: S) -> Result<S::Ok, S::Error> {
    let value = *value;
    if is_safe_whole(value) && !(value == 0.0 && value.is_sign_negative()) {
        serializer.serialize_i64(value as i64)
    } else {
        serializer.serialize_f64(value)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RangeRoleJson {
    Normal,
    Warning,
    Alarm,
}

/// An instrument's traits: a JSON object read in order, each member kept,
/// so that validation names a repeated one rather than the last silently
/// winning.
struct TraitsJson(Vec<(String, TraitJson)>);

/// A trait's value as written: a string stays a string until the kind
/// says whether `"nan"`, `"inf"` and `"-inf"` are numbers there. An object
/// is read only to be refused by name (`instrument.value`).
enum TraitJson {
    Number(f64),
    Text(String),
    Bool(bool),
    Null,
    Array(Vec<TraitJson>),
    Object,
}

impl Serialize for TraitsJson {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (name, value) in &self.0 {
            map.serialize_entry(name, value)?;
        }
        map.end()
    }
}

impl Serialize for TraitJson {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Number(value) => number(value, serializer),
            Self::Text(text) => serializer.serialize_str(text),
            Self::Bool(value) => serializer.serialize_bool(*value),
            Self::Null | Self::Object => serializer.serialize_unit(),
            Self::Array(items) => serializer.collect_seq(items),
        }
    }
}

impl<'de> Deserialize<'de> for TraitsJson {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = TraitsJson;
            fn expecting(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                f.write_str("an object of traits")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<TraitsJson, A::Error> {
                let mut traits = Vec::new();
                while let Some(entry) = map.next_entry::<String, TraitJson>()? {
                    traits.push(entry);
                }
                Ok(TraitsJson(traits))
            }
        }
        deserializer.deserialize_map(Visitor)
    }
}

impl<'de> Deserialize<'de> for TraitJson {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = TraitJson;
            fn expecting(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                f.write_str("a trait value")
            }
            fn visit_bool<E: serde::de::Error>(self, value: bool) -> Result<TraitJson, E> {
                Ok(TraitJson::Bool(value))
            }
            fn visit_i64<E: serde::de::Error>(self, value: i64) -> Result<TraitJson, E> {
                Ok(TraitJson::Number(value as f64))
            }
            fn visit_u64<E: serde::de::Error>(self, value: u64) -> Result<TraitJson, E> {
                Ok(TraitJson::Number(value as f64))
            }
            fn visit_f64<E: serde::de::Error>(self, value: f64) -> Result<TraitJson, E> {
                Ok(TraitJson::Number(value))
            }
            fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<TraitJson, E> {
                Ok(TraitJson::Text(value.to_owned()))
            }
            fn visit_string<E: serde::de::Error>(self, value: String) -> Result<TraitJson, E> {
                Ok(TraitJson::Text(value))
            }
            fn visit_unit<E: serde::de::Error>(self) -> Result<TraitJson, E> {
                Ok(TraitJson::Null)
            }
            fn visit_none<E: serde::de::Error>(self) -> Result<TraitJson, E> {
                Ok(TraitJson::Null)
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<TraitJson, A::Error> {
                let mut items = Vec::new();
                while let Some(item) = seq.next_element()? {
                    items.push(item);
                }
                Ok(TraitJson::Array(items))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<TraitJson, A::Error> {
                while map
                    .next_entry::<serde::de::IgnoredAny, serde::de::IgnoredAny>()?
                    .is_some()
                {}
                Ok(TraitJson::Object)
            }
        }
        deserializer.deserialize_any(Visitor)
    }
}

/// A trait's value from JSON, for trait `name` of `kind`; `None` for an
/// object, which no trait takes.
fn trait_from(kind: InstrumentKind, name: &str, json: TraitJson) -> Option<TraitValue> {
    fn convert(json: TraitJson, non_finite: bool) -> Option<TraitValue> {
        Some(match json {
            TraitJson::Number(value) => TraitValue::Number(value),
            TraitJson::Text(text) => match NonFinite::from_name(&text) {
                Some(value) if non_finite => TraitValue::NonFinite(value),
                _ => TraitValue::Text(text),
            },
            TraitJson::Bool(value) => TraitValue::Bool(value),
            TraitJson::Null => TraitValue::Null,
            TraitJson::Array(items) => TraitValue::Array(
                items
                    .into_iter()
                    .map(|item| convert(item, non_finite))
                    .collect::<Option<_>>()?,
            ),
            TraitJson::Object => return None,
        })
    }
    convert(json, kind.takes_non_finite(name))
}

fn trait_to(value: &TraitValue) -> TraitJson {
    match value {
        TraitValue::Number(value) => TraitJson::Number(*value),
        TraitValue::NonFinite(value) => TraitJson::Text(value.name().to_owned()),
        TraitValue::Text(text) => TraitJson::Text(text.clone()),
        TraitValue::Bool(value) => TraitJson::Bool(*value),
        TraitValue::Null => TraitJson::Null,
        TraitValue::Array(items) => TraitJson::Array(items.iter().map(trait_to).collect()),
    }
}

/// A stroke: points as `[x, y, width]`, compact since a stroke may hold
/// thousands.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StrokeJson {
    points: Vec<[Unit; 3]>,
}

/// A coordinate or width of a stroke point, encoded as its `f32`.
///
/// Decoded as `f64` and checked against 0..1 before narrowing, as the
/// schema says: a value outside, such as `1.0000000001` or `-1e-50`,
/// which `f32` would round into range, becomes NaN, so that validation
/// refuses it (`drawing.point`), never a rounded value (Installer's review).
#[derive(Clone, Copy)]
struct Unit(f32);

impl Serialize for Unit {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_f32(self.0)
    }
}

impl<'de> Deserialize<'de> for Unit {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = f64::deserialize(deserializer)?;
        Ok(Unit(if (0.0..=1.0).contains(&value) {
            value as f32
        } else {
            f32::NAN
        }))
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SecretRepeatJson {
    First,
    Second,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum LinkTargetJson {
    Route(String),
    External(String),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StatusToneJson {
    Neutral,
    Positive,
    Caution,
    Critical,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FilterOptionJson {
    id: String,
    label: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum FieldValueJson {
    Known(String),
    Unknown,
    NotProvided,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum CheckStateJson {
    Passed,
    Failed,
    Skipped,
    Pending,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StepStateJson {
    Started,
    Done,
    Failed,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum AlignJson {
    Start,
    End,
    Center,
    Number,
    Decimal,
}

/// `{"header": "Size", "align": "decimal", "decimal_mark": ","}`, the mark
/// only for a decimal column (MUI-071 GV-35).
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ColumnJson {
    header: String,
    align: AlignJson,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    decimal_mark: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum DirectionJson {
    Ascending,
    Descending,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SortJson {
    column: u32,
    direction: DirectionJson,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WindowJson {
    offset: u64,
    total: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TreeRowJson {
    id: String,
    depth: u32,
    expandable: bool,
    expanded: bool,
    cells: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TableRowJson {
    id: String,
    cells: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ToneJson {
    Category(u8),
    Neutral,
    Warning,
}

#[derive(Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum ShadingJson {
    #[default]
    Flat,
    Cushion,
}

impl ShadingJson {
    fn is_flat(&self) -> bool {
        *self == ShadingJson::Flat
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TileJson {
    id: String,
    x: u16,
    y: u16,
    w: u16,
    h: u16,
    tone: ToneJson,
    depth: u32,
    frame: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
}

/// A count that fits `usize` on every target, wasm32 included.
fn count(value: u32, widget: &str) -> Result<usize, JsonError> {
    usize::try_from(value).map_err(|_| JsonError::widget("unsafe-integer", widget))
}

fn widget_from(json: WidgetJson, depth: usize) -> Result<Widget, JsonError> {
    Ok(match json {
        WidgetJson::Group {
            id,
            label,
            children,
        } => {
            if depth > GROUP_DEPTH {
                return Err(JsonError::widget("too-deep", &id));
            }
            let children = children
                .into_iter()
                .map(|child| widget_from(child, depth + 1))
                .collect::<Result<_, _>>()?;
            Widget::Group {
                id,
                label,
                children,
            }
        }
        WidgetJson::Text { id, text } => Widget::Text { id, text },
        WidgetJson::Muted { id, text } => Widget::Muted { id, text },
        WidgetJson::Warning { id, text } => Widget::Warning { id, text },
        WidgetJson::Field { id, label, value } => Widget::Field {
            id,
            label,
            value: match value {
                FieldValueJson::Known(text) => FieldValue::Known(text),
                FieldValueJson::Unknown => FieldValue::Unknown,
                FieldValueJson::NotProvided => FieldValue::NotProvided,
            },
        },
        WidgetJson::Check { id, label, state } => Widget::Check {
            id,
            label,
            state: match state {
                CheckStateJson::Passed => CheckState::Passed,
                CheckStateJson::Failed => CheckState::Failed,
                CheckStateJson::Skipped => CheckState::Skipped,
                CheckStateJson::Pending => CheckState::Pending,
            },
        },
        WidgetJson::Choice { id, label, enabled } => Widget::Choice(Choice { id, label, enabled }),
        WidgetJson::Slot { id } => return Err(JsonError::widget("on-screen-only", &id)),
        WidgetJson::Progress {
            id,
            label,
            done,
            total,
            unit,
        } => {
            safe(done, Some(&id))?;
            total.map(|total| safe(total, Some(&id))).transpose()?;
            Widget::Progress {
                id,
                label,
                done,
                total,
                unit,
            }
        }
        WidgetJson::Step { id, label, state } => Widget::Step {
            id,
            label,
            state: match state {
                StepStateJson::Started => StepState::Started,
                StepStateJson::Done => StepState::Done,
                StepStateJson::Failed => StepState::Failed,
            },
        },
        WidgetJson::Elapsed {
            id,
            label,
            seconds,
            running,
            frame,
        } => {
            safe(seconds, Some(&id))?;
            Widget::Elapsed {
                id,
                label,
                seconds,
                running,
                frame,
            }
        }
        WidgetJson::Tree {
            id,
            columns,
            rows,
            window,
            ancestors,
            focused,
        } => {
            let window = window.map(|w| window_from(w, &id)).transpose()?;
            let rows = rows
                .into_iter()
                .map(|row| {
                    Ok(TreeRow {
                        id: row.id,
                        depth: count(row.depth, &id)?,
                        expandable: row.expandable,
                        expanded: row.expanded,
                        cells: row.cells,
                    })
                })
                .collect::<Result<_, JsonError>>()?;
            Widget::Tree {
                columns: columns
                    .into_iter()
                    .map(|column| column_from(column, &id))
                    .collect::<Result<_, _>>()?,
                rows,
                window,
                ancestors,
                focused,
                id,
            }
        }
        WidgetJson::Table {
            id,
            columns,
            sort,
            rows,
            window,
            focused,
        } => {
            let window = window.map(|w| window_from(w, &id)).transpose()?;
            let sort = sort
                .map(|sort| {
                    Ok::<_, JsonError>(Sort {
                        column: count(sort.column, &id)?,
                        direction: match sort.direction {
                            DirectionJson::Ascending => SortDirection::Ascending,
                            DirectionJson::Descending => SortDirection::Descending,
                        },
                    })
                })
                .transpose()?;
            Widget::Table {
                columns: columns
                    .into_iter()
                    .map(|column| column_from(column, &id))
                    .collect::<Result<_, _>>()?,
                sort,
                rows: rows
                    .into_iter()
                    .map(|row| TableRow {
                        id: row.id,
                        cells: row.cells,
                    })
                    .collect(),
                window,
                focused,
                id,
            }
        }
        WidgetJson::Tiles {
            id,
            equivalent,
            tiles,
            selected,
            shading,
            fallback,
        } => {
            let tiles = tiles
                .into_iter()
                .map(|tile| {
                    Ok(Tile {
                        id: tile.id,
                        x: tile.x,
                        y: tile.y,
                        w: tile.w,
                        h: tile.h,
                        tone: match tile.tone {
                            ToneJson::Category(n) => Tone::Category(n),
                            ToneJson::Neutral => Tone::Neutral,
                            ToneJson::Warning => Tone::Warning,
                        },
                        depth: count(tile.depth, &id)?,
                        frame: tile.frame,
                        label: tile.label,
                        detail: tile.detail,
                    })
                })
                .collect::<Result<_, JsonError>>()?;
            Widget::Tiles {
                equivalent,
                tiles,
                selected,
                shading: match shading {
                    ShadingJson::Flat => Shading::Flat,
                    ShadingJson::Cushion => Shading::Cushion,
                },
                fallback,
                id,
            }
        }
        WidgetJson::Link { id, label, target } => Widget::Link {
            id,
            label,
            target: match target {
                LinkTargetJson::Route(route) => LinkTarget::Route(route),
                LinkTargetJson::External(url) => LinkTarget::External(url),
            },
        },
        WidgetJson::Status {
            id,
            label,
            value,
            tone,
        } => Widget::Status {
            id,
            label,
            value,
            tone: match tone {
                StatusToneJson::Neutral => StatusTone::Neutral,
                StatusToneJson::Positive => StatusTone::Positive,
                StatusToneJson::Caution => StatusTone::Caution,
                StatusToneJson::Critical => StatusTone::Critical,
            },
        },
        WidgetJson::Filter {
            id,
            applies_to,
            label,
            options,
            selected,
        } => Widget::Filter {
            id,
            applies_to,
            label,
            options: options
                .into_iter()
                .map(|option| FilterOption {
                    id: option.id,
                    label: option.label,
                })
                .collect(),
            selected,
        },
        WidgetJson::Pager {
            id,
            applies_to,
            label,
            previous,
            next,
        } => Widget::Pager {
            id,
            applies_to,
            label,
            previous,
            next,
        },
        WidgetJson::Untrusted { id, label, lines } => Widget::Untrusted { id, label, lines },
        WidgetJson::SecretEntry {
            id,
            label,
            repeat,
            length,
            cursor,
        } => Widget::SecretEntry {
            id,
            label,
            repeat: repeat.map(|repeat| match repeat {
                SecretRepeatJson::First => SecretRepeat::First,
                SecretRepeatJson::Second => SecretRepeat::Second,
            }),
            length,
            cursor,
        },
        WidgetJson::TextEntry {
            id,
            label,
            value,
            caret,
            max_length,
            enabled,
            error,
        } => Widget::TextEntry {
            id,
            label,
            value,
            caret,
            max_length,
            enabled,
            error,
        },
        WidgetJson::TextArea {
            id,
            label,
            value,
            caret,
            anchor,
            max_length,
            max_lines,
            enabled,
            error,
            marks,
        } => Widget::TextArea {
            id,
            label,
            value: value.into(),
            caret,
            anchor: anchor.unwrap_or(caret),
            max_length,
            max_lines,
            enabled,
            error,
            marks: marks
                .into_iter()
                .map(|mark| TextMark {
                    start: mark.start,
                    end: mark.end,
                    kind: match mark.kind {
                        MarkKindJson::Spelling => manyui_core::MarkKind::Spelling,
                        MarkKindJson::Grammar => manyui_core::MarkKind::Grammar,
                        MarkKindJson::Other => manyui_core::MarkKind::Other,
                    },
                    note: mark.note,
                })
                .collect(),
        },
        WidgetJson::Drawing {
            id,
            name,
            text,
            strokes,
        } => Widget::Drawing {
            id,
            name,
            text,
            strokes: strokes
                .into_iter()
                .map(|stroke| Stroke {
                    points: stroke
                        .points
                        .into_iter()
                        .map(|[x, y, width]| StrokePoint {
                            x: x.0,
                            y: y.0,
                            width: width.0,
                        })
                        .collect(),
                })
                .collect(),
        },
        WidgetJson::Instrument {
            id,
            kind,
            name,
            text,
            display,
            ranges,
            traits,
        } => {
            let Some(kind) = InstrumentKind::from_name(&kind) else {
                return Err(JsonError::widget("instrument.kind", &id));
            };
            let traits: Vec<(String, TraitValue)> = traits
                .0
                .into_iter()
                .map(|(name, json)| match trait_from(kind, &name, json) {
                    Some(value) => Ok((name, value)),
                    None => Err(JsonError {
                        widget: Some(id.clone()),
                        trait_name: Some(name),
                        ..JsonError::new("instrument.value")
                    }),
                })
                .collect::<Result<_, _>>()?;
            Widget::Instrument {
                id,
                kind,
                name,
                text,
                display,
                ranges: ranges
                    .into_iter()
                    .map(|range| Range {
                        from: range.from,
                        to: range.to,
                        role: match range.role {
                            RangeRoleJson::Normal => RangeRole::Normal,
                            RangeRoleJson::Warning => RangeRole::Warning,
                            RangeRoleJson::Alarm => RangeRole::Alarm,
                        },
                    })
                    .collect(),
                traits,
            }
        }
    })
}

/// A column of the tree or table `widget`: its decimal mark is one
/// character, given for a decimal column only (`column.align`, MUI-071
/// GV-35); the core checks the character itself.
fn column_from(column: ColumnJson, widget: &str) -> Result<Column, JsonError> {
    let mark = column.decimal_mark.as_deref().map(|mark| {
        let mut chars = mark.chars();
        match (chars.next(), chars.next()) {
            (Some(mark), None) => Ok(mark),
            _ => Err(JsonError::widget("column.align", widget)),
        }
    });
    let align = match (column.align, mark) {
        (AlignJson::Start, None) => Align::Start,
        (AlignJson::End, None) => Align::End,
        (AlignJson::Center, None) => Align::Center,
        (AlignJson::Number, None) => Align::Number,
        (AlignJson::Decimal, Some(mark)) => Align::Decimal(mark?),
        _ => return Err(JsonError::widget("column.align", widget)),
    };
    Ok(Column {
        header: column.header,
        align,
    })
}

fn window_from(window: WindowJson, widget: &str) -> Result<Window, JsonError> {
    Ok(Window {
        offset: safe(window.offset, Some(widget))?,
        total: safe(window.total, Some(widget))?,
    })
}

/// A `usize` as a `u32`, the widest count every target holds.
fn narrow(value: usize, widget: &str) -> Result<u32, JsonError> {
    u32::try_from(value).map_err(|_| JsonError::widget("unsafe-integer", widget))
}

fn widget_to(widget: &Widget, depth: usize) -> Result<WidgetJson, JsonError> {
    Ok(match widget {
        Widget::Group {
            id,
            label,
            children,
        } => {
            if depth > GROUP_DEPTH {
                return Err(JsonError::widget("too-deep", id));
            }
            WidgetJson::Group {
                id: id.clone(),
                label: label.clone(),
                children: children
                    .iter()
                    .map(|child| widget_to(child, depth + 1))
                    .collect::<Result<_, _>>()?,
            }
        }
        Widget::Text { id, text } => WidgetJson::Text {
            id: id.clone(),
            text: text.clone(),
        },
        Widget::Muted { id, text } => WidgetJson::Muted {
            id: id.clone(),
            text: text.clone(),
        },
        Widget::Warning { id, text } => WidgetJson::Warning {
            id: id.clone(),
            text: text.clone(),
        },
        Widget::Field { id, label, value } => WidgetJson::Field {
            id: id.clone(),
            label: label.clone(),
            value: match value {
                FieldValue::Known(text) => FieldValueJson::Known(text.clone()),
                FieldValue::Unknown => FieldValueJson::Unknown,
                FieldValue::NotProvided => FieldValueJson::NotProvided,
            },
        },
        Widget::Check { id, label, state } => WidgetJson::Check {
            id: id.clone(),
            label: label.clone(),
            state: match state {
                CheckState::Passed => CheckStateJson::Passed,
                CheckState::Failed => CheckStateJson::Failed,
                CheckState::Skipped => CheckStateJson::Skipped,
                CheckState::Pending => CheckStateJson::Pending,
            },
        },
        Widget::Choice(choice) => WidgetJson::Choice {
            id: choice.id.clone(),
            label: choice.label.clone(),
            enabled: choice.enabled,
        },
        // Its content is not in the document, and the placeholder alone
        // would make a host believe it is (MUI-018).
        Widget::Slot { id } => return Err(JsonError::widget("on-screen-only", id)),
        Widget::Progress {
            id,
            label,
            done,
            total,
            unit,
        } => WidgetJson::Progress {
            id: id.clone(),
            label: label.clone(),
            done: safe(*done, Some(id))?,
            total: total.map(|total| safe(total, Some(id))).transpose()?,
            unit: unit.clone(),
        },
        Widget::Step { id, label, state } => WidgetJson::Step {
            id: id.clone(),
            label: label.clone(),
            state: match state {
                StepState::Started => StepStateJson::Started,
                StepState::Done => StepStateJson::Done,
                StepState::Failed => StepStateJson::Failed,
            },
        },
        Widget::Elapsed {
            id,
            label,
            seconds,
            running,
            frame,
        } => WidgetJson::Elapsed {
            id: id.clone(),
            label: label.clone(),
            seconds: safe(*seconds, Some(id))?,
            running: *running,
            frame: *frame,
        },
        Widget::Tree {
            id,
            columns,
            rows,
            window,
            ancestors,
            focused,
        } => WidgetJson::Tree {
            columns: columns
                .iter()
                .map(|column| column_to(column, id))
                .collect::<Result<_, _>>()?,
            rows: rows
                .iter()
                .map(|row| {
                    Ok(TreeRowJson {
                        id: row.id.clone(),
                        depth: narrow(row.depth, id)?,
                        expandable: row.expandable,
                        expanded: row.expanded,
                        cells: row.cells.clone(),
                    })
                })
                .collect::<Result<_, JsonError>>()?,
            window: window.as_ref().map(|w| window_to(w, id)).transpose()?,
            ancestors: ancestors.clone(),
            focused: focused.clone(),
            id: id.clone(),
        },
        Widget::Table {
            id,
            columns,
            sort,
            rows,
            window,
            focused,
        } => WidgetJson::Table {
            columns: columns
                .iter()
                .map(|column| column_to(column, id))
                .collect::<Result<_, _>>()?,
            sort: sort
                .map(|sort| {
                    Ok::<_, JsonError>(SortJson {
                        column: narrow(sort.column, id)?,
                        direction: match sort.direction {
                            SortDirection::Ascending => DirectionJson::Ascending,
                            SortDirection::Descending => DirectionJson::Descending,
                        },
                    })
                })
                .transpose()?,
            rows: rows
                .iter()
                .map(|row| TableRowJson {
                    id: row.id.clone(),
                    cells: row.cells.clone(),
                })
                .collect(),
            window: window.as_ref().map(|w| window_to(w, id)).transpose()?,
            focused: focused.clone(),
            id: id.clone(),
        },
        Widget::Tiles {
            id,
            equivalent,
            tiles,
            selected,
            shading,
            fallback,
        } => WidgetJson::Tiles {
            equivalent: equivalent.clone(),
            tiles: tiles
                .iter()
                .map(|tile| {
                    Ok(TileJson {
                        id: tile.id.clone(),
                        x: tile.x,
                        y: tile.y,
                        w: tile.w,
                        h: tile.h,
                        tone: match tile.tone {
                            Tone::Category(n) => ToneJson::Category(n),
                            Tone::Neutral => ToneJson::Neutral,
                            Tone::Warning => ToneJson::Warning,
                        },
                        depth: narrow(tile.depth, id)?,
                        frame: tile.frame,
                        label: tile.label.clone(),
                        detail: tile.detail.clone(),
                    })
                })
                .collect::<Result<_, JsonError>>()?,
            selected: selected.clone(),
            shading: match shading {
                Shading::Flat => ShadingJson::Flat,
                Shading::Cushion => ShadingJson::Cushion,
            },
            fallback: fallback.clone(),
            id: id.clone(),
        },
        Widget::Link { id, label, target } => WidgetJson::Link {
            id: id.clone(),
            label: label.clone(),
            target: match target {
                LinkTarget::Route(route) => LinkTargetJson::Route(route.clone()),
                LinkTarget::External(url) => LinkTargetJson::External(url.clone()),
            },
        },
        Widget::Status {
            id,
            label,
            value,
            tone,
        } => WidgetJson::Status {
            id: id.clone(),
            label: label.clone(),
            value: value.clone(),
            tone: match tone {
                StatusTone::Neutral => StatusToneJson::Neutral,
                StatusTone::Positive => StatusToneJson::Positive,
                StatusTone::Caution => StatusToneJson::Caution,
                StatusTone::Critical => StatusToneJson::Critical,
            },
        },
        Widget::Filter {
            id,
            applies_to,
            label,
            options,
            selected,
        } => WidgetJson::Filter {
            id: id.clone(),
            applies_to: applies_to.clone(),
            label: label.clone(),
            options: options
                .iter()
                .map(|option| FilterOptionJson {
                    id: option.id.clone(),
                    label: option.label.clone(),
                })
                .collect(),
            selected: selected.clone(),
        },
        Widget::Pager {
            id,
            applies_to,
            label,
            previous,
            next,
        } => WidgetJson::Pager {
            id: id.clone(),
            applies_to: applies_to.clone(),
            label: label.clone(),
            previous: *previous,
            next: *next,
        },
        Widget::Untrusted { id, label, lines } => WidgetJson::Untrusted {
            id: id.clone(),
            label: label.clone(),
            lines: lines.clone(),
        },
        Widget::SecretEntry {
            id,
            label,
            repeat,
            length,
            cursor,
        } => WidgetJson::SecretEntry {
            id: id.clone(),
            label: label.clone(),
            repeat: repeat.map(|repeat| match repeat {
                SecretRepeat::First => SecretRepeatJson::First,
                SecretRepeat::Second => SecretRepeatJson::Second,
            }),
            length: *length,
            cursor: *cursor,
        },
        Widget::TextEntry {
            id,
            label,
            value,
            caret,
            max_length,
            enabled,
            error,
        } => WidgetJson::TextEntry {
            id: id.clone(),
            label: label.clone(),
            value: value.clone(),
            caret: *caret,
            max_length: *max_length,
            enabled: *enabled,
            error: error.clone(),
        },
        Widget::TextArea {
            id,
            label,
            value,
            caret,
            anchor,
            max_length,
            max_lines,
            enabled,
            error,
            marks,
        } => WidgetJson::TextArea {
            id: id.clone(),
            label: label.clone(),
            value: String::from(&**value),
            caret: *caret,
            anchor: (anchor != caret).then_some(*anchor),
            max_length: *max_length,
            max_lines: *max_lines,
            enabled: *enabled,
            error: error.clone(),
            marks: marks
                .iter()
                .map(|mark| {
                    Ok(MarkJson {
                        start: mark.start,
                        end: mark.end,
                        kind: match mark.kind {
                            manyui_core::MarkKind::Spelling => MarkKindJson::Spelling,
                            manyui_core::MarkKind::Grammar => MarkKindJson::Grammar,
                            manyui_core::MarkKind::Other => MarkKindJson::Other,
                            // A kind this version cannot write.
                            _ => return Err(JsonError::widget("area.mark", id)),
                        },
                        note: mark.note.clone(),
                    })
                })
                .collect::<Result<Vec<_>, JsonError>>()?,
        },
        Widget::Drawing {
            id,
            name,
            text,
            strokes,
        } => WidgetJson::Drawing {
            id: id.clone(),
            name: name.clone(),
            text: text.clone(),
            strokes: strokes
                .iter()
                .map(|stroke| StrokeJson {
                    points: stroke
                        .points
                        .iter()
                        .map(|point| [Unit(point.x), Unit(point.y), Unit(point.width)])
                        .collect(),
                })
                .collect(),
        },
        Widget::Instrument {
            id,
            kind,
            name,
            text,
            display,
            ranges,
            traits,
        } => WidgetJson::Instrument {
            id: id.clone(),
            kind: kind.name().to_owned(),
            name: name.clone(),
            text: text.clone(),
            display: display.clone(),
            ranges: ranges
                .iter()
                .map(|range| RangeJson {
                    from: range.from,
                    to: range.to,
                    role: match range.role {
                        RangeRole::Normal => RangeRoleJson::Normal,
                        RangeRole::Warning => RangeRoleJson::Warning,
                        RangeRole::Alarm => RangeRoleJson::Alarm,
                    },
                })
                .collect(),
            traits: TraitsJson(
                traits
                    .iter()
                    .map(|(name, value)| (name.clone(), trait_to(value)))
                    .collect(),
            ),
        },
    })
}

fn column_to(column: &Column, widget: &str) -> Result<ColumnJson, JsonError> {
    let (align, decimal_mark) = match column.align {
        Align::Start => (AlignJson::Start, None),
        Align::End => (AlignJson::End, None),
        Align::Center => (AlignJson::Center, None),
        Align::Number => (AlignJson::Number, None),
        Align::Decimal(mark) => (AlignJson::Decimal, Some(mark.to_string())),
        // An alignment this version does not know has no name here.
        _ => return Err(JsonError::widget("invalid", widget)),
    };
    Ok(ColumnJson {
        header: column.header.clone(),
        align,
        decimal_mark,
    })
}

fn window_to(window: &Window, widget: &str) -> Result<WindowJson, JsonError> {
    Ok(WindowJson {
        offset: safe(window.offset, Some(widget))?,
        total: safe(window.total, Some(widget))?,
    })
}

mod command;
mod depth;
mod intent;
mod region;
mod view;
pub use depth::{check_depth, check_depth_within, check_intent_depth};
pub use intent::{
    decode_event, encode_event, Event, INTENT_SCHEMA, INTENT_VERSION, MAX_INTENT_DEPTH,
};

#[cfg(test)]
mod tests;
