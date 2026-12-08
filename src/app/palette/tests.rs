use super::*;

fn entry(label: &str) -> PaletteEntry {
    PaletteEntry {
        label: label.to_owned(),
        detail: String::new(),
        group: "Test",
        command: PaletteCommand::Insert(label.to_owned()),
    }
}

#[test]
fn a_subsequence_matches_and_a_missing_character_does_not() {
    assert!(fuzzy_score("cusord", "customer_orders").is_some());
    assert!(fuzzy_score("orders", "orders").is_some());
    assert!(fuzzy_score("", "anything").is_some());
    assert!(fuzzy_score("zzz", "orders").is_none());
    assert!(
        fuzzy_score("ordersx", "orders").is_none(),
        "every character of the query must appear"
    );
}

#[test]
fn matching_ignores_case_in_both_directions() {
    assert!(fuzzy_score("ORD", "orders").is_some());
    assert!(fuzzy_score("ord", "ORDERS").is_some());
}

#[test]
fn a_contiguous_match_beats_a_scattered_one() {
    let contiguous = fuzzy_score("order", "orders").expect("match");
    let scattered = fuzzy_score("order", "o_r_d_e_r").expect("match");
    assert!(
        contiguous > scattered,
        "contiguous {contiguous} should beat scattered {scattered}"
    );
}

#[test]
fn initials_find_what_you_meant() {
    // Typing the initials of a snake_case name should rank it first.
    let mut palette = Palette::new(vec![
        entry("customer_order_totals"),
        entry("cost"),
        entry("accounts"),
    ]);
    palette.query = "cot".into();
    let matches = palette.matches();
    assert_eq!(matches[0].label, "customer_order_totals", "{:?}", matches);
}

#[test]
fn a_shorter_name_wins_a_tie() {
    let short = fuzzy_score("orders", "orders").expect("match");
    let long = fuzzy_score("orders", "orders_archive_2019").expect("match");
    assert!(short > long, "short {short} should beat long {long}");
}

#[test]
fn an_empty_query_lists_everything_in_its_original_order() {
    let palette = Palette::new(vec![entry("b"), entry("a"), entry("c")]);
    let labels: Vec<&str> = palette.matches().iter().map(|e| e.label.as_str()).collect();
    assert_eq!(labels, vec!["b", "a", "c"], "browsing order is preserved");
}

#[test]
fn results_do_not_reshuffle_between_identical_queries() {
    let mut palette = Palette::new(vec![entry("alpha"), entry("alpen"), entry("alpaca")]);
    palette.query = "alp".into();
    let first: Vec<String> = palette.matches().iter().map(|e| e.label.clone()).collect();
    let second: Vec<String> = palette.matches().iter().map(|e| e.label.clone()).collect();
    assert_eq!(first, second);
}

#[test]
fn the_detail_field_is_searched_but_ranks_below_the_label() {
    let mut palette = Palette::new(vec![
        PaletteEntry {
            label: "unrelated".into(),
            detail: "public.orders".into(),
            group: "Objects",
            command: PaletteCommand::Insert("x".into()),
        },
        entry("orders"),
    ]);
    palette.query = "orders".into();
    let matches = palette.matches();
    assert_eq!(matches.len(), 2, "both are found");
    assert_eq!(matches[0].label, "orders", "the label match ranks first");
}

