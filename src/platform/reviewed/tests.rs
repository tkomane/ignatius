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

const ORIGINAL: &[u8] = b"SELECT 1;\r\n";
const PROPOSED: &[u8] = b"SELECT 2;\n";
const COMPETING: &[u8] = b"SELECT 3;\r\n";

struct WriteFixture {
    _directory: tempfile::TempDir,
    path: PathBuf,
    staged: PathBuf,
    hold: PathBuf,
}

impl WriteFixture {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("query.sql");
        let staged = directory.path().join("staged");
        let hold = directory.path().join("staged.previous");
        fs::write(&path, ORIGINAL).unwrap();
        fs::write(&staged, PROPOSED).unwrap();
        Self {
            _directory: directory,
            path,
            staged,
            hold,
        }
    }

    fn publish(
        &self,
        move_exclusively: impl FnMut(&Path, &Path) -> io::Result<()>,
    ) -> Result<ReviewedWrite, Diagnostic> {
        publish_reviewed(
            &self.path,
            &self.staged,
            FileVersion::from_bytes(ORIGINAL),
            move_exclusively,
        )
    }
}

#[test]
fn a_file_changed_between_check_and_hold_is_restored() {
    let fixture = WriteFixture::new();
    let result = fixture
        .publish(|from, to| {
            if to == fixture.hold {
                fs::write(from, COMPETING)?;
            }
            rename_noreplace(from, to)
        })
        .unwrap();
    assert_eq!(result, ReviewedWrite::Changed);
    assert_eq!(fs::read(&fixture.path).unwrap(), COMPETING);
    assert!(!fixture.hold.exists());
}

#[test]
fn a_competing_destination_after_hold_preserves_both_files() {
    let fixture = WriteFixture::new();
    let error = fixture
        .publish(|from, to| {
            if from == fixture.staged {
                super::super::write_new_atomic(to, COMPETING)?;
            }
            rename_noreplace(from, to)
        })
        .unwrap_err();
    for (label, path) in [("Destination", &fixture.path), ("Recovery", &fixture.hold)] {
        assert!(
            error
                .technical
                .iter()
                .any(|field| field.label == label && field.value == path.display().to_string())
        );
    }
    assert_eq!(fs::read(&fixture.path).unwrap(), COMPETING);
    assert_eq!(fs::read(&fixture.hold).unwrap(), ORIGINAL);
}

#[test]
fn a_failed_publication_restores_the_original_file() {
    let fixture = WriteFixture::new();
    let error = fixture
        .publish(|from, to| {
            if from == fixture.staged {
                return Err(io::Error::other("injected publication failure"));
            }
            rename_noreplace(from, to)
        })
        .unwrap_err();
    assert!(error.headline.contains("Could not publish"));
    assert_eq!(fs::read(&fixture.path).unwrap(), ORIGINAL);
    assert!(!fixture.hold.exists());
}

#[test]
fn a_preexisting_hold_survives_a_new_save() {
    let fixture = WriteFixture::new();
    fs::write(&fixture.hold, COMPETING).unwrap();
    assert!(fixture.publish(rename_noreplace).is_err());
    assert_eq!(fs::read(&fixture.path).unwrap(), ORIGINAL);
    assert_eq!(fs::read(&fixture.hold).unwrap(), COMPETING);
}

#[test]
fn a_changed_hold_after_publication_is_reported_and_preserved() {
    let fixture = WriteFixture::new();
    let result = fixture
        .publish(|from, to| {
            rename_noreplace(from, to)?;
            if from == fixture.staged {
                fs::write(&fixture.hold, COMPETING)?;
            }
            Ok(())
        })
        .unwrap();
    assert_eq!(
        result,
        ReviewedWrite::Written {
            recovery: Some(fixture.hold.clone())
        }
    );
    assert_eq!(fs::read(&fixture.path).unwrap(), PROPOSED);
    assert_eq!(fs::read(&fixture.hold).unwrap(), COMPETING);
}

#[test]
fn reviewed_writes_clean_their_siblings_on_success_or_stale_input() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("query.sql");
    fs::write(&path, ORIGINAL).unwrap();
    for (old, new) in [(ORIGINAL, PROPOSED), (PROPOSED, COMPETING)] {
        assert_eq!(
            write_reviewed(&path, new, FileVersion::from_bytes(old)).unwrap(),
            ReviewedWrite::Written { recovery: None }
        );
        assert_eq!(fs::read(&path).unwrap(), new);
    }
    assert_eq!(
        write_reviewed(&path, PROPOSED, FileVersion::from_bytes(ORIGINAL)).unwrap(),
        ReviewedWrite::Changed
    );
    assert_eq!(fs::read(&path).unwrap(), COMPETING);
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[cfg(windows)]
#[test]
fn reviewed_write_refuses_to_replace_a_read_only_destination() {
    use std::os::windows::fs::MetadataExt;

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("query.sql");
    fs::write(&path, ORIGINAL).unwrap();
    let original_permissions = fs::metadata(&path).unwrap().permissions();
    let mut readonly = original_permissions.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&path, readonly).unwrap();
    let attributes = fs::metadata(&path).unwrap().file_attributes();

    let result = write_reviewed(&path, PROPOSED, FileVersion::from_bytes(ORIGINAL));
    let retained_attributes = fs::metadata(&path).unwrap().file_attributes();
    fs::set_permissions(&path, original_permissions).unwrap();

    let error = result.unwrap_err();
    assert!(error.headline.contains("read-only saved query"));
    assert_eq!(retained_attributes, attributes);
    assert_eq!(fs::read(&path).unwrap(), ORIGINAL);
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 1);
}

#[cfg(all(windows, target_pointer_width = "64"))]
#[test]
fn reviewed_write_restores_a_file_that_becomes_read_only_at_the_hold() {
    let fixture = WriteFixture::new();
    let permissions = fs::metadata(&fixture.path).unwrap().permissions();
    let mut readonly = permissions.clone();
    readonly.set_readonly(true);
    let error = fixture
        .publish(|from, to| {
            rename_noreplace(from, to)?;
            if to == fixture.hold {
                fs::set_permissions(to, readonly.clone())?;
            }
            Ok(())
        })
        .unwrap_err();
    let retained_permissions = fs::metadata(&fixture.path).unwrap().permissions();
    fs::set_permissions(&fixture.path, permissions).unwrap();

    assert!(error.headline.contains("read-only saved query"));
    assert!(retained_permissions.readonly());
    assert_eq!(fs::read(&fixture.path).unwrap(), ORIGINAL);
    assert_eq!(fs::read(&fixture.staged).unwrap(), PROPOSED);
    assert!(!fixture.hold.exists());
}
