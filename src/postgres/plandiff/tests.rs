use super::*;

#[test]
fn one_statement_means_one_with_the_string_setting_off_too() {
    let refused = validate_single_statement(r"SELECT '\''; DELETE FROM t; --'")
        .expect_err("two statements with the setting off");
    assert!(
        refused
            .headline
            .contains("standard_conforming_strings is off"),
        "{}",
        refused.headline
    );
    assert!(validate_single_statement(r"SELECT 'C:\temp\'").is_ok());
}
