//! Toolkit-independent read-only choice interaction.
//!
//! This prototype does not execute the chosen intent or handle secrets.
//!
//! `no_std` with `alloc`: the core builds for microcontrollers without an
//! operating system, such as `riscv32imafc-unknown-none-elf`. Only its own
//! unit tests link `std`, for the test harness.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod area;
mod collections;
mod command;
mod direction;
mod document;
mod drawing;
mod entry;
mod focus;
mod icon;
mod initial_focus;
mod instrument;
mod intent;
mod layout;
mod menu;
mod on_screen;
mod presentation;
mod region;
mod shortcut;
mod untrusted;

pub use area::{
    area_lines, AreaApplied, AreaProblem, MarkKind, TextMark, MAX_AREA_BYTES,
    MAX_AREA_INSERT_BYTES, MAX_AREA_LENGTH, MAX_AREA_LINES, MAX_MARKS, MAX_MARK_NOTE_BYTES,
};
pub use collections::{
    is_decimal_digit, is_decimal_mark, Align, CollectionProblem, Column, Shading, Sort,
    SortDirection, TableRow, Tile, Tone, TreeRow, Window, ITEM_ID_BYTES, MAX_TILES, TILE_GRID,
    TONE_CATEGORIES, WINDOW_ROWS,
};

pub use command::{
    scroll_key, CommandIntent, CommandName, CommandProblem, CommandSetProblem, CommandTarget,
    ItemCommand, ItemCommandSet, ScrollAction, Shortcut, ShortcutKey, ShortcutProblem,
    StandardCommand, StandardDecl, StandardProblem, MAX_ITEM_COMMANDS, SCROLL_KEYS,
};
pub use direction::{text_direction, Direction, MAX_LANG_BYTES};
pub use document::{
    elapsed_text, elapsed_text_with, filter_text, filter_text_with, link_text, pager_text,
    progress_amount, secret_entry_spoken, secret_entry_text, secret_entry_text_with, status_text,
    CheckState, ControlProblem, Document, DocumentError, Entry, FieldValue, FilterOption, Labels,
    LinkTarget, PageStep, SecretRepeat, StatusTone, StepState, Widget, LINK_BYTES,
    SECRET_MASK_DRAWN,
};
pub use drawing::{
    drawing_text, DrawingProblem, Stroke, StrokePoint, MAX_DRAWING_POINTS, MAX_STROKES,
};
pub use entry::{
    entry_boundaries, is_right_to_left, text_entry_text, Applied, CaretMove, EntryIntent,
    EntryProblem, TextEdit, MAX_ENTRY_BYTES, MAX_ENTRY_LENGTH, MAX_ENTRY_TEXT_BYTES,
    MAX_INSERT_BYTES,
};
pub use focus::{ListFocus, ListKey, TileFocus, TileKey, NEED_BLOCK};
pub use icon::{Icon, IconLabels, IconProblem};
pub use initial_focus::InitialFocusProblem;
pub use instrument::{
    instrument_text, InstrumentKind, InstrumentProblem, NonFinite, Range, RangeRole, TraitValue,
    INSTRUMENT_CONTRACT_NOTICE, INSTRUMENT_CONTRACT_VERSION, MAX_INSTRUMENT_ITEMS,
    MAX_INSTRUMENT_NUMBERS, MAX_INSTRUMENT_RANGES, MAX_INSTRUMENT_STRING,
    MAX_INSTRUMENT_STRING_BYTES, MAX_INSTRUMENT_TRAITS, MAX_TRAIT_DEPTH,
};
pub use intent::{IntentError, ItemAction, ItemIntent};
pub use layout::{
    collection_lines, CollectionLayout, CollectionLine, CollectionPlan, Fit, CUT_MARKER,
    TREE_INDENT_LEVELS,
};
pub use menu::{
    bare_shortcut_refused, commands_act, has_menus, menu_entries, menu_separator_before,
    menu_title, shortcut_hint, MenuEntry, MenuSection, MenuTitle,
};
pub use on_screen::{
    is_bidi_control, is_public_text, qr_half_block, qr_half_block_size, Exposed, OnScreen,
    OnScreenError, PrivateView, QR_QUIET_ZONE,
};
pub use presentation::{Presentation, PresentationProblem};
pub use region::{RegionProblem, RegionRole, SplitHint, SplitIntent, SplitProblem};
pub use shortcut::{
    acts_in_entry, binds_shortcut, ok_takes_shortcut, route_shortcut, route_standard,
    ShortcutBindings, ShortcutFocus, ShortcutRoute, StandardSource,
};
pub use untrusted::{
    escape_controls, escape_untrusted, is_escaped_control, is_escaped_in_untrusted, whole_escapes,
    UNTRUSTED_UNICODE_VERSION,
};

