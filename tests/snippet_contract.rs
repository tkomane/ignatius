//! Acceptance contract for Feature 042: Persistent Scratchpad and Snippet Library.
//!
//! Validates both headless CLI execution (`ignatius snippet list|show|add`)
//! and TUI TEA architecture reducer operations.

#![allow(clippy::print_stderr)]

use ignatius::app::{Action, Direction, Effect, Focus, Message, Model, update};
use ignatius::buffer::MAX_EDITOR_BUFFERS;
use ignatius::connection::Environment;
use ignatius::postgres::{SessionInfo, TlsState};
use ignatius::snippet::{SnippetCategory, SnippetLibrary};
use std::path::Path;
use std::process::{Command, Output};

fn binary(temp_dir: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ignatius"));
    command.env("IGNATIUS_CONFIG_DIR", temp_dir);
    command.env("IGNATIUS_DATA_DIR", temp_dir.join("data"));
    command.env_remove("IGNATIUS_LOG");
    for key in [
        "PGHOST",
        "PGPORT",
        "PGDATABASE",
        "PGUSER",
        "PGPASSWORD",
        "PGSERVICE",
        "PGSSLMODE",
    ] {
        command.env_remove(key);
    }
    command
}

fn temp_config_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("ignatius-snippet-test-")
        .tempdir()
        .expect("create temp config dir")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("process exited normally")
}

fn connected_model() -> Model {
    let mut model = Model::new(100);
    update(
        &mut model,
        Message::Connected(Box::new(SessionInfo {
            target: "local@localhost:5432/orders".to_owned(),
            database: "orders".to_owned(),
            user: "app".to_owned(),
            server_version: "18.4".to_owned(),
            backend_pid: "t042".to_owned(),
            search_path: "public".to_owned(),
            read_only: false,
            tls: TlsState::Disabled,
            environment: Environment::Local,
            statement_timeout: None,
            lock_timeout: None,
            idle_in_transaction_session_timeout: None,
        })),
    );
    model
}

fn open_snippets(model: &mut Model, library: SnippetLibrary) {
    let effects = update(model, Message::Action(Action::SnippetLibrary));
    let [Effect::ListSnippets(request)] = effects.as_slice() else {
        panic!("expected a snippet listing request: {effects:?}");
    };
    update(
        model,
        Message::SnippetsListed {
            request: *request,
            library: Box::new(library),
        },
    );
}

fn load_user_snippet(directory: &Path, body: &str) -> SnippetLibrary {
    let header = "-- Title: Fixture\r\n-- Description: Test body\r\n-- Category: User\r\n\r\n";
    std::fs::write(directory.join("fixture.sql"), format!("{header}{body}")).unwrap();
    let mut library = SnippetLibrary::new();
    library.load_user_directory(directory);
    library.category_filter = SnippetCategory::User;
    library
}

#[test]
fn cli_snippet_list_table_and_json() {
    let temp_dir = temp_config_dir();

    // 1. Table output (default)
    let output = binary(temp_dir.path())
        .arg("snippet")
        .arg("list")
        .output()
        .expect("run snippet list");
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    let out = stdout(&output);
    assert!(out.contains("NAME"), "table header missing");
    assert!(out.contains("CATEGORY"), "table header missing");
    assert!(out.contains("BUILTIN"), "table header missing");
    assert!(out.contains("cache-hit-ratio"), "built-in missing");
    assert!(out.contains("active-locks"), "built-in missing");
    assert!(out.contains("table-sizes"), "built-in missing");

    // 2. JSON output
    let output = binary(temp_dir.path())
        .arg("snippet")
        .arg("list")
        .arg("--format")
        .arg("json")
        .output()
        .expect("run snippet list json");
    assert_eq!(code(&output), 0);
    let json_val: serde_json::Value =
        serde_json::from_str(&stdout(&output)).expect("valid json output");
    assert!(json_val.is_array());
    let arr = json_val.as_array().unwrap();
    assert!(
        arr.len() >= 8,
        "expected at least 8 curated built-in snippets"
    );
    assert!(
        arr.iter()
            .any(|s| s["id"] == "cache-hit-ratio" && s["is_builtin"] == true)
    );

    // 3. Category filter
    let output = binary(temp_dir.path())
        .arg("snippet")
        .arg("list")
        .arg("--category")
        .arg("admin")
        .output()
        .expect("run snippet list admin");
    assert_eq!(code(&output), 0);
    let admin_out = stdout(&output);
    assert!(admin_out.contains("kill-idle-tx"));
    assert!(!admin_out.contains("cache-hit-ratio"));
}

