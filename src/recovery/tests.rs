//! Sidecar unit tests for session recovery domain engine.

use super::*;
use crate::buffer::{BufferManager, EditorSplitMode};
use std::path::PathBuf;

fn start_session(dir: &Path) -> (RecoverySession, Option<Box<RecoveryJournal>>) {
    let RecoveryStartup::Ready(session, journal) =
        RecoverySession::start(dir.to_owned(), true).expect("start recovery")
    else {
        panic!("an enabled session must own this idle slot");
    };
    (session, journal)
}

#[test]
fn recovery_journal_roundtrip_serialization() {
    let mut manager = BufferManager::new();
    manager.active_buffer_mut().editor.set_text("SELECT 1;");

    manager.new_buffer(
        Some("migration.sql".into()),
        Some("ALTER TABLE users ADD COLUMN age int;".into()),
    );
    manager.split_mode = EditorSplitMode::Vertical;

    let journal = RecoveryJournal::from_buffers(&manager, "session-test-1", false);
    assert_eq!(journal.version, RECOVERY_SCHEMA_VERSION);
    assert_eq!(journal.session_id, "session-test-1");
    assert!(!journal.clean_exit);
    assert_eq!(journal.buffers.len(), 2);
    assert_eq!(journal.split_mode, "vertical");
    assert!(journal.has_recoverable_content());
    assert_eq!(journal.recoverable_buffer_count(), 2);
    assert_eq!(journal.truncated_buffer_count(), 0);

    let json = serde_json::to_string(&journal).expect("serialize");
    let deserialized: RecoveryJournal = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(journal, deserialized);
}

#[test]
fn recovery_content_detection_guards_clean_exits_and_empty_buffers() {
    let mut manager = BufferManager::new();
    assert_eq!(manager.count(), 1);

    // Empty buffer + un-clean exit: not recoverable
    let journal = RecoveryJournal::from_buffers(&manager, "s-empty", false);
    assert!(!journal.has_recoverable_content());
    assert_eq!(journal.recoverable_buffer_count(), 0);

    // Non-empty edited buffer + clean exit: not recoverable
    manager.active_buffer_mut().editor.set_text("SELECT 42;");
    manager.active_buffer_mut().editor.insert(' ');
    let clean_journal = RecoveryJournal::from_buffers(&manager, "s-clean", true);
    assert!(!clean_journal.has_recoverable_content());

    // Non-empty edited buffer + un-clean exit: recoverable!
    let crash_journal = RecoveryJournal::from_buffers(&manager, "s-crash", false);
    assert!(crash_journal.has_recoverable_content());
    assert_eq!(crash_journal.recoverable_buffer_count(), 1);
    assert_eq!(crash_journal.unsaved_buffer_count(), 1);
}

#[test]
fn an_untouched_starter_buffer_is_not_a_crash_to_report() {
    let mut manager = BufferManager::new();
    manager
        .active_buffer_mut()
        .editor
        .set_text("-- starter\nSELECT 1;");

    let journal = RecoveryJournal::from_buffers(&manager, "s-starter", false);
    assert!(
        !journal.has_recoverable_content(),
        "loading text is not editing; a single untouched tab is not recovery-worthy"
    );
    assert_eq!(journal.unsaved_buffer_count(), 0);
}

#[test]
fn several_empty_tabs_are_not_a_crash_to_report() {
    let mut manager = BufferManager::new();
    manager.new_buffer(Some("two.sql".into()), None);
    manager.new_buffer(Some("three.sql".into()), None);

    let journal = RecoveryJournal::from_buffers(&manager, "s-empty-tabs", false);
    assert!(
        !journal.has_recoverable_content(),
        "tab count alone is not recoverable content"
    );
    assert_eq!(journal.recoverable_buffer_count(), 0);
}

#[test]
fn a_cleared_file_buffer_is_checkpointed_counted_and_restored_exactly() {
    for remaining in ["", " \t\n"] {
        assert_cleared_file_recovery(remaining);
    }
}

fn assert_cleared_file_recovery(remaining: &str) {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let file_path = temp_dir.path().join("cleared.sql");
    let original = format!("{remaining}X");
    std::fs::write(&file_path, &original).expect("create source file");

    let mut manager = BufferManager::new();
    manager
        .load_files(std::slice::from_ref(&file_path))
        .expect("load");
    let editor = &mut manager.active_buffer_mut().editor;
    editor.set_cursor(original.len());
    editor.backspace();

    let (mut session, _) = start_session(&temp_dir.path().join("recovery"));
    assert!(session.checkpoint(&manager, false).expect("checkpoint"));
    let journal = RecoveryJournal::load_from_disk(session.dir())
        .expect("load journal")
        .expect("journal exists");
    assert!(!journal.clean_exit);
    assert!(journal.has_recoverable_content());
    assert_eq!(journal.recoverable_buffer_count(), 1);
    assert_eq!(journal.unsaved_buffer_count(), 0);
    assert_eq!(journal.buffers[0].sql, remaining);
    assert_eq!(
        journal.buffers[0].file_path.as_deref(),
        Some(file_path.as_path())
    );
    assert!(journal.buffers[0].dirty);

    let dir = session.dir().to_owned();
    drop(session);
    let (_next_session, startup) = start_session(&dir);
    assert_eq!(
        startup.expect("recoverable journal").session_id,
        journal.session_id
    );
    assert!(dir.join(RECOVERY_FILE_NAME).exists());

    let mut restored = BufferManager::new();
    assert_eq!(journal.restore_into(&mut restored), 1);
    assert_eq!(restored.active_buffer().editor.text(), remaining);
    assert_eq!(restored.active_buffer().editor.cursor(), remaining.len());
    assert_eq!(
        restored.active_buffer().file_path.as_deref(),
        Some(file_path.as_path())
    );
    assert!(restored.active_buffer().editor.is_modified());
    assert_eq!(
        std::fs::read(&file_path).expect("file still exists"),
        original.as_bytes()
    );
}

