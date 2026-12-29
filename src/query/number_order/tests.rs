use super::*;

#[test]
fn numbers_have_the_order_that_postgresql_gives_them() {
    let ordered = [
        "-Infinity",
        "-1e2",
        "-2",
        "-1.5",
        "-0.05",
        "0",
        "0.05",
        ".5",
        "1.00",
        "10",
        "1e2",
        "9007199254740992",
        "9007199254740993",
        "Infinity",
        "NaN",
    ];
    for (index, left) in ordered.iter().enumerate() {
        for (other, right) in ordered.iter().enumerate() {
            assert_eq!(
                NumberKey::parse(left).cmp(&NumberKey::parse(right)),
                index.cmp(&other),
                "{left} against {right}"
            );
        }
    }
}

#[test]
fn equal_numbers_are_equal_however_they_are_written() {
    for (left, right) in [
        ("2", "2.00"),
        ("100", "100.00"),
        ("100", "1e2"),
        ("100.00", "1e2"),
        ("0.5", "0.50"),
        ("-1.20", "-1.2"),
        ("0", "-0.000"),
        ("0e5", "0"),
        ("10e9223372036854775807", "100e9223372036854775806"),
    ] {
        let lhs = NumberKey::parse(left);
        let rhs = NumberKey::parse(right);
        assert_eq!(lhs, rhs, "{left} == {right}");
        assert_eq!(lhs.cmp(&rhs), Ordering::Equal, "{left} against {right}");
    }
    assert_ne!(NumberKey::parse("100"), NumberKey::parse("100.01"));
    assert_ne!(NumberKey::parse("-1"), NumberKey::parse("1"));
}

#[test]
fn text_that_is_no_number_has_no_key() {
    for text in ["", "-", "5a", "nan", "infinity", "1e999999999999999999999"] {
        assert!(NumberKey::parse(text).is_none(), "{text}");
    }
    for word in ["NaN", "Infinity", "-Infinity"] {
        assert!(NumberKey::parse_finite(word).is_none(), "{word}");
    }
}

#[test]
fn an_extreme_exponent_is_compared_and_does_not_overflow() {
    assert!(NumberKey::parse("1e9223372036854775807") > NumberKey::parse("1"));
    assert!(NumberKey::parse("1e-9223372036854775807") < NumberKey::parse("1"));
}

#[test]
fn qa_decimal_key_eq_matches_ord_across_scale_boundaries_and_zeros() {
    let samples = [
        "0",
        "-0",
        "-0.000",
        "0e-9223372036854775807",
        "0e9223372036854775807",
        "10e9223372036854775807",
        "100e9223372036854775806",
        "1e-9223372036854775807",
        "10e-9223372036854775808",
        "100.00",
        "1e2",
        "000100.0000",
        "-100.00",
        "-1e2",
    ];
    let parsed: Vec<(&str, Option<NumberKey>)> =
        samples.iter().map(|s| (*s, NumberKey::parse(s))).collect();
    for (ls, l) in &parsed {
        for (rs, r) in &parsed {
            if let (Some(lk), Some(rk)) = (l, r) {
                assert_eq!(
                    lk == rk,
                    lk.cmp(rk) == Ordering::Equal,
                    "eq/ord mismatch for {ls} vs {rs}"
                );
                assert_eq!(
                    lk.cmp(rk),
                    rk.cmp(lk).reverse(),
                    "antisymmetry failed for {ls} vs {rs}"
                );
            }
        }
    }
    // Check explicit equivalence for zero spellings and extreme scale edge.
    // `10e-9223372036854775808` overflows i64 exponent parsing (returns None),
    // while `1e-9223372036854775807` stays valid and equals `0.1e-9223372036854775806`.
    assert_eq!(
        NumberKey::parse("0e9223372036854775807"),
        NumberKey::parse("-0.000")
    );
    assert_eq!(
        NumberKey::parse("1e-9223372036854775807"),
        NumberKey::parse("0.1e-9223372036854775806")
    );
    assert!(NumberKey::parse("10e-9223372036854775808").is_none());
}

