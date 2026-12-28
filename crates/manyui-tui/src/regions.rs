// SPDX-FileCopyrightText: 2026 ManyUI-rs contributors
// SPDX-License-Identifier: MIT

//! Layout regions in the TUI (MUI-070 §4, §5): which arrangement a frame
//! uses, which regions it draws and which it collapses into the region
//! bar, and the rows of a region drawn apart. The paged view draws them
//! (`crate::paging`), and [`crate::DocumentController`] moves the focus
//! between them.
//!
//! A frame of [`SIDE_BY_SIDE`] columns or more draws `Navigation`, `Main`
//! and `Aside` side by side, `Main` keeping [`MAIN_CELLS`] columns, `Aside`
//! collapsed first and `Navigation` next where they do not fit (LR-10,
//! LR-11); a frame of [`ONE_AT_A_TIME`] columns or more draws the region
//! that holds the focus, else `Main`, in full width (LR-21); a narrower
//! one, and any frame where a region that must not be collapsed cannot
//! stand beside `Main` (LR-13), draws the regions stacked, as groups are
//! drawn (LR-14). `Toolbar` stays on top, and the footer pinned below.
use crate::present::{self, Deferred, Focus, Presentation, Row, RowKind, Shown};
use crate::RenderError;
use manyui_core::{Document, Entry, Labels, RegionRole, StatusTone, Widget};

/// The width, in columns, from which regions stand side by side (MUI-070
/// §4): MUI-044's threshold for navigation.
pub(crate) const SIDE_BY_SIDE: u16 = 100;
/// The width from which one region is drawn at a time; narrower frames
/// draw the regions stacked (§4).
pub(crate) const ONE_AT_A_TIME: u16 = 80;
/// The least width of `Main` beside another region (LR-10).
pub(crate) const MAIN_CELLS: u16 = 40;
/// The least width of a `Navigation` or `Aside` region (LR-07): a split
/// hint's `cells` is clamped to it.
pub(crate) const REGION_CELLS: u16 = 12;
/// The width of `Navigation` where the host gives no `cells` (LR-07).
const NAVIGATION_CELLS: u16 = 24;
/// The width of `Aside` where the host gives no `cells` (LR-07). With
/// [`NAVIGATION_CELLS`], both fit beside `Main` from [`SIDE_BY_SIDE`].
const ASIDE_CELLS: u16 = 32;

/// A region of a document: a child of the body's root group that a mark
/// names (MUI-070 LR-04).
pub(crate) struct Region<'d> {
    pub id: &'d str,
    /// Its group's label: the region's name and title (LR-06).
    pub label: &'d str,
    pub role: RegionRole,
    pub group: &'d Widget,
}

/// The regions of `document` in document order, the root group's children
/// order, which is the order F6 follows (LR-18); empty without regions.
pub(crate) fn ordered(document: &Document) -> Vec<Region<'_>> {
    if document.regions().is_empty() {
        return Vec::new();
    }
    let Widget::Group { children, .. } = document.root() else {
        return Vec::new();
    };
    children
        .iter()
        .filter_map(|child| {
            let role = document.region(child.id())?;
            let Widget::Group { id, label, .. } = child else {
                return None;
            };
            Some(Region {
                id,
                label,
                role,
                group: child,
            })
        })
        .collect()
}

/// Where a widget is on a screen with regions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// In the region at this index of [`ordered`].
    Region(usize),
    /// In the footer, which is pinned and never collapsed.
    Footer,
    /// Nowhere: no focus, or an ID the document does not hold.
    Nowhere,
}

/// Whether `widget` is `id` or holds it.
fn holds(widget: &Widget, id: &str) -> bool {
    let mut pending = vec![widget];
    while let Some(widget) = pending.pop() {
        if widget.id() == id {
            return true;
        }
        if let Widget::Group { children, .. } = widget {
            pending.extend(children);
        }
    }
    false
}

