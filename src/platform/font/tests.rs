use super::*;
use sha2::{Digest, Sha256};

#[test]
fn bundled_symbols_font_has_valid_sfnt_header_and_expected_digest() {
    assert!(SYMBOLS_FONT_BYTES.len() > 1_000_000);
    // TrueType sfnt version 0x00010000
    assert_eq!(&SYMBOLS_FONT_BYTES[..4], &[0x00, 0x01, 0x00, 0x00]);
    let digest: String = Sha256::digest(SYMBOLS_FONT_BYTES)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(
        digest,
        "fe471e538392f51910faab985fa8e192a39dd3426125edd15b71b3680df0e749"
    );
}

#[test]
fn offline_install_is_atomic_and_idempotent() {
    let dir = tempfile::tempdir().expect("tempdir");
    assert!(detected_symbols_font_in(dir.path()).is_none());

    let first = install_symbols_font_in(dir.path(), false).expect("first install");
    assert!(matches!(first, FontInstallOutcome::Installed { .. }));
    assert!(first.path().exists());
    assert_eq!(
        detected_symbols_font_in(dir.path()),
        Some(first.path().to_path_buf())
    );

    let second = install_symbols_font_in(dir.path(), false).expect("second install");
    assert!(matches!(
        second,
        FontInstallOutcome::AlreadyInstalled { .. }
    ));
    assert_eq!(second.path(), first.path());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(first.path()).unwrap().permissions().mode() & 0o777,
            0o644
        );
    }
}

#[test]
fn offline_install_preserves_different_and_nonregular_entries() {
    let root = tempfile::tempdir().unwrap();
    let target = root.path().join(SYMBOLS_FONT_FILENAME);
    // Equal length exercises byte comparison as well as the size check.
    let different = vec![b'X'; SYMBOLS_FONT_LEN];
    fs::write(&target, &different).unwrap();
    let error = install_symbols_font_in(root.path(), false).expect_err("occupied regular file");
    assert!(error.headline.contains("different font"));
    assert_eq!(fs::read(&target).unwrap(), different);
    let file = fs::OpenOptions::new().write(true).open(&target).unwrap();
    let oversize = SYMBOLS_FONT_LEN as u64 * 2;
    file.set_len(oversize).unwrap();
    drop(file);
    assert!(install_symbols_font_in(root.path(), false).is_err());
    assert_eq!(fs::metadata(&target).unwrap().len(), oversize);

    fs::remove_file(&target).unwrap();
    fs::create_dir(&target).unwrap();
    let previous = target.join("keep");
    fs::write(&previous, b"present").unwrap();
    let error = install_symbols_font_in(root.path(), false).expect_err("occupied directory");
    assert!(error.headline.contains("non-regular"));
    assert_eq!(fs::read(previous).unwrap(), b"present");
}

#[test]
fn simultaneous_installers_publish_one_complete_font() {
    let root = tempfile::tempdir().unwrap();
    let barrier = std::sync::Barrier::new(2);
    let results = std::thread::scope(|scope| {
        let install = || {
            barrier.wait();
            install_symbols_font_in(root.path(), false).expect("either publisher or matching peer")
        };
        let other = scope.spawn(install);
        [install(), other.join().unwrap()]
    });
    assert_eq!(
        results
            .iter()
            .filter(|result| matches!(result, FontInstallOutcome::Installed { .. }))
            .count(),
        1
    );
    assert_eq!(fs::read(results[0].path()).unwrap(), SYMBOLS_FONT_BYTES);
    assert_eq!(root.path().read_dir().unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn offline_install_refuses_symlink_directory_and_destination() {
    use std::os::unix::fs::symlink;

    let root = tempfile::tempdir().expect("tempdir");
    let real_dir = root.path().join("real");
    fs::create_dir_all(&real_dir).expect("create real dir");
    let link_dir = root.path().join("link-dir");
    symlink(&real_dir, &link_dir).expect("symlink dir");

    let err = install_symbols_font_in(&link_dir, false).expect_err("must refuse symlink dir");
    assert!(err.headline.contains("symlink"));

    let link_file = real_dir.join(SYMBOLS_FONT_FILENAME);
    let decoy = root.path().join("decoy.ttf");
    fs::write(&decoy, b"decoy").expect("write decoy");
    symlink(&decoy, &link_file).expect("symlink file");

    let err = install_symbols_font_in(&real_dir, false).expect_err("must refuse symlink target");
    assert!(err.headline.contains("symlink"));
    assert_eq!(fs::read(&decoy).expect("read decoy"), b"decoy");
}