#[test]
fn restore_into_rebuilds_exact_buffer_state() {
    let mut source = BufferManager::new();
    source
        .active_buffer_mut()
        .editor
        .set_text("SELECT 'buffer1';");
    source.active_buffer_mut().file_path = Some(PathBuf::from("/tmp/b1.sql"));

    source.new_buffer(Some("b2.sql".into()), Some("SELECT 'buffer2';".into()));
    source.active_buffer_mut().editor.insert(' ');
    source.active_buffer_mut().editor.set_cursor(7);
    source.split_mode = EditorSplitMode::Horizontal;

    let journal = RecoveryJournal::from_buffers(&source, "s-restore", false);

    let mut target = BufferManager::new();
    assert_eq!(target.count(), 1);

    let restored_count = journal.restore_into(&mut target);
    assert_eq!(restored_count, 2);
    assert_eq!(target.count(), 2);
    assert_eq!(target.split_mode, EditorSplitMode::Horizontal);
    assert_eq!(target.active_idx, 1);
    assert_eq!(target.buffers[0].editor.text(), "SELECT 'buffer1';");
    assert_eq!(
        target.buffers[0].file_path,
        Some(PathBuf::from("/tmp/b1.sql"))
    );
    assert_eq!(target.buffers[1].editor.text(), "SELECT 'buffer2'; ");
    assert_eq!(target.buffers[1].editor.cursor(), 7);
    assert!(
        target.buffers[1].editor.is_modified(),
        "the dirty marker recorded in the journal is restored"
    );
    assert_eq!(
        target.secondary_idx,
        Some(0),
        "a restored split needs a distinct second pane"
    );
    assert_eq!(
        target.next_id, 3,
        "new tabs after a restore must not reuse a restored id"
    );
}

#[test]
fn restore_selection_uses_surviving_journal_positions() {
    let mut source = BufferManager::new();
    source.new_buffer(Some("a.sql".into()), Some("SELECT 'a';".into()));
    source.new_buffer(None, Some(" \t".into()));
    source.new_buffer(Some("file.sql".into()), None);
    source.active_buffer_mut().file_path = Some(PathBuf::from("file.sql"));
    source.new_buffer(Some("b.sql".into()), Some("SELECT 'b';".into()));
    source.new_buffer(None, None);
    let mut journal = RecoveryJournal::from_buffers(&source, "selection", false);

    for (recorded, expected) in [
        (0, "a.sql"),
        (1, "a.sql"),
        (2, "file.sql"),
        (3, "file.sql"),
        (5, "b.sql"),
        (usize::MAX, "b.sql"),
    ] {
        journal.active_buffer_idx = recorded;
        let mut target = BufferManager::new();
        assert_eq!(journal.restore_into(&mut target), 3);
        assert_eq!(target.active_buffer().title, expected, "slot {recorded}");
        let titles: Vec<_> = target
            .buffers
            .iter()
            .map(|tab| tab.title.as_str())
            .collect();
        assert_eq!(titles, ["a.sql", "file.sql", "b.sql"]);
        assert_eq!(
            target.buffers[1].file_path.as_deref(),
            Some(Path::new("file.sql"))
        );
        assert!(target.buffers[1].editor.text().is_empty());
    }
}

#[test]
fn v1_round_trip_restores_active_and_secondary_pane_identities() {
    let mut source = BufferManager::new();
    source.active_buffer_mut().editor.set_text("SELECT 'A';");
    source.new_buffer(Some("B.sql".into()), Some("SELECT 'B';".into()));
    source.new_buffer(Some("C.sql".into()), Some("SELECT 'C';".into()));
    source.active_idx = 2;
    source.secondary_idx = Some(1);
    source.split_mode = EditorSplitMode::Vertical;

    let journal = RecoveryJournal::from_buffers(&source, "pane-identities", false);
    let json = serde_json::to_string(&journal).expect("serialize v1 journal");
    let journal: RecoveryJournal = serde_json::from_str(&json).expect("deserialize v1 journal");
    let mut restored = BufferManager::new();

    assert_eq!(journal.restore_into(&mut restored), 3);
    assert_eq!(restored.active_buffer().title, "C.sql");
    assert_eq!(
        restored.secondary_buffer().expect("secondary pane").title,
        "B.sql"
    );
    assert_eq!(restored.split_mode, EditorSplitMode::Vertical);
}

