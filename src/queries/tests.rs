use super::*;

#[test]
fn list_redacts_a_credential_from_saved_query_metadata_and_preview() {
    let dir = tempfile::tempdir().expect("temporary query library");
    let library = Library::new(dir.path());
    let sql = "-- @description: postgres://fixture:demo-only@localhost/example\n\
        SELECT 'postgres://fixture:demo-only@localhost/example';\n";
    library.save("connection-example", sql).expect("save SQL");
    let entries = library.list().expect("list metadata");
    let [entry] = entries.as_slice() else {
        panic!("exactly one saved query");
    };
    assert!(!entry.summary.contains("demo-only"));
    assert!(!entry.preview.contains("demo-only"));
    assert!(!entry.description.as_deref().unwrap().contains("demo-only"));
    assert_eq!(
        library.load("connection-example").expect("open saved SQL"),
        sql
    );
}

#[test]
fn replacing_a_long_valid_query_name_does_not_lengthen_its_temporary_name() {
    let dir = tempfile::tempdir().expect("temporary root");
    let library = library(&dir);
    std::fs::create_dir_all(library.directory()).expect("library");
    let name = "q".repeat(250);
    let path = library.path_for(&name).expect("valid plain name");
    std::fs::write(&path, "SELECT 1\n").expect("valid 254-byte file name");
    library
        .save(&name, "SELECT 2")
        .expect("replace valid named file");
    assert_eq!(library.load(&name).unwrap(), "SELECT 2\n");
}

#[test]
fn replacing_a_hard_link_does_not_modify_the_other_file() {
    let dir = tempfile::tempdir().expect("temporary root");
    let library = library(&dir);
    std::fs::create_dir_all(library.directory()).expect("library");
    let outside = dir.path().join("outside.sql");
    std::fs::write(&outside, "outside original").expect("outside file");
    std::fs::hard_link(&outside, library.path_for("shared").unwrap()).expect("query hard link");
    library
        .save("shared", "SELECT 2")
        .expect("replace named file");
    assert_eq!(library.load("shared").unwrap(), "SELECT 2\n");
    assert_eq!(
        std::fs::read_to_string(outside).unwrap(),
        "outside original"
    );
}

#[cfg(unix)]
#[test]
fn saved_query_links_cannot_read_or_overwrite_outside_the_library() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().expect("temporary root");
    let library = library(&dir);
    std::fs::create_dir_all(library.directory()).expect("library");
    let outside = dir.path().join("outside.sql");
    std::fs::write(&outside, "private outside text").expect("outside file");
    let link = library.path_for("linked").expect("name");
    symlink(&outside, &link).expect("query link");
    assert!(library.save("linked", "SELECT 2").is_err());
    assert!(library.load("linked").is_err());
    let version = FileVersion::from_bytes(b"private outside text");
    assert!(library.remove_reviewed("linked", &link, version).is_err());
    assert!(library.list().expect("list").is_empty());
    assert_eq!(
        std::fs::read_to_string(&outside).unwrap(),
        "private outside text"
    );
    assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
}

#[cfg(unix)]
#[test]
fn collection_directory_symlinks_and_collection_file_symlinks_are_refused() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().expect("temporary root");
    let library = library(&dir);
    std::fs::create_dir_all(library.directory()).expect("library");

    let outside_dir = dir.path().join("outside_dir");
    std::fs::create_dir_all(&outside_dir).expect("outside dir");
    std::fs::write(outside_dir.join("secret.sql"), "SELECT 'secret';\n").expect("outside sql");

    // 1. Symlinked collection directory must be refused by save, load, and skipped by list.
    let linked_col = library.directory().join("linked_col");
    symlink(&outside_dir, &linked_col).expect("collection symlink");
    assert!(library.save("linked_col/secret", "SELECT 2;").is_err());
    assert!(library.load("linked_col/secret").is_err());
    assert!(
        library
            .remove_reviewed(
                "linked_col/secret",
                &linked_col.join("secret.sql"),
                FileVersion::from_bytes(b"SELECT 'secret';\n"),
            )
            .is_err()
    );
    assert!(library.list().expect("list").is_empty());
    assert_eq!(
        std::fs::read_to_string(outside_dir.join("secret.sql")).unwrap(),
        "SELECT 'secret';\n"
    );

    // 2. Real collection directory containing a symlinked .sql file must also be refused.
    let real_col = library.directory().join("billing");
    std::fs::create_dir_all(&real_col).expect("real collection");
    let outside_file = dir.path().join("outside_query.sql");
    std::fs::write(&outside_file, "SELECT 'private';\n").expect("outside file");
    symlink(&outside_file, real_col.join("linked_leaf.sql")).expect("leaf symlink");

    assert!(library.save("billing/linked_leaf", "SELECT 9;").is_err());
    assert!(library.load("billing/linked_leaf").is_err());
    assert!(library.list().expect("list").is_empty());
    assert_eq!(
        std::fs::read_to_string(&outside_file).unwrap(),
        "SELECT 'private';\n"
    );
}