#[test]
fn cli_snippet_show_sql_and_json() {
    let temp_dir = temp_config_dir();

    // 1. Show SQL (default format)
    let output = binary(temp_dir.path())
        .arg("snippet")
        .arg("show")
        .arg("cache-hit-ratio")
        .output()
        .expect("run snippet show");
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    let out = stdout(&output);
    assert!(out.contains("SELECT"));
    assert!(out.contains("pg_statio_user_indexes"));

    // 2. Show JSON
    let output = binary(temp_dir.path())
        .arg("snippet")
        .arg("show")
        .arg("cache-hit-ratio")
        .arg("--format")
        .arg("json")
        .output()
        .expect("run snippet show json");
    assert_eq!(code(&output), 0);
    let json_val: serde_json::Value =
        serde_json::from_str(&stdout(&output)).expect("valid json output");
    assert_eq!(json_val["id"], "cache-hit-ratio");
    assert_eq!(json_val["category"], "performance");
    assert_eq!(json_val["is_builtin"], true);

    // 3. Unknown snippet reports usage error (exit code 2)
    let output = binary(temp_dir.path())
        .arg("snippet")
        .arg("show")
        .arg("nonexistent-snippet")
        .output()
        .expect("run snippet show nonexistent");
    assert_eq!(code(&output), 2);
    let err = stderr(&output);
    assert!(err.contains("nonexistent-snippet"));
}

#[test]
fn cli_snippet_add_user_snippet_and_persist() {
    let temp_dir = temp_config_dir();

    // 1. Add user snippet via CLI
    let output = binary(temp_dir.path())
        .arg("snippet")
        .arg("add")
        .arg("my-daily-report")
        .arg("--title")
        .arg("Daily Executive Summary")
        .arg("--description")
        .arg("Aggregates daily sales and orders.")
        .arg("--sql")
        .arg("SELECT date_trunc('day', created_at) AS day, count(*) FROM orders GROUP BY 1;")
        .output()
        .expect("run snippet add");
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    let err = stderr(&output);
    assert!(err.contains("Saved snippet 'my-daily-report'"));

    // Verify file exists on disk
    let snippet_file = temp_dir.path().join("snippets").join("my-daily-report.sql");
    assert!(snippet_file.exists(), "snippet file was not persisted");

    // 2. Show the newly added snippet
    let output = binary(temp_dir.path())
        .arg("snippet")
        .arg("show")
        .arg("my-daily-report")
        .output()
        .expect("run snippet show user snippet");
    assert_eq!(code(&output), 0);
    assert!(stdout(&output).contains("SELECT date_trunc('day', created_at)"));

    // 3. List with user category
    let output = binary(temp_dir.path())
        .arg("snippet")
        .arg("list")
        .arg("--category")
        .arg("user")
        .output()
        .expect("run snippet list user");
    assert_eq!(code(&output), 0);
    let out = stdout(&output);
    assert!(out.contains("my-daily-report"));
    assert!(out.contains("Daily Executive Summary"));
}