#[test]
fn secondary_identity_is_remapped_after_an_empty_tab_is_filtered() {
    let mut source = BufferManager::new();
    source.active_buffer_mut().editor.set_text("SELECT 'A';");
    source.new_buffer(None, None);
    source.new_buffer(Some("B.sql".into()), Some("SELECT 'B';".into()));
    source.new_buffer(Some("C.sql".into()), Some("SELECT 'C';".into()));
    source.active_idx = 3;
    source.secondary_idx = Some(2);
    source.split_mode = EditorSplitMode::Horizontal;

    let journal = RecoveryJournal::from_buffers(&source, "filtered-secondary", false);
    let json = serde_json::to_string(&journal).expect("serialize v1 journal");
    let journal: RecoveryJournal = serde_json::from_str(&json).expect("deserialize v1 journal");
    let mut restored = BufferManager::new();
    restored.new_buffer(Some("stale.sql".into()), Some("SELECT 'stale';".into()));
    restored.secondary_idx = Some(0);

    assert_eq!(journal.restore_into(&mut restored), 3);
    assert_eq!(restored.active_buffer().title, "C.sql");
    assert_eq!(
        restored.secondary_buffer().expect("secondary pane").title,
        "B.sql"
    );
    assert_eq!(restored.split_mode, EditorSplitMode::Horizontal);
}

#[test]
fn a_legacy_v1_journal_without_secondary_identity_uses_next_distinct_tab() {
    let mut source = BufferManager::new();
    source.active_buffer_mut().editor.set_text("SELECT 'A';");
    source.new_buffer(Some("B.sql".into()), Some("SELECT 'B';".into()));
    source.new_buffer(Some("C.sql".into()), Some("SELECT 'C';".into()));
    source.active_idx = 2;
    source.secondary_idx = Some(1);
    source.split_mode = EditorSplitMode::Vertical;

    let journal = RecoveryJournal::from_buffers(&source, "legacy-pane", false);
    let mut json = serde_json::to_value(journal).expect("serialize journal");
    json.as_object_mut()
        .expect("journal object")
        .remove("secondary_buffer_idx");
    let journal: RecoveryJournal = serde_json::from_value(json).expect("deserialize legacy v1");
    let mut restored = BufferManager::new();
    restored.new_buffer(Some("stale.sql".into()), Some("SELECT 'stale';".into()));
    restored.new_buffer(Some("stale-2.sql".into()), Some("SELECT 'stale-2';".into()));
    restored.active_idx = 2;
    restored.secondary_idx = Some(2);

    assert_eq!(journal.restore_into(&mut restored), 3);
    assert_eq!(restored.active_buffer().title, "C.sql");
    assert_eq!(
        restored
            .secondary_buffer()
            .expect("secondary pane")
            .editor
            .text(),
        "SELECT 'A';"
    );
    assert_eq!(restored.split_mode, EditorSplitMode::Vertical);
}

#[test]
fn restoring_an_unsplit_journal_clears_stale_secondary_state() {
    let mut source = BufferManager::new();
    source.active_buffer_mut().editor.set_text("SELECT 'A';");
    source.new_buffer(Some("B.sql".into()), Some("SELECT 'B';".into()));

    let journal = RecoveryJournal::from_buffers(&source, "unsplit-pane", false);
    let mut restored = BufferManager::new();
    restored.new_buffer(Some("stale.sql".into()), Some("SELECT 'stale';".into()));
    restored.split_mode = EditorSplitMode::Vertical;
    restored.secondary_idx = Some(0);

    assert_eq!(journal.restore_into(&mut restored), 2);
    assert_eq!(restored.split_mode, EditorSplitMode::None);
    assert_eq!(restored.secondary_idx, None);
}

#[cfg(unix)]
#[test]
fn the_journal_and_its_directory_are_owner_only_on_unix() {
    use std::os::unix::fs::PermissionsExt as _;

    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");
    let mut manager = BufferManager::new();
    manager
        .active_buffer_mut()
        .editor
        .set_text("SELECT 'private';");

    let journal = RecoveryJournal::from_buffers(&manager, "s-mode", false);
    let path = journal.save_to_disk(&recovery_dir).expect("save");

    let file_mode = std::fs::metadata(&path)
        .expect("metadata")
        .permissions()
        .mode()
        & 0o777;
    let dir_mode = std::fs::metadata(&recovery_dir)
        .expect("dir metadata")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(file_mode, 0o600, "journal must not be group/world readable");
    assert_eq!(dir_mode, 0o700, "recovery directory must be owner-only");
    let lock = std::fs::metadata(recovery_dir.join(LOCK_FILE_NAME)).expect("lock metadata");
    assert!(lock.is_file());
    assert_eq!(lock.len(), 0);
    assert_eq!(lock.permissions().mode() & 0o777, 0o600);
}