#[test]
fn a_non_regular_query_entry_is_refused_without_losing_its_contents() {
    let dir = tempfile::tempdir().expect("temporary root");
    let library = library(&dir);
    let path = library.path_for("directory").expect("name");
    std::fs::create_dir_all(&path).expect("non-regular entry");
    std::fs::write(path.join("keep"), "preserve").expect("original contents");
    assert!(library.save("directory", "SELECT 1").is_err());
    assert!(library.load("directory").is_err());
    let version = FileVersion::from_bytes(b"preserve");
    assert!(
        library
            .remove_reviewed("directory", &path, version)
            .is_err()
    );
    assert!(library.list().expect("list").is_empty());
    assert_eq!(
        std::fs::read_to_string(path.join("keep")).unwrap(),
        "preserve"
    );
}

#[test]
fn a_regular_file_cannot_act_as_a_collection_directory() {
    let dir = tempfile::tempdir().expect("temporary root");
    let library = library(&dir);
    std::fs::create_dir_all(library.directory()).expect("library");
    std::fs::write(library.directory().join("billing"), "not a dir").expect("file");
    assert!(library.save("billing/revenue", "SELECT 1;").is_err());
    assert!(library.load("billing/revenue").is_err());
}

fn library(dir: &tempfile::TempDir) -> Library {
    Library::new(&dir.path().join("queries"))
}

#[test]
fn a_query_is_saved_as_an_ordinary_sql_file_and_read_back() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = library(&dir);

    let path = library
        .save("monthly-revenue", "SELECT sum(total) FROM orders;")
        .expect("save");
    assert_eq!(path.extension().and_then(|e| e.to_str()), Some("sql"));
    assert_eq!(
        std::fs::read_to_string(&path).expect("read"),
        "SELECT sum(total) FROM orders;\n",
        "it is the SQL, with a final newline, and nothing of ours around it"
    );
    assert_eq!(
        library.load("monthly-revenue").expect("load"),
        "SELECT sum(total) FROM orders;\n"
    );

    // The extension is not doubled when the name already has it.
    let path = library
        .save("with-extension.sql", "SELECT 1")
        .expect("save");
    assert_eq!(
        path.file_name().and_then(|n| n.to_str()),
        Some("with-extension.sql")
    );
}

#[test]
fn reviewed_load_keeps_the_listed_bytes_and_supports_exact_names() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = library(&dir);
    let path = library
        .save("billing/report.SQL", "SELECT 1;\r\n")
        .expect("save");
    let listed = library.list().expect("list");
    let reviewed = listed.first().expect("listed query");
    let version = reviewed.version.expect("listed version");
    assert_eq!(reviewed.path, path);
    assert_eq!(
        library
            .load_reviewed(&reviewed.name, &reviewed.path, version)
            .expect("reviewed load")
            .as_deref(),
        Some("SELECT 1;\r\n")
    );
}

#[test]
fn reviewed_load_rejects_same_length_replacements_and_wrong_paths() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = library(&dir);
    let path = library.save("report", "SELECT 1;\n").expect("save");
    let reviewed = library.list().expect("list").pop().expect("entry");
    let version = reviewed.version.expect("listed version");
    std::fs::write(&path, "SELECT 2;\n").expect("replace with same length");
    let changed = library
        .load_reviewed(&reviewed.name, &reviewed.path, version)
        .expect("compare replacement");
    assert_eq!(changed, None);
    std::fs::remove_file(&path).expect("remove reviewed file");
    let absent = library
        .load_reviewed(&reviewed.name, &reviewed.path, version)
        .expect("inspect missing file");
    assert_eq!(absent, None);
    let wrong = library
        .load_reviewed(&reviewed.name, &path.with_file_name("other.sql"), version)
        .expect("compare path");
    assert_eq!(wrong, None);
}

