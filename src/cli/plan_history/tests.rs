use super::*;

#[test]
fn validate_sql_enforces_single_statement_under_legacy_string_reading() {
    for hidden in [
        r"SELECT '\''; SELECT 1; --'",
        r"SELECT '\''; DELETE FROM t; --'",
    ] {
        let refused = validate_sql(hidden)
            .expect_err(&format!("two statements with the setting off: {hidden}"));
        assert_eq!(refused.kind, DiagnosticKind::Usage);
        assert!(
            refused
                .headline
                .contains("standard_conforming_strings is off"),
            "{hidden}: {}",
            refused.headline
        );
    }

    assert!(validate_sql(r"SELECT 'C:\temp\'").is_ok());
    assert!(validate_sql("WITH cte AS (SELECT 1) SELECT * FROM cte").is_ok());
    assert!(validate_sql("TABLE orders").is_ok());
    assert!(validate_sql("VALUES (1)").is_ok());

    for invalid in ["SELECT 1; SELECT 2", "DELETE FROM orders", ""] {
        let refused = validate_sql(invalid).expect_err(&format!("must refuse {invalid:?}"));
        assert_eq!(refused.kind, DiagnosticKind::Usage);
    }
}
