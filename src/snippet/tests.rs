use super::*;

#[test]
fn default_library_loads_all_curated_builtins() {
    let lib = SnippetLibrary::new();
    assert_eq!(lib.total_count(), 8);
    assert_eq!(lib.category_filter, SnippetCategory::All);
    assert_eq!(lib.filtered_snippets().len(), 8);

    let selected = lib.selected_snippet().expect("selected snippet");
    assert_eq!(selected.id, "cache-hit-ratio");
    assert!(selected.is_builtin);
}

#[test]
fn category_filtering_and_cycling() {
    let mut lib = SnippetLibrary::new();

    // Cycle to Admin
    lib.cycle_category();
    assert_eq!(lib.category_filter, SnippetCategory::Admin);
    let admin_snippets = lib.filtered_snippets();
    assert!(!admin_snippets.is_empty());
    assert!(
        admin_snippets
            .iter()
            .all(|s| s.category == SnippetCategory::Admin)
    );

    // Cycle to Performance
    lib.cycle_category();
    assert_eq!(lib.category_filter, SnippetCategory::Performance);
    let perf_snippets = lib.filtered_snippets();
    assert!(!perf_snippets.is_empty());
    assert!(
        perf_snippets
            .iter()
            .all(|s| s.category == SnippetCategory::Performance)
    );

    // Cycle to Patterns
    lib.cycle_category();
    assert_eq!(lib.category_filter, SnippetCategory::Patterns);
    let pattern_snippets = lib.filtered_snippets();
    assert!(!pattern_snippets.is_empty());
    assert!(
        pattern_snippets
            .iter()
            .all(|s| s.category == SnippetCategory::Patterns)
    );

    // Cycle to User
    lib.cycle_category();
    assert_eq!(lib.category_filter, SnippetCategory::User);
    assert!(lib.filtered_snippets().is_empty());

    // Cycle back to All
    lib.cycle_category();
    assert_eq!(lib.category_filter, SnippetCategory::All);
    assert_eq!(lib.filtered_snippets().len(), 8);
}

#[test]
fn text_search_filtering() {
    let mut lib = SnippetLibrary::new();

    lib.filter_query = "bloat".to_string();
    let matches = lib.filtered_snippets();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].id, "index-bloat");

    lib.filter_query = "nonexistent_query_xyz".to_string();
    assert!(lib.filtered_snippets().is_empty());
    assert_eq!(lib.selected_snippet(), None);
}

#[test]
fn selection_navigation_clamps_correctly() {
    let mut lib = SnippetLibrary::new();
    assert_eq!(lib.selected_idx, 0);

    lib.move_selection(1);
    assert_eq!(lib.selected_idx, 1);

    lib.move_selection(100);
    assert_eq!(lib.selected_idx, 7);

    lib.move_selection(-100);
    assert_eq!(lib.selected_idx, 0);
}

#[test]
fn name_validation_guards_boundaries() {
    assert!(SnippetLibrary::validate_name("").is_err());
    assert!(SnippetLibrary::validate_name("   ").is_err());
    assert!(SnippetLibrary::validate_name("foo/bar").is_err());
    assert!(SnippetLibrary::validate_name("foo\\bar").is_err());
    assert!(SnippetLibrary::validate_name("../secret").is_err());
    assert!(SnippetLibrary::validate_name("valid-name_123").is_ok());
}

#[test]
fn user_snippet_creation_and_disk_roundtrip() {
    let mut lib = SnippetLibrary::new();
    let temp_dir = tempfile::tempdir().expect("tempdir");

    let snippet = lib
        .add_user_snippet(
            "monthly-revenue",
            "Monthly Revenue Report",
            "Aggregates total customer revenue by calendar month.",
            SnippetCategory::User,
            "SELECT date_trunc('month', created_at) AS m, sum(total) FROM orders GROUP BY 1;",
            Some(temp_dir.path()),
            false,
        )
        .expect("add snippet");

    assert_eq!(snippet.id, "monthly-revenue");
    assert_eq!(snippet.category, SnippetCategory::User);
    assert!(!snippet.is_builtin);
    assert!(snippet.path.is_some());

    // Create a fresh library and load from directory
    let mut lib2 = SnippetLibrary::new();
    lib2.load_user_directory(temp_dir.path());

    assert_eq!(lib2.total_count(), 9);
    let loaded = lib2
        .snippets
        .iter()
        .find(|s| s.id == "monthly-revenue")
        .expect("found loaded snippet");
    assert_eq!(loaded.title, "Monthly Revenue Report");
    assert_eq!(
        loaded.description,
        "Aggregates total customer revenue by calendar month."
    );
    assert_eq!(loaded.category, SnippetCategory::User);
    assert!(loaded.sql.contains("sum(total)"));
}

