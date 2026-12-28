use super::*;

fn text(value: &str) -> TraitValue {
    TraitValue::Text(value.into())
}

fn traits(pairs: &[(&str, TraitValue)]) -> Vec<(String, TraitValue)> {
    pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), value.clone()))
        .collect()
}

fn check_with(
    kind: InstrumentKind,
    display: Option<&str>,
    ranges: &[Range],
    traits: &[(String, TraitValue)],
) -> Result<(), InstrumentProblem> {
    let parts = Parts {
        kind,
        name: "Pressure",
        text: "4.2 bar, normal",
        display,
        ranges,
        traits,
    };
    check_instrument(&parts, &mut Totals::default())
}

fn gauge(pairs: &[(&str, TraitValue)]) -> Result<(), InstrumentProblem> {
    check_with(InstrumentKind::Gauge, None, &[], &traits(pairs))
}

fn texts(values: &[&str]) -> TraitValue {
    TraitValue::Array(values.iter().map(|&value| text(value)).collect())
}

fn trait_problem(name: &str) -> Result<(), InstrumentProblem> {
    Err(InstrumentProblem::Trait { name: name.into() })
}

fn value_problem(name: &str) -> Result<(), InstrumentProblem> {
    Err(InstrumentProblem::Value { name: name.into() })
}

#[test]
fn every_kind_has_a_table_and_a_name() {
    for kind in InstrumentKind::ALL {
        assert!(spec(kind).is_some(), "{kind:?}");
        assert_eq!(InstrumentKind::from_name(kind.name()), Some(kind));
    }
    assert_eq!(InstrumentKind::from_name("sparkline"), None);
    assert_eq!(InstrumentKind::from_name("Gauge"), None);
    assert_eq!(table::KINDS.len(), InstrumentKind::ALL.len());
}

#[test]
fn a_gauge_with_contract_values_passes() {
    assert_eq!(
        gauge(&[
            ("value", TraitValue::Number(4.2)),
            ("min", TraitValue::Number(0.0)),
            ("max", TraitValue::Number(10.0)),
            ("unit", text("bar")),
            ("ticks", TraitValue::Number(5.0)),
            ("hi", TraitValue::Number(8.0)),
            ("hihi", TraitValue::Null),
            ("variant", text("semicircular")),
            ("mode", text("indicator")),
            ("animate", TraitValue::Bool(false)),
        ]),
        Ok(())
    );
    assert_eq!(gauge(&[]), Ok(()), "every trait has a default");
}

#[test]
fn unknown_repeated_and_refused_traits_are_named() {
    assert_eq!(
        gauge(&[("needle", TraitValue::Bool(true))]),
        trait_problem("needle")
    );
    assert_eq!(
        gauge(&[
            ("value", TraitValue::Number(1.0)),
            ("value", TraitValue::Number(2.0)),
        ]),
        trait_problem("value")
    );
    for refused in [
        "_kind",
        "label",
        "ranges",
        "_session",
        "_heartbeat",
        "skin",
        "style",
        "theme",
        "size",
        "tooltip",
        "visible",
        "needle_color",
        "layout",
        "_model_name",
    ] {
        assert_eq!(
            gauge(&[(refused, text("x"))]),
            trait_problem(refused),
            "{refused}"
        );
    }
}

#[test]
fn traits_the_host_does_not_write_are_writer_problems() {
    assert_eq!(
        gauge(&[("alarm_level", text("hi"))]),
        Err(InstrumentProblem::Writer {
            name: "alarm_level".into()
        })
    );
    assert_eq!(
        check_with(
            InstrumentKind::Bargraph,
            None,
            &[],
            &traits(&[("alarm_levels", TraitValue::Array(vec![]))])
        ),
        Err(InstrumentProblem::Writer {
            name: "alarm_levels".into()
        })
    );
}