use alloc::{collections::BTreeSet, string::String, vec::Vec};

/// One action presented to the user. IDs are distinct from display labels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub label: String,
    pub enabled: bool,
}

/// A read-only screen that can be rendered by different adapters.
///
/// The application must give each screen instance an ID that is not reused
/// while an earlier event could still arrive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screen {
    pub id: String,
    pub title: String,
    pub choices: Vec<Choice>,
}

/// A choice made against the screen that was displayed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Select {
    pub screen_id: String,
    pub choice_id: String,
}

/// The selected intent. The application still decides what, if anything, to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Intent {
    pub screen_id: String,
    pub choice_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidScreen,
    InvalidChoiceIds,
    StaleScreen,
    UnknownChoice,
    DisabledChoice,
    Finished,
}

/// One choice interaction. A rejected event leaves the interaction unchanged.
#[derive(Clone, Debug)]
pub struct Interaction {
    screen: Screen,
    finished: bool,
}

impl Interaction {
    pub fn new(screen: Screen) -> Result<Self, Error> {
        if screen.id.is_empty() {
            return Err(Error::InvalidScreen);
        }
        let mut ids = BTreeSet::new();
        if screen
            .choices
            .iter()
            .any(|c| c.id.is_empty() || !ids.insert(&c.id))
        {
            return Err(Error::InvalidChoiceIds);
        }
        Ok(Self {
            screen,
            finished: false,
        })
    }

    pub fn screen(&self) -> &Screen {
        &self.screen
    }

    pub fn select(&mut self, event: &Select) -> Result<Intent, Error> {
        if self.finished {
            return Err(Error::Finished);
        }
        if event.screen_id != self.screen.id {
            return Err(Error::StaleScreen);
        }
        let choice = self
            .screen
            .choices
            .iter()
            .find(|c| c.id == event.choice_id)
            .ok_or(Error::UnknownChoice)?;
        if !choice.enabled {
            return Err(Error::DisabledChoice);
        }
        self.finished = true;
        Ok(Intent {
            screen_id: self.screen.id.clone(),
            choice_id: choice.id.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen() -> Screen {
        Screen {
            id: "sample".into(),
            title: "Choose".into(),
            choices: vec![
                Choice {
                    id: "one".into(),
                    label: "First".into(),
                    enabled: true,
                },
                Choice {
                    id: "two".into(),
                    label: "Second".into(),
                    enabled: false,
                },
            ],
        }
    }

    fn event(screen: &str, choice: &str) -> Select {
        Select {
            screen_id: screen.into(),
            choice_id: choice.into(),
        }
    }

    #[test]
    fn invalid_events_do_not_finish_the_interaction() {
        let mut session = Interaction::new(screen()).unwrap();
        assert_eq!(
            session.select(&event("old", "one")),
            Err(Error::StaleScreen)
        );
        assert_eq!(
            session.select(&event("sample", "missing")),
            Err(Error::UnknownChoice)
        );
        assert_eq!(
            session.select(&event("sample", "two")),
            Err(Error::DisabledChoice)
        );
        assert_eq!(
            session.select(&event("sample", "one")),
            Ok(Intent {
                screen_id: "sample".into(),
                choice_id: "one".into()
            })
        );
        assert_eq!(
            session.select(&event("sample", "one")),
            Err(Error::Finished)
        );
    }

    #[test]
    fn rejects_empty_or_duplicate_identifiers() {
        let mut s = screen();
        s.choices[1].id = s.choices[0].id.clone();
        assert!(matches!(Interaction::new(s), Err(Error::InvalidChoiceIds)));
        let mut s = screen();
        s.id.clear();
        assert!(matches!(Interaction::new(s), Err(Error::InvalidScreen)));
        let mut s = screen();
        s.choices[0].id.clear();
        assert!(matches!(Interaction::new(s), Err(Error::InvalidChoiceIds)));
    }
}