#[test]
fn single_level_collection_queries_save_load_and_list_cleanly() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = library(&dir);

    let path = library
        .save(
            "billing/monthly-revenue",
            "-- @tags: finance, monthly\n-- @description: Monthly gross revenue\nSELECT sum(total)\nFROM orders;",
        )
        .expect("save collection query");
    assert_eq!(
        path,
        library
            .directory()
            .join("billing")
            .join("monthly-revenue.sql")
    );
    assert_eq!(
        library.load("billing/monthly-revenue").expect("load"),
        "-- @tags: finance, monthly\n-- @description: Monthly gross revenue\nSELECT sum(total)\nFROM orders;\n"
    );
    assert_eq!(
        library
            .load("billing/monthly-revenue.sql")
            .expect("load with extension"),
        "-- @tags: finance, monthly\n-- @description: Monthly gross revenue\nSELECT sum(total)\nFROM orders;\n"
    );

    library
        .save("root-health", "SELECT 1;")
        .expect("save flat query");

    // Nested depth > 1 on disk is ignored by list().
    let nested = library.directory().join("billing").join("nested");
    std::fs::create_dir_all(&nested).expect("nested dir");
    std::fs::write(nested.join("ignored.sql"), "SELECT 999;\n").expect("nested file");

    let found = library.list().expect("list");
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!(found[0].name, "billing/monthly-revenue");
    assert_eq!(found[0].collection.as_deref(), Some("billing"));
    assert_eq!(found[0].tags, vec!["finance", "monthly"]);
    assert_eq!(
        found[0].description.as_deref(),
        Some("Monthly gross revenue")
    );
    assert_eq!(found[0].summary, "SELECT sum(total)");
    assert_eq!(found[0].preview, "SELECT sum(total)\nFROM orders;");

    assert_eq!(found[1].name, "root-health");
    assert_eq!(found[1].collection, None);
    assert!(found[1].tags.is_empty());
    assert_eq!(found[1].description, None);
}

#[test]
fn a_name_can_never_reach_outside_the_directory() {
    // This is the security boundary of the feature: a name is a name or
    // single-level collection/name.
    let dir = tempfile::tempdir().expect("temp dir");
    let library = library(&dir);

    for name in [
        "../escape",
        "..",
        ".",
        ".sql",
        "a/b/c",
        "/billing/monthly",
        "billing/",
        "billing/.",
        "billing/..",
        "billing/.sql",
        "./monthly",
        "billing/../escape",
        "billing /monthly",
        "billing/ monthly",
        "sub\\dir",
        "/etc/passwd",
        "C:\\windows\\system32",
        "billing:stream",
        "",
        "   ",
        "with\nnewline",
        "billing/with\u{1b}escape",
        // Reserved by Windows whatever follows them, in either segment.
        "CON",
        "nul",
        "COM1.sql",
        "aux",
        "CON/revenue",
        "lpt1/revenue",
        "billing/CON",
        "billing/nul.sql",
        "billing/COM9",
    ] {
        let error = library.path_for(name).expect_err(name);
        assert_eq!(error.exit_code(), crate::ExitCode::Usage, "{name}");
        assert!(error.next_action.is_some(), "{name}");
    }

    // And saving refuses for the same reason, before touching anything.
    assert!(library.save("../escape", "SELECT 1").is_err());
    assert!(library.save("a/b/c", "SELECT 1").is_err());
    assert!(
        !dir.path().join("escape.sql").exists(),
        "nothing was written outside the directory"
    );
}