#[cfg(unix)]
#[test]
fn saving_replaces_a_planted_symlink_instead_of_writing_through_it() {
    use std::os::unix::fs::symlink;

    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");
    std::fs::create_dir_all(&recovery_dir).expect("create");
    let victim = temp_dir.path().join("victim.txt");
    std::fs::write(&victim, "must not change").expect("write victim");
    symlink(&victim, recovery_dir.join(RECOVERY_FILE_NAME)).expect("plant symlink");

    let mut manager = BufferManager::new();
    manager
        .active_buffer_mut()
        .editor
        .set_text("SELECT 'safe';");
    let journal = RecoveryJournal::from_buffers(&manager, "s-symlink", false);
    journal.save_to_disk(&recovery_dir).expect("save");

    assert_eq!(
        std::fs::read_to_string(&victim).expect("read victim"),
        "must not change",
        "the journal write must not follow the planted symlink"
    );
    let metadata =
        std::fs::symlink_metadata(recovery_dir.join(RECOVERY_FILE_NAME)).expect("journal metadata");
    assert!(
        metadata.file_type().is_file(),
        "the journal replaces the link as a directory entry"
    );
}

#[test]
fn a_single_buffer_journal_never_restores_an_empty_split_pane() {
    let mut source = BufferManager::new();
    source.active_buffer_mut().editor.set_text("SELECT 1;");
    source.active_buffer_mut().editor.insert(' ');
    source.split_mode = EditorSplitMode::Vertical;

    let journal = RecoveryJournal::from_buffers(&source, "s-one-split", false);
    let mut target = BufferManager::new();
    assert_eq!(journal.restore_into(&mut target), 1);
    assert_eq!(target.split_mode, EditorSplitMode::None);
    assert_eq!(target.secondary_idx, None);
}

#[test]
fn disk_atomic_save_load_mark_clean_and_discard() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");

    let mut manager = BufferManager::new();
    manager
        .active_buffer_mut()
        .editor
        .set_text("SELECT 'crash content';");

    let journal = RecoveryJournal::from_buffers(&manager, "session-disk-test", false);
    let saved_path = journal.save_to_disk(&recovery_dir).expect("save journal");
    assert!(saved_path.exists());
    assert_eq!(
        std::fs::read_dir(&recovery_dir)
            .expect("read dir")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name())
            .filter(|name| name != LOCK_FILE_NAME && name != RECOVERY_FILE_NAME)
            .count(),
        0,
        "the atomic write must not leave a temporary sibling behind"
    );

    // Load from disk
    let loaded = RecoveryJournal::load_from_disk(&recovery_dir)
        .expect("load journal")
        .expect("journal exists");
    assert_eq!(loaded.session_id, "session-disk-test");
    assert!(!loaded.clean_exit);
    assert_eq!(loaded.buffers.len(), 1);
    assert_eq!(loaded.buffers[0].sql, "SELECT 'crash content';");

    // Mark clean exit
    RecoveryJournal::mark_clean_exit(&recovery_dir).expect("mark clean");
    let clean_loaded = RecoveryJournal::load_from_disk(&recovery_dir)
        .expect("load")
        .expect("exists");
    assert!(clean_loaded.clean_exit);
    assert!(!clean_loaded.has_recoverable_content());

    // Discard
    RecoveryJournal::discard(&recovery_dir).expect("discard");
    let after_discard = RecoveryJournal::load_from_disk(&recovery_dir).expect("load after discard");
    assert!(after_discard.is_none());
}

#[test]
fn oversized_buffers_are_truncated_on_a_char_boundary_and_reported() {
    let mut manager = BufferManager::new();
    // The byte at the bound lands inside a two-byte character, so a naive cut
    // would panic; capture must walk back to a boundary.
    let text = format!("{}é", "a".repeat(MAX_RECOVERED_BUFFER_BYTES - 1));
    manager.active_buffer_mut().editor.set_text(&text);

    let journal = RecoveryJournal::from_buffers(&manager, "s-large", false);
    let buffer = &journal.buffers[0];
    assert_eq!(manager.active_buffer().editor.text(), text);
    assert!(!manager.active_buffer().editor.has_missing_recovery_tail());
    assert!(buffer.truncated);
    assert_eq!(buffer.sql.len(), MAX_RECOVERED_BUFFER_BYTES - 1);
    assert_eq!(journal.truncated_buffer_count(), 1);
    assert!(buffer.sql.is_char_boundary(buffer.sql.len()));
}

