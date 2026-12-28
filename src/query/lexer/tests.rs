use super::*;

fn pieces(sql: &str) -> Vec<&str> {
    lexemes(sql)
        .filter(|l| l.kind != Kind::Space)
        .map(|l| &sql[l.start..l.end])
        .collect()
}

#[test]
fn what_the_server_reads_as_one_piece_is_one_piece() {
    for sql in [
        "0x1F",
        "0o17",
        "0b101",
        "1_000.5",
        ".5e-1",
        "5.",
        "1abc",
        "1a$b",
        "N'x'",
        "U&'d\\0061t'",
        "U&\"d\"",
        "B'1' \n '0'",
        "'a' -- c\n 'b'",
        "E'x'\n'\\';'",
        "$$ ; $$",
        "x$$",
        "$12",
        "@-@",
        "!~~*",
        ":name",
        "->>",
        "::",
        "é\u{a0}",
    ] {
        assert_eq!(pieces(sql), [sql], "{sql:?}");
    }
}

#[test]
fn operators_stop_where_the_server_stops_them() {
    assert_eq!(pieces("2*-3"), ["2", "*", "-", "3"]);
    assert_eq!(pieces("1+--c"), ["1", "+", "--c"]);
    assert_eq!(pieces("1=/**/2"), ["1", "=", "/**/", "2"]);
    assert_eq!(pieces("@-1"), ["@-", "1"]);
    assert_eq!(pieces("1e-5$$a$$"), ["1e-5", "$$a$$"]);
    assert_eq!(pieces("1..5"), ["1", "..", "5"]);
}