#[test]
fn save_name_hints_share_path_validation_and_preserve_diagnostic_precedence() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = library(&dir);
    for (name, reason, hint) in [
        (" \t ", "a name cannot be empty", "Enter a name"),
        (
            "ops/this\nfile:other",
            "a name cannot contain control characters",
            "Remove control characters",
        ),
        (
            "C:\\report",
            "a name cannot contain a '\\' path separator",
            "Use / instead of \\",
        ),
        (
            "CON/report:variant",
            "a name cannot contain a colon",
            "Remove the colon",
        ),
        (
            "/ops/report",
            "a name cannot start or end with a '/' path separator",
            "Remove the leading /",
        ),
        (
            "ops/audit/",
            "a name cannot start or end with a '/' path separator",
            "Remove the final /",
        ),
        (
            "../ops/report",
            "a name cannot contain more than one '/' path separator",
            "Use at most one /",
        ),
        (
            "ops / report",
            "a collection name cannot be empty or have surrounding whitespace",
            "Trim the collection name",
        ),
        (
            "ops/ NUL",
            "a query name cannot be empty or have surrounding whitespace",
            "Trim the query name",
        ),
        (
            "ops/.",
            "a name cannot walk up a directory",
            "Remove .. or a lone .",
        ),
        (
            "ops/.sql",
            "a name cannot be empty",
            "Add a name before .sql",
        ),
        (
            "ops/nul.txt",
            "Windows reserves this name for a device",
            "Avoid reserved device names",
        ),
    ] {
        assert_eq!(save_name_hint(name), Some(hint), "{name:?}");
        let error = library
            .path_for(name)
            .expect_err("invalid saved query name");
        assert_eq!(error.kind, DiagnosticKind::Usage, "{name:?}");
        assert_eq!(
            error.headline,
            format!("{name:?} is not a name a query can be saved under")
        );
        assert_eq!(error.attempted, "naming a saved query");
        assert_eq!(error.likely_cause.as_deref(), Some(reason), "{name:?}");
        assert_eq!(
            error.next_action.as_deref(),
            Some("use a plain name or collection/name, for example billing/monthly-revenue")
        );
    }
    assert!(!library.directory().exists());
}

#[test]
fn save_name_validation_keeps_path_normalization_and_extension_spelling() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = library(&dir);
    for (name, expected) in [
        (
            "\t billing/report.SqL \n",
            library.directory().join("billing").join("report.SqL"),
        ),
        ("report.sql.sql", library.directory().join("report.sql.sql")),
        (
            " billing/team report ",
            library.directory().join("billing").join("team report.sql"),
        ),
    ] {
        assert_eq!(save_name_hint(name), None, "{name:?}");
        assert_eq!(
            library.path_for(name).unwrap().as_os_str(),
            expected.as_os_str()
        );
    }
    assert!(!library.directory().exists());
}

#[test]
fn standalone_collection_validation_keeps_its_own_diagnostic_reasons() {
    for (name, reason) in [
        (" ", "a collection name cannot be empty"),
        (
            "ops\n/report:",
            "a collection name cannot contain control characters",
        ),
        (
            "ops/report:",
            "a collection name cannot contain a path separator",
        ),
        ("ops:reports", "a collection name cannot contain a colon"),
        ("lpt2.reports", "Windows reserves this name for a device"),
    ] {
        let error = validate_collection_name(name).expect_err("invalid collection name");
        assert_eq!(error.kind, DiagnosticKind::Usage, "{name:?}");
        assert_eq!(error.likely_cause.as_deref(), Some(reason), "{name:?}");
    }
    assert_eq!(
        validate_collection_name("\t billing \n").unwrap(),
        "billing"
    );
}

#[test]
fn the_listing_is_by_name_and_says_what_each_one_does() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = library(&dir);
    library
        .save(
            "second",
            "-- a header comment\n-- another\nSELECT 2 FROM orders;",
        )
        .expect("save");
    library.save("first", "SELECT 1;").expect("save");
    // Something that is not a saved query at all.
    std::fs::write(library.directory().join("notes.txt"), "ignore me").expect("write");

    let found = library.list().expect("list");
    assert_eq!(found.len(), 2, "only .sql files: {found:?}");
    assert_eq!(found[0].name, "first");
    assert_eq!(found[1].name, "second");
    assert_eq!(
        found[1].summary, "SELECT 2 FROM orders;",
        "the header comment is skipped: a query is listed by what it does"
    );
}