#[test]
fn cli_snippet_add_replaces_a_snippet_only_with_force() {
    let temp_dir = temp_config_dir();
    let add = |name: &str, sql: &str, extra: &[&str]| {
        binary(temp_dir.path())
            .args(["snippet", "add", name, "--sql", sql])
            .args(extra)
            .output()
            .expect("run snippet add")
    };
    let file = temp_dir.path().join("snippets").join("month-end.sql");
    assert_eq!(code(&add("month-end", "SELECT 'first'", &[])), 0);
    let first = std::fs::read(&file).unwrap();

    // The same file, also when the name is written another way.
    for name in ["month-end", "Month End"] {
        let refused = add(name, "SELECT 'second'", &[]);
        assert_eq!(code(&refused), 2, "{}", stderr(&refused));
        assert!(
            stderr(&refused).contains("snippet 'month-end' already exists"),
            "{}",
            stderr(&refused)
        );
        assert!(stderr(&refused).contains("--force"), "{}", stderr(&refused));
        assert_eq!(std::fs::read(&file).unwrap(), first);
    }

    let replaced = add("month-end", "SELECT 'second'", &["--force"]);
    assert_eq!(code(&replaced), 0, "{}", stderr(&replaced));
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(saved.contains("SELECT 'second'") && !saved.contains("first"));
}

#[test]
fn tui_snippet_overlay_navigation_and_insertion() {
    let mut model = connected_model();
    assert_eq!(model.editor.text(), "");
    assert!(model.snippet_library.is_none());

    // 1. Open snippet overlay via Action::SnippetLibrary
    open_snippets(&mut model, SnippetLibrary::new());
    assert!(model.snippet_library.is_some());

    // 2. Navigate down to second snippet
    update(&mut model, Message::Action(Action::Move(Direction::Down)));
    let state = model.snippet_library.as_ref().unwrap();
    assert_eq!(state.library.selected_idx, 1);

    // 3. Press Enter to insert into editor buffer
    update(&mut model, Message::Action(Action::Activate));
    assert!(
        model.snippet_library.is_none(),
        "overlay should close after insertion"
    );
    assert!(
        !model.editor.text().is_empty(),
        "editor text should contain inserted snippet SQL"
    );
    // Multi-buffer active buffer should be synchronized with editor
    assert_eq!(model.buffers.active_editor().text(), model.editor.text());
}

#[test]
fn tui_snippet_inserts_large_crlf_body_as_one_edit_in_the_current_file_tab() {
    const PREFIX: &str = "SELECT 'café";
    const SUFFIX: &str = "';\r\nSELECT 2;\r\n";
    let draft = format!("{PREFIX}{SUFFIX}");
    let body = format!(" \r\n{}\t\r\n", "-- vérifier\r\n".repeat(100_000));
    assert!(body.len() > ignatius::app::editor::PASTE_LIMIT_BYTES);

    let snippets = temp_config_dir();
    let files = temp_config_dir();
    let path = files.path().join("draft.sql");
    let other_path = files.path().join("other.sql");
    std::fs::write(&path, &draft).unwrap();
    std::fs::write(&other_path, "SELECT 3;\r\n").unwrap();

    let mut model = connected_model();
    model
        .buffers
        .load_files(&[path.clone(), other_path])
        .expect("load");
    model.sync_editor_from_active_buffer();
    model.editor.set_cursor(PREFIX.len());
    model.sync_active_buffer_from_editor();
    assert!(!model.editor.is_modified());
    let tab = model.buffers.active_buffer().clone();
    let other_tab = model.buffers.buffers[1].clone();
    let revision = model.editor.revision();

    open_snippets(&mut model, load_user_snippet(snippets.path(), &body));
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(model.snippet_library.is_none());
    assert_eq!(model.focus, Focus::Editor);
    assert_eq!(model.buffers.count(), 2);
    assert_eq!(model.buffers.active_idx, 0);
    assert_eq!(model.buffers.buffers[1], other_tab);
    assert_eq!(model.buffers.active_buffer().id, tab.id);
    assert_eq!(model.buffers.active_buffer().title, tab.title);
    assert_eq!(model.buffers.active_buffer().file_path, Some(path.clone()));
    assert!(model.editor.is_modified());
    assert_eq!(model.editor.revision(), revision + 1);
    assert!(model.buffers.active_editor() == &model.editor);

    let inserted = format!("{PREFIX}{body}{SUFFIX}");
    let end = PREFIX.len() + body.len();
    assert_eq!(model.editor.cursor(), end);
    assert!(model.editor.text() == inserted, "inserted bytes changed");
    assert_eq!(std::fs::read_to_string(path).unwrap(), draft);

    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!(
        (model.editor.text(), model.editor.cursor()),
        (draft.as_str(), PREFIX.len())
    );
    assert!(update(&mut model, Message::Action(Action::Redo)).is_empty());
    assert_eq!(model.editor.cursor(), end);
    assert!(
        model.editor.text() == inserted,
        "redo changed the inserted bytes"
    );
}

