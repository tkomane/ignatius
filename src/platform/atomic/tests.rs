use super::*;

#[test]
fn an_existing_temporary_is_never_reopened_or_truncated() {
    let root = tempfile::tempdir().expect("temporary root");
    let temporary = root.path().join("reserved");
    fs::write(&temporary, b"earlier operation").expect("existing temporary");
    assert_eq!(
        create_private_file(&temporary)
            .expect_err("exclusive creation")
            .kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(&temporary).unwrap(), b"earlier operation");
}

#[test]
fn an_existing_regular_file_can_be_opened_for_writing_without_truncation() {
    let root = tempfile::tempdir().expect("temporary root");
    let path = root.path().join("state");
    fs::write(&path, b"existing bytes").expect("existing file");
    let mut file = open_writable_regular_file(&path).expect("open existing writable file");
    assert_eq!(file.metadata().expect("file metadata").len(), 14);
    file.write_all(b"replaced")
        .expect("write through the handle");
    drop(file);
    assert_eq!(fs::read(&path).expect("read file"), b"replaced bytes");
    assert!(open_writable_regular_file(root.path()).is_err());
}

#[cfg(unix)]
#[test]
fn opening_an_existing_writable_file_refuses_symlinks() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().expect("temporary root");
    let path = root.path().join("state");
    let link = root.path().join("link");
    fs::write(&path, b"original").expect("link target");
    symlink(&path, &link).expect("link leaf");
    assert!(open_writable_regular_file(&link).is_err());
    assert_eq!(fs::read(&path).expect("original bytes"), b"original");
}

#[cfg(unix)]
#[test]
fn even_a_dangling_temporary_symlink_is_not_followed() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().expect("temporary root");
    let outside = root.path().join("not-created");
    let temporary = root.path().join("reserved");
    symlink(&outside, &temporary).expect("dangling temporary");
    assert_eq!(
        create_private_file(&temporary)
            .expect_err("exclusive creation")
            .kind(),
        io::ErrorKind::AlreadyExists
    );
    assert!(!outside.exists());
    assert!(fs::symlink_metadata(temporary).unwrap().is_symlink());
}

#[cfg(unix)]
#[test]
fn a_temporary_is_private_before_any_content_is_written() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().expect("temporary root");
    let temporary = root.path().join("private");
    let file = create_private_file(&temporary).expect("exclusive temporary");
    assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
}

#[test]
fn replacement_keeps_old_bytes_until_the_new_file_is_ready() {
    let root = tempfile::tempdir().expect("temporary root");
    let path = root.path().join("state");
    fs::write(&path, b"old").expect("old state");
    write_atomic(&path, b"new").expect("replace");
    assert_eq!(fs::read(&path).expect("new state"), b"new");
    assert_eq!(fs::read_dir(root.path()).expect("list").count(), 1);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}

#[test]
fn failed_rename_preserves_the_destination_and_removes_only_its_own_temporary() {
    let root = tempfile::tempdir().expect("temporary root");
    let destination = root.path().join("occupied");
    fs::create_dir(&destination).expect("destination directory");
    fs::write(destination.join("keep"), b"original").expect("existing contents");
    let unrelated = root.path().join(".occupied.tmp.old");
    fs::write(&unrelated, b"interrupted earlier operation").expect("unrelated temporary");
    assert!(write_atomic(&destination, b"replacement").is_err());
    assert_eq!(fs::read(destination.join("keep")).unwrap(), b"original");
    assert_eq!(
        fs::read(&unrelated).unwrap(),
        b"interrupted earlier operation"
    );
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
}

#[test]
fn missing_parent_is_a_failure_without_creating_a_destination() {
    let root = tempfile::tempdir().expect("temporary root");
    let path = root.path().join("missing/state");
    assert!(write_atomic(&path, b"state").is_err());
    assert!(!path.exists());
}

#[cfg(all(windows, target_pointer_width = "64"))]
#[test]
fn exclusive_moves_keep_read_only_source_attributes_and_competing_bytes() {
    use std::os::windows::fs::MetadataExt;

    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("original");
    let occupied = root.path().join("occupied");
    let vacant = root.path().join("vacant");
    fs::write(&source, b"original bytes").unwrap();
    fs::write(&occupied, b"competing bytes").unwrap();
    let original_permissions = fs::metadata(&source).unwrap().permissions();
    let mut readonly = original_permissions.clone();
    readonly.set_readonly(true);
    fs::set_permissions(&source, readonly).unwrap();
    let source_attributes = fs::metadata(&source).unwrap().file_attributes();
    let occupied_attributes = fs::metadata(&occupied).unwrap().file_attributes();

    assert!(rename_noreplace(&source, &occupied).is_err());
    assert_eq!(fs::read(&source).unwrap(), b"original bytes");
    assert_eq!(
        fs::metadata(&source).unwrap().file_attributes(),
        source_attributes
    );
    assert_eq!(fs::read(&occupied).unwrap(), b"competing bytes");
    assert_eq!(
        fs::metadata(&occupied).unwrap().file_attributes(),
        occupied_attributes
    );

    rename_noreplace(&source, &vacant).unwrap();
    assert!(!source.exists());
    assert_eq!(fs::read(&vacant).unwrap(), b"original bytes");
    let moved_attributes = fs::metadata(&vacant).unwrap().file_attributes();
    fs::set_permissions(&vacant, original_permissions).unwrap();
    assert_eq!(moved_attributes, source_attributes);
}

#[cfg(windows)]
#[test]
fn exclusive_moves_reject_nul_in_either_path_before_touching_files() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("original");
    let destination = root.path().join("vacant");
    fs::write(&source, b"original bytes").unwrap();
    let with_nul = |path: &Path| {
        let mut invalid = path.as_os_str().to_owned();
        invalid.push("\0truncated");
        invalid
    };
    let invalid_source = with_nul(&source);
    let invalid_destination = with_nul(&destination);

    for (from, to) in [
        (Path::new(&invalid_source), destination.as_path()),
        (source.as_path(), Path::new(&invalid_destination)),
    ] {
        assert_eq!(
            rename_noreplace(from, to).unwrap_err().kind(),
            io::ErrorKind::InvalidInput,
        );
        assert_eq!(fs::read(&source).unwrap(), b"original bytes");
        assert!(!destination.exists());
    }
}