#[test]
fn relisting_a_capture_preserves_its_entire_sql_suffix() {
    let directory = tempfile::tempdir().expect("private snippets directory");
    let sql = concat!(
        "  SELECT $payload$\r\n",
        "-- Title: literal title\r\n",
        "-- Description: literal description\r\n",
        "-- Category: literal category\r\n",
        "$payload$ AS text;\r\n\r\n"
    );
    let captured = capture_editor(directory.path(), sql).expect("capture exact SQL");
    let legacy_bytes = b"-- Title: Older note\n\nSELECT 1;\n";
    fs::write(directory.path().join("manual.sql"), legacy_bytes)
        .expect("write a legacy partial header");

    let mut library = SnippetLibrary::new();
    library.load_user_directory(directory.path());
    let loaded = library
        .snippets
        .iter()
        .find(|snippet| snippet.id == captured.id);
    assert_eq!(loaded, Some(&captured));
    assert_eq!(loaded.unwrap().version, captured.version);
    let manual = library
        .snippets
        .iter()
        .find(|snippet| snippet.id == "manual")
        .unwrap();
    assert_eq!(manual.title, "Older note");
    assert_eq!(manual.sql, "SELECT 1;");
    assert_eq!(manual.version, Some(FileVersion::from_bytes(legacy_bytes)));
}

#[test]
fn editor_capture_uses_a_gap_and_leaves_existing_and_recoverable_snippets_alone() {
    let directory = tempfile::tempdir().expect("private snippets directory");
    let first = directory.path().join("user-snippet-1.sql");
    let third = directory.path().join("user-snippet-3.sql");
    fs::write(&first, "SELECT 1;").unwrap();
    fs::write(&third, "SELECT 3;").unwrap();

    let sql = "  SELECT 2;\r\n";
    let captured = capture_editor(directory.path(), sql).expect("capture into the gap");
    assert_eq!(captured.id, "user-snippet-2");
    assert_eq!(captured.category, SnippetCategory::User);
    assert_eq!(captured.sql, sql);
    let captured_path = captured.path.unwrap();
    let bytes = fs::read(&captured_path).unwrap();
    assert!(bytes.ends_with(sql.as_bytes()));

    let removed = directory.path().join("user-snippet-2.sql.removed");
    assert_eq!(
        remove_reviewed(
            directory.path(),
            &captured.id,
            &captured_path,
            captured.version.expect("captured version"),
        )
        .unwrap(),
        ReviewedRemoval::Moved(removed.clone()),
    );
    let next = capture_editor(directory.path(), "SELECT 4;").expect("leave the recovery name free");
    assert_eq!(next.id, "user-snippet-4");
    assert_eq!(fs::read_to_string(first).unwrap(), "SELECT 1;");
    assert_eq!(fs::read_to_string(third).unwrap(), "SELECT 3;");
    assert_eq!(fs::read(&removed).unwrap(), bytes);
    assert!(!captured_path.exists());
    crate::platform::rename_noreplace(&removed, &captured_path).expect("restore original name");
    assert_eq!(fs::read(captured_path).unwrap(), bytes);
}

#[test]
fn reviewed_removal_requires_an_exact_path_and_preserves_a_recovery_collision() {
    let directory = tempfile::tempdir().expect("private snippets directory");
    let source = directory.path().join("report.sql");
    let different = directory.path().join("different.sql");
    let previous = directory.path().join("report.sql.removed");
    fs::write(&source, "SELECT 1;").unwrap();
    fs::write(&different, "SELECT 2;").unwrap();
    fs::write(&previous, "SELECT 3;").unwrap();

    let source_version = FileVersion::from_bytes(&fs::read(&source).unwrap());
    assert!(remove_reviewed(directory.path(), "report", &different, source_version,).is_err());
    assert!(remove_reviewed(directory.path(), "../report", &source, source_version,).is_err());
    let failure = remove_reviewed(directory.path(), "report", &source, source_version)
        .expect_err("collision");
    assert!(failure.headline.contains("recovery entry already exists"));
    assert_eq!(fs::read_to_string(source).unwrap(), "SELECT 1;");
    assert_eq!(fs::read_to_string(different).unwrap(), "SELECT 2;");
    assert_eq!(fs::read_to_string(previous).unwrap(), "SELECT 3;");
}

#[test]
fn reviewed_removal_refuses_a_replaced_file() {
    let directory = tempfile::tempdir().expect("private snippets directory");
    let captured = capture_editor(directory.path(), "SELECT 1;\r\n").expect("capture");
    let path = captured.path.clone().expect("path");
    let version = captured.version.expect("version");
    let mut replacement = fs::read(&path).expect("read reviewed file");
    let digit = replacement
        .iter()
        .position(|byte| *byte == b'1')
        .expect("original marker");
    replacement[digit] = b'2';
    fs::write(&path, &replacement).expect("replace reviewed file");

    assert_eq!(
        remove_reviewed(directory.path(), &captured.id, &path, version).unwrap(),
        ReviewedRemoval::Changed,
    );
    assert_eq!(fs::read(&path).unwrap(), replacement);
    assert!(!path.with_extension("sql.removed").exists());
}

