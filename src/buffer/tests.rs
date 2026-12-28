use super::*;

#[test]
fn initial_buffer_manager_has_one_default_buffer() {
    let mgr = BufferManager::new();
    assert_eq!(mgr.count(), 1);
    assert_eq!(mgr.active_idx, 0);
    assert_eq!(mgr.active_buffer().title, "buffer-1.sql");
    assert_eq!(mgr.active_buffer().editor.text(), "");
    assert_eq!(mgr.split_mode, EditorSplitMode::None);
    assert_eq!(mgr.secondary_buffer(), None);
}

#[test]
fn new_buffer_creates_and_focuses() {
    let mut mgr = BufferManager::new();
    let idx2 = mgr.new_buffer(
        Some("migration.sql".to_string()),
        Some("CREATE TABLE foo();".to_string()),
    );
    assert_eq!(idx2, 1);
    assert_eq!(mgr.count(), 2);
    assert_eq!(mgr.active_idx, 1);
    assert_eq!(mgr.active_buffer().title, "migration.sql");
    assert_eq!(mgr.active_buffer().editor.text(), "CREATE TABLE foo();");
}

#[test]
fn buffer_manager_caps_at_maximum() {
    let mut mgr = BufferManager::new();
    for i in 2..=MAX_EDITOR_BUFFERS {
        mgr.new_buffer(Some(format!("test-{i}.sql")), None);
    }
    assert_eq!(mgr.count(), MAX_EDITOR_BUFFERS);

    // Attempting to exceed max buffers
    let current_idx = mgr.active_idx;
    let overflow_idx = mgr.new_buffer(Some("overflow.sql".to_string()), None);
    assert_eq!(overflow_idx, current_idx);
    assert_eq!(mgr.count(), MAX_EDITOR_BUFFERS);
}

#[test]
fn buffer_navigation_next_and_prev_cycles() {
    let mut mgr = BufferManager::new();
    mgr.new_buffer(Some("buf2.sql".to_string()), None);
    mgr.new_buffer(Some("buf3.sql".to_string()), None);
    assert_eq!(mgr.count(), 3);
    assert_eq!(mgr.active_idx, 2);

    mgr.next_buffer();
    assert_eq!(mgr.active_idx, 0);

    mgr.next_buffer();
    assert_eq!(mgr.active_idx, 1);

    mgr.prev_buffer();
    assert_eq!(mgr.active_idx, 0);

    mgr.prev_buffer();
    assert_eq!(mgr.active_idx, 2);
}

#[test]
fn close_buffer_resets_last_remaining() {
    let mut mgr = BufferManager::new();
    mgr.active_buffer_mut().editor = Editor::with_text("SELECT 1;");
    assert_eq!(mgr.active_buffer().editor.text(), "SELECT 1;");

    let closed = mgr.close_active();
    assert!(closed);
    assert_eq!(mgr.count(), 1);
    assert_eq!(mgr.active_idx, 0);
    assert_eq!(mgr.active_buffer().editor.text(), "");
}

#[test]
fn close_buffer_removes_and_adjusts_active() {
    let mut mgr = BufferManager::new();
    mgr.new_buffer(Some("b2.sql".to_string()), None);
    mgr.new_buffer(Some("b3.sql".to_string()), None);
    assert_eq!(mgr.active_idx, 2);

    mgr.close_active();
    assert_eq!(mgr.count(), 2);
    assert_eq!(mgr.active_idx, 1);
    assert_eq!(mgr.active_buffer().title, "b2.sql");
}

#[test]
fn split_mode_cycling_with_multiple_buffers() {
    let mut mgr = BufferManager::new();
    // Cannot split with only 1 buffer
    mgr.cycle_split_mode();
    assert_eq!(mgr.split_mode, EditorSplitMode::None);

    mgr.new_buffer(Some("b2.sql".to_string()), None);
    assert_eq!(mgr.active_idx, 1);

    mgr.cycle_split_mode();
    assert_eq!(mgr.split_mode, EditorSplitMode::Vertical);
    assert_eq!(mgr.secondary_idx, Some(0));
    assert_eq!(
        mgr.secondary_buffer().map(|b| b.title.as_str()),
        Some("buffer-1.sql")
    );

    mgr.cycle_split_mode();
    assert_eq!(mgr.split_mode, EditorSplitMode::Horizontal);
    assert_eq!(mgr.secondary_idx, Some(0));

    mgr.cycle_split_mode();
    assert_eq!(mgr.split_mode, EditorSplitMode::None);
    assert_eq!(mgr.secondary_buffer(), None);
}

