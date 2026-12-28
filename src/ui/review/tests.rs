use super::*;
use crate::app::model::{ParameterPrompt, PendingRun};
use crate::config::Density;

fn minimum_model(kind: Kind, density: Density) -> Model {
    use crate::app::{Message, update};
    let mut model = Model::new(100);
    model.presentation = model.presentation.clone().with_density(density);
    model.connection =
        crate::app::model::ConnectionState::Connected(Box::new(crate::postgres::SessionInfo {
            target: "audit@localhost:55432/orders".into(),
            database: "orders".into(),
            user: "audit".into(),
            server_version: "18.6".into(),
            backend_pid: "123".into(),
            search_path: "public".into(),
            read_only: false,
            tls: crate::postgres::TlsState::Disabled,
            environment: if kind == Kind::Production {
                crate::connection::Environment::Production
            } else {
                crate::connection::Environment::Local
            },
            statement_timeout: None,
            lock_timeout: None,
            idle_in_transaction_session_timeout: None,
        }));
    model.editor.set_text(if kind == Kind::Parameter {
        "SELECT :note;"
    } else {
        "TRUNCATE orders;"
    });
    assert!(update(&mut model, Message::Action(Action::RunBuffer)).is_empty());
    for character in (if kind == Kind::Parameter {
        "synthetic"
    } else {
        "orders"
    })
    .chars()
    {
        assert!(update(&mut model, Message::Action(Action::Insert(character))).is_empty());
    }
    update(&mut model, Message::Resized(40, 8));
    model
}

fn painted(model: &Model, keymap: &crate::ui::Keymap) -> ratatui::buffer::Buffer {
    let area = Rect::new(0, 0, model.size.0, model.size.1);
    let mut buffer = ratatui::buffer::Buffer::empty(area);
    crate::ui::layout::render(model, keymap, area, &mut buffer);
    buffer
}

fn text_in(buffer: &ratatui::buffer::Buffer, area: Rect) -> String {
    let mut selected = ratatui::buffer::Buffer::empty(area);
    for y in area.y..area.bottom() {
        for x in area.x..area.right() {
            selected[(x, y)] = buffer[(x, y)].clone();
        }
    }
    crate::ui::layout::buffer_to_string(&selected)
}

fn minimum_input_and_review(kind: Kind) {
    use crate::app::{Message, update};
    for density in [Density::Comfortable, Density::Compact] {
        let mut model = minimum_model(kind, density);
        let initial = view(&model, kind, 40, 8);
        let buffer = painted(&model, &crate::ui::Keymap::new());
        assert!(
            initial.usable && initial.body.height >= 2,
            "{kind:?} {density:?}\n{}",
            crate::ui::layout::buffer_to_string(&buffer)
        );
        assert!(!initial.ready);
        let field = text_in(&buffer, initial.input_area.unwrap());
        if kind == Kind::Parameter {
            assert!(
                field.contains("Value:") && (field.contains('*') || field.contains('\u{2022}'))
            );
            assert!(!field.contains("synthetic"));
        } else {
            assert!(field.contains("Name: orders"));
        }
        let rail = text_in(&buffer, initial.rail_area);
        for row in &initial.rail {
            assert!(rail.contains(row.trim_end()));
        }
        assert!(initial.rail.concat().contains("Enter/Ctrl+R blocked"));
        assert!(initial.rail.concat().contains("Esc to cancel"));
        for action in [Action::Activate, Action::RunBuffer] {
            assert!(update(&mut model, Message::Action(action)).is_empty());
        }
        let complete = initial
            .rows
            .iter()
            .map(|row| row.text.as_str())
            .collect::<String>();
        if kind == Kind::Parameter {
            assert!(complete.contains("Parameter 1 of 1: :note"));
            assert!(
                complete.contains("literal text data") && complete.contains("nowhere in history")
            );
        } else {
            assert!(
                complete.contains("[PROD]")
                    && complete.contains("database name to continue: orders")
            );
            assert!(complete.contains("Database permissions are the real control"));
        }
        let mut visited = std::collections::BTreeSet::new();
        loop {
            let current = view(&model, kind, 40, 8);
            let current_buffer = painted(&model, &crate::ui::Keymap::new());
            let body = text_in(&current_buffer, current.body);
            for (index, row) in current.window().iter().enumerate() {
                assert!(body.contains(row.text.trim_end()));
                visited.insert(current.offset + index);
            }
            assert_eq!(current.body, initial.body);
            assert_eq!(current.input_area, initial.input_area);
            assert_eq!(current.rail_area, initial.rail_area);
            if current.ready {
                assert_eq!(visited.len(), current.rows.len());
                let final_rail = text_in(&current_buffer, current.rail_area);
                for row in &current.rail {
                    assert!(final_rail.contains(row.trim_end()));
                }
                assert!(current.rail.concat().contains("Esc to cancel"));
                break;
            }
            assert!(
                update(
                    &mut model,
                    Message::Action(Action::MovePage(Direction::Down))
                )
                .is_empty()
            );
        }
        let effects = update(&mut model, Message::Action(Action::Activate));
        assert!(matches!(
            (kind, effects.as_slice()),
            (
                Kind::Parameter,
                [crate::app::Effect::ExecuteParameterized { .. }]
            ) | (Kind::Production, [crate::app::Effect::Execute { .. }])
        ));
    }
}