#[test]
fn money_values_order_by_currency_and_exact_amount() {
    let ordered = [
        "-$1,234.56",
        "($5.00)",
        "$-1.25",
        "$0.00",
        "$.50",
        "$2.00",
        "$10.00",
        "$999.99",
        "$1,234.56",
        "$9007199254740993.01",
    ];
    for (index, left) in ordered.iter().enumerate() {
        for (other, right) in ordered.iter().enumerate() {
            assert_eq!(
                MoneyKey::parse(left).cmp(&MoneyKey::parse(right)),
                index.cmp(&other),
                "{left} against {right}"
            );
        }
    }

    assert_eq!(MoneyKey::parse("($5.00)"), MoneyKey::parse("-$5.00"));
    assert_eq!(MoneyKey::parse("$-5.00"), MoneyKey::parse("-$5.00"));
    assert_eq!(MoneyKey::parse("-$0.00"), MoneyKey::parse("$0.00"));
    assert_eq!(MoneyKey::parse("$(5.00)"), MoneyKey::parse("-$5.00"));

    assert!(MoneyKey::parse("€1.234,56") > MoneyKey::parse("€999,99"));
    assert!(MoneyKey::parse("1 234,56 €") > MoneyKey::parse("999,99 €"));
    assert!(MoneyKey::parse("1\u{00a0}234,56 €") == MoneyKey::parse("€1.234,56"));
    assert!(MoneyKey::parse("1\u{202f}234,56 €") == MoneyKey::parse("€1.234,56"));
    assert!(MoneyKey::parse("¥10,000") > MoneyKey::parse("¥999"));
    assert!(MoneyKey::parse("€0,123") < MoneyKey::parse("€0,50"));
    assert_ne!(
        MoneyKey::parse("$10.00").unwrap().currency(),
        MoneyKey::parse("€5.00").unwrap().currency()
    );
}

#[test]
fn malformed_or_ambiguous_money_text_has_no_key() {
    for bad in [
        "",
        "   ",
        "$",
        "10.00",
        "$1,2,3",
        "€1.2.3",
        "$10€",
        "$$10",
        "-($5.00)",
        "($-5.00)",
        "$1e5",
        "$NaN",
        "12 34 €",
        "€1,23,4.56",
    ] {
        assert!(MoneyKey::parse(bad).is_none(), "{bad}");
    }
}

#[test]
fn interval_values_order_chronologically_across_postgres_and_iso8601_styles() {
    let ordered = [
        "-1 year",
        "-2 days",
        "-00:30:00",
        "00:00:00",
        "00:30:00",
        "22:00:00",
        "2 days",
        "3 days 14:00:00",
        "10 days",
        "1 mon",
        "1 year",
        "1 year 2 mons 3 days 04:05:06.789",
    ];
    for (index, left) in ordered.iter().enumerate() {
        for (other, right) in ordered.iter().enumerate() {
            assert_eq!(
                IntervalKey::parse(left).cmp(&IntervalKey::parse(right)),
                index.cmp(&other),
                "{left} against {right}"
            );
        }
    }

    assert_eq!(IntervalKey::parse("1 mon"), IntervalKey::parse("30 days"));
    assert_eq!(IntervalKey::parse("1 year"), IntervalKey::parse("12 mons"));
    assert_eq!(
        IntervalKey::parse("1 day -02:00:00"),
        IntervalKey::parse("22:00:00")
    );
    assert_eq!(
        IntervalKey::parse("P1Y2M3DT4H5M6.789S"),
        IntervalKey::parse("1 year 2 mons 3 days 04:05:06.789")
    );
    assert_eq!(IntervalKey::parse("-P2D"), IntervalKey::parse("-2 days"));
    assert_eq!(IntervalKey::parse("PT30M"), IntervalKey::parse("00:30:00"));
    assert_eq!(IntervalKey::parse("P2W"), IntervalKey::parse("14 days"));
    assert_eq!(IntervalKey::parse("P0D"), IntervalKey::parse("00:00:00"));
}

#[test]
fn malformed_interval_text_has_no_key() {
    for bad in [
        "",
        "   ",
        "2",
        "123",
        "1:2",
        "25:99:00",
        "01:02:60",
        "1 day 2 days",
        "1 lightyear",
        "1 day foo",
        "P",
        "PT",
        "P1Y2M3DT",
        "00:00:00.1234567890",
        "hello",
    ] {
        assert!(IntervalKey::parse(bad).is_none(), "{bad}");
    }
}