/// Where the widget `id` of `document` is.
pub(crate) fn place_of(document: &Document, regions: &[Region<'_>], id: &str) -> Place {
    if let Some(index) = regions.iter().position(|region| holds(region.group, id)) {
        Place::Region(index)
    } else if document.footer().iter().any(|widget| holds(widget, id)) {
        Place::Footer
    } else {
        Place::Nowhere
    }
}

/// Where `focus` is: the region that holds the focus (LR-25).
pub(crate) fn focus_place(
    document: &Document,
    regions: &[Region<'_>],
    focus: Option<Focus<'_>>,
) -> Place {
    match focus {
        Some(Focus::Choice(id) | Focus::Entry(id)) => place_of(document, regions, id),
        Some(Focus::Item { widget, .. }) => place_of(document, regions, widget),
        None => Place::Nowhere,
    }
}

/// Whether the region `group` holds what LR-13 never lets a renderer
/// collapse, the focus aside: a warning (a warning, a text entry's error, a
/// critical status, each drawn as a warning), a tree, table or tiles with a
/// command the host marks destructive (MUI-061), or text marked literal
/// (UT-13), a widget or a column.
pub(crate) fn pinned(document: &Document, group: &Widget) -> bool {
    let destructive = |id: &str| {
        document
            .item_command_marks()
            .iter()
            .any(|(widget, commands)| widget == id && commands.iter().any(|c| c.destructive))
    };
    let literal_column = |id: &str| {
        document
            .literal_columns()
            .iter()
            .any(|(widget, _)| widget == id)
    };
    let mut pending = vec![group];
    while let Some(widget) = pending.pop() {
        let id = widget.id();
        if document.is_literal(id) || literal_column(id) || destructive(id) {
            return true;
        }
        match widget {
            Widget::Warning { .. } | Widget::TextEntry { error: Some(_), .. } => return true,
            Widget::Status {
                tone: StatusTone::Critical,
                ..
            } => return true,
            Widget::Group { children, .. } => pending.extend(children),
            _ => {}
        }
    }
    false
}

/// How a frame arranges the regions (MUI-070 §4): renderer state, never in
/// the document or an intent (LR-26).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Arrangement {
    /// Every region in document order under its title, scrolled as one
    /// column with the footer pinned: how groups are drawn (LR-14).
    Stacked,
    /// Side by side or one at a time.
    Arranged(Plan),
}

/// The regions a frame draws side by side or one at a time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Plan {
    /// The regions drawn in a row, as indices of [`ordered`], from the start
    /// side: `Navigation`, `Main`, `Aside`, mirrored when drawn in a
    /// right-to-left document (LR-09); each with its width in columns.
    /// One region in full width when they are drawn one at a time.
    pub row: Vec<(usize, u16)>,
    /// `Toolbar`, drawn above the row in full width; `None` without one or
    /// once collapsed (LR-11).
    pub toolbar: Option<usize>,
    /// The regions collapsed into the region bar, in document order (LR-12).
    pub collapsed: Vec<usize>,
}

impl Arrangement {
    /// Whether a frame drawn so shows the region `place`, rather than its
    /// title in the region bar.
    pub(crate) fn shows(&self, place: Place) -> bool {
        match (self, place) {
            (Self::Stacked, _) | (_, Place::Footer | Place::Nowhere) => true,
            (Self::Arranged(plan), Place::Region(index)) => {
                plan.toolbar == Some(index) || plan.row.iter().any(|(shown, _)| *shown == index)
            }
        }
    }
}