#[test]
fn tui_snippet_preserves_whitespace_only_draft_and_body() {
    let directory = temp_config_dir();
    let mut model = connected_model();
    model.editor.set_text(" \r\n ");
    model.editor.set_cursor(3);
    model.sync_active_buffer_from_editor();
    let revision = model.editor.revision();

    open_snippets(&mut model, load_user_snippet(directory.path(), "\t\r\n"));
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(model.snippet_library.is_none());
    assert_eq!(model.editor.text(), " \r\n\t\r\n ");
    assert_eq!(model.editor.cursor(), 6);
    assert_eq!(model.editor.revision(), revision + 1);
    assert!(model.editor.is_modified());
    assert_eq!(model.buffers.active_editor(), &model.editor);
    assert!(update(&mut model, Message::Action(Action::Undo)).is_empty());
    assert_eq!((model.editor.text(), model.editor.cursor()), (" \r\n ", 3));
}

#[test]
fn tui_empty_snippet_keeps_selection_and_editor_without_an_edit() {
    let directory = temp_config_dir();
    let mut model = connected_model();
    model.editor.set_text("SELECT 1;");
    model.editor.set_cursor(7);
    model.sync_active_buffer_from_editor();
    model.focus = Focus::Results;
    let buffers = model.buffers.clone();
    let library = load_user_snippet(directory.path(), "");
    open_snippets(&mut model, library.clone());

    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    let state = model.snippet_library.as_ref().unwrap();
    assert_eq!(state.library, library);
    assert_eq!(state.status_message.as_deref(), Some("Snippet has no text"));
    assert_eq!(model.focus, Focus::Results);
    assert_eq!(model.buffers, buffers);
    assert_eq!(model.editor, *buffers.active_editor());
}

#[test]
fn tui_snippet_new_tab_at_capacity_keeps_selection_and_allows_insertion() {
    let mut model = connected_model();
    for _ in 1..(MAX_EDITOR_BUFFERS - 1) {
        assert!(update(&mut model, Message::Action(Action::NewEditorBuffer)).is_empty());
    }
    let previous_tabs = model.buffers.buffers.clone();
    let library = SnippetLibrary::new();
    let first_snippet = library.selected_snippet().unwrap();
    open_snippets(&mut model, library.clone());
    assert!(update(&mut model, Message::Action(Action::Insert('n'))).is_empty());
    assert!(model.snippet_library.is_none());
    assert_eq!(model.buffers.count(), MAX_EDITOR_BUFFERS);
    assert_eq!(model.buffers.active_idx, MAX_EDITOR_BUFFERS - 1);
    assert_eq!(model.editor.text(), first_snippet.sql);
    assert_eq!(
        model.buffers.buffers[..MAX_EDITOR_BUFFERS - 1],
        previous_tabs
    );

    model.editor.set_cursor(0);
    model.sync_active_buffer_from_editor();
    model.focus = Focus::Results;
    let buffers = model.buffers.clone();
    open_snippets(&mut model, library);
    assert!(update(&mut model, Message::Action(Action::Move(Direction::Down))).is_empty());
    let selected = model.snippet_library.as_ref().unwrap().library.clone();
    let second_snippet = selected.selected_snippet().unwrap();
    assert!(update(&mut model, Message::Action(Action::Insert('n'))).is_empty());
    let state = model.snippet_library.as_ref().unwrap();
    assert_eq!(state.library, selected);
    assert_eq!(
        state.status_message.as_deref(),
        Some("Close a tab to open a snippet")
    );
    assert_eq!(model.focus, Focus::Results);
    assert_eq!(model.buffers, buffers);
    assert_eq!(model.editor, *buffers.active_editor());

    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(model.snippet_library.is_none());
    assert_eq!(model.focus, Focus::Editor);
    assert_eq!(model.buffers.count(), MAX_EDITOR_BUFFERS);
    assert_eq!(model.buffers.active_buffer().id, buffers.active_buffer().id);
    assert_eq!(model.editor.cursor(), second_snippet.sql.len());
    assert_eq!(
        model.editor.text(),
        format!("{}{}", second_snippet.sql, buffers.active_editor().text())
    );
}

