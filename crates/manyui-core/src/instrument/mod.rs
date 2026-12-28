//! Instruments from anywidget-instruments (MUI-056, stage 1: display only).
//!
//! A [`crate::Widget::Instrument`] carries the traits of one widget of the
//! anywidget-instruments industrial library, validated here against a table
//! generated from the library's pinned trait contract
//! (`tools/instruments/generate.py`), with no schema engine. Its accessible
//! name and text equivalent are the host's; text renderers show
//! [`instrument_text`] only. A document never carries code, a URL, CSS, SVG
//! or a colour, and no renderer computes an alarm: derived states are the
//! host's, stated in the text. An instrument is a visualization, never a
//! safety function.

use alloc::{format, string::String, vec::Vec};

use crate::Labels;

#[rustfmt::skip]
mod table;

pub use table::INSTRUMENT_CONTRACT_VERSION;

/// The licence of the trait contract the table is generated from: ship it
/// with any binary that embeds this crate.
pub const INSTRUMENT_CONTRACT_NOTICE: &str = include_str!("contract-license.txt");

/// Traits one instrument holds at most.
pub const MAX_INSTRUMENT_TRAITS: usize = 64;

/// Bytes of one string at most: a trait's text, the name, the text
/// equivalent or the display text.
pub const MAX_INSTRUMENT_STRING: usize = 1024;

/// Items of one array at most, whatever the contract allows.
pub const MAX_INSTRUMENT_ITEMS: usize = 4096;

/// Arrays a trait's value nests at most: 1, an array of numbers, strings
/// or booleans. Every trait of the contract's stage-1 kinds is a scalar or
/// such an array (the deepest values of the contract, arrays of objects
/// such as a bargraph's `bars`, are kept as their strings or left out,
/// since stage 1 takes no object), and a test checks the generated table
/// against this bound. A deeper value is refused, whatever its type, as
/// [`InstrumentProblem::Value`], so that a value's depth is bounded
/// without reading the table, and `manyui-json`'s depth with it.
pub const MAX_TRAIT_DEPTH: usize = 1;

/// Ranges of one instrument at most.
pub const MAX_INSTRUMENT_RANGES: usize = 16;

/// Numbers all the instruments of a document hold together: trait numbers,
/// non-finite values, and each range's bounds.
pub const MAX_INSTRUMENT_NUMBERS: usize = 65_536;

/// Bytes of trait strings all the instruments of a document hold together.
pub const MAX_INSTRUMENT_STRING_BYTES: usize = 262_144;

/// A stage-1 kind: the contract's `_kind`. More may come.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum InstrumentKind {
    Gauge,
    Meter,
    Dial,
    Tank,
    Thermometer,
    Bargraph,
    Fillslide,
    Led,
    Stacklight,
    Sevensegment,
    Analogindicator,
    Kpitile,
}

impl InstrumentKind {
    /// Every kind, in order.
    pub const ALL: [InstrumentKind; 12] = [
        Self::Gauge,
        Self::Meter,
        Self::Dial,
        Self::Tank,
        Self::Thermometer,
        Self::Bargraph,
        Self::Fillslide,
        Self::Led,
        Self::Stacklight,
        Self::Sevensegment,
        Self::Analogindicator,
        Self::Kpitile,
    ];

    /// The contract's `_kind`, such as `"gauge"`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Gauge => "gauge",
            Self::Meter => "meter",
            Self::Dial => "dial",
            Self::Tank => "tank",
            Self::Thermometer => "thermometer",
            Self::Bargraph => "bargraph",
            Self::Fillslide => "fillslide",
            Self::Led => "led",
            Self::Stacklight => "stacklight",
            Self::Sevensegment => "sevensegment",
            Self::Analogindicator => "analogindicator",
            Self::Kpitile => "kpitile",
        }
    }

    /// The kind named `name`, if it is a stage-1 kind.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// Whether trait `name` of this kind takes non-finite numbers, itself
    /// or as array items: a decoder maps `"nan"`, `"inf"` and `"-inf"` to
    /// [`TraitValue::NonFinite`] there, and to text elsewhere.
    pub fn takes_non_finite(self, name: &str) -> bool {
        spec(self)
            .and_then(|kind| kind.traits.iter().find(|t| t.name == name))
            .is_some_and(|t| match &t.ty {
                Ty::Number { nonfinite, .. } => *nonfinite,
                Ty::Array { item, .. } => matches!(
                    item,
                    Ty::Number {
                        nonfinite: true,
                        ..
                    }
                ),
                _ => false,
            })
    }
}