/// The arrangement of a frame `width` columns wide, outer border included,
/// whose focus is in `place` (MUI-070 §4, LR-10 to LR-13, LR-21); the
/// toolbar's own rule, a third of the height, is the drawing's, which knows
/// its lines.
///
/// From [`SIDE_BY_SIDE`] columns, `Navigation` and `Aside` stand beside
/// `Main`, each as wide as its split hint's `cells`, or a default, clamped
/// to [`REGION_CELLS`] and to what leaves `Main` [`MAIN_CELLS`] (LR-07,
/// LR-32), one column apart. Where they do not fit, `Aside` is collapsed
/// first, then `Navigation` (LR-11); a region the host's hint collapses
/// is collapsed (LR-31). From [`ONE_AT_A_TIME`] columns, the region that
/// holds the focus is drawn in full width, else `Main` (LR-21). A region
/// that holds the focus, a warning, a destructive command or literal text
/// is never collapsed: where it cannot stand beside `Main`, and below
/// [`ONE_AT_A_TIME`] columns, the regions are stacked (LR-13, LR-14).
pub(crate) fn arrange(
    document: &Document,
    regions: &[Region<'_>],
    width: u16,
    place: Place,
) -> Arrangement {
    let at = |role: RegionRole| regions.iter().position(|region| region.role == role);
    let Some(main) = at(RegionRole::Main) else {
        return Arrangement::Stacked;
    };
    if width < ONE_AT_A_TIME {
        return Arrangement::Stacked;
    }
    let inner = width - 2;
    // Never collapsed (LR-13). `Main` gives way to the region the person
    // moved to, one at a time, and is never collapsed for room (LR-10).
    let kept =
        |index: usize| place == Place::Region(index) || pinned(document, regions[index].group);
    let sides: Vec<usize> = [RegionRole::Navigation, RegionRole::Aside]
        .into_iter()
        .filter_map(at)
        .collect();
    let row: Vec<(usize, u16)> = if width >= SIDE_BY_SIDE {
        // The sidebars and their separators, `Main` keeping its least width.
        let room = inner - MAIN_CELLS;
        let cells = |index: usize| {
            let default = match regions[index].role {
                RegionRole::Navigation => NAVIGATION_CELLS,
                _ => ASIDE_CELLS,
            };
            let hint = document.split_hint(regions[index].id);
            let cells = hint.and_then(|hint| hint.cells).unwrap_or(default);
            cells.clamp(REGION_CELLS, (room - 1).max(REGION_CELLS))
        };
        let collapsed = |index: usize| {
            document
                .split_hint(regions[index].id)
                .is_some_and(|hint| hint.collapsed)
        };
        let mut beside: Vec<usize> = sides
            .iter()
            .copied()
            .filter(|&index| kept(index) || !collapsed(index))
            .collect();
        let used = |beside: &[usize]| -> u16 { beside.iter().map(|&index| cells(index) + 1).sum() };
        for role in [RegionRole::Aside, RegionRole::Navigation] {
            if used(&beside) <= room {
                break;
            }
            beside.retain(|&index| regions[index].role != role || kept(index));
        }
        if used(&beside) > room {
            return Arrangement::Stacked;
        }
        let main_cells = inner - used(&beside);
        [RegionRole::Navigation, RegionRole::Main, RegionRole::Aside]
            .into_iter()
            .filter_map(at)
            .filter_map(|index| {
                if index == main {
                    Some((main, main_cells))
                } else {
                    beside.contains(&index).then(|| (index, cells(index)))
                }
            })
            .collect()
    } else {
        let shown = match place {
            Place::Region(index) if regions[index].role != RegionRole::Toolbar => index,
            _ => main,
        };
        if sides.iter().any(|&index| index != shown && kept(index)) {
            return Arrangement::Stacked;
        }
        vec![(shown, inner)]
    };
    let collapsed = (0..regions.len())
        .filter(|&index| regions[index].role != RegionRole::Toolbar)
        .filter(|&index| !row.iter().any(|(shown, _)| *shown == index))
        .collect();
    Arrangement::Arranged(Plan {
        row,
        toolbar: at(RegionRole::Toolbar),
        collapsed,
    })
}

/// The entries of the region `id`, from `entries`, a document's display
/// entries: those under its group's heading, their depth counted from the
/// region, so that a region drawn apart starts at its own left edge.
pub(crate) fn region_entries<'a>(entries: &[Entry<'a>], id: &str) -> Vec<Entry<'a>> {
    let Some(start) = entries.iter().position(|entry| entry.widget.id() == id) else {
        return Vec::new();
    };
    let depth = entries[start].depth;
    entries[start + 1..]
        .iter()
        .take_while(|entry| entry.depth > depth)
        .map(|entry| Entry {
            depth: entry.depth - depth - 1,
            widget: entry.widget,
        })
        .collect()
}

