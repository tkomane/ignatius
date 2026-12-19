use super::*;

#[test]
fn validate_savepoint_name_accepts_trimmed_identifiers_and_unicode_within_63_bytes() {
    assert_eq!(validate_savepoint_name("  sp_1 ").unwrap(), "sp_1");
    assert_eq!(validate_savepoint_name("a\"b").unwrap(), "a\"b");
    let exact_63 = "a".repeat(MAX_SAVEPOINT_NAME_BYTES);
    assert_eq!(validate_savepoint_name(&exact_63).unwrap().len(), 63);
    let unicode_62 = "é".repeat(31);
    assert_eq!(validate_savepoint_name(&unicode_62).unwrap(), unicode_62);
}

#[test]
fn validate_savepoint_name_rejects_empty_nul_control_and_overlong_inputs() {
    assert!(validate_savepoint_name("").is_err());
    assert!(validate_savepoint_name("   \t ").is_err());
    assert!(validate_savepoint_name("sp\0name").is_err());
    assert!(validate_savepoint_name("sp\nname").is_err());
    assert!(validate_savepoint_name("sp\tname").is_err());
    let over_63 = "a".repeat(MAX_SAVEPOINT_NAME_BYTES + 1);
    assert!(validate_savepoint_name(&over_63).is_err());
    let multibyte_over_63 = "é".repeat(32);
    assert_eq!(multibyte_over_63.len(), 64);
    assert!(validate_savepoint_name(&multibyte_over_63).is_err());
}

#[test]
fn build_tx_sql_emits_exact_postgresql_statements_and_quotes_identifiers() {
    assert_eq!(build_tx_sql(&TxOperation::Begin).unwrap(), "BEGIN");
    assert_eq!(build_tx_sql(&TxOperation::Commit).unwrap(), "COMMIT");
    assert_eq!(build_tx_sql(&TxOperation::Rollback).unwrap(), "ROLLBACK");
    assert_eq!(
        build_tx_sql(&TxOperation::CreateSavepoint("sp1".to_owned())).unwrap(),
        r#"SAVEPOINT "sp1""#
    );
    assert_eq!(
        build_tx_sql(&TxOperation::RollbackToSavepoint(
            "a\"b; DROP TABLE x".to_owned()
        ))
        .unwrap(),
        r#"ROLLBACK TO SAVEPOINT "a""b; DROP TABLE x""#
    );
    assert_eq!(
        build_tx_sql(&TxOperation::ReleaseSavepoint("before_edit".to_owned())).unwrap(),
        r#"RELEASE SAVEPOINT "before_edit""#
    );
    assert_eq!(
        build_tx_sql(&TxOperation::BeginWithIsolation(
            IsolationLevel::ReadCommitted
        ))
        .unwrap(),
        "BEGIN ISOLATION LEVEL READ COMMITTED"
    );
    assert_eq!(
        build_tx_sql(&TxOperation::BeginWithIsolation(
            IsolationLevel::RepeatableRead
        ))
        .unwrap(),
        "BEGIN ISOLATION LEVEL REPEATABLE READ"
    );
    assert_eq!(
        build_tx_sql(&TxOperation::BeginWithIsolation(
            IsolationLevel::Serializable
        ))
        .unwrap(),
        "BEGIN ISOLATION LEVEL SERIALIZABLE"
    );
}

#[test]
fn isolation_level_parsing_badges_and_session_sql_match_postgresql() {
    assert_eq!(
        IsolationLevel::from_pg_setting("read committed"),
        Some(IsolationLevel::ReadCommitted)
    );
    assert_eq!(
        IsolationLevel::from_pg_setting("  REPEATABLE READ\n"),
        Some(IsolationLevel::RepeatableRead)
    );
    assert_eq!(
        IsolationLevel::from_pg_setting("Serializable"),
        Some(IsolationLevel::Serializable)
    );
    assert_eq!(IsolationLevel::from_pg_setting("read uncommitted"), None);
    assert_eq!(IsolationLevel::from_pg_setting(""), None);

    assert!(!IsolationLevel::ReadCommitted.is_elevated());
    assert!(IsolationLevel::RepeatableRead.is_elevated());
    assert!(IsolationLevel::Serializable.is_elevated());
    assert_eq!(IsolationLevel::ReadCommitted.badge(), "RC");
    assert_eq!(IsolationLevel::RepeatableRead.badge(), "RR");
    assert_eq!(IsolationLevel::Serializable.badge(), "SER");

    assert_eq!(
        format_set_session_isolation_sql(IsolationLevel::Serializable),
        "SET SESSION CHARACTERISTICS AS TRANSACTION ISOLATION LEVEL SERIALIZABLE"
    );
}