#[test]
fn checkpointing_an_edited_recovered_prefix_keeps_its_missing_tail() {
    let mut manager = BufferManager::new();
    manager.active_buffer_mut().editor.set_text("SELECT 123;");
    let mut journal = RecoveryJournal::from_buffers(&manager, "previous", false);
    journal.buffers[0].truncated = true;

    let mut recovered = BufferManager::new();
    assert_eq!(journal.restore_into(&mut recovered), 1);
    let unchanged = RecoveredBuffer::capture(recovered.active_buffer());
    assert!(unchanged.truncated);
    assert_eq!(unchanged.sql, "SELECT 123;");

    let editor = &mut recovered.active_buffer_mut().editor;
    editor.replace_range(7..10, "1");
    editor.move_buffer_end();
    let shortened = RecoveredBuffer::capture(recovered.active_buffer());
    assert!(shortened.truncated);
    assert_eq!(shortened.sql, "SELECT 1;");

    let before_replacement = content_signature(&recovered);
    recovered.active_buffer_mut().editor.set_text("SELECT 1;");
    assert_ne!(content_signature(&recovered), before_replacement);
    assert!(!RecoveredBuffer::capture(recovered.active_buffer()).truncated);
}

#[test]
fn a_v1_buffer_without_a_truncation_field_restores_as_complete() {
    let mut manager = BufferManager::new();
    manager.active_buffer_mut().editor.set_text("SELECT 1;");
    let journal = RecoveryJournal::from_buffers(&manager, "legacy", false);
    let mut json = serde_json::to_value(journal).expect("serialize journal");
    json["buffers"][0]
        .as_object_mut()
        .expect("buffer object")
        .remove("truncated");

    let legacy: RecoveryJournal = serde_json::from_value(json).expect("read v1 journal");
    assert_eq!(legacy.restore_into(&mut manager), 1);
    assert!(!RecoveredBuffer::capture(manager.active_buffer()).truncated);
}

#[test]
fn a_newer_journal_version_is_refused_without_deleting_it() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");
    std::fs::create_dir_all(&recovery_dir).expect("create");
    std::fs::write(
        recovery_dir.join(RECOVERY_FILE_NAME),
        r#"{"version":99,"session_id":"future","started_at":"2026-01-01T00:00:00Z","saved_at":"2026-01-01T00:00:00Z","clean_exit":false,"active_buffer_idx":0,"split_mode":"none","buffers":[]}"#,
    )
    .expect("write");

    let error = RecoveryJournal::load_from_disk(&recovery_dir).expect_err("must refuse");
    assert!(error.headline.contains("newer than this build"));
    assert!(
        recovery_dir.join(RECOVERY_FILE_NAME).exists(),
        "refusing a journal must not delete evidence"
    );
}

#[test]
fn an_oversized_journal_is_refused_by_size_before_parsing() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");
    std::fs::create_dir_all(&recovery_dir).expect("create");
    let file = std::fs::File::create(recovery_dir.join(RECOVERY_FILE_NAME)).expect("create");
    file.set_len(MAX_JOURNAL_BYTES + 1).expect("set length");

    let error = RecoveryJournal::load_from_disk(&recovery_dir).expect_err("must refuse");
    assert!(error.headline.contains("above the"));
}

#[test]
fn session_checkpoints_structure_immediately_and_throttles_typing() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let (mut session, _) = start_session(&temp_dir.path().join("recovery"));
    let mut manager = BufferManager::new();

    assert!(
        !session.checkpoint(&manager, false).expect("checkpoint"),
        "an untouched empty workspace writes nothing"
    );

    manager.active_buffer_mut().editor.set_text("SELECT 1;");
    assert!(
        session.checkpoint(&manager, false).expect("checkpoint"),
        "the first content write is immediate"
    );
    assert!(
        temp_dir
            .path()
            .join("recovery")
            .join(RECOVERY_FILE_NAME)
            .exists()
    );

    manager.active_buffer_mut().editor.set_text("SELECT 2;");
    assert!(
        !session.checkpoint(&manager, false).expect("checkpoint"),
        "typing inside the interval is throttled"
    );
    assert!(
        session
            .checkpoint(&manager, true)
            .expect("forced checkpoint"),
        "a forced checkpoint always writes"
    );

    manager.new_buffer(Some("second.sql".into()), None);
    assert!(
        session.checkpoint(&manager, false).expect("checkpoint"),
        "a structural change bypasses the throttle"
    );
}

#[test]
fn a_pending_journal_is_never_overwritten_and_finish_leaves_it_alone() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");

    let mut crashed = BufferManager::new();
    crashed
        .active_buffer_mut()
        .editor
        .set_text("SELECT 'crashed';");
    crashed.active_buffer_mut().editor.insert(' ');
    RecoveryJournal::from_buffers(&crashed, "crashed", false)
        .save_to_disk(&recovery_dir)
        .expect("seed journal");

    let (mut session, journal) = start_session(&recovery_dir);
    let journal = journal.expect("recoverable journal");
    assert_eq!(journal.session_id, "crashed");
    assert!(session.is_pending());

    let mut fresh = BufferManager::new();
    fresh.active_buffer_mut().editor.set_text("something new");
    assert!(
        !session.checkpoint(&fresh, true).expect("checkpoint"),
        "a forced checkpoint must still not clobber a pending journal"
    );
    session.finish(&fresh).expect("finish");

    let still_there = RecoveryJournal::load_from_disk(&recovery_dir)
        .expect("load")
        .expect("journal survives");
    assert_eq!(still_there.session_id, "crashed");
    assert!(
        still_there.has_recoverable_content(),
        "quitting without deciding preserves the crashed content"
    );

    session.decide();
    assert!(
        session
            .checkpoint(&fresh, true)
            .expect("checkpoint after decide")
    );
    let replaced = RecoveryJournal::load_from_disk(&recovery_dir)
        .expect("load")
        .expect("journal");
    assert_eq!(replaced.buffers[0].sql, "something new");
}