#[test]
fn minimum_parameter_has_fixed_mask_and_two_review_rows_before_acceptance() {
    minimum_input_and_review(Kind::Parameter);
}

#[test]
fn minimum_typed_production_has_fixed_name_and_two_review_rows_before_acceptance() {
    minimum_input_and_review(Kind::Production);
}

#[test]
fn minimum_navigation_abbreviates_real_page_keys_and_preserves_other_remaps() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    for density in [Density::Comfortable, Density::Compact] {
        for (first, last, expected, first_event, last_event) in [
            (
                "alt+pageup",
                "ctrl+pagedown",
                "Alt+PgUp/Ctrl+PgDn top/end",
                KeyEvent::new(KeyCode::PageUp, KeyModifiers::ALT),
                KeyEvent::new(KeyCode::PageDown, KeyModifiers::CONTROL),
            ),
            (
                "f7",
                "f8",
                "F7/F8 top/end",
                KeyEvent::new(KeyCode::F(7), KeyModifiers::NONE),
                KeyEvent::new(KeyCode::F(8), KeyModifiers::NONE),
            ),
        ] {
            let configured = std::collections::BTreeMap::from([
                (
                    "move-line-start".into(),
                    crate::config::schema::KeySpec::One(first.into()),
                ),
                (
                    "move-line-end".into(),
                    crate::config::schema::KeySpec::One(last.into()),
                ),
            ]);
            let keymap = crate::ui::Keymap::from_config(&configured).unwrap();
            assert_eq!(keymap.resolve(&first_event), Some(Action::MoveLineStart));
            assert_eq!(keymap.resolve(&last_event), Some(Action::MoveLineEnd));
            let mut model = minimum_model(Kind::Parameter, density);
            model.keymap_snapshot = keymap.snapshot();
            model.size = (52, 12);
            let initial = view(&model, Kind::Parameter, 52, 12);
            assert!(initial.usable && !initial.ready);
            let rail = initial.rail.concat();
            assert!(rail.contains("PgUp/PgDn scroll"));
            assert!(rail.contains(expected), "{rail}");
            crate::app::update(
                &mut model,
                crate::app::Message::Action(keymap.resolve(&last_event).unwrap()),
            );
            let final_view = view(&model, Kind::Parameter, 52, 12);
            assert!(final_view.ready);
            assert_eq!(initial.body, final_view.body);
            assert_eq!(initial.rail_area, final_view.rail_area);
            let buffer = painted(&model, &keymap);
            let actual = text_in(&buffer, final_view.rail_area);
            for row in &final_view.rail {
                assert!(actual.contains(row.trim_end()));
            }
        }
    }
}