#[test]
fn capture_reports_a_directory_failure_without_touching_its_contents() {
    let directory = tempfile::tempdir().expect("private fixture root");
    let file = directory.path().join("snippets");
    fs::write(&file, "preserve this").unwrap();
    let failure = capture_editor(&file, "SELECT 1;").expect_err("directory must be usable");
    assert_eq!(failure.kind, DiagnosticKind::Usage);
    assert_eq!(fs::read_to_string(file).unwrap(), "preserve this");
}

#[cfg(unix)]
#[test]
fn capture_listing_and_removal_do_not_follow_linked_snippets() {
    use std::os::unix::fs::symlink;

    let root = tempfile::tempdir().expect("private fixture root");
    let directory = root.path().join("snippets");
    fs::create_dir(&directory).unwrap();
    let outside_directory = root.path().join("outside");
    fs::create_dir(&outside_directory).unwrap();
    let outside = outside_directory.join("kept.sql");
    fs::write(&outside, "SELECT 'keep';").unwrap();
    let linked_snippet = directory.join("user-snippet-1.sql");
    symlink(&outside, &linked_snippet).unwrap();

    let captured = capture_editor(&directory, "SELECT 2;").expect("skip the occupied name");
    assert_eq!(captured.id, "user-snippet-2");
    fs::create_dir(directory.join("non-regular.sql")).unwrap();
    let mut library = SnippetLibrary::new();
    library.load_user_directory(&directory);
    assert_eq!(
        library
            .snippets
            .iter()
            .filter(|snippet| !snippet.is_builtin)
            .collect::<Vec<_>>(),
        vec![&captured]
    );
    assert!(
        remove_reviewed(
            &directory,
            "user-snippet-1",
            &linked_snippet,
            FileVersion::from_bytes(b"SELECT 2;"),
        )
        .is_err()
    );
    assert!(linked_snippet.symlink_metadata().unwrap().is_symlink());

    let linked_directory = root.path().join("linked-snippets");
    symlink(&outside_directory, &linked_directory).unwrap();
    library.load_user_directory(&linked_directory);
    assert!(library.snippets.iter().all(|snippet| snippet.id != "kept"));
    assert!(capture_editor(&linked_directory, "SELECT 2;").is_err());
    assert!(capture_editor(&linked_directory.join("."), "SELECT 2;").is_err());
    assert!(
        remove_reviewed(
            &linked_directory,
            "kept",
            &linked_directory.join("kept.sql"),
            FileVersion::from_bytes(b"SELECT 'keep';"),
        )
        .is_err()
    );
    assert_eq!(fs::read_to_string(outside).unwrap(), "SELECT 'keep';");
    assert_eq!(fs::read_dir(outside_directory).unwrap().count(), 1);
}

#[test]
fn a_name_that_removal_refuses_is_refused_when_saving() {
    let directory = tempfile::tempdir().unwrap();
    for name in ["a:b", "a\nb", "a\u{1b}b"] {
        let mut library = SnippetLibrary::new();
        let added = library.add_user_snippet(
            name,
            "t",
            "d",
            SnippetCategory::User,
            "SELECT 1",
            Some(directory.path()),
            true,
        );
        assert!(added.is_err(), "{name:?}");
    }
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
}

#[test]
fn a_title_of_two_lines_does_not_change_the_saved_sql() {
    let directory = tempfile::tempdir().unwrap();
    SnippetLibrary::new()
        .add_user_snippet(
            "two-lines",
            "one\ntwo",
            "three\r\nfour",
            SnippetCategory::User,
            "SELECT 1",
            Some(directory.path()),
            false,
        )
        .unwrap();
    let mut library = SnippetLibrary::new();
    library.load_user_directory(directory.path());
    let saved = library
        .snippets
        .iter()
        .find(|snippet| snippet.id == "two-lines")
        .unwrap();
    assert_eq!(saved.sql, "SELECT 1");
    assert_eq!(saved.title, "one two");
}

#[cfg(unix)]
#[test]
fn saving_a_snippet_leaves_what_a_link_points_to_alone() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().unwrap();
    let outside = root.path().join("outside.sql");
    fs::write(&outside, "keep").unwrap();
    let directory = root.path().join("snippets");
    fs::create_dir(&directory).unwrap();
    symlink(&outside, directory.join("mine.sql")).unwrap();
    let add = |directory: &Path, replace: bool| {
        SnippetLibrary::new()
            .add_user_snippet(
                "mine",
                "t",
                "d",
                SnippetCategory::User,
                "SELECT 1",
                Some(directory),
                replace,
            )
            .map(|_| ())
    };
    assert!(add(&directory, false).is_err());
    assert!(directory.join("mine.sql").is_symlink());
    add(&directory, true).unwrap();
    assert_eq!(fs::read_to_string(&outside).unwrap(), "keep");
    let saved = directory.join("mine.sql");
    assert!(saved.symlink_metadata().unwrap().is_file());

    let linked = root.path().join("linked");
    symlink(&directory, &linked).unwrap();
    assert!(add(&linked, true).is_err());
}