#[test]
fn listed_names_open_the_exact_files_they_preview() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = library(&dir);
    let files = [
        ("billing/report", "SELECT 1;"),
        ("billing/report.sql.sql", "SELECT 2;"),
        ("case-sensitive.SqL", "SELECT 3;"),
    ];
    for (name, sql) in files {
        library.save(name, sql).expect("seed exact query");
    }

    let listed = library.list().expect("list all aliases");
    assert_eq!(listed.len(), files.len());
    for (item, (name, sql)) in listed.iter().zip(files) {
        assert_eq!(item.name, name);
        assert_eq!(item.preview, sql);
        assert_eq!(library.path_for(&item.name).unwrap(), item.path);
        assert_eq!(library.load(&item.name).unwrap(), format!("{sql}\n"));
    }
}

#[test]
fn reviewed_removal_only_moves_the_exact_file_and_keeps_its_bytes() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = library(&dir);
    let original = library.save("billing/report", "SELECT 1;").expect("save");
    let combined = "billing/report.sql.SQL";
    let selected = library.path_for(combined).expect("valid name");
    let bytes = b"-- @tag: recovery\r\nSELECT 2;\r\n";
    std::fs::write(&selected, bytes).expect("seed original bytes");

    let reviewed = library
        .list()
        .expect("list before removal")
        .into_iter()
        .find(|item| item.name == combined)
        .expect("exact list entry");
    let version = reviewed.version.expect("version of exact original bytes");
    assert_eq!(version, FileVersion::from_bytes(bytes));
    assert_eq!(library.load(&reviewed.name).unwrap().as_bytes(), bytes);
    assert!(
        library
            .remove_reviewed("billing/report.sql", &selected, version)
            .is_err()
    );
    assert_eq!(std::fs::read(&selected).unwrap(), bytes);
    let removed = selected.with_file_name("report.sql.SQL.removed");
    assert_eq!(
        library
            .remove_reviewed(&reviewed.name, &reviewed.path, version)
            .unwrap(),
        ReviewedRemoval::Moved(removed.clone()),
    );
    assert_eq!(std::fs::read(removed).unwrap(), bytes);
    assert!(!selected.exists());
    assert_eq!(std::fs::read_to_string(original).unwrap(), "SELECT 1;\n");
    assert_eq!(library.list().unwrap()[0].name, "billing/report");
    assert!(
        library
            .remove_reviewed(&reviewed.name, &reviewed.path, version)
            .is_err()
    );
}

#[test]
fn reviewed_removal_refuses_to_replace_an_existing_recovery_copy() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = library(&dir);
    let original = library.save("report", "SELECT 2;").expect("save");
    let prior = original.with_file_name("report.sql.removed");
    std::fs::write(&prior, "SELECT 1;\n").expect("seed recovery copy");

    let reviewed = library.list().expect("review report").pop().unwrap();
    let diagnostic = library
        .remove_reviewed("report", &original, reviewed.version.expect("version"))
        .expect_err("collision");
    assert_eq!(diagnostic.kind, DiagnosticKind::Usage);
    assert_eq!(std::fs::read_to_string(original).unwrap(), "SELECT 2;\n");
    assert_eq!(std::fs::read_to_string(prior).unwrap(), "SELECT 1;\n");
    assert_eq!(library.list().unwrap()[0].name, "report");
}

#[test]
fn reviewed_removal_refuses_a_replacement_with_the_same_preview() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = library(&dir);
    let prefix = "SELECT 1;\n".repeat(MAX_PREVIEW_LINES + 1);
    let original = format!("{prefix}SELECT 2;\n");
    let replacement = format!("{prefix}SELECT 3;\n");
    let name = "billing/report.sql.SQL";
    let path = library.save(name, &original).expect("save report");
    let reviewed = library.list().expect("review original").pop().unwrap();
    let removed = path.with_file_name("report.sql.SQL.removed");

    library.save(name, &replacement).expect("replace report");
    let current = library.list().expect("review replacement").pop().unwrap();
    assert_eq!(reviewed.preview, current.preview);
    assert_ne!(reviewed.version, current.version);
    assert_eq!(
        library
            .remove_reviewed(name, &path, reviewed.version.expect("original version"))
            .unwrap(),
        ReviewedRemoval::Changed,
    );
    assert_eq!(std::fs::read(&path).unwrap(), replacement.as_bytes());
    assert!(!removed.exists());

    assert_eq!(
        library
            .remove_reviewed(name, &path, current.version.expect("replacement version"))
            .expect("move newly reviewed report"),
        ReviewedRemoval::Moved(removed.clone()),
    );
    assert_eq!(std::fs::read(removed).unwrap(), replacement.as_bytes());
    assert!(!path.exists());
}