#[test]
fn startup_discards_a_clean_journal_and_reports_nothing() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");

    let mut manager = BufferManager::new();
    manager
        .active_buffer_mut()
        .editor
        .set_text("SELECT 'clean';");
    let mut journal = RecoveryJournal::from_buffers(&manager, "clean", true);
    journal.clean_exit = true;
    journal.save_to_disk(&recovery_dir).expect("seed");

    let (_session, previous) = start_session(&recovery_dir);
    assert!(previous.is_none());
    assert!(
        !recovery_dir.join(RECOVERY_FILE_NAME).exists(),
        "a clean journal is cleared at startup"
    );
}

#[test]
fn finish_marks_the_journal_clean_for_the_next_launch() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");
    let (mut session, _) = start_session(&recovery_dir);
    let mut manager = BufferManager::new();
    manager
        .active_buffer_mut()
        .editor
        .set_text("SELECT 'work';");

    session.checkpoint(&manager, true).expect("checkpoint");
    session.finish(&manager).expect("finish");

    let journal = RecoveryJournal::load_from_disk(&recovery_dir)
        .expect("load")
        .expect("journal");
    assert!(journal.clean_exit);
    assert!(!journal.has_recoverable_content());

    drop(session);
    let (_next, previous) = start_session(&recovery_dir);
    assert!(previous.is_none());
}

#[test]
fn a_disabled_session_never_touches_the_disk() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");

    assert!(matches!(
        RecoverySession::start(recovery_dir.clone(), false).expect("privacy opt-out"),
        RecoveryStartup::Disabled
    ));
    assert!(!recovery_dir.exists(), "a disabled launch creates no state");

    // A v1 journal from an earlier build has no lock sibling.
    std::fs::create_dir(&recovery_dir).expect("create directory");
    let path = recovery_dir.join(RECOVERY_FILE_NAME);
    std::fs::write(&path, b"prior checkpoint").expect("seed private state");
    assert!(matches!(
        RecoverySession::start(recovery_dir.clone(), false).expect("privacy opt-out"),
        RecoveryStartup::Disabled
    ));
    assert!(!recovery_dir.join(LOCK_FILE_NAME).exists());
    assert_eq!(std::fs::read(path).expect("preserved"), b"prior checkpoint");
}

#[test]
fn simultaneous_startup_in_a_new_directory_grants_exactly_one_claim() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let dir = temp_dir.path().join("recovery");
    let barrier = std::sync::Barrier::new(2);
    let launch = || {
        barrier.wait();
        RecoverySession::start(dir.clone(), true).expect("launch")
    };
    let (left, right) = std::thread::scope(|scope| {
        let first = scope.spawn(launch);
        let second = scope.spawn(launch);
        // Both returned values keep any acquired lease until after both joins.
        (first.join().expect("first"), second.join().expect("second"))
    });
    assert!(matches!(
        (left, right),
        (RecoveryStartup::Ready(_, None), RecoveryStartup::Busy)
            | (RecoveryStartup::Busy, RecoveryStartup::Ready(_, None))
    ));
    assert!(!dir.join(RECOVERY_FILE_NAME).exists());
}

#[test]
fn an_owner_blocks_workbench_and_headless_mutation_before_the_first_checkpoint() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let dir = temp_dir.path().join("recovery");
    assert!(!discard_idle_journal(&dir).expect("absent"));
    assert!(!dir.exists());
    let (mut owner, previous) = start_session(&dir);
    assert!(previous.is_none());
    assert!(matches!(
        RecoverySession::start(dir.clone(), true).expect("second launch"),
        RecoveryStartup::Busy
    ));
    let blocked_before_checkpoint = discard_idle_journal(&dir).expect_err("busy empty slot");
    assert_eq!(blocked_before_checkpoint.kind, DiagnosticKind::Config);
    assert!(!dir.join(RECOVERY_FILE_NAME).exists());

    let mut manager = BufferManager::new();
    manager.active_buffer_mut().editor.insert('A');
    owner.checkpoint(&manager, true).expect("owned checkpoint");
    let path = dir.join(RECOVERY_FILE_NAME);
    let before = std::fs::read(&path).expect("checkpoint bytes");
    let journal = RecoveryJournal::from_buffers(&manager, "other", true);
    for error in [
        discard_idle_journal(&dir).expect_err("busy discard"),
        journal.save_to_disk(&dir).expect_err("busy replacement"),
        RecoveryJournal::mark_clean_exit(&dir).expect_err("busy clean marker"),
    ] {
        assert_eq!(error.kind, DiagnosticKind::Config);
        assert_eq!(error.headline, "session recovery slot is in use");
    }
    assert_eq!(std::fs::read(&path).expect("untouched"), before);

    drop(owner);
    assert!(dir.join(LOCK_FILE_NAME).is_file());
    let (next, previous) = start_session(&dir);
    assert_eq!(previous.expect("interrupted draft").buffers[0].sql, "A");
    drop(next);
    assert!(discard_idle_journal(&dir).expect("remove once"));
    assert!(!discard_idle_journal(&dir).expect("already gone"));
    assert!(dir.join(LOCK_FILE_NAME).is_file());
}