fn production(sql: &str, required: Option<&str>) -> Model {
    let mut model = Model::new(100);
    model.pending_run = Some(PendingRun {
        sql: sql.into(),
        impact: if required.is_some() {
            crate::query::Impact::Destructive
        } else {
            crate::query::Impact::Write
        },
        typed: String::new(),
        required: required.unwrap_or_default().into(),
        source: None,
    });
    model
}

#[test]
fn active_review_owner_follows_modal_precedence() {
    let mut model = production("UPDATE orders SET note = 'x'", None);
    assert_eq!(active_kind(&model), Some(Kind::Production));
    model.pending_plan = Some(crate::app::model::PendingPlan {
        sql: "SELECT 1;".into(),
        impact: crate::query::Impact::Read,
        typed: String::new(),
        required: String::new(),
    });
    assert_eq!(active_kind(&model), Some(Kind::Production));
    model.prefix_pending = true;
    assert_eq!(active_kind(&model), None);
    model.parameter_prompt = Some(ParameterPrompt::new(
        "SELECT :note".into(),
        None,
        vec!["note".into()],
    ));
    assert_eq!(active_kind(&model), Some(Kind::Parameter));
    model.password_prompt = Some(crate::app::model::PasswordPrompt::default());
    assert_eq!(active_kind(&model), None);
    model.password_prompt = None;
    model.parameter_prompt = None;
    model.prefix_pending = false;
    model.connection_details = true;
    assert_eq!(active_kind(&model), None);
    model.connection_details = false;
    model.pending_run = None;
    assert_eq!(active_kind(&model), Some(Kind::Analyze));
}

fn view(model: &Model, kind: Kind, width: u16, height: u16) -> View {
    build(
        model,
        kind,
        &model.presentation,
        Rect::new(0, 0, width, height),
    )
    .unwrap()
}

#[test]
fn stable_rail_height_survives_end_and_typed_name_eligibility() {
    let mut model = production(&format!("UPDATE {}", "x".repeat(2000)), Some("orders"));
    let first = view(&model, Kind::Production, 60, 18);
    assert!(first.usable && !first.ready);
    model.review_scroll = first.navigate(&Action::MoveLineEnd).unwrap();
    let typed_blocked = view(&model, Kind::Production, 60, 18);
    assert!(!typed_blocked.ready);
    model.pending_run.as_mut().unwrap().typed = "orders".into();
    let eligible = view(&model, Kind::Production, 60, 18);
    assert!(eligible.ready);
    assert_eq!(first.body, typed_blocked.body);
    assert_eq!(first.body, eligible.body);
    assert_eq!(first.rail_area, eligible.rail_area);
    assert_eq!(first.rail.len(), eligible.rail.len());
    assert!(eligible.rail.concat().contains("Enter/Ctrl+R to run"));
}

#[test]
fn exact_input_mask_is_bounded_without_materializing_the_answer_length() {
    for width in [16, 32, 80, 102] {
        for count in [0, 1, 10, usize::MAX] {
            let text = field(Input::Masked(count), width, &Model::new(1).presentation);
            assert!(display_width(&text) <= width, "{width} {count}: {text}");
            assert!(text.ends_with('|') || text.ends_with('\u{2588}'));
        }
    }
}

#[test]
fn body_wrapping_preserves_explicit_lines_and_escapes_controls() {
    let required = "db-界e\u{301}\x1b\u{202e}-tail";
    let mut model = production("SELECT 'first';\nSELECT 'second';", Some(required));
    model.review_scroll = usize::MAX;
    let rendered = view(&model, Kind::Production, 40, 16);
    let complete = rendered
        .rows
        .iter()
        .map(|row| row.text.as_str())
        .collect::<String>();
    assert!(complete.contains(&sanitize_for_display(required)));
    assert!(complete.contains("SELECT 'first';"));
    assert!(complete.contains("SELECT 'second';"));
    assert!(!complete.contains('\x1b') && !complete.contains('\u{202e}'));
    assert!(
        rendered
            .rows
            .iter()
            .all(|row| display_width(&row.text) <= usize::from(rendered.body.width))
    );
}

