use super::*;
use std::fs;

const ATTEMPTED: &str = "removing a fixture";
const REOPEN: &str = "reopen the fixture library";

#[test]
fn a_different_version_is_left_at_the_source() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("query.sql");
    let recovery = directory.path().join("query.sql.removed");
    let original = b"SELECT 1;\r\n";
    let replacement = b"SELECT 2;\r\n";
    fs::write(&source, replacement).unwrap();

    assert_eq!(
        move_reviewed_file(
            &source,
            recovery.clone(),
            FileVersion::from_bytes(original),
            ATTEMPTED,
            REOPEN,
        )
        .unwrap(),
        ReviewedRemoval::Changed,
    );
    assert_eq!(fs::read(&source).unwrap(), replacement);
    assert!(!recovery.exists());
}

#[test]
fn an_unverified_recovery_is_restored_to_the_vacant_source() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("query.sql");
    let recovery = directory.path().join("query.sql.removed");
    let late_replacement = b"SELECT 2;\r\n";
    fs::write(&recovery, late_replacement).unwrap();
    let failure = verify_recovery(
        &source,
        &recovery,
        FileVersion::from_bytes(b"SELECT 1;\r\n"),
        ATTEMPTED,
        REOPEN,
    )
    .unwrap_err();
    assert!(failure.headline.contains("original name was restored"));
    assert_eq!(fs::read(&source).unwrap(), late_replacement);
    assert!(!recovery.exists());
}

#[test]
fn an_unverified_recovery_never_replaces_a_concurrent_source() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("query.sql");
    let recovery = directory.path().join("query.sql.removed");
    fs::write(&source, b"SELECT 3;\r\n").unwrap();
    fs::write(&recovery, b"SELECT 2;\r\n").unwrap();
    let failure = verify_recovery(
        &source,
        &recovery,
        FileVersion::from_bytes(b"SELECT 1;\r\n"),
        ATTEMPTED,
        REOPEN,
    )
    .unwrap_err();
    assert!(failure.headline.contains("Check both file paths"));
    assert!(
        failure
            .technical
            .iter()
            .any(|field| field.label == "Source" && field.value == source.display().to_string())
    );
    assert!(failure.technical.iter().any(|field| field.label == "Recovery"
        && field.value == recovery.display().to_string()));
    assert_eq!(fs::read(&source).unwrap(), b"SELECT 3;\r\n");
    assert_eq!(fs::read(&recovery).unwrap(), b"SELECT 2;\r\n");
}