/// A non-finite number, which JSON writes as a string.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NonFinite {
    Nan,
    Inf,
    NegInf,
}

impl NonFinite {
    /// The contract's string: `"nan"`, `"inf"` or `"-inf"`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Nan => "nan",
            Self::Inf => "inf",
            Self::NegInf => "-inf",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "nan" => Some(Self::Nan),
            "inf" => Some(Self::Inf),
            "-inf" => Some(Self::NegInf),
            _ => None,
        }
    }
}

/// The value of one trait. Numbers compare by their bits, so that equality
/// stays an equivalence.
#[derive(Clone, Debug)]
pub enum TraitValue {
    /// A finite number; validation refuses one that is not.
    Number(f64),
    NonFinite(NonFinite),
    Text(String),
    Bool(bool),
    Null,
    Array(Vec<TraitValue>),
}

impl PartialEq for TraitValue {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Number(a), Self::Number(b)) => a.to_bits() == b.to_bits(),
            (Self::NonFinite(a), Self::NonFinite(b)) => a == b,
            (Self::Text(a), Self::Text(b)) => a == b,
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::Null, Self::Null) => true,
            (Self::Array(a), Self::Array(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for TraitValue {}

impl TraitValue {
    /// Whether the value is, or holds, a non-finite number.
    pub fn has_non_finite(&self) -> bool {
        match self {
            Self::NonFinite(_) => true,
            Self::Array(items) => items.iter().any(Self::has_non_finite),
            _ => false,
        }
    }
}

/// What a range of the scale means: its colour comes from the scheme.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RangeRole {
    Normal,
    Warning,
    Alarm,
}

impl RangeRole {
    /// `"normal"`, `"warning"` or `"alarm"`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Warning => "warning",
            Self::Alarm => "alarm",
        }
    }
}

/// A range of the scale, by role, never by colour. Bounds compare by bits.
#[derive(Clone, Copy, Debug)]
pub struct Range {
    pub from: f64,
    pub to: f64,
    pub role: RangeRole,
}

impl PartialEq for Range {
    fn eq(&self, other: &Self) -> bool {
        self.from.to_bits() == other.from.to_bits()
            && self.to.to_bits() == other.to.to_bits()
            && self.role == other.role
    }
}

impl Eq for Range {}

/// What is wrong with a [`crate::Widget::Instrument`]. A trait's name is
/// public, as the contract's names are; `Debug` shows at most 64 bytes of
/// it, as an unknown name can be long.
#[non_exhaustive]
#[derive(Clone, PartialEq, Eq)]
pub enum InstrumentProblem {
    /// The kind is not drawn by this version.
    Kind,
    /// The accessible name is empty or too long.
    Name,
    /// The text equivalent is empty or too long.
    Text,
    /// `display` is empty or too long, or missing while `value` is or holds
    /// a non-finite number.
    Display,
    /// A trait unknown for the kind, repeated, or refused in a document
    /// (a colour, `label`, `ranges`, `size`, `skin`, …).
    Trait { name: String },
    /// A trait's value does not match the contract.
    Value { name: String },
    /// A trait the host does not write (`derived`, `front`).
    Writer { name: String },
    /// `mode` is not `"indicator"`: stage 1 is display only.
    Mode,
    /// A range is not finite or ends before it starts.
    Range,
    /// Too many traits, items, ranges, numbers or string bytes.
    TooLarge,
}

/// Bytes of a trait name `Debug` shows at most.
const DEBUG_NAME_BYTES: usize = 64;

struct ShortName<'a>(&'a str);

impl core::fmt::Debug for ShortName<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        if self.0.len() <= DEBUG_NAME_BYTES {
            return core::fmt::Debug::fmt(self.0, f);
        }
        let mut end = DEBUG_NAME_BYTES;
        while !self.0.is_char_boundary(end) {
            end -= 1;
        }
        write!(f, "{:?}… ({} bytes)", &self.0[..end], self.0.len())
    }
}