#[test]
fn main_palette_offers_prepare_for_command_intent_after_exact_action_labels() {
    let prepare = "Prepare psql command";
    let mut palette = Palette::over_commands(
        vec![
            PaletteEntry {
                label: prepare.into(),
                detail: "Generate or insert commands | Command palette".into(),
                group: "Editor",
                command: PaletteCommand::Run(Action::PreparePsqlCommand),
            },
            PaletteEntry {
                label: "List tables".into(),
                detail: String::new(),
                group: "Objects",
                command: PaletteCommand::Run(Action::ToggleHelp),
            },
        ],
        "Review an action",
    );
    for query in [
        "list tables",
        "LIST  SCH",
        "list views",
        "repeat query",
        "connection info",
        "watch",
        r"\dV",
        r"\wa",
        r"\",
        "inspect table col",
    ] {
        assert!(is_prepare_intent(query), "{query}");
        palette.query = query.into();
        assert!(
            palette.matches().iter().any(|entry| entry.label == prepare),
            "{query}"
        );
    }
    palette.query = "list tables".into();
    assert_eq!(palette.matches()[0].label, "List tables");

    for query in [
        "",
        "Prepare psql command",
        "find",
        "table",
        "show profile",
        "list server port",
        "repeat unrelated query",
        r"\unsupported",
    ] {
        assert!(!is_prepare_intent(query), "{query}");
    }
}

fn prepare_picker(draft: &str) -> Palette {
    let mut model = Model::new(100);
    model.editor.set_text(draft);
    crate::app::update(
        &mut model,
        crate::app::Message::Action(Action::PreparePsqlCommand),
    );
    model.palette.expect("Prepare opens the picker")
}