#[test]
fn invalid_utf8_keeps_a_private_version_and_can_be_recovered_byte_for_byte() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = library(&dir);
    std::fs::create_dir_all(library.directory()).expect("library");
    let path = library.path_for("report").expect("query path");
    let bytes = b"SELECT '\xff';\r\n";
    std::fs::write(&path, bytes).expect("seed non-UTF-8 query");

    let reviewed = library
        .list()
        .expect("list unreadable preview")
        .pop()
        .unwrap();
    assert_eq!(reviewed.summary, "could not be read");
    assert!(reviewed.preview.is_empty());
    assert!(library.load(&reviewed.name).is_err());
    let json = serde_json::to_value(&reviewed).expect("serialize saved-query listing");
    assert_eq!(json["summary"], "could not be read");
    assert!(json.get("version").is_none());

    let version = reviewed.version.expect("fingerprint of readable bytes");
    assert_eq!(version, FileVersion::from_bytes(bytes));
    let removed = path.with_file_name("report.sql.removed");
    assert_eq!(
        library
            .remove_reviewed(&reviewed.name, &reviewed.path, version)
            .unwrap(),
        ReviewedRemoval::Moved(removed.clone()),
    );
    assert_eq!(std::fs::read(removed).unwrap(), bytes);
    assert!(!path.exists());
}

#[test]
fn a_file_that_vanishes_before_reading_has_no_reviewable_version() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = library(&dir);
    let path = library.save("report", "SELECT 1;").expect("save report");
    let metadata = path.symlink_metadata().expect("discover report");
    std::fs::remove_file(&path).expect("file disappears before preview read");

    let entry = library
        .inspect_query_file(None, &path, &metadata)
        .expect("fallback entry");
    assert_eq!(entry.name, "report");
    assert_eq!(entry.summary, "could not be read");
    assert!(entry.preview.is_empty());
    assert!(entry.version.is_none());
}

#[test]
fn metadata_header_comments_and_filtered_listing_behave_cleanly() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = library(&dir);

    library
        .save(
            "billing/ar-aging",
            "-- @tag: #Finance, aging, finance\n-- @description: Open AR invoices\nSELECT id FROM invoices;",
        )
        .expect("save ar");
    library
        .save(
            "billing/refunds",
            "-- @TAG: refunds\n-- @Description: Recent refunds\nSELECT id FROM refunds;",
        )
        .expect("save refunds");
    library
        .save(
            "ops/locks",
            "-- @tags: finance locks\nSELECT pid FROM pg_stat_activity;",
        )
        .expect("save locks");

    let by_col = library
        .list_filtered(Some("billing"), None)
        .expect("filter collection");
    assert_eq!(
        by_col.iter().map(|q| q.name.as_str()).collect::<Vec<_>>(),
        vec!["billing/ar-aging", "billing/refunds"]
    );

    let by_tag = library
        .list_filtered(None, Some("#FINANCE"))
        .expect("filter tag");
    assert_eq!(
        by_tag.iter().map(|q| q.name.as_str()).collect::<Vec<_>>(),
        vec!["billing/ar-aging", "ops/locks"]
    );
    assert_eq!(by_tag[0].tags, vec!["finance", "aging"]);

    let both = library
        .list_filtered(Some("billing"), Some("finance"))
        .expect("filter both");
    assert_eq!(both.len(), 1);
    assert_eq!(both[0].name, "billing/ar-aging");

    assert!(library.list_filtered(Some("../bad"), None).is_err());
    assert!(library.list_filtered(None, Some("   ")).is_err());
}

#[test]
fn oversized_query_files_are_bounded_in_load_and_skipped_in_list() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = library(&dir);
    std::fs::create_dir_all(library.directory()).expect("library");

    library.save("small", "SELECT 1;").expect("save small");
    let oversized_path = library.path_for("huge").expect("path");
    let oversized_payload = vec![b' '; usize::try_from(MAX_QUERY_FILE_BYTES).unwrap() + 16];
    std::fs::write(&oversized_path, oversized_payload).expect("write oversized");

    let load_err = library.load("huge").expect_err("oversized must refuse");
    assert_eq!(load_err.kind, DiagnosticKind::Usage);

    let listed = library.list().expect("list succeeds without oversized");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "small");
}