impl core::fmt::Debug for InstrumentProblem {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        fn named(f: &mut core::fmt::Formatter<'_>, variant: &str, name: &str) -> core::fmt::Result {
            f.debug_struct(variant)
                .field("name", &ShortName(name))
                .finish()
        }
        match self {
            Self::Kind => f.write_str("Kind"),
            Self::Name => f.write_str("Name"),
            Self::Text => f.write_str("Text"),
            Self::Display => f.write_str("Display"),
            Self::Trait { name } => named(f, "Trait", name),
            Self::Value { name } => named(f, "Value", name),
            Self::Writer { name } => named(f, "Writer", name),
            Self::Mode => f.write_str("Mode"),
            Self::Range => f.write_str("Range"),
            Self::TooLarge => f.write_str("TooLarge"),
        }
    }
}

/// What text renderers show for an instrument: its name and the host's
/// text equivalent, joined by `labels.separator`, never its traits.
pub fn instrument_text(labels: &Labels<'_>, name: &str, text: &str) -> String {
    format!("{name}{}{text}", labels.separator)
}

/// Counts the instruments of one document hold so far.
#[derive(Default)]
pub(crate) struct Totals {
    numbers: usize,
    string_bytes: usize,
}

pub(crate) enum Ty {
    Number {
        min: Option<f64>,
        max: Option<f64>,
        nonfinite: bool,
    },
    Integer {
        min: Option<f64>,
        max: Option<f64>,
    },
    Text,
    Bool,
    Enum(&'static [&'static str]),
    Array {
        item: &'static Ty,
        min_items: usize,
        max_items: Option<usize>,
    },
}

pub(crate) struct TraitSpec {
    pub name: &'static str,
    pub ty: Ty,
    pub nullable: bool,
}

pub(crate) struct KindSpec {
    pub kind: InstrumentKind,
    pub traits: &'static [TraitSpec],
    /// Traits of the contract the host does not write.
    pub not_host: &'static [&'static str],
}

fn spec(kind: InstrumentKind) -> Option<&'static KindSpec> {
    table::KINDS.iter().find(|spec| spec.kind == kind)
}

fn string_ok(text: &str) -> bool {
    !text.is_empty() && text.len() <= MAX_INSTRUMENT_STRING
}

/// The largest integer an `f64` holds exactly, and a JavaScript number.
const MAX_EXACT: f64 = 9_007_199_254_740_991.0;

/// Whether `v` is a whole number within [`MAX_EXACT`]: what
/// `v.is_finite() && v.fract() == 0.0 && v.abs() <= MAX_EXACT` gives,
/// without `fract`, which `core` lacks. Within that bound the cast to
/// `i64` truncates exactly and casting back is exact, so the round trip
/// changes `v` only when it has a fraction; NaN and the infinities fail
/// the bound, and `-0.0` passes, as before.
fn is_exact_whole(v: f64) -> bool {
    (-MAX_EXACT..=MAX_EXACT).contains(&v) && (v as i64) as f64 == v
}

/// Whether `value` nests at most `max` arrays; recurses at most `max` + 1
/// deep, whatever the value.
fn nests_within(value: &TraitValue, max: usize) -> bool {
    match value {
        TraitValue::Array(items) => max > 0 && items.iter().all(|item| nests_within(item, max - 1)),
        _ => true,
    }
}

