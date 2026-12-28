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