#[test]
fn values_must_match_the_contract() {
    assert_eq!(gauge(&[("value", text("4.2"))]), value_problem("value"));
    assert_eq!(
        gauge(&[("value", TraitValue::Null)]),
        value_problem("value")
    );
    assert_eq!(
        gauge(&[("min", TraitValue::Number(f64::NAN))]),
        value_problem("min")
    );
    assert_eq!(
        gauge(&[("min", TraitValue::NonFinite(NonFinite::Inf))]),
        value_problem("min")
    );
    assert_eq!(
        gauge(&[("ticks", TraitValue::Number(2.5))]),
        value_problem("ticks")
    );
    assert_eq!(
        gauge(&[("ticks", TraitValue::Number(0.0))]),
        value_problem("ticks")
    );
    assert_eq!(
        gauge(&[("ticks", TraitValue::Number(1e300))]),
        value_problem("ticks")
    );
    assert_eq!(
        gauge(&[("animation_ms", TraitValue::Number(301.0))]),
        value_problem("animation_ms")
    );
    assert_eq!(
        gauge(&[("variant", text("square"))]),
        value_problem("variant")
    );
    assert_eq!(
        gauge(&[("animate", TraitValue::Number(1.0))]),
        value_problem("animate")
    );
}

#[test]
fn only_the_indicator_mode_is_accepted() {
    assert_eq!(gauge(&[("mode", text("indicator"))]), Ok(()));
    assert_eq!(
        gauge(&[("mode", text("control"))]),
        Err(InstrumentProblem::Mode)
    );
    assert_eq!(gauge(&[("mode", text("other"))]), value_problem("mode"));
}

#[test]
fn a_non_finite_value_needs_a_display_text() {
    let nan = traits(&[("value", TraitValue::NonFinite(NonFinite::Nan))]);
    assert_eq!(
        check_with(InstrumentKind::Gauge, None, &[], &nan),
        Err(InstrumentProblem::Display)
    );
    assert_eq!(
        check_with(InstrumentKind::Gauge, Some("Sensor fault"), &[], &nan),
        Ok(())
    );
    let bars = traits(&[(
        "value",
        TraitValue::Array(vec![
            TraitValue::Number(1.0),
            TraitValue::NonFinite(NonFinite::NegInf),
        ]),
    )]);
    assert_eq!(
        check_with(InstrumentKind::Bargraph, None, &[], &bars),
        Err(InstrumentProblem::Display)
    );
    assert_eq!(
        check_with(
            InstrumentKind::Bargraph,
            Some("Bar 2 below range"),
            &[],
            &bars
        ),
        Ok(())
    );
    assert_eq!(
        check_with(InstrumentKind::Gauge, Some(""), &[], &[]),
        Err(InstrumentProblem::Display)
    );
}

#[test]
fn takes_non_finite_follows_the_contract() {
    assert!(InstrumentKind::Gauge.takes_non_finite("value"));
    assert!(InstrumentKind::Bargraph.takes_non_finite("value"));
    assert!(!InstrumentKind::Gauge.takes_non_finite("min"));
    assert!(!InstrumentKind::Gauge.takes_non_finite("unit"));
    assert!(!InstrumentKind::Gauge.takes_non_finite("needle"));
    for name in ["nan", "inf", "-inf"] {
        assert_eq!(NonFinite::from_name(name).map(NonFinite::name), Some(name));
    }
    assert_eq!(NonFinite::from_name("NaN"), None);
}

#[test]
fn arrays_follow_their_items_and_bounds() {
    let stacklight = |pairs: &[(&str, TraitValue)]| {
        check_with(InstrumentKind::Stacklight, None, &[], &traits(pairs))
    };
    assert_eq!(
        stacklight(&[
            ("tiers", texts(&["red", "amber", "green"])),
            ("value", texts(&["on", "off", "blink"])),
        ]),
        Ok(())
    );
    assert_eq!(stacklight(&[("tiers", texts(&[]))]), value_problem("tiers"));
    assert_eq!(
        stacklight(&[("tiers", texts(&["red"; 6]))]),
        value_problem("tiers")
    );
    assert_eq!(
        stacklight(&[("tiers", texts(&["pink"]))]),
        value_problem("tiers")
    );
    assert_eq!(
        stacklight(&[("value", TraitValue::Array(vec![TraitValue::Null]))]),
        value_problem("value"),
        "array items are never null"
    );
    let markers = TraitValue::Array(vec![TraitValue::Number(0.0); MAX_INSTRUMENT_ITEMS + 1]);
    assert_eq!(
        check_with(
            InstrumentKind::Tank,
            None,
            &[],
            &traits(&[("markers", markers)])
        ),
        Err(InstrumentProblem::TooLarge)
    );
}