fn prepared_edits(palette: &Palette) -> Vec<PsqlEdit> {
    palette
        .matches()
        .iter()
        .filter_map(|entry| match &entry.command {
            PaletteCommand::EditPsql { edit, .. } => Some(edit.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn prepare_search_prioritizes_the_intended_command_without_destination_noise() {
    let mut palette = prepare_picker("SELECT 1;");
    for query in ["watch", r"\WaTcH"] {
        palette.query = query.into();
        assert_eq!(
            prepared_edits(&palette),
            [
                PsqlEdit::AppendWatch("\n\\watch"),
                PsqlEdit::Prepare(r"\watch"),
                PsqlEdit::Prepare(r"\watch stop"),
            ],
            "{query}"
        );
    }

    for (query, command) in [
        ("repeat query", r"\watch"),
        ("stop watch", r"\watch stop"),
        ("WATCH OFF", r"\watch stop"),
        (r"\WATCH STOP", r"\watch stop"),
        ("show tables", r"\dt"),
        ("list tables", r"\dt"),
        ("list schemas", r"\dn"),
        ("list views", r"\dv"),
        ("describe table", r"\d"),
        ("connection info", r"\conninfo"),
        ("dt+", r"\dt+"),
        (r"\H", r"\?"),
        ("parttbls", r"\dt"),
        ("1..3600", r"\watch"),
    ] {
        palette.query = query.into();
        assert_eq!(
            prepared_edits(&palette).first(),
            Some(&PsqlEdit::Prepare(command)),
            "{query}"
        );
    }
}

#[test]
fn prepare_search_restricts_explicit_destination_qualifiers_case_insensitively() {
    let mut palette = prepare_picker("SELECT 1;");
    palette.query = "CURRENT TAB".into();
    assert_eq!(
        prepared_edits(&palette),
        [PsqlEdit::AppendWatch("\n\\watch")]
    );
    palette.query = r"NeW ScRaTcH TaB \WaTcH StOp".into();
    assert_eq!(
        prepared_edits(&palette),
        [PsqlEdit::Prepare(r"\watch stop")]
    );

    let mut palette = prepare_picker("");
    palette.query = "CURRENT SCRATCH TAB list views".into();
    assert_eq!(
        prepared_edits(&palette).first(),
        Some(&PsqlEdit::Prepare(r"\dv"))
    );
    palette.query = "NEW SCRATCH TAB".into();
    assert!(palette.matches().is_empty());
}

#[test]
fn typing_resets_the_selection_so_enter_never_picks_a_stale_row() {
    let mut palette = Palette::new(vec![entry("alpha"), entry("beta"), entry("gamma")]);
    palette.move_selection(2);
    assert_eq!(palette.selected, 2);
    palette.push('a');
    assert_eq!(palette.selected, 0, "a new query starts at the top");

    palette.move_selection(1);
    palette.backspace();
    assert_eq!(palette.selected, 0);
}

#[test]
fn selection_is_clamped_to_the_matches() {
    let mut palette = Palette::new(vec![entry("alpha"), entry("beta")]);
    for _ in 0..10 {
        palette.move_selection(1);
    }
    assert_eq!(palette.selected, 1);
    assert_eq!(palette.selected_entry().expect("entry").label, "beta");

    // Narrowing the matches must not leave the selection pointing past them.
    palette.query = "alpha".into();
    assert_eq!(
        palette.selected_entry().expect("entry").label,
        "alpha",
        "the selection follows the matches"
    );
}

#[test]
fn a_query_matching_nothing_selects_nothing() {
    let mut palette = Palette::new(vec![entry("alpha")]);
    palette.query = "zzzz".into();
    assert!(palette.matches().is_empty());
    assert!(palette.selected_entry().is_none());
}

#[test]
fn multibyte_queries_do_not_panic() {
    let mut palette = Palette::new(vec![entry("日本語のテーブル"), entry("orders")]);
    palette.query = "日本".into();
    assert_eq!(palette.matches().len(), 1);
    palette.push('語');
    palette.backspace();
    assert!(palette.selected_entry().is_some());
}

#[test]
fn result_grid_palettes_name_the_surface_and_search_their_entries() {
    let mut controls = Palette::over_result_controls(vec![PaletteEntry {
        label: "Sort selected column".into(),
        detail: "original server order".into(),
        group: "Result grid",
        command: PaletteCommand::Grid(GridCommand::SortSelected),
    }]);
    assert!(controls.purpose.title().contains("Result grid"));
    assert!(
        controls
            .purpose
            .standing_note()
            .expect("safety note")
            .contains("never rerun")
    );
    controls.query = "sort".into();
    assert_eq!(
        controls.selected_entry().expect("sort").label,
        "Sort selected column"
    );

    let mut columns = Palette::over_result_columns(vec![
        PaletteEntry {
            label: "Column 1: name".into(),
            detail: "shown  text".into(),
            group: "Result columns",
            command: PaletteCommand::ResultColumn(0),
        },
        PaletteEntry {
            label: "Column 2: name".into(),
            detail: "hidden  type unavailable".into(),
            group: "Result columns",
            command: PaletteCommand::ResultColumn(1),
        },
    ]);
    assert!(columns.purpose.title().contains("Result columns"));
    assert!(
        columns
            .purpose
            .standing_note()
            .expect("column note")
            .contains("one column")
    );
    columns.query = "Column 2".into();
    let selected = columns.selected_entry().expect("second duplicate label");
    assert_eq!(selected.label, "Column 2: name");
    assert_eq!(selected.command, PaletteCommand::ResultColumn(1));
    assert!(selected.detail.contains("hidden"));
    assert!(selected.detail.contains("unavailable"));
}

#[test]
fn command_palette_names_search_and_prerequisite_guidance() {
    let palette = Palette::over_commands(
        vec![entry("Run the whole buffer")],
        "Focus: Editor. Connect before running SQL.",
    );
    assert_eq!(palette.purpose, Purpose::Commands);
    assert!(palette.purpose.title().contains("Command palette"));
    assert!(palette.purpose.title().contains("Type to search"));
    assert_eq!(
        palette.context_note.as_deref(),
        Some("Focus: Editor. Connect before running SQL.")
    );
    assert!(
        palette
            .purpose
            .empty_message()
            .contains("No commands match.")
    );
}

#[test]
fn supports_preview_is_true_only_for_the_four_preview_bearing_purposes() {
    let run_entry = PaletteEntry {
        label: "Command".into(),
        detail: "Run action".into(),
        group: "Session",
        command: PaletteCommand::Run(Action::SwitchTheme),
    };
    let insert_entry = PaletteEntry {
        label: "public.users".into(),
        detail: "table public.users".into(),
        group: "Objects",
        command: PaletteCommand::Insert("public.users".into()),
    };

    // GoTo with object/Insert entries supports preview
    let goto_objects = Palette::new(vec![insert_entry.clone()]);
    assert!(goto_objects.supports_preview());

    // GoTo with only Run command entries does NOT support preview (renders full width)
    let goto_commands = Palette::new(vec![run_entry.clone()]);
    assert!(!goto_commands.supports_preview());

    // Empty GoTo does not support preview
    let goto_empty = Palette::new(Vec::new());
    assert!(!goto_empty.supports_preview());

    // Saved queries, connections, dependencies support preview
    let saved = Palette::over_saved_queries(vec![PaletteEntry {
        label: "all_users".into(),
        detail: "SELECT * FROM users;".into(),
        group: "Saved",
        command: PaletteCommand::Open("all_users".into()),
    }]);
    assert!(saved.supports_preview());

    let connections = Palette::over_connections(vec![PaletteEntry {
        label: "production-replica".into(),
        detail: "postgres.internal:5432 / app_db".into(),
        group: "Production",
        command: PaletteCommand::ConnectProfile(Some("production-replica".into())),
    }]);
    assert!(connections.supports_preview());

    let dependencies = Palette::over_dependencies(vec![PaletteEntry {
        label: "public.orders".into(),
        detail: "view public.order_summary".into(),
        group: "Used by",
        command: PaletteCommand::Insert("public.orders".into()),
    }]);
    assert!(dependencies.supports_preview());

    // Full width elsewhere
    let commands = Palette::over_commands(vec![run_entry.clone()], "Context note");
    assert!(!commands.supports_preview());

    let history = Palette::over_history(vec![PaletteEntry {
        label: "SELECT 1".into(),
        detail: "just now".into(),
        group: "History",
        command: PaletteCommand::Insert("SELECT 1".into()),
    }]);
    assert!(!history.supports_preview());

    let controls = Palette::over_result_controls(vec![PaletteEntry {
        label: "Sort".into(),
        detail: "order".into(),
        group: "Grid",
        command: PaletteCommand::Grid(crate::app::grid::GridCommand::SortSelected),
    }]);
    assert!(!controls.supports_preview());

    let columns = Palette::over_result_columns(vec![PaletteEntry {
        label: "col1".into(),
        detail: "shown".into(),
        group: "Columns",
        command: PaletteCommand::ResultColumn(0),
    }]);
    assert!(!columns.supports_preview());

    let export = Palette::over_export_formats(
        vec![PaletteEntry {
            label: "CSV".into(),
            detail: "comma separated".into(),
            group: "Formats",
            command: PaletteCommand::ChooseExportFormat(ExportFormat::Csv),
        }],
        "Export format guidance",
    );
    assert!(!export.supports_preview());
}

#[test]
fn selected_preview_derives_pure_retained_text_for_all_four_preview_bearing_purposes() {
    // 1. Definition (GoTo with object entry)
    let def_palette = Palette::new(vec![PaletteEntry {
        label: "users".into(),
        detail: "table public.users".into(),
        group: "Objects",
        command: PaletteCommand::Insert("public.users".into()),
    }]);
    let preview = def_palette.selected_preview().expect("definition preview");
    let joined = preview.join("\n");
    assert!(joined.contains("Kind: Objects"));
    assert!(joined.contains("Identifier: public.users"));
    assert!(joined.contains("Summary: table public.users"));

    // 2. Saved queries
    let saved_palette = Palette::over_saved_queries(vec![PaletteEntry {
        label: "monthly_revenue".into(),
        detail: "SELECT sum(amount) FROM payments;".into(),
        group: "Saved",
        command: PaletteCommand::Open("monthly_revenue".into()),
    }]);
    let preview = saved_palette
        .selected_preview()
        .expect("saved query preview");
    let joined = preview.join("\n");
    assert!(joined.contains("Query: monthly_revenue"));
    assert!(joined.contains("Origin: Saved"));
    assert!(joined.contains("SQL: SELECT sum(amount) FROM payments;"));

    // 3. Profile (credential safety: safe summary only, never expose secret or credential)
    let conn_palette = Palette::over_connections(vec![PaletteEntry {
        label: "prod_db".into(),
        detail: "db.production.internal:5432 / prod (tls verify-full)".into(),
        group: "Production",
        command: PaletteCommand::ConnectProfile(Some("prod_db".into())),
    }]);
    let preview = conn_palette
        .selected_preview()
        .expect("connection profile preview");
    let joined = preview.join("\n");
    assert!(joined.contains("Profile: prod_db"));
    assert!(joined.contains("Posture: Production"));
    assert!(joined.contains("Target: db.production.internal:5432 / prod (tls verify-full)"));
    assert!(!joined.contains("password"));

    // 4. Dependency
    let dep_palette = Palette::over_dependencies(vec![PaletteEntry {
        label: "public.orders_view".into(),
        detail: "view on table public.orders".into(),
        group: "Depends on",
        command: PaletteCommand::Insert("public.orders_view".into()),
    }]);
    let preview = dep_palette.selected_preview().expect("dependency preview");
    let joined = preview.join("\n");
    assert!(joined.contains("Direction: Depends on"));
    assert!(joined.contains("Object: public.orders_view"));
    assert!(joined.contains("Details: view on table public.orders"));
}

#[test]
fn selected_preview_returns_fallback_message_when_matches_is_empty() {
    let mut palette = Palette::over_saved_queries(vec![PaletteEntry {
        label: "query_1".into(),
        detail: "SELECT 1".into(),
        group: "Saved",
        command: PaletteCommand::Open("query_1".into()),
    }]);
    palette.query = "nonexistent_needle".into();
    assert!(palette.matches().is_empty());
    let preview = palette
        .selected_preview()
        .expect("fallback preview when matches empty");
    assert_eq!(preview, vec!["No matching entry selected."]);
}

#[test]
fn selected_preview_returns_none_for_non_preview_purposes() {
    let palette = Palette::over_commands(
        vec![PaletteEntry {
            label: "Switch theme".into(),
            detail: "Cycle theme".into(),
            group: "Session",
            command: PaletteCommand::Run(Action::SwitchTheme),
        }],
        "Note",
    );
    assert!(palette.selected_preview().is_none());
}

#[test]
fn moving_selection_updates_selected_preview_synchronously_with_zero_side_effects() {
    let mut palette = Palette::over_saved_queries(vec![
        PaletteEntry {
            label: "query_alpha".into(),
            detail: "SELECT 'alpha';".into(),
            group: "Saved",
            command: PaletteCommand::Open("query_alpha".into()),
        },
        PaletteEntry {
            label: "query_beta".into(),
            detail: "SELECT 'beta';".into(),
            group: "Saved",
            command: PaletteCommand::Open("query_beta".into()),
        },
    ]);
    assert_eq!(palette.selected, 0);
    assert!(
        palette
            .selected_preview()
            .unwrap()
            .join("\n")
            .contains("query_alpha")
    );

    palette.move_selection(1);
    assert_eq!(palette.selected, 1);
    assert!(
        palette
            .selected_preview()
            .unwrap()
            .join("\n")
            .contains("query_beta")
    );

    palette.move_selection(-1);
    assert_eq!(palette.selected, 0);
    assert!(
        palette
            .selected_preview()
            .unwrap()
            .join("\n")
            .contains("query_alpha")
    );
}

#[test]
fn commands_palette_supports_preview_only_when_theme_entries_match() {
    use crate::config::ThemeChoice;

    let palette_with_themes = Palette::over_commands(
        vec![
            PaletteEntry {
                label: "Format buffer".into(),
                detail: "Format SQL".into(),
                group: "Editor",
                command: PaletteCommand::Run(Action::FormatBuffer),
            },
            PaletteEntry {
                label: "Theme: atelier".into(),
                detail: "Dark editorial palette".into(),
                group: "Theme",
                command: PaletteCommand::SelectTheme(ThemeChoice::Atelier),
            },
        ],
        "Context note",
    );

    assert!(palette_with_themes.supports_preview());
    assert_eq!(
        palette_with_themes.entries[1].theme_choice(),
        Some(ThemeChoice::Atelier)
    );
    assert_eq!(palette_with_themes.entries[0].theme_choice(), None);

    let mut filtered_to_command = palette_with_themes;
    filtered_to_command.query = "Format".into();
    assert!(!filtered_to_command.supports_preview());
    assert!(filtered_to_command.selected_preview().is_none());
}

#[test]
fn saved_query_library_palette_searches_collections_and_tags_and_renders_multiline_preview() {
    let queries = vec![
        crate::queries::SavedQuery {
            name: "billing/monthly-revenue".into(),
            collection: Some("billing".into()),
            tags: vec!["finance".into(), "monthly".into()],
            description: Some("Monthly gross revenue".into()),
            path: "/tmp/billing/monthly-revenue.sql".into(),
            version: None,
            summary: "SELECT sum(total)".into(),
            preview: "SELECT sum(total)\nFROM orders;".into(),
        },
        crate::queries::SavedQuery {
            name: "health".into(),
            collection: None,
            tags: vec!["ops".into()],
            description: None,
            path: "/tmp/health.sql".into(),
            version: None,
            summary: "SELECT 1;".into(),
            preview: "SELECT 1;".into(),
        },
    ];

    let mut pal = Palette::from_saved_queries(&queries);
    pal.query = "billing".into();
    assert_eq!(pal.matches().len(), 1);
    assert_eq!(pal.matches()[0].label, "billing/monthly-revenue");

    pal.query = "#ops".into();
    assert_eq!(pal.matches().len(), 1);
    assert_eq!(pal.matches()[0].label, "health");
    let health_preview = pal.selected_preview().expect("health preview").join("\n");
    assert!(
        health_preview.contains("Origin: Saved\n"),
        "{health_preview}"
    );
    assert!(health_preview.contains("Tags: #ops"), "{health_preview}");
    assert!(
        health_preview.contains("SQL: SELECT 1;"),
        "{health_preview}"
    );

    pal.query = "#finance".into();
    assert_eq!(pal.matches().len(), 1);
    let billing_preview = pal.selected_preview().expect("billing preview").join("\n");
    assert!(
        billing_preview.contains("Query: billing/monthly-revenue"),
        "{billing_preview}"
    );
    assert!(
        billing_preview.contains("Origin: Saved / billing"),
        "{billing_preview}"
    );
    assert!(
        billing_preview.contains("Tags: #finance #monthly"),
        "{billing_preview}"
    );
    assert!(
        billing_preview.contains("Description: Monthly gross revenue"),
        "{billing_preview}"
    );
    assert!(
        billing_preview.contains("SQL:\n  SELECT sum(total)\n  FROM orders;"),
        "{billing_preview}"
    );
}

#[test]
fn history_palette_supports_inline_metadata_tokens_and_bounded_preview() {
    let entries = vec![
        crate::history::Entry {
            at: "2026-11-28T09:00:00Z".into(),
            target: "postgres://app:secretpass@localhost:5432/orders".into(),
            database: "orders".into(),
            environment: "local".into(),
            sql: "SELECT id,\n       total\nFROM orders;".into(),
            outcome: crate::history::Outcome::Succeeded,
            elapsed_ms: 14,
        },
        crate::history::Entry {
            at: "2026-11-28T09:05:00Z".into(),
            target: "app@staging:5432/billing".into(),
            database: "billing".into(),
            environment: "staging".into(),
            sql: "SELECT *\nFROM invoices\nWHERE status = 'late';".into(),
            outcome: crate::history::Outcome::Failed,
            elapsed_ms: 92,
        },
        crate::history::Entry {
            at: "2026-11-28T09:06:00Z".into(),
            target: "app@local:5432/orders".into(),
            database: "orders".into(),
            environment: "local".into(),
            sql: "SELECT password_hash FROM users;".into(),
            outcome: crate::history::Outcome::Succeeded,
            elapsed_ms: 2,
        },
    ];

    let mut pal = Palette::from_history_entries(&entries);
    assert!(pal.supports_preview());
    // Credential-mentioning entry is omitted by defense-in-depth.
    assert_eq!(pal.entries.len(), 2);

    pal.query = "@db:billing @env:staging @status:failed invoices".into();
    assert_eq!(pal.matches().len(), 1);
    let preview = pal.selected_preview().expect("history preview").join("\n");
    assert!(preview.contains("Database: billing"), "{preview}");
    assert!(preview.contains("Environment: staging"), "{preview}");
    assert!(preview.contains("Status: failed (92 ms)"), "{preview}");
    assert!(preview.contains("SQL:\n  SELECT *"), "{preview}");

    // Target credentials are redacted cleanly.
    pal.query = "@db:orders".into();
    assert_eq!(pal.matches().len(), 1);
    let orders_preview = pal.selected_preview().expect("orders preview").join("\n");
    assert!(
        !orders_preview.contains("secretpass"),
        "password leaked in preview: {orders_preview}"
    );
}

#[test]
fn highlight_query_strips_history_filter_tokens() {
    let entries = vec![crate::history::Entry {
        at: "2026-11-28T09:05:00Z".into(),
        target: "app@staging:5432/billing".into(),
        database: "billing".into(),
        environment: "staging".into(),
        sql: "SELECT * FROM invoices;".into(),
        outcome: crate::history::Outcome::Succeeded,
        elapsed_ms: 10,
    }];
    let mut pal = Palette::from_history_entries(&entries);
    pal.query = "@db:billing @env:prod invoices".into();
    assert_eq!(pal.highlight_query(), "invoices");

    let mut cmds = Palette::over_commands(vec![], "Focus: Editor.");
    cmds.query = "@db:billing @env:prod invoices".into();
    assert_eq!(cmds.highlight_query(), "@db:billing @env:prod invoices");
}

#[test]
fn fuzzy_score_handles_unicode_expansion_without_panicking() {
    // U+0130 'İ' expands to multiple chars on to_lowercase().
    let score = super::fuzzy_score("i", "\u{0130}nvoices");
    assert!(score.is_some());
    assert!(super::fuzzy_score("inv", "İstanbul\u{0130}").is_none());
}

#[test]
fn statement_outline_palette_supports_filtering_and_spotlight_preview() {
    let sql = concat!(
        "-- @name: Users list\n",
        "SELECT id, email FROM users;\n",
        "DROP TABLE scratch_tmp;\n",
    );
    let outline = crate::query::outline::extract_outline(sql);
    let mut pal = Palette::from_statement_outline(&outline, Some(1));
    assert_eq!(pal.purpose, Purpose::StatementOutline);
    assert_eq!(pal.selected, 1);
    assert!(pal.supports_preview());

    let preview2 = pal.selected_preview().expect("preview").join("\n");
    assert!(
        preview2.contains("Impact: destroys data (advisory)"),
        "{preview2}"
    );
    assert!(
        preview2.contains("SQL:\n  DROP TABLE scratch_tmp"),
        "{preview2}"
    );

    pal.query = "email".into();
    assert_eq!(pal.matches().len(), 1);
    let preview1 = pal.selected_preview().expect("filtered preview").join("\n");
    assert!(preview1.contains("Name: Users list"), "{preview1}");
    assert!(preview1.contains("Impact: reads (advisory)"), "{preview1}");
}