#[test]
fn editor_buffer_display_label() {
    let mut buf = EditorBuffer::new(1, "scratch.sql", None);
    assert_eq!(buf.display_label(), "scratch.sql");

    buf.editor.insert('S');
    assert_eq!(buf.display_label(), "scratch.sql *");
}

#[test]
fn load_files_preloads_buffers() {
    let mut mgr = BufferManager::new();
    let temp_dir = tempfile::tempdir().expect("tempdir");
    let file1 = temp_dir.path().join("first.sql");
    let file2 = temp_dir.path().join("second.sql");

    std::fs::write(&file1, "SELECT 100;").expect("write file1");
    std::fs::write(&file2, "SELECT 200;").expect("write file2");

    mgr.load_files(&[file1.clone(), file2.clone()])
        .expect("load");

    assert_eq!(mgr.count(), 2);
    assert_eq!(mgr.active_idx, 0);
    assert_eq!(mgr.buffers[0].title, "first.sql");
    assert_eq!(mgr.buffers[0].editor.text(), "SELECT 100;");
    assert_eq!(mgr.buffers[0].file_path, Some(file1));

    assert_eq!(mgr.buffers[1].title, "second.sql");
    assert_eq!(mgr.buffers[1].editor.text(), "SELECT 200;");
    assert_eq!(mgr.buffers[1].file_path, Some(file2));
}

#[test]
fn pinning_prevents_closing_lone_or_multi_buffer_until_unpinned() {
    let mut mgr = BufferManager::new();
    assert!(!mgr.active_buffer().pinned);
    mgr.active_buffer_mut().editor = Editor::with_text("SELECT 'keep';");

    assert!(mgr.toggle_pin_active());
    assert!(mgr.active_buffer().pinned);
    assert!(!mgr.close_active(), "pinned lone buffer must refuse close");
    assert_eq!(mgr.count(), 1);
    assert_eq!(mgr.active_buffer().editor.text(), "SELECT 'keep';");

    mgr.new_buffer(Some("tab2.sql".into()), Some("SELECT 2;".into()));
    assert!(!mgr.active_buffer().pinned);
    mgr.switch_to(0);
    assert!(
        !mgr.close_active(),
        "pinned tab in multi-buffer must refuse close"
    );
    assert_eq!(mgr.count(), 2);
    assert_eq!(mgr.active_idx, 0);

    assert!(!mgr.toggle_pin_active());
    assert!(!mgr.active_buffer().pinned);
    assert!(mgr.close_active(), "unpinned buffer closes normally");
    assert_eq!(mgr.count(), 1);
    assert_eq!(mgr.active_buffer().title, "tab2.sql");
}

#[test]
fn rename_active_sanitizes_trims_caps_and_refuses_empty() {
    let mut mgr = BufferManager::new();
    assert!(mgr.rename_active("  orders_audit.sql  "));
    assert_eq!(mgr.active_buffer().title, "orders_audit.sql");

    // Control and bidi characters are stripped cleanly.
    assert!(mgr.rename_active("safe\x1b\n\u{202e}_tab"));
    assert_eq!(mgr.active_buffer().title, "safe_tab");

    // Titles longer than MAX_BUFFER_TITLE_CHARS are capped at 48 characters.
    let overlong = "a".repeat(80);
    assert!(mgr.rename_active(&overlong));
    assert_eq!(
        mgr.active_buffer().title.chars().count(),
        MAX_BUFFER_TITLE_CHARS
    );

    // Empty, whitespace-only, or control-only titles are refused without altering title.
    let current = mgr.active_buffer().title.clone();
    assert!(!mgr.rename_active("   "));
    assert!(!mgr.rename_active("\x1b\n\t\u{202e}"));
    assert_eq!(mgr.active_buffer().title, current);
}