#[test]
fn discard_pending_retries_without_releasing_the_checkpoint_guard() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let dir = temp_dir.path().join("recovery");
    let mut manager = BufferManager::new();
    manager.active_buffer_mut().editor.insert('A');
    let original = RecoveryJournal::from_buffers(&manager, "previous", false);
    let path = original.save_to_disk(&dir).expect("seed");
    let (mut owner, previous) = start_session(&dir);
    assert!(previous.is_some());
    let saved = dir.join("held");
    std::fs::rename(&path, &saved).expect("retain original");
    std::fs::create_dir(&path).expect("induce remove error");

    let error = owner.discard_pending().expect_err("refused");
    assert_eq!(error.attempted, DISCARD_OPERATION);
    assert!(owner.is_pending());
    assert!(!owner.checkpoint(&manager, true).expect("guarded"));
    owner.finish(&manager).expect("guarded quit");

    std::fs::remove_dir(&path).expect("remove obstruction");
    std::fs::rename(saved, &path).expect("put original back");
    assert_eq!(
        RecoveryJournal::load_from_disk(&dir).expect("read"),
        Some(original)
    );
    owner.discard_pending().expect("retry");
    assert!(!owner.is_pending());
    assert!(!path.exists());
    assert!(owner.checkpoint(&manager, true).expect("resumed"));
    owner.discard_pending().expect("duplicate acknowledgement");
    assert!(
        path.exists(),
        "a late discard cannot erase the new workspace"
    );
}

#[test]
fn unreadable_startup_preserves_the_journal_and_releases_the_slot() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let dir = temp_dir.path();
    let path = dir.join(RECOVERY_FILE_NAME);
    std::fs::write(&path, b"damaged").expect("seed damaged journal");
    let error = RecoverySession::start(dir.to_owned(), true).expect_err("refuse");
    assert!(error.headline.contains("parse recovery journal"));
    assert_eq!(std::fs::read(path).expect("preserved"), b"damaged");
    assert!(discard_idle_journal(dir).expect("explicit discard after failed launch"));
}

#[test]
fn an_invalid_lock_entry_retains_the_journal_and_never_grants_ownership() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let dir = temp_dir.path();
    let journal = dir.join(RECOVERY_FILE_NAME);
    std::fs::write(&journal, b"old checkpoint").expect("seed");
    std::fs::create_dir(dir.join(LOCK_FILE_NAME)).expect("invalid lock");
    let error = RecoverySession::start(dir.to_owned(), true).expect_err("refuse lock entry");
    assert_eq!(error.kind, DiagnosticKind::Config);
    assert!(discard_idle_journal(dir).is_err());
    assert_eq!(
        std::fs::read(journal).expect("preserved"),
        b"old checkpoint"
    );
}

#[test]
fn superseded_background_checkpoint_cannot_overwrite_newer_draft_or_clean_exit() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");
    let (mut session, _) = start_session(&recovery_dir);
    let mut manager = BufferManager::new();

    // Prepare first checkpoint without writing it yet.
    manager.active_buffer_mut().editor.set_text("SELECT 'old';");
    let older = session
        .prepare_checkpoint(&manager, true)
        .expect("first checkpoint due");

    // A newer checkpoint supersedes the queued older one.
    manager.active_buffer_mut().editor.set_text("SELECT 'new';");
    let newer = session
        .prepare_checkpoint(&manager, true)
        .expect("second checkpoint due");
    assert!(newer.write().expect("write newer"));
    assert!(
        !older.write().expect("skip stale"),
        "superseded checkpoint must be skipped instead of overwriting newer state"
    );

    let on_disk = RecoveryJournal::load_from_disk(&recovery_dir)
        .expect("load")
        .expect("journal");
    assert_eq!(on_disk.buffers[0].sql, "SELECT 'new';");

    // Prepare another background checkpoint, then finish cleanly before it runs.
    manager
        .active_buffer_mut()
        .editor
        .set_text("SELECT 'late';");
    let late = session
        .prepare_checkpoint(&manager, true)
        .expect("third checkpoint due");
    session.finish(&manager).expect("clean exit");
    assert!(
        !late.write().expect("skip after finish"),
        "a late background checkpoint must never overwrite clean_exit"
    );

    let clean = RecoveryJournal::load_from_disk(&recovery_dir)
        .expect("load")
        .expect("journal");
    assert!(clean.clean_exit);
    assert!(!clean.has_recoverable_content());
}