#[test]
fn tui_snippet_removal_waits_for_confirmation_and_storage_acknowledgement() {
    use ignatius::diagnostics::{Diagnostic, DiagnosticKind};
    use ignatius::snippet::{capture_editor, remove_reviewed};

    let directory = temp_config_dir();
    let original = capture_editor(directory.path(), "SELECT 7;").unwrap();
    let path = original.path.as_ref().unwrap();
    let mut library = SnippetLibrary::new();
    library.snippets.push(original.clone());
    library.category_filter = SnippetCategory::User;
    let mut model = connected_model();
    open_snippets(&mut model, library);

    assert!(update(&mut model, Message::Action(Action::Insert('d'))).is_empty());
    assert!(path.is_file());
    assert!(update(&mut model, Message::Action(Action::Dismiss)).is_empty());
    assert!(
        model
            .snippet_library
            .as_ref()
            .unwrap()
            .pending_remove
            .is_none()
    );
    assert!(path.is_file());

    for fail in [true, false] {
        assert!(update(&mut model, Message::Action(Action::Insert('d'))).is_empty());
        let effects = update(&mut model, Message::Action(Action::Activate));
        let [
            Effect::RemoveSnippet {
                request,
                id,
                path: selected,
                version,
            },
        ] = effects.as_slice()
        else {
            panic!("expected one reviewed removal: {effects:?}");
        };
        assert_eq!(id, &original.id);
        assert_eq!(selected, path);
        assert_eq!(Some(*version), original.version);
        assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
        let result = if fail {
            Err(Diagnostic::new(
                DiagnosticKind::Usage,
                "Move denied",
                "removing snippet",
            ))
        } else {
            remove_reviewed(directory.path(), id, selected, *version)
        };
        update(
            &mut model,
            Message::SnippetRemoved {
                request: *request,
                id: id.clone(),
                result: Box::new(result),
            },
        );
        let state = model.snippet_library.as_ref().unwrap();
        assert_eq!(state.library.selected_snippet().is_some(), fail);
        assert_eq!(path.is_file(), fail);
        if fail {
            assert_eq!(state.status_message.as_deref(), Some("Move denied"));
        }
    }
    assert!(path.with_extension("sql.removed").is_file());
}

#[test]
fn tui_snippet_removal_waits_for_a_frame_showing_the_full_filename() {
    let directory = temp_config_dir();
    let id = format!("{}north", "quarterly-financial-reporting-".repeat(6));
    let path = directory.path().join(format!("{id}.sql"));
    std::fs::write(&path, "SELECT 1;\n").unwrap();
    let mut library = SnippetLibrary::new();
    library.load_user_directory(directory.path());
    library.category_filter = SnippetCategory::User;
    let mut model = connected_model();
    open_snippets(&mut model, library);

    update(&mut model, Message::Resized(40, 8));
    update(&mut model, Message::Action(Action::Insert('d')));
    assert!(update(&mut model, Message::Action(Action::Activate)).is_empty());
    assert!(
        update(
            &mut model,
            Message::InputAtSize {
                action: Action::Activate,
                columns: 120,
                rows: 32
            }
        )
        .is_empty()
    );
    let effects = update(&mut model, Message::Action(Action::Activate));
    assert!(
        matches!(effects.as_slice(), [Effect::RemoveSnippet { id: reviewed, path: selected, .. }] if reviewed == &id && selected == &path)
    );
}