#[test]
fn save_bounds_the_persisted_bytes_before_creating_or_replacing_a_file() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = library(&dir);
    let max = usize::try_from(MAX_QUERY_FILE_BYTES).unwrap();
    let name = "billing/report";
    let mut sql = " ".repeat(max);

    let diagnostic = library
        .save(name, &sql)
        .expect_err("the final newline exceeds the bound");
    assert_eq!(diagnostic.kind, DiagnosticKind::Usage);
    assert!(!library.directory().exists());

    sql.pop();
    let path = library.save(name, &sql).expect("newline fits at the cap");
    let expected = format!("{sql}\n");
    let loaded = library.load(name).expect("at-limit query opens");
    assert_eq!(loaded.len(), max);
    assert!(loaded == expected);
    library
        .save(name, &expected)
        .expect("at-limit SQL already ending in a newline");

    sql.push('x');
    assert!(library.save(name, &sql).is_err());
    assert!(std::fs::read_to_string(path).unwrap() == expected);
}

#[test]
fn preview_bounds_lines_and_strips_control_sequences() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = library(&dir);

    let mut sql = String::from("-- @tag: \u{1b}[31mops\n-- @description: \u{1b}[2JHealth\n");
    for idx in 0..40 {
        sql.push_str(&format!("SELECT {idx};\n"));
    }
    library.save("many-lines", &sql).expect("save");

    let found = library.list().expect("list");
    assert_eq!(found.len(), 1);
    let q = &found[0];
    assert!(!q.tags[0].contains('\u{1b}'));
    assert!(!q.description.as_deref().unwrap().contains('\u{1b}'));
    assert!(q.preview.lines().count() <= MAX_PREVIEW_LINES + 1);
    assert!(q.preview.ends_with("..."));
}

#[test]
fn a_directory_that_does_not_exist_yet_lists_nothing_rather_than_failing() {
    let dir = tempfile::tempdir().expect("temp dir");
    assert!(library(&dir).list().expect("list").is_empty());
}

#[test]
fn a_hostile_saved_query_cannot_drive_the_terminal_from_the_listing() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = library(&dir);
    library.save("hostile", "\u{1b}[2JSELECT 1;").expect("save");
    let found = library.list().expect("list");
    assert!(!found[0].summary.contains('\u{1b}'), "{}", found[0].summary);
    assert!(!found[0].preview.contains('\u{1b}'), "{}", found[0].preview);
}

#[test]
fn saving_under_a_name_that_exists_replaces_it() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = library(&dir);
    library.save("q", "SELECT 1;").expect("save");
    library.save("q", "SELECT 2;").expect("save");
    assert_eq!(library.load("q").expect("load"), "SELECT 2;\n");
    assert_eq!(library.list().expect("list").len(), 1);
}

#[test]
fn intent_save_creates_new_files_and_reviews_existing_targets() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = library(&dir);

    let created = library
        .save_with_intent(
            "new-report",
            "SELECT 1;",
            &SavedQueryWriteIntent::Save(None),
        )
        .expect("create");
    let SavedQueryWrite::Saved { revision, recovery } = created else {
        panic!("new target should be published");
    };
    assert!(recovery.is_none());
    assert_eq!(library.load("new-report").unwrap(), "SELECT 1;\n");
    assert_eq!(revision.version, FileVersion::from_bytes(b"SELECT 1;\n"));

    let reviewed = library
        .save_with_intent(
            "new-report",
            "SELECT 2;",
            &SavedQueryWriteIntent::Save(None),
        )
        .expect("review collision");
    assert!(matches!(reviewed, SavedQueryWrite::Review(_)));
}