#[test]
fn cached_journal_presence_still_checkpoints_when_buffer_is_cleared_back_to_empty() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");
    let (mut session, _) = start_session(&recovery_dir);
    let mut manager = BufferManager::new();

    // Empty workspace with no journal on disk produces nothing.
    assert!(session.prepare_checkpoint(&manager, false).is_none());

    // Write non-empty content via background checkpoint path.
    manager
        .active_buffer_mut()
        .editor
        .set_text("SELECT 'draft';");
    let first = session
        .prepare_checkpoint(&manager, false)
        .expect("first write");
    assert!(first.write().expect("write"));

    // Clearing the buffer back to empty must still checkpoint so the stale draft
    // on disk is replaced.
    manager.active_buffer_mut().editor.set_text("");
    let cleared = session
        .prepare_checkpoint(&manager, true)
        .expect("cleared workspace must update existing journal");
    assert!(cleared.write().expect("write cleared"));

    let on_disk = RecoveryJournal::load_from_disk(&recovery_dir)
        .expect("load")
        .expect("journal");
    assert_eq!(on_disk.buffers[0].sql, "");
    assert!(!on_disk.has_recoverable_content());
}

#[test]
fn concurrent_background_checkpoints_serialize_cleanly_without_leaving_temp_files() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");
    let (mut session, _) = start_session(&recovery_dir);
    let mut manager = BufferManager::new();

    let mut pending = Vec::new();
    for i in 0..8 {
        manager
            .active_buffer_mut()
            .editor
            .set_text(format!("SELECT {i};"));
        pending.push(
            session
                .prepare_checkpoint(&manager, true)
                .expect("forced checkpoint"),
        );
    }

    let barrier = std::sync::Barrier::new(pending.len());
    std::thread::scope(|scope| {
        for checkpoint in pending {
            let barrier = &barrier;
            scope.spawn(move || {
                barrier.wait();
                checkpoint.write().expect("serialized write")
            });
        }
    });

    let loaded = RecoveryJournal::load_from_disk(&recovery_dir)
        .expect("load")
        .expect("journal");
    assert_eq!(loaded.buffers[0].sql, "SELECT 7;");
    assert_eq!(
        std::fs::read_dir(&recovery_dir)
            .expect("read dir")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name())
            .filter(|name| name != LOCK_FILE_NAME && name != RECOVERY_FILE_NAME)
            .count(),
        0,
        "serialized atomic writes must leave no temporary siblings"
    );
}

#[test]
fn discarding_a_pending_journal_on_an_empty_workspace_does_not_recreate_it() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");

    let mut crashed = BufferManager::new();
    crashed
        .active_buffer_mut()
        .editor
        .set_text("SELECT 'crashed';");
    crashed.active_buffer_mut().editor.insert(' ');
    let path = RecoveryJournal::from_buffers(&crashed, "crashed", false)
        .save_to_disk(&recovery_dir)
        .expect("seed journal");

    let (mut session, previous) = start_session(&recovery_dir);
    assert!(previous.is_some());

    // First verify an error path in discard_pending does not advance latest_seq
    // past completed_seq.
    let saved = recovery_dir.join("held");
    std::fs::rename(&path, &saved).expect("retain original");
    std::fs::create_dir(&path).expect("induce remove error");
    assert!(session.discard_pending().is_err());
    std::fs::remove_dir(&path).expect("remove obstruction");
    std::fs::rename(&saved, &path).expect("restore original");

    session.discard_pending().expect("discard pending");
    assert!(!path.exists());

    let empty = BufferManager::new();
    assert!(
        session.prepare_checkpoint(&empty, false).is_none(),
        "discard_pending must not leave latest_seq > completed_seq and recreate an empty journal"
    );
    assert!(
        !session.checkpoint(&empty, false).expect("checkpoint"),
        "synchronous checkpoint on empty workspace after discard must write nothing"
    );
    assert!(!path.exists());
}

#[test]
fn qa_dropped_pending_checkpoint_does_not_leak_sequence_gate() {
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let recovery_dir = temp_dir.path().join("recovery");
    let (mut session, previous) = start_session(&recovery_dir);
    assert!(previous.is_none());

    let mut buffers = BufferManager::new();
    buffers.active_buffer_mut().editor.insert('A');

    let pending = session
        .prepare_checkpoint(&buffers, false)
        .expect("dirty buffer prepares checkpoint");
    drop(pending);

    let empty = BufferManager::new();
    assert!(
        session.prepare_checkpoint(&empty, false).is_none(),
        "dropping an unwritten PendingCheckpoint must advance completed_seq via Drop"
    );
    assert!(!recovery_dir.join(RECOVERY_FILE_NAME).exists());
}
