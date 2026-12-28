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