/// Check one value against its type; counts what it holds.
/// `Err(true)`: too large; `Err(false)`: does not match.
fn check_value(
    ty: &Ty,
    nullable: bool,
    value: &TraitValue,
    totals: &mut Totals,
) -> Result<(), bool> {
    let in_bounds = |v: f64, min: &Option<f64>, max: &Option<f64>| {
        min.is_none_or(|min| v >= min) && max.is_none_or(|max| v <= max)
    };
    match (ty, value) {
        (_, TraitValue::Null) if nullable => Ok(()),
        (Ty::Number { min, max, .. }, TraitValue::Number(v)) => {
            totals.numbers += 1;
            (v.is_finite() && in_bounds(*v, min, max))
                .then_some(())
                .ok_or(false)
        }
        (
            Ty::Number {
                nonfinite: true, ..
            },
            TraitValue::NonFinite(_),
        ) => {
            totals.numbers += 1;
            Ok(())
        }
        (Ty::Integer { min, max }, TraitValue::Number(v)) => {
            totals.numbers += 1;
            let whole = is_exact_whole(*v);
            (whole && in_bounds(*v, min, max))
                .then_some(())
                .ok_or(false)
        }
        (Ty::Text, TraitValue::Text(text)) => {
            if text.len() > MAX_INSTRUMENT_STRING {
                return Err(true);
            }
            totals.string_bytes += text.len();
            Ok(())
        }
        (Ty::Enum(values), TraitValue::Text(text)) => {
            if !values.contains(&text.as_str()) {
                return Err(false);
            }
            totals.string_bytes += text.len();
            Ok(())
        }
        (Ty::Bool, TraitValue::Bool(_)) => Ok(()),
        (
            Ty::Array {
                item,
                min_items,
                max_items,
            },
            TraitValue::Array(items),
        ) => {
            if items.len() > MAX_INSTRUMENT_ITEMS {
                return Err(true);
            }
            if items.len() < *min_items || max_items.is_some_and(|max| items.len() > max) {
                return Err(false);
            }
            for value in items {
                check_value(item, false, value, totals)?;
            }
            Ok(())
        }
        _ => Err(false),
    }
}

/// The instrument's parts, as [`check_instrument`] reads them.
pub(crate) struct Parts<'a> {
    pub kind: InstrumentKind,
    pub name: &'a str,
    pub text: &'a str,
    pub display: Option<&'a str>,
    pub ranges: &'a [Range],
    pub traits: &'a [(String, TraitValue)],
}

/// Check one instrument; `totals` counts the document's instruments so far
/// and grows by this one's.
pub(crate) fn check_instrument(
    parts: &Parts<'_>,
    totals: &mut Totals,
) -> Result<(), InstrumentProblem> {
    let Some(spec) = spec(parts.kind) else {
        return Err(InstrumentProblem::Kind);
    };
    if !string_ok(parts.name) {
        return Err(InstrumentProblem::Name);
    }
    if !string_ok(parts.text) {
        return Err(InstrumentProblem::Text);
    }
    if parts.display.is_some_and(|display| !string_ok(display)) {
        return Err(InstrumentProblem::Display);
    }
    if parts.traits.len() > MAX_INSTRUMENT_TRAITS || parts.ranges.len() > MAX_INSTRUMENT_RANGES {
        return Err(InstrumentProblem::TooLarge);
    }
    for range in parts.ranges {
        if !(range.from.is_finite() && range.to.is_finite() && range.from <= range.to) {
            return Err(InstrumentProblem::Range);
        }
    }
    totals.numbers += 2 * parts.ranges.len();
    for (index, (name, value)) in parts.traits.iter().enumerate() {
        let problem = |make: fn(String) -> InstrumentProblem| make(name.clone());
        if parts.traits[..index]
            .iter()
            .any(|(earlier, _)| earlier == name)
        {
            return Err(problem(|name| InstrumentProblem::Trait { name }));
        }
        let Some(trait_spec) = spec.traits.iter().find(|t| t.name == name) else {
            return Err(if spec.not_host.contains(&name.as_str()) {
                problem(|name| InstrumentProblem::Writer { name })
            } else {
                problem(|name| InstrumentProblem::Trait { name })
            });
        };
        if !nests_within(value, MAX_TRAIT_DEPTH) {
            return Err(problem(|name| InstrumentProblem::Value { name }));
        }
        match check_value(&trait_spec.ty, trait_spec.nullable, value, totals) {
            Ok(()) => {}
            Err(true) => return Err(InstrumentProblem::TooLarge),
            Err(false) => return Err(problem(|name| InstrumentProblem::Value { name })),
        }
        if name == "mode" && *value != TraitValue::Text("indicator".into()) {
            return Err(InstrumentProblem::Mode);
        }
        if name == "value" && value.has_non_finite() && parts.display.is_none() {
            return Err(InstrumentProblem::Display);
        }
    }
    if totals.numbers > MAX_INSTRUMENT_NUMBERS || totals.string_bytes > MAX_INSTRUMENT_STRING_BYTES
    {
        return Err(InstrumentProblem::TooLarge);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