#[test]
fn only_the_deliberate_four_source_line_preview_is_truncated() {
    let model = production(
        "SELECT 1;\nSELECT 2;\nSELECT 3;\nSELECT 4;\nSELECT 5;",
        None,
    );
    let rendered = view(&model, Kind::Production, 120, 30);
    let body = rendered
        .rows
        .iter()
        .map(|row| row.text.as_str())
        .collect::<String>();
    assert!(body.contains("SELECT 4;"));
    assert!(!body.contains("SELECT 5;"));
    assert!(body.contains("Preview truncated after four source lines."));
    assert!(rendered.ready);
}

#[test]
fn current_key_snapshot_controls_identical_rail_metrics_in_both_densities() {
    for density in [Density::Comfortable, Density::Compact] {
        let mut model = production("UPDATE orders SET note = 'x'", None);
        model.presentation = model.presentation.clone().with_density(density);
        model.keymap_snapshot = crate::ui::Keymap::new().snapshot();
        for binding in &mut model.keymap_snapshot.bindings {
            if binding.action == Action::RunBuffer {
                binding.key = "Ctrl+Shift+F12".into();
            }
        }
        let rendered = view(&model, Kind::Production, 80, 24);
        let rail = rendered.rail.concat();
        assert!(rail.contains("Enter/Ctrl+Shift+F12 to run"));
        assert!(!rail.contains("Enter to run"));
        assert!(rendered.ready);
        assert!(
            rendered
                .rail
                .iter()
                .all(|line| display_width(line) <= usize::from(rendered.rail_area.width))
        );
        assert!(rendered.body.height >= 2);
        assert!(rendered.rail_area.bottom() <= rendered.outer.bottom().saturating_sub(1));
    }
}

#[test]
fn zero_or_insufficient_geometry_never_admits_and_always_has_bounded_ranges() {
    let mut model = Model::new(100);
    model.parameter_prompt = Some(ParameterPrompt::new(
        "SELECT :note".into(),
        None,
        vec!["note".into()],
    ));
    for density in [Density::Comfortable, Density::Compact] {
        model.presentation = model.presentation.clone().with_density(density);
        for width in [0, 1, 20, 39, 40, 80] {
            for height in [0, 1, 4, 7, 8, 12, 24] {
                let rendered = view(&model, Kind::Parameter, width, height);
                if width < 40 || height < 8 || rendered.body.height < 2 {
                    assert!(!rendered.ready);
                }
                assert!(rendered.outer.width <= width);
                assert!(rendered.outer.height <= height);
                let _ = rendered.window();
                let _ = rendered.navigate(&Action::MovePage(Direction::Down));
            }
        }
    }
}

#[test]
fn very_long_review_tail_remains_reachable_past_u16_offsets() {
    let model = production(
        &format!("UPDATE {}synthetic-sql-tail", "x".repeat(2_400_000)),
        None,
    );
    let first = view(&model, Kind::Production, 40, 12);
    assert!(first.max_scroll > usize::from(u16::MAX));
    let mut last_model = model.clone();
    last_model.review_scroll = first.navigate(&Action::MoveBufferEnd).unwrap();
    let last = view(&last_model, Kind::Production, 40, 12);
    assert!(last.ready);
    assert!(
        last.window()
            .iter()
            .any(|row| row.text.contains("control."))
    );
    assert_eq!(last.navigate(&Action::MoveBufferStart), Some(0));
}