/// The title of `region` at `depth`: its label, as its group's heading is
/// drawn, or between brackets when it holds the focus, drawn in reverse
/// video (LR-25).
pub(crate) fn title_row<'a>(
    shown: &Shown<'_>,
    region: &Region<'_>,
    depth: usize,
    focused: bool,
) -> Row<'a> {
    let indent = "  ".repeat(depth);
    let label = shown.field(region.label, shown.literal(region.id));
    let text = if focused {
        format!("{indent}[{label}]")
    } else {
        format!("{indent}{label}")
    };
    Row {
        text: shown.console(&text),
        choice: None,
        item: None,
        kind: RowKind::Region { focused },
    }
}

/// The rows of what the group of `region` holds, drawn apart, `width`
/// columns wide, `focus` marked when the region holds it (`focused`): its
/// title is drawn above them, pinned ([`title_row`]). Rows of its trees
/// and tables are deferred into `deferred` when given
/// ([`present::shown_rows_in`]).
#[allow(clippy::too_many_arguments)]
pub(crate) fn region_rows<'a>(
    entries: &[Entry<'a>],
    region: &Region<'_>,
    focused: bool,
    presentation: &Presentation<'_>,
    focus: Option<Focus<'_>>,
    width: usize,
    untrusted: &[(String, usize)],
    shown: &Shown<'_>,
    deferred: Option<&mut Vec<Deferred>>,
) -> Result<Vec<Row<'a>>, RenderError> {
    present::shown_rows_in(
        &region_entries(entries, region.id),
        presentation,
        focus.filter(|_| focused),
        None,
        width,
        untrusted,
        shown,
        deferred,
    )
}

/// The rows of the body drawn stacked (LR-14): as [`present::shown_rows`]
/// gives them, each region's heading being its title, marked when the
/// region is `place`, where the focus is (LR-25). Rows of trees and tables
/// are deferred into `deferred` ([`present::shown_rows_in`]).
#[allow(clippy::too_many_arguments)]
pub(crate) fn stacked_rows<'a>(
    entries: &[Entry<'a>],
    regions: &[Region<'_>],
    place: Place,
    presentation: &Presentation<'_>,
    focus: Option<Focus<'_>>,
    width: usize,
    untrusted: &[(String, usize)],
    shown: &Shown<'_>,
    deferred: &mut Vec<Deferred>,
) -> Result<Vec<Row<'a>>, RenderError> {
    let mut rows = Vec::with_capacity(entries.len());
    let mut start = 0;
    for (index, entry) in entries.iter().enumerate() {
        let id = entry.widget.id();
        let Some(region) = regions.iter().position(|region| region.id == id) else {
            continue;
        };
        rows.extend(present::shown_rows_in(
            &entries[start..index],
            presentation,
            focus,
            None,
            width,
            untrusted,
            shown,
            Some(deferred),
        )?);
        let focused = place == Place::Region(region);
        rows.push(title_row(shown, &regions[region], entry.depth, focused));
        start = index + 1;
    }
    rows.extend(present::shown_rows_in(
        &entries[start..],
        presentation,
        focus,
        None,
        width,
        untrusted,
        shown,
        Some(deferred),
    )?);
    Ok(rows)
}

/// The region bar's text, in logical order (LR-12): the key that reaches
/// the collapsed regions, then each one's label, in document order,
/// `F6 Places | Preview`.
pub(crate) fn bar_text(
    shown: &Shown<'_>,
    labels: &Labels<'_>,
    regions: &[Region<'_>],
    collapsed: &[usize],
) -> String {
    let key = format!("{}6", labels.key_function);
    let names: Vec<String> = collapsed
        .iter()
        .map(|&index| {
            let region = &regions[index];
            shown
                .field(region.label, shown.literal(region.id))
                .into_owned()
        })
        .collect();
    let text = format!("{} {}", shown.field(&key, false), names.join(" | "));
    shown.console(&text)
}