#[test]
fn trait_values_nest_within_the_bound() {
    /// Arrays `ty` nests.
    fn depth(ty: &Ty) -> usize {
        match ty {
            Ty::Array { item, .. } => 1 + depth(item),
            _ => 0,
        }
    }
    let deepest = table::KINDS
        .iter()
        .flat_map(|spec| spec.traits.iter())
        .map(|spec| depth(&spec.ty))
        .max();
    assert_eq!(deepest, Some(MAX_TRAIT_DEPTH));
    // An array in an array, refused before its type is read, however deep.
    let tank = |value: TraitValue| {
        check_with(
            InstrumentKind::Tank,
            None,
            &[],
            &traits(&[("markers", value)]),
        )
    };
    let number = TraitValue::Number(1.0);
    assert_eq!(tank(TraitValue::Array(vec![number.clone()])), Ok(()));
    let nested = TraitValue::Array(vec![TraitValue::Array(vec![number])]);
    assert_eq!(tank(nested), value_problem("markers"));
    let deep = (0..1_000).fold(TraitValue::Null, |inner, _| TraitValue::Array(vec![inner]));
    assert_eq!(tank(deep), value_problem("markers"));
    assert!(nests_within(&TraitValue::Array(vec![]), 1));
    assert!(!nests_within(&TraitValue::Array(vec![]), 0));
}

#[test]
fn ranges_must_be_finite_and_in_order() {
    let range = |from, to| Range {
        from,
        to,
        role: RangeRole::Warning,
    };
    let check = |ranges: &[Range]| check_with(InstrumentKind::Gauge, None, ranges, &[]);
    assert_eq!(check(&[range(0.0, 8.0), range(8.0, 8.0)]), Ok(()));
    assert_eq!(check(&[range(8.0, 0.0)]), Err(InstrumentProblem::Range));
    assert_eq!(
        check(&[range(f64::NAN, 1.0)]),
        Err(InstrumentProblem::Range)
    );
    assert_eq!(
        check(&[range(0.0, f64::INFINITY)]),
        Err(InstrumentProblem::Range)
    );
    assert_eq!(
        check(&[range(0.0, 1.0); MAX_INSTRUMENT_RANGES + 1]),
        Err(InstrumentProblem::TooLarge)
    );
    for role in [RangeRole::Normal, RangeRole::Warning, RangeRole::Alarm] {
        assert!(!role.name().is_empty());
    }
}

#[test]
fn names_texts_and_strings_are_bounded() {
    let long = "x".repeat(MAX_INSTRUMENT_STRING + 1);
    let check = |name: &str, text: &str| {
        let parts = Parts {
            kind: InstrumentKind::Led,
            name,
            text,
            display: None,
            ranges: &[],
            traits: &[],
        };
        check_instrument(&parts, &mut Totals::default())
    };
    assert_eq!(check("", "On"), Err(InstrumentProblem::Name));
    assert_eq!(check(&long, "On"), Err(InstrumentProblem::Name));
    assert_eq!(check("Pump", ""), Err(InstrumentProblem::Text));
    assert_eq!(check("Pump", &long), Err(InstrumentProblem::Text));
    assert_eq!(
        gauge(&[("unit", TraitValue::Text(long))]),
        Err(InstrumentProblem::TooLarge)
    );
    let many: Vec<_> = (0..=MAX_INSTRUMENT_TRAITS)
        .map(|index| (format!("t{index}"), TraitValue::Null))
        .collect();
    assert_eq!(
        check_with(InstrumentKind::Gauge, None, &[], &many),
        Err(InstrumentProblem::TooLarge)
    );
}