#[test]
fn switch_to_id_duplicate_active_and_close_others_keep_invariants() {
    let mut mgr = BufferManager::new();
    mgr.active_buffer_mut().editor = crate::app::editor::Editor::with_text("SELECT 1;");
    mgr.active_buffer_mut().editor.set_cursor(4);
    mgr.active_buffer_mut().file_path = Some(PathBuf::from("/tmp/orig.sql"));
    mgr.active_buffer_mut().saved_query_name = Some("orig".to_owned());

    // Duplicate preserves text & cursor, strips file/saved metadata, and focuses the new copy.
    let dup_idx = mgr.duplicate_active().expect("duplicate succeeds");
    assert_eq!(dup_idx, 1);
    assert_eq!(mgr.active_idx, 1);
    assert_eq!(mgr.active_buffer().title, "buffer-1.sql (copy)");
    assert_eq!(mgr.active_buffer().editor.text(), "SELECT 1;");
    assert_eq!(mgr.active_buffer().editor.cursor(), 4);
    assert!(mgr.active_buffer().file_path.is_none());
    assert!(mgr.active_buffer().saved_query_name.is_none());
    assert!(!mgr.active_buffer().pinned);

    // Pin buffer 0, create an unpinned third buffer, enable split mode on buffer 1, switch by id.
    let first_id = mgr.buffers[0].id;
    let second_id = mgr.buffers[1].id;
    mgr.switch_to(0);
    assert!(mgr.toggle_pin_active());
    mgr.new_buffer(Some("scratch-3.sql".into()), Some("SELECT 3;".into()));
    mgr.cycle_split_mode();
    assert_ne!(mgr.secondary_idx, Some(mgr.active_idx));
    assert!(mgr.switch_to_id(999_999).is_none());

    let sec_before = mgr.secondary_idx.expect("split secondary");
    let sec_id = mgr.buffers[sec_before].id;
    assert_eq!(mgr.switch_to_id(sec_id), Some(sec_before));
    assert_ne!(mgr.secondary_idx, Some(mgr.active_idx));

    // close_others on active buffer 1 keeps active buffer 1 and pinned buffer 0, closes scratch-3.
    mgr.switch_to_id(second_id);
    assert_eq!(mgr.close_others(), (1, 1));
    assert_eq!(mgr.count(), 2);
    assert!(mgr.buffers.iter().any(|b| b.id == first_id));
    assert_eq!(mgr.active_buffer().id, second_id);

    // Duplicating refuses once MAX_EDITOR_BUFFERS tabs are open.
    while mgr.count() < MAX_EDITOR_BUFFERS {
        mgr.new_buffer(None, None);
    }
    assert!(mgr.duplicate_active().is_none());
}

#[test]
fn closing_a_tab_leaves_the_other_pane_on_its_own() {
    let mut mgr = BufferManager::new();
    for name in ["b.sql", "c.sql", "d.sql"] {
        mgr.new_buffer(Some(name.to_owned()), None);
    }
    let shown = |mgr: &BufferManager| mgr.secondary_buffer().map(|buffer| buffer.title.clone());
    mgr.split_mode = EditorSplitMode::Vertical;
    mgr.secondary_idx = Some(2);
    mgr.active_idx = 0;
    assert_eq!(shown(&mgr).as_deref(), Some("c.sql"));
    mgr.close_active();
    assert_eq!(shown(&mgr).as_deref(), Some("c.sql"));

    while mgr.count() > 1 {
        mgr.close_active();
    }
    assert_eq!(mgr.split_mode, EditorSplitMode::None);
    assert_eq!(shown(&mgr), None);
}

#[test]
fn a_file_that_cannot_be_read_is_not_an_empty_buffer() {
    let dir = tempfile::tempdir().expect("tempdir");
    let missing = dir.path().join("missing.sql");
    let binary = dir.path().join("latin1.sql");
    std::fs::write(&binary, b"SELECT 'caf\xe9'").expect("write");
    for path in [missing, binary] {
        let refused = BufferManager::new()
            .load_files(std::slice::from_ref(&path))
            .expect_err("no such text");
        assert!(refused.headline.contains(&path.display().to_string()));
    }
    let file = dir.path().join("one.sql");
    std::fs::write(&file, "SELECT 1").expect("write");
    let mut mgr = BufferManager::new();
    let most = vec![file; MAX_EDITOR_BUFFERS + 1];
    assert!(mgr.load_files(&most).is_err());
    mgr.load_files(&most[1..]).expect("as many as fit");
    assert_eq!(mgr.count(), MAX_EDITOR_BUFFERS);
}