#[test]
fn copy_csv_and_markdown_reviews_stay_value_free_and_render_at_40x8() {
    use crate::query::result::{
        Execution, ExecutionStatus, JobId, NoticeReport, ResultSet, StatementResult,
        TransactionState,
    };
    use crate::query::value::Cell;
    use std::time::Duration;

    let mut model = Model::new(100);
    model.focus = crate::app::model::Focus::Results;
    model.clipboard_osc52 = true;
    let job = JobId(1);
    let mut set = ResultSet::new(vec!["id".to_owned(), "secret".to_owned()], 300);
    for i in 0..205 {
        set.push(vec![
            Cell::Text(i.to_string()),
            Cell::Text(format!("top_secret_val_{i}")),
        ]);
    }
    model.last_execution = Some(Execution {
        notice_report: NoticeReport::default(),
        job,
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: Some(205),
            elapsed: Duration::from_millis(1),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(1),
        error: None,
        transaction: TransactionState::Autocommit,
    });
    model.pending_copy = Some(crate::app::model::PendingCopy {
        result_job: job,
        source_row: 0,
        column: 0,
        bytes: 42,
        characters: 42,
    });

    for (kind, expected_title, expected_snippet) in [
        (
            crate::app::model::CopyKind::RowCsv,
            "Confirm copy row CSV",
            "CSV through the terminal?",
        ),
        (
            crate::app::model::CopyKind::RowTsv,
            "Confirm copy row TSV",
            "TSV through the terminal?",
        ),
        (
            crate::app::model::CopyKind::RowMarkdown,
            "Confirm copy row Markdown",
            "Markdown through the terminal?",
        ),
        (
            crate::app::model::CopyKind::RowYaml,
            "Confirm copy row YAML",
            "YAML through the terminal?",
        ),
        (
            crate::app::model::CopyKind::TableValuesCte,
            "Confirm copy table as VALUES CTE",
            "WITH sample (VALUES ...)",
        ),
        (
            crate::app::model::CopyKind::TableMarkdown,
            "Confirm copy table Markdown",
            "capped at 200",
        ),
    ] {
        model.pending_copy_kind = kind;
        let wide = view(&model, Kind::Copy, 80, 24);
        assert!(wide.ready);
        assert_eq!(wide.title, expected_title);
        let text: String = wide.rows.iter().map(|r| r.text.as_str()).collect();
        assert!(text.contains(expected_snippet), "{text}");
        assert!(!text.contains("top_secret_val"), "{text}");

        let compact = view(&model, Kind::Copy, 40, 8);
        assert!(compact.outer.width <= 40);
        assert!(compact.outer.height <= 8);
    }

    model.editor.set_text("SELECT 'hidden_secret_sql';");
    model.pending_copy = Some(crate::app::model::PendingCopy {
        result_job: JobId(model.editor.revision()),
        source_row: 1,
        column: 3,
        bytes: 27,
        characters: 27,
    });
    model.pending_copy_kind = crate::app::model::CopyKind::StatementSql;
    let stmt_review = view(&model, Kind::Copy, 80, 24);
    assert!(stmt_review.ready);
    assert_eq!(stmt_review.title, "Confirm copy statement SQL");
    let stmt_text: String = stmt_review
        .rows
        .iter()
        .map(|r| r.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(stmt_text.contains("Statement: lines 1-3"), "{stmt_text}");
    assert!(!stmt_text.contains("hidden_secret_sql"), "{stmt_text}");

    model.pending_copy = Some(crate::app::model::PendingCopy {
        result_job: JobId(1),
        source_row: 0,
        column: 0,
        bytes: 17,
        characters: 17,
    });
    model.pending_copy_kind = crate::app::model::CopyKind::ObjectQualifiedName;
    let obj_review = view(&model, Kind::Copy, 80, 24);
    assert!(obj_review.ready);
    assert_eq!(obj_review.title, "Confirm copy qualified object name");
    let obj_text: String = obj_review
        .rows
        .iter()
        .map(|r| r.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(obj_text.contains("Objects tree"), "{obj_text}");
    let compact_obj = view(&model, Kind::Copy, 40, 8);
    assert!(compact_obj.outer.width <= 40);
    assert!(compact_obj.outer.height <= 8);

    model.pending_copy = Some(crate::app::model::PendingCopy {
        result_job: job,
        source_row: 0,
        column: 0,
        bytes: 42,
        characters: 42,
    });
    for (kind, expected_title, expected_snippet) in [
        (
            crate::app::model::CopyKind::TableCsv,
            "Confirm copy table CSV",
            "CSV through the terminal?",
        ),
        (
            crate::app::model::CopyKind::TableJson,
            "Confirm copy table JSON",
            "JSON through the terminal?",
        ),
        (
            crate::app::model::CopyKind::TableTsv,
            "Confirm copy table TSV",
            "TSV through the terminal?",
        ),
        (
            crate::app::model::CopyKind::TableNdjson,
            "Confirm copy result table as NDJSON",
            "NDJSON lines through the terminal?",
        ),
        (
            crate::app::model::CopyKind::TableInsertSql,
            "Confirm copy result table as INSERT SQL",
            "multi-row INSERT statement",
        ),
        (
            crate::app::model::CopyKind::ColumnValues,
            "Confirm copy column values",
            "non-NULL values from one column",
        ),
        (
            crate::app::model::CopyKind::ColumnDistinctValues,
            "Confirm copy distinct column values",
            "unique visible non-NULL values",
        ),
        (
            crate::app::model::CopyKind::ColumnInList,
            "Confirm copy column IN list",
            "IN (...) list through the terminal?",
        ),
        (
            crate::app::model::CopyKind::ColumnStats,
            "Confirm copy column quick-stats",
            "column quick-stats summary",
        ),
        (
            crate::app::model::CopyKind::PlanSummary,
            "Confirm copy query plan summary",
            "active query plan summary",
        ),
        (
            crate::app::model::CopyKind::PlanNode,
            "Confirm copy query plan node",
            "selected query plan node details",
        ),
        (
            crate::app::model::CopyKind::PlanMarkdown,
            "Confirm copy query plan as Markdown",
            "active query plan Markdown table",
        ),
        (
            crate::app::model::CopyKind::PlanJson,
            "Confirm copy query plan as JSON",
            "active query plan JSON report",
        ),
        (
            crate::app::model::CopyKind::PlanCsv,
            "Confirm copy query plan as CSV",
            "active query plan CSV table",
        ),
        (
            crate::app::model::CopyKind::PlanTsv,
            "Confirm copy query plan as TSV",
            "active query plan TSV table",
        ),
        (
            crate::app::model::CopyKind::PlanYaml,
            "Confirm copy query plan as YAML",
            "active query plan YAML document",
        ),
        (
            crate::app::model::CopyKind::PlanNdjson,
            "Confirm copy query plan as NDJSON",
            "active query plan as NDJSON",
        ),
        (
            crate::app::model::CopyKind::PlanMermaid,
            "Confirm copy query plan as Mermaid",
            "Mermaid flowchart through the terminal?",
        ),
        (
            crate::app::model::CopyKind::TableYaml,
            "Confirm copy table as YAML",
            "YAML sequence through the terminal?",
        ),
        (
            crate::app::model::CopyKind::ColumnJsonArray,
            "Confirm copy column as JSON array",
            "preserving NULL",
        ),
        (
            crate::app::model::CopyKind::TableColumnarJson,
            "Confirm copy table as columnar JSON",
            "columnar JSON object through the terminal?",
        ),
        (
            crate::app::model::CopyKind::TableHtml,
            "Confirm copy table as HTML",
            "HTML table through the terminal?",
        ),
        (
            crate::app::model::CopyKind::RowHtml,
            "Confirm copy row as HTML",
            "vertical HTML table",
        ),
        (
            crate::app::model::CopyKind::RowToml,
            "Confirm copy row as TOML",
            "TOML document",
        ),
        (
            crate::app::model::CopyKind::RowXml,
            "Confirm copy row as XML",
            "XML element through the terminal?",
        ),
        (
            crate::app::model::CopyKind::RowSqlValues,
            "Confirm copy row SQL VALUES",
            "escaped SQL VALUES tuple",
        ),
        (
            crate::app::model::CopyKind::RowAscii,
            "Confirm copy row ASCII box",
            "vertical ASCII box table",
        ),
        (
            crate::app::model::CopyKind::RowPsqlExpanded,
            "Confirm copy row psql \\x",
            "psql \\x expanded record",
        ),
        (
            crate::app::model::CopyKind::RowCopyStdin,
            "Confirm copy row COPY SQL",
            "PostgreSQL COPY FROM STDIN block",
        ),
        (
            crate::app::model::CopyKind::TableSqlValues,
            "Confirm copy table as SQL VALUES",
            "standalone SQL VALUES tuples",
        ),
        (
            crate::app::model::CopyKind::TableToml,
            "Confirm copy table as TOML",
            "TOML array of tables",
        ),
        (
            crate::app::model::CopyKind::TableXml,
            "Confirm copy table as XML",
            "XML table through the terminal?",
        ),
        (
            crate::app::model::CopyKind::TableAscii,
            "Confirm copy table ASCII box",
            "plain ASCII box table",
        ),
        (
            crate::app::model::CopyKind::TablePsql,
            "Confirm copy table psql",
            "classic psql aligned table",
        ),
        (
            crate::app::model::CopyKind::TablePsqlExpanded,
            "Confirm copy table psql \\x",
            "psql \\x expanded records",
        ),
        (
            crate::app::model::CopyKind::TableCopyStdin,
            "Confirm copy table COPY SQL",
            "PostgreSQL COPY FROM STDIN block",
        ),
        (
            crate::app::model::CopyKind::TableUpsertSql,
            "Confirm copy table UPSERT SQL",
            "Send visible retained rows as a PostgreSQL INSERT ... ON CONFLICT",
        ),
        (
            crate::app::model::CopyKind::TableUpsertSql,
            "Confirm copy table UPSERT SQL",
            "Key is the cursor column; its uniqueness is not checked.",
        ),
        (
            crate::app::model::CopyKind::TableTypedValuesCte,
            "Confirm copy typed VALUES CTE",
            "Send visible retained rows as a typed PostgreSQL VALUES CTE",
        ),
        (
            crate::app::model::CopyKind::TableTypedValuesCte,
            "Confirm copy typed VALUES CTE",
            "Types are bare pg_type names from the server; no typmod.",
        ),
        (
            crate::app::model::CopyKind::TableCreateTableSql,
            "Confirm copy CREATE TABLE SQL",
            "Send the visible result shape as a PostgreSQL CREATE TABLE",
        ),
        (
            crate::app::model::CopyKind::TableCreateTableSql,
            "Confirm copy CREATE TABLE SQL",
            "Shape only: no typmod, NOT NULL, defaults, keys or indexes.",
        ),
        (
            crate::app::model::CopyKind::ColumnSqlLiterals,
            "Confirm copy column SQL literals",
            "distinct non-NULL literal(s)",
        ),
        (
            crate::app::model::CopyKind::ColumnMarkdownList,
            "Confirm copy column as Markdown list",
            "distinct non-NULL item(s)",
        ),
        (
            crate::app::model::CopyKind::PlanDot,
            "Confirm copy plan DOT",
            "Graphviz DOT graph through the terminal?",
        ),
        (
            crate::app::model::CopyKind::PlanToml,
            "Confirm copy plan TOML",
            "TOML document through the terminal?",
        ),
        (
            crate::app::model::CopyKind::PlanXml,
            "Confirm copy plan XML",
            "XML document through the terminal?",
        ),
        (
            crate::app::model::CopyKind::PlanHtml,
            "Confirm copy plan HTML",
            "HTML table through the terminal?",
        ),
        (
            crate::app::model::CopyKind::PlanAscii,
            "Confirm copy plan ASCII",
            "ASCII box table through the terminal?",
        ),
        (
            crate::app::model::CopyKind::PlanTree,
            "Confirm copy plan tree",
            "indented ASCII tree through the terminal?",
        ),
    ] {
        model.pending_copy_kind = kind;
        let wide = view(&model, Kind::Copy, 80, 24);
        assert!(wide.ready);
        assert_eq!(wide.title, expected_title);
        let text: String = wide.rows.iter().map(|r| r.text.as_str()).collect();
        assert!(text.contains(expected_snippet), "{text}");
        assert!(!text.contains("top_secret_val"), "{text}");

        let compact = view(&model, Kind::Copy, 40, 8);
        assert!(compact.outer.width <= 40);
        assert!(compact.outer.height <= 8);
    }
}

#[test]
fn table_export_reviews_name_session_text_and_rounded_floats() {
    use crate::app::model::CopyKind;
    use crate::query::result::{
        Execution, ExecutionStatus, JobId, NoticeReport, ResultSet, StatementResult,
        TransactionState,
    };
    use crate::query::value::Cell;
    use std::time::Duration;

    let mut model = Model::new(80);
    let mut set = ResultSet::new(vec!["v".to_owned()], 10);
    assert!(set.set_column_types(vec![Some("float8".to_owned())]));
    set.push(vec![Cell::Text("3".to_owned())]);
    model.last_execution = Some(Execution {
        notice_report: NoticeReport::default(),
        job: JobId(1),
        statements: vec![StatementResult {
            result_set: Some(set),
            rows_affected: None,
            elapsed: Duration::from_millis(1),
            notices: Vec::new(),
        }],
        status: ExecutionStatus::Succeeded,
        elapsed: Duration::from_millis(1),
        error: None,
        transaction: TransactionState::Autocommit,
    });
    model.pending_copy = Some(crate::app::model::PendingCopy {
        result_job: JobId(1),
        source_row: 0,
        column: 0,
        bytes: 10,
        characters: 10,
    });
    let review = |model: &mut Model, kind| {
        model.pending_copy_kind = kind;
        view(model, Kind::Copy, 200, 30)
            .rows
            .iter()
            .map(|row| row.text.clone())
            .collect::<Vec<_>>()
            .join("\n")
    };
    let session_text = "Values are the session's text output";
    let rounded = "extra_float_digits is or was below 1";
    for kind in [CopyKind::TableUpsertSql, CopyKind::TableTypedValuesCte] {
        let text = review(&mut model, kind);
        assert!(text.contains(session_text), "{text}");
        assert!(text.contains("DateStyle and IntervalStyle"), "{text}");
        assert!(!text.contains(rounded), "{text}");
    }
    assert!(!review(&mut model, CopyKind::TableCreateTableSql).contains(rounded));
    model.session_extra_float_digits = Some("0".to_owned());
    for kind in [CopyKind::TableTypedValuesCte, CopyKind::TableCreateTableSql] {
        let text = review(&mut model, kind);
        assert!(text.contains(rounded), "{text}");
    }
}

#[test]
fn prose_wrapping_breaks_on_words_keeps_char_fallback_and_pads_inner_margins() {
    let wrapped = wrap_prose_to_width(
        "Review the exact generated UPDATE statement unchanged before applying.",
        56,
    );
    assert_eq!(
        wrapped.concat(),
        "Review the exact generated UPDATE statement unchanged before applying.",
        "word wrapping must stay lossless"
    );
    assert!(
        wrapped
            .iter()
            .all(|line| !line.ends_with("appl") && !line.starts_with("ying")),
        "prose must never split mid-word: {wrapped:?}"
    );
    assert!(wrapped.iter().all(|line| display_width(line) <= 56));

    // Unbroken token wider than the width falls back to character wrapping losslessly.
    let token = "x".repeat(45);
    let long = wrap_prose_to_width(&format!("SELECT {token};"), 20);
    assert_eq!(long.concat(), format!("SELECT {token};"));
    assert!(long.iter().all(|line| display_width(line) <= 20));

    // Padding is 1 cell on left and right when inner.width >= 20, and degrades to 0 below 20.
    let model = production("UPDATE orders SET total = 1;", None);
    let wide = view(&model, Kind::Production, 80, 24);
    assert_eq!(wide.body.x, wide.outer.x + 2);
    assert_eq!(wide.body.width, wide.outer.width - 4);
    assert_eq!(wide.rail_area.x, wide.outer.x + 2);
    assert_eq!(wide.rail_area.width, wide.outer.width - 4);

    let tiny = view(&model, Kind::Production, 18, 10);
    assert_eq!(tiny.body.x, tiny.outer.x + 1);
    assert_eq!(tiny.body.width, tiny.outer.width.saturating_sub(2));
}