#[test]
fn qa_money_edge_cases_ambiguity_currencies_and_signs() {
    assert_eq!(
        MoneyKey::parse("$100.00").cmp(&MoneyKey::parse("$100")),
        Ordering::Equal
    );
    assert_eq!(
        MoneyKey::parse("($0.00)").cmp(&MoneyKey::parse("$0.00")),
        Ordering::Equal
    );
    assert_eq!(
        MoneyKey::parse("+$5.00").cmp(&MoneyKey::parse("$5.00")),
        Ordering::Equal
    );
    assert_eq!(
        MoneyKey::parse("-$ 5.00").cmp(&MoneyKey::parse("$ -5.00")),
        Ordering::Equal
    );
    assert_eq!(
        MoneyKey::parse("$-0.00").cmp(&MoneyKey::parse("$0.00")),
        Ordering::Equal
    );
    assert_eq!(
        MoneyKey::parse("$,50").cmp(&MoneyKey::parse("$.50")),
        Ordering::Equal
    );
    assert_eq!(
        MoneyKey::parse("1 000 000.00 $").cmp(&MoneyKey::parse("$1,000,000")),
        Ordering::Equal
    );
    assert_eq!(
        MoneyKey::parse("$1\u{00a0}234,567").cmp(&MoneyKey::parse("$1,234.567")),
        Ordering::Equal
    );
    assert!(MoneyKey::parse("$0,123") < MoneyKey::parse("$0,50"));
    assert!(MoneyKey::parse("$1,234") > MoneyKey::parse("$1.234"));
    assert!(
        MoneyKey::parse("$99999999999999999999999999999999.99")
            > MoneyKey::parse("$99999999999999999999999999999999.98")
    );
    assert!(MoneyKey::parse("-5.00 €") < MoneyKey::parse("5.00 €"));

    // Distinct currencies stay separated deterministically by symbol.
    let usd = MoneyKey::parse("$100.00").unwrap();
    let gbp = MoneyKey::parse("£1.00").unwrap();
    let eur = MoneyKey::parse("€1.00").unwrap();
    assert!(usd < gbp && gbp < eur);

    for bad in [
        "$100.",
        "$100,",
        "(-$5.00)",
        "$(+5.00)",
        "$(-5.00)",
        "$5.00-",
        "-$+5.00",
        "$--5.00",
        "$1 234.56,78",
        "$1,23.45",
        "$1,234.",
        "5.00 -€",
        "$12 34.56",
    ] {
        assert!(MoneyKey::parse(bad).is_none(), "{bad}");
    }
}

#[test]
fn qa_interval_edge_cases_overflow_styles_and_boundaries() {
    assert_eq!(
        IntervalKey::parse("P1Y-12M"),
        IntervalKey::parse("00:00:00")
    );
    assert!(IntervalKey::parse("PT1M") < IntervalKey::parse("P1M"));
    assert!(IntervalKey::parse("P1Y2M3DT4H5M6.000000001S") > IntervalKey::parse("P1Y2M3DT4H5M6S"));
    assert_eq!(
        IntervalKey::parse("PT-1.5S"),
        IntervalKey::parse("-00:00:01.5")
    );
    assert_eq!(IntervalKey::parse("P-1D"), IntervalKey::parse("-P1D"));
    assert_eq!(
        IntervalKey::parse("1 day 12:30"),
        IntervalKey::parse("1 day 12:30:00")
    );
    assert_eq!(
        IntervalKey::parse("1 yr 2 months"),
        IntervalKey::parse("1 year 2 mons")
    );
    assert_eq!(
        IntervalKey::parse("04:05:06.789 1 day"),
        IntervalKey::parse("1 day 04:05:06.789")
    );

    // Extreme values must refuse cleanly via checked arithmetic instead of panicking.
    for overflow_or_unsupported in [
        "100000000000000000000000000000 years",
        "P10000000000000000000000000000Y",
        "1000000000000000000000000000:00:00",
        "1-2 3 04:05:06",
        "P1S",
        "P1H",
        "PT1D",
        "PT1Y",
        "P1T",
        "PT1.S",
        "PT1.5H",
        "04:05:06.1234567890",
        "1 day 00:00:00 00:00:01",
        "P1é",
        "1 \u{00df}",
    ] {
        assert!(
            IntervalKey::parse(overflow_or_unsupported).is_none(),
            "{overflow_or_unsupported}"
        );
    }
}