#[test]
fn intent_replace_requires_the_reviewed_revision_and_rejects_stale_bytes() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = library(&dir);
    let path = library.save("report", "SELECT 1;").expect("seed");
    let listed = library.list().unwrap().pop().unwrap();
    let expected = SavedQueryRevision {
        path: listed.path,
        version: listed.version.unwrap(),
    };

    let replaced = library
        .save_with_intent(
            "report",
            "SELECT 2;",
            &SavedQueryWriteIntent::Replace(expected.clone()),
        )
        .expect("replace reviewed target");
    assert!(matches!(replaced, SavedQueryWrite::Saved { .. }));
    assert_eq!(library.load("report").unwrap(), "SELECT 2;\n");

    let stale = library
        .save_with_intent(
            "report",
            "SELECT 3;",
            &SavedQueryWriteIntent::Replace(expected.clone()),
        )
        .expect("stale replacement is a result");
    assert_eq!(stale, SavedQueryWrite::Changed);
    assert_eq!(library.load("report").unwrap(), "SELECT 2;\n");
    assert_eq!(path, library.path_for("report").unwrap());
    assert_eq!(
        library
            .save_with_intent(
                "absent/report",
                "SELECT 4;",
                &SavedQueryWriteIntent::Replace(expected.clone()),
            )
            .unwrap(),
        SavedQueryWrite::Changed
    );
    assert!(!library.directory().join("absent").exists());
    let wrong_path = SavedQueryRevision {
        path: path.with_file_name("other.sql"),
        version: FileVersion::from_bytes(b"SELECT 2;\n"),
    };
    assert_eq!(
        library
            .save_with_intent(
                "report",
                "SELECT 4;",
                &SavedQueryWriteIntent::Replace(wrong_path),
            )
            .unwrap(),
        SavedQueryWrite::Changed
    );
    std::fs::remove_file(&path).expect("remove target");
    assert_eq!(
        library
            .save_with_intent(
                "report",
                "SELECT 4;",
                &SavedQueryWriteIntent::Replace(expected),
            )
            .unwrap(),
        SavedQueryWrite::Changed
    );
}

#[test]
fn associated_save_reviews_a_changed_target_and_can_create_an_absent_name() {
    let dir = tempfile::tempdir().expect("temp dir");
    let library = library(&dir);
    let path = library.save("report", "SELECT 1;").expect("seed");
    let listed = library.list().unwrap().pop().unwrap();
    let associated = SavedQueryRevision {
        path: listed.path,
        version: listed.version.unwrap(),
    };

    std::fs::write(&path, "SELECT 9;\n").expect("external equal-length change");
    let result = library
        .save_with_intent(
            "report",
            "SELECT 2;",
            &SavedQueryWriteIntent::Save(Some(associated.clone())),
        )
        .expect("changed association is reviewable");
    assert!(matches!(result, SavedQueryWrite::Review(_)));
    assert_eq!(library.load("report").unwrap(), "SELECT 9;\n");
    let saved_as = library
        .save_with_intent(
            "ops/new-report",
            "SELECT 2;",
            &SavedQueryWriteIntent::Save(Some(associated.clone())),
        )
        .expect("an association permits saving under a new name");
    assert!(matches!(
        saved_as,
        SavedQueryWrite::Saved { recovery: None, .. }
    ));
    assert_eq!(library.load("ops/new-report").unwrap(), "SELECT 2;\n");
    std::fs::remove_file(&path).expect("remove target");
    let reused_name = library
        .save_with_intent(
            "report",
            "SELECT 3;",
            &SavedQueryWriteIntent::Save(Some(associated)),
        )
        .expect("an absent destination is created exclusively");
    assert!(matches!(
        reused_name,
        SavedQueryWrite::Saved { recovery: None, .. }
    ));
    assert_eq!(library.load("report").unwrap(), "SELECT 3;\n");
}

#[test]
fn saved_query_comment_headers_end_at_a_carriage_return() {
    let text = "-- @tags: a\r-- @description: d\rSELECT 1";
    let parsed = parse_query_metadata_and_preview(text);
    assert_eq!(parsed.tags, ["a"]);
    assert_eq!(parsed.description.as_deref(), Some("d"));
    assert_eq!(summarise(text), "SELECT 1");
}

#[test]
fn a_tag_is_redacted_like_the_rest_of_the_listing() {
    let parsed =
        parse_query_metadata_and_preview("-- @tags: finance, password=demo-fixture\nSELECT 1");
    assert_eq!(parsed.tags, ["finance", "password=[redacted]"]);
}