#[test]
fn document_totals_add_up_across_instruments() {
    let markers = traits(&[(
        "markers",
        TraitValue::Array(vec![TraitValue::Number(1.0); MAX_INSTRUMENT_ITEMS]),
    )]);
    let parts = Parts {
        kind: InstrumentKind::Tank,
        name: "Tank",
        text: "Half full",
        display: None,
        ranges: &[],
        traits: &markers,
    };
    let mut totals = Totals::default();
    for _ in 0..MAX_INSTRUMENT_NUMBERS / MAX_INSTRUMENT_ITEMS {
        assert_eq!(check_instrument(&parts, &mut totals), Ok(()));
    }
    assert_eq!(
        check_instrument(&parts, &mut totals),
        Err(InstrumentProblem::TooLarge)
    );

    let unit = traits(&[("unit", TraitValue::Text("u".repeat(MAX_INSTRUMENT_STRING)))]);
    let parts = Parts {
        kind: InstrumentKind::Gauge,
        traits: &unit,
        ..parts
    };
    let mut totals = Totals::default();
    for _ in 0..MAX_INSTRUMENT_STRING_BYTES / MAX_INSTRUMENT_STRING {
        assert_eq!(check_instrument(&parts, &mut totals), Ok(()));
    }
    assert_eq!(
        check_instrument(&parts, &mut totals),
        Err(InstrumentProblem::TooLarge)
    );
}

#[test]
fn equality_is_bitwise() {
    let nan = TraitValue::Number(f64::NAN);
    assert_eq!(nan, nan.clone());
    assert_ne!(TraitValue::Number(0.0), TraitValue::Number(-0.0));
    assert_ne!(TraitValue::Null, TraitValue::Bool(false));
    let range = Range {
        from: f64::NAN,
        to: 0.0,
        role: RangeRole::Alarm,
    };
    assert_eq!(range, range);
    assert_ne!(range, Range { to: -0.0, ..range });
}

#[test]
fn text_shows_the_name_and_the_equivalent() {
    let french = Labels {
        separator: "\u{202F}: ",
        ..Labels::english()
    };
    assert_eq!(
        instrument_text(&Labels::english(), "Pressure", "4.2 bar, normal"),
        "Pressure: 4.2 bar, normal"
    );
    assert_eq!(
        instrument_text(&french, "Pression", "4,2 bar, normal"),
        "Pression\u{202F}: 4,2 bar, normal"
    );
}

#[test]
fn the_notice_is_the_contract_licence() {
    assert!(INSTRUMENT_CONTRACT_NOTICE.contains("BSD 3-Clause"));
    assert!(!INSTRUMENT_CONTRACT_VERSION.is_empty());
}

#[test]
fn debug_shortens_a_long_trait_name() {
    let problem = InstrumentProblem::Trait {
        name: "n".repeat(8192),
    };
    let shown = format!("{problem:?}");
    assert!(shown.starts_with("Trait { name: \"nnn"), "{shown}");
    assert!(shown.ends_with("… (8192 bytes) }"), "{shown}");
    assert_eq!(format!("{:?}", InstrumentProblem::Mode), "Mode");
    assert_eq!(
        format!("{:?}", InstrumentProblem::Value { name: "min".into() }),
        "Value { name: \"min\" }"
    );
}

#[test]
fn exact_whole_matches_fract() {
    // `is_exact_whole` replaces `fract`, which `core` lacks; it must give
    // what the old check gave, bit for bit, at every edge.
    let old = |v: f64| v.is_finite() && v.fract() == 0.0 && v.abs() <= MAX_EXACT;
    let mut values = vec![
        0.0,
        -0.0,
        0.5,
        -0.5,
        1.0,
        -1.0,
        f64::MIN_POSITIVE,
        -f64::MIN_POSITIVE,
        f64::from_bits(1),
        1.0 - f64::EPSILON,
        1.0 + f64::EPSILON,
        MAX_EXACT,
        -MAX_EXACT,
        MAX_EXACT - 0.5,
        MAX_EXACT + 1.0,
        -(MAX_EXACT + 1.0),
        MAX_EXACT + 2.0,
        i64::MAX as f64,
        i64::MIN as f64,
        f64::MAX,
        f64::MIN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
        -f64::NAN,
    ];
    let mut bits = 0x9E37_79B9_7F4A_7C15_u64;
    for _ in 0..100_000 {
        bits ^= bits << 13;
        bits ^= bits >> 7;
        bits ^= bits << 17;
        values.push(f64::from_bits(bits));
        values.push((bits % 20_000_000_000_000_000) as f64 / 1000.0 - 1e13);
    }
    for v in values {
        assert_eq!(is_exact_whole(v), old(v), "{v:e} ({:#x})", v.to_bits());
    }
}