/// What PostgreSQL 18.7 writes for the same intervals, in the order of its own
/// `ORDER BY`, in `postgres`, `postgres_verbose`, `sql_standard` and `iso_8601`.
#[test]
fn intervals_have_one_order_in_all_four_interval_styles() {
    let styles = [
        [
            "-infinity",
            "-1 years -2 mons",
            "-10 mons -3 days +04:05:06",
            "-1 mons -2 days -00:00:01",
            "-1 mons +00:00:01",
            "-299:55:00",
            "-3 days",
            "-3 days +04:05:00",
            "-00:00:00.5",
            "-00:00:00.000001",
            "00:00:00",
            "00:00:00.5",
            "00:00:05",
            "1 day",
            "1 day 00:00:01",
            "3 days -04:05:06.5",
            "300:00:00",
            "1 mon -1 days",
            "1 mon 2 days",
            "10 mons",
            "1 year -01:00:00",
            "1 year 01:00:00",
            "1 year 1 mon",
            "1 year 2 mons 3 days 04:05:06.789",
            "178000000 years",
            "infinity",
        ],
        [
            "-infinity",
            "@ 1 year 2 mons ago",
            "@ 10 mons 3 days -4 hours -5 mins -6 secs ago",
            "@ 1 mon 2 days 1 sec ago",
            "@ 1 mon -1 sec ago",
            "@ 299 hours 55 mins ago",
            "@ 3 days ago",
            "@ 3 days -4 hours -5 mins ago",
            "@ 0.5 secs ago",
            "@ 0.000001 secs ago",
            "@ 0",
            "@ 0.5 secs",
            "@ 5 secs",
            "@ 1 day",
            "@ 1 day 1 sec",
            "@ 3 days -4 hours -5 mins -6.5 secs",
            "@ 300 hours",
            "@ 1 mon -1 days",
            "@ 1 mon 2 days",
            "@ 10 mons",
            "@ 1 year -1 hours",
            "@ 1 year 1 hour",
            "@ 1 year 1 mon",
            "@ 1 year 2 mons 3 days 4 hours 5 mins 6.789 secs",
            "@ 178000000 years",
            "infinity",
        ],
        [
            "-infinity",
            "-1-2",
            "-0-10 -3 +4:05:06",
            "-0-1 -2 -0:00:01",
            "-0-1 +0 +0:00:01",
            "-299:55:00",
            "-3 0:00:00",
            "+0-0 -3 +4:05:00",
            "-0:00:00.5",
            "-0:00:00.000001",
            "0",
            "0:00:00.5",
            "0:00:05",
            "1 0:00:00",
            "1 0:00:01",
            "+0-0 +3 -4:05:06.5",
            "300:00:00",
            "+0-1 -1 +0:00:00",
            "+0-1 +2 +0:00:00",
            "0-10",
            "+1-0 +0 -1:00:00",
            "+1-0 +0 +1:00:00",
            "1-1",
            "+1-2 +3 +4:05:06.789",
            "178000000-0",
            "infinity",
        ],
        [
            "-infinity",
            "P-1Y-2M",
            "P-10M-3DT4H5M6S",
            "P-1M-2DT-1S",
            "P-1MT1S",
            "PT-299H-55M",
            "P-3D",
            "P-3DT4H5M",
            "PT-0.5S",
            "PT-0.000001S",
            "PT0S",
            "PT0.5S",
            "PT5S",
            "P1D",
            "P1DT1S",
            "P3DT-4H-5M-6.5S",
            "PT300H",
            "P1M-1D",
            "P1M2D",
            "P10M",
            "P1YT-1H",
            "P1YT1H",
            "P1Y1M",
            "P1Y2M3DT4H5M6.789S",
            "P178000000Y",
            "infinity",
        ],
    ];
    for style in styles {
        let keys: Vec<_> = style
            .iter()
            .map(|text| IntervalKey::parse(text).unwrap_or_else(|| panic!("{text} has no key")))
            .collect();
        assert!(keys.is_sorted_by(|left, right| left < right), "{style:?}");
        for (text, usual) in style.iter().zip(styles[0]) {
            assert_eq!(
                IntervalKey::parse(text),
                IntervalKey::parse(usual),
                "{text}"
            );
        }
    }

    // One leading minus is the sign of the days and of the time.
    assert_eq!(
        IntervalKey::parse("-1 2:00:00"),
        IntervalKey::parse("-1 days -02:00:00")
    );
}

#[test]
fn verbose_and_standard_intervals_that_the_server_never_writes_have_no_key() {
    for bad in [
        "@",
        "@ ago",
        "@ 1",
        "@ 1 year 2",
        "@ 0 ago",
        "@ 1 day 1 year",
        "@ 1 day 2 days",
        "@ 1.5 days",
        "@ 1 sec 1 min",
        "@ 1 sec ago ago",
        "@ 1 lightyear",
        "@ 1-2",
        "1 day ago",
        "5 secs",
        "1-12",
        "1-",
        "1-2-3",
        "--1-2",
        "+1-2",
        "1-2 3",
        "3 -4:05:06",
        "-3 +4:05:06",
        "+1-2 3 +4:05:06",
        "+1-2 +3 +4:05:06 +1",
        "+1-2 +3",
        "-0",
        "Infinity",
        "- infinity",
    ] {
        assert!(IntervalKey::parse(bad).is_none(), "{bad}");
    }
}
